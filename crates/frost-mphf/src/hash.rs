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
pub(crate) fn fast_range32(hash: u64, range: u32) -> usize {
    let prod = (u128::from(hash) * u128::from(range)) >> 64;
    let slot = u32::try_from(prod).expect("fast_range32 result fits u32");
    usize::try_from(slot).expect("slot fits usize")
}

/// Maps a 32-bit uniform value into `0..range` without division.
#[inline]
pub(crate) fn fast_range_from_u32(hash: u32, range: u32) -> usize {
    let prod = (u64::from(hash) * u64::from(range)) >> 32;
    let bucket = u32::try_from(prod).expect("fast_range_from_u32 result fits u32");
    usize::try_from(bucket).expect("bucket fits usize")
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
    fn new(seed: u64) -> Self {
        let k0 = mix64(seed);
        let k1 = mix64(k0);
        Self {
            v0: SIP_K0_INIT ^ k0,
            // 128-bit SipHash variant flips low byte of v1 with 0xee.
            v1: SIP_K1_INIT ^ k1 ^ 0xee,
            v2: SIP_K2_INIT ^ k0,
            v3: SIP_K3_INIT ^ k1,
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

        while bytes.len() >= 8 {
            let chunk: [u8; 8] = [
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ];
            self.absorb_block(u64::from_le_bytes(chunk));
            bytes = &bytes[8..];
        }

        for &byte in bytes {
            self.buf |= u64::from(byte) << (self.buf_len * 8);
            self.buf_len += 1;
        }
    }
}

/// Computes two independent 64-bit hashes `(h1, h2)` for `value` under `seed`.
#[inline]
pub(crate) fn hash_128<Q: Hash + ?Sized>(seed: u64, value: &Q) -> (u64, u64) {
    let mut hasher = SipHasher13::new(seed);
    value.hash(&mut hasher);
    hasher.finish_128()
}
