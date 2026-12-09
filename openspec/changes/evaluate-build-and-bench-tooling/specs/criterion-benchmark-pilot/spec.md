## Purpose

Define the isolated single-target Criterion `0.5.1` pilot (`frost-d1s`) paired against Frost's native `ordered_sets` control without introducing Criterion into root workspace manifests or lockfiles.

## ADDED Requirements

### Requirement: Strictly isolated Criterion pilot manifest and `forbidden_isolated` enforcement
`verification/criterion-pilot/` SHALL be a standalone `[workspace]` package (`frost-criterion-pilot`, `publish = false`, `#![forbid(unsafe_code)]`, `criterion = { version = "=0.5.1", default-features = false }`, own committed `Cargo.lock`), and the root `Makefile` SHALL include both `criterion` and `frost-criterion-pilot` in `forbidden_isolated` so any normal, dev, or build leakage into workspace crates fails isolation gates while default `make check` performs zero Criterion procurement.

#### Scenario: Default checks stay procurement-free and reject Criterion leakage across all dependency kinds
- GIVEN `verification/criterion-pilot/` and negative Bats fixtures adding `criterion` or `frost-criterion-pilot` as a normal, dev, or build dependency in a workspace crate
- WHEN `make check`, `make feature-isolation`, and `make isolated-harnesses` execute
- THEN the clean workspace passes without fetching or building Criterion by default, and every leakage fixture fails

### Requirement: Exact workload parity, TSV inventory agreement, and paired cost-benefit report
`verification/criterion-pilot/benches/ordered_set.rs` SHALL share the `ordered.balanced_65536.frost_count` fixture (exact count `21,846`), SHALL emit a matching one-row `FROST_BENCH_LIST=1` TSV registered in root `verification/metadata/`, and SHALL run `>= 5` alternating paired rounds recorded in `comparison-report.json`.

#### Scenario: Paired pilot runs validate exact oracle answer and inventory agreement
- GIVEN `make bench-criterion` running `>= 5` alternating rounds of `ordered.balanced_65536.frost_count` in both native `ordered_sets` and `frost-criterion-pilot`
- WHEN `scripts/bench-criterion.sh` completes
- THEN both runners assert intersection count `21,846` outside timing, Criterion `--list --format terse` agrees with the `FROST_BENCH_LIST=1` TSV row, `frost-catalog inventory` passes, and `comparison-report.json` records compile and runtime comparisons with raw artifact SHA-256 hashes
