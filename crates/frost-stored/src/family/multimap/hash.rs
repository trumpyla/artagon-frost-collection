//! Hash multimaps: a table from key to fiber index, over one value buffer
//! (frozen) or a slot per fiber (mutable). Freezing and thawing keep the
//! table and its hasher; neither rehashes a key.

use core::borrow::Borrow;
use core::fmt;
use core::hash::{BuildHasher, Hash};
use core::iter::FusedIterator;
use std::collections::{HashMap, hash_map};
use std::hash::RandomState;
use std::vec::Vec;

use super::{Csr, CsrBuilder, compose_groups, sort_dedup_tail};
use crate::SnapshotValue;
use crate::read::{BatchMultimapSliceRef, MultimapSliceRef};
use frost_core::__private::sealed;

// ===========================================================================
// Iterator
// ===========================================================================

enum Source<'a, V> {
    Csr(&'a Csr<V>),
    Slots(&'a [Vec<V>]),
}

/// `(key, fiber)` pairs of a hash multimap, in unspecified order.
pub struct HashFibers<'a, K, V> {
    index: hash_map::Iter<'a, K, usize>,
    source: Source<'a, V>,
}

impl<'a, K, V> Iterator for HashFibers<'a, K, V> {
    type Item = (&'a K, &'a [V]);
    fn next(&mut self) -> Option<Self::Item> {
        let (key, &at) = self.index.next()?;
        let fiber = match self.source {
            Source::Csr(csr) => csr.fiber(at),
            Source::Slots(slots) => slots[at].as_slice(),
        };
        Some((key, fiber))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.index.size_hint()
    }
}

impl<K, V> ExactSizeIterator for HashFibers<'_, K, V> {}
impl<K, V> FusedIterator for HashFibers<'_, K, V> {}

impl<K, V> Clone for HashFibers<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            index: self.index.clone(),
            source: match self.source {
                Source::Csr(csr) => Source::Csr(csr),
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
    // Invariant: `index` maps each key to a distinct fiber of `csr`, and
    // every fiber has a key.
    index: HashMap<K, usize, S>,
    csr: Csr<V>,
}

impl<K, V, S> FrozenCore<K, V, S> {
    fn iter(&self) -> HashFibers<'_, K, V> {
        HashFibers {
            index: self.index.iter(),
            source: Source::Csr(&self.csr),
        }
    }

    fn thaw(self) -> MutableCore<K, V, S> {
        let total = self.csr.total();
        MutableCore {
            index: self.index,
            slots: self.csr.into_fibers(),
            free: Vec::new(),
            total,
        }
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> FrozenCore<K, V, S> {
    /// Distinct `keys`, with `keys[i]` owning fiber `i` of `csr`.
    fn from_parts(keys: Vec<K>, csr: Csr<V>, hasher: S) -> Self {
        debug_assert_eq!(keys.len(), csr.groups());
        let mut index = HashMap::with_capacity_and_hasher(keys.len(), hasher);
        index.extend(
            keys.into_iter()
                .enumerate()
                .map(|(group, key)| (key, group)),
        );
        Self { index, csr }
    }

    fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        match self.index.get(key) {
            Some(&group) => self.csr.fiber(group),
            None => &[],
        }
    }
}

#[derive(Clone)]
struct MutableCore<K, V, S> {
    // Invariants: `index` maps each key to a distinct slot with a nonempty
    // fiber; every other slot is empty and listed in `free`; `total` is the
    // sum of the fiber lengths.
    index: HashMap<K, usize, S>,
    slots: Vec<Vec<V>>,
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
    fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        match self.index.get(key) {
            Some(&slot) => &self.slots[slot],
            None => &[],
        }
    }

    /// The fiber of `key`, created empty for a new key. The caller restores
    /// the invariant: it pushes a value to a new fiber.
    fn fiber_mut(&mut self, key: K) -> &mut Vec<V> {
        let slot = match self.index.entry(key) {
            hash_map::Entry::Occupied(entry) => *entry.get(),
            hash_map::Entry::Vacant(entry) => {
                let slot = self.free.pop().unwrap_or_else(|| {
                    self.slots.push(Vec::new());
                    self.slots.len() - 1
                });
                *entry.insert(slot)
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
        let fiber = self.fiber_mut(key);
        match fiber.binary_search(&value) {
            Ok(_) => false,
            Err(position) => {
                fiber.insert(position, value);
                self.total += 1;
                true
            }
        }
    }

    /// Sort every fiber and keep the first representative of each value.
    fn normalize(&mut self)
    where
        V: Ord,
    {
        self.total = 0;
        for fiber in &mut self.slots {
            sort_dedup_tail(fiber, 0);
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
        Some(fiber)
    }

    /// Remove `key` from the table and take its whole fiber. The slot and
    /// the total are consistent when this returns; no user `Drop` has run.
    ///
    /// A panic in a key hash or equality call leaves the map unchanged.
    fn detach<Q>(&mut self, key: &Q) -> Option<(K, Vec<V>)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (detached, slot) = self.index.remove_entry(key)?;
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
        let slot = *self.index.get(key)?;
        let fiber = &mut self.slots[slot];
        let at = position(fiber)?;
        if fiber.len() > 1 {
            let value = fiber.remove(at);
            self.total -= 1;
            return Some(value);
        }
        // The last value of the key. Detach the key and its whole fiber in
        // one step, so a hash or equality call that panics in this second
        // probe cannot leave an empty fiber for `freeze` to publish.
        let (detached, mut fiber) = self.detach(key)?;
        let value = fiber.pop();
        // The key's `Drop` runs last, after the slot and the total are
        // consistent again.
        drop(detached);
        value
    }

    /// Move every fiber into one buffer, in table order. The table is
    /// shrunk and re-pointed in place; no key is rehashed by this type.
    fn freeze(mut self) -> FrozenCore<K, V, S> {
        self.index.shrink_to_fit();
        let mut builder = CsrBuilder::with_capacity(self.index.len(), self.total);
        for (group, slot) in self.index.values_mut().enumerate() {
            builder.values.append(&mut self.slots[*slot]);
            builder.close_fiber();
            *slot = group;
        }
        FrozenCore {
            index: self.index,
            csr: builder.finish(),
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
            pub fn distinct_keys_len(&self) -> usize {
                self.0.index.len()
            }
            /// `true` when no key is present.
            pub fn is_empty(&self) -> bool {
                self.0.index.is_empty()
            }
            /// `(key, fiber)` pairs, in unspecified order. No fiber is
            /// empty.
            pub fn iter(&self) -> HashFibers<'_, K, V> {
                self.0.iter()
            }
            /// The hasher.
            pub fn hasher(&self) -> &S {
                self.0.index.hasher()
            }
        }

        impl<K: Eq + Hash, V, S: BuildHasher> $name<K, V, S> {
            /// The fiber of `key`; empty when `key` is absent. No
            /// allocation.
            pub fn get_values<Q>(&self, key: &Q) -> &[V]
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.0.get_values(key)
            }

            /// `true` if `key` has a fiber.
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
            pub fn total_values_len(&self) -> usize {
                self.0.csr.total()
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
                    csr: Csr::default(),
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
            /// Remove `key` and return its fiber.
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
        MutableHashMultimap::from_iter_with_hasher(iter, hasher).freeze()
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
        MutableHashSetMultimap::from_iter_with_hasher(iter, hasher).freeze()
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
        let mut core = MutableCore::with_hasher(hasher);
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
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}
