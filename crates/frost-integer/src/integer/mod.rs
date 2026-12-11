//! Frozen collections keyed by integer-coded domain values.
//!
//! [`FrozenIntSet`] stores the keys. [`FrozenIntMap`] associates values with
//! their key ranks, and [`FrozenIntBag`] associates multiplicities with them.
//! [`FrozenIntMultimap`] preserves each key's values in input order.
//! [`FrozenIntSetMultimap`] stores its distinct values in sorted order.
//! [`EncodedBimapSide`] maps between key ranks and bimap pair positions.
//! [`IntRankedPolicy`] selects and budgets the key storage and rank directory
//! for these ranked families.
//!
//! Enable `int-set` for the complete profile: sorted codes, bounded dense
//! windows, the existing Rust Roaring backend, and explicitly selected chunked
//! storage with shared containers. This feature supports `no_std + alloc`;
//! enabling `std` also enables the dependency's supported runtime CPU dispatch.
//! Shared storage uses `Arc` on targets with pointer-width atomics and `Rc` on
//! targets without them. It does not alter the ordinary ordered family's
//! freeze/thaw partner.
//!
//! ```
//! # extern crate frost_integer as frost;
//! use frost::integer::{FrozenIntSet, IntSetPolicy};
//! let left = FrozenIntSet::try_from_iter([-3_i64, -1, 0, 1], IntSetPolicy::auto()).unwrap();
//! let right: FrozenIntSet<i64> = [-1, 1, 7].into_iter().collect();
//! assert_eq!(left.intersection(&right).iter().collect::<Vec<_>>(), [-1, 1]);
//! assert_eq!(left.intersection_len(&right), 2);
//! assert_eq!(left.bounds(), Some((-3, 1)));
//! ```
//!
//! Domain types do not mix implicitly, even when their encoded words match:
//!
//! ```compile_fail,E0308
//! # extern crate frost_integer as frost;
//! use frost::domain::{Domain, WordCodec};
//! use frost::integer::FrozenIntSet;
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
//! struct UserId(u64);
//! impl Domain for UserId {}
//! impl WordCodec for UserId {
//!     type Word = u64;
//!     fn encode(&self) -> u64 { self.0 }
//!     fn decode(word: &u64) -> Option<Self> { Some(Self(*word)) }
//! }
//! let users: FrozenIntSet<UserId> = [UserId(1)].into_iter().collect();
//! let numbers: FrozenIntSet<u64> = [1].into_iter().collect();
//! let invalid = users.union(&numbers);
//! ```
//!
//! The set is structurally frozen and has no mutable element view:
//!
//! ```compile_fail,E0599
//! # extern crate frost_integer as frost;
//! use frost::integer::FrozenIntSet;
//! let mut set: FrozenIntSet<u32> = [1, 2].into_iter().collect();
//! set.insert(3);
//! ```

// Keep the allocating profile available on targets without atomic pointers.
// No manual auto-trait implementations: the chosen pointer's traits apply.
pub(crate) use crate::shared::Shared;

mod bag;
mod bimap;
pub(crate) mod chunked;
pub(crate) mod dense;
mod key;
mod map;
mod multimap;
mod policy;
mod profile;
pub(crate) mod set;
pub(crate) mod storage;

pub use crate::expr::{IntSetCardinalityBounds, IntSetExpr, IntSetExprIter};
pub use bag::{FrozenIntBag, IntBagBuildError, IntBagCountRepr, IntBagIter};
pub use bimap::EncodedBimapSide;
pub use frost_core::bag::BagCountOverflow;
pub use key::{IntKey, IntWord};
pub use map::{FrozenIntMap, IntMapIter};
pub use multimap::{FrozenIntMultimap, FrozenIntSetMultimap, IntFibers};
pub use policy::{
    IntRankRepr, IntRankedLayout, IntRankedLedger, IntRankedPolicy, IntRankedPrice,
    IntRankedPrices, IntSetBackend, IntSetError, IntSetLimits, IntSetPolicy, IntSetRepr,
    IntSetStatistics,
};
pub use profile::Encoded;
pub use set::{EncodedValues, FrozenIntSet, IntRankedKeys, IntSetIter};
pub(crate) use storage::StorageRuns;
