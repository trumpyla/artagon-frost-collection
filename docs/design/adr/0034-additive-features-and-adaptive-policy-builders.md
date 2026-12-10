---
id: FROST-DOC-ADR-0034
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-10
---

# ADR-0034: Additive exotic and backend features and adaptive policy-based builders

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#additive-exotic-and-backend-features-and-adaptive-policy-based-builders-2026-12-09).

Defines five structural `CR-DEP-1` laws (`R1`–`R5`), a core-only shared policy
vocabulary in `crates/frost-core/src/policy.rs`, the complete additive Cargo
feature matrix across native exotic and external backends, and uniform
deterministic adaptive policy-based builders with zero-allocation `plan()` /
`explain()` receipts and lossless `Rejected<I, E>` input recovery. Paired with
[ADR-0033](0033-high-performance-external-crate-backends.md) and governed by
[CRATES.md](../../../CRATES.md).

## Context

- `[verified]` Frost exposes multiple native exotic families (`int-set`,
  `succinct`, `flat`, `fence`, `dict`, `persistent-int-set`, `interval`, `lpm`,
  `lpm-fast-ipv4`, `prefix`, `mphf`, `filter`, `range`), stored adaptive
  profiles (`AdaptiveOrdered`, `AdaptiveHash`, `Inline`), and opt-in external
  high-performance crate backends
  ([ADR-0033](0033-high-performance-external-crate-backends.md)).
- `[verified]` Cargo unifies features globally across a workspace build graph,
  while Frost enforces closed representation sets (`CR-DEP-1`): enabling any
  Cargo feature must never add an enum variant, mutate a struct layout or auto
  trait, change a default hasher or trait bound, or silently alter what an
  existing `Auto` planner selects.
- `[verified]` Callers across stored and exotic families need a uniform,
  inspectable policy vocabulary (`OptimizeFor`, `MemoryBudget`, `TargetFpr`,
  explicit backend forcing), pure `plan()` / `explain()` receipts predicting
  the exact committed representation, and move-only lossless `Rejected<I, E>`
  recovery on build failure.

## Decision

### 1. Five structural laws preserving `CR-DEP-1` under feature unification

1. **R1 — Features gate families and wrapper types, never enum variants or fields:**
   Every native exotic profile and every external backend (`ADR-0033`) is
   activated by an independent additive Cargo feature. No Cargo feature ever
   adds a `#[cfg]` variant to an existing enum, a `#[cfg]` field to an existing
   struct, or a new trait bound to an existing type.
2. **R2 — Closed native `Auto` (`[PLAN-CLOSED]`):**
   Every adaptive policy planner's `Auto` mode selects exclusively among that
   family's closed, always-compiled native representation set. Enabling an
   unrelated or external backend feature in a sibling crate never changes
   `plan().selected()`, `representation()`, false-positive rate, or byte
   layout.
3. **R3 — External crate backends are explicit compile-time wrappers plus read-only `Advice` rows:**
   External backends (`ADR-0033`) are invoked by naming their opt-in Frost
   wrapper or plan type (such as `XorfBinaryFuse8`, `FastBloom`,
   `FrozenPhastSet`, `PrefixTrieLpmMap`, `SuperIntervalsI32`, `VersRmq`,
   `RapidBuildHasher`). Family `SelectionReceipt`s may report external opt-in
   wrappers as read-only **`Advice` rows** (`Availability::{Compiled, FeatureOff { feature }}`),
   which `build()` never selects automatically.
4. **R4 — Pure planning and exact commit (`[PLAN-PURE]`, `[PLAN-COMMIT]`):**
   - `plan(&input, policy)` is a pure deterministic function of policy,
     observable input statistics, and target `size_of`/`align_of`. It reads no
     wall clock, no ambient CPU feature, no global RNG, and no unrelated Cargo
     features.
   - `build(input, policy)` commits exactly `plan(&input, policy).selected()`.
     `Auto` never silently switches backends after a runtime build failure
     (such as peeling exhaustion).
   - A forced backend that is ineligible returns `Err(Rejected { input, error })`
     with zero clones and zero extra drops. The single explicit preference
     exception is `LpmPolicy::fast_ipv4()`, which reports explained compact
     fallback (`fell_back`, `lookup_strategy()`) and pairs with strict
     `LpmPolicy::require(LpmStrategy::Stride16_8_8)`
     ([ADR-0032](0032-lpm-fast-ipv4-stride-table-acceleration.md)).
5. **R5 — Semantic firewalls and `SnapshotValue` boundaries stay unbroken:**
   - `[FILTER-NON-SET]`: `AdaptiveFilter<K>` implements `MayContain` only
     (`E0277` on `SetContains`, `SetGet`, `BatchContains`, `ValueRef`).
   - `[STATIC-FUNC-DOMAIN]`: Exact MPHF (`MphfPolicy`) and keyless static
     functions (`StaticFuncPolicy`) remain separate policy families; no
     adaptive enum mixes them.
   - `Band` firewall: `AdaptiveBandFold<B: Band>` requires `B: Band` at type
     mention (`E0277` on non-idempotent `Semigroup` wrappers; semigroup-only
     callers use `FrozenSegmentTree<S>` directly).
   - `SnapshotValue`: Implemented only for owned immutable values, never for
     receipts, borrowed views, or interior-mutable wrappers.
   - `Rejected<S, E>`: Retains its existing conditional `#[derive(Clone)]` in
     `crates/frost-core/src/plan.rs`; builders never require `I: Clone`,
     staging builders are move-only `!Clone`, and recovery is verified with
     `!Clone` `DropTracked` payloads.

### 2. Shared core policy vocabulary (`crates/frost-core/src/policy.rs`)

Added to Tier 1 `frost-core` (`#![no_std]`, zero `alloc`, zero `cfg`, zero new
workspace seals, preserving the `22`-trait `ADR-0020 D5-5` inventory):

- `#[non_exhaustive] pub enum OptimizeFor { #[default] Balanced, Footprint, Latency, BuildTime }`
  (`Balanced` reproduces existing `auto()` defaults bit-for-bit).
- `pub struct MemoryBudget(u64)` with `UNLIMITED`, `bytes(u64)`, `get()`, and
  `admits(u128) -> bool` (width-independent across 32-bit and 64-bit targets).
- `#[non_exhaustive] pub enum Eligibility { Eligible, OverBudget, MissesTarget, UnsupportedInput, Unrepresentable }`.
- `#[non_exhaustive] pub enum PolicyReason { Forced, OnlyEligible, BestFor(OptimizeFor), TieBreak, OverBudget { required_bytes: u128, max_bytes: u64 }, Threshold { len: usize, limit: usize }, Fallback { reason: &'static str }, Ineligible }`.
- `#[non_exhaustive] pub enum Availability { Compiled, FeatureOff { feature: &'static str } }`.
- `pub struct Candidate<R> { pub repr: R, pub price_bytes: Option<u128>, pub eligibility: Eligibility, pub reason: PolicyReason }`.
- `pub struct SelectionReceipt<B, R, const N: usize>` carrying `model: u16`
  (bumped whenever any named crossover constant changes), `requested: B`,
  `objective: OptimizeFor`, `budget: MemoryBudget`, `selected: Option<R>`,
  `candidates: [Candidate<R>; N]`, and `explain(&self) -> impl fmt::Display + '_`.
- `TargetFpr(u64)` (with `InvalidTargetFpr`) also lives in
  `crates/frost-core/src/policy.rs` (re-exported by `frost::policy` and usable
  by `frost-filter`, storing validated `f64::to_bits()` for finite
  `0.0 < p < 1.0`, preserving `Eq + Ord + Hash` without `NaN`/`±0.0` aliasing
  and requiring zero `libm`/`std`/`alloc`).
- Receipts are `Copy`, allocation-free, never stored inside constructed
  collections, and never enter logical `Eq`/`Hash`/`Debug`. Crossover constants
  are named `pub const` values labelled provisional until two-host Wave W3
  benchmark calibration.

### 3. Complete additive Cargo feature matrix

#### 3.1 Native exotic profile features (all independent and additive)

| Facade feature | Owning crate & feature RHS | Bare / default bleed | Notes |
| --- | --- | --- | --- |
| `int-set` | `frost-integer/int-set = ["dep:roaring"]` (planned rename to `roaring-0_12` requires forwarding co-updates) | None | Existing (`crates/frost-integer/Cargo.toml`); `frost-integer` internal `default = ["std"]`; weak forward `frost-interval?/int-set`. |
| `succinct` | `frost-integer/succinct = []` | None | Existing; zero `roaring`. |
| `flat` | `frost-integer/flat = []` | None | Wave W3 `#1/#7` `FROSTFI\0` view; zero `roaring`; `all(flat, int-set)` adds `flat/expr_leaf.rs`. |
| `fence` | `frost-integer/fence = []` | None | Wave W3 `#4a` fence index; zero `roaring`. |
| `dict` | `frost-integer/dict = []` | None | Wave W3 `#8` dictionary sets; zero `roaring`; `all(dict, int-set)` adds `FrozenIntSet<u32>` bridge. |
| `persistent-int-set` | `frost-integer/persistent-int-set = ["dep:roaring"]` (planned rename to `roaring-0_12` with `int-set` co-update) | None | Wave W2 `frost-6am.1` upon [ADR-0024](0024-persistent-int-set-admission.md) export admission; does not activate `int-set` exports implicitly. |
| `interval` | `frost-interval/interval = []` | None | Existing. |
| `lpm` | `frost-interval/lpm = []` | None | Existing compact Patricia LPM. |
| `lpm-fast-ipv4` | `frost-interval/lpm-fast-ipv4 = ["lpm"]` | None | Wave W3 [ADR-0032](0032-lpm-fast-ipv4-stride-table-acceleration.md) `16-8-8` stride index; fixed `BitPrefix::Accel` layout. |
| `prefix` | `frost-trie/prefix = []` | None | Existing facade feature; internal `frost-trie` gates native module explicitly (`prefix = []`). |
| `mphf` | `frost-mphf/mphf = []` | None | Existing facade feature; internal `frost-mphf` gates native module explicitly (`mphf = []`). |
| `filter` | `frost-filter/filter = []` | None | Existing facade feature; internal `frost-filter` gates native module explicitly (`filter = []`). |
| `range` | `frost-range/range = []` | None | Wave W3 `M1` 13th library crate ([ADR-0029](0029-frost-range-crate-and-range-fold-algebra.md)); facade `range = ["frost-core/alloc", "dep:frost-range", "frost-range/range"]`; empty `alloc = []` registered in `Makefile` `fixed_markers`; weak `std`/framework forwards. |

#### 3.2 External crate backend features (`ADR-0033` alignment)

All `15` opt-in external features from
[ADR-0033](0033-high-performance-external-crate-backends.md) (`1` updated in
§3.1: `hashbrown-0_17`; `14` new in §3.2: `rapidhash-4`, `foldhash-0_2`,
`xorf-0_13`, `fastbloom-0_17`, `ph-0_11`, `prefix-trie-0_10`,
`superintervals-1`, `vers-vecs-1`, `rstar-0_14`, `rust_decimal-1`,
`patricia_tree-0_10`, `crawdad-0_4`, `daachorse-5`, `rpds-1`)
are independent, off-by-default additive features registered in
`verification/backend-features.json` and verified by `make feature-isolation`,
`make feature-forwarding`, `make embedded` (Tier A), and
`crates/frost-collections/tests/coverage_profiles.rs`.

### 4. Per-family adaptive policy-based builder specifications

| Family (crate) | Policy / builder types | Closed native candidates (`N`) | Key knobs & rules | External `Advice` rows |
| --- | --- | --- | --- | --- |
| Stored ordered (`frost-stored`) | `AdaptiveOrdered`, `OrderedBackend { Auto, Sorted, Tree }`, `OrderedReceipt` | `OrderedRepr { Sorted, Tree }` (`N=2`) | `sorted_max = 32` (`Balanced`), `OptimizeFor`, `MemoryBudget`, `plan()`, `try_from_*_explained()`. | — |
| Stored hashed (`frost-stored`) | `AdaptiveHash`, `HashBackend { Auto, Linear, Table }`, `HashReceipt` | `HashRepr { Linear, Table }` (`N=2`) | `linear_max = 8` (`Balanced`), `OptimizeFor`, `MemoryBudget`, `plan()`, `try_from_map()`, `try_from_map_explained()`. Fast hashers selected via explicit `S`, never `Auto`. | `hashbrown-0_17`, `rapidhash-4`, `foldhash-0_2` |
| Stored inline seq (`frost-stored`) | `Inline<N>`, `InlineReceipt` | `InlineRepr { Inline, Heap }` (`N=2`) | Const capacity `N` (`Threshold { len, limit: N }`); budget never alters `N`. | — |
| Integer (`frost-integer`) | `IntSetPolicy` (extended), `IntSetPlan` | `IntSetRepr { Sorted, Dense, Roaring, Chunked }` (`N=4`) | `Balanced`/`Footprint` reproduces current `auto()` (never auto-picks `Chunked`); `Latency` prefers `Dense`/`Sorted(<=64)`/`Roaring`; `BuildTime` picks `Sorted`. `IntSetLimits` unchanged. | `EliasFano`, `RankSelectBitSet`, `Flat`, `Fence` |
| Filters (`frost-filter`) | `AdaptiveFilterPolicy`, `AdaptiveFilterBuilder<K>` (`!Clone`), `AdaptiveFilter<K>`, `FilterPlan` | `FilterRepr { BlockedBloom, Xor8, Xor16, BinaryFuse8, BinaryFuse16 }` (`N=5`, plus `Empty`) | `TargetFpr`, `FilterPolicy` (`seed`, `max_retries`), `OptimizeFor` (`Footprint` min bytes; `Latency` `BlockedBloom` `> 256 KiB`; `BuildTime` retry-free `BlockedBloom`), `MemoryBudget`, `FilterBackend` force. Composes with `Prefiltered`. `MayContain` only (`E0277`). | `XorfBinaryFuse8`, `XorfBinaryFuse16`, `FastBloom` |
| Tries / prefix (`frost-trie`) | `PrefixPolicy`, `PrefixBuildReceipt` | `PrefixRepr { Radix }` (`N=1`) | Single native engine (`OptimizeFor` recorded-only); exact 1-pass LCP byte/node plan & `MemoryBudget` check before build. | `crawdad-0_4`, `patricia_tree-0_10`, `daachorse-5`, `fst-0_4` |
| MPHF & StaticFunc (`frost-mphf`) | `MphfPolicy`, `MphfPlan`, `MphfBuildReceipt`; separate `StaticFuncPolicy` | `MphfRepr { PilotTwoLevel }` (`N=1`) | Separate families preserving `[STATIC-FUNC-DOMAIN]`; proved index-byte upper bound in `plan()`; `try_*_with_receipt` returns `(Self, MphfBuildReceipt)` without adding a struct field. | `FrozenPhastSet`/`Map` (`ph-0_11`) |
| LPM (`frost-interval`) | `LpmPolicy` (`auto`, `compact`, `fast_ipv4`, `require`), `LpmStats`, `LpmPlan` | `LpmStrategy { Patricia, Stride16_8_8 }` (`N=2`) | `Auto` selects `Stride16_8_8` on IPv4 + `Latency` + `rules >= 16,384` + budget; `fast_ipv4()` preference reports `fell_back`; `require` returns `Rejected`. | `PrefixTrieLpmMap` (`prefix-trie-0_10`) |
| Intervals (`frost-interval`) | `IntervalPolicy`, `IntervalPlan`, `IntervalShape` | `IntervalRepr { SortedCuts, OverlapTree }` (`N=1` per contract) | Never conflates disjoint vs overlapping contracts; checks `MemoryBudget` alongside `TreeLimits` and returns `IntervalAdvice`. | `SuperIntervalsI32` (`superintervals-1`) |
| Range folds (`frost-range`) | `RangeFoldPolicy`, `AdaptiveBandFold<B: Band>`, `RangeFoldPlan`, `RmqPlan` | `RangeFoldRepr { SegmentTree, SparseTable }` (`N=2`, `Band`-only); `FrozenRmq<T>` (`N=1`) | `Latency` picks `SparseTable` for `B: Band` & `n >= 64` in budget; `Footprint`/`BuildTime` pick `SegmentTree`. Non-`Band` semigroups fail `E0277` on `AdaptiveBandFold`. | `VersRmq` (`vers-vecs-1`, `u64`, `std`) |

- **Scope:** `crates/frost-core/src/policy.rs`, contract harness runners in
  `crates/frost-test-support/src/contracts/{policy,backend_parity}.rs`, and
  family policy builders/feature gating across Wave W1–W3 crates.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  `CR-DEP-1` (`R1`–`R5`), `[PLAN-CLOSED]`, `[PLAN-PURE]`, `[PLAN-COMMIT]`, and
  the `22`-trait `frost-core` seal inventory.
- **Supersession:** Extends existing family policies (`AdaptiveOrdered`,
  `AdaptiveHash`, `IntSetPolicy`, `FilterPolicy`, `MphfPolicy`, `LpmPolicy`)
  additively without breaking their `Default` or `Balanced` behavior.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Let `Auto` select external crate backends when their feature is enabled | Dynamically expand `Auto` candidate enums via `#[cfg(feature = "...")]` | Violates `CR-DEP-1` under Cargo workspace feature unification: an unrelated crate enabling `xorf-0_13` would silently alter another crate's `Auto` filter representation and FPR |
| Store receipts inside constructed collections | Embed `SelectionReceipt` fields in every frozen collection struct | Inflates memory footprint of every frozen handle and pollutes logical `Eq`/`Hash`/`Debug` |
| Expose one unified `AdaptiveFilterOrSet` or `MphfOrStaticFunc` builder | Combine exact and probabilistic or keyed and keyless families behind one policy | Breaks `[FILTER-NON-SET]` and `[STATIC-FUNC-DOMAIN]` compile-time `E0277` firewalls |

## Consequences and verification

- **Consequences:** Every native exotic backend and external high-performance
  crate backend is independently selectable via additive Cargo features with
  zero default-graph bleed, and every collection family offers deterministic,
  inspectable, zero-allocation planning and lossless failure recovery. Internal
  exotic crates (`frost-trie`, `frost-mphf`, `frost-filter`) move to explicit
  feature activation (`prefix`, `mphf`, `filter`), so direct-crate tests,
  benches, Kani, and fuzz manifests name those features explicitly in the
  activation commit.
- **Co-updates required:** Wave W1 adds `contracts/{policy,backend_parity}.rs`
  in `frost-test-support`. Wave W3 lands `crates/frost-core/src/policy.rs`,
  `openspec/changes/add-adaptive-builder-feature-graph/` (planned), family
  policy modules, two-consumer `[PLAN-CLOSED]` unification probes, `Makefile`
  isolation/forwarding updates, `CRATES.md`, `CHANGELOG.md`, rustdoc,
  three-phase adaptive benchmarks (`plan-only`, `build-from-plan`,
  `end-to-end` verifying `<= 2%` dispatch overhead and `<= 105%` amortized
  `plan+build` overhead), and `verification/metadata/` catalogs.
- **Verification gates:** `assert_policy_plan_matches_build!`,
  `assert_policy_crossovers!`, `assert_policy_rejected_recovery!`,
  `assert_backend_differential_parity!`, two-consumer `--all-features`
  unification probes, `make check`, `make feature-forwarding`,
  `make feature-isolation`, `make embedded`, `make compile-fail-check`,
  `make catalog`, `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5`
  coverage.
