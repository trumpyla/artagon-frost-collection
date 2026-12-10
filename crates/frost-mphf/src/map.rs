//! Exact frozen map backed by [`MphfIndex`](crate::MphfIndex), shared
//! stored-key verification (`0` false positives), and zero-copy `keys_set()`.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::hash::Hash;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{
    BatchValueRef, Entries, Len, LookupRef, MapTypes, ValueRef, check_batch_len,
};
use frost_core::{Rejected, SnapshotValue};

use crate::index::{IndexScalars, MphfIndex};
use crate::policy::{MphfError, MphfPolicy};
use crate::set::FrozenMphfSet;
use crate::table::{MphfKeyTable, Shared};

/// Exact frozen map indexed by a runtime-constructed minimal perfect hash
/// function (`Mphf` profile).
///
/// Keys and index live in a shared internal key table while values sit in a
/// parallel slot-ordered `Box<[V]>`. Every lookup probes the MPHF index and
/// verifies stored-key equivalence before borrowing `&V`, guaranteeing zero
/// false positives. [`keys_set`](Self::keys_set) and
/// [`map_values`](Self::map_values) share the key table without copying or
/// rebuilding the index.
///
/// Build-time duplicate keys or seed retry exhaustion return the original
/// `Vec<(K, V)>` intact via [`Rejected`] with zero entries dropped, including
/// when neither `K` nor `V` implements `Clone`.
pub struct FrozenMphfMap<K, V> {
    scalars: IndexScalars,
    table: Shared<MphfKeyTable<K>>,
    values: Box<[V]>,
}

impl<K, V> FrozenMphfMap<K, V> {
    /// Empty map. Allocates no key, value, or index buffers.
    #[must_use]
    pub fn new() -> Self {
        Self {
            scalars: IndexScalars::EMPTY,
            table: Shared::new(MphfKeyTable::empty()),
            values: Box::default(),
        }
    }

    /// Build a frozen MPHF map from unique `(K, V)` entries under
    /// [`MphfPolicy::default`].
    ///
    /// # Errors
    /// Returns the original `entries` vector intact with zero entries dropped
    /// on [`MphfError::DuplicateKey`], [`MphfError::RetryExhausted`], or
    /// [`MphfError::CapacityExceeded`].
    pub fn try_from_unique_entries(
        entries: Vec<(K, V)>,
    ) -> Result<Self, Rejected<Vec<(K, V)>, MphfError>>
    where
        K: Eq + Hash,
    {
        Self::try_from_unique_entries_with_policy(entries, MphfPolicy::default())
    }

    /// Build a frozen MPHF map from unique `(K, V)` entries under an explicit
    /// [`MphfPolicy`].
    ///
    /// # Errors
    /// Returns the original `entries` vector intact with zero entries dropped
    /// on [`MphfError::DuplicateKey`], [`MphfError::RetryExhausted`], or
    /// [`MphfError::CapacityExceeded`].
    pub fn try_from_unique_entries_with_policy(
        entries: Vec<(K, V)>,
        policy: MphfPolicy,
    ) -> Result<Self, Rejected<Vec<(K, V)>, MphfError>>
    where
        K: Eq + Hash,
    {
        match MphfKeyTable::try_from_entries(entries, policy) {
            Ok((table, values)) => {
                let scalars = table.index().scalars();
                Ok(Self {
                    scalars,
                    table: Shared::new(table),
                    values,
                })
            }
            Err((input, error)) => Err(rejected(input, error)),
        }
    }

    /// Number of stored entries.
    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.scalars.len
    }

    /// `true` when the map holds no entry.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.scalars.len == 0
    }

    /// `true` if a stored entry has a key equivalent to `query`.
    #[inline]
    #[must_use]
    pub fn contains_key<Q>(&self, query: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.table.find_with_scalars(&self.scalars, query).is_some()
    }

    /// Borrows the value associated with `query`, or `None` when absent.
    #[inline]
    #[must_use]
    pub fn get<Q>(&self, query: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if self.scalars.len <= 1 {
            if self.scalars.len == 0 {
                return None;
            }
            return (self.table.keys()[0].borrow() == query).then(|| &self.values[0]);
        }
        let (bucket, h2) = self.scalars.hash_and_bucket(query);
        let table = &*self.table;
        let slot = table.index().slot_from_bucket_h2(&self.scalars, bucket, h2);
        (table.keys()[slot].borrow() == query).then(|| &self.values[slot])
    }

    /// Borrows the stored key representative and value for `query`, or `None`
    /// when absent.
    #[inline]
    #[must_use]
    pub fn get_key_value<Q>(&self, query: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.table
            .find_with_scalars(&self.scalars, query)
            .map(|(slot, key)| (key, &self.values[slot]))
    }

    /// Projects the map's keys as a [`FrozenMphfSet<K>`] in O(1) without
    /// allocating or copying keys or index storage.
    #[inline]
    #[must_use]
    pub fn keys_set(&self) -> FrozenMphfSet<K> {
        FrozenMphfSet::from_shared(self.scalars, Shared::clone(&self.table))
    }

    /// Iterates stored keys in MPHF slot order.
    #[inline]
    pub fn keys(&self) -> core::slice::Iter<'_, K> {
        self.table.keys().iter()
    }

    /// Iterates stored values in MPHF slot order.
    #[inline]
    pub fn values(&self) -> core::slice::Iter<'_, V> {
        self.values.iter()
    }

    /// Iterates `(&K, &V)` entries in MPHF slot order.
    #[inline]
    pub fn iter(&self) -> core::iter::Zip<core::slice::Iter<'_, K>, core::slice::Iter<'_, V>> {
        self.table.keys().iter().zip(self.values.iter())
    }

    /// Maps every entry's value into a new `FrozenMphfMap<K, V2>` while sharing
    /// the key table and MPHF index zero-copy.
    #[must_use]
    pub fn map_values<V2>(&self, mut f: impl FnMut(&K, &V) -> V2) -> FrozenMphfMap<K, V2> {
        let values: Box<[V2]> = self.iter().map(|(k, v)| f(k, v)).collect();
        FrozenMphfMap {
            scalars: self.scalars,
            table: Shared::clone(&self.table),
            values,
        }
    }

    /// Borrows the underlying [`MphfIndex`].
    #[inline]
    #[must_use]
    pub fn index(&self) -> &MphfIndex {
        self.table.index()
    }

    /// Retained bytes of the index structure alone (excluding stored keys and
    /// values).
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
}

impl<K, V: Clone> Clone for FrozenMphfMap<K, V> {
    fn clone(&self) -> Self {
        Self {
            scalars: self.scalars,
            table: Shared::clone(&self.table),
            values: self.values.clone(),
        }
    }
}

impl<K, V> Default for FrozenMphfMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for FrozenMphfMap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K: Eq + Hash, V: PartialEq> PartialEq for FrozenMphfMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        if Shared::ptr_eq(&self.table, &other.table) {
            return self.values == other.values;
        }
        self.iter()
            .all(|(key, value)| other.get(key).is_some_and(|other_val| other_val == value))
    }
}

impl<K: Eq + Hash, V: Eq> Eq for FrozenMphfMap<K, V> {}

impl<'a, K, V> IntoIterator for &'a FrozenMphfMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = core::iter::Zip<core::slice::Iter<'a, K>, core::slice::Iter<'a, V>>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K, V> sealed::SnapshotValue for FrozenMphfMap<K, V> {}
impl<K, V> SnapshotValue for FrozenMphfMap<K, V> {}

impl<K, V> Len for FrozenMphfMap<K, V> {
    #[inline]
    fn len(&self) -> usize {
        Self::len(self)
    }
}

impl<K, V> MapTypes for FrozenMphfMap<K, V> {
    type Key = K;
    type Value = V;
}

impl<K: Borrow<Q>, V, Q: Eq + Hash + ?Sized> ValueRef<Q> for FrozenMphfMap<K, V> {
    type Value = V;

    #[inline]
    fn get_ref(&self, query: &Q) -> Option<&Self::Value> {
        self.get(query)
    }
}

impl<K: Borrow<Q>, V, Q: Eq + Hash + ?Sized> LookupRef<Q> for FrozenMphfMap<K, V> {
    #[inline]
    fn get_key_value(&self, query: &Q) -> Option<(&Self::Key, &Self::Value)> {
        Self::get_key_value(self, query)
    }
}

impl<K: Borrow<Q>, V, Q: Eq + Hash + ?Sized> BatchValueRef<Q> for FrozenMphfMap<K, V> {
    #[track_caller]
    fn get_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [Option<&'a Self::Value>]) {
        check_batch_len("get_ref_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let scalars = self.scalars;
        if scalars.len == 0 {
            out.fill(None);
            return;
        }
        let table = &*self.table;
        let keys = table.keys();
        let values = &*self.values;
        if scalars.len == 1 {
            let k0 = &keys[0];
            let v0 = &values[0];
            for (slot, &q) in out.iter_mut().zip(queries) {
                *slot = (k0.borrow() == q).then_some(v0);
            }
            return;
        }

        let index = table.index();
        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for (&[q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let [s0, s1, s2, s3] = index.slots_4(&scalars, q0, q1, q2, q3);
            let m0 = keys[s0].borrow() == q0;
            let m1 = keys[s1].borrow() == q1;
            let m2 = keys[s2].borrow() == q2;
            let m3 = keys[s3].borrow() == q3;
            out_chunk[0] = if m0 { Some(&values[s0]) } else { None };
            out_chunk[1] = if m1 { Some(&values[s1]) } else { None };
            out_chunk[2] = if m2 { Some(&values[s2]) } else { None };
            out_chunk[3] = if m3 { Some(&values[s3]) } else { None };
        }
        for (slot, &q) in o_rem.iter_mut().zip(q_rem) {
            let (bucket, h2) = scalars.hash_and_bucket(q);
            let s = index.slot_from_bucket_h2(&scalars, bucket, h2);
            *slot = (keys[s].borrow() == q).then(|| &values[s]);
        }
    }

    #[track_caller]
    fn get_batch<'a>(&'a self, queries: &[Q], out: &mut [Option<&'a Self::Value>])
    where
        Q: Sized,
    {
        check_batch_len("get_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let scalars = self.scalars;
        if scalars.len == 0 {
            out.fill(None);
            return;
        }
        let table = &*self.table;
        let keys = table.keys();
        let values = &*self.values;
        if scalars.len == 1 {
            let k0 = &keys[0];
            let v0 = &values[0];
            for (slot, q) in out.iter_mut().zip(queries) {
                *slot = (k0.borrow() == q).then_some(v0);
            }
            return;
        }

        let index = table.index();
        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for ([q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let [s0, s1, s2, s3] = index.slots_4(&scalars, q0, q1, q2, q3);
            let m0 = keys[s0].borrow() == q0;
            let m1 = keys[s1].borrow() == q1;
            let m2 = keys[s2].borrow() == q2;
            let m3 = keys[s3].borrow() == q3;
            out_chunk[0] = if m0 { Some(&values[s0]) } else { None };
            out_chunk[1] = if m1 { Some(&values[s1]) } else { None };
            out_chunk[2] = if m2 { Some(&values[s2]) } else { None };
            out_chunk[3] = if m3 { Some(&values[s3]) } else { None };
        }
        for (slot, q) in o_rem.iter_mut().zip(q_rem) {
            let (bucket, h2) = scalars.hash_and_bucket(q);
            let s = index.slot_from_bucket_h2(&scalars, bucket, h2);
            *slot = (keys[s].borrow() == q).then(|| &values[s]);
        }
    }
}

impl<K, V> Entries for FrozenMphfMap<K, V> {
    type Iter<'a>
        = core::iter::Zip<core::slice::Iter<'a, K>, core::slice::Iter<'a, V>>
    where
        Self: 'a;

    #[inline]
    fn entries(&self) -> Self::Iter<'_> {
        self.iter()
    }
}
