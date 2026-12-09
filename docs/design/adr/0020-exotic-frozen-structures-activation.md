---
id: FROST-DOC-ADR-0020
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# ADR-0020: Exotic frozen structures activation for Phase E5 and E6 reservation

Decision date: 2026-12-08. Indexed in
[decisions.md](../decisions.md#exotic-frozen-structures-activation-for-phase-e5-and-e6-reservation-2026-12-08).

Authorizes Phase `E5` (`T51`–`T56`, `E5-DOCS`) activation of Tier 2 packages
`crates/frost-trie` and `crates/frost-mphf` plus granular features
`frost-integer/succinct` and `frost-interval/lpm`, and reserves
`crates/frost-filter` strictly for Phase `E6` (`T61`). Workspace layout,
dependency tiers, and verification rules follow [CRATES.md](../../../CRATES.md)
and [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Context

- `[verified]` [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)
  establishes `Layout F1a` with nine active `E0`–`E4` library crates plus
  dev-only `frost-test-support`, and forbids placeholder crates: no package
  directory is created until its phase activation ADR lands.
- `[verified]` Phases `E0`–`E4` cleared all 25 single-revision local `G0`–`G7`
  verification gates in
  [`E4/d5b1d3d.json`](../../../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E4/d5b1d3d.json)
  (with non-host and CI-only lanes recorded honestly in `pending_ci`), and
  `CR-BOUND-3` confines all `unsafe` code to `crates/frost-buf/src/buf.rs`.
- `[verified]` The exotic target architecture in
  [04-exotic-structures.md](../../../openspec/changes/unify-profiles-domains-intervals/design/04-exotic-structures.md)
  and
  [05-verification-and-gates.md](../../../openspec/changes/unify-profiles-domains-intervals/design/05-verification-and-gates.md)
  requires explicit activation decisions before `T51` creates new workspace
  packages or granular features: crate publishing inheritance (`D5-2`),
  `EliasFano` key bounds (`D5-3`), `LpmPolicy::fast_ipv4()` deferral (`D5-4`),
  preservation of the `22`-trait `frost-core` seal inventory (`D5-5`), and
  optional `ipnet`/`cidr` interop versions (`D5-7`).

## Decision

### 1. Phased crate and feature activation

1. **Phase `E5` (`T51`) activation:** Create Tier 2 packages
   `crates/frost-trie` (prefix tries and `Prefix` profile) and
   `crates/frost-mphf` (runtime exact `Mphf` profile, with keyless
   `FrozenStaticFunc` added in Phase `E6` `T62`). Add granular features
   `succinct` to `frost-integer` (zero `roaring` dependency) and `lpm` to
   `frost-interval` (zero required external dependencies; optional
   `frost-interval` -> `frost-integer` bridge remains gated on
   `all(feature = "interval", feature = "int-set")`).
2. **Phase `E6` (`T61`) activation (activated 2026-12-08):** `crates/frost-filter`
   was reserved strictly for Phase `E6` (`T61`), with no placeholder directory
   created during Phase `E5`. Following Phase `E5`'s single-revision local
   `G8-e5-full` receipt in
   [`E5/a1264f6.json`](../../../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E5/a1264f6.json),
   the dated `2026-12-08` `T61` activation row in
   [decisions.md](../decisions.md#phase-e6-t61-frost-filter-activation-2026-12-08)
   authorizes scaffolding `crates/frost-filter` (`#![no_std]+alloc`,
   `#![forbid(unsafe_code)]`, `publish.workspace = true`, `frost-core` sole
   normal dep, isolated `filter` facade feature pulling only
   `frost-collections + frost-core + frost-filter`), adding `MayContain` and
   `StaticFunction` to `frost-core::read` (preserving the `22`-trait seal
   inventory), registering `CR-META-7` tags `filter`/`static-func` and area
   `filter`, and landing `FrozenStaticFunc` in `T62` as a rollback-isolated
   module inside `crates/frost-mphf`.

### 2. Binding crate boundaries and dependency rules

Every exotic library package (`frost-trie`, `frost-mphf`, and reserved
`frost-filter`) obeys all of the following invariants:

- **Compilation and safety (`CR-BOUND-3`):** `#![no_std]` with
  `extern crate alloc;` and `#![forbid(unsafe_code)]`. All `unsafe` code
  remains confined exclusively to `crates/frost-buf/src/buf.rs`.
- **Publishing and packaging (`D5-2`, `CR-DEP-5`):** Set
  `publish.workspace = true` (inheriting `false` from the root workspace) and
  `exclude = ["verification/**", "fuzz/**"]`.
- **Dependency isolation (`CR-BOUND-1`, `CR-DEP-1`):** `frost-core` is the sole
  normal workspace dependency (`frost-core = { workspace = true, features = ["alloc"] }`),
  with `0` required external dependencies, `0` `frost-domain` dependency, `0`
  `frost-buf` dependency, and `0` sibling Tier 2 edges. Features remain
  strictly additive (`CR-FEAT-4`), and activating an exotic facade feature
  (`prefix`, `mphf`, `succinct`, `lpm`) never pulls `frost-stored`, `frost-buf`,
  or unrelated engines.

### 3. Frozen Phase `E5` API and interop decisions

- **`EliasFano` and `FrozenRankSelectBitSet` (`D5-3`):** `EliasFano` profiles
  bind keys with `K: WordCodec<Word: MachineWord> + Copy`. `Storage<W>` in
  `frost-integer` remains strictly at its four variants (`Sorted`, `Dense`,
  `Roaring`, `Chunked`), and `frost-integer/succinct` pulls zero `roaring`
  code. Standalone `FrozenRankSelectBitSet` enforces `universe_len <= u32::MAX`
  (returning `Err(CapacityExceeded)` above) with constant-probe `<= 9` rank and
  `<= 20` select bounds.
- **`LpmPolicy::fast_ipv4()` deferral (`D5-4`):** Stride-table acceleration for
  IPv4 LPM is deferred as `[spike-required]`. Phase `E5` `T55` ships canonical
  flat DFS-preorder compressed Patricia `FrozenLpmMap` and `FrozenLpmSet`.
- **Seal inventory (`D5-5`):** The `22`-trait `frost-core` workspace-convention
  seal inventory established by [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)
  is preserved unchanged with no unapproved seal additions. Phase `E5` `T51`
  adds only the four public read traits (`PrefixCount`, `PrefixLookup`,
  `PrefixMapLookup`, `RankSelect`) to `frost-core::read`.
- **Optional `T55` CIDR interop (`D5-7`):** Optional off-by-default facade and
  `frost-interval` features `ipnet-2` (`ipnet = "2.12.3"`, `#![no_std]`, `0`
  unsafe) and `cidr-0_3` (`cidr = "0.3.2"` with `cidr/no_unsafe`, `#![no_std]`,
  `0` unsafe) provide explicit `TryFrom`/masked conversions without entering
  default or isolated `lpm` dependency graphs.

### 4. Hard exclusions, catalog vocabulary (`CR-META-7`), and rollback order

- **Hard-excluded crates:** `pthash` (GPL), `qp-trie` and `clubcard` (MPL-2.0),
  `rart` (MSRV 1.100), `sbbf-rs-safe` and `sbbf-rs`, direct `bitvec`, and
  `iptrie` (excluded from library dependencies; isolated benchmark reference
  only). `make feature-isolation` continues to reject hard-excluded crates in
  production dependency graphs.
- **`CR-META-7` first-use vocabulary schedule:**
  - `T51` registers tags `prefix`, `mphf`, `succinct`, and `lpm` (expanding the
    controlled vocabulary from `36` to `40` tags) and areas `trie` and `mphf`,
    co-updating `verification/catalog/src/main.rs`,
    `verification/catalog/README.md`, and `CRATES.md` §6 in the same change.
  - `T61` registers tags `filter` and `static-func` and area `filter` under the
    same three-file `CR-META-7` rule.
- **Strict reverse-dependency rollback order:** Phases `E5` and `E6` stay
  strictly additive over `E0`–`E4` and roll back in reverse dependency order:
  `(T65 + E6-DOCS + T64) -> {T63, T62} -> T61 -> (T56 + E5-DOCS) -> {T55, T54, T53, T52} -> T51`.

- **Scope:** Workspace topology (`crates/frost-trie`, `crates/frost-mphf`,
  `crates/frost-integer/succinct`, `crates/frost-interval/lpm`, `frost-core::read`,
  `frost-collections` facade forwarding, `Makefile`, `CRATES.md`, verification
  catalogs, and rule mirrors). No `E0`–`E4` concrete representation, hasher, or
  freeze/thaw partner changes.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`unsafe` stays exclusively
  in `crates/frost-buf/src/buf.rs`), additive features (`CR-DEP-1`), and
  preservation of all `E0`–`E4` semantic laws and existing catalog IDs.
- **Supersession:** Activates the Phase `E5` packages and features proposed in
  [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md) and
  supersedes no earlier ADR.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Fold `Prefix` and `Mphf` into `frost-stored` | Place prefix tries and MPHF engines inside `frost-stored` behind features | Couples zero-`frost-buf` frozen-only exotic engines to `frost-stored` and `frost-buf`, violating `Layout F1a` Tier 2 isolation (`CR-BOUND-1`) |
| Create `crates/frost-filter` in `T51` | Scaffold all three exotic crates together in Phase `E5` | Creates an unused placeholder crate during `E5`, violating the no-placeholder-crate rule in [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md) and `AGENTS.md` |
| Add `EliasFano` as a fifth `Storage<W>` variant | Extend `frost-integer`'s `Storage<W>` enum with `EliasFano` | Breaks the fixed 4-variant `Storage<W>` invariant, couples `succinct` to `roaring`, and inflates `FrozenIntSet` code paths (`CR-DEP-1`) |

## Consequences and verification

- **Co-updates required in `T51` and `E5-DOCS`:** `CRATES.md` §6 and active
  package lists, `verification/catalog/{src/main.rs,README.md}`,
  `docs/maintainers/{agent-rules,repository-rules,agent-clis}.md` plus all
  synchronized rule mirrors, `Makefile` (`feature-forwarding`,
  `feature-isolation`, `embedded`), per-package `README.md`/`CHANGELOG.md`,
  rustdoc, and `verification/metadata/` catalogs (preserving all existing IDs).
- **Verification gates:** `make check`, `make dep-isolation`
  (`make feature-forwarding`, `make feature-isolation`,
  `make isolated-harnesses`), `make catalog`, `make catalog-inventory`,
  `make zero-alloc`, `make bench-footprint`, `make compile-fail-check`,
  `make docs`, `make doc-links`, `make doc-check`, `make receipt-check`, and
  Bash 5 / Bash 3.2 `make shell-check`. CI-only and `[spike-required]` gates
  (`make embedded`, `make doctest-codes`, `make miri`, `make kani`,
  `make mutants`, `make fuzz-smoke`, and `LpmPolicy::fast_ipv4()` stride-table
  evaluation) are recorded in `frost-receipt/v1` receipts rather than pinned as
  mutable SHAs in prose.
