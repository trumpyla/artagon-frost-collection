//! Stored profile markers and the `P = Stored` family aliases.
//!
//! A family alias names a concrete engine through a profile marker:
//! `FrozenSet<K>` is `FrozenSet<K, Stored>`, which is
//! [`FrozenOrderedSet<K>`]. The alias adds no wrapper and no bound, so a
//! struct can hold `FrozenSet<K>` with no bound on `K`, and
//! `FrozenSet<&'static str>` coerces to `FrozenSet<&'a str>`.
//!
//! | Marker | Set | Map | List |
//! |---|---|---|---|
//! | [`Stored`] | [`FrozenOrderedSet`] / [`MutableOrderedSet`] | [`FrozenOrderedMap`] / [`MutableOrderedMap`] | [`FrozenVec`] / [`MutableVec`] |
//! | `Hashed<S>` (`std`) | `FrozenHashSet` / `MutableHashSet` | `FrozenHashMap` / `MutableHashMap` | none |
//! | [`AdaptiveOrderedProfile`] | none | [`FrozenOrderedMap`] / [`AdaptiveOrderedMap`] | none |
//! | `AdaptiveHashProfile<S>` (`std`) | none | `AdaptiveFrozenHashMap` / `AdaptiveHashMap` | none |
//! | [`Inline<N>`] | none | none | [`InlineFrozenVec`] / [`InlineVec`] |
//!
//! ```
//! # extern crate frost_stored as frost;
//! use frost::profile::{FrozenMap, FrozenSet, MutableMap};
//! use frost::prelude::*;
//!
//! let set: FrozenSet<u32> = [3, 1, 2].into_iter().collect();
//! assert_eq!(set.iter().copied().collect::<Vec<_>>(), [1, 2, 3]);
//!
//! let mut m = MutableMap::<String, u32>::new();
//! m.insert("a".to_owned(), 1);
//! let frozen: FrozenMap<String, u32> = m.freeze();
//! assert_eq!(frozen.get("a"), Some(&1));
//! ```
//!
//! Hash profiles have no sequence engine:
//!
//! ```compile_fail,E0277
//! # extern crate frost_stored as frost;
//! use frost::profile::{FrozenList, Hashed};
//! let _: Option<FrozenList<u8, Hashed>> = None;
//! ```

#[cfg(feature = "std")]
use core::fmt;
#[cfg(feature = "std")]
use core::hash::{Hash, Hasher};
#[cfg(feature = "std")]
use core::marker::PhantomData;
#[cfg(feature = "std")]
use std::hash::RandomState;

pub use frost_core::profile::{
    BagProfile, BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile, MultimapProfile,
    MutableBagProfile, MutableMapProfile, MutableMultimapProfile, MutableSetProfile, SeqProfile,
    SetProfile,
};

pub use crate::adaptive::Inline;
#[cfg(feature = "std")]
use crate::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
use crate::adaptive::{AdaptiveOrderedMap, InlineFrozenVec, InlineVec};
#[cfg(feature = "std")]
use crate::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};
use crate::family::{
    FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap, MutableOrderedSet, MutableVec,
};
use frost_core::__private::sealed;

/// Default profile: ordered sets and maps over `K: Ord`, and contiguous
/// sequences.
///
/// The marker carries no bound. Constructors and queries of the engines it
/// selects require `K: Ord`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stored;

/// Hash profile: hash sets and maps with hasher builder `S`.
///
/// The marker carries no bound on `S` or the key. Constructors and queries
/// of the engines it selects require `K: Hash + Eq` and `S: BuildHasher`.
#[cfg(feature = "std")]
pub struct Hashed<S = RandomState>(PhantomData<fn() -> S>);

/// Adaptive ordered map profile.
///
/// The mutable map is [`AdaptiveOrderedMap`]; it freezes to
/// [`FrozenOrderedMap`], the same frozen engine as [`Stored`], whose
/// canonical profile stays `Stored`. The value policy
/// [`AdaptiveOrdered`](crate::adaptive::AdaptiveOrdered) is unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdaptiveOrderedProfile;

/// Adaptive hash map profile with hasher builder `S`.
///
/// Selects [`AdaptiveHashMap`] and [`AdaptiveFrozenHashMap`]. The value
/// policy [`AdaptiveHash`](crate::adaptive::AdaptiveHash) is unchanged.
#[cfg(feature = "std")]
pub struct AdaptiveHashProfile<S = RandomState>(PhantomData<fn() -> S>);

#[cfg(feature = "std")]
macro_rules! hasher_marker_impls {
    ($name:ident) => {
        impl<S> $name<S> {
            /// The marker value.
            #[must_use]
            pub const fn new() -> Self {
                Self(PhantomData)
            }
        }
        impl<S> Default for $name<S> {
            fn default() -> Self {
                Self::new()
            }
        }
        impl<S> Clone for $name<S> {
            fn clone(&self) -> Self {
                *self
            }
        }
        impl<S> Copy for $name<S> {}
        impl<S> PartialEq for $name<S> {
            fn eq(&self, _: &Self) -> bool {
                true
            }
        }
        impl<S> Eq for $name<S> {}
        impl<S> Hash for $name<S> {
            fn hash<H: Hasher>(&self, _: &mut H) {}
        }
        impl<S> fmt::Debug for $name<S> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    };
}

#[cfg(feature = "std")]
hasher_marker_impls!(Hashed);
#[cfg(feature = "std")]
hasher_marker_impls!(AdaptiveHashProfile);

// Seal and public impls carry identical (empty) bounds.

impl<K> sealed::SetProfile<K> for Stored {}
impl<K> SetProfile<K> for Stored {
    type Frozen = FrozenOrderedSet<K>;
}
impl<K> sealed::MutableSetProfile<K> for Stored {}
impl<K> MutableSetProfile<K> for Stored {
    type Mutable = MutableOrderedSet<K>;
}
impl<K> sealed::MapProfile<K> for Stored {}
impl<K> MapProfile<K> for Stored {
    type Frozen<V> = FrozenOrderedMap<K, V>;
}
impl<K> sealed::MutableMapProfile<K> for Stored {}
impl<K> MutableMapProfile<K> for Stored {
    type Mutable<V> = MutableOrderedMap<K, V>;
}
impl<T> sealed::SeqProfile<T> for Stored {}
impl<T> SeqProfile<T> for Stored {
    type Frozen = FrozenVec<T>;
    type Mutable = MutableVec<T>;
}

impl<K> sealed::MapProfile<K> for AdaptiveOrderedProfile {}
impl<K> MapProfile<K> for AdaptiveOrderedProfile {
    type Frozen<V> = FrozenOrderedMap<K, V>;
}
impl<K> sealed::MutableMapProfile<K> for AdaptiveOrderedProfile {}
impl<K> MutableMapProfile<K> for AdaptiveOrderedProfile {
    type Mutable<V> = AdaptiveOrderedMap<K, V>;
}

impl<T, const N: usize> sealed::SeqProfile<T> for Inline<N> {}
impl<T, const N: usize> SeqProfile<T> for Inline<N> {
    type Frozen = InlineFrozenVec<T, N>;
    type Mutable = InlineVec<T, N>;
}

#[cfg(feature = "std")]
impl<K, S> sealed::SetProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> SetProfile<K> for Hashed<S> {
    type Frozen = FrozenHashSet<K, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MutableSetProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> MutableSetProfile<K> for Hashed<S> {
    type Mutable = MutableHashSet<K, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MapProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> MapProfile<K> for Hashed<S> {
    type Frozen<V> = FrozenHashMap<K, V, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MutableMapProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> MutableMapProfile<K> for Hashed<S> {
    type Mutable<V> = MutableHashMap<K, V, S>;
}

#[cfg(feature = "std")]
impl<K, S> sealed::MapProfile<K> for AdaptiveHashProfile<S> {}
#[cfg(feature = "std")]
impl<K, S> MapProfile<K> for AdaptiveHashProfile<S> {
    type Frozen<V> = AdaptiveFrozenHashMap<K, V, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MutableMapProfile<K> for AdaptiveHashProfile<S> {}
#[cfg(feature = "std")]
impl<K, S> MutableMapProfile<K> for AdaptiveHashProfile<S> {
    type Mutable<V> = AdaptiveHashMap<K, V, S>;
}

// Reverse engine maps: each frozen engine names its canonical profile.

impl<K> FrozenSetEngine for FrozenOrderedSet<K> {
    type Key = K;
    type Profile = Stored;
}
impl<K, V> FrozenMapEngine for FrozenOrderedMap<K, V> {
    type Key = K;
    type Value = V;
    type Profile = Stored;
}
#[cfg(feature = "std")]
impl<K, S> FrozenSetEngine for FrozenHashSet<K, S> {
    type Key = K;
    type Profile = Hashed<S>;
}
#[cfg(feature = "std")]
impl<K, V, S> FrozenMapEngine for FrozenHashMap<K, V, S> {
    type Key = K;
    type Value = V;
    type Profile = Hashed<S>;
}
#[cfg(feature = "std")]
impl<K, V, S> FrozenMapEngine for AdaptiveFrozenHashMap<K, V, S> {
    type Key = K;
    type Value = V;
    type Profile = AdaptiveHashProfile<S>;
}

/// Frozen set of `K` under profile `P` (default [`Stored`]).
pub type FrozenSet<K, P = Stored> = <P as SetProfile<K>>::Frozen;
/// Mutable set of `K` under profile `P` (default [`Stored`]).
pub type MutableSet<K, P = Stored> = <P as MutableSetProfile<K>>::Mutable;
/// Frozen map from `K` to `V` under profile `P` (default [`Stored`]).
pub type FrozenMap<K, V, P = Stored> = <P as MapProfile<K>>::Frozen<V>;
/// Mutable map from `K` to `V` under profile `P` (default [`Stored`]).
pub type MutableMap<K, V, P = Stored> = <P as MutableMapProfile<K>>::Mutable<V>;
/// Frozen sequence of `T` under profile `P` (default [`Stored`]).
pub type FrozenList<T, P = Stored> = <P as SeqProfile<T>>::Frozen;
/// Mutable sequence of `T` under profile `P` (default [`Stored`]).
pub type MutableList<T, P = Stored> = <P as SeqProfile<T>>::Mutable;
