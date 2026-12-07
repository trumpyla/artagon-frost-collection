# frost-stored

`frost-stored` implements Frost's mutable and frozen collection families (`FrozenVec`, `MutableVec`, `FrozenOrderedMap`, `MutableOrderedMap`, `FrozenOrderedSet`, `MutableOrderedSet`, `FrozenHashMap`, `MutableHashMap`, `FrozenHashSet`, `MutableHashSet`), adaptive profiles (`InlineVec`, `InlineFrozenVec`, `AdaptiveOrderedMap`, `AdaptiveHashMap`, `AdaptiveFrozenHashMap`), and the `Compact` and `Sorted` freeze plans (`CompactExt::compact()`).

It is `#![no_std]` with `alloc`, enforces `#![forbid(unsafe_code)]`, and isolates inline raw storage inside `frost-buf`.

This package is internal. Application crates should depend on [frost-collections](../frost-collections/README.md) only.

## Features

- `alloc`: fixed-tier marker (this crate always allocates).
- `std`: enables hash families (`FrozenHashMap`, `MutableHashMap`, `FrozenHashSet`, `MutableHashSet`) and `AdaptiveHashMap`/`AdaptiveFrozenHashMap`.
- `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1`: optional framework integrations for stored families and adaptive types.

## Documentation

- [docs/set-operations.md](docs/set-operations.md) — set operations across ordered, hash, and bitmap families.
- [docs/design/proposals/set-algebra.md](../../docs/design/proposals/set-algebra.md) — general set-algebra semantics and design (proposal).

## Verification

```sh
cargo test -p frost-stored --all-features --locked
cargo test -p frost-stored --no-default-features --features alloc --locked
```
