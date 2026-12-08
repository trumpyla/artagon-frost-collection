# frost-core

`frost-core` defines read and write capabilities, freeze plans, the exact-backend
`Frozen<B>` wrapper, sealed profile traits, and the `SnapshotValue` admission
trait. It owns batched borrowed reads, the shared bimap engine and error
protocol, and checked bag count overflow. Standard-library backends implement
the core capabilities here.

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

The `formal_models` target requires `std`. Its E4 cases
`T-FORMAL_MODELS-059` through `T-FORMAL_MODELS-070` check finite models of
sets, maps, sequences, bags, relations, bimaps, intervals, and trees,
including ownership on rejection. Faulty definitions serve as negative
controls. The [proof ledger](../../docs/design/algebra/proof-obligations.md)
maps cases to obligations. Run the focused target with
`cargo test -p frost-core --features std --test formal_models --locked`.

`tests/profile_protocols.rs` checks engine contracts.
`tests/plan_mutants.rs` checks freeze-plan rejection diagnostics.


```sh
cargo test -p frost-core --all-features --locked
cargo test -p frost-core --no-default-features --locked
```
