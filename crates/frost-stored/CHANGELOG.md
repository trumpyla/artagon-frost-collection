# Changelog: frost-stored

All notable changes to `frost-stored` are recorded here. This crate is internal
to the Frost workspace and follows the workspace version in the root `Cargo.toml`.

## [Unreleased]

- Created by splitting `frost-collections-core` into `frost-core`, `frost-stored`,
  and `frost-adapters` under Layout F1a (`frost-wlt`).
- Enforced `#![forbid(unsafe_code)]` across library, tests, benchmarks, and Kani
  proofs (`set_laws`, `ordered_set_algebra`, `sorted_validation`).
- Moved `Compact`, `Sorted`, and `CompactExt::compact()` with local RFC 2451
  implementations for all 14 standard-library / `Frozen<stdlib>` types, plus
  local `SnapshotValue` implementations for stored frozen types.
