//! Safe transparent adapters for persistent collections from `imbl` (`imbl-7`).
//!
//! These collections share immutable nodes. A mutation of an independently owned
//! clone uses copy-on-write, so retaining that clone cannot mutate frozen shape.

use core::borrow::Borrow;
use core::hash::Hash;

use imbl::shared_ptr::DefaultSharedPtr;

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_new, sealed};
use frost_core::read::{
    DequeRead, ElementType, Elements, Entries, Len, LookupRef, MapTypes, OrderedElements,
    OrderedEntries, SetContains, SetGet, ValueRef,
};
use frost_core::write::{MapInsert, MapRemove, Push, SetInsert, SetRemove};
use frost_core::{Eligible, FreezeWith, Frozen, Retain};

/// Transparent Frost adapter owning an [`imbl::HashMap`].
pub type ImblMap<K, V> = Adapter<imbl::HashMap<K, V>>;

/// Transparent Frost adapter owning an [`imbl::OrdMap`].
pub type ImblOrdMap<K, V> = Adapter<imbl::OrdMap<K, V>>;

/// Transparent Frost adapter owning an [`imbl::HashSet`].
pub type ImblSet<T> = Adapter<imbl::HashSet<T>>;

/// Transparent Frost adapter owning an [`imbl::OrdSet`].
pub type ImblOrdSet<T> = Adapter<imbl::OrdSet<T>>;

/// Transparent Frost adapter owning an [`imbl::Vector`].
pub type ImblVector<T> = Adapter<imbl::Vector<T>>;

macro_rules! map_adapter {
    ($map:ident) => {
        impl<K, V> sealed::Eligible for Adapter<imbl::$map<K, V>> {}
        impl<K, V> Eligible for Adapter<imbl::$map<K, V>> {}

        impl<K, V> FreezeWith<Retain> for Adapter<imbl::$map<K, V>> {
            type Output = Frozen<Self>;

            fn freeze_with(self, _: Retain) -> Self::Output {
                frozen_new(self)
            }
        }

        impl<K, V> Len for Adapter<imbl::$map<K, V>> {
            fn len(&self) -> usize {
                imbl::$map::len(&self.0)
            }
        }

        impl<K, V> Len for AdapterRef<'_, imbl::$map<K, V>> {
            fn len(&self) -> usize {
                imbl::$map::len(self.0)
            }
        }

        impl<K, V> MapTypes for Adapter<imbl::$map<K, V>> {
            type Key = K;
            type Value = V;
        }

        impl<K, V> MapTypes for AdapterRef<'_, imbl::$map<K, V>> {
            type Key = K;
            type Value = V;
        }
    };
}

map_adapter!(HashMap);
map_adapter!(OrdMap);

impl<K, V> Entries for ImblMap<K, V> {
    type Iter<'a>
        = imbl::hashmap::Iter<'a, K, V, DefaultSharedPtr>
    where
        Self: 'a;

    fn entries(&self) -> Self::Iter<'_> {
        imbl::HashMap::iter(&self.0)
    }
}

impl<K, V> Entries for AdapterRef<'_, imbl::HashMap<K, V>> {
    type Iter<'a>
        = imbl::hashmap::Iter<'a, K, V, DefaultSharedPtr>
    where
        Self: 'a;

    fn entries(&self) -> Self::Iter<'_> {
        imbl::HashMap::iter(self.0)
    }
}

impl<K: Ord, V> Entries for ImblOrdMap<K, V> {
    type Iter<'a>
        = imbl::ordmap::Iter<'a, K, V, DefaultSharedPtr>
    where
        Self: 'a;

    fn entries(&self) -> Self::Iter<'_> {
        imbl::OrdMap::iter(&self.0)
    }
}

impl<K: Ord, V> Entries for AdapterRef<'_, imbl::OrdMap<K, V>> {
    type Iter<'a>
        = imbl::ordmap::Iter<'a, K, V, DefaultSharedPtr>
    where
        Self: 'a;

    fn entries(&self) -> Self::Iter<'_> {
        imbl::OrdMap::iter(self.0)
    }
}

impl<K, V, Q: ?Sized> LookupRef<Q> for ImblMap<K, V>
where
    K: Borrow<Q> + Eq + Hash,
    Q: Eq + Hash,
{
    fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
        imbl::HashMap::get_key_value(&self.0, query)
    }
}

impl<K, V, Q: ?Sized> LookupRef<Q> for AdapterRef<'_, imbl::HashMap<K, V>>
where
    K: Borrow<Q> + Eq + Hash,
    Q: Eq + Hash,
{
    fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
        imbl::HashMap::get_key_value(self.0, query)
    }
}

impl<K, V, Q: ?Sized> LookupRef<Q> for ImblOrdMap<K, V>
where
    K: Borrow<Q> + Ord,
    Q: Ord,
{
    fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
        imbl::OrdMap::get_key_value(&self.0, query)
    }
}

impl<K, V, Q: ?Sized> LookupRef<Q> for AdapterRef<'_, imbl::OrdMap<K, V>>
where
    K: Borrow<Q> + Ord,
    Q: Ord,
{
    fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
        imbl::OrdMap::get_key_value(self.0, query)
    }
}

impl<K: Clone + Eq + Hash, V: Clone> MapInsert for ImblMap<K, V> {
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        // Native imbl insertion replaces the stored key as well. The capability
        // contract retains it, so an occupied entry must update only its value.
        if let Some(stored) = self.0.get_mut(&key) {
            Some(core::mem::replace(stored, value))
        } else {
            imbl::HashMap::insert(&mut self.0, key, value)
        }
    }
}

impl<K: Clone + Ord, V: Clone> MapInsert for ImblOrdMap<K, V> {
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        if let Some(stored) = self.0.get_mut(&key) {
            Some(core::mem::replace(stored, value))
        } else {
            imbl::OrdMap::insert(&mut self.0, key, value)
        }
    }
}

impl<K, V, Q: ?Sized> MapRemove<Q> for ImblMap<K, V>
where
    K: Borrow<Q> + Clone + Eq + Hash,
    V: Clone,
    Q: Eq + Hash,
{
    fn remove_entry(&mut self, query: &Q) -> Option<(K, V)> {
        self.0.remove_with_key(query)
    }
}

impl<K, V, Q: ?Sized> MapRemove<Q> for ImblOrdMap<K, V>
where
    K: Borrow<Q> + Clone + Ord,
    V: Clone,
    Q: Ord,
{
    fn remove_entry(&mut self, query: &Q) -> Option<(K, V)> {
        self.0.remove_with_key(query)
    }
}

impl<K: Ord, V> OrderedEntries for ImblOrdMap<K, V> {
    fn first_key_value(&self) -> Option<(&K, &V)> {
        self.0.get_min().map(|(key, value)| (key, value))
    }

    fn last_key_value(&self) -> Option<(&K, &V)> {
        self.0.get_max().map(|(key, value)| (key, value))
    }
}

impl<K: Ord, V> OrderedEntries for AdapterRef<'_, imbl::OrdMap<K, V>> {
    fn first_key_value(&self) -> Option<(&K, &V)> {
        self.0.get_min().map(|(key, value)| (key, value))
    }

    fn last_key_value(&self) -> Option<(&K, &V)> {
        self.0.get_max().map(|(key, value)| (key, value))
    }
}

macro_rules! set_adapter {
    ($set:ident) => {
        impl<T> sealed::Eligible for Adapter<imbl::$set<T>> {}
        impl<T> Eligible for Adapter<imbl::$set<T>> {}

        impl<T> FreezeWith<Retain> for Adapter<imbl::$set<T>> {
            type Output = Frozen<Self>;

            fn freeze_with(self, _: Retain) -> Self::Output {
                frozen_new(self)
            }
        }

        impl<T> Len for Adapter<imbl::$set<T>> {
            fn len(&self) -> usize {
                imbl::$set::len(&self.0)
            }
        }

        impl<T> Len for AdapterRef<'_, imbl::$set<T>> {
            fn len(&self) -> usize {
                imbl::$set::len(self.0)
            }
        }

        impl<T> ElementType for Adapter<imbl::$set<T>> {
            type Item = T;
        }

        impl<T> ElementType for AdapterRef<'_, imbl::$set<T>> {
            type Item = T;
        }
    };
}

set_adapter!(HashSet);
set_adapter!(OrdSet);

impl<T: Clone + Eq + Hash> SetInsert for ImblSet<T> {
    fn insert(&mut self, value: T) -> bool {
        // Native insertion replaces the equivalent representative. Preserve
        // the first representative required by Frost's mutation capability.
        if self.0.contains(&value) {
            false
        } else {
            imbl::HashSet::insert(&mut self.0, value);
            true
        }
    }
}

impl<T: Clone + Ord> SetInsert for ImblOrdSet<T> {
    fn insert(&mut self, value: T) -> bool {
        if self.0.contains(&value) {
            false
        } else {
            imbl::OrdSet::insert(&mut self.0, value);
            true
        }
    }
}

impl<T, Q: ?Sized> SetRemove<Q> for ImblSet<T>
where
    T: Borrow<Q> + Clone + Eq + Hash,
    Q: Eq + Hash,
{
    fn remove(&mut self, query: &Q) -> bool {
        imbl::HashSet::remove(&mut self.0, query).is_some()
    }
}

impl<T, Q: ?Sized> SetRemove<Q> for ImblOrdSet<T>
where
    T: Borrow<Q> + Clone + Ord,
    Q: Ord,
{
    fn remove(&mut self, query: &Q) -> bool {
        imbl::OrdSet::remove(&mut self.0, query).is_some()
    }
}

// Native HashSet::iter has weaker bounds than its borrowed IntoIterator impl;
// using the named iterator preserves those native read capabilities.
impl<T> Elements for ImblSet<T> {
    type Iter<'a>
        = imbl::hashset::Iter<'a, T, DefaultSharedPtr>
    where
        Self: 'a;

    fn elements(&self) -> Self::Iter<'_> {
        imbl::HashSet::iter(&self.0)
    }
}

impl<T> Elements for AdapterRef<'_, imbl::HashSet<T>> {
    type Iter<'a>
        = imbl::hashset::Iter<'a, T, DefaultSharedPtr>
    where
        Self: 'a;

    fn elements(&self) -> Self::Iter<'_> {
        imbl::HashSet::iter(self.0)
    }
}

impl<T: Ord> Elements for ImblOrdSet<T> {
    type Iter<'a>
        = imbl::ordset::Iter<'a, T, DefaultSharedPtr>
    where
        Self: 'a;

    fn elements(&self) -> Self::Iter<'_> {
        imbl::OrdSet::iter(&self.0)
    }
}

impl<T: Ord> Elements for AdapterRef<'_, imbl::OrdSet<T>> {
    type Iter<'a>
        = imbl::ordset::Iter<'a, T, DefaultSharedPtr>
    where
        Self: 'a;

    fn elements(&self) -> Self::Iter<'_> {
        imbl::OrdSet::iter(self.0)
    }
}

impl<T, Q: ?Sized> SetContains<Q> for ImblSet<T>
where
    T: Borrow<Q> + Eq + Hash,
    Q: Eq + Hash,
{
    fn contains(&self, query: &Q) -> bool {
        imbl::HashSet::contains(&self.0, query)
    }
}

impl<T, Q: ?Sized> SetContains<Q> for AdapterRef<'_, imbl::HashSet<T>>
where
    T: Borrow<Q> + Eq + Hash,
    Q: Eq + Hash,
{
    fn contains(&self, query: &Q) -> bool {
        imbl::HashSet::contains(self.0, query)
    }
}

// imbl 7 exposes HashSet::contains, but no stored-representative lookup.
// Deliberately omit SetGet instead of hiding a linear scan in a hash lookup.

impl<T, Q: ?Sized> SetContains<Q> for ImblOrdSet<T>
where
    T: Borrow<Q> + Ord,
    Q: Ord,
{
    fn contains(&self, query: &Q) -> bool {
        imbl::OrdSet::contains(&self.0, query)
    }
}

impl<T, Q: ?Sized> SetContains<Q> for AdapterRef<'_, imbl::OrdSet<T>>
where
    T: Borrow<Q> + Ord,
    Q: Ord,
{
    fn contains(&self, query: &Q) -> bool {
        imbl::OrdSet::contains(self.0, query)
    }
}

impl<T, Q: ?Sized> SetGet<Q> for ImblOrdSet<T>
where
    T: Borrow<Q> + Ord,
    Q: Ord,
{
    fn get(&self, query: &Q) -> Option<&T> {
        imbl::OrdSet::get(&self.0, query)
    }
}

impl<T, Q: ?Sized> SetGet<Q> for AdapterRef<'_, imbl::OrdSet<T>>
where
    T: Borrow<Q> + Ord,
    Q: Ord,
{
    fn get(&self, query: &Q) -> Option<&T> {
        imbl::OrdSet::get(self.0, query)
    }
}

impl<T: Ord> OrderedElements for ImblOrdSet<T> {
    fn first_element(&self) -> Option<&T> {
        self.0.get_min()
    }

    fn last_element(&self) -> Option<&T> {
        self.0.get_max()
    }
}

impl<T: Ord> OrderedElements for AdapterRef<'_, imbl::OrdSet<T>> {
    fn first_element(&self) -> Option<&T> {
        self.0.get_min()
    }

    fn last_element(&self) -> Option<&T> {
        self.0.get_max()
    }
}

impl<T> sealed::Eligible for ImblVector<T> {}
impl<T> Eligible for ImblVector<T> {}

impl<T> FreezeWith<Retain> for ImblVector<T> {
    type Output = Frozen<Self>;

    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

macro_rules! impl_vector_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                imbl::Vector::len(&self.0)
            }
        }

        impl<$($g)*> ElementType for $ty {
            type Item = T;
        }

        impl<$($g)*> Elements for $ty {
            type Iter<'a>
                = imbl::vector::Iter<'a, T, DefaultSharedPtr>
            where
                Self: 'a;

            fn elements(&self) -> Self::Iter<'_> {
                imbl::Vector::iter(&self.0)
            }
        }

        impl<$($g)*> ValueRef<usize> for $ty {
            type Value = T;

            fn get_ref(&self, index: &usize) -> Option<&T> {
                self.0.get(*index)
            }
        }

        impl<$($g)*> DequeRead for $ty {
            fn front(&self) -> Option<&T> {
                imbl::Vector::front(&self.0)
            }

            fn back(&self) -> Option<&T> {
                imbl::Vector::back(&self.0)
            }
        }
    )*};
}

impl_vector_reads! {
    ImblVector<T> => [T],
    AdapterRef<'r, imbl::Vector<T>> => ['r, T],
}

impl<T: Clone> Push for ImblVector<T> {
    type Item = T;

    fn push(&mut self, item: T) {
        self.0.push_back(item);
    }
}
