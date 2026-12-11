//! Sound `u128` cardinality bounds and encoded support envelopes for integer
//! set expressions.
//!
//! Every node in an [`IntSetExpr`](super::IntSetExpr) caches an
//! [`IntSetCardinalityBounds`] interval `[lower, upper]` and an inclusive
//! encoded support [`Envelope`] `[min, max]` such that:
//!
//! `0 <= lower <= actual_cardinality <= upper <= U`
//!
//! where `U` is `2^32` for `u32` encoded words and `2^64` for `u64` encoded
//! words. Disjoint encoded support envelopes tighten the binary rules without
//! scanning leaf members.

/// Inclusive encoded support envelope `[min_word, max_word]` in `u64`
/// coordinates, or `None` when the node is proven empty.
pub(crate) type Envelope = Option<(u64, u64)>;

/// Guaranteed `u128` lower and upper cardinality bounds of an
/// [`IntSetExpr`](super::IntSetExpr).
///
/// The bounds always satisfy `0 <= lower() <= actual <= upper() <= U`, where
/// `U` is `2^32` for `u32` word codecs and `2^64` for `u64` word codecs.
/// These are mathematical invariants, not selectivity estimates.
///
/// Reading the bounds of an expression is `O(1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntSetCardinalityBounds {
    lower: u128,
    upper: u128,
}

impl IntSetCardinalityBounds {
    /// Lower bound on the exact logical cardinality (`<= actual`).
    #[inline]
    pub const fn lower(self) -> u128 {
        self.lower
    }

    /// Upper bound on the exact logical cardinality (`>= actual`).
    #[inline]
    pub const fn upper(self) -> u128 {
        self.upper
    }

    /// Exact logical cardinality when `lower() == upper()`, otherwise `None`.
    #[inline]
    pub const fn exact(self) -> Option<u128> {
        if self.lower == self.upper {
            Some(self.lower)
        } else {
            None
        }
    }

    /// Whether the bounds prove the expression is empty (`upper() == 0`).
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.upper == 0
    }

    /// Whether the bounds prove the expression has at least one member
    /// (`lower() > 0`).
    #[inline]
    pub const fn is_non_empty(self) -> bool {
        self.lower > 0
    }

    #[inline]
    pub(crate) const fn empty() -> Self {
        Self { lower: 0, upper: 0 }
    }

    #[inline]
    pub(crate) const fn exact_count(count: u64) -> Self {
        let wide = count as u128;
        Self {
            lower: wide,
            upper: wide,
        }
    }

    #[inline]
    pub(crate) const fn from_raw(lower: u128, upper: u128) -> Self {
        debug_assert!(lower <= upper);
        Self { lower, upper }
    }
}

#[inline]
pub(crate) const fn universe_cap_for_bits(bits: u32) -> u128 {
    1_u128 << bits
}

#[inline]
pub(crate) const fn word_bits<W>() -> u32 {
    if core::mem::size_of::<W>() == 4 {
        32
    } else {
        64
    }
}

#[inline]
pub(crate) const fn word_max_u64<W>() -> u64 {
    if core::mem::size_of::<W>() == 4 {
        u32::MAX as u64
    } else {
        u64::MAX
    }
}

#[inline]
pub(crate) const fn universe_cap<W>() -> u128 {
    universe_cap_for_bits(word_bits::<W>())
}

#[inline]
const fn min_u128(a: u128, b: u128) -> u128 {
    if a < b { a } else { b }
}

#[inline]
const fn max_u128(a: u128, b: u128) -> u128 {
    if a > b { a } else { b }
}

#[inline]
const fn min_u64(a: u64, b: u64) -> u64 {
    if a < b { a } else { b }
}

#[inline]
const fn max_u64(a: u64, b: u64) -> u64 {
    if a > b { a } else { b }
}

/// Number of distinct encoded codes covered by an inclusive envelope.
#[inline]
pub(crate) const fn envelope_width(env: Envelope) -> u128 {
    match env {
        None => 0,
        Some((lo, hi)) => (hi as u128) - (lo as u128) + 1,
    }
}

/// Whether two encoded envelopes cannot share any code.
#[inline]
pub(crate) const fn envelopes_disjoint(a: Envelope, b: Envelope) -> bool {
    match (a, b) {
        (Some((a_lo, a_hi)), Some((b_lo, b_hi))) => a_hi < b_lo || b_hi < a_lo,
        _ => true,
    }
}

/// Smallest inclusive envelope containing both `a` and `b`.
#[inline]
pub(crate) const fn envelope_union(a: Envelope, b: Envelope) -> Envelope {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some((a_lo, a_hi)), Some((b_lo, b_hi))) => {
            Some((min_u64(a_lo, b_lo), max_u64(a_hi, b_hi)))
        }
    }
}

/// Inclusive envelope containing the overlap of `a` and `b`, or `None` if disjoint.
#[inline]
pub(crate) const fn envelope_intersection(a: Envelope, b: Envelope) -> Envelope {
    match (a, b) {
        (Some((a_lo, a_hi)), Some((b_lo, b_hi))) => {
            let lo = max_u64(a_lo, b_lo);
            let hi = min_u64(a_hi, b_hi);
            if lo <= hi { Some((lo, hi)) } else { None }
        }
        _ => None,
    }
}

/// Whether encoded word `word` lies inside `env`.
#[inline]
pub(crate) const fn envelope_contains(env: Envelope, word: u64) -> bool {
    match env {
        Some((lo, hi)) => word >= lo && word <= hi,
        None => false,
    }
}

/// Sound union bounds and support envelope for `A | B`.
#[inline]
pub(crate) const fn combine_union(
    a: IntSetCardinalityBounds,
    ea: Envelope,
    b: IntSetCardinalityBounds,
    eb: Envelope,
    cap: u128,
) -> (IntSetCardinalityBounds, Envelope) {
    let env = envelope_union(ea, eb);
    let max_cap = min_u128(cap, envelope_width(env));
    let (lower, upper) = if envelopes_disjoint(ea, eb) {
        (
            min_u128(max_cap, a.lower + b.lower),
            min_u128(max_cap, a.upper + b.upper),
        )
    } else {
        (
            max_u128(a.lower, b.lower),
            min_u128(max_cap, a.upper + b.upper),
        )
    };
    let final_env = if upper == 0 { None } else { env };
    (IntSetCardinalityBounds::from_raw(lower, upper), final_env)
}

/// Sound intersection bounds and support envelope for `A & B`.
#[inline]
pub(crate) const fn combine_intersection(
    a: IntSetCardinalityBounds,
    ea: Envelope,
    b: IntSetCardinalityBounds,
    eb: Envelope,
    cap: u128,
) -> (IntSetCardinalityBounds, Envelope) {
    let Some(env) = envelope_intersection(ea, eb) else {
        return (IntSetCardinalityBounds::empty(), None);
    };
    let upper = min_u128(min_u128(a.upper, b.upper), envelope_width(Some(env)));
    if upper == 0 {
        return (IntSetCardinalityBounds::empty(), None);
    }
    let lower = (a.lower + b.lower).saturating_sub(cap);
    (
        IntSetCardinalityBounds::from_raw(min_u128(lower, upper), upper),
        Some(env),
    )
}

/// Sound difference bounds and support envelope for `A \ B`.
#[inline]
pub(crate) const fn combine_difference(
    a: IntSetCardinalityBounds,
    ea: Envelope,
    b: IntSetCardinalityBounds,
    eb: Envelope,
    cap: u128,
) -> (IntSetCardinalityBounds, Envelope) {
    if a.is_empty() || ea.is_none() {
        return (IntSetCardinalityBounds::empty(), None);
    }
    if b.is_empty() || envelopes_disjoint(ea, eb) {
        return (a, ea);
    }
    let lower = a.lower.saturating_sub(b.upper);
    let upper = min_u128(a.upper, cap - b.lower);
    let env = if upper == 0 { None } else { ea };
    (IntSetCardinalityBounds::from_raw(lower, upper), env)
}

/// Sound symmetric-difference (parity) bounds and support envelope for `A ^ B`.
#[inline]
pub(crate) const fn combine_parity(
    a: IntSetCardinalityBounds,
    ea: Envelope,
    b: IntSetCardinalityBounds,
    eb: Envelope,
    cap: u128,
) -> (IntSetCardinalityBounds, Envelope) {
    let env = envelope_union(ea, eb);
    let max_cap = min_u128(cap, envelope_width(env));
    let (lower, upper) = if envelopes_disjoint(ea, eb) {
        (
            min_u128(max_cap, a.lower + b.lower),
            min_u128(max_cap, a.upper + b.upper),
        )
    } else {
        let lo = max_u128(
            a.lower.saturating_sub(b.upper),
            b.lower.saturating_sub(a.upper),
        );
        let hi = min_u128(
            min_u128(max_cap, a.upper + b.upper),
            2 * cap - a.lower - b.lower,
        );
        (lo, hi)
    };
    let final_env = if upper == 0 { None } else { env };
    (IntSetCardinalityBounds::from_raw(lower, upper), final_env)
}

/// Sound bounds and support envelope for restricting `A` to inclusive encoded
/// codes `[lo, hi]`.
#[inline]
pub(crate) const fn combine_range(
    a: IntSetCardinalityBounds,
    ea: Envelope,
    lo: u64,
    hi: u64,
) -> (IntSetCardinalityBounds, Envelope) {
    if lo > hi || a.is_empty() {
        return (IntSetCardinalityBounds::empty(), None);
    }
    let Some((a_lo, a_hi)) = ea else {
        return (IntSetCardinalityBounds::empty(), None);
    };
    if a_hi < lo || hi < a_lo {
        return (IntSetCardinalityBounds::empty(), None);
    }
    if lo <= a_lo && a_hi <= hi {
        return (a, ea);
    }
    let ov_lo = max_u64(a_lo, lo);
    let ov_hi = min_u64(a_hi, hi);
    let ov_env = Some((ov_lo, ov_hi));
    let outside = ((ov_lo - a_lo) as u128) + ((a_hi - ov_hi) as u128);
    let lower = a.lower.saturating_sub(outside);
    let upper = min_u128(a.upper, envelope_width(ov_env));
    let final_env = if upper == 0 { None } else { ov_env };
    (IntSetCardinalityBounds::from_raw(lower, upper), final_env)
}

/// Convert remaining expression bounds (adjusted for consumed members,
/// remaining offset skips, and remaining window limit) into a valid Rust
/// `Iterator::size_hint`.
#[inline]
pub(crate) fn size_hint_for(
    bounds: IntSetCardinalityBounds,
    consumed: u128,
    skip_remaining: u64,
    limit_remaining: Option<usize>,
    exhausted: bool,
) -> (usize, Option<usize>) {
    if exhausted || limit_remaining == Some(0) {
        return (0, Some(0));
    }
    let skip = u128::from(skip_remaining);
    let mut rem_lo = bounds.lower.saturating_sub(consumed).saturating_sub(skip);
    let mut rem_hi = bounds.upper.saturating_sub(consumed).saturating_sub(skip);
    if let Some(limit) = limit_remaining {
        let cap = limit as u128;
        rem_lo = rem_lo.min(cap);
        rem_hi = rem_hi.min(cap);
    }
    let lo = usize::try_from(rem_lo).unwrap_or(usize::MAX);
    let hi = usize::try_from(rem_hi).ok();
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn envelope_from_mask(mask: u32) -> Envelope {
        if mask == 0 {
            None
        } else {
            let lo = u64::from(mask.trailing_zeros());
            let hi = u64::from(mask.ilog2());
            Some((lo, hi))
        }
    }

    #[test]
    fn exhaustive_small_universe_bounds_are_sound() {
        for u in 0_u32..=6 {
            let cap = u128::from(u);
            let universe_bits = 1_u32 << u;
            let intervals: Vec<IntSetCardinalityBounds> = (0..=cap)
                .flat_map(|lo| (lo..=cap).map(move |hi| IntSetCardinalityBounds::from_raw(lo, hi)))
                .collect();
            for a in 0..universe_bits {
                let na = u128::from(a.count_ones());
                let ea = envelope_from_mask(a);
                let enc_a: Vec<_> = intervals
                    .iter()
                    .copied()
                    .filter(|b| b.lower() <= na && na <= b.upper())
                    .collect();
                for b in 0..universe_bits {
                    let nb = u128::from(b.count_ones());
                    let eb = envelope_from_mask(b);
                    let enc_b: Vec<_> = intervals
                        .iter()
                        .copied()
                        .filter(|x| x.lower() <= nb && nb <= x.upper())
                        .collect();
                    let actual_union = u128::from((a | b).count_ones());
                    let actual_inter = u128::from((a & b).count_ones());
                    let actual_diff = u128::from((a & !b).count_ones());
                    let actual_sym = u128::from((a ^ b).count_ones());
                    for &ba in &enc_a {
                        for &bb in &enc_b {
                            let (u_b, _) = combine_union(ba, ea, bb, eb, cap);
                            assert!(u_b.lower() <= actual_union && actual_union <= u_b.upper());
                            let (i_b, _) = combine_intersection(ba, ea, bb, eb, cap);
                            assert!(i_b.lower() <= actual_inter && actual_inter <= i_b.upper());
                            let (d_b, _) = combine_difference(ba, ea, bb, eb, cap);
                            assert!(d_b.lower() <= actual_diff && actual_diff <= d_b.upper());
                            let (x_b, _) = combine_parity(ba, ea, bb, eb, cap);
                            assert!(x_b.lower() <= actual_sym && actual_sym <= x_b.upper());
                        }
                    }
                }
                // Check combine_range over all subranges of 0..u.
                for lo in 0..u {
                    for hi in lo..u {
                        let range_mask = ((1_u32 << (hi - lo + 1)) - 1) << lo;
                        let actual = u128::from((a & range_mask).count_ones());
                        for &ba in &enc_a {
                            let (rb, _) = combine_range(ba, ea, u64::from(lo), u64::from(hi));
                            assert!(rb.lower() <= actual && actual <= rb.upper());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wide_universe_bounds_avoid_overflow_at_u32_and_u64_caps() {
        for bits in [32_u32, 64_u32] {
            let cap = universe_cap_for_bits(bits);
            let max_word = if bits == 32 {
                u64::from(u32::MAX)
            } else {
                u64::MAX
            };
            let full_env = Some((0, max_word));
            let half = cap / 2;
            let points = [0, 1, half - 1, half, half + 1, cap - 1, cap];
            for &la in &points {
                for &ua in &points {
                    if la > ua {
                        continue;
                    }
                    let ba = IntSetCardinalityBounds::from_raw(la, ua);
                    for &lb in &points {
                        for &ub in &points {
                            if lb > ub {
                                continue;
                            }
                            let bb = IntSetCardinalityBounds::from_raw(lb, ub);
                            let (u_b, _) = combine_union(ba, full_env, bb, full_env, cap);
                            let (i_b, _) = combine_intersection(ba, full_env, bb, full_env, cap);
                            let (d_b, _) = combine_difference(ba, full_env, bb, full_env, cap);
                            let (x_b, _) = combine_parity(ba, full_env, bb, full_env, cap);
                            for b in [u_b, i_b, d_b, x_b] {
                                assert!(b.lower() <= b.upper());
                                assert!(b.upper() <= cap);
                            }
                        }
                    }
                }
            }
            // Disjoint halves union to exact 2^64 (or 2^32)!
            let mid = max_word / 2;
            let left_b = IntSetCardinalityBounds::from_raw(half, half);
            let right_b = IntSetCardinalityBounds::from_raw(half, half);
            let (full_u, _) = combine_union(
                left_b,
                Some((0, mid)),
                right_b,
                Some((mid + 1, max_word)),
                cap,
            );
            assert_eq!(full_u.exact(), Some(cap));
            assert!(full_u.is_non_empty());
            assert!(!full_u.is_empty());
        }
    }

    #[test]
    fn size_hint_clamps_wide_counts_and_respects_exhaustion() {
        let cap = universe_cap_for_bits(64);
        let full = IntSetCardinalityBounds::from_raw(cap, cap);
        assert_eq!(size_hint_for(full, 0, 0, None, false), (usize::MAX, None));
        assert_eq!(size_hint_for(full, 0, 0, Some(10), false), (10, Some(10)));
        assert_eq!(size_hint_for(full, 0, 0, Some(0), false), (0, Some(0)));
        assert_eq!(size_hint_for(full, 0, 0, None, true), (0, Some(0)));

        let bounded = IntSetCardinalityBounds::from_raw(5, 12);
        assert_eq!(size_hint_for(bounded, 2, 1, Some(5), false), (2, Some(5)));
        assert_eq!(size_hint_for(bounded, 5, 0, None, false), (0, Some(7)));
    }
}
