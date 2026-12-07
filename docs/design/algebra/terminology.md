---
id: FROST-ALG-TERMS
kind: spec
status: proposed
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Canonical concepts and naming scope

Current public naming is governed by the
[2026-12-01 ADR](../decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01),
which supersedes the earlier 2026-11-09
[naming dispositions](../collection-algebra.md#naming-dispositions) for multimap,
bimap, and list alias casing. [catalog.json](catalog.json) records this
refinement's terminology and law IDs. It is metadata, not generated Rust
declarations.

| Concept | Current name / chosen interpretation | Status |
| --- | --- | --- |
| Valid values | Value domain D=(T,P) | Formal concept; ValueDomain trait optional |
| Indexed identity | Key domain (D,~), key class K | Formal concept, not a universal Rust bound |
| Scope identity | Semantic binding | Proposed source descriptor, separate from representation/revision |
| Encoded meaning | Codec/dictionary binding | Required for direct encoded cross-source work |
| Consistent observation | Evaluation context θ | Engine/adaptor contract, not Eq implementation |
| Set families | MutableOrderedSet/FrozenOrderedSet; MutableHashSet/FrozenHashSet | Implemented |
| Generic set computation | SetView | Existing proposal; no current universal view API |
| Integer owned set | FrozenIntSet | Implemented; eager algebra |
| Integer query / storage view / persistent family | IntSetExpr / FrozenIntSetView / PersistentIntSet | Three distinct proposals |
| Map families | MutableOrderedMap/FrozenOrderedMap; MutableHashMap/FrozenHashMap | Implemented |
| Map composition | MapView | Proposed expression; no container rename |
| Sequence / mathematical list | Seq(V); MutableVec/FrozenVec, InlineVec/InlineFrozenVec; aliases MutableList/FrozenList | Concrete vector types implemented; list aliases selected in 2026-12-01 ADR |
| Sequence-valued multimap | FrozenMultimap / MutableMultimap (legacy research name: `SeqMultiMap`) | Selected in 2026-12-01 ADR; family not yet implemented |
| Set-/bag-valued multimap | FrozenSetMultimap / MutableSetMultimap (legacy: `SetMultiMap`); `BagMultiMap` deferred | Set multimap selected in 2026-12-01 ADR; bag multimap deferred |
| Bag | Bag(K); MutableBag/FrozenBag (candidate `BagView`) | Selected in 2026-12-01 ADR; concrete family not yet implemented |
| Bidirectional unique relation | BiMap(K,L); FrozenBimap, MutableOrderedBimap/MutableHashBimap (legacy: `MutableBiMap`/`FrozenBiMap`) | Selected in 2026-12-01 ADR; concrete family not yet implemented |
| Frozen wrapper | Frozen<B> | Implemented exact-backend type; no universal FrozenValue |

Lists are not a promise of linked-list storage; `FrozenList`/`MutableList` are
thin `P = Stored` family aliases authorized by the 2026-12-01 ADR over the
concrete vector engines. Earlier research spellings (`SeqMultiMap`,
`SetMultiMap`, `MutableSeqMultiMap`, `MutableBiMap`, `FrozenBiMap`) are
retained strictly as historical references in the algebra chapters.

## Established terms recorded as aliases

The [prior-art survey](../../research/reports/value-domain-algebra-prior-art.md)
maps this refinement's terms to established ones. The left column stays the
name used in this repository. An alias helps a reader search the literature;
it renames nothing. "Reread" means the source was read at integration on
2026-11-12; other rows are survey-read or unread, as the
[source catalog](../../research/SOURCES.md#prior-art-survey-sources-2026-11-12)
states.

| Term here | Established term | Source and level |
| --- | --- | --- |
| Representation invariant I_R | Well-formedness predicate | `SRC-PRIOR-LEAN-MAPS`, reread |
| Denotation α_R | Abstraction function; view; refinement relation | Unread or survey-read |
| Left representative | Left-biased union | Unread |
| Seq, Bag, Set | Free monoid; its commutative and idempotent quotients | `SRC-PRIOR-BIRD-PRG69`, reread |
| Bag difference | Monus; truncated subtraction | `SRC-PRIOR-GEERTS-POGGI`, reread |
| Signed carrier Z^(K) | Z-set | `SRC-PRIOR-DBSP`, reread |
| Weighted relation, BagMultiMap | N-relation; K-relation | `SRC-PRIOR-GREEN-2007`, unread |
| Weight algebra with terminating closure | Stable, p-stable semiring | `SRC-PRIOR-DATALOGO`, reread |
| compatible(R,S); try_union | Compatibility relation; compatible join | `SRC-PRIOR-LAWSON-PRIMER`, reread |
| Union with disjoint endpoint sets | Orthogonal join | `SRC-PRIOR-LAWSON-PRIMER`, reread |
| Local identity R⁻¹∘R | Partial identity; idempotent | `SRC-PRIOR-LAWSON-PRIMER`, reread |
| align_with tags | These; Ior; EitherOrBoth | Survey-read or unread |
| Per-side merge behaviour | Merge tactic | `SRC-PRIOR-CONTAINERS-MERGE`, survey-read |
| Knowledge bounds [L,U] | Certain answers for L; possible answers for U | `SRC-PRIOR-LIBKIN-2016`, reread, for L and its criterion; the term for U is from an unread source |
| Snapshot component of θ | Zookie; consistency token | `SRC-ZANZIBAR-2019`, existing row |

## Operation spellings in this refinement

- Sets retain union, intersection, difference, symmetric_difference.
- Maps distinguish collision-only merge_with, all-key align_with, joins, and
  the recommended difference_by_key/intersection_by_key names. These are
  proposed names; difference_keys/intersection_keys are historical alternatives.
- Bags distinguish sum, max_union, intersection, difference, absolute_difference.
  Historical bag symmetric_difference means absolute difference, not XOR laws.
- BiMaps distinguish pair intersection/difference from left/right restrictions,
  and checked try_union from eviction/replacement.
- Sequence concat is not set union; fiber concat is not relation pair union.

No universal Algebra<Collection> interface is implied. A public method needs a
signature and observation contract, not merely the same English verb elsewhere.

## Documentation authority

Maintained implementations, admitted naming decisions and new proposals have
different authority. Preserve raw inputs and historical evidence verbatim, and
label incompatible names through provenance rather than global search/replace.
Update current summaries and the registry together; a later proposal cannot
silently claim to change a published type or the CRATES standard. This review
provides targeted reconciliation, not a certification of every historical claim.
