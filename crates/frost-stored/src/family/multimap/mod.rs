//! Multimap families: a key maps to a nonempty group of values, its fiber.
//!
//! | Sub-category | Mutable | Frozen |
//! |---|---|---|
//! | Ordered, sequence fibers | [`MutableOrderedMultimap`] | [`FrozenOrderedMultimap`] |
//! | Ordered, set fibers | [`MutableOrderedSetMultimap`] | [`FrozenOrderedSetMultimap`] |
//! | Hash, sequence fibers (`std`) | `MutableHashMultimap` | `FrozenHashMultimap` |
//! | Hash, set fibers (`std`) | `MutableHashSetMultimap` | `FrozenHashSetMultimap` |
//!
//! Contract, shared by the eight types:
//!
//! * A key is present if and only if its fiber is nonempty. Removing the
//!   last value of a key removes the key. `get_values` returns the fiber as
//!   a borrowed slice, empty for an absent key, and allocates nothing.
//! * A sequence fiber keeps its values in insertion order, with duplicates.
//! * A set fiber is strictly ascending by `V: Ord` and holds the first
//!   inserted representative of each value.
//! * Equivalent keys keep the first key representative.
//! * `distinct_keys_len` counts keys; `total_values_len` counts stored
//!   values over all fibers.
//!
//! The frozen types store every fiber in one compressed-sparse-row buffer:
//! an offset per key into a single value slice.
//!
//! A frozen set multimap is a finite relation. Its `compose` method is the
//! Boolean relational join with another relation given as a
//! [`MultimapSliceRef`].
//!
//! The eight types implement [`MultimapSliceRef`] and
//! [`BatchMultimapSliceRef`](crate::read::BatchMultimapSliceRef) for every
//! borrowed form of their key that their own lookup accepts. A batch call
//! checks the two slice lengths before it reads a key or writes a slot.

#[cfg(feature = "std")]
mod hash;
mod ordered;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::iter::FusedIterator;

use crate::read::MultimapSliceRef;

#[cfg(feature = "std")]
pub use hash::{
    FrozenHashMultimap, FrozenHashSetMultimap, HashFibers, MutableHashMultimap,
    MutableHashSetMultimap,
};
pub use ordered::{
    FrozenOrderedMultimap, FrozenOrderedSetMultimap, MutableOrderedFibers, MutableOrderedMultimap,
    MutableOrderedSetMultimap, OrderedFibers,
};

/// Small-fiber inline storage for mutable multimaps: 1- and 2-element fibers
/// stay inline with zero heap allocation (same 24-byte footprint as `Vec<V>`
/// for `size_of::<V>() <= 8` via `Vec`'s `NonNull` niche).
#[derive(Clone, Default)]
pub(crate) enum SmallFiber<V> {
    #[default]
    Empty,
    One(V),
    Two([V; 2]),
    Many(Vec<V>),
}

impl<V> SmallFiber<V> {
    #[inline]
    pub(crate) fn as_slice(&self) -> &[V] {
        match self {
            Self::Empty => &[],
            Self::One(value) => core::slice::from_ref(value),
            Self::Two(pair) => pair.as_slice(),
            Self::Many(values) => values.as_slice(),
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::One(_) => 1,
            Self::Two(_) => 2,
            Self::Many(values) => values.len(),
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, value: V) {
        match self {
            Self::Empty => *self = Self::One(value),
            Self::Many(vec) => vec.push(value),
            Self::One(_) => {
                if let Self::One(first) = core::mem::take(self) {
                    *self = Self::Two([first, value]);
                }
            }
            Self::Two(_) => {
                // Allocate before moving out of `self` so an allocation failure
                // leaves the two-element fiber intact on unwind.
                let mut vec = Vec::with_capacity(4);
                if let Self::Two([a, b]) = core::mem::take(self) {
                    vec.push(a);
                    vec.push(b);
                    vec.push(value);
                    *self = Self::Many(vec);
                }
            }
        }
    }

    pub(crate) fn insert_sorted(&mut self, value: V) -> bool
    where
        V: Ord,
    {
        match self {
            Self::Empty => {
                *self = Self::One(value);
                true
            }
            Self::One(existing) => match Ord::cmp(existing, &value) {
                Ordering::Equal => false,
                Ordering::Less => {
                    if let Self::One(first) = core::mem::take(self) {
                        *self = Self::Two([first, value]);
                    }
                    true
                }
                Ordering::Greater => {
                    if let Self::One(first) = core::mem::take(self) {
                        *self = Self::Two([value, first]);
                    }
                    true
                }
            },
            Self::Two(pair) => {
                let c0 = Ord::cmp(&pair[0], &value);
                if c0 == Ordering::Equal {
                    return false;
                }
                let pos = if c0 == Ordering::Greater {
                    0
                } else {
                    match Ord::cmp(&pair[1], &value) {
                        Ordering::Equal => return false,
                        Ordering::Greater => 1,
                        Ordering::Less => 2,
                    }
                };
                // Allocate before moving out of `self` so an allocation failure
                // leaves the two-element fiber intact on unwind.
                let mut vec = Vec::with_capacity(4);
                if let Self::Two([a, b]) = core::mem::take(self) {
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

    pub(crate) fn normalize(&mut self)
    where
        V: Ord,
    {
        match self {
            Self::Empty | Self::One(_) => {}
            Self::Two(pair) => match Ord::cmp(&pair[0], &pair[1]) {
                Ordering::Less => {}
                Ordering::Equal => {
                    if let Self::Two([first, _dup]) = core::mem::take(self) {
                        *self = Self::One(first);
                    }
                }
                Ordering::Greater => {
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

    pub(crate) fn remove_from_multi(&mut self, at: usize) -> V {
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

    pub(crate) fn into_vec(self) -> Vec<V> {
        match self {
            Self::Empty => Vec::new(),
            Self::One(value) => vec![value],
            Self::Two([a, b]) => vec![a, b],
            Self::Many(vec) => vec,
        }
    }

    pub(crate) fn pop_single(self) -> Option<V> {
        match self {
            Self::Empty => None,
            Self::One(value) => Some(value),
            Self::Two([a, _]) => Some(a),
            Self::Many(mut vec) => vec.pop(),
        }
    }

    #[inline]
    pub(crate) fn from_drained(iter: &mut alloc::vec::IntoIter<V>, len: usize) -> Self {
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

    #[cfg(feature = "std")]
    #[inline]
    pub(crate) fn drain_into(&mut self, target: &mut Vec<V>) {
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

    #[inline]
    pub(crate) fn move_into(self, target: &mut Vec<V>) {
        match self {
            Self::Empty => {}
            Self::One(value) => target.push(value),
            Self::Two([a, b]) => {
                target.push(a);
                target.push(b);
            }
            Self::Many(mut vec) => target.append(&mut vec),
        }
    }
}

impl<V: PartialEq> PartialEq for SmallFiber<V> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<V: Eq> Eq for SmallFiber<V> {}

impl<V: core::hash::Hash> core::hash::Hash for SmallFiber<V> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}

/// Streaming owned-fiber iterator over a consumed [`Csr`].
pub(crate) struct CsrFiberIter<V> {
    offsets: alloc::vec::IntoIter<usize>,
    values: alloc::vec::IntoIter<V>,
    prev: usize,
}

impl<V> Iterator for CsrFiberIter<V> {
    type Item = SmallFiber<V>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let end = self.offsets.next()?;
        let len = end - self.prev;
        self.prev = end;
        Some(SmallFiber::from_drained(&mut self.values, len))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.offsets.size_hint()
    }
}

impl<V> ExactSizeIterator for CsrFiberIter<V> {}
impl<V> FusedIterator for CsrFiberIter<V> {}

/// Compressed-sparse-row fibers: fiber `i` is
/// `values[offsets[i]..offsets[i + 1]]`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Csr<V> {
    // Invariants: `offsets` is empty when there is no fiber; otherwise it
    // starts at 0, is strictly ascending (no empty fiber), and ends at
    // `values.len()`.
    offsets: Box<[usize]>,
    values: Box<[V]>,
}

impl<V> Default for Csr<V> {
    fn default() -> Self {
        Self {
            offsets: Box::new([]),
            values: Box::new([]),
        }
    }
}

impl<V> Csr<V> {
    /// Concatenate nonempty fibers, given the total value count.
    pub(crate) fn from_fibers(fibers: impl Iterator<Item = SmallFiber<V>>, total: usize) -> Self {
        let mut builder = CsrBuilder::with_capacity(fibers.size_hint().0, total);
        for fiber in fibers {
            fiber.move_into(&mut builder.values);
            builder.close_fiber();
        }
        builder.finish()
    }

    /// Number of fibers.
    pub(crate) fn groups(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    /// Number of stored values.
    pub(crate) fn total(&self) -> usize {
        self.values.len()
    }

    /// Fiber `group`.
    ///
    /// # Panics
    /// If `group >= self.groups()`.
    #[inline]
    pub(crate) fn fiber(&self, group: usize) -> &[V] {
        &self.values[self.offsets[group]..self.offsets[group + 1]]
    }

    /// Stream owned fibers in group order without materializing an intermediate
    /// `Vec<Vec<V>>`.
    pub(crate) fn into_fiber_iter(self) -> CsrFiberIter<V> {
        let mut offsets = self.offsets.into_vec().into_iter();
        let prev = offsets.next().unwrap_or(0);
        CsrFiberIter {
            offsets,
            values: self.values.into_vec().into_iter(),
            prev,
        }
    }

    /// Consume into raw `(offsets, values)` slices without copying values.
    #[cfg(feature = "std")]
    pub(crate) fn into_parts(self) -> (Box<[usize]>, Box<[V]>) {
        (self.offsets, self.values)
    }
}

/// Appends fibers to a [`Csr`].
pub(crate) struct CsrBuilder<V> {
    offsets: Vec<usize>,
    pub(crate) values: Vec<V>,
}

impl<V> CsrBuilder<V> {
    pub(crate) fn with_capacity(groups: usize, total: usize) -> Self {
        let mut offsets = Vec::with_capacity(groups.saturating_add(1));
        offsets.push(0);
        Self {
            offsets,
            values: Vec::with_capacity(total),
        }
    }

    /// End the current fiber. The caller pushed at least one value to
    /// `values` since the last call.
    pub(crate) fn close_fiber(&mut self) {
        self.offsets.push(self.values.len());
    }

    pub(crate) fn finish(self) -> Csr<V> {
        let offsets = if self.offsets.len() <= 1 {
            Vec::new()
        } else {
            self.offsets
        };
        Csr {
            offsets: offsets.into_boxed_slice(),
            values: self.values.into_boxed_slice(),
        }
    }
}

/// Split entries sorted by key into their keys and fibers. Each fiber keeps
/// the first key representative and the entry order.
///
/// `finish_fiber(values, start)` runs once per fiber on its values
/// `values[start..]`, before the fiber is closed. It must leave at least one
/// value and must not touch `values[..start]`.
pub(crate) fn group_sorted<K: Ord, V>(
    entries: Vec<(K, V)>,
    finish_fiber: impl Fn(&mut Vec<V>, usize),
) -> (Vec<K>, Csr<V>) {
    if entries.is_empty() {
        return (Vec::new(), Csr::default());
    }
    let distinct = 1 + entries
        .windows(2)
        .filter(|w| w[0].0.cmp(&w[1].0) != Ordering::Equal)
        .count();
    let mut keys: Vec<K> = Vec::with_capacity(distinct);
    let mut builder = CsrBuilder::with_capacity(distinct, entries.len());
    let mut start = 0;
    for (key, value) in entries {
        if keys
            .last()
            .is_none_or(|last| last.cmp(&key) != Ordering::Equal)
        {
            if !keys.is_empty() {
                finish_fiber(&mut builder.values, start);
                builder.close_fiber();
                start = builder.values.len();
            }
            keys.push(key);
        }
        builder.values.push(value);
    }
    if !keys.is_empty() {
        finish_fiber(&mut builder.values, start);
        builder.close_fiber();
    }
    (keys, builder.finish())
}

/// Fiber finisher of a sequence multimap: keep entry order and duplicates.
pub(crate) fn keep_sequence<V>(_: &mut Vec<V>, _: usize) {}

/// Fiber finisher of a set multimap: sort `values[start..]` and keep the
/// first representative of each value. `values[..start]` is unchanged.
pub(crate) fn sort_dedup_tail<V: Ord>(values: &mut Vec<V>, start: usize) {
    values[start..].sort(); // stable: entry order kept among equals
    let mut kept = start;
    for read in start + 1..values.len() {
        if values[read].cmp(&values[kept]) != Ordering::Equal {
            kept += 1;
            values.swap(kept, read);
        }
    }
    values.truncate((kept + 1).min(values.len()));
}

/// Boolean relational join of `groups` (a relation `A -> {B}`) with `other`
/// (a relation `B -> {C}`): each `a` maps to every `c` reachable through
/// some `b`.
///
/// Returns the keys with a nonempty image, in the order of `groups`, and
/// their strictly ascending deduplicated fibers. Of several equivalent `c`
/// values, the result clones the first in `(b, c)` traversal order.
///
/// `other` may return a fiber in any order and with duplicates (a sequence
/// multimap does): the image is sorted and deduplicated here, so the result
/// is the join of the two supports.
pub(crate) fn compose_groups<'a, A, B, M>(
    groups: impl Iterator<Item = (&'a A, &'a [B])>,
    other: &'a M,
) -> (Vec<A>, Csr<M::Value>)
where
    A: Clone + 'a,
    B: 'a,
    M: MultimapSliceRef<B> + ?Sized,
    M::Value: Ord + Clone + 'a,
{
    let (lower, _) = groups.size_hint();
    let mut keys = Vec::with_capacity(lower);
    let mut builder = CsrBuilder::with_capacity(lower, lower);
    let mut image: Vec<&'a M::Value> = Vec::new();
    for (key, fiber) in groups {
        image.clear();
        for middle in fiber {
            image.extend(other.get_values(middle));
        }
        if image.is_empty() {
            continue;
        }
        image.sort(); // stable: traversal order kept among equals
        image.dedup_by(|later, first| Ord::cmp(*later, *first) == Ordering::Equal);
        builder
            .values
            .extend(image.iter().map(|value| (*value).clone()));
        builder.close_fiber();
        keys.push(key.clone());
    }
    (keys, builder.finish())
}
