# Tasks: `evaluate-build-and-bench-tooling` (Wave W1)

Aligns 1:1 with Wave W1 Beads issues (`frost-wou.11`, `frost-d1s`, `frost-q5l`) using slots `slot:evaluate-build-and-bench-tooling:<TASK>`. All verification runs through the root `Makefile` with zero benchmark dependencies in root `Cargo.toml`/`Cargo.lock` and zero new `unsafe`.

## Phase W1-B: Normal Benchmarks, Runner Hardening & Criterion Pilot

- [x] `W1-BNCH-1` Fix `crates/frost-test-support/src/bench.rs` (`listing()` exact `== "1"`, centralized `BenchFilter::from_env()`, black-boxed I/O, exit `2` on zero matches) and add safe `override ... := $(value ...)` capture plus `make bench`, `make bench-list`, `make bench-quick`, and `make bench-criterion` (`scripts/bench-native.sh`) with Bash `3.2` + `5.x` and GNU Make `3.81` + `4.4.1` Bats regressions (`frost-wou.11`).
- [x] `W1-BNCH-2` Add `crates/frost-stored/benches/hashed_collections.rs` (`108` curated cases) and `crates/frost-stored/benches/bags_multimaps_bimaps.rs` (`180` curated cases) vs `std::collections`, and close exotic gaps in `exotic_mphf.rs` (`33` `FrozenStaticFunc` cases + hoisted `get_batch` buffer), `exotic_filters.rs` (`40` `Prefiltered` map + `16` unprefiltered `Frozen<HashSet>` controls), and `exotic_lpm.rs` (`33` `std_hash_by_len` controls), registering all new cases as `status: "curated"` (`frost-wou.11`).
- [x] `W1-CRIT` Create isolated `[workspace]` `verification/criterion-pilot/` (`criterion = "=0.5.1"`, committed lockfile, `scripts/bench-criterion.sh`), add `criterion` and `frost-criterion-pilot` to `Makefile` `forbidden_isolated`, share `ordered.balanced_65536.frost_count` (`21,846`) fixture with `ordered_sets.rs`, verify `FROST_BENCH_LIST` TSV parity, run `>= 5` paired rounds, and record `comparison-report.json` (`frost-d1s`).

## Phase W1-C: Linux `kache` A/B Experiment & Live `samply` Profiling

- [x] `W1-Q5L-1` Add manual `workflow_dispatch` `.github/workflows/kache-experiment.yml`, `scripts/kache-ci-experiment.sh`, and `verification/build-workflow/` schema/Bats tests measuring plain, cold fill + upload, and restore + warm build on `ubuntu-24.04` (`x86_64-unknown-linux-gnu`) without touching `.github/workflows/ci.yml` (`frost-q5l`).
- [ ] `W1-Q5L-2` Run checksum-verified `samply 0.13.1` live captures (`make bench-profile BENCH=ordered_sets FROST_KACHE=0`) on macOS `arm64` and Linux `x86_64` (recording any Linux `perf` permission blocks honestly) and publish sanitized `frost-bench-profile-observation/v1` receipts while keeping raw profiles private (`frost-q5l`). *(Partial in Wave W1: hardened `scripts/bench-profile.sh` and Bats regressions landed; live macOS `arm64` and Linux `x86_64` `samply 0.13.1` capture receipts remain pending host/CI execution.)*

## Phase W1-D: Live Measured Report & Gate Closure

- [x] `W1-BNCH-DOC` Execute the full timed native suite (`make bench`), `make bench-criterion`, and `make bench-sota` on the reference host, publish `docs/benchmarks.md` linked prominently from `README.md`, fix `frost-filter` benchmark roster omissions in `docs/maintainers/benchmarks.md` and `CRATES.md`, and verify `make check`, `make shell-check` (Bash `3.2` + `5.x`), `make catalog`, `make catalog-inventory`, `make isolated-harnesses`, `actionlint`, and `openspec validate --all --strict --json` (`frost-wou.11`, `frost-d1s`, `frost-q5l`).
