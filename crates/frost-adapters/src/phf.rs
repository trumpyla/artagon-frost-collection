//! Safe transparent adapters for compile-time perfect-hash maps and sets from
//! `phf` (`phf-0_14`, `no_std`, zero `alloc`). Declaration order is not key
//! order.

use phf::{PhfEq, PhfHash};

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_new, sealed};
use frost_core::read::{
    ElementType, Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef, MapTypes, SetContains,
    SetGet,
};
use frost_core::{Eligible, FreezeWith, Frozen, Retain};

/// Transparent Frost adapter owning a [`phf::Map`].
pub type PhfMap<K, V> = Adapter<phf::Map<K, V>>;

/// Transparent Frost adapter owning a [`phf::OrderedMap`].
pub type PhfOrderedMap<K, V> = Adapter<phf::OrderedMap<K, V>>;

/// Transparent Frost adapter owning a [`phf::Set`].
pub type PhfSet<T> = Adapter<phf::Set<T>>;

/// Transparent Frost adapter owning a [`phf::OrderedSet`].
pub type PhfOrderedSet<T> = Adapter<phf::OrderedSet<T>>;

macro_rules! maps {
    ($($name:ident, $module:ident);* $(;)?) => {$(
        impl<K, V> sealed::Eligible for Adapter<phf::$name<K, V>> {}
        impl<K, V> Eligible for Adapter<phf::$name<K, V>> {}

        impl<K, V> FreezeWith<Retain> for Adapter<phf::$name<K, V>> {
            type Output = Frozen<Self>;
            fn freeze_with(self, _: Retain) -> Self::Output {
                frozen_new(self)
            }
        }

        impl<K, V> Len for Adapter<phf::$name<K, V>> {
            fn len(&self) -> usize {
                phf::$name::len(&self.0)
            }
        }
        impl<K, V> Len for AdapterRef<'_, phf::$name<K, V>> {
            fn len(&self) -> usize {
                phf::$name::len(self.0)
            }
        }

        impl<K, V> MapTypes for Adapter<phf::$name<K, V>> {
            type Key = K;
            type Value = V;
        }
        impl<K, V> MapTypes for AdapterRef<'_, phf::$name<K, V>> {
            type Key = K;
            type Value = V;
        }

        impl<K, V, Q: ?Sized + Eq + PhfHash> LookupRef<Q> for Adapter<phf::$name<K, V>>
        where
            K: PhfEq<Q>,
        {
            fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
                self.0.get_entry(query)
            }
        }
        impl<K, V, Q: ?Sized + Eq + PhfHash> LookupRef<Q> for AdapterRef<'_, phf::$name<K, V>>
        where
            K: PhfEq<Q>,
        {
            fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
                self.0.get_entry(query)
            }
        }

        impl<K, V> Entries for Adapter<phf::$name<K, V>> {
            type Iter<'a>
                = phf::$module::Entries<'a, K, V>
            where
                Self: 'a;
            fn entries(&self) -> Self::Iter<'_> {
                phf::$name::entries(&self.0)
            }
        }
        impl<K, V> Entries for AdapterRef<'_, phf::$name<K, V>> {
            type Iter<'a>
                = phf::$module::Entries<'a, K, V>
            where
                Self: 'a;
            fn entries(&self) -> Self::Iter<'_> {
                phf::$name::entries(self.0)
            }
        }
    )*};
}

maps! {
    Map, map;
    OrderedMap, ordered_map;
}

impl<K, V> IndexedEntries for PhfOrderedMap<K, V> {
    fn get_index(&self, index: usize) -> Option<(&K, &V)> {
        self.0.index(index)
    }
}

impl<K, V> IndexedEntries for AdapterRef<'_, phf::OrderedMap<K, V>> {
    fn get_index(&self, index: usize) -> Option<(&K, &V)> {
        self.0.index(index)
    }
}

impl<K, V, Q: ?Sized + Eq + PhfHash> IndexOf<Q> for PhfOrderedMap<K, V>
where
    K: PhfEq<Q>,
{
    fn get_index_of(&self, query: &Q) -> Option<usize> {
        self.0.get_index(query)
    }
}

impl<K, V, Q: ?Sized + Eq + PhfHash> IndexOf<Q> for AdapterRef<'_, phf::OrderedMap<K, V>>
where
    K: PhfEq<Q>,
{
    fn get_index_of(&self, query: &Q) -> Option<usize> {
        self.0.get_index(query)
    }
}

macro_rules! sets {
    ($($name:ident, $module:ident);* $(;)?) => {$(
        impl<T> sealed::Eligible for Adapter<phf::$name<T>> {}
        impl<T> Eligible for Adapter<phf::$name<T>> {}

        impl<T> FreezeWith<Retain> for Adapter<phf::$name<T>> {
            type Output = Frozen<Self>;
            fn freeze_with(self, _: Retain) -> Self::Output {
                frozen_new(self)
            }
        }

        impl<T> Len for Adapter<phf::$name<T>> {
            fn len(&self) -> usize {
                phf::$name::len(&self.0)
            }
        }
        impl<T> Len for AdapterRef<'_, phf::$name<T>> {
            fn len(&self) -> usize {
                phf::$name::len(self.0)
            }
        }

        impl<T> ElementType for Adapter<phf::$name<T>> {
            type Item = T;
        }
        impl<T> ElementType for AdapterRef<'_, phf::$name<T>> {
            type Item = T;
        }

        impl<T> Elements for Adapter<phf::$name<T>> {
            type Iter<'a>
                = phf::$module::Iter<'a, T>
            where
                Self: 'a;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }
        impl<T> Elements for AdapterRef<'_, phf::$name<T>> {
            type Iter<'a>
                = phf::$module::Iter<'a, T>
            where
                Self: 'a;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }

        impl<T, Q: ?Sized + Eq + PhfHash> SetContains<Q> for Adapter<phf::$name<T>>
        where
            T: PhfEq<Q>,
        {
            fn contains(&self, query: &Q) -> bool {
                phf::$name::contains(&self.0, query)
            }
        }
        impl<T, Q: ?Sized + Eq + PhfHash> SetContains<Q> for AdapterRef<'_, phf::$name<T>>
        where
            T: PhfEq<Q>,
        {
            fn contains(&self, query: &Q) -> bool {
                phf::$name::contains(self.0, query)
            }
        }

        impl<T, Q: ?Sized + Eq + PhfHash> SetGet<Q> for Adapter<phf::$name<T>>
        where
            T: PhfEq<Q>,
        {
            fn get(&self, query: &Q) -> Option<&T> {
                self.0.get_key(query)
            }
        }
        impl<T, Q: ?Sized + Eq + PhfHash> SetGet<Q> for AdapterRef<'_, phf::$name<T>>
        where
            T: PhfEq<Q>,
        {
            fn get(&self, query: &Q) -> Option<&T> {
                self.0.get_key(query)
            }
        }
    )*};
}

sets! {
    Set, set;
    OrderedSet, ordered_set;
}
