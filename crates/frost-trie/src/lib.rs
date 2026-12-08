//! Frozen prefix tries over byte-string and UTF-8 keys.
//!
//! `frost-trie` is an internal Tier 2 package of the `Layout F1a` workspace.
//! `ADR-0020` (`docs/design/adr/0020-exotic-frozen-structures-activation.md`)
//! activates it in Phase `E5` (`T51`). Applications do not depend
//! on it directly: they use the facade `frost-collections` and its `prefix`
//! feature.
//!
//! The package has one normal dependency, `frost-core` with `alloc`. It has no
//! external dependency, no `frost-domain` or `frost-buf` dependency, and no
//! edge to another Tier 2 package. It is `#![no_std]`, always allocates, and
//! forbids `unsafe` code.
//!
//! # Status
//!
//! This revision holds the [`Prefix`] profile marker only. Wave `E5.2`
//! (`T52`) adds the flat DFS-preorder compressed radix trie that backs
//! `FrozenPrefixSet<K>`, `FrozenPrefixMap<K, V>`, and `PrefixBimapSide<K>`,
//! the profile projections for [`Prefix`], and the zero-allocation prefix
//! queries.
//!
//! ```
//! use frost_trie::Prefix;
//! assert_eq!(Prefix, Prefix::default());
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// `ADR-0020` requires `extern crate alloc;`. The `T52` engines use it; remove
// this expectation in the change that adds the first allocating item.
#[expect(
    unused_extern_crates,
    reason = "the T52 trie engines are the first users of alloc"
)]
extern crate alloc;

mod profile;

pub use profile::Prefix;
