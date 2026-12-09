# Proposal: Evaluate Normal Benchmarks, Isolated Criterion Pilot, and Linux Build/Profiling Tooling

## Why

[ADR-0018](../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md) kept Frost's zero-dependency `harness = false` native benchmark runner (`crates/frost-test-support/src/bench.rs`), left Criterion evaluation as an isolated optional follow-up (`frost-d1s`), and deferred CI compiler caching until Linux transfer-inclusive evidence existed (`frost-q5l`). Three concrete gaps remain before Wave W2/W3 changes land:

1. **Missing first-class normal benchmarks and runner defects (`frost-wou.11`):** The root `Makefile` lacks `make bench`, `make bench-list`, and `make bench-quick` front-door targets; `crates/frost-stored/benches/` lacks direct normal collection benchmarks for `FrozenHashSet`/`FrozenHashMap`/`FrozenOrderedMap` and `FrozenOrderedBag`/`FrozenHashBag`/`FrozenOrderedMultimap`/`FrozenHashMultimap`/`FrozenBimap` against `std::collections`; exotic benchmarks omit `FrozenStaticFunc`, `Prefiltered` maps, unprefiltered `Frozen<HashSet>` controls, and `std_hash_by_len` LPM controls; `crates/frost-test-support/src/bench.rs` treats non-`"1"` `FROST_BENCH_LIST` values as listing mode and fails to enforce centralized `BENCH_FILTER` across all targets; and no live measured `docs/benchmarks.md` report is published and linked from `README.md`.
2. **Unmeasured Criterion cost-benefit (`frost-d1s`):** No isolated Criterion pilot compares compile cost, process runtime, raw sample export, and TSV inventory parity against an identical native `ordered_sets` control while enforcing zero leakage into root `Cargo.toml`/`Cargo.lock`.
3. **Unmeasured Linux CI `kache` transfer cost and live `samply` capture (`frost-q5l`):** Local APFS `kache` measurements do not measure GitHub Actions cache upload/restore overhead on `x86_64-unknown-linux-gnu`, and `scripts/bench-profile.sh` has only stubbed Bats coverage rather than live macOS `arm64` and Linux `x86_64` `samply` receipts.

## What Changes

1. **First-class normal benchmark front door, runner fixes, and live report (`frost-wou.11`):**
   - Add `.PHONY` targets `make bench`, `make bench-list`, `make bench-quick`, and `make bench-criterion` backed by `scripts/bench-native.sh` and `scripts/bench-criterion.sh`, capturing `BENCH`, `BENCH_PKG`, `BENCH_FILTER`, and `CALLGRIND_BENCH` with `override ... := $(value ...)` above parse-time `$(shell ...)` in `Makefile` to block Make-eval injection on GNU Make `3.81` and `4.4.1`.
   - Fix `crates/frost-test-support/src/bench.rs` so `listing()` requires exact `== "1"`, centralize `BenchFilter::from_env()` across `list_case`/`measure`/`measure_with_setup`, black-box inputs and outputs, keep consuming outputs outside timing, and exit `2` on zero filter matches.
   - Add `crates/frost-stored/benches/hashed_collections.rs` (`108` curated cases) and `crates/frost-stored/benches/bags_multimaps_bimaps.rs` (`180` curated cases) against `std::collections` controls (`n in {64, 4096, 65536}`, `hit in {0, 50, 100}`).
   - Close exotic benchmark gaps: `33` member-only `FrozenStaticFunc` cases plus hoisted `get_batch` buffer in `crates/frost-mphf/benches/exotic_mphf.rs`, `40` `Prefiltered` map cases plus `16` unprefiltered `Frozen<HashSet<u64>>` controls in `crates/frost-filter/benches/exotic_filters.rs`, and `33` `std_hash_by_len` controls in `crates/frost-interval/benches/exotic_lpm.rs`.
   - Ship all new cases with `status: "curated"` on day 1, run the full timed suite on the reference host, publish `docs/benchmarks.md` linked from root `README.md`, and synchronize `frost-filter` in `docs/maintainers/benchmarks.md` and `CRATES.md`.
2. **Isolated single-target Criterion pilot (`frost-d1s`):**
   - Create standalone `[workspace]` `verification/criterion-pilot/` (`frost-criterion-pilot`, `criterion = "=0.5.1"` with `default-features = false`, committed own `Cargo.lock`) paired with `ordered.balanced_65536.frost_count` (exact answer `21,846`) via a shared benchmark-only fixture module.
   - Add `criterion` and `frost-criterion-pilot` to `Makefile` `forbidden_isolated` (catching normal, dev, and build leakage), enforce one-row `FROST_BENCH_LIST` TSV agreement, run `>= 5` alternating paired rounds, and record `comparison-report.json`.
3. **Linux CI `kache` A/B experiment and live `samply` receipts (`frost-q5l`):**
   - Add manual `workflow_dispatch` workflow `.github/workflows/kache-experiment.yml` and `scripts/kache-ci-experiment.sh` measuring Plain, Cold fill + `actions/cache/save`, and `actions/cache/restore` + Warm build across `>= 5` alternating blocks on `ubuntu-24.04` (`x86_64-unknown-linux-gnu`) with `frost-kache-ci-observation/v1` receipts **without** touching production `.github/workflows/ci.yml`.
   - Record separate macOS `arm64` and Linux `x86_64` `samply` `0.13.1` captures under `frost-bench-profile-observation/v1` while keeping raw profiles, symbols, and host identifiers out of public artifacts.

## Capabilities

### New Capabilities
- `normal-collection-benchmarks`: Safe `Makefile` benchmark front door (`bench`, `bench-list`, `bench-quick`), centralized `bench.rs` filtering and listing fixes, complete normal/exotic collection benchmark coverage, and published live measured `docs/benchmarks.md`.
- `criterion-benchmark-pilot`: Standalone isolated Criterion `0.5.1` single-target pilot (`verification/criterion-pilot/`) paired with `ordered.balanced_65536.frost_count`, zero root-workspace leakage (`forbidden_isolated`), TSV inventory parity, and paired cost-benefit report.
- `linux-kache-and-samply-evidence`: Dedicated manual Linux `x86_64` `kache` transfer-inclusive A/B workflow (`frost-kache-ci-observation/v1`) and live platform-separated `samply` profiling receipts (`frost-bench-profile-observation/v1`).

### Modified Capabilities
- None (all three capabilities are `ADDED` under [ADR-0018](../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md) and [CRATES.md](../../../CRATES.md)).

## Impact

- **Workspace Dependencies & Safety:** Zero benchmark dependencies added to root `Cargo.toml` or root `Cargo.lock` (`criterion` and `frost-criterion-pilot` stay isolated and forbidden in workspace manifests); `#![forbid(unsafe_code)]` preserved across every benchmark target and harness (`CR-BOUND-3`).
- **CI Workflows:** Production `.github/workflows/ci.yml` remains completely unmodified until Linux `kache` A/B evidence clears the rollout bar (`hW + (1 - h)M < P` with median savings `>= max(2 s, 5%)`).
- **Non-Goals:** Replacing Frost's native `harness = false` benchmark runner by default, adding CI wall-clock performance gates, fabricating Linux timings on macOS, or publishing raw `samply` profiles or cache stores as public repository artifacts.
- **ADR Alignment:** Executes the authorized follow-ups from [ADR-0018](../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md) (`frost-d1s`, `frost-q5l`) and [docs/maintainers/benchmarks.md](../../../docs/maintainers/benchmarks.md); indexed in [docs/design/decisions.md](../../../docs/design/decisions.md).
