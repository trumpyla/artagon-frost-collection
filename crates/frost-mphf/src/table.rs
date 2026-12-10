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

use crate::index::{IndexScalars, MphfIndex, permute_in_place};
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
    /// zero dropped keys and unmodified input order if construction fails.
    pub(crate) fn try_from_keys(
        mut keys: Vec<K>,
        policy: MphfPolicy,
    ) -> Result<Self, (Vec<K>, MphfError)>
    where
        K: Eq + Hash,
    {
        let n = keys.len();
        if n == 0 {
            return Ok(Self::empty());
        }

        let (index, slots) = match MphfIndex::try_build_with_slots(&keys, |k| k, policy) {
            Ok(built) => built,
            Err(err) => return Err((keys, err)),
        };

        permute_in_place(&mut keys, slots);

        Ok(Self {
            index,
            keys: keys.into_boxed_slice(),
        })
    }

    /// Builds an exact key table and parallel slot-ordered value slice from
    /// `entries`, returning `Err((entries, err))` with zero dropped keys or
    /// values and unmodified input order if construction fails.
    pub(crate) fn try_from_entries<V>(
        mut entries: Vec<(K, V)>,
        policy: MphfPolicy,
    ) -> EntriesBuildResult<K, V>
    where
        K: Eq + Hash,
    {
        let n = entries.len();
        if n == 0 {
            return Ok((Self::empty(), Box::default()));
        }

        let (index, slots) = match MphfIndex::try_build_with_slots(&entries, |(k, _)| k, policy) {
            Ok(built) => built,
            Err(err) => return Err((entries, err)),
        };

        // Complete all fallible reservations BEFORE the first in-place swap so
        // any allocation failure returns `entries` in its original order.
        let mut out_keys: Vec<K> = Vec::new();
        if out_keys.try_reserve_exact(n).is_err() {
            return Err((entries, MphfError::CapacityExceeded));
        }
        let mut out_vals: Vec<V> = Vec::new();
        if out_vals.try_reserve_exact(n).is_err() {
            return Err((entries, MphfError::CapacityExceeded));
        }

        permute_in_place(&mut entries, slots);
        for (key, value) in entries {
            out_keys.push(key);
            out_vals.push(value);
        }

        Ok((
            Self {
                index,
                keys: out_keys.into_boxed_slice(),
            },
            out_vals.into_boxed_slice(),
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
