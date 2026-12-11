# Tasks: `stored-map-algebra` (`frost-6am.6` + `M2`)

All verification runs with `CARGO_INCREMENTAL=0`, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc`, zero new dependencies, zero `fn merge_with` matches in `crates/`, and zero unreviewed catalog scaffolds.

## Phase 1: Core Borrowed Map Views (`frost-core`)

- [x] `MA-CORE` Implement `Aligned<L, R>`, `MapSource`, `map_view`, `MapView`, and fused lazy join/alignment iterators in `crates/frost-core/src/map_view.rs` (core-only `#![no_std]`) plus `ValueRef<Q>` for `BTreeMap` and `HashMap`.

## Phase 2: Interval `M2` Rename (`frost-interval`)

- [x] `MA-M2` Rename `FrozenIntervalMap::merge_with` -> `align_with` (plus `try_align_with`) over `Aligned<&T, &U>`, retain crate-private `lift_with` for `ProductSet::complement`, update fuzz harness and docs, and add `crates/frost-interval/tests/align_with.rs`.

## Phase 3: Stored Map Algebra (`frost-stored`)

- [x] `MA-STORED` Implement `MapSource` bindings, borrowed `merge_left`/`merge_right`/`union_with`/`union_with_partial`/`try_union_with`/`try_union_with_partial`/`align_with`/`try_align_with`/`inner_join`/`left_join`/`full_join`/`intersection_by_key`/`difference_by_key`, and consuming zero-`Clone` `into_*` methods with zero-drop error recovery across `FrozenOrderedMap` and `FrozenHashMap` in `crates/frost-stored/src/map_algebra.rs`.

## Phase 4: Contracts, Benchmarks, Metadata, and OpenSpec Verification

- [x] `MA-TEST` Add `crates/frost-stored/tests/contracts_map_algebra.rs` covering `{0, 1, 2, 3, 17}` boundaries, `BTreeMap` oracle parity, `[MAP-LIFT]`, `[MAP-REP]`, and `!Clone` zero-drop recovery, clearing `>= 92%` lines/regions and `>= 88%` functions on every new file.
- [x] `MA-BENCH` Add `crates/frost-stored/benches/map_algebra.rs` (`harness = false`) with curated `bench-inventory.json`, `bench-tags.json`, and `catalog.json` (`0` scaffolds).
- [x] `MA-SPEC` Author and validate `openspec/changes/stored-map-algebra/` via `openspec validate stored-map-algebra --strict --json`.
