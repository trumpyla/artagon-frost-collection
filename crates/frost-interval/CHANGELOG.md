# Changelog: frost-interval

Changes to this package.

## Unreleased

### Breaking changes

- Canonical `FrozenIntervalMap` constructors and operations that coalesce
  results require `Eq` where they previously accepted `PartialEq`.
  `RawIntervalMap` provides custom-equivalence construction and can
  normalize into a canonical map when `T: Eq`.

### Changed

- Replaced flat stack cursors in `FrozenIntervalTree` with zero-stack `Stab`
  and `Cover` cursors, compact `[u32; 34]` + bitmask `Walk` cursors, hoisted
  inline-pivot vs indexed `NodeView` loops, cold 4-byte `min_hi` extrema,
  strictly stable single-pass partitioning, and exact `depth()` presizing.
- Added a sorted zero-temp-allocation streaming fast path, inline
  `(RawCut, usize)` sort keys for small `!needs_drop` domains, and pre-sized
  sentinel change staging in `FrozenIntervalMap::try_from_disjoint_by`.

### Added

- Added Phase `E5` (`T51`, `T55`, `ADR-0020`) granular `lpm` feature and
  optional off-by-default `ipnet-2` and `cidr-0_3` interop features
  (`frost_interval::lpm`, re-exported at `frost::lpm` and
  `frost::backend::{ipnet, cidr}`):
  - Canonical `BitPrefix` types `Ipv4Net`, `Ipv6Net`, and `BitNet<W>`
    (`BitWord`, `PrefixError`) enforcing `prefix_len <= MAX_PREFIX_LEN` and
    zero host bits in checked constructors (`new`, `ipnet-2` `TryFrom`), with
    explicit `new_masked()` and `from_ipnet_masked()`, plus infallible `From`
    under `cidr-0_3` (`cidr/no_unsafe`).
  - Flat DFS-preorder compressed Patricia tables `FrozenLpmSet<P>` and
    `FrozenLpmMap<P, T>` (`LpmPolicy::compact()`, `LpmBuildError`, `BatchLpm`,
    local `SnapshotValue`) preserving overlapping hierarchies with
    `longest_match`, `exact_match`, `all_matches`, `subnets`, `supernets`,
    `contains_addr`, and exact-prefix `SetContains<P>` (statically rejecting
    `SetContains<Ipv4Addr>` and `ValueRef<Ipv4Addr>` with `E0277`).
    `LpmPolicy::fast_ipv4()` stride-table acceleration stays deferred
    `[spike-required]`.
  - Under `interval`, single-pass `O(N)` `compile_to_interval_set()` and
    `compile_to_interval_map()` (`T: Clone + Eq`, coalesced) compile LPM tables
    into canonical disjoint interval collections.
  - Added `tests/lpm.rs` (`T-LPM-001`..`008`), `tests/lpm_zero_alloc.rs`
    (`T-LPM_ZERO_ALLOC-001`), and `benches/exotic_lpm.rs` (`B-EXOTIC_LPM-001`,
    234 cases). Formal laws `[LPM-CANON]`, `[LPM-SPECIFICITY]`, and
    `[LPM-INTERVAL-PARITY]` are specified in
    [exotic.md](../../docs/design/algebra/exotic.md) and checked by
    `T-FORMAL_MODELS-074`..`076`.
- Added `benches/interval_indexes.rs` and its listing inventory for disjoint
  interval maps and overlapping trees. The facade's interval-only example
  and debug/release footprint checks cover the landed interval engines.
- Overlapping interval trees (Phase `E3`,
  `crates/frost-interval/src/overlap_tree.rs` and `overlap_tree/{index,mutable}.rs`,
  re-exported at `frost_interval::*` and facade `frost::interval::*`):
  `FrozenIntervalTree<V, T>`, `IntervalTree<V, T>`, `EntryId(NonZeroU64)`,
  `TreeLimits`, `TreeError`, `TreeRejection`, `TreeEntryRef`, and
  `TreeMatches`. Provides zero-allocation stack-cursor canonical-cut queries
  (`stab`, `overlapping`, `contained_in`, `containing`, with
  `overlapping(empty) = empty`, `contained_in(empty) = empty`,
  `containing(empty) = all`), event-cut `depth()` sweep grouping tied cuts and
  omitting zero-depth gaps, monotone `EntryId` high-water preservation across
  `freeze`/`thaw` including empty trees, two-phase deferred-`Drop` mutation
  (`try_insert`/`remove`/`remove_entry`) and move-only capacity recovery, and
  `SnapshotValue` admission for `FrozenIntervalTree` (excluding mutable
  `IntervalTree` and keeping `Intervals` strictly disjoint). Verified by
  `tests/overlap_tree.rs` (`T-OVERLAP_TREE-001`..`012`), facade
  `interval_zero_alloc.rs`, and specified in
  `docs/design/algebra/interval-trees.md`.
- Added the `PROBE-PACKED-06` bench-only calibration harness
  `benches/packed_calibration.rs` (`B-PACKED_CALIBRATION-001`), awaiting
  dual-host native `aarch64` + `x86_64` `T33` calibration measurements.
- Zero-slack frozen set and map runs, interval entry cursors, and canonical
  disjoint map construction with move-only payload recovery. Equal adjacent
  segments retain the left representative.
- Mutable `IntervalMap` with two-phase updates and deferred disposal, plus
  the `Intervals` profile for mutable and frozen sets and maps.
- Snapshot admission for frozen interval sets, frozen interval maps,
  `CyclicSet`, and `ProductSet` with snapshot fibers. Added cyclic
  wraparound algebra, disjoint product construction with empty-fiber
  elision, and checked shared universes with interval witnesses.
- Optional `int-set` bridge with `from_int_set`, `try_to_int_set`,
  `IntBridgePolicy`, `IntBridgeError`, and `FreezeWith<Intervals>`.
  Oversized expansion is rejected before allocation.
- Isolated interval fuzz workspace with seed replay for disjoint interval
  algebra and the integer bridge. Added the
  [interval contract](docs/intervals.md).

### Earlier changes in this release

- Adapted `frost-interval` onto unified Tier 0 `frost-domain` (`T15`): deleted
  the 9 duplicate domain, cut, float, finite, order, interval, and temporal
  modules; wired `frost-domain` and `frost-core` (`alloc`, `domain`) workspace
  dependencies and forwarded `std`/`jiff-0_2`/`time-0_3` cleanly; gated
  extensional set equality and subset/disjoint predicates on
  `ExtensionalDomain` (preserving constructible `Continuum` intervals and sets
  for `SystemTime`/`Instant`); separated `checked_count()` (`Ranked`) from
  infallible `count()` (`BoundedCardinality`); and unified `RawBoundaries` over
  `Density::__Slot` so `Discrete`/`Covered` sets and maps carry zero side-bit
  overhead while preserving all existing tests, `Direct` proptest replay,
  unwind sweeps, and baseline catalog IDs.
- Created from the prototype `frost-domain-proto` 0.7.0 (design record
  revision 8, `docs/design/proposals/frozen-box.md`).
- Features `jiff` and `time` are now `jiff-0_2` and `time-0_3` (`chrono-0_4` was
  removed because `chrono 0.4.45` is marked unmaintained under
  `RUSTSEC-2026-0543`).
- `no_std` with `alloc`; the `SystemTime` and `Instant` domains need `std`.
- The demonstration domains (`demo`) and the law checks (`laws`) moved from
  `src/` to `tests/support/`; they are no longer public.
- One test no longer asserts a time limit on `count()`.
- Added `OrderedDomain::upper_cover` (default `None`). A dense domain stores
  `Above(v)` as `Below(cover)`; `newtype_domain!` forwards it.
- Fixed: `String` intervals that hold the same strings now compare equal, and
  `("a", "a\0")` is empty. `String` declares `upper_cover` as `s + "\0"`, so
  `to_bounds` of `"a"..="b"` gives `Excluded("b\0")` as the end.
- Fixed: `ProductRegion::all()` is the empty product when a factor's `all()`
  is empty. It used to report non-empty and compare unequal to `empty()`.
- The `time` floor is 0.3.38, the oldest release with the APIs this package
  uses.
- Manifest packaging sets `exclude = ["verification/**"]`, keeping
  `tests/tree.proptest-regressions` packaged while excluding verification
  metadata.
- Pinned `proptest = "=1.12.0"` and added deterministic `FileFailurePersistence::Direct`
  replay tests (`cases: 0`) for both persisted `cc` seeds alongside minimized
  regression histories.
- Split temporal integration tests into isolated feature-gated targets
  (`temporal_jiff`, `temporal_time`).
- Made internal `kernel` and `tree` modules crate-private (`pub(crate)`) and
  sealed internal `Density` storage hooks, keeping the public interval types
  and domain traits intact.
- Replaced the arena-backed `BoundaryTree` with a safe (`#![forbid(unsafe_code)]`)
  two-phase deferred-`Drop` owning `Box<Node>` B+tree with joint two-path
  `toggle_pair` and phase-split unwind safety sweeps across `Ord`, `Eq`,
  `Clone`, and `Drop`.
