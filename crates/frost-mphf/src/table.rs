//! Reference-counted exact stored-key table shared between [`FrozenMphfSet`]
//! and [`FrozenMphfMap`] for O(1) zero-copy `keys_set()` projection.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::hash::Hash;

#[cfg(not(target_has_atomic = "ptr"))]
pub(crate) use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
pub(crate) use alloc::sync::Arc as Shared;

use crate::index::{IndexScalars, MphfIndex};
use crate::policy::{MphfError, MphfPolicy};

/// Shared exact key table indexed directly by [`MphfIndex`] slot order.
///
/// Invariant: `keys.len() == index.len()`, and for every key `k` in `keys`,
/// `index.lookup(&k) == Some(slot)` where `&keys[slot] == &k`.
#[derive(Debug)]
pub(crate) struct MphfKeyTable<K> {
    index: MphfIndex,
    keys: Box<[K]>,
}

pub(crate) type EntriesBuildResult<K, V> =
    Result<(MphfKeyTable<K>, Box<[V]>), (Vec<(K, V)>, MphfError)>;

impl<K> MphfKeyTable<K> {
    /// Empty key table with zero heap allocations.
    #[must_use]
    pub(crate) fn empty() -> Self {
        Self {
            index: MphfIndex::empty(),
            keys: Box::default(),
        }
    }

    /// Builds an exact key table from `keys`, returning `Err((keys, err))` with
    /// zero dropped keys if construction fails.
    pub(crate) fn try_from_keys(
        keys: Vec<K>,
        policy: MphfPolicy,
    ) -> Result<Self, (Vec<K>, MphfError)>
    where
        K: Eq + Hash,
    {
        let n = keys.len();
        if n == 0 {
            return Ok(Self::empty());
        }

        let index = match MphfIndex::try_build(&keys, |k| k, policy) {
            Ok(index) => index,
            Err(err) => return Err((keys, err)),
        };

        let mut staged: Vec<Option<K>> = Vec::new();
        if staged.try_reserve_exact(n).is_err() {
            return Err((keys, MphfError::CapacityExceeded));
        }
        staged.resize_with(n, || None);

        for key in keys {
            let slot = index
                .lookup(&key)
                .expect("non-empty MphfIndex returns a slot for every build key");
            debug_assert!(staged[slot].is_none(), "MphfIndex must be bijective");
            staged[slot] = Some(key);
        }

        let ordered: Box<[K]> = staged
            .into_iter()
            .map(|slot| slot.expect("every slot in 0..n is populated"))
            .collect();

        Ok(Self {
            index,
            keys: ordered,
        })
    }

    /// Builds an exact key table and parallel slot-ordered value slice from
    /// `entries`, returning `Err((entries, err))` with zero dropped keys or
    /// values if construction fails.
    pub(crate) fn try_from_entries<V>(
        entries: Vec<(K, V)>,
        policy: MphfPolicy,
    ) -> EntriesBuildResult<K, V>
    where
        K: Eq + Hash,
    {
        let n = entries.len();
        if n == 0 {
            return Ok((Self::empty(), Box::default()));
        }

        let index = match MphfIndex::try_build(&entries, |(k, _)| k, policy) {
            Ok(index) => index,
            Err(err) => return Err((entries, err)),
        };

        let mut staged_keys: Vec<Option<K>> = Vec::new();
        if staged_keys.try_reserve_exact(n).is_err() {
            return Err((entries, MphfError::CapacityExceeded));
        }
        let mut staged_vals: Vec<Option<V>> = Vec::new();
        if staged_vals.try_reserve_exact(n).is_err() {
            return Err((entries, MphfError::CapacityExceeded));
        }
        staged_keys.resize_with(n, || None);
        staged_vals.resize_with(n, || None);

        for (key, value) in entries {
            let slot = index
                .lookup(&key)
                .expect("non-empty MphfIndex returns a slot for every build key");
            debug_assert!(staged_keys[slot].is_none(), "MphfIndex must be bijective");
            staged_keys[slot] = Some(key);
            staged_vals[slot] = Some(value);
        }

        let ordered_keys: Box<[K]> = staged_keys
            .into_iter()
            .map(|slot| slot.expect("every key slot in 0..n is populated"))
            .collect();
        let ordered_vals: Box<[V]> = staged_vals
            .into_iter()
            .map(|slot| slot.expect("every value slot in 0..n is populated"))
            .collect();

        Ok((
            Self {
                index,
                keys: ordered_keys,
            },
            ordered_vals,
        ))
    }

    #[inline]
    pub(crate) const fn index(&self) -> &MphfIndex {
        &self.index
    }

    #[inline]
    pub(crate) fn keys(&self) -> &[K] {
        &self.keys
    }

    /// Verifies exact stored-key equivalence using preloaded `scalars` so
    /// hashing and bucket computation begin before dereferencing `Shared`.
    #[inline]
    pub(crate) fn find_with_scalars<Q>(
        &self,
        scalars: &IndexScalars,
        query: &Q,
    ) -> Option<(usize, &K)>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if scalars.len <= 1 {
            if scalars.len == 0 {
                return None;
            }
            let stored = &self.keys[0];
            return (stored.borrow() == query).then_some((0, stored));
        }
        let (bucket, h2) = scalars.hash_and_bucket(query);
        let slot = self.index.slot_from_bucket_h2(scalars, bucket, h2);
        let stored = &self.keys[slot];
        (stored.borrow() == query).then_some((slot, stored))
    }
}
