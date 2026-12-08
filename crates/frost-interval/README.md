# frost-interval

`frost-interval` provides mutable and frozen disjoint interval sets and maps,
overlapping interval trees (`FrozenIntervalTree`, `IntervalTree`), and
interval-backed regions over [`frost-domain`](../frost-domain/README.md) value
domains. The `Intervals` profile selects the disjoint set and map engines.
Ordered word encodings back canonical runs. `Discrete` and `Covered` domains
store zero endpoint side bits.

The package is `#![no_std]`, always uses `alloc`, enforces
`#![forbid(unsafe_code)]`, and has normal dependencies on `frost-domain`
and `frost-core`. Its optional `int-set` feature adds `frost-integer`.
Applications use `frost::interval` and the interval-backed `frost::region`
exports through the facade's `interval` feature.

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
- Disjoint collections: `FrozenIntervalSet`, `IntervalSet`,
  `FrozenIntervalMap`, `RawIntervalMap`, and `IntervalMap`.
- Overlapping interval trees (Phase `E3`, re-exported at `frost_interval::*`
  and facade `frost::interval::*`): `FrozenIntervalTree`, `IntervalTree`,
  `EntryId`, `TreeLimits`, `TreeError`, `TreeRejection`, `TreeEntryRef`, and
  `TreeMatches` (canonical cut queries `stab`, `overlapping`, `contained_in`,
  `containing`, event-cut `depth()`, two-phase deferred-`Drop` mutation,
  monotone `EntryId` high-water preservation across freeze/thaw, and
  `SnapshotValue` for `FrozenIntervalTree`).
- Regions: `CyclicSet` and `CyclicIntervalExt`, interval-indexed `ProductSet`
  and `ProductFiber`, and `Universe` with checked `ScopedIntervalExt`.
- Integer bridge: `from_int_set`, `try_to_int_set`, `IntBridgePolicy`,
  `IntBridgeError`, and `FreezeWith<Intervals>`.

## Features

| Feature | Adds |
| --- | --- |
| `std` (default) | Forwards `std` to `frost-core`, `frost-domain`, and `frost-integer` when the integer dependency is active |
| `int-set` | Adds the bounded discrete integer bridge; enable both `interval` and `int-set` through the facade |
| `jiff-0_2` | Forwards `jiff-0_2` to `frost-domain` (jiff date, time, timestamp and duration domains) |
| `time-0_3` | Forwards `time-0_3` to `frost-domain` (time-crate date, time and duration domains) |

`chrono-0_4` is intentionally excluded (`RUSTSEC-2026-0543`).

On bare-metal targets without native pointer-width CAS (such as
`thumbv6m-none-eabi`), `jiff` pulls `portable-atomic`, which requires the
firmware crate to configure either `portable-atomic`'s `critical-section`
feature or `RUSTFLAGS="--cfg portable_atomic_unsafe_assume_single_core"`.
Targets with native pointer-width atomics (such as `thumbv7em-none-eabihf`) and
`time-0_3` need no extra flags.

## Design and verification

Read the [interval collection contract](docs/intervals.md) for canonical
construction, overlapping interval trees, snapshot admission, scoped witnesses,
and bridge limits, and
[docs/design/algebra/interval-trees.md](../../docs/design/algebra/interval-trees.md)
for the formal overlapping-tree laws (`ITREE-*`).
The `benches/packed_calibration.rs` target (`B-PACKED_CALIBRATION-001`) holds
the `PROBE-PACKED-06` calibration harness awaiting dual-host native `T33`
measurements.

E4 adds [`interval_indexes`](benches/interval_indexes.rs) with separate
fixtures for disjoint maps and overlapping trees, including point lookup,
range overlap, and varying overlap depths. Its listing is checked against the bench
inventory. `make bench-footprint` checks binding space bounds in debug
and release. The facade's [interval example](../frost-collections/examples/interval.rs)
runs with `interval` alone.
The [isolated interval fuzz workspace](fuzz/README.md) records corpus replay
and its oracles. See [CRATES.md](../../CRATES.md) for feature isolation and
harness registration.

See [decisions.md](../../docs/design/decisions.md) (`Layout F1a` ADR) and the
superseded historical prototype record
[frozen-box.md](../../docs/design/proposals/frozen-box.md).
