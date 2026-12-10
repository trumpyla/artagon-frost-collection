# Tasks: `verify-public-api-and-measurements` (Wave W1)

Aligns 1:1 with Wave W1 Beads issues (`frost-adp`, `frost-wou.6`, `frost-wou.7`, `frost-wou.8`, `frost-wou.9`, `frost-wou.12`, `frost-wou.13`) using slots `slot:verify-public-api-and-measurements:<TASK>`. All verification runs through the root `Makefile` with zero new `unsafe` outside `crates/frost-buf/src/buf.rs` and zero catalog ID churn (`CR-META-1`).

## Phase W1-A: Architecture Records & Validator Hardening

- [x] `W1-ADP` Record [ADR-0021](../../../docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md) (`frost-adp = KEEP`), [ADR-0033](../../../docs/design/adr/0033-high-performance-external-crate-backends.md), and [ADR-0034](../../../docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md), index all ratified Wave W1–W3 ADRs (`ADR-0021`–`ADR-0034`) in `docs/design/decisions.md` and `docs/README.md`, and pass `make doc-links`, `make doc-check`, and `openspec validate --all --strict --json` (`frost-adp`, `frost-wou.13`).
- [x] `W1-VAL` Fix the three static validation holes in `verification/catalog/src/main.rs` (strict array shapes, cross-kind case/contract ID uniqueness, `syn`-backed `fn:`/`literal:` verification), add CLI negative fixtures, and synchronize the `8`-owner benchmark roster (`frost-filter`) in `verification/catalog/README.md` (`frost-wou.6`).

## Phase W1-B: Parameterized Contract Harness & Backend Qualification Gates

- [x] `W1-CON` Build zero-dependency `crates/frost-test-support/src/contracts/` (`read`, `value`, `freeze_thaw`, `ownership`, `batch`, `algebra`, `exotic`, `concurrent`, `policy`, `backend_parity`), enforce empty `[dependencies]` and dev-only inbound edges in `Makefile`, and validate macro hygiene (`frost-wou.12`).
- [ ] `W1-EXT` Add root `deny.toml`, `make deny`, `verification/backend-features.json`, and standalone `verification/backend-comparisons/` (`frost-backend-comparisons` added to `Makefile` `forbidden_isolated`) with `scripts/bench-backend-comparisons.sh` and Bats regressions (`frost-wou.13`). *(Partial in Wave W1: root `deny.toml`, `make deny`, and `verification/backend-features.json` are implemented and verified; standalone `verification/backend-comparisons/` and `scripts/bench-backend-comparisons.sh` remain deferred to Wave W2/W3 when candidate external backends land.)*

## Phase W1-C: Crate Obligation Curation & Matched-Scope Coverage Lift

- [x] `W1-CUR` Populate per-crate public API obligation inventories under `verification/crate-standards-validation/api-obligations/`, instantiate parameterized contract conformance suites (`crates/<crate>/tests/contracts_*.rs`) across all `41` existing family/profile groups, and curate all `677` unreviewed cases (`656` package + `21` root) to `0` scaffolds while preserving every existing stable ID (`frost-wou.6`, `frost-wou.12`).
- [x] `W1-COV` Implement positive-denominator branch guard, `10`-profile isolated facade coverage (`crates/frost-collections/tests/coverage_profiles.rs`: `core-only`, `alloc`, `int-set`, `interval`, `prefix`, `mphf`, `filter`, `concurrent`, `succinct`, `lpm`), `frost-coverage-observation/v2`, Linux CI baseline workflow rows, and Bats tests (`frost-wou.7`).
- [x] `W1-HIGH` Expand semantic API tests across low-coverage modules, re-measure matched-scope coverage (`1000 * covered >= 905 * total` lines/regions, `>= 855 * total` functions), and freeze the clean measured Wave W1 baseline receipt **before** any Wave W2/W3 production source merges (`frost-wou.9`).

## Phase W1-D: Deterministic Mutation Baseline & Wave W1 Gate Closure

- [x] `W1-MUT` Implement five-shard priority mutation harness (`buf`, `publication`, `set-ops`, `plan`, `integer-policy`), `frost-mutation-observation/v1`, `frost-mutation-triage/v2` with timeout-inconclusive promotion guard, Bats tests, and `verification.yml` matrix updates (`frost-wou.8`; execute `make mutants` only on maintainer request or CI dispatch).
- [x] `W1-DOCS` Update `CRATES.md` (`frost-adp` closure, `frost-filter` roster, `ADR-0033` dependency clause notes, measured Wave W1 coverage numbers) and verify host gates: `make check`, `make deny`, `make feature-forwarding`, `make feature-isolation`, `make catalog`, `make catalog-inventory`, `make shell-check`, and `openspec validate --all --strict --json`.
- [ ] `W1-EMB` Verify `make embedded` (`thumbv7em-none-eabihf` and `thumbv6m-none-eabi`) with a matching pinned CI release-gate receipt or a host with both Cortex-M targets installed. *(Pending: `thumbv6m-none-eabi` is absent from `rustup target list --installed` on the reference host and no pinned CI receipt is attached yet.)*
