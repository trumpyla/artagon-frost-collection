---
id: FROST-DOC-MAINTAINER-TESTING
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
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
| `crates/*/src/**/*.rs` | Library implementations (`frost-collections`, `frost-domain`, `frost-core`, `frost-adapters`, `frost-buf`, `frost-stored`, `frost-integer`, `frost-interval`, `frost-trie`, and `frost-mphf` are `#![no_std]` with additive `alloc` and `std` features; `frost-concurrent` requires `std`); inline `#[cfg(test)]` modules only for private kernel invariants (such as `crates/frost-integer/src/{integer,succinct}/**`) | Production dependencies only (`Cargo.toml` `[dependencies]`) |
| `crates/*/tests/*.rs` | Public API contract, differential, property, exhaustive finite-domain, and concurrency integration suites (`crates/frost-concurrent/tests/concurrent/*.rs` are submodules of `crates/frost-concurrent/tests/concurrent.rs`) | Library public surface plus `[dev-dependencies]` (`proptest`, reference crates) |
| `crates/frost-collections/examples/*.rs` | User-facing executable scenarios with `test = true` and explicit `required-features` | Library public surface |
| `crates/*/benches/*.rs` | Calibrated `harness = false` wall-clock benchmarks sharing `crates/frost-test-support/src/bench.rs` | Library public surface; never run as pass/fail CI speed gates |
| `crates/frost-concurrent/verification/loom` | Standalone `[workspace]` exploring `crates/frost-concurrent/src/concurrent/publication.rs` via `#[path]` under `loom = "=0.7.3"` | Isolated `Cargo.lock`; zero impact on root `Cargo.toml` |
| `crates/frost-{buf,domain,stored,adapters,integer,interval,trie,mphf}/verification/kani` | Isolated Kani harnesses over storage, domain, adapter, ranked, succinct, LPM, prefix-trie, and MPHF operations | Each package owns its lockfile. `make bounded` exercises native helpers. Proof execution uses `make kani`. |
| `crates/frost-core/verification/verus` | Spec-level algebra proofs over `vstd` types (not a Cargo package; does not link to Frost) | Pinned `VERUS_VERSION`; runs via `make verus` |
| `crates/frost-{integer,interval,trie,mphf}/fuzz` | Isolated fuzz targets and checked-in regression corpora for integer/succinct, interval/LPM, prefix-trie, and MPHF operations | `make fuzz-check` replays all four workspaces on stable Rust |
| `crates/frost-collections/verification/{domain,int-key,profile,exotic}-downstream` | Facade-only consumers for macro hygiene, codecs, profiles, exotic engines, privacy and feature boundaries | Each has an isolated `Cargo.lock` and compiling sibling controls |
| [`scripts/check-compile-fail.sh`](../../scripts/check-compile-fail.sh) | Workspace-owned structured `rustc` JSON compile-fail probe grader (exact Cargo target, normalized relative path, error code, `//^ TARGET(<probe>)` outermost primary span, wrong-span decoy checks, `dep-info` source inventory across `src/**/*.rs`, and `build.rs` `forbid(unexpected_cfgs)` anti-vacuity gates; [ADR-0018](../design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)), covered by [`verification/shell/compile-fail-check.bats`](../../verification/shell/compile-fail-check.bats) and [`verification/shell/check-compile-fail.bats`](../../verification/shell/check-compile-fail.bats) | Runs via `make compile-fail-check` (in `make check`) and `make doctest-codes`; requires `cargo` and `jq` |
| `verification/coverage` | Source-coverage policy ([`coverage-policy.json`](../../verification/coverage/coverage-policy.json)) and denominator documentation ([`README.md`](../../verification/coverage/README.md)) | Executed via `cargo-llvm-cov` (`make coverage`, `make coverage-gate`) |
| `verification/mutation` | Mutation policy and survivor triage ledger ([`survivor-triage.json`](../../verification/mutation/survivor-triage.json), [`README.md`](../../verification/mutation/README.md)) | Executed via `cargo-mutants` and [`.config/mutants.toml`](../../.config/mutants.toml) (`make mutants`) |
| `verification/catalog` | Validates catalog discovery, contract linkage and benchmark inventory names for seven owning crates. [CRATES.md §6](../../CRATES.md#6-test-and-benchmark-metadata) lists per-owner counts. | `make catalog` and `make catalog-inventory` |

### Compile-fail probe grader inventory and contract

[`scripts/check-compile-fail.sh`](../../scripts/check-compile-fail.sh) is
workspace-owned verification tooling (Bash 3.2+, `LC_ALL=C`, `set -euo pipefail`,
requiring only `cargo` and `jq`, zero Python; governed by
[ADR-0018](../design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)).
It gates `make compile-fail-check` (part of `make check`) and `make doctest-codes`.

- **Downstream inventory and catalog boundary.** At E4, the three consumers ran
  180 structured runs across 134 probes, plus 15 positive siblings, one
  wrong-span decoy, three `unexpected_cfgs` checks, three `dep-info` inventory
  checks, and four dependency-graph checks. Phase E5
  adds `exotic-downstream` for privacy, `SnapshotStore` admission and rejection,
  and feature isolation. Phase E6 extends that consumer with `MayContain`,
  `StaticFunction`, and `Prefiltered` capability firewalls. The integer probes
  keep `roaring-0_12` and `succinct` isolated. Positive sibling `#[test]`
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
  the downstream `build.rs` allowlist readers synchronized,
  keep the cargo stubs in
  [`verification/shell/compile-fail-check.bats`](../../verification/shell/compile-fail-check.bats)
  and [`verification/shell/check-compile-fail.bats`](../../verification/shell/check-compile-fail.bats)
  synchronized, keep positive sibling catalog records valid, and pass both
  `make compile-fail-check` and `make shell-check`. CI
  (`.github/workflows/ci.yml` `shell-tooling`) runs both Bats suites via
  `make shell-check` on `ubuntu-latest` (Bash 5.x) only; Bash 3.2 compatibility
  is checked on macOS with `make SHELL=/bin/bash shell-check`.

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
6. **Exotic frozen index invariants (`prefix`, `mphf`, `succinct`, `lpm`)**:
   - UTF-8 character-boundary safety vs raw binary byte preservation on `Prefix`
     tries, exact `0..N` bijection plus mandatory stored-key verification (`0`
     false positives) on `Mphf`, `universe_len <= u32::MAX` capacity checks and
     `<= 9` rank / `<= 20` select probe ceilings on `FrozenRankSelectBitSet`
     plus `EF-SELECT` parity without `roaring` on `EliasFano`, canonical zero
     host-bit `BitPrefix` specificity and disjoint-interval compilation parity
     on `Lpm`, all `6 x 6 = 36` `FrozenBimap` side pairs, and the 6 E5 formal
     model laws (`76/76` finite-model tests in
     `crates/frost-core/tests/formal_models/`, adding `prefix.rs`,
     `elias_fano.rs`, `mphf.rs`, and `lpm.rs`).

## 3. Source coverage denominators, exclusions, and ratchet policy

Use the pinned `cargo-llvm-cov 0.9.3` to measure `crates/*/src/**/*.rs` with
the workspace toolchain and the following scope:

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
  infer attainment of the `90%` line / `85%` function / `90%` region targets
  from the historical macOS baseline or the later [same-scope observation](../../verification/crate-standards-validation/after-coverage.json).
  Each host and source denominator needs its own measurement.
- **Portable adoption floor vs. scoped ratchet**: `77 / 70 / 77` is a coarse
  portable integer adoption floor **below** the `aarch64-apple-darwin` baseline
  used across targets (including `ubuntu-latest` CI). When `make coverage-gate`
  runs on `aarch64-apple-darwin` with the matching compiler (`rustc 1.99.1`),
  tool (`cargo-llvm-cov 0.9.3`), target, and live workspace exclusion regex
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
- **Isolated fuzzing ([`crates/frost-integer/fuzz`](../../crates/frost-integer/fuzz/README.md), [`crates/frost-interval/fuzz`](../../crates/frost-interval/fuzz/README.md), `crates/frost-trie/fuzz`, `crates/frost-mphf/fuzz`)**:
  `make fuzz-check` replays all four workspaces deterministically on
  stable Rust `1.99.1`. `make fuzz-smoke` runs bounded `libFuzzer` exploration
  on `nightly-2026-11-08` using an ephemeral working corpus directory
  (`target/fuzz-corpus`) so tracked seed files are never mutated in place.

## 6. Gate tiers and Make commands

### E4 host verification at `5b307fa7`

| Gate | Verified result | Scope |
| --- | --- | --- |
| `make zero-alloc` | 6/6 debug and release runs | `zero_alloc_queries` checked 186 hot paths and `interval_zero_alloc` checked 12. Each passed 50/50 measured runs with zero allocated bytes, allocations and reallocations. Deliberate fresh allocations and reallocations triggered the failure controls. Both profiles also ran `int_bridge`. |
| `make bench-footprint` | 3/3 tests in debug and 3/3 in release | Exact integer payloads and dense budget boundaries, zero rank bytes, and retained interval slack |
| `make test-examples` | 13/13 examples, including `profiles.rs` and `interval.rs` | A separate exact run of `interval_readme_scenario` passed 1/1 with `--no-default-features --features interval`. |
| `make loom` | 6/6 models | In addition to the two writer-count models, `T-LIB-109` through `T-LIB-112` cover competing publications, equal values with distinct allocation identities, update retries and reader survival after store drop. |
| `make isolated-harnesses` | 12/12 verified | Registered Cargo harness manifests, lockfiles and dependency isolation |
| `make shell-check` | Bash 5: 175/175 with `FROST_REQUIRE_KACHE_TEST=1`; Bash 3.2: 175/175 (`SHELL_TEST_BASH=/bin/bash` in the run record) | Use `SHELL=/bin/bash` to select the macOS interpreter in Make. |

The catalog and benchmark inventory totals are in [CRATES.md §6](../../CRATES.md#6-test-and-benchmark-metadata).
At Phase E5 base `03e7344c`, the workspace adds 6 E5 formal model tests (`76/76`
in `crates/frost-core/tests/formal_models/`), extends `make zero-alloc` to 10
debug/release runs (adding `frost-trie` `zero_alloc` and `frost-interval`
`lpm_zero_alloc`), reaches 18 benchmark targets / 4,885 registered cases across
7 inventories, and passes measure-only `make coverage-gate` on
`aarch64-apple-darwin` at `86.68%` lines (`23,395 / 26,991`), `87.24%` regions
(`36,536 / 41,880`), and `81.70%` functions (`4,064 / 4,974`), with
`crates/frost-buf/src/buf.rs` at `96.15%` lines (`125 / 130`), `96.05%` regions
(`170 / 177`), and `96.00%` functions (`24 / 25`).
The following evidence updates apply to these host results.

- `frost-k4n` awaits the CI Kani proof results. Native helper tests exercise a different gate.
- The overnight CI mutation run caught all eight historical `frost-m8d`
  mutants. [Mutation evidence](../../verification/mutation/README.md#current-host-and-frost-m8d-status)
- `frost-c7b` awaits the Stage E6-INT-3 refresh on `aarch64-apple-darwin` with
  `scoped_exact_ratchet_enforced` and `cargo-llvm-cov 0.9.3`.
- `G5-p3-cal` stays `[spike-required]` until the paired native `aarch64` and
  `x86_64` cold-cache calibration runs. A3 permits single-host local
  `T45` and `T65` closure while the ranked and `Prefiltered` crossovers
  remain provisional. [Dated waiver](../design/decisions.md#coverage-pin-and-crossover-waiver-2026-12-09)

### Gate tiers

| Tier | When to run | Make targets / workflows | Tooling failure policy |
| --- | --- | --- | --- |
| **Tier 1: PR / pre-review gate** | Every code or doc change before review; every pull request | `make check` (includes `compile-fail-check` via `scripts/check-compile-fail.sh`), `make shell-check` (runs `compile-fail-check.bats` and `check-compile-fail.bats` alongside shell lint/format checks), `make nextest`, `make fuzz-check`, `make coverage-gate` (use `make test-group-list` / `make test-group` for focused catalog development runs; CI runs [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) and [`.github/workflows/verification.yml`](../../.github/workflows/verification.yml)) | Missing required tools (`cargo`, `jq`, `cargo-nextest`, `cargo-llvm-cov` in coverage job) fail the command with a non-zero exit code. |
| **Tier 2: Nightly / deep exploration** | Scheduled nightly CI or after touching set kernels, adaptive promotion, or integer storage | `make coverage-branch`, `make fuzz-smoke`, `PROPTEST_CASES=1024 make test`, `make bounded`, `make loom`, `make mutants`, `make miri` (includes `make doctest-codes` and `make miri-survey`; not on push or pull request) | Each optional Make target checks its tool version first (`"$(CARGO)" <tool> --version` or `"$(VERUS)" --version`) and exits non-zero if absent—never faking a skip or pass. |
| **Tier 3: Release candidate gate** | Before tagging or completing a milestone ([`releasing.md`](releasing.md)) | `make verify`, `make embedded`, `make doctest-codes`, `make miri`, `make bounded`, `make loom`, `make coverage-gate`, `make fuzz-smoke`, `make shell-check`, `make tools-check`, `make verus`, and `make kani` ([`.github/workflows/proofs.yml`](../../.github/workflows/proofs.yml)) | Record each unrun or blocked gate and its prerequisite. Track pending Kani proof results under `frost-k4n` and a missing pinned Verus binary under `frost-v3s`. |
