---
id: FROST-ALG-CARRIERS
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Collection model directory

The last column gives the state of the Rust family after Phase `E2`.
"Source-backed" means a workspace package implements the carrier and a
catalogued test asserts the chapter's landed contract. Operations that a
chapter still marks as proposed are not included.

| Model | Carrier | Key distinction | Rust family |
| --- | --- | --- | --- |
| [Value domains](domains.md) | Predicate-refined values, optionally quotiented by key identity | Validity, identity, universe, encoding and revision are independent | Source-backed (`frost-domain`) |
| [Sets](sets.md) | Finite subsets of key classes | Membership and representatives differ | Source-backed; `SetView` proposed |
| [Sequences / lists](sequences.md) | Finite ordered occurrences | No identity bound for concatenation | Source-backed |
| [Maps](maps.md) | Finite partial functions | Absence, payload validity and resolver semantics | Families source-backed; stored-map algebra proposed |
| [Bags](bags.md) | Finite-support N-valued functions | Sum is not max; absolute difference is not XOR | Source-backed since `E2`; `BagView` proposed |
| [Multimaps](multimaps.md) | Key-to-fiber / pair relations | Fiber multiplicity/order and witness provenance | Sequence and set fibers source-backed since `E2`; bag fibers deferred |
| [BiMaps](bimaps.md) | Finite partial bijections | Both endpoint projections unique | Source-backed since `E2`; pair algebra beyond `try_union` and `inverse` proposed |
| [Intervals](intervals.md) | Finite unions of convex runs over an ordered domain; piecewise-constant partial functions; regions | One canonical representation per point set; coalescing keeps the left representative | Source-backed since `E2`; interval trees proposed (`E3`) |
| [Frozen values](frozen.md) | Lifecycle refinement of a representation | Not an independent collection carrier | Source-backed |

Begin with [the abstract refinement model](formal-model.md), then read each
carrier's closed/partial operations, laws, counterexamples and implementation
mapping. Exact-complete and incomplete-computed source semantics are separated
in [execution](execution-and-computed-sets.md). Package roles are in
[CRATES.md](../../../CRATES.md).
