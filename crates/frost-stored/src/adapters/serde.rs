//! `serde` 1.x (feature `serde-1`) for stored families and adaptive profiles.
//!
//! ```
//! # extern crate frost_stored as frost;
//! # use frost::prelude::*;
//! #[derive(serde::Deserialize)]
//! struct Config {
//!     #[serde(deserialize_with = "frost::adapters::serde::unique::deserialize")]
//!     limits: FrozenOrderedMap<String, u32>,
//! }
//! let ok: Config = serde_json::from_str(r#"{"limits":{"b":2,"a":1}}"#).unwrap();
//! assert_eq!(ok.limits.first_key_value(), Some((&"a".to_owned(), &1)));
//! let dup = serde_json::from_str::<Config>(r#"{"limits":{"a":1,"a":2}}"#);
//! assert!(dup.is_err());
//! ```

use alloc::vec::Vec;

use ::serde::de;
use ::serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::adaptive::{AdaptiveOrdered, AdaptiveOrderedMap, InlineFrozenVec, InlineVec};
use crate::family::{
    DuplicateKey, FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap,
    MutableOrderedSet, MutableVec,
};
use frost_core::__private::sealed;
use frost_core::__private::serde_helpers::{elements, entries};
pub use frost_core::adapters::serde::{StrictEntries, sorted_unique, unique};

// ---------------------------------------------------------------------------
// Sequences
// ---------------------------------------------------------------------------

macro_rules! seq_serde {
    ($([$($g:tt)*] $ty:ty),* $(,)?) => {$(
        impl<$($g)*> Serialize for $ty
        where
            T: Serialize,
        {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_seq(self.as_slice())
            }
        }
        impl<'de, $($g)*> Deserialize<'de> for $ty
        where
            T: Deserialize<'de>,
        {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                elements::<D, T>(d).map(Into::into)
            }
        }
    )*};
}

seq_serde! {
    [T] MutableVec<T>,
    [T] FrozenVec<T>,
    [T, const N: usize] InlineVec<T, N>,
}

impl<T: Serialize, const N: usize> Serialize for InlineFrozenVec<T, N> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.as_slice())
    }
}
impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for InlineFrozenVec<T, N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        elements::<D, T>(d).map(InlineFrozenVec::from_vec)
    }
}

// ---------------------------------------------------------------------------
// Maps and sets
// ---------------------------------------------------------------------------

macro_rules! map_serde {
    ($([$($g:tt)*] $ty:ty where [$($b:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Serialize for $ty
        where
            K: Serialize,
            V: Serialize,
        {
            fn serialize<Ser: Serializer>(&self, s: Ser) -> Result<Ser::Ok, Ser::Error> {
                s.collect_map(self.iter())
            }
        }
        /// Family builder: first key representative, last value.
        impl<'de, $($g)*> Deserialize<'de> for $ty
        where
            K: Deserialize<'de>,
            V: Deserialize<'de>,
            $($b)*
        {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                entries::<D, K, V>(d).map(|v| v.into_iter().collect())
            }
        }
    )*};
}

macro_rules! set_serde {
    ($([$($g:tt)*] $ty:ty where [$($b:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Serialize for $ty
        where T: Serialize,
        {
            fn serialize<Ser: Serializer>(&self, serializer: Ser) -> Result<Ser::Ok, Ser::Error> {
                serializer.collect_seq(self.iter())
            }
        }
        impl<'de, $($g)*> Deserialize<'de> for $ty
        where T: Deserialize<'de>, $($b)*
        {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                elements::<D, T>(deserializer).map(|values| values.into_iter().collect())
            }
        }
    )*};
}

map_serde! {
    [K, V] MutableOrderedMap<K, V> where [K: Ord,],
    [K, V] FrozenOrderedMap<K, V> where [K: Ord,],
    [K, V] AdaptiveOrderedMap<K, V> where [K: Ord,],
}

#[cfg(feature = "std")]
mod hash_impls {
    use super::{Deserialize, Deserializer, Serialize, Serializer, elements, entries};
    use crate::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
    use crate::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};
    use core::hash::{BuildHasher, Hash};

    map_serde! {
        [K, V, S] MutableHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Default,],
        [K, V, S] FrozenHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Default,],
        [K, V, S] AdaptiveHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Clone + Default,],
        [K, V, S] AdaptiveFrozenHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Clone + Default,],
    }
    set_serde! {
        [T, S] MutableHashSet<T, S> where [T: Eq + Hash, S: BuildHasher + Default,],
        [T, S] FrozenHashSet<T, S> where [T: Eq + Hash, S: BuildHasher + Default,],
    }
}

set_serde! {
    [T] FrozenOrderedSet<T> where [T: Ord,],
    [T] MutableOrderedSet<T> where [T: Ord,],
}

// ---------------------------------------------------------------------------
// Strict decoding (`StrictEntries` & `sorted_unique::Canonical`)
// ---------------------------------------------------------------------------

macro_rules! strict {
    ($([$($g:tt)*] $ty:ty where [$($b:tt)*] => |$v:ident| $build:expr),* $(,)?) => {$(
        impl<$($g)*> sealed::StrictEntries for $ty where $($b)* {}
        impl<$($g)*> StrictEntries for $ty where $($b)* {
            type Key = K;
            type Value = V;
            fn try_from_unique_entries($v: Vec<(K, V)>) -> Result<Self, DuplicateKey<K, V>> {
                $build
            }
        }
    )*};
}

strict! {
    [K, V] FrozenOrderedMap<K, V> where [K: Ord] => |v| FrozenOrderedMap::try_from_unique(v),
    [K, V] MutableOrderedMap<K, V> where [K: Ord] => |v| FrozenOrderedMap::try_from_unique(v).map(FrozenOrderedMap::thaw),
    [K, V] AdaptiveOrderedMap<K, V> where [K: Ord] => |v| FrozenOrderedMap::try_from_unique(v)
        .map(|f| AdaptiveOrderedMap::from_frozen(f, AdaptiveOrdered::default())),
}

#[cfg(feature = "std")]
mod strict_hash {
    use super::{DuplicateKey, StrictEntries, Vec, sealed};
    use crate::adaptive::{AdaptiveFrozenHashMap, AdaptiveHash, AdaptiveHashMap};
    use crate::family::{FrozenHashMap, MutableHashMap};
    use core::hash::{BuildHasher, Hash};

    strict! {
        [K, V, S] FrozenHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Default]
            => |v| FrozenHashMap::try_from_unique(v),
        [K, V, S] MutableHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Default]
            => |v| FrozenHashMap::try_from_unique(v).map(FrozenHashMap::thaw),
        [K, V, S] AdaptiveFrozenHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Clone + Default]
            => |v| FrozenHashMap::<K, V, S>::try_from_unique(v)
                .map(|f| AdaptiveFrozenHashMap::from_map(f.into_hash_map(), AdaptiveHash::default())),
        [K, V, S] AdaptiveHashMap<K, V, S> where [K: Eq + Hash, S: BuildHasher + Clone + Default]
            => |v| FrozenHashMap::<K, V, S>::try_from_unique(v)
                .map(|f| AdaptiveFrozenHashMap::from_map(f.into_hash_map(), AdaptiveHash::default()).thaw()),
    }
}

impl<K: Ord, V> sealed::SortedUniqueCanonical for FrozenOrderedMap<K, V> {}
impl<K: Ord, V> sealed::SortedUniqueCanonical for MutableOrderedMap<K, V> {}
impl<K: Ord, V> sealed::SortedUniqueCanonical for AdaptiveOrderedMap<K, V> {}
impl<T: Ord> sealed::SortedUniqueCanonical for FrozenOrderedSet<T> {}
impl<T: Ord> sealed::SortedUniqueCanonical for MutableOrderedSet<T> {}

impl<'de, K: Ord + Deserialize<'de>, V: Deserialize<'de>> sorted_unique::Canonical<'de>
    for FrozenOrderedMap<K, V>
{
    fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = entries::<D, K, V>(d)?;
        FrozenOrderedMap::try_from_sorted_unique(v).map_err(|r| de::Error::custom(r.error))
    }
}

impl<'de, K: Ord + Deserialize<'de>, V: Deserialize<'de>> sorted_unique::Canonical<'de>
    for MutableOrderedMap<K, V>
{
    fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        FrozenOrderedMap::decode(d).map(FrozenOrderedMap::thaw)
    }
}

impl<'de, K: Ord + Deserialize<'de>, V: Deserialize<'de>> sorted_unique::Canonical<'de>
    for AdaptiveOrderedMap<K, V>
{
    fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        FrozenOrderedMap::decode(d)
            .map(|f| AdaptiveOrderedMap::from_frozen(f, AdaptiveOrdered::default()))
    }
}

impl<'de, T: Ord + Deserialize<'de>> sorted_unique::Canonical<'de> for FrozenOrderedSet<T> {
    fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = elements::<D, T>(d)?;
        FrozenOrderedSet::try_from_sorted_unique(v).map_err(|r| de::Error::custom(r.error))
    }
}

impl<'de, T: Ord + Deserialize<'de>> sorted_unique::Canonical<'de> for MutableOrderedSet<T> {
    fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        FrozenOrderedSet::decode(d).map(FrozenOrderedSet::thaw)
    }
}
