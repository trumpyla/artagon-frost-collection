//! Region algebra traits and carriers re-exported from [`frost_domain`], plus
//! interval-backed cyclic sets, products, and runtime universes.

use alloc::vec::Vec;
use core::fmt;
use frost_core::{__private::sealed, SnapshotValue};
use frost_domain::{
    Cut, CyclicDomain, ExtensionalDomain, Interval, IntervalKey, IntoInterval, WordCodec,
};

#[cfg(not(target_has_atomic = "ptr"))]
use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
use alloc::sync::Arc as Shared;

use crate::map::{DisjointError, FrozenIntervalMap};
use crate::set::FrozenIntervalSet;

pub use frost_domain::region::{
    BooleanRegion, Convex, CyclicInterval, DownSet, FiniteSet, LatticeInterval, ProductRegion,
    Region, UpSet,
};
pub use frost_domain::{OutOfUniverse, ScopeCarrier, ScopeId, Scoped};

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

/// An immutable subset of a cyclic domain, stored as canonical linear runs.
///
/// The runs at the two ends of the linear order form one arc if they meet
/// across the cycle seam.
#[derive(Clone, Debug)]
pub struct CyclicSet<V: CyclicDomain + WordCodec>(FrozenIntervalSet<V>);

impl<V: CyclicDomain + WordCodec> CyclicSet<V> {
    /// Builds from arcs in any order, merging overlapping or adjacent arcs.
    pub fn from_arcs(arcs: impl IntoIterator<Item = CyclicInterval<V>>) -> Self {
        Self(FrozenIntervalSet::from_intervals(
            arcs.into_iter().flat_map(|arc| {
                let [head, tail] = arc.linear_intervals();
                [head.clone(), tail.clone()]
            }),
        ))
    }

    /// Returns the disjoint maximal arcs. A wrapping arc, if present, comes last.
    pub fn arcs(&self) -> Vec<CyclicInterval<V>> {
        if self.0.is_all() {
            return alloc::vec![CyclicInterval::full()];
        }
        let spans = self.0.intervals();
        let mut spans = spans.into_iter();
        let wrapping = if let [first, .., last] = spans.as_slice()
            && *first.lo() == Cut::Bottom
            && *last.hi() == Cut::Top
        {
            // The complement also represents a wrap around a single excluded point.
            spans.next().zip(spans.next_back()).map(|(first, last)| {
                arc_from_cuts(first.into_cuts().1, last.into_cuts().0).complement()
            })
        } else {
            None
        };
        spans
            .map(|span| {
                let (lo, hi) = span.into_cuts();
                arc_from_cuts(lo, hi)
            })
            .chain(wrapping)
            .collect()
    }
}

fn arc_from_cuts<V: CyclicDomain>(lo: Cut<V>, hi: Cut<V>) -> CyclicInterval<V> {
    let lo = match lo {
        Cut::Bottom => Cut::Below(V::least()),
        lo => lo,
    };
    let hi = match hi {
        Cut::Top => Cut::Above(V::greatest()),
        hi => hi,
    };
    match (lo, hi) {
        (Cut::Below(a), Cut::Above(b)) => CyclicInterval::closed(a, b),
        (Cut::Below(a), Cut::Below(b)) => CyclicInterval::closed_open(a, b),
        (Cut::Above(a), Cut::Above(b)) => CyclicInterval::open_closed(a, b),
        (Cut::Above(a), Cut::Below(b)) => CyclicInterval::open(a, b),
        _ => unreachable!("a nonempty linear run has a lower and an upper endpoint"),
    }
}

impl<V: CyclicDomain + WordCodec> From<CyclicInterval<V>> for CyclicSet<V> {
    fn from(arc: CyclicInterval<V>) -> Self {
        Self::from_arcs([arc])
    }
}

impl<V: CyclicDomain + WordCodec> FromIterator<CyclicInterval<V>> for CyclicSet<V> {
    fn from_iter<I: IntoIterator<Item = CyclicInterval<V>>>(arcs: I) -> Self {
        Self::from_arcs(arcs)
    }
}

impl<V: CyclicDomain + WordCodec + ExtensionalDomain> PartialEq for CyclicSet<V> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<V: CyclicDomain + WordCodec + ExtensionalDomain> Eq for CyclicSet<V> {}

impl<V: CyclicDomain + WordCodec> frost_core::read::SetContains<V> for CyclicSet<V> {
    fn contains(&self, query: &V) -> bool {
        self.0.contains(query)
    }
}

impl<V: CyclicDomain + WordCodec> frost_core::read::BatchContains<V> for CyclicSet<V> {}

impl<V: CyclicDomain + WordCodec + ExtensionalDomain> Region for CyclicSet<V> {
    type Value = V;

    fn empty() -> Self {
        Self(FrozenIntervalSet::empty())
    }

    fn all() -> Self {
        Self(FrozenIntervalSet::all())
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn is_all(&self) -> bool {
        self.0.is_all()
    }

    fn contains(&self, value: &V) -> bool {
        self.0.contains(value)
    }

    fn is_superset(&self, other: &Self) -> bool {
        self.0.is_superset(&other.0)
    }

    fn intersection(&self, other: &Self) -> Self {
        Self(self.0.intersection(&other.0))
    }

    fn is_disjoint(&self, other: &Self) -> bool {
        self.0.is_disjoint(&other.0)
    }
}

impl<V: CyclicDomain + WordCodec + ExtensionalDomain> BooleanRegion for CyclicSet<V> {
    fn union(&self, other: &Self) -> Self {
        Self(self.0.union(&other.0))
    }

    fn difference(&self, other: &Self) -> Self {
        Self(self.0.difference(&other.0))
    }

    fn symmetric_difference(&self, other: &Self) -> Self {
        Self(self.0.symmetric_difference(&other.0))
    }

    fn complement(&self) -> Self {
        Self(self.0.complement())
    }
}

impl<V: CyclicDomain + WordCodec> sealed::SnapshotValue for CyclicSet<V> {}
impl<V: CyclicDomain + WordCodec> SnapshotValue for CyclicSet<V> {}

/// Emptiness check for a product fiber, including fibers that cannot be cloned.
///
/// For fibers implementing [`Region`], this uses [`Region::is_empty`].
pub trait ProductFiber {
    /// Returns whether this fiber contributes no members to the product.
    fn is_empty_fiber(&self) -> bool;
}

impl<R: Region> ProductFiber for R {
    fn is_empty_fiber(&self) -> bool {
        self.is_empty()
    }
}

/// Immutable product region stored as an interval map of nonempty fibers.
///
/// Each fiber describes the second coordinates for the first coordinates in its
/// interval. Adjacent equal fibers coalesce, retaining the left representative.
///
/// A product is a snapshot only when its fibers are snapshots.
///
/// ```compile_fail,E0277
/// use frost_core::SnapshotValue;
/// use frost_interval::{ProductSet, RawIntervalMap};
/// fn snapshot<T: SnapshotValue>() {}
/// snapshot::<ProductSet<u8, RawIntervalMap<u8, bool>>>();
/// ```
pub struct ProductSet<V: IntervalKey, R> {
    fibers: FrozenIntervalMap<V, R>,
}

impl<V: IntervalKey, R: Clone> Clone for ProductSet<V, R> {
    fn clone(&self) -> Self {
        Self {
            fibers: self.fibers.clone(),
        }
    }
}

impl<V: IntervalKey + ExtensionalDomain, R: PartialEq> PartialEq for ProductSet<V, R> {
    fn eq(&self, other: &Self) -> bool {
        self.fibers == other.fibers
    }
}

impl<V: IntervalKey + ExtensionalDomain, R: Eq> Eq for ProductSet<V, R> {}

impl<V: IntervalKey + fmt::Debug, R: fmt::Debug> fmt::Debug for ProductSet<V, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.entries()).finish()
    }
}

impl<V: IntervalKey, R> ProductSet<V, R> {
    /// Constructs an empty product.
    pub fn empty() -> Self {
        Self {
            fibers: FrozenIntervalMap::empty(),
        }
    }

    /// Returns whether there are no occupied fibers.
    pub fn is_empty(&self) -> bool {
        self.fibers.is_empty()
    }

    /// Borrows the nonempty fiber for a first coordinate, if present.
    pub fn fiber(&self, value: &V) -> Option<&R> {
        self.fibers.get(value)
    }

    /// Iterates the disjoint runs and their nonempty fibers in ascending order.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = (Interval<V>, &R)> + '_ {
        self.fibers.entries()
    }
}

impl<V: IntervalKey, R: ProductFiber + Eq> ProductSet<V, R> {
    /// Builds from disjoint intervals, omitting empty intervals and fibers.
    ///
    /// # Errors
    /// If two retained intervals overlap, returns all entries in input order
    /// with the overlap witness. No payload is cloned or dropped on rejection.
    #[expect(
        clippy::missing_panics_doc,
        reason = "every occupied index-map run consumes its own slot exactly once"
    )]
    pub fn try_from_disjoint(entries: Vec<(Interval<V>, R)>) -> Result<Self, DisjointError<V, R>> {
        // Validate a map of indices before taking ownership of any individual fiber.
        let kept: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(index, (span, fiber))| {
                (!span.is_empty() && !fiber.is_empty_fiber()).then_some(index)
            })
            .collect();
        let index_map = match FrozenIntervalMap::try_from_disjoint(
            kept.iter()
                .enumerate()
                .map(|(slot, &index)| (entries[index].0.clone(), slot))
                .collect(),
        ) {
            Ok(map) => map,
            Err(rejected) => return Err(frost_core::__private::rejected(entries, rejected.error)),
        };

        let mut kept = kept.into_iter().peekable();
        let mut fibers: Vec<_> = entries
            .into_iter()
            .enumerate()
            .filter_map(|(index, (_, fiber))| kept.next_if_eq(&index).map(|_| Some(fiber)))
            .collect();
        // Every slot labels exactly one run. Mapping to payloads coalesces equal neighbors.
        let fibers =
            index_map.map_values(|&slot| fibers[slot].take().expect("one run per fiber slot"));
        Ok(Self { fibers })
    }
}

impl<V: IntervalKey, R: Region + Eq> ProductSet<V, R> {
    /// Builds from intervals, omitting empty fibers. Where retained entries
    /// overlap, the later entry supplies the fiber.
    pub fn from_entries<I, S>(entries: I) -> Self
    where
        I: IntoIterator<Item = (S, R)>,
        S: IntoInterval<V>,
    {
        Self {
            fibers: FrozenIntervalMap::from_entries(
                entries.into_iter().filter(|(_, fiber)| !fiber.is_empty()),
            ),
        }
    }

    fn combine(
        &self,
        other: &Self,
        mut f: impl FnMut(Option<&R>, Option<&R>) -> Option<R>,
    ) -> Self {
        Self {
            fibers: self.fibers.lift_with(&other.fibers, |a, b| {
                f(a, b).filter(|fiber| !fiber.is_empty())
            }),
        }
    }
}

impl<V: IntervalKey, R: Region> frost_core::read::SetContains<(V, R::Value)> for ProductSet<V, R> {
    fn contains(&self, (key, value): &(V, R::Value)) -> bool {
        self.fiber(key).is_some_and(|fiber| fiber.contains(value))
    }
}

impl<V: IntervalKey, R: Region> frost_core::read::BatchContains<(V, R::Value)>
    for ProductSet<V, R>
{
}

impl<V: IntervalKey + ExtensionalDomain, R: Region + Eq> Region for ProductSet<V, R> {
    type Value = (V, R::Value);

    fn empty() -> Self {
        Self::empty()
    }

    fn all() -> Self {
        Self::from_entries([(Interval::all(), R::all())])
    }

    fn is_empty(&self) -> bool {
        Self::is_empty(self)
    }

    fn is_all(&self) -> bool {
        if self.is_empty() {
            return R::all().is_empty();
        }
        self.fibers
            .segment_values()
            .all(|slot| slot.is_some_and(Region::is_all))
    }

    fn contains(&self, query: &Self::Value) -> bool {
        frost_core::read::SetContains::contains(self, query)
    }

    fn is_superset(&self, other: &Self) -> bool {
        use frost_core::map_view::Aligned;
        self.fibers
            .align_with(&other.fibers, |slot| match slot {
                Aligned::Left(_) => None,
                Aligned::Right(_) => Some(()),
                Aligned::Both(left, right) => (!left.is_superset(right)).then_some(()),
            })
            .is_empty()
    }

    fn intersection(&self, other: &Self) -> Self {
        self.combine(other, |a, b| Some(a?.intersection(b?)))
    }
}

impl<V: IntervalKey + ExtensionalDomain, R: BooleanRegion + Eq> BooleanRegion for ProductSet<V, R> {
    fn union(&self, other: &Self) -> Self {
        self.combine(other, |a, b| match (a, b) {
            (Some(a), Some(b)) => Some(a.union(b)),
            _ => a.or(b).cloned(),
        })
    }

    fn difference(&self, other: &Self) -> Self {
        self.combine(other, |a, b| match b {
            Some(b) => Some(a?.difference(b)),
            None => a.cloned(),
        })
    }

    fn symmetric_difference(&self, other: &Self) -> Self {
        self.combine(other, |a, b| match (a, b) {
            (Some(a), Some(b)) => Some(a.symmetric_difference(b)),
            _ => a.or(b).cloned(),
        })
    }

    fn complement(&self) -> Self {
        self.combine(&Self::empty(), |a, _| {
            Some(a.map_or_else(R::all, BooleanRegion::complement))
        })
    }
}

impl<V: IntervalKey, R: SnapshotValue> sealed::SnapshotValue for ProductSet<V, R> {}
impl<V: IntervalKey, R: SnapshotValue> SnapshotValue for ProductSet<V, R> {}

/// Shared set of allowed values for a scoped interval set.
///
/// Cloning shares the immutable set. Equality first compares the shared
/// allocation, then compares canonical cuts. On continuum domains this is
/// equality of the stored cuts.
#[derive(Clone, Debug)]
pub struct Universe<V: IntervalKey>(Shared<FrozenIntervalSet<V>>);

impl<V: IntervalKey> sealed::SnapshotValue for Universe<V> {}
impl<V: IntervalKey> SnapshotValue for Universe<V> {}

impl<V: IntervalKey> Universe<V> {
    /// Shares an immutable set as a universe.
    pub fn new(values: FrozenIntervalSet<V>) -> Self {
        Self(Shared::new(values))
    }

    /// Borrows the set of allowed values.
    pub fn as_set(&self) -> &FrozenIntervalSet<V> {
        &self.0
    }
}

impl<V: IntervalKey + ExtensionalDomain> Universe<V> {
    /// Checks that `values` fits inside this universe before tagging it.
    ///
    /// The domain must guarantee that each nonempty canonical interval contains
    /// a value. A continuum carrier can have adjacent points with distinct cuts.
    ///
    /// ```compile_fail,E0599
    /// use frost_interval::{Continuum, FrozenIntervalSet, IntervalKey, Universe};
    /// fn check<V: IntervalKey<Density = Continuum>>(u: Universe<V>, values: FrozenIntervalSet<V>) {
    ///     let _ = u.try_scope(values);
    /// }
    /// ```
    ///
    /// # Errors
    /// Returns a nonempty interval of `values` outside this universe.
    pub fn try_scope(
        &self,
        values: FrozenIntervalSet<V>,
    ) -> Result<Scoped<FrozenIntervalSet<V>, Self>, OutOfUniverse<V>> {
        Scoped::try_in_universe(self.clone(), values)
    }
}

impl<V: IntervalKey> PartialEq for Universe<V> {
    fn eq(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.0, &other.0) || self.0.raw == other.0.raw
    }
}

impl<V: IntervalKey> Eq for Universe<V> {}
impl<V: IntervalKey> ScopeId for Universe<V> {}

impl<V: IntervalKey + ExtensionalDomain> ScopeCarrier<FrozenIntervalSet<V>> for Universe<V> {
    fn carrier(&self) -> FrozenIntervalSet<V> {
        self.as_set().clone()
    }
}

/// Checked universe construction for [`Scoped`] interval sets.
pub trait ScopedIntervalExt<V: IntervalKey + ExtensionalDomain>: Sized {
    /// Tags an interval set with its universe after checking containment.
    ///
    /// # Errors
    /// Returns the first canonical run outside the universe in ascending order.
    fn try_in_universe(
        universe: Universe<V>,
        values: FrozenIntervalSet<V>,
    ) -> Result<Self, OutOfUniverse<V>>;
}

impl<V: IntervalKey + ExtensionalDomain> ScopedIntervalExt<V>
    for Scoped<FrozenIntervalSet<V>, Universe<V>>
{
    fn try_in_universe(
        universe: Universe<V>,
        values: FrozenIntervalSet<V>,
    ) -> Result<Self, OutOfUniverse<V>> {
        let outside = values.difference(universe.as_set());
        if let Some(outside) = outside.intervals().into_iter().next() {
            return Err(OutOfUniverse { outside });
        }
        Ok(Self::new(universe, values))
    }
}
