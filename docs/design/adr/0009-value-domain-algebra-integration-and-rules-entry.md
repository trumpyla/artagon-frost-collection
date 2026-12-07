---
id: FROST-DOC-ADR-0009
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-11-12
---

# ADR-0009: Value-domain algebra integration and rules entry

Decision date: 2026-11-12. Indexed in
[decisions.md](../decisions.md#value-domain-algebra-integration-and-rules-entry-2026-11-12).

A supplied delivery added a formal specification of value domains and
collection algebras, a research supplement with a finite model, and a
restructure of the agent rules. This record states what the integration
adopted. Source, features, manifests, CI, and the toolchain are unchanged.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Formal chapters | Add [docs/design/algebra](../algebra/README.md) as **proposed contracts**. | They name value domains, key identity, collection carriers, operation partiality, and evaluation context separately. Nothing in them is implemented or accepted design; each chapter says so. |
| Authority | Source, rustdoc, and tests remain authoritative for implemented behavior; [CRATES.md](../../../CRATES.md) for layout, obligations, and metadata. | The chapters were written from three source files and the existing documents. The historical destination review (`docs/reviews/value-domain-algebra-destination-review.md`, archived in git history) checked their statements about current source against a full checkout and found none wrong. |
| Recommended spellings | Record `difference_by_key` for map restriction and `absolute_difference` for bag counts as recommendations. | Neither names an implemented item. `Q-MAP-1` and `Q-BAG-1` still own the decision. |
| Evidence | Keep the finite model as research tooling under `docs/research/formal-models/evidence`, run with Node by hand. *Superseded 2026-11-13: replaced by Rust tests in `tests/formal_models`; see [ADR-0011](0011-self-contained-packages-and-formal-models.md).* | It is not a Make, build, or CI step, imports no Frost code, and is not Rust test evidence. The delivered model overstated its strength; it was revised and is now accompanied by a mutant run. |
| Research questions | Six seeded questions stay local to the supplement, each tied to the corpus question it refines. | The corpus manifest and its dependency order are unchanged. |
| Provenance | Record the delivery archive by size and SHA-256 without committing it. | The archive is 1.3 MB, mostly earlier revisions of files already here. Its inventory therefore cannot be verified from this repository alone. |
| Agent rules | `AGENTS.md` is a relative symlink to [the short entry](../../maintainers/agent-rules.md). The previous text is [implementation contracts](../../maintainers/implementation-contracts.md), unchanged apart from its header. The entry states inline the rules that hold for every change. | The delivery requested the symlink. A short auto-loaded file is easier to keep current, but an agent that does not follow its link sees fewer rules, so the inline list covers the package, feature, unsafe, and gate rules. A checkout without symlink support shows a one-line file holding the target path. |
| Stale references | Repoint catalog contract sources, `CRATES.md`, the crate-layout design, the root README, and the research prompt template to the implementation contracts. | The catalog tool checks only that a source path is a file, so the stale paragraphs would not have been reported. No catalog ID changed. |
