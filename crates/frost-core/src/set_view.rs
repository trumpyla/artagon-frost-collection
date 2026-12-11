//! Borrowed set views ([`SetView`]), finite-set opt-in ([`SetSource`]),
//! sound cardinality bounds ([`CountBounds`]), and (`alloc`) runtime-built
//! arena set expressions (`PreparedSetExpr`).
//!
//! # Architecture
//! - **Core-only typed views (`no_std`, zero `alloc`):** [`view`], [`SetView`],
//!   [`SetSource`], [`CountBounds`], [`CountOverflow`], and the expression nodes
//!   [`Leaf`], [`Union`], [`Intersection`], [`Difference`], and
//!   [`SymmetricDifference`].
//! - **Representative provenance (`[SET-REP]`):** Binary combinators retain the
//!   left operand's stored representative for union, intersection, and
//!   difference, and the sole surviving operand's representative for symmetric
//!   difference. Traversal order is unspecified.
//! - **Method-level bounds:** Constructing a [`SetView`] requires no `Clone`,
//!   `Default`, `Debug`, `Ord`, `Hash`, `Send`, `Sync`, or `'static` bounds.
//!   Each bound-bearing terminal (`contains`, `iter`, `is_empty`, `try_count`,
//!   `bounds`, `is_subset`, `is_superset`, `is_disjoint`) enforces only the
//!   capabilities required for that terminal plus a common element type across
//!   binary nodes.
//! - **Runtime arena expressions (`alloc`):** `PreparedSetExpr` and
//!   `PreparedSetExprBuilder` evaluate dynamically composed set expressions
//!   over a fixed query domain `Q: ?Sized` iteratively (without recursion),
//!   reusing per-iterator scratch buffers and enforcing explicit node/leaf caps.
//! - **Snapshot boundary:** Expression types ([`SetView`] and
//!   `PreparedSetExpr`) never implement [`SnapshotValue`](crate::SnapshotValue)
//!   or [`SetSource`].

use core::fmt;
use core::iter::{Fuse, FusedIterator};

#[cfg(feature = "alloc")]
use alloc::boxed::Box;
#[cfg(feature = "alloc")]
use alloc::vec::Vec;
#[cfg(feature = "alloc")]
use core::borrow::Borrow;

use crate::Frozen;
use crate::read::{ElementType, Elements, OrderedElements, SetContains};

// ---------------------------------------------------------------------------
// Crate-local node seal (ADR-0022: keeps workspace seal inventory at 22)
// ---------------------------------------------------------------------------

mod private {
    pub trait Sealed {}
}

// ---------------------------------------------------------------------------
// Safe open semantic opt-in: `SetSource`
// ---------------------------------------------------------------------------

/// Safe semantic opt-in marking a finite set whose traversal and membership
/// describe one stable logical set.
///
/// # Semantic contract
/// - Every traversal via [`Elements`] yields each logical member exactly once
///   before its first `None`.
/// - Independent calls to [`Elements::elements`] observe the same finite
///   membership (traversal order is not constrained).
/// - Membership queries via [`SetContains`] and traversal via [`Elements`]
///   agree on one coherent logical identity.
/// - Logical traversal ends at the first `None`; [`SetView`] wraps underlying
///   iterators in [`Fuse`] and never resumes after exhaustion.
///
/// This trait is **safe**, not `unsafe`: an incorrect downstream
/// implementation may yield wrong algebraic results, never undefined behavior.
///
/// Types that allow duplicates (sequences, bags), reconstruct values by copy
/// rather than lending references (encoded integer sets), use lending streams
/// (FST), expose live concurrent mutation, or represent lazy expressions do
/// not implement `SetSource`.
pub trait SetSource: ElementType {}

impl<B: SetSource> SetSource for Frozen<B> {}

#[cfg(feature = "alloc")]
impl<T> SetSource for alloc::collections::BTreeSet<T> {}

#[cfg(feature = "std")]
impl<T, S> SetSource for std::collections::HashSet<T, S> {}

/// Safe semantic opt-in marking a [`SetSource`] whose [`Elements::elements`]
/// traversal yields every stored member in strictly ascending [`Ord`] order,
/// consistent with [`OrderedElements::first_element`] and
/// [`OrderedElements::last_element`].
///
/// [`OrderedElements`] alone promises least and greatest endpoints, not
/// ascending traversal order. Algorithms that perform linear ascending merges
/// or construct sorted representations without re-sorting require
/// `SortedSetSource` instead of [`OrderedElements`].
///
/// This trait is **safe**, not `unsafe`: an incorrect external implementation
/// may yield wrong algebraic results, never undefined behavior.
pub trait SortedSetSource: SetSource + OrderedElements {}

impl<B: SortedSetSource> SortedSetSource for Frozen<B> {}

#[cfg(feature = "alloc")]
impl<T: Ord> SortedSetSource for alloc::collections::BTreeSet<T> {}

// ---------------------------------------------------------------------------
// Cardinality overflow & sound `u128` interval bounds
// ---------------------------------------------------------------------------

/// Error returned when an exact set cardinality exceeds `u128::MAX` or does
/// not fit in `usize`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CountOverflow {
    /// The exact count exceeded `u128::MAX`.
    ExceedsU128,
    /// The exact `u128` count exceeded `usize::MAX`.
    ExceedsUsize {
        /// Exact cardinality that did not fit in `usize`.
        count: u128,
    },
}

impl fmt::Display for CountOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ExceedsU128 => f.write_str("set expression cardinality exceeds u128::MAX"),
            Self::ExceedsUsize { count } => {
                write!(
                    f,
                    "set expression cardinality {count} exceeds usize::MAX ({})",
                    usize::MAX
                )
            }
        }
    }
}

impl core::error::Error for CountOverflow {}

/// Sound lower and optional upper bounds on a set expression's cardinality.
///
/// Invariant: for the actual cardinality `c`, `lower <= c`, and whenever
/// `upper` is `Some(u)`, `c <= u` and `lower <= u`. `upper == None` means no
/// representable `u128` upper bound is known; it does not imply an infinite
/// set or prove that exact counting will overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub struct CountBounds {
    lower: u128,
    upper: Option<u128>,
}

const fn max_u128(a: u128, b: u128) -> u128 {
    if a > b { a } else { b }
}

const fn min_u128(a: u128, b: u128) -> u128 {
    if a < b { a } else { b }
}

const fn gap(lower: u128, upper: Option<u128>) -> u128 {
    match upper {
        Some(u) => lower.saturating_sub(u),
        None => 0,
    }
}

impl CountBounds {
    /// Construct sound cardinality bounds. If `upper` is `Some(u)` with
    /// `u < lower`, `upper` is clamped up to `lower` to preserve `lower <= u`.
    #[inline]
    pub const fn new(lower: u128, upper: Option<u128>) -> Self {
        let clamped_upper = match upper {
            Some(u) => Some(max_u128(lower, u)),
            None => None,
        };
        Self {
            lower,
            upper: clamped_upper,
        }
    }

    /// Exact cardinality bounds `[count, Some(count)]`.
    #[inline]
    pub const fn exact(count: u128) -> Self {
        Self {
            lower: count,
            upper: Some(count),
        }
    }

    /// Exact bounds for an empty set `[0, Some(0)]`.
    #[inline]
    pub const fn empty() -> Self {
        Self::exact(0)
    }

    /// Trivial sound bounds `[0, None]` when no upper bound is known.
    #[inline]
    pub const fn unbounded() -> Self {
        Self {
            lower: 0,
            upper: None,
        }
    }

    /// Construct bounds from an [`Iterator::size_hint`] pair.
    #[inline]
    pub const fn from_size_hint(hint: (usize, Option<usize>)) -> Self {
        let lower = hint.0 as u128;
        let upper = match hint.1 {
            Some(u) => Some(u as u128),
            None => None,
        };
        Self::new(lower, upper)
    }

    /// Guaranteed minimum cardinality (`lower <= actual`).
    #[inline]
    pub const fn lower(self) -> u128 {
        self.lower
    }

    /// Optional guaranteed maximum cardinality (`actual <= upper`).
    #[inline]
    pub const fn upper(self) -> Option<u128> {
        self.upper
    }

    /// Return the exact count when `upper == Some(lower)`.
    #[inline]
    pub const fn exact_count(self) -> Option<u128> {
        match self.upper {
            Some(u) if u == self.lower => Some(u),
            _ => None,
        }
    }

    /// Sound bounds for `self ∪ other` with unknown overlap.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        let lower = max_u128(self.lower, other.lower);
        let upper = match (self.upper, other.upper) {
            (Some(a), Some(b)) => a.checked_add(b),
            _ => None,
        };
        Self { lower, upper }
    }

    /// Sound bounds for `self ∩ other` with unknown overlap.
    #[inline]
    pub const fn intersection(self, other: Self) -> Self {
        let upper = match (self.upper, other.upper) {
            (Some(a), Some(b)) => Some(min_u128(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        Self { lower: 0, upper }
    }

    /// Sound bounds for `self \ other` with unknown overlap.
    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        let lower = gap(self.lower, other.upper);
        Self {
            lower,
            upper: self.upper,
        }
    }

    /// Sound bounds for `self △ other` with unknown overlap.
    #[inline]
    pub const fn symmetric_difference(self, other: Self) -> Self {
        let lower = max_u128(gap(self.lower, other.upper), gap(other.lower, self.upper));
        let upper = match (self.upper, other.upper) {
            (Some(a), Some(b)) => a.checked_add(b),
            _ => None,
        };
        Self { lower, upper }
    }

    /// Advance remaining bounds after emitting one surviving element.
    #[inline]
    pub const fn consume_one(self) -> Self {
        let lower = self.lower.saturating_sub(1);
        let upper = match self.upper {
            Some(u) => Some(u.saturating_sub(1)),
            None => None,
        };
        Self { lower, upper }
    }

    /// Project wide `u128` bounds onto an iterator's `usize` `size_hint`.
    ///
    /// An oversized lower bound saturates at `usize::MAX`; an oversized upper
    /// bound becomes `None`. Values are never truncated.
    #[inline]
    pub fn to_size_hint(self) -> (usize, Option<usize>) {
        let lo = usize::try_from(self.lower).unwrap_or(usize::MAX);
        let hi = self.upper.and_then(|u| usize::try_from(u).ok());
        (lo, hi)
    }
}

// ---------------------------------------------------------------------------
// Crate-sealed node protocols (`NodeItem`, `SetNode`, `NodeContains`, `NodeBounds`)
// ---------------------------------------------------------------------------

/// Crate-sealed protocol identifying the common logical element type of a
/// [`SetView`] expression node.
pub trait NodeItem: private::Sealed {
    /// Logical stored element type of this expression.
    type Item;
}

/// Crate-sealed protocol for borrowed traversal of a [`SetView`] expression node.
pub trait SetNode<'s>: NodeItem + 's
where
    Self::Item: 's,
{
    /// Fused borrowing iterator over surviving members of this node.
    type Iter: Iterator<Item = &'s Self::Item> + FusedIterator;

    /// Start a fresh independent traversal of this node.
    fn node_iter(&'s self) -> Self::Iter;
}

/// Crate-sealed protocol for membership queries on a [`SetView`] expression node.
pub trait NodeContains<Q: ?Sized>: NodeItem {
    /// Return `true` if `query` is a member of this expression node.
    fn node_contains(&self, query: &Q) -> bool;
}

/// Crate-sealed protocol for computing sound [`CountBounds`] on a [`SetView`]
/// expression node.
pub trait NodeBounds: NodeItem {
    /// Compute sound lower and optional upper bounds for this node.
    fn node_bounds(&self) -> CountBounds;
}

// ---------------------------------------------------------------------------
// Expression nodes & typed `SetView` wrapper
// ---------------------------------------------------------------------------

/// Leaf expression node borrowing a [`SetSource`].
#[derive(Debug)]
pub struct Leaf<'a, S: ?Sized>(&'a S);

impl<S: ?Sized> Copy for Leaf<'_, S> {}

impl<S: ?Sized> Clone for Leaf<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

/// Binary union node (`left ∪ right`), retaining left representatives on overlap.
#[derive(Clone, Copy, Debug)]
pub struct Union<L, R>(L, R);

/// Binary intersection node (`left ∩ right`), retaining left representatives.
#[derive(Clone, Copy, Debug)]
pub struct Intersection<L, R>(L, R);

/// Binary difference node (`left \ right`), retaining left representatives.
#[derive(Clone, Copy, Debug)]
pub struct Difference<L, R>(L, R);

/// Binary symmetric-difference node (`left △ right`), retaining the sole
/// surviving operand's representative.
#[derive(Clone, Copy, Debug)]
pub struct SymmetricDifference<L, R>(L, R);

impl<S: ?Sized> private::Sealed for Leaf<'_, S> {}
impl<L, R> private::Sealed for Union<L, R> {}
impl<L, R> private::Sealed for Intersection<L, R> {}
impl<L, R> private::Sealed for Difference<L, R> {}
impl<L, R> private::Sealed for SymmetricDifference<L, R> {}

impl<S: SetSource + ?Sized> NodeItem for Leaf<'_, S> {
    type Item = S::Item;
}

impl<L: NodeItem, R: NodeItem<Item = L::Item>> NodeItem for Union<L, R> {
    type Item = L::Item;
}

impl<L: NodeItem, R: NodeItem<Item = L::Item>> NodeItem for Intersection<L, R> {
    type Item = L::Item;
}

impl<L: NodeItem, R: NodeItem<Item = L::Item>> NodeItem for Difference<L, R> {
    type Item = L::Item;
}

impl<L: NodeItem, R: NodeItem<Item = L::Item>> NodeItem for SymmetricDifference<L, R> {
    type Item = L::Item;
}

impl<S: SetSource + SetContains<Q> + ?Sized, Q: ?Sized> NodeContains<Q> for Leaf<'_, S> {
    #[inline]
    fn node_contains(&self, query: &Q) -> bool {
        self.0.contains(query)
    }
}

impl<L, R, Q> NodeContains<Q> for Union<L, R>
where
    Q: ?Sized,
    L: NodeContains<Q>,
    R: NodeContains<Q, Item = L::Item>,
{
    #[inline]
    fn node_contains(&self, query: &Q) -> bool {
        self.0.node_contains(query) || self.1.node_contains(query)
    }
}

impl<L, R, Q> NodeContains<Q> for Intersection<L, R>
where
    Q: ?Sized,
    L: NodeContains<Q>,
    R: NodeContains<Q, Item = L::Item>,
{
    #[inline]
    fn node_contains(&self, query: &Q) -> bool {
        self.0.node_contains(query) && self.1.node_contains(query)
    }
}

impl<L, R, Q> NodeContains<Q> for Difference<L, R>
where
    Q: ?Sized,
    L: NodeContains<Q>,
    R: NodeContains<Q, Item = L::Item>,
{
    #[inline]
    fn node_contains(&self, query: &Q) -> bool {
        self.0.node_contains(query) && !self.1.node_contains(query)
    }
}

impl<L, R, Q> NodeContains<Q> for SymmetricDifference<L, R>
where
    Q: ?Sized,
    L: NodeContains<Q>,
    R: NodeContains<Q, Item = L::Item>,
{
    #[inline]
    fn node_contains(&self, query: &Q) -> bool {
        self.0.node_contains(query) ^ self.1.node_contains(query)
    }
}

impl<S: SetSource + Elements + ?Sized> NodeBounds for Leaf<'_, S> {
    #[inline]
    fn node_bounds(&self) -> CountBounds {
        CountBounds::from_size_hint(self.0.elements().size_hint())
    }
}

impl<L, R> NodeBounds for Union<L, R>
where
    L: NodeBounds,
    R: NodeBounds<Item = L::Item>,
{
    #[inline]
    fn node_bounds(&self) -> CountBounds {
        self.0.node_bounds().union(self.1.node_bounds())
    }
}

impl<L, R> NodeBounds for Intersection<L, R>
where
    L: NodeBounds,
    R: NodeBounds<Item = L::Item>,
{
    #[inline]
    fn node_bounds(&self) -> CountBounds {
        self.0.node_bounds().intersection(self.1.node_bounds())
    }
}

impl<L, R> NodeBounds for Difference<L, R>
where
    L: NodeBounds,
    R: NodeBounds<Item = L::Item>,
{
    #[inline]
    fn node_bounds(&self) -> CountBounds {
        self.0.node_bounds().difference(self.1.node_bounds())
    }
}

impl<L, R> NodeBounds for SymmetricDifference<L, R>
where
    L: NodeBounds,
    R: NodeBounds<Item = L::Item>,
{
    #[inline]
    fn node_bounds(&self) -> CountBounds {
        self.0
            .node_bounds()
            .symmetric_difference(self.1.node_bounds())
    }
}

// ---------------------------------------------------------------------------
// Fused borrowed expression iterators
// ---------------------------------------------------------------------------

/// Fused iterator for a [`Union`] node: yields all left members, then right
/// members absent from the left node.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct UnionIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
    left: Option<L::Iter>,
    right: R::Iter,
    left_ref: &'s L,
    done: bool,
}

impl<'s, L, R> fmt::Debug for UnionIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnionIter")
            .field("in_left", &self.left.is_some())
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'s, L, R> Iterator for UnionIter<'s, L, R>
where
    L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
    type Item = &'s L::Item;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        if let Some(left) = self.left.as_mut() {
            if let Some(item) = left.next() {
                return Some(item);
            }
            self.left = None;
        }
        for item in self.right.by_ref() {
            if !self.left_ref.node_contains(item) {
                return Some(item);
            }
        }
        self.done = true;
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        if let Some(left) = self.left.as_ref() {
            let (l_lo, l_hi) = left.size_hint();
            let (_, r_hi) = self.right.size_hint();
            (l_lo, l_hi.and_then(|a| r_hi.and_then(|b| a.checked_add(b))))
        } else {
            (0, self.right.size_hint().1)
        }
    }
}

impl<'s, L, R> FusedIterator for UnionIter<'s, L, R>
where
    L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
}

/// Fused iterator for an [`Intersection`] node: yields left members present in
/// the right node.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IntersectionIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    left: L::Iter,
    right: &'s R,
    done: bool,
}

impl<'s, L, R> fmt::Debug for IntersectionIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntersectionIter")
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'s, L, R> Iterator for IntersectionIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: NodeContains<L::Item, Item = L::Item>,
{
    type Item = &'s L::Item;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        for item in self.left.by_ref() {
            if self.right.node_contains(item) {
                return Some(item);
            }
        }
        self.done = true;
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        (0, self.left.size_hint().1)
    }
}

impl<'s, L, R> FusedIterator for IntersectionIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: NodeContains<L::Item, Item = L::Item>,
{
}

/// Fused iterator for a [`Difference`] node: yields left members absent from
/// the right node.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct DifferenceIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    left: L::Iter,
    right: &'s R,
    done: bool,
}

impl<'s, L, R> fmt::Debug for DifferenceIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DifferenceIter")
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'s, L, R> Iterator for DifferenceIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: NodeContains<L::Item, Item = L::Item>,
{
    type Item = &'s L::Item;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        for item in self.left.by_ref() {
            if !self.right.node_contains(item) {
                return Some(item);
            }
        }
        self.done = true;
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        (0, self.left.size_hint().1)
    }
}

impl<'s, L, R> FusedIterator for DifferenceIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: NodeContains<L::Item, Item = L::Item>,
{
}

/// Fused iterator for a [`SymmetricDifference`] node: yields left members
/// absent from right, then right members absent from left.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct SymmetricDifferenceIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
    left: Option<L::Iter>,
    right: R::Iter,
    left_ref: &'s L,
    right_ref: &'s R,
    done: bool,
}

impl<'s, L, R> fmt::Debug for SymmetricDifferenceIter<'s, L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SymmetricDifferenceIter")
            .field("in_left", &self.left.is_some())
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'s, L, R> Iterator for SymmetricDifferenceIter<'s, L, R>
where
    L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item> + NodeContains<<L as NodeItem>::Item>,
{
    type Item = &'s L::Item;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        if let Some(left) = self.left.as_mut() {
            for item in left.by_ref() {
                if !self.right_ref.node_contains(item) {
                    return Some(item);
                }
            }
            self.left = None;
        }
        for item in self.right.by_ref() {
            if !self.left_ref.node_contains(item) {
                return Some(item);
            }
        }
        self.done = true;
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        if let Some(left) = self.left.as_ref() {
            let (_, l_hi) = left.size_hint();
            let (_, r_hi) = self.right.size_hint();
            (0, l_hi.and_then(|a| r_hi.and_then(|b| a.checked_add(b))))
        } else {
            (0, self.right.size_hint().1)
        }
    }
}

impl<'s, L, R> FusedIterator for SymmetricDifferenceIter<'s, L, R>
where
    L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item> + NodeContains<<L as NodeItem>::Item>,
{
}

impl<'s, 'a: 's, S> SetNode<'s> for Leaf<'a, S>
where
    S: SetSource + Elements + ?Sized + 's,
    S::Item: 's,
{
    type Iter = Fuse<S::Iter<'s>>;

    #[inline]
    fn node_iter(&'s self) -> Self::Iter {
        let source: &'s S = self.0;
        source.elements().fuse()
    }
}

impl<'s, L, R> SetNode<'s> for Union<L, R>
where
    L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
{
    type Iter = UnionIter<'s, L, R>;

    #[inline]
    fn node_iter(&'s self) -> Self::Iter {
        UnionIter {
            left: Some(self.0.node_iter()),
            right: self.1.node_iter(),
            left_ref: &self.0,
            done: false,
        }
    }
}

impl<'s, L, R> SetNode<'s> for Intersection<L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: NodeContains<L::Item, Item = L::Item> + 's,
{
    type Iter = IntersectionIter<'s, L, R>;

    #[inline]
    fn node_iter(&'s self) -> Self::Iter {
        IntersectionIter {
            left: self.0.node_iter(),
            right: &self.1,
            done: false,
        }
    }
}

impl<'s, L, R> SetNode<'s> for Difference<L, R>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: NodeContains<L::Item, Item = L::Item> + 's,
{
    type Iter = DifferenceIter<'s, L, R>;

    #[inline]
    fn node_iter(&'s self) -> Self::Iter {
        DifferenceIter {
            left: self.0.node_iter(),
            right: &self.1,
            done: false,
        }
    }
}

impl<'s, L, R> SetNode<'s> for SymmetricDifference<L, R>
where
    L: SetNode<'s> + NodeContains<<L as NodeItem>::Item>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item> + NodeContains<<L as NodeItem>::Item>,
{
    type Iter = SymmetricDifferenceIter<'s, L, R>;

    #[inline]
    fn node_iter(&'s self) -> Self::Iter {
        SymmetricDifferenceIter {
            left: Some(self.0.node_iter()),
            right: self.1.node_iter(),
            left_ref: &self.0,
            right_ref: &self.1,
            done: false,
        }
    }
}

/// Fused borrowing iterator over surviving members of a [`SetView`].
///
/// Order is unspecified. Equivalent overlaps follow `[SET-REP]` (left
/// representative for union, intersection, and difference; sole surviving
/// operand for symmetric difference).
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct SetViewIter<'s, N>
where
    N: SetNode<'s>,
    N::Item: 's,
{
    inner: N::Iter,
}

impl<'s, N> fmt::Debug for SetViewIter<'s, N>
where
    N: SetNode<'s>,
    N::Item: 's,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetViewIter")
            .field("size_hint", &self.inner.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'s, N> Iterator for SetViewIter<'s, N>
where
    N: SetNode<'s>,
    N::Item: 's,
{
    type Item = &'s N::Item;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<'s, N> FusedIterator for SetViewIter<'s, N>
where
    N: SetNode<'s>,
    N::Item: 's,
{
}

/// Borrowed, lazy set expression over compatible [`SetSource`] operands.
///
/// Construct a leaf view with [`view`] and compose with [`SetView::union`],
/// [`SetView::intersection`], [`SetView::difference`], and
/// [`SetView::symmetric_difference`]. Neither view construction nor evaluation
/// clones elements or allocates an output collection.
///
/// `SetView` does not implement [`SnapshotValue`](crate::SnapshotValue) or
/// [`SetSource`].
#[derive(Clone, Copy, Debug)]
#[must_use = "set views are lazy and do nothing unless queried or iterated"]
pub struct SetView<N>(N);

/// Construct a borrowed [`SetView`] over a [`SetSource`].
#[inline]
pub const fn view<S: SetSource + ?Sized>(set: &S) -> SetView<Leaf<'_, S>> {
    SetView(Leaf(set))
}

impl<N> SetView<N> {
    /// Lazily combine `self` and `other` as `self ∪ other`, retaining `self`'s
    /// representative on overlap.
    #[inline]
    pub fn union<M>(self, other: SetView<M>) -> SetView<Union<N, M>> {
        SetView(Union(self.0, other.0))
    }

    /// Lazily combine `self` and `other` as `self ∩ other`, retaining `self`'s
    /// representative.
    #[inline]
    pub fn intersection<M>(self, other: SetView<M>) -> SetView<Intersection<N, M>> {
        SetView(Intersection(self.0, other.0))
    }

    /// Lazily combine `self` and `other` as `self \ other`, retaining `self`'s
    /// representative.
    #[inline]
    pub fn difference<M>(self, other: SetView<M>) -> SetView<Difference<N, M>> {
        SetView(Difference(self.0, other.0))
    }

    /// Lazily combine `self` and `other` as `self △ other`, retaining the sole
    /// surviving operand's representative.
    #[inline]
    pub fn symmetric_difference<M>(self, other: SetView<M>) -> SetView<SymmetricDifference<N, M>> {
        SetView(SymmetricDifference(self.0, other.0))
    }

    /// Test membership of `query` against the expression without allocation.
    #[inline]
    pub fn contains<Q: ?Sized>(&self, query: &Q) -> bool
    where
        N: NodeContains<Q>,
    {
        self.0.node_contains(query)
    }

    /// Start a fresh independent fused iterator over surviving members.
    #[inline]
    pub fn iter<'s>(&'s self) -> SetViewIter<'s, N>
    where
        N: SetNode<'s>,
        N::Item: 's,
    {
        SetViewIter {
            inner: self.0.node_iter(),
        }
    }

    /// Return `true` if the expression yields no members, short-circuiting on
    /// the first surviving match.
    #[inline]
    pub fn is_empty<'s>(&'s self) -> bool
    where
        N: SetNode<'s>,
        N::Item: 's,
    {
        self.iter().next().is_none()
    }

    /// Count surviving members using checked `u128` arithmetic.
    ///
    /// # Errors
    /// Returns [`CountOverflow::ExceedsU128`] if the exact cardinality exceeds
    /// `u128::MAX`.
    pub fn try_count<'s>(&'s self) -> Result<u128, CountOverflow>
    where
        N: SetNode<'s>,
        N::Item: 's,
    {
        let mut total: u128 = 0;
        for _ in self {
            total = total.checked_add(1).ok_or(CountOverflow::ExceedsU128)?;
        }
        Ok(total)
    }

    /// Count surviving members and convert the exact `u128` count into `usize`.
    ///
    /// # Errors
    /// Returns [`CountOverflow`] if the exact cardinality exceeds `u128::MAX`
    /// or `usize::MAX`.
    pub fn try_count_usize<'s>(&'s self) -> Result<usize, CountOverflow>
    where
        N: SetNode<'s>,
        N::Item: 's,
    {
        let count = self.try_count()?;
        usize::try_from(count).map_err(|_| CountOverflow::ExceedsUsize { count })
    }

    /// Compute sound lower and optional upper cardinality bounds for this
    /// expression without scanning elements.
    #[inline]
    pub fn bounds(&self) -> CountBounds
    where
        N: NodeBounds,
    {
        self.0.node_bounds()
    }

    /// Return `true` if every member of `self` is also a member of `other`.
    ///
    /// Short-circuits on the first witness absent from `other`.
    pub fn is_subset<'s, M>(&'s self, other: &SetView<M>) -> bool
    where
        N: SetNode<'s>,
        N::Item: 's,
        M: NodeContains<N::Item, Item = N::Item>,
    {
        self.iter().all(|item| other.contains(item))
    }

    /// Return `true` if every member of `other` is also a member of `self`.
    pub fn is_superset<'s, M>(&self, other: &'s SetView<M>) -> bool
    where
        M: SetNode<'s>,
        M::Item: 's,
        N: NodeContains<M::Item, Item = M::Item>,
    {
        other.is_subset(self)
    }

    /// Return `true` if `self` and `other` share no member.
    ///
    /// Short-circuits on the first shared witness.
    pub fn is_disjoint<'s, M>(&'s self, other: &SetView<M>) -> bool
    where
        N: SetNode<'s>,
        N::Item: 's,
        M: NodeContains<N::Item, Item = N::Item>,
    {
        self.iter().all(|item| !other.contains(item))
    }

    /// Lower a statically typed [`SetView`] into a runtime [`PreparedSetExpr`]
    /// over query domain `Q` subject to `limits`.
    ///
    /// # Errors
    /// Returns [`PreparedExprError`] if the view exceeds `limits`.
    #[cfg(feature = "alloc")]
    pub fn try_prepare<'a, Q: ?Sized>(
        &self,
        limits: PreparedExprLimits,
    ) -> Result<PreparedSetExpr<'a, N::Item, Q>, PreparedExprError>
    where
        N: PrepareNode<'a, Q>,
    {
        let mut builder = PreparedSetExprBuilder::with_limits(limits);
        let root = self.0.push_into(&mut builder)?;
        builder.try_build(&root)
    }
}

impl<N: NodeItem> ElementType for SetView<N> {
    type Item = N::Item;
}

impl<N: NodeContains<Q>, Q: ?Sized> SetContains<Q> for SetView<N> {
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        self.0.node_contains(query)
    }
}

impl<'s, N> IntoIterator for &'s SetView<N>
where
    N: SetNode<'s>,
    N::Item: 's,
{
    type Item = &'s N::Item;
    type IntoIter = SetViewIter<'s, N>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// ---------------------------------------------------------------------------
// Runtime arena expressions: `PreparedSetExpr` (`alloc`)
// ---------------------------------------------------------------------------

#[cfg(feature = "alloc")]
mod prepared {
    use super::{
        Borrow, Box, CountBounds, CountOverflow, Difference, ElementType, Elements, Intersection,
        Leaf, NodeItem, SetContains, SetSource, SymmetricDifference, Union, Vec, private,
    };
    use core::fmt;
    use core::iter::FusedIterator;
    use core::mem::size_of;

    /// Default maximum number of nodes allowed in a [`PreparedSetExpr`].
    pub const DEFAULT_MAX_NODES: usize = 4_096;

    /// Default maximum number of leaf bindings allowed in a [`PreparedSetExpr`].
    pub const DEFAULT_MAX_LEAVES: usize = 1_024;

    /// Structural resource caps enforced before allocating nodes or leaves in
    /// a [`PreparedSetExprBuilder`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct PreparedExprLimits {
        max_nodes: usize,
        max_leaves: usize,
    }

    impl PreparedExprLimits {
        /// Construct explicit node and leaf count caps.
        #[inline]
        pub const fn new(max_nodes: usize, max_leaves: usize) -> Self {
            Self {
                max_nodes,
                max_leaves,
            }
        }

        /// Maximum number of arena nodes allowed.
        #[inline]
        pub const fn max_nodes(self) -> usize {
            self.max_nodes
        }

        /// Maximum number of leaf bindings allowed.
        #[inline]
        pub const fn max_leaves(self) -> usize {
            self.max_leaves
        }
    }

    impl Default for PreparedExprLimits {
        fn default() -> Self {
            Self::new(DEFAULT_MAX_NODES, DEFAULT_MAX_LEAVES)
        }
    }

    /// Error returned when building or validating a [`PreparedSetExpr`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[non_exhaustive]
    pub enum PreparedExprError {
        /// Adding a node would exceed [`PreparedExprLimits::max_nodes`].
        NodeLimitExceeded {
            /// Node count required by the operation.
            required: usize,
            /// Configured maximum node count.
            max_nodes: usize,
        },
        /// Adding a leaf would exceed [`PreparedExprLimits::max_leaves`].
        LeafLimitExceeded {
            /// Leaf count required by the operation.
            required: usize,
            /// Configured maximum leaf count.
            max_leaves: usize,
        },
        /// A [`NodeId`] did not refer to an allocated node in this builder.
        InvalidNode {
            /// Invalid node index supplied by the caller.
            index: usize,
            /// Number of nodes currently allocated in the builder.
            node_count: usize,
        },
        /// A zero-operand n-ary intersection was requested without an explicit
        /// universe.
        EmptyOperandList,
    }

    impl fmt::Display for PreparedExprError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match *self {
                Self::NodeLimitExceeded {
                    required,
                    max_nodes,
                } => write!(
                    f,
                    "prepared set expression requires {required} nodes, exceeding limit {max_nodes}"
                ),
                Self::LeafLimitExceeded {
                    required,
                    max_leaves,
                } => write!(
                    f,
                    "prepared set expression requires {required} leaves, exceeding limit {max_leaves}"
                ),
                Self::InvalidNode { index, node_count } => write!(
                    f,
                    "prepared set expression node index {index} is out of range or foreign for {node_count} allocated nodes"
                ),
                Self::EmptyOperandList => f.write_str(
                    "prepared set intersection requires at least one operand (no implicit universe)",
                ),
            }
        }
    }

    impl core::error::Error for PreparedExprError {}

    #[cfg(target_has_atomic = "ptr")]
    type ArenaToken = alloc::sync::Arc<u8>;
    #[cfg(not(target_has_atomic = "ptr"))]
    type ArenaToken = alloc::rc::Rc<u8>;

    /// Opaque handle to a node allocated inside a specific
    /// [`PreparedSetExprBuilder`].
    ///
    /// Each handle retains a reference-counted arena identity token (`Arc<u8>`
    /// on pointer-atomic targets, `Rc<u8>` on targets without pointer atomics),
    /// keeping its originating arena's allocation live and address-distinct
    /// for as long as the handle exists. Passing a handle from another builder
    /// — including a stale handle retained after its originating builder was
    /// dropped or finalized — always fails with
    /// [`PreparedExprError::InvalidNode`].
    ///
    /// Because each handle owns a token clone, `NodeId` implements `Clone` (not
    /// `Copy`), and both `NodeId` and [`PreparedSetExprBuilder`] are `!Send`
    /// and `!Sync` on targets without pointer atomics (`!cfg(target_has_atomic
    /// = "ptr")`).
    #[derive(Clone)]
    pub struct NodeId {
        index: usize,
        arena: ArenaToken,
    }

    impl NodeId {
        /// Zero-based topological index of this node in its arena.
        #[inline]
        pub const fn index(&self) -> usize {
            self.index
        }

        #[inline]
        fn arena_addr(&self) -> usize {
            ArenaToken::as_ptr(&self.arena).addr()
        }

        #[cfg(test)]
        pub(super) fn from_raw_for_test(index: usize) -> Self {
            Self {
                index,
                arena: ArenaToken::new(0),
            }
        }
    }

    impl fmt::Debug for NodeId {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_tuple("NodeId").field(&self.index).finish()
        }
    }

    impl PartialEq for NodeId {
        #[inline]
        fn eq(&self, other: &Self) -> bool {
            self.index == other.index && ArenaToken::ptr_eq(&self.arena, &other.arena)
        }
    }

    impl Eq for NodeId {}

    impl core::hash::Hash for NodeId {
        #[inline]
        fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
            self.index.hash(state);
            self.arena_addr().hash(state);
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ExprNode {
        Empty,
        Leaf(usize),
        Union(usize, usize),
        Intersection(usize, usize),
        Difference(usize, usize),
        SymmetricDifference(usize, usize),
    }

    trait PreparedLeaf<T, Q: ?Sized> {
        fn leaf_contains(&self, query: &Q) -> bool;
        fn leaf_bounds(&self) -> CountBounds;
        fn leaf_iter<'s>(&'s self) -> Box<dyn Iterator<Item = &'s T> + 's>;
    }

    impl<S, T, Q> PreparedLeaf<T, Q> for S
    where
        S: SetSource<Item = T> + Elements + SetContains<Q> + ?Sized,
        Q: ?Sized,
    {
        fn leaf_contains(&self, query: &Q) -> bool {
            SetContains::contains(self, query)
        }

        fn leaf_bounds(&self) -> CountBounds {
            CountBounds::from_size_hint(self.elements().size_hint())
        }

        fn leaf_iter<'s>(&'s self) -> Box<dyn Iterator<Item = &'s T> + 's> {
            Box::new(self.elements().fuse())
        }
    }

    /// Crate-sealed lowering from a statically typed [`SetView`](super::SetView)
    /// node into a [`PreparedSetExprBuilder`].
    pub trait PrepareNode<'a, Q: ?Sized>: private::Sealed + NodeItem {
        /// Push this subtree into `builder`, returning its root [`NodeId`].
        ///
        /// # Errors
        /// Returns [`PreparedExprError`] if `builder`'s limits are exceeded.
        fn push_into(
            &self,
            builder: &mut PreparedSetExprBuilder<'a, Self::Item, Q>,
        ) -> Result<NodeId, PreparedExprError>;
    }

    impl<'a, S, Q> PrepareNode<'a, Q> for Leaf<'a, S>
    where
        S: SetSource + Elements + SetContains<Q>,
        Q: ?Sized,
    {
        fn push_into(
            &self,
            builder: &mut PreparedSetExprBuilder<'a, Self::Item, Q>,
        ) -> Result<NodeId, PreparedExprError> {
            builder.try_leaf(self.0)
        }
    }

    impl<'a, L, R, Q> PrepareNode<'a, Q> for Union<L, R>
    where
        Q: ?Sized,
        L: PrepareNode<'a, Q>,
        R: PrepareNode<'a, Q, Item = L::Item>,
    {
        fn push_into(
            &self,
            builder: &mut PreparedSetExprBuilder<'a, Self::Item, Q>,
        ) -> Result<NodeId, PreparedExprError> {
            let left = self.0.push_into(builder)?;
            let right = self.1.push_into(builder)?;
            builder.try_union(&left, &right)
        }
    }

    impl<'a, L, R, Q> PrepareNode<'a, Q> for Intersection<L, R>
    where
        Q: ?Sized,
        L: PrepareNode<'a, Q>,
        R: PrepareNode<'a, Q, Item = L::Item>,
    {
        fn push_into(
            &self,
            builder: &mut PreparedSetExprBuilder<'a, Self::Item, Q>,
        ) -> Result<NodeId, PreparedExprError> {
            let left = self.0.push_into(builder)?;
            let right = self.1.push_into(builder)?;
            builder.try_intersection(&left, &right)
        }
    }

    impl<'a, L, R, Q> PrepareNode<'a, Q> for Difference<L, R>
    where
        Q: ?Sized,
        L: PrepareNode<'a, Q>,
        R: PrepareNode<'a, Q, Item = L::Item>,
    {
        fn push_into(
            &self,
            builder: &mut PreparedSetExprBuilder<'a, Self::Item, Q>,
        ) -> Result<NodeId, PreparedExprError> {
            let left = self.0.push_into(builder)?;
            let right = self.1.push_into(builder)?;
            builder.try_difference(&left, &right)
        }
    }

    impl<'a, L, R, Q> PrepareNode<'a, Q> for SymmetricDifference<L, R>
    where
        Q: ?Sized,
        L: PrepareNode<'a, Q>,
        R: PrepareNode<'a, Q, Item = L::Item>,
    {
        fn push_into(
            &self,
            builder: &mut PreparedSetExprBuilder<'a, Self::Item, Q>,
        ) -> Result<NodeId, PreparedExprError> {
            let left = self.0.push_into(builder)?;
            let right = self.1.push_into(builder)?;
            builder.try_symmetric_difference(&left, &right)
        }
    }

    /// Arena builder for dynamically shaped [`PreparedSetExpr`] plans.
    ///
    /// Enforces [`PreparedExprLimits`] before allocating any node or leaf,
    /// stores nodes in topological order (`child < parent`), and never uses
    /// recursion during build, evaluation, or drop.
    pub struct PreparedSetExprBuilder<'a, T, Q: ?Sized = T> {
        nodes: Vec<ExprNode>,
        leaves: Vec<&'a dyn PreparedLeaf<T, Q>>,
        limits: PreparedExprLimits,
        arena: ArenaToken,
    }

    impl<T, Q: ?Sized> fmt::Debug for PreparedSetExprBuilder<'_, T, Q> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("PreparedSetExprBuilder")
                .field("node_count", &self.nodes.len())
                .field("leaf_count", &self.leaves.len())
                .field("limits", &self.limits)
                .finish()
        }
    }

    impl<T, Q: ?Sized> Default for PreparedSetExprBuilder<'_, T, Q> {
        fn default() -> Self {
            Self::new()
        }
    }

    impl<'a, T, Q: ?Sized> PreparedSetExprBuilder<'a, T, Q> {
        /// Create an empty builder with [`PreparedExprLimits::default`].
        pub fn new() -> Self {
            Self::with_limits(PreparedExprLimits::default())
        }

        /// Create an empty builder enforcing `limits`.
        pub fn with_limits(limits: PreparedExprLimits) -> Self {
            Self {
                nodes: Vec::new(),
                leaves: Vec::new(),
                limits,
                arena: ArenaToken::new(0),
            }
        }

        /// Configured limits on this builder.
        #[inline]
        pub const fn limits(&self) -> PreparedExprLimits {
            self.limits
        }

        /// Number of nodes currently allocated.
        #[inline]
        pub fn node_count(&self) -> usize {
            self.nodes.len()
        }

        /// Number of leaves currently registered.
        #[inline]
        pub fn leaf_count(&self) -> usize {
            self.leaves.len()
        }

        fn check_node_capacity(&self, extra: usize) -> Result<(), PreparedExprError> {
            let required = self.nodes.len().saturating_add(extra);
            if required > self.limits.max_nodes {
                return Err(PreparedExprError::NodeLimitExceeded {
                    required,
                    max_nodes: self.limits.max_nodes,
                });
            }
            Ok(())
        }

        fn validate_node(&self, id: &NodeId) -> Result<usize, PreparedExprError> {
            if !ArenaToken::ptr_eq(&id.arena, &self.arena) || id.index >= self.nodes.len() {
                return Err(PreparedExprError::InvalidNode {
                    index: id.index,
                    node_count: self.nodes.len(),
                });
            }
            Ok(id.index)
        }

        fn make_id(&self, index: usize) -> NodeId {
            NodeId {
                index,
                arena: ArenaToken::clone(&self.arena),
            }
        }

        fn push_node(&mut self, node: ExprNode) -> Result<NodeId, PreparedExprError> {
            self.check_node_capacity(1)?;
            let idx = self.nodes.len();
            self.nodes.push(node);
            Ok(self.make_id(idx))
        }

        /// Allocate an empty set node (`∅`).
        ///
        /// # Errors
        /// Returns [`PreparedExprError::NodeLimitExceeded`] if `max_nodes`
        /// would be exceeded.
        pub fn try_empty(&mut self) -> Result<NodeId, PreparedExprError> {
            self.push_node(ExprNode::Empty)
        }

        /// Register a borrowed [`SetSource`] leaf supporting both [`Elements`]
        /// and [`SetContains<Q>`].
        ///
        /// # Errors
        /// Returns [`PreparedExprError::LeafLimitExceeded`] or
        /// [`PreparedExprError::NodeLimitExceeded`] if the caps would be
        /// exceeded. On error, the builder state is unchanged.
        pub fn try_leaf<S>(&mut self, source: &'a S) -> Result<NodeId, PreparedExprError>
        where
            S: SetSource<Item = T> + Elements + SetContains<Q>,
        {
            let required_leaves = self.leaves.len().saturating_add(1);
            if required_leaves > self.limits.max_leaves {
                return Err(PreparedExprError::LeafLimitExceeded {
                    required: required_leaves,
                    max_leaves: self.limits.max_leaves,
                });
            }
            self.check_node_capacity(1)?;
            let leaf_idx = self.leaves.len();
            self.leaves.push(source);
            let node_idx = self.nodes.len();
            self.nodes.push(ExprNode::Leaf(leaf_idx));
            Ok(self.make_id(node_idx))
        }

        /// Allocate a binary union node (`left ∪ right`).
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] or
        /// [`PreparedExprError::NodeLimitExceeded`].
        pub fn try_union(
            &mut self,
            left: &NodeId,
            right: &NodeId,
        ) -> Result<NodeId, PreparedExprError> {
            let l = self.validate_node(left)?;
            let r = self.validate_node(right)?;
            self.push_node(ExprNode::Union(l, r))
        }

        /// Allocate a binary intersection node (`left ∩ right`).
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] or
        /// [`PreparedExprError::NodeLimitExceeded`].
        pub fn try_intersection(
            &mut self,
            left: &NodeId,
            right: &NodeId,
        ) -> Result<NodeId, PreparedExprError> {
            let l = self.validate_node(left)?;
            let r = self.validate_node(right)?;
            self.push_node(ExprNode::Intersection(l, r))
        }

        /// Allocate a binary difference node (`left \ right`).
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] or
        /// [`PreparedExprError::NodeLimitExceeded`].
        pub fn try_difference(
            &mut self,
            left: &NodeId,
            right: &NodeId,
        ) -> Result<NodeId, PreparedExprError> {
            let l = self.validate_node(left)?;
            let r = self.validate_node(right)?;
            self.push_node(ExprNode::Difference(l, r))
        }

        /// Allocate a binary symmetric-difference node (`left △ right`).
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] or
        /// [`PreparedExprError::NodeLimitExceeded`].
        pub fn try_symmetric_difference(
            &mut self,
            left: &NodeId,
            right: &NodeId,
        ) -> Result<NodeId, PreparedExprError> {
            let l = self.validate_node(left)?;
            let r = self.validate_node(right)?;
            self.push_node(ExprNode::SymmetricDifference(l, r))
        }

        /// Fold a slice of operands left-to-right with union (`∅` when empty).
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] or
        /// [`PreparedExprError::NodeLimitExceeded`] before mutating the arena.
        pub fn try_union_all(&mut self, operands: &[NodeId]) -> Result<NodeId, PreparedExprError> {
            if operands.is_empty() {
                return self.try_empty();
            }
            for id in operands {
                let _ = self.validate_node(id)?;
            }
            self.check_node_capacity(operands.len() - 1)?;
            let mut acc = operands[0].clone();
            for rhs in &operands[1..] {
                acc = self.try_union(&acc, rhs)?;
            }
            Ok(acc)
        }

        /// Fold a non-empty slice of operands left-to-right with intersection.
        ///
        /// # Errors
        /// Returns [`PreparedExprError::EmptyOperandList`] for an empty slice
        /// (there is no implicit universal set), or
        /// [`PreparedExprError::InvalidNode`] /
        /// [`PreparedExprError::NodeLimitExceeded`] before mutating the arena.
        pub fn try_intersection_all(
            &mut self,
            operands: &[NodeId],
        ) -> Result<NodeId, PreparedExprError> {
            if operands.is_empty() {
                return Err(PreparedExprError::EmptyOperandList);
            }
            for id in operands {
                let _ = self.validate_node(id)?;
            }
            self.check_node_capacity(operands.len() - 1)?;
            let mut acc = operands[0].clone();
            for rhs in &operands[1..] {
                acc = self.try_intersection(&acc, rhs)?;
            }
            Ok(acc)
        }

        /// Fold a slice of operands left-to-right with symmetric difference
        /// (`∅` when empty), preserving left-associated `[SET-REP]` provenance.
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] or
        /// [`PreparedExprError::NodeLimitExceeded`] before mutating the arena.
        pub fn try_symmetric_difference_all(
            &mut self,
            operands: &[NodeId],
        ) -> Result<NodeId, PreparedExprError> {
            if operands.is_empty() {
                return self.try_empty();
            }
            for id in operands {
                let _ = self.validate_node(id)?;
            }
            self.check_node_capacity(operands.len() - 1)?;
            let mut acc = operands[0].clone();
            for rhs in &operands[1..] {
                acc = self.try_symmetric_difference(&acc, rhs)?;
            }
            Ok(acc)
        }

        /// Finalize the arena rooted at `root` and precompute bottom-up
        /// [`CountBounds`] for every node iteratively.
        ///
        /// # Errors
        /// Returns [`PreparedExprError::InvalidNode`] if `root` is out of range.
        pub fn try_build(
            self,
            root: &NodeId,
        ) -> Result<PreparedSetExpr<'a, T, Q>, PreparedExprError> {
            let root_idx = self.validate_node(root)?;
            let mut bounds: Vec<CountBounds> = Vec::with_capacity(self.nodes.len());
            for &node in &self.nodes {
                let b = match node {
                    ExprNode::Empty => CountBounds::empty(),
                    ExprNode::Leaf(li) => self.leaves[li].leaf_bounds(),
                    ExprNode::Union(l, r) => bounds[l].union(bounds[r]),
                    ExprNode::Intersection(l, r) => bounds[l].intersection(bounds[r]),
                    ExprNode::Difference(l, r) => bounds[l].difference(bounds[r]),
                    ExprNode::SymmetricDifference(l, r) => {
                        bounds[l].symmetric_difference(bounds[r])
                    }
                };
                bounds.push(b);
            }
            Ok(PreparedSetExpr {
                nodes: self.nodes.into_boxed_slice(),
                leaves: self.leaves.into_boxed_slice(),
                bounds: bounds.into_boxed_slice(),
                root: root_idx,
            })
        }
    }

    /// Runtime-built arena set expression borrowing its leaf sets over a fixed
    /// query domain `Q`.
    ///
    /// Preserves exact `[SET-REP]` representative retention, evaluates queries
    /// and traversals iteratively without recursion, reuses per-iterator
    /// scratch buffers, and reports arena workspace bytes explicitly.
    ///
    /// `PreparedSetExpr` does not implement
    /// [`SnapshotValue`](crate::SnapshotValue) or [`SetSource`].
    pub struct PreparedSetExpr<'a, T, Q: ?Sized = T> {
        nodes: Box<[ExprNode]>,
        leaves: Box<[&'a dyn PreparedLeaf<T, Q>]>,
        bounds: Box<[CountBounds]>,
        root: usize,
    }

    impl<T, Q: ?Sized> fmt::Debug for PreparedSetExpr<'_, T, Q> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("PreparedSetExpr")
                .field("node_count", &self.nodes.len())
                .field("leaf_count", &self.leaves.len())
                .field("root", &self.root)
                .field("bounds", &self.bounds[self.root])
                .finish()
        }
    }

    const INLINE_EVAL_DEPTH: usize = 32;

    impl<'a, T, Q: ?Sized> PreparedSetExpr<'a, T, Q> {
        /// Number of allocated nodes in the expression arena.
        #[inline]
        pub fn node_count(&self) -> usize {
            self.nodes.len()
        }

        /// Number of borrowed leaf sources in the expression arena.
        #[inline]
        pub fn leaf_count(&self) -> usize {
            self.leaves.len()
        }

        /// Precomputed sound [`CountBounds`] for the expression root in O(1).
        #[inline]
        pub fn bounds(&self) -> CountBounds {
            self.bounds[self.root]
        }

        /// Heap bytes occupied by this prepared plan's arena metadata (separate
        /// from borrowed source sets and any materialized output).
        #[inline]
        pub fn workspace_bytes(&self) -> usize {
            self.nodes.len() * size_of::<ExprNode>()
                + self.leaves.len() * size_of::<&'a dyn PreparedLeaf<T, Q>>()
                + self.bounds.len() * size_of::<CountBounds>()
        }

        /// Test membership of `query` iteratively with short-circuiting.
        ///
        /// Uses a fixed stack frame buffer up to depth 32 (zero heap
        /// allocation) and falls back to a heap stack for deeper trees.
        pub fn contains(&self, query: &Q) -> bool {
            if let Some(ans) = self.try_eval_inline(self.root, query) {
                return ans;
            }
            let mut frames = Vec::with_capacity(INLINE_EVAL_DEPTH * 2);
            let mut values = Vec::with_capacity(INLINE_EVAL_DEPTH);
            self.eval_with_scratch(self.root, query, &mut frames, &mut values)
        }

        fn try_eval_inline(&self, start: usize, query: &Q) -> Option<bool> {
            let mut frames = [(0_usize, 0_u8); INLINE_EVAL_DEPTH];
            let mut values = [false; INLINE_EVAL_DEPTH];
            let mut f_len: usize = 1;
            let mut v_len: usize = 0;
            frames[0] = (start, 0);

            while f_len > 0 {
                f_len -= 1;
                let (idx, stage) = frames[f_len];
                match (stage, self.nodes[idx]) {
                    (0, ExprNode::Empty) => {
                        if v_len == INLINE_EVAL_DEPTH {
                            return None;
                        }
                        values[v_len] = false;
                        v_len += 1;
                    }
                    (0, ExprNode::Leaf(li)) => {
                        if v_len == INLINE_EVAL_DEPTH {
                            return None;
                        }
                        values[v_len] = self.leaves[li].leaf_contains(query);
                        v_len += 1;
                    }
                    (
                        0,
                        ExprNode::Union(l, _)
                        | ExprNode::Intersection(l, _)
                        | ExprNode::Difference(l, _)
                        | ExprNode::SymmetricDifference(l, _),
                    ) => {
                        if f_len + 2 > INLINE_EVAL_DEPTH {
                            return None;
                        }
                        frames[f_len] = (idx, 1);
                        frames[f_len + 1] = (l, 0);
                        f_len += 2;
                    }
                    (1, ExprNode::Union(_, r)) => {
                        v_len -= 1;
                        if values[v_len] {
                            values[v_len] = true;
                            v_len += 1;
                        } else {
                            frames[f_len] = (r, 0);
                            f_len += 1;
                        }
                    }
                    (1, ExprNode::Intersection(_, r)) => {
                        v_len -= 1;
                        if values[v_len] {
                            frames[f_len] = (r, 0);
                            f_len += 1;
                        } else {
                            values[v_len] = false;
                            v_len += 1;
                        }
                    }
                    (1, ExprNode::Difference(_, r)) => {
                        v_len -= 1;
                        if values[v_len] {
                            if f_len + 2 > INLINE_EVAL_DEPTH {
                                return None;
                            }
                            frames[f_len] = (idx, 2);
                            frames[f_len + 1] = (r, 0);
                            f_len += 2;
                        } else {
                            values[v_len] = false;
                            v_len += 1;
                        }
                    }
                    (1, ExprNode::SymmetricDifference(_, r)) => {
                        if f_len + 2 > INLINE_EVAL_DEPTH {
                            return None;
                        }
                        frames[f_len] = (idx, 2);
                        frames[f_len + 1] = (r, 0);
                        f_len += 2;
                    }
                    (2, ExprNode::Difference(_, _)) => {
                        let rv = values[v_len - 1];
                        values[v_len - 1] = !rv;
                    }
                    (2, ExprNode::SymmetricDifference(_, _)) => {
                        let rv = values[v_len - 1];
                        let lv = values[v_len - 2];
                        v_len -= 1;
                        values[v_len - 1] = lv ^ rv;
                    }
                    _ => unreachable!("invalid evaluation stage for expression node"),
                }
            }
            Some(values[0])
        }

        fn eval_with_scratch(
            &self,
            start: usize,
            query: &Q,
            frames: &mut Vec<(usize, u8)>,
            values: &mut Vec<bool>,
        ) -> bool {
            frames.clear();
            values.clear();
            frames.push((start, 0));

            while let Some((idx, stage)) = frames.pop() {
                match (stage, self.nodes[idx]) {
                    (0, ExprNode::Empty) => values.push(false),
                    (0, ExprNode::Leaf(li)) => values.push(self.leaves[li].leaf_contains(query)),
                    (
                        0,
                        ExprNode::Union(l, _)
                        | ExprNode::Intersection(l, _)
                        | ExprNode::Difference(l, _)
                        | ExprNode::SymmetricDifference(l, _),
                    ) => {
                        frames.push((idx, 1));
                        frames.push((l, 0));
                    }
                    (1, ExprNode::Union(_, r)) => {
                        let lv = values.pop().unwrap_or(false);
                        if lv {
                            values.push(true);
                        } else {
                            frames.push((r, 0));
                        }
                    }
                    (1, ExprNode::Intersection(_, r)) => {
                        let lv = values.pop().unwrap_or(false);
                        if lv {
                            frames.push((r, 0));
                        } else {
                            values.push(false);
                        }
                    }
                    (1, ExprNode::Difference(_, r)) => {
                        let lv = values.pop().unwrap_or(false);
                        if lv {
                            frames.push((idx, 2));
                            frames.push((r, 0));
                        } else {
                            values.push(false);
                        }
                    }
                    (1, ExprNode::SymmetricDifference(_, r)) => {
                        frames.push((idx, 2));
                        frames.push((r, 0));
                    }
                    (2, ExprNode::Difference(_, _)) => {
                        let rv = values.pop().unwrap_or(false);
                        values.push(!rv);
                    }
                    (2, ExprNode::SymmetricDifference(_, _)) => {
                        let rv = values.pop().unwrap_or(false);
                        let lv = values.pop().unwrap_or(false);
                        values.push(lv ^ rv);
                    }
                    _ => unreachable!("invalid evaluation stage for expression node"),
                }
            }
            values.pop().unwrap_or(false)
        }

        /// Start a fresh independent iterative iterator over surviving members.
        ///
        /// Order is unspecified. Equivalent overlaps preserve `[SET-REP]`
        /// provenance defined by the original expression tree.
        pub fn iter(&self) -> PreparedSetExprIter<'_, 'a, T, Q>
        where
            T: Borrow<Q>,
        {
            let remaining = self.bounds();
            let mut tasks = Vec::new();
            let done = remaining.upper() == Some(0);
            if !done {
                tasks.push(IterTask::Visit(self.root));
            }
            PreparedSetExprIter {
                expr: self,
                tasks,
                guards: Vec::new(),
                active_leaf: None,
                eval_frames: Vec::new(),
                eval_values: Vec::new(),
                remaining,
                done,
            }
        }

        /// Return `true` if the expression yields no members, using O(1)
        /// bounds shortcuts when conclusive and short-circuiting otherwise.
        pub fn is_empty(&self) -> bool
        where
            T: Borrow<Q>,
        {
            let b = self.bounds();
            if b.upper() == Some(0) {
                return true;
            }
            if b.lower() > 0 {
                return false;
            }
            self.iter().next().is_none()
        }

        /// Count surviving members using checked `u128` arithmetic, using O(1)
        /// bounds when exact.
        ///
        /// # Errors
        /// Returns [`CountOverflow::ExceedsU128`] if the count exceeds
        /// `u128::MAX`.
        pub fn try_count(&self) -> Result<u128, CountOverflow>
        where
            T: Borrow<Q>,
        {
            if let Some(exact) = self.bounds().exact_count() {
                return Ok(exact);
            }
            let mut total: u128 = 0;
            for _ in self {
                total = total.checked_add(1).ok_or(CountOverflow::ExceedsU128)?;
            }
            Ok(total)
        }

        /// Count surviving members and convert the exact `u128` count to `usize`.
        ///
        /// # Errors
        /// Returns [`CountOverflow`] if the count exceeds `u128::MAX` or
        /// `usize::MAX`.
        pub fn try_count_usize(&self) -> Result<usize, CountOverflow>
        where
            T: Borrow<Q>,
        {
            let count = self.try_count()?;
            usize::try_from(count).map_err(|_| CountOverflow::ExceedsUsize { count })
        }

        /// Return `true` if every member of `self` is a member of `other`.
        pub fn is_subset(&self, other: &Self) -> bool
        where
            T: Borrow<Q>,
        {
            self.iter().all(|item| other.contains(item.borrow()))
        }

        /// Return `true` if every member of `other` is a member of `self`.
        pub fn is_superset(&self, other: &Self) -> bool
        where
            T: Borrow<Q>,
        {
            other.is_subset(self)
        }

        /// Return `true` if `self` and `other` share no member.
        pub fn is_disjoint(&self, other: &Self) -> bool
        where
            T: Borrow<Q>,
        {
            self.iter().all(|item| !other.contains(item.borrow()))
        }
    }

    impl<T, Q: ?Sized> ElementType for PreparedSetExpr<'_, T, Q> {
        type Item = T;
    }

    impl<T, Q: ?Sized> SetContains<Q> for PreparedSetExpr<'_, T, Q> {
        #[inline]
        fn contains(&self, query: &Q) -> bool {
            Self::contains(self, query)
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum IterTask {
        Visit(usize),
        PushGuard(usize, bool),
        PopGuard,
    }

    /// Fused iterative borrowing iterator over a [`PreparedSetExpr`].
    ///
    /// Reuses internal predicate-evaluation scratch buffers across all
    /// candidates without recursion.
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub struct PreparedSetExprIter<'e, 'a, T, Q: ?Sized = T> {
        expr: &'e PreparedSetExpr<'a, T, Q>,
        tasks: Vec<IterTask>,
        guards: Vec<(usize, bool)>,
        active_leaf: Option<Box<dyn Iterator<Item = &'e T> + 'e>>,
        eval_frames: Vec<(usize, u8)>,
        eval_values: Vec<bool>,
        remaining: CountBounds,
        done: bool,
    }

    impl<T, Q: ?Sized> fmt::Debug for PreparedSetExprIter<'_, '_, T, Q> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("PreparedSetExprIter")
                .field("pending_tasks", &self.tasks.len())
                .field("active_guards", &self.guards.len())
                .field("done", &self.done)
                .finish_non_exhaustive()
        }
    }

    impl<'e, T, Q> Iterator for PreparedSetExprIter<'e, '_, T, Q>
    where
        T: Borrow<Q>,
        Q: ?Sized,
    {
        type Item = &'e T;

        fn next(&mut self) -> Option<Self::Item> {
            if self.done {
                return None;
            }
            loop {
                if let Some(leaf_iter) = self.active_leaf.as_mut() {
                    for candidate in leaf_iter.by_ref() {
                        let q = candidate.borrow();
                        let mut passed = true;
                        for &(guard_node, want_present) in &self.guards {
                            let actual = self.expr.eval_with_scratch(
                                guard_node,
                                q,
                                &mut self.eval_frames,
                                &mut self.eval_values,
                            );
                            if actual != want_present {
                                passed = false;
                                break;
                            }
                        }
                        if passed {
                            self.remaining = self.remaining.consume_one();
                            return Some(candidate);
                        }
                    }
                    self.active_leaf = None;
                }

                let Some(task) = self.tasks.pop() else {
                    self.done = true;
                    return None;
                };
                match task {
                    IterTask::PopGuard => {
                        let _ = self.guards.pop();
                    }
                    IterTask::PushGuard(node, want) => {
                        self.guards.push((node, want));
                    }
                    IterTask::Visit(node_idx) => match self.expr.nodes[node_idx] {
                        ExprNode::Empty => {}
                        ExprNode::Leaf(leaf_idx) => {
                            let leaf: &'e dyn PreparedLeaf<T, Q> = self.expr.leaves[leaf_idx];
                            self.active_leaf = Some(leaf.leaf_iter());
                        }
                        ExprNode::Intersection(l, r) => {
                            self.tasks.push(IterTask::PopGuard);
                            self.tasks.push(IterTask::Visit(l));
                            self.guards.push((r, true));
                        }
                        ExprNode::Difference(l, r) => {
                            self.tasks.push(IterTask::PopGuard);
                            self.tasks.push(IterTask::Visit(l));
                            self.guards.push((r, false));
                        }
                        ExprNode::Union(l, r) => {
                            self.tasks.push(IterTask::PopGuard);
                            self.tasks.push(IterTask::Visit(r));
                            self.tasks.push(IterTask::PushGuard(l, false));
                            self.tasks.push(IterTask::Visit(l));
                        }
                        ExprNode::SymmetricDifference(l, r) => {
                            self.tasks.push(IterTask::PopGuard);
                            self.tasks.push(IterTask::Visit(r));
                            self.tasks.push(IterTask::PushGuard(l, false));
                            self.tasks.push(IterTask::PopGuard);
                            self.tasks.push(IterTask::Visit(l));
                            self.guards.push((r, false));
                        }
                    },
                }
            }
        }

        fn size_hint(&self) -> (usize, Option<usize>) {
            if self.done {
                return (0, Some(0));
            }
            self.remaining.to_size_hint()
        }
    }

    impl<T: Borrow<Q>, Q: ?Sized> FusedIterator for PreparedSetExprIter<'_, '_, T, Q> {}

    impl<'e, 'a, T: Borrow<Q>, Q: ?Sized> IntoIterator for &'e PreparedSetExpr<'a, T, Q> {
        type Item = &'e T;
        type IntoIter = PreparedSetExprIter<'e, 'a, T, Q>;

        #[inline]
        fn into_iter(self) -> Self::IntoIter {
            self.iter()
        }
    }
}

#[cfg(feature = "alloc")]
pub use prepared::{
    DEFAULT_MAX_LEAVES, DEFAULT_MAX_NODES, NodeId, PrepareNode, PreparedExprError,
    PreparedExprLimits, PreparedSetExpr, PreparedSetExprBuilder, PreparedSetExprIter,
};

// ---------------------------------------------------------------------------
// Core-only (`no_std`) and `alloc`/`std` unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    extern crate std;

    use std::format;
    use std::vec;
    use std::vec::Vec;

    use super::{CountBounds, CountOverflow, SetSource, view};
    use crate::read::{ElementType, Elements, SetContains};

    /// Minimal `core`-only finite set backed by a static slice with no `alloc`.
    struct SliceSet<'a, T> {
        items: &'a [T],
    }

    impl<T> ElementType for SliceSet<'_, T> {
        type Item = T;
    }

    impl<T> SetSource for SliceSet<'_, T> {}

    impl<T> Elements for SliceSet<'_, T> {
        type Iter<'s>
            = core::slice::Iter<'s, T>
        where
            Self: 's;

        fn elements(&self) -> Self::Iter<'_> {
            self.items.iter()
        }
    }

    impl<T: PartialEq> SetContains<T> for SliceSet<'_, T> {
        fn contains(&self, query: &T) -> bool {
            self.items.contains(query)
        }
    }

    /// Membership-only `SetSource` without `Elements`.
    struct EvenFilter;

    impl ElementType for EvenFilter {
        type Item = u32;
    }

    impl SetSource for EvenFilter {}

    impl SetContains<u32> for EvenFilter {
        fn contains(&self, query: &u32) -> bool {
            (*query).is_multiple_of(2)
        }
    }

    /// Non-fused underlying iterator that would emit a decoy after its first
    /// `None` if `SetView` did not wrap leaves in `Fuse`.
    struct GlitchyIter<'a, T> {
        items: &'a [T],
        idx: usize,
        emitted_none: bool,
    }

    impl<'a, T> Iterator for GlitchyIter<'a, T> {
        type Item = &'a T;

        fn next(&mut self) -> Option<Self::Item> {
            if self.idx < self.items.len() {
                let item = &self.items[self.idx];
                self.idx += 1;
                Some(item)
            } else if !self.emitted_none {
                self.emitted_none = true;
                None
            } else {
                // Late decoy after first None; Fuse must prevent ever reaching this.
                self.items.first()
            }
        }

        fn size_hint(&self) -> (usize, Option<usize>) {
            let rem = self.items.len().saturating_sub(self.idx);
            (rem, Some(rem))
        }
    }

    struct GlitchySet<'a, T>(&'a [T]);

    impl<T> ElementType for GlitchySet<'_, T> {
        type Item = T;
    }

    impl<T> SetSource for GlitchySet<'_, T> {}

    impl<T> Elements for GlitchySet<'_, T> {
        type Iter<'s>
            = GlitchyIter<'s, T>
        where
            Self: 's;

        fn elements(&self) -> Self::Iter<'_> {
            GlitchyIter {
                items: self.0,
                idx: 0,
                emitted_none: false,
            }
        }
    }

    #[test]
    fn core_only_set_view_operations_and_membership_only_right() {
        let a = SliceSet {
            items: &[1_u32, 2, 3, 4],
        };
        let b = SliceSet {
            items: &[3_u32, 4, 5],
        };

        let u = view(&a).union(view(&b));
        assert_eq!(u.iter().copied().collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        assert!(u.contains(&1));
        assert!(u.contains(&5));
        assert!(!u.contains(&9));
        assert!(!u.is_empty());
        assert_eq!(u.try_count(), Ok(5));
        assert_eq!(u.try_count_usize(), Ok(5));
        assert_eq!(u.bounds(), CountBounds::new(4, Some(7)));
        assert!(format!("{:?}", u.iter()).contains("SetViewIter"));

        let inter = view(&a).intersection(view(&b));
        assert_eq!(inter.iter().copied().collect::<Vec<_>>(), vec![3, 4]);
        assert!(inter.contains(&3));
        assert!(!inter.contains(&2));
        assert_eq!(inter.bounds(), CountBounds::new(0, Some(3)));

        let diff = view(&a).difference(view(&b));
        assert_eq!(diff.iter().copied().collect::<Vec<_>>(), vec![1, 2]);
        assert!(diff.contains(&1));
        assert!(!diff.contains(&3));
        assert_eq!(diff.bounds(), CountBounds::new(1, Some(4)));

        let xor = view(&a).symmetric_difference(view(&b));
        assert_eq!(xor.iter().copied().collect::<Vec<_>>(), vec![1, 2, 5]);
        assert!(xor.contains(&1));
        assert!(xor.contains(&5));
        assert!(!xor.contains(&3));
        assert_eq!(xor.bounds(), CountBounds::new(1, Some(7)));

        // Predicates + IntoIterator + SetContains trait impl on SetView
        assert!(inter.is_subset(&u));
        assert!(u.is_superset(&inter));
        assert!(!u.is_subset(&inter));
        assert!(diff.is_disjoint(&inter));
        assert!(!a_view_disjoint(&a, &b));
        let via_into_iter: Vec<u32> = (&diff).into_iter().copied().collect();
        assert_eq!(via_into_iter, vec![1, 2]);
        assert!(<super::SetView<_> as SetContains<u32>>::contains(&diff, &2));

        // Membership-only right operand (no Elements impl on EvenFilter!)
        let evens = view(&a).intersection(view(&EvenFilter));
        assert_eq!(evens.iter().copied().collect::<Vec<_>>(), vec![2, 4]);
        let odds = view(&a).difference(view(&EvenFilter));
        assert_eq!(odds.iter().copied().collect::<Vec<_>>(), vec![1, 3]);
        assert!(evens.contains(&2));
        assert!(!evens.contains(&3));
        assert!(odds.contains(&1));
        assert!(!odds.contains(&2));

        // Debug on all concrete iterators
        assert!(format!("{:?}", super::SetNode::node_iter(&u.0)).contains("UnionIter"));
        assert!(format!("{:?}", super::SetNode::node_iter(&inter.0)).contains("IntersectionIter"));
        assert!(format!("{:?}", super::SetNode::node_iter(&diff.0)).contains("DifferenceIter"));
        assert!(
            format!("{:?}", super::SetNode::node_iter(&xor.0)).contains("SymmetricDifferenceIter")
        );
    }

    fn a_view_disjoint(a: &SliceSet<'_, u32>, b: &SliceSet<'_, u32>) -> bool {
        view(a).is_disjoint(&view(b))
    }

    #[test]
    fn non_fused_leaf_and_partial_size_hints_stay_fused_and_sound() {
        let glitchy = GlitchySet(&[10_u32, 20]);
        let glitchy_view = view(&glitchy);
        let mut it = glitchy_view.iter();
        assert_eq!(it.size_hint(), (2, Some(2)));
        assert_eq!(it.next(), Some(&10));
        assert_eq!(it.next(), Some(&20));
        assert_eq!(it.next(), None);
        // Must remain fused and never emit the decoy item.
        assert_eq!(it.next(), None);
        assert_eq!(it.size_hint(), (0, Some(0)));

        // Verify partial consumption and post-exhaustion hints for every binary node.
        let left_set = SliceSet { items: &[1_u32, 2] };
        let right_set = SliceSet { items: &[2_u32, 3] };

        let union_view = view(&left_set).union(view(&right_set));
        let mut ui = union_view.iter();
        assert_eq!(ui.size_hint(), (2, Some(4)));
        assert_eq!(ui.next(), Some(&1));
        assert_eq!(ui.size_hint(), (1, Some(3)));
        assert_eq!(ui.next(), Some(&2));
        assert_eq!(ui.next(), Some(&3));
        assert_eq!(ui.size_hint(), (0, Some(0)));
        assert_eq!(ui.next(), None);
        assert_eq!(ui.size_hint(), (0, Some(0)));
        assert_eq!(ui.next(), None);

        let inter = view(&left_set).intersection(view(&right_set));
        let mut ii = inter.iter();
        assert_eq!(ii.size_hint(), (0, Some(2)));
        assert_eq!(ii.next(), Some(&2));
        assert_eq!(ii.next(), None);
        assert_eq!(ii.size_hint(), (0, Some(0)));
        assert_eq!(ii.next(), None);

        let diff = view(&left_set).difference(view(&right_set));
        let mut di = diff.iter();
        assert_eq!(di.size_hint(), (0, Some(2)));
        assert_eq!(di.next(), Some(&1));
        assert_eq!(di.next(), None);
        assert_eq!(di.size_hint(), (0, Some(0)));
        assert_eq!(di.next(), None);

        let xor = view(&left_set).symmetric_difference(view(&right_set));
        let mut xi = xor.iter();
        assert_eq!(xi.size_hint(), (0, Some(4)));
        assert_eq!(xi.next(), Some(&1));
        assert_eq!(xi.next(), Some(&3));
        assert_eq!(xi.size_hint(), (0, Some(0)));
        assert_eq!(xi.next(), None);
        assert_eq!(xi.size_hint(), (0, Some(0)));
        assert_eq!(xi.next(), None);

        // Leaf Copy/Clone does not require S: Clone.
        let leaf = view(&left_set);
        let leaf_copy = leaf;
        assert_eq!(leaf.try_count(), leaf_copy.try_count());
    }

    #[test]
    fn count_bounds_wide_arithmetic_overflow_and_display() {
        let max_b = CountBounds::exact(u128::MAX);
        let one = CountBounds::exact(1);
        let unk = CountBounds::unbounded();

        // Clamping when upper < lower
        assert_eq!(CountBounds::new(5, Some(3)), CountBounds::exact(5));
        assert_eq!(CountBounds::empty(), CountBounds::exact(0));
        assert_eq!(CountBounds::exact(7).exact_count(), Some(7));
        assert_eq!(CountBounds::new(1, Some(3)).exact_count(), None);
        assert_eq!(unk.exact_count(), None);
        assert_eq!(unk.lower(), 0);
        assert_eq!(unk.upper(), None);

        // Union overflow produces unknown upper, never panics
        let u_ov = max_b.union(one);
        assert_eq!(u_ov.lower(), u128::MAX);
        assert_eq!(u_ov.upper(), None);
        assert_eq!(u_ov.to_size_hint(), (usize::MAX, None));
        assert_eq!(one.union(unk), CountBounds::new(1, None));

        // Intersection with known & unknown uppers
        assert_eq!(
            CountBounds::new(2, Some(10)).intersection(CountBounds::new(4, Some(6))),
            CountBounds::new(0, Some(6))
        );
        assert_eq!(
            CountBounds::new(2, Some(10)).intersection(unk),
            CountBounds::new(0, Some(10))
        );
        assert_eq!(
            unk.intersection(CountBounds::new(2, Some(4))),
            CountBounds::new(0, Some(4))
        );
        assert_eq!(unk.intersection(unk), unk);

        // Difference & XOR with known & unknown uppers
        assert_eq!(
            CountBounds::new(10, Some(12)).difference(CountBounds::new(1, Some(4))),
            CountBounds::new(6, Some(12))
        );
        assert_eq!(
            CountBounds::new(10, Some(12)).difference(unk),
            CountBounds::new(0, Some(12))
        );
        assert_eq!(
            CountBounds::new(2, Some(3)).symmetric_difference(CountBounds::new(10, Some(12))),
            CountBounds::new(7, Some(15))
        );
        assert_eq!(max_b.symmetric_difference(one).upper(), None);
        assert_eq!(one.symmetric_difference(unk), CountBounds::new(0, None));

        // consume_one and size_hint projection
        assert_eq!(
            CountBounds::new(3, Some(5)).consume_one(),
            CountBounds::new(2, Some(4))
        );
        assert_eq!(unk.consume_one(), unk);
        assert_eq!(
            CountBounds::from_size_hint((4, None)),
            CountBounds::new(4, None)
        );
        assert_eq!(
            CountBounds::new(10, Some(20)).to_size_hint(),
            (10, Some(20))
        );

        // CountOverflow Display
        assert!(format!("{}", CountOverflow::ExceedsU128).contains("u128::MAX"));
        assert!(
            format!("{}", CountOverflow::ExceedsUsize { count: u128::MAX }).contains("usize::MAX")
        );
    }

    #[cfg(feature = "alloc")]
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "comprehensive unit test covering prepared arena limits, deep chains, and n-ary folds"
    )]
    fn prepared_set_expr_core_alloc_deep_limits_and_nonstatic_borrows() {
        use super::{PreparedExprError, PreparedExprLimits, PreparedSetExprBuilder};
        use alloc::collections::BTreeSet;
        use alloc::string::{String, ToString};

        let s1: BTreeSet<String> = ["alpha", "beta", "gamma"]
            .into_iter()
            .map(ToString::to_string)
            .collect();
        let s2: BTreeSet<String> = ["beta", "delta"]
            .into_iter()
            .map(ToString::to_string)
            .collect();

        // Lower typed SetView directly into PreparedSetExpr<'_, String, str>
        let typed = view(&s1).symmetric_difference(view(&s2));
        let prep = typed
            .try_prepare::<str>(PreparedExprLimits::default())
            .expect("prepare");
        assert!(prep.contains("alpha"));
        assert!(prep.contains("delta"));
        assert!(!prep.contains("beta"));
        assert_eq!(prep.try_count(), Ok(3));
        assert_eq!(prep.try_count_usize(), Ok(3));
        assert!(!prep.is_empty());
        assert_eq!(prep.node_count(), 3);
        assert_eq!(prep.leaf_count(), 2);
        assert!(prep.workspace_bytes() > 0);
        assert!(format!("{prep:?}").contains("PreparedSetExpr"));
        assert!(format!("{:?}", prep.iter()).contains("PreparedSetExprIter"));
        let collected: BTreeSet<&str> = (&prep).into_iter().map(String::as_str).collect();
        assert_eq!(collected, BTreeSet::from(["alpha", "delta", "gamma"]));

        // Non-static local borrows
        let local_a = String::from("local_a");
        let local_b = String::from("local_b");
        let set_local: BTreeSet<&str> = BTreeSet::from([local_a.as_str(), local_b.as_str()]);
        let local_view = view(&set_local);
        assert!(local_view.contains("local_a"));
        assert_eq!(local_view.try_count(), Ok(2));

        // Builder limits, invalid node IDs, empty operand list, Display formatting
        let mut b: PreparedSetExprBuilder<'_, String, str> =
            PreparedSetExprBuilder::with_limits(PreparedExprLimits::new(2, 1));
        assert_eq!(b.limits().max_nodes(), 2);
        assert_eq!(b.limits().max_leaves(), 1);
        assert!(format!("{b:?}").contains("PreparedSetExprBuilder"));
        let e_empty = b.try_intersection_all(&[]).unwrap_err();
        assert_eq!(e_empty, PreparedExprError::EmptyOperandList);
        assert!(format!("{e_empty}").contains("at least one operand"));

        let l0 = b.try_leaf(&s1).unwrap();
        assert_eq!(l0.index(), 0);
        let e_leaf = b.try_leaf(&s2).unwrap_err();
        assert_eq!(
            e_leaf,
            PreparedExprError::LeafLimitExceeded {
                required: 2,
                max_leaves: 1
            }
        );
        assert!(format!("{e_leaf}").contains("leaves"));

        let bad = super::NodeId::from_raw_for_test(99);
        let e_inv = b.try_union(&l0, &bad).unwrap_err();
        assert_eq!(
            e_inv,
            PreparedExprError::InvalidNode {
                index: 99,
                node_count: 1
            }
        );
        assert!(format!("{e_inv}").contains("out of range"));

        // Foreign handle with identical index 0 from another builder must be rejected.
        let mut other: PreparedSetExprBuilder<'_, String, str> = PreparedSetExprBuilder::new();
        let other_l0 = other.try_leaf(&s2).unwrap();
        assert_eq!(other_l0.index(), 0);
        assert_ne!(l0, other_l0);
        assert!(format!("{l0:?}").contains("NodeId(0)"));
        assert_eq!(
            b.try_union(&l0, &other_l0).unwrap_err(),
            PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            }
        );
        assert_eq!(
            b.try_intersection(&l0, &other_l0).unwrap_err(),
            PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            }
        );
        assert_eq!(
            b.try_difference(&l0, &other_l0).unwrap_err(),
            PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            }
        );
        assert_eq!(
            b.try_symmetric_difference(&l0, &other_l0).unwrap_err(),
            PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            }
        );
        assert_eq!(
            other.try_build(&l0).unwrap_err(),
            PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            }
        );

        // Moving a builder keeps its own handles valid; dropping/finalizing a builder
        // still prevents stale handles from matching any later builder even after
        // repeated allocations recycle heap slots.
        let stale_handle = {
            let mut moved_builder: PreparedSetExprBuilder<'_, String, str> =
                PreparedSetExprBuilder::new();
            let h0 = moved_builder.try_leaf(&s1).unwrap();
            let moved_again = moved_builder;
            let built = moved_again.try_build(&h0).unwrap();
            assert!(built.contains("alpha"));
            h0
        };
        for _ in 0..64 {
            let mut fresh: PreparedSetExprBuilder<'_, String, str> = PreparedSetExprBuilder::new();
            let f0 = fresh.try_leaf(&s2).unwrap();
            assert_eq!(f0.index(), stale_handle.index());
            assert_ne!(f0, stale_handle);
            assert_eq!(
                fresh.try_union(&f0, &stale_handle).unwrap_err(),
                PreparedExprError::InvalidNode {
                    index: 0,
                    node_count: 1
                }
            );
            assert_eq!(
                fresh
                    .try_union_all(core::slice::from_ref(&stale_handle))
                    .unwrap_err(),
                PreparedExprError::InvalidNode {
                    index: 0,
                    node_count: 1
                }
            );
            assert_eq!(
                fresh.try_build(&stale_handle).unwrap_err(),
                PreparedExprError::InvalidNode {
                    index: 0,
                    node_count: 1
                }
            );
        }

        let _empty_n = b.try_empty().unwrap();
        let e_node = b.try_union(&l0, &l0).unwrap_err();
        assert_eq!(
            e_node,
            PreparedExprError::NodeLimitExceeded {
                required: 3,
                max_nodes: 2
            }
        );
        assert!(format!("{e_node}").contains("nodes"));
        assert_eq!(b.node_count(), 2);
        assert_eq!(b.leaf_count(), 1);

        // Deep chain (> INLINE_EVAL_DEPTH = 32) exercises heap fallback without recursion
        let mut deep: PreparedSetExprBuilder<'_, String, str> = PreparedSetExprBuilder::default();
        let mut cur = deep.try_leaf(&s1).unwrap();
        let leaf2 = deep.try_leaf(&s2).unwrap();
        let empty = deep.try_empty().unwrap();
        for i in 0..48 {
            cur = match i % 4 {
                0 => deep.try_union(&cur, &empty).unwrap(),
                1 => deep.try_intersection(&cur, &cur).unwrap(),
                2 => deep.try_difference(&cur, &empty).unwrap(),
                _ => deep.try_symmetric_difference(&cur, &empty).unwrap(),
            };
        }
        let deep_root = deep.try_difference(&cur, &leaf2).unwrap();
        let deep_expr = deep.try_build(&deep_root).unwrap();
        assert!(deep_expr.contains("alpha"));
        assert!(deep_expr.contains("gamma"));
        assert!(!deep_expr.contains("beta"));
        assert!(!deep_expr.contains("delta"));
        assert_eq!(deep_expr.try_count(), Ok(2));

        // n-ary folds including empty union_all / sym_diff_all
        let mut nf: PreparedSetExprBuilder<'_, String, str> = PreparedSetExprBuilder::new();
        let eu = nf.try_union_all(&[]).unwrap();
        let ex = nf.try_symmetric_difference_all(&[]).unwrap();
        let a_id = nf.try_leaf(&s1).unwrap();
        let b_id = nf.try_leaf(&s2).unwrap();
        let ua = nf.try_union_all(&[eu, a_id.clone(), b_id.clone()]).unwrap();
        let ia = nf
            .try_intersection_all(&[a_id.clone(), b_id.clone()])
            .unwrap();
        let xa = nf.try_symmetric_difference_all(&[ex, a_id, b_id]).unwrap();
        let final_root = nf.try_difference(&ua, &ia).unwrap();
        let expr_final = nf.try_build(&final_root).unwrap();

        let mut nf2: PreparedSetExprBuilder<'_, String, str> = PreparedSetExprBuilder::new();
        let a2 = nf2.try_leaf(&s1).unwrap();
        let b2 = nf2.try_leaf(&s2).unwrap();
        let x2 = nf2.try_symmetric_difference_all(&[a2, b2]).unwrap();
        let expr_x2 = nf2.try_build(&x2).unwrap();
        assert_eq!(expr_final.try_count(), Ok(3));
        assert!(expr_final.is_subset(&expr_x2));
        assert!(expr_final.is_superset(&expr_x2));
        assert!(!expr_final.is_disjoint(&expr_x2));
        let _ = xa;

        // Empty prepared expression O(1) shortcuts
        let mut eb: PreparedSetExprBuilder<'_, String, str> = PreparedSetExprBuilder::new();
        let er = eb.try_empty().unwrap();
        let empty_expr = eb.try_build(&er).unwrap();
        assert!(empty_expr.is_empty());
        assert_eq!(empty_expr.try_count(), Ok(0));
        assert_eq!(empty_expr.iter().size_hint(), (0, Some(0)));
        assert_eq!(empty_expr.iter().next(), None);
        assert!(empty_expr.is_disjoint(&expr_final));
        assert!(empty_expr.is_subset(&expr_final));
        assert!(!<super::PreparedSetExpr<'_, String, str> as SetContains<
            str,
        >>::contains(&empty_expr, "alpha"));
    }
}
