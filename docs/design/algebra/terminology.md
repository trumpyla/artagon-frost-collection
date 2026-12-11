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
| Profile marker | `Stored`, `Hashed<S>`, `Encoded`, `Intervals`, `Inline<N>`, `Prefix`, `EliasFano`, `Mphf` | Implemented; see the profile table below |
| Compressed radix trie (prefix index) | `Prefix`, `FrozenPrefixSet`, `FrozenPrefixMap`, `PrefixBimapSide`, `PrefixKey`, `PrefixCount`/`PrefixLookup`/`PrefixMapLookup` | Implemented in Phase `E5` (`frost-trie`, `frost::prefix`); see [exotic structures](exotic.md#2-prefix-tries-prefix-profile-frost-trie) |
| Succinct Elias-Fano monotone index | `EliasFano`, `FrozenEliasFanoSet`, `FrozenEliasFanoMap`, `EliasFanoBimapSide`, `RankSelect` | Implemented in Phase `E5` (`frost-integer/succinct`, `frost::succinct`); see [exotic structures](exotic.md#3-succinct-monotone-sets-and-rankselect-bitsets-frost-integersuccinct) |
| Rank/select superblock bitset | `FrozenRankSelectBitSet`, `RankSelectLayout`, `ProbeCounts`, `CapacityExceeded` | Implemented in Phase `E5` (`frost-integer/succinct`, `frost::succinct`); `universe_len <= u32::MAX` |
| Minimal perfect hash collection | `Mphf`, `MphfIndex`, `MphfPolicy`, `MphfError`, `FrozenMphfSet`, `FrozenMphfMap`, `MphfBimapSide` | Exact Phase `E5` collections under `frost::mphf` |
| Canonical bit prefix and LPM table | `BitPrefix`, `Ipv4Net`, `Ipv6Net`, `BitNet`, `FrozenLpmSet`, `FrozenLpmMap`, `BatchLpm`, `LpmPolicy` | Implemented in Phase `E5` (`frost-interval/lpm`, `frost::lpm`); `LpmPolicy::fast_ipv4()` deferred `[spike-required]` |
| Keyless static function | `FrozenStaticFunc`, `StaticFunction` | Phase `E6` evaluation guaranteed on the build domain |
| Approximate membership filter | `FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`, `FrozenXor16`, `FrozenBlockedBloom`, `MayContain` | Phase `E6` possible membership with no false negatives on build keys |
| Verified prefilter | `Prefiltered` | Phase `E6` wrapper that preserves exact membership and lookup |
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
| `Prefix` | `prefix` | `FrozenPrefixSet`, `FrozenPrefixMap`, and `PrefixBimapSide`; frozen-only (no mutable partner, bag, or multimap, `E0277`) |
| `EliasFano` | `succinct` | `FrozenEliasFanoSet`, `FrozenEliasFanoMap`, and `EliasFanoBimapSide`; frozen-only (no mutable partner, bag, or multimap, `E0277`) |
| `Mphf` | `mphf` | `FrozenMphfSet`, `FrozenMphfMap`, and `MphfBimapSide`; frozen-only (no mutable partner, bag, or multimap, `E0277`) |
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
`MutableOrderedBimap` and `MutableHashBimap`. The six bimap-side profiles
(`Stored`, `Hashed<S>`, `Encoded`, `Prefix`, `EliasFano`, `Mphf`) compose
across crates into a `6 x 6 = 36` frozen bimap matrix. A frozen-only profile
implements no `Mutable*Profile` trait (`Encoded`, `Prefix`, `EliasFano`, and
`Mphf` reject every `Mutable*` alias with `E0277`).

## Exotic structure terminology (Phases `E5` and `E6`)

- **`BitPrefix`:** A canonical `(addr, prefix_len)` pair over an `M`-bit
  address space (`Ipv4Net`, `Ipv6Net`, `BitNet<W>`) where `prefix_len <= M`
  and every host bit below the leading `prefix_len` bits is zero. Checked
  constructors reject non-zero host bits; masking constructors clear them
  explicitly.
- **LPM specificity:** Partial order on matching prefixes of an address by
  `prefix_len`: a prefix with larger `prefix_len` is strictly more specific
  and wins `longest_match`; `all_matches` yields all matching prefixes in
  strictly descending `prefix_len` order while exact prefix membership
  (`SetContains<P>`) stays distinct from address coverage (`contains_addr`).
- **Compressed radix trie:** A flat depth-first preorder trie using `u32`
  node/edge indices and one contiguous byte arena for compressed multi-byte
  edge labels (`frost-trie`), so keys with a shared prefix occupy one
  contiguous value slice in byte-lexicographic order.
- **Elias-Fano:** A succinct monotone-sequence encoding (`frost-integer/succinct`)
  that shifts sorted `MachineWord` keys by `base = min(S)`, stores the
  `l = floor(log2(span / n))` lowest bits packed densely, and encodes the
  high-bit gaps in unary inside a rank/select bitset.
- **Minimal perfect hash function (MPHF):** A collision-free bijection
  `MphfIndex` from a fixed `n`-key build set onto `{0, …, n - 1}` with zero
  empty slots (`frost-mphf`). `FrozenMphfSet` and `FrozenMphfMap` pair the
  index with the stored keys to verify exact membership (`0` false positives).
- **Rank/select superblock:** A fixed 512-bit (`8` `u64` words) aligned block
  carrying a `u32` cumulative 1-bit prefix count, paired with two-level
  dense/sparse select block descriptors (`S = 1,024` matching bits per block,
  dense threshold `<= 1,024` aligned superblocks) so `rank` reads at most `9`
  array entries and `select` reads at most `20` within `universe_len <= u32::MAX`.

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
- Maps distinguish collision-only `union_with`, all-key `align_with` (over
  `Aligned<&V, &U>`), `merge_left`/`merge_right`, joins, and
  `difference_by_key`/`intersection_by_key` (`ADR-0027`; `difference_keys`/
  `intersection_keys` are historical alternatives).
- Bags distinguish sum, max_union, intersection, difference, absolute_difference.
  Historical bag symmetric_difference means absolute difference, not XOR laws.
  These five are the implemented method names.
- BiMaps distinguish pair intersection/difference from left/right restrictions,
  and checked try_union from eviction/replacement. `try_union`,
  `try_union_owned` and `inverse` are implemented; the others are proposed.
- Sequence concat is not set union; fiber concat is not relation pair union.
- Interval maps name three-way alignment `align_with` (keeping crate-private
  `lift_with` for `ProductSet::complement`), collision-only aggregation
  `union_with`, and right-biased union `overlay` (`ADR-0027`); `compose` on a
  set multimap is Boolean relation composition.

No universal Algebra<Collection> interface is implied. A public method needs a
signature and observation contract, not merely the same English verb elsewhere.

## Documentation authority

Maintained implementations, admitted naming decisions and new proposals have
different authority. Preserve raw inputs and historical evidence verbatim, and
label incompatible names through provenance rather than global search/replace.
Update current summaries and the registry together; a later proposal cannot
silently claim to change a published type or the CRATES standard. This review
provides targeted reconciliation, not a certification of every historical claim.
