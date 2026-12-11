//! Stored set-view bindings ([`SetSource`]), re-exports of [`SetView`] and
//! [`PreparedSetExpr`], and consuming set algebra (`into_union`,
//! `into_intersection`, `into_difference`, `into_symmetric_difference`) for
//! Frost's ordinary stored set families.
//!
//! # Consuming set algebra contracts
//! - **No `Clone` required:** Elements are moved into the result or dropped
//!   cleanly exactly once (including under partial iteration or key-comparison
//!   unwinding).
//! - **Representative retention (`[SET-REP]`):** `into_union`,
//!   `into_intersection`, and `into_difference` always retain the left
//!   operand's stored representative; `into_symmetric_difference` retains the
//!   sole surviving operand's representative and drops both copies of shared
//!   elements.
//! - **Zero-copy fast paths:** Empty-operand cases return the surviving buffer
//!   directly without reallocating or moving elements where storage ownership
//!   and hashing policy permit it; disjoint-range ordered unions concatenate
//!   both sorted ranges in linear time without element comparisons.
//! - **Preserved hashing policy (`std`):** Consuming hash-set operations
//!   preserve `self`'s hasher `S` without requiring `S: Default` or `S: Clone`,
//!   and accept any `S2: BuildHasher` on the right operand.

use alloc::vec::{self, Vec};
use core::cmp::Ordering;
use core::fmt;
use core::iter::FusedIterator;

#[cfg(feature = "std")]
use core::hash::{BuildHasher, Hash};

pub use frost_core::set_view::{
    CountBounds, CountOverflow, DEFAULT_MAX_LEAVES, DEFAULT_MAX_NODES, Difference, Intersection,
    Leaf, NodeBounds, NodeContains, NodeId, NodeItem, PrepareNode, PreparedExprError,
    PreparedExprLimits, PreparedSetExpr, PreparedSetExprBuilder, PreparedSetExprIter, SetNode,
    SetSource, SetView, SetViewIter, SortedSetSource, SymmetricDifference, Union, view,
};

#[cfg(feature = "std")]
use crate::family::{FrozenHashSet, MutableHashSet};
use crate::family::{FrozenOrderedSet, MutableOrderedSet};

// ---------------------------------------------------------------------------
// `SetSource` bindings for ordinary stored set families
// ---------------------------------------------------------------------------

impl<T> SetSource for FrozenOrderedSet<T> {}
impl<T> SetSource for MutableOrderedSet<T> {}
impl<T: Ord> SortedSetSource for FrozenOrderedSet<T> {}
impl<T: Ord> SortedSetSource for MutableOrderedSet<T> {}

#[cfg(feature = "std")]
impl<T, S> SetSource for FrozenHashSet<T, S> {}

#[cfg(feature = "std")]
impl<T, S> SetSource for MutableHashSet<T, S> {}

// ---------------------------------------------------------------------------
// Helpers for strictly ascending slices and consuming ordered merges
// ---------------------------------------------------------------------------

fn slices_disjoint_ranges<T: Ord>(left: &[T], right: &[T]) -> bool {
    match (left.first(), left.last(), right.first(), right.last()) {
        (Some(lf), Some(ll), Some(rf), Some(rl)) => ll < rf || rl < lf,
        _ => true,
    }
}

/// Advance `slice` past all elements strictly less than `target`, using
/// exponential bracketing when the skipped gap grows.
fn advance_to_ge<'a, T: Ord>(slice: &'a [T], target: &T) -> &'a [T] {
    let Some(first) = slice.first() else {
        return slice;
    };
    if first >= target {
        return slice;
    }
    if slice.last().is_none_or(|last| last < target) {
        return &[];
    }
    let mut lo = 1;
    let mut hi = 1;
    while hi < slice.len() && &slice[hi] < target {
        lo = hi + 1;
        hi = hi.saturating_mul(2).min(slice.len());
    }
    let offset = slice[lo..hi].partition_point(|item| item < target);
    &slice[lo + offset..]
}

struct OrderedMergePair<T> {
    left: vec::IntoIter<T>,
    right: vec::IntoIter<T>,
    peek_l: Option<T>,
    peek_r: Option<T>,
}

impl<T> OrderedMergePair<T> {
    fn new(left: Vec<T>, right: Vec<T>) -> Self {
        Self {
            left: left.into_iter(),
            right: right.into_iter(),
            peek_l: None,
            peek_r: None,
        }
    }

    #[inline]
    fn left_len(&self) -> usize {
        self.left.len() + usize::from(self.peek_l.is_some())
    }

    #[inline]
    fn right_len(&self) -> usize {
        self.right.len() + usize::from(self.peek_r.is_some())
    }

    #[inline]
    fn ensure_both(&mut self) {
        if self.peek_l.is_none() {
            self.peek_l = self.left.next();
        }
        if self.peek_r.is_none() {
            self.peek_r = self.right.next();
        }
    }

    fn drop_all(&mut self) {
        self.peek_l = None;
        self.peek_r = None;
        self.left = Vec::new().into_iter();
        self.right = Vec::new().into_iter();
    }
}

// ---------------------------------------------------------------------------
// Lazy consuming iterators for `FrozenOrderedSet<T>`
// ---------------------------------------------------------------------------

/// Consuming ascending union iterator over two [`FrozenOrderedSet`]s.
///
/// Retains the left operand's representative on overlap and drops the right
/// duplicate immediately. Dropping the iterator early drops all remaining
/// unyielded elements from both inputs exactly once.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IntoSetUnion<T> {
    pair: OrderedMergePair<T>,
}

impl<T> fmt::Debug for IntoSetUnion<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntoSetUnion")
            .field("left_remaining", &self.pair.left_len())
            .field("right_remaining", &self.pair.right_len())
            .finish()
    }
}

impl<T: Ord> Iterator for IntoSetUnion<T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        self.pair.ensure_both();
        match (self.pair.peek_l.as_ref(), self.pair.peek_r.as_ref()) {
            (Some(l), Some(r)) => match l.cmp(r) {
                Ordering::Less => self.pair.peek_l.take(),
                Ordering::Greater => self.pair.peek_r.take(),
                Ordering::Equal => {
                    let keep = self.pair.peek_l.take();
                    let _drop_right = self.pair.peek_r.take();
                    keep
                }
            },
            (Some(_), None) => self.pair.peek_l.take(),
            (None, Some(_)) => self.pair.peek_r.take(),
            (None, None) => None,
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let l = self.pair.left_len();
        let r = self.pair.right_len();
        (l.max(r), l.checked_add(r))
    }
}

impl<T: Ord> FusedIterator for IntoSetUnion<T> {}

/// Consuming ascending intersection iterator over two [`FrozenOrderedSet`]s.
///
/// Retains the left operand's representative on overlap and drops all
/// non-matching elements and all right elements.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IntoSetIntersection<T> {
    pair: OrderedMergePair<T>,
}

impl<T> fmt::Debug for IntoSetIntersection<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntoSetIntersection")
            .field("left_remaining", &self.pair.left_len())
            .field("right_remaining", &self.pair.right_len())
            .finish()
    }
}

impl<T: Ord> Iterator for IntoSetIntersection<T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.pair.ensure_both();
            if let (Some(l), Some(r)) = (self.pair.peek_l.as_ref(), self.pair.peek_r.as_ref()) {
                match l.cmp(r) {
                    Ordering::Less => {
                        let _drop_left = self.pair.peek_l.take();
                    }
                    Ordering::Greater => {
                        let _drop_right = self.pair.peek_r.take();
                    }
                    Ordering::Equal => {
                        let keep = self.pair.peek_l.take();
                        let _drop_right = self.pair.peek_r.take();
                        return keep;
                    }
                }
            } else {
                self.pair.drop_all();
                return None;
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let l = self.pair.left_len();
        let r = self.pair.right_len();
        (0, Some(l.min(r)))
    }
}

impl<T: Ord> FusedIterator for IntoSetIntersection<T> {}

/// Consuming ascending difference iterator (`left \ right`) over two
/// [`FrozenOrderedSet`]s.
///
/// Moves surviving left elements out without cloning and drops all matching
/// left elements and all right elements.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IntoSetDifference<T> {
    pair: OrderedMergePair<T>,
}

impl<T> fmt::Debug for IntoSetDifference<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntoSetDifference")
            .field("left_remaining", &self.pair.left_len())
            .field("right_remaining", &self.pair.right_len())
            .finish()
    }
}

impl<T: Ord> Iterator for IntoSetDifference<T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.pair.ensure_both();
            match (self.pair.peek_l.as_ref(), self.pair.peek_r.as_ref()) {
                (Some(l), Some(r)) => match l.cmp(r) {
                    Ordering::Less => return self.pair.peek_l.take(),
                    Ordering::Greater => {
                        let _drop_right = self.pair.peek_r.take();
                    }
                    Ordering::Equal => {
                        let _drop_left = self.pair.peek_l.take();
                        let _drop_right = self.pair.peek_r.take();
                    }
                },
                (Some(_), None) => return self.pair.peek_l.take(),
                (None, _) => {
                    self.pair.drop_all();
                    return None;
                }
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let l = self.pair.left_len();
        let r = self.pair.right_len();
        (l.saturating_sub(r), Some(l))
    }
}

impl<T: Ord> FusedIterator for IntoSetDifference<T> {}

/// Consuming ascending symmetric-difference iterator (`left △ right`) over two
/// [`FrozenOrderedSet`]s.
///
/// Retains the sole surviving operand's representative and drops both copies
/// of overlapping elements.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IntoSetSymmetricDifference<T> {
    pair: OrderedMergePair<T>,
}

impl<T> fmt::Debug for IntoSetSymmetricDifference<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntoSetSymmetricDifference")
            .field("left_remaining", &self.pair.left_len())
            .field("right_remaining", &self.pair.right_len())
            .finish()
    }
}

impl<T: Ord> Iterator for IntoSetSymmetricDifference<T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.pair.ensure_both();
            match (self.pair.peek_l.as_ref(), self.pair.peek_r.as_ref()) {
                (Some(l), Some(r)) => match l.cmp(r) {
                    Ordering::Less => return self.pair.peek_l.take(),
                    Ordering::Greater => return self.pair.peek_r.take(),
                    Ordering::Equal => {
                        let _drop_left = self.pair.peek_l.take();
                        let _drop_right = self.pair.peek_r.take();
                    }
                },
                (Some(_), None) => return self.pair.peek_l.take(),
                (None, Some(_)) => return self.pair.peek_r.take(),
                (None, None) => return None,
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let l = self.pair.left_len();
        let r = self.pair.right_len();
        (l.abs_diff(r), l.checked_add(r))
    }
}

impl<T: Ord> FusedIterator for IntoSetSymmetricDifference<T> {}

// ---------------------------------------------------------------------------
// Consuming set algebra on `FrozenOrderedSet<T>`
// ---------------------------------------------------------------------------

impl<T: Ord> FrozenOrderedSet<T> {
    /// Lazily consume both sets and yield their ascending union (`self ∪ other`),
    /// retaining `self`'s representative on overlap without cloning.
    pub fn into_union_iter(self, other: Self) -> IntoSetUnion<T> {
        IntoSetUnion {
            pair: OrderedMergePair::new(self.items.into_vec(), other.items.into_vec()),
        }
    }

    /// Lazily consume both sets and yield their ascending intersection
    /// (`self ∩ other`), retaining `self`'s representative without cloning.
    pub fn into_intersection_iter(self, other: Self) -> IntoSetIntersection<T> {
        IntoSetIntersection {
            pair: OrderedMergePair::new(self.items.into_vec(), other.items.into_vec()),
        }
    }

    /// Lazily consume both sets and yield their ascending difference
    /// (`self \ other`), moving surviving `self` elements without cloning.
    pub fn into_difference_iter(self, other: Self) -> IntoSetDifference<T> {
        IntoSetDifference {
            pair: OrderedMergePair::new(self.items.into_vec(), other.items.into_vec()),
        }
    }

    /// Lazily consume both sets and yield their ascending symmetric difference
    /// (`self △ other`), moving surviving elements without cloning.
    pub fn into_symmetric_difference_iter(self, other: Self) -> IntoSetSymmetricDifference<T> {
        IntoSetSymmetricDifference {
            pair: OrderedMergePair::new(self.items.into_vec(), other.items.into_vec()),
        }
    }

    /// Consume both sets and produce `self ∪ other`, retaining `self`'s
    /// representative on overlap without requiring `T: Clone`.
    ///
    /// Returns the non-empty operand directly without allocation or element
    /// moves when either input is empty, and concatenates disjoint-range
    /// operands directly without per-element merge comparisons.
    #[must_use]
    pub fn into_union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        if let (Some(a_last), Some(b_first)) = (self.items.last(), other.items.first())
            && a_last < b_first
        {
            let mut out = self.items.into_vec();
            out.reserve_exact(other.items.len());
            out.extend(other.items.into_vec());
            return Self {
                items: out.into_boxed_slice(),
            };
        }
        if let (Some(b_last), Some(a_first)) = (other.items.last(), self.items.first())
            && b_last < a_first
        {
            let mut out = other.items.into_vec();
            out.reserve_exact(self.items.len());
            out.extend(self.items.into_vec());
            return Self {
                items: out.into_boxed_slice(),
            };
        }
        let mut out = Vec::with_capacity(self.len().max(other.len()));
        out.extend(self.into_union_iter(other));
        Self {
            items: out.into_boxed_slice(),
        }
    }

    /// Consume both sets and produce `self ∩ other`, retaining `self`'s
    /// representative without requiring `T: Clone`.
    ///
    /// Filters `self`'s backing buffer in place; when `self ⊆ other`, no
    /// reallocation occurs. Empty or disjoint-endpoint inputs return an empty
    /// set without allocating.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_intersection(self, other: Self) -> Self {
        if self.is_empty() || other.is_empty() || slices_disjoint_ranges(&self.items, &other.items)
        {
            return Self::default();
        }
        let mut left = self.items.into_vec();
        let mut right_slice = &other.items[..];
        left.retain(|item| {
            right_slice = advance_to_ge(right_slice, item);
            if right_slice
                .first()
                .is_some_and(|r| r.cmp(item) == Ordering::Equal)
            {
                right_slice = &right_slice[1..];
                true
            } else {
                false
            }
        });
        Self {
            items: left.into_boxed_slice(),
        }
    }

    /// Consume both sets and produce `self \ other` without requiring `T: Clone`.
    ///
    /// Returns `self` directly without allocation or element moves when `self`
    /// is empty, `other` is empty, or their endpoint ranges are disjoint.
    /// Otherwise filters `self`'s backing buffer in place.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_difference(self, other: Self) -> Self {
        if self.is_empty() || other.is_empty() || slices_disjoint_ranges(&self.items, &other.items)
        {
            return self;
        }
        let mut left = self.items.into_vec();
        let mut right_slice = &other.items[..];
        left.retain(|item| {
            right_slice = advance_to_ge(right_slice, item);
            if right_slice
                .first()
                .is_some_and(|r| r.cmp(item) == Ordering::Equal)
            {
                right_slice = &right_slice[1..];
                false
            } else {
                true
            }
        });
        Self {
            items: left.into_boxed_slice(),
        }
    }

    /// Consume both sets and produce `self △ other` without requiring `T: Clone`.
    ///
    /// Returns the non-empty operand directly without allocation or element
    /// moves when either input is empty.
    #[must_use]
    pub fn into_symmetric_difference(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let cap = if slices_disjoint_ranges(&self.items, &other.items) {
            self.len() + other.len()
        } else {
            self.len().abs_diff(other.len())
        };
        let mut out = Vec::with_capacity(cap);
        out.extend(self.into_symmetric_difference_iter(other));
        Self {
            items: out.into_boxed_slice(),
        }
    }
}

// ---------------------------------------------------------------------------
// Consuming set algebra on `MutableOrderedSet<T>`
// ---------------------------------------------------------------------------

impl<T: Ord> MutableOrderedSet<T> {
    /// Consume both sets and produce `self ∪ other`, retaining `self`'s
    /// representative on overlap without requiring `T: Clone`.
    ///
    /// Reuses the larger backing tree when possible (using `replace` when
    /// moving `self` into `other` so `self`'s representatives always win).
    #[must_use]
    pub fn into_union(mut self, mut other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        if self.len() >= other.len() {
            for item in other.inner {
                let _ = self.inner.insert(item);
            }
            self
        } else {
            for item in self.inner {
                let _dropped_right = other.inner.replace(item);
            }
            other
        }
    }

    /// Consume both sets and produce `self ∩ other`, retaining `self`'s
    /// representative without requiring `T: Clone`.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_intersection(mut self, other: Self) -> Self {
        if self.is_empty() || other.is_empty() {
            return Self::new();
        }
        if other.len().saturating_mul(4) < self.len() {
            let mut out = Self::new();
            for item in &other.inner {
                if let Some(left_rep) = self.inner.take(item) {
                    let _ = out.inner.insert(left_rep);
                }
            }
            out
        } else {
            self.inner.retain(|item| other.inner.contains(item));
            self
        }
    }

    /// Consume both sets and produce `self \ other` without requiring `T: Clone`.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_difference(mut self, other: Self) -> Self {
        if self.is_empty() || other.is_empty() {
            return self;
        }
        if other.len() < self.len() {
            for item in &other.inner {
                let _ = self.inner.remove(item);
            }
        } else {
            self.inner.retain(|item| !other.inner.contains(item));
        }
        self
    }

    /// Consume both sets and produce `self △ other` without requiring `T: Clone`.
    #[must_use]
    pub fn into_symmetric_difference(mut self, mut other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        if self.len() >= other.len() {
            for item in other.inner {
                if !self.inner.remove(&item) {
                    let _ = self.inner.insert(item);
                }
            }
            self
        } else {
            for item in self.inner {
                if !other.inner.remove(&item) {
                    let _ = other.inner.insert(item);
                }
            }
            other
        }
    }
}

// ---------------------------------------------------------------------------
// Consuming set algebra on `FrozenHashSet<T, S>` & `MutableHashSet<T, S>` (`std`)
// ---------------------------------------------------------------------------

#[cfg(feature = "std")]
impl<T: Eq + Hash, S: BuildHasher> FrozenHashSet<T, S> {
    /// Consume both sets and produce `self ∪ other`, preserving `self`'s
    /// hashing policy `S` and `self`'s representatives on overlap without
    /// requiring `T: Clone`, `S: Clone`, or `S: Default`.
    #[must_use]
    pub fn into_union<S2: BuildHasher>(self, other: FrozenHashSet<T, S2>) -> Self {
        if other.is_empty() {
            return self;
        }
        let mut left = self.set;
        left.reserve(crate::family::extend_reservation(
            left.is_empty(),
            other.set.len(),
        ));
        for item in other.set {
            let _ = left.insert(item);
        }
        Self::from_set(left)
    }

    /// Consume both sets and produce `self ∩ other`, preserving `self`'s
    /// hashing policy `S` and `self`'s representatives without requiring
    /// `T: Clone`, `S: Clone`, or `S: Default`.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_intersection<S2: BuildHasher>(self, other: FrozenHashSet<T, S2>) -> Self {
        if self.is_empty() {
            return self;
        }
        let mut left = self.set;
        if other.is_empty() {
            left.clear();
            return Self::from_set(left);
        }
        left.retain(|item| other.set.contains(item));
        Self::from_set(left)
    }

    /// Consume both sets and produce `self \ other`, preserving `self`'s
    /// hashing policy `S` without requiring `T: Clone`, `S: Clone`, or
    /// `S: Default`.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_difference<S2: BuildHasher>(self, other: FrozenHashSet<T, S2>) -> Self {
        if self.is_empty() || other.is_empty() {
            return self;
        }
        let mut left = self.set;
        if other.set.len() < left.len() {
            for item in &other.set {
                let _ = left.remove(item);
            }
        } else {
            left.retain(|item| !other.set.contains(item));
        }
        Self::from_set(left)
    }

    /// Consume both sets and produce `self △ other`, preserving `self`'s
    /// hashing policy `S` and dropping both copies of shared elements without
    /// requiring `T: Clone`, `S: Clone`, or `S: Default`.
    #[must_use]
    pub fn into_symmetric_difference<S2: BuildHasher>(self, other: FrozenHashSet<T, S2>) -> Self {
        if other.is_empty() {
            return self;
        }
        let mut left = self.set;
        for item in other.set {
            if !left.remove(&item) {
                let _ = left.insert(item);
            }
        }
        Self::from_set(left)
    }
}

#[cfg(feature = "std")]
impl<T: Eq + Hash, S: BuildHasher> MutableHashSet<T, S> {
    /// Consume both mutable hash sets and produce `self ∪ other`, preserving
    /// `self`'s hashing policy `S` and `self`'s representatives on overlap
    /// without requiring `T: Clone`, `S: Clone`, or `S: Default`.
    #[must_use]
    pub fn into_union<S2: BuildHasher>(mut self, other: MutableHashSet<T, S2>) -> Self {
        if other.is_empty() {
            return self;
        }
        self.inner.reserve(crate::family::extend_reservation(
            self.inner.is_empty(),
            other.inner.len(),
        ));
        for item in other.inner {
            let _ = self.inner.insert(item);
        }
        self
    }

    /// Consume both mutable hash sets and produce `self ∩ other`, preserving
    /// `self`'s hashing policy `S` and `self`'s representatives without
    /// requiring `T: Clone`, `S: Clone`, or `S: Default`.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_intersection<S2: BuildHasher>(mut self, other: MutableHashSet<T, S2>) -> Self {
        if self.is_empty() {
            return self;
        }
        if other.is_empty() {
            self.inner.clear();
            return self;
        }
        self.inner.retain(|item| other.inner.contains(item));
        self
    }

    /// Consume both mutable hash sets and produce `self \ other`, preserving
    /// `self`'s hashing policy `S` without requiring `T: Clone`, `S: Clone`,
    /// or `S: Default`.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming set algebra takes both operands by value uniformly"
    )]
    pub fn into_difference<S2: BuildHasher>(mut self, other: MutableHashSet<T, S2>) -> Self {
        if self.is_empty() || other.is_empty() {
            return self;
        }
        if other.inner.len() < self.inner.len() {
            for item in &other.inner {
                let _ = self.inner.remove(item);
            }
        } else {
            self.inner.retain(|item| !other.inner.contains(item));
        }
        self
    }

    /// Consume both mutable hash sets and produce `self △ other`, preserving
    /// `self`'s hashing policy `S` and dropping both copies of shared elements
    /// without requiring `T: Clone`, `S: Clone`, or `S: Default`.
    #[must_use]
    pub fn into_symmetric_difference<S2: BuildHasher>(
        mut self,
        other: MutableHashSet<T, S2>,
    ) -> Self {
        if other.is_empty() {
            return self;
        }
        for item in other.inner {
            if !self.inner.remove(&item) {
                let _ = self.inner.insert(item);
            }
        }
        self
    }
}
