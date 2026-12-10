---
id: FROST-DOC-ADR-0024
kind: adr
status: active
owner_crate: frost-integer
superseded_by: null
updated: 2026-12-09
---

# ADR-0024: `PersistentIntSet` admission and feature boundary

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#persistentintset-admission-and-feature-boundary-2026-12-09).

Authorizes a Wave W2 prototype and admission benchmark for
`PersistentIntSet<K>` inside `crates/frost-integer` using native hoisted
`Shared` pointers and a separate `PersistentIntSetError`, and gates public
facade export behind additive feature `persistent-int-set` solely upon positive
measured workload evidence against flat `Chunked` rebuild and `BTreeSet`
clone-plus-insert controls. Workspace layout follows
[CRATES.md](../../../CRATES.md) and
[ADR-0022](0022-borrowed-views-and-frost-6am-workspace-placement.md).

## Context

- `[verified]` [persistent-integer-storage.md](../proposals/persistent-integer-storage.md)
  distinguishes the implemented flat shared-chunk `Chunked` backend in
  `FrozenIntSet` from a proposed tree-directory `PersistentIntSet<K>` family
  for sub-linear structural-sharing updates across retained historical versions.
- `[verified]` That proposal requires a private prototype and comparative
  benchmark proving that retained-version update savings cover conversion,
  directory indirection, and release overhead before public export.
- `[verified]` `crates/frost-integer` already implements `pub(crate)`
  `chunked::Container::{Array, Bitmap, Full}` and target-selected `Shared`
  (`Arc` when `target_has_atomic = "ptr"`, `Rc` otherwise). External
  `rpds`/`archery` crates unconditionally import `alloc::sync::Arc` and cannot
  serve `thumbv6m-none-eabi`.
- `[verified]` Under `CR-DEP-1`, enabling a new feature must not add variants
  to `IntSetError` or add a `Run` variant to `chunked::Container`.

## Decision

1. **Prototype-first admission gate:**
   - Implement `PersistentIntSet<K>` in `crates/frost-integer/src/integer/persistent/`
     (after Seam Commit `S0` hoists `crate::shared::Shared` and
     `crate::layout`) together with an admission benchmark
     (`persistent_int_sets.rs`) comparing single-key derivation, bulk algebra,
     and retained-version memory against `FrozenIntSet` (`Chunked` rebuild) and
     `BTreeSet` clone-plus-insert.
   - Public facade re-export in `frost-collections` is enabled **only** if the
     measured admission benchmark demonstrates clear workload benefit; if
     negative, the family remains unexported and this record is amended to close
     export cleanly.
2. **Additive feature boundary (`CR-DEP-1`, `CR-FEAT-4`):**
   - `crates/frost-integer/Cargo.toml` defines
     `persistent-int-set = ["roaring-0_12"]` (sharing private integer storage
     under `any(feature = "int-set", feature = "persistent-int-set")` without
     implicitly activating `int-set` public exports).
   - `crates/frost-collections/Cargo.toml` defines
     `persistent-int-set = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-integer", "frost-integer/persistent-int-set"]`
     upon export admission. The feature never enters `default`, `alloc`, or
     `advanced`.
   - `FrozenIntSet::try_to_persistent` lives in `persistent/convert.rs` gated on
     `all(feature = "int-set", feature = "persistent-int-set")`.
3. **Separate error type and container invariants:**
   - Introduce `#[non_exhaustive] pub enum PersistentIntSetError` (`Set(IntSetError)`,
     `ChunkLimit`, `PayloadLimit`) so `IntSetError` never changes across feature
     sets.
   - Reuse existing `chunked::Container::{Array, Bitmap, Full}` unchanged (never
     add a `#[cfg]`-gated `Run` variant).
   - Use native `crate::shared::Shared` (`Arc`/`Rc` selected by
     `target_has_atomic = "ptr"`), never `archery` or `rpds`.
   - Enforce transactional derivation (failed limits leave prior versions
     unchanged), downward-only ownership, componentwise-minimum limit
     inheritance for union/intersection/XOR and left-side limits for difference,
     and logical-content-only `Eq`/`Ord`/`Hash`.
   - Implement `Clone` (`O(1)`), `Default`, `Debug`, `PartialEq`, `Eq`, `Hash`,
     `Ord`, `ElementType`, `SetContains<K>`, `ValueElements`, `Cardinality`, and
     `SnapshotValue` (via existing `frost_core::__private::sealed::SnapshotValue`).
     Withhold `Elements`, `Len`, `FromIterator`, mutable `insert`, and
     serialization in v1.

- **Scope:** `crates/frost-integer` (`persistent-int-set`) and conditional
  `frost-collections` facade export in Wave W2.
- **Safety and semantics:** Zero `unsafe` (`#![forbid(unsafe_code)]`), zero new
  seals, `thumbv6m-none-eabi` safe via hoisted `Shared`, additive features
  (`CR-DEP-1`).
- **Supersession:** Operationalizes the admission gate in
  [persistent-integer-storage.md](../proposals/persistent-integer-storage.md)
  without altering any existing `FrozenIntSet` contract.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Back `PersistentIntSet` with `rpds` / `archery` | Delegate persistent tree nodes to external `rpds` | `archery` unconditionally imports `alloc::sync::Arc`, breaking `thumbv6m-none-eabi` (`ADR-0033`), and cannot share `chunked::Container` |
| Extend `IntSetError` with persistent variants | Add `ChunkLimit`/`PayloadLimit` to `IntSetError` | Either mutates `IntSetError` under `#[cfg]` (`CR-DEP-1` violation) or leaks persistent-only error variants to non-persistent callers |
| Export unconditionally without benchmark evidence | Expose public API before measuring retained-version costs | Violates the explicit admission criterion in [persistent-integer-storage.md](../proposals/persistent-integer-storage.md) |

## Consequences and verification

- **Consequences:** Prevents unvalidated persistent-tree API surface from
  entering the facade unless real retained-version workloads benefit, while
  preserving clean `thumbv6m` and `CR-DEP-1` isolation if admitted.
- **Co-updates required on admission:** `openspec/changes/persistent-int-set-admission/`
  (planned), `Makefile` (`feature-isolation`, `feature-forwarding`, `embedded`
  lanes for `persistent-int-set`), `CRATES.md`, `CHANGELOG.md`, rustdoc,
  `persistent_int_sets.rs` benchmark, and `verification/metadata/` catalogs.
- **Verification gates:** Admission benchmark comparison, `make check`,
  `make feature-forwarding`, `make feature-isolation`, `make embedded`
  (`thumbv6m-none-eabi` and `thumbv7em-none-eabihf`), `make catalog`,
  `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5` coverage.
