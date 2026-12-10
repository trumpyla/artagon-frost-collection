//! Ordered multimaps: a sorted key slice over one value buffer (frozen), or
//! a tree of fibers (mutable).

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, btree_map};
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::iter::FusedIterator;
use core::ops::Range;

use super::{Csr, SmallFiber, compose_groups, group_sorted, keep_sequence, sort_dedup_tail};
use crate::SnapshotValue;
use crate::iter::wrap_iter;
use crate::read::{BatchMultimapSliceRef, MultimapSliceRef};
use frost_core::__private::sealed;

// ===========================================================================
// Iterators
// ===========================================================================

/// Ascending `(key, fiber)` pairs of a frozen ordered multimap.
pub struct OrderedFibers<'a, K, V> {
    keys: &'a [K],
    csr: &'a Csr<V>,
    groups: Range<usize>,
}

impl<'a, K, V> OrderedFibers<'a, K, V> {
    #[inline]
    fn at(&self, group: usize) -> (&'a K, &'a [V]) {
        (&self.keys[group], self.csr.fiber(group))
    }
}

impl<'a, K, V> Iterator for OrderedFibers<'a, K, V> {
    type Item = (&'a K, &'a [V]);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.groups.next().map(|group| self.at(group))
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.groups.size_hint()
    }
    #[inline]
    fn fold<B, F>(self, mut init: B, mut f: F) -> B
    where
        Self: Sized,
        F: FnMut(B, Self::Item) -> B,
    {
        for group in self.groups {
            init = f(init, (&self.keys[group], self.csr.fiber(group)));
        }
        init
    }
}

impl<K, V> DoubleEndedIterator for OrderedFibers<'_, K, V> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.groups.next_back().map(|group| self.at(group))
    }
}

impl<K, V> ExactSizeIterator for OrderedFibers<'_, K, V> {}
impl<K, V> FusedIterator for OrderedFibers<'_, K, V> {}

impl<K, V> Clone for OrderedFibers<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys,
            csr: self.csr,
            groups: self.groups.clone(),
        }
    }
}

impl<K, V> fmt::Debug for OrderedFibers<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrderedFibers").finish_non_exhaustive()
    }
}

type TreeFiber<'a, K, V> = fn((&'a K, &'a SmallFiber<V>)) -> (&'a K, &'a [V]);
type TreeFibers<'a, K, V> =
    core::iter::Map<btree_map::Iter<'a, K, SmallFiber<V>>, TreeFiber<'a, K, V>>;

fn tree_fiber<'a, K, V>((key, fiber): (&'a K, &'a SmallFiber<V>)) -> (&'a K, &'a [V]) {
    (key, fiber.as_slice())
}

wrap_iter! {
    /// Ascending `(key, fiber)` pairs of a mutable ordered multimap.
    pub struct MutableOrderedFibers<'a, K, V>(TreeFibers<'a, K, V>) -> (&'a K, &'a [V]);
    double, exact, clone
}

// ===========================================================================
// Representations
// ===========================================================================

#[derive(Clone, PartialEq, Eq, Hash)]
struct FrozenCore<K, V> {
    // Invariant: strictly ascending by `K: Ord`; `keys[i]` owns fiber `i`.
    keys: Box<[K]>,
    csr: Csr<V>,
}

impl<K, V> FrozenCore<K, V> {
    fn from_parts(keys: Vec<K>, csr: Csr<V>) -> Self {
        debug_assert_eq!(keys.len(), csr.groups());
        Self {
            keys: keys.into_boxed_slice(),
            csr,
        }
    }

    /// Stable sort by key, then split into fibers.
    fn from_entries(mut entries: Vec<(K, V)>, finish_fiber: impl Fn(&mut Vec<V>, usize)) -> Self
    where
        K: Ord,
    {
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let (keys, csr) = group_sorted(entries, finish_fiber);
        Self::from_parts(keys, csr)
    }

    fn iter(&self) -> OrderedFibers<'_, K, V> {
        OrderedFibers {
            keys: &self.keys,
            csr: &self.csr,
            groups: 0..self.keys.len(),
        }
    }

    #[inline]
    fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let Some((cand, group)) =
            crate::family::ordered_search::candidate_ref_and_index(&self.keys, |k| {
                k.borrow().cmp(key)
            })
        else {
            return &[];
        };
        if cand.borrow().cmp(key) == core::cmp::Ordering::Equal {
            self.csr.fiber(group)
        } else {
            &[]
        }
    }

    fn thaw(self) -> MutableCore<K, V>
    where
        K: Ord,
    {
        let total = self.csr.total();
        let fibers = self
            .keys
            .into_vec()
            .into_iter()
            .zip(self.csr.into_fiber_iter())
            .collect();
        MutableCore { fibers, total }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MutableCore<K, V> {
    // Invariants: no fiber is empty; `total` is the sum of the fiber lengths.
    fibers: BTreeMap<K, SmallFiber<V>>,
    total: usize,
}

impl<K, V> MutableCore<K, V> {
    const fn new() -> Self {
        Self {
            fibers: BTreeMap::new(),
            total: 0,
        }
    }

    fn iter(&self) -> MutableOrderedFibers<'_, K, V> {
        let project: TreeFiber<'_, K, V> = tree_fiber;
        MutableOrderedFibers(self.fibers.iter().map(project))
    }

    fn freeze(self) -> FrozenCore<K, V> {
        let mut keys = Vec::with_capacity(self.fibers.len());
        let fibers = self.fibers.into_iter().map(|(key, fiber)| {
            keys.push(key);
            fiber
        });
        let csr = Csr::from_fibers(fibers, self.total);
        FrozenCore::from_parts(keys, csr)
    }
}

impl<K: Ord, V> MutableCore<K, V> {
    fn get_values<Q>(&self, key: &Q) -> &[V]
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.fibers.get(key).map_or(&[][..], SmallFiber::as_slice)
    }

    /// Append `value` to the fiber of `key`.
    fn push(&mut self, key: K, value: V) {
        self.fibers.entry(key).or_default().push(value);
        self.total += 1;
    }

    /// Insert `value` into the sorted fiber of `key` unless an equal value
    /// is present.
    fn insert_sorted(&mut self, key: K, value: V) -> bool
    where
        V: Ord,
    {
        let inserted = self.fibers.entry(key).or_default().insert_sorted(value);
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
        for fiber in self.fibers.values_mut() {
            fiber.normalize();
            self.total += fiber.len();
        }
    }

    fn remove_key<Q>(&mut self, key: &Q) -> Option<Vec<V>>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let (detached, fiber) = self.fibers.remove_entry(key)?;
        self.total -= fiber.len();
        // The key's `Drop` runs last, after the total is exact again.
        drop(detached);
        Some(fiber.into_vec())
    }

    /// Remove the value at the index `position` selects in the fiber of
    /// `key`, and the key when that empties the fiber.
    ///
    /// A panic in a key comparison or in `position` leaves the map
    /// unchanged: a singleton fiber stays whole until its entry is detached.
    fn remove_at<Q>(&mut self, key: &Q, position: impl FnOnce(&[V]) -> Option<usize>) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let fiber = self.fibers.get_mut(key)?;
        let at = position(fiber.as_slice())?;
        if fiber.len() > 1 {
            let value = fiber.remove_from_multi(at);
            self.total -= 1;
            return Some(value);
        }
        // The last value of the key. Detach the key and its whole fiber in
        // one step, so a comparison that panics in this second search cannot
        // leave an empty fiber for `freeze` to publish.
        let (detached, fiber) = self.fibers.remove_entry(key)?;
        self.total -= fiber.len();
        let value = fiber.pop_single();
        // The key's `Drop` runs last, after the total is exact again.
        drop(detached);
        value
    }
}

// ===========================================================================
// Shared public surface
// ===========================================================================

macro_rules! frozen_common {
    ($name:ident) => {
        impl<K, V> $name<K, V> {
            /// Number of keys.
            pub fn distinct_keys_len(&self) -> usize {
                self.0.keys.len()
            }
            /// Number of stored values over all fibers.
            pub fn total_values_len(&self) -> usize {
                self.0.csr.total()
            }
            /// `true` when no key is present.
            pub fn is_empty(&self) -> bool {
                self.0.keys.is_empty()
            }
            /// Ascending `(key, fiber)` pairs. No fiber is empty.
            pub fn iter(&self) -> OrderedFibers<'_, K, V> {
                self.0.iter()
            }
            /// Ascending keys.
            pub fn keys(&self) -> &[K] {
                &self.0.keys
            }
        }

        impl<K: Ord, V> $name<K, V> {
            /// The fiber of `key`; empty when `key` is absent. O(log n), no
            /// allocation.
            #[inline]
            pub fn get_values<Q>(&self, key: &Q) -> &[V]
            where
                K: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.0.get_values(key)
            }

            /// `true` if `key` has a fiber.
            #[inline]
            pub fn contains_key<Q>(&self, key: &Q) -> bool
            where
                K: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                !self.0.get_values(key).is_empty()
            }
        }

        impl<K, V, Q> MultimapSliceRef<Q> for $name<K, V>
        where
            K: Ord + Borrow<Q>,
            Q: Ord + ?Sized,
        {
            type Value = V;
            #[inline]
            fn get_values(&self, query: &Q) -> &[V] {
                self.0.get_values(query)
            }
        }

        /// The provided batch methods: one length check, then one lookup
        /// per query, in caller order.
        impl<K, V, Q> BatchMultimapSliceRef<Q> for $name<K, V>
        where
            K: Ord + Borrow<Q>,
            Q: Ord + ?Sized,
        {
        }

        impl<K, V> Default for $name<K, V> {
            fn default() -> Self {
                Self(FrozenCore::from_parts(Vec::new(), Csr::default()))
            }
        }

        impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for $name<K, V> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map().entries(self.iter()).finish()
            }
        }

        impl<'a, K, V> IntoIterator for &'a $name<K, V> {
            type Item = (&'a K, &'a [V]);
            type IntoIter = OrderedFibers<'a, K, V>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter()
            }
        }

        impl<K, V> sealed::SnapshotValue for $name<K, V> {}
        impl<K, V> SnapshotValue for $name<K, V> {}
    };
}

macro_rules! mutable_common {
    ($name:ident) => {
        impl<K, V> $name<K, V> {
            /// Empty; does not allocate.
            pub const fn new() -> Self {
                Self(MutableCore::new())
            }
            /// Number of keys.
            pub fn distinct_keys_len(&self) -> usize {
                self.0.fibers.len()
            }
            /// Number of stored values over all fibers.
            pub fn total_values_len(&self) -> usize {
                self.0.total
            }
            /// `true` when no key is present.
            pub fn is_empty(&self) -> bool {
                self.0.fibers.is_empty()
            }
            /// Remove every key.
            ///
            /// The map is empty before a key or a value is dropped: if a
            /// `Drop` panics, the map stays empty with a zero total.
            pub fn clear(&mut self) {
                drop(core::mem::replace(&mut self.0, MutableCore::new()));
            }
            /// Ascending `(key, fiber)` pairs. No fiber is empty.
            pub fn iter(&self) -> MutableOrderedFibers<'_, K, V> {
                self.0.iter()
            }
        }

        impl<K: Ord, V> $name<K, V> {
            /// The fiber of `key`; empty when `key` is absent. No allocation.
            pub fn get_values<Q>(&self, key: &Q) -> &[V]
            where
                K: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.0.get_values(key)
            }

            /// `true` if `key` has a fiber.
            pub fn contains_key<Q>(&self, key: &Q) -> bool
            where
                K: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.0.fibers.contains_key(key)
            }

            /// Remove `key` and return its fiber.
            ///
            /// Fibers stored inline (1 or 2 values) allocate a `Vec<V>` when
            /// returned.
            pub fn remove_key<Q>(&mut self, key: &Q) -> Option<Vec<V>>
            where
                K: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.0.remove_key(key)
            }
        }

        impl<K, V, Q> MultimapSliceRef<Q> for $name<K, V>
        where
            K: Ord + Borrow<Q>,
            Q: Ord + ?Sized,
        {
            type Value = V;
            fn get_values(&self, query: &Q) -> &[V] {
                self.0.get_values(query)
            }
        }

        /// The provided batch methods: one length check, then one lookup
        /// per query, in caller order.
        impl<K, V, Q> BatchMultimapSliceRef<Q> for $name<K, V>
        where
            K: Ord + Borrow<Q>,
            Q: Ord + ?Sized,
        {
        }

        impl<K, V> Default for $name<K, V> {
            fn default() -> Self {
                Self::new()
            }
        }

        impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for $name<K, V> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map().entries(self.iter()).finish()
            }
        }

        impl<'a, K, V> IntoIterator for &'a $name<K, V> {
            type Item = (&'a K, &'a [V]);
            type IntoIter = MutableOrderedFibers<'a, K, V>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter()
            }
        }
    };
}

// ===========================================================================
// Sequence fibers
// ===========================================================================

/// Frozen ordered multimap with sequence fibers: strictly ascending keys,
/// and for each key its values in insertion order, with duplicates.
///
/// The [module contract](super) applies. One buffer holds every value.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenOrderedMultimap;
/// let m: FrozenOrderedMultimap<&str, i32> =
///     [("k", 2), ("j", 7), ("k", 1), ("k", 2)].into_iter().collect();
/// assert_eq!(m.get_values("k"), &[2, 1, 2]);
/// assert_eq!(m.get_values("absent"), &[] as &[i32]);
/// assert_eq!((m.distinct_keys_len(), m.total_values_len()), (2, 4));
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct FrozenOrderedMultimap<K, V>(FrozenCore<K, V>);

frozen_common!(FrozenOrderedMultimap);

impl<K: Ord, V> FrozenOrderedMultimap<K, V> {
    /// Back to the paired mutable family. O(n) bulk build.
    #[must_use]
    pub fn thaw(self) -> MutableOrderedMultimap<K, V> {
        MutableOrderedMultimap(self.0.thaw())
    }
}

/// Values of equivalent keys form one fiber in iteration order; the first
/// key representative is kept. O(n log n).
impl<K: Ord, V> FromIterator<(K, V)> for FrozenOrderedMultimap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self(FrozenCore::from_entries(
            iter.into_iter().collect(),
            keep_sequence,
        ))
    }
}

/// Mutable ordered multimap with sequence fibers and a private tree
/// representation.
///
/// The [module contract](super) applies. `freeze` creates its sole frozen
/// partner, [`FrozenOrderedMultimap`].
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableOrderedMultimap;
/// let mut m = MutableOrderedMultimap::new();
/// m.insert("k", 2);
/// m.insert("k", 1);
/// assert_eq!(m.get_values("k"), &[2, 1]);
/// assert_eq!(m.remove_value("k", &2), Some(2));
/// assert_eq!(m.pop_value("k"), Some(1));
/// assert!(!m.contains_key("k"));               // an empty fiber is absent
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MutableOrderedMultimap<K, V>(MutableCore<K, V>);

mutable_common!(MutableOrderedMultimap);

impl<K: Ord, V> MutableOrderedMultimap<K, V> {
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
        Q: Ord + ?Sized,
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
        Q: Ord + ?Sized,
    {
        self.0.remove_at(key, |fiber| fiber.len().checked_sub(1))
    }

    /// Freeze into [`FrozenOrderedMultimap`]: O(n) flatten, no comparisons.
    #[must_use]
    pub fn freeze(self) -> FrozenOrderedMultimap<K, V> {
        FrozenOrderedMultimap(self.0.freeze())
    }
}

impl<K: Ord, V> FromIterator<(K, V)> for MutableOrderedMultimap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut map = Self::new();
        map.extend(iter);
        map
    }
}

impl<K: Ord, V> Extend<(K, V)> for MutableOrderedMultimap<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

// ===========================================================================
// Set fibers
// ===========================================================================

/// Frozen ordered multimap with set fibers: strictly ascending keys, and for
/// each key its distinct values, strictly ascending by `V: Ord`.
///
/// The [module contract](super) applies. One buffer holds every value. The
/// type is a finite relation from `K` to `V`; [`compose`](Self::compose)
/// joins two relations.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenOrderedSetMultimap;
/// let m: FrozenOrderedSetMultimap<&str, i32> =
///     [("k", 2), ("k", 1), ("k", 2)].into_iter().collect();
/// assert_eq!(m.get_values("k"), &[1, 2]);
/// assert_eq!((m.distinct_keys_len(), m.total_values_len()), (1, 2));
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct FrozenOrderedSetMultimap<K, V>(FrozenCore<K, V>);

frozen_common!(FrozenOrderedSetMultimap);

impl<K: Ord, V> FrozenOrderedSetMultimap<K, V> {
    /// `true` if `key` is related to `value`. Two binary searches.
    pub fn contains_entry<Q, R>(&self, key: &Q, value: &R) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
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
    /// its set of values.
    ///
    /// ```
    /// # extern crate frost_stored as frost;
    /// use frost::family::FrozenOrderedSetMultimap;
    /// let r: FrozenOrderedSetMultimap<&str, u8> =
    ///     [("a", 1), ("a", 2), ("b", 3)].into_iter().collect();
    /// let s: FrozenOrderedSetMultimap<u8, char> =
    ///     [(1, 'x'), (2, 'x'), (2, 'y')].into_iter().collect();
    /// let rs = r.compose(&s);
    /// assert_eq!(rs.get_values("a"), &['x', 'y']);   // both paths to 'x' give one 'x'
    /// assert!(!rs.contains_key("b"));                // 3 relates to nothing
    /// ```
    pub fn compose<M>(&self, other: &M) -> FrozenOrderedSetMultimap<K, M::Value>
    where
        K: Clone,
        M: MultimapSliceRef<V> + ?Sized,
        M::Value: Ord + Clone,
    {
        // The kept keys are a subsequence of `self`'s, so still ascending.
        let (keys, csr) = compose_groups(self.iter(), other);
        FrozenOrderedSetMultimap(FrozenCore::from_parts(keys, csr))
    }

    /// Back to the paired mutable family. O(n) bulk build.
    #[must_use]
    pub fn thaw(self) -> MutableOrderedSetMultimap<K, V> {
        MutableOrderedSetMultimap(self.0.thaw())
    }
}

/// Values of equivalent keys form one ascending fiber; the first key
/// representative, and the first representative of each value, are kept.
/// O(n log n).
impl<K: Ord, V: Ord> FromIterator<(K, V)> for FrozenOrderedSetMultimap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self(FrozenCore::from_entries(
            iter.into_iter().collect(),
            sort_dedup_tail,
        ))
    }
}

/// Mutable ordered multimap with set fibers and a private tree
/// representation.
///
/// The [module contract](super) applies. `freeze` creates its sole frozen
/// partner, [`FrozenOrderedSetMultimap`].
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableOrderedSetMultimap;
/// let mut m = MutableOrderedSetMultimap::new();
/// assert!(m.insert("k", 2));
/// assert!(m.insert("k", 1));
/// assert!(!m.insert("k", 2));                  // already related
/// assert_eq!(m.get_values("k"), &[1, 2]);
/// assert_eq!(m.remove_value("k", &1), Some(1));
/// assert_eq!(m.remove_value("k", &2), Some(2));
/// assert!(m.is_empty());                       // an empty fiber is absent
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MutableOrderedSetMultimap<K, V>(MutableCore<K, V>);

mutable_common!(MutableOrderedSetMultimap);

impl<K: Ord, V: Ord> MutableOrderedSetMultimap<K, V> {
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
        Q: Ord + ?Sized,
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
        Q: Ord + ?Sized,
        V: Borrow<R>,
        R: Ord + ?Sized,
    {
        self.get_values(key)
            .binary_search_by(|held| held.borrow().cmp(value))
            .is_ok()
    }
}

impl<K, V> MutableOrderedSetMultimap<K, V> {
    /// Freeze into [`FrozenOrderedSetMultimap`]: O(n) flatten, no
    /// comparisons.
    #[must_use]
    pub fn freeze(self) -> FrozenOrderedSetMultimap<K, V> {
        FrozenOrderedSetMultimap(self.0.freeze())
    }
}

impl<K: Ord, V: Ord> FromIterator<(K, V)> for MutableOrderedSetMultimap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut core = MutableCore::new();
        for (key, value) in iter {
            core.push(key, value);
        }
        core.normalize();
        Self(core)
    }
}

impl<K: Ord, V: Ord> Extend<(K, V)> for MutableOrderedSetMultimap<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}
