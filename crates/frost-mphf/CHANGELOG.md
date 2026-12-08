# Changelog: frost-mphf

Changes to this package. Repository-wide entries live in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Activated Tier 2 package `frost-mphf` under `ADR-0020` (`T51`, Phase `E5`):
  `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, `publish.workspace = true`,
  `exclude = ["verification/**", "fuzz/**"]`, `frost-core` (`alloc`) as sole
  normal workspace dependency with zero external dependencies, framework feature
  forwarding (`std`, `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`,
  `schemars-1`), the frozen-only `Mphf` profile marker scaffold, and baseline
  verification catalog (`verification/metadata/catalog.json`).
- `T54` runtime exact MPHF engines (`FrozenMphfSet`, `FrozenMphfMap`,
  `MphfBimapSide`) follow in Wave `E5.2`; keyless `FrozenStaticFunc` follows in
  Phase `E6` (`T62`).
