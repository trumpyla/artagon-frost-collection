# frost-concurrent

`frost-concurrent` provides live guarded access to concurrent collections and whole-snapshot publication for Frost. The package always needs `std`, enforces `#![forbid(unsafe_code)]`, and depends solely on `frost-core` within the workspace (zero workspace engine, adapter, domain, or buffer crate dependencies).

This package is internal. Users depend on [frost-collections](../frost-collections/README.md) only.

## Contents

- Live access traits: `LiveMapTypes`, `LiveElementType`, `ConcurrentLookup`, `ConcurrentUpdate`, and `ConcurrentSetLookup` (including `contains`), implemented directly on `dashmap`, `scc`, and `crossbeam-skiplist` types locally in this crate.
- Snapshot publication under `arc-swap-1` exposes `SnapshotStore`,
  `SnapshotGuard`, and the sealed `SnapshotValue` trait. Conditional
  publication compares allocation identity. A mismatch returns the original
  value and observed version as `Err((input, observed))`, with zero candidate
  payload drops and no `Clone` requirement.
- `src/concurrent/publication.rs` shares the publication and retry policy.
  The internal `VersionHandle` boundary connects the real ArcSwap store
  and the Loom model to their respective publication primitives.

## Features

- `alloc`, `std`: fixed-tier markers (this crate always uses `std`). The default feature is `std`.
- `dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1`: enable one live concurrent backend each.
- `arc-swap-1`: enables `SnapshotStore` and `SnapshotGuard`.

## Tests, benches and harnesses

- `tests/concurrent/snapshot.rs` uses the real ArcSwap backend.
  `tests/publication_model.rs` checks the shared policy in isolation.
  The facade's [snapshot tests](../frost-collections/tests/snapshots.rs)
  verify admission across collection engines and retention of encoded
  projections through publication and store drop.
- `benches/snapshots.rs` is the snapshot benchmark (`required-features = ["arc-swap-1"]`).
- `make loom` runs the isolated `verification/loom` crate. The model uses
  a Loom mutex and Loom Arc handles. Cases `T-LIB-109` through `T-LIB-112`
  cover equal-value distinct allocations, racing conditional writers, reader
  survival across store drop, and retry with the displaced version.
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
