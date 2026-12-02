## Purpose

Define runtime-constructed minimal perfect hash sets, maps, and bimap sides under the exact `no_std + alloc` `Mphf` profile, strictly separated at compile time from keyless `FrozenStaticFunc<K, V>`.

## ADDED Requirements

### Requirement: Runtime-built exact Mphf profile with zero-copy keys_set and non-Clone recovery
`FrozenMphfSet<K>` (`FrozenSet<K, Mphf>` under `alloc`), `FrozenMphfMap<K, V>`, and `MphfBimapSide<K>` SHALL build under `no_std + alloc`, verify stored keys with zero false positives, satisfy `SetContains`/`ValueRef`/`LookupRef`/`Batch*`/`SnapshotValue`, project `keys_set()` zero-copy, reject duplicate keys or retry exhaustion returning non-`Clone` inputs intact with zero drops, and reject `Mutable*<_, Mphf>` (`E0277`).

#### Scenario: Exact Mphf N=0/1/multi lookups, duplicates, retry exhaustion, bimap, and Mutable E0277
- GIVEN `N = 0`, `N = 1`, and multi-key `FrozenMphfMap`/`FrozenMphfSet`, duplicate keys and forced retry-exhaustion over non-`Clone` `DropTracked` inputs, `FrozenBimap<u64, String, Encoded, Mphf>`, and `MutableSet`/`MutableMap<String, _, Mphf>`
- WHEN queried on hits/misses, projected via `keys_set()`, built on failure, and compiled
- THEN lookups match `HashMap` with 0 false positives, `keys_set()` shares storage with 0 allocs, bimap matches logical equality, failed builds return inputs intact with 0 drops, and `Mutable*` fail `E0277`

### Requirement: Keyless FrozenStaticFunc isolation via StaticFunction
`FrozenStaticFunc<K, V>` SHALL build under `no_std + alloc` (rejecting duplicates with non-`Clone` recovery), evaluate every build-set key to its exact `&V` via `StaticFunction<Q>::eval_unchecked_member` (panicking via `#[track_caller]` iff `is_empty()`), return `Option<&V>` via `eval_if_nonempty` (`None` iff empty), preflight batch lengths before writes, implement `SnapshotValue`, and fail `E0277` on exact map/set traits.

#### Scenario: FrozenStaticFunc empty/singleton/miss behavior, batch preflight, and full E0277 firewall
- GIVEN `N = 0`, `N = 1`, and multi-key `FrozenStaticFunc<String, u32>`, mismatched `eval_unchecked_member_ref_batch` output slices with sentinels, plus compile-fail probes against `ValueRef<str>`, `LookupRef<str>`, `SetContains<str>`, `Entries`, and `FrozenMapEngine` (with zero public marker projecting to `FrozenStaticFunc`)
- WHEN executed and compiled
- THEN `eval_unchecked_member` panics on `N = 0`, `eval_if_nonempty` returns `None` on `N = 0`, non-empty present keys return exact `&V`, non-empty misses return a stored `&V` without panic, batch mismatch panics before touching sentinels, and every exact trait probe fails `E0277`
