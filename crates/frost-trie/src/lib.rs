//! Frozen prefix tries over byte-string and UTF-8 keys.
//!
//! `frost-trie` is an internal Tier 2 package of the `Layout F1a` workspace.
//! `ADR-0020` (`docs/design/adr/0020-exotic-frozen-structures-activation.md`)
//! activates it in Phase `E5`. Applications do not depend on it directly:
//! they use the facade `frost-collections` and its `prefix` feature.
//!
//! The package has one normal dependency, `frost-core` with `alloc`. It has no
//! external dependency, no `frost-domain` or `frost-buf` dependency, and no
//! edge to another Tier 2 package. It is `#![no_std]`, always allocates, and
//! forbids `unsafe` code.
//!
//! # Contents
//!
//! - [`FrozenPrefixSet<K>`] and [`FrozenPrefixMap<K, V>`]: exact sets and maps
//!   with allocation-free `contains`, `get`, `longest_prefix`,
//!   `common_prefixes`, `prefix_count` and `values_with_prefix`.
//! - [`PrefixBimapSide<K>`]: a bimap side for `frost_core::bimap::BimapEngine`.
//! - [`Prefix`]: the frozen-only profile that projects to these engines.
//! - [`PrefixKey`], [`PrefixQuery`], [`PrefixBytes`] and
//!   [`newtype_prefix_key!`]: the supported key types are `String`,
//!   `Box<str>`, `Vec<u8>`, `Box<[u8]>` and newtypes over them.
//! - [`PrefixBuildError`]: why a sorted-unique construction was refused.
//!
//! # Representation
//!
//! The trie is a compressed radix trie laid out in depth-first preorder:
//! `u32` node arrays and one byte arena for the edge labels. Keys are
//! ordered by their bytes. A map stores its values in key order, so the
//! values of every key with a given prefix form one slice. A set, a map's
//! [`keys_set`](FrozenPrefixMap::keys_set) and a bimap side share the trie
//! through a reference-counted pointer (`Arc`, or `Rc` on targets without
//! atomic pointers).
//!
//! Byte keys keep every byte, including `0x00`, `0xFF` and the empty key.
//! String keys are valid UTF-8, so every prefix returned as a slice of a
//! `str` query ends on a character boundary.
//!
//! ```
//! use frost_trie::FrozenPrefixMap;
//!
//! let routes: FrozenPrefixMap<String, u16> = [("/api", 1), ("/api/v1", 2), ("/static", 3)]
//!     .into_iter()
//!     .map(|(k, v)| (k.to_owned(), v))
//!     .collect();
//! assert_eq!(routes.longest_prefix_entry("/api/v1/users"), Some(("/api/v1", &2)));
//! assert_eq!(routes.values_with_prefix("/api"), &[1, 2]);
//! assert_eq!(routes.prefix_count("/"), 3);
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

// Keep the package available on targets without atomic pointers.
#[cfg(not(target_has_atomic = "ptr"))]
use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
use alloc::sync::Arc as Shared;

mod bimap;
mod error;
mod key;
mod map;
mod profile;
mod set;
mod trie;

pub use bimap::PrefixBimapSide;
pub use error::PrefixBuildError;
pub use key::{PrefixBytes, PrefixKey, PrefixQuery};
pub use map::{CommonPrefixEntries, FrozenPrefixMap, Iter};
pub use profile::Prefix;
pub use set::{CommonPrefixes, FrozenPrefixSet, Keys};

/// Paths used by [`newtype_prefix_key!`]; not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use alloc::boxed::Box;
    pub use alloc::string::String;
    pub use alloc::vec::Vec;
}
