---
id: FROST-DOC-ADR-0032
kind: adr
status: active
owner_crate: frost-interval
superseded_by: null
updated: 2026-12-09
---

# ADR-0032: `LpmPolicy::fast_ipv4()` stride-table acceleration

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#lpmpolicy-fast_ipv4-stride-table-acceleration-2026-12-09).

Closes [ADR-0020](0020-exotic-frozen-structures-activation.md) `D5-4` by
authorizing spike-gated leaf-pushed `16-8-8` IPv4 stride-table acceleration
over the unchanged Patricia node array in `crates/frost-interval`, gated behind
the opt-in additive feature `lpm-fast-ipv4`, with fixed `BitPrefix::Accel`
layout across all feature sets (`CR-DEP-1`), explicit `ResumeRoot` fallback,
strict `LpmPolicy::require` refusal, and mandatory two-host performance gates.
Workspace layout follows [CRATES.md](../../../CRATES.md),
[ADR-0008](0008-api-compatibility-not-a-constraint.md), and
[ADR-0034](0034-additive-features-and-adaptive-policy-builders.md).

## Context

- `[verified]` [ADR-0020](0020-exotic-frozen-structures-activation.md) `D5-4`
  deferred `LpmPolicy::fast_ipv4()` as `[spike-required]`, shipping canonical
  compressed DFS-preorder Patricia `FrozenLpmMap<P, T>` and `FrozenLpmSet<P>`
  in `crates/frost-interval/src/lpm/` with `LpmPolicy::compact()`.
- `[verified]` Live source (`crates/frost-interval/src/lpm/{table,bridge}.rs`)
  uses `Node<P> { prefix, end, parent, value }` with `u32` links and a
  recursive `visit` in `bridge.rs` (superseding earlier research prose that
  sketched `{ left, right }` nodes and an iterative `[Frame; 129]` sweep).
- `[verified]` Currently `FrozenLpmSet::try_from_prefixes` accepts no
  `LpmPolicy`, `heap_bytes()` counts only Patricia node and payload arrays, and
  `exotic_lpm.rs` lacks a `std_hash_by_len` control.
- `[verified]` Under `CR-DEP-1`, enabling an additive feature (`lpm-fast-ipv4`)
  must never change the struct layout, size, or representation of
  `FrozenLpmMap<P, T>` or `FrozenLpmSet<P>`.

## Decision

1. **Additive opt-in feature with fixed representation layout (`CR-DEP-1`, `ADR-0008`):**
   - Add additive feature `lpm-fast-ipv4 = ["lpm"]` in
     `crates/frost-interval/Cargo.toml` and forward it in `frost-collections`
     as `lpm-fast-ipv4 = ["lpm", "frost-interval/lpm-fast-ipv4"]` (off by
     default, never in `default`, `alloc`, `advanced`, or plain `lpm`).
   - Give sealed `BitPrefix` an associated `type Accel` whose layout is fixed
     across all Cargo feature combinations: a zero-sized type (`()`) for
     non-IPv4 prefixes (`Ipv6Net`, `BitNet<W>`) and an immutable optional stride
     slot (`Option<Box<Stride16_8_8>>` or equivalent fixed handle) for
     `Ipv4Net`, so enabling `lpm-fast-ipv4` never alters struct size or layout
     (`CR-DEP-1`).
   - Under [ADR-0008](0008-api-compatibility-not-a-constraint.md), record the
     `P: BitPrefix` struct bound adjustment on `FrozenLpmMap<P, T>` /
     `FrozenLpmSet<P>` (preserving `Default`, `Clone`, `Debug`, and
     `SnapshotValue`) alongside Wave W3 `CHANGELOG.md`, rustdoc, and catalog
     co-updates.
2. **Leaf-pushed `16-8-8` stride index and `ResumeRoot` fallback (zero `unsafe`):**
   - Build a private `16-8-8` stride index (`root: Box<[u32]>` of `65,536`
     entries = `256 KiB`, plus on-demand `256`-entry `1 KiB` child blocks) over
     the unchanged Patricia node array by factoring a private
     `for_each_owner_run` helper out of the owner-run traversal in
     `crates/frost-interval/src/lpm/bridge.rs` (un-gated from `interval`).
   - Encode each `u32` entry with 2-bit tags (`Leaf` rule node or empty,
     `Child` block index, `Resume` Patricia node index, plus explicit
     **`ResumeRoot`** fallback when budget or `2^30` node-index limits prevent
     expanding a slot). All slice accesses stay bounds-checked (`#![forbid(unsafe_code)]`).
   - Enforce a target-aware byte budget capped at
     `min(64 MiB, 256 KiB + 2 * compact_heap_bytes)` (with fallible
     `Vec::try_reserve_exact`), degrading unexpanded slots cleanly via
     `Resume`/`ResumeRoot` or full compact fallback without failing allocation.
   - Include stride-table heap bytes in `FrozenLpmMap::heap_bytes()` and
     `FrozenLpmSet::heap_bytes()`, and add
     `FrozenLpmSet::try_from_prefixes_with_policy`.
   - Maintain 100% semantic parity with `compact()` across `longest_match`,
     `contains_addr`, `all_matches`, `BatchLpm`, `exact_match`, `subnets`,
     `supernets`, `compile_to_interval_map`/`set`, `SetContains<P>`/`ValueRef<P>`,
     and the address-vs-prefix `E0277` firewall.
3. **Preference vs strict policy (`ADR-0034` integration):**
   - `LpmPolicy::compact()` remains `Default`.
   - `LpmPolicy::fast_ipv4()` is a preference that uses `Stride16_8_8` when
     eligible and within budget, reporting compact fallback transparently via
     `lookup_strategy()` and `LpmPlan` (`fell_back`).
   - `LpmPolicy::require(LpmStrategy::Stride16_8_8)` strictly returns
     `Err(Rejected { input, error })` with zero clones and zero extra drops when
     the stride strategy is unavailable, ineligible (non-IPv4), or over budget.
   - IPv6 acceleration remains separate via opt-in `prefix-trie-0_10` (`std`,
     [ADR-0033](0033-high-performance-external-crate-backends.md)).
4. **Mandatory two-host `[spike-required]` performance adoption gate:**
   - Adopt performance claims and promote `lpm-fast-ipv4` only after paired
     `aarch64` (macOS) and `x86_64` (Linux) spike measurements (including the
     `std_hash_by_len` control in `exotic_lpm.rs`) clear all five criteria:
     1. `100%` oracle parity across L1–L6 LPM contracts.
     2. `>= 2.0x` median `longest_match` speedup over `compact()` at
        `>= 16,384` IPv4 rules on both hosts.
     3. `<= 3%` median regression on `compact()` paths.
     4. `<= 3x` build-time ratio vs `compact()`.
     5. Verified `0`-allocation borrowed reads (`make zero-alloc`) and exact
        `heap_bytes()` accounting.

- **Scope:** `crates/frost-interval/src/lpm/`, `frost-collections`
  `lpm-fast-ipv4` forwarding, and `exotic_lpm.rs` in Wave W3 (post-M2 tree).
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `22`-trait seal inventory unchanged, and
  explicit `ADR-0008` record for `BitPrefix` struct-bound alignment.
- **Supersession:** Closes [ADR-0020](0020-exotic-frozen-structures-activation.md)
  `D5-4` upon Wave W3 spike verification and landing; notes the source-vs-research
  structure drift (`Node<P>` / recursive `visit`).

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| DIR-24-8 stride table | Fixed `2^24`-entry root table (`64 MiB` with `u32` entries) | `64 MiB` fixed memory exceeds the entire compact Patricia array below ~3.3M rules and cannot scale to small ACLs or embedded targets |
| Feature-gated struct field on `FrozenLpmMap` | Add `#[cfg(feature = "lpm-fast-ipv4")] stride: ...` directly | Changes `FrozenLpmMap` size and layout when a feature is toggled, violating `CR-DEP-1` |
| Always reject on stride budget exhaustion in `fast_ipv4()` | Make `fast_ipv4()` fail rather than fall back to compact | Breaks callers wanting best-effort acceleration; pairing preference `fast_ipv4()` with strict `LpmPolicy::require(LpmStrategy::Stride16_8_8)` serves both contracts cleanly |

## Consequences and verification

- **Consequences:** Unlocks 1–3 load IPv4 longest-prefix lookup without
  `unsafe`, without bloating non-IPv4 handles, and without compromising compact
  mode or `CR-DEP-1` feature additivity.
- **Co-updates required in Wave W3:** `openspec/changes/add-lpm-fast-ipv4/`
  (planned), `Makefile` (`feature-forwarding`, `feature-isolation`, `embedded`),
  `CRATES.md`, `CHANGELOG.md` (`ADR-0008` note), rustdoc, `exotic_lpm.rs`
  (`std_hash_by_len` control + stride rows), fuzz & Kani targets, and
  `verification/metadata/` catalogs.
- **Verification gates:** Two-host (`aarch64` + `x86_64`) spike clearing all
  five gates, `make check`, `make feature-forwarding`, `make feature-isolation`,
  `make embedded`, `make zero-alloc`, `make compile-fail-check`,
  `make catalog`, `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5`
  coverage.
