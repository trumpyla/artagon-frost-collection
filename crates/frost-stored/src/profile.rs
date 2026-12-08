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
//! | Marker | Bag | Multimap | Set multimap | Bimap side |
//! |---|---|---|---|---|
//! | [`Stored`] | [`FrozenOrderedBag`] / [`MutableOrderedBag`] | [`FrozenOrderedMultimap`] / [`MutableOrderedMultimap`] | [`FrozenOrderedSetMultimap`] / [`MutableOrderedSetMultimap`] | [`OrderedBimapSide`] |
//! | `Hashed<S>` (`std`) | `FrozenHashBag` / `MutableHashBag` | `FrozenHashMultimap` / `MutableHashMultimap` | `FrozenHashSetMultimap` / `MutableHashSetMultimap` | `HashedBimapSide` |
//!
//! A frozen bimap joins two independently chosen sides:
//! [`FrozenBimap<L, R, PL, PR>`](FrozenBimap) is
//! [`BimapEngine`]`<PL::Side, PR::Side>`. There is no `MutableBimap` alias;
//! the mutable bimaps are the concrete [`MutableOrderedBimap`](crate::family::bimap::MutableOrderedBimap) and
//! `MutableHashBimap` (`std`).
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
//! A holder of family aliases needs no bound on its parameters:
//!
//! ```
//! # extern crate frost_stored as frost;
//! use frost::profile::{FrozenBag, FrozenBimap, FrozenMultimap, FrozenSetMultimap};
//!
//! struct Holder<K, V> {
//!     bag: FrozenBag<K>,
//!     multimap: FrozenMultimap<K, V>,
//!     relation: FrozenSetMultimap<K, V>,
//!     bimap: FrozenBimap<K, V>,
//! }
//! let holder = Holder::<u8, u8> {
//!     bag: [1, 1].into_iter().collect(),
//!     multimap: [(1, 2), (1, 2)].into_iter().collect(),
//!     relation: [(1, 2), (1, 2)].into_iter().collect(),
//!     bimap: FrozenBimap::<_, _>::try_from_pairs(vec![(1, 2)]).unwrap(),
//! };
//! assert_eq!(holder.bag.count(&1), 2);
//! assert_eq!(holder.multimap.get_values(&1), [2, 2]);
//! assert_eq!(holder.relation.get_values(&1), [2]);
//! assert_eq!(holder.bimap.get_by_left(&1), Some(&2));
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
use crate::family::bimap::HashedBimapSide;
use crate::family::bimap::OrderedBimapSide;
#[cfg(feature = "std")]
use crate::family::{
    FrozenHashBag, FrozenHashMap, FrozenHashMultimap, FrozenHashSet, FrozenHashSetMultimap,
    MutableHashBag, MutableHashMap, MutableHashMultimap, MutableHashSet, MutableHashSetMultimap,
};
use crate::family::{
    FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, FrozenVec, MutableOrderedBag, MutableOrderedMap,
    MutableOrderedMultimap, MutableOrderedSet, MutableOrderedSetMultimap, MutableVec,
};
use frost_core::__private::sealed;
use frost_core::bimap::BimapEngine;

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
impl<K> sealed::BagProfile<K> for Stored {}
impl<K> BagProfile<K> for Stored {
    type Frozen = FrozenOrderedBag<K>;
}
impl<K> sealed::MutableBagProfile<K> for Stored {}
impl<K> MutableBagProfile<K> for Stored {
    type Mutable = MutableOrderedBag<K>;
}
impl<K> sealed::MultimapProfile<K> for Stored {}
impl<K> MultimapProfile<K> for Stored {
    type Frozen<V> = FrozenOrderedMultimap<K, V>;
    type FrozenSet<V> = FrozenOrderedSetMultimap<K, V>;
}
impl<K> sealed::MutableMultimapProfile<K> for Stored {}
impl<K> MutableMultimapProfile<K> for Stored {
    type Mutable<V> = MutableOrderedMultimap<K, V>;
    type MutableSet<V> = MutableOrderedSetMultimap<K, V>;
}
impl<K> sealed::BimapSideProfile<K> for Stored {}
impl<K> BimapSideProfile<K> for Stored {
    type Side = OrderedBimapSide<K>;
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
impl<K, S> sealed::BagProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> BagProfile<K> for Hashed<S> {
    type Frozen = FrozenHashBag<K, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MutableBagProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> MutableBagProfile<K> for Hashed<S> {
    type Mutable = MutableHashBag<K, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MultimapProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> MultimapProfile<K> for Hashed<S> {
    type Frozen<V> = FrozenHashMultimap<K, V, S>;
    type FrozenSet<V> = FrozenHashSetMultimap<K, V, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::MutableMultimapProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> MutableMultimapProfile<K> for Hashed<S> {
    type Mutable<V> = MutableHashMultimap<K, V, S>;
    type MutableSet<V> = MutableHashSetMultimap<K, V, S>;
}
#[cfg(feature = "std")]
impl<K, S> sealed::BimapSideProfile<K> for Hashed<S> {}
#[cfg(feature = "std")]
impl<K, S> BimapSideProfile<K> for Hashed<S> {
    type Side = HashedBimapSide<K, S>;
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
/// Frozen bag (multiset) of `K` under profile `P` (default [`Stored`]).
pub type FrozenBag<K, P = Stored> = <P as BagProfile<K>>::Frozen;
/// Mutable bag (multiset) of `K` under profile `P` (default [`Stored`]).
pub type MutableBag<K, P = Stored> = <P as MutableBagProfile<K>>::Mutable;
/// Frozen sequence multimap from `K` to `V` under profile `P` (default
/// [`Stored`]): every value of a key, in insertion order.
pub type FrozenMultimap<K, V, P = Stored> = <P as MultimapProfile<K>>::Frozen<V>;
/// Mutable sequence multimap from `K` to `V` under profile `P` (default
/// [`Stored`]).
pub type MutableMultimap<K, V, P = Stored> = <P as MutableMultimapProfile<K>>::Mutable<V>;
/// Frozen set multimap from `K` to `V` under profile `P` (default
/// [`Stored`]): a strictly ascending set of values per key.
pub type FrozenSetMultimap<K, V, P = Stored> = <P as MultimapProfile<K>>::FrozenSet<V>;
/// Mutable set multimap from `K` to `V` under profile `P` (default
/// [`Stored`]).
pub type MutableSetMultimap<K, V, P = Stored> = <P as MutableMultimapProfile<K>>::MutableSet<V>;
/// Frozen bimap between `L` and `R`, with the left side chosen by profile
/// `PL` and the right side by profile `PR` (both default [`Stored`]).
///
/// The mutable bimaps are concrete types, [`MutableOrderedBimap`](crate::family::bimap::MutableOrderedBimap) and
/// `MutableHashBimap` (`std`); there is no `MutableBimap` alias.
pub type FrozenBimap<L, R, PL = Stored, PR = Stored> =
    BimapEngine<<PL as BimapSideProfile<L>>::Side, <PR as BimapSideProfile<R>>::Side>;
