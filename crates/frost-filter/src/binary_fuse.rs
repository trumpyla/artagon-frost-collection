//! Frozen 3-wise binary fuse filters (`FrozenBinaryFuse8<K>`,
//! `FrozenBinaryFuse16<K>`).
//!
//! A binary fuse filter is a 3-wise XOR filter whose slots form `s + 2`
//! segments of a power-of-two length `L`. A digest selects a start segment `i`
//! in `0..s` and one slot in each of segments `i`, `i + 1` and `i + 2`. The
//! narrow spatial coupling lets peeling succeed at about `1.125` to `1.18`
//! slots per key instead of the `1.23` of the classic XOR layout. Sizing
//! follows Graf and Lemire, "Binary Fuse Filters: Fast and Smaller Than Xor
//! Filters" (2022), for arity `3`:
//!
//! - `L = 2^min(18, floor(ln(m) / ln(3.33) + 2.25))`;
//! - capacity `round(m * max(1.125, 0.875 + 0.25 * ln(10^6) / ln(m)))`, and
//!   `0` for `m <= 1`;
//! - `s = max(1, ceil(capacity / L) - 2)` and `(s + 2) * L` slots.
//!
//! The crate is `no_std`, so the natural logarithm is a local deterministic
//! series evaluation.

use core::f64::consts::LN_2;

use crate::policy::{FilterError, FilterPolicy};
use crate::xor::{Layout, peeling_filter, reduce};

/// Number of slots per key digest.
const ARITY: usize = 3;

/// Largest segment length exponent (`2^18` slots).
const MAX_SEGMENT_EXPONENT: u32 = 18;

/// Layout of a 3-wise binary fuse filter.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FuseLayout {
    segment_length: usize,
    /// `segment_count * segment_length`: the range of the first slot.
    segment_count_length: usize,
    array_len: usize,
}

impl Layout for FuseLayout {
    fn plan(distinct: usize) -> Option<Self> {
        let segment_length = 1_usize << segment_exponent(distinct);
        let capacity = if distinct <= 1 {
            0
        } else {
            capacity(distinct)?
        };
        let segment_count = capacity
            .div_ceil(segment_length)
            .saturating_sub(ARITY - 1)
            .max(1);
        let segment_count_length = segment_count.checked_mul(segment_length)?;
        let array_len = segment_count
            .checked_add(ARITY - 1)?
            .checked_mul(segment_length)?;
        Some(Self {
            segment_length,
            segment_count_length,
            array_len,
        })
    }

    #[inline]
    fn array_len(&self) -> usize {
        self.array_len
    }

    #[inline]
    fn positions(&self, hash: u64) -> [usize; 3] {
        let mask = self.segment_length - 1;
        let first = reduce(hash, self.segment_count_length);
        let second = first + self.segment_length;
        let third = second + self.segment_length;
        // Segments are aligned powers of two, so XOR with an offset below the
        // segment length stays inside the segment.
        [
            first,
            second ^ (low_word(hash >> 18) & mask),
            third ^ (low_word(hash) & mask),
        ]
    }
}

/// Low bits of `word` as `usize`. Callers mask the result below the segment
/// length, so truncation on 32-bit targets is intended.
#[inline]
#[expect(
    clippy::cast_possible_truncation,
    reason = "callers mask the result below the segment length"
)]
fn low_word(word: u64) -> usize {
    word as usize
}

/// `floor(ln(m) / ln(3.33) + 2.25)`, clamped to [`MAX_SEGMENT_EXPONENT`].
fn segment_exponent(distinct: usize) -> u32 {
    let target = ln(to_f64(distinct)) / ln(3.33) + 2.25;
    let mut exponent = 0_u32;
    while exponent < MAX_SEGMENT_EXPONENT && f64::from(exponent + 1) <= target {
        exponent += 1;
    }
    exponent
}

/// `round(m * max(1.125, 0.875 + 0.25 * ln(10^6) / ln(m)))` for `m >= 2`, or
/// `None` when the product is not finite.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the operand is finite and positive; a saturated result fails the checked layout"
)]
fn capacity(distinct: usize) -> Option<usize> {
    let size = to_f64(distinct);
    let factor = (0.875 + 0.25 * ln(1_000_000.0) / ln(size)).max(1.125);
    let scaled = size * factor + 0.5;
    scaled.is_finite().then_some(scaled as usize)
}

#[inline]
#[expect(
    clippy::cast_precision_loss,
    reason = "layout sizing tolerates rounding above 2^53"
)]
fn to_f64(value: usize) -> f64 {
    value as f64
}

/// Natural logarithm of a finite `x >= 1` with only `core` arithmetic.
///
/// Splits `x = mantissa * 2^exponent` with `mantissa` in `[1, 2)` and sums
/// `ln(mantissa) = 2 * atanh(z)`, `z = (mantissa - 1) / (mantissa + 1) < 1/3`.
/// Twenty-four odd terms leave a truncation error below `3^-48`.
fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let biased = u32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    let exponent = f64::from(biased) - 1023.0;
    let mantissa = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | 0x3ff0_0000_0000_0000);
    let z = (mantissa - 1.0) / (mantissa + 1.0);
    let z_squared = z * z;
    let mut term = z;
    let mut denominator = 1.0;
    let mut sum = 0.0;
    for _ in 0..24 {
        sum += term / denominator;
        term *= z_squared;
        denominator += 2.0;
    }
    exponent * LN_2 + 2.0 * sum
}

peeling_filter! {
    /// Frozen 3-wise binary fuse filter with 8-bit fingerprints (about `9.0`
    /// to `9.5` bits per key for large inputs, false-positive bound near
    /// `2^-8`).
    ///
    /// The filter answers "maybe present" or "definitely absent" with zero
    /// false negatives for its build keys. It stores no key. Queries borrow:
    /// a `FrozenBinaryFuse8<String>` accepts `&str`, and a
    /// `FrozenBinaryFuse8<Vec<u8>>` accepts `&[u8]`, with no allocation.
    ///
    /// ```
    /// use frost_core::read::MayContain;
    /// use frost_filter::FrozenBinaryFuse8;
    ///
    /// let keys: Vec<String> = ["alice", "bob", "carol"].map(String::from).to_vec();
    /// let filter = FrozenBinaryFuse8::try_from_keys(keys).expect("build");
    /// assert!(filter.may_contain("alice"));
    /// assert_eq!(filter.exact_len(), 3);
    ///
    /// // A positive answer is only "maybe": confirm it in an exact store.
    /// let exact = ["alice", "bob", "carol"];
    /// let allowed = |name: &str| filter.may_contain(name) && exact.contains(&name);
    /// assert!(allowed("bob"));
    /// assert!(!allowed("mallory"));
    /// ```
    FrozenBinaryFuse8, u8, FuseLayout, "8"
}

peeling_filter! {
    /// Frozen 3-wise binary fuse filter with 16-bit fingerprints (about `18`
    /// to `19` bits per key for large inputs, false-positive bound near
    /// `2^-16`).
    ///
    /// The filter answers "maybe present" or "definitely absent" with zero
    /// false negatives for its build keys. It stores no key. Queries borrow:
    /// a `FrozenBinaryFuse16<String>` accepts `&str`, and a
    /// `FrozenBinaryFuse16<Vec<u8>>` accepts `&[u8]`, with no allocation.
    ///
    /// ```
    /// use frost_core::read::MayContain;
    /// use frost_filter::{FilterPolicy, FrozenBinaryFuse16};
    ///
    /// let keys: Vec<u64> = (0..10_000).map(|key| key * 7).collect();
    /// let policy = FilterPolicy::new().with_seed(0x5eed);
    /// let filter = FrozenBinaryFuse16::try_from_keys_with_policy(keys, policy).expect("build");
    /// assert!((0..10_000_u64).all(|key| filter.may_contain(&(key * 7))));
    /// assert!(filter.false_positive_bound() < 0.0001);
    /// ```
    FrozenBinaryFuse16, u16, FuseLayout, "16"
}
