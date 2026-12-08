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

## Architecture

- **Sibling hierarchy under `Domain`:** `WordCodec` (`MachineWord` `u32`/`u64`/`u128`,
  `IntWord` `u32`/`u64`, with `usize`/`isize` mapped deterministically to `u64`)
  and `OrderedDomain` (4-way compiler-sealed `Density`: `Discrete`, `Covered`,
  `Dense`, `Continuum`, plus sealed `ExtensionalDomain`).
- **Intervals and regions:** Canonical `Cut<T>`, `Interval<V>` (with
  `ExtensionalDomain`-gated equality/ordering/set algebra/Allen `relate` and
  `OrderedDomain`-gated `contains`/`intersects`), `Allen` 13-relation algebra,
  `DomainQuery<Q>` zero-allocation borrowed queries (`QueryRange`,
  `OrderedEndpoint`/`OrderedRange`), `Lex<(A, B)>` with stable 5-class
  `CardClass` bounds, `NotNanF32`/`NotNanF64`, `CyclicInterval`,
  `LatticeInterval`, `FiniteSet`, `ProductRegion`, `Scoped<C, S>`, and hygienic
  `newtype_codec!`/`newtype_domain!`/`bounded_domain!` macros.
- **Temporal domains:** `core::time::Duration`, `EpochNanos`, `std`-gated
  `Continuum` `SystemTime`/`Instant`, and exact 1ns `Discrete` + monotone
  `AffineDomain` codecs for `jiff-0_2` and `time-0_3` (`Duration::MAX` inclusive
  limit returning `None` at `+1 ns` with zero wrapping).

## Tests and catalogs

- Contract tests live in `tests/domains_and_intervals.rs`,
  `tests/temporal_jiff.rs`, and `tests/temporal_time.rs`.
  The `allen` cases check the 13 relations against independent carrier and
  composition oracles, including dense endpoints. A compile-fail doctest
  checks the `ExtensionalDomain` requirement on `Interval::relate`.
- Straight-line `#![forbid(unsafe_code)]` Kani proof helpers live in
  `verification/kani/` (excluded from packaging via `exclude = ["verification/**"]`).
- Test metadata lives in `verification/metadata/catalog.json` (excluded from
  packaging via `exclude = ["verification/**"]`).

Repository documents:

- [CRATES.md](../../CRATES.md): Repository crate rules
- [decisions.md](../../docs/design/decisions.md): Superseding `Layout F1a` ADR
- [README.md](../../docs/README.md): Documentation index
