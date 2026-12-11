//! Bag-fiber multimaps (`BagMultiMap`) and admitted weighted closure forms
//! (`[MM-SUPPORT]`, `[BAG-MONUS]`, `[BAGREL-COMP]`, `[CLOSURE-STABLE]`).
//!
//! | Sub-category | Mutable | Frozen |
//! |---|---|---|
//! | Ordered, bag fibers (`alloc`) | [`MutableOrderedBagMultimap`] | [`FrozenOrderedBagMultimap`] |
//! | Hash, bag fibers (`std`) | `MutableHashBagMultimap` | `FrozenHashBagMultimap` |
//!
//! Contract shared by the bag-fiber multimap family:
//!
//! * **Support (`[MM-SUPPORT]`):** a key is present if and only if its fiber is
//!   nonempty, and a value is present in a fiber if and only if its
//!   multiplicity is at least `1`. Zero counts are never stored, and removing
//!   the last occurrence of the last value removes the key.
//! * **Multiplicities:** each `(key, value)` multiplicity is a checked nonzero
//!   `u64`. Global totals across all pairs are tracked in `u128`
//!   ([`total_occurrences_wide`](FrozenOrderedBagMultimap::total_occurrences_wide))
//!   with checked projection via
//!   [`try_total_occurrences`](FrozenOrderedBagMultimap::try_total_occurrences).
//! * **CSR storage:** frozen types store all distinct values in one contiguous
//!   buffer and parallel `u64` multiplicities in a second buffer, with each
//!   fiber strictly ascending by `V: Ord`. [`MultimapSliceRef`] exposes the
//!   support slice `&[V]` without allocation (dropping multiplicities).
//! * **Representatives:** construction keeps the first key representative and
//!   the first value representative per pair; binary operations keep the left
//!   key and value representatives on overlap.
//! * **Weighted composition (`[BAGREL-COMP]`):** `try_compose` computes
//!   `(S ∘ R)(k, w) = Σ_v R(k, v) * S(v, w)` with checked `u64` multiplication
//!   and addition.
//! * **Admitted closures (`[CLOSURE-STABLE]`):** only terminating forms are
//!   exposed — Boolean `FrozenOrderedSetMultimap::transitive_closure`, DAG-only
//!   `try_closure_acyclic`, budget-checked `try_closure_checked`, and the
//!   stable saturated `min(cap, ·)` semiring `closure_capped`. Unbounded
//!   natural-number closure is intentionally omitted.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, btree_map};
use alloc::vec;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::cmp::Ordering;
use core::fmt;
use core::iter::FusedIterator;
use core::ops::Range;

#[cfg(feature = "std")]
use core::hash::{BuildHasher, Hash};
#[cfg(feature = "std")]
use std::collections::{HashMap, hash_map};
#[cfg(feature = "std")]
use std::hash::RandomState;

pub use super::bag::BagCountOverflow;
use super::bag::Op as BagOp;
#[cfg(feature = "std")]
use super::multimap::FrozenHashSetMultimap;
use super::multimap::FrozenOrderedSetMultimap;
use crate::read::{BatchMultimapSliceRef, MultimapSliceRef};
use crate::{Compact, FreezeWith, Rejected, SnapshotValue};
use frost_core::__private::{rejected, sealed};

/// Rejection payload returned when constructing a bag-fiber multimap from
/// `(key, value, count)` triples overflows a pair's `u64` multiplicity.
pub type RejectedCounts<K, V> = Rejected<Vec<(K, V, u64)>, BagCountOverflow>;

// ===========================================================================
// Closure outcome types ([CLOSURE-STABLE])
// ===========================================================================

/// Failure returned by [`FrozenOrderedBagMultimap::try_closure_acyclic`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ClosureError<K> {
    /// The support graph contains a directed cycle through `witness`.
    Cycle {
        /// A vertex lying on a directed cycle in the relation's support graph.
        witness: K,
    },
    /// A path-multiplicity product or sum exceeded `u64::MAX`.
    Overflow,
}

impl<K> fmt::Display for ClosureError<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cycle { .. } => f.write_str("acyclic weighted closure encountered a cycle"),
            Self::Overflow => f.write_str("weighted closure multiplicity overflowed u64::MAX"),
        }
    }
}

impl<K: fmt::Debug> core::error::Error for ClosureError<K> {}

/// Non-convergent outcome returned by
/// [`FrozenOrderedBagMultimap::try_closure_checked`].
///
/// Neither variant is a negative membership answer: the checked finite
/// expansion stopped because a multiplicity exceeded `u64::MAX` or because the
/// round budget was exhausted before reaching an empty delta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ClosureStop {
    /// A multiplicity product or sum exceeded `u64::MAX`.
    Overflow,
    /// The relation had not converged after `max_rounds` composition rounds.
    RoundLimit,
}

impl fmt::Display for ClosureStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overflow => f.write_str("checked weighted closure multiplicity overflowed u64"),
            Self::RoundLimit => f.write_str("checked weighted closure reached max_rounds"),
        }
    }
}

impl core::error::Error for ClosureStop {}

// ===========================================================================
// Iterators
// ===========================================================================

/// Ascending `(value, multiplicity)` pairs of one fiber in a frozen bag
/// multimap.
pub struct BagFibers<'a, V> {
    values: &'a [V],
    counts: &'a [u64],
}

impl<'a, V> BagFibers<'a, V> {
    #[inline]
    const fn new(values: &'a [V], counts: &'a [u64]) -> Self {
        Self { values, counts }
    }

    #[inline]
    const fn empty() -> Self {
        Self {
            values: &[],
            counts: &[],
        }
    }

    /// Borrow the remaining distinct values in ascending order.
    #[inline]
    pub const fn values_slice(&self) -> &'a [V] {
        self.values
    }

    /// Borrow the parallel multiplicities corresponding to
    /// [`values_slice`](Self::values_slice).
    #[inline]
    pub const fn counts_slice(&self) -> &'a [u64] {
        self.counts
    }
}

impl<V> Clone for BagFibers<'_, V> {
    fn clone(&self) -> Self {
        Self {
            values: self.values,
            counts: self.counts,
        }
    }
}

impl<V> fmt::Debug for BagFibers<'_, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BagFibers")
            .field("len", &self.values.len())
            .finish_non_exhaustive()
    }
}

impl<'a, V> Iterator for BagFibers<'a, V> {
    type Item = (&'a V, u64);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (v, rest_v) = self.values.split_first()?;
        let (&c, rest_c) = self.counts.split_first()?;
        self.values = rest_v;
        self.counts = rest_c;
        Some((v, c))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.values.len();
        (len, Some(len))
    }
}

impl<V> DoubleEndedIterator for BagFibers<'_, V> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let (v, rest_v) = self.values.split_last()?;
        let (&c, rest_c) = self.counts.split_last()?;
        self.values = rest_v;
        self.counts = rest_c;
        Some((v, c))
    }
}

impl<V> ExactSizeIterator for BagFibers<'_, V> {
    #[inline]
    fn len(&self) -> usize {
        self.values.len()
    }
}

impl<V> FusedIterator for BagFibers<'_, V> {}

/// Ascending `(key, fiber)` pairs of a [`FrozenOrderedBagMultimap`].
pub struct OrderedBagMultimapIter<'a, K, V> {
    keys: &'a [K],
    offsets: &'a [usize],
    values: &'a [V],
    counts: &'a [u64],
    groups: Range<usize>,
}

impl<'a, K, V> OrderedBagMultimapIter<'a, K, V> {
    #[inline]
    fn at(&self, group: usize) -> (&'a K, BagFibers<'a, V>) {
        let start = self.offsets[group];
        let end = self.offsets[group + 1];
        (
            &self.keys[group],
            BagFibers::new(&self.values[start..end], &self.counts[start..end]),
        )
    }
}

impl<K, V> Clone for OrderedBagMultimapIter<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys,
            offsets: self.offsets,
            values: self.values,
            counts: self.counts,
            groups: self.groups.clone(),
        }
    }
}

impl<K, V> fmt::Debug for OrderedBagMultimapIter<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrderedBagMultimapIter")
            .finish_non_exhaustive()
    }
}

impl<'a, K, V> Iterator for OrderedBagMultimapIter<'a, K, V> {
    type Item = (&'a K, BagFibers<'a, V>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.groups.next().map(|g| self.at(g))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.groups.size_hint()
    }
}

impl<K, V> DoubleEndedIterator for OrderedBagMultimapIter<'_, K, V> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.groups.next_back().map(|g| self.at(g))
    }
}

impl<K, V> ExactSizeIterator for OrderedBagMultimapIter<'_, K, V> {}
impl<K, V> FusedIterator for OrderedBagMultimapIter<'_, K, V> {}

/// Ascending `(value, multiplicity)` pairs of one fiber in a mutable bag
/// multimap.
pub struct MutableBagFiber<'a, V> {
    inner: Option<btree_map::Iter<'a, V, u64>>,
}

impl<V> Clone for MutableBagFiber<'_, V> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<V> fmt::Debug for MutableBagFiber<'_, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MutableBagFiber").finish_non_exhaustive()
    }
}

impl<'a, V> Iterator for MutableBagFiber<'a, V> {
    type Item = (&'a V, u64);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.as_mut()?.next().map(|(v, &c)| (v, c))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.inner {
            Some(it) => it.size_hint(),
            None => (0, Some(0)),
        }
    }
}

impl<V> DoubleEndedIterator for MutableBagFiber<'_, V> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.as_mut()?.next_back().map(|(v, &c)| (v, c))
    }
}

impl<V> ExactSizeIterator for MutableBagFiber<'_, V> {
    #[inline]
    fn len(&self) -> usize {
        self.inner.as_ref().map_or(0, ExactSizeIterator::len)
    }
}

impl<V> FusedIterator for MutableBagFiber<'_, V> {}

/// Ascending `(key, fiber)` pairs of a [`MutableOrderedBagMultimap`].
pub struct MutableOrderedBagMultimapIter<'a, K, V> {
    inner: btree_map::Iter<'a, K, BTreeMap<V, u64>>,
}

impl<K, V> Clone for MutableOrderedBagMultimapIter<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<K, V> fmt::Debug for MutableOrderedBagMultimapIter<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MutableOrderedBagMultimapIter")
            .finish_non_exhaustive()
    }
}

impl<'a, K, V> Iterator for MutableOrderedBagMultimapIter<'a, K, V> {
    type Item = (&'a K, MutableBagFiber<'a, V>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (k, fiber) = self.inner.next()?;
        Some((
            k,
            MutableBagFiber {
                inner: Some(fiber.iter()),
            },
        ))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<K, V> DoubleEndedIterator for MutableOrderedBagMultimapIter<'_, K, V> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let (k, fiber) = self.inner.next_back()?;
        Some((
            k,
            MutableBagFiber {
                inner: Some(fiber.iter()),
            },
        ))
    }
}

impl<K, V> ExactSizeIterator for MutableOrderedBagMultimapIter<'_, K, V> {}
impl<K, V> FusedIterator for MutableOrderedBagMultimapIter<'_, K, V> {}

// ===========================================================================
// Shared pointwise fiber merge helper
// ===========================================================================

/// Merge two strictly ascending `(values, counts)` fibers under `op`, pushing
/// surviving nonzero pairs into `(out_values, out_counts)` and accumulating
/// `total`. Keeps the left value representative on overlap.
fn combine_fibers<V: Ord + Clone>(
    left: (&[V], &[u64]),
    right: (&[V], &[u64]),
    op: BagOp,
    out_values: &mut Vec<V>,
    out_counts: &mut Vec<u64>,
    total: &mut u128,
) -> Result<(), BagCountOverflow> {
    let (lv, lc) = left;
    let (rv, rc) = right;
    let mut i = 0_usize;
    let mut j = 0_usize;
    while i < lv.len() && j < rv.len() {
        match lv[i].cmp(&rv[j]) {
            Ordering::Less => {
                let c = op.apply(lc[i], 0)?;
                if c != 0 {
                    out_values.push(lv[i].clone());
                    out_counts.push(c);
                    *total += u128::from(c);
                }
                i += 1;
            }
            Ordering::Greater => {
                if op.keeps_right_only() {
                    let c = op.apply(0, rc[j])?;
                    if c != 0 {
                        out_values.push(rv[j].clone());
                        out_counts.push(c);
                        *total += u128::from(c);
                    }
                }
                j += 1;
            }
            Ordering::Equal => {
                let c = op.apply(lc[i], rc[j])?;
                if c != 0 {
                    out_values.push(lv[i].clone());
                    out_counts.push(c);
                    *total += u128::from(c);
                }
                i += 1;
                j += 1;
            }
        }
    }
    while i < lv.len() {
        let c = op.apply(lc[i], 0)?;
        if c != 0 {
            out_values.push(lv[i].clone());
            out_counts.push(c);
            *total += u128::from(c);
        }
        i += 1;
    }
    if op.keeps_right_only() {
        while j < rv.len() {
            let c = op.apply(0, rc[j])?;
            if c != 0 {
                out_values.push(rv[j].clone());
                out_counts.push(c);
                *total += u128::from(c);
            }
            j += 1;
        }
    }
    Ok(())
}

// ===========================================================================
// FrozenOrderedBagMultimap
// ===========================================================================

/// Frozen ordered bag-fiber multimap: strictly ascending keys, each mapping to
/// a nonempty ascending fiber of `(value, multiplicity)` pairs in compressed
/// sparse row (CSR) storage.
///
/// The [module contract](self) applies. [`MultimapSliceRef`] exposes each
/// key's distinct value slice (the support relation) without allocation,
/// dropping multiplicities.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenOrderedBagMultimap;
///
/// let m = FrozenOrderedBagMultimap::try_from_counts(vec![
///     ("a", 2_i32, 3),
///     ("a", 1, 2),
///     ("a", 2, 1),
///     ("b", 5, 0),
/// ]).unwrap();
/// assert_eq!(m.count("a", &2), 4);
/// assert_eq!(m.count("b", &5), 0);
/// assert!(!m.contains_key("b"));
/// assert_eq!(m.get_values("a"), &[1, 2]);
/// assert_eq!(m.total_occurrences_wide(), 6);
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct FrozenOrderedBagMultimap<K, V> {
    keys: Box<[K]>,
    offsets: Box<[usize]>,
    values: Box<[V]>,
    counts: Box<[u64]>,
    total_occurrences: u128,
}

impl<K, V> Default for FrozenOrderedBagMultimap<K, V> {
    fn default() -> Self {
        Self {
            keys: Box::new([]),
            offsets: Box::new([]),
            values: Box::new([]),
            counts: Box::new([]),
            total_occurrences: 0,
        }
    }
}

impl<K, V> FrozenOrderedBagMultimap<K, V> {
    fn from_parts(
        keys: Vec<K>,
        offsets: Vec<usize>,
        values: Vec<V>,
        counts: Vec<u64>,
        total_occurrences: u128,
    ) -> Self {
        debug_assert_eq!(values.len(), counts.len());
        let offsets = if keys.is_empty() {
            Box::new([])
        } else {
            offsets.into_boxed_slice()
        };
        Self {
            keys: keys.into_boxed_slice(),
            offsets,
            values: values.into_boxed_slice(),
            counts: counts.into_boxed_slice(),
            total_occurrences,
        }
    }

    /// Number of keys with nonempty fibers.
    #[inline]
    pub fn distinct_keys_len(&self) -> usize {
        self.keys.len()
    }

    /// Number of distinct `(key, value)` pairs with nonzero multiplicity.
    #[inline]
    pub fn distinct_pairs_len(&self) -> usize {
        self.values.len()
    }

    /// Exact sum of all multiplicities across every fiber as `u128`.
    #[inline]
    pub fn total_occurrences_wide(&self) -> u128 {
        self.total_occurrences
    }

    /// Exact sum of all multiplicities as `u64`.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the global total exceeds `u64::MAX`.
    #[inline]
    pub fn try_total_occurrences(&self) -> Result<u64, BagCountOverflow> {
        u64::try_from(self.total_occurrences).map_err(|_| BagCountOverflow)
    }

    /// `true` when no key is present.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Strictly ascending keys.
    #[inline]
    pub fn keys(&self) -> &[K] {
        &self.keys
    }

    /// Ascending `(key, fiber)` pairs. No fiber is empty.
    #[inline]
    pub fn iter(&self) -> OrderedBagMultimapIter<'_, K, V> {
        OrderedBagMultimapIter {
            keys: &self.keys,
            offsets: &self.offsets,
            values: &self.values,
            counts: &self.counts,
            groups: 0..self.keys.len(),
        }
    }

    #[inline]
    fn fiber_slices(&self, group: usize) -> (&[V], &[u64]) {
        let start = self.offsets[group];
        let end = self.offsets[group + 1];
        (&self.values[start..end], &self.counts[start..end])
    }
}

impl<K: Ord, V: Ord> FrozenOrderedBagMultimap<K, V> {
    /// Build from `(key, value, count)` triples: sums counts of equivalent
    /// `(key, value)` pairs onto their first representatives and omits zero
    /// sums (`[MM-SUPPORT]`).
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any `(key, value)` pair's summed multiplicity
    /// exceeds `u64::MAX`. Validation completes before moving or dropping any
    /// element, so the rejected error returns `input` unchanged and in its
    /// original order.
    pub fn try_from_counts(input: Vec<(K, V, u64)>) -> Result<Self, RejectedCounts<K, V>> {
        if input.is_empty() {
            return Ok(Self::default());
        }
        // Validate every (key, value) pair sum via index order without moving
        // or dropping any input element.
        let mut order: Vec<usize> = (0..input.len()).collect();
        order.sort_by(|&a, &b| {
            input[a]
                .0
                .cmp(&input[b].0)
                .then_with(|| input[a].1.cmp(&input[b].1))
        });

        let mut run_start = 0_usize;
        while run_start < order.len() {
            let first = order[run_start];
            let mut sum = input[first].2;
            let mut run_end = run_start + 1;
            while run_end < order.len()
                && input[order[run_end]].0.cmp(&input[first].0) == Ordering::Equal
                && input[order[run_end]].1.cmp(&input[first].1) == Ordering::Equal
            {
                let Some(next_sum) = sum.checked_add(input[order[run_end]].2) else {
                    return Err(rejected(input, BagCountOverflow));
                };
                sum = next_sum;
                run_end += 1;
            }
            run_start = run_end;
        }

        Ok(Self::compact_validated_counts(input, &order))
    }

    fn compact_validated_counts(input: Vec<(K, V, u64)>, order: &[usize]) -> Self {
        let mut slots: Vec<Option<(K, V, u64)>> = input.into_iter().map(Some).collect();
        let mut keys = Vec::new();
        let mut offsets = vec![0_usize];
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total_occurrences = 0_u128;

        let mut g_start = 0_usize;
        while g_start < order.len() {
            let group_anchor = order[g_start];
            let mut g_end = g_start + 1;
            while g_end < order.len() {
                let left_k = &slots[group_anchor].as_ref().expect("slot live").0;
                let right_k = &slots[order[g_end]].as_ref().expect("slot live").0;
                if left_k.cmp(right_k) != Ordering::Equal {
                    break;
                }
                g_end += 1;
            }
            // `order` is sorted by `(key, value)`; pick the earliest input index
            // in the key group so key-representative retention matches input order.
            let key_rep_idx = order[g_start..g_end]
                .iter()
                .copied()
                .min()
                .expect("non-empty key group");

            let fiber_start = values.len();
            let mut pair_start = g_start;
            let mut held_key: Option<K> = None;
            while pair_start < g_end {
                let val_rep_idx = order[pair_start];
                let mut sum = slots[val_rep_idx].as_ref().expect("slot live").2;
                let mut pair_end = pair_start + 1;
                while pair_end < g_end {
                    let left_v = &slots[val_rep_idx].as_ref().expect("slot live").1;
                    let right_v = &slots[order[pair_end]].as_ref().expect("slot live").1;
                    if left_v.cmp(right_v) != Ordering::Equal {
                        break;
                    }
                    sum += slots[order[pair_end]].as_ref().expect("slot live").2;
                    pair_end += 1;
                }
                if sum != 0 {
                    let (key, val, _) = slots[val_rep_idx].take().expect("slot live");
                    if val_rep_idx == key_rep_idx {
                        held_key = Some(key);
                    }
                    values.push(val);
                    counts.push(sum);
                    total_occurrences += u128::from(sum);
                }
                pair_start = pair_end;
            }

            if values.len() > fiber_start {
                let key_rep = held_key
                    .or_else(|| slots[key_rep_idx].take().map(|(key, _, _)| key))
                    .expect("key representative available");
                keys.push(key_rep);
                offsets.push(values.len());
            }
            g_start = g_end;
        }

        Self::from_parts(keys, offsets, values, counts, total_occurrences)
    }

    #[inline]
    fn find_group<Q>(&self, key: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let (cand, group) =
            crate::family::ordered_search::candidate_ref_and_index(&self.keys, |k| {
                k.borrow().cmp(key)
            })?;
        (cand.borrow().cmp(key) == Ordering::Equal).then_some(group)
    }

    /// Distinct values stored under `key` (the support slice, strictly
    /// ascending); empty when `key` is absent. O(log k), zero allocation.
    ///
    /// Multiplicities are not returned by this view; use [`fiber`](Self::fiber)
    /// or [`count`](Self::count) to observe counts.
    #[inline]
    pub fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        match self.find_group(key) {
            Some(group) => self.fiber_slices(group).0,
            None => &[],
        }
    }

    /// `true` if `key` has a nonempty fiber.
    #[inline]
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.find_group(key).is_some()
    }

    /// Multiplicity of `(key, value)`; `0` when absent. Two binary searches,
    /// zero allocation.
    #[inline]
    pub fn count<Q, R>(&self, key: &Q, value: &R) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        let Some(group) = self.find_group(key) else {
            return 0;
        };
        let (vals, cnts) = self.fiber_slices(group);
        match vals.binary_search_by(|held| held.borrow().cmp(value)) {
            Ok(idx) => cnts[idx],
            Err(_) => 0,
        }
    }

    /// `true` if `(key, value)` has a nonzero multiplicity.
    #[inline]
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.count(key, value) != 0
    }

    /// Ascending `(value, multiplicity)` pairs for `key`; empty if absent.
    #[inline]
    pub fn fiber<Q>(&self, key: &Q) -> BagFibers<'_, V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        match self.find_group(key) {
            Some(group) => {
                let (vals, cnts) = self.fiber_slices(group);
                BagFibers::new(vals, cnts)
            }
            None => BagFibers::empty(),
        }
    }

    /// Back to the paired mutable family without cloning elements.
    #[must_use]
    pub fn thaw(self) -> MutableOrderedBagMultimap<K, V> {
        let distinct_pairs = self.values.len();
        let total_occurrences = self.total_occurrences;
        let mut offsets = self.offsets.into_vec().into_iter();
        let mut prev = offsets.next().unwrap_or(0);
        let mut val_iter = self.values.into_vec().into_iter();
        let mut cnt_iter = self.counts.into_vec().into_iter();
        let mut fibers = BTreeMap::new();
        for (key, end) in self.keys.into_vec().into_iter().zip(offsets) {
            let len = end - prev;
            prev = end;
            let fiber: BTreeMap<V, u64> = val_iter
                .by_ref()
                .take(len)
                .zip(cnt_iter.by_ref().take(len))
                .collect();
            fibers.insert(key, fiber);
        }
        MutableOrderedBagMultimap {
            fibers,
            distinct_pairs,
            total_occurrences,
        }
    }
}

impl<K: Ord + Clone, V: Ord + Clone> FrozenOrderedBagMultimap<K, V> {
    fn combine_with(&self, other: &Self, op: BagOp) -> Result<Self, BagCountOverflow> {
        let mut keys = Vec::new();
        let mut offsets = vec![0_usize];
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total = 0_u128;

        let mut i = 0_usize;
        let mut j = 0_usize;
        while i < self.keys.len() && j < other.keys.len() {
            let start = values.len();
            match self.keys[i].cmp(&other.keys[j]) {
                Ordering::Less => {
                    combine_fibers(
                        self.fiber_slices(i),
                        (&[], &[]),
                        op,
                        &mut values,
                        &mut counts,
                        &mut total,
                    )?;
                    if values.len() > start {
                        keys.push(self.keys[i].clone());
                        offsets.push(values.len());
                    }
                    i += 1;
                }
                Ordering::Greater => {
                    if op.keeps_right_only() {
                        combine_fibers(
                            (&[], &[]),
                            other.fiber_slices(j),
                            op,
                            &mut values,
                            &mut counts,
                            &mut total,
                        )?;
                        if values.len() > start {
                            keys.push(other.keys[j].clone());
                            offsets.push(values.len());
                        }
                    }
                    j += 1;
                }
                Ordering::Equal => {
                    combine_fibers(
                        self.fiber_slices(i),
                        other.fiber_slices(j),
                        op,
                        &mut values,
                        &mut counts,
                        &mut total,
                    )?;
                    if values.len() > start {
                        keys.push(self.keys[i].clone());
                        offsets.push(values.len());
                    }
                    i += 1;
                    j += 1;
                }
            }
        }
        while i < self.keys.len() {
            let start = values.len();
            combine_fibers(
                self.fiber_slices(i),
                (&[], &[]),
                op,
                &mut values,
                &mut counts,
                &mut total,
            )?;
            if values.len() > start {
                keys.push(self.keys[i].clone());
                offsets.push(values.len());
            }
            i += 1;
        }
        if op.keeps_right_only() {
            while j < other.keys.len() {
                let start = values.len();
                combine_fibers(
                    (&[], &[]),
                    other.fiber_slices(j),
                    op,
                    &mut values,
                    &mut counts,
                    &mut total,
                )?;
                if values.len() > start {
                    keys.push(other.keys[j].clone());
                    offsets.push(values.len());
                }
                j += 1;
            }
        }
        Ok(Self::from_parts(keys, offsets, values, counts, total))
    }

    fn combine_infallible(&self, other: &Self, op: BagOp) -> Self {
        self.combine_with(other, op)
            .expect("non-sum bag operation never overflows u64 per-pair")
    }

    /// Pointwise sum: `(self + other)(k, v) = self(k, v) + other(k, v)`.
    /// Retains left key and value representatives on overlap.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any pair multiplicity exceeds `u64::MAX`.
    pub fn try_sum(&self, other: &Self) -> Result<Self, BagCountOverflow> {
        self.combine_with(other, BagOp::Sum)
    }

    /// Pointwise maximum: `(self ⊔ other)(k, v) = max(self(k, v), other(k, v))`.
    /// Retains left key and value representatives on overlap.
    #[must_use]
    pub fn max_union(&self, other: &Self) -> Self {
        self.combine_infallible(other, BagOp::MaxUnion)
    }

    /// Pointwise minimum: `(self ⊓ other)(k, v) = min(self(k, v), other(k, v))`.
    /// Keys whose resulting fiber is empty are omitted (`[MM-SUPPORT]`).
    /// Retains left key and value representatives.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        self.combine_infallible(other, BagOp::Intersection)
    }

    /// Pointwise truncated subtraction (`[BAG-MONUS]`):
    /// `(self ∸ other)(k, v) = self(k, v).saturating_sub(other(k, v))`.
    /// Pairs reaching zero and keys whose resulting fiber becomes empty are
    /// omitted (`[MM-SUPPORT]`).
    #[must_use]
    pub fn difference(&self, other: &Self) -> Self {
        self.combine_infallible(other, BagOp::Difference)
    }

    /// Pointwise absolute difference:
    /// `|self(k, v) - other(k, v)|`. Equal-multiplicity pairs and empty fibers
    /// are omitted (`[MM-SUPPORT]`).
    #[must_use]
    pub fn absolute_difference(&self, other: &Self) -> Self {
        self.combine_infallible(other, BagOp::AbsoluteDifference)
    }

    /// Weighted relational composition (`[BAGREL-COMP]`):
    /// `(other ∘ self)(k, w) = Σ_v self(k, v) * other(v, w)`.
    ///
    /// Keys with an empty image are omitted (`[MM-SUPPORT]`). Retains the left
    /// key representative and the first `W` representative reached in
    /// ascending `(v, w)` traversal order.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any product or accumulated sum exceeds
    /// `u64::MAX`.
    pub fn try_compose<W: Ord + Clone>(
        &self,
        other: &FrozenOrderedBagMultimap<V, W>,
    ) -> Result<FrozenOrderedBagMultimap<K, W>, BagCountOverflow> {
        let mut keys = Vec::new();
        let mut offsets = vec![0_usize];
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total = 0_u128;

        for group in 0..self.keys.len() {
            let (mid_vals, mid_cnts) = self.fiber_slices(group);
            let mut acc: BTreeMap<&W, u64> = BTreeMap::new();
            for (v, &r_cnt) in mid_vals.iter().zip(mid_cnts) {
                for (w, s_cnt) in other.fiber(v) {
                    let prod = r_cnt.checked_mul(s_cnt).ok_or(BagCountOverflow)?;
                    if let Some(slot) = acc.get_mut(w) {
                        *slot = slot.checked_add(prod).ok_or(BagCountOverflow)?;
                    } else {
                        acc.insert(w, prod);
                    }
                }
            }
            if !acc.is_empty() {
                keys.push(self.keys[group].clone());
                for (w, c) in acc {
                    values.push(w.clone());
                    counts.push(c);
                    total += u128::from(c);
                }
                offsets.push(values.len());
            }
        }

        Ok(FrozenOrderedBagMultimap::from_parts(
            keys, offsets, values, counts, total,
        ))
    }

    /// Support projection: forgets multiplicities and returns the underlying
    /// Boolean set-fiber multimap.
    #[must_use]
    pub fn support(&self) -> FrozenOrderedSetMultimap<K, V> {
        let mut pairs = Vec::with_capacity(self.values.len());
        for group in 0..self.keys.len() {
            let k = &self.keys[group];
            for v in self.fiber_slices(group).0 {
                pairs.push((k.clone(), v.clone()));
            }
        }
        pairs.into_iter().collect()
    }
}

/// Each `(key, value)` pair adds `1` to its multiplicity, retaining the first
/// key and value representatives.
///
/// # Panics
/// If any `(key, value)` pair appears more than `u64::MAX` times.
impl<K: Ord, V: Ord> FromIterator<(K, V)> for FrozenOrderedBagMultimap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        iter.into_iter()
            .collect::<MutableOrderedBagMultimap<K, V>>()
            .freeze()
    }
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for FrozenOrderedBagMultimap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct FiberDebug<'a, V>(&'a [V], &'a [u64]);
        impl<V: fmt::Debug> fmt::Debug for FiberDebug<'_, V> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map()
                    .entries(self.0.iter().zip(self.1.iter().copied()))
                    .finish()
            }
        }
        let mut map = f.debug_map();
        for group in 0..self.keys.len() {
            let (vals, cnts) = self.fiber_slices(group);
            map.entry(&self.keys[group], &FiberDebug(vals, cnts));
        }
        map.finish()
    }
}

impl<'a, K, V> IntoIterator for &'a FrozenOrderedBagMultimap<K, V> {
    type Item = (&'a K, BagFibers<'a, V>);
    type IntoIter = OrderedBagMultimapIter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Support-relation read capability: exposes each key's distinct value slice
/// (`&[V]`) without allocation. Multiplicities are dropped.
impl<K, V, Q> MultimapSliceRef<Q> for FrozenOrderedBagMultimap<K, V>
where
    K: Ord + Borrow<Q>,
    V: Ord,
    Q: Ord + ?Sized,
{
    type Value = V;

    #[inline]
    fn get_values(&self, query: &Q) -> &[V] {
        Self::get_values(self, query)
    }
}

/// Provided batch support-slice lookup: validates slice lengths before the
/// first lookup. Multiplicities are dropped.
impl<K, V, Q> BatchMultimapSliceRef<Q> for FrozenOrderedBagMultimap<K, V>
where
    K: Ord + Borrow<Q>,
    V: Ord,
    Q: Ord + ?Sized,
{
}

impl<K, V> sealed::SnapshotValue for FrozenOrderedBagMultimap<K, V> {}
impl<K, V> SnapshotValue for FrozenOrderedBagMultimap<K, V> {}

// ===========================================================================
// MutableOrderedBagMultimap
// ===========================================================================

/// Mutable ordered bag-fiber multimap.
///
/// The [module contract](self) applies. [`freeze`](Self::freeze) builds its
/// sole frozen partner, [`FrozenOrderedBagMultimap`].
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableOrderedBagMultimap;
///
/// let mut m = MutableOrderedBagMultimap::new();
/// assert_eq!(m.try_add("a", 1_i32, 3).unwrap(), 3);
/// assert_eq!(m.try_insert("a", 1).unwrap(), 4);
/// assert_eq!(m.remove("a", &1, 4), 4);
/// assert!(m.is_empty());
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MutableOrderedBagMultimap<K, V> {
    fibers: BTreeMap<K, BTreeMap<V, u64>>,
    distinct_pairs: usize,
    total_occurrences: u128,
}

impl<K, V> Default for MutableOrderedBagMultimap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> MutableOrderedBagMultimap<K, V> {
    /// Empty; does not allocate.
    pub const fn new() -> Self {
        Self {
            fibers: BTreeMap::new(),
            distinct_pairs: 0,
            total_occurrences: 0,
        }
    }

    /// Number of keys with nonempty fibers.
    #[inline]
    pub fn distinct_keys_len(&self) -> usize {
        self.fibers.len()
    }

    /// Number of distinct `(key, value)` pairs with nonzero multiplicity.
    #[inline]
    pub fn distinct_pairs_len(&self) -> usize {
        self.distinct_pairs
    }

    /// Exact sum of all multiplicities across every fiber as `u128`.
    #[inline]
    pub fn total_occurrences_wide(&self) -> u128 {
        self.total_occurrences
    }

    /// Exact sum of all multiplicities as `u64`.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the global total exceeds `u64::MAX`.
    #[inline]
    pub fn try_total_occurrences(&self) -> Result<u64, BagCountOverflow> {
        u64::try_from(self.total_occurrences).map_err(|_| BagCountOverflow)
    }

    /// `true` when no key is present.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.fibers.is_empty()
    }

    /// Remove every key and value. State is cleared before any user `Drop`
    /// runs.
    pub fn clear(&mut self) {
        let detached = core::mem::take(&mut self.fibers);
        self.distinct_pairs = 0;
        self.total_occurrences = 0;
        drop(detached);
    }

    /// Ascending `(key, fiber)` pairs. No fiber is empty.
    #[inline]
    pub fn iter(&self) -> MutableOrderedBagMultimapIter<'_, K, V> {
        MutableOrderedBagMultimapIter {
            inner: self.fibers.iter(),
        }
    }

    /// Freeze into [`FrozenOrderedBagMultimap`] in one O(n) pass without
    /// comparisons or cloning.
    #[must_use]
    pub fn freeze(self) -> FrozenOrderedBagMultimap<K, V> {
        let mut keys = Vec::with_capacity(self.fibers.len());
        let mut offsets = Vec::with_capacity(self.fibers.len().saturating_add(1));
        offsets.push(0);
        let mut values = Vec::with_capacity(self.distinct_pairs);
        let mut counts = Vec::with_capacity(self.distinct_pairs);
        for (key, fiber) in self.fibers {
            keys.push(key);
            for (value, count) in fiber {
                values.push(value);
                counts.push(count);
            }
            offsets.push(values.len());
        }
        FrozenOrderedBagMultimap::from_parts(keys, offsets, values, counts, self.total_occurrences)
    }
}

impl<K: Ord, V: Ord> MutableOrderedBagMultimap<K, V> {
    /// Build from `(key, value, count)` triples, preserving input intact on
    /// [`BagCountOverflow`].
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any `(key, value)` pair's summed multiplicity
    /// exceeds `u64::MAX`.
    pub fn try_from_counts(input: Vec<(K, V, u64)>) -> Result<Self, RejectedCounts<K, V>> {
        FrozenOrderedBagMultimap::try_from_counts(input).map(FrozenOrderedBagMultimap::thaw)
    }

    /// Add `count` occurrences of `(key, value)` and return the new
    /// multiplicity. Retains existing key and value representatives. Adding
    /// `0` changes nothing.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the pair's multiplicity would exceed
    /// `u64::MAX`. Returns `(key, value)` intact and leaves the multimap
    /// unchanged.
    pub fn try_add(
        &mut self,
        key: K,
        value: V,
        count: u64,
    ) -> Result<u64, Rejected<(K, V), BagCountOverflow>> {
        if count == 0 {
            return Ok(self.count(&key, &value));
        }
        if let Some(existing) = self.fibers.get(&key).and_then(|f| f.get(&value))
            && existing.checked_add(count).is_none()
        {
            return Err(rejected((key, value), BagCountOverflow));
        }
        let fiber = self.fibers.entry(key).or_default();
        let new_count = match fiber.entry(value) {
            btree_map::Entry::Occupied(mut entry) => {
                let updated = *entry.get() + count;
                *entry.get_mut() = updated;
                updated
            }
            btree_map::Entry::Vacant(entry) => {
                entry.insert(count);
                self.distinct_pairs += 1;
                count
            }
        };
        self.total_occurrences += u128::from(count);
        Ok(new_count)
    }

    /// Add `1` occurrence of `(key, value)` and return the new multiplicity.
    ///
    /// # Errors
    /// As [`try_add`](Self::try_add).
    pub fn try_insert(
        &mut self,
        key: K,
        value: V,
    ) -> Result<u64, Rejected<(K, V), BagCountOverflow>> {
        self.try_add(key, value, 1)
    }

    /// Subtract up to `count` occurrences of `(key, value)` and return the
    /// number actually removed. Removes `value` at zero and removes `key` when
    /// its fiber becomes empty (`[MM-SUPPORT]`).
    pub fn remove<Q, R>(&mut self, key: &Q, value: &R, count: u64) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        if count == 0 {
            return 0;
        }
        let Some(fiber) = self.fibers.get_mut(key) else {
            return 0;
        };
        let Some(&held) = fiber.get(value) else {
            return 0;
        };
        if count < held {
            if let Some(slot) = fiber.get_mut(value) {
                *slot -= count;
            }
            self.total_occurrences -= u128::from(count);
            return count;
        }
        self.remove_all(key, value)
    }

    /// Remove every occurrence of `(key, value)` and return its former
    /// multiplicity (`0` if absent). Removes `key` if its fiber becomes empty.
    pub fn remove_all<Q, R>(&mut self, key: &Q, value: &R) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        let Some(fiber) = self.fibers.get_mut(key) else {
            return 0;
        };
        let Some((detached_v, removed)) = fiber.remove_entry(value) else {
            return 0;
        };
        let fiber_now_empty = fiber.is_empty();
        self.distinct_pairs -= 1;
        self.total_occurrences -= u128::from(removed);
        let detached_k = if fiber_now_empty {
            self.fibers.remove_entry(key)
        } else {
            None
        };
        drop(detached_v);
        drop(detached_k);
        removed
    }

    /// Remove `key` and return its ascending `(value, multiplicity)` fiber.
    pub fn remove_key<Q>(&mut self, key: &Q) -> Option<Vec<(V, u64)>>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let (detached_k, fiber) = self.fibers.remove_entry(key)?;
        let fiber_occ: u128 = fiber.values().map(|&c| u128::from(c)).sum();
        self.distinct_pairs -= fiber.len();
        self.total_occurrences -= fiber_occ;
        drop(detached_k);
        Some(fiber.into_iter().collect())
    }

    /// Multiplicity of `(key, value)`; `0` when absent.
    pub fn count<Q, R>(&self, key: &Q, value: &R) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.fibers
            .get(key)
            .and_then(|fiber| fiber.get(value))
            .copied()
            .unwrap_or(0)
    }

    /// `true` if `key` has a nonempty fiber.
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.fibers.contains_key(key)
    }

    /// `true` if `(key, value)` has a nonzero multiplicity.
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.count(key, value) != 0
    }

    /// Ascending `(value, multiplicity)` pairs for `key`; empty if absent.
    pub fn fiber<Q>(&self, key: &Q) -> MutableBagFiber<'_, V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        MutableBagFiber {
            inner: self.fibers.get(key).map(BTreeMap::iter),
        }
    }
}

impl<K: Ord, V: Ord> FromIterator<(K, V)> for MutableOrderedBagMultimap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut map = Self::new();
        map.extend(iter);
        map
    }
}

impl<K: Ord, V: Ord> Extend<(K, V)> for MutableOrderedBagMultimap<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (k, v) in iter {
            assert!(
                self.try_insert(k, v).is_ok(),
                "bag multimap pair count exceeds u64::MAX"
            );
        }
    }
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for MutableOrderedBagMultimap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.fibers.iter()).finish()
    }
}

impl<'a, K, V> IntoIterator for &'a MutableOrderedBagMultimap<K, V> {
    type Item = (&'a K, MutableBagFiber<'a, V>);
    type IntoIter = MutableOrderedBagMultimapIter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K, V> FreezeWith<Compact> for MutableOrderedBagMultimap<K, V> {
    type Output = FrozenOrderedBagMultimap<K, V>;

    fn freeze_with(self, _: Compact) -> Self::Output {
        self.freeze()
    }
}

// ===========================================================================
// Admitted closure forms ([CLOSURE-STABLE], ADR-0025)
// ===========================================================================

#[inline]
const fn capped_add(a: u64, b: u64, cap: u64) -> u64 {
    let sum = a.saturating_add(b);
    if sum < cap { sum } else { cap }
}

#[inline]
const fn capped_mul(a: u64, b: u64, cap: u64) -> u64 {
    let prod = a.saturating_mul(b);
    if prod < cap { prod } else { cap }
}

impl<T: Ord + Clone> FrozenOrderedSetMultimap<T, T> {
    /// Boolean transitive closure `R^+ = R ∪ R^2 ∪ R^3 ∪ ...`
    /// (`[CLOSURE-STABLE]` admission case 1).
    ///
    /// Computes the least fixed point over the 0-stable Boolean semiring via
    /// semi-naive delta propagation. Always terminates on cyclic and acyclic
    /// finite relations.
    #[must_use]
    pub fn transitive_closure(&self) -> Self {
        if self.is_empty() {
            return Self::default();
        }
        let mut total: BTreeMap<T, BTreeSet<T>> = BTreeMap::new();
        let mut delta: Vec<(T, Vec<T>)> = Vec::with_capacity(self.distinct_keys_len());
        for (k, fiber) in self {
            let set: BTreeSet<T> = fiber.iter().cloned().collect();
            let step: Vec<T> = fiber.to_vec();
            total.insert(k.clone(), set);
            delta.push((k.clone(), step));
        }

        loop {
            let mut next_delta: Vec<(T, Vec<T>)> = Vec::new();
            for (k, mid_vals) in &delta {
                let Some(total_fiber) = total.get_mut(k) else {
                    continue;
                };
                let mut added = Vec::new();
                for m in mid_vals {
                    for w in self.get_values(m) {
                        if !total_fiber.contains(w) {
                            total_fiber.insert(w.clone());
                            added.push(w.clone());
                        }
                    }
                }
                if !added.is_empty() {
                    next_delta.push((k.clone(), added));
                }
            }
            if next_delta.is_empty() {
                break;
            }
            delta = next_delta;
        }

        total
            .into_iter()
            .flat_map(|(k, vals)| vals.into_iter().map(move |v| (k.clone(), v)))
            .collect()
    }
}

impl<T: Ord + Clone> FrozenOrderedBagMultimap<T, T> {
    /// Exact natural-number weighted transitive closure `R^+ = Σ_{n>=1} R^n`
    /// on acyclic support graphs (`[CLOSURE-STABLE]` admission case 2).
    ///
    /// Uses iterative cycle detection followed by a single reverse-topological
    /// pass (no call-stack recursion).
    ///
    /// # Errors
    /// * [`ClosureError::Cycle`] with a vertex witness if the support graph
    ///   contains any directed cycle (including self-loops).
    /// * [`ClosureError::Overflow`] if any path-multiplicity product or sum
    ///   exceeds `u64::MAX`.
    pub fn try_closure_acyclic(&self) -> Result<Self, ClosureError<T>> {
        let n = self.keys.len();
        if n == 0 {
            return Ok(Self::default());
        }

        // Iterative 3-color DFS over out-degree >= 1 vertices (`0..n`).
        // Vertices absent from `self.keys` have out-degree 0 and cannot lie on
        // any directed cycle.
        let mut state = vec![0_u8; n];
        let mut topo_postorder = Vec::with_capacity(n);
        let mut stack: Vec<(usize, usize)> = Vec::new();

        for start in 0..n {
            if state[start] != 0 {
                continue;
            }
            state[start] = 1;
            stack.push((start, 0));
            while let Some((u, edge_idx)) = stack.last_mut() {
                let u_idx = *u;
                let (vals, _) = self.fiber_slices(u_idx);
                if *edge_idx < vals.len() {
                    let target = &vals[*edge_idx];
                    *edge_idx += 1;
                    if let Some(v_idx) = self.find_group(target) {
                        if state[v_idx] == 1 {
                            return Err(ClosureError::Cycle {
                                witness: self.keys[v_idx].clone(),
                            });
                        }
                        if state[v_idx] == 0 {
                            state[v_idx] = 1;
                            stack.push((v_idx, 0));
                        }
                    }
                } else {
                    state[u_idx] = 2;
                    topo_postorder.push(u_idx);
                    stack.pop();
                }
            }
        }

        self.acyclic_dp(&topo_postorder)
    }

    fn acyclic_dp(&self, topo_postorder: &[usize]) -> Result<Self, ClosureError<T>> {
        let n = self.keys.len();
        // Reverse-topological DP: R^+(u, w) = R(u, w) + Σ_v R(u, v) * R^+(v, w).
        let mut dp: Vec<Option<BTreeMap<T, u64>>> = vec![None; n];
        for &u in topo_postorder {
            let (vals, cnts) = self.fiber_slices(u);
            let mut acc: BTreeMap<T, u64> = BTreeMap::new();
            for (v, &r_uv) in vals.iter().zip(cnts) {
                acc.insert(v.clone(), r_uv);
            }
            for (v, &r_uv) in vals.iter().zip(cnts) {
                if let Some(v_idx) = self.find_group(v) {
                    let v_closure = dp[v_idx]
                        .as_ref()
                        .expect("topological postorder computes targets first");
                    for (w, &r_vw) in v_closure {
                        let prod = r_uv.checked_mul(r_vw).ok_or(ClosureError::Overflow)?;
                        if let Some(slot) = acc.get_mut(w) {
                            *slot = slot.checked_add(prod).ok_or(ClosureError::Overflow)?;
                        } else {
                            acc.insert(w.clone(), prod);
                        }
                    }
                }
            }
            dp[u] = Some(acc);
        }

        let mut keys = Vec::with_capacity(n);
        let mut offsets = Vec::with_capacity(n + 1);
        offsets.push(0);
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total = 0_u128;

        for (u, fiber_opt) in dp.into_iter().enumerate() {
            let fiber = fiber_opt.expect("every vertex visited");
            keys.push(self.keys[u].clone());
            for (w, c) in fiber {
                values.push(w);
                counts.push(c);
                total += u128::from(c);
            }
            offsets.push(values.len());
        }

        Ok(Self::from_parts(keys, offsets, values, counts, total))
    }

    /// Budget-checked natural-number weighted closure
    /// (`[CLOSURE-STABLE]` admission case 3).
    ///
    /// Runs up to `max_rounds` weighted composition rounds (`delta_{r+1} =
    /// delta_r ∘ R`, `acc_{r+1} = acc_r + delta_{r+1}`), returning `Ok(acc)` as
    /// soon as a round yields an empty delta. An empty relation is already at
    /// its fixed point and returns `Ok(empty)` even for `max_rounds == 0`.
    ///
    /// # Errors
    /// * [`ClosureStop::Overflow`] if any multiplicity product or sum exceeds
    ///   `u64::MAX`.
    /// * [`ClosureStop::RoundLimit`] if `max_rounds` rounds complete without
    ///   reaching an empty delta.
    ///
    /// Neither stop outcome is a negative membership answer.
    pub fn try_closure_checked(&self, max_rounds: u32) -> Result<Self, ClosureStop> {
        if self.is_empty() {
            return Ok(Self::default());
        }
        if max_rounds == 0 {
            return Err(ClosureStop::RoundLimit);
        }
        let mut acc = self.clone();
        let mut delta = self.clone();
        for _ in 0..max_rounds {
            let next = delta.try_compose(self).map_err(|_| ClosureStop::Overflow)?;
            if next.is_empty() {
                return Ok(acc);
            }
            acc = acc.try_sum(&next).map_err(|_| ClosureStop::Overflow)?;
            delta = next;
        }
        Err(ClosureStop::RoundLimit)
    }

    /// Saturated weighted transitive closure over the `min(cap, ·)` semiring
    /// (`[CLOSURE-STABLE]`).
    ///
    /// Every entry in the result equals `min(cap, Σ_{n>=1} R^n(u, w))`. An
    /// entry equal to `cap` means "at least `cap` weighted paths" (including
    /// infinitely many paths through a directed cycle). Always terminates for
    /// any `cap: u64` — including `u64::MAX` on cyclic graphs — via Kleene's
    /// closed-semiring elimination. `cap == 0` yields the empty multimap;
    /// `cap == 1` agrees with Boolean [`FrozenOrderedSetMultimap::transitive_closure`].
    #[must_use]
    pub fn closure_capped(&self, cap: u64) -> Self {
        let n = self.keys.len();
        if n == 0 || cap == 0 {
            return Self::default();
        }

        let mut rows: Vec<BTreeMap<T, u64>> = (0..n)
            .map(|u| {
                let (vals, cnts) = self.fiber_slices(u);
                vals.iter()
                    .zip(cnts)
                    .map(|(v, &c)| (v.clone(), c.min(cap)))
                    .collect()
            })
            .collect();

        for k in 0..n {
            let k_key = &self.keys[k];
            let loop_k = rows[k].get(k_key).copied().unwrap_or(0);
            let star_k = if loop_k == 0 { 1 } else { cap };
            let row_k: Vec<(T, u64)> = rows[k].iter().map(|(w, &c)| (w.clone(), c)).collect();

            for row_u in &mut rows {
                let Some(&w_uk) = row_u.get(k_key) else {
                    continue;
                };
                let prefix = capped_mul(w_uk, star_k, cap);
                for (w_key, w_kw) in &row_k {
                    let contrib = capped_mul(prefix, *w_kw, cap);
                    if let Some(slot) = row_u.get_mut(w_key) {
                        *slot = capped_add(*slot, contrib, cap);
                    } else {
                        row_u.insert(w_key.clone(), contrib);
                    }
                }
            }
        }

        let mut keys = Vec::with_capacity(n);
        let mut offsets = Vec::with_capacity(n + 1);
        offsets.push(0);
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total = 0_u128;

        for (u, row) in rows.into_iter().enumerate() {
            keys.push(self.keys[u].clone());
            for (w, c) in row {
                values.push(w);
                counts.push(c);
                total += u128::from(c);
            }
            offsets.push(values.len());
        }

        Self::from_parts(keys, offsets, values, counts, total)
    }
}

// ===========================================================================
// Hash bag-fiber multimaps (`std`)
// ===========================================================================

#[cfg(feature = "std")]
struct RefBuildHasher<'a, S>(&'a S);

#[cfg(feature = "std")]
impl<S: BuildHasher> BuildHasher for RefBuildHasher<'_, S> {
    type Hasher = S::Hasher;

    fn build_hasher(&self) -> Self::Hasher {
        self.0.build_hasher()
    }
}

/// `(key, fiber)` pairs of a [`FrozenHashBagMultimap`], in unspecified key
/// order. Each fiber yields `(value, multiplicity)` in ascending `V: Ord`
/// order.
#[cfg(feature = "std")]
pub struct HashBagMultimapIter<'a, K, V> {
    index: hash_map::Iter<'a, K, (usize, usize)>,
    values: &'a [V],
    counts: &'a [u64],
}

#[cfg(feature = "std")]
impl<K, V> Clone for HashBagMultimapIter<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            index: self.index.clone(),
            values: self.values,
            counts: self.counts,
        }
    }
}

#[cfg(feature = "std")]
impl<K, V> fmt::Debug for HashBagMultimapIter<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HashBagMultimapIter")
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "std")]
impl<'a, K, V> Iterator for HashBagMultimapIter<'a, K, V> {
    type Item = (&'a K, BagFibers<'a, V>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (k, &(start, len)) = self.index.next()?;
        Some((
            k,
            BagFibers::new(
                &self.values[start..start + len],
                &self.counts[start..start + len],
            ),
        ))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.index.size_hint()
    }
}

#[cfg(feature = "std")]
impl<K, V> ExactSizeIterator for HashBagMultimapIter<'_, K, V> {}
#[cfg(feature = "std")]
impl<K, V> FusedIterator for HashBagMultimapIter<'_, K, V> {}

/// `(key, fiber)` pairs of a [`MutableHashBagMultimap`], in unspecified key
/// order.
#[cfg(feature = "std")]
pub struct MutableHashBagMultimapIter<'a, K, V> {
    index: hash_map::Iter<'a, K, (usize, usize)>,
    slots: &'a [BTreeMap<V, u64>],
}

#[cfg(feature = "std")]
impl<K, V> Clone for MutableHashBagMultimapIter<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            index: self.index.clone(),
            slots: self.slots,
        }
    }
}

#[cfg(feature = "std")]
impl<K, V> fmt::Debug for MutableHashBagMultimapIter<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MutableHashBagMultimapIter")
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "std")]
impl<'a, K, V> Iterator for MutableHashBagMultimapIter<'a, K, V> {
    type Item = (&'a K, MutableBagFiber<'a, V>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (k, &(slot, _)) = self.index.next()?;
        Some((
            k,
            MutableBagFiber {
                inner: Some(self.slots[slot].iter()),
            },
        ))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.index.size_hint()
    }
}

#[cfg(feature = "std")]
impl<K, V> ExactSizeIterator for MutableHashBagMultimapIter<'_, K, V> {}
#[cfg(feature = "std")]
impl<K, V> FusedIterator for MutableHashBagMultimapIter<'_, K, V> {}

/// Frozen hash bag-fiber multimap: hash-indexed keys mapping to CSR ascending
/// `(value, multiplicity)` fibers.
///
/// The [module contract](self) applies. Key traversal order is unspecified;
/// each fiber is strictly ascending by `V: Ord`. [`MultimapSliceRef`] exposes
/// each key's distinct value slice without allocation (dropping
/// multiplicities).
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenHashBagMultimap;
///
/// let m: FrozenHashBagMultimap<&str, i32> =
///     FrozenHashBagMultimap::try_from_counts(vec![("a", 2, 3), ("a", 1, 2), ("a", 2, 1)]).unwrap();
/// assert_eq!(m.count("a", &2), 4);
/// assert_eq!(m.get_values("a"), &[1, 2]);
/// assert_eq!(m.total_occurrences_wide(), 6);
/// ```
#[cfg(feature = "std")]
#[derive(Clone)]
pub struct FrozenHashBagMultimap<K, V, S = RandomState> {
    index: HashMap<K, (usize, usize), S>,
    values: Box<[V]>,
    counts: Box<[u64]>,
    total_occurrences: u128,
}

#[cfg(feature = "std")]
impl<K, V, S: Default> Default for FrozenHashBagMultimap<K, V, S> {
    fn default() -> Self {
        Self {
            index: HashMap::default(),
            values: Box::new([]),
            counts: Box::new([]),
            total_occurrences: 0,
        }
    }
}

#[cfg(feature = "std")]
impl<K, V, S> FrozenHashBagMultimap<K, V, S> {
    /// Number of keys with nonempty fibers.
    #[inline]
    pub fn distinct_keys_len(&self) -> usize {
        self.index.len()
    }

    /// Number of distinct `(key, value)` pairs with nonzero multiplicity.
    #[inline]
    pub fn distinct_pairs_len(&self) -> usize {
        self.values.len()
    }

    /// Exact sum of all multiplicities across every fiber as `u128`.
    #[inline]
    pub fn total_occurrences_wide(&self) -> u128 {
        self.total_occurrences
    }

    /// Exact sum of all multiplicities as `u64`.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the global total exceeds `u64::MAX`.
    #[inline]
    pub fn try_total_occurrences(&self) -> Result<u64, BagCountOverflow> {
        u64::try_from(self.total_occurrences).map_err(|_| BagCountOverflow)
    }

    /// `true` when no key is present.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// The hasher.
    #[inline]
    pub fn hasher(&self) -> &S {
        self.index.hasher()
    }

    /// `(key, fiber)` pairs in unspecified key order. No fiber is empty.
    #[inline]
    pub fn iter(&self) -> HashBagMultimapIter<'_, K, V> {
        HashBagMultimapIter {
            index: self.index.iter(),
            values: &self.values,
            counts: &self.counts,
        }
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord, S: BuildHasher> FrozenHashBagMultimap<K, V, S> {
    /// Build from `(key, value, count)` triples with an explicit hashing
    /// policy. Preserves `input` unchanged with zero drops on
    /// [`BagCountOverflow`].
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any `(key, value)` pair's summed multiplicity
    /// exceeds `u64::MAX`.
    pub fn try_from_counts_with_hasher(
        input: Vec<(K, V, u64)>,
        hasher: S,
    ) -> Result<Self, RejectedCounts<K, V>> {
        MutableHashBagMultimap::try_from_counts_with_hasher(input, hasher)
            .map(MutableHashBagMultimap::freeze)
    }

    /// Build from `(key, value, count)` triples with the default hasher.
    ///
    /// # Errors
    /// As [`try_from_counts_with_hasher`](Self::try_from_counts_with_hasher).
    pub fn try_from_counts(input: Vec<(K, V, u64)>) -> Result<Self, RejectedCounts<K, V>>
    where
        S: Default,
    {
        Self::try_from_counts_with_hasher(input, S::default())
    }

    /// Distinct values stored under `key` (strictly ascending support slice);
    /// empty when absent. Zero allocation; drops multiplicities.
    #[inline]
    pub fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        match self.index.get(key) {
            Some(&(start, len)) => &self.values[start..start + len],
            None => &[],
        }
    }

    #[inline]
    fn get_slices<Q>(&self, key: &Q) -> (&[V], &[u64])
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        match self.index.get(key) {
            Some(&(start, len)) => (
                &self.values[start..start + len],
                &self.counts[start..start + len],
            ),
            None => (&[], &[]),
        }
    }

    /// `true` if `key` has a nonempty fiber.
    #[inline]
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.index.contains_key(key)
    }

    /// Multiplicity of `(key, value)`; `0` when absent.
    #[inline]
    pub fn count<Q, R>(&self, key: &Q, value: &R) -> u64
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        let (vals, cnts) = self.get_slices(key);
        match vals.binary_search_by(|held| held.borrow().cmp(value)) {
            Ok(idx) => cnts[idx],
            Err(_) => 0,
        }
    }

    /// `true` if `(key, value)` has a nonzero multiplicity.
    #[inline]
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.count(key, value) != 0
    }

    /// Ascending `(value, multiplicity)` pairs for `key`; empty if absent.
    #[inline]
    pub fn fiber<Q>(&self, key: &Q) -> BagFibers<'_, V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (vals, cnts) = self.get_slices(key);
        BagFibers::new(vals, cnts)
    }

    /// Back to the paired mutable family without cloning or rehashing keys,
    /// preserving the table and its hasher.
    #[must_use]
    pub fn thaw(mut self) -> MutableHashBagMultimap<K, V, S> {
        let distinct_pairs = self.values.len();
        let total_occurrences = self.total_occurrences;
        let groups = self.index.len();
        if groups == 0 {
            return MutableHashBagMultimap {
                index: self.index,
                slots: Vec::new(),
                free: Vec::new(),
                distinct_pairs: 0,
                total_occurrences: 0,
            };
        }
        let mut slots: Vec<BTreeMap<V, u64>> = Vec::with_capacity(groups);
        let mut val_iter = self.values.into_vec().into_iter();
        let mut cnt_iter = self.counts.into_vec().into_iter();
        let mut cursor = 0_usize;
        let mut out_of_order: Vec<(usize, usize, usize)> = Vec::new();
        for (slot, span) in self.index.values_mut().enumerate() {
            let (start, len) = *span;
            *span = (slot, 0);
            if out_of_order.is_empty() && start == cursor {
                let fiber: BTreeMap<V, u64> = val_iter
                    .by_ref()
                    .take(len)
                    .zip(cnt_iter.by_ref().take(len))
                    .collect();
                slots.push(fiber);
                cursor += len;
            } else {
                out_of_order.push((start, len, slot));
                slots.push(BTreeMap::new());
            }
        }
        if !out_of_order.is_empty() {
            out_of_order.sort_unstable_by_key(|&(start, _, _)| start);
            for (start, len, slot) in out_of_order {
                debug_assert_eq!(start, cursor);
                slots[slot] = val_iter
                    .by_ref()
                    .take(len)
                    .zip(cnt_iter.by_ref().take(len))
                    .collect();
                cursor += len;
            }
        }
        MutableHashBagMultimap {
            index: self.index,
            slots,
            free: Vec::new(),
            distinct_pairs,
            total_occurrences,
        }
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash + Clone, V: Ord + Clone, S: BuildHasher + Clone> FrozenHashBagMultimap<K, V, S> {
    fn combine_with<S2: BuildHasher>(
        &self,
        other: &FrozenHashBagMultimap<K, V, S2>,
        op: BagOp,
    ) -> Result<Self, BagCountOverflow> {
        let mut index = HashMap::with_hasher(self.hasher().clone());
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total = 0_u128;

        for (key, &(start, len)) in &self.index {
            let left_slices = (
                &self.values[start..start + len],
                &self.counts[start..start + len],
            );
            let right_slices = other.get_slices(key);
            let out_start = values.len();
            combine_fibers(
                left_slices,
                right_slices,
                op,
                &mut values,
                &mut counts,
                &mut total,
            )?;
            let out_len = values.len() - out_start;
            if out_len > 0 {
                index.insert(key.clone(), (out_start, out_len));
            }
        }

        if op.keeps_right_only() {
            for (key, &(start, len)) in &other.index {
                if self.index.contains_key(key) {
                    continue;
                }
                let right_slices = (
                    &other.values[start..start + len],
                    &other.counts[start..start + len],
                );
                let out_start = values.len();
                combine_fibers(
                    (&[], &[]),
                    right_slices,
                    op,
                    &mut values,
                    &mut counts,
                    &mut total,
                )?;
                let out_len = values.len() - out_start;
                if out_len > 0 {
                    index.insert(key.clone(), (out_start, out_len));
                }
            }
        }

        index.shrink_to_fit();
        Ok(Self {
            index,
            values: values.into_boxed_slice(),
            counts: counts.into_boxed_slice(),
            total_occurrences: total,
        })
    }

    fn combine_infallible<S2: BuildHasher>(
        &self,
        other: &FrozenHashBagMultimap<K, V, S2>,
        op: BagOp,
    ) -> Self {
        self.combine_with(other, op)
            .expect("non-sum bag operation never overflows u64 per-pair")
    }

    /// Pointwise sum keeping this multimap's hasher and left representatives.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any pair multiplicity exceeds `u64::MAX`.
    pub fn try_sum<S2: BuildHasher>(
        &self,
        other: &FrozenHashBagMultimap<K, V, S2>,
    ) -> Result<Self, BagCountOverflow> {
        self.combine_with(other, BagOp::Sum)
    }

    /// Pointwise maximum keeping this multimap's hasher and left
    /// representatives.
    #[must_use]
    pub fn max_union<S2: BuildHasher>(&self, other: &FrozenHashBagMultimap<K, V, S2>) -> Self {
        self.combine_infallible(other, BagOp::MaxUnion)
    }

    /// Pointwise minimum keeping this multimap's hasher and left
    /// representatives. Empty fibers are omitted (`[MM-SUPPORT]`).
    #[must_use]
    pub fn intersection<S2: BuildHasher>(&self, other: &FrozenHashBagMultimap<K, V, S2>) -> Self {
        self.combine_infallible(other, BagOp::Intersection)
    }

    /// Pointwise truncated subtraction (`[BAG-MONUS]`). Zero pairs and empty
    /// fibers are omitted (`[MM-SUPPORT]`).
    #[must_use]
    pub fn difference<S2: BuildHasher>(&self, other: &FrozenHashBagMultimap<K, V, S2>) -> Self {
        self.combine_infallible(other, BagOp::Difference)
    }

    /// Pointwise absolute difference. Zero pairs and empty fibers are omitted.
    #[must_use]
    pub fn absolute_difference<S2: BuildHasher>(
        &self,
        other: &FrozenHashBagMultimap<K, V, S2>,
    ) -> Self {
        self.combine_infallible(other, BagOp::AbsoluteDifference)
    }

    /// Weighted relational composition (`[BAGREL-COMP]`):
    /// `(other ∘ self)(k, w) = Σ_v self(k, v) * other(v, w)`.
    ///
    /// Keeps this multimap's hasher, left key representatives, and the first
    /// `W` representative reached in ascending `(v, w)` traversal order.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any product or accumulated sum exceeds
    /// `u64::MAX`.
    pub fn try_compose<W: Ord + Clone, S2: BuildHasher>(
        &self,
        other: &FrozenHashBagMultimap<V, W, S2>,
    ) -> Result<FrozenHashBagMultimap<K, W, S>, BagCountOverflow>
    where
        V: Eq + Hash,
    {
        let mut index = HashMap::with_hasher(self.hasher().clone());
        let mut values = Vec::new();
        let mut counts = Vec::new();
        let mut total = 0_u128;

        for (k, &(start, len)) in &self.index {
            let mid_vals = &self.values[start..start + len];
            let mid_cnts = &self.counts[start..start + len];
            let mut acc: BTreeMap<&W, u64> = BTreeMap::new();
            for (v, &r_cnt) in mid_vals.iter().zip(mid_cnts) {
                for (w, s_cnt) in other.fiber(v) {
                    let prod = r_cnt.checked_mul(s_cnt).ok_or(BagCountOverflow)?;
                    if let Some(slot) = acc.get_mut(w) {
                        *slot = slot.checked_add(prod).ok_or(BagCountOverflow)?;
                    } else {
                        acc.insert(w, prod);
                    }
                }
            }
            if !acc.is_empty() {
                let out_start = values.len();
                for (w, c) in acc {
                    values.push(w.clone());
                    counts.push(c);
                    total += u128::from(c);
                }
                index.insert(k.clone(), (out_start, values.len() - out_start));
            }
        }

        index.shrink_to_fit();
        Ok(FrozenHashBagMultimap {
            index,
            values: values.into_boxed_slice(),
            counts: counts.into_boxed_slice(),
            total_occurrences: total,
        })
    }

    /// Support projection: forgets multiplicities and returns the underlying
    /// Boolean hash set-fiber multimap with the same hasher.
    #[must_use]
    pub fn support(&self) -> FrozenHashSetMultimap<K, V, S> {
        let mut pairs = Vec::with_capacity(self.values.len());
        for (k, &(start, len)) in &self.index {
            for v in &self.values[start..start + len] {
                pairs.push((k.clone(), v.clone()));
            }
        }
        FrozenHashSetMultimap::from_iter_with_hasher(pairs, self.hasher().clone())
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord, S: BuildHasher + Default> FromIterator<(K, V)>
    for FrozenHashBagMultimap<K, V, S>
{
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        iter.into_iter()
            .collect::<MutableHashBagMultimap<K, V, S>>()
            .freeze()
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord + PartialEq, S: BuildHasher> PartialEq
    for FrozenHashBagMultimap<K, V, S>
{
    fn eq(&self, other: &Self) -> bool {
        if self.index.len() != other.index.len()
            || self.values.len() != other.values.len()
            || self.total_occurrences != other.total_occurrences
        {
            return false;
        }
        for (k, &(start, len)) in &self.index {
            let (ov, oc) = other.get_slices(k);
            if ov != &self.values[start..start + len] || oc != &self.counts[start..start + len] {
                return false;
            }
        }
        true
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord, S: BuildHasher> Eq for FrozenHashBagMultimap<K, V, S> {}

#[cfg(feature = "std")]
impl<K: fmt::Debug, V: fmt::Debug, S> fmt::Debug for FrozenHashBagMultimap<K, V, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct FiberDebug<'a, V>(&'a [V], &'a [u64]);
        impl<V: fmt::Debug> fmt::Debug for FiberDebug<'_, V> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map()
                    .entries(self.0.iter().zip(self.1.iter().copied()))
                    .finish()
            }
        }
        let mut map = f.debug_map();
        for (k, &(start, len)) in &self.index {
            map.entry(
                k,
                &FiberDebug(
                    &self.values[start..start + len],
                    &self.counts[start..start + len],
                ),
            );
        }
        map.finish()
    }
}

#[cfg(feature = "std")]
impl<'a, K, V, S> IntoIterator for &'a FrozenHashBagMultimap<K, V, S> {
    type Item = (&'a K, BagFibers<'a, V>);
    type IntoIter = HashBagMultimapIter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Support-relation read capability: exposes each key's distinct value slice
/// (`&[V]`) without allocation. Multiplicities are dropped.
#[cfg(feature = "std")]
impl<K, V, S, Q> MultimapSliceRef<Q> for FrozenHashBagMultimap<K, V, S>
where
    K: Eq + Hash + Borrow<Q>,
    V: Ord,
    Q: Hash + Eq + ?Sized,
    S: BuildHasher,
{
    type Value = V;

    #[inline]
    fn get_values(&self, query: &Q) -> &[V] {
        Self::get_values(self, query)
    }
}

#[cfg(feature = "std")]
impl<K, V, S, Q> BatchMultimapSliceRef<Q> for FrozenHashBagMultimap<K, V, S>
where
    K: Eq + Hash + Borrow<Q>,
    V: Ord,
    Q: Hash + Eq + ?Sized,
    S: BuildHasher,
{
}

#[cfg(feature = "std")]
impl<K, V, S> sealed::SnapshotValue for FrozenHashBagMultimap<K, V, S> {}
#[cfg(feature = "std")]
impl<K, V, S> SnapshotValue for FrozenHashBagMultimap<K, V, S> {}

// ===========================================================================
// MutableHashBagMultimap (`std`)
// ===========================================================================

/// Mutable hash bag-fiber multimap.
///
/// The [module contract](self) applies. [`freeze`](Self::freeze) creates its
/// sole frozen partner, [`FrozenHashBagMultimap`], preserving the table and
/// hasher without rehashing keys.
#[cfg(feature = "std")]
#[derive(Clone)]
pub struct MutableHashBagMultimap<K, V, S = RandomState> {
    index: HashMap<K, (usize, usize), S>,
    slots: Vec<BTreeMap<V, u64>>,
    free: Vec<usize>,
    distinct_pairs: usize,
    total_occurrences: u128,
}

#[cfg(feature = "std")]
impl<K, V> MutableHashBagMultimap<K, V, RandomState> {
    /// Empty multimap with std's randomized hasher.
    pub fn new() -> Self {
        Self::with_hasher(RandomState::new())
    }
}

#[cfg(feature = "std")]
impl<K, V, S: Default> Default for MutableHashBagMultimap<K, V, S> {
    fn default() -> Self {
        Self::with_hasher(S::default())
    }
}

#[cfg(feature = "std")]
impl<K, V, S> MutableHashBagMultimap<K, V, S> {
    /// Empty multimap with `hasher`.
    pub fn with_hasher(hasher: S) -> Self {
        Self {
            index: HashMap::with_hasher(hasher),
            slots: Vec::new(),
            free: Vec::new(),
            distinct_pairs: 0,
            total_occurrences: 0,
        }
    }

    /// Number of keys with nonempty fibers.
    #[inline]
    pub fn distinct_keys_len(&self) -> usize {
        self.index.len()
    }

    /// Number of distinct `(key, value)` pairs with nonzero multiplicity.
    #[inline]
    pub fn distinct_pairs_len(&self) -> usize {
        self.distinct_pairs
    }

    /// Exact sum of all multiplicities across every fiber as `u128`.
    #[inline]
    pub fn total_occurrences_wide(&self) -> u128 {
        self.total_occurrences
    }

    /// Exact sum of all multiplicities as `u64`.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the global total exceeds `u64::MAX`.
    #[inline]
    pub fn try_total_occurrences(&self) -> Result<u64, BagCountOverflow> {
        u64::try_from(self.total_occurrences).map_err(|_| BagCountOverflow)
    }

    /// `true` when no key is present.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// The hasher.
    #[inline]
    pub fn hasher(&self) -> &S {
        self.index.hasher()
    }

    /// Remove every key and value, clearing counters before drops run.
    pub fn clear(&mut self) {
        let mut slots = core::mem::take(&mut self.slots);
        self.free.clear();
        self.distinct_pairs = 0;
        self.total_occurrences = 0;
        self.index.clear();
        slots.clear();
        self.slots = slots;
    }

    /// `(key, fiber)` pairs in unspecified key order. No fiber is empty.
    #[inline]
    pub fn iter(&self) -> MutableHashBagMultimapIter<'_, K, V> {
        MutableHashBagMultimapIter {
            index: self.index.iter(),
            slots: &self.slots,
        }
    }

    /// Freeze into [`FrozenHashBagMultimap`] without cloning or rehashing
    /// keys, preserving the table and its hasher.
    #[must_use]
    pub fn freeze(mut self) -> FrozenHashBagMultimap<K, V, S> {
        let mut values = Vec::with_capacity(self.distinct_pairs);
        let mut counts = Vec::with_capacity(self.distinct_pairs);
        for span in self.index.values_mut() {
            let slot = span.0;
            let start = values.len();
            let fiber = core::mem::take(&mut self.slots[slot]);
            for (v, c) in fiber {
                values.push(v);
                counts.push(c);
            }
            *span = (start, values.len() - start);
        }
        FrozenHashBagMultimap {
            index: self.index,
            values: values.into_boxed_slice(),
            counts: counts.into_boxed_slice(),
            total_occurrences: self.total_occurrences,
        }
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord, S: BuildHasher> MutableHashBagMultimap<K, V, S> {
    /// Build from `(key, value, count)` triples with an explicit hasher.
    /// Preserves `input` intact with zero drops on [`BagCountOverflow`].
    ///
    /// # Errors
    /// [`BagCountOverflow`] if any `(key, value)` pair's summed multiplicity
    /// exceeds `u64::MAX`.
    pub fn try_from_counts_with_hasher(
        input: Vec<(K, V, u64)>,
        hasher: S,
    ) -> Result<Self, RejectedCounts<K, V>> {
        let mut has_zero = false;
        {
            let mut check: HashMap<&K, BTreeMap<&V, u64>, RefBuildHasher<'_, S>> =
                HashMap::with_hasher(RefBuildHasher(&hasher));
            for (k, v, c) in &input {
                has_zero |= *c == 0;
                let fiber = check.entry(k).or_default();
                let slot = fiber.entry(v).or_insert(0);
                let Some(next) = slot.checked_add(*c) else {
                    drop(check);
                    return Err(rejected(input, BagCountOverflow));
                };
                *slot = next;
            }
        }

        let mut index: HashMap<K, (usize, usize), S> = HashMap::with_hasher(hasher);
        let mut slots: Vec<BTreeMap<V, u64>> = Vec::new();
        for (k, v, c) in input {
            let slot = match index.entry(k) {
                hash_map::Entry::Occupied(entry) => entry.get().0,
                hash_map::Entry::Vacant(entry) => {
                    let s = slots.len();
                    slots.push(BTreeMap::new());
                    entry.insert((s, 0));
                    s
                }
            };
            *slots[slot].entry(v).or_insert(0) += c;
        }
        let mut free = Vec::new();
        if has_zero {
            for fiber in &mut slots {
                fiber.retain(|_, c| *c != 0);
            }
            index.retain(|_, &mut (slot, _)| {
                if slots[slot].is_empty() {
                    free.push(slot);
                    false
                } else {
                    true
                }
            });
        }
        let mut distinct_pairs = 0_usize;
        let mut total_occurrences = 0_u128;
        for &(slot, _) in index.values() {
            distinct_pairs += slots[slot].len();
            for &c in slots[slot].values() {
                total_occurrences += u128::from(c);
            }
        }
        Ok(Self {
            index,
            slots,
            free,
            distinct_pairs,
            total_occurrences,
        })
    }

    /// Build from `(key, value, count)` triples with the default hasher.
    ///
    /// # Errors
    /// As [`try_from_counts_with_hasher`](Self::try_from_counts_with_hasher).
    pub fn try_from_counts(input: Vec<(K, V, u64)>) -> Result<Self, RejectedCounts<K, V>>
    where
        S: Default,
    {
        Self::try_from_counts_with_hasher(input, S::default())
    }

    /// Add `count` occurrences of `(key, value)` and return the new
    /// multiplicity. Retains existing key and value representatives. Adding
    /// `0` changes nothing.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the pair's multiplicity would exceed
    /// `u64::MAX`. Returns `(key, value)` intact and leaves the multimap
    /// unchanged.
    pub fn try_add(
        &mut self,
        key: K,
        value: V,
        count: u64,
    ) -> Result<u64, Rejected<(K, V), BagCountOverflow>> {
        if count == 0 {
            return Ok(self.count(&key, &value));
        }
        if let Some(&(slot, _)) = self.index.get(&key)
            && let Some(&existing) = self.slots[slot].get(&value)
            && existing.checked_add(count).is_none()
        {
            return Err(rejected((key, value), BagCountOverflow));
        }
        let slot = match self.index.entry(key) {
            hash_map::Entry::Occupied(entry) => entry.get().0,
            hash_map::Entry::Vacant(entry) => {
                let s = self.free.pop().unwrap_or_else(|| {
                    self.slots.push(BTreeMap::new());
                    self.slots.len() - 1
                });
                entry.insert((s, 0));
                s
            }
        };
        let new_count = match self.slots[slot].entry(value) {
            btree_map::Entry::Occupied(mut entry) => {
                let updated = *entry.get() + count;
                *entry.get_mut() = updated;
                updated
            }
            btree_map::Entry::Vacant(entry) => {
                entry.insert(count);
                self.distinct_pairs += 1;
                count
            }
        };
        self.total_occurrences += u128::from(count);
        Ok(new_count)
    }

    /// Add `1` occurrence of `(key, value)` and return the new multiplicity.
    ///
    /// # Errors
    /// As [`try_add`](Self::try_add).
    pub fn try_insert(
        &mut self,
        key: K,
        value: V,
    ) -> Result<u64, Rejected<(K, V), BagCountOverflow>> {
        self.try_add(key, value, 1)
    }

    /// Subtract up to `count` occurrences of `(key, value)` and return the
    /// number removed. Removes `value` at zero and removes `key` when its
    /// fiber becomes empty (`[MM-SUPPORT]`).
    pub fn remove<Q, R>(&mut self, key: &Q, value: &R, count: u64) -> u64
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        if count == 0 {
            return 0;
        }
        let Some(&(slot, _)) = self.index.get(key) else {
            return 0;
        };
        let Some(&held) = self.slots[slot].get(value) else {
            return 0;
        };
        if count < held {
            if let Some(c) = self.slots[slot].get_mut(value) {
                *c -= count;
            }
            self.total_occurrences -= u128::from(count);
            return count;
        }
        self.remove_all(key, value)
    }

    /// Remove every occurrence of `(key, value)` and return its former
    /// multiplicity (`0` if absent). Removes `key` if its fiber becomes empty.
    pub fn remove_all<Q, R>(&mut self, key: &Q, value: &R) -> u64
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        let Some(&(slot, _)) = self.index.get(key) else {
            return 0;
        };
        let Some((detached_v, removed)) = self.slots[slot].remove_entry(value) else {
            return 0;
        };
        let fiber_now_empty = self.slots[slot].is_empty();
        self.distinct_pairs -= 1;
        self.total_occurrences -= u128::from(removed);
        let detached_k = if fiber_now_empty {
            self.free.push(slot);
            self.index.remove_entry(key)
        } else {
            None
        };
        drop(detached_v);
        drop(detached_k);
        removed
    }

    /// Remove `key` and return its ascending `(value, multiplicity)` fiber.
    pub fn remove_key<Q>(&mut self, key: &Q) -> Option<Vec<(V, u64)>>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (detached_k, (slot, _)) = self.index.remove_entry(key)?;
        let fiber = core::mem::take(&mut self.slots[slot]);
        self.free.push(slot);
        let fiber_occ: u128 = fiber.values().map(|&c| u128::from(c)).sum();
        self.distinct_pairs -= fiber.len();
        self.total_occurrences -= fiber_occ;
        drop(detached_k);
        Some(fiber.into_iter().collect())
    }

    /// Multiplicity of `(key, value)`; `0` when absent.
    pub fn count<Q, R>(&self, key: &Q, value: &R) -> u64
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.index
            .get(key)
            .and_then(|&(slot, _)| self.slots[slot].get(value))
            .copied()
            .unwrap_or(0)
    }

    /// `true` if `key` has a nonempty fiber.
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.index.contains_key(key)
    }

    /// `true` if `(key, value)` has a nonzero multiplicity.
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.count(key, value) != 0
    }

    /// Ascending `(value, multiplicity)` pairs for `key`; empty if absent.
    pub fn fiber<Q>(&self, key: &Q) -> MutableBagFiber<'_, V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        MutableBagFiber {
            inner: self
                .index
                .get(key)
                .map(|&(slot, _)| self.slots[slot].iter()),
        }
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord, S: BuildHasher + Default> FromIterator<(K, V)>
    for MutableHashBagMultimap<K, V, S>
{
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut map = Self::with_hasher(S::default());
        map.extend(iter);
        map
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Ord, S: BuildHasher> Extend<(K, V)> for MutableHashBagMultimap<K, V, S> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (k, v) in iter {
            assert!(
                self.try_insert(k, v).is_ok(),
                "bag multimap pair count exceeds u64::MAX"
            );
        }
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: PartialEq, S: BuildHasher> PartialEq for MutableHashBagMultimap<K, V, S> {
    fn eq(&self, other: &Self) -> bool {
        if self.index.len() != other.index.len()
            || self.distinct_pairs != other.distinct_pairs
            || self.total_occurrences != other.total_occurrences
        {
            return false;
        }
        for (k, &(slot, _)) in &self.index {
            let Some(&(other_slot, _)) = other.index.get(k) else {
                return false;
            };
            if self.slots[slot] != other.slots[other_slot] {
                return false;
            }
        }
        true
    }
}

#[cfg(feature = "std")]
impl<K: Eq + Hash, V: Eq, S: BuildHasher> Eq for MutableHashBagMultimap<K, V, S> {}

#[cfg(feature = "std")]
impl<K: fmt::Debug, V: fmt::Debug, S> fmt::Debug for MutableHashBagMultimap<K, V, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        for (k, &(slot, _)) in &self.index {
            map.entry(k, &self.slots[slot]);
        }
        map.finish()
    }
}

#[cfg(feature = "std")]
impl<'a, K, V, S> IntoIterator for &'a MutableHashBagMultimap<K, V, S> {
    type Item = (&'a K, MutableBagFiber<'a, V>);
    type IntoIter = MutableHashBagMultimapIter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(feature = "std")]
impl<K, V, S> FreezeWith<Compact> for MutableHashBagMultimap<K, V, S> {
    type Output = FrozenHashBagMultimap<K, V, S>;

    fn freeze_with(self, _: Compact) -> Self::Output {
        self.freeze()
    }
}
