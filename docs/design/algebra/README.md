---
id: FROST-ALG-INDEX
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Value domains and collection algebra

This is a formal-first refinement of the research corpus and prior review
artifacts, reconciled with `Layout F1a` Phases `E1` through `E5` (see the
[evidence manifest](../../../openspec/changes/unify-profiles-domains-intervals/evidence/README.md)
for tested commit receipts; the historical research supplement is archived in
git history under `docs/research/formal-models/`). Epic `frost-wlt` completed
the initial
five-package workspace split on 2026-11-14 ([crate split plan](../crate-split-plan.md));
Phase `E1` of the superseding `Layout F1a` ADR ([decisions](../decisions.md))
activated the uniform `frost-*` core workspace packages, including Tier 0
`frost-domain` (re-exported as `frost::domain`) and unified `WordCodec`/blanket
`IntKey` codecs, and [ADR-0020](../adr/0020-exotic-frozen-structures-activation.md)
activated the Phase `E5` exotic packages and features.

Phases `E2`, `E3`, and `E5` landed the families below. They are now
source-backed:

| Landed item | Chapter |
| --- | --- |
| Option A profile markers `Stored`, `Hashed<S>`, `Encoded` (`SetProfile`/`MapProfile`/`BagProfile`/`MultimapProfile`/`BimapSideProfile` + `FrozenMapEngine`), `Intervals`, `Inline<N>`; `*Profile<K>` traits; `MapProfile::Frozen<V2>` | [Frozen values](frozen.md#6-profiles-and-fixed-partners), [terminology](terminology.md) |
| `BatchContains`, `BatchValueRef`, `BatchMultimapSliceRef` | [Sets](sets.md#batch-reads) |
| `OrderedRange`, `OrderedBounds`, `range_by_bounds` | [Sets](sets.md#ordered-ranges) |
| Ordered, hashed, and encoded bags (`FrozenIntBag`, `IntBagBuildError`, `IntBagCountRepr`) with `u64` counts and Tier 1 `frost_core::BagCountOverflow` | [Bags](bags.md#landed-bag-family) |
| Sequence-fiber and set-fiber multimaps in CSR form (`Stored`, `Hashed<S>`, `Encoded`: `FrozenIntMultimap`, `FrozenIntSetMultimap`); `compose` | [Multimaps](multimaps.md#7-landed-multimap-family) |
| `BimapEngine`, `BimapSideProfile`, `EncodedBimapSide`, `PrefixBimapSide`, `EliasFanoBimapSide`, `MphfBimapSide` (`6x6` composable matrix), `BimapSideInspect::KeyView`, `SidePlanError::Invalid`, `BimapThaw`, `BimapError` | [BiMaps](bimaps.md#5-landed-bimap-family), [exotic structures](exotic.md) |
| `SnapshotValue` admission across stored, interval, overlapping-tree, encoded ranked, and Phase `E5` exotic families | [Frozen values](frozen.md#5-frozen-algebra-and-result-policy), [exotic structures](exotic.md) |
| Interval sets, interval maps, Allen 13-relation algebra, regions, integer bridge | [Intervals](intervals.md) |
| Overlapping interval trees (`FrozenIntervalTree`, `IntervalTree`, `EntryId`, `depth()`) in `frost-interval` and facade `frost::interval` | [Overlapping interval trees](interval-trees.md) |
| Shared ranked storage (`IntRankedKeys`, `RankIndex`, `IntRankedPolicy`, `IntRankedLedger`), `FrozenIntMap`, `PROBE-RANKED-01`/`PROBE-PACKED-06` benches, and `encoded_ranked_families` fuzz target | [Rust integration](rust-integration.md), [terminology](terminology.md) |
| Phase `E5` exotic frozen families: `Prefix` tries (`frost-trie`, `frost::prefix`), `EliasFano` and `FrozenRankSelectBitSet` (`frost-integer/succinct`, `frost::succinct`), `Mphf` exact collections (`frost-mphf`, `frost::mphf`), `FrozenLpmSet`/`FrozenLpmMap`/`BitPrefix` (`frost-interval/lpm`, `frost::lpm`, optional `ipnet-2`/`cidr-0_3`), and `frost-core::read::{PrefixCount, PrefixLookup, PrefixMapLookup, RankSelect}` | [Exotic structures](exotic.md), [Rust integration](rust-integration.md), [terminology](terminology.md) |

These items stay deferred or proposed: dual-host native `aarch64` + `x86_64`
`T33` calibration (`[spike-required]`, crossover constants provisional);
`LpmPolicy::fast_ipv4()` stride-table acceleration (`[spike-required]`);
nearest-neighbor interval distance queries (`preceding`/`following`/`nearest`
pending `AffineDomain::point_delta` rules); expression plans and views
(`SetView`, `MapView`, `BagView`); stored-map algebra; `BagMultiMap` and
weighted composition (`BAGREL-COMP`); and Phase `E6` families (keyless
`FrozenStaticFunc`, `crates/frost-filter` approximate membership filters, and
`Prefiltered<F, C>`). Phase `E6` is planned: no `crates/frost-filter` package
exists, and the four Phase `E6` law IDs remain reserved in
[catalog.json](catalog.json).
A chapter with `status: partial` mixes source-backed sections and proposed
sections, and each section says which it is.

Phase `E4` (tasks `T41`–`T44`) added no family. It finalized the facade
re-exports and prelude, verified `SnapshotValue` admission against the real
`SnapshotStore`, and consolidated the tests, benchmarks, and finite models of
the Phase `E0`–`E3` families. The `T45` single-revision release verification
has not run.

These chapters were written under an API-compatibility constraint that no longer
applies: the [decision of 2026-11-12](../decisions.md#api-compatibility-is-not-a-constraint-2026-11-12)
permits names, signatures, bounds and type parameters to change. Statements
here that an existing API is kept describe the text's baseline, not a
requirement on a refactor. Semantic contracts, including documented
native-wrapper semantics, are unaffected. [CRATES.md](../../../CRATES.md)
remains the standard for layout, dependency isolation, API obligations, tests,
and benchmarks.

## Read in this order

| Layer | Document | Question answered |
| --- | --- | --- |
| Abstract specification | [Formal model](formal-model.md) | What does implementation correctness mean? |
| Values and identity | [Domains](domains.md) | Which values are admitted, what identifies them, and which conversions preserve laws? |
| Collection carriers | [Sets](sets.md), [sequences / lists](sequences.md), [maps](maps.md), [bags](bags.md) | What is the denotation and operation-specific contract? |
| Relations and uniqueness | [Multimaps](multimaps.md), [BiMaps](bimaps.md) | What changes with fibers, witnesses, and two-sided uniqueness? |
| Ordered regions | [Intervals](intervals.md), [Overlapping interval trees](interval-trees.md) | How do disjoint interval sets/maps, Allen relations, regions, and overlapping interval trees behave over an ordered domain? |
| Exotic structures | [Exotic structures](exotic.md) | How do frozen prefix tries, succinct Elias-Fano and rank/select bitsets, exact MPHF collections, and LPM tables behave, and what stays reserved for Phase `E6`? |
| Ownership | [Frozen values](frozen.md) | What does freezing preserve, and what does it not guarantee? |
| Execution | [Computed sets](execution-and-computed-sets.md), [rewrite contracts](rewrite-contracts.md) | What may stream, short-circuit, be reordered, or require a snapshot? |
| Rust integration | [Capabilities and placement](rust-integration.md), [terminology](terminology.md) | How does this fit current Frost without a universal trait or new mandatory parameters? |
| Assurance | [Proof obligations](proof-obligations.md) | Which propositions have arguments, bounded tests, or unresolved implementation gates? |
| Prior art | [Prior-art survey](../../research/reports/value-domain-algebra-prior-art.md), [aliases](terminology.md#established-terms-recorded-as-aliases) | Which established theory does each construct match, and which sources were reread? |

The executable finite models live in
[`crates/frost-core/tests/formal_models`](../../../crates/frost-core/tests/formal_models/main.rs),
and the [contract catalog](catalog.json) registers stable names and law IDs
(earlier supplement inventories and review records are archived in git history).
Use the [collection algebra tags](../../../verification/catalog/README.md#collection-algebra-tags)
to select executable cases by family, for example `make test-group TEST_TAG=list-algebra`.
Open API, storage, and package-boundary design questions for implementing these
families are tracked under `Q-ALG-2` in the
[collection algebra implementation swarm](../../research/prompts/collection-algebra-implementation-swarm.md).

The prior-art survey of 2026-11-12 added four laws: `BAG-MONUS`,
`BIMAP-COMPAT`, `CLOSURE-STABLE` and `CTX-KEY`. It renamed nothing. Chapters
cite `SRC-…` ids from the [source catalog](../../research/SOURCES.md) and say
when a source was not reread.

The Phase `E2` alignment of 2026-12-08 added 21 laws and renamed nothing. The
[intervals chapter](intervals.md) states 16 (`IV-CANON`, `ISET-MINIMAL`,
`ISET-BOOLEAN`, `ISET-COUNT`, `ISET-STORE`, `IV-PHASE`, `IV-ATOMIC`,
`IMAP-POINT`, `IMAP-COALESCE`, `IMAP-RECOVER`, `IMAP-OWN`, `REGION-CYCLIC`,
`REGION-PRODUCT`, `REGION-SCOPE`, `BRIDGE-ROUND`, `BRIDGE-BOUND`), and the
other five are the unified core laws: `BATCH-PARITY` and `ORD-RANGE-PARITY`
in [sets](sets.md), `BAG-WIDTH-OVERFLOW` in [bags](bags.md), and
`REJECT-OWNERSHIP` and `PROF-ADDITIVE` in [frozen values](frozen.md).

The Phase `E3` alignment added 9 source-backed laws: 3 Allen
relation-algebra laws in [intervals](intervals.md) (`ALLEN-PARTITION`,
`ALLEN-CONVERSE`, `ALLEN-COMPOSE`) and 6 overlapping interval-tree laws in
[interval-trees](interval-trees.md) (`ITREE-BAG`, `ITREE-QUERY`,
`ITREE-DEPTH`, `ITREE-ID-PHASE`, `ITREE-ATOMIC`, `ITREE-SNAP`), and extended
`BAG-WIDTH-OVERFLOW` and `REJECT-OWNERSHIP` evidence to the landed encoded
ranked families (`T-RANKED_BAG-*`, `T-RANKED_MAP-*`, `T-RANKED_MULTIMAP-*`,
`T-OVERLAP_TREE-006`, `T-OVERLAP_TREE-011`). At that alignment their evidence
was Rust integration tests in the owning packages, not the finite models.

The Phase `E4` consolidation (task `T44`) added no law and renamed nothing; the
[contract catalog](catalog.json) still registers 61 laws. It added 12
finite-model cases (`T-FORMAL_MODELS-059`..`070`), for 70 curated cases. Twelve
of the 70 exercise real Frost types and 58 test pure reference models, so most
finite-model evidence is evidence about the reference definitions. The new
cases add finite-model and wrong-definition checks for bag, bimap, map,
multimap, sequence, set, frozen, and interval laws. They also give the Allen
laws `ALLEN-PARTITION` and `ALLEN-CONVERSE` and the interval-tree laws
`ITREE-BAG`, `ITREE-QUERY`, `ITREE-DEPTH`, and `ITREE-ID-PHASE` their first
finite-model evidence. `BAGREL-COMP` stays deferred for production engines
and is checked as mathematics only. [Proof obligations](proof-obligations.md)
maps each new case to its laws. The `SnapshotValue` admission evidence of
Phase `E4` is Rust tests and bounded Loom models, described in
[verification](../../verification.md#optional-loom-lane); it is not
finite-model evidence.

The Phase `E5` alignment adds [exotic.md](exotic.md) and 6 source-backed laws
(`PREFIX-COMMON`, `EF-SELECT`, `MPHF-EXACT`, `LPM-CANON`, `LPM-SPECIFICITY`,
and `LPM-INTERVAL-PARITY`), bringing the [contract catalog](catalog.json) to
67 registered laws and `crates/frost-core/tests/formal_models` to 76 curated
cases (`T-FORMAL_MODELS-071`..`076` paired with per-crate integration suites
in `frost-trie`, `frost-integer`, `frost-mphf`, and `frost-interval`). Four
Phase `E6` law identifiers (`STATIC-FUNC-DOMAIN`, `FILTER-NO-FN`,
`FILTER-NON-SET`, `PREFILTER-EXACT`) remain reserved and unimplemented.

## The core separation

```text
Value domain: admissible values
Key domain: logical identity of selected values
Collection carrier: arrangement, multiplicity, order and uniqueness
Representation invariant: validity of one physical encoding
Operation contract: preconditions, denotation and observable behavior
Evaluation context: compatible domains, dictionaries, revisions and request data
Execution plan: an implementation of a terminal under that contract
Frozen lifecycle: access/ownership restrictions, not another carrier
```

No step implies the next. A valid value need not be a key. A key type need not
be enumerable. A finite universe does not make bag recursion terminating.
A frozen index need not be fresh. A valid BiMap does not admit arbitrary union.

## Scope and authority

For implemented behavior, the source, rustdoc, and actual tests at the pinned
revision remain authoritative. Within this proposed refinement, this index and
catalog name the domain-specific contracts. The existing
[collection integration guide](../collection-algebra.md) retains its research
history and selected names; [general set algebra](../proposals/set-algebra.md) retains its
more detailed expression proposal. Conflicts are recorded, not silently solved
by renaming an implemented type.

Public naming and lifecycle partners are governed by the
[2026-12-01 ADR](../decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01)
(`FrozenMultimap`/`MutableMultimap`, `FrozenSetMultimap`/`MutableSetMultimap`,
`FrozenBimap`, `MutableOrderedBimap`/`MutableHashBimap`, and
`FrozenList`/`MutableList`; all implemented since Phase `E2`), superseding the
earlier 2026-11-09 research
selections (`SeqMultiMap`, `SetMultiMap`, `MutableBiMap`, `FrozenBiMap`;
`BagMultiMap` remains deferred and earlier `MutableSeqMultiMap` spellings
remain historical). Research originals, archived patches, and historical logs
are evidence, not instructions.

A successful finite model is not a Lean/Kani proof, a Rust compilation result,
a Miri ownership result, or a benchmark. This revision has no measured engine
speedup and introduces no authorization, symbolic-execution, or storage engine.
