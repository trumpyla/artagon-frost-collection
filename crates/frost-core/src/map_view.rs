//! Borrowed map views ([`MapView`]), finite-map opt-in ([`MapSource`]),
//! three-way key alignment ([`Aligned`]), and lazy borrowed joins and
//! key restrictions.
//!
//! # Architecture
//! - **Core-only (`#![no_std]`, zero `alloc`):** [`Aligned`], [`MapSource`],
//!   [`map_view`], [`MapView`], [`MapEntries`], [`InnerJoin`], [`LeftJoin`],
//!   [`FullJoin`], [`KeyIntersection`], [`KeyDifference`], [`AlignWith`], and
//!   [`TryAlignWith`].
//! - **Probe-side minimalism:** Right-hand probe operations (`inner_join`,
//!   `left_join`, `intersection_by_key`, `difference_by_key`) require only
//!   [`ValueRef`] on the right operand — never [`Entries`] or [`LookupRef`] —
//!   so value-decoding engines such as `FrozenIntMap` and `FrozenIntervalMap`
//!   participate directly as right-hand probe sides. Only [`FullJoin`] and
//!   [`AlignWith`] / [`TryAlignWith`] require [`Entries`] on both sides.
//! - **Representative provenance (`[MAP-REP]`):** On overlapping keys, every
//!   join and alignment retains the **left** operand's stored key
//!   representative. Right-only keys retain the right operand's key.
//! - **Independent lifetimes:** [`InnerJoin`], [`LeftJoin`],
//!   [`KeyIntersection`], and [`KeyDifference`] borrow left and right maps
//!   with independent lifetimes `'l` and `'r`.
//! - **Fused sound iteration:** Underlying entry iterators are wrapped in
//!   [`Fuse`] so non-fused custom [`Entries`] implementations terminate
//!   permanently at their first `None` and report `(0, Some(0))` `size_hint`.
//! - **Snapshot boundary:** [`MapView`] and its iterators never implement
//!   [`SnapshotValue`](crate::SnapshotValue) or [`MapSource`].

use core::fmt;
use core::iter::{Fuse, FusedIterator};

use crate::Frozen;
use crate::read::{Entries, Len, LookupRef, MapTypes, ValueRef};

// ---------------------------------------------------------------------------
// Shared three-way alignment tag (`ADR-0027`)
// ---------------------------------------------------------------------------

/// Three-way alignment of a key or point present in at least one of two maps.
///
/// Public `align_with` callbacks across both stored maps and interval maps
/// receive `Aligned<&V, &U>` and never observe a both-absent state (`ADR-0027`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aligned<L, R> {
    /// Key or point is present only in the left map.
    Left(L),
    /// Key or point is present only in the right map.
    Right(R),
    /// Key or point is present in both maps.
    Both(L, R),
}

impl<L, R> Aligned<L, R> {
    /// Construct an [`Aligned`] from two optional values, returning `None` when
    /// both are absent.
    #[inline]
    pub fn from_options(left: Option<L>, right: Option<R>) -> Option<Self> {
        match (left, right) {
            (Some(l), None) => Some(Self::Left(l)),
            (None, Some(r)) => Some(Self::Right(r)),
            (Some(l), Some(r)) => Some(Self::Both(l, r)),
            (None, None) => None,
        }
    }

    /// `true` if this value is [`Aligned::Left`].
    #[inline]
    pub const fn is_left(&self) -> bool {
        matches!(self, Self::Left(_))
    }

    /// `true` if this value is [`Aligned::Right`].
    #[inline]
    pub const fn is_right(&self) -> bool {
        matches!(self, Self::Right(_))
    }

    /// `true` if this value is [`Aligned::Both`].
    #[inline]
    pub const fn is_both(&self) -> bool {
        matches!(self, Self::Both(_, _))
    }

    /// Extract the left value if present (`Left` or `Both`).
    #[inline]
    pub fn left(self) -> Option<L> {
        match self {
            Self::Left(l) | Self::Both(l, _) => Some(l),
            Self::Right(_) => None,
        }
    }

    /// Extract the right value if present (`Right` or `Both`).
    #[inline]
    pub fn right(self) -> Option<R> {
        match self {
            Self::Right(r) | Self::Both(_, r) => Some(r),
            Self::Left(_) => None,
        }
    }

    /// Extract both values if present (`Both`).
    #[inline]
    pub fn both(self) -> Option<(L, R)> {
        match self {
            Self::Both(l, r) => Some((l, r)),
            Self::Left(_) | Self::Right(_) => None,
        }
    }

    /// Borrow the inner payloads as `Aligned<&L, &R>`.
    #[inline]
    pub const fn as_ref(&self) -> Aligned<&L, &R> {
        match self {
            Self::Left(l) => Aligned::Left(l),
            Self::Right(r) => Aligned::Right(r),
            Self::Both(l, r) => Aligned::Both(l, r),
        }
    }

    /// Swap left and right sides (`Left <-> Right`, `Both(l, r) -> Both(r, l)`).
    #[inline]
    pub fn swap(self) -> Aligned<R, L> {
        match self {
            Self::Left(l) => Aligned::Right(l),
            Self::Right(r) => Aligned::Left(r),
            Self::Both(l, r) => Aligned::Both(r, l),
        }
    }

    /// Map the left payload, leaving `Right` unchanged.
    #[inline]
    pub fn map_left<L2>(self, f: impl FnOnce(L) -> L2) -> Aligned<L2, R> {
        match self {
            Self::Left(l) => Aligned::Left(f(l)),
            Self::Right(r) => Aligned::Right(r),
            Self::Both(l, r) => Aligned::Both(f(l), r),
        }
    }

    /// Map the right payload, leaving `Left` unchanged.
    #[inline]
    pub fn map_right<R2>(self, f: impl FnOnce(R) -> R2) -> Aligned<L, R2> {
        match self {
            Self::Left(l) => Aligned::Left(l),
            Self::Right(r) => Aligned::Right(f(r)),
            Self::Both(l, r) => Aligned::Both(l, f(r)),
        }
    }

    /// Map both sides independently.
    #[inline]
    pub fn bimap<L2, R2>(
        self,
        fl: impl FnOnce(L) -> L2,
        fr: impl FnOnce(R) -> R2,
    ) -> Aligned<L2, R2> {
        match self {
            Self::Left(l) => Aligned::Left(fl(l)),
            Self::Right(r) => Aligned::Right(fr(r)),
            Self::Both(l, r) => Aligned::Both(fl(l), fr(r)),
        }
    }

    /// Convert to `(Option<L>, Option<R>)`; at least one component is `Some`.
    #[inline]
    pub fn into_pair(self) -> (Option<L>, Option<R>) {
        match self {
            Self::Left(l) => (Some(l), None),
            Self::Right(r) => (None, Some(r)),
            Self::Both(l, r) => (Some(l), Some(r)),
        }
    }
}

impl<L: Copy, R: Copy> Aligned<&L, &R> {
    /// Copy both borrowed payloads into an owned `Aligned<L, R>`.
    #[inline]
    pub const fn copied(self) -> Aligned<L, R> {
        match self {
            Self::Left(&l) => Aligned::Left(l),
            Self::Right(&r) => Aligned::Right(r),
            Self::Both(&l, &r) => Aligned::Both(l, r),
        }
    }
}

impl<L: Clone, R: Clone> Aligned<&L, &R> {
    /// Clone both borrowed payloads into an owned `Aligned<L, R>`.
    #[inline]
    pub fn cloned(self) -> Aligned<L, R> {
        match self {
            Self::Left(l) => Aligned::Left(l.clone()),
            Self::Right(r) => Aligned::Right(r.clone()),
            Self::Both(l, r) => Aligned::Both(l.clone(), r.clone()),
        }
    }
}

// ---------------------------------------------------------------------------
// Safe open semantic opt-in: `MapSource`
// ---------------------------------------------------------------------------

/// Safe semantic opt-in marking a finite map whose lookups and entry
/// traversal describe one stable partial function from keys to values.
///
/// # Semantic contract
/// - When the type implements [`Entries`], every traversal via
///   [`Entries::entries`] yields each logical key at most once before its first
///   `None`, and independent calls observe the same finite mapping.
/// - When the type implements [`ValueRef`] or [`LookupRef`], lookup agrees
///   with [`Entries`] on one coherent key equivalence relation.
/// - Value-decoding or interval maps that cannot lend `&K` via [`Entries`]
///   still satisfy `MapSource` and participate as right-hand probe sides via
///   [`ValueRef`].
///
/// This trait is **safe**, not `unsafe`: an incorrect downstream
/// implementation may produce wrong algebraic results, never undefined
/// behavior.
pub trait MapSource: MapTypes {}

impl<B: MapSource> MapSource for Frozen<B> {}

#[cfg(feature = "alloc")]
impl<K, V> MapSource for alloc::collections::BTreeMap<K, V> {}

#[cfg(feature = "std")]
impl<K, V, S> MapSource for std::collections::HashMap<K, V, S> {}

// ---------------------------------------------------------------------------
// `MapView` entry point
// ---------------------------------------------------------------------------

/// Wrap a borrowed [`MapSource`] in a zero-allocation [`MapView`].
///
/// Constructing a view imposes no `Clone`, `Default`, `Debug`, `Ord`, `Hash`,
/// `Send`, `Sync`, or `'static` bounds on keys, values, or maps.
#[inline]
pub const fn map_view<M: MapSource + ?Sized>(map: &M) -> MapView<'_, M> {
    MapView { map }
}

/// Borrowed map view enabling zero-allocation lazy joins, key restrictions,
/// and three-way alignments across compatible [`MapSource`] types.
///
/// `MapView` never implements [`SnapshotValue`](crate::SnapshotValue) or
/// [`MapSource`].
#[must_use]
pub struct MapView<'a, M: ?Sized> {
    map: &'a M,
}

impl<M: ?Sized> Copy for MapView<'_, M> {}

impl<M: ?Sized> Clone for MapView<'_, M> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<M: ?Sized> fmt::Debug for MapView<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MapView").finish_non_exhaustive()
    }
}

impl<'a, M: MapSource + ?Sized> MapView<'a, M> {
    /// Entry count when the underlying map implements [`Len`].
    #[inline]
    pub fn len(&self) -> usize
    where
        M: Len,
    {
        self.map.len()
    }

    /// `true` when the underlying map is empty.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        M: Len,
    {
        self.map.is_empty()
    }

    /// Borrow the value associated with `key` via [`ValueRef`].
    #[inline]
    pub fn get_ref<Q: ?Sized>(&self, key: &Q) -> Option<&'a <M as ValueRef<Q>>::Value>
    where
        M: ValueRef<Q>,
    {
        self.map.get_ref(key)
    }

    /// `true` if `key` is present via [`ValueRef`].
    #[inline]
    pub fn contains_key<Q: ?Sized>(&self, key: &Q) -> bool
    where
        M: ValueRef<Q>,
    {
        self.map.get_ref(key).is_some()
    }

    /// Borrow the stored key representative and value for `key` via [`LookupRef`].
    #[inline]
    pub fn get_key_value<Q: ?Sized>(&self, key: &Q) -> Option<(&'a M::Key, &'a M::Value)>
    where
        M: LookupRef<Q>,
    {
        self.map.get_key_value(key)
    }

    /// Fused entry iterator over `self`.
    #[inline]
    pub fn entries(self) -> MapEntries<'a, M>
    where
        M: Entries,
    {
        MapEntries {
            iter: self.map.entries().fuse(),
        }
    }

    /// Lazy inner join yielding
    /// `(&'a M::Key, &'a M::Value, &'r <N as ValueRef<M::Key>>::Value)` for
    /// keys present in both maps.
    ///
    /// Driven by `self`; retains `self`'s stored key representative (`[MAP-REP]`)
    /// and borrows `other` with an independent lifetime `'r`. Only [`ValueRef`]
    /// is required on `other`.
    #[inline]
    pub fn inner_join<'r, N>(self, other: MapView<'r, N>) -> InnerJoin<'a, 'r, M, N>
    where
        M: Entries,
        N: MapSource + ValueRef<M::Key> + ?Sized,
    {
        InnerJoin {
            left: self.map.entries().fuse(),
            right: other.map,
        }
    }

    /// Lazy left outer join yielding
    /// `(&'a M::Key, &'a M::Value, Option<&'r <N as ValueRef<M::Key>>::Value>)`
    /// for every key in `self`.
    ///
    /// Retains `self`'s stored key representative (`[MAP-REP]`) and borrows
    /// `other` with an independent lifetime `'r`. Only [`ValueRef`] is required
    /// on `other`.
    #[inline]
    pub fn left_join<'r, N>(self, other: MapView<'r, N>) -> LeftJoin<'a, 'r, M, N>
    where
        M: Entries,
        N: MapSource + ValueRef<M::Key> + ?Sized,
    {
        LeftJoin {
            left: self.map.entries().fuse(),
            right: other.map,
        }
    }

    /// Lazy full outer join yielding
    /// `(&'a M::Key, Aligned<&'a M::Value, &'a N::Value>)` once per key in
    /// `dom(self) ∪ dom(other)`.
    ///
    /// Overlapping keys retain `self`'s stored key representative (`[MAP-REP]`).
    /// Right-only keys retain `other`'s stored key representative.
    #[inline]
    pub fn full_join<N>(self, other: MapView<'a, N>) -> FullJoin<'a, M, N>
    where
        M: Entries + ValueRef<M::Key>,
        N: MapSource + Entries<Key = M::Key> + ?Sized,
        N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
    {
        FullJoin {
            phase: FullJoinPhase::Left {
                left: self.map.entries().fuse(),
                right: other.map.entries().fuse(),
                left_map: self.map,
                right_map: other.map,
            },
        }
    }

    /// Restrict `self` to keys also present in `other`, ignoring `other`'s
    /// payloads (`dom(self) ∩ dom(other)`).
    ///
    /// Retains `self`'s stored key representative and value. Only [`ValueRef`]
    /// is required on `other`.
    #[inline]
    pub fn intersection_by_key<'r, N>(self, other: MapView<'r, N>) -> KeyIntersection<'a, 'r, M, N>
    where
        M: Entries,
        N: MapSource + ValueRef<M::Key> + ?Sized,
    {
        KeyIntersection {
            left: self.map.entries().fuse(),
            right: other.map,
        }
    }

    /// Restrict `self` to keys absent from `other`, ignoring `other`'s
    /// payloads (`dom(self) \ dom(other)`).
    ///
    /// Retains `self`'s stored key representative and value. Only [`ValueRef`]
    /// is required on `other`.
    #[inline]
    pub fn difference_by_key<'r, N>(self, other: MapView<'r, N>) -> KeyDifference<'a, 'r, M, N>
    where
        M: Entries,
        N: MapSource + ValueRef<M::Key> + ?Sized,
    {
        KeyDifference {
            left: self.map.entries().fuse(),
            right: other.map,
        }
    }

    /// Lazy three-way alignment over `dom(self) ∪ dom(other)` invoking
    /// `resolver` once per union key per traversal.
    ///
    /// `resolver` never observes a both-absent state. Returning `None` omits
    /// the key from output. Overlapping keys pass `self`'s key representative.
    #[inline]
    pub fn align_with<N, W, F>(self, other: MapView<'a, N>, resolver: F) -> AlignWith<'a, M, N, F>
    where
        M: Entries + ValueRef<M::Key>,
        N: MapSource + Entries<Key = M::Key> + ?Sized,
        N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
        F: FnMut(
            &'a M::Key,
            Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
        ) -> Option<W>,
    {
        AlignWith {
            inner: self.full_join(other),
            resolver,
        }
    }

    /// Lazy fallible three-way alignment over `dom(self) ∪ dom(other)` invoking
    /// `resolver` once per union key until exhausted or the first `Err(e)`.
    ///
    /// On the first `Err(e)`, yields `Some(Err(e))` and fuses permanently so
    /// subsequent calls to `next` return `None` without invoking `resolver`.
    #[inline]
    pub fn try_align_with<N, W, E, F>(
        self,
        other: MapView<'a, N>,
        resolver: F,
    ) -> TryAlignWith<'a, M, N, F>
    where
        M: Entries + ValueRef<M::Key>,
        N: MapSource + Entries<Key = M::Key> + ?Sized,
        N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
        F: FnMut(
            &'a M::Key,
            Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
        ) -> Result<Option<W>, E>,
    {
        TryAlignWith {
            inner: self.full_join(other),
            resolver,
            failed: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Lazy fused iterators
// ---------------------------------------------------------------------------

/// Fused borrowed entry iterator produced by [`MapView::entries`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct MapEntries<'a, M: Entries + ?Sized + 'a> {
    iter: Fuse<M::Iter<'a>>,
}

impl<'a, M: Entries + ?Sized + 'a> Clone for MapEntries<'a, M>
where
    M::Iter<'a>: Clone,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            iter: self.iter.clone(),
        }
    }
}

impl<'a, M: Entries + ?Sized + 'a> fmt::Debug for MapEntries<'a, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MapEntries")
            .field("size_hint", &self.iter.size_hint())
            .finish()
    }
}

impl<'a, M: Entries + ?Sized + 'a> Iterator for MapEntries<'a, M> {
    type Item = (&'a M::Key, &'a M::Value);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.iter.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<'a, M: Entries + ?Sized + 'a> FusedIterator for MapEntries<'a, M> {}

/// Lazy inner join iterator produced by [`MapView::inner_join`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct InnerJoin<'l, 'r, M: Entries + ?Sized + 'l, N: ?Sized> {
    left: Fuse<M::Iter<'l>>,
    right: &'r N,
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> Clone for InnerJoin<'l, '_, M, N>
where
    M::Iter<'l>: Clone,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            left: self.left.clone(),
            right: self.right,
        }
    }
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> fmt::Debug for InnerJoin<'l, '_, M, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InnerJoin")
            .field("left_size_hint", &self.left.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'l, 'r, M, N> Iterator for InnerJoin<'l, 'r, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
    <N as ValueRef<M::Key>>::Value: 'r,
{
    type Item = (&'l M::Key, &'l M::Value, &'r <N as ValueRef<M::Key>>::Value);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        for (k, lv) in self.left.by_ref() {
            if let Some(rv) = self.right.get_ref(k) {
                return Some((k, lv, rv));
            }
        }
        None
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, self.left.size_hint().1)
    }
}

impl<'l, 'r, M, N> FusedIterator for InnerJoin<'l, 'r, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
    <N as ValueRef<M::Key>>::Value: 'r,
{
}

/// Lazy left outer join iterator produced by [`MapView::left_join`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct LeftJoin<'l, 'r, M: Entries + ?Sized + 'l, N: ?Sized> {
    left: Fuse<M::Iter<'l>>,
    right: &'r N,
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> Clone for LeftJoin<'l, '_, M, N>
where
    M::Iter<'l>: Clone,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            left: self.left.clone(),
            right: self.right,
        }
    }
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> fmt::Debug for LeftJoin<'l, '_, M, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LeftJoin")
            .field("left_size_hint", &self.left.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'l, 'r, M, N> Iterator for LeftJoin<'l, 'r, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
    <N as ValueRef<M::Key>>::Value: 'r,
{
    type Item = (
        &'l M::Key,
        &'l M::Value,
        Option<&'r <N as ValueRef<M::Key>>::Value>,
    );

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (k, lv) = self.left.next()?;
        Some((k, lv, self.right.get_ref(k)))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.left.size_hint()
    }
}

impl<'l, 'r, M, N> FusedIterator for LeftJoin<'l, 'r, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
    <N as ValueRef<M::Key>>::Value: 'r,
{
}

enum FullJoinPhase<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a> {
    Left {
        left: Fuse<M::Iter<'a>>,
        right: Fuse<N::Iter<'a>>,
        left_map: &'a M,
        right_map: &'a N,
    },
    Right {
        right: Fuse<N::Iter<'a>>,
        left_map: &'a M,
    },
    Done,
}

impl<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a> Clone for FullJoinPhase<'a, M, N>
where
    M::Iter<'a>: Clone,
    N::Iter<'a>: Clone,
{
    fn clone(&self) -> Self {
        match self {
            Self::Left {
                left,
                right,
                left_map,
                right_map,
            } => Self::Left {
                left: left.clone(),
                right: right.clone(),
                left_map: *left_map,
                right_map: *right_map,
            },
            Self::Right { right, left_map } => Self::Right {
                right: right.clone(),
                left_map: *left_map,
            },
            Self::Done => Self::Done,
        }
    }
}

/// Lazy full outer join iterator produced by [`MapView::full_join`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct FullJoin<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a> {
    phase: FullJoinPhase<'a, M, N>,
}

impl<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a> Clone for FullJoin<'a, M, N>
where
    M::Iter<'a>: Clone,
    N::Iter<'a>: Clone,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            phase: self.phase.clone(),
        }
    }
}

impl<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a> fmt::Debug for FullJoin<'a, M, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let phase_name = match self.phase {
            FullJoinPhase::Left { .. } => "Left",
            FullJoinPhase::Right { .. } => "Right",
            FullJoinPhase::Done => "Done",
        };
        f.debug_struct("FullJoin")
            .field("phase", &phase_name)
            .field("size_hint", &self.size_hint_inner())
            .finish()
    }
}

impl<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a> FullJoin<'a, M, N> {
    #[inline]
    fn size_hint_inner(&self) -> (usize, Option<usize>) {
        match &self.phase {
            FullJoinPhase::Left { left, right, .. } => {
                let (l_lo, l_hi) = left.size_hint();
                let (_, r_hi) = right.size_hint();
                let upper = l_hi.and_then(|l| r_hi.and_then(|r| l.checked_add(r)));
                (l_lo, upper)
            }
            FullJoinPhase::Right { right, .. } => (0, right.size_hint().1),
            FullJoinPhase::Done => (0, Some(0)),
        }
    }
}

impl<'a, M, N> Iterator for FullJoin<'a, M, N>
where
    M: Entries + ValueRef<M::Key> + ?Sized + 'a,
    N: Entries<Key = M::Key> + ?Sized + 'a,
    N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
{
    type Item = (
        &'a M::Key,
        Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
    );

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match &mut self.phase {
                FullJoinPhase::Left {
                    left, right_map, ..
                } => {
                    if let Some((lk, lv)) = left.next() {
                        let aligned = match right_map.get_ref(lk) {
                            Some(rv) => Aligned::Both(lv, rv),
                            None => Aligned::Left(lv),
                        };
                        return Some((lk, aligned));
                    }
                    let prev = core::mem::replace(&mut self.phase, FullJoinPhase::Done);
                    if let FullJoinPhase::Left {
                        right, left_map, ..
                    } = prev
                    {
                        self.phase = FullJoinPhase::Right { right, left_map };
                    }
                }
                FullJoinPhase::Right { right, left_map } => {
                    for (rk, rv) in right.by_ref() {
                        if left_map.get_ref(rk).is_none() {
                            return Some((rk, Aligned::Right(rv)));
                        }
                    }
                    self.phase = FullJoinPhase::Done;
                    return None;
                }
                FullJoinPhase::Done => return None,
            }
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.size_hint_inner()
    }
}

impl<'a, M, N> FusedIterator for FullJoin<'a, M, N>
where
    M: Entries + ValueRef<M::Key> + ?Sized + 'a,
    N: Entries<Key = M::Key> + ?Sized + 'a,
    N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
{
}

/// Lazy key-intersection restriction iterator produced by
/// [`MapView::intersection_by_key`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct KeyIntersection<'l, 'r, M: Entries + ?Sized + 'l, N: ?Sized> {
    left: Fuse<M::Iter<'l>>,
    right: &'r N,
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> Clone for KeyIntersection<'l, '_, M, N>
where
    M::Iter<'l>: Clone,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            left: self.left.clone(),
            right: self.right,
        }
    }
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> fmt::Debug for KeyIntersection<'l, '_, M, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyIntersection")
            .field("left_size_hint", &self.left.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'l, M, N> Iterator for KeyIntersection<'l, '_, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
{
    type Item = (&'l M::Key, &'l M::Value);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.left
            .by_ref()
            .find(|(k, _)| self.right.get_ref(k).is_some())
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, self.left.size_hint().1)
    }
}

impl<'l, M, N> FusedIterator for KeyIntersection<'l, '_, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
{
}

/// Lazy key-difference restriction iterator produced by
/// [`MapView::difference_by_key`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct KeyDifference<'l, 'r, M: Entries + ?Sized + 'l, N: ?Sized> {
    left: Fuse<M::Iter<'l>>,
    right: &'r N,
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> Clone for KeyDifference<'l, '_, M, N>
where
    M::Iter<'l>: Clone,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            left: self.left.clone(),
            right: self.right,
        }
    }
}

impl<'l, M: Entries + ?Sized + 'l, N: ?Sized> fmt::Debug for KeyDifference<'l, '_, M, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyDifference")
            .field("left_size_hint", &self.left.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'l, M, N> Iterator for KeyDifference<'l, '_, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
{
    type Item = (&'l M::Key, &'l M::Value);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.left
            .by_ref()
            .find(|(k, _)| self.right.get_ref(k).is_none())
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, self.left.size_hint().1)
    }
}

impl<'l, M, N> FusedIterator for KeyDifference<'l, '_, M, N>
where
    M: Entries + ?Sized + 'l,
    N: ValueRef<M::Key> + ?Sized,
{
}

/// Lazy three-way alignment iterator produced by [`MapView::align_with`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct AlignWith<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a, F> {
    inner: FullJoin<'a, M, N>,
    resolver: F,
}

impl<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a, F> fmt::Debug
    for AlignWith<'a, M, N, F>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlignWith")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<'a, M, N, W, F> Iterator for AlignWith<'a, M, N, F>
where
    M: Entries + ValueRef<M::Key> + ?Sized + 'a,
    N: Entries<Key = M::Key> + ?Sized + 'a,
    N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
    F: FnMut(
        &'a M::Key,
        Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
    ) -> Option<W>,
{
    type Item = (&'a M::Key, W);

    fn next(&mut self) -> Option<Self::Item> {
        for (k, aligned) in self.inner.by_ref() {
            if let Some(value) = (self.resolver)(k, aligned) {
                return Some((k, value));
            }
        }
        None
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, self.inner.size_hint().1)
    }
}

impl<'a, M, N, W, F> FusedIterator for AlignWith<'a, M, N, F>
where
    M: Entries + ValueRef<M::Key> + ?Sized + 'a,
    N: Entries<Key = M::Key> + ?Sized + 'a,
    N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
    F: FnMut(
        &'a M::Key,
        Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
    ) -> Option<W>,
{
}

/// Lazy fallible three-way alignment iterator produced by
/// [`MapView::try_align_with`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct TryAlignWith<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a, F> {
    inner: FullJoin<'a, M, N>,
    resolver: F,
    failed: bool,
}

impl<'a, M: Entries + ?Sized + 'a, N: Entries + ?Sized + 'a, F> fmt::Debug
    for TryAlignWith<'a, M, N, F>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TryAlignWith")
            .field("inner", &self.inner)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl<'a, M, N, W, E, F> Iterator for TryAlignWith<'a, M, N, F>
where
    M: Entries + ValueRef<M::Key> + ?Sized + 'a,
    N: Entries<Key = M::Key> + ?Sized + 'a,
    N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
    F: FnMut(
        &'a M::Key,
        Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
    ) -> Result<Option<W>, E>,
{
    type Item = Result<(&'a M::Key, W), E>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        for (k, aligned) in self.inner.by_ref() {
            match (self.resolver)(k, aligned) {
                Ok(Some(value)) => return Some(Ok((k, value))),
                Ok(None) => {}
                Err(err) => {
                    self.failed = true;
                    return Some(Err(err));
                }
            }
        }
        None
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.failed {
            (0, Some(0))
        } else {
            (0, self.inner.size_hint().1)
        }
    }
}

impl<'a, M, N, W, E, F> FusedIterator for TryAlignWith<'a, M, N, F>
where
    M: Entries + ValueRef<M::Key> + ?Sized + 'a,
    N: Entries<Key = M::Key> + ?Sized + 'a,
    N: ValueRef<M::Key, Value = <N as MapTypes>::Value>,
    F: FnMut(
        &'a M::Key,
        Aligned<&'a <M as MapTypes>::Value, &'a <N as MapTypes>::Value>,
    ) -> Result<Option<W>, E>,
{
}

// ---------------------------------------------------------------------------
// Core-only `#![no_std]` unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use core::cell::Cell;
    use core::fmt::Write as _;

    use super::*;

    /// Custom `#![no_std]` fixed-array map implementing `MapSource + Entries + ValueRef + LookupRef + Len`.
    struct ArrayMap<const N: usize, K, V> {
        entries: [(K, V); N],
    }

    impl<const N: usize, K, V> MapTypes for ArrayMap<N, K, V> {
        type Key = K;
        type Value = V;
    }

    impl<const N: usize, K, V> MapSource for ArrayMap<N, K, V> {}

    impl<const N: usize, K, V> Len for ArrayMap<N, K, V> {
        fn len(&self) -> usize {
            N
        }
    }

    impl<const N: usize, K: PartialEq, V> ValueRef<K> for ArrayMap<N, K, V> {
        type Value = V;

        fn get_ref(&self, query: &K) -> Option<&V> {
            self.entries
                .iter()
                .find(|(k, _)| k == query)
                .map(|(_, v)| v)
        }
    }

    impl<const N: usize, K: PartialEq, V> LookupRef<K> for ArrayMap<N, K, V> {
        fn get_key_value(&self, query: &K) -> Option<(&K, &V)> {
            self.entries
                .iter()
                .find(|(k, _)| k == query)
                .map(|(k, v)| (k, v))
        }
    }

    struct ArrayMapIter<'a, K, V>(core::slice::Iter<'a, (K, V)>);

    impl<K, V> Clone for ArrayMapIter<'_, K, V> {
        fn clone(&self) -> Self {
            Self(self.0.clone())
        }
    }

    impl<'a, K, V> Iterator for ArrayMapIter<'a, K, V> {
        type Item = (&'a K, &'a V);

        fn next(&mut self) -> Option<Self::Item> {
            self.0.next().map(|(k, v)| (k, v))
        }

        fn size_hint(&self) -> (usize, Option<usize>) {
            self.0.size_hint()
        }
    }

    impl<const N: usize, K, V> Entries for ArrayMap<N, K, V> {
        type Iter<'a>
            = ArrayMapIter<'a, K, V>
        where
            Self: 'a;

        fn entries(&self) -> Self::Iter<'_> {
            ArrayMapIter(self.entries.iter())
        }
    }

    /// Probe-only `#![no_std]` map implementing `MapSource + ValueRef` without `Entries` or `LookupRef`.
    struct ProbeOnlyMap<const N: usize>([(u32, i32); N]);

    impl<const N: usize> MapTypes for ProbeOnlyMap<N> {
        type Key = u32;
        type Value = i32;
    }

    impl<const N: usize> MapSource for ProbeOnlyMap<N> {}

    impl<const N: usize> ValueRef<u32> for ProbeOnlyMap<N> {
        type Value = i32;

        fn get_ref(&self, query: &u32) -> Option<&i32> {
            self.0.iter().find(|(k, _)| k == query).map(|(_, v)| v)
        }
    }

    /// Key with logical identity `id` and observable representative `tag`.
    #[derive(Debug)]
    struct RepKey {
        id: u32,
        tag: u8,
    }

    impl PartialEq for RepKey {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }

    impl Eq for RepKey {}

    /// Non-`Clone` payload to prove zero-`Clone` borrowed view operation.
    #[derive(Debug, PartialEq, Eq)]
    struct NoClone(u32);

    /// Dishonest non-fused `Entries` iterator that would emit a decoy after its
    /// first `None` if `MapView` did not wrap leaves in `Fuse`.
    struct NonFusedMap {
        pair: (u32, u32),
        decoy: (u32, u32),
    }

    struct NonFusedIter<'a> {
        map: &'a NonFusedMap,
        step: u8,
    }

    impl<'a> Iterator for NonFusedIter<'a> {
        type Item = (&'a u32, &'a u32);

        fn next(&mut self) -> Option<Self::Item> {
            let s = self.step;
            self.step = self.step.saturating_add(1);
            match s {
                0 => Some((&self.map.pair.0, &self.map.pair.1)),
                2 => Some((&self.map.decoy.0, &self.map.decoy.1)),
                _ => None,
            }
        }
    }

    impl MapTypes for NonFusedMap {
        type Key = u32;
        type Value = u32;
    }

    impl MapSource for NonFusedMap {}

    impl Entries for NonFusedMap {
        type Iter<'a>
            = NonFusedIter<'a>
        where
            Self: 'a;

        fn entries(&self) -> Self::Iter<'_> {
            NonFusedIter { map: self, step: 0 }
        }
    }

    impl ValueRef<u32> for NonFusedMap {
        type Value = u32;

        fn get_ref(&self, query: &u32) -> Option<&u32> {
            (*query == self.pair.0).then_some(&self.pair.1)
        }
    }

    struct Sink;
    impl fmt::Write for Sink {
        fn write_str(&mut self, _: &str) -> fmt::Result {
            Ok(())
        }
    }

    #[test]
    fn aligned_helpers_cover_all_variants() {
        assert_eq!(Aligned::<u8, u16>::from_options(None, None), None);
        let l: Aligned<u8, u16> = Aligned::from_options(Some(1), None).unwrap();
        let r: Aligned<u8, u16> = Aligned::from_options(None, Some(2)).unwrap();
        let b: Aligned<u8, u16> = Aligned::from_options(Some(3), Some(4)).unwrap();

        assert!(l.is_left() && !l.is_right() && !l.is_both());
        assert!(!r.is_left() && r.is_right() && !r.is_both());
        assert!(!b.is_left() && !b.is_right() && b.is_both());

        assert_eq!(l.left(), Some(1));
        assert_eq!(l.right(), None);
        assert_eq!(l.both(), None);
        assert_eq!(r.left(), None);
        assert_eq!(r.right(), Some(2));
        assert_eq!(r.both(), None);
        assert_eq!(b.left(), Some(3));
        assert_eq!(b.right(), Some(4));
        assert_eq!(b.both(), Some((3, 4)));

        assert_eq!(l.as_ref().copied(), l);
        assert_eq!(r.as_ref().copied(), r);
        assert_eq!(b.as_ref().copied(), b);
        assert_eq!(l.as_ref().cloned(), l);
        assert_eq!(r.as_ref().cloned(), r);
        assert_eq!(b.as_ref().cloned(), b);

        assert_eq!(l.swap(), Aligned::Right(1));
        assert_eq!(r.swap(), Aligned::Left(2));
        assert_eq!(b.swap(), Aligned::Both(4, 3));

        assert_eq!(l.map_left(|x| x + 10), Aligned::Left(11));
        assert_eq!(r.map_left(|x| x + 10), Aligned::Right(2));
        assert_eq!(b.map_left(|x| x + 10), Aligned::Both(13, 4));

        assert_eq!(l.map_right(|y| y + 20), Aligned::Left(1));
        assert_eq!(r.map_right(|y| y + 20), Aligned::Right(22));
        assert_eq!(b.map_right(|y| y + 20), Aligned::Both(3, 24));

        assert_eq!(l.bimap(|x| x + 1, |y| y + 2), Aligned::Left(2));
        assert_eq!(r.bimap(|x| x + 1, |y| y + 2), Aligned::Right(4));
        assert_eq!(b.bimap(|x| x + 1, |y| y + 2), Aligned::Both(4, 6));

        assert_eq!(l.into_pair(), (Some(1), None));
        assert_eq!(r.into_pair(), (None, Some(2)));
        assert_eq!(b.into_pair(), (Some(3), Some(4)));
    }

    #[test]
    fn core_map_view_probe_only_and_independent_lifetimes() {
        let left = ArrayMap {
            entries: [(1_u32, NoClone(10)), (2, NoClone(20)), (3, NoClone(30))],
        };
        let lv = map_view(&left);
        assert_eq!(lv.len(), 3);
        assert!(!lv.is_empty());
        assert_eq!(lv.get_ref(&2), Some(&NoClone(20)));
        assert!(lv.contains_key(&1));
        assert!(!lv.contains_key(&9));
        assert_eq!(lv.get_key_value(&3), Some((&3, &NoClone(30))));
        let mut entries = lv.entries();
        assert_eq!(entries.size_hint(), (3, Some(3)));
        let entries_clone = entries.clone();
        assert_eq!(entries_clone.count(), 3);
        assert_eq!(entries.next(), Some((&1, &NoClone(10))));

        // Inner scope proves independent lifetimes `'l` and `'r` and probe-only right side.
        {
            let probe = ProbeOnlyMap([(2, -200), (4, -400)]);
            let pv = map_view(&probe);

            let mut ij = lv.inner_join(pv);
            assert_eq!(ij.size_hint(), (0, Some(3)));
            let inner_clone = ij.clone();
            assert_eq!(inner_clone.count(), 1);
            assert_eq!(ij.next(), Some((&2, &NoClone(20), &-200)));
            assert_eq!(ij.next(), None);
            assert_eq!(ij.next(), None);

            let mut lj = lv.left_join(pv);
            assert_eq!(lj.size_hint(), (3, Some(3)));
            let left_clone = lj.clone();
            assert_eq!(left_clone.count(), 3);
            assert_eq!(lj.next(), Some((&1, &NoClone(10), None)));
            assert_eq!(lj.next(), Some((&2, &NoClone(20), Some(&-200))));
            assert_eq!(lj.next(), Some((&3, &NoClone(30), None)));
            assert_eq!(lj.next(), None);

            let mut ik = lv.intersection_by_key(pv);
            assert_eq!(ik.size_hint(), (0, Some(3)));
            let shared_keys_clone = ik.clone();
            assert_eq!(shared_keys_clone.count(), 1);
            assert_eq!(ik.next(), Some((&2, &NoClone(20))));
            assert_eq!(ik.next(), None);

            let mut dk = lv.difference_by_key(pv);
            assert_eq!(dk.size_hint(), (0, Some(3)));
            let diff_clone = dk.clone();
            assert_eq!(diff_clone.count(), 2);
            assert_eq!(dk.next(), Some((&1, &NoClone(10))));
            assert_eq!(dk.next(), Some((&3, &NoClone(30))));
            assert_eq!(dk.next(), None);

            let mut sink = Sink;
            let _ = write!(
                sink,
                "{lv:?} {entries:?} {ij:?} {lj:?} {ik:?} {dk:?}",
                lv = Clone::clone(&lv)
            );
        }
    }

    #[test]
    fn core_map_view_full_join_align_and_representative_retention() {
        let left = ArrayMap {
            entries: [
                (RepKey { id: 1, tag: 1 }, NoClone(10)),
                (RepKey { id: 2, tag: 1 }, NoClone(20)),
            ],
        };
        let right = ArrayMap {
            entries: [
                (RepKey { id: 2, tag: 2 }, NoClone(200)),
                (RepKey { id: 3, tag: 2 }, NoClone(300)),
            ],
        };
        let mut fj = map_view(&left).full_join(map_view(&right));
        assert_eq!(fj.size_hint(), (2, Some(4)));
        let fj_clone = fj.clone();
        assert_eq!(fj_clone.count(), 3);

        let mut sink = Sink;
        let _ = write!(sink, "{fj:?}");

        let (k1, a1) = fj.next().unwrap();
        assert_eq!((k1.id, k1.tag), (1, 1));
        assert_eq!(a1, Aligned::Left(&NoClone(10)));

        let (k2, a2) = fj.next().unwrap();
        assert_eq!((k2.id, k2.tag), (2, 1)); // left representative retained
        assert_eq!(a2, Aligned::Both(&NoClone(20), &NoClone(200)));

        let (k3, a3) = fj.next().unwrap();
        let _ = write!(sink, "{fj:?}");
        assert_eq!((k3.id, k3.tag), (3, 2)); // right-only key retained
        assert_eq!(a3, Aligned::Right(&NoClone(300)));

        assert_eq!(fj.next(), None);
        assert_eq!(fj.size_hint(), (0, Some(0)));
        assert_eq!(fj.next(), None);
        let _ = write!(sink, "{fj:?}");
        assert_eq!(fj.clone().next(), None);

        // `align_with` drops `Both`, maps `Left`/`Right`, and calls once per union key.
        let calls = Cell::new(0_usize);
        let mut aw = map_view(&left).align_with(map_view(&right), |k, slot| {
            calls.set(calls.get() + 1);
            match slot {
                Aligned::Left(v) => Some((k.tag, v.0)),
                Aligned::Right(w) => Some((k.tag, w.0)),
                Aligned::Both(_, _) => None,
            }
        });
        assert_eq!(aw.size_hint(), (0, Some(4)));
        let _ = write!(sink, "{aw:?}");
        assert_eq!(aw.next().map(|(k, v)| (k.id, v)), Some((1, (1, 10))));
        assert_eq!(aw.next().map(|(k, v)| (k.id, v)), Some((3, (2, 300))));
        assert_eq!(aw.next(), None);
        assert_eq!(calls.get(), 3);

        // `try_align_with` stops immediately on error and fuses.
        let try_calls = Cell::new(0_usize);
        let mut taw = map_view(&left).try_align_with(map_view(&right), |k, slot| {
            try_calls.set(try_calls.get() + 1);
            match slot {
                Aligned::Left(v) => Ok(Some(v.0)),
                Aligned::Both(_, _) => Err(k.id),
                Aligned::Right(_) => Ok(None),
            }
        });
        assert_eq!(taw.size_hint(), (0, Some(4)));
        let _ = write!(sink, "{taw:?}");
        assert_eq!(taw.next().transpose(), Ok(Some((&left.entries[0].0, 10))));
        assert_eq!(taw.next(), Some(Err(2)));
        assert_eq!(taw.size_hint(), (0, Some(0)));
        assert_eq!(taw.next(), None);
        assert_eq!(taw.next(), None);
        assert_eq!(try_calls.get(), 2);

        // `try_align_with` also handles `Ok(None)` omission and clean exhaustion.
        let mut taw_ok = map_view(&left).try_align_with(map_view(&right), |_, slot| match slot {
            Aligned::Right(w) => Ok::<Option<u32>, ()>(Some(w.0)),
            _ => Ok(None),
        });
        assert_eq!(
            taw_ok.next().transpose(),
            Ok(Some((&right.entries[1].0, 300)))
        );
        assert_eq!(taw_ok.next(), None);
    }

    #[test]
    fn non_fused_entries_source_stops_permanently_at_first_none() {
        let m1 = NonFusedMap {
            pair: (1, 10),
            decoy: (99, 999),
        };
        let m2 = NonFusedMap {
            pair: (2, 20),
            decoy: (88, 888),
        };

        let mut e = map_view(&m1).entries();
        assert_eq!(e.next(), Some((&1, &10)));
        assert_eq!(e.next(), None);
        assert_eq!(e.next(), None);
        assert_eq!(e.size_hint(), (0, Some(0)));

        let mut fj = map_view(&m1).full_join(map_view(&m2));
        assert_eq!(fj.next(), Some((&1, Aligned::Left(&10))));
        assert_eq!(fj.next(), Some((&2, Aligned::Right(&20))));
        assert_eq!(fj.next(), None);
        assert_eq!(fj.next(), None);
        assert_eq!(fj.size_hint(), (0, Some(0)));
    }

    #[cfg(feature = "alloc")]
    #[test]
    fn btree_map_and_frozen_implement_map_source() {
        use crate::SealExt;
        use alloc::collections::BTreeMap;

        let mut a = BTreeMap::new();
        a.insert(1_u32, "a");
        a.insert(2, "b");
        let mut b = BTreeMap::new();
        b.insert(2_u32, 20_i32);
        b.insert(3, 30);
        let fb = b.seal();

        let mut ij = map_view(&a).inner_join(map_view(&fb));
        assert_eq!(ij.next(), Some((&2, &"b", &20)));
        assert_eq!(ij.next(), None);

        let mut fj = map_view(&a).full_join(map_view(&fb));
        assert_eq!(fj.next(), Some((&1, Aligned::Left(&"a"))));
        assert_eq!(fj.next(), Some((&2, Aligned::Both(&"b", &20))));
        assert_eq!(fj.next(), Some((&3, Aligned::Right(&30))));
        assert_eq!(fj.next(), None);
    }

    #[cfg(feature = "std")]
    #[test]
    fn hash_map_and_frozen_implement_map_source() {
        use crate::SealExt;
        use std::collections::HashMap;

        let a: HashMap<u32, u32> = [(1, 10), (2, 20)].into_iter().collect();
        let b: Frozen<HashMap<u32, u32>> = [(2, 200), (3, 300)]
            .into_iter()
            .collect::<HashMap<_, _>>()
            .seal();

        assert_eq!(map_view(&a).inner_join(map_view(&b)).count(), 1);
        assert_eq!(map_view(&a).full_join(map_view(&b)).count(), 3);
    }
}
