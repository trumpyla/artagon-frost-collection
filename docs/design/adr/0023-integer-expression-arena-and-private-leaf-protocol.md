---
id: FROST-DOC-ADR-0023
kind: adr
status: active
owner_crate: frost-integer
superseded_by: null
updated: 2026-12-09
---

# ADR-0023: Integer expression arena and private leaf protocol

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#integer-expression-arena-and-private-leaf-protocol-2026-12-09).

Authorizes `IntSetExpr<'a, K>`, `IntSetCardinalityBounds`, `count_wide`, and
cursor-driven candidate-cover execution inside `crates/frost-integer` under the
existing `int-set` feature, joined to future integer storage views through a
crate-private target-selected `DynLeaf`/`DynCursor` object protocol. Workspace
layout follows [CRATES.md](../../../CRATES.md) and
[ADR-0022](0022-borrowed-views-and-frost-6am-workspace-placement.md).

## Context

- `[verified]` [ADR-0017](0017-pre-e2-proposal-scope-and-gat-map-join.md)
  deferred [integer-views.md](../proposals/integer-views.md) (`frost-6am.5`) to
  the post-`E4` backlog so `E3` remained focused on ranked `Encoded` structures.
- `[verified]` `FrozenIntSet<K>` reconstructs keys by value (`K: IntKey`) rather
  than storing borrowed `&K` references, so it cannot implement `SetSource`.
  Existing eager binary set methods allocate intermediate sets for multi-way
  queries, and `FrozenIntSet::union_len` panics on `u64` cardinality overflow.
- `[verified]` Under `CR-DEP-1`, Cargo features must never add `#[cfg]`-gated
  enum variants to an existing type. A closed leaf enum inside `IntSetExpr`
  would violate `CR-DEP-1` once optional families (`persistent-int-set`, `flat`)
  attach as leaves.
- `[verified]` `thumbv6m-none-eabi` has zero pointer-width atomics
  (`target_has_atomic = "ptr"` is absent), so unconditional `Send + Sync` bounds
  on dynamic trait objects would fail to compile for `Rc`-backed leaves on
  Cortex-M0.

## Decision

1. **Placement and feature gating:**
   - Implement `IntSetExpr<'a, K>`, `IntSetCardinalityBounds`, and
     `IntSetExprIter<'_, 'a, K>` in `crates/frost-integer/src/integer/expr/`
     (with storage cursors in `src/integer/storage/cursor.rs`) under the
     existing `int-set` feature. No new Cargo feature is introduced.
   - Re-export explicitly from `frost::integer` in `frost-collections`.
2. **Crate-private leaf protocol and `thumbv6m` portability:**
   - Define crate-private object-safe `LeafSource<W>` (`contains_word`,
     `cardinality`, `word_bounds`, `cursor`) and `LeafCursor<W>` (`seek_ge`,
     `advance`) traits inside `frost-integer`.
   - Select dynamic trait-object bounds by target atomics (`#[cfg(target_has_atomic = "ptr")]`),
     never by Cargo feature:
     - `DynLeaf<W>` = `dyn LeafSource<W> + Send + Sync` on pointer-atomic
       targets, `dyn LeafSource<W>` on non-atomic targets (`thumbv6m-none-eabi`).
     - `DynCursor<'a, W>` = `dyn LeafCursor<W> + Send + 'a` on pointer-atomic
       targets, `dyn LeafCursor<W> + 'a` on non-atomic targets.
   - Keep `IntSetExpr` layout invariant across all Cargo feature combinations
     (`CR-DEP-1`); optional families attach solely by implementing `LeafSource`
     and providing reference-only `From` conversions.
3. **Reference-only conversions and Wave W3 flat seam:**
   - Provide reference-only `From<&'a FrozenIntSet<K>> for IntSetExpr<'a, K>`
     and `FrozenIntSet::view(&self) -> IntSetExpr<'_, K>`.
   - Reserve the Wave W3 bridge in `crates/frost-integer/src/flat/expr_leaf.rs`
     under `all(feature = "flat", feature = "int-set")`:
     `From<&'v FrozenIntSetView<'b, K>> for IntSetExpr<'v, K> where 'b: 'v`
     ([ADR-0028](0028-integer-roadmap-flat-fence-and-dictionary-families.md)).
4. **Arena semantics, bounds, and trait firewalls:**
   - Private `u32`-indexed acyclic arena (`Empty`, `Leaf`, `All`, `Any`,
     `Difference`, `Parity`) with iterative evaluation, normalization, and
     `Drop` so deep expressions never overflow the stack.
   - Bounded normalization flattens adjacent compatible `All`/`Any` groups,
     rewrites `(A - B) - C` to `A - (B | C)`, and cancels adjacent parity pairs,
     citing `REWRITE-*` IDs in `docs/design/algebra/catalog.json` (no CNF/DNF
     expansion).
   - `cardinality_bounds()` computes exact `u128` `[lower, upper]` bounds in
     `O(1)` at the root; `count_wide() -> u128` never overflows;
     `try_cardinality() -> Result<u64, IntSetError>` returns
     `IntSetError::CardinalityOverflow` only when the actual count exceeds
     `u64::MAX`.
   - Implements `ElementType`, `SetContains<K>`, and `ValueElements` only.
     Explicitly withholds `SetSource`, `Elements`, `SetGet`, `Len`,
     `Cardinality` (`u64`), `Eq`, `Hash`, and `SnapshotValue`.

- **Scope:** `crates/frost-integer` (`int-set`) and `frost-collections`
  `frost::integer` re-exports in Wave W2.
- **Safety and semantics:** Zero `unsafe` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `22`-trait seal inventory unchanged.
- **Supersession:** Moves [integer-views.md](../proposals/integer-views.md)
  from deferred status in
  [ADR-0017](0017-pre-e2-proposal-scope-and-gat-map-join.md) into authorized
  Wave W2 scope after Wave W1 coverage lock and `T45` closure.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Closed `#[cfg]`-gated leaf enum | Add `Persistent` and `Flat` variants gated by Cargo features | Mutates `IntSetExpr` layout under feature unification, violating `CR-DEP-1` |
| Unconditional `+ Send + Sync` on `dyn LeafSource` | Require thread-safe dynamic leaves on every target | Breaks `Rc`-backed leaves on `thumbv6m-none-eabi` where pointer atomics do not exist |
| By-value `From<FrozenIntSetView>` | Take the `Copy` view by value into `IntSetExpr` | Prevents uniform `&'v dyn LeafSource` borrowing across owned sets and borrowed views without extra heap allocations |

## Consequences and verification

- **Consequences:** Enables zero-materialization multi-way integer boolean
  queries, wide `u128` counts, and a clean Wave W3 attachment point for
  `FrozenIntSetView` while keeping `IntSetExpr` `Send + Sync` on host targets
  and buildable on `thumbv6m-none-eabi`.
- **Co-updates required in Wave W2:** `openspec/changes/integer-expressions/`
  (planned), `docs/design/proposals/integer-views.md`,
  `docs/design/algebra/catalog.json` (`REWRITE-*`), rustdoc, `CHANGELOG.md`,
  normal `harness = false` benchmark (`integer_expressions.rs` vs materialized
  `FrozenIntSet` and `BTreeSet`), and `verification/metadata/` catalogs.
- **Verification gates:** `make check`, `make embedded` (`thumbv6m-none-eabi`
  and `thumbv7em-none-eabihf`), positive `Send + Sync` host compile probe,
  negative compile-fail probes (`!SnapshotValue`, `!SetSource`),
  `make catalog`, `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5`
  coverage.
