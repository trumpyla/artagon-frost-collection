---
id: FROST-DOC-ADR-0017
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# ADR-0017: Pre-E2 proposal scope and GAT map join ownership

Decision date: 2026-12-07. Indexed in
[decisions.md](../decisions.md#pre-e2-proposal-scope-and-gat-map-join-ownership-2026-12-07).

Defers [set-algebra.md](../proposals/set-algebra.md),
[integer-views.md](../proposals/integer-views.md), and the broader map-algebra
combinators and `MapView` in [algebra/maps.md](../algebra/maps.md) to the
post-`E4` deferred backlog epic (`frost-6am`, blocked on `T45` / `frost-kbx.5`),
preserves non-blocking trait-hook compatibility in `T21`/`T22`, and assigns
explicit per-engine ownership of the normative GAT heterogeneous map `join`
scenario across `T21` (`frost-4br.1`), `T23` (`frost-4br.3`), and `T31`
(`frost-cm5.1`). Workspace layout and safety boundaries remain governed by
[CRATES.md](../../../CRATES.md) and
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Context

- `[verified]` Phase `E1` completed the `Layout F1a` core workspace split and
  unified codecs (`frost-0b6`). Before Phase `E2` (`T21` / `frost-4br.1`) locks
  Option A `A3-Hybrid` profile traits, `?Sized` `Batch*` traits, `OrderedRange`,
  and concrete family APIs, decision bead `frost-pzh` requires explicit scope
  dispositions for three un-beaded design proposals:
  1. [set-algebra.md](../proposals/set-algebra.md): general borrowed `SetView`,
     `SetSource`, `PreparedSetExpr`, terminal-specific execution planners, and
     consuming set algebra (`into_union`, `into_intersection`).
  2. [integer-views.md](../proposals/integer-views.md): borrowed
     `IntSetExpr<'a, K>` arena, `IntSetCardinalityBounds`, `count_wide`,
     `try_cardinality`, and cursor/window execution.
  3. [algebra/maps.md](../algebra/maps.md): concrete map `merge_left`,
     `merge_right`, `merge_with`, `align_with`, `inner_join`, `left_join`,
     `full_join`, `intersection_by_key`, `difference_by_key`, partial resolver
     algebra (`[MAP-LIFT]`), and `MapView`.
- `[verified]` Independently of broader `algebra/maps.md` combinators and
  `MapView`, the active OpenSpec contract in
  [profile-type-system/spec.md](../../../openspec/changes/unify-profiles-domains-intervals/specs/profile-type-system/spec.md#requirement-profile-honest-mutation-and-gat-map-combinators)
  normatively requires `FrozenMapEngine` combinators to map `V -> V2` via GAT
  `MapProfile::Frozen<V2>` so a generic function over `E: FrozenMapEngine`
  joining `&E` with `&FrozenMap<E::Key, V2, E::Profile>` compiles without extra
  profile bounds across `Stored`, `Intervals`, and `Encoded` maps. Offline
  compiler probes in
  [core-lab-probes.md](../../../openspec/changes/unify-profiles-domains-intervals/evidence/tests/core-lab-probes.md)
  (`gat_map_join_pass` vs. `nongat_map_join_fail`) verified this GAT mechanism
  in the prototype lab, while production landing spans three separate tasks in
  [tasks.md](../../../openspec/changes/unify-profiles-domains-intervals/tasks.md)
  (`T21`, `T23`, and `T31`).
- `[verified]` Post-`E4` deferred backlog epic `frost-6am` (blocked on `T45` /
  `frost-kbx.5`) already tracks deferred post-`E4` proposals with zero
  implementation authorized until maintainer scoping after `E4`.

## Decision

| Proposal | Disposition (`2026-12-07`) | `E2`–`E4` contract and task ownership |
| --- | --- | --- |
| [set-algebra.md](../proposals/set-algebra.md) | **Defer** to post-`E4` backlog (`frost-6am`, blocked on `T45` / `frost-kbx.5`). Keep `status: proposed`. | `T21`/`T22` preserve non-blocking trait-hook compatibility: Option A profiles (`SetProfile<K>`, `FrozenSetEngine`) and small `frost-core::read` capabilities (`Elements`, `ValueElements`, `SetContains<Q>`, `SetGet<Q>`, `BatchContains<Q: ?Sized>`, `Len`, `Cardinality`) do not foreclose future borrowed `SetView` / `SetSource` layering or existing concrete binary set kernels. |
| [integer-views.md](../proposals/integer-views.md) | **Defer** to post-`E4` backlog (`frost-6am`, blocked on `T45` / `frost-kbx.5`). Keep `status: proposed`. | Keep `E3` (`T31`–`T34`) focused on its planned scope — specifically `frost-integer` `T31`–`T33` (`Encoded` profile over shared 4-variant `Storage<W>` `{Sorted, Dense, Roaring, Chunked}` + sibling `RankIndex`, `IntRankedPolicy::auto()`, ranked maps/bags/multimaps/bimap sides, and dual-host `T33` calibration alongside `frost-interval`, while `T34` covers `frost-interval` `FrozenIntervalTree` and Allen algebra; rank/select bitsets and `EliasFano` stay in `E5` `T53`). Retain eager value-returning `FrozenIntSet` algebra and keep expression views excluded from `SnapshotValue`. |
| [algebra/maps.md](../algebra/maps.md) | **Defer** broader stored-map algebra (`merge_*`, `align_with`, `inner_join`, `left_join`, `full_join`, `intersection_by_key`, `difference_by_key`, partial resolver algebra, `MapView`) to post-`E4` backlog (`frost-6am`). Keep `status: proposed`. Existing `FrozenIntervalMap::{merge_with, overlay, intersection_with}` in `crates/frost-interval/src/map.rs` and `IMAP-*` interval laws remain unchanged. | Preserve existing map capabilities (`MapTypes`, `LookupRef<Q>`, `ValueRef<Q>`, `Entries`, `OrderedEntries`) and assign normative ownership of the OpenSpec GAT heterogeneous map `join` scenario across `T21` (`frost-4br.1`), `T23` (`frost-4br.3`), and `T31` (`frost-cm5.1`) below. |

### Normative GAT heterogeneous map `join` ownership (`T21` / `T23` / `T31`)

To satisfy the `Profile-preserving heterogeneous map join compiles` scenario in
[profile-type-system/spec.md](../../../openspec/changes/unify-profiles-domains-intervals/specs/profile-type-system/spec.md#requirement-profile-honest-mutation-and-gat-map-combinators)
and the Option A `A3-Hybrid` profile algebra in
[02-profiles-and-bimap-algebra.md](../../../openspec/changes/unify-profiles-domains-intervals/design/02-profiles-and-bimap-algebra.md),
each profile owner delivers its compile control in the task that lands its
concrete map engine. Because the `FrozenMap` alias is defined in `frost-stored`
and re-exported by the facade strictly under `alloc`, **all three positive
compile controls compile as facade tests in `crates/frost-collections/tests/`
under `alloc`, `alloc,interval`, and `alloc,int-set` respectively**, with zero
new normal dependencies between Tier 2 sibling crates (preserving isolated
`--no-default-features --features {int-set,interval}` builds without pulling
`frost-stored`):

- **`T21` (`frost-4br.1`):** Owns the `frost-core::profile` GAT
  `MapProfile<K>::Frozen<V2>` and `FrozenMapEngine` trait contracts (with
  `type Profile: MapProfile<Self::Key, Frozen<Self::Value> = Self>`) and the
  **`Stored`** (`FrozenOrderedMap`) positive compile control in
  `crates/frost-collections/tests/` (`alloc`) proving a generic function over
  `E: FrozenMapEngine` joining `&E` with `&FrozenMap<E::Key, V2, E::Profile>`
  compiles with zero extra profile bounds.
- **`T23` (`frost-4br.3`):** Owns the **`Intervals`** (`FrozenIntervalMap`)
  `MapProfile` / `FrozenMapEngine` implementation in `frost-interval` and its
  positive compile control in `crates/frost-collections/tests/`
  (`alloc,interval`) for the generic heterogeneous map `join` scenario.
- **`T31` (`frost-cm5.1`):** Owns the **`Encoded`** (`FrozenIntMap`)
  `MapProfile` / `FrozenMapEngine` implementation in `frost-integer` and its
  positive compile control in `crates/frost-collections/tests/`
  (`alloc,int-set`) completing all three required profile arms (`Stored`,
  `Intervals`, and `Encoded`).

### Scope, safety, and supersession

- **Scope:** Resolves decision bead `frost-pzh` ahead of `T21` (`frost-4br.1`).
  Authorizes no new crates, no new dependencies (including zero new Tier 2
  sibling normal dependencies), and no production Rust API changes beyond the
  already-approved `E2`–`E4` OpenSpec plan in
  [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md). The
  deferral of `merge_with` and related combinators covers stored-map algebra in
  [algebra/maps.md](../algebra/maps.md) only and leaves existing public
  `FrozenIntervalMap::{merge_with, overlay, intersection_with}`
  (`crates/frost-interval/src/map.rs`) and `IMAP-*` interval laws unchanged.
- **Non-blocking trait-hook boundary:** `T21`/`T22` keep `frost-core::read`
  capabilities orthogonal (no blanket `Clone + Hash + Ord + IntKey` bundle),
  retain concrete inherent binary set/map methods in their owning Tier 2 crates,
  and keep `SnapshotValue` sealed so deferred borrowed expression types remain
  ineligible for snapshot publication even when `'static`.
- **Safety and semantics:** Makes zero production Rust changes; preserves
  `CR-BOUND-3` (`unsafe` confined solely to `crates/frost-buf/src/buf.rs`),
  additive features (`CR-DEP-1`), `Layout F1a` workspace boundaries in
  [CRATES.md](../../../CRATES.md), and all formal laws in
  [catalog.json](../algebra/catalog.json).
- **Supersession:** Supersedes no prior ADR; records pre-`E2` scope dispositions
  under [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)
  and [ADR-0016](0016-verification-archive-and-doc-guardrails.md).

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Implement `SetView`, `IntSetExpr`, or `MapView` inside `E2`–`E3` | Pull expression arenas, terminal-specific planners, and partial-resolver map combinators into Phase `E2`–`E3` | Expands `E2`–`E3` scope before Option A concrete engines and shared `Storage<W>`/`RankIndex` layouts stabilize, risking premature public planner traits without workload measurements |
| Supersede and discard all three proposals | Mark `set-algebra.md`, `integer-views.md`, and `algebra/maps.md` superseded without backlog tracking | Discards verified representative-provenance counterexamples, integer cardinality-bound/cursor rules, and `[MAP-LIFT]` formal specifications that remain sound post-`E4` design baselines |
| Defer the OpenSpec GAT heterogeneous map `join` scenario with `algebra/maps.md` | Postpone `MapProfile::Frozen<V2>` compile controls until full `MapView` lands post-`E4` | Violates `profile-type-system/spec.md` and leaves GAT `MapProfile::Frozen<V2>` unverified as `Stored`, `Intervals`, and `Encoded` map profiles land in `T21`, `T23`, and `T31` |

## Consequences and verification

- **Co-updates required:**
  - Record concise `ADR-0017` disposition notes in
    [set-algebra.md](../proposals/set-algebra.md),
    [integer-views.md](../proposals/integer-views.md), and
    [algebra/maps.md](../algebra/maps.md) while keeping valid 6-key front matter
    (`status: proposed`, `superseded_by: null`) per
    [rules.json](../../maintainers/rules.json) and
    [documentation rules](../../maintainers/documentation-rules.md).
  - Index `ADR-0017` in [decisions.md](../decisions.md) and update
    [docs/README.md](../../README.md).
  - Record the three `ADR-0017` GAT heterogeneous map `join` positive compile
    controls (`Stored`, `Intervals`, `Encoded`) in
    [tasks.md](../../../openspec/changes/unify-profiles-domains-intervals/tasks.md)
    (`T21`, `T23`, `T31`) and
    [05-verification-and-gates.md](../../../openspec/changes/unify-profiles-domains-intervals/design/05-verification-and-gates.md)
    (`G4-p2`, `G5-p2-disjoint`, `G5-p3-map`).
  - Update `.beads/issues.jsonl` to record GAT map `join` ownership on
    `frost-4br.1` (`T21`), `frost-4br.3` (`T23`), and `frost-cm5.1` (`T31`),
    link the three deferred proposals under post-`E4` epic `frost-6am` (blocked
    on `T45` / `frost-kbx.5`), and close `frost-pzh` (leaving `frost-4z1` as the
    sole remaining remote CI sign-off blocker on `frost-4br` / `frost-4br.1`).
- **Verification gates:** `make doc-links`, `make doc-check`, `make check`, and
  `openspec validate --all --strict --json`. Tested commit SHAs are recorded in
  `frost-receipt/v1` JSON receipts rather than pinned in prose.
