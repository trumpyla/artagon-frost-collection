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

## Frozen filters and checked prefilters

`FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`, `FrozenXor16`, and
`FrozenBlockedBloom` expose `MayContain`. Each successful build guarantees
zero false negatives for its input keys. Fuse and Xor use deterministic
bounded retries through `FilterPolicy`. Blocked Bloom uses
`BlockedBloomConfig` for a bits-per-key budget or a target false-positive
bound.

`Prefiltered<F, C>` validates that the filter covers every key in a frozen
exact store. Its reads skip the store on a filter negative and verify any
positive in the exact store. This preserves borrowed and batched lookup
semantics when the paired filter keeps covering the stored keys and probe
equivalence matches the backing store. `inner()` is available for queries
outside that contract. [Filter and prefilter laws](../../docs/design/algebra/exotic.md#6-phase-e6-static-functions-and-filters)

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

## Verification

`T-FORMAL_MODELS-078` through `080` exercise no false negatives, false
positives as a counterexample to exact membership, and parity with an exact
store. The Phase E6 verification scope includes `benches/exotic_filters.rs`,
`fuzz/`, and `verification/kani/`.

## Repository documents

- [ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md):
  Exotic structure activation and dependency rules
- [CRATES.md](../../CRATES.md): Workspace crate layout and safety boundaries
- [decisions.md](../../docs/design/decisions.md): Recorded architecture
  decisions, including the `T61` activation row
