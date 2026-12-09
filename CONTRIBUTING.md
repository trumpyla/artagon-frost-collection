# Contributing

Install Rust 1.99.1 with Clippy and rustfmt, GNU Make 3.81+, and Bash 3.2+.
Feature, example, and package discovery uses `jq` 1.6+. These are development
tools, separate from the library dependency graph; normal builds and checks
do not require Python.

```sh
rustup toolchain install 1.99.1 --profile minimal --component clippy,rustfmt
make check
```

`make check` runs `doc-links` and `doc-check` (front matter, index coverage,
stale-name scan, and `@spec:` validation) alongside Rust formatting, lints,
rustdoc, tests, examples, and catalog checks. CI enforces both `make doc-check`
and `make receipt-check` with full git ancestry; run `make receipt-check`
locally when adding or updating phase receipts.

Read [the design philosophy](docs/design/philosophy.md) before changing a public
family or feature. Use [the maintainer guide](docs/maintainers/guide.md) to find
the relevant implementation, invariants, and tests. [CRATES.md](CRATES.md)
states where code, tests, benchmarks, and verification harnesses go, which
dependencies may reach which build, the public API obligations a change must
cover, and the metadata every test and benchmark needs.

## Changes that are easy to review

A pull request should explain the concrete problem, the changed behavior, the
contracts retained, and the checks executed. Include a regression test for a
bug or a new public guarantee. Keep unrelated formatting and dependency updates
separate from semantic changes. There is no requirement to add tests for prose
edits or tests that only repeat an implementation.

Use the existing naming and capability traits. Prefer a private kernel over a
new public abstraction when only an implementation changes. New public methods
need rustdoc with ownership, panic, complexity, feature, and concurrency details
where relevant. Compile-fail examples are part of the API contract. List the
public obligations the change adds or alters and the tests that assert them.
Quote a coverage number only with its revision, toolchain, target, features,
and exclusions; the measured baseline and targets are in
[CRATES.md](CRATES.md#measured-baseline-and-targets).

For a performance change, provide correct answers and a fair native baseline,
then raw measurements with the compiler, CPU, flags, workload shape, and what is
timed. Preserve regressions. See [benchmark guidance](docs/maintainers/benchmarks.md).

## Verification scopes

| Command | Purpose |
| --- | --- |
| `make` or `make build` | Build the facade library and its default dependencies. Use `cargo build --workspace --locked` for every member. |
| `make build-cached` | Require `kache` explicitly and build the facade with `int-set` (or the catalog with `FROST_BUILD_WORKLOAD=catalog`) using `kache`'s shared host store ([build caching](docs/maintainers/build-cache.md)) |
| `make bench-build-cache` | Measure plain, cold, and warm rebuilds with Hyperfine and `jq` ([build caching](docs/maintainers/build-cache.md)) |
| `make bench-profile` | Record an optimized benchmark (`BENCH=ordered_sets` default) with `samply` and `jq` ([benchmark guidance](docs/maintainers/benchmarks.md)) |
| `make test-group-list` | List catalog case IDs matching `TEST_TAG`, `TEST_KIND`, `TEST_AREA`, `TEST_COST`, or `TEST_ID` |
| `make test-group` | Execute matching catalog cases (optionally limited by `TEST_FEATURES`) |
| `make check` | Formatting, `doc-links`, `doc-check`, lints, rustdoc, all-feature tests and examples, catalog and benchmark-inventory validation |
| `make zero-alloc` | Check query allocations in debug and release, including fresh allocation and reallocation controls |
| `make bench-footprint` | Check deterministic integer, interval, and exotic footprint bounds in debug and release |
| `make bench-sota` and `make perf-ab` | Run paired exactness-checked comparisons with `AB_ROUNDS >= 3`; set `FROST_BENCH_LIST=1` to list cases |
| `make bench-callgrind` | Run the selected benchmark under Callgrind; requires Valgrind |
| `make doc-links` | Check relative Markdown links and anchors across active docs |
| `make doc-check` | Validate `rules.json`, YAML front matter, index coverage, stale crate names, and `@spec:` references (runs in `make check` and CI) |
| `make receipt-check` | Validate committed `frost-receipt/v1` phase receipts and git ancestry (runs in CI with full git history) |
| `make verify` | Complete host checks, profiles, features, integers, examples, and package |
| `make profiles` | Core-only, alloc-only, and default profiles |
| `make features` | Each optional integration independently |
| `make integers` | Integer profile in debug/release and a separate downstream codec crate |
| `make examples` | Execute every example program |
| `make test-examples` | Execute all configured facade example tests, including `profiles` and `interval` |
| `make embedded` | Core and alloc-compatible bare-metal compilation, including integer storage with and without pointer atomics |
| `make doctest-codes` | Verify `compile_fail` doctest error codes across the workspace with `MIRI_TOOLCHAIN` |
| `make miri` | Pinned-nightly ownership and aliasing diagnostics (runs `doctest-codes` and `miri-survey`) |
| `make miri-survey` | Full 88-shard 32-bit Miri planner matrix in isolated processes |
| `make package` | Copy each member's `cargo package --list` file set into a fresh scratch workspace and build and test it with all features (requires `jq`; [CRATES.md](CRATES.md) CR-DEP-5) |
| `make bounded` | Exhaustive finite collections and retry model |
| `make loom` | Explore six publication models using the isolated lockfile |
| `make kani` | Bounded symbolic proof harnesses; requires Kani |
| `make verus` | Spec-level algebra proofs with the pinned `VERUS_VERSION` release; requires Verus |
| `make catalog` | Catalog tool tests and structural metadata check |
| `make catalog-inventory` | Exact benchmark case names against the inventory, without timing |
| `make nextest` | Tests through cargo-nextest; requires cargo-nextest |
| `make coverage` | Source coverage summary and scope record; requires cargo-llvm-cov |
| `make coverage-gate` | Portable adoption floor plus the exact-scope ratchet with `cargo-llvm-cov 0.9.3` ([coverage policy](verification/coverage/README.md)) |
| `make coverage-branch` | Nightly branch-coverage diagnostic |
| `make fuzz-check` | Deterministic replay of the fuzz seed corpus on stable |
| `make fuzz-smoke` | Bounded libFuzzer run; requires cargo-fuzz and `FUZZ_TOOLCHAIN` |
| `make mutants` | Mutation testing; requires cargo-mutants |
| `make integer-ab` | Time `AB_BASELINE` against the working tree in one paired executable (`verification/integer-optimizations/ab-harness/`) |
| `make shell-check` | ShellCheck, shfmt, and Bats behavior tests for shell/Make changes |
| `make tools-check` | Optional ast-grep rule tests, production scan, and optional `ck`/`qmd` status |
| `make search-index` | Refresh the ignored local tgrep index |
| `make semantic-index` | Refresh the ignored local `ck` semantic code index (requires `ck`) |

The [testing standard](docs/maintainers/testing.md) assigns these targets to
pull-request, nightly, and release tiers. `make help` is read-only and runs no
Cargo commands. `all` is the default build
target; the broader release-review entry point is `verify`. Miri, embedded,
and formal tools are explicit targets and fail when prerequisites are absent.
`make -j check` may run independent checks concurrently; Cargo manages its
artifact locks. Keep benchmark measurements serial.

The Makefile delegates Rust freshness and compilation to Cargo. Command targets
are phony, metadata discovery happens only inside recipes, and compound recipes
stop on failures even with GNU Make 3.81. When optional `kache` is installed on
`PATH`, standard Make builds auto-enable it via `RUSTC_WRAPPER`
(`FROST_KACHE=auto`, sharing the host store across git worktrees); set
`FROST_KACHE=0` to disable caching or `FROST_KACHE=1` to require `kache`
([build caching](docs/maintainers/build-cache.md)). Override executable paths
with `CARGO=...`, `JQ=...`, `KACHE=...`, or `SHELL=...`; set
`MIRI_TOOLCHAIN=...` and
`EMBEDDED_TARGET=...` and `EMBEDDED_NO_ATOMICS_TARGET=...` explicitly for
diagnostic variants. The default embedded scope requires both
`thumbv7em-none-eabihf` and `thumbv6m-none-eabi`; install them with
`rustup target add thumbv7em-none-eabihf thumbv6m-none-eabi` before that gate.
`make clean` calls Cargo clean and does not remove verification evidence.

Shell changes use the Artagon shell-authoring, shell-testing, and shell-linting
guidance. The link checker is an executed Bash script with BSD/GNU `find`,
`mktemp`, and `rm`; it preserves filenames with spaces/newlines, checks percent
encoded local paths, and propagates discovery/read failures. Its supported
Markdown subset is inline links with a label and parenthesized path, matching
the prior checker.
Reference-style links, titles with whitespace, and anchor existence are outside
that checker's scope.

For shell/Make changes, install Bats, ShellCheck, and shfmt, then run:

```sh
FROST_REQUIRE_KACHE_TEST=1 make shell-check
FROST_REQUIRE_KACHE_TEST=1 make SHELL=/bin/bash shell-check  # macOS system Bash 3.2
```

The Bats tests use inert Cargo stubs to test Make control flow; they do not
replace `make check` against real Rust. Test both minimum/current interpreters
and Make versions when available, and report missing OS coverage explicitly.
Historical analysis scripts and their recorded commands remain evidence; the
current build/verification entry points are the Make targets above.

CI results and local results are separate evidence. Do not write “proved” or
“production ready” merely because a test suite is green. See
[verification scope](docs/verification.md) and [release gates](docs/maintainers/releasing.md).

Contributions are provided under the existing MIT OR Apache-2.0 project license.
Security reports follow [SECURITY.md](SECURITY.md).
