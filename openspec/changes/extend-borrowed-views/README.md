# extend-borrowed-views

Wave W2 implementation of `frost-6am.4` under [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md) and [set-algebra.md](../../../docs/design/proposals/set-algebra.md): core-only borrowed [`SetView`] and [`SetSource`], `alloc` runtime [`PreparedSetExpr`] arena expressions, and zero-`Clone` consuming set algebra (`into_union`, `into_intersection`, `into_difference`, `into_symmetric_difference`) across Frost's ordinary stored set families.

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, scope, three `ADDED` capabilities, impact, and safety boundaries.
- [design.md](design.md) — Core-only typed views, crate-local node sealing, iterative `PreparedSetExpr` arena evaluation, consuming set algebra ownership and zero-copy paths, and verification criteria.
- [tasks.md](tasks.md) — Implementation and verification checklist for `frost-6am.4`.
- `specs/*/spec.md` — Strict OpenSpec capability specifications:
  - [borrowed-set-views](specs/borrowed-set-views/spec.md)
  - [prepared-set-expressions](specs/prepared-set-expressions/spec.md)
  - [consuming-set-algebra](specs/consuming-set-algebra/spec.md)
