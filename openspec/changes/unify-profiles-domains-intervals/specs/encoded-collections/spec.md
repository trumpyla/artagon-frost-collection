## Purpose

Define observable lookup, zero-copy key projection, forced-layout parity, non-Clone rejection recovery, and overflow-safe bag algebra contracts for integer-encoded sets, maps, bags, multimaps, and bimap sides (plus generic `Stored`/`Hashed` bags).

## ADDED Requirements

### Requirement: Zero-copy key projection and forced-layout observable parity
`FrozenMap<K, V, Encoded>`, `FrozenBag<K, Encoded>`, `FrozenMultimap<K, V, Encoded>`, `FrozenSetMultimap<K, V, Encoded>`, and `EncodedBimapSide<K>` SHALL project their key or support set to an equal `FrozenSet<K, Encoded>` sharing underlying storage with zero heap allocations. Every budget-eligible forced layout SHALL agree on every hit, miss, ordinal, hash, and batch output slot.

#### Scenario: Forced layouts agree across all five encoded families with zero-copy projection
- GIVEN identical inputs frozen into `FrozenMap`, `FrozenBag`, `FrozenMultimap`, `FrozenSetMultimap`, and `EncodedBimapSide` under each budget-eligible forced layout (`SortedZeroCost`, `DenseSuperblocks`, `ChunkedDirectory`)
- WHEN queried via scalar lookup, batch lookup, and `keys_set()` / `support()` / `left_set()`
- THEN every lookup, ordinal, hash, and batch slot matches a `BTreeMap`/`BTreeSet` oracle and projections share storage identity with zero heap allocations

### Requirement: Recoverable non-Clone validation across codec, budget, and capacity failures
Fallible encoded constructors SHALL reject invalid decodes, non-canonical codes, order violations, lossy collisions, overflow, and memory-budget or staging-layout failures (including empty eligibility sets when caps exclude all layouts) with typed errors while returning the exact caller input in original order with zero premature drops and zero leaked zero-count entries.

#### Scenario: Invalid codec, staging limit, or empty-eligibility budget failure preserves non-Clone input
- GIVEN `Vec<(K, DropTrackedNonClone)>` or bag counts containing zero-count entries plus a bad decode, non-canonical code, collision, staging-layout limit, or cap rejecting all layouts
- WHEN construction fails
- THEN `Err(Rejected)` returns all original elements in original order with zero premature drops and zero dropped zero-count entries

### Requirement: Generic bag multiplicity summing, five canonical ops, and u64 overflow safety
`FrozenBag<K, P>` (`Stored`, `Hashed<S>`, `Encoded`) and `MutableBag<K, P>` (`Stored`, `Hashed<S>`) SHALL sum duplicates, omit zeros on success, report per-key and total counts as `u64`, and provide `sum`, `max_union`, `intersection`, `difference`, and `absolute_difference`. On `u64` overflow, `Stored`/`Hashed<S>` builders SHALL return `BagCountOverflow`, `Encoded` builders SHALL return `IntBagBuildError::Count(BagCountOverflow)`, and borrowed ops SHALL return `BagCountOverflow`.

#### Scenario: Valid bag algebra omits zeros and matches multiplicity oracle across profiles
- GIVEN inputs with duplicate keys and zero-count entries built into `FrozenBag` (`Stored`, `Hashed`, `Encoded`) and `MutableBag` (`Stored`, `Hashed`)
- WHEN running `sum`, `max_union`, `intersection`, `difference`, and `absolute_difference`
- THEN zero-count entries are absent after construction and all five operations match a `BTreeMap<K, u64>` multiplicity oracle

#### Scenario: Construction, per-key sum, and aggregate max_union u64 overflows return typed BagCountOverflow
- GIVEN (1) consuming construction input `[(k1, u64::MAX), (k2, 1)]`, (2) valid bags `[(k, u64::MAX)]` and `[(k, 1)]` under borrowed `sum`, and (3) valid bags `[(k1, u64::MAX)]` and `[(k2, 1)]` under borrowed `max_union`
- WHEN executed in debug and release builds across `Stored`, `Hashed<S>`, and `Encoded`
- THEN `Stored`/`Hashed<S>` consuming construction returns `Err(Rejected { error: BagCountOverflow, .. })` and `Encoded` general fallible construction returns `Err(Rejected { error: IntBagBuildError::Count(BagCountOverflow), .. })` carrying the caller input intact with 0 drops, and both borrowed binary ops return `Err(BagCountOverflow)` (shared Tier 1 `frost_core::BagCountOverflow`) with operands unchanged

#### Scenario: Encoded bag builder distinguishes key codec or budget failures from count overflow
- GIVEN an `Encoded` bag construction input containing an invalid codec, lossy collision, staging overflow, or budget-exceeded layout alongside valid counts and zero-count entries
- WHEN building `FrozenIntBag` through the fallible policy constructor
- THEN construction returns `Err(Rejected { error: IntBagBuildError::Keys(IntSetError), .. })` preserving every original input element in input order with 0 premature drops
