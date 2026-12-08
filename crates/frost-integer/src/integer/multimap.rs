//! Frozen encoded integer multimaps: ranked keys beside CSR value fibers.
//!
//! | Type | Fiber of one key |
//! |---|---|
//! | [`FrozenIntMultimap`] | values in input order, duplicates kept |
//! | [`FrozenIntSetMultimap`] | strictly ascending distinct values |
//!
//! Contract, shared by the two types:
//!
//! * The keys are one [`IntRankedKeys`]. The values of the key with rank `r`
//!   are `values[offsets[r]..offsets[r + 1]]`. `offsets` has one entry more
//!   than there are keys, and is `[0]` for the empty multimap.
//! * Every fiber holds at least one value. An absent key gives the empty
//!   slice.
//! * A lookup ranks the key and borrows one slice; it allocates nothing.
//! * Construction validates the whole input before it moves or drops an
//!   entry, so a rejected input comes back complete, also when `V` is not
//!   `Clone`.
//! * Equality and hashing are over the ascending `(key, fiber)` sequence.
//!   They do not depend on the rank layout or the storage representation.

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
use crate::read::{BatchMultimapSliceRef, MultimapSliceRef, check_batch_len};
use crate::{Rejected, SnapshotValue};
use frost_core::__private::sealed;

/// Ranked keys with their CSR fibers.
struct Csr<K: IntKey, V> {
    // Invariants: `offsets.len() == keys.len() + 1`; `offsets[0] == 0`;
    // `offsets` is strictly ascending; its last entry is `values.len()`.
    keys: IntRankedKeys<K>,
    offsets: Box<[usize]>,
    values: Box<[V]>,
}

impl<K: IntKey, V> Csr<K, V> {
    fn new() -> Self {
        Self {
            keys: IntRankedKeys::new(),
            offsets: Box::new([0]),
            values: Box::default(),
        }
    }

    /// Group entries by key; each fiber keeps its values in input order.
    fn try_group(
        entries: Vec<(K, V)>,
        policy: IntRankedPolicy,
    ) -> Result<Self, Rejected<Vec<(K, V)>, IntSetError>> {
        let (keys, offsets, values) = IntRankedKeys::try_group_entries(entries, policy)?;
        debug_assert_eq!(offsets.len(), keys.len() + 1);
        Ok(Self {
            keys,
            offsets,
            values,
        })
    }

    /// Sort each fiber and remove its repeated values. The first of several
    /// equal values of a fiber is kept.
    fn into_set_fibers(mut self) -> Self
    where
        V: Ord,
    {
        let mut repeated = false;
        for fiber in self.offsets.windows(2) {
            let values = &mut self.values[fiber[0]..fiber[1]];
            values.sort(); // stable: the first of several equal values leads
            repeated |= values
                .windows(2)
                .any(|pair| pair[0].cmp(&pair[1]) == Ordering::Equal);
        }
        if !repeated {
            return self;
        }
        let mut kept: Vec<V> = Vec::with_capacity(self.values.len());
        let mut offsets: Vec<usize> = Vec::with_capacity(self.offsets.len());
        offsets.push(0);
        let mut values = self.values.into_vec().into_iter();
        for fiber in self.offsets.windows(2) {
            let start = kept.len();
            for value in values.by_ref().take(fiber[1] - fiber[0]) {
                let repeats = kept.len() > start
                    && kept
                        .last()
                        .is_some_and(|last| last.cmp(&value) == Ordering::Equal);
                if !repeats {
                    kept.push(value);
                }
            }
            offsets.push(kept.len());
        }
        Self {
            keys: self.keys,
            offsets: offsets.into_boxed_slice(),
            values: kept.into_boxed_slice(),
        }
    }

    #[inline]
    fn fiber(&self, rank: usize) -> &[V] {
        &self.values[self.offsets[rank]..self.offsets[rank + 1]]
    }

    #[inline]
    fn get_values(&self, key: &K) -> &[V] {
        self.keys.rank(key).map_or(&[], |rank| self.fiber(rank))
    }

    fn get_values_each<'a>(&'a self, keys: &[K], mut visit: impl FnMut(usize, &'a [V])) {
        self.keys.rank_each(keys, |index, slot| {
            let values: &'a [V] = if slot == IntRankedKeys::<K>::MISS {
                &[]
            } else {
                self.fiber(slot)
            };
            visit(index, values);
        });
    }

    fn iter(&self) -> IntFibers<'_, K, V> {
        IntFibers {
            keys: self.keys.iter(),
            offsets: &self.offsets,
            values: &self.values,
        }
    }
}

impl<K: IntKey, V: Clone> Clone for Csr<K, V> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            offsets: self.offsets.clone(),
            values: self.values.clone(),
        }
    }
}

impl<K: IntKey, V: PartialEq> PartialEq for Csr<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.offsets == other.offsets
            && self.keys.keys_set() == other.keys.keys_set()
            && self.values == other.values
    }
}
impl<K: IntKey, V: Eq> Eq for Csr<K, V> {}

impl<K: IntKey, V: Hash> Hash for Csr<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.keys.keys_set().hash(state);
        self.offsets.hash(state);
        self.values.hash(state);
    }
}

/// Ascending `(key, fiber)` pairs of a [`FrozenIntMultimap`] or a
/// [`FrozenIntSetMultimap`]. Each fiber is nonempty.
pub struct IntFibers<'a, K: IntKey, V> {
    keys: IntSetIter<'a, K>,
    // The offsets of the fibers not yet yielded, with their end offset.
    offsets: &'a [usize],
    values: &'a [V],
}

impl<K: IntKey, V> Clone for IntFibers<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            offsets: self.offsets,
            values: self.values,
        }
    }
}

impl<'a, K: IntKey, V> Iterator for IntFibers<'a, K, V> {
    type Item = (K, &'a [V]);
    fn next(&mut self) -> Option<Self::Item> {
        let (&start, rest) = self.offsets.split_first()?;
        let &end = rest.first()?;
        let key = self.keys.next()?;
        self.offsets = rest;
        Some((key, &self.values[start..end]))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.offsets.len().saturating_sub(1);
        (remaining, Some(remaining))
    }
}
impl<K: IntKey, V> ExactSizeIterator for IntFibers<'_, K, V> {}
impl<K: IntKey, V> FusedIterator for IntFibers<'_, K, V> {}

impl<K: IntKey, V> fmt::Debug for IntFibers<'_, K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntFibers")
            .field("remaining", &self.offsets.len().saturating_sub(1))
            .finish_non_exhaustive()
    }
}

/// Inherent API, standard traits and read traits that the two frozen
/// multimaps share.
macro_rules! frozen_common {
    ($name:ident) => {
        impl<K: IntKey, V> $name<K, V> {
            /// Empty multimap. Allocates no value storage.
            pub fn new() -> Self {
                Self(Csr::new())
            }

            /// Number of distinct keys.
            pub fn distinct_keys_len(&self) -> usize {
                self.0.keys.len()
            }

            /// Number of stored values over all keys.
            pub fn total_values_len(&self) -> usize {
                self.0.values.len()
            }

            /// `true` when no key is present.
            pub fn is_empty(&self) -> bool {
                self.0.values.is_empty()
            }

            /// Values of `key` in this multimap's per-key order; the empty
            /// slice when the key is absent.
            #[inline]
            pub fn get_values(&self, key: &K) -> &[V] {
                self.0.get_values(key)
            }

            /// `true` if `key` has at least one value.
            #[inline]
            pub fn contains_key(&self, key: &K) -> bool {
                self.0.keys.rank(key).is_some()
            }

            /// Visit the values of every query in caller order:
            /// `visit(index, values)`, with the empty slice for an absent key.
            ///
            /// The rank layout is selected once per batch. The call
            /// allocates nothing.
            pub fn get_values_each<'a>(&'a self, keys: &[K], visit: impl FnMut(usize, &'a [V])) {
                self.0.get_values_each(keys, visit);
            }

            /// Write the values of every query to the matching slot of `out`.
            ///
            /// # Panics
            /// When `keys.len() != out.len()`, before any lookup or write.
            #[track_caller]
            pub fn get_values_batch<'a>(&'a self, keys: &[K], out: &mut [&'a [V]]) {
                check_batch_len(
                    concat!(stringify!($name), "::get_values_batch"),
                    keys.len(),
                    out.len(),
                );
                self.0
                    .get_values_each(keys, |index, values| out[index] = values);
            }

            /// Ascending `(key, values)` pairs. Keys are reconstructed by
            /// value; each slice is nonempty.
            pub fn iter(&self) -> IntFibers<'_, K, V> {
                self.0.iter()
            }

            /// Ascending distinct keys, by value.
            pub fn keys(&self) -> IntSetIter<'_, K> {
                self.0.keys.iter()
            }

            /// Every value, fiber after fiber in ascending key order.
            pub fn values(&self) -> &[V] {
                &self.0.values
            }

            /// Fiber offsets into [`values`](Self::values): one entry more
            /// than there are keys, strictly ascending from zero, and `[0]`
            /// for the empty multimap.
            pub fn offsets(&self) -> &[usize] {
                &self.0.offsets
            }

            /// The key set, sharing this multimap's key storage.
            ///
            /// O(1): one reference-count increment. No key is copied, and
            /// the set holds no rank bytes.
            pub fn keys_set(&self) -> FrozenIntSet<K> {
                self.0.keys.keys_set()
            }

            /// `true` if `set` holds the same key storage allocation as this
            /// multimap.
            pub fn shares_storage_with(&self, set: &FrozenIntSet<K>) -> bool {
                self.0.keys.shares_storage_with(set)
            }

            /// The ranked keys: rank lookups, prices and layout inspection.
            pub fn ranked_keys(&self) -> &IntRankedKeys<K> {
                &self.0.keys
            }

            /// Rank layout in use.
            pub fn rank_repr(&self) -> IntRankRepr {
                self.0.keys.rank_repr()
            }

            /// Key storage representation.
            pub fn representation(&self) -> IntSetRepr {
                self.0.keys.representation()
            }

            /// Representation limits passed on to
            /// [`keys_set`](Self::keys_set).
            pub fn limits(&self) -> IntSetLimits {
                self.0.keys.limits()
            }
        }

        impl<K: IntKey, V> Default for $name<K, V> {
            fn default() -> Self {
                Self::new()
            }
        }

        impl<K: IntKey, V: Clone> Clone for $name<K, V> {
            /// Shares the key storage and clones the offsets and values.
            fn clone(&self) -> Self {
                Self(self.0.clone())
            }
        }

        impl<K: IntKey, V: PartialEq> PartialEq for $name<K, V> {
            fn eq(&self, other: &Self) -> bool {
                self.0 == other.0
            }
        }
        impl<K: IntKey, V: Eq> Eq for $name<K, V> {}

        impl<K: IntKey, V: Hash> Hash for $name<K, V> {
            fn hash<H: Hasher>(&self, state: &mut H) {
                self.0.hash(state);
            }
        }

        impl<K: IntKey + fmt::Debug, V: fmt::Debug> fmt::Debug for $name<K, V> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map().entries(self.iter()).finish()
            }
        }

        impl<'a, K: IntKey, V> IntoIterator for &'a $name<K, V> {
            type Item = (K, &'a [V]);
            type IntoIter = IntFibers<'a, K, V>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter()
            }
        }

        impl<K: IntKey, V> MultimapSliceRef<K> for $name<K, V> {
            type Value = V;
            fn get_values(&self, query: &K) -> &[V] {
                self.0.get_values(query)
            }
        }

        impl<K: IntKey, V> BatchMultimapSliceRef<K> for $name<K, V> {
            /// Resolves the batch through the rank kernel: one layout
            /// dispatch.
            #[track_caller]
            fn get_values_batch<'a>(&'a self, queries: &[K], out: &mut [&'a [V]]) {
                check_batch_len("get_values_batch", queries.len(), out.len());
                self.0
                    .get_values_each(queries, |index, values| out[index] = values);
            }
        }

        impl<K: IntKey, V> sealed::SnapshotValue for $name<K, V> {}
        impl<K: IntKey, V> SnapshotValue for $name<K, V> {}
    };
}

/// Frozen sequence multimap of encoded integer keys: the values of a key
/// keep their input order and their duplicates.
///
/// The keys are one [`IntRankedKeys`]; the values are one contiguous CSR
/// buffer, so [`get_values`](Self::get_values) ranks the key and borrows one
/// slice without an allocation. Every stored fiber holds at least one value,
/// and an absent key gives the empty slice.
///
/// Construction validates the whole input before it moves or drops an entry,
/// so a rejected input comes back complete, also when `V` is not `Clone`.
/// Equality and hashing are over the ascending `(key, values)` sequence; they
/// do not depend on the rank layout or the storage representation.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::integer::FrozenIntMultimap;
/// let m = FrozenIntMultimap::try_from_entries(vec![(9_u32, 2), (4, 7), (9, 1), (9, 2)]).unwrap();
/// assert_eq!(m.get_values(&9), &[2, 1, 2]);
/// assert_eq!(m.get_values(&5), &[] as &[i32]);
/// assert_eq!((m.distinct_keys_len(), m.total_values_len()), (2, 4));
/// ```
pub struct FrozenIntMultimap<K: IntKey, V>(Csr<K, V>);

frozen_common!(FrozenIntMultimap);

impl<K: IntKey, V> FrozenIntMultimap<K, V> {
    /// Build under [`IntRankedPolicy::auto`]; every value is kept.
    ///
    /// # Errors
    /// As [`try_from_entries_with_policy`](Self::try_from_entries_with_policy).
    pub fn try_from_entries(
        entries: Vec<(K, V)>,
    ) -> Result<Self, Rejected<Vec<(K, V)>, IntSetError>> {
        Self::try_from_entries_with_policy(entries, IntRankedPolicy::auto())
    }

    /// Build under an explicit rank layout and budgets. The values of a key
    /// form one fiber in input order, with their duplicates.
    ///
    /// # Errors
    /// A codec-law violation, a budget excess or a staging overflow. The error
    /// holds the original vector: same allocation, same order, every entry,
    /// and no value dropped.
    pub fn try_from_entries_with_policy(
        entries: Vec<(K, V)>,
        policy: IntRankedPolicy,
    ) -> Result<Self, Rejected<Vec<(K, V)>, IntSetError>> {
        Csr::try_group(entries, policy).map(Self)
    }
}

/// Frozen set multimap of encoded integer keys: the values of a key are
/// strictly ascending and distinct.
///
/// The storage, lookup, rejection and equality rules are those of
/// [`FrozenIntMultimap`]. The type denotes a Boolean relation between keys
/// and values; [`compose`](Self::compose) is its relational composition.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::integer::FrozenIntSetMultimap;
/// let m = FrozenIntSetMultimap::try_from_entries(vec![(9_u32, 2), (9, 1), (9, 2)]).unwrap();
/// assert_eq!(m.get_values(&9), &[1, 2]);
/// assert_eq!((m.distinct_keys_len(), m.total_values_len()), (1, 2));
/// assert!(m.contains_entry(&9, &1) && !m.contains_entry(&9, &3));
/// ```
pub struct FrozenIntSetMultimap<K: IntKey, V>(Csr<K, V>);

frozen_common!(FrozenIntSetMultimap);

impl<K: IntKey, V: Ord> FrozenIntSetMultimap<K, V> {
    /// Build under [`IntRankedPolicy::auto`]; each fiber is sorted and its
    /// repeated values are removed.
    ///
    /// # Errors
    /// As [`try_from_entries_with_policy`](Self::try_from_entries_with_policy).
    pub fn try_from_entries(
        entries: Vec<(K, V)>,
    ) -> Result<Self, Rejected<Vec<(K, V)>, IntSetError>> {
        Self::try_from_entries_with_policy(entries, IntRankedPolicy::auto())
    }

    /// Build under an explicit rank layout and budgets. The values of a key
    /// form one strictly ascending fiber; of several equal values the first
    /// in input order is kept, and the others are dropped after validation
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
        Csr::try_group(entries, policy).map(|csr| Self(csr.into_set_fibers()))
    }

    /// `true` if `key` is related to `value`. One rank lookup and one binary
    /// search.
    pub fn contains_entry(&self, key: &K, value: &V) -> bool {
        self.0.get_values(key).binary_search(value).is_ok()
    }
}

impl<K: IntKey, V> FrozenIntSetMultimap<K, V> {
    /// Relational composition with `other`: the result relates `a` to `c` if
    /// and only if some `b` has `(a, b)` in `self` and `(b, c)` in `other`.
    ///
    /// Each result fiber is strictly ascending without duplicates. A key with
    /// no reachable `c` is absent. `other` is any [`MultimapSliceRef`] over
    /// `V`: an encoded multimap, or a multimap of another profile. A fiber of
    /// `other` that is unordered or holds duplicates (a sequence fiber) is
    /// read as its set of values.
    ///
    /// [`IntRankedPolicy::max_total_bytes`] applies at construction. The result
    /// uses the automatic rank layout under this multimap's dense budget and
    /// can exceed its original total budget.
    ///
    /// ```
    /// # extern crate frost_integer as frost;
    /// use frost::integer::FrozenIntSetMultimap;
    /// let r = FrozenIntSetMultimap::try_from_entries(vec![(1_u32, 10_u8), (1, 20), (2, 30)]).unwrap();
    /// let s = FrozenIntSetMultimap::try_from_entries(vec![(10_u8, 'x'), (20, 'x'), (20, 'y')]).unwrap();
    /// let rs = r.compose(&s);
    /// assert_eq!(rs.get_values(&1), &['x', 'y']); // both paths to 'x' give one 'x'
    /// assert!(!rs.contains_key(&2));              // 30 relates to nothing
    /// ```
    ///
    /// # Panics
    /// If staging the result keys would exceed `isize::MAX` bytes, or if the
    /// key codec breaks its laws between construction and this call. This
    /// multimap's own keys already passed both checks.
    pub fn compose<M>(&self, other: &M) -> FrozenIntSetMultimap<K, M::Value>
    where
        M: MultimapSliceRef<V> + ?Sized,
        M::Value: Ord + Clone,
    {
        let mut keys: Vec<K> = Vec::new();
        let mut offsets: Vec<usize> = Vec::new();
        offsets.push(0);
        let mut values: Vec<M::Value> = Vec::new();
        for (key, middles) in self {
            let start = values.len();
            for middle in middles {
                values.extend_from_slice(other.get_values(middle));
            }
            if values.len() == start {
                continue; // no image: the key is absent from the result
            }
            values[start..].sort();
            // Remove the repeats of this fiber only; earlier fibers stay.
            let mut kept = start + 1;
            for read in start + 1..values.len() {
                if values[read].cmp(&values[kept - 1]) != Ordering::Equal {
                    values.swap(kept, read);
                    kept += 1;
                }
            }
            values.truncate(kept);
            keys.push(key);
            offsets.push(kept);
        }
        // The kept keys are a subsequence of this multimap's ascending keys.
        let policy = IntRankedPolicy::auto().with_dense_budget(self.limits().max_dense_bytes());
        let ranked = IntRankedKeys::try_from_keys(keys, policy).unwrap_or_else(|rejection| {
            panic!("integer multimap composition failed: {}", rejection.error)
        });
        assert_eq!(
            ranked.len() + 1,
            offsets.len(),
            "integer multimap composition failed: the kept keys are not strictly ascending"
        );
        FrozenIntSetMultimap(Csr {
            keys: ranked,
            offsets: offsets.into_boxed_slice(),
            values: values.into_boxed_slice(),
        })
    }
}
