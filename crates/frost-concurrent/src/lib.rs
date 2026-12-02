//! Concurrent access for the Frost collection library: the [`concurrent`]
//! module with live guarded lookups and whole-snapshot publication.
//!
//! This package is internal. Depend on `frost-collections`, whose library
//! `frost` re-exports [`concurrent`] at the same path, and read its
//! documentation. The examples in this package's documentation are written
//! against `frost`.
//!
//! `frost-core` is this crate's sole workspace normal dependency; zero engine
//! or non-concurrent adapter crates are pulled into its dependency graph.
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// Only the snapshot store allocates.
#[cfg(feature = "arc-swap-1")]
extern crate alloc;

#[doc(no_inline)]
pub use frost_core::{
    DuplicateElement, DuplicateKey, Eligible, ExactLen, FreezeWith, Frozen, LengthMismatch,
    NotSortedUnique, Rejected, Retain, SealExt, Shrink, SnapshotBimapSide, SnapshotValue,
    TryFreezeWith, plan, read, write,
};

pub mod concurrent;

/// Public concurrent backend dependencies, gated by versioned features.
pub mod backend {
    #[cfg(feature = "arc-swap-1")]
    pub use arc_swap;
    #[cfg(feature = "crossbeam-skiplist-0_1")]
    pub use crossbeam_skiplist;
    #[cfg(feature = "dashmap-6")]
    pub use dashmap;
    #[cfg(feature = "scc-3")]
    pub use scc;
}

/// Glob-importable names for everyday use: the core prelude plus live
/// concurrent traits and, under `arc-swap-1`, snapshot publication types.
pub mod prelude {
    #[doc(no_inline)]
    pub use frost_core::prelude::*;

    pub use crate::concurrent::{
        ConcurrentLookup, ConcurrentSetLookup, ConcurrentUpdate, LiveElementType, LiveMapTypes,
    };
    #[cfg(feature = "arc-swap-1")]
    pub use crate::concurrent::{SnapshotGuard, SnapshotStore, SnapshotValue};
}
