## Purpose

Define the pure, domain-neutral computed-set knowledge primitives (`Knowledge`, `SetFacts`, `PairRelation`, `KnownSetView`, `EmptySet`, `ExactUpper`, `Unbounded`, `Completeness`, `ContextBound`) in `crates/frost-core/src/computed.rs` (re-exported via `frost_stored::computed` and unconditionally at `frost::computed`) under [ADR-0014](../../../../../docs/design/adr/0014-interval-package-and-project-direction.md), [ADR-0022](../../../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), and [ADR-0026](../../../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md).

## ADDED Requirements

### Requirement: Three-valued membership and bounded knowledge views satisfy `[KNOW-BOUNDS]` without false certainty
`Knowledge` SHALL provide strong Kleene connectives (`not`, `or`, `and`, `and_not`, `xor`) over `{Member, Possible, NonMember}`. `KnownSetView<L, SetView<U>>` SHALL enforce `L ⊆ U` via checked constructors (`try_new_checked`, `try_from_sets`) alongside `from_opaque_bounds` and `Unbounded`. Subtracting `Unbounded` SHALL yield an empty definite lower bound, and `KnownSetView` SHALL never implement `SnapshotValue`.

#### Scenario: Exhaustive `[KNOW-BOUNDS]` interval transfer agrees with every realization and strong Kleene connectives
- GIVEN all `27` valid intervals `L ⊆ U` over a 3-element universe `{0, 1, 2}` plus invalid pairs `L ⊈ U` and membership-only opaque/unbounded views
- WHEN callers validate bounds via `try_new_checked` and `try_from_sets`, combine all `729` pairs with `union`, `intersection`, `difference`, and `symmetric_difference`, and subtract an `Unbounded` view
- THEN invalid pairs fail with `InvalidKnowledgeBounds::LowerNotSubsetOfUpper`, every valid combination's `classify` matches strong Kleene `Knowledge` pointwise and brackets every concrete realization, and subtracting an `Unbounded` view emits zero definite members

### Requirement: Exact `KnownSetView` propagates sound structural facts and relation short-circuits while preserving `[SET-REP]`
`SetFacts` and `PairRelation` SHALL track sound cardinality bounds, emptiness, ascending order, and pairwise disjointness/containment across set operations. `KnownSetView<L, ExactUpper>` SHALL short-circuit `contains`, `classify`, `is_empty`, `try_count`, `iter`, `is_subset_with_relation`, and `is_disjoint_with_relation` in O(1) without touching leaves whenever `SetFacts` or `PairRelation` settles the answer, while preserving `[SET-REP]` left-biased representatives.

#### Scenario: Proven disjointness and exact facts answer queries with zero leaf probes
- GIVEN instrumented `CountingSet` leaves wrapped in `KnownSetView` with proven `SetFacts` and `PairRelation::Disjoint`
- WHEN callers evaluate `intersection_with_relation`, `union_with_relation`, `is_empty`, `try_count`, `contains`, `iter`, and relation predicates
- THEN settled queries execute `0` leaf probes, `try_count` returns exact cardinalities in O(1), and `TaggedKey` unions/intersections/differences retain left representatives

### Requirement: Context-bound values obey `[CTX-KEY]` and never upgrade completeness or bypass mismatches
`ContextBound<C, T>` SHALL return its value only for an equal `C: Eq` context, SHALL never upgrade `Completeness::Incomplete` or `Completeness::Conditional` to `Completeness::Complete`, and SHALL validate context equality in `try_combine` before invoking any combinator closure.

#### Scenario: Changing any context component rejects reuse and prevents empty-operand bypass
- GIVEN a multi-component `QueryContext` tagged with `Completeness::{Complete, Conditional, Incomplete}`
- WHEN callers query with any altered field or call `try_combine` with an empty operand under a mismatched context
- THEN `get`, `get_complete`, and `into_value` return `None`, `try_combine` returns `ContextMismatch::IncompatibleContext` without executing the closure, and `map`/matching `try_combine` never upgrade completeness
