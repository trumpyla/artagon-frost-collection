# computed-set-substrate

Wave W2 computed-set execution substrate under [ADR-0014](../../../docs/design/adr/0014-interval-package-and-project-direction.md), [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), and [ADR-0026](../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md): three-valued membership (`Knowledge`), proven structural and relational facts (`SetFacts`, `PairRelation`), knowledge-bearing borrowed set views (`KnownSetView`), context-bound prepared values (`ContextBound`, `Completeness`), strictly contiguous ordered base-plus-delta overlays (`DeltaOverlay`), and audited `REWRITE-*` set-expression simplification (`ComputedPlanBuilder`, `ComputedSetPlan`, `SimplifiedView`).

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, scope, `ADDED` capabilities, non-authorization boundary, and impact.
- [design.md](design.md) — Knowledge propagation, `[KNOW-BOUNDS]`, `[CTX-KEY]`, `[DELTA-REPLAY]`, static `REWRITE-*` contract table, `[SET-REP]` enforcement, and verification gates.
- [tasks.md](tasks.md) — Implementation, contract conformance, benchmark, metadata, and validation checklist.
- `specs/*/spec.md` — Three strict OpenSpec capability specifications:
  - [computed-set-substrate](specs/computed-set-substrate/spec.md)
  - [delta-overlay-replay](specs/delta-overlay-replay/spec.md)
  - [set-rewrite-contracts](specs/set-rewrite-contracts/spec.md)
