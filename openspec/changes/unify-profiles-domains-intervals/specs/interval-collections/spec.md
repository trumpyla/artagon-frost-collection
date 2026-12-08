## Purpose

Specify canonical disjoint interval sets and maps, unwind-safe mutable updates, overlapping interval trees, Allen's 13-relation algebra, regions, and the integer-interval conversion bridge.

## ADDED Requirements

### Requirement: Canonical disjoint interval sets, zero-slack collapse, and phase-split unwind safety
Disjoint interval sets SHALL satisfy Boolean algebra, nine-bound construction, `hull`/`gap`/two-piece `difference`, and minimal maximal-run invariants; collapsing 100,000 contiguous inputs MUST retain slack `<= 256 B` above one run. Planning panics (`Ord`/`Eq`/`Clone`) MUST preserve pre-commit contents; deferred `Drop` panics MUST leave committed contents valid with zero double drops.

#### Scenario: Collapsing 100,000 intervals drops slack and phase-split unwind preserves invariants
- GIVEN 100,000 contiguous intervals coalesced into one `FrozenIntervalSet` run, nine-bound/hull/gap/two-piece difference cases, and mutable updates injecting planning panics (`Ord`/`Eq`/`Clone`) separately from deferred `Drop` panics
- WHEN retained bytes, operations, and caught unwinds are checked
- THEN retained storage is within `256 B` of one run, interval ops match finite point oracles, planning panics preserve pre-commit contents, and deferred `Drop` panics leave committed contents valid with zero double drops

### Requirement: Canonical FrozenIntervalMap coalescing and RawIntervalMap isolation
`FrozenIntervalMap<V, T>` SHALL enforce adjacent-inequality canonicality so structural `==` matches pointwise denotation modulo `T: Eq`, retaining the left representative on adjacent equal merges. `try_from_disjoint` SHALL require `T: Eq` and return non-`Clone` inputs intact with zero drops on overlap. Uncoalesced `!Eq` or custom-equivalence segments SHALL live exclusively in `RawIntervalMap<V, T>` with `normalize()`.

#### Scenario: Coalesced try_from_disjoint, left-rep retention, overlap recovery, and RawIntervalMap::normalize
- GIVEN adjacent equal non-`Clone` `RepKey` entries `[(0..5, v1), (5..10, v2)]`, an overlapping non-`Clone` input, and an uncoalesced `RawIntervalMap` built via `from_entries_by`
- WHEN built via `try_from_disjoint` vs `from_entries`, and when `RawIntervalMap::normalize()` executes
- THEN `try_from_disjoint` and `normalize()` equal `from_entries` retaining left representative `v1`, and overlapping input returns untouched with zero premature drops

### Requirement: Overlapping IntervalTree mutation, FrozenIntervalTree queries, and freeze-thaw stability
Mutable `IntervalTree<V, T>` SHALL assign duplicate intervals distinct `EntryId`s, ignore empty inserts, and remove only the addressed ID. `FrozenIntervalTree<V, T>` SHALL preserve `(EntryId, interval, payload)` across freeze/thaw, reject inputs exceeding an injectable cap returning payloads intact with 0 drops, and run `stab`, `overlapping`, `contained_in`, and `containing` with 0 allocs within `design/03-domains-encoded-and-intervals.md` §4.2 comparison bounds.

#### Scenario: IntervalTree IDs, injectable cap recovery, bounded comparisons, and zero-alloc queries
- GIVEN an `IntervalTree` receiving duplicate intervals, an empty insert, a single remove-by-ID, non-`Clone` inputs exceeding a configured test cap, and `MeasuredKey` trees at `N = 1,000` and `N = 10,000`
- WHEN frozen, thawed, and queried via `stab`, `overlapping`, `contained_in`, and `containing` including empty queries
- THEN empty insert returns `Ok(None)` unchanged, remove deletes only one ID, cap overflow returns inputs intact with 0 drops, `overlapping(∅)=∅`, `contained_in(∅)=∅`, `containing(∅)=all`, IDs survive freeze/thaw, queries allocate zero bytes, and comparisons satisfy `design/03-domains-encoded-and-intervals.md` §4.2 bounds

### Requirement: Allen 13-relation carrier classification, converse involution, and abstract composition
`Interval::relate` SHALL return `None` on empty operands and exactly one of 13 `Relation` variants on every nonempty extensional carrier pair (distinguishing singleton `Meets` from point overlap and treating `Unbounded` equal to `Included(MIN)`/`Included(MAX)`). `Relation::converse` SHALL match reversal and be involutive; `Relation::compose` SHALL match an independent 6-endpoint abstract oracle across all 169 cells.

#### Scenario: Carrier classification edge cases, converse involution, and 169-cell abstract compose oracle
- GIVEN empty intervals, singleton intervals on discrete and dense carriers, bounded-extrema vs `Unbounded` cuts, and all 169 `Relation` pairs
- WHEN evaluating `Interval::relate`, `Relation::converse`, and `Relation::compose`
- THEN empty pairs yield `None`, singleton and extrema-cut classifications match exact cut semantics, `relate(b, a) == Some(r.converse())`, converse is involutive, and all 169 abstract cells match the 6-endpoint oracle with bit-flip controls failing

### Requirement: Regions and dense OutOfUniverse witnesses
`CyclicSet` (including wraparound intervals), `ProductSet` (eliding empty fibers prior to moving payloads), and `DownSet`/`UpSet` SHALL match finite membership oracles. `Scoped::try_in_universe` SHALL return an `Interval<V>` witness valid even on unbounded `DenseDomain` universes.

#### Scenario: Cyclic wraparound, ProductSet empty-fiber elision, and unbounded dense OutOfUniverse
- GIVEN finite-domain `CyclicSet` with wraparound arcs, `ProductSet` inputs containing empty fibers plus an overlapping non-`Clone` error control, `DownSet`/`UpSet`, and unbounded dense `all() \ ((-inf, x] | [y, +inf))`
- WHEN membership, construction, and `try_in_universe` execute
- THEN regions match finite oracles, empty fibers are elided on success while overlap errors return all inputs with 0 premature drops, and `OutOfUniverse` returns `(x, y)`

### Requirement: Bounded discrete integer-interval bridge with zero-alloc rejection
Under `interval` and `int-set`, `from_int_set` and `try_to_int_set(IntBridgePolicy)` (`K: IntKey + DiscreteDomain + BoundedDomain`) SHALL stream runs uniformly without specialization, round-trip `char` across `'\u{D7FF}'..='\u{E000}'` without UTF-16 surrogates, and reject `0..=u64::MAX` over borrowed cuts with zero heap allocations or reallocations.

#### Scenario: Char surrogate bridge round-trip and zero-alloc u64::MAX rejection
- GIVEN `FrozenIntSet<char>` containing `'\u{D7FF}'` and `'\u{E000}'`, and `FrozenIntervalSet::<u64>::all()` with a finite `IntBridgePolicy`
- WHEN `from_int_set` and `try_to_int_set` execute
- THEN `char` round-trips as one span with 2 members and 0 surrogates, and `u64::all()` fails with `allocations == 0` and `reallocations == 0`
