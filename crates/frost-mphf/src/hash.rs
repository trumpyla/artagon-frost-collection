//! Pure-`core` deterministic seeded 128-bit hashing (SipHash-1-3-128) and
//! fast integer mixing for minimal perfect hash construction and lookup.

use core::hash::{Hash, Hasher};

const SIP_K0_INIT: u64 = 0x736f_6d65_7073_6575;
const SIP_K1_INIT: u64 = 0x646f_7261_6e64_6f6d;
const SIP_K2_INIT: u64 = 0x6c79_6765_6e65_7261;
const SIP_K3_INIT: u64 = 0x7465_6462_7974_6573;

/// `SplitMix64` bijective finalizer for seed derivation and pilot mixing.
#[inline]
pub(crate) const fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Maps a 64-bit uniform hash into `0..range` without division.
#[inline]
#[allow(
    clippy::cast_possible_truncation,
    reason = "upper 64 bits of (u64 * u32) are strictly < range <= u32::MAX"
)]
pub(crate) const fn fast_range32(hash: u64, range: u32) -> usize {
    (((hash as u128) * (range as u128)) >> 64) as u32 as usize
}

/// Maps a 32-bit uniform value into `0..range` without division.
#[inline]
#[allow(
    clippy::cast_possible_truncation,
    reason = "upper 32 bits of (u32 * u32) are strictly < range <= u32::MAX"
)]
pub(crate) const fn fast_range_from_u32(hash: u32, range: u32) -> usize {
    (((hash as u64) * (range as u64)) >> 32) as u32 as usize
}

/// Precomputed initial SipHash-1-3-128 state `(v0..v3)` for a fixed build seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SipKey {
    v0: u64,
    v1: u64,
    v2: u64,
    v3: u64,
}

impl SipKey {
    pub(crate) const ZERO: Self = Self::new(0);

    #[inline]
    pub(crate) const fn new(seed: u64) -> Self {
        let k0 = mix64(seed);
        let k1 = mix64(k0);
        Self {
            v0: SIP_K0_INIT ^ k0,
            // 128-bit SipHash variant flips low byte of v1 with 0xee.
            v1: SIP_K1_INIT ^ k1 ^ 0xee,
            v2: SIP_K2_INIT ^ k0,
            v3: SIP_K3_INIT ^ k1,
        }
    }
}

/// Pure-`core` streaming SipHash-1-3-128 hasher.
///
/// Produces two independent 64-bit digests `(h1, h2)` from a single
/// `core::hash::Hash` pass, preserving exact `Borrow<Q>` hash equivalence.
struct SipHasher13 {
    v0: u64,
    v1: u64,
    v2: u64,
    v3: u64,
    buf: u64,
    buf_len: usize,
    total_len: u64,
}

impl SipHasher13 {
    #[inline]
    const fn from_key(key: SipKey) -> Self {
        Self {
            v0: key.v0,
            v1: key.v1,
            v2: key.v2,
            v3: key.v3,
            buf: 0,
            buf_len: 0,
            total_len: 0,
        }
    }

    #[inline]
    fn sip_round(&mut self) {
        self.v0 = self.v0.wrapping_add(self.v1);
        self.v1 = self.v1.rotate_left(13);
        self.v1 ^= self.v0;
        self.v0 = self.v0.rotate_left(32);

        self.v2 = self.v2.wrapping_add(self.v3);
        self.v3 = self.v3.rotate_left(16);
        self.v3 ^= self.v2;

        self.v0 = self.v0.wrapping_add(self.v3);
        self.v3 = self.v3.rotate_left(21);
        self.v3 ^= self.v0;

        self.v2 = self.v2.wrapping_add(self.v1);
        self.v1 = self.v1.rotate_left(17);
        self.v1 ^= self.v2;
        self.v2 = self.v2.rotate_left(32);
    }

    #[inline]
    fn absorb_block(&mut self, block: u64) {
        self.v3 ^= block;
        self.sip_round();
        self.v0 ^= block;
    }

    #[inline]
    fn finish_128(mut self) -> (u64, u64) {
        let last = self.buf | ((self.total_len & 0xff) << 56);
        self.absorb_block(last);

        self.v2 ^= 0xee;
        self.sip_round();
        self.sip_round();
        self.sip_round();
        let h1 = self.v0 ^ self.v1 ^ self.v2 ^ self.v3;

        self.v1 ^= 0xdd;
        self.sip_round();
        self.sip_round();
        self.sip_round();
        let h2 = self.v0 ^ self.v1 ^ self.v2 ^ self.v3;

        (h1, h2)
    }
}

impl Hasher for SipHasher13 {
    #[inline]
    fn finish(&self) -> u64 {
        let copy = Self {
            v0: self.v0,
            v1: self.v1,
            v2: self.v2,
            v3: self.v3,
            buf: self.buf,
            buf_len: self.buf_len,
            total_len: self.total_len,
        };
        copy.finish_128().0
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        self.total_len = self
            .total_len
            .wrapping_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));

        if self.buf_len > 0 {
            let take = (8 - self.buf_len).min(bytes.len());
            for &byte in &bytes[..take] {
                self.buf |= u64::from(byte) << (self.buf_len * 8);
                self.buf_len += 1;
            }
            bytes = &bytes[take..];
            if self.buf_len == 8 {
                let block = self.buf;
                self.buf = 0;
                self.buf_len = 0;
                self.absorb_block(block);
            }
        }

        let (chunks, rem) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.absorb_block(u64::from_le_bytes(chunk));
        }

        for &byte in rem {
            self.buf |= u64::from(byte) << (self.buf_len * 8);
            self.buf_len += 1;
        }
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        if self.buf_len == 0 {
            self.total_len = self.total_len.wrapping_add(8);
            self.absorb_block(u64::from_le_bytes(i.to_ne_bytes()));
        } else {
            self.write(&i.to_ne_bytes());
        }
    }

    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.write_u64(u64::from_ne_bytes(i.to_ne_bytes()));
    }

    #[inline]
    fn write_u128(&mut self, i: u128) {
        if self.buf_len == 0 {
            let b = i.to_ne_bytes();
            let lo = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            let hi = u64::from_le_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
            self.total_len = self.total_len.wrapping_add(16);
            self.absorb_block(lo);
            self.absorb_block(hi);
        } else {
            self.write(&i.to_ne_bytes());
        }
    }

    #[inline]
    fn write_i128(&mut self, i: i128) {
        self.write_u128(u128::from_ne_bytes(i.to_ne_bytes()));
    }
}

/// Computes two independent 64-bit hashes `(h1, h2)` for `value` using a
/// precomputed [`SipKey`].
#[inline]
pub(crate) fn hash_128_with_key<Q: Hash + ?Sized>(key: SipKey, value: &Q) -> (u64, u64) {
    let mut hasher = SipHasher13::from_key(key);
    value.hash(&mut hasher);
    hasher.finish_128()
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec;

    use super::*;

    #[test]
    fn pre_wave_golden_128_bit_digests_across_widths_and_borrow() {
        let seed = crate::policy::DEFAULT_SEED;
        let key = SipKey::new(seed);

        // Hardcoded pre-wave SipHash-1-3-128 golden digest pairs `(h1, h2)` on
        // little-endian hosts (MPHF uses native-endian integer encoding).
        #[cfg(target_endian = "little")]
        {
            assert_eq!(
                hash_128_with_key(key, &0x7a_u8),
                (0xb344_2d60_de7a_f9fd, 0x4b53_25f8_4106_29af)
            );
            assert_eq!(
                hash_128_with_key(key, &-19_i8),
                (0x6958_3601_c2df_25f5, 0xd0ed_77a5_d5ee_d8a8)
            );
            assert_eq!(
                hash_128_with_key(key, &0x4321_u16),
                (0x52b3_634f_c5c5_cf01, 0x9fb4_4a60_1c5a_7e67)
            );
            assert_eq!(
                hash_128_with_key(key, &-30_001_i16),
                (0xa067_a415_14eb_a582, 0x15f6_eea4_a80e_d8b0)
            );
            assert_eq!(
                hash_128_with_key(key, &0xdead_beef_u32),
                (0x8f9d_7fb8_cd8b_9a53, 0xc9ce_ff33_7a44_3f90)
            );
            assert_eq!(
                hash_128_with_key(key, &i32::MIN),
                (0x04e7_c106_1bea_de5d, 0x1150_57d1_7bd9_11fa)
            );
            assert_eq!(
                hash_128_with_key(key, &0x0123_4567_89ab_cdef_u64),
                (0x07d8_6432_9673_3d88, 0x101a_30c7_13dc_5840)
            );
            assert_eq!(
                hash_128_with_key(key, &-0x0123_4567_89ab_cdef_i64),
                (0x577b_455a_90dc_0e9a, 0xf9dc_77ff_82db_4531)
            );
            assert_eq!(
                hash_128_with_key(key, &0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128),
                (0xa646_ff81_6876_1f01, 0x4e28_e30c_5de3_4d2f)
            );
            assert_eq!(
                hash_128_with_key(key, &-0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_i128),
                (0xe992_66a1_92e9_e3c2, 0x00ce_f537_3f28_5e33)
            );
            assert_eq!(
                hash_128_with_key(
                    key,
                    &(
                        0x5a_u8,
                        0x0123_4567_89ab_cdef_u64,
                        0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128,
                    ),
                ),
                (0x7a1b_619b_eace_00a0, 0xef94_62d3_98c5_b98d)
            );
        }

        // Owned vs borrowed `String`/`str` is endian- and pointer-width-independent.
        let owned_str = String::from("frost:mphf:key");
        let expected_str = (0x037c_d43a_2486_705b, 0xe423_a2af_4987_4d0a);
        assert_eq!(hash_128_with_key(key, owned_str.as_str()), expected_str);
        assert_eq!(hash_128_with_key(key, &owned_str), expected_str);

        #[cfg(all(target_endian = "little", target_pointer_width = "64"))]
        {
            assert_eq!(
                hash_128_with_key(key, &0x1234_5678_usize),
                (0x0814_a554_e284_24b6, 0x0699_2629_67eb_4475)
            );
            assert_eq!(
                hash_128_with_key(key, &-42_isize),
                (0x65a6_a999_1045_1208, 0x905c_cc9d_f731_2637)
            );
            let owned_bytes = vec![1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
            let expected_bytes = (0xf03a_6a3c_2283_44ad, 0x0000_f708_2e63_0088);
            assert_eq!(
                hash_128_with_key(key, owned_bytes.as_slice()),
                expected_bytes
            );
            assert_eq!(hash_128_with_key(key, &owned_bytes), expected_bytes);
        }

        // Verify `Hasher::finish` returns `h1` identically to `hash_128_with_key(...).0`.
        let mut h = SipHasher13::from_key(key);
        0x0123_4567_89ab_cdef_u64.hash(&mut h);
        assert_eq!(
            h.finish(),
            hash_128_with_key(key, &0x0123_4567_89ab_cdef_u64).0
        );
    }
}
