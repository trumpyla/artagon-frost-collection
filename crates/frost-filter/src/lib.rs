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
//!   Bucket 3: [`FrozenBinaryFuse8<K>`], [`FrozenBinaryFuse16<K>`],
//!   [`FrozenXor8<K>`], [`FrozenXor16<K>`] and the cache-line blocked
//!   [`FrozenBlockedBloom<K>`] (configured by [`BlockedBloomConfig`]). They are
//!   built once from a key set under a deterministic, bounded-retry
//!   [`FilterPolicy`], and they have zero false negatives. Each exposes
//!   `retained_bytes()` and `bits_per_key()`.
//! - **Wave `E6.3` (`T64`):** Adds [`Prefiltered<F, C>`] (with
//!   [`PrefilterError`]), which pairs a filter `F` with a frozen exact
//!   container `C`. It answers exact queries with the same results as `C`, and
//!   it never exposes `&mut C` or a write trait.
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
//! use frost_core::read::MayContain;
//! use frost_filter::{FilterPolicy, FrozenBinaryFuse8};
//!
//! let names = ["alice", "carol"];
//! // Use a secret per-deployment seed for untrusted input.
//! let policy = FilterPolicy::new().with_seed(0x0123_4567_89ab_cdef);
//! let filter = FrozenBinaryFuse8::try_from_keys_with_policy(
//!     names.map(String::from).to_vec(),
//!     policy,
//! )
//! .expect("build");
//! let exact: BTreeSet<&str> = names.into_iter().collect();
//!
//! // `false` is final; `true` is "maybe" and goes to the exact store.
//! let allowed = |key: &str| filter.may_contain(key) && exact.contains(key);
//! assert!(allowed("alice"));
//! assert!(!allowed("mallory"));
//! ```
//!
//! This package is internal. Depend on `frost-collections` (imported as
//! `frost`) with its `filter` feature rather than on `frost-filter` directly.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

mod binary_fuse;
mod bloom;
mod hash;
mod policy;
mod prefiltered;
mod xor;

pub use binary_fuse::{FrozenBinaryFuse8, FrozenBinaryFuse16};
pub use bloom::{BlockedBloomConfig, FrozenBlockedBloom};
pub use policy::{FilterError, FilterPolicy};
pub use prefiltered::{PrefilterError, Prefiltered};
pub use xor::{FrozenXor8, FrozenXor16};
