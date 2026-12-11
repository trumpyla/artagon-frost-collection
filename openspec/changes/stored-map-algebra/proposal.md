# Proposal: Borrowed Map Views, Stored Map Algebra, and `FrozenIntervalMap::align_with` Rename

## Why

Prior to Wave W2, Frost's stored map families (`FrozenOrderedMap`, `FrozenHashMap`) lacked algebraic merge, alignment, join, and key-restriction combinators, and callers could not perform zero-allocation borrowed joins across heterogeneous map types (including value-decoding engines such as `FrozenIntervalMap`). Meanwhile, `FrozenIntervalMap::merge_with` exposed `(Option<&T>, Option<&U>) -> Option<W>` (including both-absent gaps), colliding with the distinct collision-only vs three-way alignment vocabulary defined in `docs/design/algebra/maps.md`.

## What Changes

1. **Core-only borrowed map views and `Aligned<L, R>` (`crates/frost-core/src/map_view.rs`):**
   - Add shared `Aligned<L, R> { Left(L), Right(R), Both(L, R) }`, open semantic opt-in `MapSource: MapTypes`, `map_view`, `MapView`, and fused lazy iterators (`MapEntries`, `InnerJoin`, `LeftJoin`, `FullJoin`, `KeyIntersection`, `KeyDifference`, `AlignWith`, `TryAlignWith`) under `#![no_std]` zero-`alloc`.
   - Implement `ValueRef<Q>` for `BTreeMap` and `HashMap` in `crates/frost-core/src/backends/` so standard and frozen standard maps participate directly in `ValueRef`-bounded probe operations alongside `FrozenIntervalMap`.
2. **Stored map algebra (`crates/frost-stored/src/map_algebra.rs`):**
   - Implement `MapSource` for `FrozenOrderedMap`, `MutableOrderedMap`, `AdaptiveOrderedMap`, and (`std`) `FrozenHashMap`, `MutableHashMap`, `AdaptiveFrozenHashMap`, `AdaptiveHashMap`.
   - Add inherent borrowed combinators (`view`, `merge_left`, `merge_right`, `union_with`, `union_with_partial`, `try_union_with`, `try_union_with_partial`, `align_with`, `try_align_with`, `inner_join`, `left_join`, `full_join`, `intersection_by_key`, `difference_by_key`) and zero-`Clone` consuming variants (`into_union_with`, `into_try_union_with`, `into_try_union_with_partial`, `into_align_with`, `into_try_align_with`, `into_inner_join`, `into_left_join`, `into_full_join`) across `FrozenOrderedMap` (`alloc`) and `FrozenHashMap` (`std`), with `[MAP-REP]` left-key representative retention and two-phase zero-drop recovery on fallible consuming operations.
3. **`M2` Breaking Rename (`FrozenIntervalMap::merge_with -> align_with`):**
   - Rename public `FrozenIntervalMap::merge_with` to `align_with` taking `Aligned<&T, &U> -> Option<W>` (plus `try_align_with`), lifting unnecessary `Clone + Eq` input payload bounds and never invoking callbacks on `(None, None)` gaps.
   - Keep crate-private `pub(crate) fn lift_with` (`RawMap::lift_with`) inside `crates/frost-interval` so `ProductSet::complement` retains exact `(None, None) -> Some(R::all())` synthesis.
   - Update all internal callers, fuzz harnesses, docs, algebra catalog, and `CHANGELOG.md` so `rg -n 'fn merge_with' crates/` exits `1`.
4. **Parameterized contracts and normal benchmarks:**
   - Add `crates/frost-stored/tests/contracts_map_algebra.rs`, `crates/frost-interval/tests/align_with.rs`, and `crates/frost-stored/benches/map_algebra.rs` (`harness = false`) with curated `bench-inventory.json`, `bench-tags.json`, and `catalog.json` (`0` scaffolds).

## Capabilities

### New Capabilities
- `borrowed-map-views`: Core-only (`#![no_std]`, zero `alloc`) `Aligned<L, R>`, `MapSource`, `MapView`, and fused lazy joins/restrictions with `ValueRef` probe minimalism and `[MAP-REP]` representative retention.
- `stored-map-algebra`: Stored `FrozenOrderedMap` (`alloc`) and `FrozenHashMap` (`std`) borrowed and consuming merge, alignment, partial/fallible resolution, joins, and key restrictions with `[MAP-LIFT]`, `[MAP-REP]`, and `!Clone` zero-drop recovery.
- `interval-map-align-with-rename`: Breaking rename (`ADR-0008` / `ADR-0027` / `M2`) replacing `FrozenIntervalMap::merge_with` with `align_with` and `try_align_with` over `Aligned<&T, &U>` while retaining crate-private `lift_with` for `ProductSet::complement`.

### Modified Capabilities
- None (no new crates, no new features, no changes to the 22-trait workspace seal inventory, and existing `Stored`/`Encoded`/`Intervals` GAT join controls remain unchanged).

## Impact

- **Workspace & Safety:** Zero new crates, zero new dependencies, zero new features, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc` and `thumbv6m` compatible, and zero growth of the 22-trait cross-crate seal inventory.
- **Breaking Change (`ADR-0008`):** `FrozenIntervalMap::merge_with` is removed in favor of `FrozenIntervalMap::align_with` over `Aligned<&T, &U>`; documented in `ADR-0027`, `CHANGELOG.md`, rustdoc, and algebra specifications.
- **Facade Re-exports:** `frost-core::map_view` items are ready for explicit `frost::map` re-export in `crates/frost-collections/src/lib.rs` with zero prelude churn.
