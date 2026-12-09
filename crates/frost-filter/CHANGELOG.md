# Changelog: frost-filter

Changes to this package. Repository-wide entries live in the
[repository changelog](../../CHANGELOG.md).

## Unreleased (0.4.0)

- Activated Tier 2 package `frost-filter` under `ADR-0020` (`T61`, Phase `E6`):
  `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, `publish.workspace = true`,
  `exclude = ["verification/**", "fuzz/**"]`, `frost-core` (`alloc`) as sole
  normal workspace dependency with zero external dependencies, framework feature
  forwarding (`std`, `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`,
  `schemars-1`), crate rustdoc for the `[FILTER-NON-SET]` firewall and the
  filter security notice, and the baseline verification catalog
  (`verification/metadata/catalog.json`).
- Added `FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`, `FrozenXor16`,
  and `FrozenBlockedBloom` in `T63` with the `MayContain` contract.
- Added checked `Prefiltered<F, C>` in `T64` for exact membership and value
  lookup over an immutable store. Filter negatives skip the store. Positives
  are verified in the store.
