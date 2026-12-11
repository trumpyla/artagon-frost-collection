//! Core kernel of the Frost collection library: capability traits, freeze
//! plans, `Frozen<B>` and its eligibility/snapshot seals, workspace-convention
//! seals, standard-library backends, and shared framework-adapter traits.
//!
//! This package is internal. Depend on `frost-collections`, whose library
//! `frost` re-exports everything here at the same paths, and read its
//! documentation.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod adapters;
pub mod algebra;
pub mod backend;
mod backends;
pub mod bag;
pub mod bimap;
pub mod computed;
#[cfg(feature = "domain")]
mod domain_impls;
mod frozen;
mod hash_primitives;
pub mod iter;
pub mod map_view;
pub mod plan;
pub mod policy;
pub mod profile;
pub mod read;
pub mod seq_view;
mod set_ops;
pub mod set_view;
pub mod write;

pub use bag::BagCountOverflow;
pub use frozen::{Eligible, Frozen, SnapshotBimapSide, SnapshotValue};
pub use plan::{
    DuplicateElement, DuplicateKey, ExactLen, FreezeWith, LengthMismatch, NotSortedUnique,
    Rejected, Retain, SealExt, Shrink, TryFreezePlan, TryFreezeWith,
};

/// Glob-importable names for everyday use.
pub mod prelude {
    pub use crate::frozen::{Eligible, Frozen, SnapshotValue};
    pub use crate::plan::{ExactLen, FreezeWith, Retain, SealExt, Shrink, TryFreezeWith};
    pub use crate::read::{
        BatchContains, BatchMultimapSliceRef, BatchValueRef, Cardinality, ContiguousSlice,
        DequeRead, ElementType, Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef,
        LookupValue, MapTypes, MayContain, MultimapSliceRef, OrderedElements, OrderedEntries,
        PrefixCount, PrefixLookup, PrefixMapLookup, PriorityRead, RangeElements, RangeEntries,
        RankSelect, SetContains, SetGet, StaticFunction, TwoSlices, ValueElements, ValueRef,
    };
}

/// Items other Frost packages need that are not public API.
///
/// Nothing here is covered by any compatibility or documentation promise.
/// Packages in this workspace depend on each other at an exact version.
/// `frost-collections` never re-exports this module.
#[doc(hidden)]
pub mod __private {
    use crate::frozen::{Eligible, Frozen};
    use crate::plan::{LengthMismatch, Rejected};

    /// Builds a [`Rejected`], which is `#[non_exhaustive]` outside this crate.
    #[inline]
    pub fn rejected<I, E>(input: I, error: E) -> Rejected<I, E> {
        Rejected { input, error }
    }

    /// Builds a [`LengthMismatch`], which is `#[non_exhaustive]` outside this crate.
    #[inline]
    pub const fn length_mismatch(expected: usize, actual: usize) -> LengthMismatch {
        LengthMismatch { expected, actual }
    }

    /// Constructs a [`Frozen<B>`] for a backend audited via [`Eligible`].
    #[inline]
    pub fn frozen_new<B: Eligible>(backend: B) -> Frozen<B> {
        Frozen::new_unchecked(backend)
    }

    /// Borrows the audited backend inside a [`Frozen<B>`].
    #[inline]
    pub fn frozen_backend<B: Eligible>(frozen: &Frozen<B>) -> &B {
        frozen.backend()
    }

    /// Deterministic `SipHash-1-3` and `SplitMix64` primitives shared across
    /// workspace packages (available to `frost-filter`, `frost-mphf`, and future
    /// sketch crates; `frost-filter` and `frost-mphf` keep their existing
    /// crate-local hashers until explicitly migrated).
    pub mod hash {
        pub use crate::hash_primitives::{
            SipHasher13, SipKey, attempt_seed, fast_range32, hash_key_64, hash_key_64_with_key,
            hash_key_128, hash_key_128_with_key, mix64, reduce, splitmix64,
        };
    }

    /// Sorted-slice kernels shared by `frost-stored` and `frost-integer`.
    ///
    /// Every slice argument must be strictly ascending. Other input gives
    /// wrong results, not undefined behaviour.
    pub mod set_ops {
        use crate::set_ops as kernels;
        pub use crate::set_ops::{
            SetDifference, SetIntersection, SetSymmetricDifference, SetUnion,
        };

        /// Lazy union of two strictly ascending slices.
        #[inline]
        pub const fn union<'a, T>(left: &'a [T], right: &'a [T]) -> SetUnion<'a, T> {
            SetUnion::new(left, right)
        }

        /// Lazy intersection of two strictly ascending slices.
        #[inline]
        pub const fn intersection<'a, T>(left: &'a [T], right: &'a [T]) -> SetIntersection<'a, T> {
            SetIntersection::new(left, right)
        }

        /// Lazy difference of two strictly ascending slices.
        #[inline]
        pub const fn difference<'a, T>(left: &'a [T], right: &'a [T]) -> SetDifference<'a, T> {
            SetDifference::new(left, right)
        }

        /// Lazy symmetric difference of two strictly ascending slices.
        #[inline]
        pub const fn symmetric_difference<'a, T>(
            left: &'a [T],
            right: &'a [T],
        ) -> SetSymmetricDifference<'a, T> {
            SetSymmetricDifference::new(left, right)
        }

        /// Size of the intersection of two strictly ascending slices.
        #[inline]
        pub fn intersection_len<T: Ord>(left: &[T], right: &[T]) -> usize {
            kernels::intersection_len(left, right)
        }

        /// Size of the union of two strictly ascending slices.
        #[inline]
        pub fn union_len<T: Ord>(left: &[T], right: &[T]) -> usize {
            kernels::union_len(left, right)
        }

        /// Size of the difference of two strictly ascending slices.
        #[inline]
        pub fn difference_len<T: Ord>(left: &[T], right: &[T]) -> usize {
            kernels::difference_len(left, right)
        }

        /// Size of the symmetric difference of two strictly ascending slices.
        #[inline]
        pub fn symmetric_difference_len<T: Ord>(left: &[T], right: &[T]) -> usize {
            kernels::symmetric_difference_len(left, right)
        }

        /// Whether two strictly ascending slices share no element.
        #[inline]
        pub fn is_disjoint<T: Ord>(left: &[T], right: &[T]) -> bool {
            kernels::is_disjoint(left, right)
        }

        /// Whether every element of `left` is in `right`.
        #[inline]
        pub fn is_subset<T: Ord>(left: &[T], right: &[T]) -> bool {
            kernels::is_subset(left, right)
        }
    }

    /// Shared `serde` staging visitors used by `frost-stored`.
    #[cfg(feature = "serde-1")]
    pub mod serde_helpers {
        use ::serde::{Deserialize, Deserializer};
        use alloc::vec::Vec;

        /// Deserialize a serde map into `Vec<(K, V)>` with cautious size-hint capping.
        ///
        /// # Errors
        /// Returns any error produced by the deserializer.
        #[inline]
        pub fn entries<'de, D, K, V>(d: D) -> Result<Vec<(K, V)>, D::Error>
        where
            D: Deserializer<'de>,
            K: Deserialize<'de>,
            V: Deserialize<'de>,
        {
            crate::adapters::serde::entries(d)
        }

        /// Deserialize a serde sequence into `Vec<T>` with cautious size-hint capping.
        ///
        /// # Errors
        /// Returns any error produced by the deserializer.
        #[inline]
        pub fn elements<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
            d: D,
        ) -> Result<Vec<T>, D::Error> {
            crate::adapters::serde::elements(d)
        }
    }

    /// Complete 22-trait workspace-convention seal inventory for Tier 2 crates.
    ///
    /// Supported downstream crates depend only on the `frost-collections`
    /// facade, which uses explicit non-glob re-exports and never exposes
    /// `__private` or `sealed`. Direct dependence on internal `frost-core` is
    /// unsupported.
    ///
    /// **Soundness boundary:** these traits are workspace-convention seals, not
    /// single-crate compiler-private seals. No `unsafe` code anywhere in Frost
    /// may rely on any seal in this module for soundness.
    pub mod sealed {
        // --- Active Phase E1 seals ---

        /// Seal for `adapters::serde::StrictEntries`.
        pub trait StrictEntries {}

        /// Seal for `adapters::serde::sorted_unique::Canonical`.
        pub trait SortedUniqueCanonical {}

        /// Seal for `Eligible`.
        pub trait Eligible {}

        /// Seal for `SnapshotValue`.
        pub trait SnapshotValue {}

        // --- Phase E2 profile seals (`crate::profile`) ---
        //
        // Each implementation of a seal carries bounds identical to the
        // matching public profile implementation.

        /// Seal for `profile::SetProfile<K>`.
        pub trait SetProfile<K> {}

        /// Seal for `profile::MutableSetProfile<K>`.
        pub trait MutableSetProfile<K> {}

        /// Seal for `profile::MapProfile<K>`.
        pub trait MapProfile<K> {}

        /// Seal for `profile::MutableMapProfile<K>`.
        pub trait MutableMapProfile<K> {}

        /// Seal for `profile::BagProfile<K>`.
        pub trait BagProfile<K> {}

        /// Seal for `profile::MutableBagProfile<K>`.
        pub trait MutableBagProfile<K> {}

        /// Seal for `profile::MultimapProfile<K>`.
        pub trait MultimapProfile<K> {}

        /// Seal for `profile::MutableMultimapProfile<K>`.
        pub trait MutableMultimapProfile<K> {}

        /// Seal for `profile::BimapSideProfile<K>`.
        pub trait BimapSideProfile<K> {}

        /// Seal for `profile::SeqProfile<T>`.
        pub trait SeqProfile<T> {}

        // --- Phase E2 bimap side-protocol seals (`crate::bimap`) ---

        /// Seal for `bimap::BimapSideBuild<K>`.
        pub trait BimapSideBuild<K> {}

        /// Seal for `bimap::BimapSideBuildUnion<K>`.
        pub trait BimapSideBuildUnion<K> {}

        /// Seal for `bimap::BimapSideInspect`.
        pub trait BimapSideInspect {}

        /// Seal for `bimap::BorrowedBimapSide<Q>`.
        pub trait BorrowedBimapSide<Q: ?Sized> {}

        /// Seal for `bimap::RefValueBimapSide`.
        pub trait RefValueBimapSide {}

        /// Seal for `bimap::DecodedValueBimapSide`.
        pub trait DecodedValueBimapSide {}

        /// Seal for `bimap::EncodedSetSide`.
        pub trait EncodedSetSide {}

        /// Seal for `SnapshotBimapSide`.
        pub trait SnapshotBimapSide {}
    }
}
