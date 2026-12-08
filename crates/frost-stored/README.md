# frost-stored

`frost-stored` implements Frost's mutable and frozen ordered and hashed
sets and maps, sequence families, bags, multimaps, and bimap sides. It
provides the `Stored`, `Hashed<S>`, `Inline<N>`, and adaptive profile
markers and the `Compact` and `Sorted` freeze plans.

It is `#![no_std]` with `alloc`, enforces `#![forbid(unsafe_code)]`, and isolates inline raw storage inside `frost-buf`.

This package is internal. Application crates should depend on [frost-collections](../frost-collections/README.md) only.

## Features

- `alloc`: fixed-tier marker (this crate always allocates).
- `std` (default) enables hashed families and the adaptive hash maps.
- `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1` enable
  framework integrations for stored families and adaptive types.
  The facade exports stored parallel iterator types at `frost::adapters::rayon`.

## Stored family contracts

- Ordered range arguments use `OrderedRange` on sorted storage and
  `OrderedBounds` on tree-backed storage. Use `range_by_bounds` or
  `range_mut_by_bounds` for explicit borrowed query types.
- Bags check both individual `u64` multiplicities and total count.
  Frozen multimaps store contiguous fibers indexed by key offsets.
  Sequence fibers keep insertion order and duplicates. Set fibers
  deduplicate, and frozen set multimaps support relation composition.
  Borrow fibers with `MultimapSliceRef` and `get_values`.
- `BimapEngine` combines independently chosen sides. The frozen alias
  is `frost::profile::FrozenBimap`. Matching ordered and hashed mutable
  bimaps support thaw via `BimapThaw` or `From`.

## Documentation

- [docs/set-operations.md](docs/set-operations.md) — set operations across ordered, hash, and bitmap families.
- [Changelog](CHANGELOG.md) records the profile, bimap, and ordered range migrations.
- [docs/design/proposals/set-algebra.md](../../docs/design/proposals/set-algebra.md) — general set-algebra semantics and design (proposal).

## Verification

The `ordered_sets` and `adaptive_maps` benchmarks require `std`. The
`rayon_performance` test target requires `rayon-1`. The catalog tracks
assertions for owned and borrowed operations, including bimap side conformance.

```sh
cargo test -p frost-stored --all-features --locked
cargo test -p frost-stored --no-default-features --features alloc --locked
```
