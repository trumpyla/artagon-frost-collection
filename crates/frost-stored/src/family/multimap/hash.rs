//! Hash multimaps: a table from key to fiber index, over one value buffer
//! (frozen) or a slot per fiber (mutable). Freezing and thawing keep the
//! table and its hasher; neither rehashes a key.

use core::borrow::Borrow;
use core::fmt;
use core::hash::{BuildHasher, Hash};
use core::iter::FusedIterator;
use std::boxed::Box;
use std::collections::{HashMap, hash_map};
use std::hash::RandomState;
use std::vec::Vec;

use super::{Csr, compose_groups, sort_dedup_tail};
use crate::SnapshotValue;
use crate::read::{BatchMultimapSliceRef, MultimapSliceRef};
use frost_core::__private::sealed;

/// Contiguous value span inside [`FrozenCore::values`].
#[derive(Clone, Copy)]
struct FiberSpan {
    start: usize,
    len: usize,
}

type GroupedParts<K, V, S> = (HashMap<K, u64, S>, Vec<V>, Box<[FiberSpan]>);

#[inline]
#[allow(
    clippy::cast_possible_truncation,
    reason = "slot and wide-span indices always originate from a live in-memory usize"
)]
const fn index_from_u64(raw: u64) -> usize {
    raw as usize
}

#[inline]
#[allow(
    clippy::cast_possible_truncation,
    reason = "inline spans pack two u32 endpoints into the low and high 32 bits of u64"
)]
const fn unpack_inline(packed: u64) -> FiberSpan {
    FiberSpan {
        start: (packed as u32) as usize,
        len: (packed >> 32) as usize,
    }
}

#[inline]
fn decode_span(packed: u64, wide: &[FiberSpan]) -> FiberSpan {
    if wide.is_empty() {
        unpack_inline(packed)
    } else {
        wide[index_from_u64(packed)]
    }
}

/// Convert `span` into a packed `u64` when both endpoints fit in `inline_limit`.
#[inline]
fn encode_span_with_limit(span: FiberSpan, inline_limit: usize) -> Option<u64> {
    if span.start <= inline_limit && span.len <= inline_limit {
        let start = u32::try_from(span.start).ok()?;
        let len = u32::try_from(span.len).ok()?;
        Some(u64::from(start) | (u64::from(len) << 32))
    } else {
        None
    }
}

/// Small-fiber inline storage for [`MutableCore`]: 1- and 2-element fibers stay
/// inline with zero heap allocation (same 24-byte footprint as `Vec<V>` for
/// `size_of::<V>() <= 8` via `Vec`'s `NonNull` niche).
#[derive(Clone, Default)]
enum SmallFiber<V> {
    #[default]
    Empty,
    One(V),
    Two([V; 2]),
    Many(Vec<V>),
}

impl<V> SmallFiber<V> {
    #[inline]
    fn as_slice(&self) -> &[V] {
        match self {
            Self::Empty => &[],
            Self::One(value) => core::slice::from_ref(value),
            Self::Two(pair) => pair.as_slice(),
            Self::Many(values) => values.as_slice(),
        }
    }

    #[inline]
    fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::One(_) => 1,
            Self::Two(_) => 2,
            Self::Many(values) => values.len(),
        }
    }

    #[inline]
    fn push(&mut self, value: V) {
        match self {
            Self::Empty => *self = Self::One(value),
            Self::Many(vec) => vec.push(value),
            Self::One(_) => {
                if let Self::One(first) = core::mem::take(self) {
                    *self = Self::Two([first, value]);
                }
            }
            Self::Two(_) => {
                if let Self::Two([a, b]) = core::mem::take(self) {
                    let mut vec = Vec::with_capacity(4);
                    vec.push(a);
                    vec.push(b);
                    vec.push(value);
                    *self = Self::Many(vec);
                }
            }
        }
    }

    fn insert_sorted(&mut self, value: V) -> bool
    where
        V: Ord,
    {
        match self {
            Self::Empty => {
                *self = Self::One(value);
                true
            }
            Self::One(existing) => match Ord::cmp(existing, &value) {
                core::cmp::Ordering::Equal => false,
                core::cmp::Ordering::Less => {
                    if let Self::One(first) = core::mem::take(self) {
                        *self = Self::Two([first, value]);
                    }
                    true
                }
                core::cmp::Ordering::Greater => {
                    if let Self::One(first) = core::mem::take(self) {
                        *self = Self::Two([value, first]);
                    }
                    true
                }
            },
            Self::Two(pair) => {
                let c0 = Ord::cmp(&pair[0], &value);
                if c0 == core::cmp::Ordering::Equal {
                    return false;
                }
                let pos = if c0 == core::cmp::Ordering::Greater {
                    0
                } else {
                    match Ord::cmp(&pair[1], &value) {
                        core::cmp::Ordering::Equal => return false,
                        core::cmp::Ordering::Greater => 1,
                        core::cmp::Ordering::Less => 2,
                    }
                };
                if let Self::Two([a, b]) = core::mem::take(self) {
                    let mut vec = Vec::with_capacity(4);
                    match pos {
                        0 => {
                            vec.push(value);
                            vec.push(a);
                            vec.push(b);
                        }
                        1 => {
                            vec.push(a);
                            vec.push(value);
                            vec.push(b);
                        }
                        _ => {
                            vec.push(a);
                            vec.push(b);
                            vec.push(value);
                        }
                    }
                    *self = Self::Many(vec);
                }
                true
            }
            Self::Many(vec) => match vec.binary_search(&value) {
                Ok(_) => false,
                Err(position) => {
                    vec.insert(position, value);
                    true
                }
            },
        }
    }

    fn normalize(&mut self)
    where
        V: Ord,
    {
        match self {
            Self::Empty | Self::One(_) => {}
            Self::Two(pair) => match Ord::cmp(&pair[0], &pair[1]) {
                core::cmp::Ordering::Less => {}
                core::cmp::Ordering::Equal => {
                    if let Self::Two([first, _dup]) = core::mem::take(self) {
                        *self = Self::One(first);
                    }
                }
                core::cmp::Ordering::Greater => {
                    pair.swap(0, 1);
                }
            },
            Self::Many(vec) => {
                sort_dedup_tail(vec, 0);
                if vec.len() == 1
                    && let Some(only) = vec.pop()
                {
                    *self = Self::One(only);
                } else if vec.len() == 2
                    && let (Some(b), Some(a)) = (vec.pop(), vec.pop())
                {
                    *self = Self::Two([a, b]);
                }
            }
        }
    }

    fn remove_from_multi(&mut self, at: usize) -> V {
        match self {
            Self::Many(vec) => vec.remove(at),
            Self::Two(_) => {
                let Self::Two([a, b]) = core::mem::take(self) else {
                    unreachable!("checked Two")
                };
                if at == 0 {
                    *self = Self::One(b);
                    a
                } else {
                    *self = Self::One(a);
                    b
                }
            }
            Self::Empty | Self::One(_) => unreachable!("remove_from_multi requires len > 1"),
        }
    }

    fn into_vec(self) -> Vec<V> {
        match self {
            Self::Empty => Vec::new(),
            Self::One(value) => std::vec![value],
            Self::Two([a, b]) => std::vec![a, b],
            Self::Many(vec) => vec,
        }
    }

    fn pop_single(self) -> Option<V> {
        match self {
            Self::Empty => None,
            Self::One(value) => Some(value),
            Self::Two([a, _]) => Some(a),
            Self::Many(mut vec) => vec.pop(),
        }
    }

    #[inline]
    fn from_drained(iter: &mut std::vec::IntoIter<V>, len: usize) -> Self {
        match len {
            1 => match iter.next() {
                Some(v) => Self::One(v),
                None => Self::Empty,
            },
            2 => match (iter.next(), iter.next()) {
                (Some(a), Some(b)) => Self::Two([a, b]),
                _ => Self::Empty,
            },
            _ => Self::Many(iter.by_ref().take(len).collect()),
        }
    }

    #[inline]
    fn drain_into(&mut self, target: &mut Vec<V>) {
        match self {
            Self::Empty => {}
            Self::Many(vec) => target.append(vec),
            Self::One(_) => {
                if let Self::One(value) = core::mem::take(self) {
                    target.push(value);
                }
            }
            Self::Two(_) => {
                if let Self::Two([a, b]) = core::mem::take(self) {
                    target.push(a);
                    target.push(b);
                }
            }
        }
    }
}

// ===========================================================================
// Iterator
// ===========================================================================

enum Source<'a, V> {
    Frozen {
        values: &'a [V],
        wide: &'a [FiberSpan],
    },
    Slots(&'a [SmallFiber<V>]),
}

/// `(key, fiber)` pairs of a hash multimap, in unspecified order.
pub struct HashFibers<'a, K, V> {
    index: hash_map::Iter<'a, K, u64>,
    source: Source<'a, V>,
}

impl<'a, K, V> Iterator for HashFibers<'a, K, V> {
    type Item = (&'a K, &'a [V]);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let (key, &packed) = self.index.next()?;
        let fiber = match self.source {
            Source::Frozen { values, wide } => {
                let span = decode_span(packed, wide);
                &values[span.start..span.start + span.len]
            }
            Source::Slots(slots) => slots[index_from_u64(packed)].as_slice(),
        };
        Some((key, fiber))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.index.size_hint()
    }

    #[inline]
    fn fold<B, F>(self, init: B, mut f: F) -> B
    where
        Self: Sized,
        F: FnMut(B, Self::Item) -> B,
    {
        match self.source {
            Source::Frozen { values, wide: [] } => self.index.fold(init, |acc, (key, &packed)| {
                let span = unpack_inline(packed);
                f(acc, (key, &values[span.start..span.start + span.len]))
            }),
            Source::Frozen { values, wide } => self.index.fold(init, |acc, (key, &packed)| {
                let span = wide[index_from_u64(packed)];
                f(acc, (key, &values[span.start..span.start + span.len]))
            }),
            Source::Slots(slots) => self.index.fold(init, |acc, (key, &slot)| {
                f(acc, (key, slots[index_from_u64(slot)].as_slice()))
            }),
        }
    }
}

impl<K, V> ExactSizeIterator for HashFibers<'_, K, V> {}
impl<K, V> FusedIterator for HashFibers<'_, K, V> {}

impl<K, V> Clone for HashFibers<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            index: self.index.clone(),
            source: match self.source {
                Source::Frozen { values, wide } => Source::Frozen { values, wide },
                Source::Slots(slots) => Source::Slots(slots),
            },
        }
    }
}

impl<K, V> fmt::Debug for HashFibers<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HashFibers").finish_non_exhaustive()
    }
}

// ===========================================================================
// Representations
// ===========================================================================

#[derive(Clone)]
struct FrozenCore<K, V, S> {
    // Invariant: when `wide_spans` is empty, each `index` value packs
    // `(start as u32) | ((len as u32) << 32)`; otherwise it indexes
    // `wide_spans`. The resulting nonempty spans partition `values`.
    index: HashMap<K, u64, S>,
    values: Box<[V]>,
    wide_spans: Box<[FiberSpan]>,
}

impl<K, V, S> FrozenCore<K, V, S> {
    #[inline]
    fn iter(&self) -> HashFibers<'_, K, V> {
        HashFibers {
            index: self.index.iter(),
            source: Source::Frozen {
                values: &self.values,
                wide: &self.wide_spans,
            },
        }
    }

    fn thaw(mut self) -> MutableCore<K, V, S> {
        let total = self.values.len();
        let groups = self.index.len();
        if groups == 0 {
            return MutableCore {
                index: self.index,
                slots: Vec::new(),
                free: Vec::new(),
                total: 0,
            };
        }
        let wide = &self.wide_spans;
        let mut slots: Vec<SmallFiber<V>> = Vec::with_capacity(groups);
        let mut iter = self.values.into_vec().into_iter();
        let mut cursor = 0_usize;
        let mut out_of_order: Vec<(usize, usize, usize)> = Vec::new();
        for (slot, packed) in self.index.values_mut().enumerate() {
            let span = decode_span(*packed, wide);
            *packed = slot as u64;
            if out_of_order.is_empty() && span.start == cursor {
                slots.push(SmallFiber::from_drained(&mut iter, span.len));
                cursor += span.len;
            } else {
                out_of_order.push((span.start, span.len, slot));
                slots.push(SmallFiber::Empty);
            }
        }
        if !out_of_order.is_empty() {
            out_of_order.sort_unstable_by_key(|&(start, _, _)| start);
            for (start, len, slot) in out_of_order {
                debug_assert_eq!(start, cursor);
                slots[slot] = SmallFiber::from_drained(&mut iter, len);
                cursor += len;
            }
        }
        MutableCore {
            index: self.index,
            slots,
            free: Vec::new(),
            total,
        }
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> FrozenCore<K, V, S> {
    /// Distinct `keys`, with `keys[i]` owning fiber `i` of `csr`.
    fn from_parts(keys: Vec<K>, csr: Csr<V>, hasher: S) -> Self {
        Self::from_parts_with_limit(keys, csr, hasher, u32::MAX as usize)
    }

    fn from_parts_with_limit(keys: Vec<K>, csr: Csr<V>, hasher: S, inline_limit: usize) -> Self {
        debug_assert_eq!(keys.len(), csr.groups());
        let (offsets, values) = csr.into_parts();
        let mut index: HashMap<K, u64, S> = HashMap::with_capacity_and_hasher(keys.len(), hasher);
        let fits_inline = values.len() <= inline_limit;
        if fits_inline {
            index.extend(keys.into_iter().enumerate().map(|(group, key)| {
                let start = offsets[group];
                let len = offsets[group + 1] - start;
                let packed =
                    encode_span_with_limit(FiberSpan { start, len }, inline_limit).unwrap_or(0);
                (key, packed)
            }));
            Self {
                index,
                values,
                wide_spans: Box::new([]),
            }
        } else {
            let mut wide_spans = Vec::with_capacity(keys.len());
            for (group, key) in keys.into_iter().enumerate() {
                let start = offsets[group];
                let len = offsets[group + 1] - start;
                wide_spans.push(FiberSpan { start, len });
                index.insert(key, group as u64);
            }
            Self {
                index,
                values,
                wide_spans: wide_spans.into_boxed_slice(),
            }
        }
    }

    /// Direct bulk builder: collects values into one staging vector, lays out
    /// fiber spans in hash-table iteration order, and permutes `values` in
    /// place via cycle swaps (preserving encounter order, first-key retention,
    /// and `!Clone`/`!Default` support).
    fn from_iter_grouped<I>(iter: I, hasher: S, inline_limit: usize) -> GroupedParts<K, V, S>
    where
        I: IntoIterator<Item = (K, V)>,
    {
        let iter = iter.into_iter();
        let (lo, _) = iter.size_hint();
        let key_cap = lo.div_ceil(2);
        let mut index: HashMap<K, u64, S> = HashMap::with_capacity_and_hasher(key_cap, hasher);
        let mut values: Vec<V> = Vec::with_capacity(lo);
        let mut entry_group: Vec<usize> = Vec::with_capacity(lo);
        let mut group_lens: Vec<usize> = Vec::with_capacity(key_cap);

        for (key, value) in iter {
            let group = match index.entry(key) {
                hash_map::Entry::Occupied(entry) => {
                    let g = index_from_u64(*entry.get());
                    group_lens[g] += 1;
                    g
                }
                hash_map::Entry::Vacant(entry) => {
                    let g = group_lens.len();
                    group_lens.push(1);
                    entry.insert(g as u64);
                    g
                }
            };
            values.push(value);
            entry_group.push(group);
        }

        if values.is_empty() {
            return (index, values, Box::new([]));
        }

        // Reclaim wildly oversized tables before locking in bucket scan order.
        if index.capacity() > index.len().saturating_mul(2).saturating_add(16) {
            index.shrink_to_fit();
        }

        let fits_inline = values.len() <= inline_limit;
        let mut wide_spans = if fits_inline {
            Vec::new()
        } else {
            Vec::with_capacity(group_lens.len())
        };
        let mut write_pos = group_lens;
        let mut cursor = 0_usize;
        for packed in index.values_mut() {
            let g = index_from_u64(*packed);
            let len = write_pos[g];
            write_pos[g] = cursor;
            if fits_inline {
                *packed = encode_span_with_limit(FiberSpan { start: cursor, len }, inline_limit)
                    .unwrap_or(0);
            } else {
                let span_idx = wide_spans.len();
                wide_spans.push(FiberSpan { start: cursor, len });
                *packed = span_idx as u64;
            }
            cursor += len;
        }

        for slot in &mut entry_group {
            let g = *slot;
            let dst = write_pos[g];
            write_pos[g] = dst + 1;
            *slot = dst;
        }
        drop(write_pos);

        for i in 0..values.len() {
            let mut dst = entry_group[i];
            if dst == i {
                continue;
            }
            entry_group[i] = i;
            while dst != i {
                values.swap(i, dst);
                dst = core::mem::replace(&mut entry_group[dst], dst);
            }
        }
        drop(entry_group);

        (index, values, wide_spans.into_boxed_slice())
    }

    fn from_iter_sequence<I>(iter: I, hasher: S) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
    {
        Self::from_iter_sequence_with_limit(iter, hasher, u32::MAX as usize)
    }

    fn from_iter_sequence_with_limit<I>(iter: I, hasher: S, inline_limit: usize) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
    {
        let (index, values, wide_spans) = Self::from_iter_grouped(iter, hasher, inline_limit);
        Self {
            index,
            values: values.into_boxed_slice(),
            wide_spans,
        }
    }

    fn from_iter_set<I>(iter: I, hasher: S) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        V: Ord,
    {
        Self::from_iter_set_with_limit(iter, hasher, u32::MAX as usize)
    }

    fn from_iter_set_with_limit<I>(iter: I, hasher: S, inline_limit: usize) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        V: Ord,
    {
        let (mut index, mut values, mut wide_spans) =
            Self::from_iter_grouped(iter, hasher, inline_limit);
        if values.is_empty() {
            return Self {
                index,
                values: Box::new([]),
                wide_spans: Box::new([]),
            };
        }
        // Fibers are laid out contiguously in `index.values_mut()` order;
        // stable-sort each bounded fiber and compact surviving first
        // representatives forward in one move-only pass.
        let mut write = 0_usize;
        for packed in index.values_mut() {
            let span = decode_span(*packed, &wide_spans);
            let start = span.start;
            let end = start + span.len;
            debug_assert!(write <= start);
            if span.len > 1 {
                values[start..end].sort();
            }
            let new_start = write;
            if write != start {
                values.swap(write, start);
            }
            write += 1;
            for read in (start + 1)..end {
                if values[read].cmp(&values[write - 1]) != core::cmp::Ordering::Equal {
                    if write != read {
                        values.swap(write, read);
                    }
                    write += 1;
                }
            }
            let updated = FiberSpan {
                start: new_start,
                len: write - new_start,
            };
            if wide_spans.is_empty() {
                *packed = encode_span_with_limit(updated, inline_limit).unwrap_or(0);
            } else {
                wide_spans[index_from_u64(*packed)] = updated;
            }
        }
        values.truncate(write);
        Self {
            index,
            values: values.into_boxed_slice(),
            wide_spans,
        }
    }

    #[inline]
    fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        match self.index.get(key) {
            Some(&packed) => {
                let span = decode_span(packed, &self.wide_spans);
                &self.values[span.start..span.start + span.len]
            }
            None => &[],
        }
    }
}

#[derive(Clone)]
struct MutableCore<K, V, S> {
    // Invariants: `index` maps each key to a distinct slot index (`u64`) with
    // a nonempty fiber; every other slot is empty and listed in `free`; `total`
    // is the sum of the fiber lengths.
    index: HashMap<K, u64, S>,
    slots: Vec<SmallFiber<V>>,
    free: Vec<usize>,
    total: usize,
}

impl<K, V, S> MutableCore<K, V, S> {
    fn with_hasher(hasher: S) -> Self {
        Self {
            index: HashMap::with_hasher(hasher),
            slots: Vec::new(),
            free: Vec::new(),
            total: 0,
        }
    }

    #[inline]
    fn iter(&self) -> HashFibers<'_, K, V> {
        HashFibers {
            index: self.index.iter(),
            source: Source::Slots(&self.slots),
        }
    }

    /// Every fiber is detached before a key or a value is dropped: if a
    /// `Drop` panics, the map stays empty with a zero total.
    fn clear(&mut self) {
        let mut slots = core::mem::take(&mut self.slots);
        self.free.clear();
        self.total = 0;
        // std's table is already empty when a key `Drop` unwinds out of
        // `clear`, so no key can point at a detached slot.
        self.index.clear();
        slots.clear();
        // Keep the slot buffer's capacity.
        self.slots = slots;
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> MutableCore<K, V, S> {
    fn reserve_for_extend(&mut self, lower_bound: usize) {
        if lower_bound == 0 || !self.index.is_empty() {
            return;
        }
        // Conservative key estimate (~2 values/key) clamped to bound initial
        // reservation on duplicate-heavy streams.
        let key_hint = lower_bound.div_ceil(2).min(65_536);
        self.index.reserve(key_hint);
        self.slots.reserve(key_hint);
    }

    #[inline]
    fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        match self.index.get(key) {
            Some(&slot) => self.slots[index_from_u64(slot)].as_slice(),
            None => &[],
        }
    }

    /// The fiber of `key`, created empty for a new key. The caller restores
    /// the invariant: it pushes a value to a new fiber.
    fn fiber_mut(&mut self, key: K) -> &mut SmallFiber<V> {
        let slot = match self.index.entry(key) {
            hash_map::Entry::Occupied(entry) => index_from_u64(*entry.get()),
            hash_map::Entry::Vacant(entry) => {
                let slot = self.free.pop().unwrap_or_else(|| {
                    self.slots.push(SmallFiber::Empty);
                    self.slots.len() - 1
                });
                entry.insert(slot as u64);
                slot
            }
        };
        &mut self.slots[slot]
    }

    /// Append `value` to the fiber of `key`.
    fn push(&mut self, key: K, value: V) {
        self.fiber_mut(key).push(value);
        self.total += 1;
    }

    /// Insert `value` into the sorted fiber of `key` unless an equal value
    /// is present.
    fn insert_sorted(&mut self, key: K, value: V) -> bool
    where
        V: Ord,
    {
        let inserted = self.fiber_mut(key).insert_sorted(value);
        if inserted {
            self.total += 1;
        }
        inserted
    }

    /// Sort every fiber and keep the first representative of each value.
    fn normalize(&mut self)
    where
        V: Ord,
    {
        self.total = 0;
        for fiber in &mut self.slots {
            fiber.normalize();
            self.total += fiber.len();
        }
    }

    fn remove_key<Q>(&mut self, key: &Q) -> Option<Vec<V>>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (detached, fiber) = self.detach(key)?;
        // The key's `Drop` runs last, after the slot and the total are
        // consistent again.
        drop(detached);
        Some(fiber.into_vec())
    }

    /// Remove `key` from the table and take its whole fiber. The slot and
    /// the total are consistent when this returns; no user `Drop` has run.
    ///
    /// A panic in a key hash or equality call leaves the map unchanged.
    fn detach<Q>(&mut self, key: &Q) -> Option<(K, SmallFiber<V>)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (detached, slot) = self.index.remove_entry(key)?;
        let slot = index_from_u64(slot);
        let fiber = core::mem::take(&mut self.slots[slot]);
        self.free.push(slot);
        self.total -= fiber.len();
        Some((detached, fiber))
    }

    /// Remove the value at the index `position` selects in the fiber of
    /// `key`, and the key when that empties the fiber.
    ///
    /// A panic in a key hash or equality call, or in `position`, leaves the
    /// map unchanged: a singleton fiber stays whole until its key is
    /// detached.
    fn remove_at<Q>(&mut self, key: &Q, position: impl FnOnce(&[V]) -> Option<usize>) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let slot = index_from_u64(*self.index.get(key)?);
        let fiber = &mut self.slots[slot];
        let at = position(fiber.as_slice())?;
        if fiber.len() > 1 {
            let value = fiber.remove_from_multi(at);
            self.total -= 1;
            return Some(value);
        }
        // The last value of the key. Detach the key and its whole fiber in
        // one step, so a hash or equality call that panics in this second
        // probe cannot leave an empty fiber for `freeze` to publish.
        let (detached, fiber) = self.detach(key)?;
        let value = fiber.pop_single();
        // The key's `Drop` runs last, after the slot and the total are
        // consistent again.
        drop(detached);
        value
    }

    /// Move every fiber into one buffer, in table order. The table is
    /// shrunk when noticeably oversized and re-pointed in place; no key is
    /// rehashed unless shrinking runs.
    fn freeze(self) -> FrozenCore<K, V, S> {
        self.freeze_with_limit(u32::MAX as usize)
    }

    fn freeze_with_limit(mut self, inline_limit: usize) -> FrozenCore<K, V, S> {
        if self.index.capacity() > self.index.len().saturating_mul(2).saturating_add(16) {
            self.index.shrink_to_fit();
        }
        let mut values = Vec::with_capacity(self.total);
        let fits_inline = self.total <= inline_limit;
        let mut wide_spans = if fits_inline {
            Vec::new()
        } else {
            Vec::with_capacity(self.index.len())
        };
        for packed in self.index.values_mut() {
            let slot = index_from_u64(*packed);
            let start = values.len();
            self.slots[slot].drain_into(&mut values);
            let span = FiberSpan {
                start,
                len: values.len() - start,
            };
            if fits_inline {
                *packed = encode_span_with_limit(span, inline_limit).unwrap_or(0);
            } else {
                let span_idx = wide_spans.len();
                wide_spans.push(span);
                *packed = span_idx as u64;
            }
        }
        FrozenCore {
            index: self.index,
            values: values.into_boxed_slice(),
            wide_spans: wide_spans.into_boxed_slice(),
        }
    }
}

// ===========================================================================
// Shared public surface
// ===========================================================================

macro_rules! hash_common {
    ($name:ident) => {
        impl<K, V, S> $name<K, V, S> {
            /// Number of keys.
            #[inline]
            pub fn distinct_keys_len(&self) -> usize {
                self.0.index.len()
            }
            /// `true` when no key is present.
            #[inline]
            pub fn is_empty(&self) -> bool {
                self.0.index.is_empty()
            }
            /// `(key, fiber)` pairs, in unspecified order. No fiber is
            /// empty.
            #[inline]
            pub fn iter(&self) -> HashFibers<'_, K, V> {
                self.0.iter()
            }
            /// The hasher.
            #[inline]
            pub fn hasher(&self) -> &S {
                self.0.index.hasher()
            }
        }

        impl<K: Eq + Hash, V, S: BuildHasher> $name<K, V, S> {
            /// The fiber of `key`; empty when `key` is absent. No
            /// allocation.
            #[inline]
            pub fn get_values<Q>(&self, key: &Q) -> &[V]
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.0.get_values(key)
            }

            /// `true` if `key` has a fiber.
            #[inline]
            pub fn contains_key<Q>(&self, key: &Q) -> bool
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.0.index.contains_key(key)
            }
        }

        impl<K, V, S, Q> MultimapSliceRef<Q> for $name<K, V, S>
        where
            K: Eq + Hash + Borrow<Q>,
            Q: Hash + Eq + ?Sized,
            S: BuildHasher,
        {
            type Value = V;
            #[inline]
            fn get_values(&self, query: &Q) -> &[V] {
                self.0.get_values(query)
            }
        }

        /// The provided batch methods: one length check, then one lookup
        /// per query, in caller order.
        impl<K, V, S, Q> BatchMultimapSliceRef<Q> for $name<K, V, S>
        where
            K: Eq + Hash + Borrow<Q>,
            Q: Hash + Eq + ?Sized,
            S: BuildHasher,
        {
        }

        /// Fiber equality, independent of table order and hasher state.
        impl<K: Eq + Hash, V: PartialEq, S: BuildHasher> PartialEq for $name<K, V, S> {
            fn eq(&self, other: &Self) -> bool {
                self.distinct_keys_len() == other.distinct_keys_len()
                    && self
                        .iter()
                        .all(|(key, fiber)| other.get_values(key) == fiber)
            }
        }

        impl<K: Eq + Hash, V: Eq, S: BuildHasher> Eq for $name<K, V, S> {}

        impl<K: fmt::Debug, V: fmt::Debug, S> fmt::Debug for $name<K, V, S> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map().entries(self.iter()).finish()
            }
        }

        impl<'a, K, V, S> IntoIterator for &'a $name<K, V, S> {
            type Item = (&'a K, &'a [V]);
            type IntoIter = HashFibers<'a, K, V>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter()
            }
        }
    };
}

macro_rules! frozen_common {
    ($name:ident, $mutable:ident) => {
        hash_common!($name);

        impl<K, V, S> $name<K, V, S> {
            /// Number of stored values over all fibers.
            #[inline]
            pub fn total_values_len(&self) -> usize {
                self.0.values.len()
            }

            /// Back to the paired mutable family. O(n) over the values; the
            /// table and its hasher are kept.
            #[must_use]
            pub fn thaw(self) -> $mutable<K, V, S> {
                $mutable(self.0.thaw())
            }
        }

        // Manual: `derive(Default)` would demand `K: Default, V: Default`.
        impl<K, V, S: Default> Default for $name<K, V, S> {
            fn default() -> Self {
                Self(FrozenCore {
                    index: HashMap::default(),
                    values: Box::new([]),
                    wide_spans: Box::new([]),
                })
            }
        }

        impl<K, V, S> sealed::SnapshotValue for $name<K, V, S> {}
        impl<K, V, S> SnapshotValue for $name<K, V, S> {}
    };
}

macro_rules! mutable_common {
    ($name:ident, $frozen:ident) => {
        hash_common!($name);

        impl<K, V> $name<K, V, RandomState> {
            /// Empty multimap with std's randomized hasher.
            pub fn new() -> Self {
                Self::with_hasher(RandomState::new())
            }
        }

        impl<K, V, S> $name<K, V, S> {
            /// Empty multimap with `hasher`.
            pub fn with_hasher(hasher: S) -> Self {
                Self(MutableCore::with_hasher(hasher))
            }
            /// Number of stored values over all fibers.
            pub fn total_values_len(&self) -> usize {
                self.0.total
            }
            /// Remove every key; keeps the table's capacity.
            pub fn clear(&mut self) {
                self.0.clear();
            }
        }

        impl<K: Eq + Hash, V, S: BuildHasher> $name<K, V, S> {
            /// Remove `key` and return its fiber as an owned `Vec<V>`.
            ///
            /// Singleton fibers are stored inline and materialize a 1-element
            /// `Vec` on removal.
            pub fn remove_key<Q>(&mut self, key: &Q) -> Option<Vec<V>>
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.0.remove_key(key)
            }

            /// Freeze into the paired frozen family: one value buffer, the
            /// same table and hasher.
            #[must_use]
            pub fn freeze(self) -> $frozen<K, V, S> {
                $frozen(self.0.freeze())
            }
        }

        // Manual: `derive(Default)` would demand `K: Default, V: Default`.
        impl<K, V, S: Default> Default for $name<K, V, S> {
            fn default() -> Self {
                Self::with_hasher(S::default())
            }
        }
    };
}

// ===========================================================================
// Sequence fibers
// ===========================================================================

/// Frozen hash multimap with sequence fibers: for each key its values in
/// insertion order, with duplicates. The representation is private.
///
/// The [module contract](super) applies. One buffer holds every value.
/// Traversal order over keys is unspecified.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenHashMultimap;
/// let m: FrozenHashMultimap<&str, i32> =
///     [("k", 2), ("j", 7), ("k", 1), ("k", 2)].into_iter().collect();
/// assert_eq!(m.get_values("k"), &[2, 1, 2]);
/// assert_eq!((m.distinct_keys_len(), m.total_values_len()), (2, 4));
/// ```
#[derive(Clone)]
pub struct FrozenHashMultimap<K, V, S = RandomState>(FrozenCore<K, V, S>);

frozen_common!(FrozenHashMultimap, MutableHashMultimap);

impl<K: Eq + Hash, V, S: BuildHasher> FrozenHashMultimap<K, V, S> {
    /// Build with an explicit hashing policy. Values of equal keys form one
    /// fiber in iteration order; the first key representative is kept.
    pub fn from_iter_with_hasher<I>(iter: I, hasher: S) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
    {
        Self(FrozenCore::from_iter_sequence(iter, hasher))
    }
}

impl<K: Eq + Hash, V, S: BuildHasher + Default> FromIterator<(K, V)>
    for FrozenHashMultimap<K, V, S>
{
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self::from_iter_with_hasher(iter, S::default())
    }
}

/// Mutable hash multimap with sequence fibers and a private representation.
///
/// The [module contract](super) applies. `freeze` creates its sole frozen
/// partner, [`FrozenHashMultimap`], with the same hasher.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableHashMultimap;
/// let mut m = MutableHashMultimap::new();
/// m.insert("k", 2);
/// m.insert("k", 1);
/// assert_eq!(m.get_values("k"), &[2, 1]);
/// assert_eq!(m.pop_value("k"), Some(1));
/// assert_eq!(m.remove_value("k", &2), Some(2));
/// assert!(m.is_empty());                       // an empty fiber is absent
/// ```
#[derive(Clone)]
pub struct MutableHashMultimap<K, V, S = RandomState>(MutableCore<K, V, S>);

mutable_common!(MutableHashMultimap, FrozenHashMultimap);

impl<K: Eq + Hash, V, S: BuildHasher> MutableHashMultimap<K, V, S> {
    /// Build with an explicit hashing policy, as
    /// [`FrozenHashMultimap::from_iter_with_hasher`].
    pub fn from_iter_with_hasher<I>(iter: I, hasher: S) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
    {
        let mut map = Self::with_hasher(hasher);
        map.extend(iter);
        map
    }

    /// Append `value` to the fiber of `key`. An existing key keeps its
    /// stored representative.
    pub fn insert(&mut self, key: K, value: V) {
        self.0.push(key, value);
    }

    /// Remove the first value of `key` equal to `value`. Removing the last
    /// value of a key removes the key.
    pub fn remove_value<Q>(&mut self, key: &Q, value: &V) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: PartialEq,
    {
        self.0
            .remove_at(key, |fiber| fiber.iter().position(|held| held == value))
    }

    /// Remove the last value of `key`. Removing the last value of a key
    /// removes the key.
    pub fn pop_value<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.0.remove_at(key, |fiber| fiber.len().checked_sub(1))
    }
}

impl<K: Eq + Hash, V, S: BuildHasher + Default> FromIterator<(K, V)>
    for MutableHashMultimap<K, V, S>
{
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self::from_iter_with_hasher(iter, S::default())
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> Extend<(K, V)> for MutableHashMultimap<K, V, S> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        let iter = iter.into_iter();
        self.0.reserve_for_extend(iter.size_hint().0);
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

// ===========================================================================
// Set fibers
// ===========================================================================

/// Frozen hash multimap with set fibers: for each key its distinct values,
/// strictly ascending by `V: Ord`. The representation is private.
///
/// The [module contract](super) applies. One buffer holds every value.
/// Traversal order over keys is unspecified. The type is a finite relation
/// from `K` to `V`; [`compose`](Self::compose) joins two relations.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenHashSetMultimap;
/// let m: FrozenHashSetMultimap<&str, i32> =
///     [("k", 2), ("k", 1), ("k", 2)].into_iter().collect();
/// assert_eq!(m.get_values("k"), &[1, 2]);
/// assert_eq!((m.distinct_keys_len(), m.total_values_len()), (1, 2));
/// ```
#[derive(Clone)]
pub struct FrozenHashSetMultimap<K, V, S = RandomState>(FrozenCore<K, V, S>);

frozen_common!(FrozenHashSetMultimap, MutableHashSetMultimap);

impl<K: Eq + Hash, V, S: BuildHasher> FrozenHashSetMultimap<K, V, S> {
    /// Build with an explicit hashing policy. Values of equal keys form one
    /// ascending fiber; the first key representative, and the first
    /// representative of each value, are kept.
    pub fn from_iter_with_hasher<I>(iter: I, hasher: S) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        V: Ord,
    {
        Self(FrozenCore::from_iter_set(iter, hasher))
    }

    /// `true` if `key` is related to `value`.
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.get_values(key)
            .binary_search_by(|held| held.borrow().cmp(value))
            .is_ok()
    }

    /// Relational composition with `other`: the result relates `a` to `c`
    /// if and only if some `b` has `(a, b)` in `self` and `(b, c)` in
    /// `other`.
    ///
    /// Each result fiber is strictly ascending without duplicates. A key
    /// with no reachable `c` is absent. `other` is any [`MultimapSliceRef`]
    /// over `V`: a multimap of any family in this module. A fiber of `other`
    /// that is unordered or holds duplicates (a sequence fiber) is read as
    /// its set of values. The result keeps a clone of this multimap's
    /// hasher.
    pub fn compose<M>(&self, other: &M) -> FrozenHashSetMultimap<K, M::Value, S>
    where
        K: Clone,
        S: Clone,
        M: MultimapSliceRef<V> + ?Sized,
        M::Value: Ord + Clone,
    {
        let (keys, csr) = compose_groups(self.iter(), other);
        FrozenHashSetMultimap(FrozenCore::from_parts(keys, csr, self.hasher().clone()))
    }
}

impl<K: Eq + Hash, V: Ord, S: BuildHasher + Default> FromIterator<(K, V)>
    for FrozenHashSetMultimap<K, V, S>
{
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self::from_iter_with_hasher(iter, S::default())
    }
}

/// Mutable hash multimap with set fibers and a private representation.
///
/// The [module contract](super) applies. `freeze` creates its sole frozen
/// partner, [`FrozenHashSetMultimap`], with the same hasher.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableHashSetMultimap;
/// let mut m = MutableHashSetMultimap::new();
/// assert!(m.insert("k", 2));
/// assert!(m.insert("k", 1));
/// assert!(!m.insert("k", 2));                  // already related
/// assert_eq!(m.get_values("k"), &[1, 2]);
/// ```
#[derive(Clone)]
pub struct MutableHashSetMultimap<K, V, S = RandomState>(MutableCore<K, V, S>);

mutable_common!(MutableHashSetMultimap, FrozenHashSetMultimap);

impl<K: Eq + Hash, V: Ord, S: BuildHasher> MutableHashSetMultimap<K, V, S> {
    /// Build with an explicit hashing policy, as
    /// [`FrozenHashSetMultimap::from_iter_with_hasher`].
    pub fn from_iter_with_hasher<I>(iter: I, hasher: S) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
    {
        let iter = iter.into_iter();
        let mut core = MutableCore::with_hasher(hasher);
        core.reserve_for_extend(iter.size_hint().0);
        for (key, value) in iter {
            core.push(key, value);
        }
        core.normalize();
        Self(core)
    }

    /// Relate `key` to `value`. Returns `false`, and drops `value`, if an
    /// equal value is already in the fiber. An existing key keeps its stored
    /// representative.
    pub fn insert(&mut self, key: K, value: V) -> bool {
        self.0.insert_sorted(key, value)
    }

    /// Remove `value` from the fiber of `key`. Removing the last value of a
    /// key removes the key.
    pub fn remove_value<Q, R>(&mut self, key: &Q, value: &R) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.0.remove_at(key, |fiber| {
            fiber.binary_search_by(|held| held.borrow().cmp(value)).ok()
        })
    }

    /// `true` if `key` is related to `value`.
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.get_values(key)
            .binary_search_by(|held| held.borrow().cmp(value))
            .is_ok()
    }
}

impl<K: Eq + Hash, V: Ord, S: BuildHasher + Default> FromIterator<(K, V)>
    for MutableHashSetMultimap<K, V, S>
{
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self::from_iter_with_hasher(iter, S::default())
    }
}

impl<K: Eq + Hash, V: Ord, S: BuildHasher> Extend<(K, V)> for MutableHashSetMultimap<K, V, S> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        let iter = iter.into_iter();
        self.0.reserve_for_extend(iter.size_hint().0);
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

/// Internal test seam exercising wide-span fallback (`inline_limit = 1`) and
/// `SmallFiber` transitions without exposing internal types publicly.
#[doc(hidden)]
pub fn exercise_hash_multimap_seams() {
    exercise_wide_span_fallback();
    exercise_small_fiber_transitions();
}

fn exercise_wide_span_fallback() {
    use crate::family::multimap::CsrBuilder;

    #[derive(Clone, Default)]
    struct IdentityBuildHasher;

    struct IdentityHasher(u64);

    impl core::hash::Hasher for IdentityHasher {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 = self.0.wrapping_mul(131).wrapping_add(u64::from(b));
            }
        }
    }

    impl BuildHasher for IdentityBuildHasher {
        type Hasher = IdentityHasher;
        fn build_hasher(&self) -> Self::Hasher {
            IdentityHasher(0)
        }
    }

    let entries = [
        (1_u32, 30_i32),
        (2, 20),
        (3, 10),
        (1, 10),
        (2, 20),
        (1, 30),
        (4, 99),
        (3, 5),
    ];

    let seq = FrozenCore::from_iter_sequence_with_limit(entries, IdentityBuildHasher, 1);
    assert!(!seq.wide_spans.is_empty());
    assert_eq!(seq.get_values(&1), &[30, 10, 30]);
    assert_eq!(seq.get_values(&2), &[20, 20]);
    assert_eq!(seq.get_values(&3), &[10, 5]);
    assert_eq!(seq.get_values(&4), &[99]);
    assert_eq!(seq.get_values(&999), &[0_i32; 0]);

    let mut via_next: Vec<(u32, Vec<i32>)> = seq.iter().map(|(&k, f)| (k, f.to_vec())).collect();
    via_next.sort_unstable();
    let mut via_fold: Vec<(u32, Vec<i32>)> = Vec::new();
    seq.iter().fold((), |(), (&k, f)| {
        via_fold.push((k, f.to_vec()));
    });
    via_fold.sort_unstable();
    assert_eq!(via_next, via_fold);

    let thawed = seq.thaw();
    let refrozen = thawed.freeze_with_limit(1);
    assert!(!refrozen.wide_spans.is_empty());
    assert_eq!(refrozen.get_values(&1), &[30, 10, 30]);
    assert_eq!(refrozen.get_values(&4), &[99]);

    let set_core = FrozenCore::from_iter_set_with_limit(entries, IdentityBuildHasher, 1);
    assert!(!set_core.wide_spans.is_empty());
    assert_eq!(set_core.get_values(&1), &[10, 30]);
    assert_eq!(set_core.get_values(&2), &[20]);
    assert_eq!(set_core.get_values(&3), &[5, 10]);
    assert_eq!(set_core.get_values(&4), &[99]);

    let empty_set: FrozenCore<u32, i32, IdentityBuildHasher> =
        FrozenCore::from_iter_set_with_limit(core::iter::empty(), IdentityBuildHasher, 1);
    assert!(empty_set.values.is_empty());
    assert!(empty_set.thaw().slots.is_empty());

    let mut builder = CsrBuilder::with_capacity(3, 5);
    builder.values.extend([1_i32, 2]);
    builder.close_fiber();
    builder.values.push(3);
    builder.close_fiber();
    builder.values.extend([4, 5]);
    builder.close_fiber();
    let parts = FrozenCore::from_parts_with_limit(
        std::vec![10_u32, 20, 30],
        builder.finish(),
        IdentityBuildHasher,
        1,
    );
    assert!(!parts.wide_spans.is_empty());
    let thawed_parts = parts.thaw();
    assert_eq!(thawed_parts.get_values(&10), &[1, 2]);
    assert_eq!(thawed_parts.get_values(&20), &[3]);
    assert_eq!(thawed_parts.get_values(&30), &[4, 5]);

    let mut m_fold_total = 0_usize;
    thawed_parts.iter().fold((), |(), (_, f)| {
        m_fold_total += f.len();
    });
    assert_eq!(m_fold_total, 5);
}

fn exercise_small_fiber_transitions() {
    let mut f = SmallFiber::<i32>::Empty;
    assert_eq!(f.as_slice(), &[0_i32; 0]);
    assert_eq!(f.len(), 0);
    assert!(f.insert_sorted(20));
    assert!(!f.insert_sorted(20));
    assert!(f.insert_sorted(10));
    assert_eq!(f.as_slice(), &[10, 20]);
    assert!(!f.insert_sorted(10));
    assert!(!f.insert_sorted(20));
    assert!(f.insert_sorted(15));
    assert_eq!(f.as_slice(), &[10, 15, 20]);

    let mut f_front = SmallFiber::Two([10, 20]);
    assert!(f_front.insert_sorted(5));
    assert_eq!(f_front.as_slice(), &[5, 10, 20]);
    let mut f_back = SmallFiber::Two([10, 20]);
    assert!(f_back.insert_sorted(25));
    assert_eq!(f_back.as_slice(), &[10, 20, 25]);
    assert_eq!(f_back.into_vec(), std::vec![10, 20, 25]);

    let mut f_two_norm = SmallFiber::Two([5, 5]);
    f_two_norm.normalize();
    assert_eq!(f_two_norm.as_slice(), &[5]);
    assert_eq!(f_two_norm.into_vec(), std::vec![5]);

    let mut f_two_swap = SmallFiber::Two([9, 3]);
    f_two_swap.normalize();
    assert_eq!(f_two_swap.as_slice(), &[3, 9]);
    assert_eq!(f_two_swap.remove_from_multi(0), 3);
    assert_eq!(f_two_swap.pop_single(), Some(9));

    let mut f_two_rm1 = SmallFiber::Two([3, 9]);
    assert_eq!(f_two_rm1.remove_from_multi(1), 9);
    assert_eq!(f_two_rm1.as_slice(), &[3]);

    let mut f_many_collapse = SmallFiber::Many(std::vec![7, 7, 7]);
    f_many_collapse.normalize();
    assert_eq!(f_many_collapse.as_slice(), &[7]);

    let mut f_many_two = SmallFiber::Many(std::vec![8, 2, 8]);
    f_many_two.normalize();
    assert_eq!(f_many_two.as_slice(), &[2, 8]);
    assert_eq!(f_many_two.into_vec(), std::vec![2, 8]);

    assert_eq!(SmallFiber::<i32>::Empty.into_vec(), Vec::<i32>::new());
    assert_eq!(SmallFiber::<i32>::Empty.pop_single(), None);
    assert_eq!(SmallFiber::Two([4, 6]).pop_single(), Some(4));
    assert_eq!(SmallFiber::Many(std::vec![4, 6]).pop_single(), Some(6));
}
