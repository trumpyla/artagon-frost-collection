---
id: FROST-DOC-BENCHMARKS
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-11
---

# Frost Benchmarks

This report records live, uninstrumented, answer-checked measurements on the
reference host using the root `Makefile` benchmark front door (`make bench`,
`make bench-sota`, `make bench-criterion`, and `make bench-viz`). Active
post-optimization figures come from the clean-tree performance-wave capture
archived under
[`verification/benchmarks/perf-wave/`](../verification/benchmarks/perf-wave/manifest.json)
(`source_revision: fcf9e6e0ed1d6c75af251593ea3c16e1da78e31d`,
`source_dirty: false`). Headline optimization gains lead with **paired
frozen-binary `BAAB` ledger ratios** from
[`results-ledger.tsv`](../verification/benchmarks/perf-wave/results-ledger.tsv)
and deterministic Iteration-0 (`6aa498c8`) vs post-wave (`fcf9e6e0`)
`stats_alloc` receipts; the earlier Wave W1 archive under
[`verification/benchmarks/w1-baseline/`](../verification/benchmarks/w1-baseline/manifest.json)
(`source_dirty: true`) is retained strictly as an unpaired reference for
ranking and regression detection, never as a headline speedup divisor.
Slower paths, remaining regressions, reverted hypotheses, and structural
trade-offs are reported alongside wins. See
[Benchmarking Frost](maintainers/benchmarks.md) for the measurement contract
and reproduction rules.

## Host and Provenance

| Field | Value |
| --- | --- |
| Active source revision & dirty flag | `fcf9e6e0ed1d6c75af251593ea3c16e1da78e31d` (`source_dirty: false`) |
| Active native capture sequence (`perf-wave`) | `13` serial clean-tree runs via `scripts/bench-lock.sh` (allowlisted `.provenance.json` sidecars omit wall-clock timestamps by design), followed by source-bound `bench-sota`, `--release` `stats_alloc`, and `BAAB` ablation/verification captures |
| Iteration-0 allocation baseline | `6aa498c8047b9f9d57fee3cc65d439e0f52a945f` (`source_dirty: false`, archived in `alloc-baseline/iter0-*.json`) |
| Unpaired Wave W1 reference archive | `a228a20049db5f23f8f1f4ca496f150804a10db3` / `c0517ab221c7f66ae57c143a1813311a78117027` (`source_dirty: true`; unpaired reference / ranking only) |
| Host / OS / CPU | `aarch64-apple-darwin`, `Darwin 27.2.0 arm64`, `Apple M2 Pro` (12 cores) |
| Compiler / Cargo / LLVM | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, LLVM `23.1.1` |
| Profile / flags | Cargo `--profile bench` (`release` for `bench-sota` and `stats_alloc`), default host flags, unpinned |
| Root `Cargo.lock` SHA-256 | `701801cd29c76a7e998b91aab6a8181051597a32145ed5a3d997940f0003dde5` |
| Criterion pilot `Cargo.lock` SHA-256 | `c0dc87f69447fc3a86f8a39825a593f03b95d1ab0b83e1566af76286d5153d19` |
| Workspace benchmark inventory | `28` workspace targets / `6,260` cases (`5,435` Wave W1 baseline + `380` opt-in scaling & guardrail cases + `445` Wave W2 curated cases across `7` new targets) + `1` isolated Criterion pilot target / `1` case = `29` / `6,261` |
| Archived raw receipts | [`verification/benchmarks/perf-wave/manifest.json`](../verification/benchmarks/perf-wave/manifest.json) (`13` native CSVs + allowlisted `*.provenance.json` = `2,254` timed rows, source-bound `sota-comparisons.csv`, `--release` `alloc/*.json` + `alloc-baseline/iter0-*.json`, `8` A/A & `BAAB` JSON receipts, and normalized `44`-row `results-ledger.tsv`; raw `host.json` stays off-Git under `target/bench-runs/`) |

## Charts (Deterministic Offline SVGs)

Generated offline from `verification/benchmarks/w1-baseline/` and
`verification/benchmarks/perf-wave/` using `make bench-viz`
(`python3 -I scripts/bench-visualize.py`, standard library only, zero network
assets, byte-identical across consecutive runs, with byte-stable provenance
footers `rev=fcf9e6e0 dirty=false | rustc 1.99.1 | Apple M2 Pro` on all four
SVGs). Interactive filtering over the union of baseline and candidate cases
(with control-shift flagging) is emitted locally to `target/bench-viz/index.html`.

- **Same-revision multi-size 50%-hit lookup scaling (`ns/op`, log-X `N = 64..65,536`, within-run min–max, `n=7`):**
  ![Multi-size lookup scaling curves](benchmark-assets/scaling-curves.svg)
- **Same-revision symmetric log-ratio speedups (`Control / Frost`, centered at `1.0x`, showing per-family highest wins and deepest build/select losses):**
  ![Symmetric log-ratio speedups](benchmark-assets/speedup-ratios.svg)
- **Optimization deltas (`KEEP`, `REVERT`, and `not timed` paired `BAAB` ledger rows):**
  ![Optimization deltas](benchmark-assets/opt-deltas.svg)
- **Deterministic allocation accounting (`stats_alloc` counts and bytes in `--release`):**
  ![Allocation scaling](benchmark-assets/alloc-scaling.svg)

## Performance Wave Summary (Paired `BAAB` Ledger)

Every optimization stayed strictly pure-safe (`#![forbid(unsafe_code)]` outside
`crates/frost-buf/src/buf.rs`), kept `#![no_std]` + `alloc` and `thumbv6m`
compatibility intact, and passed paired frozen-binary `BAAB` gating plus
deterministic `stats_alloc` checks. Failed or regressive hypotheses — including
4-ary ordered search (`H-N4`), SoA interval-tree bucket cuts (`H-N5b`),
redundant hash-iterator wrappers (`H-C8b`), and out-of-line empty `fuse8`
splitting (`H-C3b-fuse8-empty`) — were reverted and remain logged in
[`results-ledger.tsv`](../verification/benchmarks/perf-wave/results-ledger.tsv).

All headline gains below come from **paired `BAAB` ledger rows** (compounding
sequential `KEEP` commits where multiple hypotheses touched the same kernel).
Clean-tree active timings (`fcf9e6e0`) and same-run `Current vs Control` ratios
are reported beside them.

| Area & Case | Active `perf-wave` (`fcf9e6e0`) | Paired `BAAB` Gain (Ledger) | Same-Run vs Control | Allocation Delta (`6aa498c8 -> fcf9e6e0`) |
| --- | ---: | ---: | ---: | --- |
| `FrozenOrderedBag` `n65536` `hit_50` lookup | `16.63 ns/op` | **`3.858x`** (`H-N3a+N3b`; skew alone **`4.529x`**) | `0.94x` vs `BTreeMap` (`n4096`: **`1.28x`**) | `0` query allocs |
| `FrozenOrderedMap` `n65536` `hit_50` lookup | `28.19 ns/op` | **`2.191x`** (`H-N3a+N3b`; skew alone **`2.251x`**) | `0.56x` vs `BTreeMap` (`iter`: **`3.16x`**) | `0` query allocs |
| `FrozenOrderedMultimap` `n4096` `hit_0` lookup | `8.50 ns/op` | **`1.309x`** (`H-N3c-multimap-addr` recovery) | `n4096` `hit_50`: `0.97x` (`n64`: **`1.40x`**) | `thaw`: `1,122 -> 609` allocs (**`-45.7%`**) |
| `FrozenBimap` `n65536` `freeze` / `thaw` | `25.2 ns` / `16.9 ns` | **`1,053x` / `1,185x`** (`H-N6`) | O(1) ownership transfer | `2/1 -> 0/0` allocs (**`-100%`**) |
| `FrozenBimap` `n65536` `build` / `hit_50` | `2.31 ms` / `61.82 ns/op` | **`1.287x` / `1.254x`** (`H-N6`) | `build` **`1.05x`** vs dual `BTreeMap` | `build` bytes `32,768 -> 24,576` (**`-25.0%`**) |
| `FrozenHashMultimap` `n65536` `build` | `4.09 ms` | **`1.473x`** (`H-N1+H-N2a`) | `0.75x` (`n64`: **`1.21x`** vs `std`) | `1,037 -> 4` allocs (**`-99.6%`**), bytes `-44.7%` |
| `FrozenIntervalTree` `n16384` `hit_50.stab` | `81.06 us` | **`2.097x`** (`H-N5a`) | `0.99x` vs `SortedSpanControl` | `depth()` reallocs `18 -> 0` (**`-100%`**) |
| `FrozenIntervalTree` `n262144` `build` | `30.10 ms` | **`2.12x`** (`H-N5a`) | `0.29x` vs `SortedSpanControl` | `build` bytes `110,592 -> 102,400` (`-7.4%`) |
| `FrozenIntervalMap` `n262144` `build` | `15.62 ms` | **`1.537x`** (`H-N7b`) | `0.52x` vs `BTreeMap` | `0` temp runs `Vec` |
| `FrozenEliasFanoSet` `gap16` `contains` / `prev_leq` | `29.41 us` / `36.85 us` | **`2.642x` / `3.973x`** (`H-C4` × `H-C5`) | **`1.18x`** / `0.92x` vs `BTreeSet` | `build` bytes `14,816 -> 6,888` (**`-53.5%`**) |
| `FrozenEliasFanoSet` `gap16` `select` / `next_geq` | `14.16 us` / `35.05 us` | **`2.139x` / `3.290x`** (`H-C4` × `H-C5` `KEEP` rows) | `0.09x` vs `Vec` / `0.98x` vs `BTreeSet` | `rank_select` bytes `26,128 -> 17,936` (`-31.4%`) |
| `FrozenBinaryFuse8` `n262144` `hit_0` / `hit_100` / `build` | `8.12 us` / `8.33 us` / `10.61 ms` | **`1.749x`** (`H-C3` `hit_100`) / **`1.520x`** (`H-C6b` `build`) | `0.94x` / `1.00x` / `0.24x` vs warm `HashSet` | `build` allocs `7 -> 5` (`-28.6%`) |
| `FrozenBlockedBloom` `n262144` `hit_0` / `hit_100` | `12.26 us` (`hit_0`) | **`2.172x` / `1.766x`** (`H-C2`) | `0.62x` vs warm `HashSet` | `0` query allocs |
| `FrozenMphfMap` `n16384` `hit_100` / `build` | `15.32 us` / `2.86 ms` | **`1.499x` / `1.154x`** (`H-C1a` / `H-C6a`) | `0.50x` / `0.05x` vs `HashMap` | `mphf_multi_retry` allocs `82 -> 10` (**`-87.8%`**) |
| `FrozenIntSet` `u32.runs` `chunked` intersect (mat / cnt) | `436.2 ns` / `66.2 ns` | **`19.91x` / `44.62x`** (`H-C7`) | Shared-chunk `Array x Array` | `chunked_from_dense` bytes **`-93.0%`**, reallocs `110 -> 0` |
| `FrozenIntSet` `u32.factory_chunks` `chunked` intersect | `124.3 us` | **`1.974x`** (`H-C7b-chunked-sink` recovery) | Single-pass `LowSink`/`ScratchOrBitmap` | `0` chunked-array reallocs |
| `RoaringSetOps` `roaring.frost_count` | `657.0 ns` | `1.0005x` (`H-C8a` parity) | `0.99x` vs native `RoaringBitmap` | `0` query allocs |

## Regressions, Resolved Issues, and Structural Trade-offs

Comparing the clean-tree archive against the unpaired Wave W1 archive and
paired `BAAB` checks identified both regressions that were fixed and residual
slowdowns or structural trade-offs that remain and are disclosed below.

### Resolved Regressions and Cleared Measurement Artifacts

- **`u32.factory_chunks` chunked/mixed materializations (`15` cases, resolved by `H-C7b-chunked-sink`):**
  The initial two-pass `Array x Array` kernel (`H-C7`) regressed `15`
  `u32.factory_chunks` materialization cases by `1.17x–1.67x` (up to `247.1 us`
  vs W1 `148.2 us`). Replacing two-pass merges and stack bitmaps with heap
  `boxed_words` and single-pass `LowSink`/`ScratchOrBitmap` (`chunked.rs`)
  recovered **`1.974x`** in paired `BAAB`
  ([`baab-chunked-sink.json`](../verification/benchmarks/perf-wave/baab/baab-chunked-sink.json),
  control drifts `0.08%–5.30%`; non-chunked materialize guardrails recorded
  medians `+5.73%..+6.26%` on `sorted`/`dense`/`mixed_sorted_dense`
  `intersection_materialize` without breaching the all-pairs `> 5.5%` rule),
  bringing all `15` cases faster than W1 in the
  clean-tree archive (`0.51x–0.99x` of W1; `chunked.union_materialize`
  `143.1 us`, `intersection_materialize` `124.3 us`, `difference_materialize`
  `132.0 us`, `symmetric_difference_materialize` `136.4 us`).
- **`FrozenOrderedMultimap` `N <= 4,096` lookups (largely resolved by `H-N3c-multimap-addr`):**
  Dual-pointer index tracking in `candidate_ref_and_index` initially slowed
  `ordered_multimap` `<= 4,096` lookups by `1.15x–1.50x`. Switching to
  single-select `candidate_ref` plus strict-provenance `.addr()` rank recovery
  recovered **`1.309x`** in paired `BAAB`
  ([`baab-multimap-addr.json`](../verification/benchmarks/perf-wave/baab/baab-multimap-addr.json),
  control drifts `0.09%–4.68%`; every lookup guardrail improved `-7.56%` to
  `-23.99%`, while non-lookup guardrail medians were `+9.36%` `n64.frost.freeze`,
  `+8.48%` `n4096.frost.iter` [all 6 pairs slower `+2.8%..+21.72%`, not all
  above `+5.5%`], and `+8.22%` `n64.frost.build`, with `guardrail_breach: false`
  under the all-pairs rule). Small residual `hit_0`/`hit_50` deltas remain
  disclosed below.
- **Cleared transient host-capture artifacts:** Clean quiet-host re-capture
  at `fcf9e6e0` eliminated the earlier `ordered.balanced_65536.std_count`
  control shift (`844.14 us` / `13.30x` -> clean `151.71 us` / `2.44x`,
  matching `ordered.65536.frost_count`'s `2.38x`), the `normal.hash_set.n64`
  build spike (`2,069 ns` / `0.80x` -> clean `581.3 ns` vs `std 558.7 ns` /
  `0.96x`), and the `mphf.random_u64.4b.n0.mphf_map.build` spike (`71.8 ns` ->
  `30.9 ns` median, `31.4 ns` max, vs W1 `29.1 ns`).

### Disclosed Remaining Regressions and Trade-offs

| Case | Reference (W1 or Control) | Active `perf-wave` (`fcf9e6e0`) | Slower By / Ratio | Root Cause & Disposition |
| --- | ---: | ---: | ---: | --- |
| `filter.random_u64.n0.hit_0.fuse8.may_contain` | `0.38 us` (W1) | `1.29 us` (`1.29 ns/op`) | `3.4x` slower vs W1 | Observed after adding `Prefiltered` callers alongside standalone `FrozenBinaryFuse8` (`Core<u8, FuseLayout>::contains` inlining trade-off). Splitting out `#[inline(never)] contains_nonempty` (`H-C3b-fuse8-empty`) cut `n=0` to `330 ns` (`3.76x`) but regressed non-empty `xor16.hit_50` (`+6.03%..+12.55%` across all 6 pairs) and `xor8`/`xor16`/`fuse16` medians (up to `+8.56%`, [`baab-fuse8-empty-reverted.json`](../verification/benchmarks/perf-wave/baab/baab-fuse8-empty-reverted.json)), so `H-C3b-fuse8-empty` was reverted to preserve zero regression on non-empty filters. |
| `filter.random_u64.n0.hit_0.prefiltered_fuse8_hash_set.contains` | `1,237 ns` (W1) | `1,561 ns` | `1.262x` | Empty `n=0` `Prefiltered` wrapper shares the `Core<u8, FuseLayout>::contains` path noted on standalone empty `fuse8` above. |
| `filter.random_u64.n0.blocked_bloom_b10.build` | `19.0 ns` (W1) | `24.4 ns` | `1.281x` (`+5.4 ns`) | Observed on empty `n=0` `FrozenBlockedBloom` build after precomputing `SipKey` fields (`+5.4 ns` absolute) alongside `1.77x–2.17x` query gains on populated filters. |
| `normal.hash_bag.n65536.frost.freeze` | `24.8 ns` (W1) | `33.7 ns` | `1.36x` (`+8.9 ns`) | Accepted sub-40 ns trade-off observed alongside the guarded `shrink_to_fit` check in batched O(1) freeze, `1.168x` build, and `-89%` algebra allocs. |
| `normal.hash_bag.n64/n4096/n65536.frost.thaw` | `4.9 / 5.0 / 18.07 ns` (W1) | `4.9 / 5.5 / 21.40 ns` | `1.00x / 1.10x / 1.185x` (`+0.5–3.3 ns`) | Small O(1) transition delta (`+3.3 ns` at `n65536`); disclosed alongside `H-N7-hash_bag`. |
| `u64.factory_uniform_seed=32;...chunked.intersection_count` | `17,554 ns` (W1) | `21,373 ns` | `1.218x` | Residual `u64` uniform sparse chunked count trade-off observed alongside `19.91x`/`44.62x` `u32.runs` and `1.974x` `u32.factory_chunks` recoveries. |
| `ordered.head_64_65536.frost_subset` | `41.6 ns` (W1) | `46.6 ns` | `1.120x` (`+5.0 ns`) | Small sub-50 ns subset probe trade-off observed alongside `ordered_search` changes and `2.19x–4.87x` `n=65,536` ordered lookup gains. |
| `normal.ordered_multimap.n4096/n64.frost.lookup` (`hit_0` / `hit_50`) | `1,917 / 822 ns` (`hit_0`, W1) | `2,175.7 / 924.4 ns` (`hit_0`); `hit_50` `1.105x / 1.050x` (overlapping ranges) | `1.135x / 1.125x` (`hit_0`, `+0.4–1.0 ns/op`) | Residual branchless `ordered_search` loop trade-off after `H-N3c-multimap-addr` (`1.309x` recovery); accepted alongside `1.40x` (`n64` `hit_50` vs `BTreeMap`) and `2.19x–4.87x` `n=65,536` ordered wins. |
| `normal.bimap.n4096.frost.lookup.hit_50` / `n64.hit_100` | `11.71 us` / `3.02 us` (W1) | `13.16 us` / `3.28 us` | `1.12x` / `1.09x` | Accepted SoA + branchless `SortedIds` trade-off alongside `1,053x`/`1,185x` O(1) zero-alloc `freeze`/`thaw` and `1.287x` `build`. |
| `normal.ordered_map.n64.frost.lookup.hit_0` | `931.8 ns` (W1) | `981.2 ns` | `1.05x` (`+0.19 ns/op`) | Accepted residual small-table miss cost alongside `2.191x` `n=65,536` `hit_50` lookup (`H-N3a+N3b`). |
| Compact exotic build / warm-RAM ratios | `std` / `Vec` controls | `0.05x` MPHF build (`n16384`), `0.09x` EF `select` (`gap16`), `0.24x` `fuse8` build (`n262144`), `0.29x` interval-tree build (`n262144`) | `0.05x–0.29x` vs uncompressed controls | Fundamental space-vs-build/warm-RAM trade-off of compact bit-level indexes (`<= 3.8–6.8 bpk`); `speedup-ratios.svg` explicitly plots each family's deepest loss (`mphf_set.build n64` `0.001x`, `ef.seam.select` `0.08x`, prefiltered build `0.19x`, interval-tree `n64` build `0.19x`). |

## 1. Normal Collection Families vs `std::collections`

Executed serially via `make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_SCALING=1`
(`186` timed cases) and `make bench BENCH_PKG=frost-stored BENCH=bags_multimaps_bimaps BENCH_SCALING=1`
(`260` timed cases) at clean `fcf9e6e0`. Each hash pair shares clones of one
`RandomState::new()` over fixed-seed inputs.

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
  `std` is faster), always computed within the same clean capture.

### Lookup, Iteration, Build, Freeze, and Thaw (`n = 64, 4,096, 65,536`)

| Family (`std` Control) | `N` | 50%-Hit Lookup (`ns/op`, Frost `[min, max]` vs `std`) | Lookup Speedup | Full `iter` (`ns`, Frost vs `std`) | `iter` Speedup | `build` (`ns`, Frost vs `std`) | `build` Speedup | `freeze` / `thaw` (`ns`, Frost) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `FrozenHashSet` (`HashSet`) | `64` | `7.28` `[7.13, 8.51]` vs `7.04` | `0.97x` | `39.8` vs `39.7` | `1.00x` | `581.3` vs `558.7` | `0.96x` | `5.7` / `3.7` |
| `FrozenHashSet` (`HashSet`) | `4,096` | `7.19` `[7.02, 7.42]` vs `7.03` | `0.98x` | `3,027` vs `3,122` | `1.03x` | `35,643` vs `35,031` | `0.98x` | `10.4` / `5.3` |
| `FrozenHashSet` (`HashSet`) | `65,536` | `7.60` `[7.36, 7.69]` vs `7.37` | `0.97x` | `151,255` vs `150,642` | `1.00x` | `605,584` vs `603,682` | `1.00x` | `60.1` / `9.9` |
| `FrozenHashMap` (`HashMap`) | `64` | `6.30` `[6.25, 6.33]` vs `6.49` | `1.03x` | `48.5` vs `48.6` | `1.00x` | `588.3` vs `596.5` | `1.01x` | `5.4` / `3.8` |
| `FrozenHashMap` (`HashMap`) | `4,096` | `6.28` `[6.14, 6.48]` vs `6.41` | `1.02x` | `3,940` vs `3,820` | `0.97x` | `35,595` vs `35,939` | `1.01x` | `7.8` / `4.6` |
| `FrozenHashMap` (`HashMap`) | `65,536` | `6.43` `[6.41, 6.61]` vs `6.50` | `1.01x` | `151,296` vs `150,698` | `1.00x` | `625,338` vs `619,745` | `0.99x` | `38.6` / `10.5` |
| `FrozenOrderedMap` (`BTreeMap`) | `64` | `4.01` `[3.83, 4.17]` vs `5.93` | **`1.48x`** | `22.4` vs `70.3` | **`3.14x`** | `429.5` vs `608.8` | **`1.42x`** | `281.9` / `225.4` |
| `FrozenOrderedMap` (`BTreeMap`) | `4,096` | `15.46` `[14.94, 15.63]` vs `12.00` | `0.78x` | `1,410` vs `4,600` | **`3.26x`** | `37,962` vs `43,804` | **`1.15x`** | `12,934` / `9,449` |
| `FrozenOrderedMap` (`BTreeMap`) | `65,536` | `28.19` `[27.83, 28.58]` vs `15.82` | `0.56x` | `22,650` vs `71,671` | **`3.16x`** | `1,036,594` vs `1,142,708` | **`1.10x`** | `211,018` / `140,900` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `64` | `3.65` `[3.64, 3.71]` vs `5.68` | **`1.56x`** | `23.2` vs `74.5` | **`3.21x`** | `545.1` vs `1,371` | **`2.52x`** | `261.4` / `203.2` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `4,096` | `8.69` `[8.50, 8.99]` vs `11.09` | **`1.28x`** | `1,462` vs `5,235` | **`3.58x`** | `70,576` vs `315,727` | **`4.47x`** | `13,845` / `9,488` |
| `FrozenOrderedBag` (`BTreeMap<K,u64>`) | `65,536` | `16.63` `[16.34, 16.98]` vs `15.61` | `0.94x` | `23,175` vs `133,779` | **`5.77x`** | `1,703,667` vs `7,025,208` | **`4.12x`** | `218,953` / `144,805` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `64` | `6.28` `[6.20, 6.54]` vs `6.49` | `1.03x` | `48.2` vs `48.3` | `1.00x` | `891.1` vs `865.3` | `0.97x` | `7.0` / `4.9` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `4,096` | `6.42` `[6.23, 6.58]` vs `6.34` | `0.99x` | `3,583` vs `4,172` | `1.16x` | `65,956` vs `66,788` | `1.01x` | `11.5` / `5.5` |
| `FrozenHashBag` (`HashMap<K,u64>`) | `65,536` | `6.25` `[6.20, 6.32]` vs `6.26` | `1.00x` | `154,621` vs `156,618` | `1.01x` | `1,315,875` vs `1,359,490` | `1.03x` | `33.7` / `21.4` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `64` | `5.32` `[5.13, 5.67]` vs `7.43` | **`1.40x`** | `214.6` vs `240.2` | `1.12x` | `1,127` vs `2,938` | **`2.61x`** | `731.0` / `893.2` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `4,096` | `13.00` `[12.23, 13.71]` vs `12.59` | `0.97x` | `26,552` vs `28,668` | `1.08x` | `161,625` vs `574,901` | **`3.56x`** | `75,104` / `58,339` |
| `FrozenOrderedMultimap` (`BTreeMap<K,Vec>`) | `65,536` | `25.48` `[25.21, 25.70]` vs `17.16` | `0.67x` | `450,424` vs `557,818` | **`1.24x`** | `3,469,688` vs `13,391,625` | **`3.86x`** | `1,366,990` / `951,286` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `64` | `8.63` `[8.34, 8.89]` vs `8.17` | `0.95x` | `248.7` vs `236.4` | `0.95x` | `2,256` vs `2,736` | **`1.21x`** | `544.4` / `456.9` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `4,096` | `8.34` `[8.20, 8.49]` vs `7.81` | `0.94x` | `30,244` vs `28,934` | `0.96x` | `190,246` vs `186,003` | `0.98x` | `82,605` / `47,963` |
| `FrozenHashMultimap` (`HashMap<K,Vec>`) | `65,536` | `8.42` `[8.35, 8.53]` vs `8.08` | `0.96x` | `628,672` vs `617,016` | `0.98x` | `4,085,750` vs `3,051,854` | `0.75x` | `1,394,094` / `858,323` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `64` | `6.81` `[6.68, 6.90]` vs `5.98` | `0.88x` | `49.0` vs `71.3` | **`1.46x`** | `912.9` vs `1,252` | **`1.37x`** | `23.7` / `18.9` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `4,096` | `25.71` `[25.20, 26.42]` vs `11.92` | `0.46x` | `3,107` vs `4,602` | **`1.48x`** | `86,571` vs `98,721` | **`1.14x`** | `25.1` / `16.9` |
| `FrozenBimap` (dual `BTreeMap`, `/512`) | `65,536` | `61.82` `[61.23, 62.31]` vs `18.21` | `0.29x` | `52,832` vs `71,577` | **`1.35x`** | `2,314,250` vs `2,427,500` | **`1.05x`** | `25.2` / `16.9` |

Key takeaways from the normal collection suite:

- **Ordered contiguous families (`FrozenOrderedMap`, `FrozenOrderedBag`, `FrozenOrderedMultimap`, `FrozenBimap`):** Branchless zero-bounds-check slice narrowing (`ordered_search.rs`, skewed above `4,096`; see dated waiver and standalone `H-N3b` ablation in [decisions.md](design/decisions.md#ordered-slice-narrowing-skew-threshold-2026-12-10)) delivered paired `BAAB` gains of `3.858x` (`FrozenOrderedBag` `n=65,536` `hit_50`; skew alone `4.529x`) and `2.191x` (`FrozenOrderedMap` `n=65,536` `hit_50`; skew alone `2.251x`) while keeping full `iter` **`1.08x–5.77x`** faster than `BTreeMap`.
- **`FrozenBimap` (`H-N6`):** Structure-of-Arrays mutable storage plus compact `u32` `SortedIds` and tie-breaker-free planning turned `freeze` (`25.2 ns`, paired `BAAB` `1,053x`) and `thaw` (`16.9 ns`, paired `BAAB` `1,185x`) into O(1) zero-allocation ownership moves, while `build` beats dual `BTreeMap::collect` across all sizes (`1.05x–1.37x`).
- **`FrozenHashMultimap` (`H-N1` + `H-N2a`):** Packed 8-byte `FiberSpan` entries, direct 4-allocation cycle-swap construction (`1,037 -> 4` allocs at `N=1,024`, `-99.6%`), and inline `SmallFiber::{One,Two}` delivered paired `BAAB` `1.473x` `n=65,536` build (`n=64` now **`1.21x`** vs `std`) and brought lookup (`0.94x–0.96x`) and `iter` (`0.95x–0.98x`) close to `HashMap<K, Vec<V>>`.
- **`FrozenOrderedMultimap` (`H-N8-lite` + `H-N3c-multimap-addr`):** Eager streaming `Csr::into_fiber_iter()` + `SmallFiber` delivered paired `BAAB` `1.290x` `n=65,536` `thaw` (`-45.7%` allocs and `-22.4%` bytes), and strict-provenance `.addr()` rank recovery improved `n=4,096` `hit_0` lookup `1.309x` (`n=64` `hit_50` now **`1.40x`** vs `BTreeMap`).

## 2. Set Algebra, Adaptive Counterworkloads, and Concurrent Snapshots

Executed via `make bench BENCH_PKG=frost-collections BENCH=set_operations`
(`12` cases), `make bench BENCH_PKG=frost-stored BENCH=ordered_sets` (`129`
cases), `make bench BENCH_PKG=frost-stored BENCH=adaptive_maps` (`8` cases),
and `make bench BENCH_PKG=frost-concurrent BENCH=snapshots` (`8` cases) at
clean `fcf9e6e0`.

| Benchmark Case | Frost Median `[min, max]` | Control Median `[min, max]` | Control / Note | Ratio (`ctrl / frost`) |
| --- | ---: | ---: | --- | ---: |
| `ordered.128.frost_count` | `131.1 ns` `[128.7, 132.7]` | `297.6 ns` `[293.3, 316.0]` | `std::collections::BTreeSet` | **`2.27x`** |
| `ordered.4096.frost_count` | `3.89 us` `[3.84, 3.99]` | `9.45 us` `[9.21, 9.60]` | `std::collections::BTreeSet` | **`2.43x`** |
| `ordered.65536.frost_count` | `63.20 us` `[61.20, 64.57]` | `150.55 us` `[148.78, 151.54]` | `BTreeSet` (`set_operations` binary) | **`2.38x`** |
| `ordered.balanced_65536.frost_count` | `62.20 us` `[61.17, 63.69]` | `151.71 us` `[146.89, 153.58]` | `BTreeSet` (`ordered_sets` binary; oracle `21,846`) | **`2.44x`** |
| `hash.skew_65536_64.frost_count` | `365.8 ns` `[355.9, 370.8]` | `413.4 ns` `[407.1, 418.4]` | `std::collections::HashSet` | **`1.13x`** |
| `roaring.frost_count` | `657.0 ns` `[653.2, 677.4]` | `648.5 ns` `[641.2, 675.3]` | Native `roaring::RoaringBitmap` (`H-C8a` parity) | `0.99x` |
| `dense.frost_count` | `630.9 ns` `[612.4, 639.2]` | `631.8 ns` `[613.1, 639.6]` | Native `fixedbitset::FixedBitSet` | `1.00x` |
| `snapshot.guard_load.1_readers` | `6.64 ns/read` `[6.49, 6.67]` | `6.49 ns/read` `[6.48, 6.82]` | Raw `arc_swap::ArcSwap::load` (`frost-concurrent`) | `0.98x` |

Note on `ordered.65536` vs `ordered.balanced_65536`: Both binaries now agree
cleanly (`63.20 us` vs `150.55 us` = `2.38x` and `62.20 us` vs `151.71 us` =
`2.44x`), confirming that an earlier `844 us` / `13.30x` reading in a prior
capture was a transient `BTreeSet` control slowdown while Frost's own median
remained unchanged.

## 3. Typed Integer Sets (`integer_sets`)

Executed via `make bench BENCH_PKG=frost-integer BENCH=integer_sets` (`502`
timed cases). `H-C7` + `H-C7b-chunked-sink` added exact
`Chunked::from_sorted_exact`, popcount-first `Chunked::from_dense` (`-93.0%`
bytes), heap `boxed_words`, single-pass `LowSink`/`ScratchOrBitmap` container
merges (`19.91x` materialize / `44.62x` count on `u32.runs` and `1.974x`
recovery on `u32.factory_chunks`), and pre-trimmed NEON-friendly `Dense::binary`:

| Operation (`u32.cluster`) | `auto` (Frost) `[min, max]` | `sorted` | `roaring` | `chunked` | Speedup (`auto` vs `sorted` / `roaring`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `intersection_count` | `46.4 ns` `[45.4, 48.6]` | `10,297 ns` | `168.2 ns` | `167.6 ns` | **`222x`** / **`3.63x`** |
| `intersection_materialize` | `147.6 ns` `[142.8, 155.8]` | `19,107 ns` | `2,908 ns` | `2,669 ns` | **`129x`** / **`19.7x`** |
| `union_materialize` | `176.7 ns` `[172.5, 183.0]` | `44,148 ns` | `1,381 ns` | `1,194 ns` | **`250x`** / **`7.82x`** |
| `difference_materialize` | `145.0 ns` `[136.3, 148.2]` | `26,054 ns` | `1,429 ns` | `1,188 ns` | **`180x`** / **`9.86x`** |

## 4. Interval Indexes and Regions (`interval_indexes`)

Executed via `make bench BENCH_PKG=frost-interval BENCH=interval_indexes BENCH_SCALING=1`:
**`284` warm timed cases** (including `contained_in`/`containing` guardrails
and opt-in scaling sweeps; `14` `cold_get` cases skipped on macOS due to
`unknown_llc`):

| Case | Frost Median `[min, max]` | Control Median `[min, max]` | Control | Same-Run Ratio (`ctrl / frost`) | Paired `BAAB` Gain |
| --- | ---: | ---: | --- | ---: | ---: |
| `interval_idx.disjoint.4b.n16384.hit_50.contains` | `17.87 us` `[16.71, 18.51]` | `41.93 us` `[41.00, 42.74]` | `BTreeMap` interval set | **`2.35x`** | unchanged |
| `interval_idx.disjoint.4b.n16384.hit_50.get` | `37.76 us` `[35.63, 40.78]` | `42.55 us` `[40.69, 50.91]` | `BTreeMap` interval map | **`1.13x`** | unchanged |
| `interval_idx.disjoint.4b.n262144.interval_map.build` | `15.62 ms` `[13.24, 16.04]` | `8.07 ms` `[7.92, 8.29]` | `BTreeMap` interval map | `0.52x` | **`1.537x`** (`H-N7b`) |
| `interval_idx.payload.256b.n262144.hit_50.get` | `71.74 us` `[69.58, 83.88]` | `90.43 us` `[79.82, 100.49]` | `BTreeMap` (`256 B` payload) | `1.26x` | unchanged |
| `interval_idx.region.cyclic_n64.contains` | `3.61 us` `[3.56, 3.76]` | `9.07 us` `[8.60, 9.63]` | `BTreeSet` cyclic control | **`2.52x`** | unchanged |
| `interval_idx.tree.4b.n16384.hit_50.stab` | `81.06 us` `[73.10, 90.44]` | `79.85 us` `[78.21, 82.17]` | Sorted spans control | `0.99x` | **`2.097x`** (`H-N5a`) |
| `interval_idx.tree.4b.n16384.overlapping` | `6.52 us` `[6.47, 6.58]` | `3.20 us` `[3.18, 3.30]` | Sorted spans control | `0.49x` | **`1.40x`** (`H-N5a`) |
| `interval_idx.tree.4b.n16384.contained_in` | `6.01 us` `[5.75, 6.17]` | `2.61 us` `[2.57, 2.66]` | Sorted spans control | `0.43x` | **`2.00x`** (`H-N5a`) |
| `interval_idx.tree.4b.n16384.containing` | `5.60 us` `[5.53, 5.70]` | `2.74 us` `[2.68, 2.84]` | Sorted spans control | `0.49x` | **`2.02x`** (`H-N5a`) |
| `interval_idx.tree.4b.n262144.build` | `30.10 ms` `[28.69, 30.63]` | `8.65 ms` `[7.96, 9.77]` | Sorted spans control | `0.29x` | **`2.12x`** (`H-N5a`) |

## 5. Exotic Frozen Structures

Executed via `make bench` on `exotic_prefix` (`66` timed), `exotic_lpm` (`163`
warm timed), `exotic_mphf` (`229` warm timed with `BENCH_SCALING=1`),
`exotic_filters` (`252` timed with `BENCH_SCALING=1`), and `exotic_elias_fano`
(`155` timed with `BENCH_SCALING=1`, including `clustered`) at clean `fcf9e6e0`:

| Target & Workload | Frost Median `[min, max]` | Control Median `[min, max]` | Control | Same-Run Ratio (`ctrl / frost`) | Paired `BAAB` Gain |
| --- | ---: | ---: | --- | ---: | ---: |
| `exotic_prefix`: `urn.n16384.longest_prefix` | `17.34 us` `[16.84, 18.50]` | `2,090.19 us` `[2,024.60, 2,102.62]` | `BTreeSet` | **`120.5x`** | unchanged |
| `exotic_prefix`: `urn.n16384.prefix_count` | `11.11 us` `[10.86, 11.54]` | `380.54 us` `[373.45, 391.50]` | `BTreeSet` | **`34.3x`** | unchanged |
| `exotic_prefix`: `urn.n16384.hit_50.contains` | `38.22 us` `[35.60, 39.49]` | `78.54 us` `[76.35, 81.89]` | `BTreeSet` | **`2.05x`** | unchanged |
| `exotic_lpm`: `ipv4_bgp.4b.n10000.patricia.get` | `177.35 us` `[163.45, 184.04]` | `384.24 us` `[372.24, 392.86]` | `std_hash_by_len` | **`2.17x`** | unchanged |
| `exotic_lpm`: `ipv4_nested.4b.n16384.patricia.build` | `296.66 us` `[292.98, 302.32]` | `434.07 us` `[428.60, 445.61]` | `std_hash_by_len` | **`1.46x`** | unchanged |
| `exotic_lpm`: `ipv4_nested.4b.n262144.patricia.build` | `5.10 ms` `[4.97, 5.36]` | `7.15 ms` `[7.05, 7.43]` | `std_hash_by_len` | **`1.40x`** | unchanged |
| `exotic_mphf`: `random_u64.64b.n16384.hit_100` (`mphf_map` / `static_func`) | `15.32 us` `[15.06, 16.00]` / `14.49 us` `[14.28, 14.63]` | `7.73 us` `[7.59, 7.91]` | `HashMap` (compact MPHF vs hash table) | `0.50x` / `0.53x` | **`1.499x`** (`H-C1a`; `get_batch`: **`2.385x`**) |
| `exotic_mphf`: `random_u64.4b.n16384.mphf_map.build` | `2.86 ms` `[2.84, 2.89]` | `148.30 us` `[146.50, 158.34]` | `HashMap` | `0.05x` | **`1.154x`** (`H-C6a`) |
| `exotic_filters`: `random_u64.n262144.hit_0` (`fuse8` / `xor8` / `bloom_b10`) | `8.12 us` / `7.84 us` / `12.26 us` | `7.66 us` (`std_hash_set`), `8.45 us` (`prefiltered`) | Warm-cache `HashSet` | `0.94x` / `0.98x` / `0.62x` (`prefiltered`: `0.91x`) | **`1.749x` / `1.874x` / `2.172x`** (`H-C2`/`H-C3`) |
| `exotic_filters`: `random_u64.n262144.fuse8.build` | `10.61 ms` `[10.16, 10.89]` | `2.59 ms` `[2.50, 2.80]` | `HashSet` | `0.24x` | **`1.520x`** (`H-C6b`) |
| `exotic_elias_fano`: `gap16.contains` / `select` | `29.41 us` `[27.05, 33.57]` / `14.16 us` `[13.61, 14.61]` | `8.56 us` / `1.24 us` (`sorted_vec`); `34.82 us` (`BTreeSet`) | `BTreeSet` (`contains`: **`1.18x`**) / `sorted_vec` (`0.29x` / `0.09x`) | **`1.18x`** vs `BTreeSet` (`<= 6.8 bpk`) | **`2.642x` / `2.139x`** (`H-C4` × `H-C5` `KEEP` rows) |
| `exotic_elias_fano`: `gap16.next_geq` / `prev_leq` | `35.05 us` / `36.85 us` | `34.22 us` / `33.94 us` | `BTreeSet` | `0.98x` / `0.92x` | **`3.290x` / `3.973x`** (`H-C4` × `H-C5`) |
| `exotic_elias_fano`: `clustered.contains` | `50.79 us` `[47.70, 55.03]` | `35.18 us` `[33.36, 40.04]` | `BTreeSet` | `0.69x` | new guardrail |

Honest exotic performance note: `H-C1a`–`H-C6b` delivered paired `BAAB`
speedups of `1.15x–3.97x` across MPHF, Bloom/peeling filters, and Elias-Fano
while retaining strict memory bounds verified in debug and release by
`make bench-footprint` (`FrozenEliasFanoSet <= 6.8 bpk` on `gap16`,
`<= 4.85 bpk` on `seam`, `<= 3.85 + l` bpk on `clustered` with `l = 25` ->
`28.85 bpk`, `MphfIndex <= 4.5 / 3.8 bpk`, and `FrozenBinaryFuse8/Xor8`
fingerprint ceilings). Compact bit-level structures still trade build time and
warm-RAM latency against uncompressed `Vec`/`HashMap` tables when datasets
already fit in L2/SLC cache.

## 6. Paired Standard-Library SOTA Comparisons (`make bench-sota AB_ROUNDS=3`)

Same-executable, answer-verified, alternating `Frost / Control / Control / Frost`
paired rounds (`3` rounds = `6` samples per arm, median `ns/op` with `[min, max]`
across all `6` samples; archived with source binding at `fcf9e6e0` in
[`verification/benchmarks/perf-wave/sota-comparisons.csv`](../verification/benchmarks/perf-wave/sota-comparisons.csv)).
Cold-cache eviction arms are skipped honestly on macOS (`unknown_llc`).

| Case (warm) | Frost Engine | Control | Frost (`ns/op`, `[min, max]`) | Control (`ns/op`, `[min, max]`) | Same-Executable Ratio (`ctrl / frost`) |
| --- | --- | --- | ---: | ---: | ---: |
| `lpm_map.warm` (`2,048` IPv4 BGP 10k) | `FrozenLpmMap` | `BTreeMap` prefix-len scan | `93.86` `[91.35, 100.00]` | `535.54` `[523.32, 551.17]` | **`5.71x`** |
| `prefix_set.warm` (`1,024` URN 8k) | `FrozenPrefixSet` | `BTreeSet` | `71.13` `[68.56, 73.08]` | `138.96` `[132.49, 153.24]` | **`1.95x`** |
| `int_set.warm` (`1,024` random 1k) | `FrozenIntSet` | `HashSet<u64>` | `5.82` `[5.78, 5.94]` | `7.32` `[7.24, 7.57]` | **`1.26x`** |
| `mphf_map.warm` (`1,024` random 1k) | `FrozenMphfMap` | `HashMap<u64, usize>` | `13.59` `[13.51, 13.67]` | `5.82` `[5.70, 6.31]` | `0.43x` |
| `elias_fano_set.warm` (`1,024` gap16) | `FrozenEliasFanoSet` | sorted `Vec::binary_search` | `27.51` `[24.74, 35.03]` | `7.93` `[7.89, 7.97]` | `0.29x` |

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
(schema `frost-perf-wave-manifest/v1`, clean commit `fcf9e6e0`,
`source_dirty: false`). Each native CSV has an allowlisted companion
`.provenance.json` (`frost-bench-provenance/v1`, zero timestamps, zero raw
`RUSTFLAGS`, zero host paths) indexed with its SHA-256 in `manifest.json`.
Ledger rows `1`–`39` predate per-pair JSON receipt archiving (their summary
metrics and explicit guardrail dispositions are recorded in
`results-ledger.tsv`); rows `40`–`44` and the three A/A calibration runs carry
archived JSON receipts under `baab/` with arm revisions, variant notes, and
per-pair control/guardrail deltas. The pre-optimization Wave W1 receipts remain
archived unchanged under
[`verification/benchmarks/w1-baseline/`](../verification/benchmarks/w1-baseline/manifest.json).

| Artifact | Scope / Provenance | Rows / Cases | SHA-256 |
| --- | --- | ---: | --- |
| [`native/frost-stored.hashed_collections.csv`](../verification/benchmarks/perf-wave/native/frost-stored.hashed_collections.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `186` | `1d1056a06bddfd59373301b0bfc429576357aed65fb301caf83091c9704375e5` |
| [`native/frost-stored.bags_multimaps_bimaps.csv`](../verification/benchmarks/perf-wave/native/frost-stored.bags_multimaps_bimaps.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `260` | `15dc04cf49ad9af9f58e03cafd0728fed27e390919b864f52981ecb5d8e39a58` |
| [`native/frost-stored.ordered_sets.csv`](../verification/benchmarks/perf-wave/native/frost-stored.ordered_sets.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `129` | `b8d1bdf5dc53b654545be6769280efbaeecf96870f52caf42131402242c0879b` |
| [`native/frost-stored.adaptive_maps.csv`](../verification/benchmarks/perf-wave/native/frost-stored.adaptive_maps.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `8` | `7b9b242cdd34952244d515cd600ba34bacdc353ad268fe562bb08597b4e5017d` |
| [`native/frost-collections.set_operations.csv`](../verification/benchmarks/perf-wave/native/frost-collections.set_operations.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `12` | `39e303be6282aa59e7961c72ce4f1c94ea37b15f29a48e721edc74d40562f95f` |
| [`native/frost-concurrent.snapshots.csv`](../verification/benchmarks/perf-wave/native/frost-concurrent.snapshots.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `8` | `0d78a86d28ba6b4f1ba0f6092843be5342d2ce8d2393cf9fd8728613b701c07f` |
| [`native/frost-filter.exotic_filters.csv`](../verification/benchmarks/perf-wave/native/frost-filter.exotic_filters.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `252` | `d1e0b670edf90afaf09721dfaa03f65c465c880f76c18e82a8a6ea0777a20613` |
| [`native/frost-mphf.exotic_mphf.csv`](../verification/benchmarks/perf-wave/native/frost-mphf.exotic_mphf.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `229` | `43d8ce6b72bf36ef23a4ad096f12c0ef92bc0eee7a2e345213f76c4ea1c9f51f` |
| [`native/frost-trie.exotic_prefix.csv`](../verification/benchmarks/perf-wave/native/frost-trie.exotic_prefix.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `66` | `39cd3805669dfad4b36c32d41c5fd7e387a82eff1b7ba576acd6e9f9c23ef4d1` |
| [`native/frost-integer.exotic_elias_fano.csv`](../verification/benchmarks/perf-wave/native/frost-integer.exotic_elias_fano.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `155` | `f4d0a92c1bc5e69ca39be4262120c8042ff3f64ac423e86613eac7037fae085b` |
| [`native/frost-integer.integer_sets.csv`](../verification/benchmarks/perf-wave/native/frost-integer.integer_sets.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `502` | `fda41db9efc9d41ae2d9ac6c5edac29465a7edb52bfc98a2d5153f9492eeb7de` |
| [`native/frost-interval.interval_indexes.csv`](../verification/benchmarks/perf-wave/native/frost-interval.interval_indexes.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `284` | `96fc8af3d3011c3c25831164eede26e64a513d879e4f83ed9eaa58606ec48073` |
| [`native/frost-interval.exotic_lpm.csv`](../verification/benchmarks/perf-wave/native/frost-interval.exotic_lpm.csv) | `fcf9e6e0` (`dirty=false`, `.provenance.json`) | `163` | `b1ff0ba04c773d8493b39f15e2209e7eea92717761ed02d7792d049c9e1a4a9d` |
| [`sota-comparisons.csv`](../verification/benchmarks/perf-wave/sota-comparisons.csv) | `make bench-sota AB_ROUNDS=3` (`fcf9e6e0`) | `60` samples (`5` skips) | `f768e897509e90049bb14a5f13a4fec42032897903eb27f00c032dff7bf5b727` |
| [`alloc/allocation_accounting.json`](../verification/benchmarks/perf-wave/alloc/allocation_accounting.json) | `stats_alloc` (`--release`, `fcf9e6e0`) | `43` cases | `5ada6c0f26905844a128e9f05538c1888b9b57aa73bc90339ee65e7064c72757` |
| [`alloc/exotic_alloc_accounting.json`](../verification/benchmarks/perf-wave/alloc/exotic_alloc_accounting.json) | `stats_alloc` (`--release`, clean `2c4918cb`, `dirty=false`; library source unchanged from `fcf9e6e0`, 21st retry-reuse case added at `4680f5ec` and captured cleanly at `2c4918cb`) | `21` cases | `b59bfc09a1bf39f031dd2097ab0e514449b3dd6b3df93b055c60bb3234cd4491` |
| [`alloc-baseline/iter0-allocation_accounting.json`](../verification/benchmarks/perf-wave/alloc-baseline/iter0-allocation_accounting.json) | Iteration-0 `stats_alloc` (`6aa498c8`) | `39` cases | `54500630ccfb7c77d3f41144c2e77d6eefe5245fd4c15aea6fb5453c31c1e16c` |
| [`alloc-baseline/iter0-exotic_alloc_accounting.json`](../verification/benchmarks/perf-wave/alloc-baseline/iter0-exotic_alloc_accounting.json) | Iteration-0 `stats_alloc` (`6aa498c8`) | `20` cases | `e1b94e26489a822e93fec6e5fac7dbd4bb03145a671d1e2dc49012f153463caf` |
| [`baab/`](../verification/benchmarks/perf-wave/manifest.json) | `3` A/A + `5` paired `BAAB` JSON receipts (`rustc`, per-arm patch flags, per-pair primary medians, binary SHA-256s, verified A/A or explicit manual derivations) | `8` files | Indexed in `manifest.json` |
| [`results-ledger.tsv`](../verification/benchmarks/perf-wave/results-ledger.tsv) | Normalized paired `BAAB` ledger (`KEEP` + `REVERT`, receipt-linked rows `40`–`44`) | `44` rows | `3ed199267f132c848b452cb4d556bcc1794322b5fbc1684dc7bc17cf1baa5926` |

## Wave W2 Benchmarks (Views, Bag-Multimaps, Map Algebra, Persistent Sets, Computed Sets, and Opt-In Backends)

Wave W2 adds `7` new curated native benchmark targets (`445` cases, bringing the
workspace inventory to `28` targets / `6,260` cases plus `1` isolated Criterion
pilot target = `29` / `6,261`). All `7` targets were captured serially under
`scripts/bench-lock.sh` (`make bench BENCH_PKG=<pkg> BENCH=<target>`) on the
reference host (`aarch64-apple-darwin`, `Apple M2 Pro`, `rustc 1.99.1`, Cargo
`--profile bench`, uninstrumented, answer-checked; single-host unarchived serial
captures, distinct from the archived W1 and performance-wave receipts under
`verification/benchmarks/`). Provenance by revision:

- Base 7-target serial capture: source revision `47618c97` (`bag_multimaps`,
  `map_algebra`, `computed_sets`, `persistent_int_set`, `integer_expr`,
  non-`into_union` `set_views` rows, and `w2_backends` hasher rows).
- Refreshed serial captures on source revision `55676280` (identical benchmark
  and library kernels on `HEAD`) for the two kernels modified after `47618c97`:
  - `set_views` `into_union` (`BENCH_FILTER=into_union`,
    `run-20261211T061702Z.CLBqFPKi`, post disjoint-range fast-path).
  - `w2_backends` `persistent_*` (`BENCH_FILTER=persistent_`,
    `run-20261211T061712Z.8AzZgq2k`, post `insert_mut` and full `BTreeMap`
    oracle verification).

Both gains and slower paths / structural trade-offs are reported below.

| Target (`crate`, rows) | Highlight / Representative Case (`Apple M2 Pro`, median) | Control / Baseline | Ratio & Trade-off Notes |
| --- | --- | --- | --- |
| `set_views` (`frost-stored`, `46`) | `n4096` consuming `into_union` `12.60 us` (`55676280`), `into_intersection` `5.12 us`, `into_difference` `5.07 us`, `into_sym_diff` `12.74 us` (`47618c97`) | `BTreeSet` consuming op (precloned inputs) `153.61 us` (`55676280`) / `121.47 us` / `124.29 us` / `203.20 us` (`47618c97`) | **`12.2x`–`24.5x`** faster zero-`Clone` consuming algebra (both arms clone during untimed setup; overlapping `n4096` union does not trigger the disjoint-range fast path). Trade-off: backend-agnostic `SetView` (`30.19 us`–`63.07 us`) and arena `PreparedSetExpr` (`58.43 us`–`115.84 us`) trail sorted `BTreeSet` merge iterators (`8.74 us`–`14.47 us`). |
| `bag_multimaps` (`frost-stored`, `96`) | `n4096` `FrozenOrderedBagMultimap` `build` `914.6 us`, `iter` `10.88 us`, `sum` `92.94 us`, `compose` `821.6 us`; `FrozenHashBagMultimap` `hit_50` `2.08 us`, `hit_100` `2.58 us`, `iter` `17.44 us`, `compose` `1.02 ms` (`47618c97`) | Nested `BTreeMap`/`HashMap` (`1.52 ms` / `34.76 us` / `309.91 us` / `916.3 us`; `3.36 us` / `5.18 us` / `34.70 us` / `1.67 ms`) | Ordered **`1.67x`** build, **`3.19x`** iter, **`3.33x`** sum; hash **`1.62x`–`2.01x`** lookup, **`1.99x`** iter, **`1.63x`** compose. Trade-offs: ordered `hit_50` (`5.03 us` vs `3.15 us`) and hash `build` (`2.59 ms` vs `1.23 ms`, sorted fiber normalization) are slower than nested `std` maps. |
| `map_algebra` (`frost-stored`, `48`) | `n4096` `FrozenOrderedMap` `union_with` `11.51 us`, `align_with` `7.92 us`, `inner_join` `5.44 us`, `left_join` `8.90 us`, `full_join` `13.06 us`; lazy `MapView` `view_inner_join` `31.78 us`, `view_full_join` `64.30 us` (`47618c97`) | `BTreeMap` `181.79 us` / `405.83 us` / `86.92 us` / `97.91 us` / `493.89 us`; `std` view `68.56 us` / `157.60 us` | **`11.0x`–`51.2x`** faster materialized ordered map algebra and **`2.16x`–`2.45x`** faster lazy `MapView` joins. Trade-off: `FrozenHashMap` materialized algebra (`union_with` `173.78 us` vs `63.14 us`, `align_with` `179.33 us` vs `151.40 us`, `full_join` `204.79 us` vs `186.77 us`) pays frozen rebuild overhead relative to mutating `HashMap` in place. |
| `computed_sets` (`frost-stored`, `44`) | `n4096` `DeltaOverlay::apply_batch` `449.7 ns`; `KnownSetView` `disjoint_inter_count` & `subset_diff_count` `0.7 ns`; `REWRITE-*` `plan.rewrite_chain_contains` `2.50 us` (`47618c97`) | `frozen_clone` `apply_batch` `25.13 us` (`BTreeSet` `6.11 us`); `SetView` `31.32 us` / `15.90 us`; unopt `20.98 us` (`BTreeSet` `7.31 us`) | **`55.9x`** faster delta batching vs frozen clone (**`13.6x`** vs `BTreeSet`), **`0.7 ns`** O(1) fact short-circuits, **`8.40x`** faster rewritten plans vs unoptimized (**`2.93x`** vs `BTreeSet`). Trade-offs: uncompacted `DeltaOverlay` lookup (`3.68 us`, stacked `4.75 us`) and merge-join iteration (`12.77 us`) trail flat `FrozenOrderedSet` (`2.37 us`, `312.7 ns`) until compacted. |
| `persistent_int_set` (`frost-integer`, `59`) | `c1024` `clone` `4.1 ns`, `point_insert` `401.1 ns`, `point_remove` `389.2 ns`, `history_v32` `15.04 us`; `c256` `union_disjoint` `162.5 ns` (`47618c97`) | `FrozenIntSet` chunked `4.6 ns` / `4.90 us` / `4.86 us` / `162.20 us` / `2.41 us`; `BTreeSet` `54.49 us` / `54.33 us` / `54.61 us` / `1.86 ms` / `69.91 us` | O(1) root clone, **`12.2x`–`12.5x`** faster copy-on-write point updates and **`10.8x`** faster 32-version history vs `FrozenIntSet` (**`124x`–`140x`** vs `BTreeSet`), and **`14.8x`** faster disjoint union (`430x` vs `BTreeSet`). Trade-offs: at `c256`, `lookup.hit_50` (`15.38 us` vs `10.94 us` `FrozenIntSet`), `intersection_overlap` (`6.24 us` vs `3.78 us`), and initial `build` (`14.08 us` vs `8.00 us` `BTreeSet`) pay persistent directory traversal cost. |
| `integer_expr` (`frost-integer`, `78`) | `n65536` `skewed_and` `count_wide` `986.9 ns`, `window_take20` `518.7 ns`; `clustered_mixed` `range_window` `2.63 us`; `sparse_leapfrog` `count_wide` `245.65 us`, `window_take20` `1.01 us` (`47618c97`) | Eager `FrozenIntSet` `737.29 us` / `718.96 us` / `184.59 us` / `1.13 ms` / `1.22 ms` (`BTreeSet` `857.82 us` / `677.8 ns` / `174.75 us` / `1.19 ms` / `1.52 us`) | **`747x`** faster skewed intersection count, **`1,386x`** faster skewed top-20 window, **`70.2x`** faster clustered range window, and **`1,208x`** faster sparse leapfrog top-20 vs eager materialization. Trade-off: full dense materialization (`dense_three_way` `materialize` `164.50 us` vs `1.56 us` eager wordwise bitmap ops) and full `clustered_mixed` `count_wide` (`99.12 us` vs `27.85 us` eager) remain faster eagerly. |
| `w2_backends` (`frost-adapters`, `74`) | `n4096` (`256`-query batch, `128` hits at `hit_50`) `HashMap` `hit_50` (`47618c97`): `foldhash` `397.6 ns`, `rapidhash` `459.2 ns`, `hashbrown`+`foldhash` `400.8 ns`; `build` `16.59 us` / `17.10 us`; persistent (`55676280`): `RpdsOrdMap` `hit_50` `3.27 us`, `snapshot_insert` (`insert_mut`) `263.7 ns`; `RpdsHashMap` `hit_50`: `1.49 us` (`rapidhash`) / `2.89 us` (`RandomState`), `snapshot_insert` (`insert_mut`) `247.6 ns` (`rapidhash`) / `250.3 ns` (`RandomState`) | `std` `RandomState` `hit_50` `1,645.5 ns`, `build` `36.22 us` (`47618c97`); persistent (`55676280`): `ImblOrdMap` `hit_50` `10.08 us` (`snapshot_insert` `245.1 ns`); `BTreeMap` `hit_50` `3.32 us` (`snapshot_insert` `7.19 us`); matched-hasher `ImblMap` `hit_50`: `895.4 ns` (`rapidhash`) / `2.37 us` (`RandomState`), `snapshot_insert` `244.8 ns` (`rapidhash`) / `296.5 ns` (`RandomState`) | Opt-in hashers deliver **`3.58x`–`4.14x`** faster `HashMap` lookups (`3.71x`–`4.30x` on `HashSet`) and **`2.12x`–`2.18x`** faster builds (single-host serial capture; paired two-host BAAB receipts remain pending per `verification/backend-features.json`). MIT `rpds-1` beats `imbl-7` on ordered lookups (**`3.08x`**), beats `BTreeMap` `snapshot_insert` (**`27.3x`**), and beats `imbl-7` on `RandomState` hashed `snapshot_insert` (**`1.18x`**). Trade-offs: with matched hashers, `imbl-7` (MPL-2.0) is faster on hashed `hit_50` (`1.66x` with `rapidhash`, `1.22x` with `RandomState`), slightly faster on ordered `snapshot_insert` (`245.1 ns` vs `263.7 ns`), and slightly faster on `rapidhash` hashed `snapshot_insert` (`244.8 ns` vs `247.6 ns`). |

## 9. Reproduction and Measurement Limits

```sh
make bench-list                                      # Verify 28/28 workspace targets & list 6,260 cases
make bench BENCH_PKG=frost-stored BENCH=hashed_collections                  # Run full normal hash/ordered map suite
make bench BENCH_PKG=frost-stored BENCH=bags_multimaps_bimaps               # Run full bag/multimap/bimap suite
make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_TAGS='family=ordered_map;role=frost'
make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_SCALING=1  # Include opt-in multi-size scaling sweep
make bench-quick                                     # Non-publishable 7-target smoke roster (~10s)
make bench-viz                                       # Regenerate deterministic SVGs and offline HTML dashboard
make bench-sota AB_ROUNDS=3                          # Paired standard-library SOTA comparisons
make bench-criterion                                 # Isolated Criterion 0.5.1 vs native 3-build / 5-paired pilot
make bench-footprint                                 # Deterministic debug + release memory-bound checks
make zero-alloc                                      # Debug + release zero-alloc, roster & CLI checks
```

Limits of these measurements:

- **Single host, warm cache, unpinned:** All numbers come from one `Apple M2 Pro`
  (`aarch64-apple-darwin`) checkout without CPU affinity pinning. They do not
  establish `x86_64-unknown-linux-gnu` performance (see the dated cross-host
  waiver for `H-N3b` `SKEW_THRESHOLD = 4_096` in
  [decisions.md](design/decisions.md#ordered-slice-narrowing-skew-threshold-2026-12-10))
  or cold-cache LLC-evicted crossover thresholds (`G5-p3-cal` remains
  `[spike-required]` on Linux with verified `>= 2x` LLC eviction).
- **Quick smoke is non-publishable:** `make bench-quick` (`FROST_BENCH_QUICK=1`)
  reduces calibration windows, runs only `n = 64` for normal families, emits an
  in-band `# frost-bench mode=quick publishable=false` CSV header line, and
  records `publishable: false` in `host.json`; quick rows are rejected by
  `scripts/bench-visualize.py` and never used in this report.
- **Hash-layout variance:** Even with fixed input seeds and cloned `RandomState`
  within each pair, hash layouts vary across processes; rerun multiple paired
  rounds when evaluating small hash-family deltas.
