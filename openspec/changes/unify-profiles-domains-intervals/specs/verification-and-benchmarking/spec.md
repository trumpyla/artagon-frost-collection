## Purpose

Define enumerated borrowed hot-path zero-allocation guarantees, per-fixture compile-fail error verification, normative deterministic space and FPR thresholds, additive catalog parity, roster-aware dependency audits, and multi-lane verification/benchmarking governance.

## ADDED Requirements

### Requirement: Zero-allocation borrowed hot-path queries in debug and release
All enumerated borrowed hot-path queries in `crates/frost-collections/tests/zero_alloc_queries.rs` across core (`Stored`, `Hashed`, `Encoded`, `Intervals`, `FrozenIntervalTree`, `Bag`, `Multimap`, `Bimap`, `region`) and exotic (`Prefix`, `Mphf`, `StaticFunc`, `EliasFano`, `RankSelect`, `Lpm`, `filter`, `Prefiltered`) families SHALL record `0` allocations and `0` reallocations in debug and release (excluding materializing reads).

#### Scenario: Borrowed hot-path queries record zero allocs and reallocs in debug and release
- GIVEN `crates/frost-collections/tests/zero_alloc_queries.rs` with separate fresh-alloc and positive-realloc `Vec::push` failure controls
- WHEN executed in both debug and `--release` builds across all enumerated borrowed read queries
- THEN every enumerated query records `allocations == 0` and `reallocations == 0` in both builds while both positive controls fail

### Requirement: Per-fixture compile-fail diagnostic verification with positive controls
Every negative compile-fail fixture SHALL declare its exact expected error code (`E0277`, `E0369`, `E0271`, `E0210`, `E0117`, `E0046`, `E0119`, `E0308`, `E0599`, `E0433`, or `E0603`), verify its primary diagnostic span and offending trait/path on the intended failing expression, pair with a compiling positive sibling under the same features, and pass `make doctest-codes` and isolated downstream crates.

#### Scenario: Compile-fail fixtures match primary span, offending bound, and positive controls
- GIVEN `make doctest-codes`, isolated downstream crates (`int-key-downstream`, `domain-downstream`, `exotic-downstream`), per-fixture expected codes and target expressions, compiling positive siblings, and a wrong-span same-code decoy fixture
- WHEN compiled and graded against structured compiler JSON diagnostics
- THEN every positive control passes, every negative fixture matches its declared code and offending trait/path at the primary span on its target expression, and the grader rejects the wrong-span decoy

### Requirement: Normative deterministic space bounds, FPR calibration, and additive catalog parity
`crates/frost-collections/tests/footprint_bounds.rs` and filter calibration SHALL enforce the binding numeric ceilings in `design/05-verification-and-gates.md` §6.2 (testing values below, at, and above chosen bounds) with zero false negatives on fixed seeds independent of `FilterPolicy.seed`. All new tests and `FROST_BENCH_LIST=1` benchmarks SHALL register additively in package catalogs and inventories without modifying any existing catalog ID.

#### Scenario: Binding footprint ceilings, fixed-seed FPR bounds, and additive catalog parity pass
- GIVEN deterministic corpus seeds, boundary threshold checks, `make catalog`, and `make catalog-inventory` across all workspace packages
- WHEN footprint, FPR calibration, and catalog validators execute
- THEN every metric passes its binding ceiling in `design/05-verification-and-gates.md` §6.2 with 0 false negatives, zero existing IDs churn, and all new targets match `FROST_BENCH_LIST=1`

### Requirement: Roster-aware dependency audits and isolated SOTA benchmarking
Resolved normal edges per production package and feature SHALL match an allowed roster (permitting `fst`/`roaring` solely on their declared crates/features while rejecting comparator-only crates and hard-excluded `pthash`, `qp-trie`, `clubcard`, `rart`, `sbbf-rs-safe`, and direct `bitvec`). Benchmarks SHALL isolate SOTA harnesses, check answers outside timing loops, keep raw samples/host metadata, and omit CI speed gates.

#### Scenario: Package-scoped normal-edge roster audit and isolated SOTA benchmark harness pass
- GIVEN `make feature-isolation` grading resolved normal edges per crate/feature (including supported `fst-0_4` and `roaring-0_12` adapter profiles and a seeded comparator-only `boomphf` edge in production), plus isolated `verification/sota-comparisons/` (`make bench-sota`) and `make catalog-inventory`
- WHEN dependency closures and benchmark runs are audited
- THEN permitted `fst`/`roaring` profiles and `verification/sota-comparisons/` pass, the seeded comparator-only `boomphf` leak fails, and benchmarks validate answers outside timing loops with raw samples and host metadata

### Requirement: Documentation gates and multi-lane verification parity
Every phase release gate SHALL verify target-architecture docs via `make docs`, `make doc-links`, and `make doctest-codes`, and SHALL run or honestly report status (`pass` / `[spike-required]` / `blocked`) for Miri (`88`-shard + 32-bit), Kani (`make bounded`/`kani`), Loom (`make loom`), stable fuzz replay (`make fuzz-check`), and Cortex-M builds (`make embedded`) per the normative gate table in `design/05-verification-and-gates.md` §7.

#### Scenario: Documentation gates and multi-lane verification suites run with honest status receipts
- GIVEN a release-candidate revision executing `make docs doc-links doctest-codes` and the normative `G0`–`G9` verification lanes (`miri`, `bounded`, `kani`, `loom`, `fuzz-check`, `embedded`)
- WHEN executed against the candidate revision
- THEN doc, link, and doctest-code gates pass and every verification lane records an exact executed or honestly blocked receipt
