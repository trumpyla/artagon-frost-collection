# frost-filter

`frost-filter` is an internal Tier 2 `#![no_std]` + `alloc` crate activated under
[ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
(`Layout F1a`, Phase `E6`, task `T61`) for frozen approximate membership
filters.

The package enforces `#![forbid(unsafe_code)]`, inherits `publish = false` from
the workspace (`publish.workspace = true`), excludes `verification/**` and
`fuzz/**` from packaging, and depends only on `frost-core` (with `alloc`) as its
sole normal workspace dependency with zero external dependencies.

This package is internal: depend on
[`frost-collections`](../frost-collections/README.md) with feature `filter`
rather than on `frost-filter` directly.

## Phased delivery

- **Wave `E6.1` (`T61`):** Package scaffold, manifest and feature forwarding,
  and the baseline verification catalog. The scaffold has no public items.
- **Wave `E6.2` (`T63`):** `FrozenBinaryFuse8/16`, `FrozenXor8/16` and
  `FrozenBlockedBloom`, built under a deterministic bounded-retry
  `FilterPolicy` with zero false negatives. They implement only
  `frost_core::read::MayContain`.
- **Wave `E6.3` (`T64`):** Non-mutating `Prefiltered<F, C>`, which answers exact
  queries with the same results as its frozen exact container `C`.

## Semantic firewall and security notice

A filter is not a set (`[FILTER-NON-SET]`): bounds on `SetContains`,
`BatchContains`, `SetGet`, `ValueRef`, `FrozenSetEngine` or `FrozenMapEngine`
fail with `E0277`. The false-positive bound is model-based and assumes queries
independent of the filter seed. Use a secret seed per deployment for untrusted
input, and never authorize on a "maybe present" answer alone: verify it against
an exact store, for example through `Prefiltered<F, C>`.

## Features

| Feature | Adds |
| --- | --- |
| `default` (`std`) | Forwards `std` to `frost-core` |
| `alloc` | Fixed-tier marker; this crate always allocates |
| `std` | Forwards `frost-core/std` |
| `serde-1` | Forwards `frost-core/serde-1` |
| `rayon-1` | Forwards `frost-core/rayon-1` |
| `arbitrary-1` | Forwards `frost-core/arbitrary-1` |
| `borsh-1` | Forwards `frost-core/borsh-1` |
| `schemars-1` | Forwards `frost-core/schemars-1` |

## Repository documents

- [ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md):
  Exotic structure activation and dependency rules
- [CRATES.md](../../CRATES.md): Workspace crate layout and safety boundaries
- [decisions.md](../../docs/design/decisions.md): Recorded architecture
  decisions, including the `T61` activation row
