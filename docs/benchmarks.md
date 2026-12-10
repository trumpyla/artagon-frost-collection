---
id: FROST-DOC-BENCHMARKS
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-10
---

# Frost Benchmarks

This report records live, uninstrumented, answer-checked measurements on the
reference host using the root `Makefile` benchmark front door (`make bench`,
`make bench-sota`, and `make bench-criterion`). Every figure below comes from
archived timed runs stored under
[`verification/benchmarks/w1-baseline/`](../verification/benchmarks/w1-baseline/manifest.json);
slower paths, runner disagreements, and structural trade-offs are reported
beside wins. See [Benchmarking Frost](maintainers/benchmarks.md) for the
measurement contract and reproduction rules.

## Host and Provenance

| Field | Value |
| --- | --- |
| Observed UTC (two passes) | Pass 1 (10 targets): `2026-12-10T01:08:40Z` – `2026-12-10T01:12:30Z`; Pass 2 (3 refreshed targets + Criterion + SOTA): `2026-12-10T02:47:25Z` – `2026-12-10T03:05Z` |
| Source revisions & dirty flag | Pass 1: `a228a20049db5f23f8f1f4ca496f150804a10db3` (`source_dirty: true`); Pass 2: `c0517ab221c7f66ae57c143a1813311a78117027` (`source_dirty: true`, benchmark-harness / control fixes in `crates/frost-test-support/src/bench.rs` and bench files; zero library-crate `src` edits between passes) |
| Host / OS / CPU | `aarch64-apple-darwin`, `Darwin 27.2.0 arm64`, `Apple M2 Pro` (12 cores) |
| Compiler / Cargo / LLVM | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, LLVM `23.1.1` |
| Profile / flags | Cargo `--profile bench` (`release` for `bench-sota`), `RUSTFLAGS=""`, unpinned |
| Root `Cargo.lock` SHA-256 | `701801cd29c76a7e998b91aab6a8181051597a32145ed5a3d997940f0003dde5` |
| Criterion pilot `Cargo.lock` SHA-256 | `c0dc87f69447fc3a86f8a39825a593f03b95d1ab0b83e1566af76286d5153d19` |
| Workspace benchmark inventory | `21` workspace targets / `5,815` cases (`5,435` Wave W1 baseline + `380` opt-in scaling & guardrail cases) + `1` isolated Criterion pilot target / `1` case = `22` / `5,816` |
| Archived raw receipts | [`verification/benchmarks/w1-baseline/manifest.json`](../verification/benchmarks/w1-baseline/manifest.json) (`13` native CSVs + `host.json` = `1,874` timed rows, `sota-comparisons.csv`, Criterion `comparison-report.json` + `samples.csv`) |

## Charts (Deterministic Offline SVGs)

Generated offline from the archived raw CSVs using `make bench-viz` (`python3 -I scripts/bench-visualize.py`, standard library only, zero network assets, byte-identical across runs). Interactive filtering by crate, family, operation, size, role, and tag is emitted locally to `target/bench-viz/index.html`.

- **Multi-size 50%-hit lookup scaling (`ns/op`, log-X `N`, within-run min–max, `n=7`):**
  ![Multi-size lookup scaling curves](benchmark-assets/scaling-curves.svg)
- **Symmetric log-ratio speedups (`Control / Frost`, centered at `1.0x`, showing wins and losses):**
  ![Symmetric log-ratio speedups](benchmark-assets/speedup-ratios.svg)
- **Optimization deltas and Wave W1 headroom targets:**
  ![Optimization deltas](benchmark-assets/opt-deltas.svg)
- **Allocation accounting (`stats_alloc` counts and bytes; populated when `BENCH_VIZ_ALLOC` is supplied):**
  ![Allocation scaling](benchmark-assets/alloc-scaling.svg)

## 1. Normal Collection Families vs `std::collections`

Executed serially via `make bench BENCH=hashed_collections` (`108` timed cases)
and `make bench BENCH=bags_multimaps_bimaps` (`180` timed cases). Each hash
pair shares clones of one `RandomState::new()` over fixed-seed inputs.

Batch-divisor and timing contract:

- **Lookup (`ns/op`):** Seven single-direction families measure a `256`-query
  batch (`median_ns / 256`). `FrozenBimap` measures a `512`-query batch
  (`256` left + `256` right lookups) and is divided by `512` (`median_ns / 512`).
- **Iteration (`ns`):** Full `N`-element scan median (with `[min, max]` in
  archived CSVs).
- **Build (`ns`):** `measure_with_setup_output` keeps input cloning and final
  output `Drop` outside timing. `FrozenBimap`'s `std.build` control constructs
  both `BTreeMap` halves with native `.collect()`. For bags (`BTreeMap<K, u64>`,
  `HashMap<K, u64>`) and multimaps (`BTreeMap<K, Vec<V>>`,
  `HashMap<K, Vec<V>>`), `std::collections` has no bulk bag/multimap
  constructor, so their `std.build` controls use standard entry-API loops.
- **Freeze / thaw (`ns`):** Consuming transitions measured with input cloning
  and output drop excluded. Fast O(1) hash transitions (`FrozenHashSet`,
  `FrozenHashMap`, `FrozenHashBag`) use `measure_batched_setup_output` (batch
  of `K = 256 / 64 / 16` pre-built instances moved in one tight loop, amortized
  by `K`) to stay above single-call clock quantization. Those batched medians
  are upper bounds that include per-call `Vec::push` harness cost and an
  unmeasured hypothesis of cold per-instance memory access (medians rise with
  `N` even though the underlying move is O(1)), and each batched sample remains
  shorter than the `4 ms` unbatched calibration target.
- **Speedup:** `std / frost` (`> 1.00x` means Frost is faster; `< 1.00x` means
  `std` is faster).

### Lookup, Iteration, Build, Freeze, and Thaw (`n = 64, 4,096, 65,536`)

| Family (`std` Control) | `N` | 50%-Hit Lookup (`ns/op`, Frost `[min, max]` vs `std`) | Lookup Speedup | Full `iter` (`ns`, Frost vs `std`) | `iter` Speedup | `build` (`ns`, Frost vs `std`) | `build` Speedup | `freeze` / `thaw` (`ns`, Frost) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `FrozenHashSet` (`HashSet`) | `64` | `6.16` `[6.13, 6.18]` vs `6.14` | `1.00x` | `40.5` vs `40.8` | `1.01x` | `597` vs `595` | `1.00x` | `5.6` / `4.2` |
| `FrozenHashSet` (`HashSet`) | `4,096` | `6.20` `[6.17, 6.24]` vs `6.19` | `1.00x` | `3,148` vs `2,794` | `0.89x` | `35,686` vs `35,937` | `1.01x` | `11.3` / `5.6` |
| `FrozenHashSet` (`HashSet`) | `65,536` | `6.20` `[6.14, 6.47]` vs `6.50` | `1.05x` | `166,977` vs `164,579` | `0.99x` | `621,323` vs `613,588` | `0.99x` | `50.0` / `16.1` |
| `FrozenHashMap` (`HashMap`) | `64` | `6.42` `[6.38, 6.58]` vs `6.41` | `1.00x` | `48.1` vs `47.8` | `0.99x` | `600` vs `597` | `1.00x` | `5.5` / `3.8` |
| `FrozenHashMap` (`HashMap`) | `4,096` | `6.44` `[6.41, 6.51]` vs `6.37` | `0.99x` | `3,437` vs `3,412` | `0.99x` | `35,967` vs `35,805` | `1.00x` | `11.1` / `6.4` |
| `FrozenHashMap` (`HashMap`) | `65,536` | `6.44` `[6.41, 6.53]` vs `6.90` | `1.07x` | `159,259` vs `155,507` | `0.98x` | `675,114` vs `665,667` | `0.99x` | `46.5` / `15.5` |
| `FrozenOrderedMap` (`BTreeMap`) | `64` | `4.41` `[3.88, 6.38]` vs `5.96` | **`1.35x`** | `22.7` vs `71.3` | **`3.14x`** | `438` vs `601` | **`1.37x`** | `270.5` / `229.8` |
| `FrozenOrderedMap` (`BTreeMap`) | `4,096` | `19.28` `[18.43, 19.44]` vs `12.08` | `0.63x` | `1,529` vs `4,672` | **`3.06x`** | `40,715` vs `52,243` | **`1.28x`** | `13,737` / `9,693` |
| `FrozenOrderedMap` (`BTreeMap`) | `65,536` | `67.52` `[65.10, 110.61]` vs `16.98` | `0.25x` | `23,288` vs `74,558` | **`3.20x`** | `1,070,781` vs `1,335,521` | **`1.25x`** | `222,755` / `156,750` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `64` | `10.03` `[9.88, 10.35]` vs `5.77` | `0.58x` | `22.8` vs `73.7` | **`3.23x`** | `543` vs `2,750` | **`5.06x`** | `305.5` / `206.6` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `4,096` | `24.17` `[23.81, 24.63]` vs `10.99` | `0.45x` | `1,503` vs `4,946` | **`3.29x`** | `60,963` vs `322,344` | **`5.29x`** | `13,760` / `9,549` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `65,536` | `68.59` `[67.04, 69.30]` vs `15.83` | `0.23x` | `23,173` vs `136,198` | **`5.88x`** | `1,666,500` vs `7,428,042` | **`4.46x`** | `220,872` / `150,878` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `64` | `6.26` `[6.20, 6.42]` vs `6.28` | `1.00x` | `48.8` vs `48.3` | `0.99x` | `867` vs `1,035` | `1.19x` | `6.4` / `4.9` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `4,096` | `6.28` `[6.21, 6.48]` vs `6.22` | `0.99x` | `3,733` vs `3,665` | `0.98x` | `65,591` vs `70,087` | `1.07x` | `10.3` / `5.0` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `65,536` | `6.31` `[6.24, 6.37]` vs `6.28` | `1.00x` | `151,098` vs `151,957` | `1.01x` | `1,471,760` vs `1,367,385` | `0.93x` | `24.8` / `18.1` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `64` | `5.07` `[4.91, 5.23]` vs `7.49` | **`1.48x`** | `216.7` vs `241.8` | `1.12x` | `1,582` vs `6,387` | **`4.04x`** | `1,008` / `1,142` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `4,096` | `11.77` `[11.49, 12.76]` vs `12.20` | `1.04x` | `24,054` vs `25,518` | `1.06x` | `166,962` vs `777,385` | **`4.66x`** | `100,550` / `83,842` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `65,536` | `36.40` `[33.11, 37.40]` vs `18.40` | `0.51x` | `460,112` vs `585,037` | **`1.27x`** | `3,545,124` vs `16,611,125` | **`4.69x`** | `1,589,250` / `1,266,708` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `64` | `10.22` `[8.94, 92.44]` vs `8.26` | `0.81x` | `269.5` vs `237.7` | `0.88x` | `4,438` vs `2,577` | `0.58x` | `720.3` / `696.6` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `4,096` | `9.34` `[8.82, 9.48]` vs `8.15` | `0.87x` | `29,697` vs `35,506` | `1.20x` | `364,870` vs `185,452` | `0.51x` | `87,105` / `57,855` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `65,536` | `8.90` `[8.81, 8.92]` vs `8.08` | `0.91x` | `726,323` vs `616,406` | `0.85x` | `6,308,583` vs `3,224,500` | `0.51x` | `1,557,438` / `889,948` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `64` | `6.01` `[5.83, 8.71]` vs `6.01` | `1.00x` | `50.6` vs `71.7` | **`1.42x`** | `1,214` vs `1,204` | `0.99x` | `105.0` / `74.4` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `4,096` | `22.87` `[22.76, 23.67]` vs `11.88` | `0.52x` | `3,116` vs `4,615` | **`1.48x`** | `115,167` vs `97,255` | `0.84x` | `2,036` / `1,228` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `65,536` | `78.09` `[77.01, 79.24]` vs `18.29` | `0.23x` | `54,349` vs `74,158` | **`1.36x`** | `2,859,521` vs `2,317,583` | `0.81x` | `26,817` / `21,834` |

Key takeaways from the normal collection suite:

- **Hashed single-value families (`FrozenHashSet`, `FrozenHashMap`, `FrozenHashBag`):** Track `std::collections` closely across `N = 64..65,536` (`0.99x–1.07x` lookup at `6.16–6.44 ns/op`, `0.89x–1.01x` full `iter`, `0.93x–1.19x` build) while moving ownership on `freeze`/`thaw` in O(1) (`3.8–50.0 ns` amortized over batched transfers).
- **Ordered contiguous families (`FrozenOrderedMap`, `FrozenOrderedBag`, `FrozenOrderedMultimap`, `FrozenBimap`):** Full scans are `1.06x–5.88x` faster than `std::collections::BTreeMap` controls. Bulk builds span `0.81x–5.29x`: `FrozenOrderedMap` leads `BTreeMap::collect` (`1.25x–1.37x`), `FrozenOrderedBag` (`4.46x–5.29x`) and `FrozenOrderedMultimap` (`4.04x–4.69x`) lead `std` entry-API loops, while `FrozenBimap` trails dual `BTreeMap::collect` (`0.81x–0.99x`) because Frost builds two sorted index tables plus bijectivity checks. Small-`N` (`64`) point lookups span `0.58x–1.48x` (`FrozenOrderedBag` `0.58x`, `FrozenBimap` `1.00x`, `FrozenOrderedMap` `1.35x`, `FrozenOrderedMultimap` `1.48x`). At `N = 4,096` and `N = 65,536`, point lookups are `0.23x–0.63x` vs `BTreeMap` except `FrozenOrderedMultimap` at `N = 4,096` (`1.04x`); unmeasured hypothesis (no hardware PMU counters captured): binary-search branch mispredictions and stride cache misses on flat sorted arrays likely dominate large-`N` random lookups.
- **`FrozenHashMultimap`:** Trails `HashMap<K, Vec<V>>` on lookup (`0.81x–0.91x`) and build (`0.51x–0.58x`), with mixed full `iter` (`0.85x–1.20x`). Unmeasured hypothesis (no PMU counters captured): range-indexed value indirection and flat-value copy overhead during construction likely explain the gap; tracked as an optimization target.

## 2. Set Algebra, Adaptive Counterworkloads, and Concurrent Snapshots

Executed via `make bench BENCH=set_operations` (`12` cases),
`make bench BENCH=ordered_sets` (`129` cases), `make bench BENCH=adaptive_maps`
(`8` cases), and `make bench BENCH=snapshots` (`8` cases).

| Benchmark Case | Frost Median `[min, max]` | Control Median `[min, max]` | Control / Note | Ratio (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `ordered.128.frost_count` | `138.6 ns` `[136.4, 141.8]` | `485.6 ns` `[462.8, 494.8]` | `std::collections::BTreeSet` | **`3.50x`** |
| `ordered.4096.frost_count` | `4.06 us` `[3.93, 4.34]` | `15.33 us` `[14.91, 15.48]` | `std::collections::BTreeSet` | **`3.78x`** |
| `ordered.65536.frost_count` | `65.43 us` `[63.62, 67.27]` | `245.74 us` `[238.07, 258.98]` | `BTreeSet` (`set_operations` binary) | **`3.76x`** |
| `ordered.balanced_65536.frost_count` | `62.92 us` `[61.33, 65.53]` | `154.30 us` `[147.55, 162.07]` | `BTreeSet` (`ordered_sets` binary; shared Criterion kernel, oracle `21,846`) | **`2.45x`** |
| `hash.skew_65536_64.frost_count` | `375.6 ns` `[372.6, 384.5]` | `443.9 ns` `[430.0, 455.3]` | `std::collections::HashSet` | **`1.18x`** |
| `roaring.frost_count` | `696.3 ns` `[660.5, 714.7]` | `672.5 ns` `[657.5, 705.3]` | Native `roaring::RoaringBitmap` | `0.97x` |
| `dense.frost_count` | `641.9 ns` `[638.0, 647.9]` | `678.3 ns` `[643.2, 697.0]` | Native `fixedbitset::FixedBitSet` | `1.06x` |
| `adaptive.sorted_threshold_4096.pop_first_drain` | `1.632 ms` `[1.612, 1.693]` | `87.43 us` `[86.25, 104.63]` | `BTreeMap` counterworkload (forced high threshold `4096`) | `0.05x` (deliberate counterworkload) |
| `adaptive.sorted_threshold_8192.extend_interleaved_4096` | `1.850 ms` `[1.834, 1.875]` | `228.55 us` `[223.30, 231.65]` | `BTreeMap` counterworkload (forced high threshold `8192`) | `0.12x` (deliberate counterworkload) |
| `snapshot.guard_load.1_readers` | `7.15 ns/read` `[6.85, 7.35]` | `6.99 ns/read` `[6.79, 7.47]` | Raw `arc_swap::ArcSwap::load` (`owned_load`: `11.10 ns/read`) | `0.98x` |
| `snapshot.peek.4_readers` | `1.75 ns/read` `[1.74, 1.98]` | `1.75 ns/read` `[1.73, 2.07]` | Raw `arc_swap` 4-reader aggregate (`owned_load`: `75.81 ns/read`, **`43.3x`** slower) | `1.00x` |

Note on `ordered.65536` vs `ordered.balanced_65536`: both measure the same
65,536-element balanced sorted-set intersection workload in two separate
binaries (`set_operations` vs `ordered_sets`). Frost medians are consistent
(`65.43 us` vs `62.92 us`), while the `BTreeSet` control varies by `59%`
(`245.74 us` vs `154.30 us`; unmeasured hypothesis: sensitivity to heap-node
allocation layout across binaries), so the observed speedup for balanced
65,536-element intersection spans **`2.45x–3.76x`**.

## 3. Typed Integer Sets (`integer_sets`)

Executed via `make bench BENCH=integer_sets` (`502` timed cases). On clustered
`u32` inputs, `IntSetPolicy::auto()` selects the dense word-aligned backend
automatically:

| Operation (`u32.cluster`) | `auto` (Frost) `[min, max]` | `sorted` | `roaring` | `chunked` | Speedup (`auto` vs `sorted` / `roaring`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `intersection_count` | `47.3 ns` `[44.9, 68.7]` | `10,187 ns` | `230.7 ns` | `362.0 ns` | **`215x`** / **`4.87x`** |
| `intersection_materialize` | `184.5 ns` `[180.8, 219.2]` | `28,208 ns` | `2,934 ns` | `3,529 ns` | **`153x`** / **`15.9x`** |
| `union_materialize` | `176.1 ns` `[173.7, 394.7]` | `78,243 ns` | `1,575 ns` | `1,387 ns` | **`444x`** / **`8.94x`** |
| `difference_materialize` | `203.9 ns` `[172.8, 385.0]` | `32,812 ns` | `1,583 ns` | `1,213 ns` | **`161x`** / **`7.76x`** |

## 4. Interval Indexes and Regions (`interval_indexes`)

Executed via `make bench BENCH=interval_indexes`: **`234` warm timed cases**
(`14` `cold_get` cases out of `248` registered are skipped on macOS due to
`unknown_llc`), batched queries:

| Case | Frost Median `[min, max]` | Control Median `[min, max]` | Control | Speedup (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `interval_idx.disjoint.4b.n16384.hit_50.contains` | `17.11 us` `[17.05, 20.84]` | `35.65 us` `[34.78, 45.39]` | `BTreeMap` interval set | **`2.08x`** |
| `interval_idx.disjoint.4b.n16384.hit_50.get` | `38.37 us` `[36.88, 44.62]` | `48.18 us` `[41.49, 57.99]` | `BTreeMap` interval map | **`1.26x`** |
| `interval_idx.payload.256b.n262144.hit_50.get` | `107.71 us` `[74.03, 289.94]` | `590.43 us` `[242.71, 1,028.30]` | `BTreeMap` interval map (`256 B` payload) | **`5.48x`** |
| `interval_idx.region.cyclic_n64.contains` | `3.74 us` `[3.65, 5.75]` | `8.85 us` `[8.82, 8.89]` | `BTreeSet` cyclic control | **`2.37x`** |
| `interval_idx.tree.4b.n16384.hit_50.stab` | `218.37 us` `[178.16, 480.20]` | `120.82 us` `[76.78, 204.42]` | Sorted spans control | `0.55x` |

## 5. Exotic Frozen Structures

Executed via `make bench` on `exotic_prefix` (`66` timed / `66` registered),
`exotic_lpm` (`163` warm timed / `267` registered; `104` `cold_get` cases
skipped on macOS `unknown_llc`), `exotic_mphf` (`193` warm timed / `205`
registered; `12` `cold_get` cases skipped), `exotic_filters` (`196` timed /
`196` registered), and `exotic_elias_fano` (`75` timed / `75` registered).
Both `exotic_lpm` build arms (`patricia.build` and `std_hash_by_len.build`) use
`measure_with_setup_output`, keeping input cloning and output `Drop` outside
timing.

| Target & Workload | Frost Median `[min, max]` | Control Median `[min, max]` | Control | Speedup (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `exotic_prefix`: `urn.n16384.longest_prefix` | `23.67 us` `[18.73, 59.72]` | `2,377.27 us` `[2,091.33, 3,444.48]` | `BTreeSet` | **`100.4x`** |
| `exotic_prefix`: `urn.n16384.prefix_count` | `12.60 us` `[10.90, 24.86]` | `402.72 us` `[382.08, 498.36]` | `BTreeSet` | **`32.0x`** |
| `exotic_prefix`: `urn.n16384.hit_50.contains` | `44.37 us` `[40.21, 57.21]` | `81.86 us` `[80.93, 110.66]` | `BTreeSet` | **`1.84x`** |
| `exotic_lpm`: `ipv4_bgp.4b.n10000.patricia.get` | `195.14 us` `[153.65, 218.76]` | `597.80 us` `[391.80, 750.66]` | `std_hash_by_len` | **`3.06x`** |
| `exotic_lpm`: `ipv4_nested.4b.n16384.patricia.build` | `294.61 us` `[291.95, 301.84]` | `440.21 us` `[436.16, 465.90]` | `std_hash_by_len` (`Drop` excluded on both) | **`1.49x`** |
| `exotic_lpm`: `ipv4_nested.4b.n262144.patricia.build` | `5.35 ms` `[5.05, 6.62]` | `7.44 ms` `[7.32, 14.95]` | `std_hash_by_len` (`Drop` excluded on both) | **`1.39x`** |
| `exotic_mphf`: `random_u64.64b.n16384.hit_100` (`mphf_map` / `static_func`) | `23.47 us` `[23.27, 45.50]` / `23.53 us` `[22.57, 35.10]` | `8.00 us` `[7.91, 9.47]` | `HashMap` (compact MPHF vs hash table) | `0.34x` / `0.34x` |
| `exotic_filters`: `random_u64.n262144.hit_0` (`fuse8` / `xor8` / `blocked_bloom_b10`) | `15.90 us` `[14.32, 22.56]` / `15.24 us` `[14.38, 20.55]` / `27.17 us` `[22.23, 30.54]` | `8.16 us` `[7.71, 16.22]` (`std_hash_set`), `7.76 us` `[7.73, 7.79]` (`frozen_hash_set`) | Warm-cache `HashSet` (`prefiltered_fuse8_hash_set`: `16.11 us` `[16.07, 17.85]`) | `0.51x` (`fuse8`), `0.54x` (`xor8`), `0.30x` (`blocked_bloom_b10`), `0.51x` (`prefiltered`) |
| `exotic_elias_fano`: `gap16.contains` / `select` | `70.98 us` `[67.81, 88.01]` / `29.29 us` `[26.21, 32.32]` | `8.51 us` `[8.50, 11.13]` / `1.37 us` `[1.24, 1.46]` | `sorted_vec` (`BTreeSet::contains`: `35.43 us` `[25.46, 40.06]`) | `0.12x` / `0.05x` (compact `<= 6.8 bpk` vs uncompressed `Vec`) |

Honest exotic performance note: in warm L1/L2 RAM on `Apple M2 Pro`, compact
bit-level indexes (`FrozenEliasFanoSet`, `FrozenMphfMap`, `FrozenStaticFunc`,
and `FrozenBinaryFuse8`/`Xor8`/`BlockedBloom`) trade warm-cache lookup latency
for tight memory bounds. `make bench-footprint` deterministically enforces each
structure's per-key byte/bit budget in debug and release builds (such as
`<= 6.8` bits per key for Elias-Fano `gap16` and bounded fingerprint overhead
for binary-fuse/xor filters), rather than benchmarking one fixed reduction ratio
across all containers. Prefilters pay off when backing stores are cold, remote,
or disk-backed—not when a 262k-key `HashSet` already fits in L2/SLC cache.

## 6. Paired Standard-Library SOTA Comparisons (`make bench-sota AB_ROUNDS=3`)

Same-executable, answer-verified, alternating `Frost / Control / Control / Frost`
paired rounds (`3` rounds = `6` samples per arm, median `ns/op` with `[min, max]`
across all `6` samples; archived in
[`sota-comparisons.csv`](../verification/benchmarks/w1-baseline/sota-comparisons.csv)).
Cold-cache eviction arms are skipped honestly on macOS (`unknown_llc`).

| Case (warm) | Frost Engine | Control | Frost (`ns/op`, `[min, max]`) | Control (`ns/op`, `[min, max]`) | Speedup (`ctrl / frost`) |
| --- | --- | --- | ---: | ---: | ---: |
| `lpm_map.warm` (`2,048` IPv4 BGP 10k) | `FrozenLpmMap` | `BTreeMap` prefix-len scan | `99.59` `[95.15, 104.61]` | `558.10` `[550.82, 608.58]` | **`5.60x`** |
| `prefix_set.warm` (`1,024` URN 8k) | `FrozenPrefixSet` | `BTreeSet` | `71.98` `[70.31, 72.96]` | `135.52` `[132.00, 147.66]` | **`1.88x`** |
| `int_set.warm` (`1,024` random 1k) | `FrozenIntSet` | `HashSet<u64>` | `6.27` `[6.14, 6.47]` | `7.63` `[7.49, 8.02]` | **`1.22x`** |
| `mphf_map.warm` (`1,024` random 1k) | `FrozenMphfMap` | `HashMap<u64, usize>` | `21.57` `[21.48, 22.09]` | `6.10` `[5.90, 6.31]` | `0.28x` |
| `elias_fano_set.warm` (`1,024` gap16) | `FrozenEliasFanoSet` | sorted `Vec::binary_search` | `66.24` `[63.19, 76.99]` | `8.20` `[8.14, 8.30]` | `0.12x` |

## 7. Isolated Criterion `0.5.1` Pilot vs Native Runner (`make bench-criterion`, `frost-d1s`)

Evaluated in isolated non-workspace package
[`verification/criterion-pilot`](../verification/criterion-pilot/README.md)
(`criterion = "=0.5.1"`, `default-features = false`, zero leakage into root
`Cargo.toml` or `Cargo.lock`) on the shared `ordered.balanced_65536.frost_count`
kernel (exact `BTreeSet` oracle answer `21,846`). Compile overhead uses `3`
alternating cold/warm build rounds (`pilot_then_native`, `native_then_pilot`,
`pilot_then_native`; `CARGO_INCREMENTAL=0`, `KACHE_DISABLED=1`), and timed
measurement uses `5` alternating paired serial rounds (archived in
[`comparison-report.json`](../verification/benchmarks/w1-baseline/criterion/comparison-report.json)
and [`samples.csv`](../verification/benchmarks/w1-baseline/criterion/samples.csv)):

| Dimension | Native `ordered_sets` | Isolated Criterion `0.5.1` Pilot | Ratio (`criterion / native`) |
| --- | ---: | ---: | ---: |
| Cold bench build (3 alternating rounds, median `[min, max]`) | `10.75 s` `[10.33, 10.85]` | `15.66 s` `[14.24, 16.22]` | `1.46x` (`+4.91 s`) |
| Warm no-op bench build (3 rounds, median `[min, max]`) | `0.48 s` `[0.44, 0.59]` | `0.41 s` `[0.35, 0.43]` | `0.86x` |
| Compiled bench binary size (asymmetric case count!) | `566 KiB` (`579,968 B`, **`129` cases**) | `2.47 MiB` (`2,588,000 B`, **`1` case**) | `4.46x` (despite `1` vs `129` cases) |
| 5-round paired median (`ordered.balanced_65536.frost_count`) | `64.26 us` `[64.08, 64.63]` | `83.99 us` `[82.42, 84.54]` | `1.31x` (`+19.91 us` paired median diff) |
| `FROST_BENCH_LIST=1` & `catalog inventory` parity | Verified | Verified (`ordered.balanced_65536.frost_count: benchmark`) | Identical |
| Workspace `Cargo.lock` impact | `0` external bench deps | `0` workspace deps (isolated lockfile; enforced by `make feature-isolation`) | Isolated |

Notes on the Criterion pilot:

- **Asymmetric binary size:** The Criterion binary (`2.47 MiB`) contains only
  `1` benchmark case, while the native `ordered_sets` binary (`566 KiB`)
  contains all `129` registered `ordered_sets` cases.
- **Unexplained runner timing disagreement:** Criterion reported `83.99 us` vs
  `64.26 us` native (`+19.73 us` / `+30.7%` difference between medians;
  `+19.91 us` paired median difference) on the identical shared kernel.
  That difference is recorded honestly as an unexplained cross-binary runner
  disagreement (loop scaffolding, sample sizing, or code layout), **not** as a
  proven runtime penalty of Criterion itself.
- **Maintainer disposition:** `keep_native_default_pending_review` is a
  **`fixed_maintainer_disposition`** (`recommendation_kind` in
  `comparison-report.json`), not an automated threshold computed from timings:
  keep the zero-dependency native harness (`crates/frost-test-support/src/bench.rs`)
  as the workspace default and retain `verification/criterion-pilot` isolated
  for optional statistical deep-dives.

## 8. Raw Provenance Archive (`verification/benchmarks/w1-baseline/`)

Every summary table above derives from the compact raw CSV and JSON artifacts
committed under [`verification/benchmarks/w1-baseline/`](../verification/benchmarks/w1-baseline/manifest.json):

| Artifact | Run ID | Rows | SHA-256 |
| --- | --- | ---: | --- |
| [`native/frost-stored.hashed_collections.csv`](../verification/benchmarks/w1-baseline/native/frost-stored.hashed_collections.csv) | `run-20261210T024725Z.X8vQcgEB` | `108` | `50654ca90f65c82180d634e5324db7acb32f36bb72b97be6319b61a5ce57a0cb` |
| [`native/frost-stored.bags_multimaps_bimaps.csv`](../verification/benchmarks/w1-baseline/native/frost-stored.bags_multimaps_bimaps.csv) | `run-20261210T024755Z.jcdMROHb` | `180` | `8f44bf88d59c37b3051c8cbb32626c3c769a53bc1241a19450ea2844ad85ae84` |
| [`native/frost-stored.ordered_sets.csv`](../verification/benchmarks/w1-baseline/native/frost-stored.ordered_sets.csv) | `run-20261210T010826Z.Y3P17TMf` | `129` | `c27ec10b427059f3eafe0b8d644943708120f11b9fc9fe18d6897af185be0930` |
| [`native/frost-stored.adaptive_maps.csv`](../verification/benchmarks/w1-baseline/native/frost-stored.adaptive_maps.csv) | `run-20261210T010841Z.p5TegQbb` | `8` | `48beba8be62d1ca79b2565b3a9cd5ef9d377d754451499a1c9b1d3c659dbf649` |
| [`native/frost-collections.set_operations.csv`](../verification/benchmarks/w1-baseline/native/frost-collections.set_operations.csv) | `run-20261210T010844Z.FKfEm6kk` | `12` | `8f715594341df4f463026091f5f58a7c91da3bb8d6879911707957895ba49790` |
| [`native/frost-concurrent.snapshots.csv`](../verification/benchmarks/w1-baseline/native/frost-concurrent.snapshots.csv) | `run-20261210T010846Z.j7XNEbci` | `8` | `bc0779bd1c21733b966ab1e2ee4f2e767ecacfa7e0bfc2bf64be63e1a2149500` |
| [`native/frost-filter.exotic_filters.csv`](../verification/benchmarks/w1-baseline/native/frost-filter.exotic_filters.csv) | `run-20261210T010859Z.yMfWgDIW` | `196` | `02e0c455e886b58ea231932ae5588f273ec4e3c2d2413bc18e7d2af267d55ac7` |
| [`native/frost-mphf.exotic_mphf.csv`](../verification/benchmarks/w1-baseline/native/frost-mphf.exotic_mphf.csv) | `run-20261210T010921Z.zC0adHzf` | `193` | `294cbd1d5be53f6a051a9d5db5df083f80fe406441c93b468d749b620a2af678` |
| [`native/frost-trie.exotic_prefix.csv`](../verification/benchmarks/w1-baseline/native/frost-trie.exotic_prefix.csv) | `run-20261210T011015Z.TUm3oJvO` | `66` | `4bf9aab2e9ae866dcce457fe02b05ec9d8e2ac902e7ee354781e251954d801c4` |
| [`native/frost-integer.exotic_elias_fano.csv`](../verification/benchmarks/w1-baseline/native/frost-integer.exotic_elias_fano.csv) | `run-20261210T011024Z.aLBBKW8P` | `75` | `7d41d4ff64c14f8f407894d0b013fe4f9500f88c3cf85c4110707ffd478188d6` |
| [`native/frost-integer.integer_sets.csv`](../verification/benchmarks/w1-baseline/native/frost-integer.integer_sets.csv) | `run-20261210T011034Z.24rcx1RJ` | `502` | `7bc31a0487833c0c079095756e298c8494de241bc992d759b82dcfc62c9bd89f` |
| [`native/frost-interval.interval_indexes.csv`](../verification/benchmarks/w1-baseline/native/frost-interval.interval_indexes.csv) | `run-20261210T011156Z.lR5ZQRdU` | `234` | `b4951b98ed0c60a1941b8eee83bbdc150f9fed303096d1990e3a554f52fc3969` |
| [`native/frost-interval.exotic_lpm.csv`](../verification/benchmarks/w1-baseline/native/frost-interval.exotic_lpm.csv) | `run-20261210T024826Z.fkmQ91JQ` | `163` | `40366f83f2b951839dff3a126d05e3dd433e5bc31577861cbd2b1828de729012` |
| [`sota-comparisons.csv`](../verification/benchmarks/w1-baseline/sota-comparisons.csv) | `make bench-sota AB_ROUNDS=3` | `60` samples (`5` skips) | `95920113479ae3b1aeec8b894f3fc152fbd8700ce9aff947b85b21151fa85fda` |
| [`criterion/comparison-report.json`](../verification/benchmarks/w1-baseline/criterion/comparison-report.json) | `pilot-20261210T024848Z.OWTLTGx7` | `3` build + `5` paired rounds | `e62fc996e437a847c0283f541b65060921a05e58382fca611fedd1ac147adc5c` |
| [`criterion/samples.csv`](../verification/benchmarks/w1-baseline/criterion/samples.csv) | `pilot-20261210T024848Z.OWTLTGx7` | `135` sample rows (`5` paired rounds) | `c39ff5cbd9a6d4fe7f85226bbcec385ce6c651d3c942c0003624b06bb630c534` |

Each native CSV has a companion `.host.json` receipt recorded with its SHA-256
in [`manifest.json`](../verification/benchmarks/w1-baseline/manifest.json).

## 9. Reproduction and Measurement Limits

```sh
make bench-list                                      # Verify 21/21 workspace targets & list 5,815 cases
make bench BENCH_PKG=frost-stored BENCH=hashed_collections                  # Run full normal hash/ordered map suite
make bench BENCH_PKG=frost-stored BENCH=bags_multimaps_bimaps               # Run full bag/multimap/bimap suite
make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_TAGS='family=ordered_map;role=frost'
make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_SCALING=1  # Include opt-in multi-size scaling sweep
make bench-quick                                     # Non-publishable 7-target smoke roster (~10s)
make bench-viz                                       # Regenerate deterministic SVGs and offline HTML dashboard
make bench-sota AB_ROUNDS=3                          # Paired standard-library SOTA comparisons
make bench-criterion                                 # Isolated Criterion 0.5.1 vs native 3-build / 5-paired pilot
make bench-footprint                                 # Deterministic debug + release memory-bound checks
```

Limits of these measurements:

- **Single host, warm cache, unpinned:** All numbers come from one `Apple M2 Pro`
  (`aarch64-apple-darwin`) checkout without CPU affinity pinning. They do not
  establish `x86_64-unknown-linux-gnu` performance or cold-cache LLC-evicted
  crossover thresholds (`G5-p3-cal` remains `[spike-required]` on Linux with
  verified `>= 2x` LLC eviction).
- **Quick smoke is non-publishable:** `make bench-quick` (`FROST_BENCH_QUICK=1`)
  reduces calibration windows, runs only `n = 64` for normal families, emits an
  in-band `# frost-bench mode=quick publishable=false` CSV header line, and
  records `publishable: false` in `host.json`; quick rows are never used in this
  report.
- **Hash-layout variance:** Even with fixed input seeds and cloned `RandomState`
  within each pair, hash layouts vary across processes; rerun multiple rounds
  when evaluating small hash-family deltas.
