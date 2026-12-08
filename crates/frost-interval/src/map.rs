//! `FrozenIntervalMap<V, T>`: an immutable piecewise-constant map from an ordered
//! domain to values.
//!
//! A thin typed wrapper over the crate-private domain-free map kernel: `n` sorted
//! boundaries cut the domain into `n + 1` segments, and each segment has one
//! value or none. Adjacent segments always differ, so equal neighbors are
//! coalesced and each map has one stored form.
//!
//! - `get(x)` is one search for the segment of `x`.
//! - Every binary operation is one linear pass of [`FrozenIntervalMap::merge_with`]
//!   with a caller-chosen combine function.

use crate::kernel::{
    Boundaries, BoundariesOf, RawCut, RawMap, boundary_to_cut, cut_to_boundary, value_segment_of,
};
use crate::set::FrozenIntervalSet;
use alloc::vec::Vec;
use frost_core::plan::Rejected;
use frost_domain::{Cut, ExtensionalDomain, Interval, IntervalKey, IntoInterval};

/// Intersection of two input entries rejected by a disjoint constructor.
#[derive(Clone, Debug)]
pub struct Overlap<V> {
    /// A nonempty interval covered by both entries.
    pub interval: Interval<V>,
}

/// The original entries in input order and their overlap witness.
pub type DisjointError<V, T> = Rejected<Vec<(Interval<V>, T)>, Overlap<V>>;

/// Disjoint segments coalesced with a caller-selected equivalence relation.
///
/// Only normalization under `Eq` produces a canonical frozen map.
///
/// ```compile_fail,E0277
/// use frost_interval::RawIntervalMap;
/// fn snapshot<T: frost_core::SnapshotValue>() {}
/// snapshot::<RawIntervalMap<u8, u8>>();
/// ```
pub struct RawIntervalMap<V: IntervalKey, T> {
    raw: RawMap<BoundariesOf<V>, T>,
}

impl<V: IntervalKey, T: core::fmt::Debug> core::fmt::Debug for RawIntervalMap<V, T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RawIntervalMap")
            .field("slots", &self.raw.vals)
            .finish_non_exhaustive()
    }
}

impl<V: IntervalKey, T> RawIntervalMap<V, T> {
    /// Builds last-writer-wins runs. Equivalent neighbors keep the left value.
    pub fn from_entries_by<R: IntoInterval<V>>(
        entries: impl IntoIterator<Item = (R, T)>,
        equivalent: impl FnMut(&T, &T) -> bool,
    ) -> Self
    where
        T: Clone,
    {
        let entries = entries.into_iter().map(|(range, value)| {
            let (lo, hi) = range.into_interval().into_cuts();
            (cut_to_boundary::<V>(lo), cut_to_boundary::<V>(hi), value)
        });
        Self {
            raw: RawMap::from_entries_by(entries, equivalent),
        }
    }

    /// Builds from disjoint inputs without cloning payloads.
    ///
    /// # Errors
    /// Returns every original entry if two nonempty intervals intersect.
    pub fn try_from_disjoint_by(
        entries: Vec<(Interval<V>, T)>,
        mut equivalent: impl FnMut(&T, &T) -> bool,
    ) -> Result<Self, DisjointError<V, T>> {
        let mut order: Vec<_> = (0..entries.len())
            .filter(|&i| !entries[i].0.is_empty())
            .collect();
        order.sort_unstable_by(|&a, &b| entries[a].0.lo().cmp(entries[b].0.lo()));
        for pair in order.windows(2) {
            let a = &entries[pair[0]].0;
            let b = &entries[pair[1]].0;
            if a.hi() > b.lo() {
                let interval = Interval::new(b.lo().clone(), a.hi().min(b.hi()).clone());
                return Err(frost_core::__private::rejected(
                    entries,
                    Overlap { interval },
                ));
            }
        }
        // Plan runs using indices. Equal neighbors keep the first payload.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for index in order {
            if let Some((first, last)) = runs.last_mut()
                && entries[*last].0.hi() == entries[index].0.lo()
                && equivalent(&entries[*first].1, &entries[index].1)
            {
                *last = index;
            } else {
                runs.push((index, index));
            }
        }
        let mut changes = Vec::new();
        for (pos, &(first, last)) in runs.iter().enumerate() {
            changes.push((
                cut_to_boundary::<V>(entries[first].0.lo().clone()),
                Some(first),
            ));
            let end = entries[last].0.hi();
            if runs
                .get(pos + 1)
                .is_none_or(|&(next, _)| end != entries[next].0.lo())
            {
                changes.push((cut_to_boundary::<V>(end.clone()), None));
            }
        }
        let mut values: Vec<_> = entries.into_iter().map(|(_, value)| Some(value)).collect();
        Ok(Self {
            raw: RawMap::from_changes(
                changes
                    .into_iter()
                    .map(|(cut, i)| (cut, i.and_then(|i| values[i].take()))),
            ),
        })
    }

    /// The value at a point, according to the selected equivalence.
    pub fn get(&self, x: &V) -> Option<&T> {
        self.raw.value(value_segment_of::<V>(&self.raw.bounds, x))
    }

    /// Number of occupied runs.
    pub fn entry_count(&self) -> usize {
        self.raw.entry_count()
    }

    /// Coalesces adjacent equal values, retaining each left representative.
    pub fn normalize(self) -> FrozenIntervalMap<V, T>
    where
        T: Eq,
    {
        let mut changes = Vec::new();
        for (i, value) in self.raw.vals.into_vec().into_iter().enumerate() {
            if changes
                .last()
                .is_some_and(|(_, previous)| previous == &value)
            {
                continue;
            }
            let cut = if i == 0 {
                RawCut::BelowAll
            } else {
                RawCut::At(BoundariesOf::<V>::own(self.raw.bounds.get(i - 1)))
            };
            changes.push((cut, value));
        }
        FrozenIntervalMap::from_raw(RawMap::from_changes(changes))
    }
}

impl<V: IntervalKey, T: Eq> FrozenIntervalMap<V, T> {
    /// Builds a canonical map without cloning values. Adjacent equal runs keep
    /// the left representative, including metadata ignored by its equality.
    ///
    /// ```compile_fail,E0277
    /// use frost_interval::{FrozenIntervalMap, Interval};
    /// struct NotEq;
    /// let _ = FrozenIntervalMap::try_from_disjoint(vec![(Interval::singleton(1u8), NotEq)]);
    /// ```
    ///
    /// # Errors
    /// Returns all inputs in their original order if nonempty entries overlap.
    pub fn try_from_disjoint(entries: Vec<(Interval<V>, T)>) -> Result<Self, DisjointError<V, T>> {
        RawIntervalMap::try_from_disjoint_by(entries, T::eq).map(|map| Self::from_raw(map.raw))
    }
}

impl<V: IntervalKey + frost_domain::Ranked, T> FrozenIntervalMap<V, T> {
    /// Number of mapped domain members, or `None` on a full 128-bit universe.
    pub fn checked_count(&self) -> Option<u128> {
        self.entries().try_fold(0u128, |count, (run, _)| {
            count.checked_add(run.checked_count()?)
        })
    }
}

use core::marker::PhantomData;

/// An immutable map from the disjoint intervals of a totally ordered domain to values.
///
/// Adjacent intervals always have different values, so the representation is canonical.
pub struct FrozenIntervalMap<V: IntervalKey, T> {
    raw: RawMap<BoundariesOf<V>, T>,
    _v: PhantomData<V>,
}

impl<V: IntervalKey, T> frost_core::read::SetContains<V> for FrozenIntervalMap<V, T> {
    fn contains(&self, query: &V) -> bool {
        self.contains(query)
    }
}

impl<V: IntervalKey, T> frost_core::read::BatchContains<V> for FrozenIntervalMap<V, T> {}

impl<V: IntervalKey, T> frost_core::read::MapTypes for FrozenIntervalMap<V, T> {
    type Key = V;
    type Value = T;
}

impl<V: IntervalKey, T> frost_core::read::ValueRef<V> for FrozenIntervalMap<V, T> {
    type Value = T;

    fn get_ref(&self, query: &V) -> Option<&T> {
        self.get(query)
    }
}

impl<V: IntervalKey, T> frost_core::read::BatchValueRef<V> for FrozenIntervalMap<V, T> {}

impl<V: IntervalKey, T> frost_core::__private::sealed::SnapshotValue for FrozenIntervalMap<V, T> {}
impl<V: IntervalKey, T> frost_core::SnapshotValue for FrozenIntervalMap<V, T> {}

impl<V: IntervalKey, T: Clone> Clone for FrozenIntervalMap<V, T> {
    fn clone(&self) -> Self {
        Self::from_raw(self.raw.clone())
    }
}

impl<V: IntervalKey + ExtensionalDomain, T: PartialEq> PartialEq for FrozenIntervalMap<V, T> {
    fn eq(&self, o: &Self) -> bool {
        self.raw == o.raw
    }
}

impl<V: IntervalKey + ExtensionalDomain, T: Eq> Eq for FrozenIntervalMap<V, T> {}

impl<V: IntervalKey + core::fmt::Debug, T: core::fmt::Debug> core::fmt::Debug
    for FrozenIntervalMap<V, T>
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_map().entries(self.entries()).finish()
    }
}

impl<V: IntervalKey, T> FrozenIntervalMap<V, T> {
    #[inline]
    fn from_raw(raw: RawMap<BoundariesOf<V>, T>) -> Self {
        Self {
            raw,
            _v: PhantomData,
        }
    }

    /// The empty map.
    pub fn empty() -> Self {
        Self::from_raw(RawMap::empty())
    }

    #[inline]
    fn segment_of(&self, x: &V) -> usize {
        value_segment_of::<V>(&self.raw.bounds, x)
    }

    /// The value at `x`.
    #[inline]
    pub fn get(&self, x: &V) -> Option<&T> {
        self.raw.value(self.segment_of(x))
    }

    /// `true` if `x` has a value.
    pub fn contains(&self, x: &V) -> bool {
        self.get(x).is_some()
    }

    /// `true` if the map has no entries.
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    /// Number of entries.
    pub fn entry_count(&self) -> usize {
        self.raw.entry_count()
    }

    /// Visits every segment, including gaps and the two domain edges.
    pub(crate) fn segment_values(&self) -> impl Iterator<Item = Option<&T>> {
        self.raw.vals.iter().map(Option::as_ref)
    }

    /// The number of stored boundaries.
    pub fn boundary_count(&self) -> usize {
        self.raw.bounds.len()
    }

    /// Heap bytes occupied by cut and value-slot arrays, excluding payload-owned storage.
    pub fn heap_bytes(&self) -> usize {
        self.raw.bounds.heap_bytes() + size_of_val(&*self.raw.vals)
    }

    fn segment_interval(&self, i: usize) -> Interval<V> {
        let cut = |j: usize| boundary_to_cut::<V>(self.raw.bounds.get(j));
        let lo = if i == 0 { Cut::Bottom } else { cut(i - 1) };
        let hi = if i == self.raw.bounds.len() {
            Cut::Top
        } else {
            cut(i)
        };
        Interval::new(lo, hi)
    }

    /// Entries in order. Neighbors with equal values are already one entry.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = (Interval<V>, &T)> + '_ {
        (0..=self.raw.bounds.len())
            .filter_map(move |i| self.raw.value(i).map(|t| (self.segment_interval(i), t)))
    }

    /// Iterates intersecting entries in either direction, with logarithmic seek.
    /// Returned intervals are the original runs, including their full extent.
    pub fn entries_overlapping(
        &self,
        range: impl IntoInterval<V>,
    ) -> impl DoubleEndedIterator<Item = (Interval<V>, &T)> {
        let range = range.into_interval();
        let bounds = &self.raw.bounds;
        let partition = |cut: &Cut<V>, inclusive| {
            let mut lo = 0;
            let mut hi = bounds.len();
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let boundary = boundary_to_cut::<V>(bounds.get(mid));
                if boundary < *cut || (inclusive && boundary == *cut) {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        let start = partition(range.lo(), true);
        let end = if range.is_empty() {
            start
        } else {
            partition(range.hi(), false) + 1
        };
        (start..end).filter_map(move |i| self.raw.value(i).map(|v| (self.segment_interval(i), v)))
    }

    /// The entry that holds `x`.
    pub fn get_entry(&self, x: &V) -> Option<(Interval<V>, &T)> {
        let i = self.segment_of(x);
        self.raw.value(i).map(|t| (self.segment_interval(i), t))
    }

    /// The set of mapped values of the domain.
    pub fn key_set(&self) -> FrozenIntervalSet<V> {
        FrozenIntervalSet::from_raw(self.raw.key_set())
    }

    /// The unmapped part of the domain.
    pub fn gaps(&self) -> FrozenIntervalSet<V> {
        self.key_set().complement()
    }
}

impl<V: IntervalKey, T: Clone + Eq> FrozenIntervalMap<V, T> {
    /// Builds from `(interval, value)` entries. Where entries overlap, the later
    /// entry wins (Guava `put` order). O(n log n).
    pub fn from_entries<I, R>(it: I) -> Self
    where
        I: IntoIterator<Item = (R, T)>,
        R: IntoInterval<V>,
    {
        Self::from_raw(RawIntervalMap::from_entries_by(it, T::eq).raw)
    }

    /// A set as a map: every member maps to `value`.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the caller gives the value away; the map stores clones of it"
    )]
    pub fn from_set(set: &FrozenIntervalSet<V>, value: T) -> Self {
        Self::from_raw(RawMap::from_set(&set.raw, &value))
    }

    /// The general binary operation: one linear pass over both maps. `f` gets
    /// the two values of each segment and returns the value of the result.
    /// `f(None, None)` should be `None`, or the result maps the whole domain.
    pub fn merge_with<U, W: Eq>(
        &self,
        o: &FrozenIntervalMap<V, U>,
        f: impl FnMut(Option<&T>, Option<&U>) -> Option<W>,
    ) -> FrozenIntervalMap<V, W> {
        FrozenIntervalMap::from_raw(self.raw.merge_with(&o.raw, f))
    }

    /// `o` on top of `self`: where both map a value, `o` wins.
    #[must_use]
    pub fn overlay(&self, o: &Self) -> Self {
        Self::from_raw(self.raw.overlay(&o.raw))
    }

    /// Union with aggregation on overlap (Boost.ICL style).
    #[must_use]
    pub fn union_with(&self, o: &Self, f: impl FnMut(&T, &T) -> T) -> Self {
        Self::from_raw(self.raw.union_with(&o.raw, f))
    }

    /// The part where both maps have a value, combined with `f`.
    pub fn intersection_with<U, W>(
        &self,
        o: &FrozenIntervalMap<V, U>,
        f: impl FnMut(&T, &U) -> W,
    ) -> FrozenIntervalMap<V, W>
    where
        W: Eq,
    {
        FrozenIntervalMap::from_raw(self.raw.intersection_with(&o.raw, f))
    }

    /// The entries cut down to `set`.
    #[must_use]
    pub fn restrict(&self, set: &FrozenIntervalSet<V>) -> Self {
        Self::from_raw(self.raw.restrict(&set.raw))
    }

    /// The entries with `set` removed.
    #[must_use]
    pub fn remove(&self, set: &FrozenIntervalSet<V>) -> Self {
        Self::from_raw(self.raw.remove(&set.raw))
    }

    /// The entries cut down to one interval.
    #[must_use]
    pub fn overlapping(&self, r: impl IntoInterval<V>) -> Self {
        self.restrict(&FrozenIntervalSet::of(r))
    }

    /// Maps every value; neighbors that become equal are coalesced.
    pub fn map_values<W: Eq>(&self, f: impl FnMut(&T) -> W) -> FrozenIntervalMap<V, W> {
        FrozenIntervalMap::from_raw(self.raw.map_values(f))
    }
}

impl<V: IntervalKey, T: Clone + Eq, R: IntoInterval<V>> FromIterator<(R, T)>
    for FrozenIntervalMap<V, T>
{
    fn from_iter<I: IntoIterator<Item = (R, T)>>(it: I) -> Self {
        Self::from_entries(it)
    }
}
