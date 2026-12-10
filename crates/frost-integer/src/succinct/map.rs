//! [`FrozenEliasFanoMap`]: values in key order beside a shared
//! [`FrozenEliasFanoSet`] of keys.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::hash::{Hash, Hasher};

use frost_core::__private::{rejected, sealed};
use frost_core::read::{BatchValueRef, Len, LookupValue, RankSelect, ValueRef};
use frost_domain::{MachineWord, WordCodec};

use super::elias_fano::{
    EliasFanoError, FrozenEliasFanoSet, checked_word, storage_from_ascending_words,
    storage_from_sorted,
};
use crate::{Rejected, SnapshotValue};

/// A frozen map whose keys are a [`FrozenEliasFanoSet`].
///
/// The map stores one value for each key, in ascending key order, and nothing
/// else: the position of a key in the key set is the position of its value.
/// [`keys_set`](Self::keys_set) returns the key set without copying it.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::FrozenEliasFanoMap;
///
/// let map: FrozenEliasFanoMap<u32, &str> =
///     [(30_u32, "c"), (10, "a"), (20, "b"), (10, "A")].into_iter().collect();
/// assert_eq!(map.len(), 3);
/// assert_eq!(map.get(&10), Some(&"A")); // the last value of a key wins
/// assert_eq!(map.get(&15), None);
/// assert_eq!(map.keys().next_geq(&15), Some(20));
/// assert!(map.shares_storage_with(&map.keys_set()));
/// ```
pub struct FrozenEliasFanoMap<K, V> {
    keys: FrozenEliasFanoSet<K>,
    values: Box<[V]>,
}

impl<K, V> FrozenEliasFanoMap<K, V> {
    /// The empty map.
    #[must_use]
    pub fn new() -> Self {
        Self {
            keys: FrozenEliasFanoSet::new(),
            values: Box::default(),
        }
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// `true` when the map has no entry.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The keys, borrowed.
    #[must_use]
    pub fn keys(&self) -> &FrozenEliasFanoSet<K> {
        &self.keys
    }

    /// The keys as a set that shares this map's key storage.
    #[must_use]
    pub fn keys_set(&self) -> FrozenEliasFanoSet<K> {
        self.keys.clone()
    }

    /// `true` when `keys` shares this map's key storage.
    #[must_use]
    pub fn shares_storage_with(&self, keys: &FrozenEliasFanoSet<K>) -> bool {
        self.keys.shares_storage_with(keys)
    }

    /// The values in ascending key order.
    #[must_use]
    pub fn values(&self) -> &[V] {
        &self.values
    }

    /// Bytes of heap storage: the key set and the values. The map adds no
    /// index of its own.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.keys.heap_bytes() + size_of_val::<[V]>(&self.values)
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy, V> FrozenEliasFanoMap<K, V> {
    /// Builds a map from entries whose keys already ascend strictly.
    ///
    /// # Errors
    /// Returns `entries` unchanged, in the same allocation and with no value
    /// dropped, with the error that
    /// [`FrozenEliasFanoSet::try_from_sorted_unique`] gives for the keys.
    pub fn try_from_sorted_unique(
        entries: Vec<(K, V)>,
    ) -> Result<Self, Rejected<Vec<(K, V)>, EliasFanoError>> {
        match storage_from_sorted(entries.iter().map(|entry| &entry.0)) {
            Ok(storage) => Ok(Self {
                keys: FrozenEliasFanoSet::from_storage(storage),
                values: entries.into_iter().map(|(_, value)| value).collect(),
            }),
            Err(error) => Err(rejected(entries, error)),
        }
    }

    /// Builds a map from entries in any order. When a key repeats, its last
    /// value stays and the earlier values are dropped.
    ///
    /// # Errors
    /// Returns the error that [`FrozenEliasFanoSet::try_from_iter`] gives for
    /// the keys.
    pub fn try_from_iter<I: IntoIterator<Item = (K, V)>>(
        entries: I,
    ) -> Result<Self, EliasFanoError> {
        let mut coded = Vec::new();
        for (index, (key, value)) in entries.into_iter().enumerate() {
            coded.push((checked_word(index, &key)?, value));
        }
        // A stable sort keeps the input order of equal keys.
        coded.sort_by_key(|entry| entry.0);
        let mut words = Vec::with_capacity(coded.len());
        let mut values = Vec::with_capacity(coded.len());
        for (word, value) in coded {
            match values.last_mut() {
                Some(last) if words.last() == Some(&word) => *last = value,
                _ => {
                    words.push(word);
                    values.push(value);
                }
            }
        }
        Ok(Self {
            keys: FrozenEliasFanoSet::from_storage(storage_from_ascending_words(&words)?),
            values: values.into_boxed_slice(),
        })
    }

    /// The value of `key`, or `None`.
    #[inline]
    #[must_use]
    pub fn get(&self, key: &K) -> Option<&V> {
        self.keys.position(key).map(|index| &self.values[index])
    }

    /// `true` if `key` has a value.
    #[inline]
    #[must_use]
    pub fn contains_key(&self, key: &K) -> bool {
        self.keys.contains(key)
    }

    /// The entry at zero-based `index` in ascending key order, or `None` when
    /// `index >= len()`.
    #[inline]
    #[must_use]
    pub fn get_index(&self, index: usize) -> Option<(K, &V)> {
        Some((self.keys.select(index)?, &self.values[index]))
    }

    /// The entries in ascending key order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (K, &V)> + '_ {
        self.keys.iter().zip(self.values.iter())
    }
}

impl<K, V> Default for FrozenEliasFanoMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

/// A clone shares the key storage and clones the values.
impl<K, V: Clone> Clone for FrozenEliasFanoMap<K, V> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            values: self.values.clone(),
        }
    }
}

/// Collects entries in any order. When a key repeats, its last value stays.
///
/// # Panics
/// Panics when [`FrozenEliasFanoMap::try_from_iter`] returns an error.
impl<K: WordCodec<Word: MachineWord> + Copy, V> FromIterator<(K, V)> for FrozenEliasFanoMap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        match Self::try_from_iter(entries) {
            Ok(map) => map,
            Err(error) => panic!("cannot collect an Elias-Fano map: {error}"),
        }
    }
}

impl<K, V: PartialEq> PartialEq for FrozenEliasFanoMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.keys == other.keys && self.values == other.values
    }
}

impl<K, V: Eq> Eq for FrozenEliasFanoMap<K, V> {}

impl<K, V: Hash> Hash for FrozenEliasFanoMap<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.keys.hash(state);
        self.values.hash(state);
    }
}

impl<K, V> fmt::Debug for FrozenEliasFanoMap<K, V>
where
    K: WordCodec<Word: MachineWord> + Copy + fmt::Debug,
    V: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K, V> Len for FrozenEliasFanoMap<K, V> {
    #[inline]
    fn len(&self) -> usize {
        self.keys.len()
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy, V> ValueRef<K> for FrozenEliasFanoMap<K, V> {
    type Value = V;

    #[inline]
    fn get_ref(&self, query: &K) -> Option<&V> {
        self.get(query)
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy, V> BatchValueRef<K> for FrozenEliasFanoMap<K, V> {}

impl<K: WordCodec<Word: MachineWord> + Copy, V: Clone> LookupValue<K> for FrozenEliasFanoMap<K, V> {
    type Value = V;

    #[inline]
    fn get_value(&self, query: &K) -> Option<V> {
        self.get(query).cloned()
    }
}

/// Order statistics of the keys.
impl<K: WordCodec<Word: MachineWord> + Copy, V> RankSelect<K> for FrozenEliasFanoMap<K, V> {
    #[inline]
    fn rank(&self, key: &K) -> usize {
        self.keys.rank(key)
    }

    #[inline]
    fn select(&self, index: usize) -> Option<K> {
        self.keys.select(index)
    }

    #[inline]
    fn next_geq(&self, key: &K) -> Option<K> {
        self.keys.next_geq(key)
    }

    #[inline]
    fn prev_leq(&self, key: &K) -> Option<K> {
        self.keys.prev_leq(key)
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy, V> sealed::SnapshotValue for FrozenEliasFanoMap<K, V> {}
impl<K: WordCodec<Word: MachineWord> + Copy, V> SnapshotValue for FrozenEliasFanoMap<K, V> {}
