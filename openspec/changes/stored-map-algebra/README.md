# stored-map-algebra

Wave W2 implementation of `frost-6am.6` and Maintainer Decision `M2` under [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), [ADR-0027](../../../docs/design/adr/0027-stored-map-algebra-and-interval-align-with-rename.md), and [maps.md](../../../docs/design/algebra/maps.md): core-only borrowed `MapView`, `MapSource`, and `Aligned<L, R>`; stored map algebra on `FrozenOrderedMap` and `FrozenHashMap` with `[MAP-REP]` and `!Clone` zero-drop recovery; and the `ADR-0008` rename of `FrozenIntervalMap::merge_with` to `align_with` (keeping crate-private `lift_with` for `ProductSet::complement`).

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, scope, three capabilities (`borrowed-map-views`, `stored-map-algebra`, `interval-map-align-with-rename`), impact, and safety boundaries.
- [design.md](design.md) — Core-only `MapView` probe minimalism, stored map two-phase zero-drop recovery, interval `align_with`/`lift_with` separation, and verification gates.
- [tasks.md](tasks.md) — Implementation and verification checklist for `frost-6am.6` and `M2`.
- `specs/*/spec.md` — Strict OpenSpec capability specifications:
  - [borrowed-map-views](specs/borrowed-map-views/spec.md)
  - [stored-map-algebra](specs/stored-map-algebra/spec.md)
  - [interval-map-align-with-rename](specs/interval-map-align-with-rename/spec.md)
