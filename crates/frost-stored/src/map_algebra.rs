//! Stored map algebra and [`MapSource`] bindings for [`FrozenOrderedMap`] and
//! (`std`) `FrozenHashMap` (`ADR-0022`, `ADR-0027`, `docs/design/algebra/maps.md`).
//!
//! # Semantic contracts
//! - **Representative retention (`[MAP-REP]`):** On overlapping keys, every
//!   merge, alignment, join, and key restriction retains the **left** operand's
//!   stored key representative — even in [`FrozenOrderedMap::merge_right`] and
//!   `FrozenHashMap::merge_right` where the right value wins. Right-only keys
//!   retain the right operand's key representative.
//! - **Partial and fallible resolvers (`[MAP-LIFT]`):** Collision-only
//!   `union_with` / `try_union_with` and `union_with_partial` /
//!   `try_union_with_partial` invoke the callback only at overlapping keys;
//!   unique-side entries are preserved unchanged. Three-way `align_with` /
//!   `try_align_with` invoke the callback once per union key with
//!   [`Aligned::Left`], [`Aligned::Right`], or [`Aligned::Both`] — never a
//!   both-absent state — and omit keys for which the callback returns `None`
//!   (keeping stored `Some(None)` distinct when the payload type is `Option`).
//!   Ordered maps invoke callbacks in strictly ascending key order; hash maps
//!   invoke callbacks in unspecified order.
//! - **Zero-`Clone` consuming algebra and zero-drop error recovery:**
//!   Consuming `into_*` methods require no `Clone` on keys or values. Fallible
//!   consuming methods (`into_try_union_with`, `into_try_union_with_partial`,
//!   `into_try_align_with`) stage callback outputs before moving input entries
//!   and return `Err(Rejected { input: (self, other), error })` with **zero
//!   drops** of input keys or values on error.
//! - **Preserved hashing policy (`std`):** Hash-map combinators preserve
//!   `self`'s hasher `S` and accept any `S2: BuildHasher` on `other`.

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::convert::Infallible;

#[cfg(feature = "std")]
use core::hash::{BuildHasher, Hash};
#[cfg(feature = "std")]
use std::collections::HashMap;

pub use frost_core::map_view::{
    AlignWith, Aligned, FullJoin, InnerJoin, KeyDifference, KeyIntersection, LeftJoin, MapEntries,
    MapSource, MapView, TryAlignWith, map_view,
};

use crate::Rejected;
use crate::adaptive::AdaptiveOrderedMap;
#[cfg(feature = "std")]
use crate::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
#[cfg(feature = "std")]
use crate::family::{FrozenHashMap, MutableHashMap};
use crate::family::{FrozenOrderedMap, MutableOrderedMap};
use frost_core::__private::rejected;

// ---------------------------------------------------------------------------
// `MapSource` bindings for ordinary & adaptive stored map families
// ---------------------------------------------------------------------------

impl<K, V> MapSource for FrozenOrderedMap<K, V> {}
impl<K, V> MapSource for MutableOrderedMap<K, V> {}
impl<K, V> MapSource for AdaptiveOrderedMap<K, V> {}

#[cfg(feature = "std")]
impl<K, V, S> MapSource for FrozenHashMap<K, V, S> {}
#[cfg(feature = "std")]
impl<K, V, S> MapSource for MutableHashMap<K, V, S> {}
#[cfg(feature = "std")]
impl<K, V, S> MapSource for AdaptiveFrozenHashMap<K, V, S> {}
#[cfg(feature = "std")]
impl<K, V, S> MapSource for AdaptiveHashMap<K, V, S> {}

// ---------------------------------------------------------------------------
// Internal helpers for ordered two-phase consuming plans
// ---------------------------------------------------------------------------

enum UnionOp<V> {
    Left,
    Right,
    Both(Option<V>),
}

enum AlignOp<W> {
    Left(Option<W>),
    Right(Option<W>),
    Both(Option<W>),
}

fn plan_ordered_union<K: Ord, V, E>(
    left: &[(K, V)],
    right: &[(K, V)],
    mut f: impl FnMut(&K, &V, &V) -> Result<Option<V>, E>,
) -> Result<(Vec<UnionOp<V>>, usize), E> {
    let mut plan = Vec::with_capacity(left.len() + right.len());
    let mut out_len = 0_usize;
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        match left[i].0.cmp(&right[j].0) {
            Ordering::Less => {
                plan.push(UnionOp::Left);
                out_len += 1;
                i += 1;
            }
            Ordering::Greater => {
                plan.push(UnionOp::Right);
                out_len += 1;
                j += 1;
            }
            Ordering::Equal => {
                let opt_v = f(&left[i].0, &left[i].1, &right[j].1)?;
                if opt_v.is_some() {
                    out_len += 1;
                }
                plan.push(UnionOp::Both(opt_v));
                i += 1;
                j += 1;
            }
        }
    }
    while i < left.len() {
        plan.push(UnionOp::Left);
        out_len += 1;
        i += 1;
    }
    while j < right.len() {
        plan.push(UnionOp::Right);
        out_len += 1;
        j += 1;
    }
    Ok((plan, out_len))
}

fn plan_ordered_align<K: Ord, V, U, W, E>(
    left: &[(K, V)],
    right: &[(K, U)],
    mut f: impl FnMut(&K, Aligned<&V, &U>) -> Result<Option<W>, E>,
) -> Result<(Vec<AlignOp<W>>, usize), E> {
    let mut plan = Vec::with_capacity(left.len() + right.len());
    let mut out_len = 0_usize;
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        match left[i].0.cmp(&right[j].0) {
            Ordering::Less => {
                let opt_w = f(&left[i].0, Aligned::Left(&left[i].1))?;
                if opt_w.is_some() {
                    out_len += 1;
                }
                plan.push(AlignOp::Left(opt_w));
                i += 1;
            }
            Ordering::Greater => {
                let opt_w = f(&right[j].0, Aligned::Right(&right[j].1))?;
                if opt_w.is_some() {
                    out_len += 1;
                }
                plan.push(AlignOp::Right(opt_w));
                j += 1;
            }
            Ordering::Equal => {
                let opt_w = f(&left[i].0, Aligned::Both(&left[i].1, &right[j].1))?;
                if opt_w.is_some() {
                    out_len += 1;
                }
                plan.push(AlignOp::Both(opt_w));
                i += 1;
                j += 1;
            }
        }
    }
    while i < left.len() {
        let opt_w = f(&left[i].0, Aligned::Left(&left[i].1))?;
        if opt_w.is_some() {
            out_len += 1;
        }
        plan.push(AlignOp::Left(opt_w));
        i += 1;
    }
    while j < right.len() {
        let opt_w = f(&right[j].0, Aligned::Right(&right[j].1))?;
        if opt_w.is_some() {
            out_len += 1;
        }
        plan.push(AlignOp::Right(opt_w));
        j += 1;
    }
    Ok((plan, out_len))
}

#[inline]
fn unwrap_infallible<T>(res: Result<T, Infallible>) -> T {
    match res {
        Ok(v) => v,
    }
}

// ===========================================================================
// `FrozenOrderedMap` algebra (`#![no_std]` + `alloc`)
// ===========================================================================

impl<K, V> FrozenOrderedMap<K, V> {
    /// Borrow this map as a zero-allocation [`MapView`].
    #[inline]
    pub const fn view(&self) -> MapView<'_, Self> {
        map_view(self)
    }
}

impl<K: Ord + Clone, V> FrozenOrderedMap<K, V> {
    /// Three-way alignment over `dom(self) ∪ dom(other)` in ascending key order.
    ///
    /// Invokes `f` once per union key with [`Aligned::Left`],
    /// [`Aligned::Right`], or [`Aligned::Both`]. Returning `None` omits the
    /// key; overlapping keys retain `self`'s stored key representative
    /// (`[MAP-REP]`). Requires no `Clone` on `V`, `U`, or `W`.
    pub fn align_with<U, W>(
        &self,
        other: &FrozenOrderedMap<K, U>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Option<W>,
    ) -> FrozenOrderedMap<K, W> {
        unwrap_infallible(self.try_align_with(other, |k, slot| Ok::<_, Infallible>(f(k, slot))))
    }

    /// Fallible three-way alignment over `dom(self) ∪ dom(other)` in ascending
    /// key order.
    ///
    /// Stops immediately on the first `Err`, dropping staged outputs and
    /// leaving both borrowed inputs unchanged. Requires no `Clone` on `V`, `U`,
    /// or `W`.
    ///
    /// # Errors
    /// Returns the first error yielded by `f`.
    pub fn try_align_with<U, W, E>(
        &self,
        other: &FrozenOrderedMap<K, U>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Result<Option<W>, E>,
    ) -> Result<FrozenOrderedMap<K, W>, E> {
        let left = self.as_slice();
        let right = other.as_slice();
        let mut out = Vec::with_capacity(left.len().max(right.len()));
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            match left[i].0.cmp(&right[j].0) {
                Ordering::Less => {
                    if let Some(w) = f(&left[i].0, Aligned::Left(&left[i].1))? {
                        out.push((left[i].0.clone(), w));
                    }
                    i += 1;
                }
                Ordering::Greater => {
                    if let Some(w) = f(&right[j].0, Aligned::Right(&right[j].1))? {
                        out.push((right[j].0.clone(), w));
                    }
                    j += 1;
                }
                Ordering::Equal => {
                    if let Some(w) = f(&left[i].0, Aligned::Both(&left[i].1, &right[j].1))? {
                        out.push((left[i].0.clone(), w));
                    }
                    i += 1;
                    j += 1;
                }
            }
        }
        while i < left.len() {
            if let Some(w) = f(&left[i].0, Aligned::Left(&left[i].1))? {
                out.push((left[i].0.clone(), w));
            }
            i += 1;
        }
        while j < right.len() {
            if let Some(w) = f(&right[j].0, Aligned::Right(&right[j].1))? {
                out.push((right[j].0.clone(), w));
            }
            j += 1;
        }
        Ok(FrozenOrderedMap::from_sorted_unique_unchecked(out))
    }

    /// Restrict `self` to keys also present in `other` (`dom(self) ∩ dom(other)`),
    /// ignoring `other`'s payloads and retaining `self`'s keys and values.
    #[must_use]
    pub fn intersection_by_key<U>(&self, other: &FrozenOrderedMap<K, U>) -> Self
    where
        V: Clone,
    {
        let a = self.as_slice();
        let b = other.as_slice();
        let mut out = Vec::with_capacity(a.len().min(b.len()));
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            match a[i].0.cmp(&b[j].0) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    out.push((a[i].0.clone(), a[i].1.clone()));
                    i += 1;
                    j += 1;
                }
            }
        }
        Self::from_sorted_unique_unchecked(out)
    }

    /// Restrict `self` to keys absent from `other` (`dom(self) \ dom(other)`),
    /// ignoring `other`'s payloads and retaining `self`'s keys and values.
    #[must_use]
    pub fn difference_by_key<U>(&self, other: &FrozenOrderedMap<K, U>) -> Self
    where
        V: Clone,
    {
        let a = self.as_slice();
        let b = other.as_slice();
        let mut out = Vec::with_capacity(a.len());
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            match a[i].0.cmp(&b[j].0) {
                Ordering::Less => {
                    out.push((a[i].0.clone(), a[i].1.clone()));
                    i += 1;
                }
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
            }
        }
        while i < a.len() {
            out.push((a[i].0.clone(), a[i].1.clone()));
            i += 1;
        }
        Self::from_sorted_unique_unchecked(out)
    }
}

impl<K: Ord + Clone, V: Clone> FrozenOrderedMap<K, V> {
    /// Left-biased union: retains `self`'s key and value on overlap.
    #[must_use]
    pub fn merge_left(&self, other: &Self) -> Self {
        self.union_with(other, |_, lv, _| lv.clone())
    }

    /// Right-biased union: takes `other`'s value on overlap while retaining
    /// `self`'s stored key representative (`[MAP-REP]`).
    #[must_use]
    pub fn merge_right(&self, other: &Self) -> Self {
        self.union_with(other, |_, _, rv| rv.clone())
    }

    /// Collision-only union with a total resolver `f(&left_key, &lv, &rv) -> V`
    /// invoked in ascending key order only at shared keys.
    ///
    /// Unique-side entries are cloned unchanged without calling `f`; shared
    /// keys retain `self`'s key representative (`[MAP-REP]`).
    #[must_use]
    pub fn union_with(&self, other: &Self, mut f: impl FnMut(&K, &V, &V) -> V) -> Self {
        unwrap_infallible(
            self.try_union_with_partial(other, |k, lv, rv| Ok::<_, Infallible>(Some(f(k, lv, rv)))),
        )
    }

    /// Collision-only union with a partial (deleting) resolver
    /// `f(&left_key, &lv, &rv) -> Option<V>` invoked in ascending key order.
    ///
    /// Returning `None` omits the colliding key from the result; unique-side
    /// entries are always retained unchanged.
    #[must_use]
    pub fn union_with_partial(
        &self,
        other: &Self,
        mut f: impl FnMut(&K, &V, &V) -> Option<V>,
    ) -> Self {
        unwrap_infallible(
            self.try_union_with_partial(other, |k, lv, rv| Ok::<_, Infallible>(f(k, lv, rv))),
        )
    }

    /// Fallible collision-only union invoking `f(&left_key, &lv, &rv) -> Result<V, E>`
    /// in ascending key order at shared keys.
    ///
    /// # Errors
    /// Returns the first error yielded by `f`, leaving both inputs unchanged.
    pub fn try_union_with<E>(
        &self,
        other: &Self,
        mut f: impl FnMut(&K, &V, &V) -> Result<V, E>,
    ) -> Result<Self, E> {
        self.try_union_with_partial(other, |k, lv, rv| f(k, lv, rv).map(Some))
    }

    /// Fallible collision-only partial union invoking
    /// `f(&left_key, &lv, &rv) -> Result<Option<V>, E>` in ascending key order.
    ///
    /// Returning `Ok(None)` deletes the colliding key; returning `Err(e)` stops
    /// immediately and leaves both borrowed inputs unchanged.
    ///
    /// # Errors
    /// Returns the first error yielded by `f`.
    pub fn try_union_with_partial<E>(
        &self,
        other: &Self,
        mut f: impl FnMut(&K, &V, &V) -> Result<Option<V>, E>,
    ) -> Result<Self, E> {
        let left = self.as_slice();
        let right = other.as_slice();
        let mut out = Vec::with_capacity(left.len().max(right.len()));
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            match left[i].0.cmp(&right[j].0) {
                Ordering::Less => {
                    out.push((left[i].0.clone(), left[i].1.clone()));
                    i += 1;
                }
                Ordering::Greater => {
                    out.push((right[j].0.clone(), right[j].1.clone()));
                    j += 1;
                }
                Ordering::Equal => {
                    if let Some(v) = f(&left[i].0, &left[i].1, &right[j].1)? {
                        out.push((left[i].0.clone(), v));
                    }
                    i += 1;
                    j += 1;
                }
            }
        }
        while i < left.len() {
            out.push((left[i].0.clone(), left[i].1.clone()));
            i += 1;
        }
        while j < right.len() {
            out.push((right[j].0.clone(), right[j].1.clone()));
            j += 1;
        }
        Ok(Self::from_sorted_unique_unchecked(out))
    }

    /// Materialized inner join over shared keys, retaining `self`'s key
    /// representative (`[MAP-REP]`).
    #[must_use]
    pub fn inner_join<U: Clone>(
        &self,
        other: &FrozenOrderedMap<K, U>,
    ) -> FrozenOrderedMap<K, (V, U)> {
        let a = self.as_slice();
        let b = other.as_slice();
        let mut out = Vec::with_capacity(a.len().min(b.len()));
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            match a[i].0.cmp(&b[j].0) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    out.push((a[i].0.clone(), (a[i].1.clone(), b[j].1.clone())));
                    i += 1;
                    j += 1;
                }
            }
        }
        FrozenOrderedMap::from_sorted_unique_unchecked(out)
    }

    /// Materialized left outer join over `dom(self)`, retaining `self`'s key
    /// representative (`[MAP-REP]`).
    #[must_use]
    pub fn left_join<U: Clone>(
        &self,
        other: &FrozenOrderedMap<K, U>,
    ) -> FrozenOrderedMap<K, (V, Option<U>)> {
        let a = self.as_slice();
        let b = other.as_slice();
        let mut out = Vec::with_capacity(a.len());
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            match a[i].0.cmp(&b[j].0) {
                Ordering::Less => {
                    out.push((a[i].0.clone(), (a[i].1.clone(), None)));
                    i += 1;
                }
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    out.push((a[i].0.clone(), (a[i].1.clone(), Some(b[j].1.clone()))));
                    i += 1;
                    j += 1;
                }
            }
        }
        while i < a.len() {
            out.push((a[i].0.clone(), (a[i].1.clone(), None)));
            i += 1;
        }
        FrozenOrderedMap::from_sorted_unique_unchecked(out)
    }

    /// Materialized full outer join over `dom(self) ∪ dom(other)`, retaining
    /// `self`'s key representative on `Both` (`[MAP-REP]`) and `other`'s key
    /// representative on `Right`.
    #[must_use]
    pub fn full_join<U: Clone>(
        &self,
        other: &FrozenOrderedMap<K, U>,
    ) -> FrozenOrderedMap<K, Aligned<V, U>> {
        self.align_with(other, |_, slot| Some(slot.cloned()))
    }
}

impl<K: Ord, V> FrozenOrderedMap<K, V> {
    /// Consuming collision-only union without requiring `K: Clone` or `V: Clone`.
    ///
    /// Retains `self`'s key representative on overlap (`[MAP-REP]`).
    #[must_use]
    pub fn into_union_with(self, other: Self, mut f: impl FnMut(&K, &V, &V) -> V) -> Self {
        match self
            .into_try_union_with_partial(other, |k, lv, rv| Ok::<_, Infallible>(Some(f(k, lv, rv))))
        {
            Ok(map) => map,
            Err(rej) => match rej.error {},
        }
    }

    /// Fallible consuming collision-only union with **zero-drop recovery** on
    /// `!Clone` keys and values.
    ///
    /// Evaluates every collision callback in ascending key order before moving
    /// any entry out of `self` or `other`.
    ///
    /// # Errors
    /// Returns [`Rejected`] holding `(self, other)` intact (zero input drops)
    /// together with the first error returned by `f`.
    pub fn into_try_union_with<E>(
        self,
        other: Self,
        mut f: impl FnMut(&K, &V, &V) -> Result<V, E>,
    ) -> Result<Self, Rejected<(Self, Self), E>> {
        self.into_try_union_with_partial(other, |k, lv, rv| f(k, lv, rv).map(Some))
    }

    /// Fallible consuming collision-only partial union with **zero-drop
    /// recovery** on `!Clone` keys and values.
    ///
    /// Evaluates every collision callback in ascending key order before moving
    /// any entry out of `self` or `other`. Returning `Ok(None)` deletes the
    /// colliding key on commit.
    ///
    /// # Errors
    /// Returns [`Rejected`] holding `(self, other)` intact (zero input drops)
    /// together with the first error returned by `f`.
    pub fn into_try_union_with_partial<E>(
        self,
        other: Self,
        f: impl FnMut(&K, &V, &V) -> Result<Option<V>, E>,
    ) -> Result<Self, Rejected<(Self, Self), E>> {
        let (plan, out_len) = match plan_ordered_union(self.as_slice(), other.as_slice(), f) {
            Ok(planned) => planned,
            Err(err) => return Err(rejected((self, other), err)),
        };
        // Phase 2: infallible move-only commit.
        let mut left_iter = self.into_sorted_vec().into_iter();
        let mut right_iter = other.into_sorted_vec().into_iter();
        let mut out = Vec::with_capacity(out_len);
        for op in plan {
            match op {
                UnionOp::Left => {
                    if let Some(entry) = left_iter.next() {
                        out.push(entry);
                    }
                }
                UnionOp::Right => {
                    if let Some(entry) = right_iter.next() {
                        out.push(entry);
                    }
                }
                UnionOp::Both(opt_v) => {
                    let left_entry = left_iter.next();
                    let _right_entry = right_iter.next();
                    if let (Some((lk, _lv)), Some(new_v)) = (left_entry, opt_v) {
                        out.push((lk, new_v));
                    }
                }
            }
        }
        Ok(Self::from_sorted_unique_unchecked(out))
    }

    /// Consuming three-way alignment without requiring `Clone` on `K`, `V`,
    /// `U`, or `W`.
    ///
    /// Retains `self`'s key representative on `Both` (`[MAP-REP]`) and
    /// `other`'s key representative on `Right`.
    #[must_use]
    pub fn into_align_with<U, W>(
        self,
        other: FrozenOrderedMap<K, U>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Option<W>,
    ) -> FrozenOrderedMap<K, W> {
        match self.into_try_align_with(other, |k, slot| Ok::<_, Infallible>(f(k, slot))) {
            Ok(map) => map,
            Err(rej) => match rej.error {},
        }
    }

    /// Fallible consuming three-way alignment with **zero-drop recovery** on
    /// `!Clone` keys and values.
    ///
    /// Evaluates every union key in ascending order while only borrowing
    /// `self` and `other`; commits via moves only after every key succeeds.
    ///
    /// # Errors
    /// Returns [`Rejected`] holding `(self, other)` intact (zero input drops)
    /// together with the first error returned by `f`.
    #[allow(
        clippy::type_complexity,
        reason = "explicit Rejected<(Self, FrozenOrderedMap<K, U>), E> keeps recovery signature transparent"
    )]
    pub fn into_try_align_with<U, W, E>(
        self,
        other: FrozenOrderedMap<K, U>,
        f: impl FnMut(&K, Aligned<&V, &U>) -> Result<Option<W>, E>,
    ) -> Result<FrozenOrderedMap<K, W>, Rejected<(Self, FrozenOrderedMap<K, U>), E>> {
        let (plan, out_len) = match plan_ordered_align(self.as_slice(), other.as_slice(), f) {
            Ok(planned) => planned,
            Err(err) => return Err(rejected((self, other), err)),
        };
        // Phase 2: infallible move-only commit.
        let mut left_iter = self.into_sorted_vec().into_iter();
        let mut right_iter = other.into_sorted_vec().into_iter();
        let mut out = Vec::with_capacity(out_len);
        for op in plan {
            match op {
                AlignOp::Left(opt_w) => {
                    if let (Some((lk, _)), Some(w)) = (left_iter.next(), opt_w) {
                        out.push((lk, w));
                    }
                }
                AlignOp::Right(opt_w) => {
                    if let (Some((rk, _)), Some(w)) = (right_iter.next(), opt_w) {
                        out.push((rk, w));
                    }
                }
                AlignOp::Both(opt_w) => {
                    let left_entry = left_iter.next();
                    let _right_entry = right_iter.next();
                    if let (Some((lk, _)), Some(w)) = (left_entry, opt_w) {
                        out.push((lk, w));
                    }
                }
            }
        }
        Ok(FrozenOrderedMap::from_sorted_unique_unchecked(out))
    }

    /// Consuming inner join without requiring `Clone`, retaining `self`'s key
    /// representative (`[MAP-REP]`).
    #[must_use]
    pub fn into_inner_join<U>(self, other: FrozenOrderedMap<K, U>) -> FrozenOrderedMap<K, (V, U)> {
        let mut out = Vec::with_capacity(self.len().min(other.len()));
        let mut left = self.into_sorted_vec().into_iter();
        let mut right = other.into_sorted_vec().into_iter();
        let mut cur_l = left.next();
        let mut cur_r = right.next();
        while let (Some((lk, lv)), Some((rk, ru))) = (cur_l.take(), cur_r.take()) {
            match lk.cmp(&rk) {
                Ordering::Less => {
                    cur_l = left.next();
                    cur_r = Some((rk, ru));
                }
                Ordering::Greater => {
                    cur_l = Some((lk, lv));
                    cur_r = right.next();
                }
                Ordering::Equal => {
                    out.push((lk, (lv, ru)));
                    cur_l = left.next();
                    cur_r = right.next();
                }
            }
        }
        FrozenOrderedMap::from_sorted_unique_unchecked(out)
    }

    /// Consuming left outer join without requiring `Clone`, retaining `self`'s
    /// key representative (`[MAP-REP]`).
    #[must_use]
    pub fn into_left_join<U>(
        self,
        other: FrozenOrderedMap<K, U>,
    ) -> FrozenOrderedMap<K, (V, Option<U>)> {
        let mut out = Vec::with_capacity(self.len());
        let mut left = self.into_sorted_vec().into_iter();
        let mut right = other.into_sorted_vec().into_iter();
        let mut cur_l = left.next();
        let mut cur_r = right.next();
        while let Some((lk, lv)) = cur_l.take() {
            if let Some((rk, ru)) = cur_r.take() {
                match lk.cmp(&rk) {
                    Ordering::Less => {
                        out.push((lk, (lv, None)));
                        cur_l = left.next();
                        cur_r = Some((rk, ru));
                    }
                    Ordering::Greater => {
                        cur_l = Some((lk, lv));
                        cur_r = right.next();
                    }
                    Ordering::Equal => {
                        out.push((lk, (lv, Some(ru))));
                        cur_l = left.next();
                        cur_r = right.next();
                    }
                }
            } else {
                out.push((lk, (lv, None)));
                cur_l = left.next();
            }
        }
        FrozenOrderedMap::from_sorted_unique_unchecked(out)
    }

    /// Consuming full outer join without requiring `Clone`, retaining `self`'s
    /// key representative on `Both` (`[MAP-REP]`) and `other`'s key on `Right`.
    #[must_use]
    pub fn into_full_join<U>(
        self,
        other: FrozenOrderedMap<K, U>,
    ) -> FrozenOrderedMap<K, Aligned<V, U>> {
        let mut out = Vec::with_capacity(self.len().max(other.len()));
        let mut left = self.into_sorted_vec().into_iter();
        let mut right = other.into_sorted_vec().into_iter();
        let mut cur_l = left.next();
        let mut cur_r = right.next();
        loop {
            match (cur_l.take(), cur_r.take()) {
                (Some((lk, lv)), Some((rk, ru))) => match lk.cmp(&rk) {
                    Ordering::Less => {
                        out.push((lk, Aligned::Left(lv)));
                        cur_l = left.next();
                        cur_r = Some((rk, ru));
                    }
                    Ordering::Greater => {
                        out.push((rk, Aligned::Right(ru)));
                        cur_l = Some((lk, lv));
                        cur_r = right.next();
                    }
                    Ordering::Equal => {
                        out.push((lk, Aligned::Both(lv, ru)));
                        cur_l = left.next();
                        cur_r = right.next();
                    }
                },
                (Some((lk, lv)), None) => {
                    out.push((lk, Aligned::Left(lv)));
                    for (lk, lv) in left {
                        out.push((lk, Aligned::Left(lv)));
                    }
                    break;
                }
                (None, Some((rk, ru))) => {
                    out.push((rk, Aligned::Right(ru)));
                    for (rk, ru) in right {
                        out.push((rk, Aligned::Right(ru)));
                    }
                    break;
                }
                (None, None) => break,
            }
        }
        FrozenOrderedMap::from_sorted_unique_unchecked(out)
    }
}

// ===========================================================================
// `FrozenHashMap` algebra (`std`)
// ===========================================================================

#[cfg(feature = "std")]
impl<K, V, S> FrozenHashMap<K, V, S> {
    /// Borrow this map as a zero-allocation [`MapView`].
    #[inline]
    pub const fn view(&self) -> MapView<'_, Self> {
        map_view(self)
    }
}

#[cfg(feature = "std")]
impl<K, V, S> FrozenHashMap<K, V, S>
where
    K: Eq + Hash + Clone,
    S: BuildHasher + Clone,
{
    /// Three-way alignment over `dom(self) ∪ dom(other)` preserving `self`'s
    /// hashing policy `S`.
    ///
    /// Invokes `f` once per union key in unspecified order. Returning `None`
    /// omits the key; overlapping keys retain `self`'s stored key
    /// representative (`[MAP-REP]`). Requires no `Clone` on `V`, `U`, or `W`.
    pub fn align_with<U, W, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, U, S2>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Option<W>,
    ) -> FrozenHashMap<K, W, S> {
        unwrap_infallible(self.try_align_with(other, |k, slot| Ok::<_, Infallible>(f(k, slot))))
    }

    /// Fallible three-way alignment over `dom(self) ∪ dom(other)` preserving
    /// `self`'s hashing policy `S`.
    ///
    /// Stops immediately on the first `Err`, leaving both borrowed inputs
    /// unchanged. Requires no `Clone` on `V`, `U`, or `W`.
    ///
    /// # Errors
    /// Returns the first error yielded by `f`.
    pub fn try_align_with<U, W, E, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, U, S2>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Result<Option<W>, E>,
    ) -> Result<FrozenHashMap<K, W, S>, E> {
        let mut out = HashMap::with_capacity_and_hasher(
            self.len().max(other.len()),
            self.map.hasher().clone(),
        );
        for (lk, lv) in &self.map {
            let aligned = match other.map.get(lk) {
                Some(ru) => Aligned::Both(lv, ru),
                None => Aligned::Left(lv),
            };
            if let Some(w) = f(lk, aligned)? {
                out.insert(lk.clone(), w);
            }
        }
        for (rk, ru) in &other.map {
            if !self.map.contains_key(rk)
                && let Some(w) = f(rk, Aligned::Right(ru))?
            {
                out.insert(rk.clone(), w);
            }
        }
        Ok(FrozenHashMap::from_map(out))
    }

    /// Restrict `self` to keys also present in `other` (`dom(self) ∩ dom(other)`),
    /// ignoring `other`'s payloads and preserving `self`'s keys, values, and hasher.
    #[must_use]
    pub fn intersection_by_key<U, S2: BuildHasher>(&self, other: &FrozenHashMap<K, U, S2>) -> Self
    where
        V: Clone,
    {
        let mut out = HashMap::with_capacity_and_hasher(
            self.len().min(other.len()),
            self.map.hasher().clone(),
        );
        for (lk, lv) in &self.map {
            if other.map.contains_key(lk) {
                out.insert(lk.clone(), lv.clone());
            }
        }
        Self::from_map(out)
    }

    /// Restrict `self` to keys absent from `other` (`dom(self) \ dom(other)`),
    /// ignoring `other`'s payloads and preserving `self`'s keys, values, and hasher.
    #[must_use]
    pub fn difference_by_key<U, S2: BuildHasher>(&self, other: &FrozenHashMap<K, U, S2>) -> Self
    where
        V: Clone,
    {
        let mut out = HashMap::with_capacity_and_hasher(self.len(), self.map.hasher().clone());
        for (lk, lv) in &self.map {
            if !other.map.contains_key(lk) {
                out.insert(lk.clone(), lv.clone());
            }
        }
        Self::from_map(out)
    }
}

#[cfg(feature = "std")]
impl<K, V, S> FrozenHashMap<K, V, S>
where
    K: Eq + Hash + Clone,
    V: Clone,
    S: BuildHasher + Clone,
{
    /// Left-biased union preserving `self`'s key, value, and hashing policy on
    /// overlap.
    #[must_use]
    pub fn merge_left<S2: BuildHasher>(&self, other: &FrozenHashMap<K, V, S2>) -> Self {
        self.union_with(other, |_, lv, _| lv.clone())
    }

    /// Right-biased union taking `other`'s value on overlap while retaining
    /// `self`'s stored key representative (`[MAP-REP]`) and hashing policy.
    #[must_use]
    pub fn merge_right<S2: BuildHasher>(&self, other: &FrozenHashMap<K, V, S2>) -> Self {
        self.union_with(other, |_, _, rv| rv.clone())
    }

    /// Collision-only union with a total resolver `f(&left_key, &lv, &rv) -> V`
    /// invoked only at shared keys.
    #[must_use]
    pub fn union_with<S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> V,
    ) -> Self {
        unwrap_infallible(
            self.try_union_with_partial(other, |k, lv, rv| Ok::<_, Infallible>(Some(f(k, lv, rv)))),
        )
    }

    /// Collision-only union with a partial (deleting) resolver
    /// `f(&left_key, &lv, &rv) -> Option<V>`.
    #[must_use]
    pub fn union_with_partial<S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> Option<V>,
    ) -> Self {
        unwrap_infallible(
            self.try_union_with_partial(other, |k, lv, rv| Ok::<_, Infallible>(f(k, lv, rv))),
        )
    }

    /// Fallible collision-only union invoking `f(&left_key, &lv, &rv) -> Result<V, E>`
    /// at shared keys.
    ///
    /// # Errors
    /// Returns the first error yielded by `f`, leaving both inputs unchanged.
    pub fn try_union_with<E, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> Result<V, E>,
    ) -> Result<Self, E> {
        self.try_union_with_partial(other, |k, lv, rv| f(k, lv, rv).map(Some))
    }

    /// Fallible collision-only partial union invoking
    /// `f(&left_key, &lv, &rv) -> Result<Option<V>, E>` at shared keys.
    ///
    /// Returning `Ok(None)` deletes the colliding key without re-inserting it
    /// from `other`; returning `Err(e)` stops immediately and leaves both
    /// inputs unchanged.
    ///
    /// # Errors
    /// Returns the first error yielded by `f`.
    pub fn try_union_with_partial<E, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> Result<Option<V>, E>,
    ) -> Result<Self, E> {
        let mut out = HashMap::with_capacity_and_hasher(
            self.len().max(other.len()),
            self.map.hasher().clone(),
        );
        for (lk, lv) in &self.map {
            match other.map.get(lk) {
                Some(rv) => {
                    if let Some(v) = f(lk, lv, rv)? {
                        out.insert(lk.clone(), v);
                    }
                }
                None => {
                    out.insert(lk.clone(), lv.clone());
                }
            }
        }
        for (rk, rv) in &other.map {
            if !self.map.contains_key(rk) {
                out.insert(rk.clone(), rv.clone());
            }
        }
        Ok(Self::from_map(out))
    }

    /// Materialized inner join over shared keys, retaining `self`'s key
    /// representative (`[MAP-REP]`) and hashing policy.
    #[must_use]
    pub fn inner_join<U: Clone, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, U, S2>,
    ) -> FrozenHashMap<K, (V, U), S> {
        let mut out = HashMap::with_capacity_and_hasher(
            self.len().min(other.len()),
            self.map.hasher().clone(),
        );
        for (lk, lv) in &self.map {
            if let Some(ru) = other.map.get(lk) {
                out.insert(lk.clone(), (lv.clone(), ru.clone()));
            }
        }
        FrozenHashMap::from_map(out)
    }

    /// Materialized left outer join over `dom(self)`, retaining `self`'s key
    /// representative (`[MAP-REP]`) and hashing policy.
    #[must_use]
    pub fn left_join<U: Clone, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, U, S2>,
    ) -> FrozenHashMap<K, (V, Option<U>), S> {
        let mut out = HashMap::with_capacity_and_hasher(self.len(), self.map.hasher().clone());
        for (lk, lv) in &self.map {
            out.insert(lk.clone(), (lv.clone(), other.map.get(lk).cloned()));
        }
        FrozenHashMap::from_map(out)
    }

    /// Materialized full outer join over `dom(self) ∪ dom(other)`, retaining
    /// `self`'s key representative on `Both` (`[MAP-REP]`) and `other`'s key
    /// representative on `Right`.
    #[must_use]
    pub fn full_join<U: Clone, S2: BuildHasher>(
        &self,
        other: &FrozenHashMap<K, U, S2>,
    ) -> FrozenHashMap<K, Aligned<V, U>, S> {
        self.align_with(other, |_, slot| Some(slot.cloned()))
    }
}

#[cfg(feature = "std")]
impl<K, V, S> FrozenHashMap<K, V, S>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    /// Consuming collision-only union without requiring `K: Clone`, `V: Clone`,
    /// or `S: Clone`. Preserves `self`'s hashing policy `S` and left key
    /// representatives (`[MAP-REP]`).
    #[must_use]
    pub fn into_union_with<S2: BuildHasher>(
        self,
        other: FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> V,
    ) -> Self {
        match self
            .into_try_union_with_partial(other, |k, lv, rv| Ok::<_, Infallible>(Some(f(k, lv, rv))))
        {
            Ok(map) => map,
            Err(rej) => match rej.error {},
        }
    }

    /// Fallible consuming collision-only union with **zero-drop recovery** on
    /// `!Clone` keys, values, and hashers (`S` need not be `Clone` or `Default`).
    ///
    /// # Errors
    /// Returns [`Rejected`] holding `(self, other)` intact (zero input drops)
    /// together with the first error yielded by `f`.
    #[allow(
        clippy::type_complexity,
        reason = "explicit Rejected<(Self, FrozenHashMap<K, V, S2>), E> keeps recovery signature transparent"
    )]
    pub fn into_try_union_with<E, S2: BuildHasher>(
        self,
        other: FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> Result<V, E>,
    ) -> Result<Self, Rejected<(Self, FrozenHashMap<K, V, S2>), E>> {
        self.into_try_union_with_partial(other, |k, lv, rv| f(k, lv, rv).map(Some))
    }

    /// Fallible consuming collision-only partial union with **zero-drop
    /// recovery** on `!Clone` keys, values, and hashers (`S` need not be
    /// `Clone` or `Default`).
    ///
    /// # Errors
    /// Returns [`Rejected`] holding `(self, other)` intact (zero input drops)
    /// together with the first error yielded by `f`.
    #[allow(
        clippy::type_complexity,
        reason = "explicit Rejected<(Self, FrozenHashMap<K, V, S2>), E> keeps recovery signature transparent"
    )]
    pub fn into_try_union_with_partial<E, S2: BuildHasher>(
        mut self,
        mut other: FrozenHashMap<K, V, S2>,
        mut f: impl FnMut(&K, &V, &V) -> Result<Option<V>, E>,
    ) -> Result<Self, Rejected<(Self, FrozenHashMap<K, V, S2>), E>> {
        // Drain `self.map` into an indexed vector while keeping `self.map` (and
        // its owned hasher `S`) alive for rollback or final population.
        let left_entries: Vec<(K, V)> = self.map.drain().collect();
        let mut resolved: Vec<(usize, Option<V>)> = Vec::new();
        for (idx, (lk, lv)) in left_entries.iter().enumerate() {
            if let Some(rv) = other.map.get(lk) {
                match f(lk, lv, rv) {
                    Ok(opt_v) => resolved.push((idx, opt_v)),
                    Err(err) => {
                        drop(resolved);
                        self.map.extend(left_entries);
                        self.map.shrink_to_fit();
                        return Err(rejected((self, other), err));
                    }
                }
            }
        }
        // Phase 2: all callbacks succeeded; commit with left representatives.
        let mut res_iter = resolved.into_iter().peekable();
        for (idx, (lk, lv)) in left_entries.into_iter().enumerate() {
            if let Some((_, opt_v)) = res_iter.next_if(|(ri, _)| *ri == idx) {
                let _ = other.map.remove(&lk);
                if let Some(new_v) = opt_v {
                    self.map.insert(lk, new_v);
                }
            } else {
                self.map.insert(lk, lv);
            }
        }
        self.map.extend(other.map);
        self.map.shrink_to_fit();
        Ok(self)
    }

    /// Consuming three-way alignment without requiring `Clone` on `K`, `V`,
    /// `U`, or `W`. Preserves `self`'s hashing policy `S` (requiring `S: Clone`
    /// because changing the value type from `V` to `W` allocates a fresh
    /// `HashMap<K, W, S>` using a cloned `BuildHasher`).
    #[must_use]
    pub fn into_align_with<U, W, S2: BuildHasher>(
        self,
        other: FrozenHashMap<K, U, S2>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Option<W>,
    ) -> FrozenHashMap<K, W, S>
    where
        S: Clone,
    {
        match self.into_try_align_with(other, |k, slot| Ok::<_, Infallible>(f(k, slot))) {
            Ok(map) => map,
            Err(rej) => match rej.error {},
        }
    }

    /// Fallible consuming three-way alignment with **zero-drop recovery** on
    /// `!Clone` keys and values. Preserves `self`'s hashing policy `S`
    /// (requiring `S: Clone` because changing the value type from `V` to `W`
    /// allocates the output `HashMap<K, W, S>` using a cloned `BuildHasher`).
    ///
    /// # Errors
    /// Returns [`Rejected`] holding `(self, other)` intact (zero input drops)
    /// together with the first error yielded by `f`.
    #[allow(
        clippy::type_complexity,
        reason = "explicit Rejected<(Self, FrozenHashMap<K, U, S2>), E> keeps recovery signature transparent"
    )]
    pub fn into_try_align_with<U, W, E, S2: BuildHasher>(
        mut self,
        mut other: FrozenHashMap<K, U, S2>,
        mut f: impl FnMut(&K, Aligned<&V, &U>) -> Result<Option<W>, E>,
    ) -> Result<FrozenHashMap<K, W, S>, Rejected<(Self, FrozenHashMap<K, U, S2>), E>>
    where
        S: Clone,
    {
        enum RightPlan<W> {
            Shared,
            Only(Option<W>),
        }

        // Step A: evaluate right-only entries while `self.map` is intact.
        let right_entries: Vec<(K, U)> = other.map.drain().collect();
        let mut right_plan: Vec<RightPlan<W>> = Vec::with_capacity(right_entries.len());
        for (rk, ru) in &right_entries {
            if self.map.contains_key(rk) {
                right_plan.push(RightPlan::Shared);
            } else {
                match f(rk, Aligned::Right(ru)) {
                    Ok(opt_w) => right_plan.push(RightPlan::Only(opt_w)),
                    Err(err) => {
                        drop(right_plan);
                        other.map.extend(right_entries);
                        other.map.shrink_to_fit();
                        return Err(rejected((self, other), err));
                    }
                }
            }
        }
        // Return shared right entries into `other.map` for lookup during Step B,
        // holding right-only entries alongside their staged outputs so rollback
        // restores every right entry with zero drops.
        let mut right_only: Vec<(K, U, Option<W>)> = Vec::new();
        for ((rk, ru), step) in right_entries.into_iter().zip(right_plan) {
            match step {
                RightPlan::Shared => {
                    other.map.insert(rk, ru);
                }
                RightPlan::Only(opt_w) => right_only.push((rk, ru, opt_w)),
            }
        }

        // Step B: evaluate left and shared entries while `other.map` holds all shared entries.
        let left_entries: Vec<(K, V)> = self.map.drain().collect();
        let mut left_out: Vec<Option<W>> = Vec::with_capacity(left_entries.len());
        for (lk, lv) in &left_entries {
            let aligned = match other.map.get(lk) {
                Some(ru) => Aligned::Both(lv, ru),
                None => Aligned::Left(lv),
            };
            match f(lk, aligned) {
                Ok(opt_w) => left_out.push(opt_w),
                Err(err) => {
                    drop(left_out);
                    self.map.extend(left_entries);
                    self.map.shrink_to_fit();
                    other
                        .map
                        .extend(right_only.into_iter().map(|(rk, ru, _)| (rk, ru)));
                    other.map.shrink_to_fit();
                    return Err(rejected((self, other), err));
                }
            }
        }

        // Step C: commit — all callbacks succeeded.
        let mut out = HashMap::with_capacity_and_hasher(
            left_out.len() + right_only.len(),
            self.map.hasher().clone(),
        );
        for ((lk, _lv), opt_w) in left_entries.into_iter().zip(left_out) {
            if let Some(w) = opt_w {
                out.insert(lk, w);
            }
        }
        for (rk, _ru, opt_w) in right_only {
            if let Some(w) = opt_w {
                out.insert(rk, w);
            }
        }
        Ok(FrozenHashMap::from_map(out))
    }

    /// Consuming inner join without requiring `Clone` on keys or values,
    /// retaining `self`'s key representative (`[MAP-REP]`) and hasher `S`.
    #[must_use]
    pub fn into_inner_join<U, S2: BuildHasher>(
        self,
        mut other: FrozenHashMap<K, U, S2>,
    ) -> FrozenHashMap<K, (V, U), S>
    where
        S: Clone,
    {
        let mut out = HashMap::with_capacity_and_hasher(
            self.len().min(other.len()),
            self.map.hasher().clone(),
        );
        for (lk, lv) in self.map {
            if let Some(ru) = other.map.remove(&lk) {
                out.insert(lk, (lv, ru));
            }
        }
        FrozenHashMap::from_map(out)
    }

    /// Consuming left outer join without requiring `Clone` on keys or values,
    /// retaining `self`'s key representative (`[MAP-REP]`) and hasher `S`.
    #[must_use]
    pub fn into_left_join<U, S2: BuildHasher>(
        self,
        mut other: FrozenHashMap<K, U, S2>,
    ) -> FrozenHashMap<K, (V, Option<U>), S>
    where
        S: Clone,
    {
        let mut out = HashMap::with_capacity_and_hasher(self.len(), self.map.hasher().clone());
        for (lk, lv) in self.map {
            let ru = other.map.remove(&lk);
            out.insert(lk, (lv, ru));
        }
        FrozenHashMap::from_map(out)
    }

    /// Consuming full outer join without requiring `Clone` on keys or values,
    /// retaining `self`'s key representative on `Both` (`[MAP-REP]`), `other`'s
    /// key on `Right`, and `self`'s hasher `S`.
    #[must_use]
    pub fn into_full_join<U, S2: BuildHasher>(
        self,
        mut other: FrozenHashMap<K, U, S2>,
    ) -> FrozenHashMap<K, Aligned<V, U>, S>
    where
        S: Clone,
    {
        let mut out = HashMap::with_capacity_and_hasher(
            self.len().max(other.len()),
            self.map.hasher().clone(),
        );
        for (lk, lv) in self.map {
            let aligned = match other.map.remove(&lk) {
                Some(ru) => Aligned::Both(lv, ru),
                None => Aligned::Left(lv),
            };
            out.insert(lk, aligned);
        }
        for (rk, ru) in other.map {
            out.insert(rk, Aligned::Right(ru));
        }
        FrozenHashMap::from_map(out)
    }
}
