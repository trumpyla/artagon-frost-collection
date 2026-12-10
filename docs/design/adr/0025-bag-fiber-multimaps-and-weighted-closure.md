---
id: FROST-DOC-ADR-0025
kind: adr
status: active
owner_crate: frost-stored
superseded_by: null
updated: 2026-12-09
---

# ADR-0025: Bag-fiber multimaps and admitted weighted closure forms

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#bag-fiber-multimaps-and-admitted-weighted-closure-forms-2026-12-09).

Authorizes CSR bag-fiber multimaps (`FrozenOrderedBagMultimap`,
`MutableOrderedBagMultimap`, and under `std` `FrozenHashBagMultimap`,
`MutableHashBagMultimap`) and the three admitted finite-termination closure
forms (`[CLOSURE-STABLE]`) inside `crates/frost-stored`, standardizing
pointwise monus subtraction under the name `difference` and withholding a
profile alias or new seal in v1. Workspace layout follows
[CRATES.md](../../../CRATES.md) and
[ADR-0022](0022-borrowed-views-and-frost-6am-workspace-placement.md).

## Context

- `[verified]` Phases `E2`–`E4` landed `FrozenOrderedBag`, `FrozenHashBag`,
  sequence-fiber multimaps, and set-fiber multimaps with Boolean relation
  composition (`FrozenSetMultimap::compose`), while deferring `BagMultiMap` and
  `[BAGREL-COMP]` (`frost-6am.2`, [algebra/multimaps.md](../algebra/multimaps.md))
  and weighted closure (`frost-6am.3`,
  [algebra/execution-and-computed-sets.md](../algebra/execution-and-computed-sets.md)).
- `[verified]` Existing bag engines (`crates/frost-stored/src/family/bag/ordered.rs`)
  name truncated bag subtraction `difference` with `[BAG-MONUS]` semantics and
  return `Result<Self, BagCountOverflow>` for checked `u64` operations.
- `[verified]` `MultimapProfile<K>` in `frost-core` currently exposes
  `Frozen<V>` and `FrozenSet<V>` GATs. Adding a `FrozenBag<V>` GAT would force
  `Encoded` (`frost-integer`) to implement an integer bag multimap immediately,
  and adding a separate `BagMultimapProfile<K>` would require a 23rd seal.
- `[verified]` Unbounded natural-number transitive closure diverges on any
  unit-weight cycle (`CX-CLOSURE-N-DIVERGES` in
  [algebra/execution-and-computed-sets.md](../algebra/execution-and-computed-sets.md)).

## Decision

1. **Concrete CSR bag-fiber multimap types (`crates/frost-stored/src/family/multimap/bag.rs`):**
   - Add `FrozenOrderedBagMultimap<K, V>` and `MutableOrderedBagMultimap<K, V>`
     under `alloc`, plus `FrozenHashBagMultimap<K, V, S>` and
     `MutableHashBagMultimap<K, V, S>` under `std`, re-exported explicitly under
     `frost::family`.
   - Use compressed sparse row storage (`keys`, `offsets`, `values`, parallel
     `counts: Box<[u64]>`) enforcing absent-iff-empty (`[MM-SUPPORT]`: zero
     counts are never stored).
   - Expose checked `u64` multiplicity operations (`try_sum`, `try_compose`
     implementing `[BAGREL-COMP]` via `checked_mul`/`checked_add` returning
     `BagCountOverflow`, `try_total_occurrences`), infallible `max_union`,
     `intersection`, **`difference`** (pointwise monus subtraction documented
     in rustdoc under `[BAG-MONUS]`), `total_occurrences_wide() -> u128`, and
     `support() -> FrozenOrderedSetMultimap<K, V>` (and hashed counterpart).
   - Implement `MultimapSliceRef<Q>` as the support relation (rustdoc explicitly
     states that multiplicities are dropped) so existing Boolean set composition
     accepts bag multimaps lawfully.
   - Implement `SnapshotValue` on frozen types via the existing seal.
   - Omit a profile alias, `FrozenBag<V>` GAT, and any new seal in v1.
2. **Admitted closure forms (`crates/frost-stored/src/family/multimap/closure.rs`):**
   - Expose **only** the terminating closure forms admitted by
     `[CLOSURE-STABLE]`:
     - `FrozenOrderedSetMultimap<K, K>::transitive_closure(&self) -> Self`
       (Boolean semi-naive fixed point).
     - `FrozenOrderedBagMultimap<K, K>::try_closure_acyclic(&self) -> Result<Self, ClosureError>`
       (`ClosureError::Cycle { witness: K }` or `ClosureError::Overflow`).
     - `FrozenOrderedBagMultimap<K, K>::try_closure_checked(&self, max_rounds: u32) -> Result<Self, ClosureStop>`
       (`ClosureStop::{Overflow, RoundLimit}`; neither is a negative membership
       answer).
     - `FrozenOrderedBagMultimap<K, K>::closure_capped(&self, cap: u64) -> Self`
       (saturated `min(cap, .)` semiring).
   - Forbid any unbounded natural-number closure method.

- **Scope:** `crates/frost-stored` and explicit `frost::family` facade exports
  in Wave W2. No new crate, no new Cargo feature, and no new seal.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `[MM-SUPPORT]`, `[BAG-MONUS]`,
  `[BAGREL-COMP]`, and `[CLOSURE-STABLE]`.
- **Supersession:** Moves deferred `BagMultiMap` and `[BAGREL-COMP]` rows from
  [algebra/multimaps.md](../algebra/multimaps.md) into authorized Wave W2 scope
  without altering any existing `FrozenBag`, `FrozenMultimap`, or
  `FrozenSetMultimap` contract.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Name subtraction `monus` instead of `difference` | Use mathematical term `monus` on bag multimaps | Diverges from existing `FrozenOrderedBag::difference` / `FrozenHashBag::difference` naming; rustdoc documents pointwise monus clearly under `difference` |
| Add `BagMultimapProfile<K>` or `MultimapProfile::FrozenBag<V>` in v1 | Expose Option A profile alias for bag multimaps immediately | Either forces immediate `frost-integer` bag-multimap work or adds a 23rd cross-crate seal without demonstrated polymorphic consumer need |
| Provide unbounded natural-number closure | Iterate weighted path sums until convergence | Diverges on any cycle (`CX-CLOSURE-N-DIVERGES`), violating total/bounded API guarantees |

## Consequences and verification

- **Consequences:** Completes the stored bag/multimap relational family and
  provides sound, cycle-safe closure operations for graph and path-multiplicity
  workloads while keeping the `22`-trait seal inventory intact.
- **Co-updates required in Wave W2:** `openspec/changes/bag-multimaps-and-closure/`
  (planned), `docs/design/algebra/{multimaps,execution-and-computed-sets,catalog.json}`,
  rustdoc, `CHANGELOG.md`, normal `harness = false` benchmark
  (`bag_multimaps.rs` vs `BTreeMap`/`HashMap` fiber controls), and
  `verification/metadata/` catalogs.
- **Verification gates:** `make check`, `make embedded`, formal models for
  `[BAGREL-COMP]` and `[CLOSURE-STABLE]`, parameterized contract conformance
  harness, `make catalog`, `make catalog-inventory`, and per-file
  `>= 90.5/90.5/85.5` coverage.
