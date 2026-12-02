## Purpose

Define observable fiber semantics, counting contracts, Boolean relation composition, two-sided uniqueness, logical equality, cross-crate `3x3` core and `6x6` exotic bimap pairs, and conflict recovery for multimaps and bimaps.

## ADDED Requirements

### Requirement: Absent-iff-empty multimap fibers with distinct Seq and Set semantics
`FrozenMultimap<K, V, P>` SHALL preserve per-key value order and duplicates, whereas `FrozenSetMultimap<K, V, P>` SHALL store strictly ascending deduplicated per-key values (`V: Ord`). Both SHALL omit empty fibers, expose zero-alloc `&[V]` slice lookups, report `distinct_keys_len()` and `total_values_len()`, and reject `Intervals` with `E0277`.

#### Scenario: FrozenMultimap preserves order and duplicates while FrozenSetMultimap deduplicates
- GIVEN entries `(k, 2), (k, 1), (k, 2)` frozen into `FrozenMultimap` vs `FrozenSetMultimap` across `Stored`, `Hashed`, and `Encoded`
- WHEN `get_values(&k)` is queried
- THEN `FrozenMultimap` returns `&[2, 1, 2]` (`total_values_len() == 3`) and `FrozenSetMultimap` returns `&[1, 2]` (`total_values_len() == 2`), both with `distinct_keys_len() == 1`

#### Scenario: Removing final value removes key group and Intervals fails E0277
- GIVEN a `MutableMultimap<String, u32>` or `MutableSetMultimap<String, u32>` with one value for `"k"` and a type `FrozenMultimap<u32, String, Intervals>`
- WHEN the value is removed and frozen, or the `Intervals` alias is compiled
- THEN `"k"` is absent with `distinct_keys_len() == 0` and `Intervals` fails with `E0277` referencing `FrozenIntervalTree`

### Requirement: FrozenSetMultimap Boolean relation composition
`FrozenSetMultimap<A, B, P1>::compose` with `&FrozenSetMultimap<B, C, P2>` (`Stored`, `Hashed<S>`, `Encoded`) SHALL compute the Boolean relational join `{(a, c) | exists b: (a, b) in R and (b, c) in S}`, deduplicating multiple intermediate paths into strictly ascending `C` fibers and omitting keys with no matching image.

#### Scenario: SetMultimap composition matches independent relational join across duplicate and empty paths
- GIVEN `R: FrozenSetMultimap<A, B, P1>` and `S: FrozenSetMultimap<B, C, P2>` containing diamond paths (`a -> {b1, b2} -> c`), unmatched `a` keys, and empty operands across `Stored`, `Hashed`, and `Encoded`
- WHEN `R.compose(&S)` executes
- THEN output fibers match an independent relational-join oracle with deduplicated ascending `C` slices and zero empty fibers

### Requirement: Core 3x3 composable asymmetric bimaps with logical equality and zero-alloc inverse
`FrozenBimap<L, R, PL, PR>` SHALL support all nine ordered `(PL, PR)` pairs from `{Stored, Hashed<S>, Encoded}` (including custom stateful hashers and non-`Clone` endpoints on `Stored`/`Hashed` sides), define `PartialEq`/`Eq` by logical pair-set equality independent of insertion order, provide zero-allocation `inverse()` swapping sides in place, and reject `Intervals` sides (`E0277`).

#### Scenario: All nine core bimap pairs preserve logical equality, stateful hashers, and zero-alloc inverse
- GIVEN all 9 ordered `(PL, PR)` pairs over `{Stored, Hashed<CustomS>, Encoded}` using valid `Copy` `IntKey` types on `Encoded` sides and non-`Clone` trackers on `Stored`/`Hashed` sides in two insertion orders, plus `FrozenBimap<u32, u32, Intervals, Stored>`
- WHEN compiled, compared for equality, and inverted via `inverse()`
- THEN all 9 pairs compile and match logical pair equality across insertion orders, `inverse()` swaps sides with zero heap allocations and matching lookups, and `Intervals` fails `E0277`

### Requirement: Strict bimap conflict rejection and non-Clone union ownership recovery
`BimapEngine::try_from_pairs` and `try_from_pairs_with` SHALL reject left-only (`LeftConflict`), right-only (`RightConflict`), and simultaneous or exact-duplicate (`BothConflict`) conflicts with exact input-index witnesses and zero drops. `try_union` and `try_union_owned` SHALL reject true left, right, and crossed conflicts with zero drops while succeeding on equal logical pairs retaining left representatives.

#### Scenario: Constructor conflicts, union conflicts, and compatible equal-pair union left-rep retention
- GIVEN non-`Clone` `DropTracked`/`RepKey` inputs triggering `LeftConflict`, `RightConflict`, constructor exact-duplicate `BothConflict`, simultaneous/crossed `BothConflict` (in `try_from_pairs` and `try_union_owned`), and identical plus equal-but-distinct logical pairs in borrowed `try_union` and consuming `try_union_owned`
- WHEN each constructor or union executes
- THEN every conflict returns exact conflicting indices and original inputs intact with zero premature drops, while both compatible `try_union` and `try_union_owned` succeed retaining left-operand representatives

### Requirement: Additive E5 6x6 cross-crate bimap composition
When Phase `E5` exotic profiles (`prefix`, `mphf`, `succinct`) are enabled, `FrozenBimap<L, R, PL, PR>` SHALL support all `6 x 6 = 36` ordered `(PL, PR)` pairs across `{Stored, Hashed<S>, Encoded, Prefix, Mphf, EliasFano}` (`Hashed<S>` pairs requiring `std`) with zero inter-engine crate dependencies, logical equality, zero-alloc `inverse()`, and `SnapshotStore` admission.

#### Scenario: All 36 ordered E5 bimap pairs pass conformance, inverse, and SnapshotStore publication
- GIVEN all `36` ordered `(PL, PR)` pairs across `{Stored, Hashed<S>, Encoded, Prefix, Mphf, EliasFano}` (including `Encoded x Prefix` and `EliasFano x Mphf`) under `std,int-set,succinct,prefix,mphf,arc-swap-1`
- WHEN constructed via `try_from_pairs`, compared across insertion orders, inverted via `inverse()`, and published via `SnapshotStore::new`
- THEN all `36` pairs pass directional lookups, logical equality, zero-alloc `inverse()`, and `SnapshotStore` admission
