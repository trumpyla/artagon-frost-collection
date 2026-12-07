//! Dedekind-style cuts on a totally ordered domain.
//!
//! Order: `Bottom < Below(v) < Above(v) < Below(w) < ... < Top` for `v < w`.
//! Every value `v` occupies the unit gap between `Below(v)` and `Above(v)`.

use crate::traits::{Density, DensityFor, LowerEnd, OrderedDomain, UpperEnd};
use core::cmp::Ordering;

/// A position between values of a totally ordered domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cut<T> {
    /// Below every value of the domain (`-infinity`).
    Bottom,
    /// Immediately below `T`: `T` lies above this cut.
    Below(T),
    /// Immediately above `T`: `T` lies below this cut.
    Above(T),
    /// Above every value of the domain (`+infinity`).
    Top,
}

impl<T: Ord> Ord for Cut<T> {
    // Manual impl: derived `Ord` would order discriminants and place every
    // `Below(_)` before every `Above(_)`.
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        use Cut::{Above, Below, Bottom, Top};
        match (self, other) {
            (Bottom, Bottom) | (Top, Top) => Ordering::Equal,
            (Bottom, _) | (_, Top) => Ordering::Less,
            (_, Bottom) | (Top, _) => Ordering::Greater,
            (Below(a), Below(b)) | (Above(a), Above(b)) => a.cmp(b),
            (Below(a), Above(b)) => a.cmp(b).then(Ordering::Less),
            (Above(a), Below(b)) => a.cmp(b).then(Ordering::Greater),
        }
    }
}

impl<T: Ord> PartialOrd for Cut<T> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T: Ord> Cut<T> {
    /// Returns `true` iff `self <= Cut::Below(x)` without cloning `x`.
    #[inline]
    pub fn le_below(&self, x: &T) -> bool {
        match self {
            Self::Bottom => true,
            Self::Below(a) => a <= x,
            Self::Above(a) => a < x,
            Self::Top => false,
        }
    }

    /// Returns `true` iff `Cut::Above(x) <= self` without cloning `x`.
    #[inline]
    pub fn ge_above(&self, x: &T) -> bool {
        match self {
            Self::Bottom => false,
            Self::Below(a) => x < a,
            Self::Above(a) => x <= a,
            Self::Top => true,
        }
    }
}

impl<V: OrderedDomain> Cut<V> {
    /// Normalizes a cut into canonical form for `V` (`[IV-CANON]`).
    ///
    /// 1. `Below(v)` becomes `Bottom` when `v` is the declared least value
    ///    (`LowerEnd::is_least`) or is minimal on a `Discrete` topology
    ///    (`DensityFor::is_minimal`, i.e., `v.pred().is_none()`), preserving
    ///    minimal-element canonicalization even on `!LowerBounded` discrete
    ///    carriers.
    /// 2. `Above(v)` where `v` is the declared greatest value becomes `Top`.
    /// 3. On zero-side-bit topologies (`Discrete` and `Covered`), any remaining
    ///    `Above(v)` maps to `Below(next)` when `upper_cover(&v) == Some(next)`
    ///    and to **`Top`** when `upper_cover(&v) == None` — preserving maximal
    ///    elements even on `!UpperBounded` discrete/covered carriers.
    #[inline]
    #[must_use]
    pub fn canonicalize(self) -> Self {
        let out = match self {
            Self::Bottom => Self::Bottom,
            Self::Top => Self::Top,
            Self::Below(v) => {
                if <V::Lower as LowerEnd<V>>::is_least(&v)
                    || <V::Density as DensityFor<V>>::is_minimal(&v)
                {
                    Self::Bottom
                } else {
                    Self::Below(v)
                }
            }
            Self::Above(v) => {
                if <V::Upper as UpperEnd<V>>::is_greatest(&v) {
                    Self::Top
                } else if !<V::Density as Density>::USES_SIDE_BITS {
                    match <V::Density as DensityFor<V>>::upper_cover(&v) {
                        Some(next) => Self::Below(next),
                        None => Self::Top,
                    }
                } else {
                    Self::Above(v)
                }
            }
        };
        debug_assert!(
            <V::Density as Density>::USES_SIDE_BITS || !matches!(out, Self::Above(_)),
            "zero-side-bit topology must never retain Cut::Above after canonicalize"
        );
        out
    }
}
