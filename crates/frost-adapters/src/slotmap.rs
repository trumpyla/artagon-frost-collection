//! Safe transparent adapters for generational maps from `slotmap` (`slotmap-1`).
//!
//! Generational maps use copied keys rather than references to stored keys.
//! `ValueRef` preserves each map's own generation checks. The reference-key map
//! traits (`LookupRef`) intentionally do not apply. Creating keys remains a
//! native backend operation. A `SecondaryMap` has independent membership:
//! removing a key from its originating primary map does not remove the
//! secondary value or invalidate that key in the secondary map.

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_backend, frozen_new, sealed};
use frost_core::read::{Len, MapTypes, ValueRef};
use frost_core::{Eligible, FreezeWith, Frozen, Retain};

/// Transparent Frost adapter owning a [`slotmap::SlotMap`].
pub type SlotMapAdapter<K, V> = Adapter<slotmap::SlotMap<K, V>>;

/// Transparent Frost adapter owning a [`slotmap::DenseSlotMap`].
pub type DenseSlotMapAdapter<K, V> = Adapter<slotmap::DenseSlotMap<K, V>>;

/// Transparent Frost adapter owning a [`slotmap::SecondaryMap`].
pub type SecondaryMapAdapter<K, V> = Adapter<slotmap::SecondaryMap<K, V>>;

/// Extension queries on frozen generational maps (`SlotMapAdapter`,
/// `DenseSlotMapAdapter`, `SecondaryMapAdapter`).
pub trait SlotMapFrozenExt {
    /// Generational key type.
    type Key: slotmap::Key;
    /// Stored value type.
    type Value;
    /// Borrowed entry iterator yielding `(Key, &Value)`.
    type Iter<'a>: Iterator<Item = (Self::Key, &'a Self::Value)>
    where
        Self: 'a;

    /// Returns a value if the key matches a generation stored in this map.
    ///
    /// Secondary maps check their own membership; they do not track whether the
    /// key still exists in its originating primary map.
    fn get(&self, key: Self::Key) -> Option<&Self::Value>;

    /// Reports whether the key matches a generation stored in this map.
    fn contains_key(&self, key: Self::Key) -> bool;

    /// Iterates over copied generational keys and borrowed values.
    fn iter(&self) -> Self::Iter<'_>;
}

macro_rules! slotmap_adapter {
    ($map:ident) => {
        impl<K: slotmap::Key, V> sealed::Eligible for Adapter<slotmap::$map<K, V>> {}
        impl<K: slotmap::Key, V> Eligible for Adapter<slotmap::$map<K, V>> {}

        impl<K: slotmap::Key, V> FreezeWith<Retain> for Adapter<slotmap::$map<K, V>> {
            type Output = Frozen<Self>;

            fn freeze_with(self, _: Retain) -> Self::Output {
                frozen_new(self)
            }
        }

        impl<K: slotmap::Key, V> Len for Adapter<slotmap::$map<K, V>> {
            fn len(&self) -> usize {
                slotmap::$map::len(&self.0)
            }
        }

        impl<K: slotmap::Key, V> Len for AdapterRef<'_, slotmap::$map<K, V>> {
            fn len(&self) -> usize {
                slotmap::$map::len(self.0)
            }
        }

        impl<K: slotmap::Key, V> MapTypes for Adapter<slotmap::$map<K, V>> {
            type Key = K;
            type Value = V;
        }

        impl<K: slotmap::Key, V> MapTypes for AdapterRef<'_, slotmap::$map<K, V>> {
            type Key = K;
            type Value = V;
        }

        impl<K: slotmap::Key, V> ValueRef<K> for Adapter<slotmap::$map<K, V>> {
            type Value = V;

            fn get_ref(&self, key: &K) -> Option<&V> {
                slotmap::$map::get(&self.0, *key)
            }
        }

        impl<K: slotmap::Key, V> ValueRef<K> for AdapterRef<'_, slotmap::$map<K, V>> {
            type Value = V;

            fn get_ref(&self, key: &K) -> Option<&V> {
                slotmap::$map::get(self.0, *key)
            }
        }

        impl<K: slotmap::Key, V> SlotMapFrozenExt for Frozen<Adapter<slotmap::$map<K, V>>> {
            type Key = K;
            type Value = V;
            type Iter<'a>
                = <&'a slotmap::$map<K, V> as IntoIterator>::IntoIter
            where
                Self: 'a;

            fn get(&self, key: K) -> Option<&V> {
                frozen_backend(self).inner().get(key)
            }

            fn contains_key(&self, key: K) -> bool {
                frozen_backend(self).inner().contains_key(key)
            }

            fn iter(&self) -> Self::Iter<'_> {
                frozen_backend(self).inner().into_iter()
            }
        }
    };
}

slotmap_adapter!(SlotMap);
slotmap_adapter!(DenseSlotMap);
slotmap_adapter!(SecondaryMap);
