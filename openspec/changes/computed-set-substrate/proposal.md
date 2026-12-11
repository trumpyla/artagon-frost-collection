# Proposal: Computed-Set Execution Substrate, Delta Overlays, and Audited Set Rewrites

## Why

Frost Wave W2 Sub-Wave 1 delivered borrowed set views (`SetView`, `SetSource`), runtime arena expressions (`PreparedSetExpr`), consuming stored set algebra, borrowed sequence views (`SeqView`), bag-fiber multimaps, and terminating relation closures, while leaving the computed-set execution substrate specified in [algebra/execution-and-computed-sets.md](../../../docs/design/algebra/execution-and-computed-sets.md), [algebra/rewrite-contracts.md](../../../docs/design/algebra/rewrite-contracts.md), and [ADR-0026](../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md) pending for Wave W2 Sub-Wave 2 (`frost-6am.3`).

Closing this gap delivers three pure, domain-neutral algebraic capabilities strictly inside the [ADR-0014](../../../docs/design/adr/0014-interval-package-and-project-direction.md) library boundary (excluding authorization engines, policy/caveat languages, continuation token signing/expiry, async streams, external caches, and I/O):

1. **Three-valued knowledge, structural facts, and context-bound results (`[KNOW-BOUNDS]`, `[CTX-KEY]`):** Strong Kleene `Knowledge::{Member, Possible, NonMember}`, proven `SetFacts` (cardinality bounds, emptiness, ascending order) and `PairRelation` (`Unknown`, `Disjoint`, `Subset`, `Superset`, `Equal`), `KnownSetView<L, U>` supporting exact annotated views, checked finite `[L, U]` views (`try_new_checked` / `try_from_sets`), explicit opaque-source bounds, and `Unbounded` views, plus `Completeness` and `ContextBound<C, T>` enforcing context equality before any combinator executes.
2. **Strictly ordered base-plus-delta overlays (`[DELTA-REPLAY]`):** `SetEvent<K>`, `DeltaError`, and `DeltaOverlay<'a, B, K>` over borrowed bases with contiguous sequence-number verification (`b + 1, b + 2, ...`), `O(log D + base)` point reads, exact `O(1)` cardinality, zero-allocation ascending merge-join iteration (double-ended and fused), unordered hash-base iteration, zero-copy overlay stacking (`try_overlay`), and ordered/owned compaction at any cut watermark.
3. **Audited `REWRITE-*` set-expression simplification (`[SET-REP]`):** A closed static list of `20` audited `REWRITE-SET-*` contracts (`REWRITE_CONTRACTS`, `RewriteRule`, `ObservationProfile`), zero-allocation `SimplifiedView` combinators, and iterative `ComputedPlanBuilder` / `ComputedSetPlan` simplification with automatic O(1) ordered-endpoint disjointness proving, `RewriteReceipt` audit trails, and strict preservation of `[SET-REP]` left-biased representatives under `ObservationProfile::RepresentativePreserving`.

## What Changes

1. **Computed-set substrate (`crates/frost-core/src/computed.rs` + `crates/frost-stored/src/computed/`):** Add pure-`core` `crates/frost-core/src/computed.rs` (`Knowledge`, `SetFacts`, `PairRelation`, `KnownSetView`, `ContextBound`, `Completeness`) alongside `alloc`-gated `crates/frost-stored/src/computed/{mod.rs,overlay.rs,rewrite.rs}` (`#![no_std]`, `#![forbid(unsafe_code)]`, `thumbv6m`-safe, zero new dependencies, zero new workspace seals, and zero `SnapshotValue` impls on borrowed views/plans), re-exported unconditionally at `frost::computed` (with `alloc` gating only overlays and rewrite plans).
2. **Parameterized contract and truth-oracle suite (`crates/frost-stored/tests/contracts_computed_sets.rs`):** Add `9` curated test suites (`T-CONTRACTS_COMPUTED_SETS-001`..`009`) covering exhaustive 3VL truth tables and `27 x 27` `[KNOW-BOUNDS]` interval checks, O(1) short-circuit probe counts, `[CTX-KEY]` mismatch guards, boundary sizes `{0, 1, 2, 3, 17}` and exhaustive 4-event `[DELTA-REPLAY]` compaction cuts, non-`Clone` drop conservation, every single one of the `20` `REWRITE-SET-*` rules before/after optimization against `BTreeSet` and unoptimized baselines, `[SET-REP]` negative counterexamples, and deep (`>32`) iterative stack safety.
3. **Normal benchmark and curated metadata (`crates/frost-stored/benches/computed_sets.rs`):** Add `44` curated benchmark cases (`B-COMPUTED_SETS-001`) comparing `DeltaOverlay` apply/lookup/iter/stacked/compact and `KnownSetView` / `ComputedSetPlan` rewrite short-circuits against full `FrozenOrderedSet` clones, unoptimized views/plans, and `BTreeSet` controls, registered in `crates/frost-stored/Cargo.toml`, `catalog.json`, `bench-inventory.json`, and `bench-tags.json`.

## Capabilities

### New Capabilities

- `computed-set-substrate`: Three-valued membership (`Knowledge`), proven structural/relational facts (`SetFacts`, `PairRelation`), `KnownSetView` (exact, checked bounded, opaque bounded, and unbounded modes), and `[CTX-KEY]` `ContextBound`/`Completeness` under strict `ADR-0014` library scope.
- `delta-overlay-replay`: Strictly contiguous `[DELTA-REPLAY]` base-plus-delta overlays (`DeltaOverlay`, `SetEvent`, `DeltaError`) with last-event-wins replay, O(1) exact cardinality, double-ended ascending merge-join traversal, zero-copy overlay stacking, and ordered/owned compaction.
- `set-rewrite-contracts`: Closed audited `REWRITE-SET-*` simplification rules (`REWRITE_CONTRACTS`, `RewriteRule`, `ObservationProfile`, `SimplifiedView`, `ComputedPlanBuilder`, `ComputedSetPlan`, `RewriteReceipt`) preserving `[SET-REP]` representatives under `RepresentativePreserving` and documenting membership-only opt-in rewrites.

### Modified Capabilities

- None (all three capabilities are `ADDED` inside `#![forbid(unsafe_code)]` `crates/frost-stored` with zero new workspace crates, zero new Cargo features, zero new dependencies, and zero additions to the `22`-trait workspace seal inventory).

## Impact

- **Workspace & Safety:** Zero new crates, zero new dependencies, `#![forbid(unsafe_code)]` and `#![no_std]` + `alloc` preserved (`std` gates only the `FrozenHashSet` convenience constructor), zero atomics (`thumbv6m`-safe), and borrowed views/overlays/plans never implement `SnapshotValue`.
- **Facade Wiring:** Exact explicit `pub use` export list for `frost::computed` reported for Wave W2 integration without modifying `crates/frost-collections/src/lib.rs` in this slice.
- **ADR Governance:** Governed by [ADR-0014](../../../docs/design/adr/0014-interval-package-and-project-direction.md), [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), and [ADR-0026](../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md).
