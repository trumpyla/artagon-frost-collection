---
id: FROST-DOC-MAINTAINER-BENCHMARKS
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-10
---

# Benchmarking Frost

Benchmarks are optimized executables with calibrated batches and retained raw
samples. They assert observable answers before timing. They are evidence for
the stated inputs on the measured host, not pass/fail correctness gates. See
[Frost Benchmarks](../benchmarks.md) for the live measured Wave W1 report.

```sh
make bench-list
make bench BENCH_PKG=frost-stored BENCH=hashed_collections
make bench BENCH_PKG=frost-stored BENCH=bags_multimaps_bimaps
make bench BENCH_PKG=frost-stored BENCH=ordered_sets
make bench BENCH_PKG=frost-stored BENCH=adaptive_maps
make bench BENCH_PKG=frost-concurrent BENCH=snapshots
make bench BENCH_PKG=frost-collections BENCH=set_operations
make bench BENCH_PKG=frost-collections BENCH=performance_review
make bench BENCH_PKG=frost-integer BENCH=integer_sets
make bench BENCH_PKG=frost-integer BENCH=integer_output
make bench BENCH_PKG=frost-trie BENCH=exotic_prefix
make bench BENCH_PKG=frost-mphf BENCH=exotic_mphf
make bench BENCH_PKG=frost-integer BENCH=exotic_elias_fano
make bench BENCH_PKG=frost-interval BENCH=exotic_lpm
make bench BENCH_PKG=frost-filter BENCH=exotic_filters
make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_TAGS='family=ordered_map;role=frost'
make bench BENCH_PKG=frost-stored BENCH=hashed_collections BENCH_SCALING=1
make bench-quick
make bench-criterion
make bench-viz
```

`ordered_sets` covers ratio boundaries, balanced input, prefix/tail clusters,
distributed members, and mixed distributions through count and iterator paths.
`adaptive_maps` distinguishes construction from drain and extension work and
shows explicit policy thresholds. `snapshots` compares owned and guarded reads
with persistent synchronized workers. `set_operations` uses native set controls;
`performance_review` preserves the earlier 140-case corpus.
`integer_sets` compares fixed integer representations, all four materialized
operations, mixed intersections, and construction on identical logical inputs.
It includes dense local windows, long runs, scattered upper prefixes, signed
values, and application IDs. Its current construction inputs are sorted;
those cases do not measure shuffled-ingest sorting throughput.

`integer_output` measures mixed output materialization, distant dense windows,
native equality, representation-independent Hash on several data shapes,
sorted Roaring builders, byte promotion and small dense membership. Historical
comparison notes (`crates/frost-collections-integer/docs/integer-output-benchmarks.md`,
archived in git history) describe the bundled baseline archive and
identical-harness reproduction script, comparing baseline
x86-64 and x86-64-v3 separately; changing the target CPU is not a source-level
speedup and must not be hidden in the aggregate.

`make catalog-inventory` and `make bench-list` match **21/21 workspace targets and 5,815 cases** across all eight package inventories and companion `bench-tags.json` files (plus `1` isolated Criterion pilot target / `1` case in root [`verification/metadata/bench-inventory.json`](../../verification/metadata/bench-inventory.json) = **22 targets / 5,816 cases**, up from **21 targets / 5,435 cases** at Wave W1, **19 targets / 5,025 cases** at E6, and **18 targets / 4,885 cases** at E5). [CRATES.md §6](../../CRATES.md#6-test-and-benchmark-metadata) defines the case metadata.

| Package | Targets / cases | Cases by executable |
| --- | ---: | --- |
| `frost-collections` | 2 / 152 | `performance_review` 140, `set_operations` 12 |
| `frost-concurrent` | 1 / 16 | `snapshots` 16 |
| `frost-filter` | 1 / 252 | `exotic_filters` 252 |
| `frost-integer` | 8 / 3,189 | `exotic_elias_fano` 155, `integer_bags` 295, `integer_bimaps` 295, `integer_maps` 291, `integer_multimaps` 179, `integer_output` 115, `integer_sets` 502, `ranked_calibration` 1,357 |
| `frost-interval` | 3 / 1,316 | `exotic_lpm` 267, `interval_indexes` 298, `packed_calibration` 751 |
| `frost-mphf` | 1 / 241 | `exotic_mphf` 241 |
| `frost-stored` | 4 / 583 | `adaptive_maps` 8, `bags_multimaps_bimaps` 260, `hashed_collections` 186, `ordered_sets` 129 |
| `frost-trie` | 1 / 66 | `exotic_prefix` 66 |
| Root (isolated pilot) | 1 / 1 | `verification/criterion-pilot/benches/ordered_set.rs` 1 |

Run `make bench-footprint` for deterministic space bounds. It runs
[footprint tests](../../crates/frost-collections/tests/footprint_bounds.rs) in
debug and release with `--features std,int-set,interval,prefix,mphf,succinct,lpm,filter`
(3/3 at E4, extended in Wave E5.3 with Phase E5 exotic bounds: `FrozenPrefixSet`
`<= 0.55x` raw `Box<[String]>` on `hierarchical_urn_8k`, `MphfIndex` `<= 4.5`
bits/key at `1k` and `<= 3.8` bits/key at `100k`, `FrozenEliasFanoSet` `<= 6.8`
bits/key on `gap16`, `<= 10.8` bits/key on `gap256`, and `<= 3.85 + l`
worst-case, and `FrozenRankSelectBitSet` `<= 1.25` bits per universe bit at
`256k` and `1M`). They check exact integer payloads, zero rank bytes, the dense
budget below, at and above its limit, retained interval slack, and exotic index
footprints. `make catalog-inventory` checks case names without timing them.
`G5-p3-cal` remains `[spike-required]` until native `aarch64` and `x86_64`
runs record raw samples with verified eviction of at least twice the host LLC.

A3 permits local `T45` and `T65` closure on the reference host while the
ranked and prefilter crossover measurements remain open. [Dated waiver](../design/decisions.md#coverage-pin-and-crossover-waiver-2026-12-09)

## Measurement contract

Use `make bench-profile BENCH_PKG=frost-stored BENCH=ordered_sets [BENCH_FILTER=...] [BENCH_TAGS=...]`
to record an optimized single-target benchmark with line tables. This optional
target requires samply and jq. It resolves the expected case set from package
`bench-tags.json`/`bench-inventory.json` before Cargo, builds only the selected
package and benchmark target (not `--workspace`), forwards `BENCH_FILTER`,
`BENCH_TAGS`, and `BENCH_SCALING`, serializes through the shared host lock,
starts the profiler after compilation, validates exact 12-column CSV headers
and emitted case-ID set equality against the requested selectors, propagates
`jq` symbol-extraction errors (emitting explicit `not_available` when `samply`
is absent and `unsymbolicated` when no symbols resolve), and saves raw profile
files alongside an allowlisted `observation.json` and sanitized
`top-symbols.tsv` (redacting host paths, usernames, hostnames, and non-symbol
tokens) under `target/bench-profiles/`.

Structured benchmark tags use an ASCII selector grammar (`;` AND, `+` OR within
a key, `no:` negation, repeated `tag=` clauses ANDed, ANDed with `BENCH_FILTER`)
over keys `family`, `crate`, `op`, `size`, `role`, `hit_rate`, `tier`, and `tag`.
Through the root `Makefile` (`make bench`, `make bench-list`, `make bench-profile`),
pass `BENCH_TAGS=...` (passing raw `FROST_BENCH_TAGS` without `BENCH_TAGS`,
interior empty `+` alternatives, CRLF bytes, oversized `> u64` sizes, unknown
keys, or unmatched selectors exits with status `2` before Cargo). Opt-in
multi-size scaling sweeps (`tier=scaling`) are enabled with `BENCH_SCALING=1`
(or `FROST_BENCH_SCALING=1`), and filtered `make bench-list` uses the same
selector and scaling tier rules as timed `make bench` while unfiltered
`make bench-list` preserves full inventory listing.

For quiet-host serialization across competing benchmark and profiling entry
points, `make bench`, `make bench-list`, `make bench-quick`, `make bench-profile`,
and `scripts/bench-baab.sh` participate in the shared host lock via
`scripts/bench-lock.sh` (kernel `fcntl.flock` via `python3 -I` with zero
stale-lock races, verified canonical-path + live-token + live-flock reentrancy,
inherited-flock crash protection, and process-group `INT`/`TERM`/`HUP`
forwarding with escalation and full descendant draining before lock release;
stable user-scoped default `/tmp/frost-bench-host-$(id -u).lock.d`, overridable
via `FROST_BENCH_LOCK_DIR` / `FROST_BENCH_LOCK_PATH` or explicitly bypassed with
`FROST_BENCH_LOCK_BYPASS=1` only when desired). Paired revision-to-revision
timing interleaves pinned native executables in `before -> after -> after -> before`
(`BAAB`) order via `scripts/bench-baab.sh`, requiring an explicit paired
`--control-case`, freezing the exact pre-timing roster uniformly via
`scripts/bench-selector.sh` (`--roster-file`, `--inventory-sidecar`,
`--guardrail`, `--no-guardrails`, or `FROST_BENCH_LIST=1 FROST_BENCH_LIST_META=1`
preflight without dropping non-designated control-like rows or adding
post-timing discoveries), enforcing per-pair control drift against the declared
band, verifying `--aa-receipt` SHA-256 + control identity + documented threshold
rule (`declared_aa_noise_pct >= ceil_0.1(max(aa.primary_max_pair_drift_pct, aa.control_max_pair_drift_pct))`,
or marking `method: "manual_threshold"` when unbacked), enforcing the all-pairs
guardrail breach rule (a guardrail breaches only when every paired delta exceeds
`max(aa_noise_pct, 3.0)%`), rejecting missing/duplicate/unexpected roster rows
(`BLOCKED`), recording `rustc`, per-arm patch flags, per-pair primary medians,
and executable SHA-256 digests, and supporting verified allocation-JSON diffs
(`--alloc-json-before` / `--alloc-json-after`). Allocation accounting harnesses
(`allocation_accounting` and `exotic_alloc_accounting`) are verified in
`make zero-alloc` via `scripts/check-alloc-roster.sh` against
[`allocation-rosters.json`](../../crates/frost-collections/verification/metadata/allocation-rosters.json)
(full `--list`/`--json` case-set completeness, configured ceilings, inline
deletion negative control, exit-2 malformed-selector/skip-only checks, and
`--verify-archive` source-revision roster parity).

Raw `host.json` receipts emitted under `target/bench-runs/` stay off-Git;
committed benchmark archives under `verification/benchmarks/` store only
allowlisted `*.provenance.json` (`frost-bench-provenance/v1`, omitting capture
timestamps and raw `RUSTFLAGS`). Generate deterministic offline SVGs under
`docs/benchmark-assets/` (with byte-stable provenance footers) and an
interactive offline HTML explorer (over the union of baseline and candidate
cases, with control-shift flagging) under `target/bench-viz/index.html` with
`make bench-viz`. Verify shell portability across all four Make/Bash
combinations (GNU Make `4.4.1` and `3.81` × GNU Bash `5.x` and `3.2`) locally
and in CI (`shell-tooling`) via `make shell-portability`.

Run `make bench-sota` for standard-library comparisons and `make perf-ab`
for paired same-executable calibration. Supply at least three `AB_ROUNDS`.
`FROST_BENCH_LIST=1` lists cases without timing them. The runner checks
answer parity before measurement and records raw samples and host metadata.
`make bench-callgrind` requires Valgrind. [Comparison runner](../../verification/sota-comparisons/README.md)
Open the profile with the printed `samply load` command. Collect separate
uninstrumented runs for timing claims.

For build-time comparisons, use the [build cache guide](build-cache.md).

Record Rust, target, OS, CPU, affinity, Cargo profile, RUSTFLAGS, and dependency
lockfile. Use the same harness and flags for both implementations. For a
comparison, run before/after/after/before serially, without concurrent builds or
other benchmarks. On Linux, `taskset -c 0` can pin single-threaded comparisons;
do not pin all contending-reader workers to one CPU when measuring multicore
contention. Include thread counts and affinity for that workload separately.

Validate cardinalities and checksums before timing. Consume results through
`black_box`. State whether setup, allocation, destruction, and thread startup
are included. For mutation benchmarks, restoring input is setup; destroying a
returned result is part of the cost only when the stated operation includes it.
Thread startup and join overhead must not masquerade as snapshot read cost.

Use the standard collection's native operation as the primary control. A
naive scan may explain an algorithmic difference but cannot stand in for native
intersection. Count actual lookups rather than labeling every row by a fixed
number when a short collection supplies fewer keys. Assert that miss probes
really miss. Do not infer allocated bytes from capacity without accounting for
the backend's buckets, control bytes, alignment, and allocator.

Keep individual samples, median/min/max, baseline regressions, and input shapes.
Noise, inlining and code layout affect nanosecond cases; repeated measurements
help assess them but do not establish cross-platform superiority. Do not add
wall-clock speed assertions to CI. Comparison-count bounds belong in regression
tests when they express the intended algorithmic complexity.

## Isolation from coverage, sanitizers, and policy thresholds

- Frost benchmarks use custom `harness = false` executables backed by
  [`crates/frost-test-support/src/bench.rs`](../../crates/frost-test-support/src/bench.rs) (not Criterion).
  Setting `FROST_BENCH_LIST=1` lists registered benchmark cases without timing
  loops so `make catalog-inventory` can verify every benchmark executable against
  its owning package's `<package>/verification/metadata/bench-inventory.json`
  ([frost-stored](../../crates/frost-stored/verification/metadata/bench-inventory.json),
  [frost-collections](../../crates/frost-collections/verification/metadata/bench-inventory.json),
  [frost-integer](../../crates/frost-integer/verification/metadata/bench-inventory.json),
  [frost-interval](../../crates/frost-interval/verification/metadata/bench-inventory.json),
  [frost-concurrent](../../crates/frost-concurrent/verification/metadata/bench-inventory.json),
  [frost-trie](../../crates/frost-trie/verification/metadata/bench-inventory.json),
  [frost-mphf](../../crates/frost-mphf/verification/metadata/bench-inventory.json),
  [frost-filter](../../crates/frost-filter/verification/metadata/bench-inventory.json), and
  root [criterion-pilot](../../verification/metadata/bench-inventory.json))
  via [`verification/catalog`](../../verification/catalog/Cargo.toml).
- Never collect timing samples from binaries built with `-C instrument-coverage`
  (`cargo-llvm-cov`), sanitizer instrumentation (`cargo-fuzz` / AddressSanitizer),
  Miri, or Loom, and never run benchmarks concurrently with `make check`,
  `make coverage`, `make mutants`, or `make fuzz-smoke`.
- Keep answer validation outside the timed loop using `measure`,
  `measure_with_setup`, `measure_with_setup_output`, and
  `measure_batched_setup_output` in
  [`crates/frost-test-support/src/bench.rs`](../../crates/frost-test-support/src/bench.rs).
  `measure_with_setup_output` drops produced outputs outside the timed region;
  `measure_batched_setup_output` prepares `batch_k` inputs outside timing, times
  one loop over `batch_k` fast O(1) consuming calls, and drops all `batch_k`
  outputs after the clock stops so sub-100 ns moves are not dominated by
  single-call timer quantization. Every shared-harness target reads
  `FROST_BENCH_LIST` (active only on exact `"1"`, taking precedence over quick
  mode), `FROST_BENCH_QUICK` (active only on exact `"1"`, emitting an in-band
  `# frost-bench mode=quick publishable=false` first line before the CSV
  header), and `FROST_BENCH_FILTER` (via `BenchFilter::from_env()`), and MUST
  call `support::finish()` at exit so an unmatched filter exits with status `2`
  (pinned by `crates/frost-test-support/tests/bench_harness.rs`).
  State explicitly whether input construction, clone/thaw staging, result
  destruction, and worker-thread lifecycle are inside or outside the timed
  region.
- Do not change adaptive crossover defaults (`8` entries for `AdaptiveHashMap`,
  `32` entries for `AdaptiveOrderedMap`) or `IntSetPolicy` planner constants
  (`128`-byte Dense preference, `8 MiB` dense budget, `4,096` Roaring partitions)
  from a single host's timings alone. Threshold changes require cross-architecture
  evidence, counterworkloads (including oscillation and skewed distributions),
  and updates to the [verification guide](../verification.md),
  [testing standards](testing.md), and the
  [verification strategy report](../research/reports/rust-verification-strategy.md).

Historical results and their environment are under `verification/archive/history/`
(earlier narrative reviews and validation reports are archived in git history).
The prior production candidate's results are under `verification/archive/results/`;
integer-profile results are under `verification/archive/int-set/`. Historical
output-policy comparisons are under `verification/archive/integer-output/`, including
the explicitly preserved first pass, and revision-2 artifacts live under
`verification/archive/revision2-integration/`.

## Same-executable A/B comparisons

The active paired harness lives in `verification/integer-optimizations/ab-harness/`
and runs via `make integer-ab`. Its driver links a baseline revision
(`AB_BASELINE`, default `origin/main`, prepared by `prepare-baseline.sh`) and
the working tree into one release executable, validates every answer against
the standard library before timing, alternates measurement rounds (`AB_ROUNDS`,
default `3`; pass `AB_FILTER=a,b` to select substrings and `AB_LOCKED=` for
pre-workspace baselines), and emits CSV on stdout. Run it serially on a quiet
host and retain stdout, stderr, controls, and regressions. See the
[integer-optimizations evidence guide](../../verification/integer-optimizations/README.md)
and the
[mixed Chunked/Dense intersection-count experiment](../../verification/integer-optimizations/mixed-count/README.md).

### Historical: reviewed-main versus revision-2 integration

The earlier revision-2 paired comparison remains archived in
`verification/archive/revision2-integration/ab-harness/`. Its checked-in baseline
fixture contains the reviewed pre-merge source with renamed Cargo
package/library names so both implementations coexist under identical
integer/std features and dependency versions (its narrative validation report
is archived in git history).
