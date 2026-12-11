# Changelog

## Unreleased — Wave W2 algebra views, computed sets, persistent integer sets, and opt-in stored backends (`frost-6am`)

### Breaking changes

- **Renamed `FrozenIntervalMap::merge_with` to `FrozenIntervalMap::align_with` (`ADR-0008`, `ADR-0027`, Maintainer Decision `M2`):**
  Replaced `FrozenIntervalMap::merge_with(&self, other, FnMut(Option<&T>, Option<&U>) -> Option<W>)`
  with `FrozenIntervalMap::align_with(&self, other, FnMut(Aligned<&T, &U>) -> Option<W>)`
  (plus fallible `try_align_with`) over shared `frost::map::Aligned<&T, &U>`.
  Callbacks are no longer invoked on `(None, None)` gaps, and input payloads no
  longer require `Clone` or `Eq`. Crate-private `lift_with` preserves gap
  synthesis for `ProductSet::complement`. Zero `fn merge_with` declarations
  remain under `crates/`.

### Added

- **Core policy, algebra, and internal hash seams (`frost::policy`, `frost::algebra`, `crates/frost-core/src/{policy,algebra,hash}.rs`):**
  Added allocation-free `OptimizeFor`, `MemoryBudget`, `TargetFpr`,
  `Eligibility`, `PolicyReason`, `Availability`, `Candidate`, and
  `SelectionReceipt` / `SelectionExplain`; open algebraic traits (`Semigroup`,
  `Monoid`, `Band`, `FibredSemigroup`, `FibredBand`, `LinearSketch`,
  `ParamMismatch`) with canonical combinators (`Sum`, `CheckedSum`, `Min`,
  `Max`, `BitOr`, `BitAnd`, `BitXor`, `First`, `Last`); and pure-core internal
  `SipHash-1-3` / `SplitMix64` primitives.
- **Borrowed set views, `PreparedSetExpr`, and consuming stored set algebra (`frost::set`, `crates/frost-core/src/set_view.rs`, `crates/frost-stored/src/set_view.rs`):**
  Added zero-`alloc` `#![no_std]` `SetSource`, `view`, `SetView`, `CountBounds`,
  `CountOverflow`, and (`alloc`) iterative arena `PreparedSetExpr` /
  `PreparedSetExprBuilder`, plus zero-`Clone` consuming `into_union`,
  `into_intersection`, `into_difference`, and `into_symmetric_difference` across
  `FrozenOrderedSet` and `FrozenHashSet` (benchmarked in `set_views`).
- **Borrowed sequence views, bag-fiber multimaps, and terminating closures (`frost::seq`, `crates/frost-core/src/seq_view.rs`, `crates/frost-stored/src/{seq_view.rs,family/bag_multimap.rs}`):**
  Added `#![no_std]` zero-`alloc` `SeqSource`, `seq_view`, `empty_seq`, `SeqView`
  (`Concat`, `Slice`, `Reverse`, `Zip`, `ZipExact`, `StableMerge`) in
  `frost-core`, stored-family `SeqSource` impls and `SeqViewMaterializeExt` in
  `frost-stored`, and ordered/hashed bag-fiber multimaps
  (`FrozenOrderedBagMultimap`, `MutableOrderedBagMultimap`,
  `FrozenHashBagMultimap`, `MutableHashBagMultimap`) with checked `u64`
  multiplicities, `u128` wide totals, weighted composition, and admitted
  terminating closures (benchmarked in `bag_multimaps`).
- **Core borrowed map views and stored map algebra (`frost::map`, `crates/frost-core/src/map_view.rs`, `crates/frost-stored/src/map_algebra.rs`):**
  Added zero-`alloc` `#![no_std]` `Aligned<L, R>`, `MapSource`, `map_view`,
  `MapView`, and fused lazy iterators (`MapEntries`, `InnerJoin`, `LeftJoin`,
  `FullJoin`, `KeyIntersection`, `KeyDifference`, `AlignWith`, `TryAlignWith`)
  with independent probe lifetimes (`ValueRef` probe-side bounds supporting
  `FrozenIntervalMap` and `BTreeMap`/`HashMap`) and `[MAP-REP]` left-key
  representative retention; plus borrowed and zero-`Clone` consuming map
  algebra (`merge_left`, `merge_right`, `union_with`, `union_with_partial`,
  `try_union_with`, `try_union_with_partial`, `align_with`, `try_align_with`,
  `inner_join`, `left_join`, `full_join`, `intersection_by_key`,
  `difference_by_key`, and zero-drop `into_*` recovery) across
  `FrozenOrderedMap` and `FrozenHashMap` (benchmarked in `map_algebra`).
- **Computed-set execution substrate (`frost::computed`, core primitives in `crates/frost-core/src/computed.rs` + allocating overlays and plans in `crates/frost-stored/src/computed/`):**
  Added `#![no_std]` zero-`alloc` strong Kleene `Knowledge`, `SetFacts`,
  `PairRelation`, `KnownSetView`, and `ContextBound` / `Completeness`
  (`[CTX-KEY]`), plus `alloc`-gated contiguous `[DELTA-REPLAY]` `DeltaOverlay` /
  `SetEvent` / `DeltaError` (requiring `SortedSetSource` for ascending linear
  merge and providing `compact_unordered_into_ordered_set` for general
  enumerable bases) and closed static audited `REWRITE_CONTRACTS` (`20`
  `REWRITE-SET-*` rules registered in `docs/design/algebra/catalog.json` under
  `ObservationProfile`) with builder-bound `PlanNodeId` handles in iterative
  `ComputedPlanBuilder` / `ComputedSetPlan` / `RewriteReceipt` (benchmarked in
  `computed_sets`).
- **Persistent integer sets (`frost::persistent`, feature `persistent-int-set`, `crates/frost-integer/src/persistent/`):**
  Added structural-sharing B+ tree `PersistentIntSet` with `O(1)` root cloning,
  copy-on-write point updates, canonical 16-bit chunks, transactional
  `PersistentIntSetLimits`, and `FrozenIntSet` interop without pulling
  `roaring` (benchmarked in `persistent_int_set`).
- **Fused integer set expressions (`frost::integer::IntSetExpr`, feature `int-set`, `crates/frost-integer/src/expr/`):**
  Added borrowed iterative `IntSetExpr`, `IntSetCardinalityBounds`, and
  `IntSetExprIter` with cursor/windowed execution over `FrozenIntSet`
  (benchmarked in `integer_expr`).
- **`ADR-0033` opt-in stored backends (`rapidhash-4`, `foldhash-0_2`, `rpds-1`, `hashbrown =0.17.2`):**
  Added `#![no_std]` zero-`alloc` private wrappers `Rapid{,Quality}{BuildHasher,Hasher}`
  and `Fold{,Quality}{BuildHasher,Hasher}`, MIT `Sync` persistent adapters
  `Rpds{HashMap,OrdMap,HashSet,OrdSet,Vector}` (`frost::backend::rpds`;
  `MapInsert`/`MapRemove` deliberately withheld on map adapters to uphold Frost
  ownership contracts), `deny.toml` feature bans for `rapidhash`/`foldhash`,
  and `verification/backend-features.json` evaluation metadata (benchmarked in
  `w2_backends`, with matched-hasher `rpds` vs `imbl` comparisons).
- **Verification metadata and documentation:**
  Added `7` curated Wave W2 benchmark targets (`445` cases -> `29` targets /
  `6,261` cases total), expanded curated catalog coverage to `1,433` cases
  across `67` contracts (`0` scaffolds), added explicit owner obligations across
  `verification/crate-standards-validation/api-obligations/` (`155` obligations
  total / `149` public-library obligations, `0` uncovered), and recorded Wave
  W2 benchmark results and trade-offs in [docs/benchmarks.md](docs/benchmarks.md).

## Unreleased — Performance optimization wave (`frost-9fn`)

- **Benchmark tagging, scaling sweeps, profiler filtering, BAAB lock, and offline visualization (`frost-9fn.9`):**
  Added zero-dependency structured tag metadata (`BENCH_TAGS`, `BenchTagFilter`,
  per-package `bench-tags.json` validated for exact two-way name and typed-value
  parity in `verification/catalog`, and `override ... := $(value ...)` Make
  parse-time guards), opt-in multi-size scaling sweeps (`N = 64..65,536`,
  non-power-of-two sizes, `String`-key ordered cases, `contained_in`/`containing`
  interval-tree guardrails, and `clustered` Elias-Fano cases bringing the
  workspace inventory to `5,815` cases across `21` targets), `!needs_drop`
  `CopyMeasuredKey<T>` in `frost-test-support`, single-target selector-forwarding
  `scripts/bench-profile.sh` with strict CSV case-set verification and sanitized
  `top-symbols.tsv`, serialized compare-and-reclaim shared host lock
  (`scripts/bench-lock.sh`) covering `make bench`/`bench-quick`/`bench-profile`
  and paired frozen-binary `BAAB` (`scripts/bench-baab.sh` with required
  per-pair control drift and complete guardrail roster gates), allowlisted
  `*.provenance.json` sidecars (`frost-bench-provenance/v1`), and pure-stdlib
  offline `scripts/bench-visualize.py` (`make bench-viz`) generating atomic,
  byte-identical SVGs with provenance footers under `docs/benchmark-assets/` and
  a union-case HTML explorer with control-shift flagging.
- **Deterministic `stats_alloc` accounting harnesses (`frost-9fn.8`):** Added
  `harness = false` single-threaded `allocation_accounting` (`43` cases,
  including `SmallFiber` removal rows) and `exotic_alloc_accounting` (`20` cases,
  including `max_retries=0` single-attempt rows and a pinned 8-retry scratch
  reuse check) integration targets verified via `scripts/check-alloc-roster.sh`
  against `allocation-rosters.json` inside `make zero-alloc` (debug and
  `--release`) with strict exit-2 CLI validation.
- **Stored & interval pure-safe optimizations (`frost-9fn.1`–`.4`, `.8`; paired `BAAB` ledger gains):**
  - `FrozenHashMultimap` / `FrozenHashSetMultimap`: packed 8-byte `FiberSpan`,
    direct 4-allocation cycle-swap builder (`1,037 -> 4` allocs, `-99.6%`,
    paired `BAAB` `1.473x` faster at `N = 65,536`), and `SmallFiber::{One,Two}`
    eager thaw (`1,025 -> 513` allocs).
  - `FrozenOrdered{Map,Bag,Multimap}`: shared pure-safe zero-bounds-check
    branchless slice narrowing (`ordered_search.rs`, skewed above `4,096`, with
    strict-provenance `.addr()` rank recovery; see dated waiver and standalone
    `H-N3b` ablation in
    [docs/design/decisions.md](docs/design/decisions.md#ordered-slice-narrowing-skew-threshold-2026-12-10)),
    improving `n = 65,536` `hit_50` lookup by paired `BAAB` `3.858x`
    (`FrozenOrderedBag`, standalone skew ablation `4.529x`) and `2.191x`
    (`FrozenOrderedMap`, standalone skew ablation `2.251x`), plus eager
    streaming `Csr::into_fiber_iter()` thaw (`1.290x`, `-45.7%` allocs, `-22.4%`
    bytes) and `1.309x` `ordered_multimap` `n = 4,096` lookup recovery.
  - `FrozenBimap` / `Mutable{Ordered,Hash}Bimap`: SoA mutable storage (`O(1)`
    zero-alloc `freeze`/`thaw`, paired `BAAB` `1,053x`/`1,185x`), compact `u32`
    `SortedIds`, and tie-breaker-free `plan()` (`1.287x` build, `1.254x` `n = 65,536`
    `hit_50` lookup).
  - `FrozenHashBag` / `FrozenOrderedBag` / `FrozenOrderedMultimap`: bounded
    algebra pre-sizing and exact distinct counting (`-88%` to `-100%` reallocs;
    `1.168x` `hash_bag` build).
  - `FrozenIntervalTree` & `FrozenIntervalMap`: zero-stack `Stab`/`Cover`
    cursors, pivot-inline `NodeView` with cold `min_hi` extrema, strictly
    stable single-pass partition, exact `depth()` presizing (`18 -> 0` reallocs),
    and sorted zero-temp-alloc `try_from_disjoint_by` (paired `BAAB` `2.097x`
    `n=16,384` stab, `2.12x` tree build, `1.537x` disjoint map build).
- **Exotic & adapter pure-safe optimizations (`frost-9fn.5`–`.8`; paired `BAAB` ledger gains):**
  - `frost-mphf`: precomputed `SipKey`, fast 64/128-bit `Hasher` absorption,
    branchless `bucket_of`, 4-way pipelined batch reads, reusable
    `PlacementScratch`, `O(B)` degree counting sort, and release-validated
    zero-`Option` in-place cycle-leader permutation (`1.499x` `mphf_map.get`,
    `2.385x` `get_batch`, `1.154x` build, `82 -> 10` multi-retry allocs).
  - `frost-filter`: precomputed `SipKey`, `[u32; 513]` dual-32-bit Lemire draws
    + 2-register `u64` SWAR `FrozenBlockedBloom` (`2.172x` `hit_0`, `1.766x`
    `hit_100`), direct peeling `positions(digest)` + 4-way batching (`1.749x`
    `fuse8` / `1.874x` `xor8`), and merged attempt-0 digest extraction with
    reusable `u32` `PeelScratch` (`1.520x` `fuse8` build, `7 -> 5` allocs).
  - `frost-integer`: single-`select0` bounded-scan `locate`, zero-search
    `next_geq`/`prev_leq`, private `Q=256` `EfHighBits` select index (compounded
    paired `BAAB` `2.642x` `contains`, `2.139x` `select`, `3.290x` `next_geq`,
    `3.973x` `prev_leq`, `-53.5%` build bytes), branchless `select_in_word` +
    zero-temp-alloc dense `select_directory`, and `Chunked`/`Dense` exact-capacity
    builders, heap `boxed_words` initialization, and single-pass
    `LowSink`/`ScratchOrBitmap` merges (`19.91x`/`44.62x` `u32.runs` intersect,
    `1.974x` `u32.factory_chunks` recovery, `-93.0%` `chunked_from_dense` bytes,
    `110 -> 0` reallocs).
  - `frost-adapters`: cross-crate `#[inline]` parity on `RoaringSetOps` and
    `FixedBitSetOps` (`roaring.frost_count` `1.0005x`, within `0.995x` native parity).
- **Clean-tree receipts & honest refreshed report:** Archived clean-tree
  (`source_dirty: false`) measurements, allowlisted `*.provenance.json` sidecars,
  source-bound Iteration-0 and post-wave allocation JSONs, SOTA samples, A/A and
  paired `BAAB` receipts, and a normalized `44`-row ledger under
  `verification/benchmarks/perf-wave/`; refreshed [docs/benchmarks.md](docs/benchmarks.md)
  with paired `BAAB` headlines and explicit regression/trade-off disclosures.

## Unreleased — Wave W1 benchmarks, contract conformance, coverage, and verification standards

- **Architecture records (`ADR-0021`–`ADR-0034`):** Recorded
  [ADR-0021](docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md)
  closing `frost-adp` as `KEEP` (adaptive engines stay in `frost-stored`,
  keeping the `12 + 1` workspace layout unchanged),
  [ADR-0033](docs/design/adr/0033-high-performance-external-crate-backends.md)
  (external backend qualification gates),
  [ADR-0034](docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md)
  (additive features and adaptive policy builders), and Wave W2/W3 planning ADRs
  `ADR-0022`–`ADR-0032`, indexed in
  [docs/design/decisions.md](docs/design/decisions.md) and
  [docs/README.md](docs/README.md).
- **Parameterized contract conformance harness (`frost-wou.12`):** Added
  zero-dependency `crates/frost-test-support/src/contracts/` (29 exported
  closure/macro runners across `read`, `value`, `freeze_thaw`, `ownership`,
  `batch`, `algebra`, `domain`, `adapters`, `exotic`, `concurrent`, `policy`,
  and `backend_parity`), enforced `frost-test-support`'s empty `[dependencies]`
  and dev-only inbound edges in `make feature-isolation` (`CR-BOUND-1`), and
  wired per-crate contract conformance suites across all 13 workspace packages.
- **Catalog hardening, 100% curation, and API obligation inventories (`frost-wou.6`):**
  Closed static validation holes in `verification/catalog/src/main.rs`
  (strict array shapes, cross-kind case/contract ID uniqueness, `syn`-backed
  `fn:`/`literal:` verification skipping nested `macro_rules!`, disabled
  `#[cfg(any())]`/`#[cfg(false)]`, ambiguous bare names, and cfg-gated
  unconditional claims, `--require-curated` zero-scaffold enforcement, and
  mechanical API obligation schema/aggregate checks); curated all 1,298
  catalog cases to **0 scaffolds** across 53 contracts (preserving every
  existing stable ID under `CR-META-1`); and populated the unified 13-package
  public API obligation inventory under
  [verification/crate-standards-validation/api-obligations/index.json](verification/crate-standards-validation/api-obligations/index.json)
  (`137` obligations total: `130` `covered`, `6` `partial`, `0` `uncovered`, `0`
  `waived`, `1` `not-applicable` on dev-only `frost-test-support`; `131` across
  the 12 public-library packages).
- **Matched-scope coverage baseline & observation tooling (`frost-wou.7`, `frost-wou.9`):**
  Expanded semantic API and boundary tests across all crates and froze the
  Wave W1 exact-ratchet baseline on `aarch64-apple-darwin` (`98f50c19`, Rust
  1.99.1 commit `58cf8f9c35b3`, `cargo-llvm-cov` 0.9.3, Homebrew LLVM 23.1.7)
  at **97.669% lines** (`28,156/28,828`), **97.370% regions**
  (`44,203/45,397`), and **98.333% functions** (`5,131/5,218`), exceeding the
  `>= 90% / >= 90% / >= 85%` targets (`scoped_exact_ratchet_enforced` PASS,
  sanitized repo-relative export archived under
  `verification/archive/coverage/`). Added
  `scripts/coverage-observe.sh` (`frost-coverage-observation/v2`, positive
  branch denominator guard, and `make coverage-profiles` across 10 isolated
  facade profiles — `10/10` measured locally).
- **Mutation shards, license/advisory gates, and build/profile tooling (`frost-wou.8`, `frost-wou.13`, `frost-q5l`):**
  Added `scripts/mutation-baseline.sh` (five deterministic shards: `buf`,
  `publication`, `set-ops`, `plan`, `integer-policy`;
  `frost-mutation-observation/v1` and `frost-mutation-triage/v2` with
  timeout-inconclusive promotion guard) wired into manual `verification.yml`
  dispatch; added root [deny.toml](deny.toml), `make deny`, and
  [verification/backend-features.json](verification/backend-features.json);
  added manual `.github/workflows/kache-experiment.yml`,
  `scripts/kache-ci-experiment.sh`, and hardened `scripts/bench-profile.sh`.
- **Normal benchmarks, Criterion pilot, and published results (`frost-wou.11`, `frost-d1s`):**
  Hardened `crates/frost-test-support/src/bench.rs` (exact `FROST_BENCH_LIST=1`,
  `BenchFilter::from_env()`, black-boxed I/O, exit `2` on zero matches) and
  `Makefile` (`override ... := $(value ...)` parse-time guards above
  `FROST_KACHE`, `make bench`, `make bench-list`, `make bench-quick`,
  `make bench-criterion` backed by `scripts/bench-native.sh` and
  `scripts/bench-criterion.sh`). Added `hashed_collections` (`108` curated
  cases) and `bags_multimaps_bimaps` (`180` curated cases) in `frost-stored`,
  closed exotic benchmark gaps in `exotic_mphf`, `exotic_filters`, and
  `exotic_lpm`, added isolated `verification/criterion-pilot` (`criterion
  =0.5.1`, added to `forbidden_isolated` / `forbidden_roster`), executed the
  full timed native, SOTA, and 5-round paired Criterion suites (`a228a200` and
  refreshed `c0517ab2` passes; archived in `verification/benchmarks/w1-baseline/`),
  and published [docs/benchmarks.md](docs/benchmarks.md).

## Unreleased — Phase E6 static functions and membership filters

- Added `FrozenStaticFunc<K, V>` and `StaticFunction` for keyless evaluation
  on the build domain. Exact MPHF collections continue to verify keys.
- Added `frost::filter` with `FrozenBinaryFuse8`, `FrozenBinaryFuse16`,
  `FrozenXor8`, `FrozenXor16`, and `FrozenBlockedBloom`. `MayContain`
  returns possible membership and has no false negatives on build keys.
  Checked `Prefiltered` pairs use filter negatives to skip an exact lookup
  and verify positives against the frozen backing store.
- Registered four finite-model cases (`T-FORMAL_MODELS-077` through `080`),
  bringing the exotic law tally to 10 of 10. Added the isolated standard-library
  comparison runner and `bench-sota`, `perf-ab`, and `bench-callgrind`.
- Pinned coverage to `cargo-llvm-cov 0.9.3` and included the activated exotic
  crates in workspace mutation examination. The updated exact coverage
  baseline is due at Stage E6-INT-3.

## Unreleased — Phase E5 exotic frozen structures (`ADR-0020`)

- **Workspace activation (`11+1` active packages, `ADR-0020`):** Activated Tier
  2 `#![no_std]` + `alloc` `#![forbid(unsafe_code)]` packages `frost-trie`
  (`prefix`) and `frost-mphf` (`mphf`) — each depending solely on `frost-core`
  with zero external dependencies — alongside granular features
  `frost-integer/succinct` (zero `roaring` dependency) and
  `frost-interval/lpm` (zero required external dependencies; optional
  off-by-default `ipnet-2` and `cidr-0_3`). Phase E6 activation is recorded
  above.
- **Core read capabilities (`frost-core::read`, re-exported at `frost::read`
  and `frost::prelude`):** Added `PrefixCount`, `PrefixLookup`,
  `PrefixMapLookup`, and `RankSelect` while keeping the `22`-trait workspace
  seal inventory unchanged.
- **Prefix tries (`frost-trie`, `frost::prefix`, `frost::profile::Prefix`):**
  Added flat DFS-preorder compressed radix tries `FrozenPrefixSet<K>`,
  `FrozenPrefixMap<K, V>`, `PrefixBimapSide<K>`, `PrefixKey`, `PrefixQuery`,
  `PrefixBytes`, `newtype_prefix_key!`, and `PrefixBuildError` with binary
  `0x00`/`0xFF` and empty-key fidelity, UTF-8 character-boundary safety on
  `str`, zero-allocation prefix queries, O(1) trie-sharing `keys_set()` /
  `map_values()`, non-`Clone` `Rejected` zero-drop recovery, `SnapshotValue` /
  `SnapshotBimapSide`, and `<= 0.55x` `Box<[String]>` footprint on
  `hierarchical_urn_8k`.
- **Succinct monotone sets and rank/select bitsets (`frost-integer/succinct`,
  `frost::succinct`, `frost::profile::EliasFano`):** Added `EliasFano`
  (`FrozenEliasFanoSet<K>`, `FrozenEliasFanoMap<K, V>`, `EliasFanoBimapSide<K>`,
  `EliasFanoError`) over `K: WordCodec<Word: MachineWord> + Copy` with
  `u128`-safe `{0, u64::MAX}` span arithmetic and optional `int-set` bridge,
  plus standalone `FrozenRankSelectBitSet` (`universe_len() <= u32::MAX` cap
  returning `CapacityExceeded` intact above, `<= 9` rank and `<= 20` select
  probes via `ProbeCounts`, `<= 1.25` bits/universe-bit, `RankSelectLayout`,
  `SnapshotValue`), leaving `FrozenIntSet`'s four-variant `Storage<W>`
  unchanged.
- **Minimal perfect hash collections (`frost-mphf`, `frost::mphf`,
  `frost::profile::Mphf`):** Added pure-`core` two-level skewed pilot-seed
  `MphfIndex` (`<= 4.5` bits/key at `n = 1,000`, `<= 3.8` bits/key at
  `n = 100,000`), `MphfPolicy`, `MphfError`, exact stored-key verified
  `FrozenMphfSet<K>` and `FrozenMphfMap<K, V>` (`0` false positives),
  `MphfBimapSide<K>`, zero-copy `keys_set()` / `map_values()`, non-`Clone`
  duplicate/retry zero-drop recovery, and `SnapshotValue` / `SnapshotBimapSide`.
- **Canonical bit prefixes and LPM (`frost-interval/lpm`, `frost::lpm`):**
  Added canonical `BitPrefix` (`Ipv4Net`, `Ipv6Net`, `BitNet<W>`,
  `PrefixError`), flat DFS-preorder compressed Patricia `FrozenLpmSet<P>` and
  `FrozenLpmMap<P, T>` (`LpmPolicy::compact()`, `BatchLpm`, `SnapshotValue`,
  exact-prefix `SetContains<P>` vs `contains_addr(&P::Addr)` firewall),
  single-pass `O(N)` `compile_to_interval_set()` / `compile_to_interval_map()`,
  and optional `ipnet-2` / `cidr-0_3` interop (`frost::backend::{ipnet, cidr}`).
  `LpmPolicy::fast_ipv4()` stride-table acceleration stays deferred
  `[spike-required]`.
- **Composable bimaps, benchmarks, formal algebra, and documentation:**
  Expanded `FrozenBimap` to the `6 x 6 = 36` composable side matrix across
  `Stored`, `Hashed<S>`, `Encoded`, `Prefix`, `EliasFano`, and `Mphf`; added
  four exotic benchmarks (`exotic_prefix`, `exotic_elias_fano`, `exotic_mphf`,
  `exotic_lpm`, reaching `18/18` targets and `4,885` listed cases); added six
  Phase `E5` finite models (`T-FORMAL_MODELS-071`..`076`, reaching `76/76`
  curated cases) and [docs/design/algebra/exotic.md](docs/design/algebra/exotic.md)
  registering `[PREFIX-COMMON]`, `[EF-SELECT]`, `[MPHF-EXACT]`, `[LPM-CANON]`,
  `[LPM-SPECIFICITY]`, and `[LPM-INTERVAL-PARITY]` (`67` total laws in
  `docs/design/algebra/catalog.json` at the end of Phase E5).

## Unreleased — Phase E4 facade, snapshots, and verification

- **Facade.** Finalized the feature-gated prelude and explicit exports for
  `frost::{profile,bimap,integer,interval,domain,region,concurrent}`.
  Stored parallel iterators are available at `frost::adapters::rayon` with
  `rayon-1`. Added the tested `profiles` example and registered the
  `interval` example, including interval-only builds.
- **Snapshots.** The ArcSwap store and the Loom mutex model share the
  conditional publication and retry policy. `publish_if_current` compares
  allocation identity and returns `Err((input, observed))` on a mismatch.
  The original input can contain move-only values. Added Loom cases
  `T-LIB-109` through `T-LIB-112`, real-backend facade admission and
  contention tests, and tests that retain encoded storage projections after
  publication and store drop.
- **Public boundary.** Added isolated downstream integer-key probes and
  facade-only compile-fail cases for private workspace interfaces and
  rejected `SnapshotStore` types. Positive siblings exercise public paths.
- **Allocation and footprint.** Consolidated borrowed-query allocation
  checks with separate allocation and reallocation controls. Added
  `make bench-footprint` for deterministic debug and release footprint
  bounds, and the `footprint` catalog tag.
- **Benchmarks.** Added `integer_maps`, `integer_bags`, `integer_multimaps`,
  `integer_bimaps`, and `interval_indexes` with deterministic fixtures and
  listing inventories. These inventories describe benchmark cases.
- **Formal models and catalog.** Added finite models for E0–E4 laws
  (`T-FORMAL_MODELS-059` through `T-FORMAL_MODELS-070`) and linked them to the
  algebra obligations. The catalog reports 0 uncurated contracts. See [CRATES.md](CRATES.md) for canonical counts.


## Unreleased — Phase E3 ranked encoded families, overlapping interval trees, Allen proofs, and calibration harnesses

### Added

- **Shared ranked integer storage and encoded families (`frost-integer`, re-exported at `frost::integer` and `frost::profile::Encoded`):**
  Added crate-private `RankIndex` (`SortedZeroCost`, `DenseSuperblocks` with
  512-bit superblocks, and `ChunkedDirectory` with `Box<[u64]>` base ranks and
  `[u16; 128]` bitmap prefixes; Roaring excluded), zero-allocation `[usize; 64]`
  stack batch kernel `rank_block` (`RANK_MISS = usize::MAX`), `IntRankedKeys`
  (with crate-internal `try_merge_entries`), `IntRankedLayout`, `IntRankRepr`,
  `IntRankedPolicy`, `IntRankedPrice`, `IntRankedPrices`, five-stage checked
  `u128` + `Layout::array` staging ledger `IntRankedLedger`, and
  `IntSetError::{BudgetExceeded, StagingOverflow}` with zero rank bytes added
  to `FrozenIntSet`. The ranked planner now separates budget rejection from
  staging and addressability overflow. `BudgetExceeded` reports an actionable
  `required_bytes: u128` for retrying the recovered input with a larger total
  budget. `StagingOverflow` carries the stage and wide required size and can
  require a different layout or smaller input. Landed all five frozen encoded
  ranked families —
  `FrozenIntMap<K, V>` (`IntMapIter`), `FrozenIntBag<K>` (biased
  `IntBagCountRepr::{AllOne, U8, U16, U32, U64}`, `IntBagBuildError::{Count(BagCountOverflow), Keys(IntSetError)}`,
  and five borrowed bag operations returning Tier 1 `BagCountOverflow`),
  `FrozenIntMultimap<K, V>`, `FrozenIntSetMultimap<K, V>` (`IntFibers`,
  relational `compose`), and `EncodedBimapSide<K>` — all implementing local
  `SnapshotValue` (plus `SnapshotBimapSide` on `EncodedBimapSide`), together
  with frozen-only `MapProfile`, `BagProfile`, `MultimapProfile`, and
  `BimapSideProfile` impls for `Encoded` and `FrozenMapEngine` for
  `FrozenIntMap`. Verified by `tests/ranked_storage.rs`, `tests/ranked_map.rs`,
  `tests/ranked_bag.rs`, `tests/ranked_multimap.rs`, `tests/policy_mutants.rs`,
  `src/integer/bimap.rs`, facade `encoded_gat_join.rs` and `3x3`
  `encoded_bimap_conformance.rs`, `zero_alloc_queries.rs`, fuzz replay target
  `crates/frost-integer/fuzz/fuzz_targets/encoded_ranked_families.rs`
  (`T-ENCODED_RANKED_FAMILIES-001`), and isolated `crates/frost-integer/verification/kani/`
  (`frost-integer-kani`, wired into `make kani` and `make bounded`).
- **Tier 1 bag and bimap protocol extensions (`frost-core`, re-exported at `frost`):**
  Hoisted canonical `BagCountOverflow` to Tier 1 `crates/frost-core/src/bag.rs`
  (re-exported unchanged by `frost-stored`, `frost-integer`, and
  `frost::BagCountOverflow`). Added
  `BimapSideInspect::KeyView<'a>: Borrow<Self::Key>` + `key_view_at`,
  `BimapEngine::pair_views`, `SidePlanCause { Codec, Capacity, Domain }`,
  `SidePlanError::Invalid { index, cause }`, and
  `BimapError::{LeftInvalid, RightInvalid}` (re-exported at `frost::bimap`) so
  reference and decoding bimap sides share one equality, union, ordered-hash,
  and typed-rejection contract. Added `crates/frost-core/tests/plan_mutants.rs`
  (`C-FREEZE-PLAN-DIAGNOSTICS`).
- **Overlapping interval trees (`frost-interval`, re-exported at `frost::interval`):**
  Added concrete `FrozenIntervalTree<V, T>`, `IntervalTree<V, T>`,
  `EntryId(NonZeroU64)`, `TreeLimits`, `TreeError`, `TreeRejection`,
  `TreeEntryRef`, and `TreeMatches` in
  `crates/frost-interval/src/overlap_tree.rs` (re-exported at
  `frost_interval::*` and facade `frost::interval::*`). Supports canonical-cut
  zero-allocation stack-cursor queries (`stab`, `overlapping`, `contained_in`,
  `containing`, with empty laws `overlapping(empty) = empty`,
  `contained_in(empty) = empty`, `containing(empty) = all`), event-cut `depth()`
  sweep grouping tied cuts and omitting zero-depth gaps, monotone `EntryId`
  high-water preservation across `freeze`/`thaw` including empty trees,
  two-phase deferred-`Drop` mutation (`try_insert`/`remove`/`remove_entry`) and
  move-only capacity recovery, and `SnapshotValue` admission for
  `FrozenIntervalTree` while keeping `Intervals` strictly disjoint. Verified by
  `crates/frost-interval/tests/overlap_tree.rs` (`T-OVERLAP_TREE-001`..`012`),
  facade `interval_zero_alloc.rs`, and `profile-downstream` probes.
- **Allen 13-relation algebra proofs (`frost-domain`):** Registered the
  `CR-META-7` `"allen"` catalog tag (`T-DOMAINS_AND_INTERVALS-007`,
  `-019`..`-022`, `T-LIB-066`, `T-LIB-072`) and expanded verification with an
  independent carrier-membership oracle across discrete, dense, and covered
  domains, explicit dense `Meets`/`Overlaps`/`Before` and extrema cases,
  6-slot (`3,375` placements / `409` normalized weak orders) and 7-slot
  (`9,261` placements / `409` normalized weak orders) abstract oracles, all
  `169 × 13 = 2,197` per-cell single-bit flip controls, full relation-algebra
  axioms (`2,197` triples), and a `Continuum` compile-fail `E0277` doctest.
- **Calibration harnesses (`frost-integer`, `frost-interval`):** Added
  bench-only `PROBE-RANKED-01` (`crates/frost-integer/benches/ranked_calibration.rs`,
  `B-RANKED_CALIBRATION-001`, `1,357` inventory cases) and `PROBE-PACKED-06`
  (`crates/frost-interval/benches/packed_calibration.rs`,
  `B-PACKED_CALIBRATION-001`, `751` inventory cases). `IntRankedPolicy::auto()`
  crossover constants remain provisional (`[spike-required]`) pending dual-host
  native `aarch64` + `x86_64` `T33` calibration measurements.
- **Formal algebra, OpenSpec, `CRATES.md`, and crate documentation (`E3-DOCS`):**
  Added `docs/design/algebra/interval-trees.md` (`FROST-ALG-INTERVAL-TREES`,
  registering `ITREE-BAG`, `ITREE-QUERY`, `ITREE-DEPTH`, `ITREE-ID-PHASE`,
  `ITREE-ATOMIC`, `ITREE-SNAP`) and `ALLEN-PARTITION`/`ALLEN-CONVERSE`/
  `ALLEN-COMPOSE` in `docs/design/algebra/intervals.md` and `catalog.json`;
  aligned `openspec/changes/unify-profiles-domains-intervals/` (`encoded-collections`,
  `interval-collections`, `design/03`) with `IntBagBuildError` and deferred
  distance queries; synchronized `CRATES.md` §6 and `verification/catalog/README.md`
  with Phase `E3` catalog, isolated-harness (`12`), and benchmark-inventory
  (`9` targets / `5` inventories / `3,030` cases) counts; and updated maintainer
  contracts and crate READMEs/changelogs.

## Unreleased — Phase E2 profiles, stored families, and interval regions

### Breaking changes

- Adopt `BimapEngine<LS, RS>` for frozen bidirectional maps and select
  concrete sides through `frost::profile::FrozenBimap`. Use `get_by_left`
  and `get_by_right` in place of `get_right` and `get_left`, respectively.
  Match construction and algebra errors as `BimapError` in place of
  `BimapConflict`. Import `BimapThaw` or use `From` to thaw into a matching
  ordered or hashed mutable bimap. The explicit `frost::family` module
  keeps `BimapSideBuild` and `BorrowedBimapSide` private.
- Replace `frost_stored::family::multimap::SetFibers` with
  `frost::read::MultimapSliceRef` (owned by `frost-core`). Use
  `get_values` to borrow a fiber. An absent key returns an empty slice.
- Ordered `range` and, on mutable maps, `range_mut` accept one range
  parameter. This affects `FrozenOrderedMap`, `FrozenOrderedSet`,
  `MutableOrderedMap`, `MutableOrderedSet`, and `AdaptiveOrderedMap`.
  Use `range_by_bounds` and `range_mut_by_bounds` to specify the query type.
- Canonical `FrozenIntervalMap` construction and operations that coalesce
  results require `Eq` where they previously accepted `PartialEq`.
  Use `RawIntervalMap` for custom equivalence or payloads without `Eq`.
- `Scoped::all`, `Scoped::is_all`, and `Scoped::complement` require
  `S: ScopeCarrier<C>`. The new `ScopeCarrier` trait names the values a scope
  admits. The built-in identity tags (`()`, the integer types, and `String`)
  admit the whole domain, so their results do not change. A checked universe
  returns its own set from `all`, and `complement` returns the universe minus
  the region, so the result stays inside the universe. A custom scope needs a
  `ScopeCarrier` implementation to use these three methods.
- `Scoped<C, S>` is a `SnapshotValue` only when both `C` and `S` are. The
  built-in identity tags are now `SnapshotValue`. A custom scope that is only
  `Clone + Eq` no longer passes the snapshot check.
- `SortedBimapSide` has a required method, `sorted_pair`, with no default.
  `Hash for BimapEngine` uses it, so a side cannot claim sorted order without
  stating it. This trait is implemented only inside the Frost crates.

### Added

- Option A profiles `Stored`, `Hashed<S>`, `Encoded`, `Intervals`, and
  `Inline<N>`. The facade `frost::profile` exports the aliases
  `FrozenSet`/`MutableSet`, `FrozenMap`/`MutableMap`,
  `FrozenList`/`MutableList`, `FrozenBag`/`MutableBag`,
  `FrozenMultimap`/`MutableMultimap`,
  `FrozenSetMultimap`/`MutableSetMultimap`, and `FrozenBimap`.
- `BatchContains`, `BatchValueRef`, and `BatchMultimapSliceRef` borrowed
  reads. All write-to-slice operations validate output length before lookups
  or writes.
- Ordered and hashed bags with checked multiplicities and totals, hardened so
  entry removal and `clear` detach entries and update totals before running user
  `Drop`s. Contiguous frozen sequence and set multimaps expose borrowed fibers
  and set-fiber relation composition, with single-lookup last-fiber removal and
  deferred drops. Ordered and hashed bimap sides support the shared frozen
  engine and their own mutable builders.
- Ordered range parity across `FrozenOrderedMap`, `FrozenOrderedSet`,
  `MutableOrderedMap`, `MutableOrderedSet`, and `AdaptiveOrderedMap`, with
  `ADR-0019` recording the binary-search seek ceiling for sorted-slice engines
  and the B-tree seek ceiling for standard-tree mutable engines.
- Zero-slack frozen interval sets and maps, `RawIntervalMap::normalize`,
  transactional mutable `IntervalMap` updates, and interval profile and
  snapshot implementations. Interval sets and maps retain storage
  proportional to canonical boundaries.
- `frost::region`, including `CyclicSet`, `ProductSet`, `ProductFiber`, and
  shared `Universe` checks through `ScopedIntervalExt`. Checked construction
  requires an extensional domain so every `OutOfUniverse` witness contains a value.
- Bounded discrete integer conversion under `interval,int-set`. The
  internal `word_runs` helper feeds `from_int_set` and
  `FreezeWith<Intervals>`. The reverse conversion uses `try_to_int_set`,
  `IntBridgePolicy`, and `IntBridgeError`.
- The isolated facade `profile-downstream` consumer and interval fuzz
  workspace. `make dep-isolation` checks dependency graphs, feature
  forwarding, and harness isolation (`frost-wou.10`). Ordered set algebra
  and dense padding Kani harnesses use bounded operand arrays and stack
  result buffers (`frost-k4n`).

## Unreleased — Unified Value Domains, Blanket `IntKey`, `frost-interval` Adoption & Phase `E1` Docs (`T13`–`T15`, `E1-DOCS`)

- Implemented unified Tier 0 `crates/frost-domain` (`#![no_std]`, zero-`alloc`
  default, `#![forbid(unsafe_code)]`, re-exported as `frost::domain`):
  sibling `WordCodec` (`MachineWord` `u32`/`u64`/`u128`, `IntWord` `u32`/`u64`,
  cross-target `usize`/`isize -> u64`, `bool`, integers, `NonZero*`, `char`)
  and `OrderedDomain` (4-way compiler-sealed `Density`: `Discrete`, `Covered`,
  `Dense`, `Continuum`, plus sealed `ExtensionalDomain`), canonical `Cut<T>`
  with maximal-element protection, `Interval<V>` (with `ExtensionalDomain`-gated
  equality/subset/Allen `relate` and constructible `Continuum` intervals for
  `SystemTime`/`Instant`), 13-relation Allen algebra, `DomainQuery<Q>` zero-alloc
  borrowed queries (`with_word`, `QueryRange`, `OrderedEndpoint`/`OrderedRange`),
  separated-bound `Lex<(A, B)>` with stable 5-class `CardClass` `Ranked`/
  `BoundedCardinality` bounds, `NotNanF32`/`NotNanF64`, `CyclicInterval`/
  `LatticeInterval`/`FiniteSet`/`ProductRegion`/`Scoped<C, S>`, hygienic
  `#![no_implicit_prelude]`-verified `newtype_codec!`/`newtype_domain!`/
  `bounded_domain!` macros, `EpochNanos` + exact 1ns `jiff-0_2`/`time-0_3`
  codecs with non-wrapping `Duration::MAX` `AffineDomain` bounds (`chrono-0_4`
  excluded per `RUSTSEC-2026-0543`), straight-line Kani helpers in
  `crates/frost-domain/verification/kani/`, and `crates/frost-collections/tests/zero_alloc_queries.rs`
  (`stats_alloc`) (`T13`, `T14`).
- Unified `frost-integer`'s `IntKey` as a blanket trait
  `pub trait IntKey: WordCodec<Word: IntWord> + Copy` with
  `#[diagnostic::on_unimplemented]` guidance, deleted all 15 duplicate integer
  codecs (`+ bool` gained via `frost-domain`), and updated all compiled
  external sites, docs, and `int-key-downstream` (`E0119`/`E0277` controls) to
  implement `Domain` + `WordCodec` / `newtype_codec!` (`T15`).
- Adapted `crates/frost-interval` onto unified Tier 0 `frost-domain` (`T15`):
  deleted the 9 duplicate domain/cut/float/finite/temporal modules, wired
  `frost-domain` and `frost-core` (`alloc`, `domain`) workspace dependencies,
  added pure-`core` `#[doc(hidden)]` `Density::__Slot` zero-overhead side-bit
  elision on `Discrete`/`Covered`, gated extensional set equality/subset on
  `ExtensionalDomain`, and preserved all existing tests, `Direct` proptest
  replay, unwind sweeps, `examples/interval.rs`, and baseline catalog IDs.
- Synchronized Phase `E1` target-architecture documentation across
  `CRATES.md` (`CR-BOUND-2`, `CR-BOUND-3`, `CR-META-5` counts), `TOOLS.md`,
  `docs/design/algebra/{README.md,domains.md,catalog.json}`,
  `docs/design/{crate-split-plan,architecture,collection-algebra}.md`,
  `docs/verification.md`, `docs/maintainers/*` + multi-CLI rule mirrors,
  `crates/frost-collections/README.md`, and internal crate READMEs, changelogs,
  and docs (`E1-DOCS`).

## Unreleased — `Layout F1a` 3-Way Core Split & Crate Renames (`T12`)

- Split `crates/frost-collections-core` into three `#![forbid(unsafe_code)]`
  workspace crates under `Layout F1a`:
  - `crates/frost-core`: `#![no_std]`, zero-`alloc` default, zero third-party
    collection dependencies, optional `domain = ["dep:frost-domain"]`,
    owning `read`/`write`/`plan`/`iter`, `ContiguousSlice`, `Shrink`,
    `SealExt`, `TryFreezePlan`, `22` workspace-convention seals (including
    `Eligible`, `SnapshotValue`, `SnapshotBimapSide`, `StrictEntries`,
    `sorted_unique::Canonical`), `Frozen<B>`, stdlib backends,
    `tests/formal_models/`, and `verification/verus/`.
  - `crates/frost-stored`: `#![no_std]` + `alloc`, depending on `frost-core`,
    `frost-domain`, and `frost-buf`; owns `Compact`/`Sorted`/`CompactExt::compact()`
    with local RFC 2451 impls for all 14 stdlib / `Frozen<stdlib>` types,
    mutable/frozen ordered/hash/vec/adaptive families, local `SnapshotValue`
    impls, and `set_laws`/`ordered_set_algebra`/`sorted_validation` Kani
    proofs in `#![forbid(unsafe_code)]` `crates/frost-stored/verification/kani/`.
  - `crates/frost-adapters`: `#![no_std]` zero-`alloc` default, depending only
    on `frost-core`; provides safe `#[repr(transparent)]` `Adapter<T>` and
    `Copy + Clone` `AdapterRef<'a, T: ?Sized>` for all 10 non-concurrent
    third-party backends (`arrayvec-0_7`, `phf-0_14`, `hashbrown-0_17`,
    `indexmap-2`, `smallvec-1`, `fixedbitset-0_5`, `slotmap-1`, `imbl-7`,
    `roaring-0_12`, `fst-0_4`), extension traits (`FstFrozenExt`,
    `RoaringSetOps`, `FixedBitSetOps`, `SlotMapFrozenExt`, `SmallVecFrozenExt`,
    `ArrayVecFrozenExt`, `IndexSetFrozenExt`), `ContiguousSlice` for
    `SmallVecAdapter`/`ArrayVecAdapter`, in-place `FreezeWith<Shrink>` on
    `Hashbrown*`/`Index*`/`SmallVecAdapter`, and the `dense_padding` Kani proof
    in `#![forbid(unsafe_code)]` `crates/frost-adapters/verification/kani/`.
- Renamed `crates/frost-collections-integer` to `crates/frost-integer`
  (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, granular
  `int-set = ["dep:roaring"]`, zero normal dependency on `frost-stored` or
  `frost-buf`, local `SnapshotValue` impl for `FrozenIntSet<K>`, plan-side
  `TryFreezePlan<S>` for `IntSetPolicy`).
- Renamed `crates/frost-collections-concurrent` to `crates/frost-concurrent`
  (`std`, `#![forbid(unsafe_code)]`, `frost-core` as its sole workspace normal
  dependency, local `LiveMapTypes`/`LiveElementType` supertraits plus
  `ConcurrentSetLookup::contains` for `dashmap-6`/`scc-3`/`crossbeam-skiplist-0_1`,
  `SnapshotStore` gated on `arc-swap-1` using `frost_core::SnapshotValue`,
  deleted legacy `frost-concurrent/int-set` and passthrough features, moved
  cross-crate snapshot tests to `crates/frost-collections/tests/`).
- Closed `frost-r0a` by removing legacy `int-set` from `frost-core`,
  `frost-adapters`, and `frost-concurrent` so `frost::backend::roaring` is
  exposed strictly under `roaring-0_12` (`frost-adp` remains open).
- Updated `frost-collections` facade explicit re-exports, split cross-crate
  benchmarks (`set_operations`, `performance_review`) to
  `crates/frost-collections/benches/`, migrated all catalogs and benchmark
  inventories preserving 100% of existing IDs (`482` tests, `504` cases, `14`
  contracts, `922` benchmark inventory entries across `7` targets), removed
  legacy passthrough exemptions from `make feature-forwarding`, expanded
  `make feature-isolation` to enforce zero engine deps in `frost-concurrent`
  and zero `frost-buf` in `int-set`/`interval`/`arrayvec-0_7`, and updated
  `.github/workflows/verification.yml` and `verification/shell/makefile.bats`.

## Unreleased — `Layout F1a` Tier 0 leaves (`T11`)

- Scaffolded Tier 0 leaf crate `crates/frost-domain` (`#![no_std]`, zero-`alloc`
  default, `#![forbid(unsafe_code)]`, `exclude = ["verification/**"]`,
  `alloc` never enabling `jiff?/alloc`, `arbitrary-1` gated on `std`, no
  `rayon-1`, no `chrono-0_4` per `RUSTSEC-2026-0543`). Wired `domain` on
  `frost-collections` (re-exporting `frost::domain`), hoisted `jiff` and `time`
  to root `[workspace.dependencies]`, and decoupled facade `jiff-0_2`/`time-0_3`
  so temporal features activate `domain` without pulling `alloc`, `frost-buf`,
  or `frost-interval` (while weakly forwarding `frost-interval?/{jiff-0_2,time-0_3}`).
- Extracted Tier 0 leaf crate `crates/frost-buf` (`#![no_std]` + `alloc`, zero
  workspace/external dependencies) as the **sole** workspace crate permitted to
  contain `unsafe` code (`CRATES.md` `CR-BOUND-3`), relocating
  `crates/frost-collections-core/src/adaptive/seq/buf.rs` to
  `crates/frost-buf/src/buf.rs` with all safety invariants intact, enabling
  `#![forbid(unsafe_code)]` on `frost-collections-core`, adding
  `#![forbid(unsafe_code)]` `frost-buf/tests/inline_buf.rs`, and relocating the
  `InlineBuf` Kani proofs (`T-LIB-024..026`) into `#![forbid(unsafe_code)]`
  `crates/frost-buf/verification/kani/`.
- Renamed dev-only `crates/frost-collections-test-support` to
  `crates/frost-test-support` (`publish = false`, `#![forbid(unsafe_code)]`,
  zero Frost deps) across all workspace manifests, dev-dependencies, imports,
  catalogs, and coverage exclusions.
- Atomically updated `verification/ast-grep/rules/` (`crates/frost-buf/src/**`),
  `Makefile` (`COVERAGE_IGNORE_REGEX`, ratchet guard, `miri`/`bounded`/`kani`,
  `feature-isolation`, `embedded`), `verification/coverage/{coverage-policy.json,README.md}`,
  `.github/workflows/verification.yml`, `verification/shell/makefile.bats`,
  `TOOLS.md`, `CRATES.md`, `docs/maintainers/*`, and all synchronized multi-CLI
  rule mirrors enumerated in `docs/maintainers/agent-clis.md`.
- Registered first-use `CR-META-7` catalog vocabulary (`domain`, `buf`,
  `zero-alloc`; `adapters` already registered) across
  `verification/catalog/src/main.rs`, `verification/catalog/README.md`, and
  `CRATES.md` §6.

## Unreleased — interval package

- New package `frost-interval`: value domains with order-preserving
  encodings, `FrozenIntervalSet`, `FrozenIntervalMap` and `IntervalSet`.
  The facade re-exports it as `frost::interval` behind the new feature
  `interval`; `jiff-0_2` and `time-0_3` add temporal domains (`chrono-0_4` was
  dropped due to `RUSTSEC-2026-0543` marking `chrono 0.4.45` unmaintained on
  `2026-09-14`, preserving strict `cargo audit --deny warnings` with zero
  ignores).
  Design record: `docs/design/proposals/frozen-box.md`. No existing public
  item changed.

## Unreleased — crate split (`frost-wlt`)

No public API or behaviour change so far.

- Rewrite epic `frost-wlt` and its tasks after two adversarial reviews; the
  design is `docs/design/crate-split-plan.md`. Tasks `.2`–`.5` are closed as
  superseded. New issues: `frost-adp`, `frost-r0a`, `frost-k4n`.
- Record pre-move baselines under `verification/results/crate-split/`: public
  API paths and executed test counts for five feature profiles.
- `scripts/require-tests.sh` fails a lane whose test selection executes no
  test; the Miri, bounded and Loom lanes use it. `make doctest-codes` checks
  `compile_fail` error codes with the pinned nightly.
- Four `compile_fail` doctests now name their error code. Every catalog
  contract has a curated case.
- The repository is now a Cargo workspace. The package moved unchanged to
  `crates/frost-collections`; its README moved with it and the root README is
  a workspace overview. Recipes name the package with `-p`.
- The catalog tool reads one catalog per package plus a root catalog, with
  package-relative paths and one namespace of IDs. `make package` tests a
  scratch copy of each member's packaged file set.
- Extract `frost-collections-core`: everything except the integer and
  concurrent modules. `frost-collections` re-exports it at the same paths.
  Capability-trait implementations for `dashmap`, `scc` and
  `crossbeam-skiplist` types now live in core's backends. No public path
  changed.
- Extract `frost-collections-integer`: the `integer` module. The facade
  re-exports it under `int-set`. No public path changed.
- Extract `frost-collections-concurrent`: live access and snapshot
  publication. `frost-collections` is now re-exports, feature forwarding and
  documentation only. No public path changed. `make feature-forwarding`
  checks that every layer declares the features of the layers below it.
- Move every test and bench target to the package that owns the code it
  exercises, and the workload factories and benchmark timing helpers to the
  new dev-only `frost-collections-test-support`. Three test files are split
  between two packages; no test body changed. Catalog and benchmark-inventory
  records live with their targets.
- Move the isolated harnesses to the packages they exercise: Kani and Verus
  to core, the fuzz package to integer, Loom to concurrent, the downstream
  codec check to the facade. The nine Kani harnesses that verified before
  verify again.
- Move package-specific design and evidence documents into each package's
  `docs/`, and give each internal package a README and a changelog.
- `prepare-baseline.sh` and `make integer-ab` handle a workspace-layout
  baseline. The coverage scope excludes the fuzz and test-support packages.
- Miri is not run in the execution session, by maintainer instruction; GitHub
  CI runs `make miri`. See `verification/results/crate-split/README.md` for
  what ran and what did not.
- Correct the integer fuzz oracle: an empty `Auto` result may be an empty
  operand's storage and keep that operand's representation. libFuzzer found
  the case; the library was right. The input is now a seed with a replay test.
- `make catalog-inventory` computes each bench target's package-relative path
  with forward slashes, so it accepts Windows paths from Cargo metadata.
- Record fuzzing, mutation-testing and benchmark comparisons of the split
  tree against the pre-split revision.
- The maintainer approved the crate split plan as executed on 2026-11-14 and
  waived three lanes that the execution host could not run; they stay tracked
  as `frost-k4n`, `frost-v3s` and `frost-c7b`. Epic `frost-wlt` is closed.
- CI no longer runs Miri on push or pull request. `ci.yml` keeps the
  error-code check (`make doctest-codes`); `verification.yml` runs `make miri`
  in its nightly and release tiers.
- CI runs the host job on Linux only. The macOS and Windows runners are
  disabled for now because of their cost; `ci.yml` says how to restore them.
- Agents add no attribution to commits, pull requests, comments, code or
  documents. The rule is in `AGENTS.md`; `.claude/settings.json` and
  `.github/copilot-instructions.md` apply it to Claude Code and Copilot.
- `TOOLS.md` names the package directories under `crates/` in its navigation
  roots and command examples.
- Add repository configuration for Claude Code, Codex, the Antigravity CLI and
  Copilot: rules that ask before a slow lane, a push or a workflow edit, a
  low-cost agent for mechanical file edits, a gate-running skill, path-specific
  instructions and review priorities for Copilot.
  `docs/maintainers/agent-clis.md` lists each file and what a repository file
  cannot set.
- Register the optional `hashline` server for hash-anchored file edits in each
  agent CLI, and document it in `TOOLS.md`. An edit names lines by a content
  hash and is refused when the file has changed since it was read.

## Unreleased — prior-art survey of the value-domain algebra

Documentation only. No source, feature, or public API change.

- Add a curated prior-art survey of the proposed algebra as
  `docs/research/reports/value-domain-algebra-prior-art.md`, with its input
  under `docs/reviews/supplied` and its sources in the research catalog.
- Add four proposed laws to `docs/design/algebra`: `BAG-MONUS`,
  `BIMAP-COMPAT`, `CLOSURE-STABLE`, and `CTX-KEY`. Record established terms
  as aliases; rename nothing.
- Check those laws on finite domains in the Rust model tests
  (`crates/frost-collections-core/tests/formal_models`): twelve cases, which
  include the eight wrong definitions and the eight counterexamples of the
  survey's first check script. That JavaScript script and its mutant runner
  are not kept.
- Correct the bag chapter: the lack of a finite complete axiom basis does not
  rule out proving individual rewrites.

## Unreleased — value-domain algebra documents and rules entry

Documentation only. No source, feature, or public API change.

- Add proposed contracts for value domains and collection algebras under
  `docs/design/algebra`, with a research supplement and a finite model under
  `docs/research/formal-models`. Nothing in them is implemented.
- `AGENTS.md` is now a symlink to `docs/maintainers/agent-rules.md`. Its
  previous text is `docs/maintainers/implementation-contracts.md`.
- Record that public API compatibility is not a constraint for the planned
  refactor. Semantic contracts, feature additivity, and unsafe confinement are
  unchanged.
- Repoint seven verification-catalog contract sources to the implementation
  contracts. No catalog ID changed.
- Port the finite formal models from a Node script to the Rust test target
  `tests/formal_models` (42 catalogued cases). It checks each law against
  wrong definitions and runs `FrozenOrderedSet`, `FrozenHashSet`,
  `FrozenOrderedMap`, and `FrozenVec` on the same inputs.
- `CRATES.md` now requires self-contained packages (CR-LAYOUT-9) that own
  their formal models and proof harnesses (CR-LAYOUT-10).
- Generate the formal-model domains with `exhaust`, `itertools`, `proptest`
  and `proptest-state-machine` (new dev-dependencies) instead of hand-written
  generators, and add operation-sequence tests of the real mutable set
  families. The catalog tool now discovers `prop_state_machine!` tests.
- Add Kani harnesses that check `FrozenOrderedSet` operations against the
  left-representative rule, and spec-level Verus proofs of the algebra laws
  under `verification/verus` with a pinned `make verus` target.
- Record the first Kani solver run: nine of eleven harnesses verify under Kani
  0.68.0; `ordered_set_algebra` and `dense_padding_does_not_create_members` do
  not finish on a 15 GB host.

## Unreleased — emptied adaptive tree ranges

- Fix `AdaptiveOrderedMap::range` and `range_mut` panicking on inverted or
  equal-excluded bounds when the map is in Tree form and was emptied by
  `remove`, `pop_first`, `pop_last`, or `retain`. A std tree emptied by removal
  keeps its root and validates bounds; the Sorted form and the documented
  contract do not. Both forms now return an empty range. `MutableOrderedMap` and
  `MutableOrderedSet` keep std's behavior, as documented.

## Unreleased — family construction and iterator costs

Found by an independent review of the non-integer modules. No public API or
semantic contract changes.

- `InlineVec::extend_from_slice` appends to spilled storage with one bulk
  `Vec::extend_from_slice` instead of a push per element.
- `MutableHashSet::extend` (and `from_iter`) reserves from the lower size hint,
  as `MutableHashMap::extend` already does.
- `AdaptiveHashMap::extend` (and `from_iter`) fills the linear form entry by
  entry, so promotion still depends on distinct keys, and sizes the table for
  the rest of the input once it exists.
- Fix `MutableHashMap::extend`, `MutableHashSet::extend`, and the table phase of
  `AdaptiveHashMap::extend` reserving the whole size hint on a nonempty table.
  Extending with keys already present doubled the table and hashed every
  stored key again: capacity 1,835,008 to 3,670,016 for one million keys, where
  `std::collections::HashMap::extend` keeps 1,835,008. A nonempty table now
  receives half the hint, as the standard collections do; an empty one still
  receives all of it. The map had this behavior before this series; the first
  version of the set and adaptive changes above copied it.

- `MutableOrderedMap` and `MutableOrderedSet` `from_iter` stage, sort stably,
  and reduce through the frozen builder, then build the tree in bulk, as
  `AdaptiveOrderedMap::from_iter` already does. First-key and last-value
  retention are unchanged. Collection now needs O(n) temporary staging.

- Crate-owned iterator wrappers forward `last`, `nth`, `min`, `max`, and
  `count` to the backend iterator, which answers them from one end for ordered
  trees and slices. `Keys` and `Values` forward `last`, `nth`, and `count`.

## Unreleased — integer profile optimizations

No public API, feature, representation candidate, policy limit, or Hash event
stream changes. Measurements and their limits are in
the historical optimization record (`crates/frost-collections-integer/docs/integer-optimization-validation.md`, archived in git history).

- Forward `fold` from `IntSetIter` and `EncodedValues` to the storage traversal,
  which selects the representation once. `for_each`, `sum`, and other `fold`
  adapters gain; `for` loops and `collect` still call `next`. `count` returns the
  cached remaining count without visiting or decoding members.
- Shorten the Sorted result path. Sorted/Sorted results use operation-specific
  merges that reserve the output and copy both tails in bulk, and copy the larger
  operand in whole segments when the other is at most 1/32 of its size; intersection keeps
  the galloping cursor but selects its kernel once. The Roaring partition
  pre-check and forced-Roaring construction scan members only when the cached
  bounds span more partitions than the limit. The planner survey stops once the
  Roaring score can no longer beat the selected candidate; the selected backend
  is unchanged.
- Keep the Sorted difference cost comparison overflow-free for large slice
  lengths, including 32-bit targets.
- Classify staged codes before sorting. Input that arrived strictly ascending
  skips the sort and deduplication. Input that arrived strictly descending is
  reversed. Other unsorted input is sorted through a temporary bitmap when its
  span is no larger than the staged codes. The validation pass over the sorted
  codes is unchanged, so error variants and indices are unchanged on every path.
- Cache the Roaring partition count, container count, and memory score with the
  immutable native value. Policy eligibility checks on identity, empty, and
  equal-result shortcuts, result planning, and the copy heuristic no longer
  rescan every container. Every storage root grows by 8 bytes for 32-bit words
  and 16 bytes for 64-bit words.
- Add `fold` to the ordered family's `SetUnion`, `SetDifference`, and
  `SetSymmetricDifference` cursors: one merge loop, then each remaining tail as
  a slice traversal. `for_each`, `sum`, and other `fold` adapters gain when one
  operand ends early; `collect` and `for` loops still call `next`. Comparisons
  and yielded references are unchanged.
- Detect runs in sorted Roaring construction with one comparison per 32 codes
  instead of one per code. Runs of 63 or more codes are always inserted as
  ranges; the built value is identical for every input.
- Fix two paths that returned a new storage root for a result equal to an
  eligible operand, against the documented sharing rule. A union that adds no
  member to a Sorted operand with more occupied partitions than the native
  limit now shares that operand. An empty intersection or difference shares an
  empty eligible operand instead of allocating a header. Results were equal
  before and after; only allocation identity and cost change.

## Unreleased — research corpus and rationale

Documentation only. Source, features, dependencies, CI, and the Rust 1.99.1 /
edition 2024 toolchain are unchanged.

- Open the README with Frost's rationale: semantic laws, the frozen lifecycle,
  the engines it is meant to serve, and a current/proposed/outside-scope table.
  Add a documentation map and reading paths. Keep every existing example.
- Add a doctested README example of representative rules with hand-written
  `PartialEq`, `Eq`, and `Hash`, correcting the supplied report's derived-trait
  sketch.
- Add the [Frozen API guide](crates/frost-core/docs/frozen-api.md): frozen value kinds,
  plans, error recovery, representative laws, access models, costs, the integer
  profile, snapshot admission, and a separate proposal section.
- Add the curated research corpus under `docs/research/`: index, manifest,
  source catalog, per-input citation map, integration audit, curated reports,
  synthesis, five templates, and focused prompts.
- Preserve the computed-sets summary and the supplied handoff archive unchanged
  under `docs/reviews/supplied/`. The full computed-sets report, its template,
  and a standalone algebraic-foundations report were not recovered.
- Correct the collection-algebra guide: map report capability names to existing
  traits, record unresolved package naming, state the `fst` n-ary merge cost
  with its stream-count and key-length factors, and list sketch corrections.
- Record the decision to keep one library package; a `frost-api` facade over a
  `crates/frost-*` workspace stays an unadopted proposal.

## Unreleased — collection algebra research integration

- Preserve both supplied Frost research reports and add a linked synthesis for
  map, sequence, bag, multimap, bimap, and prefix-index contracts and verification.
- Keep the current single-library architecture. New families, expression APIs,
  and the reports' workspace split remain proposals.
- Record all five attachment digests, existing Windows-fix conflict resolutions,
  and fresh checkout validation separately from supplied historical evidence.

## Unreleased — revision 2 integrated with the reviewed main project

- Integrate shared immutable storage into `FrozenIntSet`: O(1) clone, allocation
  identity diagnostics, and policy-compatible reuse of identical algebra results.
  An empty set now allocates a shared header. Use `Arc` on pointer-atomic targets
  and `Rc` elsewhere; preserve ordinary pointer auto traits and alloc-only support.
- Add explicit `IntSetPolicy::chunked()` storage with 2^16-code Array, Bitmap,
  and Full containers. Changed results share untouched containers but copy the
  flat directory. This does not implement a persistent tree or lazy expressions.
- Preserve the main project's `IntSetLimits`, all four `*_with_policy` methods,
  minimum-limit composition for commutative operations, left limits for
  difference, bounded Dense promotion, and canonical member/run Hash events.
  Shared, empty, and equal-result shortcuts still enforce output policies.
- Retain the existing automatic memory score and 128-byte Dense preference;
  reject revision 2's unconditional small-window Dense floor and larger-limit
  inheritance. Automatic construction does not select Chunked.
- Add narrow signed/unsigned, character, address-sized, and narrow unsigned
  nonzero codecs. Decoding checks the logical type's valid range.
- Add chunk/payload diagnostics, extend policy and Hash regression coverage to
  all four representations, and retain the supplied property-test seed.
- Preserve the newer generic set-algebra design and prior evidence. Supplied
  revision benchmarks remain historical inputs, not measurements of the merged
  tree. See the historical integration review (`docs/reviews/revision2-integration-review.md`) and
  supplied validation (`docs/revision2-integration-validation.md`, both archived in git history).

## Unreleased — Make-based development tasks

- Normalize native Windows `jq` CRLF output before passing discovered feature
  names, example names, and package paths to Cargo; cover all three with regressions.
- Replace verification dispatchers with GNU Make targets for builds, checks,
  profiles, feature matrices, packaging, ownership diagnostics, and formal tools.
- Replace the Python documentation-link checker with a Bash 3.2+ helper and
  use `jq` for Cargo metadata. Add shell/Make failure-path tests.
- Update CI and current contributor guidance; preserve historical evidence.
- Carry the non-atomic integer target and bounded Dense/Chunked Miri regressions
  into the Make targets and CI.

## Unreleased — general set-algebra design

- Review generic frozen algebra and coverage gaps across mutable families,
  exact wrappers, persistent sets, bitmaps, and FST streams.
- Propose typed borrowed views with operation-specific bounds, explicit
  materialization, and separate value/lending/runtime execution profiles.
- Specify stored-representative provenance independently of membership and
  order, including XOR reassociation and nonlocal cancellation counterexamples.
- Add an isolated finite semantics oracle and retain baseline verification
  evidence. This is design work; no new production API or backend is implemented.

## Unreleased — views research and proposed ownership profiles

- Preserve the supplied lazy-views research and add adversarial, primary-source,
  and performance audits with versioned issue/PR status and evidence limits.
- Propose explicit borrowed `IntSetExpr` queries and a separate
  `PersistentIntSet` profile. These are documentation designs, not implemented
  APIs; current integer algebra remains eager.
- Add an isolated executable model for cardinality-bound formulas, with finite
  domains and recorded results. It does not execute a production view engine.
- Correct the integer module's stale std-requirement documentation to match
  the tested alloc-only feature boundary.

## Unreleased — integer output policies and compact algebra

- Keep Dense results for small encoded updates and promote wide Dense unions to
  Roaring instead of unconditionally enumerating sorted output. Add safe bounded
  byte conversion and representation-aware mixed operations.
- Retain `IntSetLimits` on every set. Union/intersection/XOR compose the smaller
  limits; difference retains the left limits. Add four fallible `*_with_policy`
  operations for explicit result selection, including identity and empty cases.
  These limits constrain representations, not total allocation or process memory.
- Use native equality and sorted Roaring builders. Hash canonical members or maximal runs
  consistently across representations; existing hash outputs change and are not
  a persistent format. Keep ordered comparison over canonical ascending codes.
- Prefer Dense when the estimated Roaring saving is at most 128 bytes. Preserve
  competitive legal Dense and Roaring outputs without unnecessary conversion;
  tiny Dense updates do not rescan all members. The allowance is a transparent policy value, not a speed guarantee.
- Support the complete integer profile with `no_std + alloc`, weakly forward
  `std` to the optional Roaring dependency, and preserve native adapter APIs.
  Consumers that disable default features and previously relied on `int-set`
  to enable standard-library APIs must now also request `std` explicitly.
- Add output-size, limit-composition, boundary, hashing, and repeated snapshot
  regressions; include a complete prior source archive and a common comparative
  harness. See `docs/integer-output-validation.md` and
  `docs/integer-output-benchmarks.md` for executed evidence and remaining gates.

## Unreleased — typed integer profile

- Add the explicit `integer::FrozenIntSet<K>` profile and complete `int-set`
  feature, preserving all ordinary mutable/frozen pairings and existing defaults.
- Add safe extensible `IntKey`, sealed `IntWord` widths, signed order-preserving
  encodings, and checked nonzero integer codecs.
- Add validated key/code construction, source-recovering integer freeze plans,
  explicit and automatic storage policies, value iteration, wide cardinality,
  and distribution diagnostics.
- Provide fixed sorted/dense/Roaring candidates, aligned local dense windows,
  encoded materialized algebra, counts, predicates, and mixed-representation
  operations. Reuse the existing supported Roaring implementation and SIMD paths.
- Add adversarial codec, boundary, mixed-storage, downstream-extension, and
  exhaustive tests with comparative benchmarks. See `docs/integer-validation.md`
  for executed results and precise limits; harness presence is not a proof result.

## Unreleased — integration and production hardening

- Integrate `SnapshotStore::load_guard`, `peek`, `publish_if_current`, and `update`.
  The public guard is crate-owned and can retain its exact version as an Arc.
- Specify identity comparison, rejected-value recovery, displaced-version return,
  repeated callbacks, panic behavior, retention costs, and progress limits.
- Split concurrency traits, backend adapters, snapshot API, and retry policy into
  cohesive modules without changing existing public paths.
- Add deterministic snapshot regressions, actual retry-helper schedule exploration,
  exhaustive finite collection/ownership tests, and isolated Loom/Kani harnesses.
  Tooling presence is not a proof result; see `docs/production-readiness.md`.
- Keep the prior ordered kernel after direct comparison with the attached gallop
  replacement; incorporate stronger skew and predicate regressions instead.
- Correct benchmark setup/operation accounting and native baselines, add focused
  ordered/adaptive/snapshot targets, and preserve raw comparison evidence.
- Organize design/review/maintainer documentation; add AGENTS.md, contributor and
  security policies, composable verification commands, and pinned CI actions.
- Preserve the library's dependencies, Rust 1.99.1/edition 2024, no_std boundaries,
  feature additivity, family pairings, and default hasher policy.

### Prior performance pass retained

- Keep the 0.4.0 public API, Rust 1.99.1 target, edition 2024, dependencies,
  feature model, and mutable/frozen family pairings.
- Add monotonic seeking for skewed ordered set operations, same-storage and
  endpoint shortcuts, and bulk intersection dispatch. Keep the balanced merge.
- Split dense bitmap word loops into shared spans, masked boundaries, and
  suffixes; handle one/two-word results directly and remove provably redundant
  per-word overflow checks. Preserve dirty-padding and universe semantics.
- Reuse small adaptive-map entry lookup results instead of searching twice.
- Transfer existing ordered-set and adaptive sorted-map buffers to owning
  Rayon iteration; forward native bulk operations from set iterator wrappers.
- Add 16 regression cases and a 140-case before/after benchmark corpus with
  native controls. Record both gains and tradeoffs in `docs/reviews/performance-review.md`.

## 0.4.0 — 2026-11-08

### Fast frozen set operations

- Add borrowed lazy union, intersection, difference and symmetric difference
  for `FrozenOrderedSet` and `FrozenHashSet`.
- Preserve the left stored representative on union/intersection overlaps,
  including hash intersections that scan the smaller right operand.
- Add result-free intersection, union, difference and symmetric-difference
  cardinality queries, plus complete subset/superset/disjoint relations.
- Use monotonic merge scans for ordered sets and smaller-side probing for hash
  intersection and disjointness. Different hashers are supported without
  requiring `Clone` or `Default`.
- Add corresponding frozen-result operations and scalar kernels for
  `Frozen<RoaringBitmap>`, `Frozen<RoaringTreemap>` and `Frozen<FixedBitSet>` under
  their existing feature flags.
- Bound FixedBitSet operations by each operand's logical universe and ignore
  dirty native padding without rewriting either source.
- Add the tested `set_operations` example, adversarial and differential tests,
  and a dependency-free release-mode comparison benchmark.
- Retain Rust **1.99.1**, edition **2024**, and the existing additive feature
  model. See `docs/set-operations.md` and `docs/reviews/historical-verification.md` for exact contracts and
  results.

## 0.3.0 — 2026-11-08

This revision refactors the attached `0.1.0-proto` project into the previously
reviewed family architecture, while retaining and correcting its useful adaptive
profiles, entry APIs, and framework integrations. `docs/design/decisions.md` compares
the two inputs and records the selected design. This is a source distribution;
the manifest remains `publish = false`.

### Required Rust version

- Pin `rust-toolchain.toml` and required CI jobs to **Rust 1.99.1**.
- Set Cargo `rust-version = "1.99.1"` and retain **edition 2024**.
- Keep nightly limited to Miri and compile-fail diagnostic-code checks. Normal
  builds, tests, Clippy, documentation and embedded builds use the pinned release.
- Refresh `Cargo.lock` and verify using `--locked`.

### Selected public architecture

- Keep the canonical `family` modules and their private storage. `frost::mutable`
  and the prelude reexport the same types; they are not duplicate implementations.
- Provide five ordinary mutable/frozen pairs: vector, hash map, ordered map,
  hash set and ordered set. Add `MutableOrderedSet`, `MutableHashSet` and
  `FrozenHashSet` to complete the attached project's families.
- Retain crate-owned occupied/vacant entry handles and map iterator wrappers.
  Mutable keys and a mutable backend escape hatch are not exposed.
- Restore explicit native interoperability aliases: mutable `from_vec` and
  `from_map`, `into_vec`, map `into_map`, and set `into_set`. Keep the attachment's
  existing `into_hash_map`, `into_btree_map`, `into_hash_set` and `into_btree_set`
  names where applicable.
- Restore mutable map `IndexMut`, strict ordinary-family builders, and explicit
  hash builders that accept a hasher without requiring `Clone` or `Default`.
- Preserve the attachment's `MapTypes` supertrait for map mutation. `SetInsert`
  likewise shares its element type through `ElementType`.
- Keep `InlineVec`, `AdaptiveHashMap` and `AdaptiveOrderedMap` as explicitly
  selected profiles. Promotion and demotion policies remain separate from Cargo
  feature selection.
- Keep exact `Frozen<B>` for audited native backends. There is no `Mutable<B>`
  facade, universal map enum, or public backend-marker parameter on ordinary
  families.

### Advanced and concurrent collections

- Retain the attachment's `hashbrown-0_17` and `indexmap-2` integrations.
- Add `smallvec-1`, `arrayvec-0_7`, `imbl-7`, `roaring-0_12`, `fixedbitset-0_5`,
  `slotmap-1`, `phf-0_14` and `fst-0_4`.
- Add `dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1` and `arc-swap-1`.
- Separate borrowed entries, borrowed values, decoded values and reconstructed
  elements through capability traits. Preserve natural `u64` bitmap cardinality.
- Keep live concurrent access guard-scoped and synchronous. `SnapshotStore`
  publishes whole approved frozen values and rejects live mutable containers.
- Reexport enabled dependencies from `frost::backend`; native specialized
  operations remain available without forwarding their entire APIs.
- Provide additive `advanced`, `concurrent` and `frameworks` feature groups.
  Enabling a feature does not change an existing ordinary family's representation,
  hasher or trait bounds.

### Framework integrations

- Retain Serde, Rayon, Borsh, Arbitrary and Schemars, and extend all five to the
  added set families.
- Encode logical members and entries, without private representation tags,
  capacities, hashers or runtime growth policies.
- Make framework tests run when the corresponding feature is enabled alone.
- Correct Rayon bounds so traversal does not require unused hashing capabilities
  and a hasher need not be `Send` when it stays on the calling thread.
- Apply family duplicate rules to ordered parallel input. Document that an
  unordered source has no deterministic duplicate winner.
- Remove redundant sorting and an output allocation from ordered parallel
  collection. Document temporary staging for native hash/tree parallel traversal.
- Reject hash-key cardinality collapse in strict Borsh family decoding, including
  defensive handling of inconsistent user `Ord` and `Eq` implementations.
- Preserve native wire semantics for exact `Frozen<B>`. Document that strict
  decoding does not impose a total input-size or allocation budget.

### Correctness and API fixes

- Reject overflowing `InlineVec::reserve` requests before changing storage,
  including nonempty zero-sized element collections.
- Construct fitting inline collections directly in their inline storage.
- Deduplicate ordered family construction in place after stable sorting.
- Enforce first stored key representative / last map value through explicit
  insertion in hash-family bulk builders. Set builders keep the first element.
- Remove unnecessary `Clone`, `Default` and ordering bounds from operations
  that only move already-valid owned data.
- Clarify strict-builder ownership: the error returns the rejected duplicate,
  while other consumed entries are dropped. It is not an input-recovery API.
- Document adaptive map panic guarantees: the collection remains valid, but a
  user hashing/comparison panic during rebuilding does not promise rollback.
- Bound FixedBitSet member traversal by its logical universe while preserving
  native raw padding; make SecondaryMap membership independent of the source map.

### Verification and examples

- Add nine executable examples with tests that call the actual example scenario.
- Include README Rust examples in rustdoc.
- Add regression tests for ownership, destructor panics, iterator panics,
  duplicate representatives, custom hashers, wire strictness, schemas, concurrent
  access and snapshot publication.
- Provide `scripts/verify.sh` for core-only, alloc-only, default, all-feature and
  each of the nineteen optional integrations independently, plus actual example
  execution, warnings-denied Clippy/rustdoc and optional embedded/Miri checks.
- Add required Rust 1.99.1 CI jobs, bare-metal builds and separate nightly
  diagnostics. See `docs/reviews/historical-verification.md` for checks actually executed locally and
  their limits; CI configuration is not a claim that remote CI has run.

### Migration notes

| Earlier usage or assumption | Selected API or contract |
| --- | --- |
| Rust 1.88 from the attached prototype | Install Rust 1.99.1; edition remains 2024 |
| Import mutable types through `family` | Existing imports remain; `mutable` and prelude are convenience reexports |
| Standard HashSet compacted to an exact frozen wrapper | `compact()` returns the named `FrozenHashSet<T, S>` family; use `seal()` to retain an exact backend |
| Assume a strict-builder error returns all input | Recover only the duplicate carried by the error; other consumed entries are dropped |
| Expect `AdaptiveFrozenHashMap::thaw()` to recover a custom threshold | Pass the chosen policy to `thaw_with(policy)` |
| Expect compact ordered data to remember its adaptive origin | Use `AdaptiveOrderedMap::from_frozen(frozen, policy)`; ordinary `thaw()` always returns `MutableOrderedMap` |
| Treat every set as borrowed elements or every map as borrowed entries | Select the capability matching the storage: borrowed, decoded or reconstructed |
| Freeze a live concurrent collection | Use scoped concurrent access or publish an owned approved frozen snapshot |
| Expect feature flags to replace an ordinary family's backend | Select an explicit native backend or adaptive profile; feature flags only add integrations |
| Rely on deterministic duplicates from unordered parallel work | Supply an ordered source or resolve duplicates explicitly before collection |

The new types, capabilities and corrected contracts expand the crate, but this is
an intentional prototype-to-0.3 refactor, not a promise of blanket source or binary
compatibility with every earlier prototype. `docs/design/architecture.md` describes the maintained
contracts in detail.
