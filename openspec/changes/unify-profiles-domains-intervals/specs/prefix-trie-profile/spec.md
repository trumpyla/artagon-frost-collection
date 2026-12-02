## Purpose

Define exact byte and UTF-8 prefix sets, maps, and bimap sides under the `Prefix` profile, including zero-allocation prefix queries, duplicate-key rules, zero-copy key projection, `SnapshotValue`, and `fst-0_4` adapter coexistence.

## ADDED Requirements

### Requirement: Exact Prefix profile with zero-allocation prefix queries and SnapshotValue
`FrozenPrefixSet<K>`, `FrozenPrefixMap<K, V>`, and `PrefixBimapSide<K>` (`FrozenSet`/`Map<.., Prefix>` under `alloc`) SHALL provide zero-alloc exact lookup, `longest_prefix`, `common_prefixes`, `keys_with_prefix`, `values_with_prefix`, and `prefix_count` with UTF-8 boundary safety, `[SET-REP]` duplicate rules (`try_from_sorted_unique` rejecting duplicates), zero-copy `keys_set()`, `SnapshotValue`, and `Mutable*` `E0277`.

#### Scenario: Empty trie, empty key, binary bytes, in-edge prefixes, strict-prefix miss, and UTF-8 parity
- GIVEN `FrozenPrefixSet` and `FrozenPrefixMap` across `N = 0`, empty key `""`/`b""`, non-UTF-8 `[u8]` containing `0x00`/`0xFF`, overlapping scopes, unstored in-edge prefixes (`"foobar"` queried by `"foo"`), `"café"`/`"cafè"` near split codepoints, and duplicate keys
- WHEN queried via `contains`, `get_ref`, `longest_prefix`, `common_prefixes`, `keys_with_prefix`, `values_with_prefix`, `prefix_count`, and `keys_set()`
- THEN every result matches a `BTreeSet`/`BTreeMap` oracle (`get_ref("caf") == None` while `prefix_count("caf") == 2`), `&str` slices stay valid UTF-8, `keys_set()` shares storage with zero allocs, and queries allocate zero bytes

#### Scenario: Asymmetric Encoded-Prefix bimap, SnapshotValue, and MutableSet/MutableMap E0277
- GIVEN `FrozenBimap<UserId, String, Encoded, Prefix>`, `SnapshotStore::new`, and compile-fail probes for `MutableSet<String, Prefix>` and `MutableMap<String, u32, Prefix>`
- WHEN `get_by_right` / `inverse()` / `right_set()` execute and mutable probes compile
- THEN `FrozenBimap` matches logical equality, publishes in `SnapshotStore`, projects `right_set()` zero-copy, and both `MutableSet` and `MutableMap` fail with `E0277`

### Requirement: Additive coexistence with frost-adapters FstSet and FstMap
Enabling `prefix` SHALL leave `Frozen<FstSet<D>>`, `Frozen<FstMap<D>>` (`Frozen<Adapter<fst::*>>`), and all existing `Stored`/`Hashed` types unchanged in representation, bounds, and inference, and SHALL compile `prefix`-only under `no_std + alloc` on Cortex-M embedded targets without `fst`.

#### Scenario: Embedded prefix-only build compiles without fst
- GIVEN `--no-default-features --features prefix` targeting `thumbv7em-none-eabihf` and `thumbv6m-none-eabi`
- WHEN compiled and inspected with `cargo tree -e normal`
- THEN `FrozenPrefixSet<String>` and `FrozenPrefixMap<String, u32>` compile cleanly and `fst` is absent from the dependency graph

#### Scenario: Same-build TypeId identity under alloc,prefix matches Stored concrete engine
- GIVEN an `alloc,prefix` build referencing `Prefix` alongside `FrozenSet<String>` and `FrozenOrderedSet<String>`
- WHEN comparing `TypeId::of::<FrozenSet<String>>()` with `TypeId::of::<FrozenOrderedSet<String>>()`
- THEN both `TypeId` values are identical with unchanged bounds and inference

#### Scenario: Host std,prefix,fst-0_4 build preserves Frozen<FstMap<D>> adapter parity
- GIVEN host `std,fst-0_4` and `std,prefix,fst-0_4` builds evaluating `Frozen<FstMap<Vec<u8>>>` (`Frozen<Adapter<fst::Map<Vec<u8>>>>`) on a fixed key corpus
- WHEN queried via `LookupValue`, `FstFrozenExt::stream()`, and `core::any::type_name::<Frozen<FstMap<Vec<u8>>>>()`
- THEN both builds compile with identical adapter behavior and equal `core::any::type_name` output
