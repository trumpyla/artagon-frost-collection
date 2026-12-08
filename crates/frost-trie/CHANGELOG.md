# Changelog: frost-trie

Changes to this package.

## Unreleased

### Added

- Implemented `T52` flat DFS-preorder compressed radix trie engines and
  frozen-only `Prefix` profile projections (`#![no_std]` + `alloc`,
  `#![forbid(unsafe_code)]`, `frost-core` sole normal dependency):
  - `FrozenPrefixSet<K>`, `FrozenPrefixMap<K, V>`, `PrefixBimapSide<K>`,
    `PrefixKey`, `PrefixQuery`, `PrefixBytes`, `newtype_prefix_key!`,
    `PrefixBuildError`, and iterators (`Keys`, `Iter`, `CommonPrefixes`,
    `CommonPrefixEntries`).
  - Zero-allocation `PrefixCount`, `PrefixLookup`, `PrefixMapLookup`,
    `SetContains`, `BatchContains`, `ValueRef`, `BatchValueRef`, `Len`,
    `SnapshotValue`, `SnapshotBimapSide`, O(1) trie-sharing `keys_set()` and
    `map_values()`, non-`Clone` `Rejected` zero-drop recovery on
    `try_from_sorted_unique`, and `<= 0.55x` `Box<[String]>` footprint on
    `hierarchical_urn_8k`.
  - Added `tests/prefix.rs` (`T-PREFIX-001`..`016`), `tests/bimap.rs`
    (`T-BIMAP-001`..`004`), `tests/zero_alloc.rs` (`T-ZERO_ALLOC-001`),
    `benches/exotic_prefix.rs` (`B-EXOTIC_PREFIX-001`, 66 cases), and
    curated `verification/metadata/catalog.json` + `bench-inventory.json`.
- Created the package under
  [ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
  (Phase `E5`, `T51`): a `#![no_std]` Tier 2 package with
  `#![forbid(unsafe_code)]`, `frost-core` (`alloc`) as its only normal
  dependency, `publish.workspace = true`, and
  `exclude = ["verification/**", "fuzz/**"]`.
- Added the `Prefix` profile marker (`E0277` compile-fail firewall on
  `Mutable*Profile`).
- Added the features `std` (default), `alloc`, and the framework features
  `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, and `schemars-1`, each
  forwarded to `frost-core`.
- Added the verification catalog `verification/metadata/catalog.json`.
