---
id: FROST-DOC-ADR-0006
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-11-09
---

# ADR-0006: Crate standard and reorganization target

Decision date: 2026-11-09. Indexed in
[decisions.md](../decisions.md#crate-standard-and-reorganization-target-2026-11-09).

The user authorized two linked tracker epics: standards epic `frost-wou` and
reorganization epic `frost-wlt`, which depends on it. This record adopts the
standard and narrows the earlier package-layout decision. Source, features,
public APIs, Rust 1.99.1, and edition 2024 are unchanged by it.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Canonical standard | Adopt [CRATES.md](../../../CRATES.md) for package layout, dependency placement, the feature/target matrix, public API obligations, coverage accounting, and test/benchmark metadata. It applies to the current package now. | Rules were spread across `AGENTS.md`, the contributor guide, and verification notes, and did not define obligations, metadata, or a target layout. |
| Package layout | The flat `crates/frost-*` layout with a `frost-api` facade (library name `frost`) is now the tracked target of `frost-wlt`, not only a research proposal. The one-package policy stays in force until the migration change updates it. | Package boundaries, names, and the module mapping are not approved. The historical crate layout design (`docs/design/crate-layout.md`, archived in git history) records the coherence, seal, feature, and unsafe-confinement constraints that decision must satisfy. This supersedes the earlier "unadopted proposal" status only in that respect. |
| Coverage accounting | Public API obligations are the unit of coverage. Line, region, and function percentages are reported with their scope beside the measured baseline, and targets are labeled as targets. `make coverage-gate` enforces a portable 77/70/77 adoption floor everywhere and an exact baseline ratchet only in the matching scope. | Same-scope source coverage moved from 77.197/70.908/77.772% (lines/functions/regions) to 79.157/73.759/79.431%, below the 90/85/90% targets. The denominator includes inline test modules in `src/`. Branch, profile, doctest, obligation, and mutation coverage are unmeasured. |
| Test and benchmark metadata | Every test and benchmark case has a sidecar record (`frost-verification-catalog/1`, `frost-bench-inventory/1`) with a stable ID, checked by an isolated tool in `make check`. | Records add no runtime or dev-dependency. Discovery is structural: 323 of 345 case records and all 922 benchmark entries are `unreviewed`, not semantic coverage. |
| Implementation versus adoption | `frost-wou.1`–`.5` implement the standard, catalog, gates, and templates. `frost-wou.6`–`.10` remain open: obligation curation, branch/profile/Linux baselines, mutation baseline, high-target tests, and a dependency-isolation guard. | The standard is in force now; its numeric targets and complete obligation inventory are not yet attained. |
| Fuzz package placement | Target layout uses `<package>/fuzz/`, the cargo-fuzz default. The current checkout keeps isolated fuzz work under `verification/fuzz/`. | One location per package after the migration; isolated packages stay outside the workspace. |
