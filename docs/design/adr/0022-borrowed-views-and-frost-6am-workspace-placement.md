---
id: FROST-DOC-ADR-0022
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# ADR-0022: Borrowed views and post-E4 workspace placement

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#borrowed-views-and-post-e4-workspace-placement-2026-12-09).

Authorizes Wave W2 placement for the post-`E4` algebra backlog (`frost-6am.1`
through `frost-6am.6`) with zero new workspace crates, places core-only borrowed
view modules (`SetView`, `SeqView`, `MapView`, and `computed`) in
`crates/frost-core`, preserves the `22`-trait cross-crate seal inventory while
approving named crate-local node seals, and defers `PreparedSetExpr` and
consuming set algebra out of Wave W2. Workspace layout follows
[CRATES.md](../../../CRATES.md) and
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Context

- `[verified]` [ADR-0017](0017-pre-e2-proposal-scope-and-gat-map-join.md)
  deferred [set-algebra.md](../proposals/set-algebra.md),
  [integer-views.md](../proposals/integer-views.md), and the broader
  [algebra/maps.md](../algebra/maps.md) combinators to the post-`E4` backlog
  epic (`frost-6am`), alongside
  [persistent-integer-storage.md](../proposals/persistent-integer-storage.md),
  [algebra/sequences.md](../algebra/sequences.md),
  [algebra/multimaps.md](../algebra/multimaps.md), and
  [algebra/execution-and-computed-sets.md](../algebra/execution-and-computed-sets.md).
- `[verified]` [ADR-0020](0020-exotic-frozen-structures-activation.md) `D5-5`
  fixes the cross-crate `frost_core::__private::sealed` workspace-convention
  seal inventory at `22` traits and requires explicit approval for any seal
  addition.
- `[verified]` `FrozenIntMap` (`Encoded`) and `FrozenIntervalMap` (`Intervals`)
  reconstruct keys by value rather than yielding borrowed `(&K, &V)` entry
  references. Requiring `Entries` and `LookupRef` uniformly across all map
  engines would block `MapView` composition on those engines.
- `[proposed]` Wave W2 begins only after Wave W1 freezes a clean measured
  coverage receipt (`>= 90.5%` lines, `>= 90.5%` regions, `>= 85.5%` functions),
  `T45` (`frost-kbx.5`) closes, and a small non-breaking pre-W2 Seam Commit `S0`
  hoists `Shared` (`crates/frost-integer/src/shared.rs`) and chunk layout
  constants (`crates/frost-integer/src/layout.rs`).

## Decision

1. **Zero new crates for `frost-6am.1`–`.6`:**
   - `crates/frost-core` owns four new generic modules: `src/set/`
     (`SetView`/`SetSource`), `src/seq/` (`SeqView`/`SeqSource`), `src/map/`
     (`MapView`/`Aligned`), and `src/computed/` (core-only `Knowledge`,
     `KnownSetView`, `ContextBound`; `alloc`-gated `DeltaOverlay`).
   - `crates/frost-stored` owns concrete stored families and materializing
     algebra: `src/family/set_source.rs`, `src/family/multimap/{bag,closure}.rs`,
     and `src/family/map_algebra.rs`.
   - `crates/frost-adapters` owns `src/set_source.rs` for applicable adapter
     types under their existing feature gates.
   - `crates/frost-integer` owns `IntSetExpr` (`ADR-0023`) and prototype
     `PersistentIntSet` (`ADR-0024`).
   - Zero new edges are added to the `Layout F1a` dependency DAG; independent
     `int-set`, `succinct`, `interval`, `lpm`, `prefix`, `mphf`, and `filter`
     builds remain isolated from `frost-stored` and `frost-buf`.
2. **Facade modules and zero prelude churn:**
   - `frost-collections` exposes explicit non-glob modules `frost::set`,
     `frost::seq`, `frost::map`, and `frost::computed` (with `DeltaOverlay`
     types re-exported under `alloc`).
   - No items are added to `frost::prelude` in Wave W2.
3. **Borrowed view contracts (`SetView`, `SeqView`, `MapView`):**
   - `SetSource: ElementType` and `SeqSource: Elements` are safe, open traits
     (incorrect external implementations may produce wrong logical results but
     never undefined behavior). Integer families (`FrozenIntSet`, `IntSetExpr`,
     `FrozenIntSetView`), lending `Fst` streams, live concurrent sets, and
     duplicate-bearing sequences do not implement `SetSource`.
   - Binary `SetView` combinators (`Union`, `Intersection`, `Difference`,
     `SymmetricDifference`) state per-node common-item and `SetContains` bounds
     explicitly on bound-bearing operations (`iter`, `contains`, `is_empty`,
     `try_count`, `is_subset`, `is_disjoint`), preserving left-representative
     retention (`[SET-REP]`) without hash tables, sorting, or cloning.
     Compile-fail probes verify rejection of mixed-item views and
     `Elements`-only leaves at bound-bearing calls.
   - `MapView` uses `ValueRef` for probe-side bounds where applicable, drops
     unattainable `Entries`/`LookupRef` requirements on `FrozenIntMap` and
     `FrozenIntervalMap`, keeps `full_join` restricted to two `Entries` sides,
     and preserves existing `Stored`, `Encoded`, and `Intervals` GAT join
     controls with their native traits.
   - Borrowed views (`SetView`, `SeqView`, `MapView`, `KnownSetView`,
     `DeltaOverlay`) never implement `SnapshotValue`.
4. **Seal inventory and Wave W2 exclusions:**
   - The `22`-trait cross-crate workspace-convention seal inventory in
     `frost_core::__private::sealed` (`ADR-0015`, `ADR-0020 D5-5`) remains
     unchanged at `22`.
   - Crate-local private supertrait seals for expression node protocols inside
     `frost-core` (`set::node::private::Sealed`, `seq::node::private::Sealed`,
     `map::node::private::Sealed`) are explicitly approved by name; they are
     unreachable outside `frost-core` and require no cross-crate grant.
   - `PreparedSetExpr` (runtime erased set arena) and consuming set algebra
     (`into_union`, `into_intersection`) are deferred out of Wave W2.

- **Scope:** `frost-core`, `frost-stored`, `frost-adapters`, `frost-integer`,
  and `frost-collections` facade wiring in Wave W2; companion Wave W2 decisions
  live in [ADR-0023](0023-integer-expression-arena-and-private-leaf-protocol.md)
  through [ADR-0027](0027-stored-map-algebra-and-interval-align-with-rename.md).
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]` on
  every touched crate; all `unsafe` stays inside `crates/frost-buf/src/buf.rs`),
  additive features (`CR-DEP-1`), and preservation of all existing concrete
  family contracts.
- **Supersession:** Moves [set-algebra.md](../proposals/set-algebra.md) and
  [algebra/sequences.md](../algebra/sequences.md) from deferred status in
  [ADR-0017](0017-pre-e2-proposal-scope-and-gat-map-join.md) into authorized
  Wave W2 scope upon entry-gate satisfaction; supersedes no active `E0`–`E6`
  contract.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Add a Tier 1.5 `frost-algebra` crate | Place view algebras in a new intermediate crate | Either drags `frost-stored` and `frost-buf` into isolated `int-set`/`interval` builds or introduces a new dependency tier with zero functional benefit over `frost-core` |
| Require `Entries + LookupRef` on all `MapView` leaves | Enforce uniform reference-yielding entry bounds across every map engine | Unattainable on `FrozenIntMap` and `FrozenIntervalMap`, which decode keys by value |
| Ship `PreparedSetExpr` and consuming set algebra in Wave W2 | Include erased runtime arenas and move-based set operations together with borrowed views | Adds drop-count, partial-iteration, and panic-safety surface without workload evidence; better staged after borrowed views stabilize |

## Consequences and verification

- **Compile-time check:** Because `frost-core` gains four generic modules, Wave
  W2 records bare-facade (`--no-default-features`) `cargo build --timings`
  before and after landing to verify compile-time impact objectively.
- **Co-updates required in Wave W2:** `openspec/changes/extend-borrowed-views/`
  (planned), `docs/design/algebra/{sets,sequences,maps,catalog.json}`, rustdoc,
  `CHANGELOG.md`, `verification/metadata/` catalogs (preserving all existing
  IDs), and normal `harness = false` benchmarks (`set_views.rs`, `seq_views.rs`)
  with curated `bench-inventory.json` entries.
- **Verification gates:** `make check`, `make profiles`, `make features`,
  `make feature-forwarding`, `make feature-isolation`, `make embedded`,
  `make compile-fail-check`, `make catalog`, `make catalog-inventory`, and
  per-file `>= 90.5%` lines / `>= 90.5%` regions / `>= 85.5%` functions
  coverage on every new library file.
