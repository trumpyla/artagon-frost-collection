# frost-interval

`frost-interval` provides mutable and frozen disjoint interval sets and maps,
overlapping interval trees (`FrozenIntervalTree`, `IntervalTree`),
interval-backed regions over [`frost-domain`](../frost-domain/README.md) value
domains, and Phase `E5` canonical bit prefixes and longest-prefix matching
tables (`lpm`: `BitPrefix`, `Ipv4Net`, `Ipv6Net`, `BitNet`, `FrozenLpmSet`,
`FrozenLpmMap`, `BatchLpm`, `LpmPolicy`). The `Intervals` profile selects the
disjoint set and map engines. Ordered word encodings back canonical runs.
`Discrete` and `Covered` domains store zero endpoint side bits.

The package is `#![no_std]`, always uses `alloc`, enforces
`#![forbid(unsafe_code)]`, and has normal dependencies on `frost-domain`
and `frost-core`. Its optional `int-set` feature adds `frost-integer`; optional
off-by-default `ipnet-2` and `cidr-0_3` features add CIDR value-type interop
without entering default or isolated `lpm` dependency graphs. Applications use
`frost::interval`, `frost::lpm`, and the interval-backed `frost::region`
exports through the facade.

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
- Longest-prefix matching (`lpm` feature, Phase `E5`, re-exported at
  `frost_interval::lpm` and facade `frost::lpm`):
  - Canonical `BitPrefix` types `Ipv4Net`, `Ipv6Net`, and `BitNet<W>`
    (`BitWord`, `PrefixError`) enforcing `prefix_len <= MAX_PREFIX_LEN` and
    zero host bits in `new()`, with explicit `new_masked()`.
  - Flat DFS-preorder compressed Patricia tables `FrozenLpmSet<P>` and
    `FrozenLpmMap<P, T>` (`LpmPolicy::compact()`, `LpmBuildError`, `BatchLpm`,
    local `SnapshotValue`) preserving overlapping `/0..=/128` hierarchies with
    `longest_match`, `exact_match`, `all_matches`, `subnets`, `supernets`, and
    pre-write length-checked batch lookups. `SetContains<P>` tests exact prefix
    membership while `contains_addr(&P::Addr)` tests address coverage
    (`SetContains<Ipv4Addr>` and `ValueRef<Ipv4Addr>` fail `E0277`).
  - Under `interval`, single-pass `O(N)` `compile_to_interval_set()` and
    `compile_to_interval_map()` (`T: Clone + Eq`, coalesced) compile LPM tables
    into canonical disjoint interval collections. `LpmPolicy::fast_ipv4()`
    stride-table acceleration stays deferred `[spike-required]`.

## Features

| Feature | Adds |
| --- | --- |
| `std` (default) | Forwards `std` to `frost-core`, `frost-domain`, and `frost-integer` when the integer dependency is active |
| `interval` (default) | Enables disjoint interval sets/maps, overlapping interval trees, and regions |
| `lpm` | Enables the `lpm` module (`BitPrefix`, `FrozenLpmSet`, `FrozenLpmMap`, `BatchLpm`) with zero required external dependencies |
| `ipnet-2` | Optional off-by-default interop with `ipnet = "2.12.3"` (`#![no_std]`, `0` unsafe): `TryFrom` rejecting non-zero host bits plus explicit `from_ipnet_masked` |
| `cidr-0_3` | Optional off-by-default interop with `cidr = "0.3.2"` (`cidr/no_unsafe`, `#![no_std]`, `0` unsafe): infallible `From` conversions |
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
and bridge limits,
[docs/design/algebra/interval-trees.md](../../docs/design/algebra/interval-trees.md)
for the formal overlapping-tree laws (`ITREE-*`), and
[docs/design/algebra/exotic.md](../../docs/design/algebra/exotic.md) for the
Phase `E5` LPM laws (`[LPM-CANON]`, `[LPM-SPECIFICITY]`,
`[LPM-INTERVAL-PARITY]`).
The `benches/packed_calibration.rs` target (`B-PACKED_CALIBRATION-001`) holds
the `PROBE-PACKED-06` calibration harness awaiting dual-host native `T33`
measurements.

E4 adds [`interval_indexes`](benches/interval_indexes.rs) with separate
fixtures for disjoint maps and overlapping trees, including point lookup,
range overlap, and varying overlap depths. Phase `E5` adds
[`exotic_lpm`](benches/exotic_lpm.rs) (`B-EXOTIC_LPM-001`, 234 cases),
`tests/lpm.rs` (`T-LPM-001`..`008`), and `tests/lpm_zero_alloc.rs`
(`T-LPM_ZERO_ALLOC-001`). Their listings are checked against the bench
inventory. `make bench-footprint` checks binding space bounds in debug
and release. The facade's [interval example](../frost-collections/examples/interval.rs)
runs with `interval` alone.
The [isolated interval fuzz workspace](fuzz/README.md) records corpus replay
and its oracles. See [CRATES.md](../../CRATES.md) for feature isolation and
harness registration.

See [decisions.md](../../docs/design/decisions.md) (`Layout F1a` ADR) and the
superseded historical prototype record
[frozen-box.md](../../docs/design/proposals/frozen-box.md).
