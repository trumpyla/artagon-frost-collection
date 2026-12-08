# Changelog: frost-core

All notable changes to `frost-core` are recorded here. This crate is internal to
the Frost workspace and follows the workspace version in the root `Cargo.toml`.

## [Unreleased]

- Added sealed Option A profile projections and batched borrowed reads,
  with output length checked before any lookup or write.
- Added `BimapEngine` for borrowed and decoded sides, typed side-planning
  errors, and shared `BagCountOverflow` for stored and encoded bags.
- Extended `formal_models` with E4 cases `T-FORMAL_MODELS-059` through
  `T-FORMAL_MODELS-070`, covering finite algebra and ownership models with
  negative controls. Linked them to the
  [proof ledger](../../docs/design/algebra/proof-obligations.md).
- Created by splitting `frost-collections-core` into `frost-core`, `frost-stored`,
  and `frost-adapters` under Layout F1a (`frost-wlt`).
- Enforced `#![forbid(unsafe_code)]`, `#![no_std]` zero-`alloc` default, and zero
  third-party collection dependencies.
- Added `ContiguousSlice`, `Shrink`, `SealExt`, `TryFreezePlan`, `SnapshotValue`,
  `SnapshotBimapSide`, and workspace-convention seals.
- Removed legacy `int-set` feature (`frost-r0a`).
