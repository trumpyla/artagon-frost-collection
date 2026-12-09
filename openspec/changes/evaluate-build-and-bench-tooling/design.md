# Design: Evaluate Normal Benchmarks, Isolated Criterion Pilot, and Linux Build/Profiling Tooling

**Change:** `@change:evaluate-build-and-bench-tooling`
**Target Toolchain:** Rust `1.99.1`, Edition `2024`, root `Makefile` gates (`publish = false`)
**Capabilities (`3` `ADDED`):**
- `@spec:normal-collection-benchmarks` (`frost-wou.11`)
- `@spec:criterion-benchmark-pilot` (`frost-d1s`)
- `@spec:linux-kache-and-samply-evidence` (`frost-q5l`)

**Provenance Tags:**
- `[verified]` — Directly inspected in `Makefile`, `crates/frost-test-support/src/bench.rs`, `crates/*/benches/`, `.config/kache.toml`, `scripts/kache-build.sh`, `scripts/bench-profile.sh`, `.github/workflows/ci.yml`, and [ADR-0018](../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md).
- `[proposed]` — Wave W1 Makefile targets, benchmark suites, Criterion pilot workspace, and Linux A/B workflow design to be implemented and verified.
- `[spike-required]` — Live Linux `x86_64` GitHub Actions `kache` transfer A/B runs and Linux `perf`/`samply` permission checks that cannot be measured locally on macOS `arm64`.

---

## 1. Normal Collection Benchmarks & Safe Makefile Front Door (`@spec:normal-collection-benchmarks`)

- `[verified]` Existing `crates/frost-test-support/src/bench.rs` checks `FROST_BENCH_LIST` presence rather than exact `"1"`, and seven benchmark targets ignore `BENCH_FILTER`. Existing `crates/frost-stored/benches/` covers `ordered_sets` and `adaptive_maps`, omitting hashed collections, bags, multimaps, and bimaps; `exotic_mphf.rs` omits `FrozenStaticFunc` and allocates a 1,000-slot `Vec` inside `mphf_map.get_batch`; `exotic_filters.rs` omits `Prefiltered` maps and unprefiltered `Frozen<HashSet>` controls; and `exotic_lpm.rs` omits a `std_hash_by_len` control.
- `[proposed]` **Make-eval injection prevention:** Capture `BENCH`, `BENCH_PKG`, `BENCH_FILTER`, and `CALLGRIND_BENCH` with `override VAR := $(value VAR)` and `export` above parse-time `$(shell ...)` in `Makefile` so untrusted strings such as `$(error ...)` or leading-dash options cannot execute during Make parsing on GNU Make `3.81` or `4.4.1`.
- `[proposed]` **Four `.PHONY` benchmark targets (`scripts/bench-native.sh` + `scripts/bench-criterion.sh`):**
  - `make bench`: clears ambient `FROST_BENCH_LIST`/`FROST_BENCH_QUICK`, validates selectors against `cargo metadata --format-version 1 --no-deps --locked`, runs selected workspace benches serially, writes CSVs and `host.json` under `target/bench-runs/<run>/`, and fails on zero timed CSV rows.
  - `make bench-list`: runs `FROST_BENCH_LIST=1`, verifies exact inventory parity via `verification/catalog`, and prints `target<TAB>pkg<TAB>target<TAB>count` and `case<TAB>name<TAB>timing`.
  - `make bench-quick`: rejects nonempty selectors, sets `FROST_BENCH_QUICK=1`, runs bounded normal family targets (`n = 64` / `4096` / 1-reader sizes, target `< 5 min` warm on reference host), and tags output explicitly as quick-mode (non-publishable).
  - `make bench-criterion`: delegates to `scripts/bench-criterion.sh` on `verification/criterion-pilot/`.
- `[proposed]` **Runner hardening (`crates/frost-test-support/src/bench.rs`):** Require exact `FROST_BENCH_LIST == "1"`, enforce `BenchFilter::from_env()` centrally inside `list_case`/`measure`/`measure_with_setup`, black-box inputs and outputs, store consuming outputs outside timing, and exit `2` on zero filter matches.
- `[proposed]` **Complete normal and exotic suites (all new cases `status: "curated"` on day 1):**
  - `crates/frost-stored/benches/hashed_collections.rs` (`harness = false`, `required-features = ["std"]`): `FrozenHashSet<u64>`, `FrozenHashMap<u64, u64>`, `FrozenOrderedMap<u64, u64>` vs `std::collections::{HashSet, HashMap, BTreeMap}` (cloned `RandomState` per pair), `n in {64, 4096, 65536}`, `hit in {0, 50, 100}`, `build`/`freeze`/`lookup`/`iter`/`thaw` (`108` cases).
  - `crates/frost-stored/benches/bags_multimaps_bimaps.rs` (`harness = false`, `required-features = ["std"]`): `FrozenOrderedBag`, `FrozenHashBag`, `FrozenOrderedMultimap`, `FrozenHashMultimap`, `FrozenBimap` vs `std::collections` controls (`180` cases).
  - `crates/frost-mphf/benches/exotic_mphf.rs`: `33` member-only (`hit_100`) `FrozenStaticFunc` cases (`eval`, `eval_batch`, `eval_if_nonempty`, `build`; no non-member miss rows because `StaticFunction` returns unspecified values off-domain), hoist `get_batch` buffer allocation, add `support::header()`.
  - `crates/frost-filter/benches/exotic_filters.rs`: `40` `Prefiltered` map cases + `16` unprefiltered `Frozen<HashSet<u64>>` controls + `support::header()`.
  - `crates/frost-interval/benches/exotic_lpm.rs`: `33` `std_hash_by_len` control cases.
- `[proposed]` **Live measured report:** Run the full timed native suite + Criterion pilot + SOTA suite on the reference host and publish `docs/benchmarks.md` linked from root `README.md`, preserving raw host metadata and methodology limits per [docs/maintainers/benchmarks.md](../../../docs/maintainers/benchmarks.md).

---

## 2. Isolated Single-Target Criterion Pilot (`@spec:criterion-benchmark-pilot`)

- `[verified]` Root `Cargo.toml` workspace membership is `crates/*`, while isolated verification manifests (`verification/catalog/`, `verification/sota-comparisons/`) keep standalone `[workspace]` tables and committed lockfiles. `Makefile` currently places `criterion` in `forbidden_normal` but not `forbidden_isolated`.
- `[proposed]` Add standalone `verification/criterion-pilot/` (`Cargo.toml`, `Cargo.lock`, `README.md`, `benches/ordered_set.rs`, `comparison-report.json`):
  - Standalone `[workspace]` (`resolver = "3"`), `frost-criterion-pilot` (`edition = "2024"`, `rust-version = "1.99.1"`, `publish = false`, `#![forbid(unsafe_code)]`), single `[[bench]]` `ordered_set` (`harness = false`), `dev-dependencies`: `criterion = { version = "=0.5.1", default-features = false }`, local `frost-stored` (`std`), and `frost-test-support`.
  - Add both `criterion` and `frost-criterion-pilot` to `Makefile` `forbidden_isolated` so normal, dev, and build dependency leakage in root workspace crates fails `make feature-isolation` and `make isolated-harnesses`. Keep default `make check` procurement-free (`metadata --no-deps` + lockfile check), resolving Criterion only under opt-in `make bench-criterion` / `make isolated-harnesses CHECK_CRITERION_PILOT=1`.
  - Pair strictly with `ordered.balanced_65536.frost_count` (`2*i` vs `3*i` for `0 <= i < 65536`, exact `BTreeSet` intersection count `21,846`) via shared benchmark-only fixture `crates/frost-stored/benches/support/ordered_set_pilot.rs`.
  - Implement exact one-row `FROST_BENCH_LIST=1` TSV output (`case<TAB>ordered.balanced_65536.frost_count<TAB>operation`) matching Criterion's `--list --format terse` case name, registered in root `verification/metadata/{catalog,bench-inventory}.json`.
  - Execute `>= 5` alternating paired rounds (fresh target dirs, no compiler cache/incremental, flat sampling, `20` samples, `1 s` warmup, `2 s` measure), capturing cold/warm `--no-run` compile timings, process time, native CSV, Criterion `sample.json`/`estimates.json`, normalized `runner,round,index,iterations,ns_per_iteration` rows, and an adoption recommendation in `comparison-report.json`.

---

## 3. Linux `kache` Transfer Experiment & Live `samply` Evidence (`@spec:linux-kache-and-samply-evidence`)

- `[verified]` Local APFS `make bench-build-cache` measures local store hits only; CI `.github/workflows/ci.yml` executes `make check`, `make profiles`, and `make examples` on `ubuntu-24.04`. [ADR-0018](../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md) requires transfer-inclusive Linux CI evidence before changing `.github/workflows/ci.yml`.
- `[proposed]` **Manual Linux `kache` experiment (`.github/workflows/kache-experiment.yml` + `scripts/kache-ci-experiment.sh`):**
  - `workflow_dispatch`-only on `ubuntu-24.04` (`x86_64-unknown-linux-gnu`), pinned Rust `1.99.1`, checksum-verified `kache 2.3.1`, unique non-fallback cache keys scoped by revision/target/versions/lock-hash/run/attempt/round, minimal `permissions: { contents: read, actions: read }`.
  - Three arms over `>= 5` alternating blocks on prefetched `--offline --locked` workloads (both `frost-collections --features int-set` canary and full production `make check profiles examples` sequence):
    1. **Plain (`P`):** No compiler wrapper, no incremental.
    2. **Cold fill + save (`M`):** Empty `.config/kache.toml` store, verify cold misses, flush daemon, `actions/cache/save` (excluding `target/` and logs), record store bytes and exact cache-service bytes.
    3. **Restore + warm build (`W`):** Fresh runner, `actions/cache/restore` requiring exact key hit, empty `target/`, verify positive compiler hits (`0` hits invalidates arm).
  - Evaluate break-even hit rate `h` where `hW + (1 - h)M < P`; require median net savings `>= max(2 s, 5% of P)` with positive paired 95% lower bound before proposing any follow-up `ci.yml` PR. Record `frost-kache-ci-observation/v1` receipts without uploading environment dumps or raw cache stores.
- `[proposed]` **Live `samply` profiling (`frost-bench-profile-observation/v1`):**
  - Verify checksum-pinned `samply 0.13.1` separately on macOS `arm64` and Linux `x86_64` (preceded on Linux by a short `samply record --save-only` and `perf stat` permission smoke; record permission blocks honestly).
  - Run `make bench-profile BENCH=ordered_sets FROST_KACHE=0`, validate `profile.json.gz` gzip/JSON/nonempty thread samples and `bench.csv`, keep raw profiles/symbols/hostnames private in scratch, and publish sanitized `frost-bench-profile-observation/v1` receipts.
