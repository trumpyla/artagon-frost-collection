# Design: Verify Public API Obligations, Parameterized Contracts, Coverage/Mutation Baselines, and External Backend Qualification

**Change:** `@change:verify-public-api-and-measurements`
**Target Toolchain:** Rust `1.99.1`, Edition `2024`, root `Makefile` gates (`publish = false`)
**Capabilities (`4` `ADDED`):**
- `@spec:api-obligation-curation` (`frost-wou.6`, `frost-adp`)
- `@spec:parameterized-contract-harness` (`frost-wou.12`)
- `@spec:coverage-and-mutation-baselines` (`frost-wou.7`, `frost-wou.8`, `frost-wou.9`)
- `@spec:external-backend-qualification` (`frost-wou.13`, [ADR-0033](../../../docs/design/adr/0033-high-performance-external-crate-backends.md), [ADR-0034](../../../docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md))

**Provenance Tags:**
- `[verified]` — Directly inspected in workspace manifests, `verification/catalog/src/`, `verification/coverage/`, `verification/mutation/`, `crates/frost-stored/src/adaptive/`, and committed `verification/crate-standards-validation/baseline-coverage.json`.
- `[proposed]` — Wave W1 verification harnesses, catalog curation, obligation inventories, and isolation gates to be implemented and verified before Wave W2/W3 merges.
- `[spike-required]` — Non-host Linux `x86_64` CI coverage/mutation runs and isolated external-backend two-host A/B spikes recorded separately from local macOS `aarch64` runs.

---

## 1. Adaptive Placement Closure and Public API Obligation Curation (`@spec:api-obligation-curation`)

- `[verified]` `crates/frost-stored/src/adaptive/` contains `9` Rust files (`2,907` physical lines, `19` distinct public types, `0` public traits) tightly coupled to `FrozenOrderedMap`, `FrozenVec`, `Compact`/`CompactExt`, and framework adapters while already enforcing `#![forbid(unsafe_code)]`. [ADR-0021](../../../docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md) records `frost-adp = KEEP`, keeping per-crate ownership and coverage denominators stable.
- `[verified]` Across the `13` crate catalogs (`crates/*/verification/metadata/catalog.json`) and root `verification/metadata/catalog.json`, the workspace holds `1,119` distinct case IDs (`442` curated, `677` unreviewed: `656` package + `21` root) and `29` contracts.
- `[proposed]` Before curating the `677` unreviewed records to `0` scaffolds (preserving every existing stable ID per `CR-META-1`), fix three static validation defects in `verification/catalog/src/main.rs` with CLI-level negative fixtures:
  1. **Strict array-shape validation:** Reject missing or non-array required sections (`contracts`, `targets`, `cases`) and malformed optional `isolated` arrays instead of coercing non-arrays to empty slices.
  2. **Cross-kind ID uniqueness:** Enforce one shared ID namespace across `contracts[]` and `cases[]` so an ID such as `C-API-001` cannot collide across kinds.
  3. **Syntax-aware `fn:` / `literal:` checks:** Replace raw substring `text.contains` matching with `syn`-backed declaration inspection so comments or string decoys cannot satisfy a claimed function selector.
- `[proposed]` Synchronize the `8`-owner benchmark roster (including `frost-filter`) across `verification/catalog/README.md`, `docs/maintainers/benchmarks.md`, and `CRATES.md`, and publish per-crate public API obligation files under `verification/crate-standards-validation/api-obligations/` linking each observable public promise to reviewed asserting cases without equating structural discovery with semantic coverage.

---

## 2. Zero-Dependency Parameterized Contract Harness (`@spec:parameterized-contract-harness`)

- `[verified]` `CR-BOUND-1` requires `crates/frost-test-support/Cargo.toml` to keep zero Frost crate dependencies and zero external runtime dependencies.
- `[proposed]` Add a `Makefile` dependency-isolation assertion guaranteeing `crates/frost-test-support/Cargo.toml` keeps `[dependencies]` `100%` empty (no `rstest`, no `proptest`, no Frost crates) and rejecting any non-dev inbound edge into `frost-test-support`.
- `[proposed]` Build `crates/frost-test-support/src/contracts/` with ten focused modules:
  - `mod.rs` (including `__rt` re-exports so macros never rely on ambient prelude paths), `read.rs`, `value.rs`, `freeze_thaw.rs`, `ownership.rs`, `batch.rs`, `algebra.rs`, `exotic.rs`, `concurrent.rs`, plus `policy.rs` (`assert_policy_plan_matches_build!`, `assert_policy_crossovers!`, `assert_policy_rejected_recovery!`) and `backend_parity.rs` (`assert_backend_differential_parity!`).
- `[proposed]` Every runner is a generic function parameterized strictly by closures, function pointers, and `core`/`std` traits (zero Frost trait bounds). Expression-position `#[macro_export] macro_rules!` wrappers accept UFCS capability slots (e.g. `<C as SetContains<K>>::contains`) plus inherent-vs-trait parity checks, contain zero Frost paths and zero `#[cfg(feature = ...)]`, and **never emit `#[test]`**.
- `[proposed]` Owning crates write explicit `#[test] fn contracts_<family>_<axis>()` tests in `crates/<crate>/tests/contracts_<family>.rs` so `verification/catalog` discovers `100%` of cases cleanly. Ownership and unwind runners reuse `DropTracker`, `!Clone` `DropTracked`, and single-armed `PanicProbe` (arming one operation at a time to prevent double-panic aborts). Coverage spans all `41` existing family/profile groups plus `8` Wave W2 hooks and `7` Wave W3 hooks (`56` groups total).

---

## 3. Coverage and Mutation Baselines (`@spec:coverage-and-mutation-baselines`)

- `[verified]` Committed `verification/crate-standards-validation/baseline-coverage.json` (`143` instrumented library files, `rustc 1.99.1`, `cargo-llvm-cov 0.9.3`, `aarch64-apple-darwin`) records `25,198 / 28,828` lines (`87.41%`), `39,967 / 45,396` regions (`88.04%`), and `4,302 / 5,218` functions (`82.45%`); `frost-collections` has `0 / 0` (`N/A`) executable lines.
- `[proposed]` **Matched-scope `>= 90.5% / >= 90.5% / >= 85.5%` lock (`frost-wou.9`):** At fixed denominators, clearing the planning margin (`1000 * covered >= 905 * total` for lines/regions, `>= 855 * total` for functions) requires at least `+892` lines, `+1,117` regions, and `+160` functions across the uncovered library files (led by `frost-domain`, `frost-stored`, `frost-core`, `frost-adapters`, `frost-trie`, `frost-interval`, and `frost-integer`). Freeze a clean measured Wave W1 coverage receipt **before** merging any Wave W2 or Wave W3 production source.
- `[proposed]` **Branch coverage guard (`frost-wou.7`):** Require `branches.count > 0` for any measured branch observation (`frost-coverage-observation/v2`). When LLVM emits zero branch count, retain the raw JSON, write `status: "unmeasured"`, `reason: "zero_branch_denominator"`, `percent: null`, and exit nonzero.
- `[proposed]` **10-row isolated facade profile coverage (`frost-wou.7`):** Add `crates/frost-collections/tests/coverage_profiles.rs` and `make coverage-profiles` measuring `core-only`, `alloc`, `int-set`, `interval`, `prefix`, `mphf`, `filter`, `concurrent`, `succinct`, and `lpm` using `--exclude-from-test` (all members except `frost-collections`) and `--exclude-from-report` (all members outside the row's package set), paired with `cargo tree` closure checks preventing dev-dep `frost-stored/std` leakage. Keep Apple `aarch64`, Linux `x86_64`, nightly branch, and isolated-profile observations in distinct paths (`verification/coverage/{profile-baselines,ci-baselines,branch-baselines}/`) separate from the portable `77/70/77` adoption floor.
- `[proposed]` **Five-shard deterministic mutation baseline (`frost-wou.8`):** Run five file-scoped priority shards (`buf`, `publication`, `set-ops`, `plan`, `integer-policy`) via `cargo +1.99.1 mutants --config .config/mutants.toml --test-tool cargo --test-workspace=true --no-shuffle --jobs 1` with `RUST_TEST_THREADS=1` and `PROPTEST_RNG_SEED=279`. Record `frost-mutation-observation/v1` with score `caught / (caught + missed)` while reporting `timeout` and `unviable` counts separately, and mark promotion **`inconclusive`** while any unclassified timeout remains. Triage survivors in `frost-mutation-triage/v2` with required waiver owner, tracker, rationale, review date, and expiry/recheck trigger (`CRATES.md`). Local `make mutants` runs only when explicitly requested by the maintainer.

---

## 4. External Backend Qualification Foundations (`@spec:external-backend-qualification`)

- `[proposed]` Implement the Wave W1 infrastructure mandated by [ADR-0033](../../../docs/design/adr/0033-high-performance-external-crate-backends.md) and [ADR-0034](../../../docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md) without adding any external collection crate to root `Cargo.toml`/`Cargo.lock`:
  1. Root `deny.toml` and `make deny` enforcing SPDX allowlist (`MIT`, `Apache-2.0`, `Unlicense`, explicit `Zlib` approval for `foldhash`, quarantined `MPL-2.0+` exclusively for existing `imbl` in `frost-adapters`), zero open RustSec advisories, and `imbl-sized-chunks >= 0.2.0` (`RUSTSEC-2026-0292`).
  2. Structured `verification/backend-features.json` tracking feature IDs, upstream pins, tiers, license status, embedded status, and `Makefile` isolation allowlist rows.
  3. Standalone isolated `[workspace]` under `verification/backend-comparisons/` (`frost-backend-comparisons`, added to `Makefile` `forbidden_isolated`) and `scripts/bench-backend-comparisons.sh` for spike-first two-host A/B evaluation (`>= 12` alternating AB/BA rounds, exact oracle validation, raw provenance) preceding any Wave W3 runtime admission.
  4. `contracts/policy.rs` and `contracts/backend_parity.rs` conformance runners in `frost-test-support` ready for Wave W3 policy builders and backend wrappers.
