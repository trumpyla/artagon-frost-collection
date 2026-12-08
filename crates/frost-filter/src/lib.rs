//! Frozen approximate membership filters for Frost.
//!
//! This Tier 2 `#![no_std]` + `alloc` crate is activated under `ADR-0020`
//! (`Layout F1a`, Phase `E6`, task `T61`) with `#![forbid(unsafe_code)]` and
//! `frost-core` as its sole normal workspace dependency.
//!
//! # Scope and roadmap
//!
//! - **Wave `E6.1` (`T61`):** Activates the package manifest, safety boundary,
//!   verification catalog, shared [`FilterPolicy`], [`FilterError`], and
//!   deterministic 64-bit SipHash-1-3 hashing seam.
//! - **Wave `E6.2` (`T63`):** Adds the frozen approximate filters of design
//!   Bucket 3: `FrozenBinaryFuse8<K>`, `FrozenBinaryFuse16<K>`,
//!   `FrozenXor8<K>`, `FrozenXor16<K>` and the cache-line blocked
//!   `FrozenBlockedBloom<K>`. They are built once from a key set under a
//!   deterministic, bounded-retry `FilterPolicy`, and they have zero false
//!   negatives.
//! - **Wave `E6.3` (`T64`):** Adds `Prefiltered<F, C>`, which pairs a filter
//!   `F` with a frozen exact container `C`. It answers exact queries with the
//!   same results as `C`, and it never exposes `&mut C` or a write trait.
//!
//! # Semantic firewall (`[FILTER-NON-SET]`)
//!
//! A filter answers "maybe present" or "definitely absent". It is not a set.
//! Each filter implements only `frost_core::read::MayContain`. Code that
//! requires `SetContains`, `BatchContains`, `SetGet`, `ValueRef`,
//! `FrozenSetEngine` or `FrozenMapEngine` of a filter fails to compile with
//! `E0277`, and no profile marker maps to a filter. Use `Prefiltered<F, C>`
//! when you need exact answers.
//!
//! # Security notice
//!
//! - The false-positive bound of a filter is model-based. It assumes distinct,
//!   uniform and independent 64-bit digests, and queries that are independent
//!   of the filter seed. Keys whose hashes collide share one filter outcome.
//!   An adversary who knows the seed can choose keys that are false positives.
//! - For a denylist or another check on untrusted input, use a secret seed per
//!   deployment.
//! - Never authorize an untrusted input on a "maybe present" answer alone.
//!   Verify each positive answer against an exact store, for example through
//!   `Prefiltered<F, C>`.
//!
//! The pattern below shows that verification step. A filter result of `true`
//! only selects the keys that the exact store must confirm:
//!
//! ```
//! use std::collections::BTreeSet;
//!
//! // Stand-in for a filter answer: `false` is final, `true` is "maybe".
//! let may_contain = |key: &str| key.len() == 5;
//! let exact: BTreeSet<&str> = ["alice", "carol"].into_iter().collect();
//!
//! let allowed = |key: &str| may_contain(key) && exact.contains(key);
//! assert!(allowed("alice"));
//! assert!(!allowed("bobby")); // a false positive that the exact store rejects
//! assert!(!allowed("dave")); // a definite negative that skips the exact store
//! ```
//!
//! This package is internal. Depend on `frost-collections` (imported as
//! `frost`) with its `filter` feature rather than on `frost-filter` directly.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg_attr(
    not(test),
    expect(
        unused_extern_crates,
        reason = "scaffold before T63/T64 allocating filters"
    )
)]
extern crate alloc;

mod hash;
mod policy;

pub use policy::{FilterError, FilterPolicy};
