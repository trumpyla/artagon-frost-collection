## Purpose

Define first-class normal collection-family benchmarks, safe `Makefile` benchmark front-door targets, `bench.rs` filtering and listing fixes, exotic control coverage, and live measured benchmark reporting (`frost-wou.11`).

## ADDED Requirements

### Requirement: Safe `Makefile` benchmark front door and selector validation
The root `Makefile` SHALL expose `.PHONY` targets `bench`, `bench-list`, `bench-quick`, and `bench-criterion`, capturing `BENCH`, `BENCH_PKG`, `BENCH_FILTER`, and `CALLGRIND_BENCH` with `override ... := $(value ...)` before parse-time `$(shell ...)` so shell or Make metacharacters cannot execute on GNU Make `3.81` or `4.4.1`, and validating selectors against `cargo metadata --format-version 1 --no-deps --locked`.

#### Scenario: Make-eval injection and invalid selectors fail safely under Bash 3.2 and 5.x
- GIVEN `verification/shell/makefile.bats` fixtures passing `BENCH='$(error boom)'`, leading-dash options, unknown targets, and zero-match filters to `make bench` and `make bench-quick`
- WHEN executed under both Bash `3.2` / GNU Make `3.81` and Bash `5.x` / GNU Make `4.4.1`
- THEN no Make evaluation or shell injection occurs, invalid or unknown selectors fail with clear diagnostics, and zero-match filters exit with status `2`

### Requirement: Strict `FROST_BENCH_LIST` and centralized `BenchFilter` in `frost-test-support`
`crates/frost-test-support/src/bench.rs` SHALL enter listing mode ONLY when `FROST_BENCH_LIST` equals `"1"`, SHALL apply `BenchFilter::from_env()` centrally inside `list_case`, `measure`, and `measure_with_setup`, SHALL black-box inputs and outputs while keeping consuming outputs outside timing, and SHALL exit with status `2` when zero cases match.

#### Scenario: Ambient non-`"1"` list values and filtered runs behave deterministically
- GIVEN `FROST_BENCH_LIST=0` or empty string and a `BENCH_FILTER` matching a subset or zero cases across all workspace benchmark targets
- WHEN benchmark binaries run
- THEN `FROST_BENCH_LIST=0` does not enter list mode, every target honors `BENCH_FILTER` identically, and zero matching cases exit with status `2`

### Requirement: Complete curated normal and exotic benchmark suites and live measured report
The workspace SHALL add curated `hashed_collections.rs` and `bags_multimaps_bimaps.rs` normal benchmarks against `std::collections` controls, SHALL close exotic gaps (`FrozenStaticFunc`, hoisted `get_batch` buffer, `Prefiltered` maps, unprefiltered `Frozen<HashSet>`, and `std_hash_by_len` LPM controls) as `status: "curated"`, and SHALL publish live-measured `docs/benchmarks.md` linked from `README.md`.

#### Scenario: Curated normal and exotic suites pass inventory validation and produce live report data
- GIVEN all workspace benchmark targets and `make bench-list`, `make bench-quick`, `make bench`, and `make catalog-inventory`
- WHEN executed on the reference host
- THEN every new benchmark case is registered as `status: "curated"`, `make bench-list` reconciles `100%` of cases against `bench-inventory.json`, `make bench-quick` tags its output non-publishable, and full `make bench` outputs back `docs/benchmarks.md`
