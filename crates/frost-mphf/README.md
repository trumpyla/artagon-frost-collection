# frost-mphf

`frost-mphf` is an internal Tier 2 `#![no_std]` + `alloc` crate activated under
[ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
(`Layout F1a`, Phase `E5`) providing runtime-constructed minimal perfect hash
functions and exact frozen collections.

The package enforces `#![forbid(unsafe_code)]`, inherits `publish = false` from
the workspace (`publish.workspace = true`), excludes `verification/**` and
`fuzz/**` from packaging, and depends only on `frost-core` (with `alloc`) as its
sole normal workspace dependency with zero external dependencies.

This package is internal: depend on
[`frost-collections`](../frost-collections/README.md) rather than on
`frost-mphf` directly.

## Implemented (`T51`, `T54`)

- **`MphfIndex`:** Pure-`core` two-level skewed pilot-seed minimal perfect
  hash index (`SipHash-1-3-128`, `u8` pilots with sorted `u32` overflow and
  excess-slot remapping) meeting the normative index space bounds
  (`<= 3.8 bits/key` at `n = 100_000`, `<= 4.5 bits/key` at `n = 1_000`) and
  factored for direct reuse by Phase `E6` (`T62`) keyless `FrozenStaticFunc`.
- **`MphfPolicy` & `MphfError`:** Deterministic seeded construction with
  bounded retries and exact duplicate-key / retry-exhaustion reporting.
- **`FrozenMphfSet<K>` & `FrozenMphfMap<K, V>`:** Exact stored-key verified
  frozen collections (`0` false positives), O(1) zero-copy `keys_set()` and
  `map_values()`, borrowed `K: Borrow<Q>` lookups, dyn-compatible read/batch
  capabilities, `SnapshotValue`, and non-`Clone` `Rejected` input recovery with
  zero drops.
- **`MphfBimapSide<K>` & `MphfPlan`:** Cross-crate composable reference-value
  bimap side (`BimapEngine`, `SnapshotBimapSide`).
- **`Mphf`:** Frozen-only Option A profile marker (`SetProfile`, GAT
  `MapProfile`, `BimapSideProfile`; `Mutable*Profile` fails `E0277`).

Phase `E6` (`T62`) adds keyless `FrozenStaticFunc<K, V>` isolated via
`StaticFunction` and statically separated from exact map/set traits.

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
  Phase `E5` exotic activation and dependency rules
- [CRATES.md](../../CRATES.md): Workspace crate layout and safety boundaries
- [decisions.md](../../docs/design/decisions.md): Recorded architecture
  decisions
