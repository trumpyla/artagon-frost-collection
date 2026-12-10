# bag-multimaps-and-closure

Wave W2 sequence views (`SeqView` / `SeqSource`), CSR bag-fiber multimaps (`FrozenOrderedBagMultimap`, `MutableOrderedBagMultimap`, `FrozenHashBagMultimap`, `MutableHashBagMultimap`), weighted relational composition (`[BAGREL-COMP]`), and admitted finite-termination closure forms (`[CLOSURE-STABLE]`) under [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md) and [ADR-0025](../../../docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md).

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, scope, `ADDED` capabilities, impact, and ADR alignment.
- [design.md](design.md) — Representation invariants, arithmetic overflow and zero-drop contracts, Kleene closed-semiring elimination for capped closure, and verification gates.
- [tasks.md](tasks.md) — Implementation, contract conformance, benchmark, and catalog checklist.
- `specs/*/spec.md` — Two strict OpenSpec capability specifications:
  - [sequence-views](specs/sequence-views/spec.md)
  - [bag-multimaps-and-closure](specs/bag-multimaps-and-closure/spec.md)
