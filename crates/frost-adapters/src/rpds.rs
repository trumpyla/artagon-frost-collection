//! Safe transparent adapters for MIT-licensed persistent collections from
//! `rpds` (`rpds-1`, Tier B `std`).
//!
//! All five adapters wrap `rpds`'s `Sync` (`ArcTK`) persistent structures so
//! frozen values (`Frozen<Rpds*>`) are `Send + Sync` and implement
//! [`SnapshotValue`](crate::SnapshotValue). Independent clones share immutable
//! nodes via copy-on-write, so mutating a clone cannot alter a frozen snapshot.

use core::borrow::Borrow;
use core::hash::{BuildHasher, Hash};
use std::collections::hash_map::RandomState;

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_new, sealed};
use frost_core::read::{
    DequeRead, ElementType, Elements, Entries, Len, LookupRef, MapTypes, OrderedElements,
    OrderedEntries, SetContains, SetGet, ValueRef,
};
use frost_core::write::{MapInsert, MapRemove, Push, SetInsert, SetRemove};
use frost_core::{Eligible, FreezeWith, Frozen, Retain};

/// Transparent Frost adapter owning an [`rpds::HashTrieMapSync`].
pub type RpdsHashMap<K, V, H = RandomState> = Adapter<rpds::HashTrieMapSync<K, V, H>>;

/// Transparent Frost adapter owning an [`rpds::RedBlackTreeMapSync`].
pub type RpdsOrdMap<K, V> = Adapter<rpds::RedBlackTreeMapSync<K, V>>;

/// Transparent Frost adapter owning an [`rpds::HashTrieSetSync`].
pub type RpdsHashSet<T, H = RandomState> = Adapter<rpds::HashTrieSetSync<T, H>>;

/// Transparent Frost adapter owning an [`rpds::RedBlackTreeSetSync`].
pub type RpdsOrdSet<T> = Adapter<rpds::RedBlackTreeSetSync<T>>;

/// Transparent Frost adapter owning an [`rpds::VectorSync`].
pub type RpdsVector<T> = Adapter<rpds::VectorSync<T>>;

// ---------------------------------------------------------------------------
// HashTrieMapSync — Adapter & AdapterRef
// ---------------------------------------------------------------------------

impl<K, V, H: BuildHasher> sealed::Eligible for RpdsHashMap<K, V, H> {}
impl<K, V, H: BuildHasher> Eligible for RpdsHashMap<K, V, H> {}

impl<K, V, H: BuildHasher> FreezeWith<Retain> for RpdsHashMap<K, V, H> {
    type Output = Frozen<Self>;

    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

macro_rules! impl_hash_map_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty
        where
            K: Eq + Hash,
            H: BuildHasher + Clone,
        {
            fn len(&self) -> usize {
                rpds::HashTrieMap::size(&self.0)
            }
        }

        impl<$($g)*> MapTypes for $ty
        where
            H: BuildHasher,
        {
            type Key = K;
            type Value = V;
        }

        impl<$($g)*, Q: ?Sized> LookupRef<Q> for $ty
        where
            K: Borrow<Q> + Eq + Hash,
            Q: Eq + Hash,
            H: BuildHasher + Clone,
        {
            fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
                rpds::HashTrieMap::get_key_value(&self.0, query)
            }
        }

        impl<$($g)*> Entries for $ty
        where
            K: Eq + Hash,
            H: BuildHasher + Clone,
        {
            type Iter<'a>
                = <&'a rpds::HashTrieMapSync<K, V> as IntoIterator>::IntoIter
            where
                Self: 'a;

            fn entries(&self) -> Self::Iter<'_> {
                rpds::HashTrieMap::iter(&self.0)
            }
        }
    )*};
}

impl_hash_map_reads! {
    RpdsHashMap<K, V, H> => [K, V, H],
    AdapterRef<'r, rpds::HashTrieMapSync<K, V, H>> => ['r, K, V, H],
}

impl<K, V, H> MapInsert for RpdsHashMap<K, V, H>
where
    K: Clone + Eq + Hash,
    V: Clone,
    H: BuildHasher + Clone,
{
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        // Native rpds insertion replaces the stored key as well. Frost's
        // MapInsert contract retains the first equivalent stored key and
        // replaces only its value.
        if let Some(stored) = self.0.get_mut(&key) {
            Some(core::mem::replace(stored, value))
        } else {
            self.0.insert_mut(key, value);
            None
        }
    }
}

impl<K, V, H, Q: ?Sized> MapRemove<Q> for RpdsHashMap<K, V, H>
where
    K: Borrow<Q> + Clone + Eq + Hash,
    V: Clone,
    Q: Eq + Hash,
    H: BuildHasher + Clone,
{
    fn remove_entry(&mut self, query: &Q) -> Option<(K, V)> {
        let removed = self
            .0
            .get_key_value(query)
            .map(|(k, v)| (k.clone(), v.clone()))?;
        let _ = self.0.remove_mut(query);
        Some(removed)
    }
}

// ---------------------------------------------------------------------------
// RedBlackTreeMapSync — Adapter & AdapterRef
// ---------------------------------------------------------------------------

impl<K, V> sealed::Eligible for RpdsOrdMap<K, V> {}
impl<K, V> Eligible for RpdsOrdMap<K, V> {}

impl<K, V> FreezeWith<Retain> for RpdsOrdMap<K, V> {
    type Output = Frozen<Self>;

    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

macro_rules! impl_ord_map_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty
        where
            K: Ord,
        {
            fn len(&self) -> usize {
                rpds::RedBlackTreeMap::size(&self.0)
            }
        }

        impl<$($g)*> MapTypes for $ty {
            type Key = K;
            type Value = V;
        }

        impl<$($g)*, Q: ?Sized> LookupRef<Q> for $ty
        where
            K: Borrow<Q> + Ord,
            Q: Ord,
        {
            fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
                rpds::RedBlackTreeMap::get_key_value(&self.0, query)
            }
        }

        impl<$($g)*> Entries for $ty
        where
            K: Ord,
        {
            type Iter<'a>
                = <&'a rpds::RedBlackTreeMapSync<K, V> as IntoIterator>::IntoIter
            where
                Self: 'a;

            fn entries(&self) -> Self::Iter<'_> {
                rpds::RedBlackTreeMap::iter(&self.0)
            }
        }

        impl<$($g)*> OrderedEntries for $ty
        where
            K: Ord,
        {
            fn first_key_value(&self) -> Option<(&K, &V)> {
                rpds::RedBlackTreeMap::first(&self.0)
            }

            fn last_key_value(&self) -> Option<(&K, &V)> {
                rpds::RedBlackTreeMap::last(&self.0)
            }
        }
    )*};
}

impl_ord_map_reads! {
    RpdsOrdMap<K, V> => [K, V],
    AdapterRef<'r, rpds::RedBlackTreeMapSync<K, V>> => ['r, K, V],
}

impl<K: Clone + Ord, V: Clone> MapInsert for RpdsOrdMap<K, V> {
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        if let Some(stored) = self.0.get_mut(&key) {
            Some(core::mem::replace(stored, value))
        } else {
            self.0.insert_mut(key, value);
            None
        }
    }
}

impl<K, V, Q: ?Sized> MapRemove<Q> for RpdsOrdMap<K, V>
where
    K: Borrow<Q> + Clone + Ord,
    V: Clone,
    Q: Ord,
{
    fn remove_entry(&mut self, query: &Q) -> Option<(K, V)> {
        let removed = self
            .0
            .get_key_value(query)
            .map(|(k, v)| (k.clone(), v.clone()))?;
        let _ = self.0.remove_mut(query);
        Some(removed)
    }
}

// ---------------------------------------------------------------------------
// HashTrieSetSync — Adapter & AdapterRef
// ---------------------------------------------------------------------------

impl<T: Eq + Hash, H: BuildHasher + Clone> sealed::Eligible for RpdsHashSet<T, H> {}
impl<T: Eq + Hash, H: BuildHasher + Clone> Eligible for RpdsHashSet<T, H> {}

impl<T: Eq + Hash, H: BuildHasher + Clone> FreezeWith<Retain> for RpdsHashSet<T, H> {
    type Output = Frozen<Self>;

    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

macro_rules! impl_hash_set_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty
        where
            T: Eq + Hash,
            H: BuildHasher + Clone,
        {
            fn len(&self) -> usize {
                rpds::HashTrieSet::size(&self.0)
            }
        }

        impl<$($g)*> ElementType for $ty
        where
            T: Eq + Hash,
            H: BuildHasher + Clone,
        {
            type Item = T;
        }

        impl<$($g)*> Elements for $ty
        where
            T: Eq + Hash,
            H: BuildHasher + Clone,
        {
            type Iter<'a>
                = <&'a rpds::HashTrieSetSync<T> as IntoIterator>::IntoIter
            where
                Self: 'a;

            fn elements(&self) -> Self::Iter<'_> {
                rpds::HashTrieSet::iter(&self.0)
            }
        }

        impl<$($g)*, Q: ?Sized> SetContains<Q> for $ty
        where
            T: Borrow<Q> + Eq + Hash,
            Q: Eq + Hash,
            H: BuildHasher + Clone,
        {
            fn contains(&self, query: &Q) -> bool {
                rpds::HashTrieSet::contains(&self.0, query)
            }
        }

        impl<$($g)*, Q: ?Sized> SetGet<Q> for $ty
        where
            T: Borrow<Q> + Eq + Hash,
            Q: Eq + Hash,
            H: BuildHasher + Clone,
        {
            fn get(&self, query: &Q) -> Option<&T> {
                rpds::HashTrieSet::get(&self.0, query)
            }
        }
    )*};
}

impl_hash_set_reads! {
    RpdsHashSet<T, H> => [T, H],
    AdapterRef<'r, rpds::HashTrieSetSync<T, H>> => ['r, T, H],
}

impl<T: Eq + Hash, H: BuildHasher + Clone> SetInsert for RpdsHashSet<T, H> {
    fn insert(&mut self, value: T) -> bool {
        // Preserve the first stored representative required by Frost's SetInsert.
        if self.0.contains(&value) {
            false
        } else {
            self.0.insert_mut(value);
            true
        }
    }
}

impl<T, H, Q: ?Sized> SetRemove<Q> for RpdsHashSet<T, H>
where
    T: Borrow<Q> + Eq + Hash,
    Q: Eq + Hash,
    H: BuildHasher + Clone,
{
    fn remove(&mut self, query: &Q) -> bool {
        self.0.remove_mut(query)
    }
}

// ---------------------------------------------------------------------------
// RedBlackTreeSetSync — Adapter & AdapterRef
// ---------------------------------------------------------------------------

impl<T: Ord> sealed::Eligible for RpdsOrdSet<T> {}
impl<T: Ord> Eligible for RpdsOrdSet<T> {}

impl<T: Ord> FreezeWith<Retain> for RpdsOrdSet<T> {
    type Output = Frozen<Self>;

    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

macro_rules! impl_ord_set_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty
        where
            T: Ord,
        {
            fn len(&self) -> usize {
                rpds::RedBlackTreeSet::size(&self.0)
            }
        }

        impl<$($g)*> ElementType for $ty
        where
            T: Ord,
        {
            type Item = T;
        }

        impl<$($g)*> Elements for $ty
        where
            T: Ord,
        {
            type Iter<'a>
                = <&'a rpds::RedBlackTreeSetSync<T> as IntoIterator>::IntoIter
            where
                Self: 'a;

            fn elements(&self) -> Self::Iter<'_> {
                rpds::RedBlackTreeSet::iter(&self.0)
            }
        }

        impl<$($g)*, Q: ?Sized> SetContains<Q> for $ty
        where
            T: Borrow<Q> + Ord,
            Q: Ord,
        {
            fn contains(&self, query: &Q) -> bool {
                rpds::RedBlackTreeSet::contains(&self.0, query)
            }
        }

        impl<$($g)*, Q: ?Sized> SetGet<Q> for $ty
        where
            T: Borrow<Q> + Ord,
            Q: Ord,
        {
            fn get(&self, query: &Q) -> Option<&T> {
                rpds::RedBlackTreeSet::get(&self.0, query)
            }
        }

        impl<$($g)*> OrderedElements for $ty
        where
            T: Ord,
        {
            fn first_element(&self) -> Option<&T> {
                rpds::RedBlackTreeSet::first(&self.0)
            }

            fn last_element(&self) -> Option<&T> {
                rpds::RedBlackTreeSet::last(&self.0)
            }
        }
    )*};
}

impl_ord_set_reads! {
    RpdsOrdSet<T> => [T],
    AdapterRef<'r, rpds::RedBlackTreeSetSync<T>> => ['r, T],
}

impl<T: Ord> SetInsert for RpdsOrdSet<T> {
    fn insert(&mut self, value: T) -> bool {
        if self.0.contains(&value) {
            false
        } else {
            self.0.insert_mut(value);
            true
        }
    }
}

impl<T, Q: ?Sized> SetRemove<Q> for RpdsOrdSet<T>
where
    T: Borrow<Q> + Ord,
    Q: Ord,
{
    fn remove(&mut self, query: &Q) -> bool {
        self.0.remove_mut(query)
    }
}

// ---------------------------------------------------------------------------
// VectorSync — Adapter & AdapterRef
// ---------------------------------------------------------------------------

impl<T> sealed::Eligible for RpdsVector<T> {}
impl<T> Eligible for RpdsVector<T> {}

impl<T> FreezeWith<Retain> for RpdsVector<T> {
    type Output = Frozen<Self>;

    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

macro_rules! impl_vector_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                rpds::Vector::len(&self.0)
            }
        }

        impl<$($g)*> ElementType for $ty {
            type Item = T;
        }

        impl<$($g)*> Elements for $ty {
            type Iter<'a>
                = <&'a rpds::VectorSync<T> as IntoIterator>::IntoIter
            where
                Self: 'a;

            fn elements(&self) -> Self::Iter<'_> {
                rpds::Vector::iter(&self.0)
            }
        }

        impl<$($g)*> ValueRef<usize> for $ty {
            type Value = T;

            fn get_ref(&self, index: &usize) -> Option<&T> {
                rpds::Vector::get(&self.0, *index)
            }
        }

        impl<$($g)*> DequeRead for $ty {
            fn front(&self) -> Option<&T> {
                rpds::Vector::first(&self.0)
            }

            fn back(&self) -> Option<&T> {
                rpds::Vector::last(&self.0)
            }
        }
    )*};
}

impl_vector_reads! {
    RpdsVector<T> => [T],
    AdapterRef<'r, rpds::VectorSync<T>> => ['r, T],
}

impl<T> Push for RpdsVector<T> {
    type Item = T;

    fn push(&mut self, item: T) {
        self.0.push_back_mut(item);
    }
}
