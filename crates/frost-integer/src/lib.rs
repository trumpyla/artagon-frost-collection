//! The typed integer-set profile of the Frost collection library: the
//! `integer` module with its key codec, policies and private storage.
//!
//! This package is internal. Depend on `frost-collections`, whose library
//! `frost` re-exports `integer` at the same path, and read its
//! documentation. The examples in this package's documentation are written
//! against `frost`.
//!
//! The root mirrors the paths of `frost`: it re-exports `frost-core` and adds
//! the `integer` module under `int-set`.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "int-set")]
extern crate alloc;

#[doc(no_inline)]
pub use frost_core::{
    DuplicateElement, DuplicateKey, Eligible, ExactLen, FreezeWith, Frozen, LengthMismatch,
    NotSortedUnique, Rejected, Retain, SealExt, Shrink, SnapshotBimapSide, SnapshotValue,
    TryFreezeWith, plan, read, write,
};

#[doc(no_inline)]
pub use frost_domain as domain;

#[cfg(feature = "int-set")]
pub mod integer;

/// Glob-importable names for everyday use: the core prelude and, under
/// `int-set`, the integer profile's main types.
pub mod prelude {
    #[doc(no_inline)]
    pub use frost_core::prelude::*;

    #[cfg(feature = "int-set")]
    pub use crate::integer::{FrozenIntSet, IntKey, IntSetPolicy};
}
