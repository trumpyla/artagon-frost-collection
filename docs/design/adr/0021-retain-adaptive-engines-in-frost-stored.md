---
id: FROST-DOC-ADR-0021
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# ADR-0021: Retain adaptive engines in `frost-stored`

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#retain-adaptive-engines-in-frost-stored-2026-12-09).

Retains all adaptive engines (`InlineVec`, `InlineFrozenVec`,
`AdaptiveOrderedMap`, `AdaptiveHashMap`, and `AdaptiveFrozenHashMap`) inside
`crates/frost-stored` (`frost-adp = KEEP`), resolving the open placement
question in [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)
row `(d)` without splitting out a separate `frost-adaptive` crate. Workspace
layout, dependency tiers, and verification rules follow
[CRATES.md](../../../CRATES.md).

## Context

- `[verified]` Under `Layout F1a`
  ([ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)),
  all runtime `unsafe` code is already isolated in Tier 0
  `crates/frost-buf/src/buf.rs` (`CR-BOUND-3`). `crates/frost-stored` already
  enforces `#![forbid(unsafe_code)]`, so splitting adaptive engines out of
  `frost-stored` yields zero reduction in the workspace `unsafe` surface.
- `[verified]` The adaptive module tree under
  `crates/frost-stored/src/adaptive/` consists of `9` Rust files totaling
  `2,907` physical lines (comments and blank lines included):
  - `adaptive/mod.rs`: `37` lines.
  - `adaptive/hash_map/{mod,frozen,mutable}.rs`: `18 + 482 + 637 = 1,137` lines.
  - `adaptive/ordered_map/{mod,mutable}.rs`: `18 + 871 = 889` lines.
  - `adaptive/seq/{mod,frozen,mutable}.rs`: `12 + 235 + 597 = 844` lines.
- `[verified]` Those nine files declare `19` distinct public types and `0`
  public trait declarations: `10` top-level exports (`Inline`, `InlineVec`,
  `InlineFrozenVec`, `AdaptiveOrdered`, `AdaptiveOrderedMap`, `OrderedRepr`,
  `AdaptiveHash`, `AdaptiveHashMap`, `AdaptiveFrozenHashMap`, `HashRepr`) and
  `9` module-qualified iterators (`seq::IntoIter`,
  `hash_map::{Iter, IterMut, IntoIter}`,
  `ordered_map::{Iter, IterMut, IntoIter, Range, RangeMut}`). Profile markers
  `AdaptiveOrderedProfile` and `AdaptiveHashProfile` live alongside the other
  stored markers in `crates/frost-stored/src/profile.rs`.
- `[verified]` Adaptive and ordinary stored engines have tight bidirectional
  coupling inside `frost-stored`:
  - `InlineVec` and `InlineFrozenVec` compact to `FrozenVec` and use
    `frost_buf::InlineBuf` and `InlineIntoIter`.
  - `AdaptiveOrderedMap` compacts to `FrozenOrderedMap` (whose canonical thaw
    partner is `Stored`) and shares private ordered range helpers
    (`OrderedBounds`, `by_bounds`, `range_indices`).
  - `Compact` and blanket `CompactExt` (`FreezeWith<Compact>`) are local to
    `frost-stored`, together with strict `serde` decoding and `borsh`,
    `schemars`, `arbitrary`, and `rayon` framework adapters.
- `[verified]` Bare `no_std`, `domain`, and isolated specialized facade builds
  (`int-set`, `succinct`, `interval`, `lpm`, `prefix`, `mphf`, `filter`) already
  exclude both `frost-stored` and `frost-buf`.

## Decision

Adopt the placement recorded in
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md) row `(d)`
as the continuing `Layout F1a` decision: keep adaptive engines in
`crates/frost-stored` and do not create a `frost-adaptive` package.

- **Scope:** `crates/frost-stored` retains ownership of inline sequence,
  adaptive ordered map, and adaptive hash map engines, their local profile
  markers, cross-family `Compact`/`CompactExt` plans, and framework
  implementations. Buffer storage remains in Tier 0 `crates/frost-buf`.
  No production Rust type, feature gate, threshold, or freeze/thaw partner
  changes.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`unsafe` remains exclusively
  inside `crates/frost-buf/src/buf.rs`), additive features (`CR-DEP-1`), closed
  representation sets (`OrderedRepr`, `HashRepr`, `Inline`), strict ordered
  deserialization, and `std` gating on `AdaptiveHashMap`/`AdaptiveFrozenHashMap`.
- **Supersession:** Resolves the open split question (`frost-adp`) noted in
  [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md) row
  `(d)` and [CRATES.md](../../../CRATES.md). All other rows of `ADR-0015` remain
  active unchanged.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Split into Tier 2 `crates/frost-adaptive` | Relocate `src/adaptive/` into a new Tier 2 crate | Creates a dependency cycle unless cross-family `FreezeWith`, `CompactExt`, strict `serde`/framework adapters, and private ordered helpers are redesigned across crate boundaries; adds manifest, catalog, coverage, and embedded-matrix maintenance with zero reduction in `unsafe` surface and no measured build-time gain |
| Feature-gate adaptive modules inside `frost-stored` | Hide adaptive engines behind a new opt-in Cargo feature off in `alloc`/`std` | Breaks existing `frost::adaptive` and `frost::prelude` availability for `alloc`/`std` consumers without solving any verified dependency isolation defect |

## Consequences and verification

- **Consequences:** Preserves stable per-crate coverage denominators and
  existing `verification/metadata/` catalog IDs while Wave W1 closes API
  obligation curation (`frost-wou.6`) and coverage targets (`frost-wou.9`).
  Future policy-builder extensions (`ADR-0034`) extend `AdaptiveOrdered`,
  `AdaptiveHash`, and `Inline<N>` cleanly in place inside `frost-stored`.
- **Reconsideration bar:** A future extraction proposal requires a new ADR
  naming concrete trait and seal owners, resolving private helper visibility
  without cycles, supplying comparable clean and incremental build measurements,
  and passing `make check`, `make feature-forwarding`, `make feature-isolation`,
  and `make embedded`.
- **Co-updates required:** Index this record in [decisions.md](../decisions.md)
  and [docs/README.md](../../README.md) now; update the `frost-adp` open-decision
  note in [CRATES.md](../../../CRATES.md) during Wave W1 documentation
  integration, and preserve all existing catalog IDs per
  [documentation rules](../../maintainers/documentation-rules.md).
- **Verification gates:** `make doc-links`, `make doc-check`,
  `openspec validate --all --strict --json`, and `make check`. Tested commit
  SHAs are recorded in `frost-receipt/v1` JSON receipts rather than pinned in
  prose.
