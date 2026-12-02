# Changelog: frost-integer

Changes to this package. Entries from before the package existed are in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Unified `IntKey` as a blanket trait `pub trait IntKey: WordCodec<Word: IntWord> + Copy`
  over Tier 0 `frost-domain` (`T15`), keeping `usize`/`isize` mapped
  deterministically to `Word = u64` across target pointer widths, deleting all
  15 duplicate integer codec implementations while gaining `bool` via
  `frost-domain`, adding `#[diagnostic::on_unimplemented]` guidance on `IntWord`
  and `IntKey`, and migrating all external test, benchmark, example, doc, and
  `int-key-downstream` consumers (`E0119`/`E0277` controls) to `Domain` +
  `WordCodec` / `newtype_codec!`.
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
