## Purpose

Define the closed audited `REWRITE-SET-*` simplification contracts (`REWRITE_CONTRACTS`, `RewriteRule`, `ObservationProfile`, `SimplifiedView`, `ComputedPlanBuilder`, `ComputedSetPlan`, `RewriteReceipt`) in `crates/frost-stored/src/computed/rewrite.rs` under [algebra/rewrite-contracts.md](../../../../../docs/design/algebra/rewrite-contracts.md) and [ADR-0026](../../../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md).

## ADDED Requirements

### Requirement: Rewrite admission is a closed audited list respecting `ObservationProfile` and `[SET-REP]`
`REWRITE_CONTRACTS` SHALL enumerate every admitted `REWRITE-SET-*` rule statically with its equation, `ObservationProfile`, preconditions, proof summary, counterexample, and fallback, with no dynamic runtime rewrite registry. Under `ObservationProfile::RepresentativePreserving`, simplification SHALL preserve exact `[SET-REP]` stored representatives and SHALL refuse right-biased absorption, subset-union/superset-intersection replacement, and 3-way XOR reassociation.

#### Scenario: Every admitted `REWRITE-SET-*` rule matches unoptimized plans and `BTreeSet` before and after simplification
- GIVEN boundary fixtures of sizes `{0, 1, 2, 3, 17}`, `TaggedKey` representative fixtures, and plans triggering each of the `20` `REWRITE-SET-*` rules plus forbidden counterexamples
- WHEN callers simplify via `simplify_{union,intersection,difference,symmetric_difference}` and `ComputedPlanBuilder::try_optimize` under both `RepresentativePreserving` and `MembershipOnly`
- THEN every fired rule appears in `RewriteReceipt`, membership and cardinality match `BTreeSet` and unoptimized baselines identically, `RepresentativePreserving` preserves every `(key, tag)` representative identically and leaves forbidden counterexamples unrewritten, and `MembershipOnly` enables only the two declared membership-only subset/superset rules

### Requirement: Iterative computed plans evaluate arbitrarily deep trees without recursion and enforce resource limits
`ComputedPlanBuilder` SHALL enforce `PreparedExprLimits` (`NodeLimitExceeded`, `LeafLimitExceeded`) and validate `PlanNodeId` handles (`InvalidNode`), derive O(1) ordered-endpoint disjointness on `try_ordered_leaf`, and produce a `ComputedSetPlan` that evaluates `contains` and `iter` iteratively without stack recursion and never implements `SnapshotValue`.

#### Scenario: Deep trees above inline stack depth and limit violations behave deterministically
- GIVEN a 40-deep expression tree exceeding the 32-frame inline stack and a builder with tight node/leaf caps
- WHEN callers evaluate `contains`, `iter`, `BatchContains`, `materialize_ordered`, and out-of-range/over-cap builder calls
- THEN deep evaluation falls back cleanly to heap scratch buffers with exact oracle agreement and zero stack overflow, and over-limit or invalid-node calls return exact `PreparedExprError` variants
