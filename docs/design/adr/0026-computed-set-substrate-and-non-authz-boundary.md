---
id: FROST-DOC-ADR-0026
kind: adr
status: active
owner_crate: frost-core
superseded_by: null
updated: 2026-12-09
---

# ADR-0026: Computed-set substrate and non-authorization library boundary

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#computed-set-substrate-and-non-authorization-library-boundary-2026-12-09).

Authorizes a pure, domain-neutral computed-set execution substrate in
`crates/frost-core/src/computed/` (`Knowledge`, checked `KnownSetView`,
`ContextBound`, and `alloc`-gated `DeltaOverlay`) plus data-driven `REWRITE-*`
catalog records in `docs/design/algebra/catalog.json`, while strictly enforcing
the [ADR-0014](0014-interval-package-and-project-direction.md) boundary that
excludes authorization engines, OIDC/OAuth logic, continuation tokens, caches,
and I/O from Frost. Workspace layout follows [CRATES.md](../../../CRATES.md) and
[ADR-0022](0022-borrowed-views-and-frost-6am-workspace-placement.md).

## Context

- `[verified]` [ADR-0014](0014-interval-package-and-project-direction.md)
  establishes that Frost is a reusable collection and algebra library; access
  control engines and OIDC/OAuth servers live in separate repositories.
- `[verified]` [algebra/execution-and-computed-sets.md](../algebra/execution-and-computed-sets.md)
  and [algebra/rewrite-contracts.md](../algebra/rewrite-contracts.md) specify
  pure mathematical primitives — three-valued membership (`[KNOW-BOUNDS]`),
  context-tagged prepared values (`[CTX-KEY]`), ordered delta overlays
  (`[DELTA-REPLAY]`), and documented rewrite preconditions — that are
  independent of any policy language or transport.
- `[verified]` A naive unvalidated `KnownSetView::new(lower, upper)` accepts
  inputs violating `lower ⊆ upper`, which breaks three-valued monotonicity if
  callers pass finite enumerable sets without checking containment.
- `[verified]` [algebra/rewrite-contracts.md](../algebra/rewrite-contracts.md)
  defines rewrite admission as an audited list of preconditions and
  counterexamples rather than a dynamic runtime decision procedure.

## Decision

1. **Core-only computed-set primitives (`crates/frost-core/src/computed/`):**
   - `Knowledge::{Member, Possible, NonMember}` with strong three-valued
     combinators (`or`, `and`, `and_not`, `xor`).
   - `KnownSetView<L, U>` and `Unbounded` (`[KNOW-BOUNDS]`: `L ⊆ S ⊆ U`) with
     three-valued `union`, `intersection`, `difference`,
     `symmetric_difference`, `classify`, and `certain`. Provide a **checked
     finite constructor** (`try_new_checked`) validating `lower ⊆ upper` for
     enumerable inputs alongside an explicitly named opaque-source constructor
     documenting the `L ⊆ U` invariant.
   - `Completeness::{Complete, Incomplete, Conditional}` and
     `ContextBound<C, T>` (`[CTX-KEY]`: answers only for an equal context and
     never upgrades completeness).
2. **`alloc`-gated ordered delta overlay:**
   - `SetEvent<K>::{Insert(K), Delete(K)}`, `#[non_exhaustive] DeltaError`
     (`OutOfOrder`, `Gap`), and `DeltaOverlay<'a, B, K>` (`[DELTA-REPLAY]`).
   - `DeltaOverlay::try_new` enforces contiguous sequence numbers
     `base_watermark + 1, base_watermark + 2, ...`, rejecting gaps and
     reordering. Last event per key wins (`delete(k)` followed by `insert(k)`
     retains `k`), avoiding the unsound `(base ∪ inserts) \ deletes` rewrite.
   - `DeltaOverlay` implements `SetContains<Q>` and never implements
     `SnapshotValue`.
3. **Rewrite registry as catalog data, not runtime API:**
   - Record admitted planner rewrites as `REWRITE-*` entries in
     `docs/design/algebra/catalog.json` (with schema validation in
     `verification/catalog/src/`). Internal planner rewrites cite their
     `REWRITE-*` ID in code comments. Add no runtime rewrite-registry API.
4. **Strict `ADR-0014` non-authorization boundary:**
   - Explicitly exclude authorization check APIs, caveat/policy evaluation,
     continuation-token signing or expiry, async streams, network/storage I/O,
     and caching layers from Frost.

- **Scope:** `crates/frost-core/src/computed/`, explicit `frost::computed`
  facade re-exports, and `docs/design/algebra/catalog.json` in Wave W2.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), zero new seals, and `ADR-0014` library scope.
- **Supersession:** Moves the pure algebraic substrate from
  [algebra/execution-and-computed-sets.md](../algebra/execution-and-computed-sets.md)
  and [algebra/rewrite-contracts.md](../algebra/rewrite-contracts.md) into
  authorized Wave W2 scope while reaffirming
  [ADR-0014](0014-interval-package-and-project-direction.md).

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Expose an opaque-only `KnownSetView::new` without finite checking | Trust all callers to uphold `lower ⊆ upper` without a checked constructor | Allows silent violation of `[KNOW-BOUNDS]` on enumerable sets where containment can be verified directly |
| Build a runtime rewrite-engine trait and rule registry | Allow callers to register dynamic algebraic rewrites at runtime | Violates [algebra/rewrite-contracts.md](../algebra/rewrite-contracts.md) ("admission is a list, not a decision procedure") and risks unsound representative or definedness changes |
| Include continuation tokens, expiry, or policy-check helpers | Add domain-specific authz/OIDC evaluation wrappers to `frost::computed` | Violates [ADR-0014](0014-interval-package-and-project-direction.md) by pulling application-engine semantics into the collection library |

## Consequences and verification

- **Consequences:** Downstream authorization and policy engines can layer their
  own caches, tokens, and transports cleanly over Frost's pure three-valued
  knowledge and verified delta-replay primitives without coupling Frost to any
  application protocol.
- **Co-updates required in Wave W2:** `openspec/changes/computed-set-substrate/`
  (planned), `docs/design/algebra/{execution-and-computed-sets,rewrite-contracts,catalog.json}`,
  rustdoc, `CHANGELOG.md`, normal `harness = false` benchmark
  (`computed_sets.rs` vs materialized `HashSet`), and `verification/metadata/`
  catalogs.
- **Verification gates:** `make check`, `make embedded`, formal models for
  `[KNOW-BOUNDS]`, `[CTX-KEY]`, and `[DELTA-REPLAY]` (including the
  `delete(k); insert(k)` regression), `make catalog`, `make catalog-inventory`,
  and per-file `>= 90.5/90.5/85.5` coverage.
