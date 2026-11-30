# Changelog: frost-collections-integer

Changes to this package. Entries from before the package existed are in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Mixed Dense/Chunked cardinality queries borrow the overlapping Dense words.
  This removes the temporary chunk directory and container allocations from
  these queries. See the [measurement record](../../verification/integer-optimizations/mixed-count/README.md).

- Created by splitting `frost-collections` under tracker epic `frost-wlt`.
  The typed integer-set profile (the `integer` module) moved into this
  package.
- No public path under `frost::` changed.
- Fuzz oracle: an empty result under an `Auto` output policy may be an empty
  operand's storage, with that operand's representation. New seed
  `seed-empty-dense-operands` and a replay test. No library change.
