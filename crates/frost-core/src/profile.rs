//! Option A profile algebra: sealed profile traits that map a zero-sized
//! profile marker and a key type to a concrete engine.
//!
//! A profile marker (`Stored`, `Hashed<S>`, `Encoded`, …) is a zero-sized
//! type owned by the Tier 2 crate that implements it. Each trait here maps
//! `(marker, K)` to the concrete engine type; the `frost` family aliases
//! (`FrozenSet<K, P = Stored>`, `FrozenMap<K, V, P = Stored>`, …) are thin
//! projections through these traits. The concrete engines stay first-class
//! public types with their own constructors, inherent methods and adapters.
//!
//! Every trait has a workspace-convention seal in
//! `frost_core::__private::sealed` with bounds identical to each public
//! implementation. A crate that depends only on the `frost-collections` facade
//! cannot name the seal, so it cannot add a profile or forge an impl for an
//! upstream marker. No `unsafe` code relies on these seals for soundness.
//!
//! Frozen-only profiles (for example `Encoded`) implement the frozen trait
//! and omit the matching `Mutable*Profile` trait, so naming a mutable alias
//! for them fails with `E0277`.
//!
//! # Map value combinators
//! [`MapProfile::Frozen`] is a generic associated type, so a generic function
//! over [`FrozenMapEngine`] can name a map with the same key and profile but a
//! different value type, `<E::Profile as MapProfile<E::Key>>::Frozen<V2>`,
//! without any extra profile bound.

use crate::__private::sealed;

/// Maps a profile marker and a key type to a frozen set engine.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a set profile for keys of type `{K}`",
    note = "set profiles are profile markers such as `Stored`, `Hashed<S>` (std) and `Encoded` (int-set); each may require bounds on the key"
)]
pub trait SetProfile<K>: sealed::SetProfile<K> {
    /// The frozen set engine for `K` under this profile.
    type Frozen;
}

/// Maps a profile marker and a key type to a mutable set engine.
#[diagnostic::on_unimplemented(
    message = "profile `{Self}` has no mutable set for keys of type `{K}`",
    note = "`{Self}` may be frozen-only: build the frozen set directly or through a fallible freeze plan (`TryFreezeWith::try_freeze_with`)"
)]
pub trait MutableSetProfile<K>: SetProfile<K> + sealed::MutableSetProfile<K> {
    /// The mutable set engine for `K` under this profile.
    type Mutable;
}

/// Maps a profile marker and a key type to a frozen map engine for every
/// value type.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a map profile for keys of type `{K}`",
    note = "map profiles are profile markers such as `Stored`, `Hashed<S>` (std) and `AdaptiveOrderedProfile`; each may require bounds on the key"
)]
pub trait MapProfile<K>: sealed::MapProfile<K> {
    /// The frozen map engine from `K` to `V` under this profile.
    type Frozen<V>;
}

/// Maps a profile marker and a key type to a mutable map engine for every
/// value type.
#[diagnostic::on_unimplemented(
    message = "profile `{Self}` has no mutable map for keys of type `{K}`",
    note = "`{Self}` may be frozen-only: build the frozen map directly or through a fallible freeze plan (`TryFreezeWith::try_freeze_with`)"
)]
pub trait MutableMapProfile<K>: MapProfile<K> + sealed::MutableMapProfile<K> {
    /// The mutable map engine from `K` to `V` under this profile.
    type Mutable<V>;
}

/// Maps a profile marker and a key type to a frozen bag (multiset) engine.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a bag profile for keys of type `{K}`",
    note = "interval profiles do not provide bags"
)]
pub trait BagProfile<K>: sealed::BagProfile<K> {
    /// The frozen bag engine for `K` under this profile.
    type Frozen;
}

/// Maps a profile marker and a key type to a mutable bag engine.
#[diagnostic::on_unimplemented(
    message = "profile `{Self}` has no mutable bag for keys of type `{K}`",
    note = "`{Self}` may be frozen-only: build the frozen bag directly or through a fallible freeze plan (`TryFreezeWith::try_freeze_with`)"
)]
pub trait MutableBagProfile<K>: BagProfile<K> + sealed::MutableBagProfile<K> {
    /// The mutable bag engine for `K` under this profile.
    type Mutable;
}

/// Maps a profile marker and a key type to frozen multimap engines.
///
/// `Frozen<V>` keeps every value of a key in insertion order (a sequence
/// multimap); `FrozenSet<V>` keeps a strictly ascending set of values per key.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a multimap profile for keys of type `{K}`",
    note = "interval profiles do not provide multimaps; `FrozenIntervalTree<V, T>` for overlapping interval keys is planned for phase E3 (T34) and is not available yet"
)]
pub trait MultimapProfile<K>: sealed::MultimapProfile<K> {
    /// The frozen sequence multimap from `K` to `V` under this profile.
    type Frozen<V>;
    /// The frozen set multimap from `K` to `V` under this profile.
    type FrozenSet<V>;
}

/// Maps a profile marker and a key type to mutable multimap engines.
#[diagnostic::on_unimplemented(
    message = "profile `{Self}` has no mutable multimap for keys of type `{K}`",
    note = "`{Self}` may be frozen-only: build the frozen multimap directly or through a fallible freeze plan (`TryFreezeWith::try_freeze_with`)"
)]
pub trait MutableMultimapProfile<K>:
    MultimapProfile<K> + sealed::MutableMultimapProfile<K>
{
    /// The mutable sequence multimap from `K` to `V` under this profile.
    type Mutable<V>;
    /// The mutable set multimap from `K` to `V` under this profile.
    type MutableSet<V>;
}

/// Maps a profile marker and a key type to one side of a
/// [`BimapEngine`](crate::bimap::BimapEngine).
///
/// A bimap composes two independently chosen sides, so a bimap between two
/// profiles needs no impl for the pair of markers.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a bimap side profile for keys of type `{K}`",
    note = "interval profiles do not provide bimap sides"
)]
pub trait BimapSideProfile<K>: sealed::BimapSideProfile<K> {
    /// The frozen bimap side for `K` under this profile.
    type Side: crate::bimap::BimapSideInspect<Key = K>;
}

/// Maps a profile marker and an element type to frozen and mutable sequence
/// engines.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a sequence profile for elements of type `{T}`",
    note = "sequence profiles are `Stored` and `Inline<N>`; hash profiles do not provide sequences"
)]
pub trait SeqProfile<T>: sealed::SeqProfile<T> {
    /// The frozen sequence engine for `T` under this profile.
    type Frozen;
    /// The mutable sequence engine for `T` under this profile.
    type Mutable;
}

/// A frozen set engine and the canonical profile that projects to it.
///
/// The bound `Profile: SetProfile<Key, Frozen = Self>` makes the mapping
/// injective: from an engine, generic code recovers the key type and the
/// profile, and so can name sibling engines of the same profile.
pub trait FrozenSetEngine: Sized {
    /// Stored key type.
    type Key;
    /// Canonical profile marker whose set projection is `Self`.
    type Profile: SetProfile<Self::Key, Frozen = Self>;
}

/// A frozen map engine and the canonical profile that projects to it.
///
/// Because [`MapProfile::Frozen`] is generic over the value type, generic code
/// can name `<Self::Profile as MapProfile<Self::Key>>::Frozen<V2>`, the map
/// with the same key and profile and another value type, with no extra
/// profile bound.
pub trait FrozenMapEngine: Sized {
    /// Stored key type.
    type Key;
    /// Stored value type.
    type Value;
    /// Canonical profile marker whose map projection at `Value` is `Self`.
    type Profile: MapProfile<Self::Key, Frozen<Self::Value> = Self>;
}
