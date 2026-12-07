---
id: FROST-OPENSPEC-RESEARCH-EXOTIC-STRUCTURES
kind: research
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Promoted Research: Additive Exotic Frozen Structures Architecture (`E5`–`E6`)

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:prefix-trie-profile`, `@spec:mphf-and-static-functions`, `@spec:succinct-elias-fano`, `@spec:cidr-lpm-collections`, `@spec:probabilistic-filters` (`E5`–`E6`, rollback-isolated above `T45`)  
**Provenance Legend:**
- `[verified]` — Directly observed in repository source or empirically proven in the offline Rust `1.99.1` Edition `2024` exotic and `Layout F1a` labs (`evidence/tests/exotic-lab-probes.md`, `evidence/tests/f1a-topology-probes.md`, `evidence/benchmarks/exotic-lab-benchmarks.md`).
- `[proposed]` — Converged production architecture, trait signatures, memory layouts, `Layout F1a` crate mapping, and formal laws.
- `[spike-required]` — Bare-metal Cortex-M (`thumbv7em-none-eabihf`, `thumbv6m-none-eabi`) cross-builds, `LpmPolicy::fast_ipv4()` stride-table tuning, and dual-host (`aarch64` + `x86_64`) performance calibration.

---

## 1. Mission Alignment, Three-Bucket Taxonomy, and Sacred Invariants

### 1.1 Access-Control & OIDC/OAuth Workload Alignment

Frost serves read-mostly access-control engines and OIDC/OAuth servers (`feature/frost-interval d7f19c1:docs/design/decisions.md:443` `[verified]`) without bundling policy languages or durable databases. Five flagship exotic families address hot read-only workloads in pure `#![no_std] + alloc`, `#![forbid(unsafe_code)]`, zero-required-external-dependency Rust under **`Layout F1a`** Tier 2 crates:

| Access-Control / OIDC Workload | Exotic Family | `Layout F1a` Crate & Feature | Core Advantage Over `Stored` / `Hashed` |
|---|---|---|---|
| OIDC scope hierarchies, URL/API paths, RBAC path inheritance | **`Prefix`** (`FrozenPrefixSet`/`Map`/`PrefixBimapSide`) | `frost-trie` (`prefix`) | `O(\|q\|)` zero-alloc `longest_prefix`, `common_prefixes`, `keys_with_prefix`, contiguous `values_with_prefix -> &[V]`, `O(\|p\|)` `prefix_count`, shared prefix compression |
| Dynamic client registries, JWT `kid` tables, claim-to-enum dispatch | **`Mphf`** (`FrozenMphfSet`/`Map`/`MphfBimapSide`) + keyless **`FrozenStaticFunc<K, V>`** | `frost-mphf` (`mphf`) | Runtime-built `O(1)` 1-probe lookup, `~3.4` b/k index overhead; optional keyless `FrozenStaticFunc` omits stored key buffers completely |
| Monotone audit/event/session IDs, dense permission bitmaps, posting lists | **`EliasFano`** (`FrozenEliasFanoSet`/`Map`/`EliasFanoBimapSide`) + **`FrozenRankSelectBitSet`** | `frost-integer` (`succinct`, 0 `roaring`) | `<= 3.85 + l` b/k worst-case (`U <= u32::MAX`; `6.54–10.50` b/k lab uniform `[verified]`), `<= 20`-probe fully-counted `O(1)` `select`, `<= 9`-probe `rank`, `0` extra rank bytes on maps |
| IP allow/deny lists, tenant ingress perimeters, ASN/geo CIDR routing | **`FrozenLpmMap<P, T>`** / **`FrozenLpmSet<P>`** + `compile_to_interval_map()` | `frost-interval` (`lpm`, opt `interval` bridge) | Coexisting overlapping `/0..=/32` (`/128`) hierarchies (`all_matches`, `subnets`, `supernets`), plus `O(N)` flattening into `FrozenIntervalMap` (`2.59x` faster point lookup `[verified]`) |
| Token revocation denylists, negative-heavy lookup fast-reject gates | **`frost::filter`** (`BinaryFuse8/16`, `Xor8/16`, `BlockedBloom`) + non-mutating **`Prefiltered<F, C>`** | `frost-filter` (`filter`) | `9.34` b/k (`0.3900%` FPR, `4.37 ns` `[verified]`) or 1-cache-line blocked bloom fast-reject, composed soundly into exact non-mutating `SetContains`/`ValueRef` |

### 1.2 Three-Bucket Semantic Classification Principle (`[proposed]`)

A structure joins Option A (`FrozenSet<K, P>`, `FrozenMap<K, V, P>`, `FrozenBimap<L, R, PL, PR>`) **if and only if** its mathematical denotation is an exact finite set or finite partial function with zero false positives and zero false negatives:

| Bucket | Structures | Option A Participation | Required Compile-Time & Semantic Boundary |
|---|---|---|---|
| **Bucket 1 — Exact Option A Frozen-Only Profiles** | `Prefix`, `Mphf`, `EliasFano` | Implement generically workspace-sealed `SetProfile<K>`, GAT `MapProfile<K>`, `BimapSideProfile<K>` (expanding `FrozenBimap` to `6 x 6 = 36` pairs `[verified]` in `Layout F1a` lab). **NO** `Mutable*Profile` (`E0277`). | Exact `SetContains<Q>`, `ValueRef<Q>` (or `LookupRef<Q>`), `Batch*`, `Len`, local `SnapshotValue`/`SnapshotBimapSide`, and zero-copy `keys_set()`/`left_set()`/`right_set()` via `Shared`. |
| **Bucket 2 — Exact Dedicated Semantic Families** | `FrozenLpmMap<P, T>`, `FrozenLpmSet<P>`, `FrozenRankSelectBitSet`, keyless `FrozenStaticFunc<K, V>` | **Not** Option A profiles (`E0277` if passed as profile markers). First-class families in `frost::{lpm, succinct, mphf}`. | LPM preserves overlapping hierarchies (`SetContains<Ipv4Addr>`/`ValueRef<Ipv4Addr>` fail `E0277` `[verified]`); `FrozenRankSelectBitSet` separates `universe_len()` from `cardinality()`; keyless `FrozenStaticFunc` implements **`StaticFunction<Q>` ONLY** (`!ValueRef`, `!LookupRef`, `!SetContains`, `!Entries`, `!FrozenMapEngine` `E0277`; `4` prototype probes `[verified]`, `Entries`/`FrozenMapEngine` + zero public marker projection `[proposed]`). |
| **Bucket 3 — Probabilistic Approximate Filters + Non-Mutating Verified Exact Recovery** | `FrozenBinaryFuse8/16`, `FrozenXor8/16`, `FrozenBlockedBloom` + `Prefiltered<F, C>` | Filters are **NOT** profiles and **NEVER** implement `SetContains`/`BatchContains`/`SetGet`/`ValueRef`/`FrozenSetEngine`/`FrozenMapEngine` (`E0277`; `FrozenBinaryFuse8` `4` prototype probes `[verified]` in `exotic-lab-probes.md:59-62`; remaining `4` filter variants, `SetGet`/`FrozenSetEngine`/`FrozenMapEngine`, and per-cell positive-controlled fixtures **`[proposed]`** for `T63`). `Prefiltered<F, C>` restores exact traits only via verified non-mutating construction. | Honest `frost::read::MayContain<Q: ?Sized>` (`false` is exact, `true` is approximate; never sole auth basis); `0` false negatives (`[FILTER-NO-FN]`); `Prefiltered<F, C>` forbids `&mut C`/`DerefMut`/`write::*` and requires recursive `SnapshotValue` (`Mutable*` inner fails `E0277` `[verified]`). |

### 1.3 Sacred Invariants Across Phases `E5`–`E6`

1. **Crate-granular `CR-BOUND-3`:** `frost-trie`, `frost-mphf`, `frost-filter`, `frost-integer`, and `frost-interval` all enforce `#![forbid(unsafe_code)]`; bare `--features {prefix,mphf,succinct,lpm,filter}` pulls zero `frost-buf` (`[verified]` in `evidence/tests/f1a-topology-probes.md`).
2. **Strict `CR-DEP-1` feature additivity:** Enabling any exotic feature never alters existing types or `frost-adapters`'s `fst-0_4`, `phf-0_14`, `roaring-0_12`, or `fixedbitset-0_5`. Exotic features stay opt-in (never bundled into `advanced`).
3. **Fixed 4-variant `Storage<W>`:** `EliasFano` lives under `frost-integer/succinct` with **0 `roaring` dependency** (`[verified]`) and never enlarges `FrozenIntSet`'s `{Sorted, Dense, Roaring, Chunked}` enum.
4. **Zero-`frost-domain` leaf isolation:** `frost-trie`, `frost-mphf`, and `frost-filter` depend **solely on `frost-core` (`alloc`)** — zero `frost-domain`, zero external deps (`[verified]`).
5. **`PhantomData<K>` & `!Clone` honesty:** Every phantom-keyed engine stores `PhantomData<K>` (preserving `!Send`/`!Sync`) and preflights limits before moving `!Clone` payloads (`0` premature drops on `Rejected`).
6. **Rollback isolation:** Phases `E5`–`E6` (`T51`–`T65`) sit strictly above `T45` with zero mutations to `E0`–`E4`.

---

## 2. Detailed Flagship Family Specifications

### 2.1 Family 1: Compact Prefix & Radix Tries (`Prefix` Profile, `crates/frost-trie`)

- **Coexistence with `fst-0_4` (`frost-adapters`):** Preserves `fst-0_4` (`std`-only, `u64`-only values, upstream DFA/Levenshtein automata & mmap) untouched while providing a `#![no_std] + alloc`, `#![forbid(unsafe_code)]`, zero-external-dep, arbitrary-generic-`V` Option A profile.
- **Flat Edge-Arena DFS-Preorder Compressed Radix Trie (`[proposed]`, lab `[verified]`):**
  - Rejects Double-Array Trie (worst-case `O(N * |Σ|)` build on 256-byte alphabets, non-contiguous subtree values) and LOUDS succinct trie (no edge compression on long URL/OIDC paths).
  - Stores flat `nodes: Box<[RadixNode]>` (`edge_off: u32`, `edge_len: u16` splitting edges `> u16::MAX` into linked segments, `child_count: u16`, `child_off: u32`, `parent: u32`, `terminal_id: u32`, `first_term: u32`, `subtree_count: u32`), `edge_bytes: Box<[u8]>`, `child_bytes: Box<[u8]>` (linear scan `<= 16`, binary search `> 16`), and `child_nodes: Box<[u32]>`.
  - **DFS-preorder contiguous subtree values:** Every node `u`'s descendant values occupy `self.values[u.first_term .. u.first_term + u.subtree_count]`, delivering **`O(|prefix|)` zero-alloc `values_with_prefix(&Q) -> &[V]`** and **`O(|prefix|)` zero-alloc `prefix_count(&Q) -> usize`**, plus zero-alloc `longest_prefix` and `common_prefixes` returning slices borrowed directly from the caller's query (`&query[..matched_len]`).
  - **UTF-8 char-boundary safety (zero `unsafe`):** Internal edges may split mid-codepoint (`"café"` vs `"cafè"` share `0xC3`), which stays strictly internal; every terminal node matches an inserted valid UTF-8 `String`, guaranteeing `&query[..matched_len]` always lands on a valid UTF-8 boundary.
  - **`PrefixKey` & Ordering:** Built-in impls for `String`, `Box<str>` (`Query = str`), `Vec<u8>`, `Box<[u8]>` (`Query = [u8]`) plus `newtype_prefix_key!`. Byte lexicographic order agrees identically with `Ord` on `String`/`Vec<u8>`.
  - **`O(1)` key projection & Bimap:** `FrozenPrefixMap::keys_set()` clones `Shared<RadixTrie>`; `PrefixBimapSide<K>` pairs `Shared<RadixTrie>` with `rank_to_pair` and `pair_to_node` for `FrozenBimap<UserId, String, Encoded, Prefix>` (`[verified]`).
  - **Capability traits (`frost-core::read`, `T51`):** `dyn`-compatible `PrefixCount<Q: ?Sized>`, `PrefixLookup<Q: ?Sized>: SetContains<Q> + PrefixCount<Q>`, and `PrefixMapLookup<Q: ?Sized>: ValueRef<Q> + PrefixCount<Q>`.

### 2.2 Family 2: Runtime MPHF (`Mphf` Profile) & Keyless `FrozenStaticFunc<K, V>` (`crates/frost-mphf`)

- **Coexistence with `phf-0_14` (`frost-adapters`):** Preserves compile-time `phf-0_14` literals unchanged while adding runtime-built `#![no_std] + alloc`, `#![forbid(unsafe_code)]`, zero-dep minimal perfect hashing for dynamic OIDC/ACL reloads.
- **2-Level Pilot-Seed `MphfIndex` (`[proposed]`, core algorithm `[verified]` in exotic lab):**
  - Pure-`core` deterministic keyed 128-bit hash `(h1, h2)` (`K: Borrow<Q>`, `Q: ?Sized + Hash` -> zero-alloc `&str`/`&[u8]` probes).
  - Partitions `n` distinct keys into `B = ceil(n / lambda)` buckets via `fast_range(h1, B) = ((u128::from(h1) * (B as u128)) >> 64) as usize`, counting-sorts buckets descending, assigns `u8` pilots (`0..=254`, with `255` escaping to a compact `(bucket_idx -> u32)` overflow table), and deterministically retries seeds up to `MphfPolicy::max_attempts` (default `16`).
  - Preflights `n <= u32::MAX` and returns `Err(Rejected<Input, MphfBuildError>)` before moving `!Clone` payloads (`0` premature drops).
- **Mandatory Compile-Time Firewall — Verified `Mphf` vs Keyless `FrozenStaticFunc<K, V>`:**

| Aspect | Exact `Mphf` Profile (`FrozenMphfSet`, `FrozenMphfMap`, `MphfBimapSide`) | Keyless `FrozenStaticFunc<K, V>` (Dedicated Non-Map Family) |
|---|---|---|
| Stored keys | **YES** (`Shared<MphfKeyTable<K>>` in slot order; `O(1)` `keys_set()`) | **NO** (`{ index: MphfIndex, values: Box<[V]>, _key: PhantomData<K> }`) |
| Absent key $k \notin S$ | Compares `&keys[slot] == query` -> exact `false` / `None` (`0` FP `[verified]`) | Cannot detect absence -> returns memory-safe arbitrary `&values[slot]` |
| Option A profile traits | `SetProfile<K>`, GAT `MapProfile<K>`, `BimapSideProfile<K>` (frozen-only; `Mutable*` `E0277`) | **NONE** (`FrozenMapEngine` fails `E0277`; zero public marker `P` maps to `FrozenStaticFunc`) |
| Read traits | `SetContains`, `SetGet`, `BatchContains`, `Elements`, `LookupRef`, `ValueRef`, `BatchValueRef`, `Entries`, `Len` | **`StaticFunction<Q: ?Sized>` + `Len` ONLY**; **`ValueRef`/`LookupRef`/`SetContains`/`Entries`/`FrozenMapEngine` FAIL `E0277`** |
| `SnapshotValue` | Admitted (`FrozenMphf*` + `MphfBimapSide: SnapshotBimapSide`) | Admitted (`SnapshotValue`, structurally immutable) |

- **Exact Provenance Distinction on `StaticFunction<Q: ?Sized>`:**
  - **Production contract (`[proposed]`, `frost-core::read`, `T61`):** `dyn`-compatible `StaticFunction<Q: ?Sized>` exposes `#[track_caller] fn eval_unchecked_member(&self, key: &Q) -> &Self::Value` (**panics iff `is_empty()`**), non-panicking `fn eval_if_nonempty(&self, key: &Q) -> Option<&Self::Value>` (returns `None` iff `is_empty()`, and a stored `&V` without panicking when non-empty), and `#[track_caller] fn eval_unchecked_member_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [&'a Self::Value])` (pre-write length check).
  - **Exotic lab receipt (`[verified]` in `evidence/tests/exotic-lab-probes.md`):** Prototype lab verified the identical keyless representation, `E0277` exclusion from `ValueRef`/`LookupRef`/`SetContains`/`MapProfile`, and `21.32 ns` / `2.32x` footprint benchmark under the prototype method name `StaticFunction::eval_member`.

### 2.3 Family 3: Elias-Fano (`EliasFano` Profile) & `FrozenRankSelectBitSet` (`crates/frost-integer`, feature `succinct`)

- **Why Opt-In `EliasFano` Profile Beats a 5th `Storage<W>` Variant (`[proposed]`):**
  - Preserves `implementation-contracts.md`'s fixed 4-variant `Storage<W>` (`Sorted | Dense | Roaring | Chunked`) and `0` extra bytes on `FrozenIntSet<K>`.
  - Avoids expanding `Storage<W>` binary set algebra from `4x4 = 16` pairs to `5x5 = 25` pairs.
  - Bounds production `EliasFano` on **`K: WordCodec<Word: MachineWord> + Copy`** (`[proposed]`, automatically satisfied by every `K: IntKey`; exotic lab verified on `IntKey` `[verified]`) under granular `frost-integer/succinct` — pulling **ZERO `roaring`** (`[verified]` in `evidence/tests/f1a-topology-probes.md`), with an optional `#[cfg(feature = "int-set")]` bridge to `FrozenIntSet<K>`.
- **Shared Two-Level Dense/Sparse `FrozenRankSelectBitSet` Kernel (`#![forbid(unsafe_code)]` `[proposed]`):**
  - `{ bits: Box<[u64]>, universe_len: usize, ones: usize, rank_superblocks: Box<[u32]>, select1_blocks: Box<[u32]>, select1_sparse: Box<[u32]>, select0_blocks: Box<[u32]>, select0_sparse: Box<[u32]> }` with an explicit bounded-width cap **`universe_len <= u32::MAX`** (`4,294,967,295` bits; rejecting larger universes with typed `Err(CapacityExceeded)` returning non-`Clone` inputs intact so all directories stay strictly `u32` on 32-bit and 64-bit hosts, backed by a synthetic `u32::MAX` vs `u32::MAX + 1` layout boundary test).
  - Define a **probe** as every indexed read into stored arrays (`select{0,1}_blocks`, `select{0,1}_sparse`, `rank_superblocks`, `words`):
    - `rank1`/`rank0`: deterministic worst-case **`<= 9` probes (`O(1)`)** via 512-bit superblock prefix (`1` read) + `<= 8` `u64::count_ones()` words; clamps `pos >= universe_len()` to `cardinality()` / `universe_len() - cardinality()`.
    - `select1`/`select0`: Clark/DArray-style two-level dense/sparse directory (`S = 1024` matching bits per block; dense threshold defined strictly in aligned 512-bit superblocks: **`last_sb - first_sb + 1 <= 1,024` aligned superblocks** -> dense, `> 1,024` -> sparse), where `select{0,1}_blocks[b]` stores the block's exact starting bit position `pos_0` (so the `first_sb` fallback scans `<= 8` words from `pos_0` with `0` extra `rank_superblocks` reads). Sparse blocks read `1` block descriptor + `1` exact `u32` sparse offset = **`2` probes** (`< 0.0625` bits/universe-bit per polarity); dense blocks on `L = 1,024` aligned superblocks perform `<= 2` block descriptor/bound reads + `<= 10` `rank_superblocks` binary-search reads + `<= 8` word reads = **`<= 20` exact probes worst-case (`O(1)`**, immune to arbitrarily long opposite-bit runs!) + safe branch-free `select_in_word` (zero `unsafe`, zero `pdep`). Total worst-case space across the entire supported `U <= u32::MAX` domain is **`<= 1.21875 <= 1.25` bits/universe-bit** (`1.0 + 0.0625 + 0.03125 + 0.0625 + 0.0625`); out-of-range `select1`/`select0` returns `None`.
  - Exposed standalone as **`frost::succinct::FrozenRankSelectBitSet`** (`universe_len()` strictly distinct from `cardinality()`, `SetContains<usize>`, `ValueElements<Item = usize>`, `SnapshotValue`), filling the rank/select immutability gap of `fixedbitset-0_5`.
- **Base-Shifted `u128`-Safe `EliasFanoStorage<W: MachineWord>`:**
  - `base: u64 = w_0`, `span = u128::from(w_{n-1} - w_0) + 1` (handles full `{0, u64::MAX}` without `u64` wrap `[verified]`), `l = if n <= 1 { 0 } else { (span / (n as u128)).max(1).ilog2().min(63) as u8 }`.
  - Tightly bit-packed `low_bits: Box<[u64]>` (`read_low` spans at most 2 adjacent `u64` words with safe shifts) + unary `high_bits: FrozenRankSelectBitSet` (`high_bits.universe_len() <= u32::MAX`, returning typed `Err(CapacityExceeded)` above). Because `span / n` can reach `2^(l+1) - 1` (e.g., `n = 8,192, first = 0, last = 32,766, span = 32,767, l = 1` yields `24,576` raw high bits = `3.0` b/k), and `u32` directories remain bounded at `<= 1.21875x`, the **honest deterministic worst-case footprint** across the entire supported domain is **`<= 3.65625 + l <= 3.85 + l` b/k** (`n >= 8,192`), whereas calibrated uniform/monotone corpora (`span / n ≈ 2^l`) achieve `<= 6.8 b/k` (`gap16`, `l = 4`; lab `6.54–6.55`) and `<= 10.8 b/k` (`gap256`, `l = 8`; lab `10.50–10.53`).
  - **`FrozenEliasFanoMap<K, V>`** shares `Shared<EliasFanoStorage<K::Word>>` with **`0` extra rank-index bytes** and zero-copy `keys_set()`; `EliasFanoBimapSide<K>` decodes via fully-counted `<= 20`-probe `select(pair_to_rank[p])` without duplicating `Box<[K::Word]>`.
  - **Capability trait (`frost-core::read::RankSelect<K>`, `T51`):** strict-less `rank(x) == |{k < x}|`, `select`, `next_geq`, `prev_leq` (`Option::None` on OOB).

### 2.4 Family 4: CIDR / LPM (`FrozenLpmMap<P, T>`, `FrozenLpmSet<P>`, `crates/frost-interval`, feature `lpm`)

- **Why LPM Is a Dedicated Family Distinct from `FrozenIntervalMap`:** Overlapping `/0`, `/8`, `/16`, `/24`, `/32` (`/128`) rules coexist without overwriting (`exact_match(10.0.0.0/8)` stays present beneath `10.1.0.0/16`; `all_matches(10.1.2.3)` yields the complete descending-specificity audit chain; `subnets`/`supernets` traverse the prefix tree directly).
- **Canonical `BitPrefix` (`Ipv4Net`, `Ipv6Net`, `BitNet<W>`):**
  - Enforces `[LPM-CANON]`: `prefix_len <= MAX_PREFIX_LEN` and `(network_bits & host_mask) == 0`, handling `/0` safely without shift-by-width UB or debug overflow.
  - `new(addr, prefix_len)` rejects out-of-range lengths AND non-zero host bits; `new_masked(addr, prefix_len)` explicitly masks host bits; `host(addr)`, `default_route()`, and zero-`alloc` `to_interval() -> Interval<Addr>` provided.
  - Optional off-by-default interop features (`T55`, keeping `lpm` itself zero-dep): `ipnet-2` (`TryFrom<ipnet::Ipv{4,6}Net>` rejecting non-zero host bits + explicit `from_ipnet_masked`) and `cidr-0_3` (`cidr/no_unsafe`, infallible `From` round-trips).
- **Flat DFS-Preorder Compressed Patricia Layout:**
  - `LpmNode<B> { prefix_bits: B, prefix_len: u8, left: u32, right: u32, parent: u32, value_idx: u32, subtree_end: u32 }`.
  - Every query is zero-alloc: `longest_match` (1 XOR + `leading_zeros()` per node), `exact_match`, `all_matches` (upward `parent` links, zero fixed stack buffer), `subnets` (contiguous slice `nodes[u..subtree_end]`), `supernets`, and `BatchLpm<P>` (pre-write equal-length panic check).
  - Unambiguous trait boundary: `FrozenLpmSet<P>` implements `SetContains<P>` (exact prefix membership) and `contains_addr(&P::Addr)` (LPM coverage); `SetContains<Ipv4Addr>` and `ValueRef<Ipv4Addr>` fail `E0277` (`[verified]`).
  - Optional `LpmPolicy::fast_ipv4()` stride-8/16 root jump table (`[spike-required]`); default `LpmPolicy::compact()` keeps zero stride overhead.
- **`O(N)` `compile_to_interval_map()` & `compile_to_interval_set()` (`#[cfg(feature = "interval")]`):**
  - Single iterative DFS walk (`[Frame; 129]` stack, zero sorting, zero recursion) emitting covered intervals and parent-inherited gaps in strictly ascending address order and coalescing adjacent equal `T` runs (`T: Clone + Eq`). Verified 100% parity across `10,200+` overlapping IPv4 rules (`25,000+` probe IPs, **`2.59x` faster** point lookup) and `1,000+` IPv6 rules (`[verified]`).

### 2.5 Family 5: Probabilistic Filters & Non-Mutating Verified `Prefiltered<F, C>` (`crates/frost-filter`, feature `filter`)

- **Compile-Time Non-Set Firewall (`[FILTER-NON-SET]`):** Approximate filters NEVER implement `SetContains`, `BatchContains`, `SetGet`, `ValueRef`, `FrozenSetEngine`, or `FrozenMapEngine` (`E0277`, with zero public marker projecting to any filter; `FrozenBinaryFuse8` 4 prototype probes `[verified]`, remaining cells `[proposed]` in `T63`). They implement **`frost-core::read::MayContain<Q: ?Sized>`** (`dyn`-compatible: `may_contain`, `may_contain_ref_batch`, `may_contain_batch`, `false_positive_bound`, `exact_len` counting distinct logical keys **retained before 64-bit hash-digest deduplication**) + `SnapshotValue`. *Model-based FPR scope & rustdoc security notice:* `false_positive_bound()` is a model-based theoretical bound assuming distinct uniform 64-bit digests independent of `FilterPolicy.seed` (constant-`Hash` collisions preserve `exact_len` and `0` FN with higher empirical FPs documented separately from `random_u64` calibration); public rustdoc on `MayContain` and every filter type documents the secret-seed recommendation and exact-store verification requirement for untrusted authorization inputs (verified via `make docs` + seed-independent corpus calibration).
- **Safe `#![forbid(unsafe_code)]`, Zero-Dep Filter Suite (`crates/frost-filter`):**

| Concrete Type | Safe Representation | Target Bits/Key | Theoretical FPR | Cache Lines / Probe | Build Fallibility |
|---|---|---:|---:|---:|---|
| `FrozenBinaryFuse8<K>` | 3-wise Binary Fuse peeling, `Box<[u8]>` | `~9.04` (`9.34` lab `100k` `[verified]`) | `1/256 ≈ 0.391%` (`0.3900%` lab `[verified]`) | `3` | Bounded deterministic retry (`FilterPolicy`) |
| `FrozenBinaryFuse16<K>` | 3-wise Binary Fuse peeling, `Box<[u16]>` | `~18.08` | `1/65536 ≈ 0.0015%` | `3` | Bounded deterministic retry |
| `FrozenXor8<K>` | 3-partition Xor peeling, `Box<[u8]>` | `~9.84` (stronger for `n < 4k`) | `1/256 ≈ 0.391%` | `3` | Bounded deterministic retry |
| `FrozenXor16<K>` | 3-partition Xor peeling, `Box<[u16]>` | `~19.68` | `1/65536 ≈ 0.0015%` | `3` | Bounded deterministic retry |
| `FrozenBlockedBloom<K>` | `#[repr(align(64))] struct CacheBlock([u64; 8])` in `Box<[CacheBlock]>` | `~10–12` (`p0 = 0.9597%` at `10 b/k, k=7`; `p0 = 0.4079%` at `12 b/k, k=8`) | Symmetric 512-bit uniform-block Poisson/binomial inclusion-exclusion (`k` distinct bits without replacement per block for insert & query) | **`1`** (single line) | Rejects invalid FPR params (`<= 0.0`, `>= 1.0`, `NaN`); infallible on valid params |

  - Record logical `exact_len` before pre-peeling `hashes.sort_unstable(); hashes.dedup();` so duplicate inputs and 64-bit hash collisions neither cause peeling loops nor under-report `exact_len`, while preserving `0` false negatives (`[FILTER-NO-FN]`).
  - `n == 0` returns `false` on every query (`false_positive_bound() == 0.0`); small `n` (`1..128`) clamps segment length safely (`>= 4`, power-of-2).
- **Non-Mutating Verified-Construction Exact Recovery (`Prefiltered<F, C>`):**
  - Struct `Prefiltered<F, C>` keeps private fields unbounded (so `Prefiltered<_, MutableOrderedSet<_>>` remains nameable for recursive `SnapshotValue` `E0277` tests), **no unverified `from_parts`**, and **MUST NOT expose `&mut C`, `DerefMut`, or `write::*`** (only read-only `&F`/`&C` inspection and consuming `into_inner(self) -> (F, C)`). Verified constructors (`try_build_set(exact, policy)`, `try_build_map(exact, policy)`, `try_from_parts_checked(filter, exact)`) and filter-short-circuiting exact read impls require **`C: SnapshotValue`** (workspace-sealed structural immutability, statically blocking mutable/shared-handle interior-mutable `C` with `E0277`). `try_from_parts_checked` verifies `filter.may_contain(k)` for every key in `exact` under a shared key-equivalence contract (rejecting any exact key probing `!filter.may_contain(k)` with `Err(Rejected)` and `0` premature drops, while sound false-positive coverage on omitted keys remains valid; unverified query families delegate directly to `C`).
  - Restores exact `SetContains<Q>`, `BatchContains<Q>`, `ValueRef<Q>`, `LookupRef<Q>`, `BatchValueRef<Q>`, `Len`, `Elements`, `Entries`, and enforces recursive `SnapshotValue` (`impl<F: SnapshotValue, C: SnapshotValue> SnapshotValue for Prefiltered<F, C> {}`; wrapping `MutableOrderedSet` fails `E0277` `[verified]`).

---

## 3. Secondary Candidate Dispositions (Go / Defer Matrix `[proposed]`)

| Candidate | Disposition | Engineering Rationale |
|---|---|---|
| **`StaticBitSet` / `RankSelect` (`FrozenRankSelectBitSet`)** | **GO (`E5`, `frost-integer/succinct`)** | Already built as `EliasFano`'s `high_bits` kernel; closes `fixedbitset-0_5`'s rank/select gap while preserving `universe_len` vs `cardinality` honesty (`docs/design/decisions.md:118`) and avoiding `bitvec` (`485` unsafe, `RUSTSEC-2020-0007`). |
| **`SegmentTree` / Sparse Table (RMQ)** | **DEFER (Post-`E6` / `E7+`)** | Requires a new `Semigroup`/`Monoid`/`IdempotentSemigroup` trait hierarchy outside Frost's access-control/OIDC mission; all audited crates are `std`-only. If needed later, build natively in a standalone crate using `vers-vecs` (`BinaryRmq`/`FastRmq`) as algorithmic reference. |
| **`KdTree` / `RTree` (Spatial Indexes)** | **DEFER / OUT OF SCOPE** | Metric-space float distances conflict with withholding `RealF32`/`RealF64`; discrete multi-attribute policy regions are served by `ProductRegion`/`ProductSet`. If geofencing is later requested, prefer an optional `rstar-0_14` adapter (`#![no_std] + alloc`, `#![forbid(unsafe_code)]`, `MIT OR Apache-2.0`, MSRV `1.90`) inside `frost-adapters`. |

---

## 4. Ten Exotic Formal Laws (`docs/design/algebra/catalog.json` `[proposed]`)

| Law ID | Phase / Task | Observable Contract | Wrong-Definition Mutant Control |
|---|---|---|---|
| `[PREFIX-COMMON]` | `E5` / `T52`, `T56` | `longest_prefix`, `common_prefixes`, `keys_with_prefix`, `values_with_prefix`, and `prefix_count` match `BTreeSet`/`BTreeMap` byte-prefix semantics with valid UTF-8 slices on `str` | Off-by-one edge length or returning non-terminal internal prefix |
| `[MPHF-EXACT]` | `E5` / `T54`, `T56` | `MphfIndex` is a bijection on `0..n`; `FrozenMphfSet`/`Map` verify stored keys so hits/misses match `HashSet`/`HashMap` with `0` false positives | Skipping stored-key verification on lookup |
| `[STATIC-FUNC-DOMAIN]` | `E6` / `T62`, `T64` | Every `k` in build domain evaluates to exact `&V`; `eval_unchecked_member` panics iff empty (`eval_if_nonempty` returns `None`); non-empty misses return a stored `&V` without panic; fails `E0277` for `ValueRef`/`LookupRef`/`SetContains`/`Entries`/`FrozenMapEngine` | Wrong slot mapping or leaking `ValueRef` impl |
| `[EF-SELECT]` | `E5` / `T53`, `T56` | `select(i) == Some(k_i)`, strict-less `rank(x) == \|{k < x}\|`, `next_geq(x)` / `prev_leq(x)` / `contains(x)` match `BTreeSet` across `{0, u64::MAX}` & `n=8192/span=32767` with `U <= u32::MAX` (`CapacityExceeded` above) and fully-counted `<= 20`-probe `select*` / `<= 9`-probe `rank*` | Dropping `base` offset or off-by-one `select0` bucket start |
| `[LPM-CANON]` | `E5` / `T55`, `T56` | Every `BitPrefix` satisfies `prefix_len <= MAX_PREFIX_LEN` and zero host bits; `new()` rejects non-zero host bits while `new_masked()` masks explicitly | Accepting unmasked host bits in `new()` or shifting by 32/128 on `/0` |
| `[LPM-SPECIFICITY]` | `E5` / `T55`, `T56` | `longest_match` returns maximal-`prefix_len` matching rule; `all_matches` descends strictly in `prefix_len`; `exact_match`/`subnets`/`supernets` preserve coexisting hierarchy | Returning shallowest match or overwriting parent rule on child insert |
| `[LPM-INTERVAL-PARITY]` | `E5` / `T55`, `T56` | `lpm.compile_to_interval_map().get(&a) == lpm.longest_match(&a).map(\|(_, v)\| v)` and `lpm_set.compile_to_interval_set().contains(&a) == lpm_set.contains_addr(&a)` match an independent linear max-prefix oracle | Omitting parent-inherited gap between two child subnets |
| `[FILTER-NO-FN]` | `E6` / `T63`, `T64` | For every inserted key `k` (including duplicate inputs and boundary hashes), `filter.may_contain(&k) == true` (`0` false negatives) with `exact_len` retained pre-dedup | Skipping hash deduplication before peeling or wrong XOR segment index |
| `[FILTER-NON-SET]` | `E6` / `T63`, `T64` | Every approximate filter fails `E0277` when bounded by `SetContains`, `BatchContains`, `SetGet`, `ValueRef`, `FrozenSetEngine`, or `FrozenMapEngine` | Implementing `SetContains` on a filter type |
| `[PREFILTER-EXACT]` | `E6` / `T64` | Verified `Prefiltered<F, C>` (`C: SnapshotValue` on constructors and short-circuit reads) equals `C` on every owned/borrowed `contains`/`get_ref`/`Batch*` query; rejects mutable/shared-handle `C` and `&mut C`/`DerefMut`/`write::*` (`E0277`); `try_from_parts_checked` rejects any negative-probing exact key; `SnapshotValue` requires both `F` and `C` frozen | Unverified `from_parts`, omitting `C: SnapshotValue`, or exposing `&mut C` mutation |
