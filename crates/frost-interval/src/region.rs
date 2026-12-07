//! Region algebra traits and carriers re-exported from [`frost_domain`], plus
//! interval-set region implementations and cyclic-interval set conversions.

use crate::set::FrozenIntervalSet;
use frost_domain::{CyclicDomain, ExtensionalDomain, IntervalKey, WordCodec};

pub use frost_domain::region::{
    BooleanRegion, Convex, CyclicInterval, DownSet, FiniteSet, LatticeInterval, ProductRegion,
    Region, UpSet,
};

impl<V: IntervalKey + ExtensionalDomain> Region for FrozenIntervalSet<V> {
    type Value = V;

    #[inline]
    fn empty() -> Self {
        Self::empty()
    }

    #[inline]
    fn all() -> Self {
        Self::all()
    }

    #[inline]
    fn is_empty(&self) -> bool {
        Self::is_empty(self)
    }

    #[inline]
    fn is_all(&self) -> bool {
        Self::is_all(self)
    }

    #[inline]
    fn contains(&self, v: &V) -> bool {
        Self::contains(self, v)
    }

    #[inline]
    fn is_superset(&self, other: &Self) -> bool {
        Self::is_superset(self, other)
    }

    #[inline]
    fn intersection(&self, other: &Self) -> Self {
        Self::intersection(self, other)
    }

    #[inline]
    fn is_disjoint(&self, other: &Self) -> bool {
        Self::is_disjoint(self, other)
    }
}

impl<V: IntervalKey + ExtensionalDomain> BooleanRegion for FrozenIntervalSet<V> {
    #[inline]
    fn union(&self, other: &Self) -> Self {
        Self::union(self, other)
    }

    #[inline]
    fn difference(&self, other: &Self) -> Self {
        Self::difference(self, other)
    }

    #[inline]
    fn symmetric_difference(&self, other: &Self) -> Self {
        Self::symmetric_difference(self, other)
    }

    #[inline]
    fn complement(&self) -> Self {
        Self::complement(self)
    }
}

/// Extension methods lifting [`CyclicInterval`] arcs into [`FrozenIntervalSet`].
pub trait CyclicIntervalExt<V: CyclicDomain + WordCodec> {
    /// Materializes this cyclic arc as a disjoint interval set of at most two runs.
    fn to_set(&self) -> FrozenIntervalSet<V>;

    /// Intersects two cyclic arcs into a [`FrozenIntervalSet`] (up to two disjoint arcs).
    fn intersection(&self, other: &Self) -> FrozenIntervalSet<V>;
}

impl<V: CyclicDomain + WordCodec> CyclicIntervalExt<V> for CyclicInterval<V> {
    #[inline]
    fn to_set(&self) -> FrozenIntervalSet<V> {
        let [head, tail] = self.linear_intervals();
        FrozenIntervalSet::from_intervals([head.clone(), tail.clone()])
    }

    #[inline]
    fn intersection(&self, other: &Self) -> FrozenIntervalSet<V> {
        self.to_set().intersection(&other.to_set())
    }
}
