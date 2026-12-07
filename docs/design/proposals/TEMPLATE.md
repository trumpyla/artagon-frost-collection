---
id: FROST-DOC-PROPOSAL-SLUG
kind: proposal
status: draft # draft | proposed | active | partial | superseded | historical
owner_crate: workspace # workspace | frost-collections | frost-domain | frost-buf | frost-core | frost-stored | frost-adapters | frost-integer | frost-concurrent | frost-interval | frost-test-support
superseded_by: null # null | repo-relative file path (e.g. docs/design/adr/NNNN-slug.md)
updated: YYYY-MM-DD
---

# Proposal: Short descriptive title

State the proposed design in one sentence. This document is a proposal and does
not claim an implemented production API until accepted by an ADR and verified in
code.

## Problem and scope

- **Problem:** State the gap in the current implementation or specification.
- **In scope:** List target domains, capabilities, and affected crates (link to
  [CRATES.md](../../../CRATES.md) rather than duplicating package lists).
- **Non-goals:** State what this proposal explicitly leaves out.

## Proposed contract

Specify domains, invariants, observable semantics, error and overflow behavior,
ownership/borrowing models, and feature/target boundaries (`no_std`, `alloc`,
`std`, atomic vs non-atomic pointers). Label claims `[verified]`, `[proposed]`,
or `[spike-required]`.

## Alternatives and tradeoffs

| Alternative | Strength | Tradeoff or rejection reason |
| --- | --- | --- |
| Status quo | Zero added complexity | Concrete limitation |

## Verification and acceptance criteria

- **Oracles and tests:** Reference models, differential/property suites,
  compile-fail probes (`scripts/check-compile-fail.sh`), and catalog entries.
- **Benchmarks and limits:** Native controls, counterworkloads, and footprint
  bounds where applicable.
- **Open decisions:** List questions that must be resolved before promotion to
  an ADR ([decisions.md](../decisions.md)) or an OpenSpec change under
  `openspec/changes/`.
