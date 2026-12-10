## Purpose

Define public API obligation inventory curation (`frost-wou.6`), retention of adaptive engines in `frost-stored` ([ADR-0021](../../../../../docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md)), and static validator hardening in `verification/catalog/`.

## ADDED Requirements

### Requirement: Adaptive engines remain in `frost-stored` with preserved safety and catalog boundaries
The workspace SHALL retain all adaptive engines (`InlineVec`, `InlineFrozenVec`, `AdaptiveOrderedMap`, `AdaptiveHashMap`, and `AdaptiveFrozenHashMap`) inside `#![forbid(unsafe_code)]` `crates/frost-stored` under [ADR-0021](../../../../../docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md), keeping all `unsafe` code inside `crates/frost-buf/src/buf.rs` and preserving existing crate boundaries and catalog IDs.

#### Scenario: Adaptive engines remain owned by `frost-stored` without splitting the crate
- GIVEN the `Layout F1a` workspace after [ADR-0021](../../../../../docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md) is recorded
- WHEN `make doc-links`, `make doc-check`, and `make check` run
- THEN `crates/frost-stored/src/adaptive/` remains the sole home of adaptive engines, zero `crates/frost-adaptive` package exists, and all existing `frost-stored` catalog IDs validate unchanged

### Requirement: Catalog validator rejects malformed arrays, cross-kind ID collisions, and decoy selectors
`verification/catalog/src/main.rs` SHALL reject missing or non-array required top-level fields (`contracts`, `targets`, `cases`) and malformed `isolated` entries, SHALL enforce uniqueness across one combined namespace for contract IDs and case IDs, and SHALL validate `fn:` source selectors syntactically with `syn` rather than raw substring matching.

#### Scenario: Negative CLI fixtures fail with exit code 1 on all three validator classes
- GIVEN CLI fixtures containing (a) a non-array `contracts` or `isolated` field, (b) a contract ID identical to a case ID across catalog files, and (c) a deleted function whose name appears only inside a comment or string literal
- WHEN `frost-catalog` validates each fixture
- THEN each run exits with status `1`, reports the offending owner and field/ID/selector, and leaves fixture files unmodified

### Requirement: All registered verification cases are curated with zero unreviewed scaffolds
Every one of the `1,120` existing stable case IDs at the pinned review base (`d3074018`) across the `13` package catalogs and root `verification/metadata/catalog.json` SHALL remain intact (`CR-META-1`) and reach `status: "curated"` with reviewed contracts, independent oracles, non-trivial scenarios, and verified provenance, backed by per-crate public API obligation files under `verification/crate-standards-validation/api-obligations/`.

#### Scenario: Workspace catalog curation reaches zero unreviewed cases without ID churn
- GIVEN all `14` `verification/metadata/catalog.json` files and per-crate obligation files under `verification/crate-standards-validation/api-obligations/`
- WHEN `make catalog` and `make catalog-inventory` execute
- THEN all `1,120` legacy IDs remain present, the count of `status: "unreviewed"` cases is `0`, and all `8` benchmark owner packages (including `frost-filter`) reconcile cleanly
