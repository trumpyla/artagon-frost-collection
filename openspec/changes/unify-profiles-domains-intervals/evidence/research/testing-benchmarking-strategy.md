---
id: FROST-OPENSPEC-RESEARCH-TESTING-BENCHMARKING
kind: research
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Promoted Research: Unified Testing, Verification & Benchmarking Strategy (`E0`–`E6`)

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:verification-and-benchmarking` (cross-cutting across all 12 functional capabilities, `E0`–`E6`)  
**Provenance Legend:**
- `[verified]` — Directly observed in repository baseline (`Cargo.toml`, `Makefile`, `CRATES.md`, `docs/maintainers/{agent-testing,testing,benchmarks}.md`, `verification/metadata/`), or empirically proven in `evidence/tests/*` and `evidence/benchmarks/*`.
- `[proposed]` — New harnesses, conformance macros, deterministic corpora, fuzz/Kani/mutation targets, isolated SOTA benchmarks, additive catalog/inventory records, and `Layout F1a` gate mappings.
- `[spike-required]` — Bare-metal Cortex-M (`thumbv7em-none-eabihf`, `thumbv6m-none-eabi`) cross-builds and dual-host (`aarch64` + `x86_64`) performance calibration.

---

## 1. Verified Pre-Refactor Repository Baseline & Non-Negotiable Rules (`[verified]`)

### 1.1 Live Workspace Verification Inventory (`main`)

| Baseline Asset | Verified Pre-Refactor State | Preservation & Policy Contract |
|---|---|---|
| **Catalogs (`make catalog`)** | `6` `catalog.json` files (`frost-verification-catalog/1`): **`12` `C-*` contracts**, **`61` targets**, **`419` cases** (`90` curated / `329` unreviewed) + **`62`** committed `d7f19c1` `frost-interval` records (`64` incl. 2 uncommitted worktree WIP cases) | **`CR-META-1` Zero ID churn:** Never rename or reuse any existing `C-*`, `T-*`, or `B-*` ID. All new records are strictly additive; new `CR-META-7` tags/areas land in the first task using them (`verification/catalog/src/main.rs`, `verification/catalog/README.md`, `CRATES.md` §6). |
| **Bench Inventories (`make catalog-inventory`)** | `3` `bench-inventory.json` files (`frost-bench-inventory/1`): **`7` bench targets** (`ordered_sets`: 129, `set_operations`: 12, `performance_review`: 140, `adaptive_maps`: 8, `integer_sets`: 502, `integer_output`: 115, `snapshots`: 16) = **`922` measured cases** | Preserve all `922` existing case names. Custom dependency-free `harness = false` driver (`SAMPLE_COUNT = 7`, `MIN_BATCH = 4ms`, `FROST_BENCH_LIST=1`, pre-timing answer validation). |
| **Formal Algebra Catalog** | **`31` formal algebra laws** in `docs/design/algebra/catalog.json` + 11 model files in `tests/formal_models/` | Add 25 domain/interval laws + 10 exotic laws + profile/batch/bimap laws additively without modifying existing IDs. |
| **Dev-Deps & CI Timing Rules** | `proptest 1.12`, `proptest-state-machine 0.9`, `exhaust 0.2.7`, zero-dep `frost-test-support` (`CR-BOUND-1`); `nextest` `retries = 0` | **No** `criterion`, `divan`, `gungraun`, `rstest`, `rstest_reuse`, `linkme`, or `trybuild` in workspace `Cargo.toml` (`docs/maintainers/agent-testing.md:42-46`). **No CI wall-clock speed gates** (`docs/maintainers/benchmarks.md:71-73`). `stats_alloc` authorized strictly in `[dev-dependencies]` for `harness = false` `tests/zero_alloc_queries.rs`. `#![forbid(unsafe_code)]` across every test, bench, fuzz, and SOTA comparison harness (`CR-BOUND-3`). |
| **Coverage, Mutation & Tier 3 Gates** | `coverage-gate`: portable floor `77%` lines / `70%` functions / `77%` regions + `aarch64-apple-darwin` ratchet `77.197% / 70.908% / 77.772%` (`CRATES.md` §5 target `90% / 85% / 90%`); `mutants`, `kani`, `verus` tracked open | Never fake or silently skip unavailable Tier 3 tools (`CR-TOOL-4`). Report executed vs unrun/blocked checks honestly in every phase receipt. |

**Existing 12 `C-*` contracts preserved verbatim:** `C-ORDERED-SET-ALGEBRA`, `C-FIRST-KEY-LAST-VALUE`, `C-INLINE-OWNERSHIP`, `C-FREEZE-THAW-PARTNERS`, `C-ITERATOR-PROPERTIES`, `C-MUTABLE-VEC-OPERATIONS`, `C-MAP-ENTRY-REPRESENTATIVES`, `C-ALGEBRA-FORMAL-MODELS`, `C-INT-SET-ALGEBRA`, `C-INT-SET-POLICY-LIMITS`, `C-SNAPSHOT-PUBLICATION`, `C-WORKLOAD-FACTORY`.

---

## 2. Four-Layer Testing Strategy (`Layout F1a`, `[proposed]`)

### 2.1 Layer 1 — Reusable Zero-Dep Harness Architecture (`CR-BOUND-1`)

1. **`crates/frost-test-support` (zero Frost deps, `#![forbid(unsafe_code)]`):**
   - Modular plain-data workload generators (`workload/{strings,cidrs,intervals,distributions}.rs`) emitting deterministic `Vec<T>` inputs, exact `BTreeSet`/`BTreeMap` oracles, and canonical spec IDs (`<layout>:seed=<u64>`).
   - Shared `src/trackers.rs`: `RepKey<K>` (`[SET-REP]` first-key/left-rep verification), non-`Clone` `DropTracked<T>` (`0` premature drops on `Rejected`), `MeasuredKey<K>` (`Cell<usize>` comparison + hash counters), 4-hook `PanicHookKey` (`Ord`, `Eq`, `Clone`, `Drop` countdowns for phase-split unwind sweeps), and exact binomial `FprBounds`.
2. **Package-local parameterized conformance macros (`crates/<pkg>/tests/support/mod.rs`):**
   - `assert_set_profile_conformance!(Profile, KeyGen, Oracle)`: membership, `[SET-REP]`, `Len`, `BatchContains` (shorter/longer `#[track_caller]` distinguishable-sentinel panics + `0` scalar evaluations), iterator laws, canonical `Eq`/`Hash`, and `SnapshotValue`.
   - `assert_map_profile_conformance!(Profile, EntryGen, Oracle)`: extends set checks with last-value `[SET-REP]`, `ValueRef`/`LookupRef`, `BatchValueRef`, `O(1)` `keys_set()`, and non-`Clone` `Rejected` 0-drop recovery.
   - `assert_bimap_pair_conformance!(PL, PR, PairGen)`: scales seamlessly from **`2 x 2` (`E2`) -> `3 x 3 = 9` (`E3`) -> `6 x 6 = 36` cross-crate pairs (`E5`)**, validating directional lookups, zero-alloc `inverse()`, `left_set()`/`right_set()`, pair-ID-independent `PartialEq`, canonical `Hash`, `Left`/`Right`/`BothConflict` index pairs, and `try_union_owned` 0-drop recovery.

### 2.2 Layer 2 — Per-Family Property, Differential & Exhaustive Suites

| `Layout F1a` Crate(s) & Family | Oracle & Formal Laws | Exhaustive / Stateful & Custom `proptest` Focus |
|---|---|---|
| `frost-buf`, `frost-stored`, `frost-adapters` (Core Sets/Maps/Lists/Adaptive/Inline/Adapters) | `BTreeSet`/`BTreeMap`/`HashMap`/`Vec`; `[SET-BOOLEAN]`, `[SET-REP]`, `[MAP-LIFT]`, `[SEQ-MONOID]`, `[ORD-RANGE-PARITY]`, `[BATCH-PARITY]`, `[REJECT-OWNERSHIP]` | 6-bit sets (`4,096` pairs), 66,564 bitmap configs, 33,614 5-step `InlineVec`, 20,480 3-step `MutableVec`; `proptest-state-machine` mutable traces; all 9 `Bound` pairs (empty non-panic vs non-empty panic); custom stateful & all-zero hashers; `#[repr(transparent)]` `Adapter<T>`/`AdapterRef` layout, extension traits, `ContiguousSlice`, & `Eligible` checks |
| `frost-stored`, `frost-integer/int-set` (Bags, Multimaps, SetMultimaps, Bimaps, Ranked Encoded) | `BTreeMap<K, u64>`, `BTreeMap<K, Vec<V>>`, `BTreeMap<K, BTreeSet<V>>`, independent relational join (`FrozenSetMultimap::compose`), bijection oracle; `[BAG-LAWS/WIDTH-OVERFLOW]`, `[MM-SUPPORT]`, `[REL-COMP]`, `[BIMAP-*]` | Exhaustive 4-key `CountColumn` transitions (`AllOne..U64`), per-key & aggregate `BagCountOverflow`, CSR empty `[0]`, forced 4-variant `Storage<W>` + `RankIndex`, empty-eligibility `BudgetExceeded`, 32-bit `u128` selector limits, 5-phase staging `Layout` individual & aggregate-only (`2.4 GB > i32::MAX`) failures, `2x2 -> 3x3 -> 6x6` bimaps with `DropTracked` |
| `frost-domain`, `frost-interval/interval` (Domains, Disjoint Intervals, `IntervalTree`, Regions, Allen) | Finite point-set, carrier + 6-endpoint abstract Allen oracle, linear interval-bag scan; 25 locked laws (`DOM-*`, `RANGE-*`, `IV-*`, `ISET-*`, `IMAP-*`, `ITREE-*`, `ALLEN-*`, `CTX-KEY`) | Pinned `proptest 1.12.0` `Direct` replay (`cases: 0`, count = 1); carrier edge cases + all 169 Allen cells / 409 valid triples + bit-flip controls; `DenseCuts` `0..513`; `char` surrogate seam `'\u{D7FF}'..='\u{E000}'`; `jiff-0_2` & `time-0_3` date walks (`chrono-0_4` excluded per `RUSTSEC-2026-0543`); `Some(Duration::MAX)` at limit & `None` at `1 ns` above; phase-split unwind sweeps (planning vs deferred-`Drop` `trash`); sparse `EntryId` thaw (`slot = 999_999`); empty-query multisets |
| `frost-trie` (`Prefix` profile, `E5`) | `BTreeSet`/`BTreeMap`; `[PREFIX-COMMON]`, `[SET-REP]`, `[BATCH-PARITY]` | Exhaustive 2/3-byte alphabets + multi-byte UTF-8 (`"café"` vs `"cafè"`, 1–4 B codepoints, `""`, `\0`, `0xFF`, in-edge prefixes, `> u16::MAX` split edges); `values_with_prefix` slice identity, `Frozen<FstSet/FstMap>` coexistence |
| `frost-integer/succinct` (`EliasFano` & `FrozenRankSelectBitSet`, `E5`) | `BTreeSet<K>` + linear bit-scan; `[EF-SELECT]` | Exhaustive bitset universes `{0, 1, 2, 63, 64, 65, 127, 128, 255, 256, 257, 511, 512, 513, 1024, 1_048_576}` + synthetic `u32::MAX` vs `u32::MAX + 1` `CapacityExceeded` boundary + dense/sparse long opposite-bit run fully-counted `<= 9`/`<= 20` probe bounds (with linear-scan negative control), `{0, u64::MAX}` & `n=8192/span=32767` seam; verifies `Storage<W>` 4-variant invariant untouched & `0` `roaring` |
| `frost-mphf` (`Mphf` `E5` & `FrozenStaticFunc` `E6`) | `HashSet`/`HashMap`; `[MPHF-EXACT]`, `[STATIC-FUNC-DOMAIN]` | Tiny `n in 0..=64`, overflow-pilot (`> 254`), duplicate keys & forced seed-retry exhaustion (`max_attempts = 1` w/ `DropTracked` 0 drops), `0` FP on 20k+ absent probes for `Mphf`, empty panic / non-empty stored `&V` on `FrozenStaticFunc` |
| `frost-interval/lpm` (CIDR/LPM & Interval Bridge, `E5`) | Independent linear max-`prefix_len` scan; `[LPM-CANON]`, `[LPM-SPECIFICITY]`, `[LPM-INTERVAL-PARITY]` | Exhaustive 4-bit `BitNet` hierarchies; overlapping `/0..=/32` (`/128`) chains, sibling coalescing, punctured `/8`-with-`/16` parents, unstored query prefixes, `new()` vs `new_masked()`, `compact()` vs `fast_ipv4()` parity, `ipnet-2`/`cidr-0_3` interop |
| `frost-filter` (5 Filters & `Prefiltered<F, C>`, `E6`) | `BTreeSet`/`BTreeMap` + binomial FPR checker; `[FILTER-NO-FN]`, `[FILTER-NON-SET]`, `[PREFILTER-EXACT]` | Tiny `n in 0..=128`, duplicate/collision peeling (`exact_len` pre-dedup), invalid `BlockedBloom` FPR params, incomplete-filter `try_from_parts_checked` `0`-drop rejection, non-mutating `Prefiltered` wrapping every exact frozen engine |

### 2.3 Layer 3 — Deterministic Zero-Network Corpora & Calibrated Binomial FPR Envelopes

- **BGP IPv4 (10k/100k realistic prefix histogram) & IPv6 (10k) CIDR corpora** + checked-in edge fixture (`fixtures/cidr_edge_cases.txt`) asserting 100% `[LPM-INTERVAL-PARITY]` over 25k+ probes against an independent linear max-prefix oracle.
- **Hierarchical URN/REST/OIDC scope (8k/64k), reversed-DNS, and multi-byte Unicode/NUL corpora** verifying UTF-8 char-boundary safety and zero-alloc prefix queries.
- **Integer & Monotone distributions:** `Uniform`, `Stride`, `Runs`, `Chunks`, `Zipfian(s=1.07)`, `BimodalClusters`, `MonotoneGap{16,256,4096}`, `ExtremeOutlier{0, ..., u64::MAX}`, and worst-case Elias-Fano seam `n = 8,192 / span = 32,767`.
- **Fixed-seed conservative integer engineering FPR envelopes (`0` CI flakiness, mandatory `0` false negatives; null model assumes absent query corpus generated from an independent fixed seed unrelated to `FilterPolicy.seed`):**
  - `FrozenBinaryFuse8` & `FrozenXor8` (`Q = 100,000` independent absent probes, `Binomial(Q, 1/256)`: mean `390.625`, SD `19.726`): conservative inclusive integer envelope **`[290, 500]`** (`~5.10–5.54 SD`, two-sided tail prob `~8.56e-8`).
  - `FrozenBinaryFuse16` & `FrozenXor16` (`Q = 1,000,000` independent absent probes, `Binomial(Q, 1/65536)`: mean `15.259`, SD `3.906`): conservative inclusive integer envelope **`[0, 45]`** (`~7.61 SD` upper engineering ceiling, upper tail prob `~1.75e-10`).
  - `FrozenBlockedBloom` (`Q = 100,000` independent absent probes, symmetric 512-bit block [`8 x u64`] uniform-block Poisson/binomial inclusion-exclusion model selecting `k` distinct bit positions without replacement per 512-bit block for both insert and query: `p0 = sum_{i=0..k} (-1)^i C(k,i) exp((512/b) * (C(512-i, k)/C(512, k) - 1))`, pinned corpus/build/query seeds): `10 b/k` (`k = 7`, exact `p0 = 0.009597`, mean `959.7`, SD `30.83`) exact `5-sigma` two-sided inclusive integer envelope **`[805, 1,114]`** (upper engineering margin `<= 1,150`); `12 b/k` (`k = 8`, exact `p0 = 0.004079`, mean `407.9`, SD `20.16`) exact `5-sigma` two-sided inclusive integer envelope **`[307, 509]`** (upper engineering margin `<= 550`).
- **Golden wire vectors (`serde-1`, `borsh-1`, `schemars-1`)** verifying lossless round-trip, build-order-independent logical equality, and panic-free rejection of malformed wire inputs.
- **`CR-DEP-1` cross-feature additivity corpus:** Identical consumer compiled across `alloc`, `std`, `alloc,int-set`, `alloc,interval`, `alloc`+temporal, frameworks, `alloc,prefix` (+ `fst-0_4`), `alloc,mphf` (+ `phf-0_14`), `alloc,succinct` (+ `int-set`), `alloc,lpm` (+ `interval` + `ipnet-2`/`cidr-0_3`), `alloc,filter`, and `--all-features`, verifying exact `TypeId` and `size_of` invariance.

### 2.4 Layer 4 — Compile-Fail Firewalls, Zero-Alloc, Fuzz, Miri, Kani & Mutation Gates

1. **Compile-Fail Semantic Firewalls (`compile_fail,EXXXX` + `make doctest-codes` + isolated downstream crates `int-key-downstream`, `domain-downstream`, `exotic-downstream`, each paired with a compiling positive sibling control):**
   - `E0277`: `[FILTER-NON-SET]` (`BinaryFuse8/16`, `Xor8/16`, `BlockedBloom` vs `SetContains`/`BatchContains`/`SetGet`/`ValueRef`/`FrozenSetEngine`/`FrozenMapEngine`), `[STATIC-FUNC-DOMAIN]` (`FrozenStaticFunc` vs `ValueRef`/`LookupRef`/`SetContains`/`Entries`/`FrozenMapEngine`), LPM addr vs prefix (`SetContains`/`ValueRef<Ipv4Addr>`), frozen-only `Mutable*<_, Encoded|Prefix|Mphf|EliasFano>`, invalid family/key pairs (`Intervals` bag/multimap/bimap, `Hashed` list, `Prefix` `u64`, `EliasFano` `String`), facade-only seal forgery (profiles, domain topology, `ExtensionalDomain` local `Continuum`), `Prefiltered` mutation (`&mut C`/`DerefMut`/`write::*`), recursive `SnapshotValue` (`Mutable*`, `RawIntervalMap`, wrapped mutables, live concurrent `Eligible`), and `!Send` `PhantomData<K>`.
   - `E0369` (`Interval`/`FrozenIntervalSet` `<SystemTime|Instant> ==`), `E0271` (`Interval::<FullU128>::all().count()`, `MyChar: CoverPreserving`), `E0046` (incomplete `DomainQuery`), `E0119` (manual `impl IntKey`), `E0308` (cross-domain key mix), `E0599` (bare `FrozenSet::*`, non-public `BimapEngine::from_sides`), `E0433` (`frost::*::__private::*`, `frost::{profile,family,concurrent}::sealed::*`), `E0603` (`frost::family::BimapSideBuild`).
   - **Embedded `make embedded` (`[spike-required]`):** Both `thumbv7em-none-eabihf` (`Arc`) and `thumbv6m-none-eabi` (`Rc`) across bare `no_std`, `domain`, temporal, `alloc`, `int-set`, `succinct`, `interval`, `lpm`, `lpm,int-set`, `prefix`, `mphf`, `filter`, and combined profiles.
2. **Zero-Allocation Query Gate (`crates/frost-collections/tests/zero_alloc_queries.rs`):**
   - `harness = false`, `#![forbid(unsafe_code)]`, `#[global_allocator]` wrapping `stats_alloc::StatsAlloc<System>` (mocked `GlobalAlloc` pattern in Edition `2024` `rustc 1.99.1` `[verified]`; pinned real `stats_alloc` crate integration **`[proposed]`** until verified offline in debug and `--release` in `T13`/`T43`).
   - 50/50 calibrated runs asserting **`allocations == 0` AND `reallocations == 0` separately** across the enumerated borrowed hot-path read inventory (separating materializing reads like `depth()`, interval Boolean ops, and `compile_to_interval_map()`), paired with **two separate mandatory positive controls** (fresh-alloc `Box`/`Vec` AND separate `Vec::push` realloc growth) verified to fail the zero-alloc predicate in both debug and `--release`.
3. **Isolated `cargo-fuzz` Packages (`CR-LAYOUT-6`, `make fuzz-check` stable replay + `make fuzz-smoke`):**
   - `crates/frost-integer/fuzz` (`ordered_set_algebra`, `integer_set_algebra`, `encoded_ranked_families`, `elias_fano_rank_select`), `crates/frost-interval/fuzz` (`interval_set_map_algebra`, `interval_tree_and_allen`, `lpm_cidr_vs_interval`), `crates/frost-trie/fuzz` (`prefix_trie_utf8`), `crates/frost-mphf/fuzz` (`mphf_and_static_func`), and `crates/frost-filter/fuzz` (`filter_and_prefiltered`).
4. **Miri (`nightly-2026-11-08`):** Stacked + Tree Borrows (`-Zmiri-strict-provenance`) on `crates/frost-buf/src/` + **`88`-shard** survey (`11 * 2 * 4` in `Makefile` `[verified]`), plus additive 32-bit `i686-unknown-linux-gnu` strict-provenance lanes across staging `Layout`, deferred-`Drop` unwind, `EliasFano` word shifts, `Prefix` splits, `Lpm` `/0..=/128` shifts, and `BlockedBloom` `#[repr(align(64))]`.
5. **Solver-Tractable Kani Harnesses (`make kani` / `make bounded`):** Relocated `#![forbid(unsafe_code)]` `crates/frost-buf/verification/kani/` (`InlineBuf`), split `crates/frost-stored/verification/kani/` (`set_laws`) and `crates/frost-adapters/verification/kani/` (`dense_padding`), plus straight-line `unwind(1..=9)` pure bit-vector harnesses in `frost-domain`, `frost-integer`, `frost-interval`, `frost-trie`, `frost-mphf`, and `frost-filter`.
6. **Mutation Triage (`make mutants`):** Tier 1 (`>= 90%`, 0 unexplained survivors in `frost-buf`/`publication.rs` + core kernels), Tier 2 (`>= 85%` families/regions), Tier 3 (`>= 75%` `frost-adapters`/wrappers).

### 2.5 Additive Catalog (`C-*` / `T-*` / `B-*`) & `CR-META-7` Schedule (`[proposed]`)

| Phase / First-Use Task | New `CR-META-7` Tags / Areas | New Additive `C-*` Contract IDs | Case & Bench ID Pattern |
|---|---|---|---|
| `E0` (`T03`) | Tag: `interval`; Area: `interval` | `C-INTERVAL-DISJOINT-ALGEBRA`, `C-BTREE-UNWIND-SAFETY` | `T-INTERVAL_*-<NNN>` (`62` committed `d7f19c1` [`64` w/ WIP] baseline IDs preserved) |
| `E1` (`T11`, `T13`–`T15`) | Tags: `domain`, `zero-alloc`; Areas: `domain`, `buf`, `adapters` | `C-DOMAIN-TOPOLOGY-CODECS`, `C-TEMPORAL-EXACT-CODECS`, `C-ZERO-ALLOC-QUERIES`, `C-TRANSPARENT-ADAPTERS` | `T-DOMAIN_*-<NNN>`, `T-ZERO_ALLOC_QUERIES-<NNN>` |
| `E2` (`T21`–`T24`) | Tags: `profile`, `bag-algebra` | `C-OPTION-A-PROFILES`, `C-BATCH-READ-PARITY`, `C-ORDERED-RANGE-PARITY`, `C-BAG-ALGEBRA`, `C-MULTIMAP-FIBERS`, `C-BIMAP-BIJECTION`, `C-INTERVAL-MAP-CANONICAL`, `C-REGION-INT-BRIDGE` | `T-PROFILES-<NNN>`, `T-{BAG,MULTIMAP,BIMAP,REGIONS}_*-<NNN>` |
| `E3` (`T31`, `T32`, `T34`) | Tag: `allen` | `C-ENCODED-RANKED-FAMILIES`, `C-INTERVAL-TREE-ALLEN` | `T-INTEGER_MAPS-<NNN>`, `T-INTERVAL_TREE-<NNN>`, `T-ALLEN-<NNN>` |
| `E4` (`T43`) | Tag: `footprint` | `C-BENCH-FOOTPRINT-INVARIANTS` | `B-INTEGER_MAPS-<NNN>`, `B-INTERVAL_INDEXES-<NNN>` |
| `E5` (`T51`–`T56`) | Tags: `prefix`, `mphf`, `succinct`, `lpm`; Areas: `trie`, `mphf` | `C-PREFIX-TRIE-PROFILE`, `C-ELIAS-FANO-RANK-SELECT`, `C-MPHF-EXACT-PROFILE`, `C-LPM-CIDR-PARITY` | `T-{PREFIX,ELIAS_FANO,MPHF,LPM}_*-<NNN>`, `B-EXOTIC_*-<NNN>` |
| `E6` (`T61`–`T65`) | Tags: `filter`, `static-func`; Area: `filter` | `C-STATIC-FUNC-ISOLATION`, `C-FILTER-NO-FN-NON-SET`, `C-PREFILTERED-EXACT` | `T-{STATIC_FUNC,FILTER,PREFILTERED}_*-<NNN>`, `B-EXOTIC_FILTERS-<NNN>` |

---

## 3. Three-Layer Benchmarking, `FootprintReport` & Isolated SOTA Comparisons (`[proposed]`)

### 3.1 Multi-Dimensional Workload Matrix (`harness = false`, `frost-test-support::bench`)

- **Sizes `N`:** `0` *(build/layout/bytes; lookup cells `0%` hit / `100%` miss only, rejecting positive requested hit counts)*, `64` *(L1)*, `1,024` *(L1/L2)*, `16,384` *(L2)*, `262,144` *(L2/LLC)*, `1,048,576` *(LLC/DRAM)* (+ `T33` points `1, 31, 32, 33, 8_192, 250_000`).
- **Cache & Hit-Rate Matrix:** Warm steady-state AND defined cold-cache eviction (`>= 2x` host LLC thrash buffer) across runtime-asserted **`0%`, `10%`, `50%`, `90%`, `100%`** hit rates and `ZST` / `4 B` / `64 B` / `256 B` payloads.
- **New Inventory Targets (`FROST_BENCH_LIST=1`, naming `<family>.<dataset>.n<N>.<hit_pct>.<variant>.<op>`):** `frost-integer/benches/{integer_maps,integer_bags,integer_multimaps,integer_bimaps,exotic_elias_fano}.rs`, `frost-interval/benches/{interval_indexes,exotic_lpm}.rs`, `frost-trie/benches/exotic_prefix.rs`, `frost-mphf/benches/exotic_mphf.rs`, `frost-filter/benches/exotic_filters.rs`.

### 3.2 Deterministic Space-Efficiency Bounds (`FootprintReport` + `tests/footprint_bounds.rs`)

| Structure | Workload | Verified Lab Observation (`[verified]`) | Production CI Deterministic Space Bound (`[proposed]`) | Peak/Retained Target |
|---|---|---|---|---|
| `FrozenSet<u64, Encoded>` (`Dense`/`Chunked`/`Sorted`) | `random16`/`two_clusters`/`outlier` (`8k–1M`) | `Chunked` `two_clusters` `1M`: `271.9 KB` (`2.18 b/k`) vs `8.0 MB`; `Dense` rank `+6.25%`; `Chunked` `Bitmap` rank `+3.125%`; `0 B` extra on `FrozenIntSet` | Exact `retained_bytes` at `cap-1/cap/cap+1` + `0` rank bytes on `FrozenIntSet` | `<= 2.5x` |
| `FrozenEliasFanoSet<u64>` | `monotone_gap16` (`l=4`) / `gap256` (`l=8`), `n = 250k`; worst-case seam `n=8,192 / span=32,767` (`l=1`, `U <= u32::MAX`) | **`6.54 b/k`** (`204 KB`) / **`10.50 b/k`** (`328 KB`) (`6.09x–9.79x` smaller than `Box<[u64]>`) | Calibrated uniform (`n >= 8k`): **`<= 6.8 b/k`** (`gap16`), **`<= 10.8 b/k`** (`gap256`); worst-case arbitrary monotone (`U <= u32::MAX`): **`<= 3.85 + l` b/k** | `<= 2.0x` |
| `FrozenRankSelectBitSet` | `U = 262,144` & `1,048,576` bits (dense/sparse/long-run) + `u32::MAX` cap | *(shared `high_bits` kernel)* | **`<= 1.25` bits/universe-bit** (`U <= u32::MAX`, `Err(CapacityExceeded)` above; `1.0` raw + `0.0625` rank + `<= 0.16` two-level select); `<= 9` (`rank*`) & **`<= 20` (`select*`)** fully-counted probes | `<= 1.3x` |
| `FrozenMphfMap` / `FrozenStaticFunc` | `random_u64`, `n = 100k` | **`3.36 b/k`** index (`42,032 B`, `107` overflows); `StaticFunc` `842 KB` (`2.32x` < `StdHashMap`) | Index `<= 3.8 b/k` (`<= 4.5 b/k` at `n = 1k`); `StaticFunc` `0` key bytes | `<= 3.5x` |
| `FrozenBinaryFuse8` / `16` | `random_u64`, `n = 100k` | `BinaryFuse8`: **`9.34 b/k`** (`116,736 B`, `0.3900%` FPR) | `Fuse8 <= 9.6 b/k` (`FP in [290, 500]`); `Fuse16 <= 19.2 b/k` (`FP in [0, 45]`) | `<= 5.0x` |
| `FrozenXor8` / `16` & `BlockedBloom` | `random_u64`, `n = 4k / 100k` | `[proposed]` | `Xor8 <= 10.2 b/k`; `Xor16 <= 20.4 b/k`; `BlockedBloom <= 10.5 b/k` (`[805, 1,114]`, cap `<= 1,150`) / `<= 12.5 b/k` (`[307, 509]`, cap `<= 550`) | `<= 5.5x` / `<= 1.2x` |
| `FrozenPrefixSet` | `hierarchical_urn_8k` | **`384,560 B`** vs `814,552 B` `Box<[String]>` (**`2.12x` smaller**) | `<= 0.55x` of `Box<[String]>` on URN 8k | `<= 2.5x` |
| `FrozenLpmMap` vs `CompiledIntervalMap` | `ipv4_bgp_10k_overlapping` | `LpmMap`: `413,032 B`; `CompiledIntervalMap`: `312,016 B` | `<= 45 B/rule` on BGP 10k; `100k -> 1` interval `RETAIN` slack `<= 256 B` | `<= 2.5x` |

### 3.3 Three-Layer Performance Regression Governance & Isolated `verification/sota-comparisons/`

| Layer | Execution Tier | Tooling & Policy |
|---|---|---|
| **1. Deterministic Complexity & Space** | **Tier 1 (PR Hard CI — `make check`, `make bench-footprint`)** | `MeasuredKey` comparison/hash/clone bounds, `tests/footprint_bounds.rs`, `tests/zero_alloc_queries.rs`, `make catalog-inventory` (`FROST_BENCH_LIST=1`). **Hard CI fail**; 100% host-independent. |
| **2. Instruction-Count Diagnostics** | **Tier 2 (Linux Advisory — `make bench-callgrind`)** | Native Linux `valgrind --tool=callgrind` on existing `harness = false` binaries (**0 Rust crate deps**; exits non-zero on macOS/missing `valgrind`). `> 3%` `Ir`/`LLmr` delta triggers triage. |
| **3. Paired A/B & Isolated SOTA Comparisons** | **Tier 3 (Quiet-Host Calibration — `make perf-ab`, `make bench-profile`, `make bench-sota`)** | Alternating `Before -> After -> After -> Before` (`AB_ROUNDS >= 3`, `taskset -c 0`, dual-host `aarch64` + `x86_64` `[spike-required]`), `samply` profiling, and standalone non-workspace `verification/sota-comparisons/` (`publish = false`, `#![forbid(unsafe_code)]`, own `Cargo.lock`, using the roster in `evidence/research/crate-ecosystem-survey.md` §5 — strictly excluding `GPL`/`MPL`/MSRV-`1.100` and direct `bitvec` baselines, noting `ptr_hash 2.1.5` pulls `bitvec` transitively only inside this isolated harness). **Never a PR CI pass/fail gate.** |

---

## 4. Profile & Family Selection Crossover Matrix (Target Engineering Guide)

| Workload Regime | Query & Semantic Needs | Working-Set & Hit-Rate Sweet Spot | Recommended Frost Structure | Verified Lab / Design Rationale |
|---|---|---|---|---|
| **General Ordered (`K: Ord`)** | Range queries, ordered iteration, `0` index overhead | Any hit rate; `N <= 16k` (tiny mutable `<= 32` -> `AdaptiveOrderedProfile`) | `FrozenSet<K>` / `FrozenMap<K, V>` (`Stored`) | Zero-alloc `.range("a".."f")`; `0` extra metadata |
| **General Hashed (`K: Eq + Hash`)** | Fastest unordered exact point lookup | `50%–100%` hit rate, RAM abundant | `FrozenSet<K, Hashed>` / `FrozenMap<K, V, Hashed>` | Fastest exact point lookup (`6.76–13.62 ns` `StdHashMap<u64, u64>` baseline in `evidence/benchmarks/exotic-lab-benchmarks.md` `[verified]`; direct `FrozenHashMap` timing `[proposed]`), `~24–32+ b/k` slack |
| **Dense / Clustered `IntKey`** | Exact integer algebra, zero-copy `keys_set()`, fast miss rejection | `Dense` when `4*B_dense <= 5*B_sorted + B_payload`; `Chunked` on clusters; `Sorted` on sparse | `Frozen{Set,Map,Bag,Multimap,Bimap}<K, ..., Encoded>` | Lab `[verified]`: `Dense` `get_batch` **`7.34x–8.29x` (`7.96x` Auto)** (`0%` hit / `100%` miss), `Chunked` `2.18 b/k` (`1M` bimodal); dual-host `T33` `[spike-required]` |
| **Monotone IDs Under Tight RAM** | `<= 20`-probe `select(rank)`, `next_geq`, `prev_leq`, minimal bits/key | Large `N` (`>= 16k`, LLC/DRAM-bound `>= 250k`, `U <= u32::MAX`) or embedded | `Frozen{Set,Map}<K, ..., EliasFano>` (+ `FrozenRankSelectBitSet`) | Lab `[verified]`: **`6.54–10.50 b/k`** (`6.09x–9.79x` smaller than `Box<[u64]>`), `select` = `10.40–12.74 ns`; wins when compression avoids LLC/DRAM spills `[spike-required]` |
| **Hierarchical Strings / UTF-8 / URNs** | `longest_prefix`, `common_prefixes`, `keys_with_prefix`, `values_with_prefix`, `prefix_count` | Shared prefixes (`N >= 256`), generic `V` or `no_std` (else `fst-0_4` for automata/mmap) | `Frozen{Set,Map}<String, ..., Prefix>` (+ `Encoded x Prefix` bimap) | Lab `[verified]` (`8k` URNs): **`2.12x` less RAM**, **`3.38x` faster** `contains`, **`1.43x` faster** `prefix_count`, `67.53 ns` 0-alloc `longest_prefix` |
| **Dynamic Static Registries** | `O(1)` 1-probe lookup, compact index; **keyless** if member-guaranteed | `N >= 4k` where hash slack hurts; keyless member-only -> `FrozenStaticFunc` | `Frozen{Set,Map}<K, ..., Mphf>` (exact) or `FrozenStaticFunc<K, V>` (keyless) | Lab `[verified]` (`100k` `u64`): **`3.36 b/k`** index; `Mphf` **`1.79x` faster** than sorted mixed; `StaticFunc` **`2.32x` smaller** than `StdHashMap` |
| **Overlapping CIDR / IP Routing** | Coexisting `/0..=/128` rules, `all_matches`, `subnets`, `supernets` | Full hierarchy -> `FrozenLpmMap`; pure point routing -> `compile_to_interval_map()` | `FrozenLpmMap<Ipv4Net/Ipv6Net, T>` -> optional `.compile_to_interval_map()` | Lab `[verified]` (`10k` IPv4): `LpmMap` `72.37 ns` preserving hierarchy; compiled `FrozenIntervalMap` **`27.97 ns` (`2.59x` faster)** and `24%` smaller |
| **Ranges, Time Windows & Regions** | Point stabbing, range overlap, Allen 13 relations, Boolean interval algebra | Disjoint -> `Intervals`; overlapping multiset -> `FrozenIntervalTree` | `Frozen{Set,Map}<V, ..., Intervals>` / `FrozenIntervalTree<V, T>` | Zero-slack `Box<[W]>` (`0` side bits on discrete/covered); logarithmic zero-alloc stabbing; `100k -> 1` collapse |
| **Approximate Fast-Reject & Miss-Heavy Exact Lookups** | Fast negative rejection (`0` FN); exact parity via non-mutating `Prefiltered<F, C>` | **Provisional hypothesis (`[spike-required]`): hit rate `< ~30–40%`** on L2 sets (higher on cold DRAM / expensive keys); `n < 4k` -> `Xor8`; `n >= 4k` -> `BinaryFuse8/16`; cold DRAM/streaming -> `BlockedBloom` | `FrozenBinaryFuse8/16` / `FrozenXor8/16` / `FrozenBlockedBloom` (`MayContain`, never sole auth basis), or `Prefiltered<F, C>` (exact) | Lab `[verified]` (`100k` `u64`): `BinaryFuse8` **`9.34 b/k`**, `4.37 ns`, `0.3900%` FPR; `Prefiltered` (`73.34 b/k` total) **`3.67x` faster** at `0%` hit / `100%` miss (`4.45 vs 16.35 ns`), `0.84x` at `50%` hit (`19.40 vs 16.29 ns`); exact crossover calibrated on dual hosts in `T64` `[spike-required]` |
