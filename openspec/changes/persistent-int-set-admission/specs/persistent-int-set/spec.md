## Purpose

Define the structural-sharing persistent integer-set family (`PersistentIntSet<K>`) in `crates/frost-integer/src/persistent/`, its additive zero-`roaring` feature boundary (`persistent-int-set`), transactional per-result limits, optional `FrozenIntSet` conversion bridge, and retained-version admission benchmark (`ADR-0024`, `frost-6am.1`).

## ADDED Requirements

### Requirement: Additive zero-roaring feature boundary and target-selected shared ownership
`crates/frost-integer` SHALL expose `persistent-int-set = []` as an independent additive feature that activates zero dependencies, resolves zero `roaring` crates, enforces `#![no_std]` with `alloc` and `#![forbid(unsafe_code)]`, uses target-selected `crate::shared::Shared` (`Arc` when `target_has_atomic = "ptr"`, `Rc` otherwise), and leaves `FrozenIntSet`, `Storage<W>`, `chunked::Container`, and `IntSetError` representationally unchanged (`CR-DEP-1`).

#### Scenario: Standalone persistent-int-set builds and passes without int-set or std
- GIVEN `crates/frost-integer` compiled with `--no-default-features --features persistent-int-set`
- WHEN `contracts_persistent_int` and crate unit tests execute
- THEN all tests pass with zero `roaring` dependency and zero `std` requirement in library code

### Requirement: Structural-sharing persistent directory and snapshot isolation
`PersistentIntSet<K>` SHALL store canonical `u32` or `u64` `WordCodec` keys in an immutable chunked B+ tree directory (`Array` for `1..=4_096`, `Bitmap` for `4_097..=65_535`, `Full` for `65_536`, forbidding empty chunks) where `Clone` is `O(1)`, point insert/remove copies only the changed root-to-leaf path (plus at most one adjacent sibling on rebalance), and every prior snapshot remains immutably identical across arbitrary multi-version branching histories.

#### Scenario: Multi-version branching DAG preserves every retained snapshot and structural sharing
- GIVEN a retained multi-version DAG exercising cloning, point insertion, point removal, bulk updates, and all four binary set operations across `0/1/2/3/4095/4096/4097/65535/65536` boundaries and multi-level trees
- WHEN each derivation step completes
- THEN every retained snapshot matches its independent `BTreeSet` oracle, single-key updates share `C - 1` untouched chunks and untouched directory nodes, and B+ tree invariants hold across every root

### Requirement: Transactional per-result limits, canonical value laws, and explicit FrozenIntSet interop
`PersistentIntSet<K>` SHALL enforce `PersistentIntSetLimits` and `u64` cardinality checks transactionally via `PersistentIntSetError` (including no-op, self, and empty shortcuts), inherit componentwise-minimum limits for commutative ops and left limits for difference, implement content-only `Eq`/`Ord`/`Hash` plus `SnapshotValue`, and gate `FrozenIntSet` conversions strictly on `all(feature = "persistent-int-set", feature = "int-set")`.

#### Scenario: Tight limits reject transactionally and FrozenIntSet round-trip preserves exact membership
- GIVEN a populated `PersistentIntSet<K>` and a `FrozenIntSet<K>` across all five `IntSetPolicy` modes
- WHEN a derivation violates `max_chunks` or `max_payload_bytes` (including demoting a `Full` chunk from `0` to `8_192` bytes or running a no-op/self operation under tighter limits)
- THEN the operation returns `Err(PersistentIntSetError::ChunkLimit | PayloadLimit)` without modifying any retained snapshot, and valid conversions round-trip identically between `PersistentIntSet` and `FrozenIntSet`

### Requirement: Retained-version admission benchmark and curated metadata
`crates/frost-integer/benches/persistent_int_set.rs` SHALL compare `PersistentIntSet<K>` against flat `FrozenIntSet::chunked()` and `std::collections::BTreeSet` controls across snapshot clone, point insert/remove, 32-version branching history lifecycle, lookup, iteration, disjoint and overlapping set algebra, build, and explicit conversion, with every test and benchmark case curated in `catalog.json`, `bench-inventory.json`, and `bench-tags.json` (`0` unreviewed scaffolds).

#### Scenario: Admission benchmark lists cleanly and validates against BTreeSet oracle
- GIVEN `benches/persistent_int_set.rs` registered with `harness = false` and `required-features = ["persistent-int-set", "int-set"]`
- WHEN executed in `FROST_BENCH_LIST=1 FROST_BENCH_LIST_META=1` mode and in release timing mode
- THEN every case validates its exact `BTreeSet` oracle answer before timing, emits structured tag metadata, and passes `verification/catalog` inventory and curation checks
