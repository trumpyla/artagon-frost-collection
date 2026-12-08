//! Frozen prefix map.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;
use core::marker::PhantomData;
use core::mem::size_of;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{BatchValueRef, Len, PrefixCount, PrefixMapLookup, ValueRef};
use frost_core::{NotSortedUnique, Rejected, SnapshotValue};

use crate::Shared;
use crate::error::{PrefixBuildError, first_unsorted};
use crate::key::{PrefixBytes, PrefixKey, PrefixQuery, key_from_bytes, query_from_bytes};
use crate::set::{FrozenPrefixSet, Keys, capacity_panic, empty_trie, shared_trie_bytes};
use crate::trie::{CapacityExceeded, Cursor, Prefixes, Trie};

/// A frozen map from byte-string or UTF-8 keys to values, stored as a
/// compressed radix trie and one value slice in ascending key order.
///
/// Because values follow key order, the values of every key that starts with
/// a prefix form one contiguous slice:
/// [`values_with_prefix`](Self::values_with_prefix) borrows it without
/// allocating. [`keys_set`](Self::keys_set) returns a [`FrozenPrefixSet`]
/// that shares the trie without copying keys.
///
/// ```
/// use frost_trie::FrozenPrefixMap;
///
/// let map: FrozenPrefixMap<String, u32> = [("a/b", 2), ("a", 1), ("b", 3), ("a/c", 4)]
///     .into_iter()
///     .map(|(k, v)| (String::from(k), v))
///     .collect();
/// assert_eq!(map.get("a/b"), Some(&2));
/// assert_eq!(map.values_with_prefix("a"), &[1, 2, 4]);
/// assert_eq!(map.longest_prefix_entry("a/bc"), Some(("a/b", &2)));
/// assert_eq!(map.longest_prefix_entry("a/x"), Some(("a", &1)));
/// let keys = map.keys_set();
/// assert!(map.shares_storage_with(&keys));
/// assert_eq!(keys.prefix_count("a/"), 2);
/// ```
pub struct FrozenPrefixMap<K, V> {
    trie: Shared<Trie>,
    values: Box<[V]>,
    key: PhantomData<fn() -> K>,
}

impl<K: PrefixKey, V> FrozenPrefixMap<K, V> {
    /// An empty map.
    #[must_use]
    pub fn new() -> Self {
        Self {
            trie: Shared::new(empty_trie()),
            values: Box::new([]),
            key: PhantomData,
        }
    }

    fn from_sorted_unique_unchecked(
        entries: Vec<(K, V)>,
    ) -> Result<Self, (Vec<(K, V)>, CapacityExceeded)> {
        match Trie::build(entries.len(), |i| entries[i].0.prefix_bytes()) {
            Ok(trie) => Ok(Self {
                trie: Shared::new(trie),
                values: entries.into_iter().map(|(_, value)| value).collect(),
                key: PhantomData,
            }),
            Err(error) => Err((entries, error)),
        }
    }

    /// Builds the map from entries whose keys strictly ascend in byte order.
    ///
    /// # Errors
    /// Returns the entries unchanged, in their allocation and with no key or
    /// value dropped, when two neighbouring keys are out of order or equal,
    /// or when the trie would exceed its `u32` capacity.
    pub fn try_from_sorted_unique(
        entries: Vec<(K, V)>,
    ) -> Result<Self, Rejected<Vec<(K, V)>, PrefixBuildError>> {
        if let Some(index) = first_unsorted(&entries, |entry| entry.0.prefix_bytes()) {
            let error = PrefixBuildError::NotSortedUnique(NotSortedUnique::new(index));
            return Err(rejected(entries, error));
        }
        Self::from_sorted_unique_unchecked(entries)
            .map_err(|(entries, _)| rejected(entries, PrefixBuildError::CapacityExceeded))
    }

    /// Number of entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// `true` when the map holds no entry.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Value of the key with the bytes of `query`.
    #[inline]
    pub fn get<Q: ?Sized + PrefixBytes>(&self, query: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.trie
            .rank_of(query.prefix_bytes())
            .map(|rank| &self.values[rank])
    }

    /// `true` when a key with the bytes of `query` is stored.
    #[inline]
    pub fn contains_key<Q: ?Sized + PrefixBytes>(&self, query: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.trie.rank_of(query.prefix_bytes()).is_some()
    }

    /// Longest stored key that is a prefix of `query`, as a slice of
    /// `query`, and its value.
    #[inline]
    pub fn longest_prefix_entry<'q>(&self, query: &'q K::Query) -> Option<(&'q K::Query, &V)> {
        self.trie
            .prefixes(query.prefix_bytes())
            .last()
            .map(|(len, rank)| (query.prefix_slice(len), &self.values[rank]))
    }

    /// Stored keys that are prefixes of `query`, shortest first, as slices of
    /// `query`, with their values. Allocates nothing.
    #[inline]
    pub fn common_prefix_entries<'m, 'q>(
        &'m self,
        query: &'q K::Query,
    ) -> CommonPrefixEntries<'m, 'q, K::Query, V> {
        CommonPrefixEntries {
            inner: self.trie.prefixes(query.prefix_bytes()),
            query,
            values: &self.values,
        }
    }

    /// Number of keys that start with `prefix`.
    #[inline]
    pub fn prefix_count<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> usize
    where
        K: Borrow<Q>,
    {
        self.trie.prefix_range(prefix.prefix_bytes()).len()
    }

    /// Values of the keys that start with `prefix`, in ascending key order,
    /// as one borrowed slice. Its length is
    /// [`prefix_count`](Self::prefix_count).
    #[inline]
    pub fn values_with_prefix<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> &[V]
    where
        K: Borrow<Q>,
    {
        &self.values[self.trie.prefix_range(prefix.prefix_bytes())]
    }

    /// Keys that start with `prefix`, rebuilt in ascending byte order.
    pub fn keys_with_prefix<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> Keys<'_, K>
    where
        K: Borrow<Q>,
    {
        Keys::new(self.trie.cursor(prefix.prefix_bytes(), Vec::new()))
    }

    /// Entries whose keys start with `prefix`, keys rebuilt, ascending.
    pub fn entries_with_prefix<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> Iter<'_, K, V>
    where
        K: Borrow<Q>,
    {
        Iter {
            cursor: self.trie.cursor(prefix.prefix_bytes(), Vec::new()),
            values: &self.values,
            key: PhantomData,
        }
    }

    /// Calls `visit` with each entry whose key starts with `prefix`,
    /// ascending, the key borrowed from `buf`.
    ///
    /// The call allocates nothing when `buf.capacity() >= self.max_key_len()`.
    pub fn for_each_entry_with_prefix<Q: ?Sized + PrefixBytes>(
        &self,
        prefix: &Q,
        buf: &mut Vec<u8>,
        mut visit: impl FnMut(&K::Query, &V),
    ) where
        K: Borrow<Q>,
    {
        let mut cursor = self
            .trie
            .cursor(prefix.prefix_bytes(), core::mem::take(buf));
        while let Some((bytes, rank)) = cursor.advance() {
            visit(query_from_bytes::<K>(bytes), &self.values[rank]);
        }
        *buf = cursor.into_buf();
    }

    /// Every entry, keys rebuilt, in ascending key order.
    pub fn iter(&self) -> Iter<'_, K, V> {
        Iter {
            cursor: self.trie.cursor(&[], Vec::new()),
            values: &self.values,
            key: PhantomData,
        }
    }

    /// Every key, rebuilt, in ascending order.
    pub fn keys(&self) -> Keys<'_, K> {
        Keys::new(self.trie.cursor(&[], Vec::new()))
    }

    /// Every value, in ascending key order.
    #[inline]
    pub fn values(&self) -> &[V] {
        &self.values
    }

    /// The keys as a set that shares this map's trie. Copies no key and
    /// allocates nothing.
    #[inline]
    pub fn keys_set(&self) -> FrozenPrefixSet<K> {
        FrozenPrefixSet::from_trie(Shared::clone(&self.trie))
    }

    /// `true` when `set` uses this map's trie allocation.
    #[inline]
    pub fn shares_storage_with(&self, set: &FrozenPrefixSet<K>) -> bool {
        Shared::ptr_eq(&self.trie, &set.trie)
    }

    /// Length in bytes of the longest key.
    #[inline]
    pub fn max_key_len(&self) -> usize {
        self.trie.max_key_len()
    }

    /// Bytes retained by this map: the handle, the shared trie, and the value
    /// slice. Memory that values own elsewhere is not counted.
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>() + shared_trie_bytes(&self.trie) + size_of::<V>() * self.values.len()
    }

    /// Applies `f` to every value; the result shares this map's trie.
    pub fn map_values<W>(self, f: impl FnMut(V) -> W) -> FrozenPrefixMap<K, W> {
        FrozenPrefixMap {
            trie: self.trie,
            values: self.values.into_vec().into_iter().map(f).collect(),
            key: PhantomData,
        }
    }
}

impl<K: PrefixKey, V> Default for FrozenPrefixMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V: Clone> Clone for FrozenPrefixMap<K, V> {
    fn clone(&self) -> Self {
        Self {
            trie: Shared::clone(&self.trie),
            values: self.values.clone(),
            key: PhantomData,
        }
    }
}

impl<K: PrefixKey, V> FromIterator<(K, V)> for FrozenPrefixMap<K, V> {
    /// Collects entries in any order. Of entries with equal keys the last
    /// value is kept, as `BTreeMap` does.
    ///
    /// # Panics
    /// Panics when the trie would exceed its `u32` capacity.
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut entries: Vec<(K, V)> = iter.into_iter().collect();
        entries.sort_by(|a, b| a.0.prefix_bytes().cmp(b.0.prefix_bytes()));
        let mut unique: Vec<(K, V)> = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            match unique.last_mut() {
                Some(last) if last.0.prefix_bytes() == key.prefix_bytes() => last.1 = value,
                _ => unique.push((key, value)),
            }
        }
        Self::from_sorted_unique_unchecked(unique).unwrap_or_else(|(_, e)| capacity_panic(e))
    }
}

impl<K, V: PartialEq> PartialEq for FrozenPrefixMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        (Shared::ptr_eq(&self.trie, &other.trie) || self.trie == other.trie)
            && self.values == other.values
    }
}

impl<K, V: Eq> Eq for FrozenPrefixMap<K, V> {}

impl<K, V: Hash> Hash for FrozenPrefixMap<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.trie.hash(state);
        self.values.hash(state);
    }
}

impl<K: PrefixKey + fmt::Debug, V: fmt::Debug> fmt::Debug for FrozenPrefixMap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a, K: PrefixKey, V> IntoIterator for &'a FrozenPrefixMap<K, V> {
    type Item = (K, &'a V);
    type IntoIter = Iter<'a, K, V>;

    fn into_iter(self) -> Iter<'a, K, V> {
        self.iter()
    }
}

impl<K, V> sealed::SnapshotValue for FrozenPrefixMap<K, V> {}
impl<K, V> SnapshotValue for FrozenPrefixMap<K, V> {}

impl<K: PrefixKey, V> Len for FrozenPrefixMap<K, V> {
    #[inline]
    fn len(&self) -> usize {
        self.values.len()
    }
}

impl<K: PrefixKey, V, Q: ?Sized + PrefixBytes> ValueRef<Q> for FrozenPrefixMap<K, V>
where
    K: Borrow<Q>,
{
    type Value = V;

    #[inline]
    fn get_ref(&self, query: &Q) -> Option<&V> {
        self.get(query)
    }
}

impl<K: PrefixKey, V, Q: ?Sized + PrefixBytes> BatchValueRef<Q> for FrozenPrefixMap<K, V> where
    K: Borrow<Q>
{
}

impl<K: PrefixKey, V, Q: ?Sized + PrefixBytes> PrefixCount<Q> for FrozenPrefixMap<K, V>
where
    K: Borrow<Q>,
{
    #[inline]
    fn prefix_count(&self, prefix: &Q) -> usize {
        self.trie.prefix_range(prefix.prefix_bytes()).len()
    }
}

impl<K: PrefixKey, V> PrefixMapLookup<K::Query> for FrozenPrefixMap<K, V> {
    #[inline]
    fn longest_prefix_entry<'q>(&self, query: &'q K::Query) -> Option<(&'q K::Query, &V)> {
        Self::longest_prefix_entry(self, query)
    }

    #[inline]
    fn values_with_prefix(&self, prefix: &K::Query) -> &[V] {
        Self::values_with_prefix(self, prefix)
    }
}

/// Stored prefixes of a query with their values, shortest first.
///
/// Returned by [`FrozenPrefixMap::common_prefix_entries`]; it allocates
/// nothing.
pub struct CommonPrefixEntries<'m, 'q, Q: ?Sized, V> {
    inner: Prefixes<'m, 'q>,
    query: &'q Q,
    values: &'m [V],
}

impl<Q: ?Sized, V> fmt::Debug for CommonPrefixEntries<'_, '_, Q, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommonPrefixEntries")
            .finish_non_exhaustive()
    }
}

impl<'m, 'q, Q: ?Sized + PrefixQuery, V> Iterator for CommonPrefixEntries<'m, 'q, Q, V> {
    type Item = (&'q Q, &'m V);

    #[inline]
    fn next(&mut self) -> Option<(&'q Q, &'m V)> {
        self.inner
            .next()
            .map(|(len, rank)| (self.query.prefix_slice(len), &self.values[rank]))
    }
}

impl<Q: ?Sized + PrefixQuery, V> FusedIterator for CommonPrefixEntries<'_, '_, Q, V> {}

/// Entries with rebuilt keys, in ascending key order.
pub struct Iter<'a, K, V> {
    cursor: Cursor<'a>,
    values: &'a [V],
    key: PhantomData<fn() -> K>,
}

impl<K, V> fmt::Debug for Iter<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Iter")
            .field("remaining", &self.cursor.remaining())
            .finish_non_exhaustive()
    }
}

impl<'a, K: PrefixKey, V> Iterator for Iter<'a, K, V> {
    type Item = (K, &'a V);

    fn next(&mut self) -> Option<(K, &'a V)> {
        let values = self.values;
        self.cursor
            .advance()
            .map(|(bytes, rank)| (key_from_bytes(bytes), &values[rank]))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.cursor.remaining();
        (remaining, Some(remaining))
    }
}

impl<K: PrefixKey, V> ExactSizeIterator for Iter<'_, K, V> {}
impl<K: PrefixKey, V> FusedIterator for Iter<'_, K, V> {}
