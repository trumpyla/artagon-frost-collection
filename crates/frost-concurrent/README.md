# frost-concurrent

`frost-concurrent` provides live guarded access to concurrent collections and whole-snapshot publication for Frost. The package always needs `std`, enforces `#![forbid(unsafe_code)]`, and depends solely on `frost-core` within the workspace (zero workspace engine, adapter, domain, or buffer crate dependencies).

This package is internal. Users depend on [frost-collections](../frost-collections/README.md) only.

## Contents

- Live access traits: `LiveMapTypes`, `LiveElementType`, `ConcurrentLookup`, `ConcurrentUpdate`, and `ConcurrentSetLookup` (including `contains`), implemented directly on `dashmap`, `scc`, and `crossbeam-skiplist` types locally in this crate.
- Snapshot publication: `SnapshotStore`, `SnapshotGuard`, and re-exported `frost_core::SnapshotValue`, gated on `arc-swap-1`.

## Features

- `alloc`, `std`: fixed-tier markers (this crate always uses `std`). The default feature is `std`.
- `dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1`: enable one live concurrent backend each.
- `arc-swap-1`: enables `SnapshotStore` and `SnapshotGuard`.

## Tests, benches and harnesses

- `tests/` holds `concurrent` (`live` and `snapshot`) and `publication_model` (which includes `src/concurrent/publication.rs` by path). Cross-crate snapshot tests for `frost-stored` and `frost-integer` live in `crates/frost-collections/tests/`.
- `benches/snapshots.rs` is the snapshot benchmark (`required-features = ["arc-swap-1"]`).
- `verification/loom` is the Loom package (`make loom`).
- The test catalog is `verification/metadata/catalog.json`; the bench inventory is `verification/metadata/bench-inventory.json`.

Run the package tests with:

    cargo test -p frost-concurrent --all-features --locked

The root `Makefile` is the only build and verification entry point. Run `make help` to list its targets.

## Documents

- [snapshots.md](docs/snapshots.md): Snapshot publication contract

Repository documents:

- [CRATES.md](../../CRATES.md): Repository crate rules
- [README.md](../../docs/README.md): Documentation index
- [crate-split-plan.md](../../docs/design/crate-split-plan.md): Crate split plan
