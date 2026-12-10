# Source coverage policy and baseline tracking

This directory defines the source-coverage denominators, exclusion rules,
scope-tagging requirements, portable adoption floors, scoped ratchet policy,
nightly branch zero-denominator guards, 10-profile isolated facade coverage
matrix, and separate Linux `x86_64` CI baseline contract for
`frost-collections`.

The authoritative observed `aarch64-apple-darwin` all-feature baseline is
recorded in
[`../crate-standards-validation/baseline-coverage.json`](../crate-standards-validation/baseline-coverage.json),
and the six targeted public-API contract tests added at the root are mapped in
[`../crate-standards-validation/api-contracts.md`](../crate-standards-validation/api-contracts.md).

## Denominator and exclusion rules

1. **File-scoped library-source denominator**: library source files under
   `crates/*/src/**/*.rs` of the library packages, compiled with
   `--all-features --locked`. Where inline `#[cfg(test)]` modules reside inside
   `src/` files (such as `crates/frost-integer/src/integer/**`), their lines are
   included in the file-scoped denominator; this is file-scoped library-source
   coverage, not a test-free production-code denominator.
2. **Excluded non-library paths**:
   `--ignore-filename-regex '(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/'`.
   The fuzz packages and the test-support package (`frost-test-support`) are
   harness code, not library source.
   Default `cargo llvm-cov --all-features --locked` runs unit, integration, and
   example test targets (`tests/`, `crates/frost-collections/examples/`); custom
   `harness = false` benchmark targets (`benches/`) do **not** execute in the
   default coverage run. Excluded directories define the filename denominator,
   not the set of executed target kinds.
3. **Conditional compilation (`#[cfg]` and target scope, `CR-COV-1`)**:
   - A coverage percentage is valid only within its exact scope (revision,
     compiler version and commit, LLVM pair, host/build target, features,
     `cargo-llvm-cov` version, executed test selector, and ignore regex). A
     measurement on `aarch64-apple-darwin` does not prove the
     `x86_64-unknown-linux-gnu` baseline on Ubuntu CI.
   - Host `cargo llvm-cov --all-features` on 64-bit targets compiles the
     `#[cfg(target_has_atomic = "ptr")]` (`Arc`) branch in
     `crates/frost-integer/src/integer/mod.rs`. The
     `#[cfg(not(target_has_atomic = "ptr"))]` (`Rc`) branch is verified by
     `make embedded` (`thumbv6m-none-eabi`).
   - Do not add `#[coverage(off)]` to production functions to raise percentages.
     Any future exclusion must be listed in
     [`coverage-policy.json`](coverage-policy.json) with a concrete
     justification (`CR-WAIVE-2`).
4. **Unsafe code coverage (`crates/frost-buf/src/buf.rs`)**:
   - The sole runtime `unsafe` module is `crates/frost-buf/src/buf.rs`
     (historical `6ab0918` baseline: 19/22 functions = 86.364%, 107/121 lines =
     88.430%, 146/165 regions = 88.485%; post-Wave-E4.1 `5b307fa7` observation
     on `2026-12-08`: 24/25 functions = `96.000%`, 125/130 lines = `96.154%`,
     170/177 regions = `96.045%`; Phase E6 `278c8413` baseline on `2026-12-09`:
     29/29 functions = `100.000%`, 194/195 lines = `99.487%`, 329/330 regions =
     `99.697%`).
   - Line/region coverage in `buf.rs` is necessary but never sufficient: changes
     there also require `make miri` (Stacked Borrows and Tree Borrows with
     strict provenance) and `make bounded`.

## Branch coverage zero-denominator guard (`frost-wou.7`)

Stable Rust `1.99.1` reports `branches.count == 0`, so branch coverage is
measured with the pinned nightly (`MIRI_TOOLCHAIN`, default
`nightly-2026-11-08`) via [`scripts/coverage-observe.sh`](../../scripts/coverage-observe.sh)
(`branch` subcommand):

- Runs in a dedicated branch-specific `CARGO_TARGET_DIR` with compiler wrappers
  disabled (`RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= KACHE_DISABLED=1`), no
  `RUSTC_BOOTSTRAP`, and `--branch --workspace --all-features --locked`.
- If either `LLVM_COV` or `LLVM_PROFDATA` is supplied, both must be supplied,
  both versions are recorded, and the observation is tagged as an external LLVM
  tool pair scope (distinct from bundled `llvm-tools-preview`).
- Validates a single LLVM data export (`data | length == 1`) and integer counts
  satisfying `0 <= covered <= count`. Missing or malformed `branches` fields are
  hard errors.
- **Zero-denominator guard (`branches.count > 0`)**: when `branches.count == 0`,
  the raw `branch-summary.json` is preserved untouched, the normalized
  `frost-coverage-observation/v2` record emits `status: "unmeasured"`,
  `reason: "zero_branch_denominator"`, `totals.branches.percent: null`, and the
  driver exits non-zero (`3`). LLVM's zero-denominator percentage is never
  propagated as a passing measurement.
- On command failure, any emitted raw summary is preserved and the companion
  observation records `status: "tool_failed"` and the exact `tool_exit_code`.

## Isolated 10-profile facade coverage matrix (`frost-wou.7`)

Direct unit/integration runs on `frost-core`, `frost-integer`, or `frost-mphf`
pull `frost-stored/std` through their dev-dependencies, which activates
`frost-core/std` even under `--no-default-features`. Isolated-profile
measurements therefore execute only the facade-owned target
[`crates/frost-collections/tests/coverage_profiles.rs`](../../crates/frost-collections/tests/coverage_profiles.rs)
through `scripts/coverage-observe.sh profiles` (or `profile <name>`):

- Uses `--workspace --locked --no-default-features --test coverage_profiles`,
  passing `--exclude-from-test <pkg>` for every workspace member except
  `frost-collections` and `--exclude-from-report <pkg>` for every member outside
  the row's `report_packages` allowlist in
  [`coverage-policy.json`](coverage-policy.json).
- Validates the resolved `cargo tree -p frost-collections -e normal,build,dev`
  closure for Frost library crates before executing: `core-only` forbids `alloc`
  and `std` on Frost libraries; `alloc`, `int-set`, `succinct`, `interval`,
  `lpm`, `prefix`, `mphf`, and `filter` forbid `std` on Frost libraries;
  `succinct` forbids `int-set`; `lpm` forbids `interval`.
- Runs the row's named probe with `--exact` and requires at least one executed,
  passing test case (zero-test execution fails closed).
- Normalizes mapped file paths to `crates/<allowed-pkg>/src/**/*.rs`, rejects
  unexpected mapped files outside `report_packages`, verifies mapped source
  coverage (`lines.count > 0`) exists for each `required_engine_packages` entry,
  and requires positive covered lines (`lines.covered > 0`) for each
  `exercised_engine_packages` entry (facade-only re-exports in
  `frost-collections` may yield zero executable lines).

| Profile | Facade feature (`--no-default-features`) | Report packages (`frost-` prefix) | Forbidden Frost features | Probe function |
| --- | --- | --- | --- | --- |
| `core-only` | *(none)* | `collections`, `core` | `alloc`, `std` | `profile_core_only_probe` |
| `alloc` | `alloc` | `collections`, `core`, `domain`, `stored`, `buf` | `std` | `profile_alloc_probe` |
| `int-set` | `int-set` | `collections`, `core`, `domain`, `integer` | `std` | `profile_int_set_probe` |
| `succinct` | `succinct` | `collections`, `core`, `domain`, `integer` | `std`, `int-set` | `profile_succinct_probe` |
| `interval` | `interval` | `collections`, `core`, `domain`, `interval` | `std`, `lpm` | `profile_interval_probe` |
| `lpm` | `lpm` | `collections`, `core`, `domain`, `interval` | `std`, `interval` | `profile_lpm_probe` |
| `prefix` | `prefix` | `collections`, `core`, `trie` | `std` | `profile_prefix_probe` |
| `mphf` | `mphf` | `collections`, `core`, `mphf` | `std` | `profile_mphf_probe` |
| `filter` | `filter` | `collections`, `core`, `filter` | `std` | `profile_filter_probe` |
| `concurrent` | `concurrent` | `collections`, `core`, `domain`, `stored`, `buf`, `concurrent` | *(none)* | `profile_concurrent_probe` |

## Separate baseline schemas and storage paths

Observations emitted by `scripts/coverage-observe.sh` use schema
`frost-coverage-observation/v2` (recording `kind`, `profile`, `status`,
`reason`, `source_revision`, `source_dirty`, `observed_at`, `host`, `target`,
`rustc_verbose`, `cargo_version`, `cargo_llvm_cov_version`, `llvm_cov_version`,
`llvm_profdata_version`, `argv`, `effective_features`, `executed_test_selector`,
`executed_test_count`, `report_packages`, `ignore_filename_regex`,
`resolved_feature_graph`, `denominator_fingerprint`, `totals`, `files`, and
`raw_artifact` with SHA-256). Distinct targets and measurement modes never share
a baseline file:

- **Apple `aarch64-apple-darwin` all-feature baseline**:
  [`../crate-standards-validation/baseline-coverage.json`](../crate-standards-validation/baseline-coverage.json)
  (frozen at Wave W1 `98f50c19`: `97.669%` lines, `97.370%` regions, `98.333%`
  functions across `143` library files under `scoped_exact_ratchet_enforced`,
  achieving the `>= 90/90/85` target with `> 7` percentage points of margin).
- **Linux `x86_64-unknown-linux-gnu` CI baseline**:
  `verification/coverage/ci-baselines/x86_64-unknown-linux-gnu.json`
  (`status: unmeasured_pending_linux_ci_run`; captured on `ubuntu-24.04` CI,
  never fabricated locally on macOS).
- **Isolated profile baselines**:
  `verification/coverage/profile-baselines/<target>/<profile>.json`
  (clean-tree promotion only).
- **Nightly branch baselines**:
  `verification/coverage/branch-baselines/<target>/<compiler-commit>.json`
  (clean-tree promotion only, requiring `branches.count > 0`).

Comparing two `frost-coverage-observation/v2` records via
`scripts/coverage-observe.sh compare` requires matching kind, profile, target,
compiler commit, tool and LLVM pair versions, ignore regex, features, test
selector, report packages, and canonicalized `resolved_feature_graph` (scope
mismatch exits `4`), checks the `denominator_fingerprint` (unexplained
denominator drift exits `5`), compares exact integer ratios
`candidate.covered * baseline.count >= baseline.covered * candidate.count`, and
for `workspace` observations enforces `1000 * covered >= {905, 905, 855} * count`
on newly added library files.

## Portable adoption floor versus scoped ratchet

`make coverage-gate` distinguishes two mechanisms and writes
`target/coverage/scope-metadata.json` before running `cargo llvm-cov` so both
the scope metadata and `target/coverage/source-summary.json` are preserved even
when a gate fails:

1. **Portable integer adoption floor (`77 / 70 / 77`)**:
   `--fail-under-lines 77 --fail-under-functions 70 --fail-under-regions 77`.
   Used across targets (including Ubuntu CI in
   [`.github/workflows/verification.yml`](../../.github/workflows/verification.yml))
   as a coarse cross-target adoption floor.
2. **Scoped exact non-regression ratchet (`aarch64-apple-darwin`)**:
   When `make coverage-gate` runs with matching target (`aarch64-apple-darwin`),
   compiler (`1.99.1` commit `58cf8f9c35b355199727627d07ae34a4e2846d67`), tool
   (`cargo-llvm-cov 0.9.3`), external LLVM pair (`Homebrew LLVM version 23.1.7`),
   empty `RUSTFLAGS`, and matching ignore regex, it invokes
   `scripts/coverage-observe.sh check-ratchet` to compare
   `target/coverage/source-summary.json` against
   [`../crate-standards-validation/baseline-coverage.json`](../crate-standards-validation/baseline-coverage.json)
   using exact integer cross-products (`c1 * n0 >= c0 * n1`), verify all
   eligible `crates/*/src/**/*.rs` files appear in mapped coverage (unless
   explicitly dispositioned in `coverage-policy.json`), and enforce
   `1000 * covered >= {905, 905, 855} * count` on every newly added library
   source file.

| Metric | Historical Phase E6 baseline (`278c8413`, `0.9.3`) | Active Wave W1 baseline (`98f50c19`, `0.9.3`) | Portable adoption floor (`COVERAGE_MIN_*`) | Scoped ratchet (`aarch64-apple-darwin`, `0.9.3`) | Target ([`CRATES.md`](../../CRATES.md) §5) | Follow-up Beads task |
| --- | --- | --- | --- | --- | --- | --- |
| Lines | 25,198 / 28,828 (`87.408%`) | 28,156 / 28,828 (`97.669%`) | `>= 77%` | `>= 97.668933%` | `>= 90.0%` (**achieved**) | `frost-wou.9` |
| Regions | 39,967 / 45,396 (`88.041%`) | 44,203 / 45,397 (`97.370%`) | `>= 77%` | `>= 97.369870%` | `>= 90.0%` (**achieved**) | `frost-wou.9` |
| Functions | 4,302 / 5,218 (`82.445%`) | 5,131 / 5,218 (`98.333%`) | `>= 70%` | `>= 98.332695%` | `>= 85.0%` (**achieved**) | `frost-wou.9` |
| Instantiations | 32,269 / 46,158 (`69.910%`) | 43,701 / 58,641 (`74.523%`) | Report only | Report only | Report only | Not gated |
| Branches | `0 / 0` on stable 1.99.1 | `0 / 0` on stable 1.99.1 | Nightly `coverage-observe.sh branch` (`count > 0` guard) | Unmeasured | Provisional (set after first nightly CI run) | `frost-wou.7` |
| Isolated profiles (10 rows) | Unmeasured | 10/10 measured locally (`aarch64-apple-darwin`) | `make coverage-profiles` | Local observation recorded | Report per profile | `frost-wou.7` |
| Linux `x86_64` CI baseline | Unmeasured | Pending `ubuntu-24.04` workflow dispatch | `ci-baselines/x86_64-unknown-linux-gnu.json` | Unmeasured | Separate Linux CI baseline | `frost-wou.7` |
| Public API obligations | Unmeasured; catalog linkage only | `137` obligations across `13` packages (`131` public-library; `0` uncovered; `1,298/1,298` curated catalog cases) | Not measured by the source floor | Not measured by the source ratchet | 100% dispositioned, zero `uncovered` (**achieved**) | `frost-wou.6` |

## Commands

```sh
make coverage                                       # Emit target/coverage/source-summary.json + scope-metadata.json
make coverage-gate                                  # Enforce portable floor (77/70/77) + scoped aarch64-apple-darwin ratchet
scripts/coverage-observe.sh list-profiles           # List the 10 canonical isolated facade coverage profiles
scripts/coverage-observe.sh sanitize-raw ...        # Rewrite LLVM summary paths to repo-relative and reject host/worktree leaks
scripts/coverage-observe.sh verify-archive ...      # Verify archived LLVM JSON has no host/worktree paths and reconciled file sums
scripts/coverage-observe.sh check-ratchet ...       # Verify exact integer total ratchet, file-sum reconciliation, and new-file 90.5/90.5/85.5 gate
scripts/coverage-observe.sh validate-workspace ...  # Normalize workspace LLVM JSON bound to a scope-metadata.json producer receipt into v2
scripts/coverage-observe.sh branch                  # Nightly branch coverage with branches.count > 0 guard
scripts/coverage-observe.sh profiles                # Run all 10 isolated facade profiles (or COVERAGE_PROFILE=<name>)
scripts/coverage-observe.sh compare BASE CANDIDATE  # Compare two frost-coverage-observation/v2 records
```
