# frost-domain

`frost-domain` is the Tier 0 value-domain leaf crate of Frost (`Layout F1a`).
It is `#![no_std]`, zero-`alloc` by default, and enforces `#![forbid(unsafe_code)]`.

This package is internal. Users depend on
[frost-collections](../frost-collections/README.md) only (re-exported as
`frost::domain` behind the `domain` feature).

## Features

| Feature | Tier / Additions |
| --- | --- |
| default (`[]`) | Pure `core`, zero `alloc`, zero external dependencies |
| `alloc` | Allocation-backed domain helpers (`serde?/alloc`; never enables `jiff?/alloc`) |
| `std` | `alloc` plus standard-library temporal domains and framework `std` forwarding |
| `jiff-0_2` | Optional `jiff` temporal domain compatibility line (no `alloc` required) |
| `time-0_3` | Optional `time` temporal domain compatibility line (no `alloc` required) |
| `serde-1` | Optional `serde` serialization line |
| `borsh-1` | Optional `borsh` serialization line (`alloc`) |
| `schemars-1` | Optional `schemars` JSON schema line (`alloc`) |
| `arbitrary-1` | Optional `arbitrary` generator line (`std`) |

`chrono-0_4` is intentionally excluded (`RUSTSEC-2026-0543`), and `rayon-1` is
not applicable to value-domain definitions.

## Tests and catalogs

- Test metadata lives in `verification/metadata/catalog.json` (excluded from
  packaging via `exclude = ["verification/**"]`).

Repository documents:

- [CRATES.md](../../CRATES.md): Repository crate rules
- [decisions.md](../../docs/design/decisions.md): Superseding `Layout F1a` ADR
- [README.md](../../docs/README.md): Documentation index
