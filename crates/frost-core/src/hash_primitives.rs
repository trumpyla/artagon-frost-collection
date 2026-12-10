//! Pure-`core` deterministic seeded hashing (`SipHash-1-3`), `SplitMix64`
//! mixing, retry-seed derivation, and division-free range reduction shared
//! internally across Frost workspace crates via `frost_core::__private::hash`.
//!
//! Uses portable little-endian integer encoding and fixed 64-bit encoding for
//! `usize` and `isize`, guaranteeing bit-identical digests across 32-bit and
//! 64-bit targets and preserving `core::hash::Hash` owned/borrowed equivalence.

use core::fmt;
use core::hash::{Hash, Hasher};

const SIP_K0_INIT: u64 = 0x736f_6d65_7073_6575;
const SIP_K1_INIT: u64 = 0x646f_7261_6e64_6f6d;
const SIP_K2_INIT: u64 = 0x6c79_6765_6e65_7261;
const SIP_K3_INIT: u64 = 0x7465_6462_7974_6573;

const SPLITMIX_GAMMA: u64 = 0x9e37_79b9_7f4a_7c15;

/// `SplitMix64` bijective finalizer with Weyl increment for seed derivation
/// and domain-separated mixing.
#[inline]
pub const fn mix64(mut input: u64) -> u64 {
    input = input.wrapping_add(SPLITMIX_GAMMA);
    input = (input ^ (input >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    input = (input ^ (input >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    input ^ (input >> 31)
}

/// Stateful `SplitMix64` generator step.
///
/// Advances `*state` by the Weyl constant and returns the mixed 64-bit word.
/// Calling `splitmix64(&mut s)` on initial `s` returns `mix64(s)`.
#[inline]
pub const fn splitmix64(state: &mut u64) -> u64 {
    let next = (*state).wrapping_add(SPLITMIX_GAMMA);
    *state = next;
    let z = (next ^ (next >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Derives the deterministic seed for construction attempt `attempt`.
///
/// Attempt `0` returns `seed` unchanged; attempts `i > 0` return
/// `seed ^ mix64(u64::from(i).wrapping_sub(1))`.
#[inline]
#[allow(clippy::cast_lossless, reason = "const fn cannot call u64::from(u32)")]
pub const fn attempt_seed(seed: u64, attempt: u32) -> u64 {
    if attempt == 0 {
        seed
    } else {
        seed ^ mix64((attempt as u64).wrapping_sub(1))
    }
}

/// Maps a 64-bit uniform hash into `0..range` without division using the upper
/// 64 bits of the 128-bit product.
#[inline]
#[allow(
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    reason = "upper 64 bits of (u64 * u64) are strictly < range"
)]
pub const fn reduce(hash: u64, range: u64) -> u64 {
    (((hash as u128) * (range as u128)) >> 64) as u64
}

/// Maps a 64-bit uniform hash into `0..range` (`usize`) without division.
#[inline]
#[allow(
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    reason = "upper 64 bits of (u64 * u32) are strictly < range <= u32::MAX"
)]
pub const fn fast_range32(hash: u64, range: u32) -> usize {
    (((hash as u128) * (range as u128)) >> 64) as u32 as usize
}

/// Precomputed initial `SipHash-1-3` state `(v0..v3)` for a fixed key.
///
/// `Debug` output is redacted so key material is not accidentally printed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SipKey {
    v0: u64,
    v1: u64,
    v2: u64,
    v3: u64,
}

impl SipKey {
    /// Derive a 64-bit `SipHash-1-3` key from a 64-bit `seed`.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        let k0 = mix64(seed);
        let k1 = mix64(k0);
        Self::from_keys(k0, k1)
    }

    /// Construct a 64-bit `SipHash-1-3` key directly from 128-bit `(k0, k1)`.
    #[inline]
    pub const fn from_keys(k0: u64, k1: u64) -> Self {
        Self {
            v0: SIP_K0_INIT ^ k0,
            v1: SIP_K1_INIT ^ k1,
            v2: SIP_K2_INIT ^ k0,
            v3: SIP_K3_INIT ^ k1,
        }
    }

    /// Derive a 128-bit `SipHash-1-3-128` key from a 64-bit `seed`.
    #[inline]
    pub const fn new_128(seed: u64) -> Self {
        let k0 = mix64(seed);
        let k1 = mix64(k0);
        Self::from_keys_128(k0, k1)
    }

    /// Construct a 128-bit `SipHash-1-3-128` key directly from `(k0, k1)`.
    #[inline]
    pub const fn from_keys_128(k0: u64, k1: u64) -> Self {
        Self {
            v0: SIP_K0_INIT ^ k0,
            v1: SIP_K1_INIT ^ k1 ^ 0xee,
            v2: SIP_K2_INIT ^ k0,
            v3: SIP_K3_INIT ^ k1,
        }
    }
}

impl fmt::Debug for SipKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SipKey").finish_non_exhaustive()
    }
}

/// Pure-`core` streaming `SipHash-1-3` hasher supporting both 64-bit and
/// 128-bit finalization.
///
/// Uses little-endian integer encoding and fixed 64-bit encoding for `usize`
/// and `isize`, preserving exact byte-stream parity and `core::hash::Hash`
/// owned/borrowed equivalence across 32-bit and 64-bit platforms.
#[derive(Clone)]
pub struct SipHasher13 {
    v0: u64,
    v1: u64,
    v2: u64,
    v3: u64,
    buf: u64,
    buf_len: usize,
    total_len: u64,
}

impl fmt::Debug for SipHasher13 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SipHasher13")
            .field("buf_len", &self.buf_len)
            .field("total_len", &self.total_len)
            .finish_non_exhaustive()
    }
}

impl SipHasher13 {
    /// Create a 64-bit `SipHash-1-3` hasher from a 64-bit seed.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self::from_key(SipKey::new(seed))
    }

    /// Create a 64-bit `SipHash-1-3` hasher directly from `(k0, k1)`.
    #[inline]
    pub const fn from_keys(k0: u64, k1: u64) -> Self {
        Self::from_key(SipKey::from_keys(k0, k1))
    }

    /// Create a `SipHash-1-3` hasher from a precomputed [`SipKey`].
    #[inline]
    pub const fn from_key(key: SipKey) -> Self {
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

    /// Finalize into a 64-bit `SipHash-1-3` digest.
    #[inline]
    pub fn finish_64(mut self) -> u64 {
        let last = self.buf | ((self.total_len & 0xff) << 56);
        self.absorb_block(last);

        self.v2 ^= 0xff;
        self.sip_round();
        self.sip_round();
        self.sip_round();
        self.v0 ^ self.v1 ^ self.v2 ^ self.v3
    }

    /// Finalize into a 128-bit `SipHash-1-3-128` digest pair `(h1, h2)`.
    ///
    /// Expects the hasher to have been initialized with [`SipKey::new_128`] or
    /// [`SipKey::from_keys_128`].
    #[inline]
    pub fn finish_128(mut self) -> (u64, u64) {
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
        self.clone().finish_64()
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

/// Compute a deterministic 64-bit `SipHash-1-3` digest for `key` under `seed`.
#[inline]
pub fn hash_key_64<Q: Hash + ?Sized>(seed: u64, key: &Q) -> u64 {
    hash_key_64_with_key(&SipKey::new(seed), key)
}

/// Compute a deterministic 64-bit `SipHash-1-3` digest for `key` using a
/// precomputed [`SipKey`].
#[inline]
pub fn hash_key_64_with_key<Q: Hash + ?Sized>(sip_key: &SipKey, key: &Q) -> u64 {
    let mut hasher = SipHasher13::from_key(*sip_key);
    key.hash(&mut hasher);
    hasher.finish_64()
}

/// Compute a deterministic 128-bit `SipHash-1-3-128` digest pair `(h1, h2)`
/// for `key` under `seed`.
#[inline]
pub fn hash_key_128<Q: Hash + ?Sized>(seed: u64, key: &Q) -> (u64, u64) {
    hash_key_128_with_key(&SipKey::new_128(seed), key)
}

/// Compute a deterministic 128-bit `SipHash-1-3-128` digest pair `(h1, h2)`
/// for `key` using a precomputed 128-bit [`SipKey`].
#[inline]
pub fn hash_key_128_with_key<Q: Hash + ?Sized>(sip_key: &SipKey, key: &Q) -> (u64, u64) {
    let mut hasher = SipHasher13::from_key(*sip_key);
    key.hash(&mut hasher);
    hasher.finish_128()
}
