//! Three-valued membership ([`Knowledge`]), proven unary and pairwise set facts
//! ([`SetFacts`], [`PairRelation`]), knowledge-annotated borrowed views
//! ([`KnownSetView`]), and context-bound results ([`ContextBound`],
//! [`Completeness`]).
//!
//! # Laws enforced
//! - **`[KNOW-BOUNDS]`:** A bounded view `[L, U]` represents an unknown logical
//!   set `S` satisfying `L ⊆ S ⊆ U`. Combining views propagates bounds using
//!   monotone/antitone transfer rules that match the strong Kleene three-valued
//!   connectives on [`Knowledge`] pointwise.
//! - **`[CTX-KEY]`:** [`ContextBound`] yields a stored value only for an equal
//!   context and never upgrades [`Completeness`]. Combining two context-bound
//!   values checks context equality before invoking any combinator callback,
//!   ensuring empty-operand shortcuts never hide context mismatches.

use alloc::collections::BTreeSet;
use core::fmt;
use core::iter::FusedIterator;
use core::marker::PhantomData;

#[cfg(feature = "std")]
use crate::family::FrozenHashSet;
use crate::family::{FrozenOrderedSet, MutableOrderedSet};
use crate::read::{
    BatchContains, ElementType, Elements, Len, OrderedElements, SetContains, SetGet,
};
use crate::set_view::{
    CountBounds, CountOverflow, Difference, Intersection, Leaf, NodeBounds, NodeContains, NodeItem,
    SetNode, SetSource, SetView, SetViewIter, SymmetricDifference, Union, view,
};

// ---------------------------------------------------------------------------
// Strong Kleene three-valued membership (`[KNOW-BOUNDS]`)
// ---------------------------------------------------------------------------

/// Pointwise three-valued membership state under incomplete set knowledge
/// `[L, U]` (`L ⊆ S ⊆ U`).
///
/// The combinators [`or`](Self::or), [`and`](Self::and),
/// [`and_not`](Self::and_not), [`xor`](Self::xor), and [`not`](Self::not)
/// implement the strong Kleene connectives corresponding to union,
/// intersection, difference, symmetric difference, and complement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub enum Knowledge {
    /// Definitely belongs to the logical set (`k ∈ L`).
    Member,
    /// Neither proven present nor proven absent (`k ∉ L` and `k ∈ U`).
    Possible,
    /// Definitely absent from the logical set (`k ∉ U`).
    NonMember,
}

impl Knowledge {
    /// Lift an exact Boolean membership result into [`Knowledge`].
    #[inline]
    pub const fn from_bool(present: bool) -> Self {
        if present {
            Self::Member
        } else {
            Self::NonMember
        }
    }

    #[inline]
    const fn rank(self) -> u8 {
        match self {
            Self::NonMember => 0,
            Self::Possible => 1,
            Self::Member => 2,
        }
    }

    #[inline]
    const fn from_rank(rank: u8) -> Self {
        match rank {
            0 => Self::NonMember,
            1 => Self::Possible,
            _ => Self::Member,
        }
    }

    /// Strong Kleene negation (`Member <-> NonMember`, `Possible -> Possible`).
    #[inline]
    pub const fn not(self) -> Self {
        Self::from_rank(2 - self.rank())
    }

    /// Strong Kleene disjunction corresponding to set union (`A ∪ B`).
    #[inline]
    pub const fn or(self, other: Self) -> Self {
        let a = self.rank();
        let b = other.rank();
        Self::from_rank(if a > b { a } else { b })
    }

    /// Strong Kleene conjunction corresponding to set intersection (`A ∩ B`).
    #[inline]
    pub const fn and(self, other: Self) -> Self {
        let a = self.rank();
        let b = other.rank();
        Self::from_rank(if a < b { a } else { b })
    }

    /// Strong Kleene difference corresponding to `A \ B` (`self ∧ ¬other`).
    ///
    /// Note that `Member.and_not(Possible)` yields [`Self::Possible`], never
    /// [`Self::Member`]: an incomplete negative operand cannot prove absence.
    #[inline]
    pub const fn and_not(self, other: Self) -> Self {
        self.and(other.not())
    }

    /// Strong Kleene exclusive-or corresponding to symmetric difference
    /// (`A △ B = (A \ B) ∪ (B \ A)`).
    #[inline]
    pub const fn xor(self, other: Self) -> Self {
        self.and_not(other).or(other.and_not(self))
    }

    /// Returns `true` if the key is a proven member.
    #[inline]
    pub const fn is_member(self) -> bool {
        matches!(self, Self::Member)
    }

    /// Returns `true` if membership is uncertain.
    #[inline]
    pub const fn is_possible(self) -> bool {
        matches!(self, Self::Possible)
    }

    /// Returns `true` if the key is a proven non-member.
    #[inline]
    pub const fn is_non_member(self) -> bool {
        matches!(self, Self::NonMember)
    }

    /// Returns `true` if membership is settled (`Member` or `NonMember`).
    #[inline]
    pub const fn is_certain(self) -> bool {
        !self.is_possible()
    }

    /// Returns `true` if the key is not proven absent (`Member` or `Possible`).
    #[inline]
    pub const fn may_be_member(self) -> bool {
        !self.is_non_member()
    }
}

impl fmt::Display for Knowledge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Member => f.write_str("Member"),
            Self::Possible => f.write_str("Possible"),
            Self::NonMember => f.write_str("NonMember"),
        }
    }
}

// ---------------------------------------------------------------------------
// Proven pairwise set relations (`PairRelation`)
// ---------------------------------------------------------------------------

/// Proven binary relationship between a left set `A` and a right set `B`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub enum PairRelation {
    /// No structural relationship between `A` and `B` is proven.
    Unknown,
    /// Proven `A ∩ B = ∅`.
    Disjoint,
    /// Proven `A ⊆ B`.
    Subset,
    /// Proven `B ⊆ A` (equivalently `A ⊇ B`).
    Superset,
    /// Proven `A = B` (both `A ⊆ B` and `B ⊆ A`).
    Equal,
}

impl PairRelation {
    /// Swap the orientation of a relation from `(A, B)` to `(B, A)`.
    #[inline]
    pub const fn flip(self) -> Self {
        match self {
            Self::Subset => Self::Superset,
            Self::Superset => Self::Subset,
            other => other,
        }
    }

    /// Returns `true` when `self` proves `A ∩ B = ∅`.
    #[inline]
    pub const fn implies_disjoint(self) -> bool {
        matches!(self, Self::Disjoint)
    }

    /// Returns `true` when `self` proves `A ⊆ B`.
    #[inline]
    pub const fn implies_subset(self) -> bool {
        matches!(self, Self::Subset | Self::Equal)
    }

    /// Returns `true` when `self` proves `B ⊆ A`.
    #[inline]
    pub const fn implies_superset(self) -> bool {
        matches!(self, Self::Superset | Self::Equal)
    }

    /// Returns `true` when `self` proves `A = B`.
    #[inline]
    pub const fn implies_equal(self) -> bool {
        matches!(self, Self::Equal)
    }

    /// Prove a sound relation in O(1) from ordered minimum/maximum endpoints.
    ///
    /// Empty endpoints prove `Equal` (both empty), `Subset` (left empty, right
    /// non-empty), or `Superset` (left non-empty, right empty). Non-overlapping
    /// closed intervals (`left_max < right_min` or `right_max < left_min`)
    /// prove [`Self::Disjoint`]. Overlapping intervals return [`Self::Unknown`].
    #[inline]
    pub fn from_ordered_endpoints<T: Ord>(left: Option<(&T, &T)>, right: Option<(&T, &T)>) -> Self {
        match (left, right) {
            (None, None) => Self::Equal,
            (None, Some(_)) => Self::Subset,
            (Some(_), None) => Self::Superset,
            (Some((l_min, l_max)), Some((r_min, r_max))) => {
                if l_max < r_min || r_max < l_min {
                    Self::Disjoint
                } else {
                    Self::Unknown
                }
            }
        }
    }

    /// Machine-verify the strongest exact [`PairRelation`] between two
    /// [`FrozenOrderedSet`]s, using an O(1) endpoint fast path for empty or
    /// non-overlapping ranges.
    pub fn prove_from_ordered_sets<T: Ord>(
        left: &FrozenOrderedSet<T>,
        right: &FrozenOrderedSet<T>,
    ) -> Self {
        let fast = Self::from_ordered_endpoints(
            left.first().zip(left.last()),
            right.first().zip(right.last()),
        );
        if fast != Self::Unknown {
            return fast;
        }
        let l_sub_r = left.is_subset(right);
        let r_sub_l = right.is_subset(left);
        match (l_sub_r, r_sub_l) {
            (true, true) => Self::Equal,
            (true, false) => Self::Subset,
            (false, true) => Self::Superset,
            (false, false) => {
                if left.is_disjoint(right) {
                    Self::Disjoint
                } else {
                    Self::Unknown
                }
            }
        }
    }

    /// Machine-verify the strongest exact [`PairRelation`] between two
    /// enumerable [`SetView`]s.
    pub fn prove_from_views<'s, L, R>(left: &'s SetView<L>, right: &'s SetView<R>) -> Self
    where
        L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
        L::Item: 's,
        R: SetNode<'s, Item = L::Item> + NodeContains<<L as NodeItem>::Item>,
    {
        let l_sub_r = left.is_subset(right);
        let r_sub_l = right.is_subset(left);
        match (l_sub_r, r_sub_l) {
            (true, true) => Self::Equal,
            (true, false) => Self::Subset,
            (false, true) => Self::Superset,
            (false, false) => {
                if left.is_disjoint(right) {
                    Self::Disjoint
                } else {
                    Self::Unknown
                }
            }
        }
    }
}

impl fmt::Display for PairRelation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Unknown => f.write_str("Unknown"),
            Self::Disjoint => f.write_str("Disjoint"),
            Self::Subset => f.write_str("Subset"),
            Self::Superset => f.write_str("Superset"),
            Self::Equal => f.write_str("Equal"),
        }
    }
}

// ---------------------------------------------------------------------------
// Proven unary structural facts (`SetFacts`)
// ---------------------------------------------------------------------------

const fn max_u128(a: u128, b: u128) -> u128 {
    if a > b { a } else { b }
}

const fn min_u128(a: u128, b: u128) -> u128 {
    if a < b { a } else { b }
}

const fn gap_u128(lower: u128, upper: Option<u128>) -> u128 {
    match upper {
        Some(u) => lower.saturating_sub(u),
        None => 0,
    }
}

/// Sound structural facts proven for a set or set expression: cardinality
/// bounds (including emptiness, non-emptiness, and exact length) and whether
/// traversal is guaranteed strictly ascending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub struct SetFacts {
    bounds: CountBounds,
    sorted_ascending: bool,
}

impl Default for SetFacts {
    fn default() -> Self {
        Self::unknown()
    }
}

impl SetFacts {
    /// Trivial sound facts when nothing is known about cardinality or order.
    #[inline]
    pub const fn unknown() -> Self {
        Self {
            bounds: CountBounds::unbounded(),
            sorted_ascending: false,
        }
    }

    /// Proven empty set (`|S| = 0`, vacuously strictly ascending).
    #[inline]
    pub const fn empty() -> Self {
        Self {
            bounds: CountBounds::empty(),
            sorted_ascending: true,
        }
    }

    /// Proven exact cardinality and sortedness.
    #[inline]
    pub const fn exact(count: u128, sorted_ascending: bool) -> Self {
        Self {
            bounds: CountBounds::exact(count),
            sorted_ascending: sorted_ascending || count == 0,
        }
    }

    /// Construct facts from sound [`CountBounds`] and proven sortedness.
    #[inline]
    pub const fn with_bounds(bounds: CountBounds, sorted_ascending: bool) -> Self {
        let is_empty = matches!(bounds.upper(), Some(0));
        Self {
            bounds,
            sorted_ascending: sorted_ascending || is_empty,
        }
    }

    /// Construct facts from sound [`CountBounds`] with unknown traversal order.
    #[inline]
    pub const fn from_bounds(bounds: CountBounds) -> Self {
        Self::with_bounds(bounds, false)
    }

    /// Sound cardinality bounds for this set.
    #[inline]
    pub const fn bounds(self) -> CountBounds {
        self.bounds
    }

    /// Returns `true` when traversal is proven strictly ascending.
    #[inline]
    pub const fn is_sorted_ascending(self) -> bool {
        self.sorted_ascending
    }

    /// Returns `true` when the set is proven empty (`upper == Some(0)`).
    #[inline]
    pub const fn is_known_empty(self) -> bool {
        matches!(self.bounds.upper(), Some(0))
    }

    /// Returns `true` when the set is proven non-empty (`lower > 0`).
    #[inline]
    pub const fn is_known_non_empty(self) -> bool {
        self.bounds.lower() > 0
    }

    /// Returns the proven exact cardinality when `lower == upper`.
    #[inline]
    pub const fn exact_cardinality(self) -> Option<u128> {
        self.bounds.exact_count()
    }

    /// Combine two independent sound fact records for the same logical set,
    /// keeping the tighter bounds and stronger sortedness fact.
    #[inline]
    pub const fn narrow(self, other: Self) -> Self {
        let lower = max_u128(self.bounds.lower(), other.bounds.lower());
        let upper = match (self.bounds.upper(), other.bounds.upper()) {
            (Some(a), Some(b)) => Some(min_u128(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        Self::with_bounds(
            CountBounds::new(lower, upper),
            self.sorted_ascending || other.sorted_ascending,
        )
    }

    /// Propagate sound facts across `self ∪ other` under a proven
    /// [`PairRelation`].
    #[inline]
    pub const fn union(self, other: Self, relation: PairRelation) -> Self {
        if self.is_known_empty() {
            return other;
        }
        if other.is_known_empty() {
            return self;
        }
        let bounds = match relation {
            PairRelation::Unknown => self.bounds.union(other.bounds),
            PairRelation::Disjoint => {
                let lower = self.bounds.lower().saturating_add(other.bounds.lower());
                let upper = match (self.bounds.upper(), other.bounds.upper()) {
                    (Some(a), Some(b)) => a.checked_add(b),
                    _ => None,
                };
                CountBounds::new(lower, upper)
            }
            PairRelation::Subset => other.bounds,
            PairRelation::Superset | PairRelation::Equal => self.bounds,
        };
        // A general `UnionIter` streams all of left then non-overlapping right,
        // so sortedness survives only if right contributes nothing (Superset/Equal)
        // or one side is empty (handled above).
        let sorted = match relation {
            PairRelation::Superset | PairRelation::Equal => self.sorted_ascending,
            PairRelation::Unknown | PairRelation::Disjoint | PairRelation::Subset => false,
        };
        Self::with_bounds(bounds, sorted)
    }

    /// Propagate sound facts across `self ∩ other` under a proven
    /// [`PairRelation`].
    #[inline]
    pub const fn intersection(self, other: Self, relation: PairRelation) -> Self {
        if self.is_known_empty() || other.is_known_empty() || relation.implies_disjoint() {
            return Self::empty();
        }
        let bounds = match relation {
            PairRelation::Unknown => self.bounds.intersection(other.bounds),
            PairRelation::Disjoint => CountBounds::empty(),
            PairRelation::Subset | PairRelation::Equal => self.bounds,
            PairRelation::Superset => other.bounds,
        };
        // `IntersectionIter` filters left in left's traversal order; a
        // subsequence of a strictly ascending traversal remains ascending.
        Self::with_bounds(bounds, self.sorted_ascending)
    }

    /// Propagate sound facts across `self \ other` under a proven
    /// [`PairRelation`].
    #[inline]
    pub const fn difference(self, other: Self, relation: PairRelation) -> Self {
        if self.is_known_empty() || relation.implies_subset() {
            return Self::empty();
        }
        if other.is_known_empty() || relation.implies_disjoint() {
            return self;
        }
        let bounds = match relation {
            PairRelation::Unknown => self.bounds.difference(other.bounds),
            PairRelation::Disjoint => self.bounds,
            PairRelation::Subset | PairRelation::Equal => CountBounds::empty(),
            PairRelation::Superset => {
                // Since `other ⊆ self`, `|self \ other| = |self| - |other|`.
                let lower = gap_u128(self.bounds.lower(), other.bounds.upper());
                let upper = match self.bounds.upper() {
                    Some(u) => Some(u.saturating_sub(other.bounds.lower())),
                    None => None,
                };
                CountBounds::new(lower, upper)
            }
        };
        // `DifferenceIter` filters left in left's traversal order.
        Self::with_bounds(bounds, self.sorted_ascending)
    }

    /// Propagate sound facts across `self △ other` under a proven
    /// [`PairRelation`].
    #[inline]
    pub const fn symmetric_difference(self, other: Self, relation: PairRelation) -> Self {
        if relation.implies_equal() {
            return Self::empty();
        }
        if self.is_known_empty() {
            return other;
        }
        if other.is_known_empty() {
            return self;
        }
        let bounds = match relation {
            PairRelation::Unknown => self.bounds.symmetric_difference(other.bounds),
            PairRelation::Disjoint => {
                let lower = self.bounds.lower().saturating_add(other.bounds.lower());
                let upper = match (self.bounds.upper(), other.bounds.upper()) {
                    (Some(a), Some(b)) => a.checked_add(b),
                    _ => None,
                };
                CountBounds::new(lower, upper)
            }
            PairRelation::Subset => {
                // `self ⊆ other` => `self △ other = other \ self`.
                other.difference(self, PairRelation::Superset).bounds
            }
            PairRelation::Superset => {
                // `other ⊆ self` => `self △ other = self \ other`.
                self.difference(other, PairRelation::Superset).bounds
            }
            PairRelation::Equal => CountBounds::empty(),
        };
        let sorted = match relation {
            PairRelation::Subset => other.sorted_ascending,
            PairRelation::Superset => self.sorted_ascending,
            PairRelation::Unknown | PairRelation::Disjoint => false,
            PairRelation::Equal => true,
        };
        Self::with_bounds(bounds, sorted)
    }
}

// ---------------------------------------------------------------------------
// Zero-sized empty `SetSource` (`EmptySet<T>`)
// ---------------------------------------------------------------------------

/// Zero-sized empty finite set over element type `T`.
///
/// Implements [`SetSource`], [`Elements`], [`OrderedElements`], [`Len`],
/// [`SetContains`], [`SetGet`], and [`BatchContains`] with zero allocation.
pub struct EmptySet<T>(PhantomData<fn() -> T>);

impl<T> EmptySet<T> {
    /// Construct a zero-sized empty set value.
    #[inline]
    pub const fn new() -> Self {
        Self(PhantomData)
    }

    /// Borrow a `'static` zero-sized empty set reference for any element type
    /// `T`.
    #[inline]
    pub const fn shared<'a>() -> &'a Self {
        const { &Self(PhantomData) }
    }
}

impl<T> Default for EmptySet<T> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Clone for EmptySet<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for EmptySet<T> {}

impl<T> PartialEq for EmptySet<T> {
    #[inline]
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl<T> Eq for EmptySet<T> {}

impl<T> core::hash::Hash for EmptySet<T> {
    #[inline]
    fn hash<H: core::hash::Hasher>(&self, _state: &mut H) {}
}

impl<T> fmt::Debug for EmptySet<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EmptySet")
    }
}

impl<T> ElementType for EmptySet<T> {
    type Item = T;
}

impl<T> SetSource for EmptySet<T> {}

impl<T> Len for EmptySet<T> {
    #[inline]
    fn len(&self) -> usize {
        0
    }
}

impl<T> Elements for EmptySet<T> {
    type Iter<'a>
        = core::iter::Empty<&'a T>
    where
        Self: 'a;

    #[inline]
    fn elements(&self) -> Self::Iter<'_> {
        core::iter::empty()
    }
}

impl<T> OrderedElements for EmptySet<T> {
    #[inline]
    fn first_element(&self) -> Option<&Self::Item> {
        None
    }

    #[inline]
    fn last_element(&self) -> Option<&Self::Item> {
        None
    }
}

impl<T, Q: ?Sized> SetContains<Q> for EmptySet<T> {
    #[inline]
    fn contains(&self, _query: &Q) -> bool {
        false
    }
}

impl<T, Q: ?Sized> BatchContains<Q> for EmptySet<T> {}

impl<T, Q: ?Sized> SetGet<Q> for EmptySet<T> {
    #[inline]
    fn get(&self, _query: &Q) -> Option<&Self::Item> {
        None
    }
}

/// Construct a zero-allocation empty [`SetView`] over element type `T`.
#[inline]
pub const fn empty_view<'a, T>() -> SetView<Leaf<'a, EmptySet<T>>> {
    view(EmptySet::shared())
}

// ---------------------------------------------------------------------------
// Upper-bound markers & checked epistemic error (`KnownSetView`)
// ---------------------------------------------------------------------------

/// Marker indicating an exact [`KnownSetView`] whose upper bound equals its
/// lower bound (`L = S = U`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExactUpper;

/// Marker indicating a [`KnownSetView`] with no finite upper bound (`L ⊆ S`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Unbounded;

/// Error returned when [`KnownSetView::try_new_checked`] detects a lower-bound
/// witness absent from the upper bound, violating `[KNOW-BOUNDS]` (`L ⊆ U`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InvalidKnowledgeBounds {
    /// At least one element in `lower` is not contained in `upper`.
    LowerNotSubsetOfUpper,
}

impl fmt::Display for InvalidKnowledgeBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::LowerNotSubsetOfUpper => {
                f.write_str("knowledge lower bound is not a subset of upper bound (L ⊆ U violated)")
            }
        }
    }
}

impl core::error::Error for InvalidKnowledgeBounds {}

/// Fused iterator over an exact [`KnownSetView`] that short-circuits
/// immediately when [`SetFacts::is_known_empty`] holds.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct KnownExactIter<'s, L>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    inner: Option<SetViewIter<'s, L>>,
    remaining: CountBounds,
}

impl<'s, L> fmt::Debug for KnownExactIter<'s, L>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KnownExactIter")
            .field("active", &self.inner.is_some())
            .field("remaining", &self.remaining)
            .finish()
    }
}

impl<'s, L> Iterator for KnownExactIter<'s, L>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    type Item = &'s L::Item;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let iter = self.inner.as_mut()?;
        if let Some(item) = iter.next() {
            self.remaining = self.remaining.consume_one();
            Some(item)
        } else {
            self.inner = None;
            self.remaining = CountBounds::empty();
            None
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let Some(iter) = self.inner.as_ref() else {
            return (0, Some(0));
        };
        let (ilo, ihi) = iter.size_hint();
        let (flo, fhi) = self.remaining.to_size_hint();
        let lo = ilo.max(flo);
        let hi = match (ihi, fhi) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        (lo, hi.map(|h| h.max(lo)))
    }
}

impl<'s, L> FusedIterator for KnownExactIter<'s, L>
where
    L: SetNode<'s>,
    L::Item: 's,
{
}

/// Borrowed [`SetView`] annotated with sound structural [`SetFacts`] and
/// optional incomplete upper-bound knowledge (`L ⊆ S ⊆ U`, `[KNOW-BOUNDS]`).
///
/// Three modes are supported without heap allocation:
/// - `KnownSetView<L, ExactUpper>` (default): an exact set view (`L = S = U`)
///   carrying proven [`SetFacts`] that enable O(1) emptiness, cardinality, and
///   relation short-circuits while preserving `[SET-REP]` representatives.
/// - `KnownSetView<L, SetView<U>>`: incomplete finite knowledge (`L ⊆ S ⊆ U`),
///   constructed with checked finite validation
///   ([`try_new_checked`](KnownSetView::try_new_checked)) or an explicit
///   opaque-source constructor
///   ([`from_opaque_bounds`](KnownSetView::from_opaque_bounds)).
/// - `KnownSetView<L, Unbounded>`: lower-bounded knowledge (`L ⊆ S`) with no
///   finite upper bound.
///
/// `KnownSetView` never implements [`SnapshotValue`](crate::SnapshotValue).
#[derive(Clone, Copy, Debug)]
#[must_use = "known set views are lazy and do nothing unless queried or iterated"]
pub struct KnownSetView<L, U = ExactUpper> {
    lower: SetView<L>,
    upper: U,
    facts: SetFacts,
}

impl<L, U> KnownSetView<L, U> {
    /// Sound structural facts proven for the logical set `S`.
    #[inline]
    pub const fn facts(&self) -> SetFacts {
        self.facts
    }

    /// Sound cardinality bounds for the logical set `S`.
    #[inline]
    pub const fn bounds(&self) -> CountBounds {
        self.facts.bounds()
    }

    /// Borrow the lower-bound view (`L ⊆ S`).
    #[inline]
    pub const fn lower_view(&self) -> &SetView<L> {
        &self.lower
    }

    /// Iterate guaranteed members (`L`) without allocation.
    #[inline]
    pub fn certain<'s>(&'s self) -> SetViewIter<'s, L>
    where
        L: SetNode<'s>,
        L::Item: 's,
    {
        self.lower.iter()
    }
}

// ---------------------------------------------------------------------------
// Exact annotated `KnownSetView<L, ExactUpper>`
// ---------------------------------------------------------------------------

impl<L> KnownSetView<L, ExactUpper> {
    /// Wrap an exact [`SetView`] using its [`NodeBounds`] as initial
    /// [`SetFacts`].
    #[inline]
    pub fn exact(view: SetView<L>) -> Self
    where
        L: NodeBounds,
    {
        let facts = SetFacts::from_bounds(view.bounds());
        Self {
            lower: view,
            upper: ExactUpper,
            facts,
        }
    }

    /// Wrap an exact [`SetView`] with caller-supplied sound [`SetFacts`].
    ///
    /// # Semantic invariant
    /// `facts` must be sound for `view` (cardinality bounds must bracket the
    /// true cardinality, and `sorted_ascending` may be `true` only when
    /// `view.iter()` yields strictly ascending elements). An unsound fact record
    /// may yield wrong algebraic results, never undefined behavior.
    #[inline]
    pub const fn exact_with_facts(view: SetView<L>, facts: SetFacts) -> Self {
        Self {
            lower: view,
            upper: ExactUpper,
            facts,
        }
    }

    /// Borrow the underlying [`SetView`].
    #[inline]
    pub const fn as_view(&self) -> &SetView<L> {
        &self.lower
    }

    /// Unwrap the underlying [`SetView`].
    #[inline]
    pub fn into_view(self) -> SetView<L> {
        self.lower
    }

    /// Lift an exact view into a finite bounded view `[L, L]` (`L ⊆ S ⊆ L`).
    #[inline]
    pub const fn as_bounded(self) -> KnownSetView<L, SetView<L>>
    where
        L: Copy,
    {
        KnownSetView {
            lower: self.lower,
            upper: self.lower,
            facts: self.facts,
        }
    }

    /// Forget the upper bound, keeping only the proven lower bound (`L ⊆ S`).
    #[inline]
    pub fn into_unbounded(self) -> KnownSetView<L, Unbounded> {
        KnownSetView {
            lower: self.lower,
            upper: Unbounded,
            facts: SetFacts::with_bounds(
                CountBounds::new(self.facts.bounds().lower(), None),
                false,
            ),
        }
    }

    /// Test membership, short-circuiting to `false` in O(1) when the view is
    /// proven empty.
    #[inline]
    pub fn contains<Q: ?Sized>(&self, query: &Q) -> bool
    where
        L: NodeContains<Q>,
    {
        if self.facts.is_known_empty() {
            return false;
        }
        self.lower.contains(query)
    }

    /// Classify membership of `query` as exact [`Knowledge::Member`] or
    /// [`Knowledge::NonMember`].
    #[inline]
    pub fn classify<Q: ?Sized>(&self, query: &Q) -> Knowledge
    where
        L: NodeContains<Q>,
    {
        Knowledge::from_bool(self.contains(query))
    }

    /// Iterate surviving members, short-circuiting immediately when the view is
    /// proven empty.
    #[inline]
    pub fn iter<'s>(&'s self) -> KnownExactIter<'s, L>
    where
        L: SetNode<'s>,
        L::Item: 's,
    {
        if self.facts.is_known_empty() {
            KnownExactIter {
                inner: None,
                remaining: CountBounds::empty(),
            }
        } else {
            KnownExactIter {
                inner: Some(self.lower.iter()),
                remaining: self.facts.bounds(),
            }
        }
    }

    /// Return `true` if the set is empty, using O(1) [`SetFacts`] shortcuts
    /// before scanning.
    #[inline]
    pub fn is_empty<'s>(&'s self) -> bool
    where
        L: SetNode<'s>,
        L::Item: 's,
    {
        if self.facts.is_known_empty() {
            return true;
        }
        if self.facts.is_known_non_empty() {
            return false;
        }
        self.lower.is_empty()
    }

    /// Count surviving members, returning in O(1) when exact cardinality is
    /// already proven in [`SetFacts`].
    ///
    /// # Errors
    /// Returns [`CountOverflow::ExceedsU128`] if exact enumeration exceeds
    /// `u128::MAX`.
    #[inline]
    pub fn try_count<'s>(&'s self) -> Result<u128, CountOverflow>
    where
        L: SetNode<'s>,
        L::Item: 's,
    {
        if let Some(exact) = self.facts.exact_cardinality() {
            return Ok(exact);
        }
        self.lower.try_count()
    }

    /// Test `self ⊆ other`, using proven [`PairRelation`] and [`SetFacts`]
    /// cardinality shortcuts before scanning.
    pub fn is_subset_with_relation<'s, M>(
        &'s self,
        other: &KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> bool
    where
        L: SetNode<'s>,
        L::Item: 's,
        M: NodeContains<L::Item, Item = L::Item>,
    {
        if relation.implies_subset() || self.facts.is_known_empty() {
            return true;
        }
        if relation.implies_disjoint() && self.facts.is_known_non_empty() {
            return false;
        }
        if let Some(other_upper) = other.facts.bounds().upper()
            && self.facts.bounds().lower() > other_upper
        {
            return false;
        }
        self.lower.is_subset(&other.lower)
    }

    /// Test `self ⊇ other`, using proven [`PairRelation`] and [`SetFacts`]
    /// shortcuts before scanning.
    #[inline]
    pub fn is_superset_with_relation<'s, M>(
        &self,
        other: &'s KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> bool
    where
        M: SetNode<'s>,
        M::Item: 's,
        L: NodeContains<M::Item, Item = M::Item>,
    {
        other.is_subset_with_relation(self, relation.flip())
    }

    /// Test `self ∩ other = ∅`, using proven [`PairRelation`] and [`SetFacts`]
    /// shortcuts before scanning.
    pub fn is_disjoint_with_relation<'s, M>(
        &'s self,
        other: &KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> bool
    where
        L: SetNode<'s>,
        L::Item: 's,
        M: NodeContains<L::Item, Item = L::Item>,
    {
        if relation.implies_disjoint()
            || self.facts.is_known_empty()
            || other.facts.is_known_empty()
        {
            return true;
        }
        if (relation.implies_subset() && self.facts.is_known_non_empty())
            || (relation.implies_superset() && other.facts.is_known_non_empty())
        {
            return false;
        }
        self.lower.is_disjoint(&other.lower)
    }

    /// Lazily combine as `self ∪ other` with unknown pairwise overlap,
    /// propagating [`SetFacts`] and retaining left representatives (`[SET-REP]`).
    #[inline]
    pub fn union<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
    ) -> KnownSetView<Union<L, M>, ExactUpper> {
        self.union_with_relation(other, PairRelation::Unknown)
    }

    /// Lazily combine as `self ∪ other` under a proven [`PairRelation`].
    #[inline]
    pub fn union_with_relation<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> KnownSetView<Union<L, M>, ExactUpper> {
        KnownSetView {
            lower: self.lower.union(other.lower),
            upper: ExactUpper,
            facts: self.facts.union(other.facts, relation),
        }
    }

    /// Lazily combine as `self ∩ other` with unknown pairwise overlap,
    /// propagating [`SetFacts`] and retaining left representatives (`[SET-REP]`).
    #[inline]
    pub fn intersection<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
    ) -> KnownSetView<Intersection<L, M>, ExactUpper> {
        self.intersection_with_relation(other, PairRelation::Unknown)
    }

    /// Lazily combine as `self ∩ other` under a proven [`PairRelation`].
    #[inline]
    pub fn intersection_with_relation<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> KnownSetView<Intersection<L, M>, ExactUpper> {
        KnownSetView {
            lower: self.lower.intersection(other.lower),
            upper: ExactUpper,
            facts: self.facts.intersection(other.facts, relation),
        }
    }

    /// Lazily combine as `self \ other` with unknown pairwise overlap,
    /// propagating [`SetFacts`] and retaining left representatives (`[SET-REP]`).
    #[inline]
    pub fn difference<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
    ) -> KnownSetView<Difference<L, M>, ExactUpper> {
        self.difference_with_relation(other, PairRelation::Unknown)
    }

    /// Lazily combine as `self \ other` under a proven [`PairRelation`].
    #[inline]
    pub fn difference_with_relation<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> KnownSetView<Difference<L, M>, ExactUpper> {
        KnownSetView {
            lower: self.lower.difference(other.lower),
            upper: ExactUpper,
            facts: self.facts.difference(other.facts, relation),
        }
    }

    /// Lazily combine as `self △ other` with unknown pairwise overlap,
    /// propagating [`SetFacts`] and retaining the sole surviving operand's
    /// representative (`[SET-REP]`).
    #[inline]
    pub fn symmetric_difference<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
    ) -> KnownSetView<SymmetricDifference<L, M>, ExactUpper> {
        self.symmetric_difference_with_relation(other, PairRelation::Unknown)
    }

    /// Lazily combine as `self △ other` under a proven [`PairRelation`].
    #[inline]
    pub fn symmetric_difference_with_relation<M>(
        self,
        other: KnownSetView<M, ExactUpper>,
        relation: PairRelation,
    ) -> KnownSetView<SymmetricDifference<L, M>, ExactUpper> {
        KnownSetView {
            lower: self.lower.symmetric_difference(other.lower),
            upper: ExactUpper,
            facts: self.facts.symmetric_difference(other.facts, relation),
        }
    }
}

impl<'a, T> KnownSetView<Leaf<'a, FrozenOrderedSet<T>>, ExactUpper> {
    /// Borrow an exact [`KnownSetView`] over a [`FrozenOrderedSet`] with
    /// machine-verified exact cardinality and ascending-order facts.
    #[inline]
    pub fn from_ordered_set(set: &'a FrozenOrderedSet<T>) -> Self {
        Self {
            lower: view(set),
            upper: ExactUpper,
            facts: SetFacts::exact(set.len() as u128, true),
        }
    }
}

impl<'a, T> KnownSetView<Leaf<'a, MutableOrderedSet<T>>, ExactUpper> {
    /// Borrow an exact [`KnownSetView`] over a [`MutableOrderedSet`] with
    /// machine-verified exact cardinality and ascending-order facts.
    #[inline]
    pub fn from_mutable_ordered_set(set: &'a MutableOrderedSet<T>) -> Self {
        Self {
            lower: view(set),
            upper: ExactUpper,
            facts: SetFacts::exact(set.len() as u128, true),
        }
    }
}

impl<'a, T> KnownSetView<Leaf<'a, BTreeSet<T>>, ExactUpper> {
    /// Borrow an exact [`KnownSetView`] over a [`BTreeSet`] with
    /// machine-verified exact cardinality and ascending-order facts.
    #[inline]
    pub fn from_btree_set(set: &'a BTreeSet<T>) -> Self {
        Self {
            lower: view(set),
            upper: ExactUpper,
            facts: SetFacts::exact(set.len() as u128, true),
        }
    }
}

#[cfg(feature = "std")]
impl<'a, T, S> KnownSetView<Leaf<'a, FrozenHashSet<T, S>>, ExactUpper> {
    /// Borrow an exact [`KnownSetView`] over a [`FrozenHashSet`] with
    /// machine-verified exact cardinality.
    #[inline]
    pub fn from_hash_set(set: &'a FrozenHashSet<T, S>) -> Self {
        Self {
            lower: view(set),
            upper: ExactUpper,
            facts: SetFacts::exact(set.len() as u128, false),
        }
    }
}

impl<T> KnownSetView<Leaf<'static, EmptySet<T>>, ExactUpper> {
    /// Construct a proven-empty exact [`KnownSetView`] over element type `T`.
    #[inline]
    pub const fn from_empty() -> Self {
        Self {
            lower: empty_view(),
            upper: ExactUpper,
            facts: SetFacts::empty(),
        }
    }
}

/// Construct a proven-empty exact [`KnownSetView`] over element type `T`.
#[inline]
pub const fn empty_known_view<T>() -> KnownSetView<Leaf<'static, EmptySet<T>>, ExactUpper> {
    KnownSetView::from_empty()
}

impl<L: NodeItem> ElementType for KnownSetView<L, ExactUpper> {
    type Item = L::Item;
}

impl<L: NodeContains<Q>, Q: ?Sized> SetContains<Q> for KnownSetView<L, ExactUpper> {
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        Self::contains(self, query)
    }
}

impl<L: NodeContains<Q>, Q: ?Sized> BatchContains<Q> for KnownSetView<L, ExactUpper> {}

impl<'s, L> IntoIterator for &'s KnownSetView<L, ExactUpper>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    type Item = &'s L::Item;
    type IntoIter = KnownExactIter<'s, L>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// ---------------------------------------------------------------------------
// Finite bounded epistemic `KnownSetView<L, SetView<U>>` (`[KNOW-BOUNDS]`)
// ---------------------------------------------------------------------------

/// Type alias for the `[KNOW-BOUNDS]` symmetric difference of two finite
/// bounded [`KnownSetView`]s.
pub type BoundedSymmetricDifference<L, U, L2, U2> = KnownSetView<
    Union<Difference<L, U2>, Difference<L2, U>>,
    SetView<Union<Difference<U, L2>, Difference<U2, L>>>,
>;

/// Type alias for the `[KNOW-BOUNDS]` difference of a finite bounded
/// [`KnownSetView`] minus an [`Unbounded`] view (`[∅, U_A \ L_B]`).
pub type BoundedUnboundedDifference<L, U, L2> =
    KnownSetView<Leaf<'static, EmptySet<<L as NodeItem>::Item>>, SetView<Difference<U, L2>>>;

impl<L, U> KnownSetView<L, SetView<U>> {
    /// Checked finite constructor validating `lower ⊆ upper` (`[KNOW-BOUNDS]`)
    /// over arbitrary borrowed [`SetView`] expressions.
    ///
    /// # Errors
    /// Returns [`InvalidKnowledgeBounds::LowerNotSubsetOfUpper`] if any member
    /// of `lower` is absent from `upper`.
    pub fn try_new_checked<'s>(
        lower: &'s SetView<L>,
        upper: &'s SetView<U>,
    ) -> Result<Self, InvalidKnowledgeBounds>
    where
        L: Copy + SetNode<'s> + NodeBounds,
        L::Item: 's,
        U: Copy + NodeContains<L::Item, Item = L::Item> + NodeBounds,
    {
        if !lower.is_subset(upper) {
            return Err(InvalidKnowledgeBounds::LowerNotSubsetOfUpper);
        }
        let lb = lower.bounds();
        let ub = upper.bounds();
        let facts = SetFacts::from_bounds(CountBounds::new(lb.lower(), ub.upper()));
        Ok(Self {
            lower: *lower,
            upper: *upper,
            facts,
        })
    }

    /// Construct a finite bounded view over opaque or membership-only sources
    /// where `lower ⊆ upper` cannot be enumerated eagerly.
    ///
    /// # Semantic invariant
    /// Callers must ensure every logical member of `lower` is also contained in
    /// `upper`. Violating `L ⊆ U` breaks three-valued monotonicity but never
    /// causes undefined behavior.
    #[inline]
    pub const fn from_opaque_bounds(lower: SetView<L>, upper: SetView<U>) -> Self {
        Self {
            lower,
            upper,
            facts: SetFacts::unknown(),
        }
    }

    /// Construct a finite bounded view over opaque sources together with
    /// sound caller-supplied [`SetFacts`].
    #[inline]
    pub const fn from_opaque_bounds_with_facts(
        lower: SetView<L>,
        upper: SetView<U>,
        facts: SetFacts,
    ) -> Self {
        Self {
            lower,
            upper,
            facts,
        }
    }

    /// Borrow the upper-bound view (`S ⊆ U`).
    #[inline]
    pub const fn upper_view(&self) -> &SetView<U> {
        &self.upper
    }

    /// Forget the finite upper bound, returning a lower-bounded [`Unbounded`]
    /// view.
    #[inline]
    pub fn into_unbounded(self) -> KnownSetView<L, Unbounded> {
        KnownSetView {
            lower: self.lower,
            upper: Unbounded,
            facts: SetFacts::with_bounds(
                CountBounds::new(self.facts.bounds().lower(), None),
                false,
            ),
        }
    }

    /// Classify `query` into three-valued [`Knowledge`] (`Member` if `q ∈ L`,
    /// `Possible` if `q ∈ U \ L`, `NonMember` if `q ∉ U`).
    #[inline]
    pub fn classify<Q: ?Sized>(&self, query: &Q) -> Knowledge
    where
        L: NodeContains<Q>,
        U: NodeContains<Q>,
    {
        if self.facts.is_known_empty() {
            return Knowledge::NonMember;
        }
        if self.lower.contains(query) {
            Knowledge::Member
        } else if self.upper.contains(query) {
            Knowledge::Possible
        } else {
            Knowledge::NonMember
        }
    }

    /// Iterate possible members (`U`) without allocation.
    #[inline]
    pub fn possible<'s>(&'s self) -> SetViewIter<'s, U>
    where
        U: SetNode<'s>,
        U::Item: 's,
    {
        self.upper.iter()
    }

    /// Returns `true` when the upper bound `U` is empty (proving `S = ∅`).
    #[inline]
    pub fn is_definitely_empty<'s>(&'s self) -> bool
    where
        U: SetNode<'s>,
        U::Item: 's,
    {
        if self.facts.is_known_empty() {
            return true;
        }
        if self.facts.is_known_non_empty() {
            return false;
        }
        self.upper.is_empty()
    }

    /// Returns `true` when the lower bound `L` is non-empty (proving `S ≠ ∅`).
    #[inline]
    pub fn is_definitely_non_empty<'s>(&'s self) -> bool
    where
        L: SetNode<'s>,
        L::Item: 's,
    {
        if self.facts.is_known_non_empty() {
            return true;
        }
        if self.facts.is_known_empty() {
            return false;
        }
        !self.lower.is_empty()
    }

    /// Sound `[KNOW-BOUNDS]` union: `[L_A ∪ L_B, U_A ∪ U_B]`.
    #[inline]
    pub fn union<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> KnownSetView<Union<L, L2>, SetView<Union<U, U2>>> {
        let lower_min = max_u128(self.facts.bounds().lower(), other.facts.bounds().lower());
        let upper_max = match (self.facts.bounds().upper(), other.facts.bounds().upper()) {
            (Some(a), Some(b)) => a.checked_add(b),
            _ => None,
        };
        KnownSetView {
            lower: self.lower.union(other.lower),
            upper: self.upper.union(other.upper),
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, upper_max)),
        }
    }

    /// Sound `[KNOW-BOUNDS]` intersection: `[L_A ∩ L_B, U_A ∩ U_B]`.
    #[inline]
    pub fn intersection<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> KnownSetView<Intersection<L, L2>, SetView<Intersection<U, U2>>> {
        let upper_max = match (self.facts.bounds().upper(), other.facts.bounds().upper()) {
            (Some(a), Some(b)) => Some(min_u128(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        KnownSetView {
            lower: self.lower.intersection(other.lower),
            upper: self.upper.intersection(other.upper),
            facts: SetFacts::from_bounds(CountBounds::new(0, upper_max)),
        }
    }

    /// Sound `[KNOW-BOUNDS]` difference: `[L_A \ U_B, U_A \ L_B]`.
    ///
    /// Notice the antitone swap on the right operand: definite membership in
    /// `A \ B` requires exclusion from `U_B`, not merely absence from `L_B`.
    #[inline]
    pub fn difference<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> KnownSetView<Difference<L, U2>, SetView<Difference<U, L2>>> {
        let lower_min = gap_u128(self.facts.bounds().lower(), other.facts.bounds().upper());
        let upper_max = self.facts.bounds().upper();
        KnownSetView {
            lower: self.lower.difference(other.upper),
            upper: self.upper.difference(other.lower),
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, upper_max)),
        }
    }

    /// Sound `[KNOW-BOUNDS]` symmetric difference:
    /// `[(L_A \ U_B) ∪ (L_B \ U_A), (U_A \ L_B) ∪ (U_B \ L_A)]`.
    #[inline]
    pub fn symmetric_difference<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> BoundedSymmetricDifference<L, U, L2, U2>
    where
        L: Copy,
        U: Copy,
        L2: Copy,
        U2: Copy,
    {
        let left_only_lo = gap_u128(self.facts.bounds().lower(), other.facts.bounds().upper());
        let right_only_lo = gap_u128(other.facts.bounds().lower(), self.facts.bounds().upper());
        let lower_min = max_u128(left_only_lo, right_only_lo);
        let upper_max = match (self.facts.bounds().upper(), other.facts.bounds().upper()) {
            (Some(a), Some(b)) => a.checked_add(b),
            _ => None,
        };
        let lower = self
            .lower
            .difference(other.upper)
            .union(other.lower.difference(self.upper));
        let upper = self
            .upper
            .difference(other.lower)
            .union(other.upper.difference(self.lower));
        KnownSetView {
            lower,
            upper,
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, upper_max)),
        }
    }

    /// Sound union with an [`Unbounded`] view: `[L_A ∪ L_B, Unbounded]`.
    #[inline]
    pub fn union_with_unbounded<L2>(
        self,
        other: KnownSetView<L2, Unbounded>,
    ) -> KnownSetView<Union<L, L2>, Unbounded> {
        let lower_min = max_u128(self.facts.bounds().lower(), other.facts.bounds().lower());
        KnownSetView {
            lower: self.lower.union(other.lower),
            upper: Unbounded,
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, None)),
        }
    }

    /// Sound intersection with an [`Unbounded`] view: `[L_A ∩ L_B, U_A]`.
    ///
    /// Because `S_A ⊆ U_A`, the finite upper bound `U_A` bounds `S_A ∩ S_B`
    /// even when `B` has no known upper bound.
    #[inline]
    pub fn intersection_with_unbounded<L2>(
        self,
        other: KnownSetView<L2, Unbounded>,
    ) -> KnownSetView<Intersection<L, L2>, SetView<U>> {
        KnownSetView {
            lower: self.lower.intersection(other.lower),
            upper: self.upper,
            facts: SetFacts::from_bounds(CountBounds::new(0, self.facts.bounds().upper())),
        }
    }

    /// Sound difference against an [`Unbounded`] subtrahend:
    /// `[∅, U_A \ L_B]`.
    ///
    /// Because `B` has no finite upper bound (`U_B = ∞`), no member of `A` can
    /// be proven absent from `B`, so the definite lower bound collapses to `∅`
    /// while definite members of `B` (`L_B`) are still excluded from the upper
    /// bound.
    #[inline]
    pub fn difference_against_unbounded<L2>(
        self,
        other: KnownSetView<L2, Unbounded>,
    ) -> BoundedUnboundedDifference<L, U, L2>
    where
        L: NodeItem,
    {
        KnownSetView {
            lower: empty_view(),
            upper: self.upper.difference(other.lower),
            facts: SetFacts::from_bounds(CountBounds::new(0, self.facts.bounds().upper())),
        }
    }
}

impl<'a, SL, SU> KnownSetView<Leaf<'a, SL>, SetView<Leaf<'a, SU>>>
where
    SL: SetSource + Elements + ?Sized,
    SU: SetSource<Item = SL::Item> + Elements + SetContains<SL::Item> + ?Sized,
{
    /// Checked finite constructor validating `lower ⊆ upper` (`[KNOW-BOUNDS]`)
    /// directly from two borrowed [`SetSource`] collections.
    ///
    /// # Errors
    /// Returns [`InvalidKnowledgeBounds::LowerNotSubsetOfUpper`] if any member
    /// of `lower` is absent from `upper`.
    pub fn try_from_sets(lower: &'a SL, upper: &'a SU) -> Result<Self, InvalidKnowledgeBounds> {
        if !lower.elements().all(|item| upper.contains(item)) {
            return Err(InvalidKnowledgeBounds::LowerNotSubsetOfUpper);
        }
        let lb = CountBounds::from_size_hint(lower.elements().size_hint());
        let ub = CountBounds::from_size_hint(upper.elements().size_hint());
        let facts = SetFacts::from_bounds(CountBounds::new(lb.lower(), ub.upper()));
        Ok(Self {
            lower: view(lower),
            upper: view(upper),
            facts,
        })
    }
}

// ---------------------------------------------------------------------------
// Lower-bounded `KnownSetView<L, Unbounded>` (`L ⊆ S`)
// ---------------------------------------------------------------------------

impl<L> KnownSetView<L, Unbounded> {
    /// Construct an unbounded view (`L ⊆ S`) deriving its cardinality lower
    /// bound from `lower.bounds()`.
    #[inline]
    pub fn unbounded(lower: SetView<L>) -> Self
    where
        L: NodeBounds,
    {
        let lb = lower.bounds().lower();
        Self {
            lower,
            upper: Unbounded,
            facts: SetFacts::from_bounds(CountBounds::new(lb, None)),
        }
    }

    /// Construct an unbounded view (`L ⊆ S`) over an opaque lower-bound view
    /// without requiring [`NodeBounds`].
    #[inline]
    pub const fn unbounded_opaque(lower: SetView<L>) -> Self {
        Self {
            lower,
            upper: Unbounded,
            facts: SetFacts::unknown(),
        }
    }

    /// Classify `query` as [`Knowledge::Member`] when `q ∈ L`, or
    /// [`Knowledge::Possible`] otherwise (absence cannot be proved without a
    /// finite upper bound).
    #[inline]
    pub fn classify<Q: ?Sized>(&self, query: &Q) -> Knowledge
    where
        L: NodeContains<Q>,
    {
        if self.lower.contains(query) {
            Knowledge::Member
        } else {
            Knowledge::Possible
        }
    }

    /// Returns `true` when the proven lower bound `L` is non-empty.
    #[inline]
    pub fn is_definitely_non_empty<'s>(&'s self) -> bool
    where
        L: SetNode<'s>,
        L::Item: 's,
    {
        if self.facts.is_known_non_empty() {
            return true;
        }
        !self.lower.is_empty()
    }

    /// Sound union of two unbounded views: `[L_A ∪ L_B, Unbounded]`.
    #[inline]
    pub fn union<L2>(
        self,
        other: KnownSetView<L2, Unbounded>,
    ) -> KnownSetView<Union<L, L2>, Unbounded> {
        let lower_min = max_u128(self.facts.bounds().lower(), other.facts.bounds().lower());
        KnownSetView {
            lower: self.lower.union(other.lower),
            upper: Unbounded,
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, None)),
        }
    }

    /// Sound union with a finite bounded view: `[L_A ∪ L_B, Unbounded]`.
    #[inline]
    pub fn union_bounded<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> KnownSetView<Union<L, L2>, Unbounded> {
        let lower_min = max_u128(self.facts.bounds().lower(), other.facts.bounds().lower());
        KnownSetView {
            lower: self.lower.union(other.lower),
            upper: Unbounded,
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, None)),
        }
    }

    /// Sound intersection of two unbounded views: `[L_A ∩ L_B, Unbounded]`.
    #[inline]
    pub fn intersection<L2>(
        self,
        other: KnownSetView<L2, Unbounded>,
    ) -> KnownSetView<Intersection<L, L2>, Unbounded> {
        KnownSetView {
            lower: self.lower.intersection(other.lower),
            upper: Unbounded,
            facts: SetFacts::unknown(),
        }
    }

    /// Sound intersection with a finite bounded view: `[L_A ∩ L_B, U_B]`.
    #[inline]
    pub fn intersection_bounded<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> KnownSetView<Intersection<L, L2>, SetView<U2>> {
        KnownSetView {
            lower: self.lower.intersection(other.lower),
            upper: other.upper,
            facts: SetFacts::from_bounds(CountBounds::new(0, other.facts.bounds().upper())),
        }
    }

    /// Sound difference against a finite bounded subtrahend:
    /// `[L_A \ U_B, Unbounded]`.
    #[inline]
    pub fn difference_bounded<L2, U2>(
        self,
        other: KnownSetView<L2, SetView<U2>>,
    ) -> KnownSetView<Difference<L, U2>, Unbounded> {
        let lower_min = gap_u128(self.facts.bounds().lower(), other.facts.bounds().upper());
        KnownSetView {
            lower: self.lower.difference(other.upper),
            upper: Unbounded,
            facts: SetFacts::from_bounds(CountBounds::new(lower_min, None)),
        }
    }

    /// Sound difference against an unbounded subtrahend: `[∅, Unbounded]`.
    #[inline]
    pub fn difference_unbounded<L2>(
        self,
        _other: KnownSetView<L2, Unbounded>,
    ) -> KnownSetView<Leaf<'static, EmptySet<L::Item>>, Unbounded>
    where
        L: NodeItem,
    {
        KnownSetView {
            lower: empty_view(),
            upper: Unbounded,
            facts: SetFacts::unknown(),
        }
    }
}

// ---------------------------------------------------------------------------
// Context-bound results (`[CTX-KEY]`: `Completeness`, `ContextBound`)
// ---------------------------------------------------------------------------

/// Completion status of a context-bound computed value (`[CTX-KEY]`).
///
/// Reuse never upgrades status: [`Completeness::Incomplete`] and
/// [`Completeness::Conditional`] never silently promote to
/// [`Completeness::Complete`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub enum Completeness {
    /// Complete result covering every relevant source under the bound context.
    Complete,
    /// Partial or truncated result (e.g., budget stop or missing source read).
    Incomplete,
    /// Result depends on external conditions not resolved within the collection
    /// layer.
    Conditional,
}

impl Completeness {
    /// Combine two completeness statuses without ever upgrading either side.
    ///
    /// `Incomplete` dominates `Conditional`, and both dominate `Complete`.
    #[inline]
    pub const fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Complete, Self::Complete) => Self::Complete,
            (Self::Incomplete, _) | (_, Self::Incomplete) => Self::Incomplete,
            (Self::Conditional, _) | (_, Self::Conditional) => Self::Conditional,
        }
    }

    /// Returns `true` only for [`Self::Complete`].
    #[inline]
    pub const fn is_complete(self) -> bool {
        matches!(self, Self::Complete)
    }
}

impl fmt::Display for Completeness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Complete => f.write_str("Complete"),
            Self::Incomplete => f.write_str("Incomplete"),
            Self::Conditional => f.write_str("Conditional"),
        }
    }
}

/// Error returned when combining two [`ContextBound`] values produced under
/// non-equal contexts (`[CTX-KEY]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ContextMismatch {
    /// The two operands carry unequal producing contexts.
    IncompatibleContext,
}

impl fmt::Display for ContextMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::IncompatibleContext => {
                f.write_str("context-bound operands carry incompatible contexts")
            }
        }
    }
}

impl core::error::Error for ContextMismatch {}

/// Prepared value tagged with its full producing context and [`Completeness`]
/// status (`[CTX-KEY]`).
///
/// A `ContextBound<C, T>` answers queries only when the caller supplies a
/// context `c == &self.context`, and never upgrades [`Completeness`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContextBound<C, T> {
    context: C,
    completeness: Completeness,
    value: T,
}

impl<C, T> ContextBound<C, T> {
    /// Bind `value` to its producing `context` and `completeness`.
    #[inline]
    pub const fn new(context: C, completeness: Completeness, value: T) -> Self {
        Self {
            context,
            completeness,
            value,
        }
    }

    /// Bind a [`Completeness::Complete`] value to `context`.
    #[inline]
    pub const fn complete(context: C, value: T) -> Self {
        Self::new(context, Completeness::Complete, value)
    }

    /// Borrow the producing context key.
    #[inline]
    pub const fn context(&self) -> &C {
        &self.context
    }

    /// Observed completeness status of the bound value.
    #[inline]
    pub const fn completeness(&self) -> Completeness {
        self.completeness
    }

    /// Transform the bound value while preserving both `context` and
    /// `completeness` without upgrading status.
    #[inline]
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> ContextBound<C, U> {
        ContextBound {
            context: self.context,
            completeness: self.completeness,
            value: f(self.value),
        }
    }
}

impl<C: Eq, T> ContextBound<C, T> {
    /// Retrieve the value and its [`Completeness`] only when `context` equals
    /// the producing context.
    #[inline]
    pub fn get(&self, context: &C) -> Option<(&T, Completeness)> {
        if &self.context == context {
            Some((&self.value, self.completeness))
        } else {
            None
        }
    }

    /// Retrieve the value only when `context` equals the producing context AND
    /// the status is [`Completeness::Complete`].
    #[inline]
    pub fn get_complete(&self, context: &C) -> Option<&T> {
        if &self.context == context && self.completeness.is_complete() {
            Some(&self.value)
        } else {
            None
        }
    }

    /// Consume and unwrap `(value, completeness)` only when `context` equals
    /// the producing context.
    #[inline]
    pub fn into_value(self, context: &C) -> Option<(T, Completeness)> {
        if &self.context == context {
            Some((self.value, self.completeness))
        } else {
            None
        }
    }

    /// Combine two context-bound values after validating context equality first.
    ///
    /// Context compatibility is checked **before** invoking `combine`, so
    /// empty-operand shortcuts can never silently mask a mismatched context.
    ///
    /// # Errors
    /// Returns [`ContextMismatch::IncompatibleContext`] if
    /// `self.context != other.context`.
    #[inline]
    pub fn try_combine<U, W>(
        self,
        other: ContextBound<C, U>,
        combine: impl FnOnce(T, U) -> W,
    ) -> Result<ContextBound<C, W>, ContextMismatch> {
        if self.context != other.context {
            return Err(ContextMismatch::IncompatibleContext);
        }
        let completeness = self.completeness.combine(other.completeness);
        Ok(ContextBound {
            context: self.context,
            completeness,
            value: combine(self.value, other.value),
        })
    }
}
