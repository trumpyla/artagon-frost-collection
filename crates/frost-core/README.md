# frost-core

`frost-core` defines Frost's core capability traits (`read`, `write`), freeze plans (`Retain`, `Shrink`, `ExactLen<N>`, `SealExt`, `TryFreezePlan`), the `Frozen<B>` exact-backend wrapper, `ContiguousSlice`, workspace-convention seals (`Eligible`, `SnapshotValue`, `SnapshotBimapSide`, `StrictEntries`, `sorted_unique::Canonical`), and standard-library backend implementations.

It is `#![no_std]` with zero `alloc` by default, `#![forbid(unsafe_code)]`, and zero third-party collection backend dependencies.

This package is internal. Application crates should depend on [frost-collections](../frost-collections/README.md) only.

## Features

- `alloc`: enables standard allocating backends (`Vec`, `Box<[T]>`, `VecDeque`, `LinkedList`, `BinaryHeap`, `BTreeMap`, `BTreeSet`) and forwards `alloc` to `frost-domain?` and `serde?`.
- `std`: enables `std::collections::{HashMap, HashSet}` and forwards `std` to `frost-domain?`, `serde?`, `borsh?`, and `schemars?`.
- `domain`: optional dependency on `frost-domain`.
- `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1`: optional framework trait implementations for `Frozen<B>` and shared `serde` strict-decoding traits.

## Documentation

- [docs/frozen-api.md](docs/frozen-api.md) — frozen wrapper, capability traits, and freeze plans.

## Verification

```sh
cargo test -p frost-core --all-features --locked
cargo test -p frost-core --no-default-features --locked
```
