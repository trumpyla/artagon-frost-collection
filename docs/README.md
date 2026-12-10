---
id: FROST-DOC-INDEX
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-10
---

# Frost documentation

Start with the [crate README](../crates/frost-collections/README.md) for the rationale, semantic laws,
API examples, and features. This index lists every maintained document by
category. Status labels (aligned with front-matter statuses in
[documentation rules](maintainers/documentation-rules.md#document-front-matter)):
**current** describes implemented behavior; **active** marks live binding
change specifications and trackers; **partial** combines implemented behavior
or active rules with superseded rows or unimplemented proposals; **proposal**
describes design with no production API; **research** is curated input to
design, not accepted design; **superseded** marks a record replaced by a newer
decision or specification; **historical** (including **dated record** and
**archive index** entries) is point-in-time evidence that does not validate
later changes.

## Current design and contracts

| Document | Purpose | Status |
| --- | --- | --- |
| [Design philosophy](design/philosophy.md) | Durable principles and review criteria | Current |
| [Architecture](design/architecture.md) | Families, capabilities, profiles, and backend boundaries | Current |
| [Frozen API guide](../crates/frost-core/docs/frozen-api.md) | Frozen value kinds, plans, recovery, access models, costs, snapshot admission | Current; proposals marked |
| [Design decisions](design/decisions.md) | Anchor-preserving ADR index (`docs/design/adr/` holds canonical ADR bodies, `ADR-0001`–`ADR-0034`): why the architecture was selected, and later integration decisions | Current |
| [Set operations](../crates/frost-stored/docs/set-operations.md) | Algebra, representatives, complexity, and bitmap universes | Current |
| [Snapshot publication](../crates/frost-concurrent/docs/snapshots.md) | Ownership, identity, retries, and linearization | Current |
| [Typed integer profile](../crates/frost-integer/docs/integer-sets.md) | Canonical key codecs, private storage, ranked storage foundation, policies, and encoded algebra | Current |
| [Interval collections and regions](../crates/frost-interval/docs/intervals.md) | Disjoint storage, overlapping interval trees, scoped regions, snapshot admission, and the integer bridge | Current |
| [Crate standard](../CRATES.md) | Package layout, dependency placement, feature/target matrix, API obligations, coverage accounting, test and benchmark metadata | Current standard |

## Active change specifications (OpenSpec)

Active multi-phase change specifications live under `openspec/changes/` and
archive into `openspec/specs/` when complete. Authoritative workspace rules live
in [openspec/config.yaml](../openspec/config.yaml) and
[rules.json](maintainers/rules.json).

| Document | Purpose | Status |
| --- | --- | --- |
| [Unify profiles, domains, and intervals](../openspec/changes/unify-profiles-domains-intervals/README.md) | Option A profiles, value domains, interval collections, and exotic frozen engines | `E0`–`E6` in the `12+1` workspace under `ADR-0015` and `ADR-0020` |
| [Change proposal](../openspec/changes/unify-profiles-domains-intervals/proposal.md) | Motivation, capability list, impact, non-goals, and ADR triggers | Active |
| [Architecture design](../openspec/changes/unify-profiles-domains-intervals/design.md) | Overview and `5` modular chapters (`design/`): `Layout F1a` topology, seal inventory, profile algebra, exotic engines, and `G0`–`G9` gate table | Active |
| [Phased task checklist](../openspec/changes/unify-profiles-domains-intervals/tasks.md) | `E0`–`E6` tasks (`T01`–`T65`, `E0-DOCS`–`E6-DOCS`) mirrored 1:1 with Beads slots | Active |
| [Promoted evidence and receipts](../openspec/changes/unify-profiles-domains-intervals/evidence/README.md) | Promoted research syntheses, prototype probe/benchmark summaries, and `frost-receipt/v1` machine receipts | Active |
| [Verify public API and measurements](../openspec/changes/verify-public-api-and-measurements/README.md) | Wave W1 API obligation curation (`frost-wou.6`), adaptive placement (`frost-adp` / `ADR-0021`), parameterized contract harness (`frost-wou.12`), coverage/mutation baselines (`frost-wou.7`–`.9`), and external backend qualification (`frost-wou.13` / `ADR-0033`–`0034`) | Active |
| [Evaluate build and bench tooling](../openspec/changes/evaluate-build-and-bench-tooling/README.md) | Wave W1 normal collection benchmarks and live report (`frost-wou.11`), isolated Criterion pilot (`frost-d1s`), and Linux `kache` / `samply` evidence (`frost-q5l`) under `ADR-0018` | Active |

## Proposals

| Document | Purpose | Status |
| --- | --- | --- |
| [General set algebra](design/proposals/set-algebra.md) | Typed views for all set categories, representative semantics, execution, and ownership | Proposal (deferred post-E4, `ADR-0017`) |
| [Collection algebra](design/collection-algebra.md) | Maps, sequences, bags, multimaps, bimaps, and exotic frozen structures | Includes the [current implementation status](design/collection-algebra.md#implementation-status-after-phase-e6), naming dispositions, and remaining proposals |
| [Borrowed integer expressions](design/proposals/integer-views.md) | IntSetExpr API, bounds, cursors, evaluation, and admission tests | Proposal (deferred post-E4, `ADR-0017`) |
| [Persistent integer storage](design/proposals/persistent-integer-storage.md) | Implemented flat shared chunks distinguished from proposed tree directories and a separate family | Partial (chunks current; tree/family proposal) |
| [Integer roadmap](design/proposals/integer-roadmap.md) | Future families and their acceptance criteria | Proposal |
| [FrozenBox value domains](design/proposals/frozen-box.md) | Revision 8 `Domain` and interval proposal, superseded by the [2026-12-01 ADR](design/decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01) and `unify-profiles-domains-intervals` | Superseded |
| [Crate split plan](design/crate-split-plan.md) | Historical execution record for five-package epic `frost-wlt` (2026-11-14), superseded by `Layout F1a` | Superseded (historical record) |

Templates for new design records and proposals:
[ADR template](design/adr/TEMPLATE.md) and
[proposal template](design/proposals/TEMPLATE.md).

## Formal models and domain-specific algebra

These chapters began as proposed contracts. The sections for the families that
Phases `E2`, `E3`, and `E5` landed are now source-backed; the other sections
remain proposed contracts, not production APIs, and each chapter says which
section is which. Read the abstract model before specializing it to a
collection. For implemented behavior, the source, rustdoc, and tests remain
authoritative.

| Document | Purpose |
| --- | --- |
| [Formal-algebra index](design/algebra/README.md) | Reading order, authority and scope, the table of landed items, and the law count for each phase |
| [Abstract model](design/algebra/formal-model.md) | Denotations, representation invariants, partial operations and observable refinement |
| [Value domains](design/algebra/domains.md) | Admissibility, key equivalence, encodings, conversions and contexts |
| [Collection models](design/algebra/collection-models.md) | Set, sequence/list, map, bag, multimap and BiMap chapters |
| [Interval algebra](design/algebra/intervals.md) | Denotations and laws for interval sets, interval maps, Allen relations, regions, and the integer bridge |
| [Overlapping interval trees](design/algebra/interval-trees.md) | Denotations, `EntryId` lifecycle, cut queries, depth sweep, and two-phase laws for `FrozenIntervalTree` and `IntervalTree` |
| [Exotic frozen structures](design/algebra/exotic.md) | Denotations, semantic firewalls, and 10 Phase E5–E6 laws for prefix, succinct, MPHF, LPM, static-function, and filter APIs |
| [Frozen refinement](design/algebra/frozen.md) | Structural freezing, materialization, persistence and snapshots |
| [Computed sets](design/algebra/execution-and-computed-sets.md) | Incomplete knowledge, streams, revisions, deltas and fixed points |
| [Rewrite contracts](design/algebra/rewrite-contracts.md) | Preconditions for reassociation, projection and terminal-specific execution |
| [Rust integration](design/algebra/rust-integration.md), [terminology](design/algebra/terminology.md) | Existing capability names, selected proposals and future placement |
| [Proof obligations](design/algebra/proof-obligations.md) | Arguments, finite checks and unexecuted implementation gates |

## Research corpus

| Document | Purpose | Status |
| --- | --- | --- |
| [Research index](research/README.md) | Corpus layout, reading paths, and artifact status | Research |
| [Source catalog](research/SOURCES.md) | Primary sources, what each was checked for, and limits | Research evidence |
| [Value-domain algebra prior art](research/reports/value-domain-algebra-prior-art.md) | Curated prior-art survey of the formal algebra, with per-source check levels | Research |
| [Rust verification strategy](research/reports/rust-verification-strategy.md) | Source-backed rationale for verification lanes, coverage, mutation, and isolated proofs | Research |
| [Formal validation tools](research/reports/formal-validation-tools.md) | Adopted Rust model-testing tools, Kani refinement harnesses, and Verus spec proofs | Research |

Templates for new research:
[research prompt](research/templates/research-prompt.md),
[landscape report](research/templates/landscape-report.md),
[deep-dive report](research/templates/deep-dive-report.md),
[subtopic handoff](research/templates/subtopic-handoff.md), and
[review checklist](research/templates/review-checklist.md).

Focused prompts:
[algebraic foundations](research/prompts/algebraic-foundations.md),
[computed sets and durable execution](research/prompts/computed-sets-and-durable-execution.md),
[Frozen API contracts](research/prompts/frozen-api-contracts.md),
[authorization engine integration](research/prompts/authorization-engine-integration.md), and
[collection algebra implementation swarm](research/prompts/collection-algebra-implementation-swarm.md) (`Q-ALG-2`).

## Validation records

Each record describes checks run on a stated revision. None validates a later
change. Superseded validation narratives, point-in-time reviews, and raw
supplied attachments are archived in git history.

| Document | Purpose | Status |
| --- | --- | --- |
| [Verification archive index](../verification/archive/README.md) | Index of the 10 verbatim `R100` archived historical verification directories (`CR-LAYOUT-8`, `ADR-0016`) | Archive index |
| [Standards implementation evidence](../verification/crate-standards-validation/README.md) | Same-scope coverage before and after the standards change, local gate results, and adoption limits | Dated record |
| [GitHub import and Make checks](../verification/archive/revision2-integration/github-import-ci/README.md) | Later PR checkout and build-tool adaptation, recorded separately from original integration evidence | Dated record |
| [Attachment integration](../verification/archive/attachment-integration-2026-11-09/README.md) | Input digests, conflict resolutions, and checks run on that checkout | Dated record |
| [Expression bounds model](../verification/archive/integer-views/README.md) | Executed finite mathematics checks; no production views implementation | Dated record |
| [Generic algebra model](../verification/archive/set-algebra/README.md) | Reproduced representative/order counterexamples; no production view implementation | Dated record |

## Maintenance

| Document | Purpose | Status |
| --- | --- | --- |
| [Maintainer guide](maintainers/guide.md) | Code map, invariants, and change-specific checks | Current |
| [Benchmarks (live report)](benchmarks.md) | Live Frost vs `std::collections`, integer, interval, exotic, SOTA, and Criterion pilot measurements | Current |
| [Benchmarks (maintainer guide)](maintainers/benchmarks.md) | Fair measurement and reproduction | Current |
| [Build caching](maintainers/build-cache.md) | Optional `kache` integration across Make/worktree builds and Hyperfine rebuild measurements | Current |
| [Build and test workflow](design/proposals/build-and-test-workflow.md) | Compiler-cache experiment, catalog-based test groups, profiling, and `ADR-0018` workflow dispositions | Partial (local targets current; decisions in `ADR-0018`) |
| [Verification](verification.md) | Executable models, proof bounds, and limitations; the [Phase `E4` gate record](verification.md#phase-e4-local-gate-record), the [Phase `E5` exotic verification summary](verification.md#phase-e5-exotic-verification-summary), and the [open and provisional lanes](verification.md#open-and-provisional-verification-status) (`frost-k4n`, `frost-m8d`, `frost-c7b`, `G5-p3-cal`, `LpmPolicy::fast_ipv4()`) | Current |
| [Testing standard](maintainers/testing.md) | Semantic obligations, coverage denominators, mutation triage, seeds, and gate tiers | Current |
| [Agent testing routing](maintainers/agent-testing.md) | Routes test, benchmark, and slowdown tasks to rules and skills | Current |
| [Release procedure](maintainers/releasing.md) | Concrete gates before publishing | Current |
| [Verification catalog](../verification/catalog/README.md) | Catalog and benchmark-inventory schemas, structural discovery, and its limits | Current |
| [Coverage policy](../verification/coverage/README.md), [mutation policy](../verification/mutation/README.md), [integer fuzz harness](../crates/frost-integer/fuzz/README.md), [interval fuzz harness](../crates/frost-interval/fuzz/README.md) | Denominators, survivor triage, and isolated fuzz targets | Current |
| [GitHub workflow](maintainers/github-workflow.md) | Issue forms and pull requests as intake; tracker records as the work plan | Current |
| [Agent CLI configuration](maintainers/agent-clis.md) | The repository files that adapt Claude Code, Codex, the Antigravity CLI and Copilot to the agent rules | Current |
| [Contributor guide](../CONTRIBUTING.md) | How to make and verify changes | Current |

Planned work, epic status, and task dependencies live in the Beads issue tracker
rather than prose tables here: inspect [`.beads/issues.jsonl`](../.beads/issues.jsonl)
or run `bd list` (and `bd --readonly status`) for live issue state, and read
[phased tasks](../openspec/changes/unify-profiles-domains-intervals/tasks.md)
for the 1:1 `slot:unified-v1:*` implementation checklist. Local Beads database
files remain ignored by Git. Open research questions are tracked in the
[research index](research/README.md) and focused prompts under
`docs/research/prompts/`.

## Reading paths

- **New contributor:** crate README, Frozen API guide, `crates/frost-collections/examples/`, design
  philosophy, contributor guide, crate standard.
- **Test, benchmark, or verification author:** crate standard, testing
  standard, verification catalog, verification, benchmarks, maintainer guide.
- **Frozen API implementer:** architecture, Frozen API guide, the linked source
  and tests, snapshot publication, verification.
- **Algebra or planner implementer:** set operations, collection algebra,
  general set algebra, formal-algebra chapters, generic algebra model, research
  index.
- **Authorization-engine integrator:** the README's engine sections, snapshot
  publication, computed-sets formal chapter, computed-sets prompt, authorization
  prompt.
- **Researcher starting a subtopic:** research index, source catalog, research
  prompt template, subtopic handoff template, review checklist.

Point-in-time historical reviews, supplied attachments, and superseded
validation reports are archived in git history; their claims are not current
project policy.

## Compact maintenance entry points

[Agent entry point](../AGENTS.md), [implementation contracts](maintainers/implementation-contracts.md),
[repository rules](maintainers/repository-rules.md),
[documentation rules](maintainers/documentation-rules.md), and the
[rules registry](maintainers/rules.json) refer to the existing authoritative
[crate standard](../CRATES.md). They do not replace its layout, test catalog,
coverage accounting, benchmark, or migration requirements.
