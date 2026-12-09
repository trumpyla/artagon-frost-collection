//! Exact frozen set backed by [`MphfIndex`](crate::MphfIndex) and stored-key
//! verification (`0` false positives).

use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::hash::Hash;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{BatchContains, ElementType, Elements, Len, SetContains, SetGet};
use frost_core::{Rejected, SnapshotValue};

use crate::index::MphfIndex;
use crate::policy::{MphfError, MphfPolicy};
use crate::table::{MphfKeyTable, Shared};

/// Exact frozen set indexed by a runtime-constructed minimal perfect hash
/// function (`Mphf` profile).
///
/// Every lookup maps the query to a candidate slot via [`MphfIndex`] and
/// verifies exact equivalence against the stored key at that slot, guaranteeing
/// zero false positives. Cloning a `FrozenMphfSet` shares its underlying key
/// table in O(1) without cloning keys, and
/// [`FrozenMphfMap::keys_set`](crate::FrozenMphfMap::keys_set) projects a
/// `FrozenMphfSet` zero-copy from the same shared storage.
///
/// Build-time duplicate keys or seed retry exhaustion return the original
/// `Vec<K>` intact via [`Rejected`] with zero elements dropped, including for
/// non-`Clone` keys.
pub struct FrozenMphfSet<K> {
    table: Shared<MphfKeyTable<K>>,
}

impl<K> FrozenMphfSet<K> {
    /// Empty set. Allocates no key or index buffers.
    #[must_use]
    pub fn new() -> Self {
        Self {
            table: Shared::new(MphfKeyTable::empty()),
        }
    }

    pub(crate) fn from_shared(table: Shared<MphfKeyTable<K>>) -> Self {
        Self { table }
    }

    /// Build a frozen MPHF set from unique keys under [`MphfPolicy::default`].
    ///
    /// # Errors
    /// Returns the original `keys` vector intact with zero elements dropped on
    /// [`MphfError::DuplicateKey`], [`MphfError::RetryExhausted`], or
    /// [`MphfError::CapacityExceeded`].
    pub fn try_from_unique(keys: Vec<K>) -> Result<Self, Rejected<Vec<K>, MphfError>>
    where
        K: Eq + Hash,
    {
        Self::try_from_unique_with_policy(keys, MphfPolicy::default())
    }

    /// Build a frozen MPHF set from unique keys under an explicit [`MphfPolicy`].
    ///
    /// # Errors
    /// Returns the original `keys` vector intact with zero elements dropped on
    /// [`MphfError::DuplicateKey`], [`MphfError::RetryExhausted`], or
    /// [`MphfError::CapacityExceeded`].
    pub fn try_from_unique_with_policy(
        keys: Vec<K>,
        policy: MphfPolicy,
    ) -> Result<Self, Rejected<Vec<K>, MphfError>>
    where
        K: Eq + Hash,
    {
        match MphfKeyTable::try_from_keys(keys, policy) {
            Ok(table) => Ok(Self {
                table: Shared::new(table),
            }),
            Err((input, error)) => Err(rejected(input, error)),
        }
    }

    /// Number of stored keys.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.table.len()
    }

    /// `true` when the set holds no key.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }

    /// `true` if a stored key equivalent to `query` is present (`0` false
    /// positives).
    #[inline]
    #[must_use]
    pub fn contains<Q>(&self, query: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.table.find(query).is_some()
    }

    /// Borrows the stored key representative equivalent to `query`, or `None`
    /// when absent.
    #[inline]
    #[must_use]
    pub fn get<Q>(&self, query: &Q) -> Option<&K>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.table.find(query).map(|(_, key)| key)
    }

    /// Returns the exact MPHF slot `0..self.len()` of `query`, or `None` when
    /// `query` is absent.
    #[inline]
    #[must_use]
    pub fn slot_of<Q>(&self, query: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.table.find(query).map(|(slot, _)| slot)
    }

    /// Iterates stored keys in MPHF slot order.
    #[inline]
    pub fn iter(&self) -> core::slice::Iter<'_, K> {
        self.table.keys().iter()
    }

    /// Borrows all stored keys in MPHF slot order.
    #[inline]
    #[must_use]
    pub fn as_slice(&self) -> &[K] {
        self.table.keys()
    }

    /// Borrows the underlying [`MphfIndex`].
    #[inline]
    #[must_use]
    pub fn index(&self) -> &MphfIndex {
        self.table.index()
    }

    /// Retained bytes of the index structure alone (excluding stored keys).
    #[inline]
    #[must_use]
    pub fn index_retained_bytes(&self) -> usize {
        self.table.index().index_retained_bytes()
    }

    /// Retained index bits per key (`0.0` when empty).
    #[inline]
    #[must_use]
    pub fn index_bits_per_key(&self) -> f64 {
        self.table.index().index_bits_per_key()
    }

    /// `true` if `self` and `other` share the exact same underlying key-table
    /// allocation (for example via [`Clone`] or
    /// [`FrozenMphfMap::keys_set`](crate::FrozenMphfMap::keys_set)).
    #[inline]
    #[must_use]
    pub fn shares_keys_with(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.table, &other.table)
    }
}

impl<K> Clone for FrozenMphfSet<K> {
    #[inline]
    fn clone(&self) -> Self {
        Self {
            table: Shared::clone(&self.table),
        }
    }
}

impl<K> Default for FrozenMphfSet<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: fmt::Debug> fmt::Debug for FrozenMphfSet<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<K: Eq + Hash> PartialEq for FrozenMphfSet<K> {
    fn eq(&self, other: &Self) -> bool {
        if Shared::ptr_eq(&self.table, &other.table) {
            return true;
        }
        self.len() == other.len() && self.iter().all(|key| other.contains(key))
    }
}

impl<K: Eq + Hash> Eq for FrozenMphfSet<K> {}

impl<'a, K> IntoIterator for &'a FrozenMphfSet<K> {
    type Item = &'a K;
    type IntoIter = core::slice::Iter<'a, K>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K> sealed::SnapshotValue for FrozenMphfSet<K> {}
impl<K> SnapshotValue for FrozenMphfSet<K> {}

impl<K> Len for FrozenMphfSet<K> {
    #[inline]
    fn len(&self) -> usize {
        Self::len(self)
    }
}

impl<K> ElementType for FrozenMphfSet<K> {
    type Item = K;
}

impl<K> Elements for FrozenMphfSet<K> {
    type Iter<'a>
        = core::slice::Iter<'a, K>
    where
        Self: 'a;

    #[inline]
    fn elements(&self) -> Self::Iter<'_> {
        self.iter()
    }
}

impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized> SetContains<Q> for FrozenMphfSet<K> {
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        Self::contains(self, query)
    }
}

impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized> SetGet<Q> for FrozenMphfSet<K> {
    #[inline]
    fn get(&self, query: &Q) -> Option<&Self::Item> {
        Self::get(self, query)
    }
}

impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized> BatchContains<Q> for FrozenMphfSet<K> {}
