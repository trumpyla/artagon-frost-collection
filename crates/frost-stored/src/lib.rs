//! Stored mutable and frozen collection families, stored bimap sides,
//! adaptive profiles, the `Stored`/`Hashed<S>` profile markers with their
//! `P = Stored` family aliases, and the `Compact`/`Sorted` freeze plans for
//! Frost.
//!
//! This package is internal. Depend on `frost-collections`, whose library
//! `frost` re-exports everything here at the same paths, and read its
//! documentation.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod adapters;
pub mod adaptive;
pub mod family;
pub mod iter;
pub mod mutable;
pub mod plan;
pub mod profile;

/// Internal workspace verification seams; never re-exported by `frost-collections`.
#[doc(hidden)]
pub mod __private {
    pub use crate::family::bimap::exercise_bimap_seams;
    #[cfg(feature = "std")]
    pub use crate::family::multimap::exercise_hash_multimap_seams;
    pub use crate::family::ordered_search::exercise_ordered_search_seams;
}

pub use frost_core::{
    Eligible, ExactLen, FreezeWith, Frozen, LengthMismatch, Rejected, Retain, SealExt, Shrink,
    SnapshotValue, TryFreezeWith, backend, read, write,
};
pub use plan::{Compact, CompactExt, Sorted};
#[cfg(feature = "std")]
pub use profile::{AdaptiveHashProfile, Hashed};
pub use profile::{
    AdaptiveOrderedProfile, FrozenBag, FrozenBimap, FrozenList, FrozenMap, FrozenMultimap,
    FrozenSet, FrozenSetMultimap, MutableBag, MutableList, MutableMap, MutableMultimap, MutableSet,
    MutableSetMultimap, Stored,
};

mod snapshot_impls {
    #[cfg(feature = "std")]
    use crate::adaptive::AdaptiveFrozenHashMap;
    use crate::adaptive::InlineFrozenVec;
    #[cfg(feature = "std")]
    use crate::family::{FrozenHashMap, FrozenHashSet};
    use crate::family::{FrozenOrderedMap, FrozenOrderedSet, FrozenVec};
    use frost_core::__private::sealed;
    use frost_core::SnapshotValue;

    impl<T> sealed::SnapshotValue for FrozenVec<T> {}
    impl<T> SnapshotValue for FrozenVec<T> {}
    impl<K, V> sealed::SnapshotValue for FrozenOrderedMap<K, V> {}
    impl<K, V> SnapshotValue for FrozenOrderedMap<K, V> {}
    impl<T> sealed::SnapshotValue for FrozenOrderedSet<T> {}
    impl<T> SnapshotValue for FrozenOrderedSet<T> {}
    impl<T, const N: usize> sealed::SnapshotValue for InlineFrozenVec<T, N> {}
    impl<T, const N: usize> SnapshotValue for InlineFrozenVec<T, N> {}

    #[cfg(feature = "std")]
    impl<K, V, S> sealed::SnapshotValue for FrozenHashMap<K, V, S> {}
    #[cfg(feature = "std")]
    impl<K, V, S> SnapshotValue for FrozenHashMap<K, V, S> {}
    #[cfg(feature = "std")]
    impl<T, S> sealed::SnapshotValue for FrozenHashSet<T, S> {}
    #[cfg(feature = "std")]
    impl<T, S> SnapshotValue for FrozenHashSet<T, S> {}
    #[cfg(feature = "std")]
    impl<K, V, S> sealed::SnapshotValue for AdaptiveFrozenHashMap<K, V, S> {}
    #[cfg(feature = "std")]
    impl<K, V, S> SnapshotValue for AdaptiveFrozenHashMap<K, V, S> {}
}

/// Glob-importable names for everyday use.
pub mod prelude {
    pub use crate::adaptive::{
        AdaptiveOrdered, AdaptiveOrderedMap, Inline, InlineFrozenVec, InlineVec,
    };
    pub use crate::family::bimap::BimapThaw;
    pub use crate::family::{
        FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap, MutableOrderedSet,
        MutableVec,
    };
    pub use crate::plan::{Compact, CompactExt, Sorted};
    pub use crate::profile::{
        FrozenBag, FrozenBimap, FrozenList, FrozenMap, FrozenMultimap, FrozenSet,
        FrozenSetMultimap, MutableBag, MutableList, MutableMap, MutableMultimap, MutableSet,
        MutableSetMultimap, Stored,
    };
    pub use frost_core::prelude::*;

    #[cfg(feature = "std")]
    pub use crate::adaptive::{AdaptiveFrozenHashMap, AdaptiveHash, AdaptiveHashMap};
    #[cfg(feature = "std")]
    pub use crate::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};
}
