//! Safe transparent adapter for `hashbrown::{HashMap, HashSet}` (`hashbrown-0_17`).
//!
//! Query relation is hashbrown's own: `Q: Hash + Equivalent<K>`, which is
//! strictly more permissive than `K: Borrow<Q>`. The adapter does not narrow
//! it to the std relation, and no plan changes the hasher.

use core::hash::{BuildHasher, Hash};

use hashbrown::{Equivalent, HashMap, HashSet, hash_map, hash_set};

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_new, sealed};
use frost_core::read::{
    ElementType, Elements, Entries, Len, LookupRef, MapTypes, SetContains, SetGet,
};
use frost_core::write::{MapInsert, MapRemove, SetInsert, SetRemove};
use frost_core::{Eligible, FreezeWith, Frozen, Retain, Shrink};

/// Transparent Frost adapter owning a [`hashbrown::HashMap`].
pub type HashbrownMap<K, V, S> = Adapter<HashMap<K, V, S>>;

/// Transparent Frost adapter owning a [`hashbrown::HashSet`].
pub type HashbrownSet<T, S> = Adapter<HashSet<T, S>>;

impl<K, V, S> sealed::Eligible for HashbrownMap<K, V, S> {}
impl<K, V, S> Eligible for HashbrownMap<K, V, S> {}
impl<T, S> sealed::Eligible for HashbrownSet<T, S> {}
impl<T, S> Eligible for HashbrownSet<T, S> {}

// ---------------------------------------------------------------------------
// HashMap — Adapter & AdapterRef
// ---------------------------------------------------------------------------

macro_rules! impl_map_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                HashMap::len(&self.0)
            }
        }

        impl<$($g)*> MapTypes for $ty {
            type Key = K;
            type Value = V;
        }

        impl<$($g)*, Q> LookupRef<Q> for $ty
        where
            K: Eq + Hash,
            Q: Hash + Equivalent<K> + ?Sized,
            S: BuildHasher,
        {
            fn get_key_value(&self, query: &Q) -> Option<(&K, &V)> {
                HashMap::get_key_value(&self.0, query)
            }
            fn get(&self, query: &Q) -> Option<&V> {
                HashMap::get(&self.0, query)
            }
        }

        impl<$($g)*> Entries for $ty {
            type Iter<'a>
                = hash_map::Iter<'a, K, V>
            where
                Self: 'a;
            fn entries(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }
    )*};
}

impl_map_reads! {
    HashbrownMap<K, V, S> => [K, V, S],
    AdapterRef<'r, HashMap<K, V, S>> => ['r, K, V, S],
}

impl<K, V, S> MapInsert for HashbrownMap<K, V, S>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        HashMap::insert(&mut self.0, key, value)
    }
}

impl<K, V, S, Q> MapRemove<Q> for HashbrownMap<K, V, S>
where
    K: Eq + Hash,
    Q: Hash + Equivalent<K> + ?Sized,
    S: BuildHasher,
{
    fn remove_entry(&mut self, query: &Q) -> Option<(K, V)> {
        HashMap::remove_entry(&mut self.0, query)
    }
}

impl<K, V, S> FreezeWith<Retain> for HashbrownMap<K, V, S> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Frozen<Self> {
        frozen_new(self)
    }
}

/// Shrinks in place; stays a hashbrown table with the same hasher.
impl<K, V, S> FreezeWith<Shrink> for HashbrownMap<K, V, S>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    type Output = Frozen<Self>;
    fn freeze_with(mut self, _: Shrink) -> Frozen<Self> {
        self.0.shrink_to_fit();
        frozen_new(self)
    }
}

// ---------------------------------------------------------------------------
// HashSet — Adapter & AdapterRef
// ---------------------------------------------------------------------------

macro_rules! impl_set_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                HashSet::len(&self.0)
            }
        }

        impl<$($g)*> ElementType for $ty {
            type Item = T;
        }

        impl<$($g)*> Elements for $ty {
            type Iter<'a>
                = hash_set::Iter<'a, T>
            where
                Self: 'a;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }

        impl<$($g)*, Q> SetContains<Q> for $ty
        where
            T: Eq + Hash,
            Q: Hash + Equivalent<T> + ?Sized,
            S: BuildHasher,
        {
            fn contains(&self, query: &Q) -> bool {
                HashSet::contains(&self.0, query)
            }
        }

        impl<$($g)*, Q> SetGet<Q> for $ty
        where
            T: Eq + Hash,
            Q: Hash + Equivalent<T> + ?Sized,
            S: BuildHasher,
        {
            fn get(&self, query: &Q) -> Option<&T> {
                HashSet::get(&self.0, query)
            }
        }
    )*};
}

impl_set_reads! {
    HashbrownSet<T, S> => [T, S],
    AdapterRef<'r, HashSet<T, S>> => ['r, T, S],
}

impl<T, S> SetInsert for HashbrownSet<T, S>
where
    T: Eq + Hash,
    S: BuildHasher,
{
    fn insert(&mut self, value: T) -> bool {
        HashSet::insert(&mut self.0, value)
    }
}

impl<T, Q, S> SetRemove<Q> for HashbrownSet<T, S>
where
    T: Eq + Hash,
    Q: Hash + Equivalent<T> + ?Sized,
    S: BuildHasher,
{
    fn remove(&mut self, query: &Q) -> bool {
        HashSet::remove(&mut self.0, query)
    }
}

impl<T, S> FreezeWith<Retain> for HashbrownSet<T, S> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Frozen<Self> {
        frozen_new(self)
    }
}

impl<T: Eq + Hash, S: BuildHasher> FreezeWith<Shrink> for HashbrownSet<T, S> {
    type Output = Frozen<Self>;
    fn freeze_with(mut self, _: Shrink) -> Self::Output {
        self.0.shrink_to_fit();
        frozen_new(self)
    }
}
