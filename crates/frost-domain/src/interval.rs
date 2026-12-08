//! Canonical intervals `Interval<V>`, extensionality-gated equality and
//! algebra, `Pieces<V>`, Allen relation classification, and `IntoInterval<V>`.

use crate::allen::Relation;
use crate::cut::Cut;
use crate::query::{DomainQuery, QueryRange};
use crate::traits::{
    AffineDomain, BoundedCardinality, DiscreteDomain, ExtensionalDomain, IntervalKey, LowerEnd,
    OrderedDomain, Ranked, UpperEnd,
};
use core::cmp::Ordering;
use core::hash::{Hash, Hasher};
use core::ops::{Bound, RangeBounds};

/// A canonical interval of an ordered domain `V`: a pair of canonical [`Cut`]s
/// (`[IV-CANON]`).
///
/// The empty interval has one unique representation (`lo = Top, hi = Bottom`),
/// which [`Default`] also returns. Structural equality (`PartialEq`/`Eq`),
/// ordering, hashing, subset checks, set algebra, and Allen relations are gated
/// on [`ExtensionalDomain`] so non-extensional [`Continuum`](crate::Continuum)
/// domains (`SystemTime`, `Instant`) remain constructible for `contains` and
/// `intersects` while rejecting `==` (`E0369`) and `is_subset` (`E0277`).
#[derive(Clone, Debug)]
pub struct Interval<V> {
    lo: Cut<V>,
    hi: Cut<V>,
}

impl<V: Copy> Copy for Interval<V> {}

impl<V> Default for Interval<V> {
    #[inline]
    fn default() -> Self {
        Self::empty()
    }
}

impl<V: OrderedDomain + ExtensionalDomain> PartialEq for Interval<V> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.lo == other.lo && self.hi == other.hi
    }
}

impl<V: OrderedDomain + ExtensionalDomain> Eq for Interval<V> {}

impl<V: OrderedDomain + ExtensionalDomain> PartialOrd for Interval<V> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<V: OrderedDomain + ExtensionalDomain> Ord for Interval<V> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.lo.cmp(&other.lo).then_with(|| self.hi.cmp(&other.hi))
    }
}

impl<V: OrderedDomain + ExtensionalDomain + Hash> Hash for Interval<V> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.lo.hash(state);
        self.hi.hash(state);
    }
}

impl<V> Interval<V> {
    /// The unique canonical empty interval.
    #[inline]
    pub const fn empty() -> Self {
        Self {
            lo: Cut::Top,
            hi: Cut::Bottom,
        }
    }

    /// The interval covering every value of the domain.
    #[inline]
    pub const fn all() -> Self {
        Self {
            lo: Cut::Bottom,
            hi: Cut::Top,
        }
    }

    /// Canonical lower cut.
    #[inline]
    pub const fn lo(&self) -> &Cut<V> {
        &self.lo
    }

    /// Canonical upper cut.
    #[inline]
    pub const fn hi(&self) -> &Cut<V> {
        &self.hi
    }

    /// Consumes the interval into its canonical `(lo, hi)` cuts.
    #[inline]
    pub fn into_cuts(self) -> (Cut<V>, Cut<V>) {
        (self.lo, self.hi)
    }

    /// `true` iff the interval holds no value.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        matches!(self.lo, Cut::Top)
    }

    /// `true` iff the interval covers the entire domain.
    #[inline]
    pub const fn is_all(&self) -> bool {
        matches!(self.lo, Cut::Bottom) && matches!(self.hi, Cut::Top)
    }
}

impl<V: OrderedDomain> Interval<V> {
    /// Builds a canonical interval from two cuts; `lo >= hi` yields [`Self::empty`].
    #[inline]
    pub fn new(lo: Cut<V>, hi: Cut<V>) -> Self {
        Self::from_canonical(lo.canonicalize(), hi.canonicalize())
    }

    #[inline]
    fn from_canonical(lo: Cut<V>, hi: Cut<V>) -> Self {
        if lo < hi {
            Self { lo, hi }
        } else {
            Self::empty()
        }
    }

    /// Closed interval `[a, b]`.
    #[inline]
    pub fn closed(a: V, b: V) -> Self {
        Self::new(Cut::Below(a), Cut::Above(b))
    }

    /// Open interval `(a, b)`.
    #[inline]
    pub fn open(a: V, b: V) -> Self {
        Self::new(Cut::Above(a), Cut::Below(b))
    }

    /// Half-open interval `[a, b)`.
    #[inline]
    pub fn closed_open(a: V, b: V) -> Self {
        Self::new(Cut::Below(a), Cut::Below(b))
    }

    /// Half-open interval `(a, b]`.
    #[inline]
    pub fn open_closed(a: V, b: V) -> Self {
        Self::new(Cut::Above(a), Cut::Above(b))
    }

    /// Lower-bounded ray `[a, +inf)`.
    #[inline]
    pub fn at_least(a: V) -> Self {
        Self::new(Cut::Below(a), Cut::Top)
    }

    /// Open lower-bounded ray `(a, +inf)`.
    #[inline]
    pub fn greater_than(a: V) -> Self {
        Self::new(Cut::Above(a), Cut::Top)
    }

    /// Upper-bounded ray `(-inf, b]`.
    #[inline]
    pub fn at_most(b: V) -> Self {
        Self::new(Cut::Bottom, Cut::Above(b))
    }

    /// Open upper-bounded ray `(-inf, b)`.
    #[inline]
    pub fn less_than(b: V) -> Self {
        Self::new(Cut::Bottom, Cut::Below(b))
    }

    /// Singleton interval `[v, v]`.
    #[inline]
    pub fn singleton(v: V) -> Self {
        Self::closed(v.clone(), v)
    }

    /// Converts any standard range (`a..b`, `a..=b`, `..`, `(Bound, Bound)`).
    #[inline]
    pub fn from_bounds<R: RangeBounds<V>>(r: R) -> Self {
        let lo = match r.start_bound() {
            Bound::Included(a) => Cut::Below(a.clone()),
            Bound::Excluded(a) => Cut::Above(a.clone()),
            Bound::Unbounded => Cut::Bottom,
        };
        let hi = match r.end_bound() {
            Bound::Included(b) => Cut::Above(b.clone()),
            Bound::Excluded(b) => Cut::Below(b.clone()),
            Bound::Unbounded => Cut::Top,
        };
        Self::new(lo, hi)
    }

    /// `true` iff `x` belongs to `self` (available on all [`OrderedDomain`]s,
    /// including [`Continuum`](crate::Continuum) and order-only carriers).
    #[inline]
    pub fn contains(&self, x: &V) -> bool {
        self.lo.le_below(x) && self.hi.ge_above(x)
    }

    /// `true` iff `self` and `other` share a cut-order overlap (available on
    /// all [`OrderedDomain`]s, including [`Continuum`](crate::Continuum)).
    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && max_ref(&self.lo, &other.lo) < min_ref(&self.hi, &other.hi)
    }

    /// Expresses a nonempty interval as standard bounds; returns `None` for empty.
    #[inline]
    pub fn to_bounds(&self) -> Option<(Bound<&V>, Bound<&V>)> {
        if self.is_empty() {
            return None;
        }
        let lo = match &self.lo {
            Cut::Below(v) => Bound::Included(v),
            Cut::Above(v) => Bound::Excluded(v),
            Cut::Bottom | Cut::Top => Bound::Unbounded,
        };
        let hi = match &self.hi {
            Cut::Below(v) => Bound::Excluded(v),
            Cut::Above(v) => Bound::Included(v),
            Cut::Bottom | Cut::Top => Bound::Unbounded,
        };
        Some((lo, hi))
    }
}

impl<V: IntervalKey> Interval<V> {
    /// Zero-allocation borrowed membership query using [`crate::WordCodec::with_word`]
    /// and [`DomainQuery`] (`[RANGE-BORROW]`).
    #[inline]
    pub fn contains_query<Q: ?Sized + Ord>(&self, query: &Q) -> bool
    where
        V: DomainQuery<Q>,
    {
        let lo_ok = match &self.lo {
            Cut::Bottom => true,
            Cut::Below(a) => a.with_word(|w| V::cmp_word(w, query).is_le()),
            Cut::Above(a) => a.with_word(|w| V::cmp_word(w, query).is_lt()),
            Cut::Top => false,
        };
        if !lo_ok {
            return false;
        }
        match &self.hi {
            Cut::Bottom => false,
            Cut::Below(b) => b.with_word(|w| V::cmp_word(w, query).is_gt()),
            Cut::Above(b) => b.with_word(|w| V::cmp_word(w, query).is_ge()),
            Cut::Top => true,
        }
    }

    /// Zero-allocation borrowed intersection query against any [`QueryRange<V>`]
    /// (`"a".."z"`, `b"a"..=b"z"`, `(Excluded("b"), Excluded("b\0"))`, `..`, etc.).
    #[inline]
    pub fn intersects_query<R: QueryRange<V>>(&self, range: &R) -> bool {
        range.intersects_interval(self)
    }
}

impl<V: OrderedDomain> Interval<V> {
    /// `true` iff the union of `self` and `other` is a single convex interval
    /// (touching or overlapping; empty is connected to every interval).
    #[inline]
    pub fn is_connected(&self, other: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        self.is_empty()
            || other.is_empty()
            || max_ref(&self.lo, &other.lo) <= min_ref(&self.hi, &other.hi)
    }

    /// `true` iff every value of `other` belongs to `self`.
    #[inline]
    pub fn is_superset(&self, other: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        other.is_empty() || (!self.is_empty() && self.lo <= other.lo && other.hi <= self.hi)
    }

    /// `true` iff every value of `self` belongs to `other`.
    #[inline]
    pub fn is_subset(&self, other: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        other.is_superset(self)
    }

    /// `true` iff no value belongs to both `self` and `other`.
    #[inline]
    pub fn is_disjoint(&self, other: &Self) -> bool
    where
        V: ExtensionalDomain,
    {
        !self.intersects(other)
    }

    /// Values belonging to both `self` and `other` (`[IV-OPS]`).
    #[inline]
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() || other.is_empty() {
            return Self::empty();
        }
        Self::from_canonical(
            max_ref(&self.lo, &other.lo).clone(),
            min_ref(&self.hi, &other.hi).clone(),
        )
    }

    /// Smallest interval containing both `self` and `other` (`[IV-OPS]`).
    #[inline]
    #[must_use]
    pub fn hull(&self, other: &Self) -> Self
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        Self::from_canonical(
            min_ref(&self.lo, &other.lo).clone(),
            max_ref(&self.hi, &other.hi).clone(),
        )
    }

    /// Open-like gap strictly between `self` and `other`; empty if connected or
    /// either operand is empty (`[IV-OPS]`).
    #[inline]
    #[must_use]
    pub fn gap(&self, other: &Self) -> Self
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() || other.is_empty() {
            return Self::empty();
        }
        Self::from_canonical(
            min_ref(&self.hi, &other.hi).clone(),
            max_ref(&self.lo, &other.lo).clone(),
        )
    }

    /// Union of `self` and `other` as `0`, `1`, or `2` maximal disjoint
    /// ascending intervals (`[IV-OPS]`).
    #[must_use]
    pub fn union(&self, other: &Self) -> Pieces<V>
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() {
            return if other.is_empty() {
                Pieces::Zero
            } else {
                Pieces::One(other.clone())
            };
        }
        if other.is_empty() {
            return Pieces::One(self.clone());
        }
        if self.is_connected(other) {
            Pieces::One(self.hull(other))
        } else if self.hi < other.lo {
            Pieces::Two(self.clone(), other.clone())
        } else {
            Pieces::Two(other.clone(), self.clone())
        }
    }

    /// Set difference `self \ other` as `0`, `1`, or `2` maximal disjoint
    /// ascending intervals (`[IV-OPS]`).
    #[must_use]
    pub fn difference(&self, other: &Self) -> Pieces<V>
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() {
            return Pieces::Zero;
        }
        if other.is_empty() || !self.intersects(other) {
            return Pieces::One(self.clone());
        }
        let left = Self::from_canonical(self.lo.clone(), other.lo.clone());
        let right = Self::from_canonical(other.hi.clone(), self.hi.clone());
        match (left.is_empty(), right.is_empty()) {
            (true, true) => Pieces::Zero,
            (false, true) => Pieces::One(left),
            (true, false) => Pieces::One(right),
            (false, false) => Pieces::Two(left, right),
        }
    }

    /// Symmetric difference `self Δ other` as `0`, `1`, or `2` maximal
    /// disjoint ascending intervals (`[IV-OPS]`).
    #[must_use]
    pub fn symmetric_difference(&self, other: &Self) -> Pieces<V>
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() {
            return if other.is_empty() {
                Pieces::Zero
            } else {
                Pieces::One(other.clone())
            };
        }
        if other.is_empty() {
            return Pieces::One(self.clone());
        }
        if !self.is_connected(other) {
            return if self.hi < other.lo {
                Pieces::Two(self.clone(), other.clone())
            } else {
                Pieces::Two(other.clone(), self.clone())
            };
        }
        let hull = self.hull(other);
        let inter = self.intersection(other);
        hull.difference(&inter)
    }

    /// Classifies the Allen interval relation between two nonempty extensional
    /// intervals (`[ALLEN-PARTITION]`); returns `None` if either operand is empty.
    ///
    /// Non-extensional [`Continuum`](crate::Continuum) domains do not implement
    /// [`ExtensionalDomain`] and are rejected at compile time:
    ///
    /// ```compile_fail,E0277
    /// use frost_domain::{Continuum, Domain, Interval, NoGreatest, NoLeast, OrderedDomain};
    ///
    /// #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    /// struct LocalContinuum(u64);
    ///
    /// impl Domain for LocalContinuum {}
    /// impl OrderedDomain for LocalContinuum {
    ///     type Density = Continuum;
    ///     type Lower = NoLeast;
    ///     type Upper = NoGreatest;
    /// }
    ///
    /// let a = Interval::closed(LocalContinuum(1), LocalContinuum(5));
    /// let b = Interval::closed(LocalContinuum(5), LocalContinuum(10));
    /// let _ = a.relate(&b);
    /// ```
    #[inline]
    pub fn relate(&self, other: &Self) -> Option<Relation>
    where
        V: ExtensionalDomain,
    {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        match self.hi.cmp(&other.lo) {
            Ordering::Less => return Some(Relation::Before),
            Ordering::Equal => return Some(Relation::Meets),
            Ordering::Greater => {}
        }
        match other.hi.cmp(&self.lo) {
            Ordering::Less => return Some(Relation::After),
            Ordering::Equal => return Some(Relation::MetBy),
            Ordering::Greater => {}
        }
        Some(match (self.lo.cmp(&other.lo), self.hi.cmp(&other.hi)) {
            (Ordering::Less, Ordering::Less) => Relation::Overlaps,
            (Ordering::Equal, Ordering::Less) => Relation::Starts,
            (Ordering::Greater, Ordering::Less) => Relation::During,
            (Ordering::Greater, Ordering::Equal) => Relation::Finishes,
            (Ordering::Equal, Ordering::Equal) => Relation::Equals,
            (Ordering::Less, Ordering::Equal) => Relation::FinishedBy,
            (Ordering::Less, Ordering::Greater) => Relation::Contains,
            (Ordering::Equal, Ordering::Greater) => Relation::StartedBy,
            (Ordering::Greater, Ordering::Greater) => Relation::OverlappedBy,
        })
    }
}

impl<V: DiscreteDomain> Interval<V> {
    /// First (least) member of `self`, or `None` if `self` is empty or its
    /// lower cut is `Cut::Bottom` on a [`NoLeast`](crate::NoLeast) carrier.
    ///
    /// Because `[IV-CANON]` collapses `Cut::Below(min)` (where `min.pred().is_none()`)
    /// to `Cut::Bottom`, carriers with a minimum value should declare
    /// `Lower = Least` ([`LowerBounded`](crate::LowerBounded)) so `first()`
    /// recovers `Some(V::least())` on intervals touching that minimum (including
    /// `Interval::singleton(min)`).
    #[inline]
    pub fn first(&self) -> Option<V> {
        if self.is_empty() {
            return None;
        }
        match &self.lo {
            Cut::Bottom => <V::Lower as LowerEnd<V>>::least(),
            Cut::Below(v) => Some(v.clone()),
            Cut::Above(_) | Cut::Top => None,
        }
    }

    /// Last (greatest) member of `self`, or `None` if `self` is empty or its
    /// upper cut is `Cut::Top` on a [`NoGreatest`](crate::NoGreatest) carrier.
    ///
    /// Because `[IV-CANON]` collapses `Cut::Above(max)` (where `max.succ().is_none()`)
    /// to `Cut::Top`, carriers with a maximum value should declare
    /// `Upper = Greatest` ([`UpperBounded`](crate::UpperBounded)) so `last()`
    /// recovers `Some(V::greatest())` on intervals touching that maximum
    /// (including `Interval::singleton(max)`).
    #[inline]
    pub fn last(&self) -> Option<V> {
        if self.is_empty() {
            return None;
        }
        match &self.hi {
            Cut::Top => <V::Upper as UpperEnd<V>>::greatest(),
            Cut::Below(v) => v.pred(),
            Cut::Above(_) | Cut::Bottom => None,
        }
    }
}

impl<V: Ranked> Interval<V> {
    /// Exact member count, returning `None` iff the exact cardinality is `2^128`
    /// (`[DOM-RANK]`).
    #[inline]
    pub fn checked_count(&self) -> Option<u128> {
        if self.is_empty() {
            return Some(0);
        }
        let first_rank = match &self.lo {
            Cut::Bottom => 0,
            Cut::Below(v) => v.rank(),
            Cut::Above(_) | Cut::Top => unreachable!("canonical Discrete cut is never Above/Top"),
        };
        match &self.hi {
            Cut::Top => (V::greatest().rank() - first_rank).checked_add(1),
            Cut::Below(end) => Some(end.rank() - first_rank),
            Cut::Above(_) | Cut::Bottom => {
                unreachable!("canonical Discrete upper cut is never Above/Bottom")
            }
        }
    }
    /// Infallible exact member count (guaranteed `<= u128::MAX` by
    /// [`BoundedCardinality`]).
    ///
    /// # Panics
    /// Panics only if an unlawful [`BoundedCardinality`] implementation has a
    /// universe whose `greatest().rank() == u128::MAX`.
    #[inline]
    pub fn count(&self) -> u128
    where
        V: BoundedCardinality,
    {
        self.checked_count()
            .expect("BoundedCardinality guarantees universe cardinality <= u128::MAX")
    }
}

impl<V: AffineDomain> Interval<V> {
    /// Additive monotone cut-space measure of `self`, returning `Some(zero_delta)`
    /// for empty, `Some(Delta::MAX)` at the inclusive limit, and `None` above it.
    #[inline]
    pub fn measure(&self) -> Option<V::Delta> {
        if self.is_empty() {
            Some(V::zero_delta())
        } else {
            V::cut_measure(&self.lo, &self.hi)
        }
    }
}

// ----------------------------------------------------------------- Pieces

/// Output of binary interval operations (`union`, `difference`,
/// `symmetric_difference`): `0`, `1`, or `2` nonempty maximal intervals in
/// strictly ascending order.
#[derive(Clone, Debug)]
pub enum Pieces<V> {
    /// Empty result (`0` intervals).
    Zero,
    /// Single nonempty interval.
    One(Interval<V>),
    /// Two disjoint, non-connected nonempty intervals (`first.hi < second.lo`).
    Two(Interval<V>, Interval<V>),
}

impl<V: Copy> Copy for Pieces<V> {}

impl<V: OrderedDomain + ExtensionalDomain> PartialEq for Pieces<V> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Zero, Self::Zero) => true,
            (Self::One(a), Self::One(b)) => a == b,
            (Self::Two(a1, a2), Self::Two(b1, b2)) => a1 == b1 && a2 == b2,
            _ => false,
        }
    }
}

impl<V: OrderedDomain + ExtensionalDomain> Eq for Pieces<V> {}

impl<V> Pieces<V> {
    /// Number of nonempty intervals (`0`, `1`, or `2`).
    #[inline]
    pub const fn len(&self) -> usize {
        match self {
            Self::Zero => 0,
            Self::One(_) => 1,
            Self::Two(_, _) => 2,
        }
    }

    /// `true` iff this holds zero intervals.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        matches!(self, Self::Zero)
    }
}

/// Owning iterator over the intervals in [`Pieces<V>`].
#[derive(Clone, Debug)]
pub struct PiecesIter<V> {
    first: Option<Interval<V>>,
    second: Option<Interval<V>>,
}

impl<V> IntoIterator for Pieces<V> {
    type Item = Interval<V>;
    type IntoIter = PiecesIter<V>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::Zero => PiecesIter {
                first: None,
                second: None,
            },
            Self::One(a) => PiecesIter {
                first: Some(a),
                second: None,
            },
            Self::Two(a, b) => PiecesIter {
                first: Some(a),
                second: Some(b),
            },
        }
    }
}

impl<V> Iterator for PiecesIter<V> {
    type Item = Interval<V>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.first.take().or_else(|| self.second.take())
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = usize::from(self.first.is_some()) + usize::from(self.second.is_some());
        (len, Some(len))
    }
}

impl<V> DoubleEndedIterator for PiecesIter<V> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.second.take().or_else(|| self.first.take())
    }
}

impl<V> ExactSizeIterator for PiecesIter<V> {}
impl<V> core::iter::FusedIterator for PiecesIter<V> {}

// ----------------------------------------------------------- IntoInterval

/// Anything that converts into a canonical [`Interval<V>`].
pub trait IntoInterval<V: OrderedDomain> {
    /// Converts `self` into a canonical interval of `V`.
    fn into_interval(self) -> Interval<V>;
}

impl<V: OrderedDomain> IntoInterval<V> for Interval<V> {
    #[inline]
    fn into_interval(self) -> Interval<V> {
        self
    }
}

impl<V: OrderedDomain> IntoInterval<V> for &Interval<V> {
    #[inline]
    fn into_interval(self) -> Interval<V> {
        self.clone()
    }
}

macro_rules! impl_into_interval_std {
    ($($t:ty),* $(,)?) => {$(
        impl<V: OrderedDomain> IntoInterval<V> for $t {
            #[inline]
            fn into_interval(self) -> Interval<V> {
                Interval::from_bounds(self)
            }
        }
    )*};
}

impl_into_interval_std!(
    core::ops::Range<V>,
    core::ops::RangeInclusive<V>,
    core::ops::RangeFrom<V>,
    core::ops::RangeTo<V>,
    core::ops::RangeToInclusive<V>,
    (Bound<V>, Bound<V>),
    core::range::Range<V>,
    core::range::RangeInclusive<V>,
    core::range::RangeFrom<V>,
);

impl<V: OrderedDomain> IntoInterval<V> for core::ops::RangeFull {
    #[inline]
    fn into_interval(self) -> Interval<V> {
        Interval::all()
    }
}

#[inline]
fn min_ref<'a, T: Ord>(a: &'a T, b: &'a T) -> &'a T {
    if a <= b { a } else { b }
}

#[inline]
fn max_ref<'a, T: Ord>(a: &'a T, b: &'a T) -> &'a T {
    if a >= b { a } else { b }
}
