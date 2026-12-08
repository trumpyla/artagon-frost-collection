# Changelog: frost-test-support

Changes to this package. Entries from before the package existed are in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Added `bench_workloads.rs` with deterministic ranked collection and
  interval fixtures, reference oracles, exact hit-rate scheduling, and
  last-level cache eviction helpers.
- Curated the ownership tracker cases in the E4 catalog.
- Renamed from `frost-collections-test-support` to `frost-test-support` under
  `Layout F1a` (`publish = false`, `#![forbid(unsafe_code)]`, zero Frost
  dependencies).
- Created by splitting `frost-collections` under tracker epic `frost-wlt`.
  The workload factories and benchmark timing helpers moved here from the
  former `tests/support` and `benches/support` directories.
- No public path under `frost::` changed.
