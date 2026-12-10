---
id: FROST-DOC-ADR-0030
kind: adr
status: active
owner_crate: frost-adapters
superseded_by: null
updated: 2026-12-09
---

# ADR-0030: Opt-in `rstar-0_14` spatial adapter and checked geometry boundary

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#opt-in-rstar-0_14-spatial-adapter-and-checked-geometry-boundary-2026-12-09).

Authorizes an off-by-default opt-in spatial R-tree adapter feature `rstar-0_14`
(`rstar = "=0.14.0"`, `default-features = false`) inside `crates/frost-adapters`
(`src/spatial.rs`) enforcing owned immutable validated geometry, library-owned
checked distance arithmetic, zero borrowed `as_rtree()` escape, and strict
three-way embedded verification. Workspace layout follows
[CRATES.md](../../../CRATES.md) and
[ADR-0033](0033-high-performance-external-crate-backends.md).

## Context

- `[verified]` [04-exotic-structures.md](../../../openspec/changes/unify-profiles-domains-intervals/design/04-exotic-structures.md)
  deferred spatial indexing (`KdTree`/`RTree`, `frost-zh8.2`) while identifying
  `rstar` as the candidate external adapter if later authorized.
- `[verified]` `rstar 0.14.0` (`MIT OR Apache-2.0`, MSRV `1.90 <= 1.99.1`,
  `#![forbid(unsafe_code)]`, `#![no_std]` with `alloc`) depends on
  `heapless 0.9`, `num-traits 0.2`, `ordered-float 5.5`, and `smallvec 1.6`.
  Frost's own crates retain `#![forbid(unsafe_code)]` (`CR-BOUND-3`).
- `[verified]` Raw floating-point coordinates and arbitrary `rstar::RTreeObject`
  implementations pose two soundness hazards for Frost's contracts:
  1. `NaN`, `±inf`, or large-magnitude coordinates can produce `NaN` or overflow
     in squared-distance or envelope-area calculations (Frost's `NotNanF32`/`NotNanF64`
     admit `±inf`, and `inf - inf` produces `NaN`).
  2. Arbitrary user `RTreeObject` or `PointDistance` implementations could use
     interior mutability to drift envelopes after bulk load, or return `NaN`
     distances during nearest-neighbor queries.
- `[verified]` Exposing `Adapter<rstar::RTree<T>>` or a borrowed `as_rtree(&self)`
  accessor would either allow unchecked mutation or leak `0.14` backend types
  into Frost's public surface (`ADR-0033` Rule `A4`).

## Decision

1. **Off-by-default feature wiring (`crates/frost-adapters` and `frost-collections`):**
   - Pin `rstar = { version = "=0.14.0", default-features = false }` in root
     `[workspace.dependencies]`, optional in `crates/frost-adapters/Cargo.toml`
     behind `rstar-0_14 = ["alloc", "dep:rstar"]` (Tier A pending embedded
     verification), forwarded by `frost-collections` as
     `rstar-0_14 = ["alloc", "dep:frost-adapters", "frost-adapters/rstar-0_14"]`.
   - Exclude `rstar-0_14` from bare `no_std`, `domain`, `alloc`, `default`,
     `advanced`, and `frameworks` (`ADR-0033` Rule `A9`).
   - Add no `frost-domain` dependency to `frost-adapters`; coordinate validation
     stays local to `crates/frost-adapters/src/spatial.rs`.
2. **Owned immutable validated geometry and library-controlled distance boundary:**
   - Expose a dedicated frozen wrapper (`FrozenSpatialIndex` / `FrozenRTree`
     over owned immutable validated geometry types with private `rstar::RTree`
     storage) — never `Adapter<rstar::RTree<T>>` and **no borrowed `as_rtree()`
     escape**.
   - Validate every coordinate and envelope at bulk load (`try_bulk_load`) and
     on every query (`try_locate_in_envelope`, `try_nearest_neighbor`),
     rejecting `NaN`, `±inf`, and magnitudes exceeding the dimension-dependent
     overflow ceiling that keeps both squared distances and envelope areas
     finite (`|c| <= sqrt(MAX / (4 * D))` and finite `(2 * |c|)^D`), returning
     `Rejected<Vec<T>, SpatialError>` with zero clones and zero extra drops on
     build failure.
   - Control geometry envelopes and squared-distance arithmetic inside the
     library rather than trusting arbitrary user `RTreeObject`/`PointDistance`
     implementations, blocking interior-mutability envelope drift and `NaN`
     distance panics.
   - Structure the internal `FiniteCoords` trait using public-in-private
     sealing so Rust emits zero `private_bounds` warnings while adding zero
     traits to the `22`-trait `frost-core` seal inventory.
   - Document that nearest-neighbor distance ties have no stability/order
     guarantee.
   - Withhold `SnapshotValue` from arbitrary untrusted user geometries until
     payload immutability is proven (`T: SnapshotValue` required on any
     admitted payload wrapper). Keep `RealF32`/`RealF64` withheld as ordered
     domains.
3. **Three-target embedded + host verification rule (`ADR-0033` Rule `A6`):**
   - Test a real compiled and linked consumer calling public spatial operations
     on `thumbv6m-none-eabi`, `thumbv7em-none-eabihf` (via `make embedded`),
     and host targets with zero `portable_atomic_unsafe_*` flags.
   - If `rstar`/`heapless`/`smallvec` fails to compile or link cleanly on
     `thumbv6m-none-eabi`, stage `rstar-0_14` to Tier B (`std`) and record the
     exact target outcome rather than shipping a broken embedded lane.

- **Scope:** `crates/frost-adapters/src/spatial.rs`, `frost-collections`
  re-exports, and `verification/backend-features.json` in Wave W3.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]` in
  `frost-adapters`), additive features (`CR-DEP-1`), `ADR-0033` Rules `A1`–`A10`,
  and zero bleed into default profiles.
- **Supersession:** Resolves the `rstar-0_14` spatial deferral in
  `04-exotic-structures.md` under `ADR-0033`.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Expose `Adapter<rstar::RTree<T>>` with `as_rtree()` | Wrap `rstar::RTree` transparently like `hashbrown` or `indexmap` | Leaks mutable/backend `0.14` surface and permits bypassing NaN/infinity/magnitude validation |
| Accept arbitrary `T: rstar::RTreeObject + PointDistance` | Delegate envelopes and distances directly to caller trait impls | Allows interior-mutability envelope drift after freeze and `NaN` distance returns or panics during queries |
| Add `rstar-0_14` to `advanced` or `alloc` | Enable spatial indexing automatically in aggregate features | Pulls `rstar`, `heapless`, `num-traits`, `ordered-float`, and `smallvec` into unrelated consumers (`ADR-0033` Rule `A9`) |

## Consequences and verification

- **Consequences:** Provides safe, validated frozen R-tree spatial queries for
  opt-in callers without polluting core domain floats, default dependency
  graphs, or public backend boundaries.
- **Co-updates required in Wave W3:** `openspec/changes/add-spatial-rstar-adapter/`
  (planned), `Cargo.toml`, `crates/frost-adapters/{Cargo.toml,README.md,CHANGELOG.md}`,
  `verification/backend-features.json`, `Makefile` (`feature-forwarding`,
  `feature-isolation`, `embedded`, `make deny`), `CRATES.md`, `CHANGELOG.md`,
  normal bench (`spatial_adapter.rs` vs direct `rstar` and `Vec` scan), and
  `verification/metadata/` catalogs.
- **Verification gates:** `make deny`, `make check`, `make feature-forwarding`,
  `make feature-isolation`, `make embedded` (3-way check), parameterized
  contract tests (including `NaN`, `±inf`, extreme bounds, `!Clone` `Rejected`
  recovery), `make catalog`, `make catalog-inventory`, and per-file
  `>= 90.5/90.5/85.5` coverage.
