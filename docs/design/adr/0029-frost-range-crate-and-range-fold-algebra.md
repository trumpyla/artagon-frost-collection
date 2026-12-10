---
id: FROST-DOC-ADR-0029
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# ADR-0029: Standalone `frost-range` crate and range-fold algebra

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#standalone-frost-range-crate-and-range-fold-algebra-2026-12-09).

Ratifies Maintainer Decision `M1`: authorizes adding standalone Tier 2 package
`crates/frost-range` (the 13th library package in `Layout F1a`, exposed as
`frost::range` behind additive feature `range`) owning algebraic range-fold
traits (`Semigroup`, `Monoid`, `Band`), `FrozenSegmentTree`,
`FrozenSparseTable`, dedicated `FrozenRmq`, `AdaptiveBandFold`,
`RangeFoldPolicy`, and spike-gated `vers-vecs-1` RMQ acceleration. Workspace
layout follows [CRATES.md](../../../CRATES.md) and
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Context

- `[verified]` [04-exotic-structures.md](../../../openspec/changes/unify-profiles-domains-intervals/design/04-exotic-structures.md)
  deferred `SegmentTree` and `SparseTable`/RMQ post-`E6` (`frost-zh8.2`)
  because sequence-position range folds require `Semigroup`/`Monoid`/idempotent
  algebra traits outside Frost's core key-space collection traits.
- `[verified]` Folding sequence positions differs fundamentally from
  `frost-interval` (key-space `IntervalKey` sets/maps) and `frost-stored`
  (Option A collection profiles, which depend on Tier 0 `frost-buf`). Placing
  `Semigroup`/`Monoid`/`Band` in Tier 1 `frost-core` would expand the core
  surface for all consumers who never use range folds.
- `[verified]` A sparse table answers range `[l, r)` from two overlapping
  power-of-two blocks; without idempotence (`combine(x, x) == x`), non-idempotent
  operations such as sums silently double-count the overlap.
- `[verified]` Signed `SaturatingAdd` is non-associative (for example in `i8`:
  `(100 +_sat 100) +_sat (-100) = 27 != 100 = 100 +_sat (100 +_sat (-100))`),
  and signed `CheckedAdd` overflows asymmetrically on intermediate sums that
  cancel under reassociation (for example in `i8`:
  `(100 + 100) + (-100) = None != Some(100) = 100 + (100 + (-100))`).
- `[verified]` Adding a package to `Layout F1a` requires an explicit design
  record and full workspace roster synchronization (`CRATES.md`, `Makefile`,
  `.config/mutants.toml`, coverage profiles, `rules.json`, and rule mirrors).

## Decision

1. **New Tier 2 library crate (`crates/frost-range`, 13th library package in Wave W3):**
   - `#![no_std]` with `extern crate alloc;` and `#![forbid(unsafe_code)]`.
   - `publish.workspace = true` (inheriting `false`),
     `exclude = ["verification/**", "fuzz/**"]`.
   - Sole internal normal dependency:
     `frost-core = { workspace = true, features = ["alloc"] }` (zero
     `frost-domain`, zero `frost-buf`, zero sibling Tier 2 edges, zero required
     external dependencies).
   - Crate features: `default = ["std"]`, `alloc = []` (registered in `Makefile`
     `fixed_markers`), `range = []`, `std = ["frost-core/std"]`, and optional
     spike-gated `vers-vecs-1` (`std`, `vers-vecs` with `simd` off per
     [ADR-0033](0033-high-performance-external-crate-backends.md)).
   - Facade forwarding: `range = ["frost-core/alloc", "dep:frost-range", "frost-range/range"]`,
     weak `std` and framework forwards (`frost-range?/std`, etc.), explicit
     non-glob `frost::range` module and `#[cfg(feature = "range")]` prelude
     block. Never enters bare `no_std`, `domain`, `alloc`, `default`, or
     `advanced`.
2. **Open algebra traits and `E0277` idempotence firewall:**
   - Define open, unsealed traits in `frost-range` (preserving Tier 1
     `frost-core` minimalism and the `22`-trait seal inventory):
     - `Semigroup` (`type Value: Clone; fn combine(&Self::Value, &Self::Value) -> Self::Value`, associative).
     - `Monoid: Semigroup` (`fn identity() -> Self::Value`).
     - **`Band: Semigroup`** (idempotent semigroup, `combine(a, a) == a`, with
       `#[diagnostic::on_unimplemented]` guiding non-idempotent callers to
       `FrozenSegmentTree`). One name per concept (`Band`, no alias).
   - Provide zero-overhead type wrappers: `Min<T: Ord + Clone>`,
     `Max<T: Ord + Clone>`, unsigned `Gcd<T>`, `BitAnd<T>`, `BitOr<T>` (all
     `Band`), `WrappingAdd<T>`, unsigned-only `SaturatingAdd<T>`, and
     **unsigned-only `CheckedAdd<T>`** (all `Semigroup + Monoid`, `!Band`).
     Omit bare `Add`, signed `Gcd`, signed `SaturatingAdd`, signed `CheckedAdd`,
     and floating-point wrappers.
   - Bind `S: Band` directly on `FrozenSparseTable<S: Band>` and
     `AdaptiveBandFold<B: Band>` struct definitions so non-idempotent operations
     fail with `E0277` at type mention.
3. **Concrete engines, dedicated `FrozenRmq<T>`, and policy builder:**
   - `FrozenSegmentTree<S: Semigroup>`: `2n`-slot iterative layout (no
     power-of-two padding, no `MaybeUninit`, non-commutative-safe separate left
     and right accumulators, `O(n)` build, `O(log n)` `fold`), fallible
     `try_from_values` with checked capacity arithmetic, `Eq`/`Hash` over leaf
     values only, `SnapshotValue` where `S::Value: SnapshotValue`.
   - `FrozenSparseTable<S: Band>`: `n * (floor(log2 n) + 1)` row-major layout,
     `O(n log n)` build, `O(1)` `fold`, `SnapshotValue` where
     `S::Value: SnapshotValue`.
   - Dedicated **`FrozenRmq<T>`**: stores `u32` indices per level (`n <= u32::MAX`)
     providing `argmin(range) -> Option<usize>` and `min(range) -> Option<&T>`
     with a deterministic **leftmost** minimum tie-breaking contract.
   - `RangeFoldPolicy`, `AdaptiveBandFold<B: Band>`, `RangeFoldPlan`, and
     `RmqPlan` follow [ADR-0034](0034-additive-features-and-adaptive-policy-builders.md).
   - Spike-gated `vers-vecs-1` exposes `VersRmq` (`std`, `simd` off,
     leftmost-argmin parity verified) strictly per
     [ADR-0033](0033-high-performance-external-crate-backends.md).

- **Scope:** New Tier 2 crate `crates/frost-range`, facade `range` forwarding,
  and full 13-crate workspace roster co-update in Wave W3 (no package directory
  is scaffolded until Wave W3 starts; no placeholder crate is created in W1).
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `22`-trait seal inventory unchanged, and
  `thumbv6m-none-eabi` portability for native `range`.
- **Supersession:** Amends `Layout F1a` crate count (`12 -> 13` library crates
  upon Wave W3 activation) from
  [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md) and
  [ADR-0020](0020-exotic-frozen-structures-activation.md), and resolves the
  `SegmentTree`/RMQ deferral in `04-exotic-structures.md`.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Place range folds in `frost-interval` | Add `range` feature to `frost-interval` | Mixes sequence-position algebra with key-space `IntervalKey` collections and pulls `frost-domain` unnecessarily |
| Place `Semigroup`/`Monoid`/`Band` in `frost-core` | Expose algebraic fold traits in Tier 1 `frost-core` | Expands Tier 1 surface for every Frost consumer who does not opt into range folds |
| Allow signed `CheckedAdd` / `SaturatingAdd` | Implement checked and saturating addition for signed integers | Both violate associativity on signed overflow boundaries (`(100 + 100) + (-100) != 100 + (100 + (-100))`), breaking segment-tree fold laws |

## Consequences and verification

- **Consequences:** Gives Frost a clean, zero-`unsafe`, `no_std + alloc`
  range-fold package with compile-time idempotence safety and zero impact on
  consumers who do not enable `range`.
- **Co-updates required on Wave W3 scaffolding:** `openspec/changes/add-range-fold-structures/`
  (planned), `Cargo.toml`, `CRATES.md`, `Makefile` (`fixed_markers` `alloc`,
  `feature-forwarding`, `feature-isolation`, `embedded`), `.config/mutants.toml`
  (`"crates/frost-range/src/**/*.rs"`), `crates/frost-collections/tests/coverage_profiles.rs`,
  `docs/maintainers/{agent-rules,repository-rules,agent-clis,rules.json}` and
  all synchronized rule mirrors, `verification/catalog/{src/main.rs,README.md}`,
  formal model (`range_fold.rs`), normal bench (`range_fold.rs`), `CHANGELOG.md`,
  and catalogs.
- **Verification gates:** `make check`, `make feature-forwarding`,
  `make feature-isolation`, `make embedded` (`thumbv6m` + `thumbv7em`),
  `make compile-fail-check` (`E0277` on `FrozenSparseTable<WrappingAdd<u64>>`,
  `AdaptiveBandFold<WrappingAdd<u64>>`, `SaturatingAdd<i32>`, `CheckedAdd<i32>`),
  `make catalog`, `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5`
  coverage.
