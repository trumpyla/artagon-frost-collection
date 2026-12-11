# Design: Borrowed Map Views, Stored Map Algebra, and `FrozenIntervalMap::align_with` Rename

**Change:** `@change:stored-map-algebra`
**Target Toolchain:** Rust `1.99.1`, Edition `2024`, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`
**Capabilities (`3` `ADDED`):**
- `@spec:borrowed-map-views`
- `@spec:stored-map-algebra`
- `@spec:interval-map-align-with-rename`

---

## 1. Core Borrowed Map Views (`@spec:borrowed-map-views`)

- `crates/frost-core/src/map_view.rs` defines `Aligned<L, R>`, open safe semantic opt-in `MapSource: MapTypes`, `map_view`, `MapView<'a, M>`, and fused iterators `MapEntries`, `InnerJoin`, `LeftJoin`, `FullJoin`, `KeyIntersection`, `KeyDifference`, `AlignWith`, and `TryAlignWith` using `core` only.
- Right-hand probe operations (`inner_join`, `left_join`, `intersection_by_key`, `difference_by_key`) require only `ValueRef<M::Key>` on the right operand and keep independent `'l` and `'r` lifetimes, allowing `FrozenIntervalMap`, `BTreeMap`, `HashMap`, and `Frozen<B>` to serve directly as probe sides without requiring `Entries` or `LookupRef`.
- `FullJoin`, `AlignWith`, and `TryAlignWith` require `Entries + ValueRef` on both sides, retain the left key representative on overlapping keys (`[MAP-REP]`), retain the right key representative on right-only keys, wrap underlying iterators in `core::iter::Fuse`, and report sound `size_hint` bounds at every partial consumption step.
- `MapView` and its iterators never implement `SnapshotValue` or `MapSource`, and add zero traits to `frost_core::__private::sealed`.

## 2. Stored Map Algebra (`@spec:stored-map-algebra`)

- `crates/frost-stored/src/map_algebra.rs` implements `MapSource` for `FrozenOrderedMap`, `MutableOrderedMap`, `AdaptiveOrderedMap`, and (`std`) `FrozenHashMap`, `MutableHashMap`, `AdaptiveFrozenHashMap`, and `AdaptiveHashMap`.
- `FrozenOrderedMap` performs single-pass `O(|A| + |B|)` ascending sorted merges for `merge_left`, `merge_right`, `union_with`, `union_with_partial`, `try_union_with`, `try_union_with_partial`, `align_with`, `try_align_with`, `inner_join`, `left_join`, `full_join`, `intersection_by_key`, and `difference_by_key`, invoking callbacks in strictly ascending key order.
- `FrozenHashMap` (`std`) implements the full matching suite preserving `self`'s hashing policy `S` while accepting any `S2: BuildHasher` on `other`, always testing `!self.map.contains_key(rk)` so deleted collisions are never re-inserted from `other`.
- Consuming `into_*` methods require no `Clone` on keys or values. Fallible consuming methods (`into_try_union_with`, `into_try_union_with_partial`, `into_try_align_with`) run a two-phase borrow-then-commit plan (or drain-restore plan on `FrozenHashMap`), returning `Err(Rejected { input: (self, other), error })` with zero drops of input keys or values upon callback failure.
- No planner reassociates arbitrary resolvers and no `Associative` marker trait is introduced (`[MAP-LIFT]`).

## 3. Interval `align_with` Rename (`@spec:interval-map-align-with-rename`)

- `crates/frost-interval/src/kernel.rs` renames `RawMap::merge_with` to `pub(crate) fn lift_with` and adds `pub(crate) fn align_with` and `pub(crate) fn try_align_with` over `frost_core::map_view::Aligned<&T, &U>`.
- `crates/frost-interval/src/map.rs` removes `pub fn merge_with` and adds `pub fn align_with` and `pub fn try_align_with` in `impl<V: IntervalKey, T>` (no `Clone` or `Eq` bound on input payloads; `W: Eq` only for output coalescing), never invoking user callbacks on `(None, None)` gaps.
- `crates/frost-interval/src/region.rs` routes `ProductSet::combine` (and thus `ProductSet::complement`) through crate-private `lift_with` so unmapped `(None, None)` gaps continue synthesizing `Some(R::all())`, while `ProductSet::is_superset` uses `align_with`.
- `crates/frost-interval/fuzz/src/lib.rs`, `fuzz/README.md`, `docs/design/algebra/{maps,intervals,terminology,catalog.json}`, `docs/design/proposals/frozen-box.md`, and `CHANGELOG.md` are co-updated so `rg -n 'fn merge_with' crates/` exits `1`.

## 4. Verification Gates

- Unit tests in `crates/frost-core/src/map_view.rs` under `--no-default-features` and `--all-features`.
- Parameterized boundary contracts and `BTreeMap` truth-oracle parity in `crates/frost-stored/tests/contracts_map_algebra.rs` under `--no-default-features` and `--all-features`.
- Interval alignment and `ProductSet::complement` regressions in `crates/frost-interval/tests/align_with.rs`.
- Per-file LLVM coverage `>= 92%` lines/regions and `>= 88%` functions on every new library file.
- Normal benchmark `crates/frost-stored/benches/map_algebra.rs` (`harness = false`) with curated `bench-inventory.json`, `bench-tags.json`, and `catalog.json` (`0` scaffolds).
- `rg -n 'fn merge_with' crates/` returns exit `1`, plus `cargo clippy -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc`, `gmake fmt-check doc-links doc-check catalog`, and `openspec validate stored-map-algebra --strict --json`.
