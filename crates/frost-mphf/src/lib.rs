//! Runtime-constructed minimal perfect hash functions and exact frozen
//! collections for Frost.
//!
//! This Tier 2 `#![no_std]` + `alloc` crate is activated under `ADR-0020`
//! (`Layout F1a`, Phase `E5`) with `#![forbid(unsafe_code)]` and `frost-core`
//! as its sole normal workspace dependency.
//!
//! # Scope and roadmap
//!
//! - **Wave `E5.1` (`T51`):** Activates the package manifest, safety boundary,
//!   verification catalog, and the [`Mphf`] frozen-only profile marker.
//! - **Wave `E5.2` (`T54`):** Implements the pure-`core` two-level pilot-seed
//!   index, deterministic bounded-retry policy, and exact verified engines
//!   (`FrozenMphfSet`, `FrozenMphfMap`, and `MphfBimapSide`) with zero false
//!   positives and zero-copy `keys_set()` projection.
//! - **Phase `E6` (`T62`):** Adds keyless `FrozenStaticFunc`, strictly
//!   separated at compile time from exact map and set traits.
//!
//! This package is internal. Depend on `frost-collections` (imported as
//! `frost`) rather than on `frost-mphf` directly.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[expect(
    unused_extern_crates,
    reason = "fixed alloc tier declared per ADR-0020 ahead of T54 implementation"
)]
extern crate alloc;

/// Frozen-only Option A profile marker for runtime-constructed minimal perfect
/// hash collections.
///
/// The `Mphf` profile selects exact stored-key verified minimal perfect hash
/// engines (`FrozenMphfSet`, `FrozenMphfMap`, and `MphfBimapSide` in `T54`)
/// and intentionally omits `Mutable*Profile` implementations so mutable aliases
/// fail to compile with `E0277`.
///
/// ```
/// let marker = frost_mphf::Mphf;
/// assert_eq!(marker, frost_mphf::Mphf::default());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mphf;
