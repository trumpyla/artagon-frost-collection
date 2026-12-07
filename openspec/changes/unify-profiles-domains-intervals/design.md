# Design: Unify Option A Profiles, `Layout F1a` Workspace, `frost-domain`, Ranked Encoded Structures, Intervals, Exotic Frozen Structures, and Verification

**Change:** `@change:unify-profiles-domains-intervals`
**Target Toolchain:** Rust `1.99.1`, Edition `2024`, root `Makefile` gates (`publish = false`)
**Capabilities (`13` `ADDED` — `51` requirements, `60` scenarios):**
- Core (`E0`–`E4`): `@spec:profile-type-system`, `@spec:value-domains`, `@spec:encoded-collections`, `@spec:interval-collections`, `@spec:concurrent-snapshots`, `@spec:multimap-bimap-collections` *(core `3x3`; additive `E5` `6x6`)*, `@spec:workspace-architecture` *(core `9` crates; additive `E5`–`E6` `3` crates)*
- Exotic (`E5`–`E6`, strictly additive & rollback-isolated above `T45`): `@spec:prefix-trie-profile`, `@spec:mphf-and-static-functions`, `@spec:succinct-elias-fano`, `@spec:cidr-lpm-collections`, `@spec:probabilistic-filters`
- Verification (`E0`–`E6`): `@spec:verification-and-benchmarking`

**Provenance Tags:**
- `[verified]` — Directly confirmed in repository source (`main f707a7b` or `feature/frost-interval d7f19c1` where tagged), `openspec 2.1.0` strict validation, sanitized reported summaries from offline Rust `1.99.1` Edition `2024` prototype probe/test/benchmark/`cargo tree` harnesses, or primary-source crates.io sparse-index and `.crate` tarball inspection (`2026-12-01`).
- `[proposed]` — Target production contract, workspace crate layout, API surface, or verification suite to be implemented and verified across Phases `E0`–`E6`.
- `[spike-required]` — Cross-target bare-metal (`thumbv7em-none-eabihf` / `thumbv6m-none-eabi`) or dual-architecture (`aarch64` + `x86_64`) cold-cache calibration required before locking production thresholds or closing release gates.

---

## Modular Design Chapters (`§1`–`§7`)

This document serves as the executive overview and navigation hub. Full normative tables, Rust trait layouts, formulas, compile-time firewalls, formal laws, threshold bounds, and release gates live in the five sequential chapters under `design/`:

| Chapter | Sections | Normative Scope | Primary Capabilities |
|---|---|---|---|
| [Chapter 1: Workspace Topology](design/01-workspace-and-topology.md) | `§1` (`§1.1`–`§1.5`) | `Layout F1a` 4-tier DAG (`12` library crates + `frost-test-support`), `12+1` package/feature/exclude matrix, `cargo tree` isolation & Cortex-M targets, safe `#[repr(transparent)]` `frost-adapters`, and zero-engine-dep `frost-concurrent` (`arc-swap-1`) | `@spec:workspace-architecture`, `@spec:concurrent-snapshots` |
| [Chapter 2: Profiles & Bimaps](design/02-profiles-and-bimap-algebra.md) | `§2` (`§2.1`–`§2.3`) | `A3-Hybrid` Option A profile algebra, RFC 2451 marker/`P = Stored` alias split in `frost-stored`, facade `alloc` vs isolated specialized builds, `22`-trait `frost-core` workspace-convention seal inventory, cross-crate `BimapEngine<LS, RS>` (`3x3 -> 6x6`), `FrozenSetMultimap::compose`, `?Sized` `Batch*` traits, and policy matrix | `@spec:profile-type-system`, `@spec:multimap-bimap-collections` |
| [Chapter 3: Domains, Encoded & Intervals](design/03-domains-encoded-and-intervals.md) | `§3`, `§4` (`§4.1`–`§4.2`) | Tier 0 `frost-domain` (`8` compiler-private seals, 4-way `Density`, sealed `ExtensionalDomain`, `chrono-0_4` exclusion under `RUSTSEC-2026-0543`, stable `CardClass` `Lex`, borrowed `OrderedRange`); `frost-integer` fixed 4-variant `Storage<W>` + sibling `RankIndex` + `BagCountOverflow`; `frost-interval` disjoint maps, `RawIntervalMap`, deferred-`Drop` B+trees, `FrozenIntervalTree`, Allen's 13 relations, regions, and integer-interval bridge | `@spec:value-domains`, `@spec:encoded-collections`, `@spec:interval-collections` |
| [Chapter 4: Exotic Structures](design/04-exotic-structures.md) | `§5` (`§5.1`–`§5.4`) | Additive `E5`–`E6` three-bucket taxonomy (`Prefix`, `Mphf`, `EliasFano`; `FrozenLpmMap`/`Set`, `FrozenRankSelectBitSet`, keyless `FrozenStaticFunc`; `frost-filter` + non-mutating `C: SnapshotValue` `Prefiltered`), Go/Defer dispositions, compile-time semantic firewall matrix, 10 exotic formal laws, and 55-crate ecosystem audit | `@spec:prefix-trie-profile`, `@spec:mphf-and-static-functions`, `@spec:succinct-elias-fano`, `@spec:cidr-lpm-collections`, `@spec:probabilistic-filters` |
| [Chapter 5: Verification & Gates](design/05-verification-and-gates.md) | `§6` (`§6.1`–`§6.3`), `§7` | Baseline preservation (`CR-META-1`), 4-layer testing stack, 3-layer benchmarking, binding `FootprintReport`/FPR threshold table (`§6.2`), Profile & Family Selection Crossover Matrix (`§6.3`), simplified 2-rule `CR-FEAT-4`, superseding ADRs, normative `G0`–`G9` gate table (`§7`), and reverse-dependency rollback order | `@spec:verification-and-benchmarking`, `@spec:workspace-architecture` |

---

## Executive Goals & `Layout F1a` Topology Summary

Frost (`version = "0.4.0"`, `#![no_std]`-first) unifies immutable read-mostly collections for access-control and OIDC/OAuth workloads behind one public facade (`frost-collections`, lib `frost`; canonical workspace roster in [CRATES.md](../../../CRATES.md) and ADR history in [docs/design/decisions.md](../../../docs/design/decisions.md)):

- **Four-Tier Acyclic DAG (`12` library crates + `frost-test-support`):**
  - **Tier 0:** `frost-domain` (`#![no_std]`, zero `alloc`, `#![forbid(unsafe_code)]`, `8` compiler-private seals) and `frost-buf` (`no_std + alloc`, ~300 LOC, sole crate permitted `unsafe` in `src/buf.rs`).
  - **Tier 1:** `frost-core` (`#![no_std]`, zero `alloc` default, `#![forbid(unsafe_code)]`, optional `domain` feature, `22` workspace-convention seals, `Frozen<B>`, `BimapEngine<LS, RS>`, `ContiguousSlice`, `Retain`/`Shrink`/`ExactLen<N>`/`SealExt`, `SnapshotValue`).
  - **Tier 2 (`8` parallel `#![forbid(unsafe_code)]` siblings):** Core `E0`–`E4` crates `frost-stored`, `frost-integer` (`int-set`), `frost-interval` (`interval`, sole optional inter-sibling edge `-. int-set .-> frost-integer`), `frost-concurrent` (`frost-core` as sole workspace normal dep; `arc-swap-1` + `3` live concurrent backends), and `frost-adapters` (`10` non-concurrent backends via `#[repr(transparent)]` `Adapter`/`AdapterRef`); strictly additive `E5`–`E6` extensions `frost-trie`, `frost-mphf`, `frost-filter`, `frost-integer/succinct`, and `frost-interval/lpm` above `T45`.
  - **Tier 3 + Dev:** `frost-collections` (sole supported entry point, explicit non-glob re-exports) and zero-Frost-dep `frost-test-support`.

---

## Key Cross-Cutting Invariants & Decisions

1. **Crate-Granular `unsafe` Confinement (`CR-BOUND-3`, [§1.1](design/01-workspace-and-topology.md#11-four-tier-workspace-dependency-dag)):** All `unsafe` stays inside `crates/frost-buf/src/buf.rs`; `11/12` library crates, `frost-test-support`, `frost-buf/{tests,verification/kani}`, and all tests, benchmarks, examples, fuzzers, and SOTA comparisons enforce `#![forbid(unsafe_code)]`.
2. **Additive Features & Facade `alloc` Contract (`CR-DEP-1`, `CR-FEAT-4`, [§1.2](design/01-workspace-and-topology.md#12-complete-12--1-package-feature-tier--packageexclude-matrix-proposed), [§2.1](design/02-profiles-and-bimap-algebra.md#21-rfc-2451-split-profile-traits-in-frost-core-markers--p--stored-aliases-in-frost-stored)):**
   - Enabling any feature never changes an existing type's concrete representation, hasher, bounds, or freeze/thaw partner.
   - Facade `frost-collections/alloc` activates `frost-stored` (`Stored`, `Inline`, `AdaptiveOrderedProfile`, `Compact`/`Sorted`/`CompactExt`, and all `P = Stored` aliases).
   - Isolated specialized builds (`--no-default-features --features {int-set,interval,succinct,lpm,prefix,mphf,filter}`) activate internal `frost-core/alloc` (and `frost-domain/alloc` for domain-backed engines) while omitting facade `alloc`, `frost-stored`, and `frost-buf`; consumers use first-class concrete engines and explicit profile trait projections.
3. **Seals, RFC 2451 Coherence & Safe Adapters (`CR-BOUND-2`, [§1.4](design/01-workspace-and-topology.md#14-safe-reprtransparent-frost-adapters-forbidunsafe_code-10-non-concurrent-backends), [§2.2](design/02-profiles-and-bimap-algebra.md#22-complete-22-trait-frost-core-workspace-convention-seal-inventory-frost_core__privatesealed)):**
   - `22` workspace-convention seals live in `frost_core::__private::sealed` (unreachable through the `frost-collections` facade: `E0433`/`E0603`/`E0277`) alongside `8` compiler-private `mod sealed` traits in `frost-domain`.
   - Profile marker ZSTs live in their owning Tier 2 crates so RFC 2451 impls stay local; `frost-adapters` wraps third-party types safely in `Adapter<T>`/`AdapterRef<'a, T: ?Sized>` with `FreezeWith<Shrink>`, extension traits, and `ContiguousSlice`.
4. **Domain, Storage, Interval & Exotic Semantic Firewalls ([§3–§4](design/03-domains-encoded-and-intervals.md), [§5](design/04-exotic-structures.md)):**
   - `frost-domain` separates `WordCodec` and `OrderedDomain`, seals `ExtensionalDomain`, excludes unmaintained `chrono-0_4` (`RUSTSEC-2026-0543`) in favor of `jiff-0_2`/`time-0_3`, and keeps `Lex<(A, B)>` 100% stable via sealed `CardClass`.
   - `frost-integer` (`int-set`) preserves the fixed 4-variant `Storage<W>` (`0` rank bytes on `FrozenIntSet`) with sibling `RankIndex`, `u128` eligibility-first `auto()`, and `BagCountOverflow`; `frost-interval` enforces adjacent-inequality canonical `FrozenIntervalMap` vs `!SnapshotValue` `RawIntervalMap`, deferred-`Drop` 2-phase B+trees, and logarithmic `FrozenIntervalTree` comparison bounds ([§4.2](design/03-domains-encoded-and-intervals.md#42-frost-interval-interval-disjoint-maps-deferred-drop-btrees-frozenintervaltree-allen--bridge)).
   - Exotic `E5`–`E6` engines enforce strict three-bucket compile-time firewalls ([§5.2](design/04-exotic-structures.md#52-compile-time-semantic-firewall-matrix)): exact frozen-only Option A profiles (`Prefix`, `Mphf`, `EliasFano`), dedicated exact families (`FrozenLpmMap`/`Set`, `FrozenRankSelectBitSet`, keyless `FrozenStaticFunc` under `StaticFunction` only), and approximate `MayContain`-only filters (`frost-filter`) with verified non-mutating `C: SnapshotValue` `Prefiltered<F, C>`.
5. **Deterministic Gates, Machine Receipts & Coupled Rollback ([§6–§7](design/05-verification-and-gates.md)):**
   - Zero catalog/inventory ID churn (`CR-META-1`), zero CI wall-clock speed gates, deterministic `FootprintReport`/FPR CI ceilings ([§6.2](design/05-verification-and-gates.md#62-three-layer-benchmarking--binding-normative-footprintreport--fpr-threshold-table-proposed)), and append-only `frost-receipt/v1` JSON phase receipts under `evidence/receipts/` (e.g., [evidence/receipts/E1/de99ee4.json](evidence/receipts/E1/de99ee4.json)).
   - Every phase's `E*-DOCS` belongs to the same rollback unit as its code tasks, with strict reverse-dependency rollback ordering ([§7](design/05-verification-and-gates.md#7-governance-amendments-superseding-adrs-normative-g0g9-gate-table--rollback-order)).

---

## Promoted Evidence Index

All `11` promoted design, ecosystem, probe, and benchmark records (plus the [evidence/README.md](evidence/README.md) manifest and append-only `frost-receipt/v1` phase receipts under `evidence/receipts/`) live under `evidence/`:

- **Research & Architecture Syntheses:**
  - [evidence/research/crate-layout-f1a.md](evidence/research/crate-layout-f1a.md) — Approved `Layout F1a` 4-tier 12+1 crate topology, `frost-buf` sole `unsafe` isolation, zero-engine-dep `frost-concurrent`, safe `frost-adapters`, and simplified `CR-FEAT-4`.
  - [evidence/research/profile-type-system-decisions.md](evidence/research/profile-type-system-decisions.md) — Concrete-first `A3-Hybrid` Option A profile algebra, `frost-stored` marker ownership, elimination of `A2`/`A3`/non-GAT/tuple-bimap designs, `22` `frost-core` seals, and `BimapEngine<LS, RS>`.
  - [evidence/research/interval-domain-synthesis.md](evidence/research/interval-domain-synthesis.md) — `frost-domain` trait hierarchy (`8` compiler-private seals), 4-way topology, `Cut`, `Interval`, `RawIntervalMap`, `FrozenIntervalTree`, Allen's 13 relations, regions, temporal codecs, and integer-interval bridge.
  - [evidence/research/exotic-structures-architecture.md](evidence/research/exotic-structures-architecture.md) — Three-bucket exotic taxonomy (`Prefix`, `Mphf`, `EliasFano`, `Lpm`, `RankSelectBitSet`, `StaticFunc`, `frost::filter`, `Prefiltered`), 10 formal laws, and Go/Defer dispositions.
  - [evidence/research/crate-ecosystem-survey.md](evidence/research/crate-ecosystem-survey.md) — Primary-source audit (`2026-12-01`) of `55` distinct published Rust crates (+ `treebitmap` verified absent) with crates.io/docs.rs/repository URLs, `no_std`/`unsafe`/license matrices, hard exclusions, and isolated SOTA benchmark roster.
  - [evidence/research/testing-benchmarking-strategy.md](evidence/research/testing-benchmarking-strategy.md) — Four-layer testing stack, deterministic space and calibrated binomial FPR envelopes, three-layer regression governance, and Profile & Family Selection Crossover Matrix.
- **Sanitized Prototype Rust `1.99.1` Compile & Topology Probe Summaries:**
  - [evidence/tests/core-lab-probes.md](evidence/tests/core-lab-probes.md) — `104/104` core probes + `anti_vacuity_sentinel -> E0425` and `18/18` debug/release tests.
  - [evidence/tests/exotic-lab-probes.md](evidence/tests/exotic-lab-probes.md) — `28/28` exotic probes + `nonexistent_anti_vacuity_sentinel -> E0425`, `8/8` debug/release tests, and `no_std + alloc` checks.
  - [evidence/tests/f1a-topology-probes.md](evidence/tests/f1a-topology-probes.md) — `19/19` `Layout F1a` topology probes + `nonexistent_anti_vacuity_sentinel -> E0425`, `11/11` `cargo tree` isolation checks, and `3/3` suites (`31` test targets).
- **Sanitized Prototype `--release` Benchmark Summaries:**
  - [evidence/benchmarks/core-lab-benchmarks.md](evidence/benchmarks/core-lab-benchmarks.md) — `74` hit-rate-asserted core encoded/storage `--release` benchmark rows.
  - [evidence/benchmarks/exotic-lab-benchmarks.md](evidence/benchmarks/exotic-lab-benchmarks.md) — `52` exotic structure `--release` benchmark rows (with explicit `StdHashMap<u64, u64>` baseline and separated index-only vs total retained bits/key provenance).
- **Phase Verification Receipts (`frost-receipt/v1`):**
  - [evidence/receipts/E1/de99ee4.json](evidence/receipts/E1/de99ee4.json) — Seeded from the `R7` prose record (Phase `E1` host gates and honest `pending_ci` list).
