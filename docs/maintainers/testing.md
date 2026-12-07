---
id: FROST-DOC-MAINTAINER-TESTING
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Testing and verification standards

This guide defines the maintainer testing standards for the Frost workspace
(`Layout F1a` uniform `frost-*` crates under `crates/`; see [`CRATES.md`](../../CRATES.md)) and
ongoing adoption epic `frost-wou` (`frost-wou.6`–`.10`). Every change must
preserve Frost's semantic laws, keep optional verification tooling outside the
library dependency graph, and separate measured baseline numbers from target
thresholds.

Read [design philosophy](../design/philosophy.md),
[architecture](../design/architecture.md), [maintainer notes](guide.md), and
[verification scope](../verification.md) alongside this guide. The primary-source
evaluation and rationale live in the
[Rust verification strategy report](../research/reports/rust-verification-strategy.md).

## 1. Crate-local target layout

Across the `Layout F1a` workspace ([`CRATES.md`](../../CRATES.md) §1), test and
verification targets follow a strict crate-local layout so runtime dependencies
stay separate from verification harnesses:

| Path | Role | Dependency boundary |
| --- | --- | --- |
| `crates/*/src/**/*.rs` | Library implementations (`frost-collections`, `frost-domain`, `frost-core`, `frost-adapters`, `frost-buf`, `frost-stored`, `frost-integer`, and `frost-interval` are `#![no_std]` with additive `alloc` and `std` features; `frost-concurrent` requires `std`); inline `#[cfg(test)]` modules only for private kernel invariants (such as `crates/frost-integer/src/integer/**`) | Production dependencies only (`Cargo.toml` `[dependencies]`) |
| `crates/*/tests/*.rs` | Public API contract, differential, property, exhaustive finite-domain, and concurrency integration suites (`crates/frost-concurrent/tests/concurrent/*.rs` are submodules of `crates/frost-concurrent/tests/concurrent.rs`) | Library public surface plus `[dev-dependencies]` (`proptest`, reference crates) |
| `crates/frost-collections/examples/*.rs` | User-facing executable scenarios with `test = true` and explicit `required-features` | Library public surface |
| `crates/*/benches/*.rs` | Calibrated `harness = false` wall-clock benchmarks sharing `crates/frost-test-support/src/bench.rs` | Library public surface; never run as pass/fail CI speed gates |
| `crates/frost-concurrent/verification/loom` | Standalone `[workspace]` exploring `crates/frost-concurrent/src/concurrent/publication.rs` via `#[path]` under `loom = "=0.7.3"` | Isolated `Cargo.lock`; zero impact on root `Cargo.toml` |
| `crates/frost-{buf,domain,stored,adapters}/verification/kani` | Standalone `[workspace]` packages proving `#![forbid(unsafe_code)]` bounded harnesses over `frost-buf`, `frost-domain`, `frost-stored`, and `frost-adapters` | Isolated `Cargo.lock` files; native helper smoke runs in `make bounded` |
| `crates/frost-core/verification/verus` | Spec-level algebra proofs over `vstd` types (not a Cargo package; does not link to Frost) | Pinned `VERUS_VERSION`; runs via `make verus` |
| `crates/frost-integer/fuzz` | Standalone `[workspace]` (`cargo-fuzz` / `libfuzzer-sys 0.4.13`) with shared differential oracles in [`crates/frost-integer/fuzz/src/lib.rs`](../../crates/frost-integer/fuzz/src/lib.rs) | Isolated `Cargo.lock`; native corpus replay runs in `make fuzz-check` |
| `crates/frost-collections/verification/{domain,int-key}-downstream` | Standalone downstream crates testing `frost::domain` macro hygiene/seals and `IntKey`/`WordCodec` coherence and compile-fail domain separation | Isolated `Cargo.lock` files; run in `make integers` / `make compile-fail-check` / `make doctest-codes` |
| [`scripts/check-compile-fail.sh`](../../scripts/check-compile-fail.sh) | Workspace-owned structured `rustc` JSON compile-fail probe grader (exact Cargo target, normalized relative path, error code, `//^ TARGET(<probe>)` outermost primary span, wrong-span decoy checks, `dep-info` source inventory across `src/**/*.rs`, and `build.rs` `forbid(unexpected_cfgs)` anti-vacuity gates; [ADR-0018](../design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)), covered by [`verification/shell/compile-fail-check.bats`](../../verification/shell/compile-fail-check.bats) and [`verification/shell/check-compile-fail.bats`](../../verification/shell/check-compile-fail.bats) | Runs via `make compile-fail-check` (in `make check`) and `make doctest-codes`; requires `cargo` and `jq` |
| `verification/coverage` | Source-coverage policy ([`coverage-policy.json`](../../verification/coverage/coverage-policy.json)) and denominator documentation ([`README.md`](../../verification/coverage/README.md)) | Executed via `cargo-llvm-cov` (`make coverage`, `make coverage-gate`) |
| `verification/mutation` | Mutation policy and survivor triage ledger ([`survivor-triage.json`](../../verification/mutation/survivor-triage.json), [`README.md`](../../verification/mutation/README.md)) | Executed via `cargo-mutants` and [`.config/mutants.toml`](../../.config/mutants.toml) (`make mutants`) |
| `verification/catalog` | Structural test/proof metadata, contract references, and live benchmark inventory checks across the [root catalog](../../verification/metadata/catalog.json), per-package `<package>/verification/metadata/catalog.json` files, and the four per-package `bench-inventory.json` files ([stored](../../crates/frost-stored/verification/metadata/bench-inventory.json), [facade](../../crates/frost-collections/verification/metadata/bench-inventory.json), [integer](../../crates/frost-integer/verification/metadata/bench-inventory.json), [concurrent](../../crates/frost-concurrent/verification/metadata/bench-inventory.json)); semantic obligation coverage remains unmeasured | Executed via `make catalog` and `make catalog-inventory` |

### Compile-fail probe grader inventory and contract

[`scripts/check-compile-fail.sh`](../../scripts/check-compile-fail.sh) is
workspace-owned verification tooling (Bash 3.2+, `LC_ALL=C`, `set -euo pipefail`,
requiring only `cargo` and `jq`, zero Python; governed by
[ADR-0018](../design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)).
It gates `make compile-fail-check` (part of `make check`) and `make doctest-codes`.

- **Downstream inventory and catalog boundary:** Exercises the isolated
  downstream crates `crates/frost-collections/verification/domain-downstream`
  (`frost_domain_downstream`: 28 unique probes across `no-default`/`all` plus 1
  fail-closed wrong-span decoy `decoy_wrong_span_e0277`) and
  `crates/frost-collections/verification/int-key-downstream`
  (`frost_int_downstream`: 6 probes on `default`) — 60 scheduled compile-fail
  probe runs across 34 unique probes, 3 positive sibling test runs, 1 wrong-span
  decoy rejection, 2 live empty-allowlist `unexpected_cfgs` anti-vacuity gates,
  and 2 compiler `dep-info` source-inventory checks. Positive sibling `#[test]`
  cases live in [`crates/frost-collections/verification/metadata/catalog.json`](../../crates/frost-collections/verification/metadata/catalog.json)
  via `isolated[]`, while `scripts/check-compile-fail.sh` and the downstream
  `build.rs` + `[lints.rust] unexpected_cfgs = "forbid"` hooks own negative
  compile-fail probe completeness outside `CR-META-4` `syn` discovery.
- **Structured JSON grader and CLI exit contract:** Exposes `--grade-json`,
  `--grade-decoy-json`, `--check-unexpected-cfgs-json`,
  `--check-source-inventory`, and `--validate-probe-name`, plus default
  full-schedule execution (`scripts/check-compile-fail.sh [project-root]`).
  Subcommands return `0` on pass (empty stdout), `1` on clean grading, gate, or
  inventory mismatch (empty stdout, stderr diagnostic), and `2` on usage,
  probe-name validation, source/marker, JSON parse, I/O, or `jq` tool errors
  (empty stdout, stderr diagnostic). Default full-schedule mode exits `0` on
  success and non-zero otherwise, propagating raw non-zero `cargo` exit codes
  (such as `42`, `101`, or `127`) from `dep-info` or positive-sibling runs.
  Grading enforces exact Cargo `target.name`, normalized relative file path
  (`\` to `/`), expected error code (or `null` for `compile_error!`), outermost
  primary span line (`//^ TARGET(<probe>)` inline on the target line, or a
  standalone `//^ TARGET(<probe>)` line marking the line above it, walking
  `.expansion.span` to callsite), offending needle text in top-level message,
  primary-message span labels, and direct `children[].message` entries (not
  child span labels or grandchildren), optional forbidden substring vetoes
  across recursive `diag_text` (e.g. `recursion limit`), unconditional
  recursive `unexpected_cfgs` vetoes, fail-closed decoy rejection
  (`//^ ACTUAL(<probe>)` matches and `//^ TARGET(<probe>)` cleanly fails),
  compiler `dep-info` source inventory across `src/**/*.rs` (`find` runs
  without `-L`, so symlinked directories under `src/` are not traversed), and
  test-profile `--emit=metadata` `unexpected_cfgs` checks.
- **Maintenance contract and Bats coverage:** Any addition, removal, or rename
  of a compile-fail probe or downstream `src/**/*.rs` file must update
  `schedule_probe` in `scripts/check-compile-fail.sh`, keep
  `domain-downstream/build.rs` and `int-key-downstream/build.rs` identical,
  keep the cargo stubs in
  [`verification/shell/compile-fail-check.bats`](../../verification/shell/compile-fail-check.bats)
  and [`verification/shell/check-compile-fail.bats`](../../verification/shell/check-compile-fail.bats)
  synchronized, keep positive sibling catalog records valid, and pass both
  `make compile-fail-check` and `make shell-check`. CI
  (`.github/workflows/ci.yml` `shell-tooling`) runs both Bats suites via
  `make shell-check` on `ubuntu-latest` (Bash 5.x) only; Bash 3.2 compatibility
  is verified manually on macOS via `make SHELL=/bin/bash shell-check` (note
  that the committed `E1` `R7` receipt `de99ee4.json` predates
  `check-compile-fail.bats`).

## 2. Public API semantic obligations beyond percentages

Line, region, and function coverage measure whether a line executed during a
test run; they do **not** prove that Frost's semantic contracts held. Every
public type and capability implementation must satisfy explicit semantic
obligations:

1. **Representative retention**:
   - Map and set construction from iterators or entries retains the **first**
     equivalent key/element representative; map construction retains the **last**
     value without replacing the stored key.
   - Set `union` and `intersection` retain the **left** representative.
   - Tests must use composite keys whose `Eq`/`Ord`/`Hash` inspect an identifier
     while carrying a distinct observable tag (as in
     [`crates/frost-stored/tests/api_contracts.rs`](../../crates/frost-stored/tests/api_contracts.rs) and
     [`crates/frost-integer/fuzz/src/lib.rs`](../../crates/frost-integer/fuzz/src/lib.rs)),
     never only primitive integers where all equal values are identical.
2. **Ownership and drop accounting**:
   - Consuming transitions (`freeze`, `thaw`, `into_vec`, `into_map`, `into_set`,
     `into_inner`), partial iteration (`into_iter`, `drain`), and fallible
     constructors (`try_from_unique`, `try_from_sorted_unique`, `try_freeze_with`)
     must drop each consumed element exactly once and preserve rejected inputs
     when promised by `Rejected`.
   - Use non-`Clone` tracked values with per-element `Cell` drop counters and
     zero-sized types (`ZST`).
3. **Iterator laws**:
   - Verify ascending order (for ordered and integer families), `DoubleEndedIterator`
     front/back interleaving, exact `size_hint` / `ExactSizeIterator::len` at
     every prefix, `FusedIterator` stability after `None`, and agreement between
     `next()`, `count()`, and `fold()`.
4. **Feature additivity and profile isolation**:
   - Enabling an optional backend or framework feature must never alter an
     ordinary family's representation, hasher, bounds, or `freeze`/`thaw`
     partner.
   - Verify under `--no-default-features` (core-only), `--no-default-features --features alloc`,
     each isolated feature (`make features`), and bare-metal targets (`make embedded`).
5. **Encoded integer invariants (`int-set`)**:
   - Checked `IntKey` round-trip and monotonicity validation, representation-independent
     `Eq` and exact `Hasher` event sequences across `Sorted`, `Dense`, `Roaring`,
     for all five policy modes (`Auto` plus four explicit representation
     candidates: `Sorted`, `Dense`, `Roaring`, and `Chunked`), `IntSetLimits`
     inheritance (minimum for commutative ops, left for difference), and
     immutable container sharing across versions.

## 3. Source coverage denominators, exclusions, and ratchet policy

Coverage is measured with `cargo-llvm-cov` (`0.9.1` validated on
`aarch64-apple-darwin` with Rust `1.99.1`) over `crates/*/src/**/*.rs` using:

```sh
CARGO_TARGET_DIR=target/coverage cargo llvm-cov --workspace --all-features --locked \
  --json --summary-only \
  --ignore-filename-regex '(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/' \
  --output-path target/coverage/source-summary.json
```

This exclusion regex is a **file-scoped library-source denominator** over
`crates/*/src/**/*.rs` (excluding `fuzz/` and `frost-test-support/`
in addition to `tests/`, `benches/`, `examples/`, and `verification/`; the
historical `6ab0918` pre-split baseline below used
`(^|/)(tests|benches|examples|verification)/`)—not a test-free production-code
denominator. Because `cargo llvm-cov --workspace --all-features --locked`
compiles the library targets with `cfg(test)`, inline `#[cfg(test)]` modules
inside `crates/*/src/**/*.rs` (such as unit test modules under
`crates/frost-integer/src/integer/**`) remain in the denominator
and numerator unless refactored or filtered separately. Default
`cargo llvm-cov --workspace --all-features --locked` runs unit, integration,
and example test targets; custom `harness = false` benchmark targets (`benches/`)
do not execute in the default coverage run. Every `make coverage` and
`make coverage-gate` run writes `target/coverage/scope-metadata.json` recording
the host target, compiler/tool versions, exclusion regex, and active
enforcement mode (preserving `source-summary.json` and `scope-metadata.json`
even when the gate fails).

### Measured baseline, portable adoption floor, and scoped ratchet

The authoritative pre-split `aarch64-apple-darwin` baseline at commit
`6ab0918dbbf655894d8d3176b81091bd28899c5f` is recorded in
[`verification/crate-standards-validation/baseline-coverage.json`](../../verification/crate-standards-validation/baseline-coverage.json):

| Metric | Observed `aarch64-apple-darwin` baseline (`6ab0918`) | Post-`api_contracts.rs` same-scope observation | Portable adoption floor (`COVERAGE_MIN_*`) | Scoped ratchet (`aarch64-apple-darwin`) | Target ([`CRATES.md`](../../CRATES.md) §5) |
| --- | --- | --- | --- | --- | --- |
| Lines | 7,089 / 9,183 (`77.197%`) | `79.157%` (`7,269 / 9,183`) | `77%` (`--fail-under-lines 77`, below baseline) | `>= 77.196994%` | `>= 90.0%` |
| Functions | 1,343 / 1,894 (`70.908%`) | `73.759%` (`1,397 / 1,894`) | `70%` (`--fail-under-functions 70`, below baseline) | `>= 70.908131%` | `>= 85.0%` |
| Regions | 11,067 / 14,230 (`77.772%`) | `79.431%` (`11,303 / 14,230`) | `77%` (`--fail-under-regions 77`, below baseline) | `>= 77.772312%` | `>= 90.0%` |
| Instantiations | 5,434 / 8,602 (`63.171%`) | Report only | Report only | Report only | Report only (not gated) |
| Branches | `UNMEASURED` on stable `1.99.1` | Nightly diagnostic (`make coverage-branch`) | Unmeasured | Unmeasured | Provisional (set after first measurement) |

- **No fabricated attainment or cross-target assumption (`CR-COV-1`)**: Do not
  report the `90%` line / `85%` function / `90%` region targets as achieved
  while the codebase is at the `77.197%` / `70.908%` / `77.772%` baseline (or
  the `79.157%` / `73.759%` / `79.431%` post-test observation recorded in
  [after-coverage.json](../../verification/crate-standards-validation/after-coverage.json)), and do not claim that a macOS baseline
  proves the `x86_64-unknown-linux-gnu` baseline on Ubuntu CI.
- **Portable adoption floor vs. scoped ratchet**: `77 / 70 / 77` is a coarse
  portable integer adoption floor **below** the `aarch64-apple-darwin` baseline
  used across targets (including `ubuntu-latest` CI). When `make coverage-gate`
  runs on `aarch64-apple-darwin` with the matching compiler (`rustc 1.99.1`),
  tool (`cargo-llvm-cov 0.9.1`), target, and live workspace exclusion regex
  `(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`,
  it additionally enforces an exact `jq -e` non-regression comparison against
  [`verification/crate-standards-validation/baseline-coverage.json`](../../verification/crate-standards-validation/baseline-coverage.json).
  Reorganization epic `frost-wlt` closed on 2026-11-14; open issue `frost-c7b`
  tracks re-recording the exact-ratchet baseline for the workspace layout on
  `aarch64-apple-darwin`. Follow-up Beads tasks `frost-wou.6` through
  `frost-wou.10` own raising the floor toward the `CRATES.md` §5 targets as
  subsystem tests land (beginning with
  [`crates/frost-stored/tests/api_contracts.rs`](../../crates/frost-stored/tests/api_contracts.rs),
  mapped in
  [`verification/crate-standards-validation/api-contracts.md`](../../verification/crate-standards-validation/api-contracts.md)).
- **Exclusions**: Never sprinkle `#[coverage(off)]` on production functions to
  inflate percentages. Target-specific branches (such as the non-atomic `Rc`
  branch in `crates/frost-integer/src/integer/mod.rs`) are verified by `make embedded`
  (`thumbv6m-none-eabi`) and documented in
  [`verification/coverage/README.md`](../../verification/coverage/README.md).

## 4. Mutation testing and survivor triage

Mutation testing runs via `make mutants` using
[`.config/mutants.toml`](../../.config/mutants.toml). It mutates only
`crates/*/src/**/*.rs` with `--all-features --locked`.

- **Denominator**: `Killed / (Killed + Survived + Timeout)`, excluding
  unviable (non-compiling) mutants.
- **Survivor triage**: Every surviving mutant in a reviewed module must be
  classified in [`verification/mutation/survivor-triage.json`](../../verification/mutation/survivor-triage.json)
  as `test-gap` (must be killed by a new test), `equivalent-mutant`,
  `performance-fast-path`, `defensive-overflow-guard`, or `diagnostic-only`.
  See [`verification/mutation/README.md`](../../verification/mutation/README.md)
  for the per-tier score targets (`>= 90%` for Tier 1 kernels and unsafe
  storage, `>= 85%` for Tier 2 families/adaptive profiles, `>= 75%` for Tier 3
  delegation wrappers).

## 5. Deterministic reproducibility, seeds, and fuzzing

- **No timing assertions or sleeps**: Correctness tests must never call
  `thread::sleep` or assert wall-clock durations. Concurrency tests use explicit
  barriers or deterministic schedule exploration ([`crates/frost-concurrent/tests/publication_model.rs`](../../crates/frost-concurrent/tests/publication_model.rs)
  and [`crates/frost-concurrent/verification/loom/src/lib.rs`](../../crates/frost-concurrent/verification/loom/src/lib.rs)).
- **Nextest profile ([`.config/nextest.toml`](../../.config/nextest.toml))**:
  `retries = 0` is mandatory in all profiles (`default`, `ci`, `mutants`).
- **Property tests (`proptest 1.12`)**:
  Commit any `.proptest-regressions` file (such as `crates/frost-integer/tests/integer_sets.proptest-regressions` and `crates/frost-interval/tests/tree.proptest-regressions`)
  to Git so discovered counterexamples replay deterministically before random
  generation on every `make test` and `make nextest` run. Override case counts in
  deep nightly runs with `PROPTEST_CASES=1024`.
- **Isolated fuzzing ([`crates/frost-integer/fuzz`](../../crates/frost-integer/fuzz/README.md))**:
  `make fuzz-check` replays the checked-in seed corpus deterministically on
  stable Rust `1.99.1`. `make fuzz-smoke` runs bounded `libFuzzer` exploration
  on `nightly-2026-11-08` using an ephemeral working corpus directory
  (`target/fuzz-corpus`) so tracked seed files are never mutated in place.

## 6. Gate tiers and Make commands

| Tier | When to run | Make targets / workflows | Tooling failure policy |
| --- | --- | --- | --- |
| **Tier 1: PR / pre-review gate** | Every code or doc change before review; every pull request | `make check` (includes `compile-fail-check` via `scripts/check-compile-fail.sh`), `make shell-check` (runs `compile-fail-check.bats` and `check-compile-fail.bats` alongside shell lint/format checks), `make nextest`, `make fuzz-check`, `make coverage-gate` (use `make test-group-list` / `make test-group` for focused catalog development runs; CI runs [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) and [`.github/workflows/verification.yml`](../../.github/workflows/verification.yml)) | Missing required tools (`cargo`, `jq`, `cargo-nextest`, `cargo-llvm-cov` in coverage job) fail the command with a non-zero exit code. |
| **Tier 2: Nightly / deep exploration** | Scheduled nightly CI or after touching set kernels, adaptive promotion, or integer storage | `make coverage-branch`, `make fuzz-smoke`, `PROPTEST_CASES=1024 make test`, `make bounded`, `make loom`, `make mutants`, `make miri` (includes `make doctest-codes` and `make miri-survey`; not on push or pull request) | Each optional Make target checks its tool version first (`"$(CARGO)" <tool> --version` or `"$(VERUS)" --version`) and exits non-zero if absent—never faking a skip or pass. |
| **Tier 3: Release candidate gate** | Before tagging or completing a milestone ([`releasing.md`](releasing.md)) | `make verify`, `make embedded`, `make doctest-codes`, `make miri`, `make bounded`, `make loom`, `make coverage-gate`, `make fuzz-smoke`, `make shell-check`, `make tools-check`, `make verus`, and `make kani` ([`.github/workflows/proofs.yml`](../../.github/workflows/proofs.yml)) | Any unrun or blocked gate (such as `make kani`, where Kani 0.68.0 compiles Rust 1.99.1 edition 2024 but two harnesses exhaust host memory/time under open issue `frost-k4n`, or `make verus` when the pinned Verus binary is absent under open issue `frost-v3s`) must be recorded as an open gate, never a pass. |
