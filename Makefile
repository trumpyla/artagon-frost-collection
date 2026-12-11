# GNU Make 3.81+; recipes use Bash 3.2+. Cargo owns Rust dependency tracking.
.DEFAULT_GOAL := all
SHELL := bash
.SHELLFLAGS := -eu -o pipefail -c
.SUFFIXES:
.DELETE_ON_ERROR:

CARGO ?= cargo
GIT ?= git
JQ ?= jq
PYTHON ?= python3
BATS ?= bats
SHELL_TEST_BASH ?= $(SHELL)
SHELLCHECK ?= shellcheck
SHFMT ?= shfmt
AST_GREP ?= ast-grep
CK ?= ck
QMD ?= qmd
KACHE ?= kache
# Optional compiler cache wrapper for Cargo builds (CRATES.md CR-DEP-3).
#   auto (default): use $(KACHE) when on PATH unless RUSTC_WRAPPER or KACHE_DISABLED is set
#   1|on|true:      require $(KACHE) and fail loudly if absent
#   0|off|false:    disable compiler caching (overrides host ~/.cargo/config.toml)
# Uses kache's shared host store (~/Library/Caches/kache on macOS,
# ${XDG_CACHE_HOME:-~/.cache}/kache on Linux) so git worktrees share cached
# artifacts via zero-copy APFS reflinks without per-worktree stores or shared
# CARGO_TARGET_DIR lock contention.
FROST_KACHE ?= auto
NO_KACHE_ENV := RUSTC_WRAPPER= KACHE_DISABLED=1
# Verus release pinned in docs/verification.md; its own driver uses Rust 1.99.1.
VERUS ?= verus
VERUS_VERSION ?= 0.2026.11.02.8bf68ee
MIRI_TOOLCHAIN ?= nightly-2026-11-08
MIRI_SURVEY_JOBS ?= 4
MIRI_SURVEY_SHARDS := $(foreach shape,0 1 2 3 4 5 6 7 8 9 10,$(foreach width,32 64,$(foreach policy,0 1 2 3,miri-survey-$(shape)-$(width)-$(policy))))
FUZZ_TOOLCHAIN ?= $(MIRI_TOOLCHAIN)
EMBEDDED_TARGET ?= thumbv7em-none-eabihf
EMBEDDED_NO_ATOMICS_TARGET ?= thumbv6m-none-eabi
NEXTEST_PROFILE ?= default
COVERAGE_TARGET_DIR ?= target/coverage
COVERAGE_OUTPUT_DIR ?= target/coverage
COVERAGE_IGNORE_REGEX ?= (^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/
COVERAGE_MIN_LINES ?= 77
COVERAGE_MIN_FUNCTIONS ?= 70
COVERAGE_MIN_REGIONS ?= 77
MUTANTS_CONFIG ?= .config/mutants.toml
MUTANTS_OUTPUT_DIR ?= target/mutants
FUZZ_DIR ?= crates/frost-integer/fuzz
FUZZ_TARGET ?= ordered_set_algebra
FUZZ_TARGET_DIR ?= target/fuzz
FUZZ_WORK_CORPUS_DIR ?= target/fuzz-corpus
FUZZ_RUNS ?= 64
FUZZ_MAX_TIME ?= 10
CATALOG_TARGET_DIR ?= target/catalog
CATALOG_INVENTORY_DIR ?= target/catalog-inventory
ISOLATED_TARGET_DIR ?= target/isolated-check
AB_BASELINE ?= origin/main
AB_ROUNDS ?= 3
# The harness lockfile is committed for a baseline in the workspace layout.
# For a baseline from before that layout, pass AB_LOCKED= (empty).
AB_LOCKED ?= --locked
AB_HARNESS_DIR := verification/integer-optimizations/ab-harness
SOTA_MANIFEST := verification/sota-comparisons/Cargo.toml
SOTA_TARGET_DIR ?= target/sota-comparisons
VALGRIND ?= valgrind
CALLGRIND_OUTPUT_DIR ?= target/callgrind
# The facade package. Recipes name a package with -p; none relies on feature
# unification across workspace members.
FACADE ?= frost-collections
# The packages that own the test targets some lanes select by name.
DOMAIN ?= frost-domain
BUF ?= frost-buf
CORE ?= frost-core
STORED ?= frost-stored
ADAPTERS ?= frost-adapters
INTEGER ?= frost-integer
INTERVAL ?= frost-interval
CONCURRENT ?= frost-concurrent
TRIE ?= frost-trie
MPHF ?= frost-mphf
FILTER ?= frost-filter
PACKAGE_CHECK_DIR ?= target/package-check
CHANGE ?= unify-profiles-domains-intervals
PHASE ?=
ROUND ?=
FROST_RECEIPT_BASE_REF ?=
# Fails a lane whose test selection matched nothing.
REQUIRE_TESTS := "$(SHELL)" scripts/require-tests.sh
# Verifies allocation-accounting roster completeness, ceilings, and CLI flags.
CHECK_ALLOC_ROSTER := "$(SHELL)" scripts/check-alloc-roster.sh

# Preserve user-supplied selectors literally before any $(shell ...) evaluates
# exported command-line or environment variables (GNU Make 4.4+ exports them
# into $(shell ...)).
override KANI_CRATE := $(value KANI_CRATE)
override BENCH := $(value BENCH)
override BENCH_PKG := $(value BENCH_PKG)
override BENCH_FILTER := $(value BENCH_FILTER)
override BENCH_TAGS := $(value BENCH_TAGS)
override BENCH_SCALING := $(value BENCH_SCALING)
override BENCH_PROFILE := $(if $(filter undefined,$(origin BENCH_PROFILE)),bench,$(value BENCH_PROFILE))
override CALLGRIND_BENCH := $(if $(filter undefined,$(origin CALLGRIND_BENCH)),$(if $(value BENCH),$(value BENCH),ordered_sets),$(value CALLGRIND_BENCH))
override CHECK_CRITERION_PILOT := $(value CHECK_CRITERION_PILOT)
override COVERAGE_PROFILE := $(value COVERAGE_PROFILE)
override MUTATION_SHARD := $(value MUTATION_SHARD)
override BENCH_RUNS_DIR := $(value BENCH_RUNS_DIR)
override BENCH_VIZ_INPUT := $(value BENCH_VIZ_INPUT)
override BENCH_VIZ_CANDIDATE := $(value BENCH_VIZ_CANDIDATE)
override BENCH_VIZ_ALLOC := $(value BENCH_VIZ_ALLOC)
override BENCH_VIZ_RESULTS := $(value BENCH_VIZ_RESULTS)
override BENCH_VIZ_SVG_DIR := $(value BENCH_VIZ_SVG_DIR)
override BENCH_VIZ_HTML_DIR := $(value BENCH_VIZ_HTML_DIR)
override CRITERION_RUNS_DIR := $(value CRITERION_RUNS_DIR)
override CRITERION_ROUNDS := $(value CRITERION_ROUNDS)
override CRITERION_COLD_ROUNDS := $(value CRITERION_COLD_ROUNDS)
override CRITERION_OFFLINE := $(value CRITERION_OFFLINE)
override FROST_BENCH_LIST := $(value FROST_BENCH_LIST)
override FROST_BENCH_FILTER := $(value FROST_BENCH_FILTER)
override FROST_BENCH_TAGS := $(value FROST_BENCH_TAGS)
override FROST_BENCH_SCALING := $(value FROST_BENCH_SCALING)
override FROST_BENCH_QUICK := $(value FROST_BENCH_QUICK)
override DENY_OFFLINE := $(value DENY_OFFLINE)
export KANI_CRATE BENCH BENCH_PKG BENCH_FILTER BENCH_TAGS BENCH_SCALING BENCH_PROFILE CALLGRIND_BENCH CHECK_CRITERION_PILOT COVERAGE_PROFILE MUTATION_SHARD BENCH_RUNS_DIR BENCH_VIZ_INPUT BENCH_VIZ_CANDIDATE BENCH_VIZ_ALLOC BENCH_VIZ_RESULTS BENCH_VIZ_SVG_DIR BENCH_VIZ_HTML_DIR CRITERION_RUNS_DIR CRITERION_ROUNDS CRITERION_COLD_ROUNDS CRITERION_OFFLINE FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_TAGS FROST_BENCH_SCALING FROST_BENCH_QUICK DENY_OFFLINE

ifeq ($(FROST_KACHE),0)
  FROST_KACHE_MODE := off
else ifeq ($(FROST_KACHE),off)
  FROST_KACHE_MODE := off
else ifeq ($(FROST_KACHE),false)
  FROST_KACHE_MODE := off
else ifeq ($(FROST_KACHE),1)
  FROST_KACHE_MODE := on
else ifeq ($(FROST_KACHE),on)
  FROST_KACHE_MODE := on
else ifeq ($(FROST_KACHE),true)
  FROST_KACHE_MODE := on
else ifeq ($(FROST_KACHE),auto)
  FROST_KACHE_MODE := auto
else
  $(error FROST_KACHE must be auto, 1/on/true, or 0/off/false (got: $(FROST_KACHE)))
endif

ifeq ($(FROST_KACHE_MODE),off)
  override RUSTC_WRAPPER :=
  export RUSTC_WRAPPER
  override KACHE_DISABLED := 1
  export KACHE_DISABLED
else ifeq ($(FROST_KACHE_MODE),on)
  KACHE_BIN := $(shell command -v "$(KACHE)" 2>/dev/null || true)
  ifeq ($(strip $(KACHE_BIN)),)
    $(error FROST_KACHE=$(FROST_KACHE) requires $(KACHE) on PATH; install with: brew install artagon/aitools/kache)
  endif
  override RUSTC_WRAPPER := $(KACHE_BIN)
  export RUSTC_WRAPPER
  override KACHE_DISABLED :=
  unexport KACHE_DISABLED
else
  ifeq ($(origin RUSTC_WRAPPER),undefined)
    ifeq ($(strip $(KACHE_DISABLED)),)
      KACHE_BIN := $(shell command -v "$(KACHE)" 2>/dev/null || true)
      ifneq ($(strip $(KACHE_BIN)),)
        export RUSTC_WRAPPER := $(KACHE_BIN)
      endif
    endif
  endif
endif

.PHONY: all build help check verify fmt fmt-check doc-links doc-check receipt receipt-check clippy docs test \
	test-examples zero-alloc compile-fail-check temporal profiles dep-isolation feature-isolation feature-forwarding isolated-harnesses features integers examples package embedded miri \
	doctest-codes \
	bounded loom kani verus nextest coverage coverage-gate coverage-branch coverage-profiles mutants mutants-priority deny deny-advisories \
	fuzz-check fuzz-smoke catalog catalog-inventory shell-lint shell-check shell-test shell-portability \
	tools-check search-index semantic-index integer-ab miri-survey $(MIRI_SURVEY_SHARDS) clean \
	build-cached bench-build-cache test-group-list test-group bench bench-list bench-quick bench-criterion bench-profile bench-viz bench-footprint bench-sota perf-ab bench-callgrind

all: build

build:
	"$(CARGO)" build --locked --lib -p "$(FACADE)"

export CARGO JQ KACHE CATALOG_TARGET_DIR NEXTEST_PROFILE TEST_TAG TEST_KIND TEST_AREA TEST_COST TEST_ID TEST_FEATURES
build-cached:
	"$(SHELL)" scripts/kache-build.sh build

bench-build-cache:
	"$(SHELL)" scripts/kache-build.sh bench

test-group-list:
	"$(SHELL)" scripts/test-group.sh list

test-group:
	"$(SHELL)" scripts/test-group.sh run

bench:
	@"$(SHELL)" scripts/bench-native.sh run

bench-list:
	@"$(SHELL)" scripts/bench-native.sh list

bench-quick:
	@"$(SHELL)" scripts/bench-native.sh quick

bench-criterion:
	@"$(SHELL)" scripts/bench-criterion.sh

bench-profile:
	"$(SHELL)" scripts/bench-profile.sh

bench-viz:
	@set -euo pipefail; \
	cand="$${BENCH_VIZ_CANDIDATE:-}"; \
	alloc="$${BENCH_VIZ_ALLOC:-}"; \
	results="$${BENCH_VIZ_RESULTS:-}"; \
	if [[ -z $$cand && -d verification/benchmarks/perf-wave/native ]]; then cand="verification/benchmarks/perf-wave"; fi; \
	if [[ -z $$alloc && -d verification/benchmarks/perf-wave/alloc ]]; then alloc="verification/benchmarks/perf-wave/alloc"; fi; \
	if [[ -z $$results && -f verification/benchmarks/perf-wave/results-ledger.tsv ]]; then results="verification/benchmarks/perf-wave/results-ledger.tsv"; fi; \
	args=(--baseline "$${BENCH_VIZ_INPUT:-verification/benchmarks/w1-baseline}" \
	      --svg-dir "$${BENCH_VIZ_SVG_DIR:-docs/benchmark-assets}" \
	      --html-dir "$${BENCH_VIZ_HTML_DIR:-target/bench-viz}"); \
	if [[ -n $$cand ]]; then args+=(--candidate "$$cand"); fi; \
	if [[ -n $$alloc ]]; then args+=(--alloc-input "$$alloc"); fi; \
	if [[ -n $$results ]]; then args+=(--results-tsv "$$results"); fi; \
	"$(PYTHON)" -I scripts/bench-visualize.py "$${args[@]}"

help:
	@printf '%s\n' \
	  'make [all|build]  Build the facade library with its default features' \
	  '  FROST_KACHE=auto|1|0  Auto-use kache when installed (default), require, or disable' \
	  'make build-cached  Build the facade (int-set) or catalog via shared host kache' \
	  'make bench-build-cache Measure fresh builds and cache restores with Hyperfine' \
	  'make bench [BENCH_PKG=...] [BENCH=...] [BENCH_FILTER=...] [BENCH_TAGS=...] [BENCH_SCALING=1]  Run native workspace benchmarks' \
	  'make bench-list [BENCH_PKG=...] [BENCH=...] [BENCH_FILTER=...] [BENCH_TAGS=...]  Verify and list native benchmark cases' \
	  'make bench-quick  Run the fixed 7-target non-publishable benchmark smoke roster' \
	  'make bench-criterion  Run the isolated Criterion 0.5.1 paired pilot comparison' \
	  'make bench-profile [BENCH_PKG=...] BENCH=ordered_sets [BENCH_FILTER=...] [BENCH_TAGS=...]  Record a benchmark with samply' \
	  'make bench-viz [BENCH_VIZ_INPUT=...] [BENCH_VIZ_CANDIDATE=...]  Generate offline SVGs and HTML benchmark dashboard' \
	  'make test-group-list TEST_TAG=ordered   List matching catalog cases' \
	  'make test-group TEST_TAG=ordered        Execute the matching cases' \
	  '  TEST_FEATURES=default or pkg/feature  Limit Cargo features for a group run' \
	  'make check        Formatting, links, doc-check, dep-isolation, Clippy, rustdoc, tests, examples, zero-alloc, compile-fail-check, catalog' \
	  'make verify       All host verification scopes (no Miri/proof solver)' \
	  'make dep-isolation Workspace dependency isolation, feature forwarding, and isolated harnesses (requires jq)' \
	  'make feature-isolation Workspace manifest and normal dependency graph isolation across profiles (requires jq)' \
	  'make feature-forwarding Check CR-FEAT-4 feature forwarding across facade and internal packages (requires jq)' \
	  'make isolated-harnesses Check every isolated verification harness lockfile, linkage, and buildability (requires jq)' \
	  'make zero-alloc   Debug and release zero-allocation query checks (stats_alloc)' \
	  'make bench-footprint Debug and release deterministic space-bound checks (footprint_bounds)' \
	  'make bench-sota AB_ROUNDS=3  Compare Frost with exact standard-library controls; FROST_BENCH_LIST=1 lists cases' \
	  'make perf-ab AB_ROUNDS=3     Run paired same-executable calibration; pin CPU 0 with taskset on Linux' \
	  'make bench-callgrind CALLGRIND_BENCH=ordered_sets  Run a native benchmark under Valgrind Callgrind' \
	  'make compile-fail-check Structured JSON primary-span compile-fail grader + decoy check' \
	  'make temporal     Isolated release exhaustive calendar + Duration::MAX/+1ns checks' \
	  'make profiles     Core-only, alloc-only, and default profiles' \
	  'make features     Check each optional feature independently (requires jq)' \
	  'make integers     Debug/release integer tests and downstream codec crate' \
	  'make examples     Run every example program (requires jq)' \
	  'make package      Build/test the extracted Cargo package (requires jq)' \
	  'make embedded     Install EMBEDDED_TARGET and EMBEDDED_NO_ATOMICS_TARGET first' \
	  'make miri         Ownership diagnostics with MIRI_TOOLCHAIN' \
	  'make miri-survey  Full planner matrix in isolated 32-bit Miri processes' \
	  'make bounded      Finite collection/retry models and native Kani helpers' \
	  'make doctest-codes Check compile_fail error codes with the pinned nightly' \
	  'make loom|kani    Optional protocol model or symbolic proofs' \
	  'make kani KANI_CRATE=frost-domain  Run symbolic proofs for one crate (omit KANI_CRATE to run all)' \
	  'make verus        Spec-level algebra proofs with the pinned Verus release' \
	  'make nextest      Run test suite with cargo-nextest (.config/nextest.toml)' \
	  'make coverage     Export source-only cargo-llvm-cov JSON summary and scope' \
	  'make coverage-gate Enforce portable floor (77/70/77) and scoped ratchet' \
	  'make coverage-branch Export normalized nightly branch-coverage observation' \
	  'make coverage-profiles [COVERAGE_PROFILE=<name>]  Measure isolated facade profile coverage' \
	  'make mutants      Run cargo-mutants with .config/mutants.toml' \
	  'make mutants-priority MUTATION_SHARD=<shard>  Run one deterministic priority mutation shard' \
	  'make deny         Audit licenses, crate bans, and sources offline via deny.toml (excludes advisories)' \
	  'make deny-advisories  Audit RustSec advisories via deny.toml (online or pre-provisioned DB with DENY_OFFLINE=1)' \
	  'make fuzz-check   Run deterministic fuzz-oracle regressions on stable' \
	  'make fuzz-smoke   Run bounded libFuzzer smoke with FUZZ_TOOLCHAIN (FUZZ_DIR, FUZZ_TARGET)' \
	  'make catalog      Run verification/catalog obligation inventory checks' \
	  'make catalog-inventory Verify benchmark FROST_BENCH_LIST inventory (requires jq)' \
	  'make doc-links    Check repository-local Markdown links and #anchor fragments' \
	  'make doc-check    Validate docs/maintainers/rules.json authority, @spec refs, and indexes (requires jq)' \
	  'make receipt      Write append-only frost-receipt/v1 JSON (PHASE=E<n> ROUND=R<n> RECEIPT_GATES_JSON=...)' \
	  'make receipt-check Validate committed frost-receipt/v1 receipts and git ancestry (requires jq)' \
	  'make shell-check  ShellCheck, shfmt, and shell/Make behavior tests' \
	  'make shell-portability  Run 4-combo GNU Make (4.4.1/3.81) x Bash (5.x/3.2) shell gate' \
	  'make tools-check  Test/scan optional ast-grep rules and report ck/qmd/kache status' \
	  'make integer-ab   Time AB_BASELINE against the working tree in one executable' \
	  'make search-index Refresh the local tgrep index' \
	  'make semantic-index Refresh the local ck semantic code index' \
	  'make fmt|clean    Format Rust sources or remove Cargo build artifacts'

check: fmt-check doc-links doc-check dep-isolation clippy docs test test-examples zero-alloc compile-fail-check catalog catalog-inventory

# Independent prerequisites may run with -j; Cargo coordinates its build locks.
verify: check profiles features integers temporal examples package

fmt:
	"$(CARGO)" fmt --all

fmt-check:
	"$(CARGO)" fmt --all --check

doc-links:
	"$(SHELL)" scripts/check-doc-links.sh

doc-check:
	JQ="$(JQ)" "$(SHELL)" scripts/check-doc-meta.sh

receipt:
	JQ="$(JQ)" GIT="$(GIT)" PHASE="$(PHASE)" ROUND="$(ROUND)" CHANGE="$(CHANGE)" \
	  "$(SHELL)" scripts/phase-receipt.sh write

receipt-check:
	JQ="$(JQ)" GIT="$(GIT)" "$(SHELL)" scripts/phase-receipt.sh check$(if $(strip $(FROST_RECEIPT_BASE_REF)), --base-ref "$(FROST_RECEIPT_BASE_REF)")

clippy:
	"$(CARGO)" clippy --workspace --all-targets --all-features --locked -- -D warnings

docs:
	RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	  "$(CARGO)" doc --workspace --all-features --no-deps --locked
	RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	  "$(CARGO)" doc -p "$(ADAPTERS)" --no-default-features --features rapidhash-4 --no-deps --locked
	RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	  "$(CARGO)" doc -p "$(ADAPTERS)" --no-default-features --features foldhash-0_2 --no-deps --locked
	RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	  "$(CARGO)" doc -p "$(FACADE)" --no-default-features --no-deps --locked
	RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	  "$(CARGO)" doc -p "$(FACADE)" --no-default-features --features rapidhash-4 --no-deps --locked
	RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	  "$(CARGO)" doc -p "$(FACADE)" --no-default-features --features foldhash-0_2 --no-deps --locked

test:
	"$(CARGO)" test --workspace --all-features --locked

test-examples:
	"$(CARGO)" test -p "$(FACADE)" --examples --all-features --locked

zero-alloc:
	"$(CARGO)" test -p "$(FACADE)" --test zero_alloc_queries --all-features --locked
	"$(CARGO)" test -p "$(FACADE)" --test zero_alloc_queries --all-features --release --locked
	"$(CARGO)" test -p "$(FACADE)" --test interval_zero_alloc --all-features --locked
	"$(CARGO)" test -p "$(FACADE)" --test interval_zero_alloc --all-features --release --locked
	$(CHECK_ALLOC_ROSTER) --check-cli allocation_accounting --cargo-build -- "$(CARGO)" test -p "$(FACADE)" --no-default-features --features std,interval --test allocation_accounting --locked
	$(CHECK_ALLOC_ROSTER) allocation_accounting --cargo-build -- "$(CARGO)" test -p "$(FACADE)" --no-default-features --features std,interval --test allocation_accounting --release --locked
	$(CHECK_ALLOC_ROSTER) --check-cli exotic_alloc_accounting --cargo-build -- "$(CARGO)" test -p "$(FACADE)" --no-default-features --features std,mphf,filter,succinct,int-set --test exotic_alloc_accounting --locked
	$(CHECK_ALLOC_ROSTER) exotic_alloc_accounting --cargo-build -- "$(CARGO)" test -p "$(FACADE)" --no-default-features --features std,mphf,filter,succinct,int-set --test exotic_alloc_accounting --release --locked
	"$(CARGO)" test -p "$(INTERVAL)" --test int_bridge --all-features --locked
	"$(CARGO)" test -p "$(INTERVAL)" --test int_bridge --all-features --release --locked
	"$(CARGO)" test -p "$(TRIE)" --test zero_alloc --all-features --locked
	"$(CARGO)" test -p "$(TRIE)" --test zero_alloc --all-features --release --locked
	"$(CARGO)" test -p "$(INTERVAL)" --test lpm_zero_alloc --all-features --locked
	"$(CARGO)" test -p "$(INTERVAL)" --test lpm_zero_alloc --all-features --release --locked

bench-footprint:
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(FACADE)" --test footprint_bounds --features std,int-set,interval,prefix,mphf,succinct,lpm,filter --locked
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(FACADE)" --test footprint_bounds --features std,int-set,interval,prefix,mphf,succinct,lpm,filter --release --locked

compile-fail-check:
	CARGO="$(CARGO)" JQ="$(JQ)" "$(SHELL)" scripts/check-compile-fail.sh

temporal:
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(DOMAIN)" --locked --no-default-features --features jiff-0_2 --release --test temporal_jiff -- --include-ignored
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(DOMAIN)" --locked --no-default-features --features time-0_3 --release --test temporal_time -- --include-ignored
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(DOMAIN)" --locked --no-default-features --features alloc --release --test domains_and_intervals core_duration_and_epoch_nanos_affine_duration_max_boundary

# Keep metadata discovery in recipes: make help/-n never executes Cargo.
# GNU Make 3.81 ignores .SHELLFLAGS, so compound recipes set strict options too.
# Native Windows jq emits CRLF. Strip only each record's trailing carriage return
# before passing feature names, example names, or package paths to Cargo.
#
# Profile and feature lanes run once per library package, each in its own Cargo
# invocation, so one package's features never reach another's build.
profiles: feature-isolation feature-forwarding
	@set -euo pipefail; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	packages=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er \
	  '[.packages[] | select(any(.targets // [] | .[]; .kind | index("lib"))) | \
	    select(.features | has("alloc")) | .name] | \
	   if length == 0 then error("no library packages found") else .[] end'); \
	while IFS= read -r package; do \
	  package=$${package%$$'\r'}; \
	  printf '\nChecking profiles of package: %s\n' "$$package"; \
	  "$(CARGO)" clippy -p "$$package" --lib --no-default-features --locked -- -D warnings; \
	  "$(CARGO)" test -p "$$package" --no-default-features --locked; \
	  RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	    "$(CARGO)" doc -p "$$package" --no-default-features --no-deps --locked; \
	  "$(CARGO)" clippy -p "$$package" --lib --no-default-features --features alloc --locked -- -D warnings; \
	  "$(CARGO)" test -p "$$package" --no-default-features --features alloc --locked; \
	  RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	    "$(CARGO)" doc -p "$$package" --no-default-features --features alloc --no-deps --locked; \
	  "$(CARGO)" test -p "$$package" --locked; \
	done <<< "$$packages"

dep-isolation: feature-isolation feature-forwarding isolated-harnesses

# All-package roster-aware dependency-isolation guard:
# 1. Audits workspace manifests via `cargo metadata` + `jq` to reject forbidden
#    normal tooling/comparator/excluded crates, CR-DEP-3 isolated verification
#    tooling in dev/build dependencies, ungated third-party normal dependencies
#    (including ungated `arbitrary` per CR-DEP-1), baseline feature activation
#    of `arbitrary`, and workspace dependencies on `frost-test-support` (CR-BOUND-1).
# 2. Audits resolved normal dependency graphs (`cargo tree -e normal,no-proc-macro`)
#    across core, domain, alloc, default (`std`), int-set, interval, temporal,
#    adapter, and all-features profiles across every workspace library crate
#    (CRATES.md CR-DEP-1..3, CR-FEAT-4).
feature-isolation:
	@set -euo pipefail; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	meta_result=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er \
	  'def forbidden_isolated: [ \
	     "libfuzzer-sys", "afl", "honggfuzz", "bolero", "bolero-generator", \
	     "loom", "kani", "kani-verifier", "kani_macros", \
	     "vstd", "verus_builtin", "verus_builtin_macros", "mutants", \
	     "frost-catalog", "frost-fuzz", "frost-interval-fuzz", "frost-trie-fuzz", "frost-mphf-fuzz", "frost-filter-fuzz", "frost-loom", \
	     "frost-domain-kani", "frost-buf-kani", "frost-stored-kani", "frost-adapters-kani", "frost-integer-kani", \
	     "frost-interval-kani", "frost-trie-kani", "frost-mphf-kani", "frost-filter-kani", \
	     "frost-int-downstream", "frost-domain-downstream", "frost-profile-downstream", "frost-exotic-downstream", "frost-integer-optimizations-ab", "frost-sota-comparisons", \
	     "criterion", "frost-criterion-pilot" \
	   ]; \
	   def forbidden_normal: [ \
	     "chrono", "boomphf", "pthash", "qp-trie", "clubcard", "rart", \
	     "sbbf-rs-safe", "sbbf-rs", "bitvec", "iptrie", "ptr_hash", "ph", \
	     "sux", "vers-vecs", "sucds", "sbits", "prefix-trie", \
	     "ip_network_table", "ip_network_table-deps-treebitmap", \
	     "patricia_tree", "fast_radix_trie", "blart", "crawdad", "xorf", \
	     "fastbloom", "qfilter", "bloomfilter", "kiddo", "epserde", "qwt", "daachorse", \
	     "frost-collections-test-support", "frost-test-support", \
	     "proptest", "proptest-state-machine", "quickcheck", "quickcheck_macros", \
	     "exhaust", "itertools", \
	     "divan", "gungraun", "rstest", "linkme", "trybuild", "stats_alloc" \
	   ] + forbidden_isolated; \
	   def baseline_features: ["default", "domain", "alloc", "std", "int-set", "succinct", "persistent-int-set", "interval", "lpm", "ipnet-2", "cidr-0_3", "prefix", "mphf", "filter"]; \
	   def feature_closure($$pkg; $$start): \
	     ([$$start]) | \
	     until( \
	       . as $$cur | \
	       ([$$cur[] | ($$pkg.features[.] // [])[] | . as $$next | select(($$pkg.features // {}) | has($$next))] - $$cur) | length == 0; \
	       . as $$cur | \
	       $$cur + ([$$cur[] | ($$pkg.features[.] // [])[] | . as $$next | select(($$pkg.features // {}) | has($$next))] - $$cur) \
	     ); \
	   def activates_arbitrary($$pkg; $$start): \
	     feature_closure($$pkg; $$start) as $$feats | \
	     any($$feats[]; any(($$pkg.features[.] // [])[]; \
	       . == "dep:arbitrary" or . == "arbitrary" or . == "arbitrary-1" \
	       or startswith("arbitrary/") \
	       or ((endswith("/arbitrary-1") or endswith("/arbitrary")) and (contains("?/") | not)))); \
	   [.packages[] | select(any(.targets // [] | .[]; .kind | index("lib")))] as $$libs | \
	   if ($$libs | length) == 0 then error("no library packages found") else \
	     ([.packages[] | .name]) as $$ws_names | \
	     ([.packages[] | . as $$pkg | ($$pkg.dependencies // [])[] | . as $$dep | \
	       if $$pkg.name == "frost-test-support" and (($$ws_names | index($$dep.name)) != null) then \
	         "frost-test-support must not depend on workspace package \($$dep.name) (CR-BOUND-1)" \
	       elif $$pkg.name == "frost-test-support" and (($$dep.kind // null) == null) then \
	         "frost-test-support must have empty [dependencies] (found \($$dep.name); CR-BOUND-1)" \
	       elif $$pkg.name == "frost-test-support" then \
	         "frost-test-support must have zero dependencies of any kind (found \($$dep.kind) dependency \($$dep.name); CR-BOUND-1)" \
	       elif ($$dep.name == "frost-test-support" or $$dep.name == "frost-collections-test-support") and (($$dep.kind // null) != "dev") then \
	         if ($$dep.kind // null) == null then \
	           "\($$pkg.name) has forbidden normal dependency \($$dep.name)" \
	         else \
	           "\($$pkg.name) has forbidden \($$dep.kind) dependency \($$dep.name) (CR-BOUND-1)" \
	         end \
	       elif (($$dep.kind // null) == null) and ((forbidden_normal | index($$dep.name)) != null) then \
	         "\($$pkg.name) has forbidden normal dependency \($$dep.name)" \
	       elif (($$dep.kind // null) != null) and ((forbidden_isolated | index($$dep.name)) != null) then \
	         "\($$pkg.name) has forbidden \($$dep.kind) dependency \($$dep.name) (CR-DEP-3)" \
	       elif (($$dep.kind // null) == null) and (any($$pkg.targets // [] | .[]; .kind | index("lib"))) and ((($$ws_names | index($$dep.name)) == null) or ($$dep.name | startswith("frost-") | not)) and (($$dep.optional // false) | not) then \
	         "\($$pkg.name) has ungated normal third-party dependency \($$dep.name) (CR-DEP-1)" \
	       else empty end] \
	      + [$$libs[] | select(.name != "frost-test-support") | . as $$pkg | \
	         baseline_features[] | . as $$feat | \
	         select(($$pkg.features // {}) | has($$feat)) | \
	         select(activates_arbitrary($$pkg; $$feat)) | \
	         "\($$pkg.name) baseline feature \($$feat) activates arbitrary without arbitrary-1"]) as $$errs | \
	     if ($$errs | length) > 0 then error($$errs | join("; ")) else "ok" end \
	   end'); \
	meta_result=$${meta_result%$$'\r'}; \
	[[ $$meta_result == ok ]]; \
	forbidden_roster='chrono boomphf pthash qp-trie clubcard rart sbbf-rs-safe sbbf-rs bitvec iptrie ptr_hash ph sux vers-vecs sucds sbits prefix-trie ip_network_table ip_network_table-deps-treebitmap patricia_tree fast_radix_trie blart crawdad xorf fastbloom qfilter bloomfilter kiddo epserde qwt daachorse frost-collections-test-support frost-test-support proptest proptest-state-machine quickcheck quickcheck_macros exhaust itertools criterion divan gungraun rstest linkme trybuild stats_alloc libfuzzer-sys afl honggfuzz bolero bolero-generator loom kani kani-verifier kani_macros vstd verus_builtin verus_builtin_macros mutants frost-catalog frost-fuzz frost-interval-fuzz frost-trie-fuzz frost-mphf-fuzz frost-filter-fuzz frost-loom frost-domain-kani frost-buf-kani frost-stored-kani frost-adapters-kani frost-integer-kani frost-interval-kani frost-trie-kani frost-mphf-kani frost-filter-kani frost-int-downstream frost-domain-downstream frost-profile-downstream frost-exotic-downstream frost-integer-optimizations-ab frost-sota-comparisons frost-criterion-pilot'; \
	check_pkg_profile() { \
	  target_pkg=$$1; required_pkgs=$$2; allowed_pkgs=$$3; forbidden_pkgs=$$4; forbidden_feats=$$5; shift 5; \
	  if [[ $$# -gt 0 ]]; then \
	    profile_label="$$*"; \
	    tree=$$(CARGO_TERM_COLOR=never "$(CARGO)" tree --color never -p "$$target_pkg" -e normal,no-proc-macro --prefix depth -f '{p} [{f}]' --locked "$$@"); \
	  else \
	    profile_label="default ($$target_pkg)"; \
	    tree=$$(CARGO_TERM_COLOR=never "$(CARGO)" tree --color never -p "$$target_pkg" -e normal,no-proc-macro --prefix depth -f '{p} [{f}]' --locked); \
	  fi; \
	  if [[ -z $$tree ]]; then \
	    printf 'error: cargo tree returned no packages for %s %s\n' "$$target_pkg" "$$profile_label" >&2; \
	    exit 1; \
	  fi; \
	  seen=' '; \
	  stack_pkg=(); \
	  stack_feats=(); \
	  while IFS= read -r line; do \
	    line=$${line%$$'\r'}; \
	    [[ -z $$line ]] && continue; \
	    if [[ $$line == *' (*)' ]]; then \
	      line=$${line%' (*)'}; \
	    fi; \
	    depth=$${line%%[!0-9]*}; \
	    if [[ -z $$depth ]]; then \
	      printf 'error: unexpected cargo tree line for %s: %s\n' "$$profile_label" "$$line" >&2; \
	      exit 1; \
	    fi; \
	    rest=$${line#"$$depth"}; \
	    pkg=$${rest%% *}; \
	    if [[ $$rest != *'['*']' ]]; then \
	      printf 'error: unexpected cargo tree line for %s: %s\n' "$$profile_label" "$$line" >&2; \
	      exit 1; \
	    fi; \
	    resolved=$${rest##*[}; \
	    resolved=",$${resolved%]},"; \
	    stack_pkg[depth]=$$pkg; \
	    stack_feats[depth]=$$resolved; \
	    if [[ $$depth -gt 0 ]]; then \
	      parent_depth=$$((depth - 1)); \
	      if [[ -z $${stack_pkg[parent_depth]+x} ]]; then \
	        printf 'error: unexpected cargo tree depth for %s: %s\n' "$$profile_label" "$$line" >&2; \
	        exit 1; \
	      fi; \
	      parent_pkg=$${stack_pkg[parent_depth]}; \
	      parent_feats=$${stack_feats[parent_depth]}; \
	      if [[ $$pkg == fst ]]; then \
	        if [[ $$parent_pkg != "$(ADAPTERS)" || $$parent_feats != *",fst-0_4,"* ]]; then \
	          printf 'error: %s resolves fst under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	      if [[ $$pkg == roaring ]]; then \
	        roaring_ok=0; \
	        if [[ $$parent_pkg == "$(ADAPTERS)" && $$parent_feats == *",roaring-0_12,"* ]]; then \
	          roaring_ok=1; \
	        elif [[ $$parent_pkg == "$(INTEGER)" && $$parent_feats == *",int-set,"* ]]; then \
	          roaring_ok=1; \
	        fi; \
	        if [[ $$roaring_ok -eq 0 ]]; then \
	          printf 'error: %s resolves roaring under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	      if [[ $$pkg == ipnet ]]; then \
	        if [[ $$parent_pkg != "$(INTERVAL)" || $$parent_feats != *",ipnet-2,"* ]]; then \
	          printf 'error: %s resolves ipnet under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	      if [[ $$pkg == cidr ]]; then \
	        if [[ $$parent_pkg != "$(INTERVAL)" || $$parent_feats != *",cidr-0_3,"* ]]; then \
	          printf 'error: %s resolves cidr under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	        if [[ $$resolved != *",no_unsafe,"* ]]; then \
	          printf 'error: %s resolves cidr without required feature no_unsafe\n' "$$profile_label" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	      if [[ $$pkg == rapidhash ]]; then \
	        if [[ $$parent_pkg != "$(ADAPTERS)" || $$parent_feats != *",rapidhash-4,"* ]]; then \
	          printf 'error: %s resolves rapidhash under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	        if [[ $$resolved == *",unsafe,"* || $$resolved == *",std,"* ]]; then \
	          printf 'error: %s resolves rapidhash with forbidden feature (%s)\n' "$$profile_label" "$$resolved" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	      if [[ $$pkg == foldhash ]]; then \
	        if [[ $$parent_pkg != "$(ADAPTERS)" || $$parent_feats != *",foldhash-0_2,"* ]]; then \
	          printf 'error: %s resolves foldhash under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	        if [[ $$resolved == *",std,"* ]]; then \
	          printf 'error: %s resolves foldhash with forbidden feature std\n' "$$profile_label" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	      if [[ $$pkg == rpds ]]; then \
	        if [[ $$parent_pkg != "$(ADAPTERS)" || $$parent_feats != *",rpds-1,"* ]]; then \
	          printf 'error: %s resolves rpds under unauthorized parent %s\n' "$$profile_label" "$$parent_pkg" >&2; \
	          exit 1; \
	        fi; \
	      fi; \
	    fi; \
	    seen="$$seen$$pkg "; \
	    case " $$forbidden_roster $$forbidden_pkgs " in \
	      *" $$pkg "*) \
	        printf 'error: %s resolves forbidden package %s\n' "$$profile_label" "$$pkg" >&2; \
	        exit 1 ;; \
	    esac; \
	    if [[ $$allowed_pkgs != '*' ]]; then \
	      case " $$allowed_pkgs " in \
	        *" $$pkg "*) ;; \
	        *) \
	          printf 'error: %s resolves unrequested package %s\n' "$$profile_label" "$$pkg" >&2; \
	          exit 1 ;; \
	      esac; \
	    fi; \
	    if [[ $$pkg == jiff && $$resolved == *",alloc,"* ]]; then \
	      printf 'error: %s resolves jiff with forbidden feature alloc\n' "$$profile_label" >&2; \
	      exit 1; \
	    fi; \
	    for feature in $$forbidden_feats; do \
	      if [[ $$resolved == *",$$feature,"* ]]; then \
	        printf 'error: %s resolves %s with forbidden feature %s\n' "$$profile_label" "$$pkg" "$$feature" >&2; \
	        exit 1; \
	      fi; \
	    done; \
	  done <<< "$$tree"; \
	  for req in $$required_pkgs; do \
	    case "$$seen" in \
	      *" $$req "*) ;; \
	      *) \
	        printf 'error: %s is missing required package %s in tree\n' "$$profile_label" "$$req" >&2; \
	        exit 1 ;; \
	    esac; \
	  done; \
	}; \
	check_profile() { \
	  check_pkg_profile "$(FACADE)" "$$@"; \
	}; \
	check_profile '$(FACADE) $(CORE)' '$(FACADE) $(CORE)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' 'std alloc' --no-default-features; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN)' '$(FACADE) $(CORE) $(DOMAIN)' '$(BUF) $(STORED) $(ADAPTERS) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' 'std alloc' --no-default-features --features domain; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF)' '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF)' '$(CONCURRENT) $(ADAPTERS) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) roaring arbitrary' 'std' --no-default-features --features alloc; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF) $(CONCURRENT)' '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF) $(CONCURRENT)' '$(ADAPTERS) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) roaring fst ipnet cidr arbitrary' ''; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER) roaring' '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER) roaring fearless_simd libm' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' 'std persistent-int-set' --no-default-features --features int-set; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER)' '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER)' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) roaring arbitrary' 'std int-set persistent-int-set' --no-default-features --features succinct; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER)' '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER)' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) roaring arbitrary' 'std int-set succinct' --no-default-features --features persistent-int-set; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL)' '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL)' '$(BUF) $(STORED) $(ADAPTERS) $(INTEGER) $(TRIE) $(MPHF) $(FILTER) roaring ipnet cidr arbitrary' 'std lpm' --no-default-features --features interval; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER) $(INTERVAL) roaring' '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER) $(INTERVAL) roaring fearless_simd libm' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(TRIE) $(MPHF) $(FILTER) fst ipnet cidr arbitrary' 'std lpm' --no-default-features --features int-set,interval; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL)' '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL)' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTEGER) $(TRIE) $(MPHF) $(FILTER) roaring ipnet cidr arbitrary' 'std interval' --no-default-features --features lpm; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER) $(INTERVAL) roaring' '$(FACADE) $(CORE) $(DOMAIN) $(INTEGER) $(INTERVAL) roaring fearless_simd libm' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(TRIE) $(MPHF) $(FILTER) fst ipnet cidr arbitrary' 'std interval' --no-default-features --features lpm,int-set; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL) ipnet' '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL) ipnet' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTEGER) $(TRIE) $(MPHF) $(FILTER) roaring cidr arbitrary' 'std interval' --no-default-features --features lpm,ipnet-2; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL) cidr' '$(FACADE) $(CORE) $(DOMAIN) $(INTERVAL) cidr' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTEGER) $(TRIE) $(MPHF) $(FILTER) roaring ipnet arbitrary' 'std interval' --no-default-features --features lpm,cidr-0_3; \
	check_profile '$(FACADE) $(CORE) $(TRIE)' '$(FACADE) $(CORE) $(TRIE)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTEGER) $(INTERVAL) $(MPHF) $(FILTER) roaring fst arbitrary' 'std' --no-default-features --features prefix; \
	check_profile '$(FACADE) $(CORE) $(MPHF)' '$(FACADE) $(CORE) $(MPHF)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTEGER) $(INTERVAL) $(TRIE) $(FILTER) roaring phf arbitrary' 'std' --no-default-features --features mphf; \
	check_profile '$(FACADE) $(CORE) $(FILTER)' '$(FACADE) $(CORE) $(FILTER)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) roaring fst phf arbitrary' 'std' --no-default-features --features filter; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) jiff' '$(FACADE) $(CORE) $(DOMAIN) jiff jiff-core' '$(BUF) $(STORED) $(ADAPTERS) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' 'std alloc' --no-default-features --features jiff-0_2; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) time' '$(FACADE) $(CORE) $(DOMAIN) time deranged num-conv powerfmt time-core' '$(BUF) $(STORED) $(ADAPTERS) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' 'std alloc' --no-default-features --features time-0_3; \
	check_profile '$(FACADE) $(CORE) $(ADAPTERS) arrayvec' '$(FACADE) $(CORE) $(ADAPTERS) arrayvec' '$(BUF) $(STORED) $(DOMAIN) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) rapidhash foldhash rpds arbitrary' 'std alloc' --no-default-features --features arrayvec-0_7; \
	check_profile '$(FACADE) $(CORE) $(ADAPTERS) rapidhash' '$(FACADE) $(CORE) $(ADAPTERS) rapidhash' '$(BUF) $(STORED) $(DOMAIN) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) foldhash rpds imbl arbitrary' 'std alloc unsafe rng nightly' --no-default-features --features rapidhash-4; \
	check_profile '$(FACADE) $(CORE) $(ADAPTERS) foldhash' '$(FACADE) $(CORE) $(ADAPTERS) foldhash' '$(BUF) $(STORED) $(DOMAIN) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) rapidhash rpds imbl arbitrary' 'std alloc nightly' --no-default-features --features foldhash-0_2; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF) $(ADAPTERS) $(CONCURRENT) imbl' '*' 'fst roaring rpds rapidhash foldhash $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' '' --no-default-features --features imbl-7; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF) $(ADAPTERS) $(CONCURRENT) rpds' '*' 'imbl fst roaring rapidhash foldhash $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' '' --no-default-features --features rpds-1; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF) $(ADAPTERS) $(CONCURRENT) fst' '*' 'roaring $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' '' --no-default-features --features fst-0_4; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(STORED) $(BUF) $(ADAPTERS) $(CONCURRENT) roaring' '*' 'fst $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) arbitrary' '' --no-default-features --features roaring-0_12; \
	check_profile '$(FACADE) $(CORE) $(DOMAIN) $(BUF) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) ipnet cidr' '*' '' '' --all-features; \
	check_pkg_profile '$(CONCURRENT)' '$(CONCURRENT) $(CORE)' '$(CONCURRENT) $(CORE)' '$(STORED) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) $(ADAPTERS) $(DOMAIN) $(BUF) fst roaring arbitrary' '' --no-default-features; \
	check_pkg_profile '$(CONCURRENT)' '$(CONCURRENT) $(CORE) arc-swap dashmap scc crossbeam-skiplist' '*' '$(STORED) $(INTEGER) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) $(ADAPTERS) $(DOMAIN) $(BUF) fst roaring arbitrary' '' --all-features; \
	check_pkg_profile '$(CORE)' '$(CORE) $(DOMAIN)' '*' '$(BUF) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring' '' --all-features; \
	check_pkg_profile '$(STORED)' '$(STORED) $(CORE) $(DOMAIN) $(BUF)' '*' '$(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring' '' --all-features; \
	check_pkg_profile '$(DOMAIN)' '$(DOMAIN)' '$(DOMAIN)' '$(CORE) $(BUF) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring arbitrary' 'std alloc' --no-default-features; \
	check_pkg_profile '$(BUF)' '$(BUF)' '$(BUF)' '$(CORE) $(DOMAIN) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring arbitrary' 'std alloc' --no-default-features; \
	check_pkg_profile '$(INTEGER)' '$(INTEGER) $(CORE) $(DOMAIN) roaring' '$(INTEGER) $(CORE) $(DOMAIN) roaring fearless_simd libm' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst arbitrary' 'std persistent-int-set' --no-default-features --features int-set; \
	check_pkg_profile '$(INTEGER)' '$(INTEGER) $(CORE) $(DOMAIN)' '$(INTEGER) $(CORE) $(DOMAIN)' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring arbitrary' 'std int-set persistent-int-set' --no-default-features --features succinct; \
	check_pkg_profile '$(INTEGER)' '$(INTEGER) $(CORE) $(DOMAIN)' '$(INTEGER) $(CORE) $(DOMAIN)' '$(BUF) $(STORED) $(ADAPTERS) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring arbitrary' 'std int-set succinct' --no-default-features --features persistent-int-set; \
	check_pkg_profile '$(INTERVAL)' '$(INTERVAL) $(CORE) $(DOMAIN)' '$(INTERVAL) $(CORE) $(DOMAIN)' '$(BUF) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(TRIE) $(MPHF) $(FILTER) fst roaring ipnet cidr arbitrary' 'std interval lpm' --no-default-features; \
	check_pkg_profile '$(ADAPTERS)' '$(ADAPTERS) $(CORE)' '$(ADAPTERS) $(CORE)' '$(BUF) $(DOMAIN) $(STORED) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) $(FILTER) fst roaring arbitrary' 'std alloc' --no-default-features; \
	check_pkg_profile '$(TRIE)' '$(TRIE) $(CORE)' '$(TRIE) $(CORE)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(MPHF) $(FILTER) fst roaring arbitrary' 'std' --no-default-features; \
	check_pkg_profile '$(MPHF)' '$(MPHF) $(CORE)' '$(MPHF) $(CORE)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(FILTER) fst roaring arbitrary' 'std' --no-default-features; \
	check_pkg_profile '$(FILTER)' '$(FILTER) $(CORE)' '$(FILTER) $(CORE)' '$(BUF) $(DOMAIN) $(STORED) $(ADAPTERS) $(INTEGER) $(CONCURRENT) $(INTERVAL) $(TRIE) $(MPHF) fst roaring arbitrary' 'std' --no-default-features

# Enforces simplified 2-rule CR-FEAT-4 with explicit forwarding-edge checks and
# registered fixed-tier marker exemptions (CRATES.md CR-FEAT-4):
# Rule 1 (Facade): declare and forward every non-default, non-fixed feature of
#   internal library packages (strong `dep/f` on unconditional deps, `dep/f` or
#   `dep?/f` on optional deps) and activate every optional workspace dep.
# Rule 2 (Internal crates): forward every declared non-default, non-fixed
#   feature to every direct workspace dep declaring it (catching no-op forwards).
feature-forwarding:
	@set -euo pipefail; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	result=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er --arg facade_name "$(FACADE)" \
	  'def fixed_markers: { \
	     "frost-buf": ["alloc"], \
	     "frost-stored": ["alloc"], \
	     "frost-integer": ["alloc"], \
	     "frost-interval": ["alloc"], \
	     "frost-trie": ["alloc"], \
	     "frost-mphf": ["alloc"], \
	     "frost-filter": ["alloc"], \
	     "frost-concurrent": ["alloc", "std"] \
	   }; \
	   def is_fixed($$pkg; $$feat): \
	     ((fixed_markers[$$pkg.name] // []) | index($$feat)) != null \
	     and (($$pkg.features[$$feat] // []) == []); \
	   def forwards_edge($$upper; $$feat; $$dep): \
	     ($$dep.rename // $$dep.name) as $$dep_key | \
	     ($$upper.features[$$feat] // []) as $$rhs | \
	     if ($$dep.optional // false) then \
	       (($$rhs | index("\($$dep_key)/\($$feat)")) != null) \
	       or (($$rhs | index("\($$dep_key)?/\($$feat)")) != null) \
	     else \
	       (($$rhs | index("\($$dep_key)/\($$feat)")) != null) \
	     end; \
	   def activates_dep($$pkg; $$dep_key): \
	     any(($$pkg.features // {}) | to_entries[]; \
	       .key != "default" and any(.value[]; \
	         . == "dep:\($$dep_key)" or startswith("\($$dep_key)/"))); \
	   def feature_closure($$pkg; $$start): \
	     ([$$start]) | \
	     until( \
	       . as $$cur | \
	       ([$$cur[] | ($$pkg.features[.] // [])[] | . as $$next | select(($$pkg.features // {}) | has($$next))] - $$cur) | length == 0; \
	       . as $$cur | \
	       $$cur + ([$$cur[] | ($$pkg.features[.] // [])[] | . as $$next | select(($$pkg.features // {}) | has($$next))] - $$cur) \
	     ); \
	   def feature_activates_dep($$pkg; $$feat; $$dep_key): \
	     feature_closure($$pkg; $$feat) as $$feats | \
	     any($$feats[]; any(($$pkg.features[.] // [])[]; \
	       . == "dep:\($$dep_key)" or startswith("\($$dep_key)/"))); \
	   [.packages[] | select(any(.targets // [] | .[]; .kind | index("lib")))] as $$libraries | \
	   ($$libraries | map({key: .name, value: .}) | from_entries) as $$by_name | \
	   ($$by_name[$$facade_name] // error("facade package \($$facade_name) not found in workspace metadata")) as $$facade | \
	   ([$$libraries[] | select(.name != $$facade_name) | . as $$internal | \
	     (($$internal.features // {}) | keys | map(select(. != "default")))[] | . as $$feat | \
	     select(is_fixed($$internal; $$feat) | not) | \
	     if (($$facade.features // {}) | has($$feat) | not) then \
	       "\($$facade.name) does not declare \($$feat) of \($$internal.name)" \
	     else \
	       (($$facade.dependencies // []) | map(select(.kind == null and .name == $$internal.name)))[] | . as $$dep | \
	       select(forwards_edge($$facade; $$feat; $$dep) | not) | \
	       "\($$facade.name) feature \($$feat) does not forward to \($$internal.name)" \
	     end] \
	    + [([$$libraries[] | select(.name != $$facade_name) | . as $$internal | \
	         (($$internal.features // {}) | keys | map(select(. != "default")))[] | . as $$feat | \
	         select(is_fixed($$internal; $$feat) | not) | $$feat] | unique[]) as $$feat | \
	       select(($$facade.features // {}) | has($$feat)) | \
	       [$$libraries[] | select(.name != $$facade_name) | . as $$internal | \
	        select((($$internal.features // {}) | has($$feat)) and (is_fixed($$internal; $$feat) | not)) | \
	        (($$facade.dependencies // [])[] | select(.kind == null and .name == $$internal.name))] as $$owner_deps | \
	       select(($$owner_deps | length) > 0) | \
	       select( \
	         any($$owner_deps[]; \
	           ((.optional // false) | not) \
	           or feature_activates_dep($$facade; $$feat; (.rename // .name))) | not) | \
	       "\($$facade.name) feature \($$feat) only weakly forwards without activating any owning optional dependency"] \
	    + [(($$facade.dependencies // [])[] | select(.kind == null and (.optional // false)) | . as $$dep | \
	        select($$by_name | has($$dep.name)) | \
	        ($$dep.rename // $$dep.name) as $$dep_key | \
	        select(activates_dep($$facade; $$dep_key) | not) | \
	        "\($$facade.name) never activates optional workspace dependency \($$dep.name)")] \
	    + [$$libraries[] | select(.name != $$facade_name) | . as $$pkg | \
	       (($$pkg.features // {}) | keys | map(select(. != "default")))[] | . as $$feat | \
	       select(is_fixed($$pkg; $$feat) | not) | \
	       (($$pkg.dependencies // [])[] | select(.kind == null) | . as $$dep | \
	        select($$by_name | has($$dep.name))) | . as $$dep | \
	       $$by_name[$$dep.name] as $$lower | \
	       select((($$lower.features // {}) | has($$feat)) and (is_fixed($$lower; $$feat) | not)) | \
	       select(forwards_edge($$pkg; $$feat; $$dep) | not) | \
	       "\($$pkg.name) feature \($$feat) does not forward to \($$lower.name)"]) | \
	   if length > 0 then error(join("; ")) else "CR-FEAT-4 feature forwarding verified across facade and internal packages" end'); \
	printf '%s\n' "$$result"

# Verifies every isolated verification harness declared in catalog `isolated[]`
# entries keeps its own `[workspace]` and committed `--locked` lockfile, stays
# absent from the production workspace and library dependencies, links local
# production workspace manifests (never external or shadow copies), and checks
# cleanly across all targets (CRATES.md CR-DEP-3, CR-DEP-6, CR-LAYOUT-6).
isolated-harnesses:
	@set -euo pipefail; \
	case "$$CHECK_CRITERION_PILOT" in \
	  '' | 0 | 1) ;; \
	  *) \
	    printf 'error: CHECK_CRITERION_PILOT must be empty, 0, or 1 (got: %q)\n' "$$CHECK_CRITERION_PILOT" >&2; \
	    exit 2 ;; \
	esac; \
	root_meta=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	root_ws_raw=$$(printf '%s\n' "$$root_meta" | "$(JQ)" -er '.workspace_root | split("\\") | join("/") | rtrimstr("/")'); \
	root_ws_raw=$${root_ws_raw%$$'\r'}; \
	if [[ -d $$root_ws_raw ]]; then \
	  root_ws=$$(cd "$$root_ws_raw" && pwd -P); \
	else \
	  root_ws=$$root_ws_raw; \
	fi; \
	ws_members_json=$$(printf '%s\n' "$$root_meta" | "$(JQ)" -ec \
	  'def slashes: split("\\") | join("/"); \
	   [.packages[] | {key: .name, value: (.manifest_path | slashes)}] | from_entries'); \
	ws_members_json=$${ws_members_json%$$'\r'}; \
	ws_all_deps_json=$$(printf '%s\n' "$$root_meta" | "$(JQ)" -ec \
	  '[.packages[] | (.dependencies // [])[] | .name] | unique'); \
	ws_all_deps_json=$${ws_all_deps_json%$$'\r'}; \
	catalog_bases=$$(printf '%s\n' "$$root_meta" | "$(JQ)" -er \
	  'def slashes: split("\\") | join("/"); \
	   [(.workspace_root | slashes | rtrimstr("/"))] \
	   + [.packages[] | (.manifest_path | slashes | rtrimstr("/Cargo.toml"))] | unique | .[]'); \
	seen_manifests='|'; \
	harness_count=0; \
	while IFS= read -r base; do \
	  base=$${base%$$'\r'}; \
	  [[ -z $$base ]] && continue; \
	  cat_file="$$base/verification/metadata/catalog.json"; \
	  [[ -f $$cat_file ]] || continue; \
	  rel_list=$$("$(JQ)" -r \
	    'if has("isolated") then (.isolated | if type == "array" then .[] else error("isolated must be an array") end) else empty end' \
	    "$$cat_file"); \
	  while IFS= read -r rel; do \
	    rel=$${rel%$$'\r'}; \
	    [[ -z $$rel ]] && continue; \
	    rel=$${rel//\\//}; \
	    manifest="$$base/$$rel"; \
	    if [[ ! -f $$manifest ]]; then \
	      printf 'error: isolated harness manifest missing: %s\n' "$$manifest" >&2; \
	      exit 1; \
	    fi; \
	    harness_dir=$$(cd "$$(dirname "$$manifest")" && pwd -P); \
	    canon_manifest="$$harness_dir/$$(basename "$$manifest")"; \
	    case "$$seen_manifests" in \
	      *"|$$canon_manifest|"*) \
	        printf 'error: duplicate isolated harness manifest registered: %s\n' "$$canon_manifest" >&2; \
	        exit 1 ;; \
	    esac; \
	    seen_manifests="$$seen_manifests$$canon_manifest|"; \
	    harness_count=$$((harness_count + 1)); \
	    harness_lock="$$harness_dir/Cargo.lock"; \
	    if [[ ! -s $$harness_lock ]]; then \
	      printf 'error: isolated harness lockfile missing or empty: %s\n' "$$harness_lock" >&2; \
	      exit 1; \
	    fi; \
	    if [[ $$canon_manifest == "$$root_ws/verification/criterion-pilot/Cargo.toml" && $$CHECK_CRITERION_PILOT != 1 ]]; then \
	      harness_meta=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked --manifest-path "$$manifest"); \
	      structural_only=1; \
	    else \
	      harness_meta=$$("$(CARGO)" metadata --format-version 1 --locked --manifest-path "$$manifest"); \
	      structural_only=0; \
	    fi; \
	    harness_ws_raw=$$(printf '%s\n' "$$harness_meta" | "$(JQ)" -er '.workspace_root | split("\\") | join("/") | rtrimstr("/")'); \
	    harness_ws_raw=$${harness_ws_raw%$$'\r'}; \
	    if [[ -d $$harness_ws_raw ]]; then \
	      harness_ws=$$(cd "$$harness_ws_raw" && pwd -P); \
	    else \
	      harness_ws=$$harness_ws_raw; \
	    fi; \
	    if [[ $$harness_ws == "$$root_ws" ]]; then \
	      printf 'error: isolated harness %s shares root workspace %s (missing [workspace] table)\n' "$$manifest" "$$root_ws" >&2; \
	      exit 1; \
	    fi; \
	    if [[ $$harness_ws != "$$harness_dir" ]]; then \
	      printf 'error: isolated harness %s workspace_root %s does not match its directory %s\n' "$$manifest" "$$harness_ws" "$$harness_dir" >&2; \
	      exit 1; \
	    fi; \
	    harness_raw_dir=$$(dirname "$$manifest"); \
	    harness_summary=$$(printf '%s\n' "$$harness_meta" | "$(JQ)" -er \
	      --arg manifest_canon "$$canon_manifest" \
	      --arg manifest_raw "$$harness_raw_dir/$$(basename "$$manifest")" \
	      --arg root_ws_canon "$$root_ws" \
	      --arg root_ws_raw "$$root_ws_raw" \
	      --argjson structural "$$structural_only" \
	      --argjson ws_members "$$ws_members_json" \
	      --argjson ws_all_deps "$$ws_all_deps_json" \
	      'def slashes: split("\\") | join("/"); \
	       def norm($$p): ($$p | slashes) | if startswith($$root_ws_raw + "/") then ($$root_ws_canon + ltrimstr($$root_ws_raw)) else . end; \
	       ($$ws_members | with_entries(.value |= norm(.))) as $$ws_norm | \
	       [.packages[] | select(norm(.manifest_path) == norm($$manifest_canon) or norm(.manifest_path) == norm($$manifest_raw))] as $$hmatches | \
	       if ($$hmatches | length) != 1 then \
	         error("isolated harness manifest \($$manifest_raw) did not resolve to exactly one package") \
	       else \
	         $$hmatches[0] as $$hpkg | \
	         ([if ($$ws_norm | has($$hpkg.name)) then "isolated harness package \($$hpkg.name) is a root workspace member" else empty end] \
	          + [if ($$ws_all_deps | index($$hpkg.name)) != null then "isolated harness package \($$hpkg.name) is depended on by a root workspace package" else empty end] \
	          + (if $$structural == 1 then \
	               [($$hpkg.dependencies // [])[] | . as $$d | select($$ws_norm | has($$d.name)) | \
	                 if $$d.source != null then \
	                   "isolated harness \($$hpkg.name) resolves workspace package \($$d.name) from external source \($$d.source)" \
	                 elif ($$d.path == null) or (norm(($$d.path | slashes | rtrimstr("/")) + "/Cargo.toml") != $$ws_norm[$$d.name]) then \
	                   "isolated harness \($$hpkg.name) resolves \($$d.name) at \($$d.path // "<none>") instead of production manifest \($$ws_norm[$$d.name])" \
	                 else empty end] \
	             else \
	               [.packages[] | . as $$p | select(($$p.name != $$hpkg.name or norm($$p.manifest_path) != norm($$hpkg.manifest_path)) and ($$ws_norm | has($$p.name))) | \
	                 if $$p.source != null then \
	                   "isolated harness \($$hpkg.name) resolves workspace package \($$p.name) from external source \($$p.source)" \
	                 elif norm($$p.manifest_path) != $$ws_norm[$$p.name] then \
	                   "isolated harness \($$hpkg.name) resolves \($$p.name) at \($$p.manifest_path) instead of production manifest \($$ws_norm[$$p.name])" \
	                 else empty end] \
	             end)) as $$errs | \
	         if ($$errs | length) > 0 then error($$errs | join("; ")) \
	         elif $$structural == 1 then "verified isolated harness: \($$hpkg.name) (structural)" \
	         else "verified isolated harness: \($$hpkg.name)" end \
	       end'); \
	    harness_summary=$${harness_summary%$$'\r'}; \
	    printf '%s\n' "$$harness_summary"; \
	    if [[ $$structural_only -eq 0 ]]; then \
	      "$(CARGO)" check --locked --manifest-path "$$manifest" --target-dir "$(ISOLATED_TARGET_DIR)" --all-targets; \
	    fi; \
	  done <<< "$$rel_list"; \
	done <<< "$$catalog_bases"; \
	if [[ $$harness_count -eq 0 ]]; then \
	  printf 'error: no isolated verification harnesses discovered from catalog metadata\n' >&2; \
	  exit 1; \
	fi; \
	printf 'verified isolated harnesses: %d/%d\n' "$$harness_count" "$$harness_count"

features:
	@set -euo pipefail; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	pairs=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er \
	  '[.packages[] | select(any(.targets // [] | .[]; .kind | index("lib"))) | \
	    .name as $$package | .features | keys | \
	    map(select(. != "default" and . != "alloc" and . != "std" and \
	      . != "advanced" and . != "concurrent" and . != "frameworks")) | \
	    .[] | [$$package, .] | @tsv] | \
	   if length == 0 then error("no isolated features found") else .[] end'); \
	while IFS=$$'\t' read -r package feature; do \
	  feature=$${feature%$$'\r'}; \
	  printf '\nChecking isolated feature: %s of %s\n' "$$feature" "$$package"; \
	  "$(CARGO)" clippy -p "$$package" --lib --no-default-features --features "$$feature" --locked -- -D warnings; \
	  "$(CARGO)" test -p "$$package" --no-default-features --features "$$feature" --locked; \
	  RUSTDOCFLAGS="$${RUSTDOCFLAGS:+$${RUSTDOCFLAGS} }-D warnings" \
	    "$(CARGO)" doc -p "$$package" --no-default-features --features "$$feature" --no-deps --locked; \
	done <<< "$$pairs"

examples:
	@set -euo pipefail; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	examples=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er \
	  '[.packages[] | select(.name == "$(FACADE)")] | \
	   if length != 1 then error("expected one Frost package") else .[0] end | \
	   [.targets[] | select(.kind | index("example")) | .name] | \
	   if length == 0 then error("no examples found") else .[] end'); \
	while IFS= read -r example; do \
	  example=$${example%$$'\r'}; \
	  "$(CARGO)" run -p "$(FACADE)" --example "$$example" --all-features --locked; \
	done <<< "$$examples"

integers:
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(INTEGER)" --locked --no-default-features --features int-set --test integer_sets --test integer_output --test ranked_storage --test ranked_map --test ranked_bag --test ranked_multimap --test policy_mutants
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(INTEGER)" --locked --release --test integer_sets --test integer_output --test ranked_storage --test ranked_map --test ranked_bag --test ranked_multimap --test policy_mutants
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(FACADE)" --locked --release --features int-set,arc-swap-1 --test integer_sets --test integer_output
	"$(CARGO)" test --locked --manifest-path crates/frost-collections/verification/int-key-downstream/Cargo.toml
	"$(CARGO)" test --locked --manifest-path crates/frost-collections/verification/int-key-downstream/Cargo.toml --features roaring-0_12

# Nothing is published, and `cargo package` cannot resolve unpublished path
# siblings. So the file set each member would package is copied into a fresh
# scratch workspace and built and tested there (CRATES.md CR-DEP-5). Every
# member's parsed `cargo package --list` must exclude `verification/**` and
# `fuzz/**`, and `frost-interval` must package `tests/tree.proptest-regressions`
# containing both saved `cc` seed records. Each run makes a new directory;
# `make clean` removes them with the rest of target/.
package:
	@set -euo pipefail; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	members=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er \
	  '[.packages[] | [.name, .manifest_path] | @tsv] | \
	   if length == 0 then error("no workspace members found") else .[] end'); \
	root=$$(pwd -P); \
	mkdir -p "$(PACKAGE_CHECK_DIR)"; \
	scratch=$$(mktemp -d "$(PACKAGE_CHECK_DIR)/workspace.XXXXXX"); \
	cp Cargo.toml Cargo.lock rust-toolchain.toml "$$scratch/"; \
	while IFS=$$'\t' read -r name manifest; do \
	  manifest=$${manifest%$$'\r'}; \
	  source_dir=$$(cd "$$(dirname "$$manifest")" && pwd -P); \
	  member=$${source_dir#"$$root"/}; \
	  files=$$("$(CARGO)" package --list --locked --allow-dirty -p "$$name"); \
	  file_count=0; \
	  has_interval_seeds=0; \
	  while IFS= read -r file; do \
	    file=$${file%$$'\r'}; \
	    [[ -z $$file ]] && continue; \
	    file=$${file//\\//}; \
	    file_count=$$((file_count + 1)); \
	    if [[ $$file == verification || $$file == verification/* || $$file == fuzz || $$file == fuzz/* ]]; then \
	      printf 'error: package %s lists forbidden path %s\n' "$$name" "$$file" >&2; \
	      exit 1; \
	    fi; \
	    if [[ $$name == frost-interval && $$file == tests/tree.proptest-regressions ]]; then \
	      has_interval_seeds=1; \
	    fi; \
	    if [[ -f "$$source_dir/$$file" && $$file != Cargo.lock ]]; then \
	      mkdir -p "$$scratch/$$member/$$(dirname "$$file")"; \
	      cp "$$source_dir/$$file" "$$scratch/$$member/$$file"; \
	    fi; \
	  done <<< "$$files"; \
	  if [[ $$file_count -eq 0 ]]; then \
	    printf 'error: package %s returned an empty file list\n' "$$name" >&2; \
	    exit 1; \
	  fi; \
	  if [[ $$name == frost-interval ]]; then \
	    if [[ $$has_interval_seeds -ne 1 ]]; then \
	      printf 'error: frost-interval package omits tests/tree.proptest-regressions\n' >&2; \
	      exit 1; \
	    fi; \
	    seed_file="$$scratch/$$member/tests/tree.proptest-regressions"; \
	    if [[ ! -f $$seed_file ]]; then \
	      printf 'error: frost-interval packaged seed file missing at %s\n' "$$seed_file" >&2; \
	      exit 1; \
	    fi; \
	    for required_seed in \
	      3ee2eaf488b0dac804b2cc740f19e549ab097448a04cf47ed6e84906d2b2212c \
	      12bf46a0325465dfa2a19da46588c249f92b1da24538a9b5e01eb3197852abe4; do \
	      seed_found=0; \
	      while IFS= read -r seed_line || [[ -n $$seed_line ]]; do \
	        seed_line=$${seed_line%$$'\r'}; \
	        if [[ $$seed_line == "cc $$required_seed" || $$seed_line == "cc $$required_seed "* || $$seed_line == "cc $$required_seed"$$'\t'* ]]; then \
	          seed_found=1; \
	          break; \
	        fi; \
	      done < "$$seed_file"; \
	      if [[ $$seed_found -ne 1 ]]; then \
	        printf 'error: frost-interval tests/tree.proptest-regressions is missing required seed cc %s\n' "$$required_seed" >&2; \
	        exit 1; \
	      fi; \
	    done; \
	  fi; \
	done <<< "$$members"; \
	"$(CARGO)" test --manifest-path "$$scratch/Cargo.toml" \
	  --target-dir "$(PACKAGE_CHECK_DIR)/target" --workspace --all-features --locked

embedded:
	@set -euo pipefail; \
	for target in "$(EMBEDDED_NO_ATOMICS_TARGET)" "$(EMBEDDED_TARGET)"; do \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features domain --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features alloc --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features int-set --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features succinct --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features persistent-int-set --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features interval --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features int-set,interval --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features lpm --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features lpm,int-set --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features lpm,ipnet-2 --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features lpm,cidr-0_3 --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features prefix --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features mphf --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features filter --target "$$target"; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features rapidhash-4 --target "$$target"; \
	  "$(CARGO)" rustc --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --bin embedded_link --locked --no-default-features --features rapidhash-4 --target "$$target" -- -C panic=abort -C link-arg=-erust_begin_unwind; \
	  if [[ $$target == "$(EMBEDDED_NO_ATOMICS_TARGET)" ]]; then \
	    RUSTFLAGS="$${RUSTFLAGS:+$${RUSTFLAGS} }--cfg portable_atomic_unsafe_assume_single_core" \
	      "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features jiff-0_2 --target "$$target"; \
	  else \
	    "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features jiff-0_2 --target "$$target"; \
	  fi; \
	  "$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features --features time-0_3 --target "$$target"; \
	done; \
	"$(CARGO)" rustc --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --bin embedded_link --locked --no-default-features --features foldhash-0_2 --target "$(EMBEDDED_TARGET)" -- -C panic=abort -C link-arg=-erust_begin_unwind; \
	"$(CARGO)" build -p "$(FACADE)" --lib --locked --no-default-features \
	  --features domain,alloc,hashbrown-0_17,indexmap-2,smallvec-1,arrayvec-0_7,fixedbitset-0_5,slotmap-1,phf-0_14,rapidhash-4,foldhash-0_2,serde-1,borsh-1,schemars-1,int-set,succinct,persistent-int-set,interval,lpm,ipnet-2,cidr-0_3,prefix,mphf,filter,jiff-0_2,time-0_3 \
	  --target "$(EMBEDDED_TARGET)"

# Stable rustdoc accepts any error for a `compile_fail` doctest. The pinned
# nightly checks the stated error code, so a doctest cannot pass for a wrong
# reason such as an unresolved import.
doctest-codes: compile-fail-check
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --workspace --doc --all-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/domain-downstream/Cargo.toml --no-default-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/domain-downstream/Cargo.toml --all-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/int-key-downstream/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/int-key-downstream/Cargo.toml --features roaring-0_12 --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --no-default-features --features alloc --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --no-default-features --features arc-swap-1 --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --all-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/exotic-downstream/Cargo.toml --no-default-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" "+$(MIRI_TOOLCHAIN)" test --doc --manifest-path crates/frost-collections/verification/exotic-downstream/Cargo.toml --all-features --locked

miri: doctest-codes
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(BUF)" --locked --test inline_buf
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-tree-borrows -Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(BUF)" --locked --test inline_buf
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(STORED)" --locked --test inline_safety --test families --test core_review -- --skip under_random_ops
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-tree-borrows -Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(STORED)" --locked --test inline_safety
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-tree-borrows -Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(STORED)" --locked --test exhaustive_collections inline_ownership_exhausts_three_operation_traces
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(INTEGER)" --locked --no-default-features --features int-set \
	    --target i686-unknown-linux-gnu --test integer_sets dense_ -- --test-threads=1 \
	    --skip mixed_counts_clip_dense_words_at_chunk_edges
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(INTEGER)" --locked --no-default-features --features int-set \
	    --target i686-unknown-linux-gnu --lib integer::storage::word::tests -- --test-threads=1
	$(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(INTEGER)" --locked --no-default-features --features int-set \
	    --target i686-unknown-linux-gnu --lib integer::storage::tests -- --test-threads=1 \
	    --skip integer::storage::tests::early_survey_exit_selects_the_same_backend_as_a_complete_survey
	@set -euo pipefail; \
	for case_name in \
	  integer::chunked::tests::partial_fold_resumes_near_chunk_ends_without_repeating_next_chunk \
	  integer::chunked::tests::full_chunk_runs_and_early_break_are_bounded \
	  integer::chunked::tests::unchanged_overlapping_containers_keep_their_allocations \
	  integer::chunked::tests::dense_promotion_splits_windows_on_container_boundaries \
	  integer::dense::tests::deleting_from_an_empty_window_is_a_no_op \
	  integer::dense::tests::dense_runs_preserve_word_edges_and_the_maximum_code; do \
	  $(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	    $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(INTEGER)" --locked --no-default-features --features int-set \
	      --target i686-unknown-linux-gnu --lib "$$case_name" -- --exact --test-threads=1; \
	done
	@set -euo pipefail; \
	for case_name in canonical_hash_events_match_across_representations_and_boundaries \
	  canonical_hash_scout_thresholds_are_representation_independent \
	  equality_and_hash_ignore_dense_padding_and_construction_history \
	  empty_operands_and_identity_shortcuts_do_not_bypass_limits \
	  output_policy_overrides_are_checked_and_retained; do \
	  $(NO_KACHE_ENV) MIRIFLAGS='-Zmiri-strict-provenance' \
	    $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(INTEGER)" --locked --no-default-features --features int-set \
	      --target i686-unknown-linux-gnu --test integer_output "$$case_name" -- --exact --test-threads=1; \
	done
	+$(MAKE) miri-survey

# Preserve every planner input, word width, and policy while resetting Miri's
# finite simulated address space between cases. No validation is disabled.
miri-survey:
	+$(MAKE) -j$(MIRI_SURVEY_JOBS) $(MIRI_SURVEY_SHARDS)

$(MIRI_SURVEY_SHARDS):
	$(NO_KACHE_ENV) FROST_MIRI_SURVEY_CASE="$(patsubst miri-survey-%,%,$@)" \
	  MIRIFLAGS='-Zmiri-strict-provenance -Zmiri-env-forward=FROST_MIRI_SURVEY_CASE' \
	  $(REQUIRE_TESTS) "$(CARGO)" "+$(MIRI_TOOLCHAIN)" miri test -p "$(INTEGER)" --locked --no-default-features --features int-set \
	    --target i686-unknown-linux-gnu --lib \
	    integer::storage::tests::early_survey_exit_selects_the_same_backend_as_a_complete_survey \
	    -- --exact --test-threads=1

bounded:
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(STORED)" --locked --test exhaustive_collections
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(ADAPTERS)" --locked --test adapter_contracts --features fixedbitset-0_5 dense::
	$(REQUIRE_TESTS) "$(CARGO)" test -p "$(CONCURRENT)" --locked --test publication_model -- --nocapture
	# Native property helpers; this does not execute a symbolic solver.
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-domain/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-buf/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-stored/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-adapters/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-integer/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-interval/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-trie/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-mphf/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-filter/verification/kani/Cargo.toml --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/domain-downstream/Cargo.toml --no-default-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/domain-downstream/Cargo.toml --all-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --no-default-features --features alloc --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --no-default-features --features int-set --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --no-default-features --features interval --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --no-default-features --features arc-swap-1 --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/profile-downstream/Cargo.toml --all-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/exotic-downstream/Cargo.toml --no-default-features --locked
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-collections/verification/exotic-downstream/Cargo.toml --all-features --locked

loom:
	$(REQUIRE_TESTS) --total "$(CARGO)" test --manifest-path crates/frost-concurrent/verification/loom/Cargo.toml --release --locked

kani:
	set -e; \
	set -- frost-domain frost-buf frost-stored frost-adapters frost-integer frost-interval frost-trie frost-mphf frost-filter; \
	if [[ -n $$KANI_CRATE ]]; then \
		selected=; \
		for crate; do \
			if [ "$$crate" = "$$KANI_CRATE" ]; then \
				selected=$$crate; \
				break; \
			fi; \
		done; \
		if [[ -z $$selected ]]; then \
			printf 'Unknown KANI_CRATE %q. Expected one of: %s\n' "$$KANI_CRATE" "$$*" >&2; \
			exit 2; \
		fi; \
		set -- "$$selected"; \
	fi; \
	"$(CARGO)" kani --version; \
	for crate; do \
		(cd "crates/$$crate/verification/kani" && $(NO_KACHE_ENV) "$(CARGO)" kani --lib); \
	done

# Fails when Verus is absent or is not the pinned release.
verus:
	"$(VERUS)" --version | grep -F "$(VERUS_VERSION)"
	"$(VERUS)" --crate-type=lib crates/frost-core/verification/verus/src/lib.rs

nextest:
	"$(CARGO)" nextest --version
	"$(CARGO)" nextest run --workspace --config-file .config/nextest.toml --profile "$(NEXTEST_PROFILE)" --all-features --locked

coverage:
	"$(CARGO)" llvm-cov --version
	mkdir -p "$(COVERAGE_OUTPUT_DIR)"
	set -euo pipefail; \
	cov_set=0; prof_set=0; \
	if [[ -n $${LLVM_COV:-} ]]; then cov_set=1; fi; \
	if [[ -n $${LLVM_PROFDATA:-} ]]; then prof_set=1; fi; \
	if ((cov_set != prof_set)); then \
	  printf 'error: LLVM_COV and LLVM_PROFDATA must both be set when overriding LLVM tools\n' >&2; \
	  exit 2; \
	fi; \
	rustc_info=$$("$${RUSTC:-rustc}" -vV); \
	  host_line=$$(printf '%s\n' "$$rustc_info" | "$(JQ)" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p'); \
	  toolchain_ver=$$(printf '%s\n' "$$rustc_info" | "$(JQ)" -rR 'select(startswith("release: ")) | sub("^release: "; "")' | sed -n '1p'); \
	  rustc_commit=$$(printf '%s\n' "$$rustc_info" | "$(JQ)" -rR 'select(startswith("commit-hash: ")) | sub("^commit-hash: "; "")' | sed -n '1p'); \
	  [[ -n $$rustc_commit ]] || rustc_commit="unknown"; \
	  llvm_cov_version="unknown"; \
	  llvm_profdata_version="unknown"; \
	  if ((cov_set == 1)); then \
	    if [[ ! -x $$LLVM_COV || ! -x $$LLVM_PROFDATA ]]; then \
	      printf 'error: LLVM_COV and LLVM_PROFDATA must be executable\n' >&2; \
	      exit 2; \
	    fi; \
	    llvm_pair_scope="external_llvm_pair"; \
	    if cov_ver=$$("$$LLVM_COV" --version 2>&1); then llvm_cov_version=$$(printf '%s\n' "$$cov_ver" | sed -n '1p'); fi; \
	    if prof_ver=$$("$$LLVM_PROFDATA" --version 2>&1); then llvm_profdata_version=$$(printf '%s\n' "$$prof_ver" | sed -n '1p'); fi; \
	    [[ -n $$llvm_cov_version ]] || llvm_cov_version="unknown"; \
	    [[ -n $$llvm_profdata_version ]] || llvm_profdata_version="unknown"; \
	  else \
	    llvm_pair_scope="bundled_llvm_tools"; \
	    sysroot=$$("$${RUSTC:-rustc}" --print sysroot 2>/dev/null || true); \
	    bundled_cov="$$sysroot/lib/rustlib/$$host_line/bin/llvm-cov"; \
	    bundled_prof="$$sysroot/lib/rustlib/$$host_line/bin/llvm-profdata"; \
	    if [[ -n $$sysroot && -n $$host_line && -x $$bundled_cov && -x $$bundled_prof ]]; then \
	      if cov_ver=$$("$$bundled_cov" --version 2>&1); then llvm_cov_version=$$(printf '%s\n' "$$cov_ver" | sed -n '1p'); fi; \
	      if prof_ver=$$("$$bundled_prof" --version 2>&1); then llvm_profdata_version=$$(printf '%s\n' "$$prof_ver" | sed -n '1p'); fi; \
	      [[ -n $$llvm_cov_version ]] || llvm_cov_version="unknown"; \
	      [[ -n $$llvm_profdata_version ]] || llvm_profdata_version="unknown"; \
	    fi; \
	  fi; \
	  rustc_env="$${RUSTC:-}"; \
	  rustup_tc="$${RUSTUP_TOOLCHAIN:-}"; \
	  effective_target="$${CARGO_BUILD_TARGET:-$$host_line}"; \
	  llvm_ver=$$("$(CARGO)" llvm-cov --version); \
	  src_rev="unknown"; src_dirty=true; \
	  if src_head=$$("$(GIT)" rev-parse HEAD 2>/dev/null) && [[ -n $$src_head ]]; then \
	    src_rev="$$src_head"; \
	    if git_st=$$("$(GIT)" status --porcelain 2>/dev/null) && [[ -z $$git_st ]]; then src_dirty=false; else src_dirty=true; fi; \
	  fi; \
	  cov_cmd=("$(CARGO)" llvm-cov --workspace --all-features --locked --json --summary-only --ignore-filename-regex "$(COVERAGE_IGNORE_REGEX)" --output-path "$(COVERAGE_OUTPUT_DIR)/source-summary.json"); \
	  argv_json=$$(printf '%s\n' "$${cov_cmd[@]}" | "$(JQ)" -R . | "$(JQ)" -s .); \
	  cov_rc=0; \
	  if $(NO_KACHE_ENV) CARGO_TARGET_DIR="$(COVERAGE_TARGET_DIR)" "$${cov_cmd[@]}"; then \
	    cov_rc=0; \
	  else \
	    cov_rc=$$?; \
	  fi; \
	  raw_sha_json="null"; \
	  if [[ -f "$(COVERAGE_OUTPUT_DIR)/source-summary.json" ]]; then \
	    if command -v sha256sum >/dev/null 2>&1; then \
	      raw_sha=$$(sha256sum "$(COVERAGE_OUTPUT_DIR)/source-summary.json"); \
	    else \
	      raw_sha=$$(shasum -a 256 "$(COVERAGE_OUTPUT_DIR)/source-summary.json"); \
	    fi; \
	    raw_sha=$${raw_sha%% *}; \
	    raw_sha_json=$$(printf '%s' "$$raw_sha" | "$(JQ)" -R .); \
	  fi; \
	  "$(JQ)" -n \
	    --arg host "$$effective_target" \
	    --arg host_triple "$$host_line" \
	    --arg toolchain "$$toolchain_ver" \
	    --arg rustc_commit "$$rustc_commit" \
	    --arg rustc_override "$$rustc_env" \
	    --arg rustup_toolchain "$$rustup_tc" \
	    --arg llvm_cov "$$llvm_ver" \
	    --arg llvm_pair_scope "$$llvm_pair_scope" \
	    --arg llvm_cov_version "$$llvm_cov_version" \
	    --arg llvm_profdata_version "$$llvm_profdata_version" \
	    --arg ignore "$(COVERAGE_IGNORE_REGEX)" \
	    --arg src_rev "$$src_rev" \
	    --argjson src_dirty "$$src_dirty" \
	    --argjson command_argv "$$argv_json" \
	    --argjson raw_sha "$$raw_sha_json" \
	    --argjson tool_exit "$$cov_rc" \
	    '{schema:"frost-coverage-scope/v1",host_target:$$host,host_triple:$$host_triple,toolchain_version:$$toolchain,rustc_commit:$$rustc_commit,rustc_override:$$rustc_override,rustup_toolchain_override:$$rustup_toolchain,tool_version:$$llvm_cov,llvm_pair_scope:$$llvm_pair_scope,llvm_cov_version:$$llvm_cov_version,llvm_profdata_version:$$llvm_profdata_version,source_revision:$$src_rev,source_dirty:$$src_dirty,features:"all-features",ignore_filename_regex:$$ignore,command_argv:$$command_argv,raw_summary_sha256:$$raw_sha,tool_exit_code:$$tool_exit,baseline_reference:"verification/crate-standards-validation/baseline-coverage.json",baseline_target:"aarch64-apple-darwin"}' \
	    >"$(COVERAGE_OUTPUT_DIR)/scope-metadata.json"; \
	  if ((cov_rc != 0)); then exit "$$cov_rc"; fi

coverage-gate:
	"$(CARGO)" llvm-cov --version
	mkdir -p "$(COVERAGE_OUTPUT_DIR)"
	set -euo pipefail; \
	cov_set=0; prof_set=0; \
	if [[ -n $${LLVM_COV:-} ]]; then cov_set=1; fi; \
	if [[ -n $${LLVM_PROFDATA:-} ]]; then prof_set=1; fi; \
	if ((cov_set != prof_set)); then \
	  printf 'error: LLVM_COV and LLVM_PROFDATA must both be set when overriding LLVM tools\n' >&2; \
	  exit 2; \
	fi; \
	rustc_info=$$("$${RUSTC:-rustc}" -vV); \
	  host_line=$$(printf '%s\n' "$$rustc_info" | "$(JQ)" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p'); \
	  toolchain_ver=$$(printf '%s\n' "$$rustc_info" | "$(JQ)" -rR 'select(startswith("release: ")) | sub("^release: "; "")' | sed -n '1p'); \
	  rustc_commit=$$(printf '%s\n' "$$rustc_info" | "$(JQ)" -rR 'select(startswith("commit-hash: ")) | sub("^commit-hash: "; "")' | sed -n '1p'); \
	  [[ -n $$rustc_commit ]] || rustc_commit="unknown"; \
	  llvm_cov_version="unknown"; \
	  llvm_profdata_version="unknown"; \
	  if ((cov_set == 1)); then \
	    if [[ ! -x $$LLVM_COV || ! -x $$LLVM_PROFDATA ]]; then \
	      printf 'error: LLVM_COV and LLVM_PROFDATA must be executable\n' >&2; \
	      exit 2; \
	    fi; \
	    llvm_pair_scope="external_llvm_pair"; \
	    if cov_ver=$$("$$LLVM_COV" --version 2>&1); then llvm_cov_version=$$(printf '%s\n' "$$cov_ver" | sed -n '1p'); fi; \
	    if prof_ver=$$("$$LLVM_PROFDATA" --version 2>&1); then llvm_profdata_version=$$(printf '%s\n' "$$prof_ver" | sed -n '1p'); fi; \
	    [[ -n $$llvm_cov_version ]] || llvm_cov_version="unknown"; \
	    [[ -n $$llvm_profdata_version ]] || llvm_profdata_version="unknown"; \
	  else \
	    llvm_pair_scope="bundled_llvm_tools"; \
	    sysroot=$$("$${RUSTC:-rustc}" --print sysroot 2>/dev/null || true); \
	    bundled_cov="$$sysroot/lib/rustlib/$$host_line/bin/llvm-cov"; \
	    bundled_prof="$$sysroot/lib/rustlib/$$host_line/bin/llvm-profdata"; \
	    if [[ -n $$sysroot && -n $$host_line && -x $$bundled_cov && -x $$bundled_prof ]]; then \
	      if cov_ver=$$("$$bundled_cov" --version 2>&1); then llvm_cov_version=$$(printf '%s\n' "$$cov_ver" | sed -n '1p'); fi; \
	      if prof_ver=$$("$$bundled_prof" --version 2>&1); then llvm_profdata_version=$$(printf '%s\n' "$$prof_ver" | sed -n '1p'); fi; \
	      [[ -n $$llvm_cov_version ]] || llvm_cov_version="unknown"; \
	      [[ -n $$llvm_profdata_version ]] || llvm_profdata_version="unknown"; \
	    fi; \
	  fi; \
	  rustc_env="$${RUSTC:-}"; \
	  rustup_tc="$${RUSTUP_TOOLCHAIN:-}"; \
	  rustflags_env="$${RUSTFLAGS:-}$${CARGO_ENCODED_RUSTFLAGS:-}"; \
	  effective_target="$${CARGO_BUILD_TARGET:-$$host_line}"; \
	  llvm_ver=$$("$(CARGO)" llvm-cov --version); \
	  src_rev="unknown"; src_dirty=true; \
	  if src_head=$$("$(GIT)" rev-parse HEAD 2>/dev/null) && [[ -n $$src_head ]]; then \
	    src_rev="$$src_head"; \
	    if git_st=$$("$(GIT)" status --porcelain 2>/dev/null) && [[ -z $$git_st ]]; then src_dirty=false; else src_dirty=true; fi; \
	  fi; \
	  if [[ $$effective_target == aarch64-apple-darwin && $$toolchain_ver == 1.99.1 && $$rustc_commit == 58cf8f9c35b355199727627d07ae34a4e2846d67 && ( -z "$$rustup_tc" || $$rustup_tc == 1.99.1 ) && -z "$$rustflags_env" && $$llvm_ver == "cargo-llvm-cov 0.9.3" && $$llvm_pair_scope == external_llvm_pair && $$llvm_cov_version == "Homebrew LLVM version 23.1.7" && $$llvm_profdata_version == "Homebrew LLVM version 23.1.7" && "$(COVERAGE_IGNORE_REGEX)" == "(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/" ]]; then \
	    ratchet_mode="scoped_exact_ratchet_enforced"; \
	  else \
	    ratchet_mode="portable_adoption_floor_only_cross_target"; \
	  fi; \
	  cov_cmd=("$(CARGO)" llvm-cov --workspace --all-features --locked --json --summary-only --ignore-filename-regex "$(COVERAGE_IGNORE_REGEX)" --fail-under-lines "$(COVERAGE_MIN_LINES)" --fail-under-functions "$(COVERAGE_MIN_FUNCTIONS)" --fail-under-regions "$(COVERAGE_MIN_REGIONS)" --output-path "$(COVERAGE_OUTPUT_DIR)/source-summary.json"); \
	  argv_json=$$(printf '%s\n' "$${cov_cmd[@]}" | "$(JQ)" -R . | "$(JQ)" -s .); \
	  cov_rc=0; \
	  if $(NO_KACHE_ENV) CARGO_TARGET_DIR="$(COVERAGE_TARGET_DIR)" "$${cov_cmd[@]}"; then \
	    cov_rc=0; \
	  else \
	    cov_rc=$$?; \
	  fi; \
	  raw_sha_json="null"; \
	  if [[ -f "$(COVERAGE_OUTPUT_DIR)/source-summary.json" ]]; then \
	    if command -v sha256sum >/dev/null 2>&1; then \
	      raw_sha=$$(sha256sum "$(COVERAGE_OUTPUT_DIR)/source-summary.json"); \
	    else \
	      raw_sha=$$(shasum -a 256 "$(COVERAGE_OUTPUT_DIR)/source-summary.json"); \
	    fi; \
	    raw_sha=$${raw_sha%% *}; \
	    raw_sha_json=$$(printf '%s' "$$raw_sha" | "$(JQ)" -R .); \
	  fi; \
	  "$(JQ)" -n \
	    --arg host "$$effective_target" \
	    --arg host_triple "$$host_line" \
	    --arg toolchain "$$toolchain_ver" \
	    --arg rustc_commit "$$rustc_commit" \
	    --arg rustc_override "$$rustc_env" \
	    --arg rustup_toolchain "$$rustup_tc" \
	    --arg llvm_cov "$$llvm_ver" \
	    --arg llvm_pair_scope "$$llvm_pair_scope" \
	    --arg llvm_cov_version "$$llvm_cov_version" \
	    --arg llvm_profdata_version "$$llvm_profdata_version" \
	    --arg ignore "$(COVERAGE_IGNORE_REGEX)" \
	    --arg mode "$$ratchet_mode" \
	    --arg src_rev "$$src_rev" \
	    --argjson src_dirty "$$src_dirty" \
	    --argjson command_argv "$$argv_json" \
	    --argjson raw_sha "$$raw_sha_json" \
	    --argjson tool_exit "$$cov_rc" \
	    '{schema:"frost-coverage-scope/v1",host_target:$$host,host_triple:$$host_triple,toolchain_version:$$toolchain,rustc_commit:$$rustc_commit,rustc_override:$$rustc_override,rustup_toolchain_override:$$rustup_toolchain,tool_version:$$llvm_cov,llvm_pair_scope:$$llvm_pair_scope,llvm_cov_version:$$llvm_cov_version,llvm_profdata_version:$$llvm_profdata_version,source_revision:$$src_rev,source_dirty:$$src_dirty,features:"all-features",ignore_filename_regex:$$ignore,command_argv:$$command_argv,raw_summary_sha256:$$raw_sha,tool_exit_code:$$tool_exit,portable_floor:{lines:$(COVERAGE_MIN_LINES),functions:$(COVERAGE_MIN_FUNCTIONS),regions:$(COVERAGE_MIN_REGIONS)},ratchet_mode:$$mode,baseline_reference:"verification/crate-standards-validation/baseline-coverage.json",baseline_target:"aarch64-apple-darwin"}' \
	    >"$(COVERAGE_OUTPUT_DIR)/scope-metadata.json"; \
	  if ((cov_rc != 0)); then exit "$$cov_rc"; fi; \
	  if [[ $$ratchet_mode == scoped_exact_ratchet_enforced ]]; then \
	    JQ="$(JQ)" "$(SHELL)" scripts/coverage-observe.sh check-ratchet \
	      --baseline verification/crate-standards-validation/baseline-coverage.json \
	      --raw "$(COVERAGE_OUTPUT_DIR)/source-summary.json" \
	      --policy verification/coverage/coverage-policy.json; \
	  fi

coverage-branch:
	MIRI_TOOLCHAIN="$(MIRI_TOOLCHAIN)" COVERAGE_IGNORE_REGEX="$(COVERAGE_IGNORE_REGEX)" \
	  CARGO="$(CARGO)" JQ="$(JQ)" GIT="$(GIT)" \
	  "$(SHELL)" scripts/coverage-observe.sh branch \
	    --output-dir "$(COVERAGE_OUTPUT_DIR)" \
	    --target-dir "$(COVERAGE_TARGET_DIR)-branch"

coverage-profiles:
	COVERAGE_IGNORE_REGEX="$(COVERAGE_IGNORE_REGEX)" \
	  CARGO="$(CARGO)" JQ="$(JQ)" GIT="$(GIT)" \
	  "$(SHELL)" scripts/coverage-observe.sh profiles

mutants:
	"$(CARGO)" mutants --version
	mkdir -p "$(MUTANTS_OUTPUT_DIR)"
	"$(CARGO)" mutants --config "$(MUTANTS_CONFIG)" --output "$(MUTANTS_OUTPUT_DIR)"

mutants-priority:
	@set -euo pipefail; \
	if [[ -z $$MUTATION_SHARD ]]; then \
	  printf 'error: MUTATION_SHARD is required (e.g., MUTATION_SHARD=buf)\n' >&2; \
	  exit 2; \
	fi; \
	MUTANTS_CONFIG="$(MUTANTS_CONFIG)" CARGO="$(CARGO)" JQ="$(JQ)" GIT="$(GIT)" \
	  "$(SHELL)" scripts/mutation-baseline.sh run-shard "$$MUTATION_SHARD" \
	    --output-dir "$(MUTANTS_OUTPUT_DIR)"

deny:
	"$(CARGO)" deny --offline check licenses bans sources

deny-advisories:
	@set -euo pipefail; \
	case "$${DENY_OFFLINE:-0}" in \
	  0|off|false|'') \
	    "$(CARGO)" deny check advisories ;; \
	  1|on|true) \
	    "$(CARGO)" deny --offline check advisories ;; \
	  *) \
	    printf 'error: DENY_OFFLINE must be 0/off/false or 1/on/true (got: %q)\n' "$${DENY_OFFLINE}" >&2; \
	    exit 2 ;; \
	esac

fuzz-check:
	"$(CARGO)" test --manifest-path crates/frost-integer/fuzz/Cargo.toml \
	  --target-dir "$(FUZZ_TARGET_DIR)" --lib --locked
	"$(CARGO)" test --manifest-path crates/frost-interval/fuzz/Cargo.toml \
	  --target-dir "$(FUZZ_TARGET_DIR)" --lib --locked
	"$(CARGO)" test --manifest-path crates/frost-trie/fuzz/Cargo.toml \
	  --target-dir "$(FUZZ_TARGET_DIR)" --lib --locked
	"$(CARGO)" test --manifest-path crates/frost-mphf/fuzz/Cargo.toml \
	  --target-dir "$(FUZZ_TARGET_DIR)" --lib --locked
	"$(CARGO)" test --manifest-path crates/frost-filter/fuzz/Cargo.toml \
	  --target-dir "$(FUZZ_TARGET_DIR)" --lib --locked

fuzz-smoke: fuzz-check
	"$(CARGO)" fuzz --version
	mkdir -p "$(FUZZ_WORK_CORPUS_DIR)/$(FUZZ_TARGET)"
	$(NO_KACHE_ENV) "$(CARGO)" "+$(FUZZ_TOOLCHAIN)" fuzz run --fuzz-dir "$(FUZZ_DIR)" \
	  --target-dir "$(FUZZ_TARGET_DIR)" "$(FUZZ_TARGET)" \
	  "$(FUZZ_WORK_CORPUS_DIR)/$(FUZZ_TARGET)" \
	  "$(FUZZ_DIR)/corpus/$(FUZZ_TARGET)" -- \
	  -runs="$(FUZZ_RUNS)" -max_total_time="$(FUZZ_MAX_TIME)"

catalog:
	"$(CARGO)" test --locked --manifest-path verification/catalog/Cargo.toml \
	  --target-dir "$(CATALOG_TARGET_DIR)"
	"$(CARGO)" run --locked --manifest-path verification/catalog/Cargo.toml \
	  --target-dir "$(CATALOG_TARGET_DIR)" -- check --root . --require-curated --require-obligations

# Each package with benchmark targets keeps its inventory under its own
# verification/metadata, with target names relative to the package.
catalog-inventory:
	@set -euo pipefail; \
	mkdir -p "$(CATALOG_INVENTORY_DIR)"; \
	metadata=$$("$(CARGO)" metadata --format-version 1 --no-deps --locked); \
	benches=$$(printf '%s\n' "$$metadata" | "$(JQ)" -er \
	  'def slashes: split("\\") | join("/"); \
	   [.packages[] | . as $$package | \
	    ($$package.manifest_path | slashes | rtrimstr("/Cargo.toml")) as $$directory | \
	    .targets[] | select(.kind | index("bench")) | \
	    [$$package.name, $$package.manifest_path, .name, \
	     (.src_path | slashes | ltrimstr($$directory + "/"))] | @tsv] | \
	   if length == 0 then error("no bench targets found") else .[] end'); \
	while IFS=$$'\t' read -r package manifest bench source; do \
	  source=$${source%$$'\r'}; \
	  list_file="$(CATALOG_INVENTORY_DIR)/$$bench.list"; \
	  FROST_BENCH_LIST=1 FROST_BENCH_LIST_META=1 FROST_BENCH_PKG="$$package" "$(CARGO)" bench -p "$$package" --locked --all-features --bench "$$bench" >"$$list_file"; \
	  "$(CARGO)" run --locked --manifest-path verification/catalog/Cargo.toml \
	    --target-dir "$(CATALOG_TARGET_DIR)" -- inventory "$$source" "$$list_file" \
	    --root "$$(dirname "$$manifest")" --require-runtime-tags; \
	done <<< "$$benches"

SHELL_SCRIPTS := scripts/*.sh "$(AB_HARNESS_DIR)/prepare-baseline.sh"
SHELL_TEST_FILES ?= verification/shell
shell-lint:
	"$(SHELLCHECK)" --shell=bash --severity=info $(SHELL_SCRIPTS) verification/shell/*.bats
	"$(SHFMT)" -ln bash -d -i 2 -ci -bn $(SHELL_SCRIPTS)
	"$(SHFMT)" -ln bats -d -i 2 -ci -bn verification/shell/*.bats

shell-check: shell-lint
	+$(MAKE) shell-test

shell-test:
	FROST_TEST_BASH="$(SHELL_TEST_BASH)" FROST_TEST_MAKE="$(MAKE)" FROST_TEST_BATS="$(BATS)" "$(BATS)" $(SHELL_TEST_FILES)

shell-portability:
	JQ="$(JQ)" SHELLCHECK="$(SHELLCHECK)" SHFMT="$(SHFMT)" BATS="$(BATS)" \
	  "$(SHELL)" scripts/shell-portability.sh

# Same-executable timing comparison; see verification/integer-optimizations.
# Run it alone on a quiet host. The output is CSV on stdout.
integer-ab:
	@"$(CARGO)" --version >&2
	@git --version >&2
	@tar --version >&2
	@"$(SHELL)" "$(AB_HARNESS_DIR)/prepare-baseline.sh" "$(AB_BASELINE)" >&2
	@"$(CARGO)" build --release $(AB_LOCKED) --manifest-path "$(AB_HARNESS_DIR)/Cargo.toml" >&2
	@"$(AB_HARNESS_DIR)/target/release/frost-integer-optimizations-ab" "$(AB_ROUNDS)"

# Keep the minimum check ahead of Cargo, including listing runs.
define check-ab-rounds
if [[ ! $$AB_ROUNDS =~ ^[0-9]+$$ || $$AB_ROUNDS =~ ^0*[0-2]$$ ]]; then \
  printf 'error: AB_ROUNDS must be an integer >= 3\n' >&2; \
  exit 2; \
fi
endef

bench-sota perf-ab: export AB_ROUNDS := $(AB_ROUNDS)
bench-sota:
	@set -eu; \
	$(check-ab-rounds); \
	exec "$(CARGO)" run --offline --release --locked --manifest-path "$(SOTA_MANIFEST)" --target-dir "$(SOTA_TARGET_DIR)"

perf-ab:
	@set -eu; \
	$(check-ab-rounds); \
	"$(CARGO)" build --offline --release --locked --manifest-path "$(SOTA_MANIFEST)" --target-dir "$(SOTA_TARGET_DIR)"; \
	exe="$(SOTA_TARGET_DIR)/release/frost-sota-comparisons"; \
	if [[ $${FROST_BENCH_LIST:-} == 1 ]]; then exec "$$exe"; fi; \
	host=$$(uname -s); \
	if [[ $$host == Linux ]] && command -v taskset >/dev/null 2>&1; then \
	  export FROST_BENCH_CPU_AFFINITY=taskset-cpu0; \
	  exec taskset -c 0 "$$exe"; \
	fi; \
	printf 'note: perf-ab runs unpinned on %s (Linux taskset CPU pinning unavailable)\n' "$$host" >&2; \
	export FROST_BENCH_CPU_AFFINITY=unpinned; \
	exec "$$exe"

bench-callgrind: export VALGRIND := $(VALGRIND)
bench-callgrind: export CALLGRIND_OUTPUT_DIR := $(CALLGRIND_OUTPUT_DIR)
bench-callgrind:
	@set -euo pipefail; \
	if [[ ! $$CALLGRIND_BENCH =~ ^[A-Za-z0-9_][A-Za-z0-9_-]*$$ ]]; then \
	  printf 'error: invalid CALLGRIND_BENCH: %q\n' "$$CALLGRIND_BENCH" >&2; \
	  exit 2; \
	fi; \
	if ! command -v "$$VALGRIND" >/dev/null 2>&1; then \
	  printf 'error: bench-callgrind requires Valgrind (VALGRIND=%s not found)\n' "$$VALGRIND" >&2; \
	  exit 2; \
	fi; \
	artifacts=$$("$(CARGO)" bench --offline --locked --workspace --all-features --no-run \
	  --bench "$$CALLGRIND_BENCH" --message-format=json); \
	exe=$$(printf '%s\n' "$$artifacts" | "$(JQ)" -ser --arg bench "$$CALLGRIND_BENCH" \
	  '[.[] | select(.reason == "compiler-artifact" and .target.name == $$bench and (.target.kind | index("bench") != null)) \
	   | .executable | select(type == "string")] | unique \
	   | if length == 1 then .[0] else error("expected one native benchmark executable for \($$bench)") end'); \
	exe=$${exe%$$'\r'}; \
	mkdir -p "$$CALLGRIND_OUTPUT_DIR"; \
	exec "$$VALGRIND" --tool=callgrind --cache-sim=yes \
	  "--callgrind-out-file=$$CALLGRIND_OUTPUT_DIR/callgrind.out.%p" "$$exe"

tools-check:
	"$(AST_GREP)" test --config sgconfig.yml
	"$(AST_GREP)" scan --config sgconfig.yml --inspect summary crates
	@set -euo pipefail; \
	if command -v "$(CK)" >/dev/null 2>&1; then \
	  if ck_ver=$$("$(CK)" --version 2>/dev/null); then \
	    if ck_status=$$("$(CK)" --status-json . 2>/dev/null); then \
	      if command -v "$(JQ)" >/dev/null 2>&1; then \
	        if ck_exists=$$(printf '%s\n' "$$ck_status" | "$(JQ)" -ser \
	          'if length == 1 and (.[0] | type == "object") and ((.[0].index_exists | type) == "boolean") then if .[0].index_exists then "true" else "false" end else error("invalid status json") end' 2>/dev/null); then \
	          ck_exists=$${ck_exists%$$'\r'}; \
	          if [[ $$ck_exists == true ]]; then \
	            printf 'ck: %s (index present)\n' "$$ck_ver"; \
	          else \
	            printf 'ck: %s (no local index; run: make semantic-index)\n' "$$ck_ver"; \
	          fi; \
	        else \
	          printf 'ck: %s (index status unknown; invalid --status-json output)\n' "$$ck_ver"; \
	        fi; \
	      else \
	        printf 'ck: %s (index status unknown; install jq to inspect --status-json)\n' "$$ck_ver"; \
	      fi; \
	    else \
	      printf 'ck: %s (no local index; run: make semantic-index)\n' "$$ck_ver"; \
	    fi; \
	  else \
	    printf 'ck: UNAVAILABLE (failed to run %s --version)\n' "$(CK)"; \
	  fi; \
	else \
	  printf 'ck: UNAVAILABLE (optional; install with: brew install artagon/aitools/ck)\n'; \
	fi; \
	if command -v "$(QMD)" >/dev/null 2>&1; then \
	  if qmd_ver=$$("$(QMD)" --version 2>/dev/null); then \
	    if "$(QMD)" collection show frost-docs >/dev/null 2>&1; then \
	      printf 'qmd: %s (collection frost-docs registered)\n' "$$qmd_ver"; \
	    else \
	      printf 'qmd: %s (collection frost-docs not registered; see TOOLS.md)\n' "$$qmd_ver"; \
	    fi; \
	  else \
	    printf 'qmd: UNAVAILABLE (failed to run %s --version)\n' "$(QMD)"; \
	  fi; \
	else \
	  printf 'qmd: UNAVAILABLE (optional; install with: brew install artagon/aitools/qmd)\n'; \
	fi; \
	if command -v "$(KACHE)" >/dev/null 2>&1; then \
	  if kache_ver=$$("$(KACHE)" --version 2>/dev/null); then \
	    printf 'kache: %s (FROST_KACHE=%s; shared host store)\n' "$$kache_ver" "$(FROST_KACHE)"; \
	  else \
	    printf 'kache: UNAVAILABLE (failed to run %s --version)\n' "$(KACHE)"; \
	  fi; \
	else \
	  printf 'kache: UNAVAILABLE (optional; install with: brew install artagon/aitools/kache)\n'; \
	fi

search-index:
	tgrep index --hidden --exclude .git --exclude .idea .

semantic-index:
	@set -euo pipefail; \
	if ! command -v "$(CK)" >/dev/null 2>&1; then \
	  printf 'error: %s not found; install with: brew install artagon/aitools/ck\n' "$(CK)" >&2; \
	  exit 1; \
	fi; \
	"$(CK)" --version; \
	"$(CK)" --index .

clean:
	"$(CARGO)" clean
