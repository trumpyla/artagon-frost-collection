## Purpose

Define the opt-in `no_std + alloc`, zero-`roaring` `EliasFano` monotone succinct profile (`Set`, `Map`, `EliasFanoBimapSide`) and standalone `FrozenRankSelectBitSet` with deterministic constant probe bounds while preserving `FrozenIntSet`'s four-variant `Storage<W>`.

## ADDED Requirements

### Requirement: Opt-in EliasFano profile with strict-less rank, bimap side, and zero roaring
Under `frost-integer/succinct` (`no_std + alloc`, zero `roaring`), `FrozenEliasFanoSet<K>`, `FrozenEliasFanoMap<K, V>`, and `EliasFanoBimapSide<K>` (`K: WordCodec<Word: MachineWord> + Copy`) SHALL provide zero-alloc `contains`, strict-less `rank(x) == |{k < x}|`, `select`, `next_geq`, `prev_leq` (`None` when out of range), zero-copy `keys_set()`, and `SnapshotValue` across `0..=u64::MAX`.

#### Scenario: EliasFano boundaries, OOB queries, zero-copy keys_set, and bimap side match oracle
- GIVEN `N = 0`, singleton, random, clustered, `n = 8,192 / span = 32,767`, and `{0, u64::MAX}` inputs frozen into `FrozenEliasFanoSet`, `FrozenEliasFanoMap`, and `EliasFanoBimapSide`
- WHEN `contains`, strict-less `rank`, `select` (in-range and OOB), `next_geq`, `prev_leq`, `keys_set()`, and `SnapshotStore::new` execute
- THEN queries match `BTreeSet`/`BTreeMap` with `None` on OOB and zero allocs, `keys_set()` shares storage zero-copy, and `succinct` pulls zero `roaring`

### Requirement: EliasFano constructor rules, Mutable E0277, and unchanged 4-variant Storage
`EliasFano` constructors SHALL reject unsorted or duplicate inputs in `try_from_sorted_unique` returning non-`Clone` inputs intact with zero drops, sort and deduplicate in `from_iter` (`[SET-REP]`), reject `Mutable*<_, EliasFano>` with `E0277`, and leave `FrozenIntSet<K>`'s four-variant `Storage<W>` completely unchanged.

#### Scenario: EliasFano duplicate/unsorted handling, Mutable E0277, and Storage<W> invariance
- GIVEN unsorted and duplicate inputs to `try_from_sorted_unique` (with non-`Clone` payloads) and `from_iter`, `FrozenIntSet<u64>`, and compile-fail probes for `MutableSet<u64, EliasFano>` and `MutableMap<u64, u32, EliasFano>`
- WHEN constructed, compared, and compiled
- THEN `try_from_sorted_unique` returns inputs untouched with 0 drops, `from_iter` deduplicates per `[SET-REP]`, `Storage<W>` stays 4-variant, and both `Mutable*` probes fail `E0277`

### Requirement: Standalone FrozenRankSelectBitSet with bounded-probe rank and select
`FrozenRankSelectBitSet` SHALL distinguish `universe_len()` (`<= u32::MAX`, returning typed `CapacityExceeded` above) from `cardinality()`, iterate `values()`, exclude bits `>= universe_len()`, clamp `rank*`, return `None` on OOB `select*`, execute `rank*` in `<= 9` and two-level `select*` in `<= 20` fully-counted array probes without `unsafe`, and implement `SnapshotValue`.

#### Scenario: Rank and select match bit-scan oracle with fully-counted probe bounds and u32::MAX limit
- GIVEN `FrozenRankSelectBitSet` values across universes `0`, `1`, `64`, `65`, `512`, `4096`, and `1_048_576` exercising dense `1,024`-superblock 8th-word hits, sparse `1,025`-superblock transitions in both polarities, a linear-scan negative control, and a synthetic layout check across `u32::MAX` vs `u32::MAX + 1`
- WHEN instrumented `rank1`, `rank0`, `select1`, `select0`, `cardinality()`, and `values()` execute (including `pos >= universe_len()` and OOB `select`)
- THEN every answer matches a bit-array oracle, clamped/OOB semantics hold, fully-counted probes stay `<= 9` (`rank*`) and `<= 20` (`select*`), the linear-scan control fails, and `u32::MAX + 1` returns typed `CapacityExceeded`
