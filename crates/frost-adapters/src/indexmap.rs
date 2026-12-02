//! Safe transparent adapter for `indexmap::{IndexMap, IndexSet}` (`indexmap-2`).
//!
//! Traversal order is insertion order (or the order produced by an explicit
//! reordering operation before freezing). Removal remains native (`swap_remove`
//! vs `shift_remove`).

use core::hash::{BuildHasher, Hash};

use indexmap::{Equivalent, IndexMap, IndexSet, map, set};

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_backend, frozen_new, sealed};
use frost_core::read::{
    ElementType, Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef, MapTypes, SetContains,
    SetGet,
};
use frost_core::write::{MapInsert, SetInsert};
use frost_core::{Eligible, FreezeWith, Frozen, Retain, Shrink};

/// Transparent Frost adapter owning an [`indexmap::IndexMap`].
pub type IndexMapAdapter<K, V, S> = Adapter<IndexMap<K, V, S>>;

/// Transparent Frost adapter owning an [`indexmap::IndexSet`].
pub type IndexSetAdapter<T, S> = Adapter<IndexSet<T, S>>;

impl<K, V, S> sealed::Eligible for IndexMapAdapter<K, V, S> {}
impl<K, V, S> Eligible for IndexMapAdapter<K, V, S> {}
impl<T, S> sealed::Eligible for IndexSetAdapter<T, S> {}
impl<T, S> Eligible for IndexSetAdapter<T, S> {}

// ---------------------------------------------------------------------------
// IndexMap — Adapter & AdapterRef
// ---------------------------------------------------------------------------

macro_rules! impl_map_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                IndexMap::len(&self.0)
            }
        }

        impl<$($g)*> MapTypes for $ty {
            type Key = K;
            type Value = V;
        }

        impl<$($g)*, Q> LookupRef<Q> for $ty
        where
            Q: Hash + Equivalent<K> + ?Sized,
            S: BuildHasher,
        {
            fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
                IndexMap::get_key_value(&self.0, query)
            }
        }

        impl<$($g)*> Entries for $ty {
            type Iter<'a>
                = map::Iter<'a, K, V>
            where
                Self: 'a;
            fn entries(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }

        impl<$($g)*> IndexedEntries for $ty {
            fn get_index(&self, index: usize) -> Option<(&K, &V)> {
                IndexMap::get_index(&self.0, index)
            }
        }

        impl<$($g)*, Q> IndexOf<Q> for $ty
        where
            Q: Hash + Equivalent<K> + ?Sized,
            S: BuildHasher,
        {
            fn get_index_of(&self, query: &Q) -> Option<usize> {
                IndexMap::get_index_of(&self.0, query)
            }
        }
    )*};
}

impl_map_reads! {
    IndexMapAdapter<K, V, S> => [K, V, S],
    AdapterRef<'r, IndexMap<K, V, S>> => ['r, K, V, S],
}

impl<K, V, S> MapInsert for IndexMapAdapter<K, V, S>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        IndexMap::insert(&mut self.0, key, value)
    }
}

impl<K, V, S> FreezeWith<Retain> for IndexMapAdapter<K, V, S> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Frozen<Self> {
        frozen_new(self)
    }
}

/// Shrinks entries and index in place; order and hasher preserved.
impl<K, V, S> FreezeWith<Shrink> for IndexMapAdapter<K, V, S> {
    type Output = Frozen<Self>;
    fn freeze_with(mut self, _: Shrink) -> Frozen<Self> {
        self.0.shrink_to_fit();
        frozen_new(self)
    }
}

// ---------------------------------------------------------------------------
// IndexSet — Adapter & AdapterRef
// ---------------------------------------------------------------------------

macro_rules! impl_set_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                IndexSet::len(&self.0)
            }
        }

        impl<$($g)*> ElementType for $ty {
            type Item = T;
        }

        impl<$($g)*> Elements for $ty {
            type Iter<'a>
                = set::Iter<'a, T>
            where
                Self: 'a;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }

        impl<$($g)*, Q> SetContains<Q> for $ty
        where
            Q: Hash + Equivalent<T> + ?Sized,
            S: BuildHasher,
        {
            fn contains(&self, query: &Q) -> bool {
                IndexSet::contains(&self.0, query)
            }
        }

        impl<$($g)*, Q> SetGet<Q> for $ty
        where
            Q: Hash + Equivalent<T> + ?Sized,
            S: BuildHasher,
        {
            fn get(&self, query: &Q) -> Option<&T> {
                IndexSet::get(&self.0, query)
            }
        }
    )*};
}

impl_set_reads! {
    IndexSetAdapter<T, S> => [T, S],
    AdapterRef<'r, IndexSet<T, S>> => ['r, T, S],
}

impl<T, S> SetInsert for IndexSetAdapter<T, S>
where
    T: Eq + Hash,
    S: BuildHasher,
{
    fn insert(&mut self, value: T) -> bool {
        IndexSet::insert(&mut self.0, value)
    }
}

impl<T, S> FreezeWith<Retain> for IndexSetAdapter<T, S> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Frozen<Self> {
        frozen_new(self)
    }
}

impl<T, S> FreezeWith<Shrink> for IndexSetAdapter<T, S> {
    type Output = Frozen<Self>;
    fn freeze_with(mut self, _: Shrink) -> Self::Output {
        self.0.shrink_to_fit();
        frozen_new(self)
    }
}

/// Extension queries on `Frozen<IndexSetAdapter<T, S>>`.
pub trait IndexSetFrozenExt {
    /// Stored element type.
    type Item;

    /// Element at insertion position `index`.
    fn get_index(&self, index: usize) -> Option<&Self::Item>;
}

impl<T, S> IndexSetFrozenExt for Frozen<IndexSetAdapter<T, S>> {
    type Item = T;

    #[inline]
    fn get_index(&self, index: usize) -> Option<&T> {
        frozen_backend(self).inner().get_index(index)
    }
}
