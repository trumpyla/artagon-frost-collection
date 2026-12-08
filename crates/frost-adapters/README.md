# frost-adapters

`frost-adapters` provides safe `#[repr(transparent)]` wrappers (`Adapter<T>` and zero-copy borrowed `AdapterRef<'a, T: ?Sized>`) for ten non-concurrent third-party collection crates: `arrayvec-0_7`, `phf-0_14`, `hashbrown-0_17`, `indexmap-2`, `smallvec-1`, `fixedbitset-0_5`, `slotmap-1`, `imbl-7`, `roaring-0_12`, and `fst-0_4`.

It is `#![no_std]` with zero `alloc` by default, enforces `#![forbid(unsafe_code)]` with zero pointer casts and zero size overhead, and depends solely on `frost-core` within the workspace.

This package is internal. Application crates should depend on [frost-collections](../frost-collections/README.md) only.

## Features

- `alloc`: forwards `alloc` to `frost-core`.
- `std`: forwards `std` to `frost-core` and enabled backends.
- Core-tier (`no_std`, zero `alloc`): `arrayvec-0_7`, `phf-0_14`.
- Alloc-tier (`no_std + alloc`): `hashbrown-0_17`, `indexmap-2`, `smallvec-1`, `fixedbitset-0_5`, `slotmap-1`.
- Std-tier: `imbl-7`, `roaring-0_12`, `fst-0_4`.
- Framework forwarding for `Adapter<T>`: `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1`.

## Verification

The facade exposes enabled wrappers at `frost::adapters` and the versioned
dependencies at `frost::backend`. The facade's
[snapshot tests](../frost-collections/tests/snapshots.rs) exercise
`Frozen<Adapter<B>>` admission for supported backend types.
`bitmap_performance` is a test target requiring `fixedbitset-0_5`.
The isolated `verification/kani` package checks dense padding.


```sh
cargo test -p frost-adapters --all-features --locked
cargo test -p frost-adapters --no-default-features --locked
```
