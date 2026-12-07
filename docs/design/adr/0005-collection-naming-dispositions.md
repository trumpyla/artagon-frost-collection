---
id: FROST-DOC-ADR-0005
kind: adr
status: partial
owner_crate: workspace
superseded_by: docs/design/adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md
updated: 2026-12-07
---

# ADR-0005: Collection naming dispositions

Decision date: 2026-11-09 (`partial`: existing capability trait and
`FrozenIntSet` retention rows remain active; proposed multimap and bimap
spellings superseded 2026-12-01 by
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)). Indexed in
[decisions.md](../decisions.md#collection-naming-dispositions-2026-11-09).

Retain `LookupRef<Q>`, `SetContains<Q>`, `SetGet<Q>`, and `Entries` with
`OrderedEntries`; the last pair promises ascending traversal. Select
`SeqMultiMap`, `SetMultiMap`, and `BagMultiMap` as distinct proposed contracts.
Put bimap insertion on `MutableBiMap` or a builder and keep `FrozenBiMap`
structurally immutable. Retain `FrozenIntSet` and distinguish the proposed
`IntSetExpr`, `FrozenIntSetView`, and `PersistentIntSet`. These proposed types
are not implemented by this decision. The [naming disposition table](../collection-algebra.md#naming-dispositions)
records their meanings and the remaining semantic decisions. Package names and
map-difference spelling are outside this decision. *Superseded 2026-12-01: concrete-first Option A aliases and updated casing (`FrozenMultimap`/`FrozenSetMultimap`/`FrozenBimap`, `MutableOrderedBimap`/`MutableHashBimap`, `IntervalSet`/`IntervalMap`/`IntervalTree`) replace these proposed spellings; see [Unified Option A profiles, Layout F1a, and interval architecture, 2026-12-01](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).*
