---
id: FROST-ALG-TERMS
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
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
| Integer owned set and ranked encoded families | `FrozenIntSet`, `IntRankedKeys`, `RankIndex`, `IntRankedPolicy`, `IntRankedLayout`, `IntRankRepr`, `IntRankedLedger`, `FrozenIntMap`, `FrozenIntBag`, `FrozenIntMultimap`, `FrozenIntSetMultimap`, `EncodedBimapSide` | Implemented in Phase `E3` (`frost-integer` and facade `frost::integer` / `frost::profile`) |
| Encoded bag builder error and count width | `IntBagBuildError { Count(BagCountOverflow), Keys(IntSetError) }`, `IntBagCountRepr` | Implemented in Phase `E3` (`FrozenIntBag`); borrowed bag ops return Tier 1 `BagCountOverflow` directly |
| Integer query / storage view / persistent family | IntSetExpr / FrozenIntSetView / PersistentIntSet | Three distinct proposals |
| Map families | MutableOrderedMap/FrozenOrderedMap; MutableHashMap/FrozenHashMap | Implemented |
| Map composition | MapView | Proposed expression; no container rename |
| Sequence / mathematical list | Seq(V); MutableVec/FrozenVec, InlineVec/InlineFrozenVec; aliases MutableList/FrozenList | Implemented, including the list aliases |
| Sequence-valued multimap | FrozenMultimap / MutableMultimap (legacy research name: `SeqMultiMap`) | Implemented in Phase `E2` (ordered and hash engines) |
| Set-/bag-valued multimap | FrozenSetMultimap / MutableSetMultimap (legacy: `SetMultiMap`); `BagMultiMap` deferred | Set multimap implemented in Phase `E2`; bag multimap deferred |
| Bag | Bag(K); MutableBag/FrozenBag (candidate `BagView`) | Implemented in Phase `E2` (ordered and hash engines); `BagView` proposed |
| Bidirectional unique relation | BiMap(K,L); FrozenBimap, MutableOrderedBimap/MutableHashBimap (legacy: `MutableBiMap`/`FrozenBiMap`) | Implemented in Phase `E2`; `FrozenBimap` is an alias of `BimapEngine` |
| Interval set | FrozenIntervalSet / IntervalSet | Implemented in Phase `E2`; see [intervals](intervals.md) |
| Interval map | FrozenIntervalMap / IntervalMap; RawIntervalMap for uncoalesced segments | Implemented in Phase `E2` |
| Region | Region / BooleanRegion; CyclicSet, ProductSet, Universe, Scoped | Implemented in Phase `E2` |
| Interval tree for overlapping entries | `FrozenIntervalTree` / `IntervalTree` / `EntryId` / `TreeLimits` / `TreeError` | Implemented in Phase `E3` (`frost-interval` and facade `frost::interval`); see [interval-trees](interval-trees.md) |
| Allen interval algebra | `Relation`, `RelationSet`, `Interval::relate`, `COMPOSE_TABLE` | Implemented in `frost-domain` (`ExtensionalDomain` gate); see [intervals](intervals.md) |
| Profile marker | Stored, Hashed<S>, Encoded, Intervals, Inline<N> | Implemented; see the profile table below |
| Batch read | BatchContains, BatchValueRef, BatchMultimapSliceRef | Implemented in Phase `E2` |
| Ordered range argument | OrderedRange, OrderedBounds; `range_by_bounds` | Implemented in Phase `E2` |
| Snapshot payload admission | SnapshotValue | Implemented sealed marker |
| Frozen wrapper | Frozen<B> | Implemented exact-backend type; no universal FrozenValue |

Lists are not a promise of linked-list storage; `FrozenList`/`MutableList` are
thin `P = Stored` family aliases authorized by the 2026-12-01 ADR over the
concrete vector engines. Earlier research spellings (`SeqMultiMap`,
`SetMultiMap`, `MutableSeqMultiMap`, `MutableBiMap`, `FrozenBiMap`) are
retained strictly as historical references in the algebra chapters.

## Profile markers and family aliases

A profile marker is a zero-sized type that selects the engines of a family.
The Option A profile traits of `frost-core` take the key type as a parameter
(`SetProfile<K>`, `MapProfile<K>`, `BagProfile<K>`, `MultimapProfile<K>`,
`BimapSideProfile<K>`, `SeqProfile<T>`, and the `Mutable*Profile` partners).
`MapProfile<K>::Frozen<V2>` is a generic associated type, so one profile names
maps of every value type. The traits are sealed; no code outside the workspace
implements them.

| Marker | Feature | Families it selects |
| --- | --- | --- |
| `Stored` | `alloc` | Ordered set, map, bag, multimap, set multimap, bimap side; vector list |
| `Hashed<S>` | `std` | Hash set, map, bag, multimap, set multimap, bimap side; no list (`E0277`) |
| `Encoded` | `int-set` | `FrozenIntSet`, `FrozenIntMap`, `FrozenIntBag`, `FrozenIntMultimap`, `FrozenIntSetMultimap`, and `EncodedBimapSide`; frozen-only (no mutable partner, `E0277`) |
| `Intervals` | `interval` | Interval set and interval map, frozen and mutable; no bag, multimap or bimap side (`E0277`) |
| `Inline<N>` | `alloc` | `InlineFrozenVec` and `InlineVec` as the list |
| `AdaptiveOrderedProfile` | `alloc` | `FrozenOrderedMap` and `AdaptiveOrderedMap` as the map |
| `AdaptiveHashProfile<S>` | `std` | `AdaptiveFrozenHashMap` and `AdaptiveHashMap` as the map |

The family aliases take the profile as a parameter that defaults to `Stored`:
`FrozenSet`, `MutableSet`, `FrozenMap`, `MutableMap`, `FrozenList`,
`MutableList`, `FrozenBag`, `MutableBag`, `FrozenMultimap`, `MutableMultimap`,
`FrozenSetMultimap`, `MutableSetMultimap`, and
`FrozenBimap<L, R, PL, PR> = BimapEngine<PL::Side, PR::Side>`. There is no
`MutableBimap` alias; the mutable bimaps are the concrete
`MutableOrderedBimap` and `MutableHashBimap`. A frozen-only profile implements
no `Mutable*Profile` trait (`Encoded` implements `SetProfile`, `MapProfile`,
`BagProfile`, `MultimapProfile`, and `BimapSideProfile` in Phase `E3` and
rejects all five `Mutable*` aliases with `E0277`).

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
  These five are the implemented method names.
- BiMaps distinguish pair intersection/difference from left/right restrictions,
  and checked try_union from eviction/replacement. `try_union`,
  `try_union_owned` and `inverse` are implemented; the others are proposed.
- Sequence concat is not set union; fiber concat is not relation pair union.
- Interval maps name the pointwise lift `merge_with` and the right-biased
  union `overlay`; `compose` on a set multimap is Boolean relation composition.

No universal Algebra<Collection> interface is implied. A public method needs a
signature and observation contract, not merely the same English verb elsewhere.

## Documentation authority

Maintained implementations, admitted naming decisions and new proposals have
different authority. Preserve raw inputs and historical evidence verbatim, and
label incompatible names through provenance rather than global search/replace.
Update current summaries and the registry together; a later proposal cannot
silently claim to change a published type or the CRATES standard. This review
provides targeted reconciliation, not a certification of every historical claim.
