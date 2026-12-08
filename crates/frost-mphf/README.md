# frost-mphf

`frost-mphf` is an internal Tier 2 `#![no_std]` + `alloc` crate activated under
[ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
(`Layout F1a`, Phase `E5`) for runtime-constructed minimal perfect hash
functions and exact frozen collections.

The package enforces `#![forbid(unsafe_code)]`, inherits `publish = false` from
the workspace (`publish.workspace = true`), excludes `verification/**` and
`fuzz/**` from packaging, and depends only on `frost-core` (with `alloc`) as its
sole normal workspace dependency with zero external dependencies.

This package is internal: depend on
[`frost-collections`](../frost-collections/README.md) rather than on
`frost-mphf` directly.

## Phased delivery

- **Wave `E5.1` (`T51`):** Package scaffold, manifest and feature forwarding,
  baseline verification catalog, and the frozen-only `Mphf` profile marker.
- **Wave `E5.2` (`T54`):** Pure-`core` two-level pilot-seed `MphfIndex`,
  deterministic `MphfPolicy`, exact stored-key verified `FrozenMphfSet`,
  `FrozenMphfMap`, and `MphfBimapSide` with zero false positives, zero-copy
  `keys_set()`, and non-`Clone` `Rejected` recovery.
- **Phase `E6` (`T62`):** Keyless `FrozenStaticFunc<K, V>`, isolated via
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
