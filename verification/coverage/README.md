# Source coverage policy and baseline tracking

This directory defines the source-coverage denominators, exclusion rules,
scope-tagging requirements, portable adoption floors, and scoped ratchet policy
for `frost-collections`. The authoritative observed baseline on
`aarch64-apple-darwin` is recorded in
[`../crate-standards-validation/baseline-coverage.json`](../crate-standards-validation/baseline-coverage.json),
and the six targeted public-API contract tests added at the root are mapped in
[`../crate-standards-validation/api-contracts.md`](../crate-standards-validation/api-contracts.md).

## Denominator and exclusion rules

1. **File-scoped library-source denominator**: library source files under
   `crates/*/src/**/*.rs` of the library packages, compiled with `--all-features --locked`. Where inline
   `#[cfg(test)]` modules reside inside `src/` files (such as `crates/frost-integer/src/integer/**`),
   their lines are included in the file-scoped denominator; this is file-scoped
   library-source coverage, not a test-free production-code denominator.
2. **Excluded non-library paths**:
   `--ignore-filename-regex '(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/'`.
   The fuzz package and the test-support package (`frost-test-support`) are harness code, not
   library source.
   Default `cargo llvm-cov --all-features --locked` runs unit, integration, and
   example test targets (`tests/`, `crates/frost-collections/examples/`); custom `harness = false`
   benchmark targets (`benches/`) do **not** execute in the default coverage run.
   Excluded directories define the filename denominator, not the set of executed
   target kinds.
3. **Conditional compilation (`#[cfg]` and target scope, `CR-COV-1`)**:
   - A coverage percentage is valid only within its exact scope (revision,
     compiler version, host/build target, features, `cargo-llvm-cov` version,
     and ignore regex). A measurement on `aarch64-apple-darwin` does not prove
     the `x86_64-unknown-linux-gnu` baseline on Ubuntu CI.
   - Host `cargo llvm-cov --all-features` on 64-bit targets compiles the
     `#[cfg(target_has_atomic = "ptr")]` (`Arc`) branch in `crates/frost-integer/src/integer/mod.rs`.
     The `#[cfg(not(target_has_atomic = "ptr"))]` (`Rc`) branch is verified by
     `make embedded` (`thumbv6m-none-eabi`).
   - Do not add `#[coverage(off)]` to production functions to raise percentages.
     Any future exclusion must be listed in [`coverage-policy.json`](coverage-policy.json)
     with a concrete justification (`CR-WAIVE-2`).
4. **Unsafe code coverage (`crates/frost-buf/src/buf.rs`)**:
   - The sole runtime `unsafe` module is `crates/frost-buf/src/buf.rs` (relocated
     from `crates/frost-collections-core/src/adaptive/seq/buf.rs`; historical
     `6ab0918` baseline: 19/22 functions = 86.364%, 107/121 lines = 88.430%,
     146/165 regions = 88.485%; post-Wave-E4.1 `5b307fa7` observation on
     `2026-12-08`: 24/25 functions = `96.000%`, 125/130 lines = `96.154%`,
     170/177 regions = `96.045%`; current Phase E6 `278c8413` baseline on
     `2026-12-09`: 29/29 functions = `100.000%`, 194/195 lines = `99.487%`,
     329/330 regions = `99.697%`).
   - Line/region coverage in `buf.rs` is necessary but never sufficient: changes
     there also require `make miri` (Stacked Borrows and Tree Borrows with
     strict provenance) and `make bounded`.

## Portable adoption floor versus scoped ratchet

`make coverage-gate` distinguishes two mechanisms and writes
`target/coverage/scope-metadata.json` before running `cargo llvm-cov` so both
the scope metadata and `target/coverage/source-summary.json` are preserved even
when a gate fails:

1. **Portable integer adoption floor (`77 / 70 / 77`)**:
   `--fail-under-lines 77 --fail-under-functions 70 --fail-under-regions 77`.
   Because `77 / 70 / 77` is **below** the `aarch64-apple-darwin` `6ab0918`
   baseline (`77.197% / 70.908% / 77.772%`) and runs across host targets
   (including `ubuntu-latest` in [`.github/workflows/verification.yml`](../../.github/workflows/verification.yml)),
   it is a coarse cross-target **adoption floor**, not an exact non-regression
   check against `6ab0918`.
2. **Scoped exact non-regression ratchet (`aarch64-apple-darwin`)**:
   When `make coverage-gate` runs with matching target (`aarch64-apple-darwin`
   with no conflicting `CARGO_BUILD_TARGET`), compiler (`1.99.1` via
   `"${RUSTC:-rustc}" -vV` with no conflicting `RUSTUP_TOOLCHAIN` and empty
   `RUSTFLAGS` and `CARGO_ENCODED_RUSTFLAGS`), tool (`cargo-llvm-cov 0.9.3`), and ignore regex, it
   additionally compares `target/coverage/source-summary.json` against
   [`../crate-standards-validation/baseline-coverage.json`](../crate-standards-validation/baseline-coverage.json)
   using `jq -e` and fails if any of the three percentages drops below the
   recorded Phase E6 `278c8413` workspace baseline (`87.408% / 82.445% / 88.041%`).

Any scope mismatch uses only the portable floor and records
`portable_adoption_floor_only_cross_target`; it does not pass the exact
ratchet. The catalog targets validate structural metadata and benchmark
inventories, not the completeness of semantic API obligations.

| Metric | Historical single-package baseline (`6ab0918`, `0.9.1`) | Current Layout F1a Phase E6 baseline (`278c8413`, `0.9.3`) | Portable adoption floor (`COVERAGE_MIN_*`) | Scoped ratchet (`aarch64-apple-darwin`, `0.9.3`) | Target ([`CRATES.md`](../../CRATES.md) §5) | Follow-up Beads task |
| --- | --- | --- | --- | --- | --- | --- |
| Lines | 7,089 / 9,183 (`77.197%`) | 25,198 / 28,828 (`87.408%`) | `>= 77%` (below baseline) | `>= 87.408075%` | `>= 90.0%` | `frost-c7b` (`closed`), `frost-wou.9` |
| Regions | 11,067 / 14,230 (`77.772%`) | 39,967 / 45,396 (`88.041%`) | `>= 77%` (below baseline) | `>= 88.040797%` | `>= 90.0%` | `frost-c7b` (`closed`), `frost-wou.9` |
| Functions | 1,343 / 1,894 (`70.908%`) | 4,302 / 5,218 (`82.445%`) | `>= 70%` (below baseline) | `>= 82.445381%` | `>= 85.0%` | `frost-c7b` (`closed`), `frost-wou.9` |
| Instantiations | 5,434 / 8,602 (`63.171%`) | 32,269 / 46,158 (`69.910%`) | Report only | Report only | Report only | Not gated |
| Branches | `0 / 0` on stable 1.99.1 | `0 / 0` on stable 1.99.1 | Nightly diagnostic (`make coverage-branch`) | Unmeasured | Provisional (set after first measurement) | `frost-wou.7` |
| Doctests & isolated profiles | Unmeasured | Unmeasured | Unmeasured | Unmeasured | Report per profile | `frost-wou.7` |
| Public API obligations | Unmeasured; inventory incomplete | Unmeasured; catalog linkage only | Not measured by the source floor | Not measured by the source ratchet | 100% dispositioned, zero `uncovered` | `frost-wou.6` |

## Phase E6 exact baseline recording and `frost-c7b` resolution

On `2026-12-09` (Stage E6-INT-3b under maintainer decision `A1`),
`make coverage-gate` ran on the complete 12-library-crate Phase E6 workspace
revision `278c84133248d53eeb61ff07c28442891faa4a83` (`aarch64-apple-darwin`,
`rustc 1.99.1`, `cargo-llvm-cov 0.9.3`, `--workspace --all-features --locked`,
ignore regex `(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`)
and recorded [`baseline-coverage.json`](../crate-standards-validation/baseline-coverage.json)
across `143` instrumented library files (`ratchet_mode = "scoped_exact_ratchet_enforced"`,
`exit 0`):

- **Current workspace exact-ratchet baseline (`278c8413`, `source-summary.json` SHA-256 `48a237a3...dbe77`)**:
  - **Lines**: `25,198 / 28,828` (`87.408075%`)
  - **Regions**: `39,967 / 45,396` (`88.040797%`, `5,429` uncovered)
  - **Functions**: `4,302 / 5,218` (`82.445381%`)
  - **Instantiations**: `32,269 / 46,158` (`69.909875%`, report-only)
  - **Sole `unsafe` module (`crates/frost-buf/src/buf.rs`)**: `194 / 195` lines
    (`99.487179%`), `329 / 330` regions (`99.696970%`), `29 / 29` functions
    (`100.000000%`).
- **Historical `2026-12-08` Post-Wave-E4.1 observation (`5b307fa7`)**:
  `20,414 / 23,722` lines (`86.055139%`), `31,890 / 36,805` regions
  (`86.645836%`), `3,556 / 4,403` functions (`80.763116%`), `buf.rs`
  `125 / 130` lines (`96.153846%`). At that time the `0.9.1` pin forced
  `portable_adoption_floor_only_cross_target`; decision `A1` (`2026-12-09`)
  updated the pin to `cargo-llvm-cov 0.9.3` and resolved `frost-c7b`.
- **Host `llvm-tools-preview` workaround**:
  When `1.99.1-aarch64-apple-darwin` does not have the `rustup`
  `llvm-tools-preview` component installed locally, bare `make coverage-gate`
  prompts interactively to mutate the global toolchain and exits non-zero when
  declined. Pointing `LLVM_COV` and `LLVM_PROFDATA` at an installed compatible
  LLVM binary pair (for example Homebrew `/opt/homebrew/opt/llvm/bin/llvm-cov`
  and `/opt/homebrew/opt/llvm/bin/llvm-profdata`, LLVM `23.1.7` with `rustc`
  LLVM `23.1.1`) executes non-interactively without altering `rustup` state.

## Commands

```sh
make coverage         # Emit target/coverage/source-summary.json + scope-metadata.json
make coverage-gate    # Enforce portable floor (77/70/77) + scoped aarch64-apple-darwin ratchet
make coverage-branch  # Nightly branch-coverage JSON summary (+nightly-2026-11-08 --branch)

# Non-interactive host run when rustup llvm-tools-preview is absent on 1.99.1-aarch64-apple-darwin:
LLVM_COV=/opt/homebrew/opt/llvm/bin/llvm-cov \
  LLVM_PROFDATA=/opt/homebrew/opt/llvm/bin/llvm-profdata \
  make coverage-gate
```
