---
id: FROST-DESIGN-DECISIONS
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# Design decisions

Anchor-preserving index and router for Frost architecture decision records
(ADRs). **Precedence:** Individual records under
`docs/design/adr/NNNN-*.md` are the canonical, authoritative ADR bodies; when
this index and an ADR file disagree, the canonical ADR file under
`docs/design/adr/` governs. New ADRs follow
[the ADR template](adr/TEMPLATE.md). Workspace package layout and rules are
governed by [CRATES.md](../../CRATES.md) and the latest active ADRs
([ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md),
[ADR-0016](adr/0016-verification-archive-and-doc-guardrails.md),
[ADR-0017](adr/0017-pre-e2-proposal-scope-and-gat-map-join.md),
[ADR-0018](adr/0018-build-and-test-workflow-and-compile-fail-inventory.md),
[ADR-0019](adr/0019-mutable-ordered-btree-seek-ceiling.md),
[ADR-0020](adr/0020-exotic-frozen-structures-activation.md), and
[ADR-0021](adr/0021-retain-adaptive-engines-in-frost-stored.md)–[ADR-0034](adr/0034-additive-features-and-adaptive-policy-builders.md)). Every
historical section heading below is preserved verbatim so existing anchor links
and verification catalog references remain valid.

| ADR | Date | Status | Owner | Record |
| --- | --- | --- | --- | --- |
| `ADR-0001` | 2026-11-08 | `active` | `workspace` | [Selected design: Frost 0.3.0](adr/0001-selected-design-frost-030.md) |
| `ADR-0002` | 2026-11-08 | `active` | `workspace` | [Performance review of the 0.4.0 design](adr/0002-performance-review-040.md) |
| `ADR-0003` | 2026-11-09 | `active` | `frost-integer` | [Revision 2 integer integration](adr/0003-revision2-integer-integration.md) |
| `ADR-0004` | 2026-11-09 | `active` | `workspace` | [Research corpus and rationale](adr/0004-research-corpus-and-rationale.md) |
| `ADR-0005` | 2026-11-09 | `partial` | `workspace` | [Collection naming dispositions](adr/0005-collection-naming-dispositions.md) (proposed multimap/bimap spellings superseded by `ADR-0015`; capability and `FrozenIntSet` rows remain active) |
| `ADR-0006` | 2026-11-09 | `active` | `workspace` | [Crate standard and reorganization target](adr/0006-crate-standard-and-reorganization-target.md) |
| `ADR-0007` | 2026-11-10 | `active` | `workspace` | [Integer and family optimizations](adr/0007-integer-and-family-optimizations.md) |
| `ADR-0008` | 2026-11-12 | `active` | `workspace` | [API compatibility is not a constraint](adr/0008-api-compatibility-not-a-constraint.md) |
| `ADR-0009` | 2026-11-12 | `active` | `workspace` | [Value-domain algebra integration and rules entry](adr/0009-value-domain-algebra-integration-and-rules-entry.md) |
| `ADR-0010` | 2026-11-12 | `active` | `workspace` | [Prior-art survey integration](adr/0010-prior-art-survey-integration.md) |
| `ADR-0011` | 2026-11-13 | `active` | `workspace` | [Self-contained packages and formal models](adr/0011-self-contained-packages-and-formal-models.md) |
| `ADR-0012` | 2026-11-13 | `active` | `workspace` | [Formal validation tools](adr/0012-formal-validation-tools.md) |
| `ADR-0013` | 2026-11-13 | `partial` | `workspace` | [Crate split execution](adr/0013-crate-split-execution.md) (five-package layout superseded by `ADR-0015`; publication, CI host, Miri, and waiver rows remain active) |
| `ADR-0014` | 2026-11-16 | `partial` | `workspace` | [Interval package and project direction](adr/0014-interval-package-and-project-direction.md) (package/facade rows superseded by `ADR-0015`) |
| `ADR-0015` | 2026-12-01 | `active` | `workspace` | [Unified Option A profiles, Layout F1a, and interval architecture](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md) |
| `ADR-0016` | 2026-12-07 | `active` | `workspace` | [Verification archive consolidation and documentation guardrails](adr/0016-verification-archive-and-doc-guardrails.md) |
| `ADR-0017` | 2026-12-07 | `active` | `workspace` | [Pre-E2 proposal scope and GAT map join ownership](adr/0017-pre-e2-proposal-scope-and-gat-map-join.md) |
| `ADR-0018` | 2026-12-07 | `active` | `workspace` | [Build-and-test workflow dispositions and compile-fail probe inventory](adr/0018-build-and-test-workflow-and-compile-fail-inventory.md) |
| `ADR-0019` | 2026-12-08 | `active` | `frost-stored` | [Mutable ordered engines keep the standard tree and its seek ceiling](adr/0019-mutable-ordered-btree-seek-ceiling.md) |
| `ADR-0020` | 2026-12-08 | `active` | `workspace` | [Exotic frozen structures activation for Phase E5 and E6 reservation](adr/0020-exotic-frozen-structures-activation.md) |
| `ADR-0020` (`T61`) | 2026-12-08 | `active` | `frost-filter` | [Phase E6 T61 frost-filter activation](#phase-e6-t61-frost-filter-activation-2026-12-08) (`crates/frost-filter`: `#![no_std]+alloc`, `#![forbid(unsafe_code)]`, `publish.workspace = true`, `frost-core` sole normal dep, isolated `filter` facade feature, `MayContain`/`StaticFunction` in `frost-core::read`, `CR-META-7` tags `filter`/`static-func` and area `filter`, rollback-isolated `FrozenStaticFunc` module in `frost-mphf`) |
| `ADR-0021` | 2026-12-09 | `active` | `workspace` | [Retain adaptive engines in `frost-stored`](adr/0021-retain-adaptive-engines-in-frost-stored.md) (`frost-adp = KEEP`; resolves `ADR-0015` row `(d)`) |
| `ADR-0022` | 2026-12-09 (amended 2026-12-11) | `active` | `workspace` | [Borrowed views and post-E4 workspace placement](adr/0022-borrowed-views-and-frost-6am-workspace-placement.md) (`0` new crates for `frost-6am`; core-only `SetView`/`SeqView`/`MapView`/`computed`; `SortedSetSource`; `alloc`-gated `PreparedSetExpr` and consuming set algebra admitted; `22` cross-crate seals unchanged) |
| `ADR-0023` | 2026-12-09 | `active` | `frost-integer` | [Integer expression arena and private leaf protocol](adr/0023-integer-expression-arena-and-private-leaf-protocol.md) (`IntSetExpr`, `u128` `count_wide`, target-selected `DynLeaf`/`DynCursor`, reference-only `From`) |
| `ADR-0024` | 2026-12-09 | `active` | `frost-integer` | [`PersistentIntSet` admission and feature boundary](adr/0024-persistent-int-set-admission.md) (prototype + admission benchmark first; opt-in `persistent-int-set`, separate `PersistentIntSetError`, hoisted `Shared`) |
| `ADR-0025` | 2026-12-09 | `active` | `frost-stored` | [Bag-fiber multimaps and admitted weighted closure forms](adr/0025-bag-fiber-multimaps-and-weighted-closure.md) (`difference` monus subtraction, `[BAGREL-COMP]`, `[CLOSURE-STABLE]`, no v1 profile alias) |
| `ADR-0026` | 2026-12-09 | `active` | `frost-core` | [Computed-set substrate and non-authorization library boundary](adr/0026-computed-set-substrate-and-non-authz-boundary.md) (`Knowledge`, checked `KnownSetView`, `DeltaOverlay`, catalog `REWRITE-*` data under `ADR-0014`) |
| `ADR-0027` | 2026-12-09 | `active` | `workspace` | [Stored map algebra and `FrozenIntervalMap::align_with` rename](adr/0027-stored-map-algebra-and-interval-align-with-rename.md) (`M2`: renames public `FrozenIntervalMap::merge_with` -> `align_with` over `Aligned<&T, &U>` under `ADR-0008`, keeping crate-private `lift_with`) |
| `ADR-0028` | 2026-12-09 | `active` | `frost-integer` | [Dedicated integer roadmap flat, fence, and dictionary families](adr/0028-integer-roadmap-flat-fence-and-dictionary-families.md) (`M3`: `#1`/`#7` `FROSTFI\0` flat blob without `Len`, `#4a` fence index, `#8` pure-Rust `dict = []` zero-`roaring` sets) |
| `ADR-0029` | 2026-12-09 | `active` | `workspace` | [Standalone `frost-range` crate and range-fold algebra](adr/0029-frost-range-crate-and-range-fold-algebra.md) (`M1`: 13th Tier 2 library crate, `Semigroup`/`Monoid`/`Band`, unsigned-only `CheckedAdd`, `FrozenRmq`) |
| `ADR-0030` | 2026-12-09 | `active` | `frost-adapters` | [Opt-in `rstar-0_14` spatial adapter and checked geometry boundary](adr/0030-rstar-spatial-adapter-and-checked-geometry-boundary.md) (owned validated geometry, checked distance, no `as_rtree()`, 3-way `thumbv6m` check) |
| `ADR-0031` | 2026-12-09 | `active` | `frost-domain` | [Value-domain residual dispositions](adr/0031-value-domain-residual-dispositions.md) (`signed NonZero` closed; `rust_decimal-1` `Continuum`; `jiff::Zoned` & `time::OffsetDateTime` rejected; law kit deferred) |
| `ADR-0032` | 2026-12-09 | `active` | `frost-interval` | [`LpmPolicy::fast_ipv4()` stride-table acceleration](adr/0032-lpm-fast-ipv4-stride-table-acceleration.md) (closes `ADR-0020 D5-4`; additive `lpm-fast-ipv4`, `16-8-8` stride, `ResumeRoot`, `LpmPolicy::require`, two-host spike gate) |
| `ADR-0033` | 2026-12-09 | `active` | `workspace` | [High-performance external crate backends policy and admission matrix](adr/0033-high-performance-external-crate-backends.md) (Two-Tier opt-in wrappers, rules `A1`–`A10`, `deny.toml` + `make deny`, 89-crate matrix) |
| `ADR-0034` | 2026-12-09 | `active` | `workspace` | [Additive exotic and backend features and adaptive policy-based builders](adr/0034-additive-features-and-adaptive-policy-builders.md) (`CR-DEP-1` laws `R1`–`R5`, `frost-core::policy`, closed native `Auto`, `plan()`/`explain()` receipts) |

## Selected design: Frost 0.3.0

Decision date: 2026-11-08. Canonical record:
[ADR-0001](adr/0001-selected-design-frost-030.md).

### Decision

Canonical section: [ADR-0001: Decision](adr/0001-selected-design-frost-030.md#decision).

### Comparison and selection

Canonical section: [ADR-0001: Comparison and selection](adr/0001-selected-design-frost-030.md#comparison-and-selection).

### 1. Families define semantics and mutation state

Canonical section: [ADR-0001: Section 1](adr/0001-selected-design-frost-030.md#1-families-define-semantics-and-mutation-state).

#### Rejected: exact-backend mutable wrappers

Canonical section: [ADR-0001: Rejected exact-backend mutable wrappers](adr/0001-selected-design-frost-030.md#rejected-exact-backend-mutable-wrappers).

#### Rejected: feature-selected storage for ordinary families

Canonical section: [ADR-0001: Rejected feature-selected storage](adr/0001-selected-design-frost-030.md#rejected-feature-selected-storage-for-ordinary-families).

### 2. Adaptive storage remains explicit and local to one family

Canonical section: [ADR-0001: Section 2](adr/0001-selected-design-frost-030.md#2-adaptive-storage-remains-explicit-and-local-to-one-family).

#### Panic behavior is part of the contract

Canonical section: [ADR-0001: Panic behavior](adr/0001-selected-design-frost-030.md#panic-behavior-is-part-of-the-contract).

### 3. Capabilities must fit the storage

Canonical section: [ADR-0001: Section 3](adr/0001-selected-design-frost-030.md#3-capabilities-must-fit-the-storage).

### 4. Live concurrency and snapshots have different guarantees

Canonical section: [ADR-0001: Section 4](adr/0001-selected-design-frost-030.md#4-live-concurrency-and-snapshots-have-different-guarantees).

### 5. Adopt framework integrations with explicit semantics

Canonical section: [ADR-0001: Section 5](adr/0001-selected-design-frost-030.md#5-adopt-framework-integrations-with-explicit-semantics).

#### Serialization and schemas

Canonical section: [ADR-0001: Serialization and schemas](adr/0001-selected-design-frost-030.md#serialization-and-schemas).

#### Parallel iteration and construction

Canonical section: [ADR-0001: Parallel iteration and construction](adr/0001-selected-design-frost-030.md#parallel-iteration-and-construction).

### 6. Verification is an architectural requirement

Canonical section: [ADR-0001: Section 6](adr/0001-selected-design-frost-030.md#6-verification-is-an-architectural-requirement).

## Performance review of the 0.4.0 design

Decision date: 2026-11-08. Canonical record:
[ADR-0002](adr/0002-performance-review-040.md).

## Revision 2 integer integration — 2026-11-09

Decision date: 2026-11-09. Canonical record:
[ADR-0003](adr/0003-revision2-integer-integration.md).

## Research corpus and rationale, 2026-11-09

Decision date: 2026-11-09. Canonical record:
[ADR-0004](adr/0004-research-corpus-and-rationale.md).

## Collection naming dispositions, 2026-11-09

Decision date: 2026-11-09 (`partial`; proposed multimap/bimap spellings
superseded 2026-12-01 by
[ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md)).
Canonical record: [ADR-0005](adr/0005-collection-naming-dispositions.md).

## Crate standard and reorganization target, 2026-11-09

Decision date: 2026-11-09. Canonical record:
[ADR-0006](adr/0006-crate-standard-and-reorganization-target.md).

## Integer and family optimizations, 2026-11-10

Decision date: 2026-11-10. Canonical record:
[ADR-0007](adr/0007-integer-and-family-optimizations.md).

## API compatibility is not a constraint, 2026-11-12

Decision date: 2026-11-12. Canonical record:
[ADR-0008](adr/0008-api-compatibility-not-a-constraint.md).

## Value-domain algebra integration and rules entry, 2026-11-12

Decision date: 2026-11-12. Canonical record:
[ADR-0009](adr/0009-value-domain-algebra-integration-and-rules-entry.md).

## Prior-art survey integration, 2026-11-12

Decision date: 2026-11-12. Canonical record:
[ADR-0010](adr/0010-prior-art-survey-integration.md).

## Self-contained packages and formal models, 2026-11-13

Decision date: 2026-11-13. Canonical record:
[ADR-0011](adr/0011-self-contained-packages-and-formal-models.md).

## Formal validation tools, 2026-11-13

Decision date: 2026-11-13. Canonical record:
[ADR-0012](adr/0012-formal-validation-tools.md).

## Crate split execution, 2026-11-13

Decision date: 2026-11-13 (`partial`; five-package layout superseded 2026-12-01
by [ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md)).
Canonical record: [ADR-0013](adr/0013-crate-split-execution.md).

## Interval package and project direction, 2026-11-16

Decision date: 2026-11-16 (`partial`; package layout and temporal facade rows
superseded 2026-12-01 by
[ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md)).
Canonical record: [ADR-0014](adr/0014-interval-package-and-project-direction.md).

## Unified Option A profiles, Layout F1a, and interval architecture, 2026-12-01

Decision date: 2026-12-01 (amended 2026-12-02). Canonical record:
[ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Verification archive consolidation and documentation guardrails, 2026-12-07

Decision date: 2026-12-07. Canonical record:
[ADR-0016](adr/0016-verification-archive-and-doc-guardrails.md).

## Pre-E2 proposal scope and GAT map join ownership, 2026-12-07

Decision date: 2026-12-07. Canonical record:
[ADR-0017](adr/0017-pre-e2-proposal-scope-and-gat-map-join.md).

## Build-and-test workflow dispositions and compile-fail inventory, 2026-12-07

Decision date: 2026-12-07. Canonical record:
[ADR-0018](adr/0018-build-and-test-workflow-and-compile-fail-inventory.md).

## Mutable ordered engines keep the standard tree and its seek ceiling, 2026-12-08

Decision date: 2026-12-08. Canonical record:
[ADR-0019](adr/0019-mutable-ordered-btree-seek-ceiling.md).

## Exotic frozen structures activation for Phase E5 and E6 reservation, 2026-12-08

Decision date: 2026-12-08. Canonical record:
[ADR-0020](adr/0020-exotic-frozen-structures-activation.md).

## Phase E6 T61 frost-filter activation, 2026-12-08

Activation date: 2026-12-08. Governing ADR:
[ADR-0020](adr/0020-exotic-frozen-structures-activation.md#1-phased-crate-and-feature-activation).
Authorizes Phase `E6` (`T61`–`T65`, `E6-DOCS`) after Phase `E5` cleared all
`28` single-revision local `G8-e5-full` gates in
[`E5/a1264f6.json`](../../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E5/a1264f6.json):

- **New Tier 2 crate (`crates/frost-filter`):** `#![no_std]` with
  `extern crate alloc;`, `#![forbid(unsafe_code)]`, `publish.workspace = true`,
  `exclude = ["verification/**", "fuzz/**"]`, and `frost-core`
  (`features = ["alloc"]`) as the sole normal workspace dependency (`0`
  required external dependencies, `0` `frost-domain`, `0` `frost-buf`, `0`
  sibling Tier 2 edges).
- **Facade feature isolation:** Activating the additive `filter` facade feature
  on `frost-collections` pulls only `frost-collections`, `frost-core`, and
  `frost-filter` (no `frost-stored`, `frost-buf`, or other Tier 2 engines).
- **`frost-core::read` traits:** Adds `dyn`-compatible `MayContain<Q: ?Sized>`
  and `StaticFunction<Q: ?Sized>` to `frost-core::read` while preserving the
  `22`-trait `frost-core` seal inventory unchanged.
- **`CR-META-7` vocabulary:** Registers first-use tags `filter` and
  `static-func` (`40 -> 42` tags) and area `filter` (`13 -> 14` areas) across
  `verification/catalog/src/main.rs`, `verification/catalog/README.md`, and
  `CRATES.md` §6.
- **Rollback-isolated `FrozenStaticFunc`:** Keyless `FrozenStaticFunc<K, V>`
  lands in Phase `E6` `T62` as an additive, rollback-isolated module inside
  `crates/frost-mphf` reusing `MphfIndex` without modifying `Mphf` exact map or
  set semantics.

## Implementation status of recorded decisions, 2026-12-08

This section is a status record. It records no new decision, changes no ADR,
and rewrites no section above; the canonical ADR files govern. It summarizes
how far the recorded decisions are implemented through Phase `E5`
(`ADR-0020`). [Verification](../verification.md) holds the evidence and the
limits.

| Record | Status on 2026-12-08 |
| --- | --- |
| [ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md) and [ADR-0020](adr/0020-exotic-frozen-structures-activation.md), phases | Phases `E0`–`E4` passed their local `G0`–`G7` gates in [`E4/d5b1d3d.json`](../../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E4/d5b1d3d.json) (with non-host and CI-only lanes kept in `pending_ci`). Phase `E5` passed all `28` single-revision local `G8-e5-full` gates in [`E5/a1264f6.json`](../../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E5/a1264f6.json) (with non-host and CI-only lanes kept in `pending_ci`), activating `11+1` workspace packages via Tier 2 `frost-trie` (`prefix`) and `frost-mphf` (`mphf`) plus granular features `frost-integer/succinct` (`EliasFano`, `FrozenRankSelectBitSet`) and `frost-interval/lpm` (with optional `ipnet-2`/`cidr-0_3`), expanding `FrozenBimap` to the `6 x 6 = 36` composable matrix, adding `4` exotic benchmarks (`18/18` targets, `4,885` cases), and adding `6` finite models (`T-FORMAL_MODELS-071`..`076`, `76/76` curated cases). `LpmPolicy::fast_ipv4()` remains deferred `[spike-required]`. On `2026-12-08`, the `T61` activation row above authorized Phase `E6` (`crates/frost-filter`, `MayContain`/`StaticFunction`, rollback-isolated `FrozenStaticFunc` in `frost-mphf`, approximate filters, and `Prefiltered`) prior to `T61` crate scaffolding |
| ADR-0015, ranked integer storage | The ranked encoded families are implemented. The `IntRankedPolicy::auto()` crossover constants stay provisional: gate `G5-p3-cal` is `[spike-required]` until native `x86_64` and `aarch64` cold-cache calibration with `>= 2x` LLC eviction runs |
| ADR-0015, zero-allocation harness | In use: `186 + 12` enumerated borrowed hot paths, with a fresh-allocation control and a reallocation control |
| [ADR-0012](adr/0012-formal-validation-tools.md) | The Kani lane now has nine isolated packages in the Makefile (five through `E4`, plus `frost-interval-kani`, `frost-trie-kani`, `frost-mphf-kani`, and `frost-filter-kani`). On `2026-12-09`, CI run `48334982395` (`proofs.yml`, `kani-version=0.68.0`, `main` `914307d7`) passed `frost-domain-kani` (`7/7`), `frost-buf-kani` (`3/3`), and `frost-stored-kani::sorted_constructor_preserves_or_rejects_input`, and timed out at `45m` in `ordered_set_algebra`; the monolithic `frost-stored` and `frost-adapters` harnesses were then split into focused proofs under a 9-crate parallel `proofs.yml` matrix pending a green CI re-run (`frost-k4n`). The Verus lane (`frost-v3s`) has not run on a host with the pinned release |
| [ADR-0013](adr/0013-crate-split-execution.md), unrun lanes | The three lanes that the maintainer waived for epic `frost-wlt` on 2026-11-14 are still open: Verus (`frost-v3s`), the exact coverage ratchet (`frost-c7b`; a dry run with `cargo-llvm-cov 0.9.3` was measured, and the baseline is not re-recorded), and the two Kani harnesses (`frost-k4n`). That waiver named `frost-wlt`. The tracker records `frost-k4n` and `frost-c7b` as blockers of `T45` |
| [ADR-0018](adr/0018-build-and-test-workflow-and-compile-fail-inventory.md) | The compile-fail inventory grew from the 34 probes in 60 runs that the ADR records to 134 probes in 180 runs. The ADR keeps its dated count |
| Mutation testing (`frost-m8d`) | Seven tests for the eight recorded mutants landed in commit `44732d65`. `cargo mutants` has not run on them |

## Coverage pin and crossover waiver, 2026-12-09

- **A1 (`frost-c7b`).** The maintainer approved updating the `cargo-llvm-cov`
  pin from `0.9.1` to `0.9.3` in the Makefile, verification workflow, and
  coverage policy. Stage E6-INT-3b re-recorded `baseline-coverage.json` on
  `aarch64-apple-darwin` (`278c8413`: `87.408%` lines, `82.445%` functions,
  `88.041%` regions; `buf.rs` `99.487%` lines / `100.000%` functions) with
  `ratchet_mode = "scoped_exact_ratchet_enforced"`.
  [Coverage policy](../../verification/coverage/README.md)
- **A3 (`G5-p3-cal`).** The maintainer provisionally waived the dual-host
  crossover gate from blocking local `T45` and `T65` closure on the
  `aarch64-apple-darwin` reference host. `G5-p3-cal` stays
  `[spike-required]` until native `x86_64` measurement completes the
  cold-cache calibration for `IntRankedPolicy::auto()` and `Prefiltered`.
  The crossover constants stay provisional. Use paired runs and an eviction
  footprint of at least twice the last-level cache on each host.

## CI proof and nightly verification policy, 2026-12-09

- **Fast-by-default Kani dispatch ([`proofs.yml`](../../.github/workflows/proofs.yml)).**
  Default `workflow_dispatch` runs only the fast verified Kani crates
  (`frost-domain` and `frost-buf`, the sole crate permitted `unsafe` code;
  `timeout-minutes: 15`, ~4 minutes total). The remaining seven slow SAT-heavy
  Kani packages (`frost-stored`, `frost-adapters`, `frost-integer`,
  `frost-interval`, `frost-trie`, `frost-mphf`, `frost-filter`) are disabled
  from default runs and remain available strictly as opt-in manual dispatch via
  `include-slow-crates: true` (default `false`, `timeout-minutes: 45`).
  - Live Kani `0.68.0` / CBMC `6.11.0` CI evidence on `feat/phase-e6-filters-static-functions`:
    - Run `48399396611` (`71dae80`): `frost-domain` `7/7` PASS (`40s`),
      `frost-buf` `3/3` PASS (`3m10s`), `frost-stored` `10/10` PASS (`43m16s`).
    - Run `48413117080` (`a965170`, after splitting `frost-stored` union/xor):
      `frost-domain` `7/7` PASS (`43s`), `frost-buf` `3/3` PASS (`3m42s`),
      `frost-stored` `11/11` PASS (`38m31s`); remaining slow crates cancelled
      and moved to opt-in `include-slow-crates: true`.
- **Manual-only Tier 2 nightly verification ([`verification.yml`](../../.github/workflows/verification.yml)).**
  Removed the automatic daily `schedule` (`cron`) trigger so excessive nightly
  jobs (`nightly-ownership` 150m Miri, `nightly-mutation` 90m, and
  `nightly-deep-verification` 60m) never run automatically on schedule. They
  remain available via explicit manual `workflow_dispatch` (`tier: nightly` or
  `tier: release`). Tier 1 PR checks (`pr-nextest-and-fuzz-check`,
  `pr-coverage-ratchet`) remain active on `pull_request`.

## Retain adaptive engines in frost-stored, 2026-12-09

Decision date: 2026-12-09 (`frost-adp = KEEP`). Canonical record:
[ADR-0021](adr/0021-retain-adaptive-engines-in-frost-stored.md). Resolves
[ADR-0015](adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md) row
`(d)` by keeping all `9` adaptive files (`2,907` physical lines, `19` public
types) inside `#![forbid(unsafe_code)]` `crates/frost-stored`, with all
`unsafe` remaining confined to Tier 0 `crates/frost-buf/src/buf.rs`.

## Borrowed views and post-E4 workspace placement, 2026-12-09

Decision date: 2026-12-09 (amended 2026-12-11 during Wave W2 delivery).
Canonical record:
[ADR-0022](adr/0022-borrowed-views-and-frost-6am-workspace-placement.md).
Authorizes Wave W2 (`frost-6am.1`–`.6`) with `0` new crates, core-only
`set_view`/`seq_view`/`map_view`/`computed` modules in `frost-core` (exposed
unconditionally at `frost::{set,seq,map,computed}`), open `SortedSetSource`
distinguishing ascending traversal from `OrderedElements`, preserved `22`-trait
cross-crate seal inventory plus named crate-local node seals, and Wave W2
admission of `alloc`-gated `PreparedSetExpr` (with builder-bound `NodeId`
handles) and consuming set algebra (`into_union`, `into_intersection`,
`into_difference`, `into_symmetric_difference`).

## Integer expression arena and private leaf protocol, 2026-12-09

Decision date: 2026-12-09. Canonical record:
[ADR-0023](adr/0023-integer-expression-arena-and-private-leaf-protocol.md).
Authorizes `IntSetExpr<'a, K>` under `int-set` with wide `u128` cardinality
bounds, target-selected `DynLeaf`/`DynCursor` (`target_has_atomic = "ptr"`),
reference-only `From` conversions, and the Wave W3 `FrozenIntSetView` bridge
seam.

## PersistentIntSet admission and feature boundary, 2026-12-09

Decision date: 2026-12-09. Canonical record:
[ADR-0024](adr/0024-persistent-int-set-admission.md). Requires a Wave W2
prototype and workload admission benchmark before exporting `PersistentIntSet<K>`
behind `persistent-int-set`, using hoisted `Shared` and a separate
`PersistentIntSetError`.

## Bag-fiber multimaps and admitted weighted closure forms, 2026-12-09

Decision date: 2026-12-09. Canonical record:
[ADR-0025](adr/0025-bag-fiber-multimaps-and-weighted-closure.md). Authorizes
CSR bag-fiber multimaps (`difference` with monus rustdoc, checked `[BAGREL-COMP]`,
no v1 profile alias) and the three terminating `[CLOSURE-STABLE]` closure forms
in `frost-stored`.

## Computed-set substrate and non-authorization library boundary, 2026-12-09

Decision date: 2026-12-09. Canonical record:
[ADR-0026](adr/0026-computed-set-substrate-and-non-authz-boundary.md).
Authorizes `Knowledge`, checked finite `KnownSetView`, `ContextBound`,
`alloc`-gated `DeltaOverlay`, and data-driven `REWRITE-*` catalog records while
reaffirming the `ADR-0014` non-authorization-engine boundary.

## Stored map algebra and FrozenIntervalMap align_with rename, 2026-12-09

Decision date: 2026-12-09 (Maintainer Decision `M2`). Canonical record:
[ADR-0027](adr/0027-stored-map-algebra-and-interval-align-with-rename.md).
Authorizes stored map algebra (`union_with`, `merge_left`, `merge_right`,
`align_with`) and renames public `FrozenIntervalMap::merge_with` to `align_with`
over `frost_core::map::Aligned<&T, &U>` under `ADR-0008` while preserving
crate-private `lift_with` for `ProductSet::complement`.

## Dedicated integer roadmap flat, fence, and dictionary families, 2026-12-09

Decision date: 2026-12-09 (Maintainer Decision `M3`). Canonical record:
[ADR-0028](adr/0028-integer-roadmap-flat-fence-and-dictionary-families.md).
Authorizes Wave W3 `#1`/`#7` (`FROSTFI\0` flat blob and `FrozenIntSetView`
without `Len`), `#4a` (`FrozenFencedIntSet`), and `#8` (pure-Rust `Dictionary`
and `FrozenDictSet`) behind independent zero-`roaring` features `flat = []`,
`fence = []`, and `dict = []`.

## Standalone frost-range crate and range-fold algebra, 2026-12-09

Decision date: 2026-12-09 (Maintainer Decision `M1`). Canonical record:
[ADR-0029](adr/0029-frost-range-crate-and-range-fold-algebra.md). Admits
standalone Tier 2 `crates/frost-range` (13th library package in Wave W3,
`frost::range`, `#![no_std] + alloc`, `#![forbid(unsafe_code)]`, sole normal
dep `frost-core/alloc`) owning `Semigroup`, `Monoid`, `Band`, unsigned-only
`CheckedAdd`, `FrozenSegmentTree`, `FrozenSparseTable`, dedicated `FrozenRmq`,
and `RangeFoldPolicy`.

## Opt-in rstar-0_14 spatial adapter and checked geometry boundary, 2026-12-09

Decision date: 2026-12-09 (Maintainer Decision `M3`). Canonical record:
[ADR-0030](adr/0030-rstar-spatial-adapter-and-checked-geometry-boundary.md).
Authorizes off-by-default `rstar-0_14` in `frost-adapters` with owned immutable
validated geometry, library-owned checked distance arithmetic, zero `as_rtree()`
escape, and three-way `thumbv6m` verification.

## Value-domain residual dispositions, 2026-12-09

Decision date: 2026-12-09 (Maintainer Decision `M3`). Canonical record:
[ADR-0031](adr/0031-value-domain-residual-dispositions.md). Closes signed
`NonZero` as already shipped, authorizes gated `rust_decimal-1` `Continuum`
domain, permanently rejects `jiff::Zoned` and `time::OffsetDateTime`, and
defers a shipped testing law kit while `publish = false`.

## LpmPolicy fast_ipv4 stride-table acceleration, 2026-12-09

Decision date: 2026-12-09 (Maintainer Decision `M3`). Canonical record:
[ADR-0032](adr/0032-lpm-fast-ipv4-stride-table-acceleration.md). Closes
`ADR-0020 D5-4` with opt-in additive `lpm-fast-ipv4`, leaf-pushed `16-8-8`
stride acceleration, fixed `BitPrefix::Accel` layout, `ResumeRoot` fallback,
strict `LpmPolicy::require`, and two-host spike verification gates.

## High-performance external crate backends policy and admission matrix, 2026-12-09

Decision date: 2026-12-09. Canonical record:
[ADR-0033](adr/0033-high-performance-external-crate-backends.md). Establishes
Frost's Two-Tier Opt-In External Backend Architecture (`A1`–`A10`), `deny.toml`
and `make deny` supply-chain/license policy (`Zlib` approved for `foldhash`,
`MPL-2.0+` quarantined for `imbl`, `phf/ptrhash` hard-rejected), isolated
spike-first two-host A/B gates, and the 89-crate disposition matrix.

## Additive exotic and backend features and adaptive policy-based builders, 2026-12-09

Decision date: 2026-12-09. Canonical record:
[ADR-0034](adr/0034-additive-features-and-adaptive-policy-builders.md). Defines
five `CR-DEP-1` structural laws (`R1`–`R5`), core-only `crates/frost-core/src/policy.rs`,
additive exotic and external feature gating, and deterministic adaptive
policy-based builders with zero-allocation `plan()`/`explain()` receipts and
lossless `Rejected<I, E>` input recovery.

## Ordered slice-narrowing skew threshold, 2026-12-10

Decision date: 2026-12-10 (`frost-9fn.2`). Inside
`crates/frost-stored/src/family/ordered_search.rs`, pure-safe branchless
slice-narrowing (`candidate_ref` and `candidate_ref_and_index`) uses exact
halving (`len >> 1`) for `len <= 4,096` and multiply-free skewed splitting
(`(len >> 1) - (len >> 7)`, ~49.2%) strictly above `SKEW_THRESHOLD = 4_096` to
avoid power-of-two L1D cache-set-0 thrashing on large ordered tables without
affecting `range_indices` comparison budgets or `N <= 4,096` exact comparison
ceilings.

- **Combined branchless + skew measurement (`aarch64-apple-darwin`, `Apple M2 Pro`):**
  Paired frozen-binary `BAAB` runs (`H-N3a+N3b`) verified `1.093x`–`4.872x`
  gains across `N = 65,536` ordered lookups (`FrozenOrderedMultimap` `hit_50`
  `1.093x`, `FrozenOrderedBag` `hit_0` `1.591x` / `hit_50` `3.858x` / `hit_100`
  `4.872x`, `FrozenOrderedMap` `hit_0` `1.615x` / `hit_100` `1.771x` / `hit_50`
  `2.191x`), alongside `1.036x`–`1.300x` gains on non-power-of-two sizes
  (`1,000`, `4,097`, `10,000`, `50,000`) and `String` keys.
- **Standalone `H-N3b` skew-threshold ablation (`SKEW_THRESHOLD = usize::MAX` vs `4_096`):**
  Paired 3-round `BAAB` ablations comparing a locally patched base build
  (`SKEW_THRESHOLD = usize::MAX` on top of `fcf9e6e0`) against the unpatched
  clean `fcf9e6e0` candidate build (`SKEW_THRESHOLD = 4_096`, archived under
  [`baab-hn3b-ablation-bag.json`](../../verification/benchmarks/perf-wave/baab/baab-hn3b-ablation-bag.json)
  and
  [`baab-hn3b-ablation-map.json`](../../verification/benchmarks/perf-wave/baab/baab-hn3b-ablation-map.json))
  isolated the skew contribution alone:
  - `FrozenOrderedBag` `n=65,536` `hit_50`: **`4.529x`** (`19,410 -> 4,286 ns`,
    per-pair control drifts `1.01%`–`5.31%`, worst guardrail `+1.26%`, distinct
    arm binary SHA-256s archived in receipt).
  - `FrozenOrderedMap` `n=65,536` `hit_50`: **`2.251x`** (`16,824 -> 7,474 ns`,
    per-pair control drifts `0.30%`–`3.85%`, worst guardrail `+2.42%`, distinct
    arm binary SHA-256s archived in receipt).
- **Residual small-table trade-offs (`N <= 4,096`):** Switching
  `candidate_ref_and_index` to strict-provenance `.addr()` rank recovery
  (`H-N3c-multimap-addr`, `1.309x` paired `BAAB` recovery in
  [`baab-multimap-addr.json`](../../verification/benchmarks/perf-wave/baab/baab-multimap-addr.json))
  removed most of the initial `FrozenOrderedMultimap` slowdown; residual
  small-table trade-offs (`FrozenOrderedMultimap` `n=64`/`4,096` `hit_0`/`hit_50`
  `1.05x`–`1.14x` slower than W1, and `FrozenOrderedMap` `n=64` `hit_0` `1.05x`
  / `+0.19 ns/op`) remain disclosed in [docs/benchmarks.md](../benchmarks.md).
- **Dated cross-host waiver (`x86_64-unknown-linux-gnu`):**
  - **Owner:** workspace maintainer (`trumpyla`)
  - **Tracking ID:** `frost-9fn.2`
  - **Expiry date:** `2027-03-31` (or first paired `x86_64-unknown-linux-gnu`
    `BAAB` run, whichever occurs first)
  - **Condition:** Because `SKEW_THRESHOLD = 4_096` has been measured only on
    `aarch64-apple-darwin` (`Apple M2 Pro`), cross-architecture confirmation on
    `x86_64-unknown-linux-gnu` is waived until expiry. If an `x86_64` host shows
    `> 3%` persistent regression on skewed splits, `SKEW_THRESHOLD` will be
    adjusted per target architecture without changing any public API,
    comparison-count bound, or semantic contract.
