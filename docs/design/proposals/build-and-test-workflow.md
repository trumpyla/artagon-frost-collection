---
id: FROST-DOC-PROPOSAL-BUILD-WORKFLOW
kind: proposal
status: partial
owner_crate: workspace
superseded_by: docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md
updated: 2026-12-07
---

# Build cost, test selection, and runtime measurements

Status: **partial** — the local Makefile workflow entry points below are
implemented, and the open review decisions are resolved by
[ADR-0018](../adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)
(`2026-12-07`); Linux CI `kache` benchmarking, live `samply` capture, Linux
reproduction, and any optional Criterion pilot remain deferred to follow-up
Beads tasks.

The proposed workflow uses the existing Makefile and verification catalog.
Developers can opt into compiler caching, select tests by their catalog
metadata, and compare collection operations against a named baseline.

| Question | Entry point | Evidence to review |
| --- | --- | --- |
| Does compiler caching help this workload? | `make bench-build-cache` | Elapsed build time and cache events for fresh Cargo targets, including the first fill |
| Which cases carry this metadata? | `make test-group-list TEST_TAG=hash` | Catalog ID, package, target kind, binary, and fully qualified test name |
| Do those cases execute? | `make test-group TEST_TAG=hash` | Agreement with nextest discovery, followed by a successful run of those cases |
| Where does an operation spend CPU time? | `make bench-profile BENCH=ordered_sets` | A samply capture of the compiled benchmark and its own case output |
| Did a kernel improve? | Existing native benchmark or `make integer-ab` | Serial comparisons on the same inputs and flags, including raw samples and counterexamples |

## Cargo target selection

`make build` builds the supported facade and its default dependencies. The
previous command built every workspace member (five members at the time of the
pre-`Layout F1a` comparison below; now the `Layout F1a` workspace in
[`CRATES.md`](../../../CRATES.md)). Use `cargo build --workspace
--locked` when developing every member. The workspace gate still tests them all.

The core and concurrent manifests declare the features needed by entire test
targets. Cargo can skip linking and launching an empty executable when its
crate-level `cfg` is false. Tests with different feature requirements in the
same file keep their individual conditions. To run a gated target explicitly,
enable its required features or use `--all-features`.

With default features disabled, core starts nine test binaries instead of 25.
In the `alloc` profile it starts 17 instead of 25. Nextest discovery returned
identical binary-qualified case names and ignored flags in all nine comparisons.
The core profiles covered no defaults, `alloc`, defaults and all features. The
concurrent profiles covered no defaults, defaults, `int-set`, `arc-swap-1`
and all features. The all-feature
runs still discover 258 core cases and 26 concurrent cases.

On an Apple M2 Pro with Rust and Cargo 1.99.1, fresh facade builds took
0.84–1.44 s. The previous workspace build took 5.05–5.79 s. Each build used
a fresh Cargo target and build directory. For the `--no-default-features --tests` comparison against the pre-`Layout F1a`
monolithic core package at snapshot `3313025` (whose targets now live across
`frost-core`, `frost-stored`, and `frost-adapters` under `Layout F1a`), the
same primed target directory ran `cargo test --locked --no-default-features
--tests` against that historical package before and after adding manifest
gates. The six runs took 0.67–1.09 s with the manifest gates and 1.46–4.42 s
before. Both commands ran the same two cases.

Both comparisons used a working-tree snapshot based on `3313025`, the workspace
lockfile, offline Cargo, disabled incremental compilation and empty compiler
wrappers. These timings isolate target selection, before the changes to core
test dependencies below. Hyperfine 2.0.0 ran each comparison in baseline, candidate,
candidate, baseline order. The OS scheduled the processes. Each build block
had one sample and each test block had three. See the
[individual wall times](../../../verification/archive/comparisons/cargo-target-selection.csv).

## Build cache

The opt-in cached build compiles the facade with `int-set`. The baseline for a
cache comparison must compile the same features with the same incremental setting.
An ordinary second `cargo build` in the same target directory can finish
before Cargo calls the compiler. Use a fresh target for every timed build and
check for local hits on the warm repeat. Each range below covers two builds
on arm64 macOS. Both cold fills added time and both warm restores saved time.

| Workload | Plain | Cold fill | Warm restore | Local hits per warm build |
| --- | ---: | ---: | ---: | ---: |
| Facade with `int-set` | 5.66–7.01 s | 12.09–15.76 s | 3.95–4.58 s | 20 |
| Isolated catalog tool | 3.65–3.77 s | 5.62–6.30 s | 1.41–1.88 s | 9 |

Reproduction and per-round data are in the
[build cache guide](../../maintainers/build-cache.md),
[facade results](../../../verification/archive/build-cache/2026-11-29-facade/README.md),
and [catalog results](../../../verification/archive/build-cache/2026-11-29-catalog/README.md).

## Test metadata and inputs

The package catalog already ties a stable ID to the source case, contract,
feature requirements, tags, kind, cost, and oracle. Reuse that record for
selection. A second attribute or tag registry would require the same case to
be maintained in two places. The selector joins catalog targets to Cargo's
workspace metadata. Before execution it compares the requested cases with
the cases that nextest can actually run under the selected profile.

Tag filters identify an area of behavior. Kind distinguishes how a case
checks that behavior. For a small data table, give each regression that needs
independent selection its own named test. The tests can share fixture loading
and the oracle. Give a generated property a separate ID, describe its input
domain, and preserve any failing proptest seed. Selecting the property runs
its generated inputs together. The ordinary full-suite gates still exercise
cases outside a developer's selection. For example,
`make test-group TEST_TAG=hash TEST_KIND=property` selects the generated
representative-retention test. A developer can also replay the duplicate-heavy
JSON fixture independently with `make test-group TEST_ID=T-HASH_SET_OPS-006`.
Adding `TEST_FEATURES=default` runs that same case with the package defaults.
The core tests use the optional Borsh, Arbitrary, Rayon and Schemars dependencies
when their adapter feature is active. Removing their unconditional dev-dependency
entries reduced the default core test graph from 64 to 50 distinct package versions.
The all-feature core graph fell from 97 to 95. For integer tests the counts
are 38 under defaults and 88 with all features. These counts include normal,
build and dev dependencies.
An explicit package-qualified feature can select an adapter test. For example,
`make test-group TEST_ID=T-BITMAP_PERFORMANCE-001 TEST_FEATURES=frost-adapters/fixedbitset-0_5`
runs the fixed-bitset boundary test.
See the [catalog guide](../../../verification/catalog/README.md).

## Runtime performance

The existing harness records per-operation samples and checks the expected
answer before timing. Use a profiler to find where to investigate. Compiler
cache hit counts, whole-process elapsed times, and samples collected under
a profiler each answer a different question from an uninstrumented kernel
comparison.

The integer change under review counts a mixed Dense/Chunked intersection
against borrowed dense words. The previous kernel built temporary containers
from those words before counting. A standard-library set supplies the
reference count for both operand orders. The regression suite covers partial
words, missing chunks, array, bitmap, and full containers, and the last
word in the `u64` domain. A first implementation regressed on a dense window
with very few set bits opposite a long array. The revision uses the existing
probe-cost estimate to choose which side to scan. Across the ten original
mixed cases, the baseline-to-revision median ratios ranged from 2.96 to 9.60
on Apple arm64. The 15 Dense/Dense control ratios ranged from 0.979 to 1.013.
See the [runtime experiment](../../../verification/integer-optimizations/mixed-count/README.md).

## Verification snapshot (2026-11-30 review)

Counts below reflect the pre-`Layout F1a` proposal review snapshot on
`2026-11-30` (superseded by later `Layout F1a` workspace receipts):

- The shell gate passed 53 checks. An additional Bats regression verified
  that a contending benchmark leaves the owner's guard intact. The catalog
  gate passed 16 tool tests and validated 419 case records.
- Workspace `make check` passed, including Clippy, rustdoc, assertions and
  the live inventory of all seven benchmark targets. `make nextest` ran
  369 tests with zero failures or skips. The locked `make integers` gate
  passed its debug, release, concurrent and downstream checks.
- Running the group `TEST_TAG=hash TEST_KIND=property` in the workspace
  executed the representative-retention property and skipped the seven other
  tests in its binary. An exact-ID trial executed each new case separately.
- The coverage gate passed on arm64 macOS with rustc 1.99.1,
  cargo-llvm-cov 0.9.1 and Homebrew LLVM 23.1.6 report tools. The source-only
  report measured 81.40% lines, 75.78% functions, and 81.97% regions.
- The separate fuzz replay needs `libfuzzer-sys`, which was unavailable from
  both the local registry cache and the network. A live samply capture and
  Linux reproduction also remain open.

## Decisions (resolved in `ADR-0018`)

Resolved on `2026-12-07` in
[ADR-0018](../adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)
(alongside formal `scripts/check-compile-fail.sh` inventory and Bats coverage;
live `samply` capture and Linux runner reproduction remain `not checked` and
tracked in a follow-up Beads task):

- **Cache rollout (decided in `ADR-0018`).** Keep local host-shared `kache`
  (`FROST_KACHE ?= auto`, `scripts/kache-build.sh`) for developer builds and
  worktrees. Defer CI `kache` enablement to a follow-up task gated on a Linux
  runner measurement proving net wall-time benefit including cache fill and
  restore cost.
- **Benchmark framework (decided in `ADR-0018`).** Keep Frost's native
  `harness = false` benchmark harness, `make integer-ab`, and per-package
  `<package>/verification/metadata/bench-inventory.json` inventories as
  default. Defer any optional single-target Criterion pilot (comparing compile
  cost, runtime, inventory compatibility, and raw-sample export beside its
  native control) to a low-priority follow-up task.
- **Test authoring (decided in `ADR-0018`).** Retain named data fixtures and
  the existing `proptest` dev-dependency as standard. Do not add a
  parameterized-test proc-macro dependency unless a future review proves
  independently discoverable cases and preserved stable catalog IDs.
