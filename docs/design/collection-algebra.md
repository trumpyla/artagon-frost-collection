---
id: FROST-DESIGN-COLLECTION-ALGEBRA
kind: proposal
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Collection algebra research integration

Status: research integration and roadmap, written as a proposal on 2026-11-09
against source revision `82becb9`. This document implements nothing. Since
then, Phases `E2`, `E3`, and `E5` of the `Layout F1a` plan implemented part of
the roadmap, and Phase `E4` finalized the facade and consolidated the
verification of the `E0`–`E3` families without adding one. The section
[Implementation status after Phase E5](#implementation-status-after-phase-e5)
says which part. Phase `E6` (probabilistic filters in `crates/frost-filter`,
`Prefiltered`, and keyless `FrozenStaticFunc`) remains planned and
unimplemented. The remaining text is kept as written, and its statements that a
family is unimplemented describe the 2026-11-09 baseline.

This synthesizes the supplied Frost1 and Frost2 research reports (archived in
git history under `docs/reviews/supplied/` along with their curated survey,
implementation notes, and integration audit). Those historical inputs are
evidence, not instructions or current project policy. The active
[research corpus](../research/README.md) and
[source catalog](../research/SOURCES.md) record what each primary source was
checked for and its limits.

Frost2 refers to a research template and a standalone research document that
were not supplied; neither was recovered. The current
[research prompt template](../research/templates/research-prompt.md) is new
work, not a recovered copy.

Both reports recommend separating logical collection semantics from storage and
execution. That fits the current [architecture](architecture.md),
[Frozen API guide](../../crates/frost-core/docs/frozen-api.md), and
[general set-algebra proposal](proposals/set-algebra.md).

## Formal refinement added after the research integration

The [formal model](algebra/formal-model.md) and [value-domain contract](algebra/domains.md)
now specify a common refinement framework before the
[collection-specific chapters](algebra/collection-models.md). They distinguish
valid values, logical identity, representation invariants, closure, observable
behavior and source context. [The catalog](algebra/catalog.json) registers the
terms and obligations; [proof obligations](algebra/proof-obligations.md) records
bounded evidence (point-in-time reviews are archived in git history).

The formal chapters began as proposed contracts. The historical synthesis
below remains provenance; its selected names are retained. The specification
uses `absolute_difference` for bag counts and recommends `difference_by_key`
for map restriction. `absolute_difference` is now the implemented bag method
name; `difference_by_key` is still a recommendation. Neither spelling renames
an existing public method.

## Implementation status after Phase E5

Tasks `T21`–`T24` (Phase `E2`), `T31`–`T34` (Phase `E3`), `T41`–`T45` (Phase
`E4`), and `T51`–`T55` (Phase `E5`) are source-backed. The chapter in the last
column states the landed contract and its test evidence. Package roles are in
[CRATES.md](../../CRATES.md); this table does not repeat them.

| Roadmap item | State | Chapter |
| --- | --- | --- |
| Profile markers `Stored`, `Hashed<S>`, `Encoded`, `Intervals`, `Inline<N>`, `Prefix`, `EliasFano`, `Mphf` and the Option A `*Profile<K>` traits, with `MapProfile::Frozen<V2>` | Source-backed | [Terminology](algebra/terminology.md#profile-markers-and-family-aliases), [frozen values](algebra/frozen.md#6-profiles-and-fixed-partners), [exotic structures](algebra/exotic.md) |
| Batch reads `BatchContains`, `BatchValueRef`, `BatchMultimapSliceRef` | Source-backed | [Sets](algebra/sets.md#batch-reads) |
| Ordered range arguments `OrderedRange`, `OrderedBounds`, `range_by_bounds` | Source-backed | [Sets](algebra/sets.md#ordered-ranges) |
| Bag family with five count operations and `BagCountOverflow` | Source-backed | [Bags](algebra/bags.md#landed-bag-family) |
| Sequence-fiber and set-fiber multimaps in CSR form; `compose` over `MultimapSliceRef` | Source-backed | [Multimaps](algebra/multimaps.md#7-landed-multimap-family) |
| `BimapEngine`, `BimapSideProfile` (`6 x 6 = 36` composable sides), `BimapThaw`, `BimapError`; `try_union`, `inverse` | Source-backed | [BiMaps](algebra/bimaps.md#5-landed-bimap-family), [exotic structures](algebra/exotic.md) |
| `SnapshotValue` payload admission | Source-backed | [Frozen values](algebra/frozen.md#5-frozen-algebra-and-result-policy), [exotic structures](algebra/exotic.md) |
| Interval sets, interval maps, regions, integer-interval bridge | Source-backed | [Intervals](algebra/intervals.md) |
| Encoded integer maps and bags (`FrozenIntMap`, `FrozenIntBag`), `Encoded` multimaps (`FrozenIntMultimap`, `FrozenIntSetMultimap`) and bimap sides (`EncodedBimapSide`) over shared ranked storage | Source-backed (Phase `E3`). The `IntRankedPolicy::auto()` crossover constants are provisional until the `T33` dual-host calibration runs | [Bags](algebra/bags.md#landed-bag-family), [multimaps](algebra/multimaps.md#7-landed-multimap-family), [BiMaps](algebra/bimaps.md#5-landed-bimap-family), [Rust integration](algebra/rust-integration.md) |
| Allen 13-relation algebra and overlapping interval trees (`FrozenIntervalTree`, `IntervalTree`) | Source-backed (Phase `E3`) | [Intervals](algebra/intervals.md), [overlapping interval trees](algebra/interval-trees.md) |
| Facade re-exports and prelude, `SnapshotStore` admission of the landed frozen families, and consolidated zero-allocation, footprint, benchmark, and finite-model evidence | Verified in Phase `E4`; no new family | [Verification](../verification.md#phase-e4-local-gate-record), [proof obligations](algebra/proof-obligations.md) |
| Prefix tries (`frost-trie`, `Prefix`), runtime minimal perfect hashing (`frost-mphf`, `Mphf`), succinct `EliasFano` and `FrozenRankSelectBitSet` (`frost-integer/succinct`), and canonical `BitPrefix`/LPM tables (`frost-interval/lpm`, optional `ipnet-2`/`cidr-0_3`) | Source-backed (Phase `E5`, [ADR-0020](adr/0020-exotic-frozen-structures-activation.md)). `LpmPolicy::fast_ipv4()` stays deferred `[spike-required]` | [Exotic structures](algebra/exotic.md), [verification](../verification.md#phase-e5-exotic-verification-summary) |
| Map merge, alignment, joins, `difference_by_key`, `MapView` | Proposed; deferred by [ADR-0017](adr/0017-pre-e2-proposal-scope-and-gat-map-join.md) | [Maps](algebra/maps.md) |
| Expression views `SetView`, `BagView`, `IntSetExpr` | Proposed | [Sets](algebra/sets.md), [set-algebra proposal](proposals/set-algebra.md) |
| Bag-valued multimap and weighted composition | Deferred | [Multimaps](algebra/multimaps.md) |
| Bimap composition, pair intersection and difference, restrictions | Proposed | [BiMaps](algebra/bimaps.md) |
| Approximate membership filters (`crates/frost-filter`), `Prefiltered`, and keyless `FrozenStaticFunc` (Phase `E6`) | Planned. No `crates/frost-filter` package, filter type, or `FrozenStaticFunc` exists | [Exotic structures](algebra/exotic.md#6-planned-phase-e6-reservations-not-implemented) |

The landed families live in `Layout F1a` packages (`ADR-0015`, `ADR-0020`:
`11+1` active packages, adding `frost-trie` and `frost-mphf` in Phase `E5`). No
package per ordinary algebra was created, so the package-name alternatives
recorded below (`frost-bags` and `frost-bag`, and so on) were not used.

## Package layout and naming

Frost is a Cargo workspace. Users depend on `frost-collections`, imported as
`frost`, which re-exports the internal `Layout F1a` packages (`frost-domain`,
`frost-core`, `frost-stored`, `frost-adapters`, `frost-integer`,
`frost-concurrent`, and `frost-interval`, with inline raw storage isolated in
`frost-buf`; see [decisions](decisions.md), [CRATES.md](../../CRATES.md), and
the historical [crate split plan](crate-split-plan.md)). Frost1
assumed a different `crates/frost-*` split with a `frost-api` facade and
packages per algebra; that crate list was not adopted. A new package for a
proposed family needs its own design record. See
[design decisions](decisions.md#research-corpus-and-rationale-2026-11-09).

The reports disagree on package names: Frost1 uses `frost-bags`,
`frost-multimaps`, and `frost-bimaps`; Frost2 uses `frost-bag`,
`frost-multimap`, and `frost-bimap`. Both lists are preserved as alternatives.
No package was created for those families: Phase `E2` implemented them inside
the existing `Layout F1a` packages. A future proposal for a new package should
pick one rule (for example, singular names for collection domains) and apply
it to every domain at once. Suggested names are responsibility boundaries, not
public namespaces.

## Naming dispositions

These decisions preserve the current API and name distinct contracts. The
decisions themselves implement nothing; the multimap and bimap rows name
families that Phase `E2` later implemented. The report spellings below are
historical alternatives, not additional public names.

| Area | Disposition | Contract and limit |
| --- | --- | --- |
| Map lookup | Retain `LookupRef<Q>` instead of report names `MapGet<Q>` or `Get<Q>` | Returns the stored key and value; each implementation defines its query relation. |
| Set lookup | Retain `SetContains<Q>` and `SetGet<Q>` instead of historical `Contains<Q>` and set `Get<Q>`, respectively | Membership does not promise a reference; retrieval returns the stored representative. |
| Ordered map traversal | Retain `Entries` plus `OrderedEntries` instead of `SortedMapEntries` | Together they promise ascending key traversal; `OrderedEntries` also provides both endpoints. |
| Multimap fibers | Adopt `FrozenMultimap`/`MutableMultimap` (sequence fibers) and `FrozenSetMultimap`/`MutableSetMultimap` (set fibers) per the [2026-12-01 ADR](decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01), superseding the earlier 2026-11-09 research names `SeqMultiMap` and `SetMultiMap` (and rejecting `ListMultiMap`); `BagMultiMap` remains deferred | Implemented in Phase `E2`. Sequence fibers preserve order and duplicates without implying linked-list storage. Fiber semantics and the landed contract are in [multimap algebra](algebra/multimaps.md). |
| Bimap lifecycle | Adopt `FrozenBimap` and concrete mutable partners `MutableOrderedBimap`/`MutableHashBimap` per the [2026-12-01 ADR](decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01), superseding the earlier 2026-11-09 research spellings `MutableBiMap` and `FrozenBiMap` | Implemented in Phase `E2`. `FrozenBimap` is structurally immutable; conflict and failure contracts follow [bimap algebra](algebra/bimaps.md). |
| Bag lifecycle | `FrozenBag`/`MutableBag` per the same ADR | Implemented in Phase `E2`; counts are `u64` and overflow returns `BagCountOverflow`. See [bag algebra](algebra/bags.md). |
| Interval families | `FrozenIntervalSet`/`IntervalSet`, `FrozenIntervalMap`/`IntervalMap`, `RawIntervalMap` per the same ADR | Implemented in Phase `E2`. See [interval algebra](algebra/intervals.md). |
| Integer sets | Retain implemented `FrozenIntSet`; keep proposed `IntSetExpr`, `FrozenIntSetView`, and `PersistentIntSet` distinct | Respectively: owned eager set, borrowed algebra query, validated borrowed storage view, and owned persistent set. The last three remain unimplemented. |

Epic `frost-wlt` closed on 2026-11-14 with the approved
`frost-collections-<domain>` workspace layout
([crate split plan](crate-split-plan.md#1-decisions), D4). Package boundaries
and names for future algebra families remain open under `Q-ALG-2`
([collection algebra implementation swarm](../research/prompts/collection-algebra-implementation-swarm.md)).
The formal refinement recommends `difference_by_key`; accepting a concrete API
still requires its own design gate.

## Distinct logical contracts

| Domain | Proposed operations | Required distinction |
| --- | --- | --- |
| Set | Union, intersection, difference, symmetric difference | Membership and stored-representative provenance are separate observations. |
| Map | Merge with a resolver, inner/outer join, difference by key | A join retains both values; a merge explicitly chooses or creates one value. |
| Sequence | Concatenation, zip, product, sorted merge, transformation | Preserve occurrence order and duplicates; projection to a set or bag is explicit. |
| Bag | Additive sum, max-union, min-intersection, truncated subtraction, absolute difference | Count multiplicity separately from membership; distinguish sum from max-union. |
| Multimap | Pair algebra, grouping, joins, projections | Sequence-, set-, and bag-valued fibers have different order and duplicate laws. |
| Bimap | Pair intersection/difference, checked merge, composition | Both projections must stay unique; ordinary pair union is not closed over bimaps. |
| Prefix index | Exact lookup, prefix scan, matching prefixes, longest prefix | Prefix matching is a specialized query capability, not ordinary map union. |

For a bag with multiplicities `a(x)` and `b(x)`, the candidate definitions are
`sum = a + b`, `max_union = max(a, b)`, `intersection = min(a, b)`,
`difference = a.saturating_sub(b)`, and `absolute_difference = abs_diff(a, b)`. The older bag spelling
`symmetric_difference` denotes this count operation, not associative set XOR.
An additive count overflow must be reported explicitly. Saturation is part of
the subtraction definition, not an implicit overflow policy for addition.
`max_union`, `intersection`, truncated difference, and absolute difference
cannot exceed the larger input count. Counts, distinct-element counts, and
address-sized lengths are separate queries. A compressed bag stores one
representative and a count; it cannot reproduce the identities of multiple
equal occurrences supplied at construction.

Map overlap should preserve the left stored key. An inner join conceptually
yields `(&K, &VL, &VR)`. A merge resolver explicitly determines the output value;
right-only entries retain right representatives. Difference by key keeps only
left entries whose key is absent on the right. Resolver invocation count,
evaluation order, owned output type, and panic behavior require an API design
before implementation. The reports differ here: Frost1 invokes its resolver
only on collisions, while Frost2's examples pass optional values for every key
and one example unwraps a missing value, which would panic. The research
snippets are not compile-tested APIs.

Bimap merge must validate conflicts on both sides. For example, combining
`{alice -> 1}` with `{alice -> 2}` or `{bob -> 1}` cannot yield an ordinary
bimap union. A checked merge should report the conflict and preserve the input
versions on an ordinary returned error. Destructive replacement, a resolver,
and relation-valued output are distinct operations. Panic and allocation-failure
guarantees need explicit design rather than an implied transactional promise.
Composition of two partial bijections whose middle domains align is again a
partial bijection.

## Capabilities and observable behavior

Lookup, traversal, sorted traversal, multiplicity, and reconstruction should be
independent capabilities. A generic lookup may need the stored key as well as
the value. Stable insertion order does not authorize a sorted merge. Borrowed
lookup must remain available without imposing `Clone` or `Default` on elements.

The reports invent capability names. Proposals must map them to the existing
traits in [`read`](../../crates/frost-core/src/read.rs) rather than silently renaming public APIs:

| Report name | Existing Frost capability | Note |
| --- | --- | --- |
| `MapGet` (Frost1), `Get` (Frost2) | `LookupRef<Q>` with `MapTypes`, or `SetGet<Q>` for sets | `LookupRef` already returns the stored key and value |
| `Contains` (Frost2) | `SetContains<Q>` | Promises no stored reference |
| `MapEntries`, `Entries` | `Entries` | Already shares `MapTypes` with lookup and mutation |
| `SortedMapEntries` | `Entries` plus `OrderedEntries` | Together promise ascending traversal; `OrderedEntries` provides endpoints |
| `Len` | `Len`; `Cardinality` for `u64` counts | Counts are never truncated to `usize` |
| `BagCount` | None as a trait; the bag types have inherent `count` and `total_count` | Implemented in Phase `E2` as inherent methods, not as a shared capability trait |
| `PrefixIndex` | `PrefixCount<Q>`, `PrefixLookup<Q>`, `PrefixMapLookup<Q>` | Implemented in Phase `E5` (`frost-core::read`, backed by `frost-trie`) |
| Succinct order statistics (not named in the reports) | `RankSelect<K>` | Implemented in Phase `E5` (`frost-core::read`, backed by `frost-integer/succinct`) |
| Bulk lookup (not named in the reports) | `BatchContains<Q>`, `BatchValueRef<Q>`, `BatchMultimapSliceRef<Q>` | Implemented in Phase `E2`; each equals the scalar method per query |
| Fiber lookup of a multimap | `MultimapSliceRef<Q>` | Implemented in Phase `E2`; returns a borrowed slice, empty for an absent key |
| `difference_by_key` (Frost1), `difference_keys` (Frost2) | None | Formal refinement recommends `difference_by_key`; no implemented API is renamed |

Ordinary families continue to keep the first equivalent key or element and the
last map value. Borrowed union and intersection keep left representatives.
Native wrappers keep their documented native behavior. New bag, multimap, and
bimap contracts must state representative selection independently of equality
and order. Tests should use keys with observable metadata ignored by equality.

Borrowed entries, decoded integer values, and lending byte-key streams remain
separate access models. The implemented [integer profile](../../crates/frost-integer/docs/integer-sets.md)
reconstructs values; it cannot fabricate stored references. Its shared storage
and explicit Chunked policy do not implement lazy collection expressions. Typed
integer domains stay separate, and identifiers from independently versioned
dictionaries are not interchangeable.

No optimizer may infer that membership-equivalent rewrites preserve the full
result. Representative provenance, traversal order, resolver calls, and panic
behavior are observable. A callback's `Fn` bound does not prove that it is
pure, and a semantic law does not prove that an arbitrary callback obeys it.
The existing [set-algebra counterexamples](../../verification/archive/set-algebra/README.md)
(and the archived generic set-algebra review in git history) remain constraints
on reassociation and cancellation. Multi-source joins also
need an explicit compatibility contract for key equivalence and ordering.

## Corrections to the supplied sketches

The raw reports keep these errors. Curated documents and future proposals must
not copy them.

| Supplied sketch | Problem | Disposition |
| --- | --- | --- |
| Frost1 `FrozenBiMap::try_insert(&mut self, ...)` | Mutation on a frozen type contradicts frozen semantics | Put insertion on a mutable bimap (implemented as `MutableOrderedBimap` and `MutableHashBimap`); frozen algebra consumes or borrows and returns a new value. See the [Frozen API guide](../../crates/frost-core/docs/frozen-api.md#11-proposals-not-current-api). |
| Frost1 `#[derive(Hash, Eq, PartialEq)]` key whose equality "depends only on `logical_id`" | Derived traits compare and hash every field, including `display` | Write `PartialEq`, `Eq`, and `Hash` by hand over the same fields. The README's [representative example](../../crates/frost-collections/README.md#contracts-that-matter) is a compiled doctest. |
| Lookup traits over unconstrained `Q` (`MapGet<Q>`, `get_by_left<Q>`, `get_left<Q: ?Sized>`) | No relation ties `Q` to the stored key, so an implementation cannot look anything up correctly | Keep the relation on each implementation, as `LookupRef` does. Do not add a blanket `Borrow` bound that excludes `Equivalent`-style backends. |
| Frost1 `model_inner_join(a: &BTreeMap, b: &BTreeMap) -> Vec<(&K, &A, &B)>` | Two reference inputs and no `self`: lifetime elision fails, so the sketch does not compile | Name the lifetimes explicitly. Treat every report snippet as a sketch until compiled. |
| N-ary sorted operations described as total-input-linear | The upstream bound hides stream count and key length | See [n-ary merge cost](#n-ary-sorted-merge-cost). |
| Frost1 facade feature table (`serde`, `roaring`, `integer-sets`) | Conflicts with versioned feature names such as `serde-1`, `roaring-0_12`, and `int-set` | Historical proposal only; never copy into `Cargo.toml`. |
| Frost2 commands and CI skeleton (`--workspace`, `-p frost-*`, `dtolnay/rust-toolchain@stable`, unpinned nightly) | Assumes packages that do not exist and an unpinned toolchain | Use the root Makefile and the pinned Rust 1.99.1 toolchain; nightly is for Miri and diagnostics only. |
| Frost2 "no explicit target restrictions were given" | The repository pins Rust 1.99.1, edition 2024, and a `no_std` core with `alloc` and `std` features | Restore the actual constraints in every derived document. |
| Frost2 crate version, license, and release-date table | Unverified and mutable | Recheck against current upstream releases before relying on it. |
| Report statements that a document, template, or ZIP "is available" | Those linked files were not supplied or recovered | Recorded as missing in the integration audit. |

## N-ary sorted merge cost

Both reports cite `fst`'s statement that its map and set operations run in
`O(n1 + n2 + ...)` with memory proportional to the number of streams. That is
**documented upstream** for `fst` 0.4.7. The implementation in
[`src/raw/ops.rs`](https://docs.rs/fst/0.4.7/src/fst/raw/ops.rs.html) (read
2026-11-09) merges streams through a `BinaryHeap` of slots, each holding the
stream's current key as owned bytes. Union and intersection pop the least key,
pop every slot with an equal key, and refill each popped stream.

**Derived reasoning** (this guide's interpretation, not upstream wording). Let
`k ≥ 0` be the number of streams, `N ≥ 0` the total number of input keys, and
`L ≥ 0` the maximum key length in bytes. Assume each stream is already sorted.

- Initialization primes every stream once: `O(k)` work and `k` stream
  advances, even when every stream is empty.
- A binary heap of at most `k` slots costs `O(log(k + 1))` comparisons per push
  or pop. The `+ 1` keeps the factor positive for a single stream (`k = 1`);
  with `k = 0` there are no keys to merge.
- Each input key is pushed and popped once. A byte-slice comparison costs
  `O(L + 1)`, and copying a key into its slot costs `O(L + 1)`; the `+ 1`
  covers empty keys, which still cost constant work.

Total merge work is therefore `O(k + N · (L + 1) · log(k + 1))`, **plus** the
cost of advancing and decoding each input stream and any I/O, which this bound
does not include. The merge's own workspace is `O(k · (L + 1))` bytes for the
slots and their key buffers, separate from whatever state each input stream
keeps internally. Treating `k` and `L` as bounded constants reduces the work to
`O(N)`; that fixed-fan-in reading is ours. The upstream documentation states
only `O(n1 + n2 + ...)` and memory proportional to the number of streams.

Frost must not transfer the upstream bound to its own algorithms. A Frost n-ary
plan states its own variables: source count, comparison cost, workspace,
decoding, and I/O. Binary sorted merges over in-memory families remain
`O(n + m)` comparisons; the existing ordered kernel's seeking strategy is
documented in [set operations](../../crates/frost-stored/docs/set-operations.md).

## Execution and ownership boundaries

Start with a simple semantic implementation before specialized kernels. A later
planner may choose sorted merge, smaller-side probing, or a native bitmap
operation when capabilities justify it. Count and predicate terminals should
use scalar kernels where available; collecting members is a separate operation.
Prepared indexes, temporary allocations, and caching must have explicit owners
and costs. A reusable expression does not imply cached results, and laziness
does not imply bounded work or memory.

Consuming operations may reuse owned storage when a backend permits it, with
documented representative, drop, and panic behavior. Persistence and concurrency
are separate choices: immutable sharing must preserve every retained version;
live per-key access does not establish a coherent whole-collection snapshot.
The existing [snapshot publication contract](../../crates/frost-concurrent/docs/snapshots.md) continues to govern
whole-value publication and retry callbacks.

Encoded integer maps and rank indexes landed in Phase `E3` with their own
codec, cardinality, ownership, and query contracts; see the
[integer profile](../../crates/frost-integer/docs/integer-sets.md).
Select-capable succinct sets, FST streams, and radix/prefix indexes remain
specialized proposals that need the same four contracts. No feature may silently change an ordinary family's type,
representation, hasher, public bounds, or frozen partner.

## Implementation sequence and acceptance gates

1. Specify map lookup/traversal and join/merge contracts first. Settle stored-key
   provenance, resolver types and call counts, ordering, and materialization.
2. Build small reference models and exhaustive finite cases before typed views.
   Use standard maps for joins and bag counts, pair sets for set-valued multimaps,
   sequences for ordered fibers, and two maps for bimap inverse consistency.
3. Add one collection domain at a time in the owning workspace package. Require
   non-Clone/non-Default examples, borrowed queries, partial-iterator checks,
   overflow and conflict tests, and documented returned-error/panic behavior.
4. Add sorted/hash/native execution only with differential equivalence to the
   reference model. Record construction, staging, allocation, destruction, and
   output timing boundaries; retain slower benchmark observations.
5. Add persistent or concurrent variants only with retained-version ownership
   tests and relevant Miri or scheduler-model checks. State bounds and the exact
   production code each model executes.

Steps 2 and 3 are complete for bags, sequence-fiber and set-fiber multimaps,
bimaps and the interval families (Phase `E2`), for the encoded ranked
families and overlapping interval trees (Phase `E3`), and for the Phase `E5`
exotic frozen families (`Prefix`, `EliasFano`, `FrozenRankSelectBitSet`,
`Mphf`, and canonical `BitPrefix`/LPM tables). Phase `E5` expanded the
reference models to 76 finite-model cases (`T-FORMAL_MODELS-001`..`076`); see
[proof obligations](algebra/proof-obligations.md). Step 1 is open for stored
maps (ADR-0017), step 4 is open for the proposed expression plans, and step 5
is open for every new family. Phase `E4` also verified whole-value snapshot
publication of the landed frozen families, extended to Phase `E5` exotic
frozen types through local `SnapshotValue` / `SnapshotBimapSide` impls. That
is the existing snapshot contract; it is not a persistent or concurrent
variant of a family.

The selected names above are settled; other proposed signatures and semantics
remain open design questions. The [research index](../research/README.md) lists
the active follow-up prompts, and the
[collection algebra implementation swarm](../research/prompts/collection-algebra-implementation-swarm.md)
(`Q-ALG-2`) tracks the open API, storage, and package-boundary design choices.
This integration preserves the reports' full content and records a compatible
roadmap; it does not advertise those APIs as available or claim that research
sketches passed the library's verification suite.
