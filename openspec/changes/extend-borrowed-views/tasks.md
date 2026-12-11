# Tasks: `extend-borrowed-views` (`frost-6am.4`)

All verification runs with `CARGO_INCREMENTAL=0`, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc`, zero new dependencies, and zero unreviewed catalog scaffolds.

## Phase 1: Core Borrowed Views and Prepared Arena (`frost-core`)

- [x] `SV-CORE` Implement `SetSource`, `SetView`, `Leaf`, `Union`, `Intersection`, `Difference`, `SymmetricDifference`, `SetViewIter`, `CountBounds`, `CountOverflow`, and stdlib `SetSource` bindings in `crates/frost-core/src/set_view.rs` (core-only `#![no_std]`, crate-local node seal).
- [x] `SV-PREP` Implement `alloc`-gated `PreparedSetExpr`, `PreparedSetExprBuilder`, `PreparedSetExprIter`, `PreparedExprLimits`, `PreparedExprError`, `NodeId`, and `SetView::try_prepare` with iterative evaluation/drop and reused scratch buffers.

## Phase 2: Stored Bindings and Consuming Set Algebra (`frost-stored`)

- [x] `SV-STORED` Bind `SetSource` for `FrozenOrderedSet`, `MutableOrderedSet`, `FrozenHashSet`, and `MutableHashSet` in `crates/frost-stored/src/set_view.rs`, and re-export the core `set_view` API.
- [x] `SV-CONSUME` Implement zero-`Clone` consuming `into_union`, `into_intersection`, `into_difference`, and `into_symmetric_difference` (plus `FrozenOrderedSet::into_*_iter`) with `[SET-REP]` representative retention, hasher preservation, unwind safety, and zero-copy fast paths.

## Phase 3: Contracts, Benchmarks, Metadata, and OpenSpec Verification

- [x] `SV-TEST` Add parameterized boundary contract and `BTreeSet` truth-oracle differential tests in `crates/frost-stored/tests/contracts_set_views.rs` clearing `>= 92%` lines/regions and `>= 88%` functions on both new library files.
- [x] `SV-BENCH` Add normal benchmark `crates/frost-stored/benches/set_views.rs` (`harness = false`) with curated `bench-inventory.json`, `bench-tags.json`, and `catalog.json` (`0` scaffolds).
- [x] `SV-SPEC` Author and validate `openspec/changes/extend-borrowed-views/` via `openspec validate extend-borrowed-views --strict --json`.
