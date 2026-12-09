---
id: FROST-ALG-EXOTIC
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Exotic frozen structures

Read [the formal model](formal-model.md), [value domains](domains.md),
[sets](sets.md), [maps](maps.md), [biMaps](bimaps.md), and
[intervals](intervals.md) first. This chapter specifies the exotic frozen
structures activated in Phases `E5` and `E6` under
[ADR-0020](../adr/0020-exotic-frozen-structures-activation.md). Package
boundaries and feature isolation are defined in [CRATES.md](../../../CRATES.md).

Status labels in this chapter:

- **Source-backed (Phase `E5`)**: implemented with `#![no_std]`, `alloc`, and
  `#![forbid(unsafe_code)]` across `crates/frost-trie`, `crates/frost-mphf`,
  `crates/frost-integer` (`succinct`), `crates/frost-interval` (`lpm`),
  `crates/frost-core::read`, and `crates/frost-collections`, and checked by
  finite models `T-FORMAL_MODELS-071` through `T-FORMAL_MODELS-076` plus
  per-crate verification suites.
- **Deferred (`[spike-required]`)**: `LpmPolicy::fast_ipv4()` stride-table
  acceleration for IPv4 longest-prefix matching remains unimplemented pending
  calibration.
- **Phase `E6`**: `FrozenStaticFunc<K, V>` in `frost-mphf` and approximate
  membership filters and `Prefiltered<F, C>` in `frost-filter`. The four
  finite-model cases complete the 10 registered exotic laws.

## 1. Taxonomy and semantic firewalls

Exotic frozen structures follow a strict three-bucket type-system partition so
specialized query semantics and approximate contracts cannot masquerade as
ordinary exact collections:

1. **Bucket 1 — Frozen-only Option A profiles (Source-backed, Phase `E5`).**
   `Prefix` (`frost-trie`), `Mphf` (`frost-mphf`), and `EliasFano`
   (`frost-integer/succinct`) implement `SetProfile<K>`, GAT `MapProfile<K>`,
   and `BimapSideProfile<K>`. None implements `MutableSetProfile`,
   `MutableMapProfile`, `MutableBagProfile`, `MutableMultimapProfile`,
   `BagProfile`, or `MultimapProfile`: instantiating any `Mutable*` family
   alias with `Prefix`, `Mphf`, or `EliasFano` fails at compile time with
   `E0277`. Adding these three bimap-side profiles alongside `Stored`,
   `Hashed<S>`, and `Encoded` expands composable `FrozenBimap` combinations to
   the `6 x 6 = 36` cross-crate matrix.
2. **Bucket 2 — Dedicated frozen query semantics.**
   `FrozenLpmSet<P>` and `FrozenLpmMap<P, T>` (`frost-interval/lpm`) and
   `FrozenRankSelectBitSet` (`frost-integer/succinct`) expose exact specialized
   semantics rather than Option A profile markers. On LPM tables,
   `SetContains<P>` tests exact canonical prefix membership while
   `contains_addr(&P::Addr)` tests longest-prefix address coverage; bounding an
   LPM collection by `SetContains<Ipv4Addr>` or `ValueRef<Ipv4Addr>` fails with
   `E0277`. Keyless `FrozenStaticFunc<K, V>` evaluates build keys through
   `StaticFunction`. Exact membership needs a key-verifying collection.
3. **Bucket 3 — Probabilistic filters and verified recovery.**
   Approximate membership filters use `MayContain`. A verified
   `Prefiltered<F, C>` pair preserves the exact reads of its frozen store.

Every Phase `E5` frozen exotic collection implements local `SnapshotValue`
(and every Phase `E5` exotic bimap side implements `SnapshotBimapSide`) so
whole-value publication via `SnapshotStore` works without coupling
`frost-concurrent` to any Tier 2 exotic crate.

## 2. Prefix tries (`Prefix` profile, `frost-trie`)

**Status: Source-backed (Phase `E5`).** Exposed through the facade at
`frost::prefix`, `frost::profile::Prefix`, and `frost::family::{FrozenPrefixSet,
FrozenPrefixMap, PrefixBimapSide}` under the `prefix` feature.

### 2.1 Carrier, keys and observations

Keys implement `PrefixKey` (`String`, `Box<str>`, `Vec<u8>`, `Box<[u8]>`, and
user newtypes constructed via `newtype_prefix_key!`), with borrowed query type
`PrefixQuery` (`str` or `[u8]`) and byte projection `PrefixBytes`. Every key is
ordered by its raw byte sequence `b(k) ∈ [0..=255]*`, including `0x00`, `0xFF`,
and the empty key `""` / `b""`.

Abstract state:

- `FrozenPrefixSet<K>` denotes a finite set `S` of distinct byte sequences in
  lexicographic byte order.
- `FrozenPrefixMap<K, V>` denotes a finite partial map `M` from distinct byte
  sequences to values `V`, stored in byte-lexicographic key order.
- `PrefixBimapSide<K>` pairs a shared prefix trie with inverse-lookup index
  arrays for `BimapEngine`.

Observations and zero-allocation queries (`PrefixCount`, `PrefixLookup`,
`PrefixMapLookup`, `SetContains`, `BatchContains`, `ValueRef`, `BatchValueRef`,
`Len`):

- `contains(&Q) -> bool`, `get(&Q) -> Option<&V>`
- `prefix_count(&Q) -> usize`: count of stored keys `k` such that `b(q)` is a
  byte prefix of `b(k)`. An empty query counts every key (`len()`). The query
  prefix need not be a stored key.
- `longest_prefix<'q>(&'q Q) -> Option<&'q Q>` and
  `longest_prefix_entry<'q>(&'q Q) -> Option<(&'q Q, &V)>`: longest stored key
  `k` whose bytes are a prefix of `b(q)`, borrowed as a prefix slice of `q`.
- `common_prefixes(&Q)` / `common_prefix_entries(&Q)`: every stored prefix of
  `q`, yielded in strictly ascending byte length from shortest to longest.
- `keys_with_prefix(&Q)` / `for_each_key_with_prefix` and
  `values_with_prefix(&Q) -> &[V]`: stored keys and contiguous value slice for
  all entries beginning with `q`, in ascending byte order, with
  `values_with_prefix(q).len() == prefix_count(q)`.
- `keys_set() -> FrozenPrefixSet<K>` and `map_values(f)`: O(1) trie-sharing
  projections via reference-counted `Shared` storage (`Arc` on pointer-atomic
  targets, `Rc` otherwise).

### 2.2 Representation invariants and construction

The engine stores a flat depth-first preorder compressed radix trie using `u32`
node/edge indices and one contiguous byte arena for edge labels.

- **Duplicate handling (`[SET-REP]`):** `FromIterator` collapses duplicate set
  keys and retains the last value for duplicate map keys, matching
  `BTreeSet`/`BTreeMap` semantics.
- **Checked sorted-unique construction:** `try_from_sorted_unique` validates
  strict byte ascending order before commitment and returns `Rejected<I,
  PrefixBuildError>` with the original non-`Clone` input intact and zero drops
  on unsorted or duplicate input.
- **Space bound:** On `hierarchical_urn_8k`, `FrozenPrefixSet::retained_bytes()`
  stays at or below `0.55x` of `Box<[String]>` retained bytes.

### 2.3 Prefix-trie law

`[PREFIX-COMMON]` **Byte-prefix oracle parity and UTF-8 boundary preservation.**
For every finite key collection `S` (or map `M`) and every query `q` —
including empty keys, `0x00`/`0xFF` bytes, non-terminal split nodes, and
queries terminating inside a compressed edge:

1. `contains(q)`, `get(q)`, `prefix_count(q)`, `longest_prefix(q)`,
   `longest_prefix_entry(q)`, `common_prefixes(q)`, `keys_with_prefix(q)`, and
   `values_with_prefix(q)` agree identically with a byte-ordered
   `BTreeSet<Vec<u8>>` / `BTreeMap<Vec<u8>, V>` oracle.
2. When `Q = str`, every stored key is valid UTF-8, so every returned prefix
   slice `p` of `q` satisfies `q.is_char_boundary(p.len())`; a trie split after
   a shared multi-byte UTF-8 lead byte never produces a partial code-point
   match.
3. For every map `M`, `M.values_with_prefix(q).len() == M.prefix_count(q)`,
   and `M.keys_set()` shares the trie allocation while comparing equal to any
   independently built set of the same keys.

**Evidence:** Finite model `T-FORMAL_MODELS-071`
(`crates/frost-core/verification/metadata/catalog.json`) and curated suite
`T-PREFIX-001`..`T-PREFIX-016`, `T-BIMAP-001`..`T-BIMAP-004`,
`T-ZERO_ALLOC-001` (`crates/frost-trie/verification/metadata/catalog.json`).

## 3. Succinct monotone sets and rank/select bitsets (`frost-integer/succinct`)

**Status: Source-backed (Phase `E5`).** Exposed through the facade at
`frost::succinct`, `frost::profile::EliasFano`, and
`frost::family::{FrozenEliasFanoSet, FrozenEliasFanoMap, EliasFanoBimapSide,
FrozenRankSelectBitSet}` under the granular `succinct` feature.

`succinct` is independent of `int-set`: enabling `succinct` alone pulls zero
`roaring` dependency and leaves `FrozenIntSet<K>`'s fixed four-variant
`Storage<W>` (`Sorted`, `Dense`, `Roaring`, `Chunked`) completely unchanged.
When both `succinct` and `int-set` are active, `try_from_int_set` and
`try_to_int_set` convert explicitly between `FrozenIntSet` and
`FrozenEliasFanoSet`.

### 3.1 `FrozenRankSelectBitSet` carrier, cap and probe model

Abstract state: a pair `(U, B)` where `U: u32` is the addressable universe
length (`universe_len() <= u32::MAX`) and `B ⊆ {0, …, U - 1}` is the finite set
of 1-bits (`cardinality() = |B|`).

- **Capacity cap:** Any construction requesting `universe_len > u32::MAX`
  (`4,294,967,295` bits) fails before allocation with `Err(CapacityExceeded)`,
  returning non-`Clone` input intact. All rank/select directories therefore stay
  strictly `u32` on both 32-bit and 64-bit targets.
- **Universe boundary:** Bits at positions `>= universe_len()` are never
  members; `rank1(pos)` and `rank0(pos)` clamp at `pos >= universe_len()`;
  `select1(i)` returns `None` for `i >= cardinality()`, and `select0(i)`
  returns `None` for `i >= universe_len() - cardinality()`.
- **Two-level aligned-superblock directory:** Superblocks span 512 bits
  (8 `u64` words). Select blocks group `S = 1,024` matching bits of a polarity
  (0 or 1). A select block is stored as **dense** iff
  `last_sb - first_sb + 1 <= 1,024` aligned 512-bit superblocks and **sparse**
  otherwise. Each block descriptor stores the block's exact starting bit
  position `pos_0`.
- **Probe-count definition and bounds:** A *probe* is any indexed read into
  stored arrays (`words`, `rank_superblocks`, `select{0,1}_blocks`,
  `select{0,1}_sparse`), exposed via `ProbeCounts` and `*_counted` methods:
  - `rank1` / `rank0`: at most **`9` probes** (`1` superblock read + `<= 8`
    word reads).
  - `select1` / `select0`: at most **`20` probes** (`2` probes in sparse blocks;
    `<= 2` descriptor/bound reads + `<= 10` superblock binary-search reads +
    `<= 8` word reads in dense blocks).
- **Space bound:** At most `1.21875 <= 1.25` bits per universe bit.

### 3.2 `EliasFano` carrier and observations

Keys satisfy `K: WordCodec<Word: MachineWord> + Copy` (`u8`, `u16`, `u32`,
`u64`, `i8`, `i16`, `i32`, `i64`, `usize`, `isize`, `bool`, `char`, and valid
`WordCodec` newtypes). Keys are shifted by `base = min(S)` using `u128`-safe
span arithmetic so `{0, u64::MAX}` cannot overflow.

Each key splits into `l = floor(log2(span / n))` packed low bits and a unary
high-bit stream indexed by `FrozenRankSelectBitSet` (`high_bits`). A
`FrozenEliasFanoMap<K, V>` stores values in ascending key-rank order with zero
extra rank bytes beyond the shared `FrozenEliasFanoSet<K>` (`keys_set()` is
O(1) shared). `try_from_sorted_unique` rejects unsorted, duplicate, non-round-tripping,
or cap-exceeding inputs with `Rejected<I, EliasFanoError>` intact and zero
drops; `FromIterator` sorts and deduplicates.

Space envelope: worst-case `<= 3.65625 + l <= 3.85 + l` bits/key across
arbitrary monotone distributions within the supported high-bits `u32::MAX` cap
(calibrated uniform corpora: `<= 6.8` bits/key at `gap16`, `l = 4`; `<= 10.8`
bits/key at `gap256`, `l = 8`).

### 3.3 Elias-Fano and rank/select law

`[EF-SELECT]` **Order-statistic parity, `u32::MAX` cap, and constant-probe
bounds.** For every finite sorted set `S` of keys with lossless `WordCodec`
encoding within the `u32::MAX` high-bits universe cap (including extrema
`{0, u64::MAX}`, all `MachineWord` widths, and clustered distributions such as
`n = 8,192`, `span = 32,767`):

1. `select(i) == Some(k_i)` for `0 <= i < |S|` and `None` for `i >= |S|`.
2. Strict-less rank: `rank(&x) == |{k ∈ S : k < x}|` for every `x` (present or
   absent), and `select(rank(&k)) == Some(k)` for every `k ∈ S`.
3. `next_geq(&x) == min {k ∈ S : k >= x}` and `prev_leq(&x) == max {k ∈ S : k <= x}`,
   returning `None` when the qualifying set is empty, and `contains(&x) == (x ∈ S)`.
4. Every `FrozenRankSelectBitSet` query stays within `<= 9` probes for `rank1`/`rank0`
   and `<= 20` probes for `select1`/`select0`, and any universe exceeding
   `u32::MAX` bits fails before allocation with `CapacityExceeded`.

**Evidence:** Finite model `T-FORMAL_MODELS-072`
(`crates/frost-core/verification/metadata/catalog.json`) and test suites
`T-ELIAS_FANO-001`..`T-ELIAS_FANO-016`, `T-RANK_SELECT-001`..`T-RANK_SELECT-010`,
`T-LIB-113`..`T-LIB-116` (`crates/frost-integer/verification/metadata/catalog.json`).

## 4. Minimal perfect hash collections (`Mphf` profile, `frost-mphf`)

**Status: Source-backed (Phase `E5`).** Exposed through the facade at
`frost::mphf`, `frost::profile::Mphf`, and `frost::family::{FrozenMphfSet,
FrozenMphfMap, MphfBimapSide}` under the `mphf` feature.

### 4.1 Carrier, index construction and observations

`MphfIndex` is a pure-`core` two-level skewed pilot-seed minimal perfect hash
function (`SipHash-1-3-128`, compact `u8` pilots, sorted `u32` overflow table,
excess-slot remap table) mapping a fixed build set `S` of `n` distinct keys
bijectively onto `{0, …, n - 1}`.

- **Deterministic construction:** `MphfPolicy` configures `seed`, `max_pilot`,
  and `max_retries` (defaults `DEFAULT_SEED`, `DEFAULT_MAX_PILOT`,
  `DEFAULT_MAX_RETRIES`). Construction detects duplicate keys
  (`MphfError::DuplicateKey`) and retry exhaustion
  (`MphfError::RetryExhausted`) before commitment, returning non-`Clone` inputs
  intact with zero drops via `Rejected<I, MphfError>`.
- **Exact key verification:** `FrozenMphfSet<K>` and `FrozenMphfMap<K, V>` pair
  a shared `MphfIndex` with the stored key table `Shared<MphfKeyTable<K>>` so
  every lookup verifies `stored_key.borrow() == query`, guaranteeing zero false
  positives.
- **Zero-copy projections and capabilities:** `FrozenMphfMap::keys_set()` and
  `map_values()` share the index and key table in O(1) without rebuilding.
  Collections implement `Len`, `SetContains<Q>`, `SetGet<Q>`, `BatchContains<Q>`,
  `ValueRef<Q>`, `LookupRef<Q>`, `BatchValueRef<Q>`, `Elements`, `Entries`, and
  `SnapshotValue` (with `MphfBimapSide<K>` implementing `SnapshotBimapSide`).
- **Logical equality:** Two `FrozenMphfSet` or `FrozenMphfMap` values compare
  equal iff they hold the same key set (and equal values per key), regardless
  of `MphfPolicy::seed` or input order.
- **Normative index space bounds:** `MphfIndex::bits_per_key()` stays at or
  below `3.8` bits/key at `n = 100,000` and `4.5` bits/key at `n = 1,000`.

### 4.2 Exact MPHF law

`[MPHF-EXACT]` **Minimal perfect bijection and exact key-verified parity.**
For every finite distinct key set `S` of cardinality `n` where `MphfIndex`
construction succeeds:

1. `index.slot(&k)` is a bijection from `S` onto `{0, …, n - 1}` (every slot
   in `0..n` is hit exactly once by keys in `S`, and `index.len() == n`).
2. For every query `q` (present or absent, owned or borrowed via `K: Borrow<Q>`),
   `FrozenMphfSet::contains(q)`, `SetGet::get(q)`, `FrozenMphfMap::get(q)`, and
   `LookupRef::get_key_value(q)` agree identically with `HashSet<K>` /
   `HashMap<K, V>`, with zero false positives on absent queries.
3. Duplicate keys and retry exhaustion return `Rejected` with the original
   non-`Clone` input intact and zero dropped elements.

**Evidence:** Finite model `T-FORMAL_MODELS-073`
(`crates/frost-core/verification/metadata/catalog.json`) and curated suite
`T-MPHF_CONFORMANCE-001`..`T-MPHF_CONFORMANCE-011`
(`crates/frost-mphf/verification/metadata/catalog.json`).

## 5. Canonical bit prefixes and longest-prefix matching (`frost-interval/lpm`)

**Status: Source-backed (Phase `E5`).** Exposed through the facade at
`frost::lpm` (`BitPrefix`, `BitWord`, `Ipv4Net`, `Ipv6Net`, `BitNet`,
`PrefixError`, `FrozenLpmSet`, `FrozenLpmMap`, `BatchLpm`, `LpmPolicy`,
`LpmBuildError`) under the granular `lpm` feature. Optional off-by-default
interop features `ipnet-2` and `cidr-0_3` re-export `frost::backend::{ipnet,
cidr}` and provide checked/masked conversions without entering default or
isolated `lpm` dependency graphs.

### 5.1 Canonical bit-prefix carrier

A canonical bit prefix `p = (addr, len)` over an `M`-bit address space
(`M = 32` for `Ipv4Net`, `M = 128` for `Ipv6Net`, `M = W::BITS` for
`BitNet<W>`) represents the contiguous address block

```text
⟦(addr, len)⟧ = { a : top len bits of a equal top len bits of addr }
```

subject to two canonicalization invariants:

1. `len <= M` (invalid lengths fail with `PrefixError::PrefixLenOutOfRange`).
2. Every host bit below the leading `len` bits is zero (non-zero host bits
   fail in `new()` with `PrefixError::HostBitsSet`; `new_masked()` clears host
   bits explicitly).

### 5.2 Patricia table observations and semantic firewall

`FrozenLpmSet<P>` and `FrozenLpmMap<P, T>` store a flat DFS-preorder compressed
Patricia trie with `u32` node indices and `parent` links (`LpmPolicy::compact()`;
`LpmPolicy::fast_ipv4()` stride-table acceleration is deferred `[spike-required]`).
Overlapping prefixes across `/0..=/M` coexist without overwriting each other;
exact duplicate prefixes keep the last value (`[SET-REP]`).

- **Exact prefix operations:** `contains(&P)` / `SetContains<P>`,
  `exact_match(&P) -> Option<&T>`, `subnets(&P)`, `supernets(&P)` (including
  for unstored query prefixes).
- **Address LPM operations:** `contains_addr(&P::Addr) -> bool`,
  `longest_match(&P::Addr) -> Option<(P, &T)>`, `all_matches(&P::Addr)` (strictly
  descending in `prefix_len`), and `BatchLpm` batch queries with pre-write
  output-slice length checks.
- **Type firewall:** `SetContains<P>` tests exact prefix membership only;
  bounding `FrozenLpmSet<Ipv4Net>` or `FrozenLpmMap<Ipv4Net, T>` by
  `SetContains<Ipv4Addr>` or `ValueRef<Ipv4Addr>` fails with `E0277`.
- **Interval compilation (`#[cfg(feature = "interval")]`):** Single-pass `O(N)`
  `compile_to_interval_set() -> FrozenIntervalSet<P::Addr>` and
  `compile_to_interval_map() -> FrozenIntervalMap<P::Addr, T>` (`T: Clone + Eq`,
  coalescing adjacent equal-value spans) flatten overlapping hierarchies into
  canonical disjoint interval collections.

### 5.3 Longest-prefix matching laws

`[LPM-CANON]` **Canonical prefix validity and explicit masking.**
Every constructed `BitPrefix` (`Ipv4Net`, `Ipv6Net`, `BitNet<W>`) satisfies
`prefix_len <= MAX_PREFIX_LEN` and zero host bits. Checked constructors (`new`,
`TryFrom` under `ipnet-2`) reject invalid prefix lengths and non-zero host bits
with `PrefixError`; masking constructors (`new_masked`, `from_ipnet_masked`)
zero host bits explicitly.

`[LPM-SPECIFICITY]` **Specificity order and overlapping hierarchy preservation.**
For every finite prefix table `R` and every address `a` and query prefix `q`
(whether `q` is stored or unstored):

1. `longest_match(&a)` returns the unique matching rule `(p, v) ∈ R` with
   maximal `p.prefix_len()`, or `None` when no stored prefix covers `a`.
2. `all_matches(&a)` yields every matching rule `(p, v) ∈ R` covering `a` in
   strictly descending `p.prefix_len()` order, with its first element equal to
   `longest_match(&a)`.
3. `exact_match(&q)`, `subnets(&q)`, and `supernets(&q)` preserve all
   coexisting overlapping rules without losing broader or narrower prefixes.

`[LPM-INTERVAL-PARITY]` **Exhaustive parity with compiled disjoint intervals.**
For every finite prefix table `R` (with `T: Clone + Eq` for maps) and every
address `a` in the address space:

```text
R.compile_to_interval_map().get(&a) == R.longest_match(&a).map(|(_, v)| v)
S.compile_to_interval_set().contains(&a) == S.contains_addr(&a)
```

and both agree with an independent linear maximal-`prefix_len` oracle,
preserving holes, address extrema (`0` and `MAX`), and coalesced equal-value
neighbors.

**Evidence:** Finite models `T-FORMAL_MODELS-074`, `T-FORMAL_MODELS-075`,
`T-FORMAL_MODELS-076` (`crates/frost-core/verification/metadata/catalog.json`)
and curated suite `T-LPM-001`..`T-LPM-008`, `T-LPM_ZERO_ALLOC-001`
(`crates/frost-interval/verification/metadata/catalog.json`).

## 6. Phase `E6` static functions and filters

### [STATIC-FUNC-DOMAIN] Keyless evaluation

Let `S` be the finite build domain and `f: S → V` the build mapping. A
`FrozenStaticFunc<K, V>` built from `f` returns `f(k)` for every `k ∈ S`.
The underlying minimal perfect hash bijects the build domain with the
value slots. The stored representation has values and an index. A key
outside `S` may select any value slot when the function is nonempty.
`StaticFunction` supplies evaluation. Exact verification of arbitrary keys
requires a collection that retains enough information to check membership.
The empty function has no value slots. Batch evaluation checks output length
before it writes any values.

### [FILTER-NO-FN] Inserted keys always yield a possible match

For every key `k` in the construction input, a successfully built filter
satisfies `may_contain(k) = true`. The same key and seed reproduce the digest
and the same probe locations. Equal keys and digest collisions can share
the construction work while preserving that observable result. This law
assumes the key's equality and hashing behavior remain stable.

### [FILTER-NON-SET] Possible membership

A negative answer excludes the key from the build set. A positive answer
permits membership and can also result from a digest collision or occupied
probe positions. `FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`,
`FrozenXor16`, and `FrozenBlockedBloom` expose `MayContain`. They have no
`SetContains` or `ValueRef` implementation and define no Option A profile.

### [PREFILTER-EXACT] Verified short-circuiting preserves exact reads

`Prefiltered<F, C>` verifies that the filter yields true for every key in
its immutable exact store. The filter must retain that coverage, and
borrowed spellings must probe with the same key equivalence as the store.
Under these conditions a filter negative can skip the exact read, and a
positive delegates to the store. Point and batch queries return the same
exact results. Use `inner()` for query relations outside this contract.
The pair implements `SnapshotValue` when both parts do.

## 7. Summary of registered exotic laws

| Law | Family / Package | Formal model | Crate verification suite |
| --- | --- | --- | --- |
| `[PREFIX-COMMON]` | `Prefix` (`frost-trie`) | `T-FORMAL_MODELS-071` | `T-PREFIX-001`..`016`, `T-BIMAP-001`..`004`, `T-ZERO_ALLOC-001` |
| `[EF-SELECT]` | `EliasFano`, `FrozenRankSelectBitSet` (`frost-integer/succinct`) | `T-FORMAL_MODELS-072` | `T-ELIAS_FANO-001`..`016`, `T-RANK_SELECT-001`..`010`, `T-LIB-113`..`116` |
| `[MPHF-EXACT]` | `Mphf` (`frost-mphf`) | `T-FORMAL_MODELS-073` | `T-MPHF_CONFORMANCE-001`..`011` |
| `[LPM-CANON]` | `BitPrefix` (`frost-interval/lpm`) | `T-FORMAL_MODELS-074` | `T-LPM-001`, `T-LPM-007`, `T-LPM-008` |
| `[LPM-SPECIFICITY]` | `FrozenLpmMap`, `FrozenLpmSet` (`frost-interval/lpm`) | `T-FORMAL_MODELS-075` | `T-LPM-002`..`005`, `T-LPM_ZERO_ALLOC-001` |
| `[LPM-INTERVAL-PARITY]` | LPM-to-interval bridge (`frost-interval/lpm`) | `T-FORMAL_MODELS-076` | `T-LPM-006` |
| `[STATIC-FUNC-DOMAIN]` | `FrozenStaticFunc` (`frost-mphf`) | `T-FORMAL_MODELS-077` | [Case selectors](proof-obligations.md#phase-e6-exotic-models) |
| `[FILTER-NO-FN]` | `MayContain` (`frost-filter`) | `T-FORMAL_MODELS-078` | [Case selectors](proof-obligations.md#phase-e6-exotic-models) |
| `[FILTER-NON-SET]` | `MayContain` (`frost-filter`) | `T-FORMAL_MODELS-079` | [Case selectors](proof-obligations.md#phase-e6-exotic-models) |
| `[PREFILTER-EXACT]` | `Prefiltered` (`frost-filter`) | `T-FORMAL_MODELS-080` | [Case selectors](proof-obligations.md#phase-e6-exotic-models) |

[Index](README.md) ·
[Proof obligations](proof-obligations.md) ·
[Rust integration](rust-integration.md) ·
[Terminology](terminology.md) ·
[Catalog](catalog.json)
