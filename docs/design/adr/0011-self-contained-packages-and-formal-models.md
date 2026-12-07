---
id: FROST-DOC-ADR-0011
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-11-13
---

# ADR-0011: Self-contained packages and formal models

Decision date: 2026-11-13. Indexed in
[decisions.md](../decisions.md#self-contained-packages-and-formal-models-2026-11-13).

The maintainer stated on 2026-11-13 that each crate should be self-contained,
with its formal models and all other artifacts kept with it. This record
states what that means and what changed now, before any package exists.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Package contents | Everything a package owns lives under its directory: code, tests, benchmarks, examples, fuzz targets, Loom, Kani, and downstream harnesses, formal models, catalog and inventory records, README, changelog, and the design documents for its contracts ([CRATES.md](../../../CRATES.md) CR-LAYOUT-9). | Moving or extracting a package then carries all of its evidence. Repository-wide documents (philosophy, architecture, decisions, maintainer guides, research corpus) and historical evidence stay at the root. |
| Cross-package tests | A test that needs several packages lives in the lowest package that depends on all of them; the facade holds the rest. | A dev-dependency back on a higher package would compile a second copy of the lower one's types. |
| Formal models | Executable models are Rust test targets in the owning package's `tests/formal_models/`; proof harnesses go in `<package>/verification/<tool>/` (CR-LAYOUT-10). The Node model under `docs/research/formal-models/evidence` was ported to Rust and removed. | The repository builds with Rust and Make only. Rust models run in `make check`, are catalogued, and can run the real types. Today the single package is the owner, so the target is `tests/formal_models`; at the split it moves to `frost-core`. |
| Tooling | Settled the same day; see [Formal validation tools](0012-formal-validation-tools.md). | The hand-written generators were replaced. |
| Contract obligations | A catalog contract may name `law:<ID>` obligations for a law in `docs/design/algebra/catalog.json` that has no public item yet. | Curated model cases need a contract, and proposed operations have no public path to cite. |
