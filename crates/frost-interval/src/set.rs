//! `FrozenIntervalSet<V>`: an immutable set of values of an [`IntervalKey`],
//! stored as sorted boundaries of words.
//!
//! This type is a thin typed wrapper. It converts cuts of `V` to boundaries
//! and calls the crate-private domain-free set kernel. The domain is type-level,
//! so the set stores only the kernel and `PhantomData<V>`. Complement is relative
//! to the declared domain.

use crate::kernel::{
    Boundaries, BoundariesOf, RawSet, boundary_to_cut, cut_to_boundary, value_segment_of,
};
use alloc::vec::Vec;
use core::marker::PhantomData;
use frost_domain::{
    BoundedCardinality, BoundedDomain, CoverPreserving, CoveredDomain, Cut, CyclicDomain,
    DiscreteDomain, ExtensionalDomain, Interval, IntervalKey, IntoInterval, MachineWord,
    OrderedDomainExt, Ranked, WordCodec,
};

/// An immutable set of values of a totally ordered domain with an order-preserving
/// word codec, stored as disjoint canonical intervals.
///
/// Structural equality (`PartialEq`/`Eq`) and extensional predicates (`is_subset`,
/// `is_superset`, `is_disjoint`) require [`ExtensionalDomain`], so non-extensional
/// [`Continuum`](frost_domain::Continuum) domains (`SystemTime`, `Instant`) support
/// construction and membership (`contains`) while rejecting `==` (`E0369`) and
/// `is_subset` (`E0277`).
pub struct FrozenIntervalSet<V: IntervalKey> {
    pub(crate) raw: RawSet<BoundariesOf<V>>,
    _v: PhantomData<V>,
}

impl<V: IntervalKey> frost_core::read::SetContains<V> for FrozenIntervalSet<V> {
    fn contains(&self, query: &V) -> bool {
        self.contains(query)
    }
}

impl<V: IntervalKey> frost_core::read::BatchContains<V> for FrozenIntervalSet<V> {}

impl<V: IntervalKey> frost_core::__private::sealed::SnapshotValue for FrozenIntervalSet<V> {}
impl<V: IntervalKey> frost_core::SnapshotValue for FrozenIntervalSet<V> {}

impl<V: IntervalKey> Clone for FrozenIntervalSet<V> {
    fn clone(&self) -> Self {
        Self::from_raw(self.raw.clone())
    }
}

impl<V: IntervalKey + ExtensionalDomain> PartialEq for FrozenIntervalSet<V> {
    fn eq(&self, o: &Self) -> bool {
        self.raw == o.raw
    }
}

impl<V: IntervalKey + ExtensionalDomain> Eq for FrozenIntervalSet<V> {}

impl<V: IntervalKey + core::fmt::Debug> core::fmt::Debug for FrozenIntervalSet<V> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_set().entries(self.intervals()).finish()
    }
}

impl<V: IntervalKey> FrozenIntervalSet<V> {
    #[inline]
    pub(crate) fn from_raw(raw: RawSet<BoundariesOf<V>>) -> Self {
        Self {
            raw,
            _v: PhantomData,
        }
    }

    /// The empty set.
    pub fn empty() -> Self {
        Self::from_raw(RawSet::empty())
    }

    /// The whole declared domain.
    pub fn all() -> Self {
        Self::from_raw(RawSet::all())
    }

    /// One interval as a set.
    pub fn of(r: impl IntoInterval<V>) -> Self {
        Self::from_intervals([r.into_interval()])
    }

    /// Builds from intervals in any order. Accepts `Interval<V>` and std ranges.
    pub fn from_intervals<I>(it: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoInterval<V>,
    {
        let spans = it
            .into_iter()
            .map(|r| {
                let (lo, hi) = r.into_interval().into_cuts();
                (cut_to_boundary::<V>(lo), cut_to_boundary::<V>(hi))
            })
            .collect();
        Self::from_raw(RawSet::from_spans(spans))
    }

    /// `true` if `x` is a member. One binary search over the boundaries.
    #[inline]
    pub fn contains(&self, x: &V) -> bool {
        self.raw.inside(value_segment_of::<V>(&self.raw.bounds, x))
    }

    /// Complement within the declared domain `V`.
    #[must_use]
    pub fn complement(&self) -> Self {
        Self::from_raw(self.raw.complement())
    }

    /// The union of `self` and `o`. One linear pass over both sets.
    #[must_use]
    pub fn union(&self, o: &Self) -> Self {
        Self::from_raw(self.raw.union(&o.raw))
    }

    /// The intersection of `self` and `o`. One linear pass over both sets.
    #[must_use]
    pub fn intersection(&self, o: &Self) -> Self {
        Self::from_raw(self.raw.intersection(&o.raw))
    }

    /// The members of `self` that are not members of `o`. One linear pass over both sets.
    #[must_use]
    pub fn difference(&self, o: &Self) -> Self {
        Self::from_raw(self.raw.difference(&o.raw))
    }

    /// The members of exactly one of `self` and `o`. One linear pass over both sets.
    #[must_use]
    pub fn symmetric_difference(&self, o: &Self) -> Self {
        Self::from_raw(self.raw.symmetric_difference(&o.raw))
    }

    /// Every value of `self` is in `o`. One pass, no allocation.
    pub fn is_subset(&self, o: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        self.raw.is_subset(&o.raw)
    }

    /// `true` if every member of `o` is a member of `self`. One pass, no allocation.
    pub fn is_superset(&self, o: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        o.is_subset(self)
    }

    /// No value is in both. One pass, no allocation.
    pub fn is_disjoint(&self, o: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        self.raw.is_disjoint(&o.raw)
    }

    /// The whole interval `r` is in the set.
    pub fn is_superset_of_interval(&self, r: impl IntoInterval<V>) -> bool
    where
        V: ExtensionalDomain,
    {
        Self::of(r).is_subset(self)
    }

    /// No value of `r` is in the set.
    pub fn is_disjoint_from_interval(&self, r: impl IntoInterval<V>) -> bool
    where
        V: ExtensionalDomain,
    {
        Self::of(r).is_disjoint(self)
    }

    /// `true` if the set has no members.
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    /// `true` if every value of the domain is a member.
    pub fn is_all(&self) -> bool {
        self.raw.is_all()
    }

    /// The number of stored boundaries.
    pub fn boundary_count(&self) -> usize {
        self.raw.bounds.len()
    }

    /// The number of maximal disjoint intervals.
    pub fn interval_count(&self) -> usize {
        self.raw.interval_count()
    }

    /// Bytes in the exact-length word and side-bit arrays, excluding word-owned storage.
    pub fn heap_bytes(&self) -> usize {
        self.raw.bounds.heap_bytes()
    }

    pub(crate) fn cuts(&self) -> impl Iterator<Item = Cut<V>> + '_ {
        (0..self.raw.bounds.len()).map(|i| boundary_to_cut::<V>(self.raw.bounds.get(i)))
    }

    /// Canonical intervals in order. Domain edges appear as `Bottom`/`Top`.
    pub fn intervals(&self) -> Vec<Interval<V>> {
        let mut out = Vec::with_capacity(self.interval_count());
        let mut start: Option<Cut<V>> = self.raw.starts_inside.then_some(Cut::Bottom);
        for c in self.cuts() {
            match start.take() {
                None => start = Some(c),
                Some(s) => out.push(Interval::new(s, c)),
            }
        }
        if let Some(s) = start {
            out.push(Interval::new(s, Cut::Top));
        }
        out
    }

    /// Intervals with the domain's own edge cuts (`min_cut`/`max_cut`) in place
    /// of `Bottom`/`Top`, for display.
    pub fn intervals_with_edges(&self) -> Vec<(Cut<V>, Cut<V>)> {
        self.intervals()
            .into_iter()
            .map(|r| {
                let (lo, hi) = r.into_cuts();
                let lo = if lo == Cut::Bottom { V::min_cut() } else { lo };
                let hi = if hi == Cut::Top { V::max_cut() } else { hi };
                (lo, hi)
            })
            .collect()
    }
}

/// Zero-side-bit domains (`Discrete` and `Covered`) store one word per boundary.
impl<V: CoveredDomain + WordCodec> FrozenIntervalSet<V> {
    /// The stored boundaries: the words of the canonical `Below` cuts.
    pub fn words(&self) -> &[V::Word] {
        &self.raw.bounds.words
    }
}

/// Member-level queries for bounded discrete domains.
impl<V: DiscreteDomain + BoundedDomain + WordCodec> FrozenIntervalSet<V> {
    /// Intervals as `(first member, end)`. `end` is the first value above the
    /// interval, or `None` when the interval reaches the end of the domain.
    pub(crate) fn spans(&self) -> impl Iterator<Item = (V, Option<V>)> + '_ {
        let mut cuts = self.cuts();
        let mut start = self.raw.starts_inside.then(V::least);
        core::iter::from_fn(move || {
            loop {
                let Some(c) = cuts.next() else {
                    return start.take().map(|s| (s, None));
                };
                let Cut::Below(v) = c else { continue };
                match start.take() {
                    Some(s) => return Some((s, Some(v))),
                    None => start = Some(v),
                }
            }
        })
    }

    /// Members in order. It steps with `succ`, so it yields only values of
    /// the domain.
    pub fn iter(&self) -> impl Iterator<Item = V> + '_ {
        self.spans().flat_map(|(first, end)| {
            core::iter::successors(Some(first), move |v| {
                v.succ().filter(|s| end.as_ref().is_none_or(|e| s < e))
            })
        })
    }

    /// Closed `(first, last)` member pairs, one per interval.
    pub fn closed_intervals(&self) -> Vec<(V, V)> {
        self.spans()
            .map(|(first, end)| {
                let last =
                    end.map_or_else(V::greatest, |e| e.pred().unwrap_or_else(|| first.clone()));
                (first, last)
            })
            .collect()
    }

    /// Like `closed_intervals`, but an interval that passes the end of the cycle is
    /// one pair `(first, last)` with `first > last`.
    pub fn cyclic_intervals(&self) -> Vec<(V, V)>
    where
        V: CyclicDomain,
    {
        let mut intervals = self.closed_intervals();
        let wraps = intervals.len() >= 2
            && intervals.first().is_some_and(|r| r.0 == V::least())
            && intervals.last().is_some_and(|r| r.1 == V::greatest());
        if wraps {
            let (_, first_end) = intervals.remove(0);
            if let Some(last) = intervals.last_mut() {
                last.1 = first_end;
            }
        }
        intervals
    }
}

/// Counting needs a rank, so its cost is one step per interval, never per member.
impl<V: IntervalKey + Ranked> FrozenIntervalSet<V> {
    /// Exact member count in `u128`, returning `None` iff the exact cardinality
    /// is `2^128` (`[DOM-RANK]`).
    pub fn checked_count(&self) -> Option<u128> {
        self.spans().try_fold(0u128, |acc, (first, end)| {
            let span = match end {
                Some(e) => e.rank() - first.rank(),
                None => (V::greatest().rank() - first.rank()).checked_add(1)?,
            };
            acc.checked_add(span)
        })
    }
}

/// Infallible exact counting for universes with `CARDINALITY <= u128::MAX`.
impl<V: IntervalKey + BoundedCardinality> FrozenIntervalSet<V> {
    /// Exact member count in `u128`.
    ///
    /// # Panics
    /// Panics only if an unlawful [`BoundedCardinality`] implementation has
    /// `greatest().rank() == u128::MAX`.
    pub fn count(&self) -> u128 {
        self.checked_count()
            .expect("BoundedCardinality guarantees universe cardinality <= u128::MAX")
    }
}

/// The encoding lifts from values to sets. For a cover-preserving encoding
/// the word of an interval is an interval, so the word of a set has the same number
/// of intervals.
impl<V> FrozenIntervalSet<V>
where
    V: CoverPreserving + BoundedDomain,
    V::Word: MachineWord + DiscreteDomain + BoundedDomain + WordCodec,
{
    /// The set of words: `{ encode(v) | v in self }`.
    pub fn to_words(&self) -> FrozenIntervalSet<V::Word> {
        self.closed_intervals()
            .into_iter()
            .map(|(a, b)| Interval::closed(a.encode(), b.encode()))
            .collect()
    }

    /// The set of values whose word is in `words`. Words that
    /// encode no value are dropped.
    pub fn from_words(words: &FrozenIntervalSet<V::Word>) -> Self {
        let domain = FrozenIntervalSet::<V::Word>::of(Interval::closed(
            V::least().encode(),
            V::greatest().encode(),
        ));
        words
            .intersection(&domain)
            .intervals()
            .into_iter()
            .filter_map(|r| {
                Some(Interval::closed(
                    V::decode(&r.first()?)?,
                    V::decode(&r.last()?)?,
                ))
            })
            .collect()
    }
}

macro_rules! bitop {
    ($tr:ident, $m:ident, $f:ident) => {
        impl<V: IntervalKey> core::ops::$tr<&FrozenIntervalSet<V>> for &FrozenIntervalSet<V> {
            type Output = FrozenIntervalSet<V>;
            fn $m(self, o: &FrozenIntervalSet<V>) -> FrozenIntervalSet<V> {
                self.$f(o)
            }
        }
    };
}
bitop!(BitOr, bitor, union);
bitop!(BitAnd, bitand, intersection);
bitop!(Sub, sub, difference);
bitop!(BitXor, bitxor, symmetric_difference);

impl<V: IntervalKey> core::ops::Not for &FrozenIntervalSet<V> {
    type Output = FrozenIntervalSet<V>;
    fn not(self) -> FrozenIntervalSet<V> {
        self.complement()
    }
}

impl<V: IntervalKey, R: IntoInterval<V>> FromIterator<R> for FrozenIntervalSet<V> {
    fn from_iter<I: IntoIterator<Item = R>>(it: I) -> Self {
        Self::from_intervals(it)
    }
}
