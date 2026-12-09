## Purpose

Define the zero-dependency parameterized contract conformance harness (`frost-wou.12`) in `crates/frost-test-support/src/contracts/` covering all Frost collection families, adaptive policies, and external backend wrappers.

## ADDED Requirements

### Requirement: Zero-dependency isolation of `frost-test-support`
`crates/frost-test-support/Cargo.toml` SHALL keep `[dependencies]` completely empty (zero Frost crate dependencies and zero external crates per `CR-BOUND-1`), and no production library package SHALL declare a normal or build dependency on `frost-test-support`.

#### Scenario: Dependency isolation gate enforces empty `frost-test-support` dependencies
- GIVEN `crates/frost-test-support/Cargo.toml` and the root `Makefile` isolation checks
- WHEN `make feature-isolation` executes (including a negative fixture adding a dependency to `frost-test-support` or a normal inbound edge)
- THEN the clean workspace passes with `0` dependencies in `frost-test-support` and the negative fixture fails

### Requirement: Expression-position capability-table macros compatible with catalog discovery
Contract runners in `crates/frost-test-support/src/contracts/` SHALL accept closures, function pointers, and `core`/`std` traits only, and exported `macro_rules!` wrappers SHALL expand solely to expressions with zero Frost paths, zero `#[cfg(feature = ...)]` attributes, and zero emitted `#[test]` items so owning crates register explicit `#[test] fn` cases discovered by `verification/catalog`.

#### Scenario: Consuming crates invoke parameterized contract macros inside explicit `#[test]` functions
- GIVEN contract modules (`read`, `value`, `freeze_thaw`, `ownership`, `batch`, `algebra`, `exotic`, `concurrent`, `policy`, `backend_parity`) using UFCS capability slots and inherent-vs-trait parity checks
- WHEN owning crates run `crates/<crate>/tests/contracts_*.rs` across all `41` existing family/profile groups and run `make catalog`
- THEN every test executes and passes (including `!Clone` `DropTracked` recovery and single-armed `PanicProbe` unwind checks) and `verification/catalog` discovers every `#[test] fn` selector with `0` unreviewed scaffolds

### Requirement: Policy and external backend parity contract runners
`crates/frost-test-support/src/contracts/policy.rs` and `backend_parity.rs` SHALL provide reusable assertion macros verifying `[PLAN-PURE]`/`[PLAN-COMMIT]` plan-vs-build agreement, crossover boundaries, lossless `Rejected<I, E>` input recovery, and differential oracle parity for opt-in external crate backends (`ADR-0033`, `ADR-0034`).

#### Scenario: Policy and backend parity macros detect injected mismatches
- GIVEN `assert_policy_plan_matches_build!`, `assert_policy_crossovers!`, `assert_policy_rejected_recovery!`, and `assert_backend_differential_parity!`
- WHEN tested in `crates/frost-test-support/tests/` with matching and deliberately mismatched control fixtures
- THEN matching controls pass and every mismatched control panics with a diagnostic identifying the failing invariant
