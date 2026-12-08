# Changelog: frost-concurrent

Changes to this package. Entries from before the package existed are in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Shared conditional publication and retry logic between the ArcSwap store
  and the Loom model through the internal `VersionHandle` protocol.
  `publish_if_current` compares allocation identity and returns
  `Err((input, observed))` on mismatch, recovering a move-only input
  without dropping its payload.
- Added four bounded Loom models (`T-LIB-109` through `T-LIB-112`) for
  equal values in distinct allocations, racing conditional publication,
  reader survival after store drop, and retry under contention.
- Renamed `frost-collections-concurrent` to `frost-concurrent` under Layout F1a (`T12`).
- Made `frost-core` the sole workspace normal dependency (`0` workspace engine,
  adapter, domain, or buffer crate dependencies).
- Moved `SnapshotValue` seal and trait to `frost-core`, removed legacy
  `int-set` and passthrough features, and moved cross-crate snapshot tests
  (`integer_sets`, `integer_output`, stored-family snapshots) to
  `crates/frost-collections/tests/`.
- Added local `LiveMapTypes` and `LiveElementType` supertraits (plus
  `ConcurrentSetLookup::contains`) so direct implementations on `dashmap`,
  `scc`, and `crossbeam-skiplist` live wholly inside `frost-concurrent`.
- Created by splitting `frost-collections` under tracker epic `frost-wlt`.
