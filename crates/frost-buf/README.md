# frost-buf

`frost-buf` is the Tier 0 `#![no_std]` + `alloc` inline buffer crate of Frost
(`Layout F1a`). It owns `InlineBuf<T, N>` and `InlineIntoIter<T, N>` and is the
**sole** workspace package permitted to contain `unsafe` code (`CRATES.md`
`CR-BOUND-3`).

All `unsafe` blocks stay in `src/buf.rs`, with single-operation `SAFETY`
comments and ownership invariants. `src/lib.rs`, `tests/`, and
`verification/kani/` enforce `#![deny(unsafe_code)]` / `#![forbid(unsafe_code)]`.

This package has zero workspace dependencies and zero external dependencies. It
is internal: users depend on [frost-collections](../frost-collections/README.md)
only.

## Features

- `alloc` (empty fixed-tier marker): this package always uses `alloc`.

## Tests and proofs

- `tests/inline_buf.rs`: `#![forbid(unsafe_code)]` drop-accounting, unwind,
  zero-capacity, ZST, and over-aligned tests (`make check`, `make miri`).
- `verification/kani`: isolated `#![forbid(unsafe_code)]` Kani harness proving
  `InlineBuf` prefix preservation, ownership transfer, and zero-capacity
  invariants through `frost-buf`'s public API (`make bounded`, `make kani`).
- `verification/metadata/catalog.json`: test and Kani metadata (excluded from
  packaging via `exclude = ["verification/**"]`).
  The E4 catalog curates buffer ownership, panic cleanup, and inline storage
  invariants alongside the isolated proofs.

Repository documents:

- [CRATES.md](../../CRATES.md): Repository crate rules (`CR-BOUND-3`)
- [decisions.md](../../docs/design/decisions.md): Superseding `Layout F1a` ADR
- [verification.md](../../docs/verification.md): Miri and Kani verification scope
