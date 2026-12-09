## Purpose

Define branch coverage denominator validation, `10`-profile isolated facade coverage (`frost-wou.7`), five-shard deterministic mutation observation and triage (`frost-wou.8`), and the frozen matched-scope `>= 90.5% / 90.5% / 85.5%` Wave W1 coverage baseline (`frost-wou.9`).

## ADDED Requirements

### Requirement: Positive-denominator branch coverage guard
Nightly branch coverage collection (`make coverage-branch`) SHALL validate that LLVM branch summary totals satisfy `branches.count > 0` before recording a measured percentage; zero branch denominators SHALL retain the raw artifact, record `status: "unmeasured"`, `reason: "zero_branch_denominator"`, `percent: null`, and exit nonzero.

#### Scenario: Zero branch denominator emits an unmeasured record and fails measurement
- GIVEN a nightly `cargo-llvm-cov --branch` JSON export whose aggregate `branches.count` is `0`
- WHEN the coverage observation normalizer processes the export
- THEN it preserves the raw JSON, writes `status: "unmeasured"` with `percent: null` in `frost-coverage-observation/v2`, and returns a nonzero exit status

### Requirement: Ten-row isolated facade profile coverage without dev-dependency leakage
`make coverage-profiles` SHALL execute `crates/frost-collections/tests/coverage_profiles.rs` across all `10` isolated rows (`core-only`, `alloc`, `int-set`, `interval`, `prefix`, `mphf`, `filter`, `concurrent`, `succinct`, `lpm`) using `--exclude-from-test` and `--exclude-from-report` and SHALL verify via `cargo tree` that non-`std` rows activate zero `std` on Frost library crates and zero unintended `frost-stored` leakage.

#### Scenario: Isolated profile matrix validates package closures and rejects unexpected mappings
- GIVEN `crates/frost-collections/tests/coverage_profiles.rs` and `verification/shell/coverage.bats`
- WHEN `make coverage-profiles` runs on the clean workspace and against a negative fixture with unexpected `std` or package mappings
- THEN all `10` profiles pass with exact package closure verification on the clean workspace and the negative fixture fails

### Requirement: Matched-scope high coverage receipt frozen before Wave W2/W3 merges
Wave W1 SHALL reach `1000 * covered >= 905 * total` for source lines and regions and `1000 * covered >= 855 * total` for functions on the matched workspace scope (`rustc 1.99.1`, `cargo-llvm-cov 0.9.3`, `aarch64-apple-darwin`) and record a clean measured receipt BEFORE any Wave W2 or Wave W3 production source merges, keeping Apple `aarch64`, Linux `x86_64`, nightly branch, and portable `77/70/77` floors in distinct schemas and paths.

#### Scenario: Exact rational matched-scope coverage clears the planning margin
- GIVEN expanded semantic API and contract tests across low-coverage library modules on a clean Wave W1 revision
- WHEN `make coverage-gate` runs on the matched denominator scope
- THEN lines and regions satisfy `>= 90.5%`, functions satisfy `>= 85.5%`, raw artifacts and SHA-256 hashes are preserved, and cross-target observations remain strictly separated

### Requirement: Five-shard deterministic mutation observation and timeout-inconclusive guard
Priority mutation baselines (`frost-wou.8`) SHALL run five file-scoped shards (`buf`, `publication`, `set-ops`, `plan`, `integer-policy`) deterministically via `cargo mutants`, report `caught / (caught + missed)` in `frost-mutation-observation/v1` separately from `timeout`/`unviable`, mark promotion `inconclusive` while any unclassified timeout remains, and record triage and expiring waivers in `frost-mutation-triage/v2`.

#### Scenario: Unclassified mutation timeout prevents baseline promotion
- GIVEN shard outcome fixtures containing an unclassified `timeout` outcome alongside caught and missed mutants
- WHEN `scripts/mutation-baseline.sh` aggregates `frost-mutation-observation/v1`
- THEN score equals `caught / (caught + missed)`, `timeout` is reported separately, and promotion status is marked `inconclusive` until every timeout is classified in `frost-mutation-triage/v2`
