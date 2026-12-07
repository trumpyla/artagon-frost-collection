---
id: FROST-DOC-ADR-0016
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# ADR-0016: Verification archive consolidation and documentation guardrails

Decision date: 2026-12-07. Indexed in
[decisions.md](../decisions.md#verification-archive-consolidation-and-documentation-guardrails-2026-12-07).

Consolidates historical dated verification runs verbatim under
`verification/archive/`, amends `CR-LAYOUT-8` in [CRATES.md](../../../CRATES.md)
to authorize that archival layout, establishes `docs/design/adr/` as the
canonical ADR body location alongside the anchor-preserving
[decisions.md](../decisions.md) index, enforces unified YAML front matter and
documentation checks (`make doc-links` and `make doc-check`) in `make check`
and CI, and runs append-only git-ancestry phase receipt checks
(`make receipt-check`) separately in full-depth CI.

## Context

- `[verified]` Root `verification/` accumulated ten historical dated run
  directories (`589` files across `attachment-integration-2026-11-09/`,
  `build-cache/`, `comparisons/`, `history/`, `int-set/`, `integer-output/`,
  `integer-views/`, `results/`, `revision2-integration/`, and `set-algebra/`,
  plus `final-source-manifest.json`) alongside active repository tooling and
  policies (`ast-grep/`, `catalog/`, `coverage/`, `crate-standards-validation/`,
  `integer-optimizations/`, `metadata/`, `mutation/`, and `shell/`).
- `[verified]` `CR-LAYOUT-8` previously stated that historical evidence stayed
  in its original directory, leaving no sanctioned archive location separate
  from active verification tooling.
- `[verified]` Architecture decisions, proposals, formal chapters, crate docs,
  and OpenSpec design/research files lacked machine-checked front matter, index
  coverage, stale pre-`Layout F1a` crate scanning, `@spec:` resolution, and
  append-only git-ancestry verification receipts wired into `make check`
  (`doc-links` and `doc-check`) and full-depth CI (`receipt-check`).

## Decision

- **Scope (`CR-LAYOUT-8` amendment and `verification/archive/`):** Amend
  `CR-LAYOUT-8` in [CRATES.md](../../../CRATES.md) so historical dated
  `verification/` runs may be consolidated verbatim (`git` `R100` renames,
  zero byte edits) into `verification/archive/` with an index at
  [verification/archive/README.md](../../../verification/archive/README.md).
  Active verification tooling, policies, catalogs, and current validation
  records stay at root `verification/`. Historical evidence is still never moved
  into a library package under `crates/`. Relative links inside archived
  READMEs remain unmodified bytes reflecting their pre-archive paths.
- **Canonical ADR split and precedence:** Individual files under
  `docs/design/adr/NNNN-*.md` are the canonical, authoritative ADR bodies;
  [decisions.md](../decisions.md) is the anchor-preserving index and router
  retaining all historical headings verbatim. When an ADR file and the index
  disagree, the ADR file under `docs/design/adr/` governs
  (`doc_authority.sources_of_truth` in
  [rules.json](../../maintainers/rules.json)).
- **Unified front matter and enforced doc guardrails:** Maintain six required
  unquoted YAML front-matter keys (`id`, `kind`, `status` including `partial`,
  `owner_crate` validated against `front_matter.allowed_owner_crates`,
  `superseded_by` resolving to an existing repo-relative file path when
  non-null, and `updated` in `YYYY-MM-DD`) across `docs`, `crates/*/docs`,
  `openspec/changes/*/design`, and `openspec/changes/*/evidence/research`
  (excluding `TEMPLATE.md` and `docs/research/templates/`). Wire
  `make doc-check` (`scripts/check-doc-meta.sh`) into `make check` and CI, and
  enforce `make receipt-check` (`scripts/phase-receipt.sh`, `frost-receipt/v1`
  JSON receipts under `openspec/changes/<change>/evidence/receipts/<phase>/<sha7>.json`)
  in CI with `fetch-depth: 0` git ancestry.
- **Receipt ancestry and merge policy:** `make receipt-check` enforces
  append-only receipt history (`--base-ref` / `FROST_RECEIPT_BASE_REF`) and
  verifies that every receipt's `tested_commit` is an ancestor of `HEAD`. Any
  pull request whose commits are cited by a phase receipt — specifically
  Phase `E1` (`feat/phase-e1-layout-f1a-core` -> `de99ee4.json`) — MUST merge
  into `main` via an ancestry-preserving merge commit (verifying
  `git merge-base --is-ancestor de99ee4 <main-tip>` exits `0`), not via
  squash-merge or history-rewriting rebase-and-merge. Because
  `scripts/phase-receipt.sh` validates ancestry for every retained receipt and
  append-only enforcement forbids deleting or modifying published receipts,
  appending a fresh receipt does not repair ancestry after rewriting away a
  cited commit. Maintainers MUST preserve every commit cited by any retained
  receipt in branch ancestry (applying follow-up changes as additive commits
  plus ancestry-preserving merges) and append fresh receipts at newer tested
  SHAs alongside—never in place of—historical receipts.
- **Safety and semantics:** Makes zero production Rust changes; preserves
  `CR-BOUND-3` (`unsafe` confined solely to `crates/frost-buf/src/buf.rs`),
  additive features (`CR-DEP-1`), and all semantic laws.
- **Supersession:** Amends `CR-LAYOUT-8` in [CRATES.md](../../../CRATES.md)
  in place; supersedes no prior ADR.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Keep historical runs mixed at root `verification/` | Leave all 10 dated directories beside active policies and tooling | Clutters active `verification/` discovery and blurs current vs. historical evidence |
| Rewrite relative links inside archived READMEs | Edit archived files after moving to `verification/archive/` | Violates verbatim `R100` evidence preservation and alters recorded artifacts |
| Keep `doc-check` and `receipt-check` manual-only | Rely on contributors to invoke standalone targets | Allows front-matter, index, stale-name, `@spec:`, and receipt-ancestry drift to bypass `make check` and CI |

## Consequences and verification

- **Co-updates required:** [CRATES.md](../../../CRATES.md) (`CR-LAYOUT-8` and
  §8), [decisions.md](../decisions.md), [docs/README.md](../../README.md),
  [verification/archive/README.md](../../../verification/archive/README.md),
  [documentation rules](../../maintainers/documentation-rules.md),
  [agent rules](../../maintainers/agent-rules.md),
  [CONTRIBUTING.md](../../../CONTRIBUTING.md),
  [rules.json](../../maintainers/rules.json), and `Makefile` / CI workflows.
- **Verification gates:** `make check` (including `doc-links` and `doc-check`),
  `make receipt-check`, `make shell-check`, `openspec validate --all --strict --json`,
  and CI full-depth `receipt-check`. Tested commit SHAs are recorded in
  `frost-receipt/v1` JSON receipts rather than pinned in prose.
