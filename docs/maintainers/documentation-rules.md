---
id: FROST-RULES-DOCUMENTATION
kind: contract
status: active
owner_crate: workspace
superseded_by: null
reviewed_base: 27b14399b0245df2a018fd5eb6f24f47ce7c2dbe
updated: 2026-12-07
implementation: unchanged
---

# Documentation and research update rules

[CRATES.md](../../CRATES.md) remains authoritative for layout, dependencies,
API obligations, coverage and metadata. Existing public types and selected
naming decisions are not superseded by an imported research report. They can be
changed by a recorded decision: API compatibility is not a constraint (see
[design decisions](../design/decisions.md#api-compatibility-is-not-a-constraint-2026-11-12)).

## Formal-first changes

For every new algebra operation, state: input/output value and key domains;
validity and collection invariants; mathematical denotation; closure or checked
failure; representative, multiplicity and order rules; ownership and recovery;
callback effects; source context/completeness; and CPU/memory/I/O assumptions.
Then define type-specific refinements and a reference model. A semantic trait
implementation is not a compiler-checked proof, and never licenses unsafe code.

Update the [formal catalog](../design/algebra/catalog.json), relevant domain
chapter and [terminology](../design/algebra/terminology.md) together. Use stable
law IDs. Distinguish proof arguments, finite checks, implementation tests,
solver/model-checker evidence, and performance data. Record counterexamples to
rejected rewrites, including changes in definedness, errors or representatives.

## Co-update rules

- Public behavior: rustdoc and asserting tests/catalog records, changelog and
  design decisions as current project policy requires. Documentation-only
  proposals must not claim to have changed a production API.
- Formal proposal: domain chapter, operation table, cross-domain conversions,
  law ledger and affected README/index entries. Keep the current source mapping.
- Names: `SeqMultiMap`, `SetMultiMap`, `BagMultiMap`, the existing capability
  names, and the distinct integer proposal names are the current selections. A
  rename is allowed, but only through a recorded decision that updates the
  naming dispositions; a research import never renames by itself. Mark new
  candidates as such.
- Ownership: distinguish frozen, materialized, shared, persistent, borrowed and
  revision-bound. Do not claim materialized references are lifetime-independent.
- Crate layout: the `Layout F1a` Cargo workspace is governed by
  [CRATES.md](../../CRATES.md) and the superseding `Layout F1a` ADR in
  [decisions.md](../design/decisions.md) (superseding the historical
  `frost-wlt` five-package split recorded in
  [crate split plan](../design/crate-split-plan.md)). Add or split a package
  only with a recorded design decision that updates `CRATES.md` and the
  affected documents; do not treat algebra ownership as approval to move
  inherent methods.

## Research workflow

Use the existing [research prompt](../research/templates/research-prompt.md),
[landscape template](../research/templates/landscape-report.md),
[deep-dive template](../research/templates/deep-dive-report.md), and
[subtopic handoff](../research/templates/subtopic-handoff.md). A landscape must
produce specific follow-up questions, assumptions, evidence gaps and acceptance
criteria; a child report links back and feeds decisions into its parent.

Register curated derivatives, sources, versions, retrieval dates, conflicts,
and missing artifacts in `docs/research/README.md` and `docs/research/SOURCES.md`
(keep archived historical verification runs verbatim under
`verification/archive/` per amended `CR-LAYOUT-8`,
indexed in [verification/archive/README.md](../../verification/archive/README.md),
and archive raw supplied
attachments outside the active corpus or rely on git history). No opaque chat
citations or session-local URLs in active guidance. Use portable primary
references, and label unverified mappings or newly authored replacements
honestly. Never promote an illustrative snippet to a compiled API or a report
into an accepted design.

## Document front matter

Every maintained Markdown document under `front_matter.enforce_roots` in
[rules.json](rules.json) (`docs`, `crates/*/docs`, and
`openspec/changes/*/evidence/research`; excluding `TEMPLATE.md` and
`docs/research/templates/`) MUST open with a closed YAML front-matter block
(`---` ... `---`) checked by `make doc-check` (`scripts/check-doc-meta.sh`).
Top-level keys must be unique within each file, and required values must be
unquoted plain scalars (no surrounding quotes or YAML escape sequences).

| Key | Contract |
| --- | --- |
| `id` | Globally unique document ID across all enforced roots. Use uppercase `FROST-*` prefixes for new design, ADR, proposal, OpenSpec, crate, and maintainer documents; retain existing lowercase `frost-research-*` IDs under `docs/research/` unchanged. |
| `kind` | One of `contract`, `adr`, `proposal`, `spec`, `research`, `guide`, or `archive` (`front_matter.kinds` in `rules.json`). |
| `status` | One of `draft`, `proposed`, `active`, `partial`, `superseded`, or `historical` (`front_matter.statuses` in `rules.json`). Use `partial` when a document combines active binding rules or implemented behavior with either superseded rows or still-proposed work. |
| `owner_crate` | `"workspace"` or one of the `Layout F1a` crate names listed in `front_matter.allowed_owner_crates` in `rules.json` (matching [CRATES.md](../../CRATES.md)). |
| `superseded_by` | `null` unless superseded. When `status` is `superseded`, MUST be a non-null existing repository-root-relative file path (e.g. `docs/design/decisions.md`). When non-null on `partial`, must likewise resolve to an existing repository-root-relative file path. |
| `updated` | ISO-8601 calendar date in `YYYY-MM-DD` format. |

## Review and validation

Check local links/anchors (`make doc-links`), metadata (`make doc-check`),
receipts (`make receipt-check`), exact input hashes, naming drift, examples,
and scoped diff. Adversarial review must challenge quotient congruence, closure,
partial-operation definedness, ownership, effects, overflow, source consistency,
and counterexamples. State whether reviewers are independent; several passes by
one author are not independent-agent review. Run the actual required project
gates; unavailable Rust/Miri/Kani/Loom checks remain unrun, not inferred from
mathematical scripts. Keep CI remediation and source optimization outside a
pure documentation patch unless specifically authorized.
