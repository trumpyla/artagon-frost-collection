---
id: FROST-OPENSPEC-DESIGN-02-PROFILES
kind: spec
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Design Chapter 2: Option A Profile Algebra, Core Seals, Bimaps & Batch Traits

← [Chapter 1: Workspace Topology](01-workspace-and-topology.md) | [Design Overview](../design.md) | Next: [Chapter 3: Domains, Encoded & Intervals](03-domains-encoded-and-intervals.md) →

- **Change:** `@change:unify-profiles-domains-intervals`
- **Linked Capabilities:** `@spec:profile-type-system`, `@spec:multimap-bimap-collections`, `@spec:concurrent-snapshots`, `@spec:workspace-architecture`

---

## 2. `A3-Hybrid` Option A Profile Algebra, `22` `frost-core` Seals & `BimapEngine<LS, RS>`

Concrete crate-owned engine structs (`FrozenOrdered*`, `FrozenHash*`, `FrozenInt*`, `FrozenInterval*`, `RawIntervalMap`, `FrozenVec`, `InlineFrozenVec`, `AdaptiveFrozenHashMap`, `BimapEngine`, and `E5`–`E6` concrete structs) remain first-class public types owning constructors, inherent methods, rustdoc, local `SnapshotValue` impls, and framework adapters. Thin `Stored`-defaulted projected type aliases layer over them under `alloc` across `Set`, `Map`, `Bag`, `Multimap`, `SetMultimap`, `Bimap`, and `List` (see [evidence/research/profile-type-system-decisions.md](../evidence/research/profile-type-system-decisions.md) and [evidence/tests/core-lab-probes.md](../evidence/tests/core-lab-probes.md)).

### 2.1 RFC 2451 Split: Profile Traits in `frost-core`, Markers & `P = Stored` Aliases in `frost-stored`

To satisfy Rust's orphan rules (RFC 2451, avoiding `E0210`/`E0117` from implementing foreign `frost_core::SetProfile<K>` for a foreign `frost_core::Stored` marker inside `frost-stored`), **every profile marker ZST lives in the Tier 2 engine crate that implements it**, and all `P = Stored`-defaulted family aliases live in `frost-stored` (re-exported by `frost-collections` strictly under `#[cfg(feature = "alloc")]`):

```rust
// ── Tier 1: crates/frost-core/src/profile.rs (traits, seals, reverse engine traits ONLY) ──
pub trait SetProfile<K>: __private::sealed::SetProfile<K> { type Frozen; }
pub trait MutableSetProfile<K>: SetProfile<K> + __private::sealed::MutableSetProfile<K> {
    type Mutable;
}
pub trait MapProfile<K>: __private::sealed::MapProfile<K> { type Frozen<V>; }
pub trait MutableMapProfile<K>: MapProfile<K> + __private::sealed::MutableMapProfile<K> {
    type Mutable<V>;
}
pub trait BagProfile<K>: __private::sealed::BagProfile<K> { type Frozen; }
pub trait MutableBagProfile<K>: BagProfile<K> + __private::sealed::MutableBagProfile<K> {
    type Mutable;
}
pub trait MultimapProfile<K>: __private::sealed::MultimapProfile<K> {
    type Frozen<V>;
    type FrozenSet<V>;
}
pub trait MutableMultimapProfile<K>:
    MultimapProfile<K> + __private::sealed::MutableMultimapProfile<K>
{
    type Mutable<V>;
    type MutableSet<V>;
}
pub trait BimapSideProfile<K>: __private::sealed::BimapSideProfile<K> { type Side; }
pub trait SeqProfile<T>: __private::sealed::SeqProfile<T> { type Frozen; type Mutable; }

pub trait FrozenSetEngine: Sized {
    type Key;
    type Profile: SetProfile<Self::Key, Frozen = Self>;
}
pub trait FrozenMapEngine: Sized {
    type Key;
    type Value;
    type Profile: MapProfile<Self::Key, Frozen<Self::Value> = Self>;
}

// ── Tier 2: crates/frost-stored/src/profile.rs (local markers + RFC 2451 impls + P = Stored aliases) ──
pub struct Stored; // local to frost-stored -> unconditional impl<K> SetProfile<K> for Stored is legal!
#[cfg(feature = "std")]
pub struct Hashed<S = std::hash::RandomState>(PhantomData<fn() -> S>);
pub struct Inline<const N: usize>;
pub struct AdaptiveOrderedProfile; // freezes to FrozenOrderedMap<K, V>; canonical Profile = Stored
#[cfg(feature = "std")]
pub struct AdaptiveHashProfile<S = std::hash::RandomState>(PhantomData<fn() -> S>);
// Other Tier 2 crates own their own local marker tokens:
//   Encoded (frost-integer/int-set), EliasFano (frost-integer/succinct),
//   Intervals (frost-interval/interval), Prefix (frost-trie), Mphf (frost-mphf).

pub type FrozenSet<K, P = Stored> = <P as SetProfile<K>>::Frozen;
pub type MutableSet<K, P = Stored> = <P as MutableSetProfile<K>>::Mutable;
pub type FrozenMap<K, V, P = Stored> = <P as MapProfile<K>>::Frozen<V>;
pub type MutableMap<K, V, P = Stored> = <P as MutableMapProfile<K>>::Mutable<V>;
pub type FrozenBag<K, P = Stored> = <P as BagProfile<K>>::Frozen;
pub type MutableBag<K, P = Stored> = <P as MutableBagProfile<K>>::Mutable;
pub type FrozenMultimap<K, V, P = Stored> = <P as MultimapProfile<K>>::Frozen<V>;
pub type MutableMultimap<K, V, P = Stored> = <P as MutableMultimapProfile<K>>::Mutable<V>;
pub type FrozenSetMultimap<K, V, P = Stored> = <P as MultimapProfile<K>>::FrozenSet<V>;
pub type MutableSetMultimap<K, V, P = Stored> = <P as MutableMultimapProfile<K>>::MutableSet<V>;
pub type FrozenBimap<L, R, PL = Stored, PR = Stored> =
    frost_core::BimapEngine<<PL as BimapSideProfile<L>>::Side, <PR as BimapSideProfile<R>>::Side>;
pub type FrozenList<T, P = Stored> = <P as SeqProfile<T>>::Frozen;
pub type MutableList<T, P = Stored> = <P as SeqProfile<T>>::Mutable;
```

**Core type-system & feature-gating invariants:**
- **Facade `alloc` vs isolated specialized builds (`CR-DEP-1` & zero-`frost-buf` harmony):** `frost-collections` re-exports `Stored`, `Inline`, `AdaptiveOrderedProfile`, and all `P = Stored` aliases strictly under **`#[cfg(feature = "alloc")]`** (and `Hashed<S>`, `AdaptiveHashProfile<S>` under `std`). In isolated specialized builds without the facade `alloc` feature (`--no-default-features --features {int-set,interval,succinct,lpm,prefix,mphf,filter}` — which activate internal `frost-core/alloc` and, for domain-backed engines `int-set`/`interval`/`succinct`/`lpm`, `frost-domain/alloc` without enabling facade `frost-collections/alloc`), facade `alloc`, `frost-stored`, and `frost-buf` stay completely absent, and consumers use the first-class concrete engine types (`FrozenIntSet<K>`, `FrozenIntervalSet<V>`, `FrozenPrefixSet<K>`, `FrozenMphfSet<K>`, `FrozenEliasFanoSet<K>`, `BimapEngine<EncodedBimapSide<L>, PrefixBimapSide<R>>`) or explicit profile trait projections (`<Prefix as SetProfile<K>>::Frozen`). Whenever facade `alloc` is enabled alongside any feature set, every `P = Stored` alias resolves identically (`CR-DEP-1`).
- **Eliminated alternatives (`[verified]`):** `A2` nominal wrappers (borrowck lifetime invariance + `E0116`), `A3` `SetRepr<R>` (`E0116` + `E0283`), non-GAT `MapProfileKV<K, V>` (`E0277` on value combinators), and tuple `(PL, PR)` bimaps (`E0117`) were empirically eliminated in [evidence/tests/core-lab-probes.md](../evidence/tests/core-lab-probes.md).
- **Unbounded struct fields & concrete covariance:** `Stored` and `Hashed<S>` carry zero `Ord`/`Eq`/`Hash` bounds, so generic structs holding `Stored`/`Hashed` aliases require zero struct bounds and preserve `&'static str -> &'a str` covariance across concrete profiles (`Stored`, `Hashed<S>`, `Multimap`, and `FrozenBimap`). Generic-`P` projections remain invariant in `'a`.
- **`AdaptiveOrderedProfile` vs unchanged value policies:** Distinct ZST profile markers `AdaptiveOrderedProfile` (resolving to `FrozenOrderedMap<K, V>` with `TypeId` identical to `Stored`) and `AdaptiveHashProfile<S>` leave existing non-generic `Copy + Eq + Hash` value policies `AdaptiveHash { pub linear_max }` and `AdaptiveOrdered { pub sorted_max }` untouched.
- **Profile honesty & diagnostics:** Frozen-only profiles (`Encoded`, `Prefix`, `Mphf`, `EliasFano`) omit `Mutable*Profile` impls (`E0277` naming fallible freeze plans); `Intervals` rejects `Bag`/`Multimap`/`SetMultimap`/`Bimap` (`E0277`, with `Multimap`/`SetMultimap` naming `FrozenIntervalTree<V, T>`); `Hashed` rejects `FrozenList` (`E0277` naming `Inline`). Leaf traits (`IntKey`, `IntWord`, `WordCodec`, `OrderedDomain`, `IntervalKey`, `Extensional`, `LowerBounded`, `UpperBounded`) carry `#[diagnostic::on_unimplemented]` guidance.

### 2.2 Complete `22`-Trait `frost-core` Workspace-Convention Seal Inventory (`frost_core::__private::sealed`)

All **`22`** `frost-core` workspace-convention seals live in `frost_core::__private::sealed` (separate from the **`8`** compiler-private `mod sealed` traits inside Tier 0 `frost-domain`, [§3](03-domains-encoded-and-intervals.md#3-unified-frost-domain-value-domains-cratesfrost-domain)). Every public profile seal carries bounds **identical** to its public impl, blocking forgery by any **supported downstream crate depending solely on `frost-collections`** (`E0277`). `crates/frost-collections/src/lib.rs` MUST use explicit non-glob re-exports so `frost::__private`, `frost::*::__private`, and `frost::{profile,family,concurrent}::sealed` fail with `E0433` (and bimap side protocols via `frost::family::*` fail `E0603`). *Honest boundary (`CR-BOUND-2` `[verified]`):* Because Tier 2 sibling crates must name `#[doc(hidden)] pub mod frost_core::__private::sealed`, a crate taking an unsupported direct path dependency on internal `frost-core` can still reach those seals (`priv_direct_core_convention_pass` positive control).

| Category | Count | Sealed Traits in `frost_core::__private::sealed` |
|---|---|---|
| Serde adapter seals (`serde.rs`) | `2` | `StrictEntries`, `SortedUniqueCanonical` *(distinct seal for `adapters::serde::sorted_unique::Canonical<'de>`, so ordered sets cannot forge `StrictEntries`)* |
| Generic per-`(marker, K)` frozen & mutable profile seals | `10` | `SetProfile<K>`, `MutableSetProfile<K>`, `MapProfile<K>`, `MutableMapProfile<K>`, `BagProfile<K>`, `MutableBagProfile<K>`, `MultimapProfile<K>`, `MutableMultimapProfile<K>`, `BimapSideProfile<K>`, `SeqProfile<T>` |
| Bimap 2-phase side-protocol seals *(never re-exported via `frost::family`)* | `7` | `BimapSideBuild<K>`, `BimapSideBuildUnion<K>`, `BimapSideInspect`, `BorrowedBimapSide<Q: ?Sized>`, `RefValueBimapSide`, `DecodedValueBimapSide`, `EncodedSetSide` |
| Freeze & snapshot seals *(relocated to `frost-core` under `Layout F1a`)* | `3` | `Eligible`, `SnapshotValue`, `SnapshotBimapSide` |
| **Total (`frost-core`)** | **`22`** | Inaccessible through `frost-collections` facade (`E0433`/`E0603`); facade-only forgery rejected (`E0277`). *(Plus `8` compiler-private seals in `frost-domain`.)* |

### 2.3 `BimapEngine<LS, RS>` (`frost-core`), `FrozenSetMultimap::compose`, `?Sized` Batch Traits & Policy Matrix

- **Composable cross-crate `BimapEngine<LS, RS>`:** Lives in `frost-core` and composes any `(PL, PR)` side implementing sealed 2-phase `BimapSideBuild<K>` (`plan_from_keys(cfg, items) -> Result<Plan, SidePlanError>` then pure-move `commit(plan, items)`). Supports the `2 x 2 = 4` pairs from `{Stored, Hashed<S>}` in `E2` (`T22`; `Hashed<S>` requiring `std`), expanding to all `3 x 3 = 9` pairs with `Encoded` in `E3` (`T32`) and automatically to **`6 x 6 = 36` cross-crate pairs** in `E5` (`T56`) with `{Prefix, Mphf, EliasFano}` and zero inter-engine crate dependencies (`[verified]` in [evidence/tests/f1a-topology-probes.md](../evidence/tests/f1a-topology-probes.md)). Raw side constructors are non-public so callers cannot forge broken bijections into `SnapshotValue`. Provides logical pair-set `PartialEq`/`Eq`, `O(1)` zero-alloc `inverse(self)`, input-index conflict witnesses (`LeftConflict`, `RightConflict`, `BothConflict` including exact duplicate pairs in `try_from_pairs`), and consuming `try_union_owned` returning inputs intact with 0 premature drops on conflict (compatible `try_union` retains left representatives). Mutable counterparts are concrete `MutableOrderedBimap<L, R>` and `MutableHashBimap<L, R, SL, SR>`.
- **Boolean relation composition (`FrozenSetMultimap::compose`, `T22` / `T32`):** Computes `{(a, c) | exists b: (a, b) in R and (b, c) in S}` across `Stored`, `Hashed<S>`, and `Encoded` `FrozenSetMultimap` values (`B: Ord`/`Eq + Hash`/`IntKey` matching `S`'s key profile, `C: Ord + Clone`), deduplicating multi-path diamond joins into strictly ascending `C` fibers and omitting any `a` with an empty composed image.
- **Unsized `dyn`-compatible `Batch*` traits (`frost-core::read`):** `BatchContains<Q: ?Sized>: SetContains<Q>`, `BatchValueRef<Q: ?Sized>: ValueRef<Q>` (no `Self::Value: Sized` bound — supports both `Value = String` on `FrozenMap<String, String>` and `Value = str` on unsized views), and `BatchMultimapSliceRef<Q: ?Sized>: MultimapSliceRef<Q>`. Every `*_batch` and `*_ref_batch` method carries `#[track_caller]`, asserts `queries.len() == out.len()` naming the method and both lengths **before** checking `is_empty()`, evaluating any query, or mutating any slot of `out`, verified on empty and populated collections with shorter/longer output slices, distinguishable mismatch sentinels, and a scalar-call counter asserting `0` evaluations.
- **Policy types:** `Retain`, `Shrink` (in-place `shrink_to_fit()` for `frost-adapters`), and `ExactLen<N>` in `frost-core::plan`; `Compact`, `Sorted`, and `CompactExt::compact()` (`Stored`/`Hashed`/stdlib) in `frost-stored`; `AdaptiveOrdered`/`AdaptiveHash` (unchanged value policies); `IntSetPolicy` (`FrozenIntSet` only), `IntRankedPolicy` (ranked `Encoded` maps/bags/multimaps/bimap sides — omits `Roaring`), `IntBridgePolicy { pub max_members: usize, pub set_policy: IntSetPolicy }` (`try_to_int_set`), `Intervals`, plus `E5`–`E6` `PrefixPolicy`, `MphfPolicy`, `LpmPolicy` (`compact()` / `fast_ipv4()` `[spike-required]`), and `FilterPolicy { pub seed: u64, pub max_attempts: u32 }`.

---

← [Chapter 1: Workspace Topology](01-workspace-and-topology.md) | [Design Overview](../design.md) | Next: [Chapter 3: Domains, Encoded & Intervals](03-domains-encoded-and-intervals.md) →
