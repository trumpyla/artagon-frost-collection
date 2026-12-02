# Benchmark Evidence: Exotic Frozen Structures Lab Benchmarks

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:prefix-trie-profile`, `@spec:mphf-and-static-functions`, `@spec:succinct-elias-fano`, `@spec:cidr-lpm-collections`, `@spec:probabilistic-filters`, `@spec:verification-and-benchmarking`  
**Status:** `[verified]` sanitized reported summary of single-host `--release` prototype measurements (`52` rows, `rustc 1.99.1`, LLVM `23.1.1`, Edition `2024`, Apple M2 Pro `Darwin arm64`, `#![forbid(unsafe_code)]`, `#![no_std] + alloc`); paired dual-host (`aarch64` + `x86_64`) and cold-cache calibration remain `[spike-required]` (`T64`).

---

## 1. Methodology & Provenance Honesty Notes

- **Compiler & Flags:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`, `--offline --release` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`), `Darwin arm64` (`Apple M2 Pro`).
- **Measurement Protocol:** Medians of `5` timed rounds (after warmup) guarded by `std::hint::black_box`, with runtime exact answer-parity and exact hit-count assertions executed before timing.
- **Explicit Provenance & Accounting Notes:**
  1. **Hash Baseline Identification:** Rows `37–38` and `44–45` below measure **`StdHashMap<u64, u64>`** (`6.76–13.62 ns/op`, estimated footprint `capacity * 17 B`) as a reference SwissTable baseline (`[verified]`); direct `FrozenHashMap<u64, u64>` production timings remain `[proposed]` until workspace benchmarking (`T43`/`T64`).
  2. **Keyless Static Function Method Name:** Rows `36` and `43` benchmark the prototype lab's `FrozenStaticFunc::eval_member` (`[verified]`); production renames the method to `StaticFunction::eval_unchecked_member` (`[proposed]`) with identical zero-key index semantics.
  3. **Separated Index/Filter vs Total Retained `Bits/Key` (`Retained B * 8 / n`):** Table §3 explicitly separates **`Index/Filter b/k`** (auxiliary index, node array, or filter overhead alone) from **`Total Retained b/k`** (`Retained B * 8 / n` over the complete retained structure, including stored keys and values). For example, `Prefiltered<Fuse8, FrozenOrderedSet>` (`n = 100,000`, `916,736 B`) has a **`9.34 b/k`** filter component and **`73.34 b/k`** total retained footprint (vs `64.00 b/k` bare `FrozenOrderedSet`), and `FrozenLpmMap` (`n = 10,000`, `413,032 B`) has `298.40 b/k` node-array bytes (`18,650 * 20 B = 373,000 B`) and **`330.43 b/k`** total retained footprint (`+ 40,032 B` values/metadata).

---

## 2. Per-Family Executive Takeaways (`[verified]`)

1. **Elias-Fano (`n = 250,000`):** Achieves **`6.54` bits/key** (`204 KB`, **`9.79x` smaller** than `SortedBoxU64`) on `monotone_gap16` (`l = 4`) and **`10.50` bits/key** (`328 KB`, **`6.09x` smaller**) on `monotone_gap256` (`l = 8`), with `select` in **`10.40–12.74 ns/op`** and `contains`/`next_geq` in `32.57–37.84 ns/op` (honest trade-off vs L2-resident `SortedBoxU64` `19.25 ns`; wins when compression avoids LLC/DRAM spills).
2. **CIDR / LPM vs Compiled Interval Map (`n = 10,000` overlapping IPv4 `/0..=/32`):** `FrozenLpmMap` builds in `0.800 ms` (`18,650` flat nodes, `413,032 B`, `330.43` total b/k) with `longest_match` = **`72.37 ns/op`** while preserving full overlapping rule hierarchies. `compile_to_interval_map()` flattens into `19,501` disjoint coalesced intervals (`312,016 B`, `249.61` total b/k) in `0.681 ms` with **100% lookup parity** at **`27.97 ns/op`** (**`2.59x` faster**).
3. **Compact Prefix / Radix (`n = 8,192` hierarchical URNs):** Uses **`384,560 B`** (`375.55` total b/k) vs `814,552 B` (`795.46` total b/k) for `Box<[String]>` (**`2.12x` smaller**, `0` per-key heap allocations); `contains(&str)` (`50%`) = **`63.94 ns`** vs `215.88 ns` (**`3.38x` faster**); `prefix_count` = **`186.36 ns`** vs `265.98 ns` (**`1.43x` faster**); `longest_prefix` = **`67.53 ns`** (zero-alloc); streaming `for_each_with_prefix` (`1,169.25 ns`) cuts `32%` vs owned `with_prefix` (`1,727.95 ns`).
4. **Runtime MPHF & Keyless `FrozenStaticFunc` (`n = 100,000` `u64`):** Index overhead = **`3.36` bits/key** (`42,032 B`, `107` overflow pilots; total `131.37 b/k` on `FrozenMphfMap` and `67.37 b/k` on keyless `FrozenStaticFunc`), build = `9.289 ms`. `FrozenMphfMap::get` = **`18.63 ns`** (`100%` hit) / **`24.59 ns`** (`50%` mixed, **`1.79x` faster** than `SortedBoxKV` `44.12 ns`, `0%` FP). Keyless `FrozenStaticFunc` = **`21.32 ns`**, **`842,136 B`** (**`2.32x` smaller** than `StdHashMap<u64, u64>` `~1.95 MB`, omitting `800 KB` of keys).
5. **Binary Fuse8 & `Prefiltered` (`n = 100,000` `u64`):** `FrozenBinaryFuse8` uses **`9.34` bits/key** (`116,736 B`, `4.473 ms` build, `fn = 0/100,000`, `fp = 390/100,000 = 0.3900%` FPR) at **`4.37 ns/op`** miss rejection. Exact `Prefiltered<Fuse8, FrozenOrderedSet>` (`9.34 b/k` filter + `64.00 b/k` set = **`73.34 b/k`** total retained) rejects misses at `0%` hit (`100%` miss) in **`4.45 ns/op`** vs bare `FrozenOrderedSet` `16.35 ns/op` (**`3.67x` faster** exact `0%`-FPR miss rejection), with honest `50%` hit cost `19.40 ns` vs `16.29 ns` (`0.84x`).

---

## 3. Complete `52`-Row Exotic Benchmark Table (`--release`, `[verified]`)

| # | Family | Structure | Dataset | `n` | Op | Hit % | ns/op | Build ms | Index/Filter b/k | Total Retained b/k | Retained B | Extra / Notes |
|---:|---|---|---|---:|---|---:|---:|---:|---:|---:|---:|---|
| 1 | `elias_fano` | `EliasFanoSet` | `monotone_gap16` | 8,192 | `contains` | 50.0 | 28.97 | 0.108 | **6.55** | 6.55 | 6,712 | `low_width=4` |
| 2 | `elias_fano` | `EliasFanoSet` | `monotone_gap16` | 8,192 | `select` | 100.0 | **11.84** | 0.108 | 6.55 | 6.55 | 6,712 | `low_width=4` |
| 3 | `elias_fano` | `EliasFanoSet` | `monotone_gap16` | 8,192 | `next_geq` | 50.0 | 32.75 | 0.108 | 6.55 | 6.55 | 6,712 | `low_width=4` |
| 4 | `elias_fano` | `SortedBoxU64` | `monotone_gap16` | 8,192 | `contains` | 50.0 | 7.98 | 0.002 | 0.00 | 64.00 | 65,536 | baseline |
| 5 | `elias_fano` | `SortedBoxU64` | `monotone_gap16` | 8,192 | `select` | 100.0 | 0.39 | 0.002 | 0.00 | 64.00 | 65,536 | baseline |
| 6 | `elias_fano` | `SortedBoxU64` | `monotone_gap16` | 8,192 | `next_geq` | 50.0 | 9.36 | 0.002 | 0.00 | 64.00 | 65,536 | baseline |
| 7 | `elias_fano` | `EliasFanoSet` | `monotone_gap256` | 8,192 | `contains` | 50.0 | 34.63 | 0.070 | **10.53** | 10.53 | 10,780 | `low_width=8` |
| 8 | `elias_fano` | `EliasFanoSet` | `monotone_gap256` | 8,192 | `select` | 100.0 | **10.63** | 0.070 | 10.53 | 10.53 | 10,780 | `low_width=8` |
| 9 | `elias_fano` | `EliasFanoSet` | `monotone_gap256` | 8,192 | `next_geq` | 50.0 | 31.69 | 0.070 | 10.53 | 10.53 | 10,780 | `low_width=8` |
| 10 | `elias_fano` | `SortedBoxU64` | `monotone_gap256` | 8,192 | `contains` | 50.0 | 8.12 | 0.003 | 0.00 | 64.00 | 65,536 | baseline |
| 11 | `elias_fano` | `SortedBoxU64` | `monotone_gap256` | 8,192 | `select` | 100.0 | 0.38 | 0.003 | 0.00 | 64.00 | 65,536 | baseline |
| 12 | `elias_fano` | `SortedBoxU64` | `monotone_gap256` | 8,192 | `next_geq` | 50.0 | 9.33 | 0.003 | 0.00 | 64.00 | 65,536 | baseline |
| 13 | `elias_fano` | `EliasFanoSet` | `monotone_gap16` | 250,000 | `contains` | 50.0 | 37.09 | 1.837 | **6.54** | 6.54 | 204,368 | `low_width=4` (`9.79x` < sorted) |
| 14 | `elias_fano` | `EliasFanoSet` | `monotone_gap16` | 250,000 | `select` | 100.0 | **10.40** | 1.837 | 6.54 | 6.54 | 204,368 | `low_width=4` |
| 15 | `elias_fano` | `EliasFanoSet` | `monotone_gap16` | 250,000 | `next_geq` | 50.0 | 37.84 | 1.837 | 6.54 | 6.54 | 204,368 | `low_width=4` |
| 16 | `elias_fano` | `SortedBoxU64` | `monotone_gap16` | 250,000 | `contains` | 50.0 | 19.25 | 0.064 | 0.00 | 64.00 | 2,000,000 | baseline |
| 17 | `elias_fano` | `SortedBoxU64` | `monotone_gap16` | 250,000 | `select` | 100.0 | 0.81 | 0.064 | 0.00 | 64.00 | 2,000,000 | baseline |
| 18 | `elias_fano` | `SortedBoxU64` | `monotone_gap16` | 250,000 | `next_geq` | 50.0 | 23.52 | 0.064 | 0.00 | 64.00 | 2,000,000 | baseline |
| 19 | `elias_fano` | `EliasFanoSet` | `monotone_gap256` | 250,000 | `contains` | 50.0 | 32.57 | 1.732 | **10.50** | 10.50 | 328,172 | `low_width=8` (`6.09x` < sorted) |
| 20 | `elias_fano` | `EliasFanoSet` | `monotone_gap256` | 250,000 | `select` | 100.0 | **12.74** | 1.732 | 10.50 | 10.50 | 328,172 | `low_width=8` |
| 21 | `elias_fano` | `EliasFanoSet` | `monotone_gap256` | 250,000 | `next_geq` | 50.0 | 33.11 | 1.732 | 10.50 | 10.50 | 328,172 | `low_width=8` |
| 22 | `elias_fano` | `SortedBoxU64` | `monotone_gap256` | 250,000 | `contains` | 50.0 | 19.37 | 0.048 | 0.00 | 64.00 | 2,000,000 | baseline |
| 23 | `elias_fano` | `SortedBoxU64` | `monotone_gap256` | 250,000 | `select` | 100.0 | 0.78 | 0.048 | 0.00 | 64.00 | 2,000,000 | baseline |
| 24 | `elias_fano` | `SortedBoxU64` | `monotone_gap256` | 250,000 | `next_geq` | 50.0 | 23.47 | 0.048 | 0.00 | 64.00 | 2,000,000 | baseline |
| 25 | `lpm` | `FrozenLpmMap<Ipv4Net, u32>` | `ipv4_bgp_10k_overlapping` | 10,000 | `longest_match` | 100.0 | **72.37** | 0.800 | 298.40 *(nodes)* | **330.43** | 413,032 | `nodes=18650 (373,000 B) + 40,032 B values/meta` |
| 26 | `lpm` | `CompiledFrozenIntervalMap<Ipv4Addr, u32>` | `ipv4_bgp_10k_overlapping` | 10,000 | `get` | 100.0 | **27.97** | 0.681 | — | **249.61** | 312,016 | `disjoint_intervals=19501; parity=100%` (`2.59x`) |
| 27 | `prefix` | `FrozenPrefixSet` | `hierarchical_urn_8k` | 8,192 | `contains` | 50.0 | **63.94** | 0.693 | — | 375.55 | **384,560** | `nodes=11522; 2.12x smaller; 3.38x faster` |
| 28 | `prefix` | `SortedBoxString` | `hierarchical_urn_8k` | 8,192 | `contains` | 50.0 | 215.88 | 0.216 | — | 795.46 | 814,552 | baseline (`Box<[String]>`) |
| 29 | `prefix` | `FrozenPrefixSet` | `hierarchical_urn_8k` | 8,192 | `prefix_count` | 100.0 | **186.36** | 0.693 | — | 375.55 | 384,560 | `prefixes=256; 0 per-key alloc; 1.43x` |
| 30 | `prefix` | `FrozenPrefixSet` | `hierarchical_urn_8k` | 8,192 | `for_each_with_prefix` | 100.0 | 1,169.25 | 0.693 | — | 375.55 | 384,560 | `prefixes=256; single scratch buf` |
| 31 | `prefix` | `FrozenPrefixSet` | `hierarchical_urn_8k` | 8,192 | `with_prefix_owned_alloc` | 100.0 | 1,727.95 | 0.693 | — | 375.55 | 384,560 | `prefixes=256; allocates String/hit` |
| 32 | `prefix` | `SortedBoxString` | `hierarchical_urn_8k` | 8,192 | `prefix_count` | 100.0 | 265.98 | 0.216 | — | 795.46 | 814,552 | baseline binary-search count |
| 33 | `prefix` | `FrozenPrefixSet` | `hierarchical_urn_8k` | 8,192 | `longest_prefix` | 50.0 | **67.53** | 0.693 | — | 375.55 | 384,560 | zero-alloc single-pass walk |
| 34 | `mphf` | `FrozenMphfMap<u64, u64>` | `random_u64` | 8,192 | `get` | 100.0 | 18.73 | 0.813 | **3.43** | 131.54 | 134,700 | `index_bytes=3508; overflows=16` |
| 35 | `mphf` | `FrozenMphfMap<u64, u64>` | `random_u64` | 8,192 | `get` | 50.0 | 23.86 | 0.813 | 3.43 | 131.54 | 134,700 | `index_bytes=3508` |
| 36 | `mphf` | `FrozenStaticFunc<u64, u64>` | `random_u64` | 8,192 | `eval_member` *(lab)* | 100.0 | 20.52 | 0.755 | 3.43 | **67.53** | **69,148** | keyless (`no stored keys`) |
| 37 | `mphf` | `StdHashMap<u64, u64>` | `random_u64` | 8,192 | `get` | 100.0 | 6.76 | 0.076 | — | 238.00 | 243,712 | `StdHashMap` SwissTable baseline (est.) |
| 38 | `mphf` | `StdHashMap<u64, u64>` | `random_u64` | 8,192 | `get` | 50.0 | 10.56 | 0.076 | — | 238.00 | 243,712 | `StdHashMap` SwissTable baseline (est.) |
| 39 | `mphf` | `SortedBoxKV<(u64, u64)>` | `random_u64` | 8,192 | `get` | 100.0 | 11.18 | 0.096 | 0.00 | 128.00 | 131,072 | baseline binary search |
| 40 | `mphf` | `SortedBoxKV<(u64, u64)>` | `random_u64` | 8,192 | `get` | 50.0 | 29.12 | 0.096 | 0.00 | 128.00 | 131,072 | baseline binary search |
| 41 | `mphf` | `FrozenMphfMap<u64, u64>` | `random_u64` | 100,000 | `get` | 100.0 | **18.63** | 9.289 | **3.36** | 131.37 | 1,642,152 | `index_bytes=42032; overflows=107` |
| 42 | `mphf` | `FrozenMphfMap<u64, u64>` | `random_u64` | 100,000 | `get` | 50.0 | **24.59** | 9.289 | 3.36 | 131.37 | 1,642,152 | `1.79x` faster than `SortedBoxKV` mixed |
| 43 | `mphf` | `FrozenStaticFunc<u64, u64>` | `random_u64` | 100,000 | `eval_member` *(lab)* | 100.0 | 21.32 | 8.598 | 3.36 | **67.37** | **842,136** | keyless (`2.32x` smaller than `StdHashMap`) |
| 44 | `mphf` | `StdHashMap<u64, u64>` | `random_u64` | 100,000 | `get` | 100.0 | 8.24 | 1.222 | — | 155.98 | 1,949,696 | `StdHashMap` SwissTable baseline (est.) |
| 45 | `mphf` | `StdHashMap<u64, u64>` | `random_u64` | 100,000 | `get` | 50.0 | 13.62 | 1.222 | — | 155.98 | 1,949,696 | `StdHashMap` SwissTable baseline (est.) |
| 46 | `mphf` | `SortedBoxKV<(u64, u64)>` | `random_u64` | 100,000 | `get` | 100.0 | 22.31 | 1.337 | 0.00 | 128.00 | 1,600,000 | baseline binary search |
| 47 | `mphf` | `SortedBoxKV<(u64, u64)>` | `random_u64` | 100,000 | `get` | 50.0 | 44.12 | 1.337 | 0.00 | 128.00 | 1,600,000 | baseline binary search |
| 48 | `filter` | `FrozenBinaryFuse8<u64>` | `random_u64_100k` | 100,000 | `may_contain` | 0.0 | **4.37** | 4.473 | **9.34** | **9.34** | **116,736** | `fn=0; fp=390/100000; fpr=0.3900%` |
| 49 | `filter` | `Prefiltered<Fuse8, FrozenOrderedSet>` | `random_u64_100k` | 100,000 | `contains` | 0.0 | **4.45** | 4.350 | 9.34 *(filter)* | **73.34** | 916,736 | exact `0%` FPR; **`3.67x`** vs sorted (`0%` hit) |
| 50 | `filter` | `FrozenOrderedSet<u64>` | `random_u64_100k` | 100,000 | `contains` | 0.0 | 16.35 | — | 0.00 | 64.00 | 800,000 | baseline binary search |
| 51 | `filter` | `Prefiltered<Fuse8, FrozenOrderedSet>` | `random_u64_100k` | 100,000 | `contains` | 50.0 | 19.40 | 4.350 | 9.34 *(filter)* | **73.34** | 916,736 | exact `0%` FPR; `0.84x` vs sorted (`50%` hit) |
| 52 | `filter` | `FrozenOrderedSet<u64>` | `random_u64_100k` | 100,000 | `contains` | 50.0 | 16.29 | — | 0.00 | 64.00 | 800,000 | baseline binary search |
