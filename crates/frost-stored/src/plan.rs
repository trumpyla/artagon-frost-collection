//! Stored freeze plans (`Compact`, `Sorted`, `CompactExt`) and local RFC 2451
//! conversions from standard-library collections into Frost's stored families.
//!
//! A plan that is *not* implemented for a backend is a compile error, not a
//! silent fallback. `BinaryHeap` deliberately has no `Compact` plan because
//! "compact" is ambiguous between storage order and priority order:
//!
#![cfg_attr(
    feature = "std",
    doc = r"
```compile_fail,E0277
# extern crate frost_stored as frost;
use frost::prelude::*;
let h = std::collections::BinaryHeap::from([3, 1, 2]);
let _ = h.compact();
```
"
)]

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, BinaryHeap, LinkedList, VecDeque};
use alloc::vec::Vec;
#[cfg(feature = "std")]
use core::hash::{BuildHasher, Hash};

pub use frost_core::plan::{
    DuplicateElement, DuplicateKey, ExactLen, FreezeWith, LengthMismatch, NotSortedUnique,
    Rejected, Retain, SealExt, Shrink, TryFreezePlan, TryFreezeWith,
};

#[cfg(feature = "std")]
use crate::family::{FrozenHashMap, FrozenHashSet};
use crate::family::{FrozenOrderedMap, FrozenOrderedSet, FrozenVec};
use frost_core::Frozen;

/// Convert to the family's compact representation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Compact;

/// Heap → ascending sorted sequence (priority order made explicit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sorted;

/// Method-call sugar for [`Compact`] freeze plans. Blanket-implemented;
/// [`compact`](Self::compact) is available whenever [`FreezeWith<Compact>`]
/// exists.
///
/// **Stability promise:** this trait's method set is closed (`compact`).
pub trait CompactExt: Sized {
    /// `freeze_with(Compact)`: compact family representation; may reallocate.
    #[inline]
    fn compact(self) -> <Self as FreezeWith<Compact>>::Output
    where
        Self: FreezeWith<Compact>,
    {
        self.freeze_with(Compact)
    }
}

impl<T> CompactExt for T {}

// ---------------------------------------------------------------------------
// Local RFC 2451 `Compact` / `Sorted` plans for all 14 stdlib / Frozen<stdlib>
// types targeting `frost-stored` families.
// ---------------------------------------------------------------------------

/// Drops excess capacity. Reuses the allocation when `len == capacity`.
impl<T> FreezeWith<Compact> for Vec<T> {
    type Output = FrozenVec<T>;
    fn freeze_with(self, _: Compact) -> FrozenVec<T> {
        FrozenVec::from(self)
    }
}

/// O(1): already exact-length.
impl<T> FreezeWith<Compact> for Box<[T]> {
    type Output = FrozenVec<T>;
    fn freeze_with(self, _: Compact) -> FrozenVec<T> {
        FrozenVec::from(self)
    }
}

/// `Vec::from(VecDeque)` reuses the buffer but may move elements to make the
/// ring contiguous; `into_boxed_slice` may then reallocate.
impl<T> FreezeWith<Compact> for VecDeque<T> {
    type Output = FrozenVec<T>;
    fn freeze_with(self, _: Compact) -> FrozenVec<T> {
        FrozenVec::from(Vec::from(self))
    }
}

/// O(n): allocates one contiguous buffer and moves every element.
impl<T> FreezeWith<Compact> for LinkedList<T> {
    type Output = FrozenVec<T>;
    fn freeze_with(self, _: Compact) -> FrozenVec<T> {
        self.into_iter().collect()
    }
}

/// Frozen → more compact frozen; never passes through a mutable state the
/// caller can observe.
impl<T> FreezeWith<Compact> for Frozen<Vec<T>> {
    type Output = FrozenVec<T>;
    fn freeze_with(self, _: Compact) -> FrozenVec<T> {
        FrozenVec::from(self.into_inner())
    }
}

/// Ascending priority order (`BinaryHeap::into_sorted_vec`), in place.
impl<T: Ord> FreezeWith<Sorted> for BinaryHeap<T> {
    type Output = FrozenVec<T>;
    fn freeze_with(self, _: Sorted) -> FrozenVec<T> {
        FrozenVec::from(self.into_sorted_vec())
    }
}

/// O(n) moves into sorted boxed entries; keys are already unique and sorted,
/// so no comparison is performed.
impl<K, V> FreezeWith<Compact> for BTreeMap<K, V> {
    type Output = FrozenOrderedMap<K, V>;
    fn freeze_with(self, _: Compact) -> FrozenOrderedMap<K, V> {
        FrozenOrderedMap::from_btree(self)
    }
}

impl<K, V> FreezeWith<Compact> for Frozen<BTreeMap<K, V>> {
    type Output = FrozenOrderedMap<K, V>;
    fn freeze_with(self, _: Compact) -> FrozenOrderedMap<K, V> {
        FrozenOrderedMap::from_btree(self.into_inner())
    }
}

impl<T> FreezeWith<Compact> for BTreeSet<T> {
    type Output = FrozenOrderedSet<T>;
    fn freeze_with(self, _: Compact) -> FrozenOrderedSet<T> {
        FrozenOrderedSet::from_btree(self)
    }
}

impl<T> FreezeWith<Compact> for Frozen<BTreeSet<T>> {
    type Output = FrozenOrderedSet<T>;
    fn freeze_with(self, _: Compact) -> FrozenOrderedSet<T> {
        FrozenOrderedSet::from_btree(self.into_inner())
    }
}

/// `shrink_to_fit` (may reallocate and rehash), then freeze. Hasher retained.
#[cfg(feature = "std")]
impl<K, V, S> FreezeWith<Compact> for std::collections::HashMap<K, V, S>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    type Output = FrozenHashMap<K, V, S>;
    fn freeze_with(self, _: Compact) -> FrozenHashMap<K, V, S> {
        FrozenHashMap::from_map(self)
    }
}

#[cfg(feature = "std")]
impl<K, V, S> FreezeWith<Compact> for Frozen<std::collections::HashMap<K, V, S>>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    type Output = FrozenHashMap<K, V, S>;
    fn freeze_with(self, _: Compact) -> FrozenHashMap<K, V, S> {
        FrozenHashMap::from_map(self.into_inner())
    }
}

/// Shrinks the table and returns the hash-set family, retaining the hasher.
#[cfg(feature = "std")]
impl<T, S> FreezeWith<Compact> for std::collections::HashSet<T, S>
where
    T: Eq + Hash,
    S: BuildHasher,
{
    type Output = FrozenHashSet<T, S>;
    fn freeze_with(self, _: Compact) -> Self::Output {
        FrozenHashSet::from_set(self)
    }
}

#[cfg(feature = "std")]
impl<T: Eq + Hash, S: BuildHasher> FreezeWith<Compact> for Frozen<std::collections::HashSet<T, S>> {
    type Output = FrozenHashSet<T, S>;
    fn freeze_with(self, _: Compact) -> Self::Output {
        FrozenHashSet::from_set(self.into_inner())
    }
}
