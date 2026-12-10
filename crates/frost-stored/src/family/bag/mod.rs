//! Bag (multiset) families: a key maps to a multiplicity of at least one.
//!
//! | Sub-category | Mutable | Frozen |
//! |---|---|---|
//! | Ordered bag | [`MutableOrderedBag`] | [`FrozenOrderedBag`] |
//! | Hash bag (`std`) | `MutableHashBag` | `FrozenHashBag` |
//!
//! Contract, shared by the four types:
//!
//! * A multiplicity and the total over all keys are `u64`. A key with
//!   multiplicity zero is absent.
//! * Construction from `(key, count)` pairs sums the counts of equivalent
//!   keys, keeps the first key representative, and omits zero sums.
//! * The five binary operations combine multiplicities pointwise:
//!   `sum` (`a + b`), `max_union` (`max(a, b)`), `intersection`
//!   (`min(a, b)`), `difference` (`a - b`, saturating at zero), and
//!   `absolute_difference` (`|a - b|`). A key present in both operands keeps
//!   the left representative.
//! * A multiplicity or a total that exceeds `u64::MAX` is refused with
//!   [`BagCountOverflow`] in every build profile; no count wraps or
//!   saturates. A borrowed operation leaves both operands unchanged. A
//!   consuming constructor returns its input unchanged, in its original
//!   order, including its zero-count entries.

#[cfg(feature = "std")]
mod hash;
mod ordered;

pub use frost_core::bag::BagCountOverflow;

#[cfg(feature = "std")]
pub use hash::{FrozenHashBag, HashBagIntoIter, HashBagIter, MutableHashBag};
pub use ordered::{
    FrozenOrderedBag, MutableOrderedBag, MutableOrderedBagIter, OrderedBagIntoIter, OrderedBagIter,
};

/// The five pointwise multiplicity operations.
#[derive(Clone, Copy)]
pub(crate) enum Op {
    Sum,
    MaxUnion,
    Intersection,
    Difference,
    AbsoluteDifference,
}

impl Op {
    /// Result multiplicity for a left multiplicity `a` and a right
    /// multiplicity `b`, where zero means absent.
    #[inline]
    pub(crate) fn apply(self, a: u64, b: u64) -> Result<u64, BagCountOverflow> {
        match self {
            Self::Sum => a.checked_add(b).ok_or(BagCountOverflow),
            Self::MaxUnion => Ok(a.max(b)),
            Self::Intersection => Ok(a.min(b)),
            Self::Difference => Ok(a.saturating_sub(b)),
            Self::AbsoluteDifference => Ok(a.abs_diff(b)),
        }
    }

    /// Whether a key present only in the right operand can be in the result.
    #[inline]
    pub(crate) const fn keeps_right_only(self) -> bool {
        matches!(self, Self::Sum | Self::MaxUnion | Self::AbsoluteDifference)
    }
}

/// `total + count`, refused on overflow.
#[inline]
pub(crate) fn add_total(total: u64, count: u64) -> Result<u64, BagCountOverflow> {
    total.checked_add(count).ok_or(BagCountOverflow)
}

/// Sum of every count of a construction input, plus whether any input count
/// was zero.
///
/// The total of a bag is the sum of its input counts, and each multiplicity
/// is at most that total. This one checked pass therefore finds every
/// per-key and aggregate overflow before any entry moves or drops, and lets
/// callers skip a zero-pruning pass when every input count is nonzero.
pub(crate) fn checked_total_and_zeros<K>(
    input: &[(K, u64)],
) -> Result<(u64, bool), BagCountOverflow> {
    let mut total = 0_u64;
    let mut has_zero = false;
    for &(_, count) in input {
        has_zero |= count == 0;
        total = add_total(total, count)?;
    }
    Ok((total, has_zero))
}
