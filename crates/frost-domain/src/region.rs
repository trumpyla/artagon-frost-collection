//! Region traits (`Region`, `Convex`, `BooleanRegion`) and algebraic region
//! carriers (`FiniteSet`, `CyclicInterval`, `LatticeInterval`,
//! `ProductRegion`, and `alloc`-gated `DownSet` / `UpSet`).

use crate::cut::Cut;
use crate::interval::Interval;
use crate::traits::{
    BoundedLattice, CyclicDomain, ExtensionalDomain, FiniteDomain, Lattice, OrderedDomain, Poset,
};
use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;

// ------------------------------------------------------------ region traits

/// A describable subset of a domain, closed under intersection.
pub trait Region: Clone + PartialEq {
    /// Element type of the domain.
    type Value;

    /// The empty region.
    fn empty() -> Self;

    /// The whole domain.
    fn all() -> Self;

    /// `true` iff the region holds no value.
    fn is_empty(&self) -> bool;

    /// `true` iff the region holds every value of the domain.
    fn is_all(&self) -> bool;

    /// `true` iff `v` belongs to `self`.
    fn contains(&self, v: &Self::Value) -> bool;

    /// `true` iff every value of `other` belongs to `self`.
    fn is_superset(&self, other: &Self) -> bool;

    /// `true` iff every value of `self` belongs to `other`.
    #[inline]
    fn is_subset(&self, other: &Self) -> bool {
        other.is_superset(self)
    }

    /// Values belonging to both `self` and `other`.
    #[must_use]
    fn intersection(&self, other: &Self) -> Self;

    /// `true` iff no value belongs to both `self` and `other`.
    #[inline]
    fn is_disjoint(&self, other: &Self) -> bool {
        self.intersection(other).is_empty()
    }
}

/// A [`Region`] family closed under least convex hull.
pub trait Convex: Region {
    /// Smallest region of this type containing both `self` and `other`.
    #[must_use]
    fn hull(&self, other: &Self) -> Self;
}

/// A [`Region`] family forming a Boolean algebra over its declared domain.
pub trait BooleanRegion: Region {
    /// Values belonging to either `self` or `other`.
    #[must_use]
    fn union(&self, other: &Self) -> Self;

    /// Values belonging to `self` and not `other`.
    #[must_use]
    fn difference(&self, other: &Self) -> Self;

    /// Values belonging to exactly one of `self` and `other`.
    #[must_use]
    fn symmetric_difference(&self, other: &Self) -> Self {
        self.difference(other).union(&other.difference(self))
    }

    /// Complement within the declared domain.
    #[must_use]
    fn complement(&self) -> Self;

    /// Relative complement `universe \ self`.
    #[must_use]
    fn complement_in(&self, universe: &Self) -> Self {
        universe.difference(self)
    }
}

// -------------------------------------------------- Interval<V> as Region

impl<V: OrderedDomain + ExtensionalDomain> Region for Interval<V> {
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

impl<V: OrderedDomain + ExtensionalDomain> Convex for Interval<V> {
    #[inline]
    fn hull(&self, other: &Self) -> Self {
        Self::hull(self, other)
    }
}

// ---------------------------------------------------------------- FiniteSet

/// Subset of a [`FiniteDomain`] with `CARDINALITY <= 128` stored as a single
/// `u128` bitmask (`[DOM-FINITE]`).
///
/// Permits empty universes (`CARDINALITY == 0`, e.g. `Infallible` / `Never`),
/// rejects out-of-range `index()` values, and panics consistently if a broken
/// [`FiniteDomain::from_index`] returns `None` for an active index `< CARDINALITY`.
pub struct FiniteSet<V: FiniteDomain> {
    bits: u128,
    _v: PhantomData<V>,
}

#[allow(
    clippy::expl_impl_clone_on_copy,
    reason = "manual Clone avoids unnecessary extra bounds"
)]
impl<V: FiniteDomain> Clone for FiniteSet<V> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<V: FiniteDomain> Copy for FiniteSet<V> {}

impl<V: FiniteDomain> Default for FiniteSet<V> {
    #[inline]
    fn default() -> Self {
        Self::empty()
    }
}

impl<V: FiniteDomain> PartialEq for FiniteSet<V> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl<V: FiniteDomain> Eq for FiniteSet<V> {}

impl<V: FiniteDomain> Hash for FiniteSet<V> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}

impl<V: FiniteDomain + fmt::Debug> fmt::Debug for FiniteSet<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<V: FiniteDomain> FiniteSet<V> {
    const MASK: u128 = {
        assert!(
            V::CARDINALITY <= 128,
            "FiniteSet supports at most 128 values"
        );
        if V::CARDINALITY == 128 {
            u128::MAX
        } else {
            (1u128 << V::CARDINALITY) - 1
        }
    };

    /// Empty subset.
    #[inline]
    pub const fn empty() -> Self {
        let _ = Self::MASK;
        Self {
            bits: 0,
            _v: PhantomData,
        }
    }

    /// Full universe subset.
    #[inline]
    pub const fn all() -> Self {
        Self {
            bits: Self::MASK,
            _v: PhantomData,
        }
    }

    /// Singleton subset `{v}`.
    #[inline]
    pub fn singleton(v: &V) -> Self {
        Self::empty().with(v)
    }

    #[inline]
    fn bit(v: &V) -> u128 {
        let i = v.index();
        assert!(
            i < V::CARDINALITY,
            "FiniteDomain law: index {i} is outside 0..{}",
            V::CARDINALITY
        );
        1u128 << i
    }

    /// Returns `self ∪ {v}`.
    #[inline]
    #[must_use]
    pub fn with(self, v: &V) -> Self {
        Self {
            bits: self.bits | Self::bit(v),
            _v: PhantomData,
        }
    }

    /// Returns `self \ {v}`.
    #[inline]
    #[must_use]
    pub fn without(self, v: &V) -> Self {
        Self {
            bits: self.bits & !Self::bit(v),
            _v: PhantomData,
        }
    }

    /// `true` iff `v` is a member.
    #[inline]
    pub fn contains(&self, v: &V) -> bool {
        (self.bits & Self::bit(v)) != 0
    }

    /// Union `self ∪ other`.
    #[inline]
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            bits: self.bits | other.bits,
            _v: PhantomData,
        }
    }

    /// Intersection `self ∩ other`.
    #[inline]
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self {
            bits: self.bits & other.bits,
            _v: PhantomData,
        }
    }

    /// Set difference `self \ other`.
    #[inline]
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self {
            bits: self.bits & !other.bits,
            _v: PhantomData,
        }
    }

    /// Symmetric difference `self Δ other`.
    #[inline]
    #[must_use]
    pub const fn symmetric_difference(self, other: Self) -> Self {
        Self {
            bits: self.bits ^ other.bits,
            _v: PhantomData,
        }
    }

    /// Complement within `0..CARDINALITY`.
    #[inline]
    #[must_use]
    pub const fn complement(self) -> Self {
        Self {
            bits: (!self.bits) & Self::MASK,
            _v: PhantomData,
        }
    }

    /// Number of members.
    #[inline]
    pub const fn count(&self) -> u128 {
        self.bits.count_ones() as u128
    }

    /// `true` iff empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.bits == 0
    }

    /// `true` iff equal to [`Self::all`].
    #[inline]
    pub const fn is_all(&self) -> bool {
        self.bits == Self::MASK
    }

    /// `true` iff every member of `other` is in `self`.
    #[inline]
    pub const fn is_superset(&self, other: &Self) -> bool {
        (other.bits & !self.bits) == 0
    }

    /// `true` iff every member of `self` is in `other`.
    #[inline]
    pub const fn is_subset(&self, other: &Self) -> bool {
        other.is_superset(self)
    }

    /// `true` iff no member lies in both sets.
    #[inline]
    pub const fn is_disjoint(&self, other: &Self) -> bool {
        (self.bits & other.bits) == 0
    }

    /// Iterates members in ascending index order.
    ///
    /// # Panics
    /// Panics if [`FiniteDomain::from_index`] violates its bijection law by
    /// returning `None` for an index `< V::CARDINALITY`.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = V> + '_ {
        let mut bits = self.bits;
        core::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let idx = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            Some(V::from_index(idx).unwrap_or_else(|| {
                panic!(
                    "FiniteDomain law: from_index({idx}) returned None inside 0..{}",
                    V::CARDINALITY
                )
            }))
        })
    }
}

impl<V: FiniteDomain> FromIterator<V> for FiniteSet<V> {
    fn from_iter<I: IntoIterator<Item = V>>(iter: I) -> Self {
        iter.into_iter().fold(Self::empty(), |s, v| s.with(&v))
    }
}

impl<V: FiniteDomain> Region for FiniteSet<V> {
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
        Self::intersection(*self, *other)
    }

    #[inline]
    fn is_disjoint(&self, other: &Self) -> bool {
        Self::is_disjoint(self, other)
    }
}

impl<V: FiniteDomain> BooleanRegion for FiniteSet<V> {
    #[inline]
    fn union(&self, other: &Self) -> Self {
        Self::union(*self, *other)
    }

    #[inline]
    fn difference(&self, other: &Self) -> Self {
        Self::difference(*self, *other)
    }

    #[inline]
    fn symmetric_difference(&self, other: &Self) -> Self {
        Self::symmetric_difference(*self, *other)
    }

    #[inline]
    fn complement(&self) -> Self {
        Self::complement(*self)
    }
}

// ----------------------------------------------------------- CyclicInterval

/// A single arc of a [`CyclicDomain`] that may wrap past the end of the cycle
/// (`[DOM-CYCLE]`).
///
/// Stored as at most two canonical linear intervals (`head`, `tail`):
/// - `closed(a, a)` denotes the singleton `{a}`.
/// - `full()` (alias `all()`) denotes the whole circle.
/// - `closed(b, a)` with `b > a` wraps around `[b, MAX] ∪ [MIN, a]`, collapsing
///   to `full()` when the two arcs meet.
#[derive(Clone, Debug)]
pub struct CyclicInterval<V> {
    head: Interval<V>,
    tail: Interval<V>,
}

impl<V: Copy> Copy for CyclicInterval<V> {}

impl<V> Default for CyclicInterval<V> {
    #[inline]
    fn default() -> Self {
        Self::empty()
    }
}

impl<V: OrderedDomain + ExtensionalDomain> PartialEq for CyclicInterval<V> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.head == other.head && self.tail == other.tail
    }
}

impl<V: OrderedDomain + ExtensionalDomain> Eq for CyclicInterval<V> {}

impl<V: OrderedDomain + ExtensionalDomain + Hash> Hash for CyclicInterval<V> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.head.hash(state);
        self.tail.hash(state);
    }
}

impl<V> CyclicInterval<V> {
    /// Empty cyclic interval.
    #[inline]
    pub const fn empty() -> Self {
        Self {
            head: Interval::empty(),
            tail: Interval::empty(),
        }
    }

    /// Full circle containing every value of the cyclic domain.
    #[inline]
    pub const fn full() -> Self {
        Self {
            head: Interval::all(),
            tail: Interval::empty(),
        }
    }

    /// Alias for [`Self::full`].
    #[inline]
    pub const fn all() -> Self {
        Self::full()
    }

    /// `true` iff empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.head.is_empty()
    }

    /// `true` iff equal to the full circle.
    #[inline]
    pub const fn is_full(&self) -> bool {
        self.head.is_all() && self.tail.is_empty()
    }

    /// Alias for [`Self::is_full`].
    #[inline]
    pub const fn is_all(&self) -> bool {
        self.is_full()
    }

    /// `true` iff the arc wraps past the cycle seam.
    #[inline]
    pub const fn wraps(&self) -> bool {
        !self.tail.is_empty()
    }

    /// The one or two underlying linear intervals (`tail` is empty unless wrapping).
    #[inline]
    pub const fn linear_intervals(&self) -> [&Interval<V>; 2] {
        [&self.head, &self.tail]
    }
}

impl<V: CyclicDomain> CyclicInterval<V> {
    fn from_pieces([head, tail]: [Interval<V>; 2]) -> Self {
        if tail.is_empty() {
            return Self { head, tail };
        }
        if head.is_empty() {
            return Self {
                head: tail,
                tail: head,
            };
        }
        if tail.hi() >= head.lo() {
            return Self::full();
        }
        Self { head, tail }
    }

    /// Closed arc `[a, b]` going forward around the cycle.
    ///
    /// `closed(a, a)` is the singleton `{a}`; `closed(b, a)` with `b > a` wraps
    /// around the seam.
    #[inline]
    pub fn closed(a: V, b: V) -> Self {
        Self::from_pieces(V::wrap_closed(a, b))
    }

    /// Half-open arc `[a, b)` going forward around the cycle; empty when `a == b`.
    #[inline]
    pub fn closed_open(a: V, b: V) -> Self {
        Self::from_pieces(V::wrap_closed_open(a, b))
    }

    /// Open arc `(a, b)` going forward around the cycle; empty when `a == b`.
    #[inline]
    pub fn open(a: V, b: V) -> Self {
        if a <= b {
            Self::from_pieces([Interval::open(a, b), Interval::empty()])
        } else {
            Self::from_pieces([Interval::greater_than(a), Interval::less_than(b)])
        }
    }

    /// Half-open arc `(a, b]` going forward around the cycle; empty when `a == b`.
    #[inline]
    pub fn open_closed(a: V, b: V) -> Self {
        if a <= b {
            Self::from_pieces([Interval::open_closed(a, b), Interval::empty()])
        } else {
            Self::from_pieces([Interval::greater_than(a), Interval::at_most(b)])
        }
    }

    /// `true` iff `v` lies in the cyclic interval.
    #[inline]
    pub fn contains(&self, v: &V) -> bool {
        self.head.contains(v) || self.tail.contains(v)
    }

    /// Complement within the cycle (always a single [`CyclicInterval`]).
    #[must_use]
    pub fn complement(&self) -> Self {
        if self.is_empty() {
            return Self::full();
        }
        if self.is_full() {
            return Self::empty();
        }
        if self.wraps() {
            let piece = Interval::new(self.tail.hi().clone(), self.head.lo().clone());
            return Self {
                head: piece,
                tail: Interval::empty(),
            };
        }
        Self::from_pieces([
            Interval::new(self.head.hi().clone(), Cut::Top),
            Interval::new(Cut::Bottom, self.head.lo().clone()),
        ])
    }
}

// ---------------------------------------------------------- LatticeInterval

/// Closed interval `{ x | lo <= x <= hi }` over a partial order / lattice
/// (`[DOM-POSET]`, `[DOM-LATTICE]`).
///
/// Method bounds are graduated by algebraic structure:
/// - [`Poset`] for `new`, `contains`, `is_subset`, `is_superset`
/// - [`Lattice`] for `intersection`, `hull`, `is_disjoint`
/// - [`BoundedLattice`] for `all`, `is_all`, `up_from`, `down_from`, [`Region`], [`Convex`]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LatticeInterval<V>(Option<(V, V)>);

impl<V> Default for LatticeInterval<V> {
    #[inline]
    fn default() -> Self {
        Self::empty()
    }
}

impl<V> LatticeInterval<V> {
    /// Empty lattice interval.
    #[inline]
    pub const fn empty() -> Self {
        Self(None)
    }

    /// `true` iff empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// Returns `Some((lo, hi))`, or `None` when empty.
    #[inline]
    pub const fn bounds(&self) -> Option<(&V, &V)> {
        match &self.0 {
            Some((a, b)) => Some((a, b)),
            None => None,
        }
    }
}

impl<V: Poset> LatticeInterval<V> {
    /// Builds `[lo, hi]`; empty unless `lo <= hi` in the partial order.
    #[inline]
    pub fn new(lo: V, hi: V) -> Self {
        Self(lo.leq(&hi).then_some((lo, hi)))
    }

    /// `true` iff `lo <= v <= hi`.
    #[inline]
    pub fn contains(&self, v: &V) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(lo, hi)| lo.leq(v) && v.leq(hi))
    }

    /// `true` iff every member of `other` lies in `self`.
    #[inline]
    pub fn is_superset(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some((lo, hi)), Some((a, b))) => lo.leq(a) && b.leq(hi),
        }
    }

    /// `true` iff every member of `self` lies in `other`.
    #[inline]
    pub fn is_subset(&self, other: &Self) -> bool {
        other.is_superset(self)
    }
}

impl<V: Lattice> LatticeInterval<V> {
    /// Intersection `[lo1 ∨ lo2, hi1 ∧ hi2]` (empty if inconsistent).
    #[inline]
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (Some((lo, hi)), Some((a, b))) => Self::new(lo.join(a), hi.meet(b)),
            _ => Self(None),
        }
    }

    /// Least lattice interval containing both `self` and `other`.
    #[inline]
    #[must_use]
    pub fn hull(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (Some((lo, hi)), Some((a, b))) => Self(Some((lo.meet(a), hi.join(b)))),
            (Some(_), None) => self.clone(),
            _ => other.clone(),
        }
    }

    /// `true` iff `self` and `other` have empty intersection.
    #[inline]
    pub fn is_disjoint(&self, other: &Self) -> bool {
        self.intersection(other).is_empty()
    }
}

impl<V: BoundedLattice> LatticeInterval<V> {
    /// Whole bounded lattice `[bottom, top]`.
    #[inline]
    pub fn all() -> Self {
        Self::new(V::bottom(), V::top())
    }

    /// `true` iff equal to `[bottom, top]`.
    #[inline]
    pub fn is_all(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(lo, hi)| *lo == V::bottom() && *hi == V::top())
    }

    /// Principal up-set `[lo, top]`.
    #[inline]
    pub fn up_from(lo: V) -> Self {
        Self::new(lo, V::top())
    }

    /// Principal down-set `[bottom, hi]`.
    #[inline]
    pub fn down_from(hi: V) -> Self {
        Self::new(V::bottom(), hi)
    }
}

impl<V: BoundedLattice> Region for LatticeInterval<V> {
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

impl<V: BoundedLattice> Convex for LatticeInterval<V> {
    #[inline]
    fn hull(&self, other: &Self) -> Self {
        Self::hull(self, other)
    }
}

// ------------------------------------------------------------ ProductRegion

/// Cartesian product `A x B` of two regions.
///
/// The struct carries no bounds so composite types remain nameable in negative
/// trait bounds (such as recursive `SnapshotValue` checks). Empty products are
/// normalized to `(A::empty(), B::empty())`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProductRegion<A, B>(A, B);

impl<A, B> ProductRegion<A, B> {
    /// Borrows the two component regions.
    #[inline]
    pub const fn sides(&self) -> (&A, &B) {
        (&self.0, &self.1)
    }

    /// Unwraps into the component regions.
    #[inline]
    pub fn into_sides(self) -> (A, B) {
        (self.0, self.1)
    }
}

impl<A: Region, B: Region> ProductRegion<A, B> {
    /// Constructs `a x b`, normalizing any empty factor to the unique empty product.
    #[inline]
    pub fn new(a: A, b: B) -> Self {
        if a.is_empty() || b.is_empty() {
            Self(A::empty(), B::empty())
        } else {
            Self(a, b)
        }
    }
}

impl<A: Region, B: Region> Region for ProductRegion<A, B> {
    type Value = (A::Value, B::Value);

    #[inline]
    fn empty() -> Self {
        Self(A::empty(), B::empty())
    }

    #[inline]
    fn all() -> Self {
        Self::new(A::all(), B::all())
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[inline]
    fn is_all(&self) -> bool {
        (self.0.is_all() && self.1.is_all())
            || (self.is_empty() && (A::all().is_empty() || B::all().is_empty()))
    }

    #[inline]
    fn contains(&self, v: &Self::Value) -> bool {
        self.0.contains(&v.0) && self.1.contains(&v.1)
    }

    #[inline]
    fn is_superset(&self, other: &Self) -> bool {
        other.is_empty() || (self.0.is_superset(&other.0) && self.1.is_superset(&other.1))
    }

    #[inline]
    fn intersection(&self, other: &Self) -> Self {
        Self::new(self.0.intersection(&other.0), self.1.intersection(&other.1))
    }

    #[inline]
    fn is_disjoint(&self, other: &Self) -> bool {
        self.0.is_disjoint(&other.0) || self.1.is_disjoint(&other.1)
    }
}

impl<A: Convex, B: Convex> Convex for ProductRegion<A, B> {
    #[inline]
    fn hull(&self, other: &Self) -> Self {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        Self(self.0.hull(&other.0), self.1.hull(&other.1))
    }
}

// -------------------------------------------------- alloc: DownSet & UpSet

#[cfg(feature = "alloc")]
mod order_sets {
    use crate::traits::{BoundedLattice, Lattice, Poset};
    use alloc::vec::Vec;

    /// Downward-closed set `{ x | exists m in maximal: x <= m }` stored as the
    /// antichain of its maximal generators (`[DOM-POSET]`).
    #[derive(Clone, Debug)]
    pub struct DownSet<V> {
        maximal: Vec<V>,
    }

    impl<V> Default for DownSet<V> {
        #[inline]
        fn default() -> Self {
            Self {
                maximal: Vec::new(),
            }
        }
    }

    impl<V: Poset> DownSet<V> {
        /// Empty down-set.
        #[inline]
        pub const fn empty() -> Self {
            Self {
                maximal: Vec::new(),
            }
        }

        /// Inserts `v` and everything below it; returns `false` if already covered.
        pub fn insert(&mut self, v: V) -> bool {
            if self.contains(&v) {
                return false;
            }
            self.maximal.retain(|m| !m.leq(&v));
            self.maximal.push(v);
            true
        }

        /// `true` iff `v <= m` for some maximal generator `m`.
        #[inline]
        pub fn contains(&self, v: &V) -> bool {
            self.maximal.iter().any(|m| v.leq(m))
        }

        /// `true` iff empty.
        #[inline]
        pub const fn is_empty(&self) -> bool {
            self.maximal.is_empty()
        }

        /// Maximal generators (an antichain, in unspecified order).
        #[inline]
        pub fn generators(&self) -> &[V] {
            &self.maximal
        }

        /// `true` iff every member of `self` is in `other`.
        #[inline]
        pub fn is_subset(&self, other: &Self) -> bool {
            self.maximal.iter().all(|m| other.contains(m))
        }

        /// `true` iff every member of `other` is in `self`.
        #[inline]
        pub fn is_superset(&self, other: &Self) -> bool {
            other.is_subset(self)
        }

        /// Union `self ∪ other`.
        #[must_use]
        pub fn union(&self, other: &Self) -> Self {
            let mut out = self.clone();
            for m in &other.maximal {
                out.insert(m.clone());
            }
            out
        }
    }

    impl<V: Lattice> DownSet<V> {
        /// Intersection `down(A) ∩ down(B) = down({ a ∧ b })`.
        #[must_use]
        pub fn intersection(&self, other: &Self) -> Self {
            let mut out = Self::empty();
            for a in &self.maximal {
                for b in &other.maximal {
                    out.insert(a.meet(b));
                }
            }
            out
        }
    }

    impl<V: BoundedLattice> DownSet<V> {
        /// Full down-set generated by `V::top()`.
        #[inline]
        pub fn all() -> Self {
            let mut s = Self::empty();
            s.insert(V::top());
            s
        }

        /// `true` iff this down-set covers `V::top()`.
        #[inline]
        pub fn is_all(&self) -> bool {
            self.contains(&V::top())
        }
    }

    impl<V: Poset> PartialEq for DownSet<V> {
        #[inline]
        fn eq(&self, other: &Self) -> bool {
            self.maximal.len() == other.maximal.len()
                && self.is_subset(other)
                && other.is_subset(self)
        }
    }

    impl<V: Poset> Eq for DownSet<V> {}

    impl<V: Poset> FromIterator<V> for DownSet<V> {
        fn from_iter<I: IntoIterator<Item = V>>(iter: I) -> Self {
            let mut s = Self::empty();
            for v in iter {
                s.insert(v);
            }
            s
        }
    }

    /// Upward-closed set `{ x | exists m in minimal: m <= x }` stored as the
    /// antichain of its minimal generators (`[DOM-POSET]`).
    #[derive(Clone, Debug)]
    pub struct UpSet<V> {
        minimal: Vec<V>,
    }

    impl<V> Default for UpSet<V> {
        #[inline]
        fn default() -> Self {
            Self {
                minimal: Vec::new(),
            }
        }
    }

    impl<V: Poset> UpSet<V> {
        /// Empty up-set.
        #[inline]
        pub const fn empty() -> Self {
            Self {
                minimal: Vec::new(),
            }
        }

        /// Inserts `v` and everything above it; returns `false` if already covered.
        pub fn insert(&mut self, v: V) -> bool {
            if self.contains(&v) {
                return false;
            }
            self.minimal.retain(|m| !v.leq(m));
            self.minimal.push(v);
            true
        }

        /// `true` iff `m <= v` for some minimal generator `m`.
        #[inline]
        pub fn contains(&self, v: &V) -> bool {
            self.minimal.iter().any(|m| m.leq(v))
        }

        /// `true` iff empty.
        #[inline]
        pub const fn is_empty(&self) -> bool {
            self.minimal.is_empty()
        }

        /// Minimal generators (an antichain, in unspecified order).
        #[inline]
        pub fn generators(&self) -> &[V] {
            &self.minimal
        }

        /// `true` iff every member of `self` is in `other`.
        #[inline]
        pub fn is_subset(&self, other: &Self) -> bool {
            self.minimal.iter().all(|m| other.contains(m))
        }

        /// `true` iff every member of `other` is in `self`.
        #[inline]
        pub fn is_superset(&self, other: &Self) -> bool {
            other.is_subset(self)
        }

        /// Union `self ∪ other`.
        #[must_use]
        pub fn union(&self, other: &Self) -> Self {
            let mut out = self.clone();
            for m in &other.minimal {
                out.insert(m.clone());
            }
            out
        }
    }

    impl<V: Lattice> UpSet<V> {
        /// Intersection `up(A) ∩ up(B) = up({ a ∨ b })`.
        #[must_use]
        pub fn intersection(&self, other: &Self) -> Self {
            let mut out = Self::empty();
            for a in &self.minimal {
                for b in &other.minimal {
                    out.insert(a.join(b));
                }
            }
            out
        }
    }

    impl<V: BoundedLattice> UpSet<V> {
        /// Full up-set generated by `V::bottom()`.
        #[inline]
        pub fn all() -> Self {
            let mut s = Self::empty();
            s.insert(V::bottom());
            s
        }

        /// `true` iff this up-set covers `V::bottom()`.
        #[inline]
        pub fn is_all(&self) -> bool {
            self.contains(&V::bottom())
        }
    }

    impl<V: Poset> PartialEq for UpSet<V> {
        #[inline]
        fn eq(&self, other: &Self) -> bool {
            self.minimal.len() == other.minimal.len()
                && self.is_subset(other)
                && other.is_subset(self)
        }
    }

    impl<V: Poset> Eq for UpSet<V> {}

    impl<V: Poset> FromIterator<V> for UpSet<V> {
        fn from_iter<I: IntoIterator<Item = V>>(iter: I) -> Self {
            let mut s = Self::empty();
            for v in iter {
                s.insert(v);
            }
            s
        }
    }
}

#[cfg(feature = "alloc")]
pub use order_sets::{DownSet, UpSet};
