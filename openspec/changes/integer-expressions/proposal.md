# Proposal: Borrowed Integer Set Expressions (`IntSetExpr`), Cardinality Bounds, and Cursor/Windowed Execution

## Why

`FrozenIntSet<K>` (`crates/frost-integer`, feature `int-set`) provides eager binary set operations (`union`, `intersection`, `difference`, `symmetric_difference`) that allocate and materialize intermediate sets for multi-way boolean queries, and `FrozenIntSet::union_len` / `symmetric_difference_len` panic when mathematical cardinality exceeds `u64::MAX` (`2^64`). In addition, `FrozenIntSet<K>` reconstructs logical `K: IntKey` values by value rather than borrowing `&K` references, so it cannot participate in reference-yielding `SetSource` views.

Applications performing multi-way integer intersections, unions, differences, symmetric differences, bounded-universe complements, range restrictions, top-`k` / offset-limit windowed pagination, or wide cardinality counts need a borrowed, composable expression layer that avoids intermediate result materialization while preserving Frost's safety, feature-additivity (`CR-DEP-1`), `no_std + alloc`, and `thumbv6m-none-eabi` portability contracts.

## What Changes

1. **Borrowed `IntSetExpr<'a, K>` and `IntSetCardinalityBounds` (`crates/frost-integer/src/expr/`):**
   - Implement `IntSetExpr<'a, K>`, `IntSetCardinalityBounds`, and `IntSetExprIter<'e, 'a, K>` under the existing `int-set` feature (zero new Cargo features, zero new crates, zero new workspace dependencies, `#![forbid(unsafe_code)]`), re-exported from `frost_integer::integer`.
   - Provide zero-allocation inline single-leaf and ranged-leaf views (`FrozenIntSet::view`, `From<&'a FrozenIntSet<K>>`, `IntSetExpr::empty`), compound `u32`-indexed acyclic arena composition (`and`, `or`, `and_not`, `xor`, `complement_in`, `within_range`), bounded safe normalization (`REWRITE-INT-*`, no CNF/DNF expansion), iterative evaluation, and iterative `Drop`.
2. **Crate-private target-selected leaf and cursor protocol (`DynLeaf` / `DynCursor`):**
   - Define crate-private object-safe `LeafSource<W>` and `LeafCursor<W>` traits with target-selected aliases (`DynLeaf<W>` = `dyn LeafSource<W> + Send + Sync` on `target_has_atomic = "ptr"`, `dyn LeafSource<W>` on `thumbv6m-none-eabi`; `DynCursor<'a, W>` = `dyn LeafCursor<W> + Send + 'a` vs `dyn LeafCursor<W> + 'a`), keeping `IntSetExpr` layout invariant across all Cargo feature combinations (`CR-DEP-1`) and preserving the Wave W3 attachment seam for `FrozenIntSetView`.
   - Implement zero-allocation seekable cursors (`SortedCursor` with galloping + binary search, `DenseCursor` with `O(1)` block jump and empty-word skipping, `ChunkedCursor` across `Array`/`Bitmap`/`Full`, and `RoaringCursor` over `advance_to`).
3. **Guaranteed `u128` cardinality bounds and cursor/windowed execution:**
   - Cache sound `u128` `[lower, upper]` bounds and encoded support envelopes per node (`0 <= lower <= actual <= upper <= U`, where `U` is `2^32` or `2^64`), supporting `O(1)` `cardinality_bounds()`, overflow-free `count_wide() -> u128`, checked `try_cardinality() -> Result<u64, IntSetError>`, short-circuiting `contains` / `is_empty` / `first`, `iter` / `iter_range` / `iter_window` / `iter_range_window`, and policy-checked encoded `materialize(policy)`.
   - Combine specialized fast paths (skewed `ProbeAll`, seekable `LeapfrogAll`, candidate-cover linear/heap frontiers, native two-leaf counts, and `2^16`-windowed 64-bit word-parallel evaluation over occupied prefixes) behind exact `BTreeSet` differential equivalence.
4. **Parameterized contracts, differential tests, and normal benchmark:**
   - Add `crates/frost-integer/tests/contracts_int_expr.rs` covering boundary shapes, mixed backends, restricted codecs, stack safety, thread safety, window/range slicing, bounds soundness, and `proptest` arbitrary trees.
   - Add `crates/frost-integer/benches/integer_expr.rs` (`harness = false`) comparing fused `IntSetExpr` count/first/window/range/materialize execution against eager `FrozenIntSet` intermediates and `std::collections::BTreeSet`, registered with curated `catalog.json`, `bench-inventory.json`, and `bench-tags.json` (`0` scaffolds).

## Capabilities

### New Capabilities
- `integer-expressions`: Borrowed composable integer set expressions (`IntSetExpr`), sound `u128` cardinality bounds (`IntSetCardinalityBounds`), target-selected `DynLeaf`/`DynCursor` leaf protocol, and cursor/windowed execution under `frost-integer`'s `int-set` feature (`ADR-0023`).

### Modified Capabilities
- None (adds an additive borrowed expression module under the existing `int-set` feature without altering any existing `FrozenIntSet` representation, trait bound, or eager API).

## Impact

- **Workspace & Safety:** Zero new library crates, zero new Cargo features, zero new dependencies, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc`, and `thumbv6m-none-eabi` compatible without manual `Send`/`Sync`.
- **Trait Firewalls:** Implements `ElementType`, `SetContains<K>`, and `ValueElements` only; explicitly withholds `SnapshotValue`, `SetSource`, `Elements`, `SetGet`, `Len`, `Cardinality` (`u64`), `Eq`, and `Hash`.
- **ADR Decision:** Governed by [ADR-0023](../../../docs/design/adr/0023-integer-expression-arena-and-private-leaf-protocol.md) and [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), implementing [docs/design/proposals/integer-views.md](../../../docs/design/proposals/integer-views.md).
