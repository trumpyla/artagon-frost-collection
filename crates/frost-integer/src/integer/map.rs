//! Frozen encoded integer map: ranked keys beside one value per rank.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;

use super::{
    FrozenIntSet, IntKey, IntRankRepr, IntRankedKeys, IntRankedPolicy, IntSetError, IntSetIter,
    IntSetLimits, IntSetRepr,
};
use crate::read::{BatchValueRef, Len, ValueRef, check_batch_len};
use crate::{Rejected, SnapshotValue};
use frost_core::__private::sealed;

/// Frozen map from encoded integer keys to values.
///
/// The keys are one [`IntRankedKeys`]: the shared encoded key storage and its
/// rank index. The values are one `Box<[V]>` in ascending key order, so the
/// value of a key is `values[rank(key)]`. A lookup ranks the key and reads one
/// slot; it allocates nothing.
///
/// Construction keeps the last value of a duplicate key. It validates the
/// whole input before it moves or drops an entry, so a rejected input comes
/// back complete, also when `V` is not `Clone`.
///
/// Equality, ordering and hashing are over the ascending `(key, value)`
/// sequence. They do not depend on the rank layout or the storage
/// representation.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::integer::FrozenIntMap;
/// let map = FrozenIntMap::try_from_entries(vec![(7_u32, "g"), (2, "b"), (7, "h")]).unwrap();
/// assert_eq!(map.get(&7), Some(&"h")); // the last duplicate wins
/// assert_eq!(map.get(&3), None);
/// assert_eq!(map.iter().collect::<Vec<_>>(), [(2, &"b"), (7, &"h")]);
/// assert!(map.keys_set().contains(&2));
/// ```
pub struct FrozenIntMap<K: IntKey, V> {
    // Invariant: `values.len() == keys.len()`, and `values[r]` belongs to the
    // key of rank `r`.
    keys: IntRankedKeys<K>,
    values: Box<[V]>,
}

impl<K: IntKey, V> FrozenIntMap<K, V> {
    /// Empty map. Allocates no value storage.
    pub fn new() -> Self {
        Self {
            keys: IntRankedKeys::new(),
            values: Box::default(),
        }
    }

    /// Build under [`IntRankedPolicy::auto`]; the last value of a duplicate
    /// key wins.
    ///
    /// # Errors
    /// As [`try_from_entries_with_policy`](Self::try_from_entries_with_policy).
    pub fn try_from_entries(
        entries: Vec<(K, V)>,
    ) -> Result<Self, Rejected<Vec<(K, V)>, IntSetError>> {
        Self::try_from_entries_with_policy(entries, IntRankedPolicy::auto())
    }

    /// Build under an explicit rank layout and budgets; the last value of a
    /// duplicate key wins.
    ///
    /// The values of the losing duplicates are dropped only after validation
    /// succeeds.
    ///
    /// # Errors
    /// A codec-law violation, a budget excess or a staging overflow. The error
    /// holds the original vector: same allocation, same order, every entry,
    /// and no value dropped.
    pub fn try_from_entries_with_policy(
        entries: Vec<(K, V)>,
        policy: IntRankedPolicy,
    ) -> Result<Self, Rejected<Vec<(K, V)>, IntSetError>> {
        let (keys, values) = IntRankedKeys::try_from_entries(entries, policy)?;
        debug_assert_eq!(keys.len(), values.len());
        Ok(Self { keys, values })
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// `true` when the map has no entry.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Value of `key`, or `None` when the key is absent.
    #[inline]
    pub fn get(&self, key: &K) -> Option<&V> {
        self.keys.rank(key).map(|rank| &self.values[rank])
    }

    /// `true` if `key` has a value.
    #[inline]
    pub fn contains_key(&self, key: &K) -> bool {
        self.keys.rank(key).is_some()
    }

    /// Visit the value of every query in caller order: `visit(index, value)`,
    /// with `None` for an absent key.
    ///
    /// The rank layout is selected once per batch. The call allocates nothing.
    pub fn get_each<'a>(&'a self, keys: &[K], mut visit: impl FnMut(usize, Option<&'a V>)) {
        let values = &*self.values;
        self.keys.rank_each(keys, |index, slot| {
            visit(
                index,
                (slot != IntRankedKeys::<K>::MISS).then(|| &values[slot]),
            );
        });
    }

    /// Write the value of every query to the matching slot of `out`.
    ///
    /// # Panics
    /// When `keys.len() != out.len()`, before any lookup or write.
    #[track_caller]
    pub fn get_batch<'a>(&'a self, keys: &[K], out: &mut [Option<&'a V>]) {
        check_batch_len("FrozenIntMap::get_batch", keys.len(), out.len());
        self.get_each(keys, |index, value| out[index] = value);
    }

    /// Ascending `(key, &value)` pairs. Keys are reconstructed by value.
    pub fn iter(&self) -> IntMapIter<'_, K, V> {
        IntMapIter {
            keys: self.keys.iter(),
            values: self.values.iter(),
        }
    }

    /// Ascending keys, by value.
    pub fn keys(&self) -> IntSetIter<'_, K> {
        self.keys.iter()
    }

    /// Values in ascending key order.
    pub fn values(&self) -> core::slice::Iter<'_, V> {
        self.values.iter()
    }

    /// The key set, sharing this map's key storage.
    ///
    /// O(1): one reference-count increment. No key is copied, and the set
    /// holds no rank bytes.
    pub fn keys_set(&self) -> FrozenIntSet<K> {
        self.keys.keys_set()
    }

    /// `true` if `set` holds the same key storage allocation as this map.
    pub fn shares_storage_with(&self, set: &FrozenIntSet<K>) -> bool {
        self.keys.shares_storage_with(set)
    }

    /// The ranked keys: rank lookups, prices and layout inspection.
    pub fn ranked_keys(&self) -> &IntRankedKeys<K> {
        &self.keys
    }

    /// Rank layout in use.
    pub fn rank_repr(&self) -> IntRankRepr {
        self.keys.rank_repr()
    }

    /// Key storage representation.
    pub fn representation(&self) -> IntSetRepr {
        self.keys.representation()
    }

    /// Representation limits passed on to [`keys_set`](Self::keys_set).
    pub fn limits(&self) -> IntSetLimits {
        self.keys.limits()
    }
}

impl<K: IntKey, V> Default for FrozenIntMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: IntKey, V: Clone> Clone for FrozenIntMap<K, V> {
    /// Shares the key storage and clones the values.
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            values: self.values.clone(),
        }
    }
}

impl<K: IntKey, V: PartialEq> PartialEq for FrozenIntMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.values.len() == other.values.len()
            && self.keys.keys_set() == other.keys.keys_set()
            && self.values == other.values
    }
}
impl<K: IntKey, V: Eq> Eq for FrozenIntMap<K, V> {}

impl<K: IntKey, V: PartialOrd> PartialOrd for FrozenIntMap<K, V> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.iter().partial_cmp(other.iter())
    }
}
impl<K: IntKey, V: Ord> Ord for FrozenIntMap<K, V> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.iter().cmp(other.iter())
    }
}

impl<K: IntKey, V: Hash> Hash for FrozenIntMap<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.keys.keys_set().hash(state);
        self.values.hash(state);
    }
}

impl<K: IntKey + fmt::Debug, V: fmt::Debug> fmt::Debug for FrozenIntMap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a, K: IntKey, V> IntoIterator for &'a FrozenIntMap<K, V> {
    type Item = (K, &'a V);
    type IntoIter = IntMapIter<'a, K, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K: IntKey, V> Len for FrozenIntMap<K, V> {
    fn len(&self) -> usize {
        self.len()
    }
}

impl<K: IntKey, V> ValueRef<K> for FrozenIntMap<K, V> {
    type Value = V;
    fn get_ref(&self, query: &K) -> Option<&V> {
        self.get(query)
    }
}

impl<K: IntKey, V> BatchValueRef<K> for FrozenIntMap<K, V> {
    /// Resolves the batch through the rank kernel: one layout dispatch.
    #[track_caller]
    fn get_batch<'a>(&'a self, queries: &[K], out: &mut [Option<&'a V>]) {
        check_batch_len("get_batch", queries.len(), out.len());
        self.get_each(queries, |index, value| out[index] = value);
    }
}

impl<K: IntKey, V> sealed::SnapshotValue for FrozenIntMap<K, V> {}
impl<K: IntKey, V> SnapshotValue for FrozenIntMap<K, V> {}

/// Ascending `(key, &value)` pairs of a [`FrozenIntMap`].
pub struct IntMapIter<'a, K: IntKey, V> {
    keys: IntSetIter<'a, K>,
    values: core::slice::Iter<'a, V>,
}

impl<K: IntKey, V> Clone for IntMapIter<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            values: self.values.clone(),
        }
    }
}

impl<'a, K: IntKey, V> Iterator for IntMapIter<'a, K, V> {
    type Item = (K, &'a V);
    fn next(&mut self) -> Option<Self::Item> {
        let value = self.values.next()?;
        let key = self.keys.next()?;
        Some((key, value))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.values.size_hint()
    }
}
impl<K: IntKey, V> ExactSizeIterator for IntMapIter<'_, K, V> {}
impl<K: IntKey, V> FusedIterator for IntMapIter<'_, K, V> {}

impl<K: IntKey, V> fmt::Debug for IntMapIter<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntMapIter")
            .field("remaining", &self.values.len())
            .finish_non_exhaustive()
    }
}
