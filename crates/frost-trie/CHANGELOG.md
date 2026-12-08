# Changelog: frost-trie

Changes to this package.

## Unreleased

### Added

- Created the package under
  [ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
  (Phase `E5`, `T51`): a `#![no_std]` Tier 2 package with
  `#![forbid(unsafe_code)]`, `frost-core` (`alloc`) as its only normal
  dependency, `publish.workspace = true`, and
  `exclude = ["verification/**", "fuzz/**"]`.
- Added the `Prefix` profile marker. Wave `E5.2` (`T52`) adds the prefix
  trie engines and the profile projections.
- Added the features `std` (default), `alloc`, and the framework features
  `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, and `schemars-1`, each
  forwarded to `frost-core`.
- Added the verification catalog `verification/metadata/catalog.json`.
