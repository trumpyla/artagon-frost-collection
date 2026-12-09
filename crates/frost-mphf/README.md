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

## Implemented (`T51`, `T54`, `T62`)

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

**`FrozenStaticFunc<K, V>`** implements `StaticFunction` and reuses `MphfIndex`
without storing the build keys. Evaluation is guaranteed for keys supplied
at construction. A nonmember can select a value slot in a nonempty
function. Use `FrozenMphfMap` to verify membership for arbitrary probes.
[Static-function contract](../../docs/design/algebra/exotic.md#static-func-domain-keyless-evaluation)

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

## Verification and benchmarks

- `tests/mphf_conformance.rs` (`T-MPHF_CONFORMANCE-001`..`011`): bijection,
  zero false positives, `<= 4.5` (`n = 1,000`) and `<= 3.8` (`n = 100,000`)
  bits/key index bounds, `!Clone` duplicate/retry zero-drop recovery,
  zero-copy `keys_set()`/`map_values()`, and cross-crate bimap conformance.
- `benches/exotic_mphf.rs` (`B-EXOTIC_MPHF-001`, `172` cases in
  `verification/metadata/bench-inventory.json`).
- Verification catalog: [verification/metadata/catalog.json](verification/metadata/catalog.json).

## Repository documents

- [ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md):
  Phase `E5` exotic activation and dependency rules
- [exotic.md](../../docs/design/algebra/exotic.md): `[MPHF-EXACT]` formal law
  and Phase `E6` `FrozenStaticFunc` boundary
- [CRATES.md](../../CRATES.md): Workspace crate layout and safety boundaries
- [decisions.md](../../docs/design/decisions.md): Recorded architecture
  decisions
