---
id: FROST-DOC-ADR-0018
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# ADR-0018: Build-and-test workflow dispositions and compile-fail probe inventory

Decision date: 2026-12-07. Indexed in
[decisions.md](../decisions.md#build-and-test-workflow-dispositions-and-compile-fail-inventory-2026-12-07).

Resolves four open maintainer decisions tracked under `frost-tce` — three open
decisions from [build-and-test-workflow.md](../proposals/build-and-test-workflow.md)
and one from `frost-tce` (formal compile-fail probe inventory): keeps
host-shared local `kache` while deferring CI rollout until Linux runner
measurements exist, retains Frost's native `harness = false` benchmarks and
per-package benchmark inventories while deferring any single-target Criterion
pilot, retains named fixtures plus `proptest` over parameterized-test proc
macros, and establishes formal ownership, maintenance, JSON grading, and Bats
coverage contracts for `scripts/check-compile-fail.sh`. Links to
[CRATES.md](../../../CRATES.md) rather than duplicating workspace rosters.

## Context

- `[verified]` [build-and-test-workflow.md](../proposals/build-and-test-workflow.md)
  implemented local Makefile workflow entry points (`make build` targeting the
  facade, `make build-cached`, `make bench-build-cache`, `make test-group-list`,
  `make test-group`, `make bench-profile`, `make integer-ab`) and left three
  maintainer decisions open: CI `kache` rollout, adopting a benchmark framework
  such as Criterion, and adopting a parameterized-test macro dependency.
- `[verified]` Local host-shared `kache` integration is active in `Makefile`
  (`FROST_KACHE ?= auto`, `make build-cached`, `make bench-build-cache`),
  `scripts/kache-build.sh`, `.config/kache.toml`, and
  [build-cache.md](../../maintainers/build-cache.md). Archived `aarch64-apple-darwin`
  Hyperfine evidence in
  [facade results](../../../verification/archive/build-cache/2026-11-29-facade/README.md)
  and
  [catalog results](../../../verification/archive/build-cache/2026-11-29-catalog/README.md)
  shows warm restores save time while cold fills add overhead; no Linux CI
  runner measurement exists yet.
- `[verified]` Frost benchmarks run as `harness = false` targets backed by
  [`crates/frost-test-support/src/bench.rs`](../../../crates/frost-test-support/src/bench.rs)
  and `FROST_BENCH_LIST=1`, validated by `make catalog-inventory` via
  [`verification/catalog`](../../../verification/catalog/README.md) against the
  four per-package `<package>/verification/metadata/bench-inventory.json` files
  (`frost-stored`, `frost-collections`, `frost-integer`, and
  `frost-concurrent`; 7 targets, 922 named cases) alongside the paired
  `make integer-ab` harness ([benchmarks.md](../../maintainers/benchmarks.md)).
- `[verified]` Catalog-based test selection (`scripts/test-group.sh`) joins
  `frost-verification-catalog/1` records with Cargo workspace metadata and
  `cargo-nextest` discovery. `proptest`, `proptest-state-machine`, and
  `exhaust` are already workspace dev-dependencies
  ([agent-testing.md](../../maintainers/agent-testing.md)); `criterion`,
  `divan`, `gungraun`, `rstest`, `linkme`, and `trybuild` are unadopted and
  excluded from production normal dependency graphs by `make feature-isolation`.
- `[verified]` `scripts/check-compile-fail.sh` (1,072 lines, Bash 3.2+,
  requires `cargo` and `jq`, zero Python) gates `make compile-fail-check`
  (part of `make check`) and `make doctest-codes`. It runs 60 structured
  compile-fail probe invocations across 34 unique probes (`28` on
  `frost_domain_downstream` across `no-default`/`all`, `6` on
  `frost_int_downstream` on `default`), 3 positive sibling test runs, 1
  fail-closed wrong-span decoy (`decoy_wrong_span_e0277`), 2 live
  empty-allowlist `unexpected_cfgs` anti-vacuity gates, and 2 compiler
  `dep-info` source-inventory checks. Positive sibling `#[test]` items in both
  isolated downstream crates are registered via `isolated[]` in
  `crates/frost-collections/verification/metadata/catalog.json`, whereas
  negative compile-fail probes sit outside `syn`-based `CR-META-4` structural
  discovery and previously lacked a documented ownership, maintenance, and
  shell-test inventory contract across `TOOLS.md`, `CRATES.md`, and
  `docs/maintainers/testing.md`.
- `[not checked]` Live `samply` capture (`make bench-profile`) and Linux
  (`x86_64-unknown-linux-gnu`) runner reproduction of the build-and-test
  workflow timings and `kache` fill/restore measurements remain unexecuted and
  are tracked in a follow-up Beads task.

## Decision

1. **CI `kache` rollout (defer to Linux-gated follow-up):**
   - Keep host-shared local `kache` (`FROST_KACHE ?= auto`, `make build-cached`,
     `make bench-build-cache`, `scripts/kache-build.sh`) for developer builds
     and `git coworktree` worktrees under `CR-DEP-3` (degrades cleanly when
     absent; never commit `build.rustc-wrapper = "kache"` in
     `.cargo/config.toml`; bypasses `miri`, `miri-survey`, `kani`, `coverage`,
     `coverage-gate`, `coverage-branch`, and `fuzz-smoke`).
   - Do not enable `kache` in `.github/workflows/` now. Defer CI `kache`
     enablement to a follow-up task gated on a Linux runner measurement proving
     net wall-time benefit inclusive of cache fill, upload, and restore cost.
2. **Benchmark framework (keep native harness and per-package inventories):**
   - Keep Frost's native `harness = false` benchmark harness
     (`crates/frost-test-support/src/bench.rs`), same-executable A/B harness
     (`make integer-ab`), and per-package
     `<package>/verification/metadata/bench-inventory.json` inventories
     validated by `make catalog-inventory` (`verification/catalog`) as the
     default benchmark framework.
   - Do not add `criterion`, `divan`, or `gungraun` to workspace manifests.
     Defer any optional single-target Criterion pilot—which must run beside its
     native control and compare compile cost, runtime overhead,
     `FROST_BENCH_LIST=1` inventory compatibility, and raw-sample export—to a
     low-priority follow-up task.
3. **Parameterized tests (retain named fixtures and `proptest`):**
   - Retain named data fixtures (shared fixture loaders and oracles in
     `tests/support/` or `crates/frost-test-support`) and the existing
     `proptest`, `proptest-state-machine`, and `exhaust` dev-dependencies as
     standard test-authoring patterns.
   - Do not add a parameterized-test proc-macro dependency (such as `rstest` or
     `rstest_reuse`) unless a future review demonstrates independently
     discoverable `cargo-nextest` cases, preserved stable
     `frost-verification-catalog/1` case IDs (`CR-META-1`, `CR-META-4`), and
     acceptable compile-time and dependency cost.
4. **`scripts/check-compile-fail.sh` formal inventory, maintenance contract, and Bats coverage:**
   - **Ownership:** Workspace verification tooling (`owner_crate: workspace`),
     co-owned with the isolated downstream crates
     `crates/frost-collections/verification/domain-downstream` and
     `crates/frost-collections/verification/int-key-downstream`.
   - **Runtime and portability contract:** Executable Bash 3.2+ (`LC_ALL=C`,
     `set -euo pipefail`), requiring only `cargo` (`CARGO`) and `jq` (`JQ`),
     zero Python, with trap-based temporary directory cleanup on `EXIT`/`INT`/`TERM`.
   - **Structured JSON grading and CLI contract:**
     - Exposes CLI subcommands `--grade-json`, `--grade-decoy-json`,
       `--check-unexpected-cfgs-json`, `--check-source-inventory`, and
       `--validate-probe-name`, plus default full-schedule mode
       `scripts/check-compile-fail.sh [project-root]`.
     - Subcommand exit codes are fail-closed: `0` pass (empty stdout), `1`
       clean grading/gate/inventory failure or mismatch (empty stdout, stderr
       diagnostic), `2` usage, probe-name validation, source/marker, parse,
       I/O, or `jq` tool error (empty stdout, stderr diagnostic). Default
       full-schedule mode (`scripts/check-compile-fail.sh [project-root]`)
       exits `0` on success and non-zero otherwise, propagating raw non-zero
       `cargo` exit codes (such as `42`, `101`, or `127`) from `dep-info` or
       positive-sibling runs.
     - Grades exact Cargo `target.name`, normalized relative path (`\` to `/`),
       expected error code (or `null` for `compile_error!`), outermost primary
       span line (`//^ TARGET(<probe>)` inline on the target line, or a
       standalone `//^ TARGET(<probe>)` line marking the line above it,
       walking `.expansion.span` to callsite), offending diagnostic needle text
       across top-level message, primary-message span labels, and direct
       `children[].message` entries (not child span labels or grandchildren),
       optional forbidden substring veto across recursive `diag_text` (such as
       `recursion limit`), unconditional recursive `unexpected_cfgs` veto
       across `.children[]`, fail-closed wrong-span decoy rejection
       (`//^ ACTUAL(<probe>)` matches while `//^ TARGET(<probe>)` cleanly
       fails), test-profile `--emit=metadata` `unexpected_cfgs` checks,
       compiler-backed `dep-info` source inventory across `src/**/*.rs` (`find`
       runs without `-L`, so regular files and file symlinks are discovered
       while symlinked directories under `src/` are skipped), and live
       empty-allowlist anti-vacuity gates enforced by identical downstream
       `build.rs` scripts and `[lints.rust] unexpected_cfgs = "forbid"`.
   - **Maintenance co-update contract:** Adding, removing, or renaming a
     compile-fail probe or downstream source file requires updating the
     declarative `schedule_probe` table in `scripts/check-compile-fail.sh`,
     keeping both downstream `build.rs` files synchronized, keeping the cargo
     stubs in `verification/shell/compile-fail-check.bats` and
     `verification/shell/check-compile-fail.bats` synchronized, maintaining
     positive sibling test records in
     `crates/frost-collections/verification/metadata/catalog.json`, and passing
     both `make compile-fail-check` and `make shell-check`.
   - **Shell test coverage:** Covered by both
     [`verification/shell/compile-fail-check.bats`](../../../verification/shell/compile-fail-check.bats)
     (core JSON grader, live `build.rs` + `rustc` completeness, and full
     production-schedule stub run) and
     [`verification/shell/check-compile-fail.bats`](../../../verification/shell/check-compile-fail.bats)
     (CLI arity/flag validation, missing-path and marker-parser edge cases,
     CRLF/Windows-path/multiline-span/nested-expansion/child-`unexpected_cfgs`
     JSON grading, `dep-info` escaping/symlink/error paths, and stub-`cargo`
     failure modes), discovered automatically by `make shell-check`. CI
     (`.github/workflows/ci.yml` `shell-tooling`) runs `make shell-check` on
     `ubuntu-latest` (Bash 5.x) only; Bash 3.2 compatibility is verified
     manually on macOS via `make SHELL=/bin/bash shell-check` (note that the
     committed `E1` `R7` receipt `de99ee4.json` predates
     `check-compile-fail.bats`).
- **Open empirical items (`not checked`):** Live `samply` capture
  (`make bench-profile`) and Linux runner reproduction of the workflow and
  `kache` measurements remain `not checked` and are tracked in a follow-up
  Beads task rather than claimed as verified.
- **Scope, safety, and semantics:** Makes zero production Rust or `Cargo.toml`
  changes; preserves `CR-BOUND-3` (`unsafe` confined solely to
  `crates/frost-buf/src/buf.rs`), additive features (`CR-DEP-1`), optional tool
  isolation (`CR-DEP-3`), and all semantic laws.
- **Supersession:** Resolves the open review decisions in
  [build-and-test-workflow.md](../proposals/build-and-test-workflow.md)
  (updated to `status: partial` with
  `superseded_by: docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md`,
  preserving its implemented local workflow notes and archived macOS timings
  while superseding its open RFC decisions). Supersedes no earlier ADR.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Enable `kache` in CI immediately | Wire `kache` and cache upload/restore into `.github/workflows/ci.yml` without Linux timings | Archived evidence is macOS-only and shows cold fills add 2–9 s; CI net speedup is unmeasured (`not checked`) |
| Adopt `criterion` across benchmark targets now | Replace or duplicate Frost's `harness = false` benchmarks with Criterion | Adds dependency and compile cost and disrupts `FROST_BENCH_LIST=1` inventory checks without proven need; a low-priority single-target pilot is safer |
| Adopt `rstest` / `rstest_reuse` for parameterized tests | Generate parameterized test cases via proc-macro attributes | Proc-macro generated cases complicate `syn`-based `CR-META-4` discovery and stable `CR-META-1` catalog IDs; named fixtures and `proptest` already fit `make test-group` |
| Leave `scripts/check-compile-fail.sh` uninventoried or replace with `trybuild` | Keep the grader undocumented in standards or add a `trybuild` dev-dependency | Leaving a 1,072-line `make check` gate undocumented invites drift; `trybuild` adds a dependency and lacks Frost's `forbid(unexpected_cfgs)` + `dep-info` anti-vacuity checks |

## Consequences and verification

- **Co-updates required:**
  [build-and-test-workflow.md](../proposals/build-and-test-workflow.md),
  [TOOLS.md](../../../TOOLS.md), [CRATES.md](../../../CRATES.md),
  [testing.md](../../maintainers/testing.md),
  [`verification/shell/check-compile-fail.bats`](../../../verification/shell/check-compile-fail.bats),
  [decisions.md](../decisions.md), [docs/README.md](../../README.md), and
  Beads follow-up tasks (Linux CI `kache` benchmark + live `samply` / Linux
  reproduction, and optional low-priority single-target Criterion pilot).
- **Verification gates:** `make doc-links`, `make doc-check`,
  `make shell-check` (Bash 5.x in `ubuntu-latest` CI; Bash 3.2 verified manually
  on macOS via `make SHELL=/bin/bash shell-check`), `make compile-fail-check`,
  and `make check`. Tested commit SHAs belong in `frost-receipt/v1` JSON
  receipts rather than prose.
