//! Shared 16-bit chunk container layout constants for integer storage profiles.

#![allow(
    dead_code,
    reason = "shared 16-bit chunk constants are consumed across integer storage profiles"
)]

/// Number of low bits addressed inside a single 2^16 chunk container.
pub(crate) const LOW_BITS: u32 = 16;

/// Alias of [`LOW_BITS`] naming chunk bit width.
pub(crate) const CHUNK_BITS: u32 = LOW_BITS;

/// Total distinct low-part values in one chunk (`65_536`).
pub(crate) const SPAN: u32 = 1 << LOW_BITS;

/// Total distinct low-part values in one chunk as `usize` (`65_536`).
pub(crate) const CHUNK_LEN: usize = SPAN as usize;

/// Maximum cardinality of a sorted array container (`4_096`).
pub(crate) const ARRAY_MAX: usize = 4096;

/// Alias of [`ARRAY_MAX`] naming the array-to-bitmap promotion length.
pub(crate) const ARRAY_MAX_LEN: usize = ARRAY_MAX;

/// Number of 64-bit words in a full chunk bitmap (`1_024`, i.e., 8 KiB).
pub(crate) const WORDS: usize = CHUNK_LEN / 64;

/// Alias of [`WORDS`] naming bitmap word count.
pub(crate) const BITMAP_WORDS: usize = WORDS;

const _: () = {
    assert!(CHUNK_BITS == 16);
    assert!(CHUNK_LEN == 65_536);
    assert!(ARRAY_MAX_LEN == 4_096);
    assert!(BITMAP_WORDS == 1_024);
    assert!(BITMAP_WORDS * 64 == CHUNK_LEN);
};
