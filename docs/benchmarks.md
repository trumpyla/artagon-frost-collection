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
`make bench-sota`, `make bench-criterion`, and `make bench-viz`). Active
post-optimization figures come from the clean-tree performance-wave capture
archived under
[`verification/benchmarks/perf-wave/`](../verification/benchmarks/perf-wave/manifest.json)
(`source_dirty: false`), compared directly against the prior Wave W1 baseline
under
[`verification/benchmarks/w1-baseline/`](../verification/benchmarks/w1-baseline/manifest.json).
Slower paths, runner disagreements, reverted optimization attempts, and
structural trade-offs are reported beside wins. See
[Benchmarking Frost](maintainers/benchmarks.md) for the measurement contract
and reproduction rules.

## Host and Provenance

| Field | Value |
| --- | --- |
| Active capture UTC (`perf-wave`) | `2026-12-10T12:11:42Z` – `2026-12-10T12:16:16Z` (serialized via `scripts/bench-lock.sh`) |
| Active source revision & dirty flag | `833aff32f3e2814a05fdb001d88e9c83820c3af4` (`source_dirty: false`) |
| Baseline comparison archive (`w1-baseline`) | `a228a20049db5f23f8f1f4ca496f150804a10db3` / `c0517ab221c7f66ae57c143a1813311a78117027` (`source_dirty: true`, retained as pre-wave reference) |
| Host / OS / CPU | `aarch64-apple-darwin`, `Darwin 27.2.0 arm64`, `Apple M2 Pro` (12 cores) |
| Compiler / Cargo / LLVM | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, LLVM `23.1.1` |
| Profile / flags | Cargo `--profile bench` (`release` for `bench-sota` and `stats_alloc`), `RUSTFLAGS=""`, unpinned |
| Root `Cargo.lock` SHA-256 | `701801cd29c76a7e998b91aab6a8181051597a32145ed5a3d997940f0003dde5` |
| Criterion pilot `Cargo.lock` SHA-256 | `c0dc87f69447fc3a86f8a39825a593f03b95d1ab0b83e1566af76286d5153d19` |
| Workspace benchmark inventory | `21` workspace targets / `5,815` cases (`5,435` Wave W1 baseline + `380` opt-in scaling & guardrail cases) + `1` isolated Criterion pilot target / `1` case = `22` / `5,816` |
| Archived raw receipts | [`verification/benchmarks/perf-wave/manifest.json`](../verification/benchmarks/perf-wave/manifest.json) (`13` native+scaling CSVs + `host.json` = `2,254` timed rows, `sota-comparisons.csv`, `--release` `stats_alloc` JSONs, and `39`-row `results-ledger.tsv`) |

## Charts (Deterministic Offline SVGs)

Generated offline from `verification/benchmarks/w1-baseline/` and
`verification/benchmarks/perf-wave/` using `make bench-viz`
(`python3 -I scripts/bench-visualize.py`, standard library only, zero network
assets, byte-identical across consecutive runs). Interactive filtering by
crate, family, operation, size, role, and tag is emitted locally to
`target/bench-viz/index.html`.

- **Multi-size 50%-hit lookup scaling (`ns/op`, log-X `N = 64..65,536`, within-run min–max, `n=7`):**
  ![Multi-size lookup scaling curves](benchmark-assets/scaling-curves.svg)
- **Symmetric log-ratio speedups (`Control / Frost`, centered at `1.0x`, showing wins, losses, and `REVERT` rows):**
  ![Symmetric log-ratio speedups](benchmark-assets/speedup-ratios.svg)
- **Optimization deltas (`KEEP` and `REVERT` ledger rows):**
  ![Optimization deltas](benchmark-assets/opt-deltas.svg)
- **Deterministic allocation accounting (`stats_alloc` counts and bytes in `--release`):**
  ![Allocation scaling](benchmark-assets/alloc-scaling.svg)

## Performance Wave Summary (`perf-wave` vs `w1-baseline`)

Every optimization stayed strictly pure-safe (`#![forbid(unsafe_code)]` outside
`crates/frost-buf/src/buf.rs`), kept `#![no_std]` + `alloc` and `thumbv6m`
compatibility intact, and passed paired frozen-binary `BAAB` gating plus
deterministic `stats_alloc` checks. Failed or regressive hypotheses (such as
4-ary ordered search `H-N4`, SoA interval-tree bucket cuts `H-N5b`, and
redundant hash-iterator wrappers `H-C8b`) were reverted and remain logged in
[`results-ledger.tsv`](../verification/benchmarks/perf-wave/results-ledger.tsv).

| Area & Case | `w1-baseline` | `perf-wave` (`833aff32`) | Gain vs W1 | Current vs Control | Allocation Delta (`stats_alloc`, `N = 1k/4k/8k`) |
| --- | ---: | ---: | ---: | ---: | --- |
| `FrozenOrderedBag` `n65536` `hit_50` lookup | `68.59 ns/op` | `16.62 ns/op` | **`4.13x`** | `0.96x` vs `BTreeMap` (`n4096`: **`1.27x`**) | `0` query allocs |
| `FrozenOrderedMap` `n65536` `hit_50` lookup | `67.52 ns/op` | `28.07 ns/op` | **`2.40x`** | `0.55x` vs `BTreeMap` (`iter`: **`3.27x`**) | `0` query allocs |
| `FrozenBimap` `n65536` `freeze` / `thaw` | `26.8 us` / `21.8 us` | `24.8 ns` / `17.4 ns` | **`1,079x` / `1,253x`** | O(1) ownership transfer | `2/1 -> 0/0` allocs (**`-100%`**) |
| `FrozenBimap` `n65536` `build` / `lookup` | `2.86 ms` / `78.1 ns/op` | `2.21 ms` / `61.3 ns/op` | **`1.30x` / `1.27x`** | `build` **`1.09x`** vs dual `BTreeMap` | `build` bytes `-25.0%` |
| `FrozenHashMultimap` `n65536` `build` | `6.31 ms` | `4.25 ms` | **`1.49x`** | `0.75x` (`n64`: **`1.27x`** vs `std`) | `1,037 -> 4` allocs (**`-99.6%`**), bytes `-44.7%` |
| `FrozenIntervalTree` `n16384` `hit_50.stab` | `218.4 us` | `76.2 us` | **`2.87x`** | **`1.01x`** vs `SortedSpanControl` | `depth()` reallocs `18 -> 0` (**`-100%`**) |
| `FrozenIntervalTree` `n262144` `build` | `80.47 ms` | `30.30 ms` | **`2.66x`** | `0.27x` vs `SortedSpanControl` | `build` bytes `-7.4%` |
| `FrozenIntervalMap` `n262144` `build` | `26.62 ms` | `15.86 ms` | **`1.68x`** | `0.50x` vs `BTreeMap` | `0` temp runs `Vec` |
| `FrozenEliasFanoSet` `gap16` `contains` / `prev_leq` | `71.0 us` / `120.9 us` | `28.3 us` / `30.7 us` | **`2.50x` / `3.94x`** | **`1.25x` / `1.03x`** vs `BTreeSet` | `build` bytes `14.8 -> 6.9 KiB` (**`-53.5%`**) |
| `FrozenEliasFanoSet` `gap16` `select` / `next_geq` | `29.3 us` / `111.9 us` | `14.0 us` / `33.3 us` | **`2.10x` / `3.37x`** | `0.09x` vs `Vec` / `0.80x` vs `BTreeSet` | `rank_select` bytes `-31.4%` |
| `FrozenBinaryFuse8` `n262144` `hit_0` / `build` | `15.90 us` / `19.90 ms` | `8.40 us` / `10.56 ms` | **`1.89x` / `1.89x`** | `0.90x` vs warm `HashSet` | `build` allocs `7 -> 5` (**`-28.6%`**) |
| `FrozenBlockedBloom` `n262144` `hit_0` | `27.17 us` | `12.86 us` | **`2.11x`** | `0.59x` vs warm `HashSet` | `0` query allocs |
| `FrozenMphfMap` / `StaticFunc` `n16384` `hit_100` | `23.47 us` / `23.53 us` | `15.32 us` / `14.56 us` | **`1.53x` / `1.62x`** | `0.51x` / `0.54x` vs `HashMap` | `mphf_multi_retry` allocs `82 -> 10` (**`-87.8%`**) |
| `FrozenIntSet` `u32.runs` `chunked` intersect (mat / cnt) | `9.32 us` / `2.93 us` | `437.5 ns` / `65.6 ns` | **`21.3x` / `44.7x`** | Shared-chunk `Array x Array` | `chunked_from_dense` bytes **`-93.0%`**, reallocs `110 -> 0` |
| `RoaringSetOps` `roaring.frost_count` | `696.3 ns` | `662.8 ns` | **`1.05x`** | **`1.00x`** vs native `RoaringBitmap` | `0` query allocs |

## 1. Normal Collection Families vs `std::collections`

Executed serially via `make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_SCALING=1`
(`186` timed cases) and `make bench BENCH_PKG=frost-stored BENCH=bags_multimaps_bimaps BENCH_SCALING=1`
(`260` timed cases). Each hash pair shares clones of one `RandomState::new()`
over fixed-seed inputs.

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
  and output drop excluded. Fast O(1) transitions (`FrozenHashSet`,
  `FrozenHashMap`, `FrozenHashBag`, and `FrozenBimap` after `H-N6`) remain
  sub-100 ns; batched hash transitions use `measure_batched_setup_output`
  (amortized by `K = 256 / 64 / 16`).
- **Speedup:** `std / frost` (`> 1.00x` means Frost is faster; `< 1.00x` means
  `std` is faster).

### Lookup, Iteration, Build, Freeze, and Thaw (`n = 64, 4,096, 65,536`)

| Family (`std` Control) | `N` | 50%-Hit Lookup (`ns/op`, Frost `[min, max]` vs `std`) | Lookup Speedup | Full `iter` (`ns`, Frost vs `std`) | `iter` Speedup | `build` (`ns`, Frost vs `std`) | `build` Speedup | `freeze` / `thaw` (`ns`, Frost) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `FrozenHashSet` (`HashSet`) | `64` | `5.94` `[5.91, 6.02]` vs `6.00` | `1.01x` | `39.5` vs `39.5` | `1.00x` | `2,069` vs `1,661` | `0.80x` | `7.2` / `3.9` |
| `FrozenHashSet` (`HashSet`) | `4,096` | `5.92` `[5.86, 6.01]` vs `5.94` | `1.00x` | `2,900` vs `2,814` | `0.97x` | `34,783` vs `34,693` | `1.00x` | `10.5` / `4.3` |
| `FrozenHashSet` (`HashSet`) | `65,536` | `6.22` `[5.93, 6.79]` vs `6.12` | `0.98x` | `152,587` vs `150,358` | `0.99x` | `621,463` vs `627,536` | `1.01x` | `50.8` / `9.4` |
| `FrozenHashMap` (`HashMap`) | `64` | `6.37` `[6.22, 6.44]` vs `6.42` | `1.01x` | `47.4` vs `47.7` | `1.01x` | `611` vs `617` | `1.01x` | `5.4` / `4.1` |
| `FrozenHashMap` (`HashMap`) | `4,096` | `6.37` `[6.28, 6.60]` vs `6.46` | `1.01x` | `4,009` vs `3,966` | `0.99x` | `34,161` vs `34,267` | `1.00x` | `7.0` / `5.1` |
| `FrozenHashMap` (`HashMap`) | `65,536` | `6.29` `[6.19, 6.39]` vs `6.45` | `1.03x` | `149,897` vs `152,023` | `1.01x` | `612,177` vs `607,901` | `0.99x` | `23.4` / `13.8` |
| `FrozenOrderedMap` (`BTreeMap`) | `64` | `3.94` `[3.84, 4.04]` vs `5.81` | **`1.48x`** | `21.9` vs `69.6` | **`3.18x`** | `444` vs `604` | **`1.36x`** | `267.6` / `212.4` |
| `FrozenOrderedMap` (`BTreeMap`) | `4,096` | `17.57` `[16.96, 39.75]` vs `12.12` | `0.69x` | `1,439` vs `4,668` | **`3.24x`** | `40,128` vs `47,320` | **`1.18x`** | `14,166` / `9,624` |
| `FrozenOrderedMap` (`BTreeMap`) | `65,536` | `28.07` `[27.74, 28.86]` vs `15.46` | `0.55x` | `22,078` vs `72,278` | **`3.27x`** | `1,037,458` vs `1,122,386` | **`1.08x`** | `213,487` / `141,589` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `64` | `3.57` `[3.52, 3.64]` vs `5.67` | **`1.59x`** | `22.2` vs `72.0` | **`3.24x`** | `567` vs `1,390` | **`2.45x`** | `279.6` / `217.0` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `4,096` | `8.64` `[8.35, 9.26]` vs `10.94` | **`1.27x`** | `1,477` vs `5,082` | **`3.44x`** | `70,888` vs `312,648` | **`4.41x`** | `13,707` / `9,736` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `65,536` | `16.62` `[16.08, 17.09]` vs `15.88` | `0.96x` | `22,772` vs `134,964` | **`5.93x`** | `1,689,718` vs `7,181,667` | **`4.25x`** | `219,284` / `145,855` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `64` | `6.08` `[6.04, 6.20]` vs `6.11` | `1.00x` | `47.0` vs `47.1` | `1.00x` | `754` vs `785` | `1.04x` | `6.2` / `4.4` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `4,096` | `6.23` `[6.18, 6.40]` vs `6.20` | `1.00x` | `3,648` vs `4,220` | `1.16x` | `65,653` vs `64,357` | `0.98x` | `14.6` / `6.5` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `65,536` | `6.22` `[6.21, 6.24]` vs `6.22` | `1.00x` | `159,167` vs `162,996` | `1.02x` | `1,346,656` vs `1,316,834` | `0.98x` | `44.6` / `14.0` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `64` | `6.80` `[5.99, 7.37]` vs `7.39` | **`1.09x`** | `209.3` vs `236.1` | `1.13x` | `1,128` vs `2,705` | **`2.40x`** | `718.3` / `838.3` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `4,096` | `16.09` `[15.67, 16.94]` vs `12.59` | `0.78x` | `24,916` vs `29,488` | **`1.18x`** | `159,790` vs `585,974` | **`3.67x`** | `78,250` / `55,396` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `65,536` | `32.32` `[30.48, 32.82]` vs `19.61` | `0.61x` | `452,141` vs `582,380` | **`1.29x`** | `3,600,374` vs `14,141,875` | **`3.93x`** | `1,489,313` / `994,677` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `64` | `8.28` `[8.20, 8.60]` vs `8.09` | `0.98x` | `235.6` vs `238.0` | `1.01x` | `1,988` vs `2,527` | **`1.27x`** | `539.1` / `482.6` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `4,096` | `8.70` `[8.20, 9.63]` vs `8.13` | `0.93x` | `31,706` vs `32,555` | `1.03x` | `195,010` vs `184,809` | `0.95x` | `80,234` / `48,032` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `65,536` | `8.40` `[8.16, 8.63]` vs `7.88` | `0.94x` | `628,698` vs `611,198` | `0.97x` | `4,246,084` vs `3,175,166` | `0.75x` | `1,404,834` / `866,026` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `64` | `6.21` `[6.01, 6.58]` vs `6.02` | `0.97x` | `49.7` vs `72.4` | **`1.46x`** | `942` vs `1,280` | **`1.36x`** | `24.0` / `18.1` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `4,096` | `23.96` `[22.98, 26.26]` vs `11.84` | `0.49x` | `3,095` vs `4,530` | **`1.46x`** | `87,817` vs `105,587` | **`1.20x`** | `21.8` / `18.7` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `65,536` | `61.32` `[60.93, 61.52]` vs `18.31` | `0.30x` | `52,263` vs `72,426` | **`1.39x`** | `2,206,563` vs `2,405,354` | **`1.09x`** | `24.8` / `17.4` |

Key takeaways from the normal collection suite:

- **Ordered contiguous families (`FrozenOrderedMap`, `FrozenOrderedBag`, `FrozenOrderedMultimap`, `FrozenBimap`):** Branchless zero-bounds-check slice narrowing (`ordered_search.rs`, with `(len >> 1) - (len >> 7)` skew above `4,096`; see [decisions.md](design/decisions.md#ordered-slice-narrowing-skew-threshold-2026-12-10)) cut `FrozenOrderedBag` `n=65,536` lookup `4.13x` (`68.59 -> 16.62 ns/op`, now `0.96x` vs `BTreeMap` and `1.27x` faster at `n=4,096`) and `FrozenOrderedMap` `n=65,536` lookup `2.40x` (`67.52 -> 28.07 ns/op`) while keeping full `iter` **`1.13x–5.93x`** faster than `BTreeMap`.
- **`FrozenBimap` (`H-N6`):** Structure-of-Arrays mutable storage plus compact `u32` `SortedIds` and tie-breaker-free planning turned `freeze` (`24.8 ns`, **`1,079x`** vs W1) and `thaw` (`17.4 ns`, **`1,253x`** vs W1) into O(1) zero-allocation ownership moves, while `build` now beats dual `BTreeMap::collect` across all sizes (`1.09x–1.36x`).
- **`FrozenHashMultimap` (`H-N1` + `H-N2a`):** Packed 8-byte `FiberSpan` entries, direct 4-allocation cycle-swap construction (`1,037 -> 4` allocs at `N=1,024`, `-99.6%`), and inline `SmallFiber::{One,Two}` cut `n=65,536` build `1.49x` (`n=64` now **`1.27x`** vs `std`) and brought lookup (`0.93x–0.98x`) and `iter` (`0.97x–1.03x`) close to `HashMap<K, Vec<V>>` while eliminating the `Csr::offsets` indirection.
- **`FrozenOrderedMultimap` (`H-N8-lite`):** Eager streaming `Csr::into_fiber_iter()` + `SmallFiber` cut `n=65,536` `thaw` `1.27x` (`1.27 ms -> 0.99 ms`; `-45.7%` allocs and `-22.4%` bytes) without introducing lazy-thaw mutation surprises.

## 2. Set Algebra, Adaptive Counterworkloads, and Concurrent Snapshots

Executed via `make bench BENCH_PKG=frost-collections BENCH=set_operations`
(`12` cases), `make bench BENCH_PKG=frost-stored BENCH=ordered_sets` (`129`
cases), `make bench BENCH_PKG=frost-stored BENCH=adaptive_maps` (`8` cases),
and `make bench BENCH_PKG=frost-concurrent BENCH=snapshots` (`8` cases).

| Benchmark Case | Frost Median `[min, max]` | Control Median `[min, max]` | Control / Note | Ratio (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `ordered.128.frost_count` | `134.7 ns` `[133.7, 136.1]` | `298.5 ns` `[297.1, 300.4]` | `std::collections::BTreeSet` | **`2.22x`** |
| `ordered.4096.frost_count` | `3.98 us` `[3.87, 4.01]` | `9.68 us` `[9.55, 9.78]` | `std::collections::BTreeSet` | **`2.43x`** |
| `ordered.65536.frost_count` | `64.01 us` `[62.37, 64.62]` | `154.10 us` `[147.66, 156.91]` | `BTreeSet` (`set_operations` binary) | **`2.41x`** |
| `ordered.balanced_65536.frost_count` | `63.47 us` `[62.64, 65.14]` | `844.14 us` `[841.80, 852.88]` | `BTreeSet` (`ordered_sets` binary; oracle `21,846`) | **`13.30x`** |
| `hash.skew_65536_64.frost_count` | `370.8 ns` `[370.2, 372.9]` | `446.6 ns` `[442.9, 449.7]` | `std::collections::HashSet` | **`1.20x`** |
| `roaring.frost_count` | `662.8 ns` `[650.7, 669.9]` | `663.8 ns` `[659.5, 676.4]` | Native `roaring::RoaringBitmap` (`H-C8a` parity) | **`1.00x`** |
| `dense.frost_count` | `639.1 ns` `[633.5, 645.9]` | `636.1 ns` `[634.0, 644.4]` | Native `fixedbitset::FixedBitSet` | `1.00x` |
| `snapshot.guard_load.1_readers` | `7.15 ns/read` *(W1)* | `6.99 ns/read` | Raw `arc_swap::ArcSwap::load` (unchanged `frost-concurrent`) | `0.98x` |

Note on `ordered.65536` vs `ordered.balanced_65536`: Frost medians remain
virtually identical across binaries (`64.01 us` vs `63.47 us`), while the
`BTreeSet` control remains highly sensitive to heap-node layout across binaries
(`154.10 us` vs `844.14 us`).

## 3. Typed Integer Sets (`integer_sets`)

Executed via `make bench BENCH_PKG=frost-integer BENCH=integer_sets` (`502`
timed cases). `H-C7` added exact `Chunked::from_sorted_exact`, popcount-first
`Chunked::from_dense` (`-93.0%` bytes), zero-stack two-pass `Array x Array`
kernels (`21.3x` materialize / `44.7x` count on `u32.runs`), and pre-trimmed
NEON-friendly `Dense::binary`:

| Operation (`u32.cluster`) | `auto` (Frost) `[min, max]` | `sorted` | `roaring` | `chunked` | Speedup (`auto` vs `sorted` / `roaring`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `intersection_count` | `43.6 ns` `[43.3, 44.4]` | `10,048 ns` | `165.7 ns` | `168.5 ns` | **`231x`** / **`3.80x`** |
| `intersection_materialize` | `138.3 ns` `[136.2, 142.6]` | `18,397 ns` | `2,712 ns` | `2,683 ns` | **`133x`** / **`19.6x`** |
| `union_materialize` | `168.0 ns` `[165.5, 171.0]` | `42,020 ns` | `1,268 ns` | `1,191 ns` | **`250x`** / **`7.55x`** |
| `difference_materialize` | `144.3 ns` `[142.3, 145.1]` | `25,628 ns` | `1,265 ns` | `1,183 ns` | **`178x`** / **`8.77x`** |

## 4. Interval Indexes and Regions (`interval_indexes`)

Executed via `make bench BENCH_PKG=frost-interval BENCH=interval_indexes BENCH_SCALING=1`:
**`284` warm timed cases** (including `contained_in`/`containing` guardrails
and opt-in scaling sweeps; `14` `cold_get` cases skipped on macOS due to
`unknown_llc`):

| Case | Frost Median `[min, max]` | Control Median `[min, max]` | Control | Speedup (`ctrl / frost`) | Gain vs W1 |
| --- | ---: | ---: | --- | ---: | ---: |
| `interval_idx.disjoint.4b.n16384.hit_50.contains` | `17.35 us` `[16.16, 17.88]` | `37.36 us` `[35.99, 39.20]` | `BTreeMap` interval set | **`2.15x`** | `0.99x` |
| `interval_idx.disjoint.4b.n16384.hit_50.get` | `37.38 us` `[35.13, 38.49]` | `40.93 us` `[38.73, 42.60]` | `BTreeMap` interval map | **`1.10x`** | `1.03x` |
| `interval_idx.disjoint.4b.n262144.interval_map.build` | `15.86 ms` `[14.53, 17.58]` | `7.99 ms` `[7.76, 8.21]` | `BTreeMap` interval map | `0.50x` | **`1.68x`** |
| `interval_idx.payload.256b.n262144.hit_50.get` | `72.87 us` `[69.73, 77.76]` | `76.85 us` `[74.82, 81.30]` | `BTreeMap` (`256 B` payload) | **`1.05x`** | **`1.48x`** |
| `interval_idx.region.cyclic_n64.contains` | `3.62 us` `[3.55, 3.66]` | `8.80 us` `[8.64, 8.87]` | `BTreeSet` cyclic control | **`2.43x`** | `1.03x` |
| `interval_idx.tree.4b.n16384.hit_50.stab` | `76.22 us` `[70.74, 82.78]` | `77.32 us` `[74.91, 80.12]` | Sorted spans control | **`1.01x`** | **`2.87x`** |
| `interval_idx.tree.4b.n16384.overlapping` | `6.45 us` `[6.33, 6.53]` | `3.16 us` `[3.10, 3.24]` | Sorted spans control | `0.49x` | **`1.39x`** |
| `interval_idx.tree.4b.n16384.contained_in` | `5.88 us` `[5.68, 6.03]` | `2.60 us` `[2.54, 2.68]` | Sorted spans control | `0.44x` | new guardrail |
| `interval_idx.tree.4b.n16384.containing` | `5.51 us` `[5.33, 5.73]` | `2.75 us` `[2.69, 2.83]` | Sorted spans control | `0.50x` | new guardrail |
| `interval_idx.tree.4b.n262144.build` | `30.30 ms` `[27.58, 33.79]` | `8.08 ms` `[7.88, 8.32]` | Sorted spans control | `0.27x` | **`2.66x`** |

## 5. Exotic Frozen Structures

Executed via `make bench` on `exotic_prefix` (`66` timed), `exotic_lpm` (`163`
warm timed), `exotic_mphf` (`229` warm timed with `BENCH_SCALING=1`),
`exotic_filters` (`252` timed with `BENCH_SCALING=1`), and `exotic_elias_fano`
(`155` timed with `BENCH_SCALING=1`, including `clustered`):

| Target & Workload | Frost Median `[min, max]` | Control Median `[min, max]` | Control | Speedup (`ctrl / frost`) | Gain vs W1 |
| --- | ---: | ---: | --- | ---: | ---: |
| `exotic_prefix`: `urn.n16384.longest_prefix` | `18.85 us` `[16.94, 19.92]` | `2,171.69 us` `[2,045.10, 2,310.22]` | `BTreeSet` | **`115.2x`** | `1.26x` |
| `exotic_prefix`: `urn.n16384.prefix_count` | `11.69 us` `[11.32, 11.80]` | `396.73 us` `[391.77, 398.84]` | `BTreeSet` | **`33.9x`** | `1.08x` |
| `exotic_prefix`: `urn.n16384.hit_50.contains` | `37.95 us` `[34.82, 44.64]` | `79.26 us` `[78.12, 89.60]` | `BTreeSet` | **`2.09x`** | `1.17x` |
| `exotic_lpm`: `ipv4_bgp.4b.n10000.patricia.get` | `182.52 us` `[166.42, 184.92]` | `379.79 us` `[368.12, 395.44]` | `std_hash_by_len` | **`2.08x`** | `1.07x` |
| `exotic_lpm`: `ipv4_nested.4b.n16384.patricia.build` | `302.28 us` `[293.99, 304.23]` | `427.82 us` `[424.67, 454.03]` | `std_hash_by_len` | **`1.42x`** | `0.97x` |
| `exotic_lpm`: `ipv4_nested.4b.n262144.patricia.build` | `5.22 ms` `[5.10, 5.37]` | `7.20 ms` `[7.02, 7.32]` | `std_hash_by_len` | **`1.38x`** | `1.03x` |
| `exotic_mphf`: `random_u64.64b.n16384.hit_100` (`mphf_map` / `static_func`) | `15.32 us` `[15.07, 15.61]` / `14.56 us` `[14.36, 14.67]` | `7.86 us` `[7.72, 8.11]` | `HashMap` (compact MPHF vs hash table) | `0.51x` / `0.54x` | **`1.53x` / `1.62x`** |
| `exotic_mphf`: `random_u64.4b.n16384.mphf_map.build` | `2.83 ms` `[2.75, 2.94]` | `144.65 us` | `HashMap` | `0.05x` | **`1.27x`** |
| `exotic_filters`: `random_u64.n262144.hit_0` (`fuse8` / `xor8` / `blocked_bloom_b10`) | `8.40 us` / `8.02 us` / `12.86 us` | `7.57 us` (`std_hash_set`), `8.75 us` (`prefiltered`) | Warm-cache `HashSet` | `0.90x` / `0.94x` / `0.59x` (`prefiltered`: `0.86x`) | **`1.89x` / `1.90x` / `2.11x`** |
| `exotic_filters`: `random_u64.n262144.fuse8.build` | `10.56 ms` `[10.31, 10.70]` | `2.63 ms` | `HashSet` | `0.25x` | **`1.89x`** |
| `exotic_elias_fano`: `gap16.contains` / `select` | `28.35 us` `[26.81, 30.92]` / `13.97 us` `[13.40, 15.36]` | `8.69 us` / `1.25 us` (`sorted_vec`); `35.44 us` (`BTreeSet`) | `BTreeSet` (`contains`: **`1.25x`**) / `sorted_vec` (`0.31x` / `0.09x`) | **`1.25x`** vs `BTreeSet` (`<= 6.8 bpk`) | **`2.50x` / `2.10x`** |
| `exotic_elias_fano`: `gap16.next_geq` / `prev_leq` | `33.27 us` / `30.71 us` | `26.76 us` / `31.67 us` | `BTreeSet` | `0.80x` / **`1.03x`** | **`3.37x` / `3.94x`** |
| `exotic_elias_fano`: `clustered.contains` | `50.29 us` `[47.88, 51.46]` | `39.15 us` | `BTreeSet` | `0.78x` | new guardrail |

Honest exotic performance note: `H-C1a`–`H-C6b` cut warm-cache latency by
`1.53x–3.94x` across MPHF, Bloom/peeling filters, and Elias-Fano while
retaining strict memory bounds verified in debug and release by
`make bench-footprint` (`FrozenEliasFanoSet <= 6.8 bpk` on `gap16`,
`MphfIndex <= 4.5 / 3.8 bpk`, and `FrozenBinaryFuse8/Xor8` fingerprint
ceilings). Compact bit-level structures still trade warm-RAM latency against
uncompressed `Vec`/`HashMap` tables when datasets already fit in L2/SLC cache.

## 6. Paired Standard-Library SOTA Comparisons (`make bench-sota AB_ROUNDS=3`)

Same-executable, answer-verified, alternating `Frost / Control / Control / Frost`
paired rounds (`3` rounds = `6` samples per arm, median `ns/op` with `[min, max]`
across all `6` samples; archived in
[`verification/benchmarks/perf-wave/sota-comparisons.csv`](../verification/benchmarks/perf-wave/sota-comparisons.csv)).
Cold-cache eviction arms are skipped honestly on macOS (`unknown_llc`).

| Case (warm) | Frost Engine | Control | Frost (`ns/op`, `[min, max]`) | Control (`ns/op`, `[min, max]`) | Speedup (`ctrl / frost`) | Gain vs W1 |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `lpm_map.warm` (`2,048` IPv4 BGP 10k) | `FrozenLpmMap` | `BTreeMap` prefix-len scan | `95.21` `[92.45, 122.07]` | `539.39` `[522.99, 550.23]` | **`5.66x`** | `1.05x` |
| `prefix_set.warm` (`1,024` URN 8k) | `FrozenPrefixSet` | `BTreeSet` | `68.09` `[66.69, 74.26]` | `128.76` `[124.15, 151.08]` | **`1.89x`** | `1.06x` |
| `int_set.warm` (`1,024` random 1k) | `FrozenIntSet` | `HashSet<u64>` | `5.98` `[5.94, 6.23]` | `7.28` `[7.24, 7.69]` | **`1.22x`** | `1.05x` |
| `mphf_map.warm` (`1,024` random 1k) | `FrozenMphfMap` | `HashMap<u64, usize>` | `15.50` `[13.55, 17.54]` | `6.57` `[5.94, 7.69]` | `0.42x` | **`1.39x`** |
| `elias_fano_set.warm` (`1,024` gap16) | `FrozenEliasFanoSet` | sorted `Vec::binary_search` | `30.92` `[26.57, 39.96]` | `8.67` `[7.97, 10.09]` | `0.28x` | **`2.14x`** |

## 7. Isolated Criterion `0.5.1` Pilot vs Native Runner (`make bench-criterion`, `frost-d1s`)

Retained unchanged from Wave W1 in isolated non-workspace package
[`verification/criterion-pilot`](../verification/criterion-pilot/README.md)
(`criterion = "=0.5.1"`, `default-features = false`, zero leakage into root
`Cargo.toml` or `Cargo.lock`) on the shared `ordered.balanced_65536.frost_count`
kernel (exact `BTreeSet` oracle answer `21,846`; archived in
[`w1-baseline/criterion/comparison-report.json`](../verification/benchmarks/w1-baseline/criterion/comparison-report.json)
and [`samples.csv`](../verification/benchmarks/w1-baseline/criterion/samples.csv)):

| Dimension | Native `ordered_sets` | Isolated Criterion `0.5.1` Pilot | Ratio (`criterion / native`) |
| --- | ---: | ---: | ---: |
| Cold bench build (3 alternating rounds, median `[min, max]`) | `10.75 s` `[10.33, 10.85]` | `15.66 s` `[14.24, 16.22]` | `1.46x` (`+4.91 s`) |
| Warm no-op bench build (3 rounds, median `[min, max]`) | `0.48 s` `[0.44, 0.59]` | `0.41 s` `[0.35, 0.43]` | `0.86x` |
| Compiled bench binary size (asymmetric case count!) | `566 KiB` (`579,968 B`, **`129` cases**) | `2.47 MiB` (`2,588,000 B`, **`1` case**) | `4.46x` (despite `1` vs `129` cases) |
| 5-round paired median (`ordered.balanced_65536.frost_count`) | `64.26 us` `[64.08, 64.63]` | `83.99 us` `[82.42, 84.54]` | `1.31x` (`+19.91 us` paired median diff) |
| `FROST_BENCH_LIST=1` & `catalog inventory` parity | Verified | Verified (`ordered.balanced_65536.frost_count: benchmark`) | Identical |
| Workspace `Cargo.lock` impact | `0` external bench deps | `0` workspace deps (isolated lockfile; enforced by `make feature-isolation`) | Isolated |

Maintainer disposition remains `keep_native_default_pending_review`
(`fixed_maintainer_disposition`): keep the zero-dependency native harness
(`crates/frost-test-support/src/bench.rs`) as the workspace default and retain
`verification/criterion-pilot` isolated for optional statistical deep-dives.

## 8. Raw Provenance Archive (`verification/benchmarks/perf-wave/`)

Every active summary figure above derives from the compact sanitized raw CSV,
JSON, and TSV artifacts committed under
[`verification/benchmarks/perf-wave/`](../verification/benchmarks/perf-wave/manifest.json)
(clean commit `833aff32`, `source_dirty: false`). The pre-optimization Wave W1
receipts remain archived unchanged under
[`verification/benchmarks/w1-baseline/`](../verification/benchmarks/w1-baseline/manifest.json).

| Artifact | Run ID | Rows | SHA-256 |
| --- | --- | ---: | --- |
| [`native/frost-stored.hashed_collections.csv`](../verification/benchmarks/perf-wave/native/frost-stored.hashed_collections.csv) | `run-20261210T121210Z.g4vaOwZs` | `186` | `35384964cf05b57777a34b15a4fc0a669a82b09eb234846d45011b7573c74753` |
| [`native/frost-stored.bags_multimaps_bimaps.csv`](../verification/benchmarks/perf-wave/native/frost-stored.bags_multimaps_bimaps.csv) | `run-20261210T121236Z.pU5DVy7U` | `260` | `b0b45e6fafd3e3d2384940c226bcf796b80abb0168a1c55dc0b0087feb61f5f4` |
| [`native/frost-stored.ordered_sets.csv`](../verification/benchmarks/perf-wave/native/frost-stored.ordered_sets.csv) | `run-20261210T121157Z.nwbfdTlX` | `129` | `24e8ecbbb2f22081f33b3c790ab9e2568c14a0b49517d3e4f160d9f98286ac30` |
| [`native/frost-stored.adaptive_maps.csv`](../verification/benchmarks/perf-wave/native/frost-stored.adaptive_maps.csv) | `run-20261210T121149Z.30hskbhc` | `8` | `1ab3cd46989b3bea2d5a51dca7776bcc8db0ca5a4796e75104eecfffb128d293` |
| [`native/frost-collections.set_operations.csv`](../verification/benchmarks/perf-wave/native/frost-collections.set_operations.csv) | `run-20261210T121142Z.hN2L8gx7` | `12` | `a9d0c5eb7f83f03c37e57c58c46616e0e0e847bc4b2fbfca1fc6478d2f1312ee` |
| [`native/frost-concurrent.snapshots.csv`](../verification/benchmarks/perf-wave/native/frost-concurrent.snapshots.csv) | `run-20261210T121147Z.nBFD09Vz` | `8` | `d447238358bbb57fa7d473ca0fb3a29e34025e27721b891cf254b4bb46281364` |
| [`native/frost-filter.exotic_filters.csv`](../verification/benchmarks/perf-wave/native/frost-filter.exotic_filters.csv) | `run-20261210T121436Z.ucYeR49x` | `252` | `678197ec06e925c58eac6d2c1f6bd6c2a69242dc7fd50ea12a0650241c6745de` |
| [`native/frost-mphf.exotic_mphf.csv`](../verification/benchmarks/perf-wave/native/frost-mphf.exotic_mphf.csv) | `run-20261210T121408Z.tPCvHFWF` | `229` | `4faef496aa4963cc3d6e2da37e839d7d694566744d53c55595f04b2b39173216` |
| [`native/frost-trie.exotic_prefix.csv`](../verification/benchmarks/perf-wave/native/frost-trie.exotic_prefix.csv) | `run-20261210T121400Z.TpTKb7eN` | `66` | `7936776eca0e64445bf86cc69cdc6305d52ea7d440b63c771c6df7e4b2f57ad1` |
| [`native/frost-integer.exotic_elias_fano.csv`](../verification/benchmarks/perf-wave/native/frost-integer.exotic_elias_fano.csv) | `run-20261210T121500Z.XeuAze8h` | `155` | `d059723d34ff959cae0b0774f86259f118549582f883ecb707b870c9b714d9bf` |
| [`native/frost-integer.integer_sets.csv`](../verification/benchmarks/perf-wave/native/frost-integer.integer_sets.csv) | `run-20261210T121519Z.RZtspxUx` | `502` | `c4b416e82242276478a1b1166ecb5d7ea1d509a313a4fd7e479536d03c25bbbb` |
| [`native/frost-interval.interval_indexes.csv`](../verification/benchmarks/perf-wave/native/frost-interval.interval_indexes.csv) | `run-20261210T121311Z.OwKkp1Fk` | `284` | `8d8824c55143c947b5ff3543e190a12e5c9cec58abd8d013765145076daf019c` |
| [`native/frost-interval.exotic_lpm.csv`](../verification/benchmarks/perf-wave/native/frost-interval.exotic_lpm.csv) | `run-20261210T121342Z.1B2obHDe` | `163` | `a2aeda32ec6ebb4bf7217d30cf756533165b73e7c1c37c9bc92e9dabee93d746` |
| [`sota-comparisons.csv`](../verification/benchmarks/perf-wave/sota-comparisons.csv) | `make bench-sota AB_ROUNDS=3` | `60` samples (`5` skips) | `568a2f8dfb96cdc1ef345879b5e859c848b84eaff06e9fe1718eb0a244f7d46e` |
| [`alloc/allocation_accounting.json`](../verification/benchmarks/perf-wave/alloc/allocation_accounting.json) | `stats_alloc` (`--release`) | `40` cases | `6dbf95d3e37a85f03248128654912a00abeb00011e71b0509f37763f27923163` |
| [`alloc/exotic_alloc_accounting.json`](../verification/benchmarks/perf-wave/alloc/exotic_alloc_accounting.json) | `stats_alloc` (`--release`) | `20` cases | `b24c8995aaf51bce05db53d7b1f595783c33434ec9c3b484c9102bcd48a94fb7` |
| [`results-ledger.tsv`](../verification/benchmarks/perf-wave/results-ledger.tsv) | Paired `BAAB` ledger (`KEEP` + `REVERT`) | `39` rows | `7041ac8af9e10b72832e66172a8271aa7b35d38dcee7db3e9e4f7dede03cbdae` |

Each native CSV has a companion `.host.json` receipt recorded with its SHA-256
in [`manifest.json`](../verification/benchmarks/perf-wave/manifest.json).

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
make zero-alloc                                      # Debug + release zero-alloc & stats_alloc accounting checks
```

Limits of these measurements:

- **Single host, warm cache, unpinned:** All numbers come from one `Apple M2 Pro`
  (`aarch64-apple-darwin`) checkout without CPU affinity pinning. They do not
  establish `x86_64-unknown-linux-gnu` performance (including the `H-N3b`
  `SKEW_THRESHOLD = 4_096` follow-up recorded in
  [decisions.md](design/decisions.md#ordered-slice-narrowing-skew-threshold-2026-12-10))
  or cold-cache LLC-evicted crossover thresholds (`G5-p3-cal` remains
  `[spike-required]` on Linux with verified `>= 2x` LLC eviction).
- **Quick smoke is non-publishable:** `make bench-quick` (`FROST_BENCH_QUICK=1`)
  reduces calibration windows, runs only `n = 64` for normal families, emits an
  in-band `# frost-bench mode=quick publishable=false` CSV header line, and
  records `publishable: false` in `host.json`; quick rows are never used in this
  report.
- **Hash-layout variance:** Even with fixed input seeds and cloned `RandomState`
  within each pair, hash layouts vary across processes; rerun multiple rounds
  when evaluating small hash-family deltas.
