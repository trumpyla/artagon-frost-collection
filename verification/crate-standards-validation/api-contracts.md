# Public API Obligations and Contract Harness Map

The source coverage baseline in [baseline-coverage.json](baseline-coverage.json)
records host line, region, and function execution counts across the workspace,
while [api-obligations/index.json](api-obligations/index.json) indexes the
per-package public API obligation inventories for all 13 workspace packages under
`Layout F1a` and `ADR-0020` ([CRATES.md](../../CRATES.md)).

Source execution coverage and catalog linkage do not establish semantic
correctness by themselves. Each package inventory maps observable public promises
to curated test cases, distinguishes `compile-pass`, `compile-fail`,
`host-runtime`, `miri`, `loom`, and `embedded-build` evidence, and reports all
five disposition counts separately (`covered`, `partial`, `uncovered`, `waived`,
and `not-applicable`).

## 13-Package Public API Obligation Summary

| Package | Tier / Role | Obligation Inventory | Contract Harness Macros Mapped (`C-CONTRACT-HARNESS`) | Public Library Credit |
| --- | --- | --- | --- | --- |
| `frost-collections` (`frost`) | Facade (sole supported entry point) | [frost-collections.json](api-obligations/frost-collections.json) | End-to-end suite in [contracts_facade.rs](../../crates/frost-collections/tests/contracts_facade.rs): `assert_frost_read!`, `assert_frost_iter!`, `assert_frost_value!`, `assert_frost_round_trip!`, `assert_frost_reclaim!`, `assert_frost_rejected!`, `assert_frost_batch!`, `assert_frost_set_laws!`, `assert_frost_rep!`, `assert_frost_queries!`, `assert_amq!`, `assert_prefiltered!`, `assert_static_fn!`, `assert_rank_select!`, `assert_lpm!`, `assert_interval!`, `assert_prefix!`, `assert_snapshot_store!`, `assert_bimap_pair_conformance!` | Yes (`15 covered`, `1 partial` for embedded/Miri/Loom, `0 uncovered`, `0 waived`, `0 not-applicable`; `118/118` curated catalog cases) |
| `frost-domain` | Tier 0 leaf (`#![no_std]`) | `api-obligations/frost-domain.json` | `assert_frost_domain!`, `assert_frost_value!`, `assert_frost_batch!` | Yes |
| `frost-buf` | Tier 0 leaf (`unsafe` owner) | `api-obligations/frost-buf.json` | `assert_frost_reclaim!`, `assert_frost_rejected!`, `assert_frost_unwind!`, `assert_frost_iter!` | Yes |
| `frost-core` | Tier 1 core traits & plans | `api-obligations/frost-core.json` | `assert_frost_read!`, `assert_frost_iter!`, `assert_frost_reclaim!`, `assert_frost_rejected!`, `assert_frost_batch!`, `assert_frost_domain!` | Yes |
| `frost-stored` | Tier 2 stored/hashed/adaptive families | `api-obligations/frost-stored.json` | `assert_frost_read!`, `assert_frost_iter!`, `assert_frost_value!`, `assert_frost_round_trip!`, `assert_frost_reclaim!`, `assert_frost_rejected!`, `assert_frost_unwind!`, `assert_frost_batch!`, `assert_frost_set_laws!`, `assert_frost_algebra!`, `assert_frost_rep!`, `assert_frost_representatives!`, `assert_bimap_pair_conformance!`, `assert_policy_plan_matches_build!`, `assert_policy_crossovers!` | Yes |
| `frost-adapters` | Tier 2 versioned backend adapters | `api-obligations/frost-adapters.json` | `assert_frost_adapter!`, `assert_backend_differential_parity!`, `assert_frost_read!`, `assert_frost_batch!` | Yes |
| `frost-concurrent` | Tier 2 live traits & `SnapshotStore` | `api-obligations/frost-concurrent.json` | `assert_snapshot_store!`, `assert_frost_publication!` | Yes |
| `frost-integer` | Tier 2 integer sets, ranked collections, Elias-Fano & rank/select | `api-obligations/frost-integer.json` | `assert_frost_read!`, `assert_frost_iter!`, `assert_frost_value!`, `assert_frost_set_laws!`, `assert_frost_batch!`, `assert_frost_rejected!`, `assert_rank_select!`, `assert_frost_queries!`, `assert_policy_plan_matches_build!`, `assert_policy_crossovers!`, `assert_policy_rejected_recovery!` | Yes |
| `frost-interval` | Tier 2 interval sets/maps/trees, regions, & LPM | `api-obligations/frost-interval.json` | `assert_interval!`, `assert_lpm!`, `assert_frost_set_laws!`, `assert_frost_round_trip!`, `assert_frost_batch!`, `assert_frost_rejected!`, `assert_frost_unwind!`, `assert_frost_queries!` | Yes |
| `frost-trie` | Tier 2 exact byte/UTF-8 prefix tries | `api-obligations/frost-trie.json` | `assert_prefix!`, `assert_frost_value!`, `assert_frost_batch!`, `assert_frost_rejected!` | Yes |
| `frost-mphf` | Tier 2 exact MPHF & keyless `FrozenStaticFunc` | `api-obligations/frost-mphf.json` | `assert_frost_read!`, `assert_frost_iter!`, `assert_frost_value!`, `assert_frost_batch!`, `assert_static_fn!`, `assert_frost_rejected!` | Yes |
| `frost-filter` | Tier 2 five AMQ filters & `Prefiltered<F, C>` | `api-obligations/frost-filter.json` | `assert_amq!`, `assert_prefiltered!`, `assert_frost_batch!`, `assert_frost_reclaim!`, `assert_policy_plan_matches_build!`, `assert_policy_crossovers!` | Yes |
| `frost-test-support` | Dev-only harness, trackers, & workload factories | [frost-test-support.json](api-obligations/frost-test-support.json) | Self-tested positive & negative controls for all 29 runners/macros in [contracts/mod.rs](../../crates/frost-test-support/src/contracts/mod.rs) | No (`5 covered`, `1 not-applicable`, `0 uncovered`; `27/27` curated; zero public-library denominator credit) |

Root verification tooling ([catalog.json](../../verification/metadata/catalog.json):
`verification/catalog`, `verification/sota-comparisons`, and
`verification/criterion-pilot`) has `23/23` curated cases (`0` scaffolds) and
receives zero automatic public-library obligation credit.

## Parameterized Contract Harness Mapping (`C-CONTRACT-HARNESS`)

The zero-dependency contract harness in
[contracts/mod.rs](../../crates/frost-test-support/src/contracts/mod.rs)
exposes 29 expression-position runners and macros so every test remains an
explicit `#[test] fn` discoverable by `verification/catalog`:

| Harness Module | Macros / Runners | Contract Surface Verified |
| --- | --- | --- |
| `contracts::read` | `assert_frost_read!`, `assert_frost_iter!` | Boundary cardinalities (`0/1/2/3/17`), inherent vs UFCS trait parity, bidirectional/exact/fused/unordered iteration, partial owned drop conservation |
| `contracts::value` | `assert_frost_value!` | `Eq`, multi-seed layout-independent `Hash`, `Ord`/`PartialOrd`, independent `Clone`, non-panicking `Debug` |
| `contracts::freeze_thaw` | `assert_frost_round_trip!`, `assert_frost_reclaim!` | Two-cycle freeze/thaw partner preservation, heap allocation identity across reclaim, exact `DropTracker` counts |
| `contracts::ownership` | `assert_frost_rejected!`, `assert_frost_unwind!` | Move-only (`!Clone`) rejected input preservation (`0` premature drops, exact order/identity, successful retry), single-arm `PanicProbe` unwind conservation |
| `contracts::batch` | `assert_frost_batch!` | Scalar/oracle/UFCS parity, dual complementary sentinels, out-of-slice guard canaries, length-mismatch panics (`(0,1)`, `(1,0)`, `(2,1)`, `(1,2)`) with `0` writes and `0` key queries |
| `contracts::algebra` | `assert_frost_set_laws!`, `assert_frost_algebra!`, `assert_frost_rep!`, `assert_frost_representatives!`, `assert_bimap_pair_conformance!` | Canonical + 256 exhaustive subset-pair set laws, bag/multimap laws, `[SET-REP]` left-representative retention via `TaggedKey`, bidirectional bimap pair equality |
| `contracts::exotic` | `assert_frost_queries!`, `assert_amq!`, `assert_prefiltered!`, `assert_static_fn!`, `assert_rank_select!`, `assert_lpm!`, `assert_interval!`, `assert_prefix!` | AMQ zero false negatives & FPR bounds, exact `Prefiltered` confirmation & incomplete rejection recovery, keyless `FrozenStaticFunc` domain law, rank/select boundaries, LPM hierarchy, coalesced intervals, binary/UTF-8 prefix tries |
| `contracts::concurrent` | `assert_snapshot_store!`, `assert_frost_publication!` | Pointer-identity `publish_if_current`, multi-threaded retry `update`, post-drop `SnapshotGuard` liveness, `DropTracker` generation release |
| `contracts::adapters` | `assert_frost_adapter!`, `assert_frost_domain!` | Wire/adapter round-trips and malformed input rejection, bounded domain codec monotonicity and neighbor laws |
| `contracts::policy` | `assert_policy_plan_matches_build!`, `assert_policy_crossovers!`, `assert_policy_rejected_recovery!`, `assert_invalid_fpr_targets_rejected` | `plan()` vs `build()` layout parity, `t-1/t/t+1` crossover thresholds, budget rejection recovery, invalid `TargetFpr` rejection |
| `contracts::backend_parity` | `assert_backend_differential_parity!` | Differential parity between native Frost engines and optional external backends across inherent and UFCS calls |

## Facade End-to-End Contract Suite (`contracts_facade.rs`)

[contracts_facade.rs](../../crates/frost-collections/tests/contracts_facade.rs)
exercises `frost::*` and `frost::prelude::*` under minimal per-test feature gates
(`T-CONTRACTS_FACADE-001` through `T-CONTRACTS_FACADE-013`):

- Core `no_std` sealing, `Len`, `Elements`, `DropTracker` reclaim, and `BatchContains`
- `alloc` `Stored` aliases, `FrozenOrderedSet`/`FrozenOrderedMap`, `FrozenVec`/`MutableVec`, and `InlineVec`
- `std` `Hashed` aliases, `FrozenHashSet`/`FrozenHashMap`, `AdaptiveHashMap`, and `AdaptiveOrderedMap`
- `int-set` all five `FrozenInt*` collections, cross-policy equality/hash invariance, signed extremes, and `!Clone` budget recovery
- `succinct` `FrozenEliasFanoSet`/`FrozenEliasFanoMap` and `FrozenRankSelectBitSet`
- `interval` `FrozenIntervalSet`/`FrozenIntervalMap`/`FrozenIntervalTree` coalescing, overlap rejection, and stabbing
- `lpm` `FrozenLpmMap`/`FrozenLpmSet` routing hierarchy and `BatchLpm` guards
- `prefix` `FrozenPrefixSet`/`FrozenPrefixMap` binary/NUL/UTF-8 queries and `!Clone` rejection
- `mphf` `FrozenMphfSet`/`FrozenMphfMap` and keyless `FrozenStaticFunc` (`key_retained_bytes() == 0`)
- `filter` all five filters (`FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`, `FrozenXor16`, `FrozenBlockedBloom`) and `Prefiltered<F, C>`
- `arc-swap-1` `SnapshotStore` atomic publication, pointer-identity CAS, retry updates, and `DropTracker` release
- Cross-profile mixed-side `FrozenBimap` conformance (`Encoded`+`Mphf`, `EliasFano`+`Hashed`, `Prefix`+`Stored`)

## Legacy Seed Obligations (`frost-stored/tests/api_contracts.rs`)

The baseline review identified weak execution coverage in mutable vectors,
ordered map entry APIs, and native capability implementations.
[api_contracts.rs](../../crates/frost-stored/tests/api_contracts.rs)
(`T-API_CONTRACTS-001` through `T-API_CONTRACTS-006`) supplies these
independent seed contract checks:

| Test selector | Obligation | Oracle and bound |
| --- | --- | --- |
| `mutable_vec_exhausts_bounded_operation_traces` | Mutation ordering, return values, partial drain, split/append, and freeze/thaw preserve contents | `std::vec::Vec`; five initial vectors and all 16³ three-operation traces (20,480 traces), checking every prefix |
| `mutable_vec_capacity_failure_preserves_contents` | Successful reservation supplies room; capacity overflow leaves contents and capacity intact | Capacity lower bounds and fixed expected contents; non-zero-sized `u64` with `usize::MAX` additional capacity forces overflow without attempting an enormous allocation |
| `mutable_vec_partial_consumption_drops_each_non_clone_value_once` | Partial drain and partial owning iteration neither leak nor double-drop transferred elements | Eight distinct non-Clone values with per-value drop counters, checked before and after each ownership boundary |
| `ordered_entry_preserves_representatives_and_lazy_callbacks` | Equivalent entries retain the stored key; default callbacks run only when vacant; removal returns the stored representative | Keys compare by borrowed string but carry distinct observable representative tags; explicit callback counts and fixed values |
| `ordered_mutation_ranges_and_named_iterators_match_btree` | Mutable values, ordered ranges, exact remaining iterator counts, fusion, and removals agree with the ordered contract | `std::collections::BTreeMap` plus repeated exhaustion checks; fixed four-key domain |
| `borrowed_map_capabilities_preserve_stored_keys` | Generic insertion retains the first key and last value; borrowed lookup and removal expose the stored key | Explicit representative tags and return values across the ordered family and BTreeMap; hash family and HashMap additionally run with `std` |

## Residual Verification Boundaries

Host integration and contract suites do not substitute for embedded target
builds (`thumbv6m` without pointer atomics, `thumbv7em`), Miri undefined-behavior
checks on `frost-buf`, Loom concurrency interleaving checks, fuzzing, or mutation
scoring. Those verification dimensions require their dedicated Makefile and CI
gates and are tracked separately from host runtime obligation coverage.
