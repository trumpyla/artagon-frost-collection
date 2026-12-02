## Purpose

Define `frost-core`-owned sealed `SnapshotValue` admission across decoupled engine crates, zero-engine-dependency `frost-concurrent` snapshot publication under `arc-swap-1`, recursive wrapper sealing, facade-only forgery rejection, and atomic CAS semantics.

## ADDED Requirements

### Requirement: Decoupled frost-core SnapshotValue admission and recursive core wrappers
`frost-concurrent` SHALL have `frost-core` as its sole workspace normal dep (zero engine/adapter deps; optional external backends via features; `SnapshotStore` gated on `arc-swap-1`). `SnapshotStore<T: SnapshotValue>` SHALL admit structurally immutable frozen engines, `Frozen<Adapter<B>>`, cross-crate `BimapEngine`, and frozen regions, and enforce recursive `SnapshotValue` on `ProductRegion`, `ProductSet`, and `Scoped`.

#### Scenario: Zero-engine-dep frost-concurrent admits frozen engines and rejects mutables in frost-collections tests
- GIVEN `cargo tree -p frost-concurrent -e normal` (bare and with `arc-swap-1`/`dashmap-6`/`scc-3`/`crossbeam-skiplist-0_1`), plus `frost-collections` admission tests passing core Tier 2 frozen types, `Frozen<Adapter<B>>`, `FrozenBimap`, mutable types, `RawIntervalMap`, and wrapped mutables (`ProductRegion`/`ProductSet`/`Scoped`) to `SnapshotStore::new`
- WHEN checked and compiled alongside a facade-only downstream forgery probe
- THEN `frost-concurrent` has zero non-`frost-core` workspace normal deps, all frozen types publish, and every mutable, `RawIntervalMap`, wrapped mutable, or facade-only forgery fails `E0277`

### Requirement: Atomic conditional publication, retry identity, and reader retention
`SnapshotStore::publish_if_current` SHALL compare allocation identity (`Arc::ptr_eq`, rejecting distinct allocations with equal values) and return `Err((input, observed))` without `Clone` on failure; `update` SHALL retry its closure on contention and return the displaced version; retained reader guards and inner-`Arc` projections SHALL remain valid across updates and store drop.

#### Scenario: Distinct equal-value Arc CAS failure, forced update retry, and reader retention
- GIVEN a `SnapshotStore` holding a non-`Clone` frozen collection and a second distinct `Arc` allocation containing an equal logical value
- WHEN `publish_if_current` is invoked with that distinct equal-value `Arc` as `expected`, `update` hits a forced contention retry, and readers retain older guards and inner-`Arc` projections across store drop
- THEN `publish_if_current` fails returning `(input, observed)` untouched with zero drops, `update` re-invokes its closure and returns the displaced version, and retained guards and projections stay identical
