# frost-interval

`frost-interval` provides interval sets and maps (`FrozenIntervalSet`,
`FrozenIntervalMap`, `IntervalSet`) over unified Tier 0
[`frost-domain`](../frost-domain/README.md) value domains. A value type
declares its domain at the type level: its extrema, its compiler-sealed
4-way density (`Discrete`, `Covered`, `Dense`, `Continuum`), and an
order-preserving `WordCodec`. The sets and maps store words only (with zero
side-bit overhead on `Discrete` and `Covered` topologies), so every domain with
the same word type shares one compiled kernel.

The package is `#![no_std]`, always uses `alloc`, enforces
`#![forbid(unsafe_code)]`, and depends on `frost-domain` and `frost-core`
within the workspace (zero `frost-buf` dependency). The facade re-exports it as
`frost::interval` behind the feature `interval`.

## Contents

- Re-exported `frost-domain` traits and types: `Domain`, `WordCodec`,
  `OrderedDomain`, `ExtensionalDomain`, `CoveredDomain`, `DiscreteDomain`,
  `DenseDomain`, `CoverPreserving`, `Ranked`, `BoundedCardinality`,
  `AffineDomain`, `CyclicDomain`, `FiniteDomain`, `PrefixDomain`, `Poset`,
  `Lattice`, `BoundedLattice`, `Cut`, `Interval`, `IntoInterval`, `allen`,
  `NotNanF32`/`NotNanF64`, `Lex`, `FiniteSet`, `DownSet`, `UpSet`,
  `LatticeInterval`, `ProductRegion`, `CyclicInterval`, `Region`, `Convex`,
  `BooleanRegion`, and hygienic `newtype_codec!`/`newtype_domain!`/
  `bounded_domain!` macros.
- Interval collections: `FrozenIntervalSet`, `FrozenIntervalMap`, mutable
  two-phase deferred-`Drop` B+tree `IntervalSet`, and `CyclicIntervalExt`.

## Features

| Feature | Adds |
| --- | --- |
| `std` (default) | Forwards `std` to `frost-core` and `frost-domain` (`SystemTime` and `Instant` `Continuum` domains) |
| `jiff-0_2` | Forwards `jiff-0_2` to `frost-domain` (jiff date, time, timestamp and duration domains) |
| `time-0_3` | Forwards `time-0_3` to `frost-domain` (time-crate date, time and duration domains) |

`chrono-0_4` is intentionally excluded (`RUSTSEC-2026-0543`).

On bare-metal targets without native pointer-width CAS (such as
`thumbv6m-none-eabi`), `jiff` pulls `portable-atomic`, which requires the
firmware crate to configure either `portable-atomic`'s `critical-section`
feature or `RUSTFLAGS="--cfg portable_atomic_unsafe_assume_single_core"`.
Targets with native pointer-width atomics (such as `thumbv7em-none-eabihf`) and
`time-0_3` need no extra flags.

## Design

See [decisions.md](../../docs/design/decisions.md) (`Layout F1a` ADR) and the
superseded historical prototype record
[frozen-box.md](../../docs/design/proposals/frozen-box.md).
