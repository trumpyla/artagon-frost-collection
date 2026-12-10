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
real timed runs on one revision; slower paths and structural trade-offs are
reported beside wins. See [Benchmarking Frost](maintainers/benchmarks.md) for
the measurement contract and reproduction rules.

## Host and Provenance

| Field | Value |
| --- | --- |
| Observed UTC | `2026-12-10T01:08Z` – `2026-12-10T01:14Z` |
| Source revision | `a228a20049db5f23f8f1f4ca496f150804a10db3` (Wave `W1` clean checkout) |
| Host / OS / CPU | `aarch64-apple-darwin`, `Darwin 27.2.0 arm64`, `Apple M2 Pro` (12 cores) |
| Compiler / Cargo / LLVM | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, LLVM `23.1.1` |
| Profile / flags | Cargo `--profile bench` (`release` for `bench-sota`), `RUSTFLAGS=""`, unpinned |
| Root `Cargo.lock` SHA-256 | `701801cd29c76a7e998b91aab6a8181051597a32145ed5a3d997940f0003dde5` |
| Criterion pilot `Cargo.lock` SHA-256 | `c0dc87f69447fc3a86f8a39825a593f03b95d1ab0b83e1566af76286d5153d19` |
| Workspace benchmark inventory | `21` workspace targets / `5,435` cases (+ `1` isolated Criterion pilot target / `1` case = `22` / `5,436`) |

## 1. Normal Collection Families vs `std::collections`

Executed serially via `make bench BENCH=hashed_collections` (`108` timed cases)
and `make bench BENCH=bags_multimaps_bimaps` (`180` timed cases). Each hash
pair shares clones of one `RandomState`; every `lookup` case measures a
256-query batch and is reported below as exact median `ns/op` (`median_ns / 256`).
`iter` reports median `ns` for a full `N`-element scan; `build`, `freeze`, and
`thaw` report median `ns` per operation (`measure_with_setup_output` keeps
input cloning and final output destruction outside timing). Speedup is
`std / frost` (`> 1.00x` means Frost is faster; `< 1.00x` means `std` is faster).

### Lookup, Iteration, Build, Freeze, and Thaw (`n = 64, 4,096, 65,536`)

| Family (`std` Control) | `N` | 50%-Hit Lookup (`ns/op`, Frost vs `std`) | Lookup Speedup | Full `iter` (`ns`, Frost vs `std`) | `iter` Speedup | `build` (`ns`, Frost vs `std`) | `freeze` / `thaw` (`ns`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `FrozenHashSet` (`HashSet`) | `64` | `6.15` vs `6.39` | `1.04x` | `41.3` vs `40.5` | `0.98x` | `616` vs `611` | `19.1` / `17.1` |
| `FrozenHashSet` (`HashSet`) | `4,096` | `6.33` vs `6.54` | `1.03x` | `3,419` vs `3,111` | `0.91x` | `36,741` vs `36,904` | `19.5` / `19.7` |
| `FrozenHashSet` (`HashSet`) | `65,536` | `6.45` vs `6.63` | `1.03x` | `159,228` vs `156,550` | `0.98x` | `636,599` vs `636,146` | `34.2` / `18.2` |
| `FrozenHashMap` (`HashMap`) | `64` | `6.40` vs `6.52` | `1.02x` | `48.3` vs `48.0` | `0.99x` | `608` vs `582` | `19.0` / `18.1` |
| `FrozenHashMap` (`HashMap`) | `4,096` | `6.46` vs `6.46` | `1.00x` | `3,895` vs `3,585` | `0.92x` | `35,655` vs `36,372` | `19.7` / `18.4` |
| `FrozenHashMap` (`HashMap`) | `65,536` | `6.36` vs `6.48` | `1.02x` | `161,615` vs `154,634` | `0.96x` | `665,438` vs `666,542` | `20.6` / `16.6` |
| `FrozenOrderedMap` (`BTreeMap`) | `64` | `4.37` vs `6.04` | **`1.38x`** | `22.8` vs `68.5` | **`3.00x`** | `441` vs `611` | `268.9` / `206.2` |
| `FrozenOrderedMap` (`BTreeMap`) | `4,096` | `19.88` vs `12.54` | `0.63x` | `1,517` vs `4,747` | **`3.13x`** | `40,058` vs `46,049` | `13,611` / `9,823` |
| `FrozenOrderedMap` (`BTreeMap`) | `65,536` | `57.93` vs `15.39` | `0.27x` | `23,118` vs `73,294` | **`3.17x`** | `1,029,230` vs `1,111,969` | `214,128` / `143,706` |
| `FrozenOrderedBag` (`BTreeMap<K,usize>`) | `64` | `4.62` vs `5.72` | **`1.24x`** | `22.8` vs `76.9` | **`3.37x`** | `533` vs `1,348` | `290.7` / `205.4` |
| `FrozenOrderedBag` (`BTreeMap<K,usize>`) | `4,096` | `21.64` vs `11.05` | `0.51x` | `1,453` vs `5,632` | **`3.88x`** | `67,445` vs `316,695` | `13,910` / `9,767` |
| `FrozenOrderedBag` (`BTreeMap<K,usize>`) | `65,536` | `60.34` vs `15.00` | `0.25x` | `22,270` vs `126,017` | **`5.66x`** | `1,632,937` vs `6,792,167` | `216,672` / `141,610` |
| `FrozenHashBag` (`HashMap<K,usize>`) | `64` | `6.24` vs `6.22` | `1.00x` | `48.4` vs `48.4` | `1.00x` | `903` vs `843` | `19.7` / `17.9` |
| `FrozenHashBag` (`HashMap<K,usize>`) | `4,096` | `6.38` vs `6.25` | `0.98x` | `4,017` vs `4,044` | `1.01x` | `73,583` vs `63,963` | `21.1` / `19.3` |
| `FrozenHashBag` (`HashMap<K,usize>`) | `65,536` | `6.29` vs `6.36` | `1.01x` | `158,544` vs `155,292` | `0.98x` | `1,447,719` vs `1,255,000` | `49.3` / `17.6` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `64` | `5.40` vs `7.93` | **`1.47x`** | `213.9` vs `243.5` | `1.14x` | `1,576` vs `2,845` | `1,005` / `1,193` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `4,096` | `11.61` vs `12.22` | `1.05x` | `25,725` vs `28,506` | `1.11x` | `162,647` vs `584,646` | `98,513` / `82,936` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `65,536` | `35.17` vs `20.52` | `0.58x` | `492,917` vs `602,401` | `1.22x` | `3,228,646` vs `12,787,833` | `3,052,730` / `1,332,969` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `64` | `9.06` vs `8.20` | `0.90x` | `278.6` vs `224.6` | `0.81x` | `4,591` vs `2,663` | `746.0` / `693.4` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `4,096` | `9.02` vs `8.18` | `0.91x` | `37,466` vs `23,874` | `0.64x` | `377,833` vs `188,275` | `90,096` / `57,890` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `65,536` | `9.14` vs `8.27` | `0.90x` | `752,865` vs `632,948` | `0.84x` | `6,570,042` vs `3,310,375` | `1,609,188` / `903,698` |
| `FrozenBimap` (dual `BTreeMap`) | `64` | `12.02` vs `12.10` | `1.01x` | `50.1` vs `68.7` | **`1.37x`** | `1,220` vs `4,601` | `88.5` / `78.6` |
| `FrozenBimap` (dual `BTreeMap`) | `4,096` | `45.70` vs `24.01` | `0.53x` | `3,121` vs `4,424` | **`1.42x`** | `117,324` vs `662,349` | `1,971` / `1,357` |
| `FrozenBimap` (dual `BTreeMap`) | `65,536` | `166.52` vs `39.87` | `0.24x` | `54,814` vs `71,534` | **`1.31x`** | `2,986,042` vs `15,223,583` | `27,881` / `31,071` |

Key takeaways from the normal collection suite:

- **Hashed single-value families (`FrozenHashSet`, `FrozenHashMap`, `FrozenHashBag`):** Match `std::collections` across `N = 64..65,536` (`1.00x–1.04x` lookup parity at `6.15–6.46 ns/op`) while transferring storage on `freeze`/`thaw` in O(1) (`16.6–49.3 ns`, independent of `N`).
- **Ordered contiguous arrays (`FrozenOrderedMap`, `FrozenOrderedBag`, `FrozenOrderedMultimap`, `FrozenBimap`):** Full scans are `1.11x–5.66x` faster and bulk builds are `1.08x–5.65x` faster than `std::collections::BTreeMap` controls, and small-`N` (`64`) point lookups are `1.01x–1.47x` faster. At `N = 4,096` and `N = 65,536`, random point lookups over flat sorted arrays pay binary-search branch misprediction and stride cache misses (`0.24x–0.63x` vs `BTreeMap`); workloads dominated by large-`N` random point lookups should use hashed families or `BTreeMap` unless ordered scans or set algebra dominate.
- **`FrozenHashMultimap`:** Currently trails `HashMap<K, Vec<V>>` (`0.90x` lookup, `0.64x–0.84x` iter, `0.50x–0.58x` build) due to range-indexed value indirection; tracked honestly as an optimization target.

## 2. Set Algebra, Adaptive Counterworkloads, and Concurrent Snapshots

Executed via `make bench BENCH=set_operations`, `make bench BENCH=ordered_sets`,
`make bench BENCH=adaptive_maps`, and `make bench BENCH=snapshots`.

| Benchmark Case | Frost Median | Control Median | Control / Note | Ratio (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `ordered.128.frost_count` | `138.6 ns` | `485.6 ns` | `std::collections::BTreeSet` | **`3.50x`** |
| `ordered.4096.frost_count` | `4.06 us` | `15.33 us` | `std::collections::BTreeSet` | **`3.78x`** |
| `ordered.65536.frost_count` | `65.43 us` | `245.74 us` | `std::collections::BTreeSet` | **`3.76x`** |
| `ordered.balanced_65536.frost_count` | `62.92 us` | `154.30 us` | `BTreeSet` (shared Criterion pilot kernel, oracle `21,846`) | **`2.45x`** |
| `hash.skew_65536_64.frost_count` | `375.6 ns` | `443.9 ns` | `std::collections::HashSet` | **`1.18x`** |
| `roaring.frost_count` | `696.3 ns` | `672.5 ns` | Native `roaring::RoaringBitmap` | `0.97x` |
| `dense.frost_count` | `641.9 ns` | `678.3 ns` | Native `fixedbitset::FixedBitSet` | `1.06x` |
| `adaptive.sorted_threshold_4096.pop_first_drain` | `1.632 ms` | `87.43 us` | `BTreeMap` counterworkload (forced high threshold `4096`) | `0.05x` (deliberate counterworkload) |
| `adaptive.sorted_threshold_8192.extend_interleaved_4096` | `1.850 ms` | `228.55 us` | `BTreeMap` counterworkload (forced high threshold `8192`) | `0.12x` (deliberate counterworkload) |
| `snapshot.guard_load.1_readers` | `7.15 ns/read` | `6.99 ns/read` | Raw `arc_swap::ArcSwap::load` (`owned_load`: `11.10 ns/read`) | `0.98x` |
| `snapshot.peek.4_readers` | `1.75 ns/read` | `1.75 ns/read` | Raw `arc_swap` 4-reader aggregate (`owned_load`: `75.81 ns/read`, **`43.3x`** slower) | `1.00x` |

## 3. Typed Integer Sets (`integer_sets`)

Executed via `make bench BENCH=integer_sets` (`502` timed cases). On clustered
`u32` inputs, `IntSetPolicy::auto()` chooses the dense word-aligned backend
automatically:

| Operation (`u32.cluster`) | `auto` (Frost) | `sorted` | `roaring` | `chunked` | Speedup (`auto` vs `sorted` / `roaring`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `intersection_count` | `47.3 ns` | `10,187 ns` | `230.7 ns` | `362.0 ns` | **`215x`** / **`4.87x`** |
| `intersection_materialize` | `184.5 ns` | `28,208 ns` | `2,934 ns` | `3,529 ns` | **`153x`** / **`15.9x`** |
| `union_materialize` | `176.1 ns` | `78,243 ns` | `1,575 ns` | `1,387 ns` | **`444x`** / **`8.94x`** |
| `difference_materialize` | `203.9 ns` | `32,812 ns` | `1,583 ns` | `1,213 ns` | **`161x`** / **`7.76x`** |

## 4. Interval Indexes and Regions (`interval_indexes`)

Executed via `make bench BENCH=interval_indexes` (`248` timed cases, batched queries):

| Case | Frost Median | Control Median | Control | Speedup (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `interval_idx.disjoint.4b.n16384.hit_50.contains` | `17.11 us` | `35.65 us` | `BTreeMap` interval set | **`2.08x`** |
| `interval_idx.disjoint.4b.n16384.hit_50.get` | `38.37 us` | `48.18 us` | `BTreeMap` interval map | **`1.26x`** |
| `interval_idx.payload.256b.n262144.hit_50.get` | `107.71 us` | `590.43 us` | `BTreeMap` interval map (`256 B` payload) | **`5.48x`** |
| `interval_idx.region.cyclic_n64.contains` | `3.74 us` | `8.85 us` | `BTreeSet` cyclic control | **`2.37x`** |
| `interval_idx.tree.4b.n16384.hit_50.stab` | `218.37 us` | `120.82 us` | Sorted spans control | `0.55x` |

## 5. Exotic Frozen Structures

Executed via `make bench` on `exotic_prefix` (`66` cases), `exotic_lpm` (`267`
cases), `exotic_mphf` (`205` cases), `exotic_filters` (`196` cases), and
`exotic_elias_fano` (`75` cases). All rows below report batch medians from the
same harness and query batch:

| Target & Workload | Frost Median | Control Median | Control | Speedup (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `exotic_prefix`: `urn.n16384.longest_prefix` | `23.67 us` | `2,377.27 us` | `BTreeSet` | **`100.4x`** |
| `exotic_prefix`: `urn.n16384.prefix_count` | `12.60 us` | `402.72 us` | `BTreeSet` | **`32.0x`** |
| `exotic_prefix`: `urn.n16384.hit_50.contains` | `44.37 us` | `81.86 us` | `BTreeSet` | **`1.84x`** |
| `exotic_lpm`: `ipv4_bgp.4b.n10000.patricia.get` | `180.49 us` | `461.32 us` | `std_hash_by_len` | **`2.56x`** |
| `exotic_mphf`: `random_u64.64b.n16384.hit_100` (`mphf_map` / `static_func`) | `23.47 us` / `23.53 us` | `8.00 us` | `HashMap` (compact MPHF vs hash table) | `0.34x` / `0.34x` |
| `exotic_filters`: `random_u64.n262144.hit_0` (`fuse8` / `xor8` / `blocked_bloom_b10`) | `15.90 us` / `15.24 us` / `27.17 us` | `8.16 us` (`std_hash_set`), `7.76 us` (`frozen_hash_set`) | Warm-cache `HashSet` (`prefiltered_fuse8_hash_set`: `16.11 us`) | `0.51x` (filter space win, warm-RAM latency cost) |
| `exotic_elias_fano`: `gap16.contains` / `select` | `70.98 us` / `29.29 us` | `8.51 us` / `1.37 us` | `sorted_vec` (`BTreeSet::contains`: `35.43 us`) | `0.12x` / `0.05x` (compact `<= 6.8 bpk` vs uncompressed `Vec`) |

Honest exotic performance note: in warm L1/L2 RAM on `Apple M2 Pro`, compact
bit-level indexes (`FrozenEliasFanoSet`, `FrozenMphfMap`, `FrozenStaticFunc`,
and `FrozenBinaryFuse8`/`Xor8`/`BlockedBloom`) trade warm-cache lookup speed
for `4x–10x` smaller memory footprint (verified deterministically by
`make bench-footprint`). Prefilters shine when backing stores are cold, remote,
or disk-backed—not when a 262k-key `HashSet` already fits in L2/SLC cache.

## 6. Paired Standard-Library SOTA Comparisons (`make bench-sota AB_ROUNDS=3`)

Same-executable, answer-verified, alternating `Frost / Control / Control / Frost`
paired rounds (`3` rounds = `6` samples per arm, median `ns/op`). Cold-cache
eviction arms are skipped honestly on macOS (`unknown_llc`).

| Case (warm) | Frost Engine | Control | Frost (`ns/op`) | Control (`ns/op`) | Speedup (`ctrl / frost`) |
| --- | --- | --- | ---: | ---: | ---: |
| `lpm_map.warm` (`2,048` IPv4 BGP 10k) | `FrozenLpmMap` | `BTreeMap` prefix-len scan | `98.37` | `556.74` | **`5.66x`** |
| `prefix_set.warm` (`1,024` URN 8k) | `FrozenPrefixSet` | `BTreeSet` | `71.45` | `135.23` | **`1.89x`** |
| `int_set.warm` (`1,024` random 1k) | `FrozenIntSet` | `HashSet<u64>` | `6.12` | `7.61` | **`1.24x`** |
| `mphf_map.warm` (`1,024` random 1k) | `FrozenMphfMap` | `HashMap<u64, usize>` | `21.63` | `6.06` | `0.28x` |
| `elias_fano_set.warm` (`1,024` gap16) | `FrozenEliasFanoSet` | sorted `Vec::binary_search` | `64.84` | `8.24` | `0.13x` |

## 7. Isolated Criterion `0.5.1` Pilot vs Native Runner (`make bench-criterion`, `frost-d1s`)

Evaluated in isolated non-workspace package [`verification/criterion-pilot`](../verification/criterion-pilot/README.md)
(`criterion = "=0.5.1"`, `default-features = false`, zero leakage into root
`Cargo.toml` or `Cargo.lock`) on the shared `ordered.balanced_65536.frost_count`
kernel (exact `BTreeSet` oracle answer `21,846`) across `5` alternating paired
serial rounds (`CARGO_INCREMENTAL=0`, `KACHE_DISABLED=1` for compile timings):

| Dimension | Native `ordered_sets` | Isolated Criterion `0.5.1` Pilot | Ratio (`criterion / native`) |
| --- | ---: | ---: | ---: |
| Cold bench build | `17.57 s` | `23.59 s` | `1.34x` (`+6.02 s`) |
| Warm no-op bench build | `0.93 s` | `2.35 s` | `2.53x` |
| Compiled bench binary size | `580 KB` (`579,856 B`) | `2.59 MB` (`2,588,000 B`) | `4.46x` |
| 5-round paired median (`ordered.balanced_65536.frost_count`) | `64.54 us` (`64.03–66.90 us`) | `93.17 us` (`85.53–101.30 us`) | `1.44x` (`+26.27 us` paired median diff) |
| `FROST_BENCH_LIST=1` & `catalog inventory` parity | Verified | Verified (`ordered.balanced_65536.frost_count: benchmark`) | Identical |
| Workspace `Cargo.lock` impact | `0` external bench deps | `0` workspace deps (isolated lockfile; enforced by `make feature-isolation`) | Isolated |

**Pilot recommendation:** `keep_native_default_pending_review` — retain the
zero-dependency native harness (`crates/frost-test-support/src/bench.rs`) as
the workspace default, and keep `verification/criterion-pilot` isolated for
optional deep statistical inspection when needed.

## 8. Reproduction and Measurement Limits

```sh
make bench-list                                      # Verify 21/21 workspace targets & list 5,435 cases
make bench BENCH=hashed_collections                  # Run full normal hash/ordered map suite
make bench BENCH=bags_multimaps_bimaps               # Run full bag/multimap/bimap suite
make bench-quick                                     # Non-publishable 7-target smoke roster (~10s)
make bench-sota AB_ROUNDS=3                          # Paired standard-library SOTA comparisons
make bench-criterion                                 # Isolated Criterion 0.5.1 vs native 5-round pilot
make bench-footprint                                 # Deterministic debug + release memory-bound checks
```

Limits of these measurements:

- **Single host, warm cache, unpinned:** All numbers come from one `Apple M2 Pro`
  (`aarch64-apple-darwin`) checkout without CPU affinity pinning. They do not
  establish `x86_64-unknown-linux-gnu` performance or cold-cache LLC-evicted
  crossover thresholds (`G5-p3-cal` remains `[spike-required]` on Linux with
  verified `>= 2x` LLC eviction).
- **Quick smoke is non-publishable:** `make bench-quick` (`FROST_BENCH_QUICK=1`)
  reduces calibration windows and runs only `n = 64` for normal families; its
  `host.json` records `publishable: false` and its rows are never used in this
  report.
- **Hash-layout variance:** Even with fixed input seeds and cloned `RandomState`
  within each pair, hash layouts vary across processes; rerun multiple rounds
  when evaluating small hash-family deltas.
