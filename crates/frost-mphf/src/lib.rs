//! Runtime-constructed minimal perfect hash functions and exact frozen
//! collections for Frost.
//!
//! This Tier 2 `#![no_std]` + `alloc` crate is activated under `ADR-0020`
//! (`Layout F1a`, Phase `E5`) with `#![forbid(unsafe_code)]` and `frost-core`
//! as its sole normal workspace dependency.
//!
//! # Provided components (`T54`)
//!
//! - [`MphfIndex`]: Pure-`core` two-level skewed pilot-seed minimal perfect
//!   hash index mapping `n` build keys bijectively onto `0..n` with compact
//!   pilot + overflow + excess-slot remap storage (`<= 3.8 bits/key` at
//!   `n = 100_000` and `<= 4.5 bits/key` at `n = 1_000`). Factored for direct
//!   reuse by Phase `E6` (`T62`) keyless `FrozenStaticFunc<K, V>`.
//! - [`MphfPolicy`] and [`MphfError`]: Deterministic seeded construction with
//!   bounded retries and exact duplicate-key / retry-exhaustion reporting.
//! - [`FrozenMphfSet<K>`] and [`FrozenMphfMap<K, V>`]: Exact stored-key
//!   verified frozen collections (`0` false positives), O(1) zero-copy
//!   [`FrozenMphfMap::keys_set`], borrowed `K: Borrow<Q>` lookups, and
//!   non-`Clone` [`frost_core::Rejected`] input recovery with zero drops.
//! - [`MphfBimapSide<K>`] and [`MphfPlan`]: Cross-crate composable bimap side
//!   implementing the `frost_core::bimap` reference-value side protocol.
//! - [`Mphf`]: Frozen-only Option A profile marker (`SetProfile`, GAT
//!   `MapProfile`, `BimapSideProfile`; `Mutable*Profile` fails `E0277`).
//! - [`FrozenStaticFunc<K, V>`]: Keyless static function (`T62`,
//!   `[STATIC-FUNC-DOMAIN]`) reusing [`MphfIndex`] with zero stored keys and
//!   exposing only `dyn`-compatible [`frost_core::read::StaticFunction`],
//!   [`frost_core::read::Len`], and [`frost_core::SnapshotValue`].
//!
//! This package is internal. Depend on `frost-collections` (imported as
//! `frost`) rather than on `frost-mphf` directly.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

mod bimap;
mod hash;
mod index;
mod map;
mod policy;
mod profile;
mod set;
mod static_func;
mod table;

pub use bimap::{MphfBimapSide, MphfPlan};
pub use index::MphfIndex;
pub use map::FrozenMphfMap;
pub use policy::{DEFAULT_MAX_PILOT, DEFAULT_MAX_RETRIES, DEFAULT_SEED, MphfError, MphfPolicy};
pub use profile::Mphf;
pub use set::FrozenMphfSet;
pub use static_func::FrozenStaticFunc;
