# Changelog: frost-integer

Changes to this package. Entries from before the package existed are in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Renamed `frost-collections-integer` to `frost-integer` under Layout F1a (`T12`).
- Replaced the legacy `frost-collections-core/int-set` dependency with direct
  granular `int-set = ["dep:roaring"]` on `frost-integer` (closing `frost-r0a`),
  removing legacy passthrough features and dropping normal dependencies on
  `frost-stored` and `frost-buf`.
- Implemented local `SnapshotValue` for `FrozenIntSet<K>` and plan-side
  `TryFreezePlan<S>` for `IntSetPolicy`.
- Mixed Dense/Chunked cardinality queries borrow the overlapping Dense words.
  This removes the temporary chunk directory and container allocations from
  these queries. See the [measurement record](../../verification/integer-optimizations/mixed-count/README.md).
- Created by splitting `frost-collections` under tracker epic `frost-wlt`.
  The typed integer-set profile (the `integer` module) moved into this
  package.
- Fuzz oracle: an empty result under an `Auto` output policy may be an empty
  operand's storage, with that operand's representation. New seed
  `seed-empty-dense-operands` and a replay test. No library change.
