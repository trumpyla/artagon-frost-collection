# Proposal: Borrowed Set Views, Prepared Set Expressions, and Consuming Set Algebra

## Why

Frost's ordinary frozen set families (`FrozenOrderedSet`, `FrozenHashSet`) already expose direct binary algebra methods, but callers cannot compose multi-step lazy expressions across heterogeneous set types (`FrozenOrderedSet`, `MutableOrderedSet`, `BTreeSet`, `Frozen<BTreeSet>`, `FrozenHashSet`, `MutableHashSet`, `HashSet`, or custom `no_std` sets) without allocating intermediate collections or cloning elements. Similarly, dynamically shaped query plans need a bounded, non-recursive runtime arena, and callers holding owned sets need consuming operations (`into_union`, `into_intersection`, `into_difference`, `into_symmetric_difference`) that move surviving elements without requiring `T: Clone`.

## What Changes

1. **Core-only borrowed set views (`crates/frost-core/src/set_view.rs`):**
   - Add the safe, open [`SetSource`] semantic opt-in (`SetSource: ElementType`) and implement it for `Frozen<B: SetSource>`, `BTreeSet<T>` (`alloc`), and `HashSet<T, S>` (`std`).
   - Add `view`, `SetView`, `Leaf`, `Union`, `Intersection`, `Difference`, `SymmetricDifference`, `SetViewIter`, `CountBounds`, and `CountOverflow` with `#![no_std]` zero-`alloc` core-only availability and crate-local node sealing (keeping the 22-trait cross-crate seal inventory unchanged).
   - Enforce per-node common-item and operation-minimum capability bounds (`Elements`, `SetContains<Q>`) on bound-bearing terminals (`contains`, `iter`, `is_empty`, `try_count`, `try_count_usize`, `bounds`, `is_subset`, `is_superset`, `is_disjoint`) with exact `[SET-REP]` representative retention.
2. **Runtime arena expressions (`crates/frost-core/src/set_view.rs`, `alloc`):**
   - Add `PreparedSetExpr<'a, T, Q>`, `PreparedSetExprBuilder`, `PreparedSetExprIter`, `PreparedExprLimits`, `PreparedExprError`, `NodeId`, and `SetView::try_prepare`.
   - Evaluate membership, bounds, traversal, and drop iteratively with zero recursion, reused per-iterator scratch buffers, explicit node/leaf caps, and exact `[SET-REP]` provenance.
3. **Stored bindings and consuming set algebra (`crates/frost-stored/src/set_view.rs`):**
   - Implement `SetSource` for `FrozenOrderedSet`, `MutableOrderedSet`, `FrozenHashSet`, and `MutableHashSet`, and re-export the core `set_view` vocabulary.
   - Add zero-`Clone` consuming set algebra (`into_union`, `into_intersection`, `into_difference`, `into_symmetric_difference`) on `FrozenOrderedSet`, `MutableOrderedSet`, `FrozenHashSet`, and `MutableHashSet`, plus lazy consuming iterators (`into_*_iter`) on `FrozenOrderedSet`, preserving `[SET-REP]`, hashing policies, exact drop counts, unwind safety, and zero-copy fast paths where applicable.
4. **Parameterized contracts and normal benchmarks:**
   - Add `crates/frost-stored/tests/contracts_set_views.rs` exercising `0/1/2/3/17` boundaries, duplicates, misses, `[SET-REP]` provenance counterexamples, non-`Clone` 0-drop and unwind checks, and `BTreeSet` truth-oracle differential parity.
   - Add `crates/frost-stored/benches/set_views.rs` (`harness = false`) comparing borrowed `SetView`, `PreparedSetExpr`, and consuming `into_*` against `std::collections::BTreeSet`, with curated `bench-inventory.json`, `bench-tags.json`, and `catalog.json` entries.

## Capabilities

### New Capabilities
- `borrowed-set-views`: Core-only (`no_std`, zero `alloc`) `SetSource`, `SetView`, fused lazy traversal, wide checked counts, sound `CountBounds`, and `[SET-REP]` representative retention across compatible set sources.
- `prepared-set-expressions`: Bounded `alloc` runtime arena (`PreparedSetExpr` and `PreparedSetExprBuilder`) with fixed query domain `Q: ?Sized`, iterative stack-safe evaluation and drop, reused scratch buffers, and `SetView::try_prepare` lowering.
- `consuming-set-algebra`: Zero-`Clone` owned set algebra (`into_union`, `into_intersection`, `into_difference`, `into_symmetric_difference`, and `FrozenOrderedSet::into_*_iter`) with `[SET-REP]` representative retention, preserved hashers, exact drop counts, unwind safety, and zero-copy fast paths.

### Modified Capabilities
- None (all three capabilities are `ADDED` without changing existing `FrozenOrderedSet`/`FrozenHashSet` borrowed method contracts or adding new crates or features).

## Impact

- **Workspace & Safety:** Zero new crates, zero new workspace features, zero new dependencies, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc` and `thumbv6m` compatible, and the 22-trait workspace seal inventory remains unchanged.
- **Snapshot Boundary:** `SetView` and `PreparedSetExpr` never implement `SnapshotValue` or `SetSource`.
- **Facade Re-exports:** `crates/frost-collections` integration re-exports `frost_core::set_view` items under `frost::set` without adding items to `frost::prelude`.
- **Design Records:** Governed by [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md) and [set-algebra.md](../../../docs/design/proposals/set-algebra.md) (extending `ADR-0022` to include `PreparedSetExpr` and consuming set algebra in Wave W2).
