---
id: FROST-OPENSPEC-RESEARCH-PROFILE-TYPE-SYSTEM
kind: research
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Promoted Research: Option A Profile Type System, Composable Bimaps, and Ranked Encoded Storage Decisions

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:profile-type-system`, `@spec:encoded-collections`, `@spec:multimap-bimap-collections`, `@spec:workspace-architecture`, `@spec:concurrent-snapshots` (`E0`–`E4`, scaling bimaps to `6x6` in `E5`)  
**Provenance Legend:**
- `[verified]` — Directly observed in repository source (`crates/`, `docs/`, `Makefile`) or strictly-graded offline `rustc 1.99.1` Edition `2024` lab probes and benchmarks (`evidence/tests/core-lab-probes.md`, `evidence/tests/f1a-topology-probes.md`, `evidence/benchmarks/core-lab-benchmarks.md`).
- `[proposed]` — Converged target production workspace contract under `Layout F1a`.
- `[spike-required]` — Dual-host (`aarch64` + `x86_64`) cold-cache calibration (`T33`) and bare-metal Cortex-M (`thumbv7em-none-eabihf`, `thumbv6m-none-eabi`) cross-builds.

---

## 1. Why Concrete-First Option A (`A3-Hybrid`) Beats `P = Auto` / `Preferred`

Early storage-selection experiments on stable Rust `1.99.1` (`[verified]`) established that an `Auto`-defaulted selector (`type FrozenSet<K, P = Auto> = ...`) hits an insoluble trilemma without unstable specialization:

1. **Overlapping blanket conflict (`E0119` `[verified]`):** Defining both `impl<K: Ord> Select<K> for Auto` and `impl<K: IntKey> Select<K> for Auto` fails with `E0119` on stable Rust.
2. **Orphan-rule lockout for third-party keys (`E0117` `[verified]`):** Listing concrete types (`impl Select<String> for Auto`) alongside `impl<K: IntKey> Select<K> for Auto` makes arbitrary downstream `K: Ord` types (`uuid::Uuid`, `CustomerKey`, `(String, u32)`) unusable with `FrozenSet<K>`, because orphan rules forbid downstream `impl Select<Uuid> for Auto`.
3. **Feature-additivity violation (`CR-DEP-1` `[verified]`):** Changing `FrozenSet<u32>` from `Stored` (lending `&u32` via `Elements`) to `Encoded` (yielding `u32` by value via `ValueElements`) when an unrelated crate in Cargo's graph enables `int-set` silently breaks callers borrowing `&u32`.

**Option A (`P = Stored` default, `alloc`-gated) solves all three permanently (`[proposed]`, core mechanics `[verified]`):**
- In every build enabling `alloc`, `FrozenSet<K>` is **always** `FrozenSet<K, Stored>` (`FrozenOrderedSet<K>`) across every feature combination (`alloc`, `std`, `alloc,int-set`, `alloc,interval`, `alloc,prefix`, `alloc,mphf`, `alloc,succinct`, `alloc,lpm`, `alloc,filter`, `--all-features`). In isolated specialized builds without the facade `alloc` feature (`int-set`/`interval`/`prefix`/`mphf`/`succinct`/`lpm`/`filter` activate internal `frost-core/alloc` and, for domain-backed engines, `frost-domain/alloc` without enabling facade `frost-collections/alloc`), facade `alloc`, `frost-stored`, and `frost-buf` stay absent and consumers use concrete engine types (`FrozenIntSet<K>`, `FrozenPrefixSet<K>`, etc.) and explicit profile trait projections.
- Every `K: Ord` works out of the box with zero trait registration.
- Specialized engines are selected explicitly via zero-cost profile tokens owned by their respective Tier 2 crates (satisfying RFC 2451: `Stored`/`Hashed<S>`/`Inline<N>`/`AdaptiveOrderedProfile`/`AdaptiveHashProfile<S>` + all `P = Stored` aliases in `frost-stored`; `Encoded`/`EliasFano` in `frost-integer`; `Intervals` in `frost-interval`; `Prefix` in `frost-trie`; `Mphf` in `frost-mphf`).
- **Concrete-first positioning:** Concrete crate-owned engine structs (`FrozenOrdered*`, `FrozenHash*`, `FrozenInt*`, `FrozenInterval*`, `RawIntervalMap`, `FrozenVec`, `InlineFrozenVec`, `AdaptiveFrozenHashMap`, `BimapEngine`, and mutable counterparts) remain first-class public types owning constructors, inherent methods, rustdoc, local `SnapshotValue` impls, and framework adapters (`serde-1`, `borsh-1`, `schemars-1`, `rayon-1`, `arbitrary-1`). Option A family aliases layer cleanly over them with zero runtime cost.

---

## 2. Elimination of Alternative Option A Encodings (`A1` vs `A2` vs `A3-Wrapper` vs `A3-Hybrid`)

| Criterion | `A1`: Bounded Projected Alias (`impl<K: Ord> SetProfile<K> for Stored`) | `A2`: Nominal Wrapper (`struct FrozenSet<K, P = Stored>(P::Frozen)`) | `A3-Wrapper`: `struct SetRepr<R>(R)` + Alias | **`A3-Hybrid` (Selected)**: Unbounded-Default Projected Alias + Concrete Engine ADTs + Sealed Profile Algebra + Capability Traits |
|---|---|---|---|---|
| **Lifetime covariance (`&'static str -> &'a str`)** | Covariant (`[verified]`) | **Fails (`BORROWCK`)** — `K` inside `P::Frozen` is invariant (`[verified]`) | Covariant when `P` is concrete (`[verified]`) | **Covariant** across all concrete profiles (`Stored`, `Hashed<S>`, `Multimap`, both sides of `FrozenBimap`) (`[verified]`) |
| **Unbounded struct fields (`struct S<K>(FrozenSet<K>)`)** | Fails **`E0277`** unless `S<K: Ord>` (`[verified]`) | Requires `P: SetProfile<K>` on `S` | Clean if unbounded | **Zero bounds required on `S<K>`** across all 10 `Stored`/`Hashed` `Set`/`Map`/`Bag`/`Multimap`/`Bimap` fields (`[verified]`) |
| **Fixed-profile inference (`fn f<K: Ord>(&FrozenSet<K>)`)** | Risks `E0283` waiting on `K: Ord` | Infers `(K, P)` | Same as `A1` | **Infers `K`/`V`/`S` cleanly (`0` `E0283`)** across `Stored`, `Hashed<S>`, `Encoded`, `Intervals` (`[verified]`) |
| **Cross-crate inherent methods (`intervals()`, `keys_set()`)** | Full inherent APIs in owning crate | **Blocked (`E0116`)** (`[verified]`) | **Blocked (`E0116`)** (`[verified]`) | **Full inherent APIs in each Tier 2 crate** (`frost-stored`, `frost-integer`, `frost-interval`, `frost-trie`, `frost-mphf`) (`[verified]`) |
| **Cross-crate profile impls (RFC 2451)** | Legal via local marker token | Legal for trait impl, blocked on inherent methods | Legal for trait impl, blocked on inherent methods | **100% RFC 2451 legal** and workspace-sealed via `frost_core::__private::sealed` (`[verified]`) |
| **Local `SnapshotValue` & framework adapters** | Direct on concrete engines | Leaks `where P::Frozen: Serialize` | Leaks `where R: Serialize` | **Direct on concrete engines** with zero wrapper forwarding (`[verified]`) |

**Generic-`P` Variance Boundary (`[verified]` in `evidence/tests/core-lab-probes.md`):** Covariance holds for every **concrete** profile, whereas a generic-`P` projection `<P as SetProfile<&'a str>>::Frozen` is invariant in `'a` (`fn shorten<'a, P: SetProfile<&'static str> + SetProfile<&'a str>>` fails **`E0284`**; HRTB `P: for<'x> SetProfile<&'x str>` fails **`BORROWCK`**). Simultaneous generic `(K, P)` functions hit `E0283` (`[verified]`) and instead bound on capability traits (`&impl SetContains<Q>`, `&impl ValueRef<Q>`, `&impl BagCount<Q>`, `&impl MultimapSliceRef<Q>`, or `&dyn ...`).

**Constructor Call-Path Ergonomics (`[verified]`):** Bare `FrozenSet::from_iter_sorted(...)` fails `E0599` on an unparameterized projected alias, whereas `FrozenSet::<_>::from_iter_sorted(...)`, `FrozenSet::<_, Encoded>::from_keys(...)`, `.collect::<FrozenSet<_>>()`, `.into()`, `.compact()`, `try_freeze_with(policy)`, and concrete constructors (`FrozenOrderedSet::from`, `FrozenIntervalSet::of`, `FrozenIntSet::try_from_iter`) all compile cleanly. No duplicate `frost::set`/`frost::map` helper modules are added.

---

## 3. Exact `A3-Hybrid` Profile Algebra, GAT Proof, and `22`-Trait `frost-core` Seal Inventory

### 3.1 Decisive GAT Proof for `MapProfile<K>` and `MultimapProfile<K>` (`[verified]`)

Empirical Rust `1.99.1` probes compared GAT `MapProfile<K>::Frozen<V>` against non-GAT `MapProfileKV<K, V>::Frozen`:
- Generic heterogeneous-value map combinators (`join_same_profile<E: FrozenMapEngine, V2>`) **PASS** across `Stored`, `Encoded`, and `Intervals` under GAT `MapProfile<K>` and **FAIL `E0277`** under non-GAT `MapProfileKV<K, V>` (`[verified]`).
- `MutableMapProfile<K>::Mutable<V>` also works cleanly as a GAT because every mutable map struct in Frost — including `IntervalMap<V, T>` — places **zero bounds on `V`/`T` on the struct declaration** (`T: Eq` lives solely on coalescing methods).
- `MultimapProfile<K>` carries both GAT projections (`type Frozen<V>; type FrozenSet<V>;`) and `MutableMultimapProfile<K>` carries (`type Mutable<V>; type MutableSet<V>;`), keeping `SeqMultiMap` (`FrozenMultimap<K, V, P>`) and `SetMultiMap` (`FrozenSetMultimap<K, V, P>`, strictly sorted per-key `V: Ord` slices) distinct as required by `docs/design/algebra/multimaps.md`.
- Reverse injective traits (`FrozenSetEngine`, `FrozenMapEngine`) compile with **zero `E0391`/`E0275` cycles** (`[verified]`).

### 3.2 Adaptive Profile Coexistence (`[verified]`)

Distinct ZST profile tokens **`AdaptiveOrderedProfile`** and **`AdaptiveHashProfile<S = RandomState>`** avoid colliding with existing non-generic `Copy + Eq + Hash` value policy structs **`AdaptiveOrdered { pub sorted_max: usize }`** and **`AdaptiveHash { pub linear_max: usize }`**:
- `AdaptiveHash::default()`, `AdaptiveHash::linear_up_to(4)`, and `map.freeze_with(AdaptiveHash::default())` continue to compile with zero `E0282` (`[verified]`).
- `FrozenMap<K, V, AdaptiveOrderedProfile>` resolves to `FrozenOrderedMap<K, V>` (`TypeId` identical to `FrozenMap<K, V, Stored>`, canonical `FrozenMapEngine::Profile = Stored`, `thaw()` returns `MutableOrderedMap<K, V>`).

### 3.3 Complete `22`-Trait `frost-core` Workspace-Convention Seal Inventory (`frost_core::__private::sealed`)

Every frozen AND mutable profile trait carries its own generic per-`(marker, K)` supertrait inside `frost_core::__private::sealed` with **identical bounds to its public impl** — blocking forgery by **facade-only downstream crates depending solely on `frost-collections`** (`impl SetProfile<Local> for Encoded`, `impl MutableSetProfile<LocalIntKey> for Encoded`, `impl SetProfile<Local> for Hashed<LocalS>`, and `impl MapProfile<Local> for Intervals` fail with **`E0277`**, `8/8` core + `4/4` `F1a` + `5/5` exotic seal probes `[verified]`):

| Seal Group | Count | Traits in `frost_core::__private::sealed` | Privacy & Enforcement Receipt |
|---|---:|---|---|
| Serde adapter seals (`serde.rs`) | `2` | `StrictEntries`, `SortedUniqueCanonical` *(distinct seal for `adapters::serde::sorted_unique::Canonical<'de>`)* | Hidden from facade (`E0433` `[verified]` for `StrictEntries`; `SortedUniqueCanonical` `[proposed]`); keeps `StrictEntries` and `sorted_unique::Canonical` decoupled across `frost-stored`/`frost-integer`/`frost-interval`. |
| Generic per-`(marker, K)` profile seals | `10` | `SetProfile<K>`, `MutableSetProfile<K>`, `MapProfile<K>`, `MutableMapProfile<K>`, `BagProfile<K>`, `MutableBagProfile<K>`, `MultimapProfile<K>`, `MutableMultimapProfile<K>`, `BimapSideProfile<K>`, `SeqProfile<T>` | Identical bounds on seal and public impl; facade-only downstream forgery fails **`E0277`** (`[verified]`). |
| Bimap side-protocol seals | `7` | `BimapSideBuild<K>`, `BimapSideBuildUnion<K>`, `BimapSideInspect`, `BorrowedBimapSide<Q: ?Sized>`, `RefValueBimapSide`, `DecodedValueBimapSide`, `EncodedSetSide` | Strictly inside `frost_core::__private::sealed` — **NEVER** re-exported through `frost::family` (`E0603` `[verified]`). |
| Relocated freeze & snapshot seals (`Layout F1a`) | `3` | `Eligible`, `SnapshotValue`, `SnapshotBimapSide` | Relocated to Tier 1 `frost-core` so every Tier 2 crate implements `SnapshotValue` locally while `frost-concurrent` has `frost-core` as its sole workspace normal dep (`[verified]`). |
| **Total (`frost-core`)** | **`22`** | All `22` `frost-core` workspace-convention seals *(plus `8` compiler-private `mod sealed` traits inside Tier 0 `frost-domain`)* | Explicit non-glob re-exports in `crates/frost-collections/src/lib.rs` block `frost::__private`, `frost::*::__private`, and `frost::{profile,family,concurrent}::sealed` (`E0433` `[verified]`). |

*Honest security boundary (`[verified]`):* Direct path/git dependencies on internal `frost-core` (`publish = false`) can still reach `#[doc(hidden)] pub mod __private` (`priv_direct_core_convention_pass`). These `22` traits are documented honestly in `docs/design/decisions.md` as **internal workspace-convention seals** closed behind the sole supported `frost-collections` facade (`CR-BOUND-2`).

---

## 4. Composable Asymmetric `BimapEngine<LS, RS>` (`3x3 -> 6x6` Pairs)

Empirical probes proved that a tuple-based `BimapProfile<L, R> for (Encoded, Stored)` is **illegal under RFC 2451 (`E0117` `[verified]`)** because `(A, B)` is a foreign non-fundamental type. Decomposing bimaps into single-side `BimapSideProfile<K>` + `frost-core::BimapEngine<LS, RS>` resolves all cross-crate combinations cleanly (`[verified]` across all `9` core pairs and all **`36` `Layout F1a` pairs** with zero inter-engine dependencies):

```rust
// crates/frost-core/src/bimap.rs  [proposed; verified in core & F1a labs]
pub struct BimapEngine<LS, RS> {
    pub(crate) left: LS,
    pub(crate) right: RS,
    pub(crate) len: usize,
}

// crates/frost-stored/src/profile.rs (re-exported by frost-collections under #[cfg(feature = "alloc")]):
pub type FrozenBimap<L, R, PL = Stored, PR = Stored> =
    frost_core::BimapEngine<<PL as BimapSideProfile<L>>::Side, <PR as BimapSideProfile<R>>::Side>;
```

- **Side Implementations Across Tier 2 Crates:**
  - `frost-stored` (`E2`): `OrderedBimapSide<K>` (`items: Box<[K]>` + `sorted_ids: Box<[usize]>`, empty when already ascending) and safe open-addressed `HashedBimapSide<K, S>` (`items: Box<[K]>` stored once, `!Clone` keys supported, `0` `unsafe`). Mutable side uses concrete `MutableOrderedBimap<L, R>` and `MutableHashBimap<L, R, SL, SR>`.
  - `frost-integer` (`E3` `int-set`, `E5` `succinct`): `EncodedBimapSide<K>` (`Shared<Storage<K::Word>>` + `RankIndex` + `rank_to_pair` + `pair_to_word`) and `EliasFanoBimapSide<K>` (`Shared<EliasFanoStorage>` + `rank_to_pair` + `pair_to_rank`).
  - `frost-trie` (`E5`): `PrefixBimapSide<K>` (`Shared<RadixTrie>` + `rank_to_pair` + `pair_to_node`).
  - `frost-mphf` (`E5`): `MphfBimapSide<K>` (`Shared<MphfKeyTable<K>>` + `slot_to_pair` + `pair_to_slot`).
  - `Intervals` intentionally omits `BimapSideProfile` -> fails `E0277` (`[verified]`).
- **2-Phase Sealed Construction & Conflict Safety (`[verified]`):**
  - Public `from_sides` is removed (`E0599` `[verified]`), preventing callers from forging broken bijections into `SnapshotStore`.
  - Sealed `BimapSideBuild<K>` separates `plan_from_keys(&Self::Config, items: &[K]) -> Result<Plan, SidePlanError>` from move-only `commit(plan, items)`. Both sides plan before either commits, rejecting duplicate left keys (`LeftConflict { first, second }`), duplicate right keys (`RightConflict { first, second }`), or exact/dual duplicates (`BothConflict { left, right }`) with **0 premature drops** on `!Clone` endpoints.
  - `try_union_owned(self, other)` enforces `[BIMAP-COMPAT]` (`S ∘ R⁻¹ ⊆ 1_R` and `S⁻¹ ∘ R ⊆ 1_L`), retaining left-side representatives on identical pairs and returning `Err(Rejected((self, other), err))` with `0` drops on conflict or budget failure (`[verified]`).
- **Algebraic & Runtime Guarantees (`[verified]`):**
  - **`O(1)` zero-alloc `inverse(self) -> BimapEngine<RS, LS>`** swaps fields directly with type `FrozenBimap<R, L, PR, PL>`.
  - **`O(1)` `left_set()` / `right_set()`** via `Shared::clone` on `Encoded`, `Prefix`, `Mphf`, and `EliasFano` sides (`4.52 ns` `[verified]`).
  - **Logical pair-ID-independent `PartialEq`/`Eq`**, canonical `Hash` when `LS` is ordered (`Ordered`/`Encoded`/`Prefix`/`EliasFano`), covariance `'static -> 'a` on both sides, and `SnapshotValue` via sealed `SnapshotBimapSide` (`Vec` or mutable sides fail `E0277` `[verified]`).

---

## 5. Shared 4-Variant `Storage<W>`, Sibling `RankIndex`, and `u128` Selector

### 5.1 Fixed 4-Variant `Storage<W>` + Sibling `RankIndex` (`frost-integer/int-set`)

`Storage<K::Word>` remains strictly at its four variants (`Sorted | Dense | Roaring | Chunked`) — **never** adding `Paged256` or `EliasFano` as a 5th variant (`implementation-contracts.md:102` `[verified]`):
- **`FrozenIntSet<K>`** stores `Shared<Storage<K::Word>>` with **0 rank bytes**.
- **`FrozenIntMap<K, V>`**, **`FrozenIntBag<K>`**, **`FrozenIntMultimap<K, V>`** / **`FrozenIntSetMultimap<K, V>`** (contiguous CSR `{ offsets: Box<[usize]>, values: Box<[V]> }`, empty `[0]`), and **`EncodedBimapSide<K>`** share `Shared<Storage<K::Word>>` + sibling **`RankIndex`** + **`PhantomData<K>`** (never `PhantomData<fn() -> K>`, preserving `!Send`/`!Sync` auto-traits `[verified]`):
  - `RankIndex::SortedZeroCost`: `0 B` extra; binary search on `Storage::Sorted`.
  - `RankIndex::DenseSuperblocks`: `Box<[u32]>` exclusive prefix popcounts (`+6.25%` per 512-bit superblock) when `distinct_keys <= u32::MAX as usize`, widening to `Box<[usize]>` on 64-bit when `distinct_keys > u32::MAX as usize`.
  - `RankIndex::ChunkedDirectory`: pairs with `Storage::Chunked` (`Array`, `Bitmap`, `Full`) via `chunk_base_ranks: Box<[u64]>` (avoiding 32-bit `usize` wrap on `AllOne` bags) + `[u16; 128]` superblock prefixes per `Bitmap` container (`+3.125%`; `0 B` on `Array` and `Full`). Pinned `roaring 0.12.0` linear-scans prior partitions in `rank()`, so `IntRankedPolicy` omits `Roaring` (avoiding `unreachable!` in ranked builders) and uses `ChunkedDirectory` for clustered workloads, beating both `Sorted` and `Paged256` on `two_clusters` at `1M` (`271.9 KB` vs `343.8 KB` vs `8.0 MB`; **`23.89 ns` vs `31.85 ns` vs `37.68 ns`** `[verified]` in `core-lab-benchmarks.md`).
- **Word-kernel batch factoring (`[proposed]`):** Batch rank lookup factors onto `Storage<W>` (`W: IntWord`, 2 monomorphizations) writing chunked `[usize; 64]` slot buffers consumed by a thin typed `&values[slot]` loop to eliminate per-`(K, V)` LLVM-IR bloat.
- **Biased `CountColumn` & 5-Op Bag Algebra (`[verified]` in lab; production `[proposed]`):** `FrozenIntBag<K>` stores `count - 1` in `CountColumn::{AllOne, U8, U16, U32, U64}` (`0 B` payload when all multiplicities are `1`; `1 B/key` up to `256`), sums duplicate input counts (never last-wins, never dropping zero-count keys before rejection), returns `Err(BagCountOverflow)` leaving operands unchanged on both per-key and aggregate `total: u64` overflow (`u64::MAX + 1`), and implements all 5 canonical bag operations (`sum`, `max_union`, `intersection`, `difference`, `absolute_difference`).

### 5.2 Eligibility-First, `u128`-Computed, `B_sorted`-Anchored `IntRankedPolicy::auto()`

Earlier timing experiments (`[verified]`) uncovered two selector traps:
1. Pure byte-minimization selected `PackedOffsets32` (`32,768 B`, `23.5 ns`) over `DenseSuperblocks` (`36,864 B`, `1.7 ns`) on 8,192 random even keys — a **`13.8x` latency cliff** for `4 KiB` saved.
2. Anchoring `Dense` slack against `B_min` allowed `2 B/key` `Array`-only `Chunked` (**`44.99 ns` + `14.7 µs` drop overhead at `1M`**) to lower `B_min` and displace `O(1)` `Dense` (**`11.39–11.42 ns`** mixed `get_batch` at `250k`–`1M`) on `random16` (`[verified]` in `core-lab-benchmarks.md`).

**Converged `IntRankedPolicy::auto()` Rule (`[verified]` in `evaluate_auto_u128`; dual-host constants `[spike-required]` in `T33`):**
1. **Hard eligibility filter first:** Filter `{SortedZeroCost, DenseSuperblocks, ChunkedDirectory}` against `max_dense_bytes` (default `8 MiB`, rank-inclusive) and any caller total-index byte cap using exact production retained-byte pricing (including `Chunked` `Box<[u64]>`, `Box<[Shared<Container>]>`, per-container `Arc`/`Rc` refcount headers `size_of::<Container>() + 2 * size_of::<usize>()`, payload, and rank tables). Reject with typed budget error if none is eligible.
2. **All arithmetic in `u128`:** Prevents 32-bit `usize` wrap (verified on `110M` stride-64 `880 MB * 5 > u32::MAX` `[verified]`), retaining hypothetical `B_sorted = (distinct_keys as u128) * (size_of::<K::Word>() as u128)` even if `Sorted` is cap-excluded:
   - Select `DenseSuperblocks` if eligible **and** (`B_dense_total <= B_sorted` **or** `(distinct_keys >= 32 && 4 * B_dense_total <= 5 * B_sorted + B_payload)`).
   - Else select `ChunkedDirectory` if eligible **and** (`SortedZeroCost` is ineligible **or** (`4 * B_chunked_total <= 3 * B_sorted` **and** `2 * bitmap_or_full_members >= distinct_keys`)).
   - Else select `SortedZeroCost` (if eligible), else lowest-byte eligible layout.
3. **Presets:** `speed()` widens `Dense` allowance to `2 * B_dense_total <= 4 * B_sorted + B_payload`; `compact()` selects minimum retained bytes among eligible layouts.

### 5.3 Pre-Move Canonicality & 5-Phase Simultaneous-Live `Layout` Preflight (`[verified]`)

Before moving any `!Clone` payload, dropping any zero-count bag entry, or calling `SetStorage::build`:
1. Validate all 4 `IntSetError` canonicality checks (`decode(&word)`, `decoded.cmp(&key) == Equal`, `decoded.encode() == word` [`NonCanonicalCode`], and strict order coherence).
2. Preflight every individual `core::alloc::Layout::array` **AND** the maximum across all **5 simultaneously-live staging phases** (`input`, `order`, `unique_keys`, `winners` / `Option<V>` staging, `index + scratch`, final `Box<[V]>`) in `u128` against target `isize::MAX`. Verified to catch both individual-layout overflow (`16,777,216 * 128 B > i32::MAX`) and aggregate-only 32-bit overflow (`25M * (32 + 64) B = 2.4 GB > i32::MAX -> Err(BuildError::Size)`) with `0` premature drops (`[verified]`).

---

## 6. `?Sized` Batch Read Traits and Zero-Alloc Borrowed `OrderedRange<K>`

### 6.1 `dyn`-Compatible `?Sized` Batch Capabilities (`frost-core::read`)

- `BatchContains<Q: ?Sized>: SetContains<Q>` (`contains_ref_batch(&[&Q], &mut [bool])`, `count_ref_present(&[&Q]) -> usize`, plus `contains_batch(&[Q], &mut [bool])` and `count_present(&[Q])` `where Q: Sized`).
- `BatchValueRef<Q: ?Sized>: ValueRef<Q>` (drops `Self::Value: Sized`, since `Option<&Self::Value>` is always `Sized`! Supports both `&dyn BatchValueRef<str, Value = String>` on `FrozenMap<String, String>` and `&dyn BatchValueRef<str, Value = str>` on unsized views `[verified]`): `get_ref_batch` and `get_batch where Q: Sized`.
- `BatchMultimapSliceRef<Q: ?Sized>: MultimapSliceRef<Q>`: `get_values_ref_batch` and `get_values_batch where Q: Sized`.
- `BagCount<Q: ?Sized>::count_of -> u64`, `Multiplicity::total_count -> u64`, `WideCardinality::checked_cardinality -> Option<u128>`.
- Concrete engines hoist layout dispatch once per batch and expose stack-returning `contains_many<const N: usize>` / `get_many<const N: usize>`.
- **Pre-write equal-length panic contract (`[BATCH-PARITY]` `[verified]`):** Every `*_batch` / `*_ref_batch` method carries `#[track_caller]`, documents `# Panics`, and asserts `queries.len() == out.len()` naming method and lengths **before** evaluating any query or writing `out` (verified for shorter and longer `out` buffers using distinguishable mismatch sentinels and an `Ord` comparison counter proving `0` scalar evaluations).

### 6.2 Zero-Alloc Borrowed `OrderedRange<K>` (`frost-domain` + `frost-stored`)

- Pure-`Ord` `OrderedEndpoint<E>` + visitor-dispatched `OrderedRange<K>` live unconditionally (`core`-only, zero `alloc`) in `frost-domain`, fixing `FrozenOrderedMap<String, V>::range("a".."f")` (`E0277`) and `.range(..)` (`E0283`) with zero heap allocations (`[verified]`).
- `alloc` gates `String`/`Box<str>`/`Rc<str>`/`Cow<'_, str>` and `Vec<u8>`/`Box<[u8]>`/`Rc<[u8]>`/`Cow<'_, [u8]>`; **`Arc<str>`/`Arc<[u8]>` (and `std` `Arc<Path>`/`Arc<OsStr>`/`Arc<CStr>`) are gated on `#[cfg(target_has_atomic = "ptr")]`** so `thumbv6m-none-eabi` compiles without `E0432`. `std` adds `Path`/`OsStr`/`CStr`.
- `ByBounds` (`map.range(by_bounds::<str, _>(prefix..))`) and inherent `range_by_bounds` / `range_mut_by_bounds` preserve `'static` keys and avoid `E0521` on `range_mut` (`[verified]`), while `by_endpoint_bounds(&("a".."z"))` works with zero turbofish across both `OrderedRange<K>` and `QueryRange<V>`.
- **`[ORD-RANGE-PARITY]` (`[verified]`):** Empty collections return empty without panicking on inverted (`"z".."a"`) or `(Excluded(x), Excluded(x))` bounds (matching `BTreeMap::range`); non-empty collections panic identically to `BTreeMap::range`. `MutableOrderedMap::range_mut` seeks in `O(log n + k)` (`< 250` comparisons on `10,000` keys `[verified]`) and implements `DoubleEndedIterator`.

---

## 7. Multi-Round Architecture Review Closure Ledger

Across two formal design and verification rounds, all `31` Round 1 High defect clusters, `5` Round 2 surgical Highs, and `10` Round 2 Mediums were closed and backed by strictly-graded `rustc 1.99.1` probes (`104/104` core + `19/19` `Layout F1a` + `anti_vacuity_sentinel -> E0425`, `0` vacuous passes, `0` source-echo matches):

| Review Closure Domain | Resolved Architectural Defects |
|---|---|
| **Sealing & Privacy** | Generic per-`(marker, K)` seals on all 10 frozen+mutable profile traits (`8/8` `E0277`); 7 bimap side protocols strictly inside `frost_core::__private::sealed` (`2/2` `E0603`); explicit non-glob facade re-exports blocking all `frost::*::__private` (`5/5` core + `2/2` `F1a` `E0433`); relocated `Eligible`/`SnapshotValue`/`SnapshotBimapSide` + `SortedUniqueCanonical` in `frost-core` (`22` total `frost-core` seals + `8` `frost-domain` seals). |
| **Profiles & Families** | Distinct ZST `AdaptiveHashProfile<S>` / `AdaptiveOrderedProfile` leaving value policies untouched; `MultimapProfile::FrozenSet<V>` & `MutableMultimapProfile`; `SeqProfile<T>` (`Stored`, `Inline<N>`); generic-`P` invariance documented (`E0284`/`BORROWCK`); leaf `#[diagnostic::on_unimplemented]` guidance. |
| **Storage, Bridge & Preflight** | `{u64::MAX}` bitmap run extraction (`lo + (u64::from(run_len) - 1)`); zero-alloc borrowed-cut `try_to_int_set` preflight on `u64::all()`; 5-phase simultaneous-live staging `Layout` preflight (`2.4 GB > i32::MAX`); `u128` eligibility-first `B_sorted`-anchored `auto()`; `PhantomData<K>` `!Send`/`!Sync` preservation; exact production `Chunked` `Arc`/`Rc` byte pricing. |
| **Intervals, Domains & Snapshots** | `ExtensionalDomain`-gated `Interval<V>` `Eq`/`Hash` (`E0369`) + manual `Default`; `Cut::canonicalize` maximal fix; `newtype_domain!` `WordCodec` forwarding + `__private::{CoverSpec, BoundedSpec}`; `bounded_domain!` negative & `u128::MAX` `BoolTag`; `OutOfUniverse<V>` interval witness; recursive `SnapshotValue` (`ProductRegion`/`ProductSet`/`Scoped`/`Prefiltered`, `RawIntervalMap` `E0277`); phase-split deferred-`Drop` unwind oracle; `[ORD-RANGE-PARITY]` empty non-panic & `O(log n + k)` `range_mut`. |
