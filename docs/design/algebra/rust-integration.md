---
id: FROST-ALG-RUST
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Rust capabilities, type names and implementation placement

This document maps the specification to inspected source (`reviewed_base`
`27b1439` for the original pre-refactor algebra audit, reconciled through
`Layout F1a` Phases `E1` through `E5`;
see the [evidence manifest](../../../openspec/changes/unify-profiles-domains-intervals/evidence/README.md)
and machine-generated `frost-receipt/v1` receipts under
`openspec/changes/unify-profiles-domains-intervals/evidence/receipts/`, starting
with the [Phase E1 receipt](../../../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E1/de99ee4.json)). Epic
`frost-wlt` migrated the repository on 2026-11-14 to a Cargo workspace
([crate split plan](../crate-split-plan.md)), subsequently evolved under
`Layout F1a` [ADR-0015](../adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md)
and Phase `E5` activation
[ADR-0020](../adr/0020-exotic-frozen-structures-activation.md)
([decisions](../decisions.md), [CRATES.md](../../../CRATES.md)) governs `12+1` active
packages. The facade is `frost-collections` (library `frost`). Tier 0 contains
`frost-domain` and `frost-buf`. Tier 1 contains `frost-core`. Tier 2 contains
`frost-stored`, `frost-adapters`, `frost-integer`, `frost-concurrent`,
`frost-interval`, `frost-trie`, `frost-mphf`, and `frost-filter`.
`frost-test-support` is dev-only.

## Preserve existing capability boundaries

| Existing capability | Formal role | Do not infer |
| --- | --- | --- |
| ElementType / MapTypes | Rust carrier types | Validity, identity laws or source completeness |
| SetContains<Q> | Local infallible membership | Durable error handling or stored references |
| SetGet<Q> | Stored representative recovery | Enumeration or sorted order |
| Elements / Entries | Borrowed stored traversal, GAT iterators | Clone, ExactSizeIterator, fusion or arbitrary dyn compatibility |
| ValueElements / LookupValue<Q> | Reconstructed/copied values | A stored address or exact owned-payload reconstruction beyond the codec contract |
| ValueRef<Q> | Borrow a payload without promising stored key | LookupRef's key provenance |
| OrderedEntries plus Entries | Ascending map traversal and endpoints | Insertion order as an equivalent merge guarantee |
| Len / Cardinality | Declared usize / u64 count | Total bag multiplicity, key-universe size or cheaply computed count |
| FreezeWith / TryFreezeWith | Source/plan-specific typed transitions | Universal thaw or zero allocation |
| Eligible / SnapshotValue | Sealed admission under an owner | User-extensible safety proof from a domain marker |
| PrefixCount<Q> / PrefixLookup<Q> / PrefixMapLookup<Q> | Allocation-free prefix counts, longest prefix, common prefixes, and contiguous prefix value slices (added in Phase `E5` `frost-core::read`, keeping the 22-trait seal inventory unchanged) | Arbitrary map union or stored-key borrowing beyond the query slice |
| RankSelect<K> | Allocation-free strict-less `rank`, zero-based `select`, `next_geq`, and `prev_leq` over ascending distinct keys (added in Phase `E5` `frost-core::read`) | Bitset universe length or mutable insertion |
| `StaticFunction<Q>` | Evaluates a fixed mapping on build keys without retaining those keys | Exact membership or meaningful results outside the build domain |
| `MayContain<Q>` | Approximate membership with no false negatives on built keys | Exact lookup or set algebra |

See inspected [read capabilities](../../../crates/frost-core/src/read.rs),
[plans](../../../crates/frost-core/src/plan.rs), [wrapper](../../../crates/frost-core/src/frozen.rs), and
[integer codec](../../../crates/frost-integer/src/integer/key.rs). Query compatibility belongs on
implementations: Borrow, Equivalent-style queries, ordered comparison or a
specific explicit relation. Do not impose Borrow globally and exclude lawful
backends that supply a different equivalent-query protocol.

Scratch prototype evidence (not accepted design): Round 2 key-layout probes
confirmed that projected storage type aliases are non-injective (`E0283`).
Generic callers still rely on capability-trait bounds such as `SetContains<Q>`
instead of inferring a key parameter through a projected alias.

## Optional domain interfaces, not universal generics

Use refined key/payload types with checked constructors first. A generic
ValueDomain/ValidateValue interface is optional when a real consumer needs
validation dispatch. Keep no blanket Eq+Ord+Hash+Clone+Send+Sync+'static bound.
A domain-bound computed source additionally needs immutable semantic and
representation bindings plus a compatible evaluation snapshot handle.

Do not retrofit Set<T,D>, Map<K,V,DK,DV> or a generic FrozenValue into current
families by default. API compatibility no longer forbids it (see the
[decision of 2026-11-12](../decisions.md#api-compatibility-is-not-a-constraint-2026-11-12)),
but the design costs remain: every caller pays the extra bounds, feature matrix,
impls and borrowed-query inference, including callers with no runtime-scoped
domain. A new view can wrap a source and a checked binding
without changing the source's published type. A compatibility witness checks
that its source handles still refer to the admitted versions; it is not a free
pass for a mutable registry to change meaning after construction.

## Access and async profiles

Keep three access models: borrowed stored references, reconstructed values, and
lending records whose lifetime is tied to cursor advancement. Dynamic queries
need a deliberate object-safe/erased interface; a GAT-based Elements interface
cannot simply be boxed as a trait object with every associated lifetime intact.

A durable source should use a separate fallible sync/async adapter, with error,
end, pending, cancellation and budget states. Do not make local no_std traits
runtime-dependent. Pinning page buffers, backpressure and dropping a cursor are
execution obligations. Return owned keys or lender-scoped references honestly;
never let a result reference outlive the next advance of its scratch buffer.

## Ownership and output types

A borrowed binary join can keep two source lifetimes. A simpler API may require
a shared shorter borrow, but it must not impose 'static or Clone to conceal the
choice. Consuming variants can move payloads or reuse buffers with documented
panic/drop behavior. Error types own the specific recovery guarantee. A map of
references is a legitimate materialized output, not an independently owned copy.

Open semantic traits must remain safe. Incorrect Eq/Hash/domain law assertions
must not justify unchecked indexing, invalid references or unsafe conversion.
Sealed admission still belongs to the crate defining the seal. Logical validity
and memory safety are separate proof obligations.

## Workspace ownership and placement

| Responsibility | Current workspace owner / status |
| --- | --- |
| Existing traits, exact wrappers, stdlib backends, seals, `BagCountOverflow`, `BimapEngine`/`BimapSideInspect::KeyView`/`SidePlanError`, and Phase `E5` `read::{PrefixCount, PrefixLookup, PrefixMapLookup, RankSelect}` | `crates/frost-core` (`frost-core`, Tier 1, landed; 22-trait seal inventory unchanged) |
| Ordinary/adaptive families, `Compact`/`Sorted`, stored/hashed bags, CSR multimaps, ordered/hashed bimaps | `crates/frost-stored` (`frost-stored`, Tier 2, landed) |
| Third-party non-concurrent adapters (`Adapter<T>`/`AdapterRef`) | `crates/frost-adapters` (`frost-adapters`, Tier 2, landed) |
| Value domains, order-preserving word codecs, canonical cuts, Allen 13-relation algebra, temporal codecs | `crates/frost-domain` (`frost-domain`, Tier 0, landed) |
| Existing binary family methods | The crate defining each family (`crates/frost-stored`, `crates/frost-integer`, `crates/frost-interval`) |
| Generic sorted-slice kernels | `crates/frost-core/src/set_ops.rs` (landed); candidate `frost-set-kernels` |
| Typed integer storage, blanket `IntKey`, shared ranked storage (`IntRankedKeys`, `RankIndex`, `IntRankedPolicy`, `IntRankedLedger`), and encoded ranked families (`FrozenIntMap`, `FrozenIntBag`, `IntBagBuildError`, `FrozenIntMultimap`, `FrozenIntSetMultimap`, `EncodedBimapSide`, `Encoded` `*Profile` impls) | `crates/frost-integer/src/integer` (`frost-integer` `int-set`, Tier 2, landed and re-exported at `frost::integer` / `frost::profile`) |
| Succinct monotone sets/maps/bimap side (`EliasFano`, `FrozenEliasFanoSet`, `FrozenEliasFanoMap`, `EliasFanoBimapSide`) and `FrozenRankSelectBitSet` (zero `roaring` dep) | `crates/frost-integer/src/succinct` (`frost-integer` `succinct`, Tier 2, landed in Phase `E5` and re-exported at `frost::succinct` / `frost::profile` / `frost::family`) |
| Disjoint interval sets/maps, regions, integer bridge, overlapping interval trees (`FrozenIntervalTree`, `IntervalTree`), and Phase `E5` canonical bit prefixes + LPM tables (`FrozenLpmSet`, `FrozenLpmMap`, `BitPrefix`, optional `ipnet-2`/`cidr-0_3`) | `crates/frost-interval` (`frost-interval` `interval` / `lpm`, Tier 2, landed and re-exported at `frost::interval` / `frost::lpm`) |
| Exact frozen prefix tries (`Prefix`, `FrozenPrefixSet`, `FrozenPrefixMap`, `PrefixBimapSide`, `PrefixKey`, `newtype_prefix_key!`) | `crates/frost-trie` (`frost-trie`, Tier 2, landed in Phase `E5` under `ADR-0020`, `-> frost-core` only, re-exported at `frost::prefix` / `frost::profile` / `frost::family`) |
| Runtime minimal perfect hash index, exact collections, and keyless `FrozenStaticFunc` | Tier 2 `frost-mphf`, with `frost-core` as its sole normal dependency and facade exports under `frost::mphf` |
| `FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`, `FrozenXor16`, `FrozenBlockedBloom`, and `Prefiltered<F, C>` | Tier 2 `frost-filter`, with `frost-core` as its sole normal dependency and facade exports under `frost::filter` |
| Cross-crate composable frozen bimaps (`6 x 6 = 36` side combinations across `Stored`, `Hashed<S>`, `Encoded`, `Prefix`, `EliasFano`, `Mphf`) | `frost_core::bimap::BimapEngine` with side implementations in each owning Tier 2 crate, re-exported at `frost::bimap` / `frost::profile::FrozenBimap` |
| New composed set expressions | Deferred post-`E4` (`ADR-0017`); candidate `frost-set-algebra` |
| New map expressions and joins | Deferred post-`E4` (`ADR-0017`); candidate `frost-map-algebra` |
| Sequence expression composition | Unimplemented; candidate `frost-sequence-algebra`; do not move `Vec` storage merely for the name |
| Live access and sealed snapshot publication | `crates/frost-concurrent/src/concurrent` (`frost-concurrent`, Tier 2, landed) |
| Curated public entry point | `crates/frost-collections` (library `frost`; only supported entry point) |
| Shared workload factories and benchmark timing helpers | `crates/frost-test-support` (dev-only, `publish = false`) |
| Durable indexing, credential verification, policy or symbolic semantics | Separate engine/adapter layer |

A separate expression crate does NOT require moving current inherent methods.
Keep those methods with their types and put new view types in the expression
owner. Framework impls must obey Rust coherence: either trait ownership or a
qualifying local type in the impl is needed; a local associated output type is
not itself such a qualifying trait/self type. Existing foreign backend impls,
freeze plans and private transfers are reasons not to over-split core.

Epic `frost-wlt` closed on 2026-11-14 with the approved five-package
`frost-collections-<domain>` layout ([crate split plan](../crate-split-plan.md#1-decisions),
D4). This document creates no crates and approves no earlier research package
catalog. Future algebra package boundaries and domain naming remain open under
`Q-ALG-2` ([collection algebra implementation swarm](../../research/prompts/collection-algebra-implementation-swarm.md));
[design decisions](../decisions.md#research-corpus-and-rationale-2026-11-09)
record earlier plural and singular alternatives, and the research synthesis
proposes singular names. No `frost-domains` microcrate is needed before a
concrete consumer justifies it.

## Implementation sequence

1. Accept domain definitions and naming dispositions, with explicit exceptions.
2. Implement a simple borrowed semantic baseline without blanket domain params.
3. Map each public obligation to actual Rust tests/catalog records under CRATES.
4. Add terminal-specific sorted/hash/encoded execution, checked against the baseline.
5. Add bound runtime-source descriptors and fallible durable adapters separately.
6. Measure construction, result enumeration, counts, allocations, retained versions,
   cleanup, and cold/warm I/O before choosing materialization thresholds.

Current make check/feature/Miri/model gates are not replaced by this research
model.
