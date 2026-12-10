//! Pure-`core` deterministic seeded 64-bit hashing (SipHash-1-3), mixing, and
//! retry seed derivation for approximate membership filters.

use core::hash::{Hash, Hasher};

const SIP_K0_INIT: u64 = 0x736f_6d65_7073_6575;
const SIP_K1_INIT: u64 = 0x646f_7261_6e64_6f6d;
const SIP_K2_INIT: u64 = 0x6c79_6765_6e65_7261;
const SIP_K3_INIT: u64 = 0x7465_6462_7974_6573;

/// `SplitMix64` bijective finalizer with Weyl increment for seed derivation
/// and domain-separated mixing.
#[inline]
pub(crate) const fn mix64(mut input: u64) -> u64 {
    input = input.wrapping_add(0x9e37_79b9_7f4a_7c15);
    input = (input ^ (input >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    input = (input ^ (input >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    input ^ (input >> 31)
}

/// Derives the deterministic seed for construction attempt `attempt`.
///
/// Attempt `0` returns `seed` unchanged; attempts `i > 0` return
/// `seed ^ mix64(u64::from(i).wrapping_sub(1))`.
#[inline]
pub(crate) const fn attempt_seed(seed: u64, attempt: u32) -> u64 {
    if attempt == 0 {
        seed
    } else {
        seed ^ mix64((attempt as u64).wrapping_sub(1))
    }
}

/// Precomputed initial SipHash-1-3 (64-bit) state `(v0..v3)` for a fixed seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SipKey {
    v0: u64,
    v1: u64,
    v2: u64,
    v3: u64,
}

impl SipKey {
    #[inline]
    pub(crate) const fn new(seed: u64) -> Self {
        let k0 = mix64(seed);
        let k1 = mix64(k0);
        Self {
            v0: SIP_K0_INIT ^ k0,
            v1: SIP_K1_INIT ^ k1,
            v2: SIP_K2_INIT ^ k0,
            v3: SIP_K3_INIT ^ k1,
        }
    }
}

/// Pure-`core` streaming SipHash-1-3 (64-bit finalization) hasher.
///
/// Uses little-endian integer encoding and fixed 64-bit encoding for `usize`
/// and `isize` while preserving `core::hash::Hash` owned/borrowed equivalence.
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
    #[cfg(test)]
    #[inline]
    const fn new(seed: u64) -> Self {
        Self::from_key(SipKey::new(seed))
    }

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

    #[cold]
    #[inline(never)]
    fn write_unaligned(&mut self, bytes: &[u8]) {
        self.write(bytes);
    }

    #[inline]
    fn finish_64(mut self) -> u64 {
        let last = self.buf | ((self.total_len & 0xff) << 56);
        self.absorb_block(last);

        self.v2 ^= 0xff;
        self.sip_round();
        self.sip_round();
        self.sip_round();
        self.v0 ^ self.v1 ^ self.v2 ^ self.v3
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
        copy.finish_64()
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
    fn write_u8(&mut self, i: u8) {
        self.write(&[i]);
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        if self.buf_len == 0 {
            self.total_len = self.total_len.wrapping_add(8);
            self.absorb_block(i);
        } else {
            self.write_unaligned(&i.to_le_bytes());
        }
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "128-bit word splits into its low and high 64-bit little-endian blocks"
    )]
    fn write_u128(&mut self, i: u128) {
        if self.buf_len == 0 {
            self.total_len = self.total_len.wrapping_add(16);
            self.absorb_block(i as u64);
            self.absorb_block((i >> 64) as u64);
        } else {
            self.write_unaligned(&i.to_le_bytes());
        }
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(u64::try_from(i).unwrap_or(u64::MAX));
    }

    #[inline]
    fn write_i8(&mut self, i: i8) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_i16(&mut self, i: i16) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.write_u64(i.cast_unsigned());
    }

    #[inline]
    fn write_i128(&mut self, i: i128) {
        self.write_u128(i.cast_unsigned());
    }

    #[inline]
    fn write_isize(&mut self, i: isize) {
        self.write_i64(i64::try_from(i).unwrap_or(i64::MAX));
    }
}

/// Computes a deterministic 64-bit SipHash-1-3 digest for `key` under `seed`.
#[cfg(test)]
#[inline]
pub(crate) fn hash_key_64<Q: Hash + ?Sized>(seed: u64, key: &Q) -> u64 {
    let mut hasher = SipHasher13::from_key(SipKey::new(seed));
    key.hash(&mut hasher);
    hasher.finish_64()
}

/// Computes a deterministic 64-bit SipHash-1-3 digest for `key` using a
/// precomputed [`SipKey`].
#[inline]
pub(crate) fn hash_key_64_with_key<Q: Hash + ?Sized>(sip_key: &SipKey, key: &Q) -> u64 {
    let mut hasher = SipHasher13::from_key(*sip_key);
    key.hash(&mut hasher);
    hasher.finish_64()
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    fn ref_stream_bytes(seed: u64, bytes: &[u8]) -> u64 {
        let mut h = SipHasher13::new(seed);
        for b in bytes {
            h.write(core::slice::from_ref(b));
        }
        h.finish_64()
    }

    #[test]
    fn borrowed_and_owned_hash_equivalence() {
        let seed = crate::policy::DEFAULT_SEED;
        let owned = String::from("frost:filter:key");
        assert_eq!(hash_key_64(seed, &owned), hash_key_64(seed, owned.as_str()));

        let bytes = vec![1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        assert_eq!(
            hash_key_64(seed, &bytes),
            hash_key_64(seed, bytes.as_slice())
        );
    }

    #[test]
    fn streaming_chunk_boundaries_match_single_write() {
        let data = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut whole = SipHasher13::new(0x1234_5678_9abc_def0);
        whole.write(data);
        let expected = whole.finish_64();

        for chunk_len in 1..=13 {
            let mut streamed = SipHasher13::new(0x1234_5678_9abc_def0);
            for chunk in data.chunks(chunk_len) {
                streamed.write(chunk);
            }
            assert_eq!(streamed.finish_64(), expected);
        }
    }

    #[test]
    fn attempt_seed_matches_contract() {
        let base = 0xfeed_face_cafe_beef;
        assert_eq!(attempt_seed(base, 0), base);
        assert_eq!(attempt_seed(base, 1), base ^ mix64(0));
        assert_eq!(attempt_seed(base, 2), base ^ mix64(1));
        assert_ne!(attempt_seed(base, 0), attempt_seed(base, 1));
        assert_ne!(attempt_seed(base, 1), attempt_seed(base, 2));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn word_fast_paths_preserve_golden_le_digests_across_all_widths() {
        let seed = crate::policy::DEFAULT_SEED;
        // Hardcoded pre-wave golden 64-bit SipHash-1-3 digest vectors (little-endian
        // integer encoding + fixed 64-bit usize/isize encoding).
        assert_eq!(hash_key_64(seed, &0x7a_u8), 0xb796_01c2_93b9_71c7);
        assert_eq!(hash_key_64(seed, &-19_i8), 0xea84_d429_87d0_805d);
        assert_eq!(hash_key_64(seed, &0x4321_u16), 0x1a61_31a1_5b61_b4ce);
        assert_eq!(hash_key_64(seed, &-30_001_i16), 0xa313_e813_d3e6_1d74);
        assert_eq!(hash_key_64(seed, &0xdead_beef_u32), 0x7778_a90d_d857_5aa5);
        assert_eq!(hash_key_64(seed, &i32::MIN), 0x55cf_6c99_7b14_61e7);
        assert_eq!(
            hash_key_64(seed, &0x0123_4567_89ab_cdef_u64),
            0xc1da_78de_2e5d_bc92
        );
        assert_eq!(
            hash_key_64(seed, &-0x0123_4567_89ab_cdef_i64),
            0x32cb_3728_db86_fa4f
        );
        assert_eq!(
            hash_key_64(seed, &0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128),
            0xe7bc_6f75_fb25_c09a
        );
        assert_eq!(
            hash_key_64(seed, &-0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_i128),
            0x8bac_e4b4_571f_a7b6
        );
        assert_eq!(hash_key_64(seed, &0x1234_5678_usize), 0x897b_a129_7627_71c8);
        assert_eq!(hash_key_64(seed, &-42_isize), 0xf781_4acb_3b09_5f32);
        let owned_str = String::from("frost:filter:key");
        assert_eq!(hash_key_64(seed, owned_str.as_str()), 0xa559_38b9_dcce_27e7);
        assert_eq!(hash_key_64(seed, &owned_str), 0xa559_38b9_dcce_27e7);
        let owned_bytes = vec![1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        assert_eq!(
            hash_key_64(seed, owned_bytes.as_slice()),
            0xcb32_9687_b560_f0fe
        );
        assert_eq!(hash_key_64(seed, &owned_bytes), 0xcb32_9687_b560_f0fe);
        assert_eq!(
            hash_key_64(
                seed,
                &(
                    0x5a_u8,
                    0x0123_4567_89ab_cdef_u64,
                    0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128,
                ),
            ),
            0xfca5_b5cd_a2e1_dc76
        );

        // Byte-stream parity checks alongside the frozen golden vectors.
        assert_eq!(
            hash_key_64(seed, &0x0123_4567_89ab_cdef_u64),
            ref_stream_bytes(seed, &0x0123_4567_89ab_cdef_u64.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128),
            ref_stream_bytes(
                seed,
                &0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128.to_le_bytes()
            )
        );

        // Aligned primitive widths.
        assert_eq!(hash_key_64(seed, &0x7a_u8), ref_stream_bytes(seed, &[0x7a]));
        assert_eq!(
            hash_key_64(seed, &-19_i8),
            ref_stream_bytes(seed, &(-19_i8).to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &0x4321_u16),
            ref_stream_bytes(seed, &0x4321_u16.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &-30_001_i16),
            ref_stream_bytes(seed, &(-30_001_i16).to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &0xdead_beef_u32),
            ref_stream_bytes(seed, &0xdead_beef_u32.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &i32::MIN),
            ref_stream_bytes(seed, &i32::MIN.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &i64::MIN),
            ref_stream_bytes(seed, &i64::MIN.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &i128::MIN),
            ref_stream_bytes(seed, &i128::MIN.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &123_456_usize),
            ref_stream_bytes(seed, &123_456_u64.to_le_bytes())
        );
        assert_eq!(
            hash_key_64(seed, &-123_456_isize),
            ref_stream_bytes(seed, &(-123_456_i64).to_le_bytes())
        );

        // Unaligned (`buf_len != 0`) prefixes followed by 64-bit / 128-bit writes.
        let unaligned = (
            0x3c_u8,
            0xfedc_ba98_7654_3210_u64,
            -77_i16,
            -987_654_321_098_i64,
            0x1357_2468_u32,
            0xfeed_face_cafe_babe_0102_0304_0506_0708_u128,
            0x91_u8,
            -999_888_777_666_555_444_333_i128,
        );
        let mut raw = Vec::new();
        raw.push(unaligned.0);
        raw.extend_from_slice(&unaligned.1.to_le_bytes());
        raw.extend_from_slice(&unaligned.2.to_le_bytes());
        raw.extend_from_slice(&unaligned.3.to_le_bytes());
        raw.extend_from_slice(&unaligned.4.to_le_bytes());
        raw.extend_from_slice(&unaligned.5.to_le_bytes());
        raw.push(unaligned.6);
        raw.extend_from_slice(&unaligned.7.to_le_bytes());
        assert_eq!(hash_key_64(seed, &unaligned), ref_stream_bytes(seed, &raw));

        let mut h = SipHasher13::from_key(SipKey::new(seed));
        h.write_u64(0x55aa_1234);
        assert_eq!(h.finish(), hash_key_64(seed, &0x55aa_1234_u64));
    }
}
