---
id: frost-research-index
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Frost research corpus

This directory holds Frost's active research prompts, reusable research
templates, cited rationale reports, and the primary-source catalog. Nothing
here is an accepted design or an implemented API unless its status says so.
The [documentation index](../README.md) lists every maintained design,
verification, and maintenance document; the
[crate README](../../crates/frost-collections/README.md) explains the
implemented library.

The current
[naming dispositions](../design/collection-algebra.md#naming-dispositions)
resolve selected research spellings without implementing the proposed types.
Earlier raw supplied attachments, point-in-time reviews, formal-model
supplement manifests, the initial synthesis, and superseded Frost1/2/3
derivatives are archived in git history.

## Status labels

| Label | Meaning |
| --- | --- |
| implemented | Behaviour present in inspected source at the baseline, with tests |
| proposal | A design idea with no implementation; may contain pseudocode |
| research | Curated research; evidence quality stated per claim |
| historical evidence | A record of a past check or input; not current policy |
| planned task | A question or task with a stable id and no result yet |

Research status per artifact: `curated` (cited report, template, or prompt),
`reviewed`, `superseded`. Source validation: `pending`, `partial`, `verified`.

## Artifacts

| Artifact | Kind | Status | Purpose |
| --- | --- | --- | --- |
| [Source catalog](SOURCES.md) | catalog | partial | Stable `SRC-…` ids with versions, sections, access dates, what each supports, and limits; input-supplied bibliography marked unverified; gap table |
| [Value-domain algebra prior art](reports/value-domain-algebra-prior-art.md) | report, landscape | curated; partial | Curated from the prior-art survey of 2026-11-12: established theory and implementations per construct, per-source check levels, corrections, four added laws, five seeded questions |
| [Rust verification strategy](reports/rust-verification-strategy.md) | report, deep-dive | curated; verified | Seven verification lanes, LLVM coverage denominator and baseline, mutation testing, Loom and Kani linkage, and primary-source tool matrix |
| [Formal validation tools](reports/formal-validation-tools.md) | report, deep-dive | curated; verified | Adopted Rust testing tools (`exhaust`, `itertools`, `proptest-state-machine`), Kani refinement harnesses, and Verus spec-level proofs |
| [Master research prompt](templates/research-prompt.md) | template | curated | Launch a landscape, deep-dive, or validation task without prior chat context |
| [Landscape report template](templates/landscape-report.md) | template | curated | Required sections and ledger for an overview |
| [Deep-dive report template](templates/deep-dive-report.md) | template | curated | Required sections for a deep dive or validation |
| [Subtopic handoff template](templates/subtopic-handoff.md) | template | curated | Hand one question to a child researcher with stable ids |
| [Review checklist](templates/review-checklist.md) | template | curated | Review any research or rationale change |
| [Prompt: algebraic foundations](prompts/algebraic-foundations.md) | prompt | planned task `Q-ALG-1` | Law tables, counterexamples, rewrite permissions per domain and terminal |
| [Collection algebra implementation swarm](prompts/collection-algebra-implementation-swarm.md) | prompt | planned task `Q-ALG-2` | Compare Rust APIs, value domains, storage, and crate boundaries for List, Map, Bag, BiMap, and MultiMap |
| [Prompt: Frozen API contracts](prompts/frozen-api-contracts.md) | prompt | planned task `Q-FROZEN-1` | A written standard for new frozen families and wrappers |
| [Prompt: computed sets and durable execution](prompts/computed-sets-and-durable-execution.md) | prompt | planned tasks `Q-CSET-1`, `Q-NARY-1` | Evaluation model, revisions, overlays, budgets, cursors, n-ary cost model |
| [Prompt: authorization-engine integration](prompts/authorization-engine-integration.md) | prompt | planned task `Q-AUTHZ-1` | Data contracts at the engine boundary; influences sourced or marked influence-only |

## Relationships

```text
templates/             --structure-->   prompts/ and reports/
prompts/ (Q-…)         --produce---->   reports/
SOURCES.md (SRC-…)     --cited by--->   every curated report and formal chapter
reports/               --inform----->   docs/design/ proposals (never self-approving)
```

A research report never approves a design; design proposals live under
`docs/design/`, recorded choices live in
[design decisions](../design/decisions.md), and implementation status comes
only from source and tests. Under the
[two-tier primary-source registry](../maintainers/documentation-rules.md#two-tier-primary-source-registry),
[SOURCES.md](SOURCES.md) is the canonical Tier 1 external bibliography, while
change-scoped Tier 2 research syntheses under
`openspec/changes/<change>/evidence/research/*.md` (such as the primary
[crate ecosystem survey](../../openspec/changes/unify-profiles-domains-intervals/evidence/research/crate-ecosystem-survey.md))
are cross-referenced from `SOURCES.md` via stable `SRC-*` entries.

## Reading paths

**New contributor.** Crate README rationale →
[Frozen API guide](../../crates/frost-core/docs/frozen-api.md) →
[design philosophy](../design/philosophy.md) → this index.

**Frozen API implementer.**
[Frozen API guide](../../crates/frost-core/docs/frozen-api.md) →
[architecture](../design/architecture.md) sections 1-3 and 6 →
[snapshot contract](../../crates/frost-concurrent/docs/snapshots.md) →
the tests named in the source catalog (`SRC-FROST-TESTS`) →
[prompt Q-FROZEN-1](prompts/frozen-api-contracts.md).

**Algebra or planner implementer.**
[Set operations](../../crates/frost-stored/docs/set-operations.md)
(implemented) →
[general set algebra](../design/proposals/set-algebra.md)
(proposal) → [collection algebra](../design/collection-algebra.md) →
[formal chapters](../design/algebra/README.md) and their
[prior art](reports/value-domain-algebra-prior-art.md) →
[prompt Q-ALG-1](prompts/algebraic-foundations.md). For API and storage
decisions across the remaining algebras, use the
[implementation swarm prompt](prompts/collection-algebra-implementation-swarm.md)
(`Q-ALG-2`).

**Verification or testing implementer.**
[Testing standard](../maintainers/testing.md) →
[verification scope](../verification.md) →
[Rust verification strategy](reports/rust-verification-strategy.md) →
[formal validation tools](reports/formal-validation-tools.md).

**Authorization-engine integrator.**
[Computed sets formal chapter](../design/algebra/execution-and-computed-sets.md) →
[snapshot contract](../../crates/frost-concurrent/docs/snapshots.md) →
[integer profile](../../crates/frost-integer/docs/integer-sets.md)
for encoded ids →
[prompt Q-CSET-1](prompts/computed-sets-and-durable-execution.md) →
[prompt Q-AUTHZ-1](prompts/authorization-engine-integration.md).

**Researcher starting a subtopic.** This index → choose an open prompt (or write
one with the [subtopic handoff template](templates/subtopic-handoff.md)) →
[master prompt](templates/research-prompt.md) → the report template for the
mode → register sources in [SOURCES.md](SOURCES.md), index the result here,
and run the [review checklist](templates/review-checklist.md).

## Adding an artifact

1. Choose a stable id: `frost-research-<kind>-<slug>`; questions are
   `Q-<AREA>-<n>`; sources are `SRC-<ORIGIN>-<DETAIL>`.
2. Put the standard front-matter metadata block (see the report templates) at
   the top of the file and index the artifact in this page.
3. Cite only catalog ids or portable primary references. No opaque export
   markers and no session-local links.
4. Label every snippet: compiled and run, compiled only, or pseudocode.
5. Run the [review checklist](templates/review-checklist.md) and `make doc-links`.
