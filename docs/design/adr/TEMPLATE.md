---
id: FROST-DOC-ADR-NNNN
kind: adr
status: draft # draft | proposed | active | partial | superseded | historical
owner_crate: workspace # workspace | frost-collections | frost-domain | frost-buf | frost-core | frost-stored | frost-adapters | frost-integer | frost-concurrent | frost-interval | frost-test-support
superseded_by: null # null | repo-relative file path (e.g. docs/design/adr/NNNN-slug.md)
updated: YYYY-MM-DD
---

# ADR-NNNN: Short imperative title

State the decision outcome in one sentence. Link to [CRATES.md](../../../CRATES.md)
and [decisions.md](../decisions.md) rather than copying crate rosters or mutable
status tables.

## Context

Describe the concrete problem, constraints, and inspected facts that require a
decision. Separate `[verified]` observations from `[proposed]` assumptions.

## Decision

State what changes and what stays unchanged:

- **Scope:** Affected workspace packages, features, and public or internal boundaries.
- **Safety and semantics:** Confirm `CR-BOUND-3` (`unsafe` remains inside
  `crates/frost-buf/src/buf.rs`), additive features (`CR-DEP-1`), and preserved
  semantic laws.
- **Supersession:** Name any earlier ADR row, naming selection, or proposal this
  decision supersedes, and update those documents in the same change. When an
  earlier ADR retains active binding rows alongside superseded rows, set its
  status to `partial` (not `superseded`) and set `superseded_by` to the
  repo-relative path of the superseding ADR. Set `status: superseded` only when
  the entire record is replaced, with a non-null repo-relative `superseded_by`
  path.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Option A | Brief description | Concrete tradeoff or violated constraint |

## Consequences and verification

- **Co-updates required:** Design docs, `CHANGELOG.md`, rustdoc,
  `verification/metadata/` catalogs (preserving existing IDs), and rule mirrors
  per [documentation rules](../../maintainers/documentation-rules.md).
- **Verification gates:** List the exact `Makefile` targets and any CI-only or
  `[spike-required]` gates. Record tested commit SHAs in `frost-receipt/v1` JSON
  receipts rather than pinning mutable SHAs in prose.
