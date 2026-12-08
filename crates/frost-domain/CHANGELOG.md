# Changelog: frost-domain

Changes to this package. Repository-wide entries live in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Added independent Allen relation and composition checks under the
  `allen` tag, including dense and covered domain boundaries. Added a
  compile-fail doctest for `Interval::relate` on a non-extensional
  `Continuum` domain.
- Curated domain and interval assertions in the E4 verification catalog.
- Scaffolded Tier 0 leaf crate `frost-domain` under `Layout F1a` (`#![no_std]`,
  zero-`alloc` default, `#![forbid(unsafe_code)]`, `exclude = ["verification/**"]`).
- Wired optional `alloc`, `std`, `jiff-0_2`, `time-0_3`, `serde-1`, `borsh-1`,
  `schemars-1`, and `arbitrary-1` (`std`-gated) features, ensuring `alloc`
  never enables `jiff?/alloc` and excluding `chrono-0_4` (`RUSTSEC-2026-0543`)
  and `rayon-1`.
- Implemented unified `Domain` hierarchy (`WordCodec`/`MachineWord`/`IntWord`,
  4-way sealed `OrderedDomain`/`ExtensionalDomain`, `Ranked`/`BoundedCardinality`
  5-class `CardClass`, `AffineDomain`, `Poset`/`Lattice`/`BoundedLattice`,
  `CyclicDomain`/`FiniteDomain`/`PrefixDomain`), canonical `Cut<T>` with
  maximal-element protection, `Interval<V>`, Allen 13-relation algebra,
  `DomainQuery<Q>`/`QueryRange`/`OrderedEndpoint`/`OrderedRange`, separated-bound
  `Lex<(A, B)>`, `NotNanF32`/`NotNanF64`, `CyclicInterval`/`LatticeInterval`/
  `FiniteSet`/`ProductRegion`/`Scoped<C, S>`, and hygienic `newtype_codec!`/
  `newtype_domain!`/`bounded_domain!` macros (`T13`).
- Implemented `core::time::Duration`, `EpochNanos`, `std`-gated `Continuum`
  `SystemTime`/`Instant`, exact 1ns `jiff-0_2` and `time-0_3` codecs with
  non-wrapping `Duration::MAX` `AffineDomain` bounds, split `temporal_jiff` and
  `temporal_time` test targets, and straight-line `#![forbid(unsafe_code)]`
  `verification/kani/` proof helpers (`T14`).
- Added `#[doc(hidden)]` pure-`core` `Density::__Slot` (`NoSideSlot` /
  `WithSideSlot`) storage hook so `frost-interval` achieves zero-overhead
  side-bit elision on `Discrete` and `Covered` domains with only `V: IntervalKey`
  (`T15`).
