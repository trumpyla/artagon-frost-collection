# Mixed Chunked/Dense intersection counts

This experiment measures `FrozenIntSet::intersection_len` with one Chunked
operand and one Dense operand. The baseline, `3313025926d9bc78e429e130e53ab28e4f94aeb6`,
converts the Dense window into temporary chunk containers. The candidate
borrows the overlapping dense words. The output is one count. Each input
arrangement is checked in both orders against `BTreeSet::intersection`.

The [samples](samples.csv) contain one row per timing observation.
The [driver patch](harness.patch) adapts the existing paired harness to retain
the five samples from each calibrated batch and vary which revision goes first.
Input construction and validation occur before timing. Baseline conversions
and temporary destruction occur inside the timed operation.

The host was an Apple M2 Pro MacBook Pro with 12 cores, running macOS 27.2
on arm64. The process used the default scheduler affinity. Both integer
implementations used Rust 1.99.1 (`58cf8f9c3`), `opt-level=3`,
`codegen-units=1`, thin LTO at link time, and the same core and Roaring
0.12.0 dependencies. The available Cargo registry lacked Roaring. The
measurement build used the pinned compiler directly and linked the benchmark
directory's existing release Roaring object on both sides.

## Results

The final run on 2026-11-29 used four rounds per case, each with five timed
batches per revision. Revision order alternated old/new, new/old, old/new,
new/old. The table shows the median of 20 observations per revision in ns per
call. C/D assigns Chunked to the first input dataset and Dense to the second.
D/C assigns the opposite representations to those datasets.

| Workload | C/D baseline | C/D candidate | D/C baseline | D/C candidate |
| --- | ---: | ---: | ---: | ---: |
| u32.cluster | 364.7 | 45.3 | 371.6 | 46.2 |
| u32.runs | 8,185.9 | 2,038.6 | 8,247.1 | 2,077.9 |
| u32.skew | 786.1 | 125.0 | 371.8 | 38.7 |
| u64.large_base | 371.4 | 46.0 | 369.4 | 46.2 |
| i64.across_zero | 13,605.8 | 4,596.2 | 15,471.5 | 3,005.2 |

All ten medians fell by factors of 2.96 to 9.60. For u32.runs the C/D
ranges were 7,897.1–8,381.3 ns and 1,943.8–2,138.1 ns. The D/C ranges
were 7,757.6–8,390.1 ns and 1,992.5–2,132.8 ns. The i64 C/D candidate
included one 15,959.3 ns sample, slower than its baseline median. For
the 15 unchanged Dense/Dense controls, baseline/candidate median ratios
ranged from 0.979 to 1.013. The 1,800 raw observations also include empty
inputs, separated bounds, absent chunks, maximum codes and overlapping
inputs with zero common members.

The [first attempt](first-attempt.csv.gz) scanned Array members against dense
words. With 4,096 lows in an Array and just two dense bits spanning the chunk,
its median rose from 730 ns to 2,283 ns. Sixteen bits also regressed. The
revised kernel uses the existing comparison-work estimate within each
overlap. For a sparse dense word slice it scans the words and searches the
sorted lows for each set bit. With 2, 16, 96, and 512 dense bits, its C/D
medians were respectively 480, 696, 1,084, and 2,445 ns. The corresponding
baseline medians were 727, 1,178, 2,887, and 5,297 ns.

These results cover one arm64 host, one compiler, and the specified input
shapes. Allocation removal follows from inspecting the kernel. The timing
run collected elapsed time only.

## Reproduction

From the repository root, use a fresh directory to run the measurement
driver with the existing Make target. Cargo requires the locked dependencies.
The patch retains the existing dataset and timed operation, adds independent
count assertions and counterworkloads, and prints the raw samples. Run with
a quiet host and an unset `CARGO_TARGET_DIR`.

```sh
baseline=3313025926d9bc78e429e130e53ab28e4f94aeb6
mkdir -p target
work=$(mktemp -d "$PWD/target/mixed-count-replay.XXXXXX")
harness="$work/verification/integer-optimizations/ab-harness"
git archive "$baseline" Cargo.toml Cargo.lock rust-toolchain.toml crates \
  verification/integer-optimizations/ab-harness | tar -x -C "$work"
cp crates/frost-collections-integer/src/integer/chunked.rs \
  crates/frost-collections-integer/src/integer/storage.rs \
  "$work/crates/frost-collections-integer/src/integer/"
patch -d "$harness" -p1 <verification/integer-optimizations/mixed-count/harness.patch
make -s integer-ab AB_HARNESS_DIR="$harness" AB_BASELINE="$baseline" AB_ROUNDS=4 \
  >"$work/samples.csv"
```

The measured fallback compiled the core crate once and the integer crate
twice. It compiled the patched driver against those two integer builds.
All used `--edition=2024 -Copt-level=3 -Ccodegen-units=1 -Cembed-bitcode=yes`,
the `std`, `alloc` and `int-set` cfgs, and no ambient RUSTFLAGS. The
executable used `-Clto=thin` and argument `4` with AB_FILTER unset.

| Input or artifact | SHA-256 |
| --- | --- |
| A/B harness lockfile | `c882d3e87a8e70c75edd47a4e75b167e866935d54324b21743d6694ffea45e30` |
| Shared release Roaring object | `2773991179169af790d91dc1a3e68daadd36b2bfa9f6baee7599ab042c26dfd5` |
| Measured chunked.rs | `d5022515dcf6da25fba9e31aa871f3d5626d7a16b480cd93b68fb81038b438cb` |
| Measured storage.rs | `ae73bfe3f9f058db27300ed45570d0c23bd96aaa998ae9d23c3cbff66e2901c7` |
| Driver patch | `ea05e55293cb5f1b97bc35f0634bab2d1ee4f5067e6a6839e126fba34c747704` |
| Measured executable | `6bce08bb95d3a16406019469ed388b1d1c281cbeed4f948bed10394d886f50f0` |
| Final samples.csv | `c1f646e85388d1fd90a78f05f433e89a8541b2e20b20e5499ef0471ea0d9c5c4` |

The delivered chunked.rs adds Markdown code delimiters to one rustdoc comment
after measurement.

After the registry dependencies became available, the patched driver also
built through Cargo with its committed lockfile in release mode. The live
workspace passed `make integers` with `CARGO_NET_OFFLINE=true` and an empty
`RUSTC_WRAPPER`. This gate exercised integer suites in debug and release, the
concurrent integer tests, and the downstream codec crate.

The full four-round replay through the locked Cargo harness produced
1,800 timing observations across 45 cases. For the five workloads in the
results table, the baseline median divided by the candidate median ranged
from 2.96 to 9.61 across both mixed representations. Each median uses
20 observations. The replay includes the Dense/Dense controls and boundary
cases. See the [raw Cargo replay samples](cargo-replay.csv.gz).
