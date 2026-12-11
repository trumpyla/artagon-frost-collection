//! The typed integer-set profile of the Frost collection library: the
//! `integer` module with its key codec, policies and private storage.
//!
//! This package is internal. Depend on `frost-collections`, whose library
//! `frost` re-exports `integer` at the same path, and read its
//! documentation. The examples in this package's documentation are written
//! against `frost`.
//!
//! The root mirrors the paths of `frost`: it re-exports `frost-core` and adds
//! the `integer` module under `int-set` and the `succinct` module under
//! `succinct`. The two features are independent: `succinct` needs no `std`
//! and never resolves `roaring`.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(any(
    feature = "int-set",
    feature = "succinct",
    feature = "persistent-int-set"
))]
extern crate alloc;

pub(crate) mod layout;
#[cfg(any(
    feature = "int-set",
    feature = "succinct",
    feature = "persistent-int-set"
))]
pub(crate) mod shared;

#[doc(no_inline)]
pub use frost_core::{
    BagCountOverflow, DuplicateElement, DuplicateKey, Eligible, ExactLen, FreezeWith, Frozen,
    LengthMismatch, NotSortedUnique, Rejected, Retain, SealExt, Shrink, SnapshotBimapSide,
    SnapshotValue, TryFreezeWith, plan, read, write,
};

#[doc(no_inline)]
pub use frost_domain as domain;

#[cfg(feature = "int-set")]
pub(crate) mod expr;

#[cfg(feature = "int-set")]
pub mod integer;

#[cfg(feature = "succinct")]
pub mod succinct;

#[cfg(feature = "persistent-int-set")]
pub mod persistent;

/// Workspace-internal encoded run streaming entry point for `frost-interval`.
///
/// Never re-exported through the `frost` facade (`CR-BOUND-2`).
#[cfg(feature = "int-set")]
#[doc(hidden)]
pub mod __private {
    use crate::integer::{FrozenIntSet, IntKey, StorageRuns};
    use core::fmt;
    use core::iter::FusedIterator;

    /// Streaming `O(1)`-scratch pull iterator of maximal ascending inclusive
    /// encoded word runs `(lo, hi)` across all four integer storage backends.
    pub struct WordRuns<'a, K: IntKey> {
        inner: StorageRuns<'a, K::Word>,
    }

    impl<K: IntKey> Clone for WordRuns<'_, K> {
        fn clone(&self) -> Self {
            Self {
                inner: self.inner.clone(),
            }
        }
    }

    impl<K: IntKey> fmt::Debug for WordRuns<'_, K> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("WordRuns").finish_non_exhaustive()
        }
    }

    impl<K: IntKey> Iterator for WordRuns<'_, K> {
        type Item = (K::Word, K::Word);

        #[inline]
        fn next(&mut self) -> Option<Self::Item> {
            self.inner.next()
        }
    }

    impl<K: IntKey> FusedIterator for WordRuns<'_, K> {}

    /// Streams coalesced ascending inclusive `(lo_word, hi_word)` runs from `set`
    /// in `O(1)` scratch space without decoding logical keys.
    #[inline]
    pub fn word_runs<K: IntKey>(set: &FrozenIntSet<K>) -> WordRuns<'_, K> {
        WordRuns {
            inner: set.word_runs(),
        }
    }
}

/// Glob-importable names for everyday use: the core prelude, under `int-set`
/// the integer profile's main types, and under `succinct` the succinct
/// profile's main types.
pub mod prelude {
    #[doc(no_inline)]
    pub use frost_core::prelude::*;

    #[cfg(feature = "int-set")]
    pub use crate::integer::{
        FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap, IntKey,
        IntSetPolicy,
    };

    #[cfg(feature = "succinct")]
    pub use crate::succinct::{
        EliasFano, FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet,
    };
}
