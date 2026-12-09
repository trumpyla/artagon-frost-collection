# Changelog: frost-mphf

Changes to this package. Repository-wide entries live in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Added `FrozenStaticFunc<K, V>` in `T62`. It reuses `MphfIndex` for keyless
  evaluation on a fixed build domain. `StaticFunction` exposes point and batch
  evaluation. Exact arbitrary-key lookup remains available through
  `FrozenMphfMap`. `T-FORMAL_MODELS-077` covers the static-function contract.
- Implemented `T54` (`G8-mphf`) runtime-constructed minimal perfect hash index
  and exact frozen collections (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
  `frost-core` sole normal dependency):
  - Pure-`core` two-level skewed pilot-seed `MphfIndex` (`SipHash-1-3-128`,
    compact `u8` pilots, sorted `u32` overflow, excess-slot remap) meeting
    normative `<= 3.8 bits/key` (`n = 100_000`) and `<= 4.5 bits/key`
    (`n = 1_000`) space bounds, factored for `E6` (`T62`) `FrozenStaticFunc`.
  - Deterministic `MphfPolicy`, `MphfError`, `FrozenMphfSet<K>`,
    `FrozenMphfMap<K, V>`, `MphfBimapSide<K>`, `MphfPlan`, and frozen-only
    Option A profile `Mphf` (`SetProfile`, GAT `MapProfile`,
    `BimapSideProfile`, `SnapshotValue`, `SnapshotBimapSide`, zero-copy
    `keys_set()`, non-`Clone` `Rejected` zero-drop recovery, and `E0277`
    compile-fail firewalls on `Mutable*Profile`).
  - Added conformance suite (`tests/mphf_conformance.rs`), `exotic_mphf`
    benchmark (`benches/exotic_mphf.rs`, `172` cases), curated `C-MPHF-EXACT`
    catalog (`verification/metadata/catalog.json`), and verified
    `bench-inventory.json`. Formal law `[MPHF-EXACT]` is specified in
    [exotic.md](../../docs/design/algebra/exotic.md) and checked by
    `T-FORMAL_MODELS-073`.
- Activated Tier 2 package `frost-mphf` under `ADR-0020` (`T51`, Phase `E5`).
