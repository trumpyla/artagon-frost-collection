# Changelog: frost-stored

All notable changes to `frost-stored` are recorded here. This crate is internal
to the Frost workspace and follows the workspace version in the root `Cargo.toml`.

## [Unreleased]

### Breaking changes

- Adopt `frost_core::bimap::BimapEngine<LS, RS>` for frozen bimaps.
  Use `get_by_left` and `get_by_right` in place of `get_right` and
  `get_left`, respectively, and `BimapError` in place of `BimapConflict`.
  Thaw into a matching ordered or hashed mutable bimap via `BimapThaw`
  or `From`. Facade `frost::family` keeps `BimapSideBuild` and
  `BorrowedBimapSide` private.
- Replace `family::multimap::SetFibers` with
  `frost_core::read::MultimapSliceRef` and use `get_values` to borrow a fiber.
- `FrozenOrderedMap`, `FrozenOrderedSet`, `MutableOrderedMap`,
  `MutableOrderedSet`, and `AdaptiveOrderedMap` accept a single range
  parameter implementing `OrderedRange` or `OrderedBounds`. Mutable maps
  apply the same change to `range_mut`. Use `range_by_bounds` or
  `range_mut_by_bounds` for explicit borrowed query types.

### Added

- `Stored`, `Hashed<S>`, and `Inline<N>` profile markers, adaptive profile
  markers, and frozen and mutable family aliases for sets, maps, lists, bags,
  and multimaps. `FrozenBimap` projects independently selected sides.
- Ordered and hashed bags with checked `u64` counts. Sequence and set
  multimaps have contiguous frozen fibers with offsets. Frozen set multimaps
  compose as relations.
- Ordered and hashed bimap sides and mutable builders, plus snapshot
  admission for their frozen engines.
- Batched membership, value lookups, and fiber reads. Ordered mutable map
  ranges seek before traversing in either direction.
- Use the shared `frost_core::BagCountOverflow` for checked bag counts.
  Ordered and hashed bimap sides support engine composition with encoded
  sides through the facade.
- Curated stored family assertions for the E4 verification catalog.
- Fixed-size operands and stack result buffers in the ordered set algebra
  Kani harness (`frost-k4n`).

### Changed

- Packed inline 8-byte `(start, len)` spans, 4-allocation cycle-swap bulk
  building, guarded `shrink_to_fit`, and inline `SmallFiber` storage in
  `FrozenHashMultimap`, `FrozenHashSetMultimap`, `MutableHashMultimap`, and
  `MutableHashSetMultimap`, cutting `FromIterator` allocations and bytes while
  speeding up builds, iteration, lookups, and thaws.
- Added pure-safe branchless slice-narrowing search with upper-level cache-set
  skew (`family::ordered_search`) for `FrozenOrderedMap`, `FrozenOrderedSet`,
  `FrozenOrderedBag`, `FrozenOrderedMultimap`, and `FrozenOrderedSetMultimap`.
- Switched `MutableOrderedBimap` and `MutableHashBimap` to structure-of-arrays
  key storage for O(1) zero-allocation `freeze`/`thaw`, added compact `u32`
  rank tables with monotonic identity tracking in `OrderedBimapSide`, and
  removed tie-breaker sort overhead in `plan()`.
- Pre-sized hash and ordered bag algebra (`sum`, `intersection`, `difference`,
  `max_union`, `absolute_difference`), skipped zero-count scans when absent,
  iterated the smaller operand on `FrozenHashBag::intersection` while keeping
  left representatives, and pre-counted distinct keys in `group_sorted` and
  `compose_groups`.
- Streamed `Csr::into_fiber_iter()` and shared `SmallFiber` storage in
  `MutableOrderedMultimap` and `MutableOrderedSetMultimap` (retaining eager
  `BTreeMap` backing) plus `OrderedFibers::fold`.

### Earlier changes in this release

- Created by splitting `frost-collections-core` into `frost-core`, `frost-stored`,
  and `frost-adapters` under Layout F1a (`frost-wlt`).
- Enforced `#![forbid(unsafe_code)]` across library, tests, benchmarks, and Kani
  proofs (`set_laws`, `ordered_set_algebra`, `sorted_validation`).
- Moved `Compact`, `Sorted`, and `CompactExt::compact()` with local RFC 2451
  implementations for all 14 standard-library / `Frozen<stdlib>` types, plus
  local `SnapshotValue` implementations for stored frozen types.
