---
id: FROST-DOC-ADR-0027
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# ADR-0027: Stored map algebra and `FrozenIntervalMap::align_with` rename

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#stored-map-algebra-and-frozenintervalmap-align_with-rename-2026-12-09).

Authorizes stored map algebra (`union_with`, `merge_left`, `merge_right`, and
`align_with`) in `crates/frost-stored` and ratifies Maintainer Decision `M2`:
renaming public `FrozenIntervalMap::merge_with` to `align_with` under
[ADR-0008](0008-api-compatibility-not-a-constraint.md) over the shared three-way
`frost_core::map::Aligned<&T, &U>` enum while preserving crate-private
`lift_with` for `ProductSet::complement`. Workspace layout follows
[CRATES.md](../../../CRATES.md) and
[ADR-0022](0022-borrowed-views-and-frost-6am-workspace-placement.md).

## Context

- `[verified]` Existing `FrozenIntervalMap` (`crates/frost-interval/src/map.rs`)
  exposes `merge_with(&self, other, f: FnMut(Option<&T>, Option<&U>) -> Option<W>)`,
  which can change the value type, delete entries, and observe `(None, None)`
  gaps, alongside `union_with`, which takes same-value collision-only resolvers.
- `[verified]` [algebra/maps.md](../algebra/maps.md) defines collision-only
  same-value map merging (`union_with`) separately from three-way key alignment
  (`align_with`), where the callback receives only keys present in at least one
  operand (`Left`, `Right`, or `Both` — never both absent).
- `[verified]` Shipping both contracts under the name `merge_with` would give
  one method name two incompatible signatures and semantics across
  `frost-interval` and `frost-stored`.
- `[verified]` Inside `crates/frost-interval/src/region.rs`,
  `ProductSet::complement` genuinely requires lifting an operation across
  `(None, None)` gaps (`f(None, None) = Some(R::all())`) via `RawMap` / interval
  kernel helpers.
- `[verified]` [ADR-0008](0008-api-compatibility-not-a-constraint.md) waives
  public API compatibility provided breaking renames carry their design record,
  `CHANGELOG.md` note, rustdoc, and catalog co-updates in the implementing
  change.

## Decision

1. **Shared three-way alignment enum (`crates/frost-core/src/map/align.rs`):**
   - Define `pub enum Aligned<L, R> { Left(L), Right(R), Both(L, R) }` in
     `frost-core` (re-exported via `frost::map::Aligned`).
   - Public `align_with` callbacks receive `Aligned<&T, &U>` (never both absent)
     and return `Option<W>` where `None` omits the key or point from the output.
2. **Stored map algebra (`crates/frost-stored/src/family/map_algebra.rs`):**
   - Add inherent methods on `FrozenOrderedMap` (under `alloc`) and
     `FrozenHashMap` (under `std`):
     - `merge_left(&self, other: &Self) -> Self` and
       `merge_right(&self, other: &Self) -> Self`.
     - `union_with(&self, other: &Self, f: impl FnMut(&K, &V, &V) -> V) -> Self`
       (collision-only, matching existing `FrozenIntervalMap::union_with`).
     - `align_with<U, W>(&self, other: &FrozenOrderedMap<K, U>, f: impl FnMut(&K, Aligned<&V, &U>) -> Option<W>) -> FrozenOrderedMap<K, W>`
       (and the corresponding `FrozenHashMap<K, U, S> -> FrozenHashMap<K, W, S>`
       method on `FrozenHashMap`; invoked once per union key; left key
       representative retained on `Both`).
   - Satisfy `[MAP-LIFT]`; forbid planner reassociation of arbitrary resolvers
     and add no `Associative` marker trait.
   - Lazy joins (`inner_join`, `left_join`, `full_join`, `intersection_by_key`,
     `difference_by_key`) live in `frost-core::map::MapView`
     ([ADR-0022](0022-borrowed-views-and-frost-6am-workspace-placement.md)).
3. **Maintainer Decision `M2` — Rename `FrozenIntervalMap::merge_with` -> `align_with`:**
   - Rename public `FrozenIntervalMap::merge_with` to
     `FrozenIntervalMap::align_with` taking `Aligned<&T, &U> -> Option<W>` (never
     passing both-absent gaps to user callbacks).
   - Keep a crate-private `pub(crate) fn lift_with` (`RawMap::lift_with`) inside
     `crates/frost-interval` so `ProductSet::complement` continues to evaluate
     `f(None, None) = Some(R::all())` without exposing a fourth gap-synthesis
     variant in public `align_with`.
   - Enforce zero remaining `fn merge_with` declarations across `crates/` once
     Wave W2 merges (`rg -n 'fn merge_with' crates/` exits `1`).

- **Scope:** `crates/frost-core/src/map/`, `crates/frost-stored/src/family/map_algebra.rs`,
  `crates/frost-interval/src/{map,kernel,region}.rs`, `crates/frost-interval/fuzz/`,
  and `frost-collections` re-exports in Wave W2.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `[MAP-LIFT]`, `[IMAP-POINT]`, and exact
  `ProductSet::complement` preservation.
- **Supersession:** Amends the `algebra/maps.md` row of
  [ADR-0017](0017-pre-e2-proposal-scope-and-gat-map-join.md) by authorizing
  stored-map algebra in Wave W2 and renaming `FrozenIntervalMap::merge_with` to
  `align_with` under [ADR-0008](0008-api-compatibility-not-a-constraint.md).
  Other rows of `ADR-0017` (including GAT heterogeneous map `join` ownership)
  remain active unchanged.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Keep `FrozenIntervalMap::merge_with` and use `align_with` only on stored maps | Leave interval naming unchanged while adding `align_with` to stored maps | Leaves two inconsistent public names for the same three-way alignment concept and exposes `(None, None)` gap callbacks on `FrozenIntervalMap` |
| Add a `BothAbsent` variant to `Aligned` | Route `ProductSet::complement` through public `align_with` | Pollutes every stored and interval map `align_with` caller with an unreachable fourth match arm; keeping crate-private `lift_with` isolates gap synthesis cleanly |

## Consequences and verification

- **Consequences:** Establishes one uniform public vocabulary (`union_with`,
  `merge_left`, `merge_right`, `align_with` over `Aligned<&T, &U>`) across
  stored and interval maps while keeping `ProductSet::complement` sound and
  private.
- **Co-updates required in Wave W2:** `openspec/changes/stored-map-algebra/`
  (planned), `docs/design/algebra/{maps,intervals,terminology,catalog.json}`,
  `docs/design/proposals/frozen-box.md`, `crates/frost-interval/fuzz/`,
  `CHANGELOG.md` (`ADR-0008` breaking-rename note), rustdoc,
  `verification/metadata/` catalogs (preserving all existing IDs), and normal
  `harness = false` benchmark (`map_merges.rs`).
- **Verification gates:** `rg -n 'fn merge_with' crates/` exits `1`,
  `ProductSet::complement` regression suite, `crates/frost-interval/tests/align_with.rs`,
  `crates/frost-collections/tests/map_view_gat.rs` (preserving `Stored`,
  `Encoded`, and `Intervals` GAT join controls), `make check`,
  `make compile-fail-check`, `make catalog`, `make catalog-inventory`, and
  per-file `>= 90.5/90.5/85.5` coverage.
