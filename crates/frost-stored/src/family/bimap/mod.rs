//! Stored bimap sides and mutable bimaps.
//!
//! A frozen bimap is the shared engine
//! [`BimapEngine<LS, RS>`](frost_core::bimap::BimapEngine) over two sides
//! chosen independently: [`OrderedBimapSide`] (profile `Stored`) and
//! `HashedBimapSide` (profile `Hashed<S>`, `std`). Name it through the family
//! alias [`FrozenBimap<L, R, PL, PR>`](crate::profile::FrozenBimap). Each side
//! stores each key once.
//!
//! The mutable counterparts are concrete: [`MutableOrderedBimap`] and
//! `MutableHashBimap` (`std`). `freeze` and [`BimapThaw::thaw`] move keys
//! between the two forms without comparing, hashing, or cloning them.
//!
//! ```
//! # extern crate frost_stored as frost;
//! use frost::family::bimap::{BimapThaw, MutableOrderedBimap};
//! use frost::profile::FrozenBimap;
//!
//! let bimap = FrozenBimap::<&str, u32>::try_from_pairs(vec![("b", 2), ("a", 1)]).unwrap();
//! assert_eq!(bimap.get_by_left("a"), Some(&1));
//! assert_eq!(bimap.get_by_right(&2), Some(&"b"));
//! assert_eq!(bimap.left_set().iter().copied().collect::<Vec<_>>(), ["a", "b"]);
//!
//! let mut mutable: MutableOrderedBimap<&str, u32> = bimap.thaw();
//! mutable.try_insert("c", 3).unwrap();
//! assert!(mutable.try_insert("d", 3).is_err());
//! assert_eq!(mutable.freeze().len(), 3);
//! ```

#[cfg(feature = "std")]
mod hashed;
mod mutable;
mod ordered;

pub use frost_core::bimap::{
    BimapEngine, BimapError, BimapSet, Pairs, SidePlanCause, SidePlanError,
};
#[cfg(feature = "std")]
pub use hashed::HashedBimapSide;
#[cfg(feature = "std")]
pub use mutable::MutableHashBimap;
pub use mutable::MutableOrderedBimap;
#[doc(hidden)]
pub use mutable::exercise_bimap_seams;
pub use ordered::OrderedBimapSide;

/// Conversion of a frozen stored bimap into its mutable counterpart.
///
/// Implemented for `BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>>`
/// (to [`MutableOrderedBimap`]) and, with `std`,
/// `BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>>` (to
/// `MutableHashBimap`). Mixed-side bimaps have no mutable counterpart.
pub trait BimapThaw {
    /// The mutable bimap this frozen bimap thaws into.
    type Mutable;

    /// Move the keys and both indexes into the mutable bimap without
    /// comparing, hashing, or cloning keys.
    fn thaw(self) -> Self::Mutable;
}
