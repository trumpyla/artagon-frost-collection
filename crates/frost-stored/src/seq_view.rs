//! Borrowed sequence views and positional sequence algebra (`[SEQ-MONOID]`,
//! `[SEQ-EFFECT]`).
//!
//! A [`SeqView`] borrows one or more positional sequence sources
//! ([`SeqSource`]) without cloning or allocating, and supports lazy
//! concatenation, checked slicing, reversal, positional zipping, exact-length
//! zipping, and key-sorted stable merge.
//!
//! * **No global bounds:** constructing or concatenating views requires no
//!   `Eq`, `Ord`, `Hash`, or `Clone` bound on elements.
//! * **Safe open opt-in:** [`SeqSource`] is a safe open marker trait for
//!   [`Elements`] implementations whose `elements()`
//!   traversal yields every occurrence in repeatable positional order.
//! * **Not a snapshot payload:** borrowed views never implement
//!   [`SnapshotValue`](crate::SnapshotValue).
//!
//! ```
//! # extern crate frost_stored as frost;
//! use frost::family::FrozenVec;
//! use frost::seq_view::seq_view;
//!
//! let left: FrozenVec<i32> = [1, 3, 5].into();
//! let right = [2, 3, 6];
//! let cat: Vec<i32> = seq_view(&left).concat(seq_view(&right)).iter().copied().collect();
//! assert_eq!(cat, [1, 3, 5, 2, 3, 6]);
//!
//! let merged: Vec<i32> = seq_view(&left)
//!     .stable_merge_by_key(seq_view(&right), |&x| x)
//!     .iter()
//!     .copied()
//!     .collect();
//! assert_eq!(merged, [1, 2, 3, 3, 5, 6]);
//! ```

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::iter::{Chain, FusedIterator, Rev};
use core::marker::PhantomData;
use core::ops::Range;

use crate::adaptive::{InlineFrozenVec, InlineVec};
use crate::family::{FrozenOrderedBag, FrozenOrderedSet, FrozenVec, MutableVec};
use crate::read::{Elements, Len};
use crate::{Frozen, LengthMismatch};
use frost_core::__private::length_mismatch;

// ===========================================================================
// Safe open source marker
// ===========================================================================

/// Safe, open marker for positional sequence sources.
///
/// Implementing `SeqSource` declares that [`Elements::elements`] yields every
/// stored occurrence in positional order (retaining duplicates) and that
/// repeated calls yield the same sequence while the source is unchanged.
/// Incorrect external implementations may yield wrong logical answers, never
/// undefined behavior.
///
/// Built-in implementations cover slices, arrays, `Vec`, `Box<[T]>`,
/// `VecDeque`, [`Frozen<B>`], [`FrozenVec`], [`MutableVec`],
/// [`InlineFrozenVec`], and [`InlineVec`]. `LinkedList` and `BinaryHeap` are
/// excluded (`BinaryHeap` traversal is storage order, not positional).
pub trait SeqSource: Elements {}

impl<T> SeqSource for [T] {}
impl<T, const N: usize> SeqSource for [T; N] {}
impl<T> SeqSource for Vec<T> {}
impl<T> SeqSource for Box<[T]> {}
impl<T> SeqSource for VecDeque<T> {}
impl<B: SeqSource> SeqSource for Frozen<B> {}
impl<T> SeqSource for FrozenVec<T> {}
impl<T> SeqSource for MutableVec<T> {}
impl<T, const N: usize> SeqSource for InlineFrozenVec<T, N> {}
impl<T, const N: usize> SeqSource for InlineVec<T, N> {}

// ===========================================================================
// Errors
// ===========================================================================

/// Requested slice range was inverted (`start > end`) or exceeded the sequence
/// length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct SliceOutOfBounds {
    /// Requested inclusive start index.
    pub start: usize,
    /// Requested exclusive end index.
    pub end: usize,
    /// Actual sequence length.
    pub len: u128,
}

impl fmt::Display for SliceOutOfBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "slice range {}..{} out of bounds for sequence of length {}",
            self.start, self.end, self.len
        )
    }
}

impl core::error::Error for SliceOutOfBounds {}

// ===========================================================================
// Crate-local sealed expression node protocol (ADR-0022)
// ===========================================================================

mod private {
    pub trait Sealed {}
}

/// Expression node protocol for [`SeqView`]. Sealed inside this module; external
/// sequence types opt in through the open [`SeqSource`] trait.
pub trait SeqNode<'a>: private::Sealed {
    /// Borrowed element type yielded by traversal.
    type Item: 'a;
    /// Borrowing iterator yielding `&'a Self::Item` in positional order.
    type Iter: Iterator<Item = &'a Self::Item> + 'a;

    /// Produce a fresh positional iterator over this node.
    fn node_iter(&self) -> Self::Iter;
}

/// Exact wide-length capability for [`SeqView`] nodes backed by [`Len`] leaves.
pub trait SeqNodeLen: private::Sealed {
    /// Exact logical occurrence count as `u128`.
    fn node_len_wide(&self) -> u128;
}

/// Empty sequence identity (`ε` in `[SEQ-MONOID]`).
pub struct Empty<T>(PhantomData<fn() -> T>);

impl<T> Copy for Empty<T> {}
impl<T> Clone for Empty<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> fmt::Debug for Empty<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Empty").finish()
    }
}

impl<T> private::Sealed for Empty<T> {}

impl<'a, T: 'a> SeqNode<'a> for Empty<T> {
    type Item = T;
    type Iter = core::iter::Empty<&'a T>;

    #[inline]
    fn node_iter(&self) -> Self::Iter {
        core::iter::empty()
    }
}

impl<T> SeqNodeLen for Empty<T> {
    #[inline]
    fn node_len_wide(&self) -> u128 {
        0
    }
}

/// Leaf sequence node borrowing a [`SeqSource`].
pub struct Leaf<'a, S: ?Sized>(&'a S);

impl<S: ?Sized> Copy for Leaf<'_, S> {}
impl<S: ?Sized> Clone for Leaf<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S: ?Sized> fmt::Debug for Leaf<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Leaf").finish_non_exhaustive()
    }
}

impl<S: ?Sized> private::Sealed for Leaf<'_, S> {}

impl<'a, S: SeqSource + ?Sized> SeqNode<'a> for Leaf<'a, S>
where
    S::Item: 'a,
{
    type Item = S::Item;
    type Iter = S::Iter<'a>;

    #[inline]
    fn node_iter(&self) -> Self::Iter {
        self.0.elements()
    }
}

impl<S: SeqSource + Len + ?Sized> SeqNodeLen for Leaf<'_, S> {
    #[inline]
    fn node_len_wide(&self) -> u128 {
        self.0.len() as u128
    }
}

/// Concatenation node (`left ++ right`, `[SEQ-MONOID]`).
#[derive(Clone, Copy, Debug)]
pub struct Concat<L, R>(L, R);

impl<L, R> private::Sealed for Concat<L, R> {}

impl<'a, L, R> SeqNode<'a> for Concat<L, R>
where
    L: SeqNode<'a>,
    R: SeqNode<'a, Item = L::Item>,
{
    type Item = L::Item;
    type Iter = Chain<L::Iter, R::Iter>;

    #[inline]
    fn node_iter(&self) -> Self::Iter {
        self.0.node_iter().chain(self.1.node_iter())
    }
}

impl<L: SeqNodeLen, R: SeqNodeLen> SeqNodeLen for Concat<L, R> {
    #[inline]
    fn node_len_wide(&self) -> u128 {
        self.0
            .node_len_wide()
            .saturating_add(self.1.node_len_wide())
    }
}

/// Validated positional slice node (`inner[start..start + len]`).
#[derive(Clone, Copy, Debug)]
pub struct Slice<N> {
    inner: N,
    start: usize,
    len: usize,
    back_skip: u128,
}

impl<N> private::Sealed for Slice<N> {}

/// Iterator over a validated [`Slice`] node. Supports forward and, when the
/// underlying node iterator is double-ended, reverse traversal.
#[derive(Clone)]
pub struct SliceIter<I> {
    inner: I,
    front_skip: usize,
    back_skip: u128,
    remaining: usize,
}

impl<I> fmt::Debug for SliceIter<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliceIter")
            .field("remaining", &self.remaining)
            .finish_non_exhaustive()
    }
}

#[inline]
fn consume_front_skip<I: Iterator>(iter: &mut I, skip: &mut usize) {
    if *skip > 0 {
        let step = *skip - 1;
        *skip = 0;
        let _ = iter.nth(step);
    }
}

#[inline]
fn consume_back_skip<I: DoubleEndedIterator>(iter: &mut I, skip: &mut u128) {
    while *skip > 0 {
        let step = usize::try_from(*skip).unwrap_or(usize::MAX);
        *skip -= step as u128;
        let _ = iter.nth_back(step - 1);
    }
}

impl<I: Iterator> Iterator for SliceIter<I> {
    type Item = I::Item;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        consume_front_skip(&mut self.inner, &mut self.front_skip);
        let item = self.inner.next();
        if item.is_some() {
            self.remaining -= 1;
        } else {
            self.remaining = 0;
        }
        item
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<I: DoubleEndedIterator> DoubleEndedIterator for SliceIter<I> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        consume_back_skip(&mut self.inner, &mut self.back_skip);
        let item = self.inner.next_back();
        if item.is_some() {
            self.remaining -= 1;
        } else {
            self.remaining = 0;
        }
        item
    }
}

impl<I: Iterator> ExactSizeIterator for SliceIter<I> {
    #[inline]
    fn len(&self) -> usize {
        self.remaining
    }
}

impl<I: Iterator> FusedIterator for SliceIter<I> {}

impl<'a, N: SeqNode<'a>> SeqNode<'a> for Slice<N> {
    type Item = N::Item;
    type Iter = SliceIter<N::Iter>;

    #[inline]
    fn node_iter(&self) -> Self::Iter {
        SliceIter {
            inner: self.inner.node_iter(),
            front_skip: self.start,
            back_skip: self.back_skip,
            remaining: self.len,
        }
    }
}

impl<N> SeqNodeLen for Slice<N> {
    #[inline]
    fn node_len_wide(&self) -> u128 {
        self.len as u128
    }
}

/// Reversed sequence node (`reverse(s)`).
#[derive(Clone, Copy, Debug)]
pub struct Reverse<N>(N);

impl<N> private::Sealed for Reverse<N> {}

impl<'a, N> SeqNode<'a> for Reverse<N>
where
    N: SeqNode<'a>,
    N::Iter: DoubleEndedIterator,
{
    type Item = N::Item;
    type Iter = Rev<N::Iter>;

    #[inline]
    fn node_iter(&self) -> Self::Iter {
        self.0.node_iter().rev()
    }
}

impl<N: SeqNodeLen> SeqNodeLen for Reverse<N> {
    #[inline]
    fn node_len_wide(&self) -> u128 {
        self.0.node_len_wide()
    }
}

// ===========================================================================
// SeqView and SeqViewIter
// ===========================================================================

/// Borrowed sequence view over one or more positional [`SeqSource`] operands.
///
/// Construct with [`seq_view`] or [`empty_seq`]. Operations are lazy,
/// allocation-free, and preserve exact positional order and duplicate
/// occurrences.
#[derive(Clone, Copy, Debug)]
pub struct SeqView<N>(N);

/// Borrow a [`SeqSource`] as a [`SeqView`].
#[inline]
pub fn seq_view<S: SeqSource + ?Sized>(source: &S) -> SeqView<Leaf<'_, S>> {
    SeqView(Leaf(source))
}

/// Construct an empty [`SeqView`] (the identity element `ε` of `[SEQ-MONOID]`).
#[inline]
pub const fn empty_seq<T>() -> SeqView<Empty<T>> {
    SeqView(Empty(PhantomData))
}

/// Borrowing positional iterator produced by [`SeqView::iter`].
pub struct SeqViewIter<'a, N: SeqNode<'a>> {
    inner: N::Iter,
    done: bool,
}

impl<'a, N: SeqNode<'a>> Clone for SeqViewIter<'a, N>
where
    N::Iter: Clone,
{
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            done: self.done,
        }
    }
}

impl<'a, N: SeqNode<'a>> fmt::Debug for SeqViewIter<'a, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeqViewIter").finish_non_exhaustive()
    }
}

impl<'a, N: SeqNode<'a>> Iterator for SeqViewIter<'a, N> {
    type Item = &'a N::Item;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let next = self.inner.next();
        if next.is_none() {
            self.done = true;
        }
        next
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            (0, Some(0))
        } else {
            self.inner.size_hint()
        }
    }
}

impl<'a, N: SeqNode<'a>> DoubleEndedIterator for SeqViewIter<'a, N>
where
    N::Iter: DoubleEndedIterator,
{
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let next = self.inner.next_back();
        if next.is_none() {
            self.done = true;
        }
        next
    }
}

impl<'a, N: SeqNode<'a>> ExactSizeIterator for SeqViewIter<'a, N>
where
    N::Iter: ExactSizeIterator,
{
    #[inline]
    fn len(&self) -> usize {
        if self.done { 0 } else { self.inner.len() }
    }
}

impl<'a, N: SeqNode<'a>> FusedIterator for SeqViewIter<'a, N> {}

impl<N> SeqView<N> {
    /// Concatenate `self` followed by `other` (`[SEQ-MONOID]`).
    #[inline]
    pub fn concat<M>(self, other: SeqView<M>) -> SeqView<Concat<N, M>> {
        SeqView(Concat(self.0, other.0))
    }

    /// Positional pairing up to `min(len(self), len(other))`, with no synthetic
    /// padding.
    #[inline]
    pub fn zip<M>(self, other: SeqView<M>) -> Zip<N, M> {
        Zip(self.0, other.0)
    }

    /// Checked equal-length positional pairing.
    ///
    /// # Errors
    /// [`LengthMismatch`] when `self.len_wide() != other.len_wide()`.
    pub fn try_zip_exact<M>(self, other: SeqView<M>) -> Result<ZipExact<N, M>, LengthMismatch>
    where
        N: SeqNodeLen,
        M: SeqNodeLen,
    {
        let left_len = self.0.node_len_wide();
        let right_len = other.0.node_len_wide();
        if left_len != right_len {
            let expected = usize::try_from(left_len).unwrap_or(usize::MAX);
            let mut actual = usize::try_from(right_len).unwrap_or(usize::MAX);
            if expected == actual {
                actual = expected.saturating_sub(1);
            }
            return Err(length_mismatch(expected, actual));
        }
        Ok(ZipExact(self.0, other.0))
    }

    /// Validated positional slice `range` (`start..end`).
    ///
    /// # Errors
    /// [`SliceOutOfBounds`] when `range.start > range.end` or
    /// `range.end as u128 > self.len_wide()`.
    pub fn try_slice(self, range: Range<usize>) -> Result<SeqView<Slice<N>>, SliceOutOfBounds>
    where
        N: SeqNodeLen,
    {
        let total = self.0.node_len_wide();
        let start = range.start;
        let end = range.end;
        if start > end || (end as u128) > total {
            return Err(SliceOutOfBounds {
                start,
                end,
                len: total,
            });
        }
        Ok(SeqView(Slice {
            inner: self.0,
            start,
            len: end - start,
            back_skip: total - (end as u128),
        }))
    }

    /// Reversed positional view (`reverse(s ++ t) == reverse(t) ++ reverse(s)`).
    #[inline]
    pub fn rev(self) -> SeqView<Reverse<N>> {
        SeqView(Reverse(self.0))
    }

    /// Stable merge of two key-sorted views; ties take the left occurrence first.
    ///
    /// **Precondition:** both inputs should already be non-decreasing under
    /// `key`. Unsorted inputs never panic and still yield every occurrence from
    /// both operands in a deterministic, unspecified order.
    #[inline]
    pub fn stable_merge_by_key<'a, M, F, B>(self, other: SeqView<M>, key: F) -> StableMerge<N, M, F>
    where
        N: SeqNode<'a>,
        M: SeqNode<'a, Item = N::Item>,
        F: Fn(&N::Item) -> B,
        B: Ord,
    {
        StableMerge {
            left: self.0,
            right: other.0,
            key,
        }
    }

    /// Borrowed positional iterator over every occurrence in `self`.
    #[inline]
    pub fn iter<'a>(&self) -> SeqViewIter<'a, N>
    where
        N: SeqNode<'a>,
    {
        SeqViewIter {
            inner: self.0.node_iter(),
            done: false,
        }
    }

    /// Exact logical occurrence count as `u128`.
    #[inline]
    pub fn len_wide(&self) -> u128
    where
        N: SeqNodeLen,
    {
        self.0.node_len_wide()
    }

    /// `true` when the sequence has zero occurrences.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        N: SeqNodeLen,
    {
        self.0.node_len_wide() == 0
    }

    /// Borrow the occurrence at positional `index`, or `None` if out of bounds.
    #[inline]
    pub fn get<'a>(&self, index: usize) -> Option<&'a N::Item>
    where
        N: SeqNode<'a>,
    {
        self.iter().nth(index)
    }

    /// First occurrence in positional order, or `None` when empty.
    #[inline]
    pub fn first<'a>(&self) -> Option<&'a N::Item>
    where
        N: SeqNode<'a>,
    {
        self.iter().next()
    }

    /// Last occurrence in positional order, or `None` when empty.
    #[inline]
    pub fn last<'a>(&self) -> Option<&'a N::Item>
    where
        N: SeqNode<'a>,
        N::Iter: DoubleEndedIterator,
    {
        self.iter().next_back()
    }

    /// Materialize this view into a [`FrozenVec`] by cloning each occurrence.
    pub fn to_frozen_vec<'a>(&self) -> FrozenVec<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Clone,
    {
        self.iter().cloned().collect()
    }

    /// Occurrence-count homomorphism `count: Seq(K) -> Bag(K)`.
    ///
    /// Maps concatenation `++` to additive bag sum (`count(s ++ t) ==
    /// sum(count(s), count(t))`) and preserves the first occurrence
    /// representative of each equivalence class.
    ///
    /// # Panics
    /// If the view yields more than `u64::MAX` occurrences.
    pub fn to_ordered_bag<'a>(&self) -> FrozenOrderedBag<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Ord + Clone,
    {
        self.iter().cloned().collect()
    }

    /// Support homomorphism `support ∘ count: Seq(K) -> Set(K)`.
    ///
    /// Maps concatenation `++` to set union and keeps the first representative
    /// of each equivalence class.
    pub fn to_ordered_set<'a>(&self) -> FrozenOrderedSet<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Ord + Clone,
    {
        self.iter().cloned().collect()
    }
}

impl<'a, N: SeqNode<'a>> IntoIterator for &'a SeqView<N> {
    type Item = &'a N::Item;
    type IntoIter = SeqViewIter<'a, N>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// ===========================================================================
// Zip & ZipExact
// ===========================================================================

/// Positional zip view pairing elements up to `min(len(left), len(right))`.
#[derive(Clone, Copy, Debug)]
pub struct Zip<L, R>(L, R);

/// Borrowing iterator over a [`Zip`] or [`ZipExact`] view.
pub struct ZipIter<LI, RI> {
    left: LI,
    right: RI,
    done: bool,
}

impl<LI: Clone, RI: Clone> Clone for ZipIter<LI, RI> {
    fn clone(&self) -> Self {
        Self {
            left: self.left.clone(),
            right: self.right.clone(),
            done: self.done,
        }
    }
}

impl<LI, RI> fmt::Debug for ZipIter<LI, RI> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZipIter").finish_non_exhaustive()
    }
}

impl<LI: Iterator, RI: Iterator> Iterator for ZipIter<LI, RI> {
    type Item = (LI::Item, RI::Item);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        if let (Some(a), Some(b)) = (self.left.next(), self.right.next()) {
            Some((a, b))
        } else {
            self.done = true;
            None
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        let (l_lo, l_hi) = self.left.size_hint();
        let (r_lo, r_hi) = self.right.size_hint();
        let lo = l_lo.min(r_lo);
        let hi = match (l_hi, r_hi) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        (lo, hi)
    }
}

impl<LI: Iterator, RI: Iterator> FusedIterator for ZipIter<LI, RI> {}

impl<L, R> Zip<L, R> {
    /// Borrowed positional pair iterator.
    #[inline]
    pub fn iter<'a>(&self) -> ZipIter<L::Iter, R::Iter>
    where
        L: SeqNode<'a>,
        R: SeqNode<'a>,
    {
        ZipIter {
            left: self.0.node_iter(),
            right: self.1.node_iter(),
            done: false,
        }
    }

    /// Number of paired positions (`min(left.len_wide(), right.len_wide())`).
    #[inline]
    pub fn len_wide(&self) -> u128
    where
        L: SeqNodeLen,
        R: SeqNodeLen,
    {
        self.0.node_len_wide().min(self.1.node_len_wide())
    }

    /// `true` when either input is empty.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        L: SeqNodeLen,
        R: SeqNodeLen,
    {
        self.len_wide() == 0
    }
}

impl<'a, L: SeqNode<'a>, R: SeqNode<'a>> IntoIterator for &'a Zip<L, R> {
    type Item = (&'a L::Item, &'a R::Item);
    type IntoIter = ZipIter<L::Iter, R::Iter>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Checked equal-length positional zip view returned by
/// [`SeqView::try_zip_exact`].
#[derive(Clone, Copy, Debug)]
pub struct ZipExact<L, R>(L, R);

impl<L, R> ZipExact<L, R> {
    /// Borrowed positional pair iterator.
    #[inline]
    pub fn iter<'a>(&self) -> ZipIter<L::Iter, R::Iter>
    where
        L: SeqNode<'a>,
        R: SeqNode<'a>,
    {
        ZipIter {
            left: self.0.node_iter(),
            right: self.1.node_iter(),
            done: false,
        }
    }

    /// Common logical length of both operands.
    #[inline]
    pub fn len_wide(&self) -> u128
    where
        L: SeqNodeLen,
    {
        self.0.node_len_wide()
    }

    /// `true` when both operands are empty.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        L: SeqNodeLen,
    {
        self.0.node_len_wide() == 0
    }
}

impl<'a, L: SeqNode<'a>, R: SeqNode<'a>> IntoIterator for &'a ZipExact<L, R> {
    type Item = (&'a L::Item, &'a R::Item);
    type IntoIter = ZipIter<L::Iter, R::Iter>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// ===========================================================================
// StableMerge
// ===========================================================================

/// Lazy stable merge of two key-sorted sequence views (`[SEQ-EFFECT]`).
///
/// Retains every duplicate occurrence from both operands and takes the left
/// operand first on equal keys. Each visited element's key function is invoked
/// at most once, and trailing elements after the opposite side ends bypass the
/// key function completely.
#[derive(Clone, Copy)]
pub struct StableMerge<L, R, F> {
    left: L,
    right: R,
    key: F,
}

impl<L, R, F> fmt::Debug for StableMerge<L, R, F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StableMerge").finish_non_exhaustive()
    }
}

/// Borrowing iterator for [`StableMerge`].
pub struct StableMergeIter<'a, LI, RI, F, T, B> {
    left: LI,
    right: RI,
    left_head: Option<(&'a T, Option<B>)>,
    right_head: Option<(&'a T, Option<B>)>,
    left_done: bool,
    right_done: bool,
    key: F,
}

impl<LI, RI, F, T, B> fmt::Debug for StableMergeIter<'_, LI, RI, F, T, B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StableMergeIter").finish_non_exhaustive()
    }
}

impl<'a, LI, RI, F, T: 'a, B> Iterator for StableMergeIter<'a, LI, RI, F, T, B>
where
    LI: Iterator<Item = &'a T>,
    RI: Iterator<Item = &'a T>,
    F: FnMut(&T) -> B,
    B: Ord,
{
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left_head.is_none() && !self.left_done {
            match self.left.next() {
                Some(item) => self.left_head = Some((item, None)),
                None => self.left_done = true,
            }
        }
        if self.right_head.is_none() && !self.right_done {
            match self.right.next() {
                Some(item) => self.right_head = Some((item, None)),
                None => self.right_done = true,
            }
        }

        match (&mut self.left_head, &mut self.right_head) {
            (Some((l_item, l_key)), Some((r_item, r_key))) => {
                let lk: &B = &*l_key.get_or_insert_with(|| (self.key)(l_item));
                let rk: &B = &*r_key.get_or_insert_with(|| (self.key)(r_item));
                if matches!(lk.cmp(rk), Ordering::Less | Ordering::Equal) {
                    self.left_head.take().map(|(item, _)| item)
                } else {
                    self.right_head.take().map(|(item, _)| item)
                }
            }
            (Some(_), None) => self.left_head.take().map(|(item, _)| item),
            (None, Some(_)) => self.right_head.take().map(|(item, _)| item),
            (None, None) => None,
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let buffered =
            usize::from(self.left_head.is_some()) + usize::from(self.right_head.is_some());
        let (l_lo, l_hi) = if self.left_done {
            (0, Some(0))
        } else {
            self.left.size_hint()
        };
        let (r_lo, r_hi) = if self.right_done {
            (0, Some(0))
        } else {
            self.right.size_hint()
        };
        let lo = l_lo.saturating_add(r_lo).saturating_add(buffered);
        let hi = l_hi
            .zip(r_hi)
            .and_then(|(a, b)| a.checked_add(b)?.checked_add(buffered));
        (lo, hi)
    }
}

impl<'a, LI, RI, F, T: 'a, B> FusedIterator for StableMergeIter<'a, LI, RI, F, T, B>
where
    LI: Iterator<Item = &'a T>,
    RI: Iterator<Item = &'a T>,
    F: FnMut(&T) -> B,
    B: Ord,
{
}

impl<L, R, F> StableMerge<L, R, F> {
    /// Borrowed merge iterator using a shared `Fn` key extractor.
    #[inline]
    pub fn iter<'a, B>(&self) -> StableMergeIter<'a, L::Iter, R::Iter, &F, L::Item, B>
    where
        L: SeqNode<'a>,
        R: SeqNode<'a, Item = L::Item>,
        F: Fn(&L::Item) -> B,
        B: Ord,
    {
        StableMergeIter {
            left: self.left.node_iter(),
            right: self.right.node_iter(),
            left_head: None,
            right_head: None,
            left_done: false,
            right_done: false,
            key: &self.key,
        }
    }

    /// Consuming merge iterator accepting any `FnMut` key extractor (for
    /// example a callback-counting probe).
    #[inline]
    pub fn into_merge_iter<'a, B>(self) -> StableMergeIter<'a, L::Iter, R::Iter, F, L::Item, B>
    where
        L: SeqNode<'a>,
        R: SeqNode<'a, Item = L::Item>,
        F: FnMut(&L::Item) -> B,
        B: Ord,
    {
        StableMergeIter {
            left: self.left.node_iter(),
            right: self.right.node_iter(),
            left_head: None,
            right_head: None,
            left_done: false,
            right_done: false,
            key: self.key,
        }
    }

    /// Total occurrence count across both operands.
    #[inline]
    pub fn len_wide(&self) -> u128
    where
        L: SeqNodeLen,
        R: SeqNodeLen,
    {
        self.left
            .node_len_wide()
            .saturating_add(self.right.node_len_wide())
    }

    /// `true` when both operands are empty.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        L: SeqNodeLen,
        R: SeqNodeLen,
    {
        self.len_wide() == 0
    }
}
