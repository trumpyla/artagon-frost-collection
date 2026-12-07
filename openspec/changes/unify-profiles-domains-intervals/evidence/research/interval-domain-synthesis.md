---
id: FROST-OPENSPEC-RESEARCH-INTERVAL-DOMAIN
kind: research
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Promoted Research: Value Domains, Intervals, Regions, and Algebra Synthesis

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:value-domains`, `@spec:interval-collections`, `@spec:workspace-architecture` (`E0`–`E3`)  
**Provenance Legend:**
- `[verified]` — Directly observed in repository source (`crates/`, `docs/`, `Cargo.toml`, `Makefile`) or sanitized reported summaries from strictly-graded offline Rust `1.99.1` Edition `2024` compiler/runtime lab runs (`evidence/tests/core-lab-probes.md`).
- `[proposed]` — Converged target architecture, trait contracts, layouts, formal laws, and execution gates for the production `Layout F1a` workspace.
- `[spike-required]` — Bare-metal cross-target builds (`thumbv7em-none-eabihf`, `thumbv6m-none-eabi`) and dual-host (`aarch64` + `x86_64`) performance calibration required before locking final constants.

---

## 1. Executive Summary

This synthesis unifies Frost's value-domain hierarchy, canonical interval representation, disjoint interval collections, overlapping interval trees, multi-dimensional regions, Allen's 13-relation interval algebra, and integer-interval bridges under the approved **`Layout F1a`** workspace (`crates/frost-domain` at Tier 0, `crates/frost-core` at Tier 1, `crates/frost-integer` and `crates/frost-interval` at Tier 2):

1. **Pure `#![no_std]`, zero-`alloc`, `#![forbid(unsafe_code)]` Tier 0 `frost-domain` `[proposed]`:** Centralizes `Domain`, sibling `WordCodec` and `OrderedDomain`, blanket `IntervalKey`, 4-way sealed `Density` (`Discrete | Covered | Dense | Continuum`), generic per-carrier topology seals, `Cut`, `Interval<V>`, `Relation`/`RelationSet`/`Pieces`, `DomainQuery`/`DomainEndpoint`/`QueryRange`, `OrderedEndpoint`/`OrderedRange`, `AffineDomain`, `Scoped<C, S>`, hardened macros, and foreign-type codecs (`std`, `jiff-0_2`, `time-0_3`; `chrono-0_4` excluded per `RUSTSEC-2026-0543`) without pulling any collection or allocator dependency into bare `core` builds.
2. **One Codec Across Integer and Interval Families `[proposed]`:** `frost-integer::IntKey` becomes a blanket trait over `WordCodec<Word: IntWord> + Copy`, deleting `15` duplicated built-in codecs (`+ bool` gained via `frost-domain`; `[verified]` in built-in `IntKey` impls of `crates/frost-collections-integer/src/integer/key.rs` at commit `f707a7b`) and migrating all `13` compiled external `impl IntKey` sites (+ `4` doc examples) while keeping opaque word-coded IDs (`SnowflakeId(u64)`) free of interval or complement semantics.
3. **Honest Topology, Extrema, and Exact Temporal Codecs `[verified]` / `[proposed]`:** Excludes optional `chrono-0_4` completely (`RUSTSEC-2026-0543`, `2026-09-14`, `chrono 0.4.45` unmaintained) in favor of exact 1ns `jiff-0_2` and `time-0_3` codecs; classifies `SystemTime`/`Instant` as `!Extensional` `Continuum` paired with discrete `EpochNanos(i128)`; replaces `const MIN/MAX` + `Extrema<V>` (`E0080`) with single-source `LowerBounded`/`UpperBounded` (`E0277` `[verified]`); removes blanket `Ranked` (`E0119` `[verified]`); and splits `checked_count() -> Option<u128>` from infallible `BoundedCardinality::count() -> u128`.
4. **Canonical Zero-Slack, Unwind-Safe Interval Collections `[proposed]`:** Ships flat `Box<[W]>` for `Discrete`/`Covered` (`0` side bits on `String`/`Vec<u8>`), `DenseCuts<W>` for `Dense`/`Continuum`, canonical `T: Eq` `FrozenIntervalMap<V, T>` cleanly isolated from uncoalesced `!Eq` `RawIntervalMap<V, T>`, owning `Box<Node>` B+trees with 2-phase deferred-`Drop` unwind safety, static median-lower-cut centered `FrozenIntervalTree<V, T>` (`O(log n + k)`, `[u32; 64]` stack, zero heap allocations), and generational `NonZeroU64` `EntryId` mutable `IntervalTree<V, T>`.
5. **Baseline Defect Closure (`B1`–`B3` & High Findings) `[proposed]`:** Closes all baseline worktree blockers (`package.exclude` omitting `verification/**`, facade-resident `examples/interval.rs` with executable named test, normal-graph `make feature-isolation` and `make embedded`, pinned `proptest 1.12.0` `Direct` replay, `pub(crate)` `kernel`/`tree`, and panic-safe B+tree mutation) across Phases `E0`–`E3`.

---

## 2. Crate Placement and Coherence Under `Layout F1a`

Under `Layout F1a` (full specification in `evidence/research/crate-layout-f1a.md`), value domains and interval structures cleanly separate across three `#![forbid(unsafe_code)]` crates:

| Package (`crates/<name>`) | Tier & Default Env | Owned Domain & Interval Responsibilities | Coherence & Dependency Invariants |
|---|---|---|---|
| `frost-domain` | Tier 0 `core` (`#![no_std]`, zero `alloc`) | `Domain`, `MachineWord`, `WordCodec`, `OrderedDomain`, `Density`, `Extensional`, `LowerEnd`/`UpperEnd`, `LowerBounded`/`UpperBounded`, `BoundedDomain`, `CoverPreserving`, `Ranked`, `BoundedCardinality`, `AffineDomain`, `Cut`, `Interval`, `IntoInterval`, `Relation`, `RelationSet`, `Pieces`, `DomainQuery`/`DomainEndpoint`/`QueryRange`, `OrderedEndpoint`/`OrderedRange`, `ByBounds`/`ByEndpointBounds`, `Scoped`/`ScopeId`, `Poset`/`Lattice`/`BoundedLattice`, `FiniteDomain`/`FiniteSet`, `CyclicDomain`/`CyclicInterval`, `LatticeInterval`, `ProductRegion`, `DownSet`/`UpSet` (`alloc`), `NotNanF32`/`NotNanF64`, `EpochNanos`, `Lex`, macros, and foreign impls (`std`, `jiff-0_2`, `time-0_3`; `chrono-0_4` excluded per `RUSTSEC-2026-0543`) | Foreign impls for `std`/`jiff`/`time` MUST live in `frost-domain` (`E0117` prevention `[verified]`). `alloc` enables `serde?/alloc` ONLY — NEVER `jiff?/alloc` (protects `thumbv6m-none-eabi`). No `rayon-1`. |
| `frost-core` | Tier 1 `core` (`#![no_std]`, optional `domain = ["dep:frost-domain"]`) | `SetContains`/`BatchContains`/`ValueElements`/`Region`/`BooleanRegion`/`SnapshotValue` impls for `frost-domain` types (`Interval<V>`, `Scoped<C, S>`, `FiniteSet`, `CyclicInterval`, `LatticeInterval`, `ProductRegion`, `DownSet`, `UpSet`) under `#[cfg(feature = "domain")]` | Implementing `frost-core` traits (`SetContains`, `Region`, `SnapshotValue`) for `frost-domain` structs inside `frost-interval` fails orphan rules (`E0210`/`E0117` `[verified]`). Placing them under `frost-core/domain` keeps coherence legal while leaving `frost-filter`/`frost-trie`/`frost-mphf` free of `frost-domain`. |
| `frost-interval` | Tier 2 `no_std + alloc` (`interval` & `lpm` features) | `pub(crate)` `kernel`/`tree`, `Intervals` profile, `FrozenIntervalSet`/`IntervalSet`, `FrozenIntervalMap`/`IntervalMap`, `RawIntervalMap`, `FrozenIntervalTree`/`IntervalTree`, `CyclicSet`, `ProductSet`, `Universe`, local `SnapshotValue` impls, optional `int-set` bridge (`#[cfg(all(feature = "interval", feature = "int-set"))] -> frost-integer/int-set`), plus additive `E5` `lpm` family | `package.exclude = ["verification/**", "fuzz/**"]` (closes Blocker `B1`). Acyclic bridge direction: `frost-interval -. int-set .-> frost-integer` (never reverse; `int-set` never implies `interval`). |

**Decoupled Facade Temporal Features `[proposed]`:** On `frost-collections`, `jiff-0_2` and `time-0_3` (`chrono-0_4` excluded per `RUSTSEC-2026-0543`) forward solely to `domain` + `frost-domain/<feature>` without implying `interval`, `alloc`, or `std`. Callers can use `FrozenSet<jiff::civil::Date, Encoded>` or `Interval<time::UtcDateTime>` in `#![no_std]` without pulling `frost-interval`. Third-party temporal crates are re-exported at `frost::backend::{jiff, time}` with workspace caret minimums (`jiff = "0.2.43"`, `time = "0.3.38"`, `default-features = false`). On targets without native pointer-width CAS (`thumbv6m-none-eabi`), `jiff 0.2.46` pulls `portable-atomic`, requiring firmware to enable `portable-atomic`'s `critical-section` feature or build with `RUSTFLAGS="--cfg portable_atomic_unsafe_assume_single_core"`.

---

## 3. Unified `frost::domain` Trait Hierarchy

### 3.1 Three-Rung Core, Generic Per-Carrier Seals, and 4-Way Topology

A key compiler discovery (`[verified]` in `evidence/tests/core-lab-probes.md`) showed that a single-parameter seal (`LowerEnd<V>: sealed::End`) can be bypassed downstream via `impl LowerEnd<Evil> for Least`. Sealing every `(marker, V)` pair generically closes this hole at compile time (`E0277`):

> **Dated implementation note (`2026-12-07`, `[verified]`):** The snippet below preserves the pre-`E1` 5-seal research draft (`MachineWord` on `u32`/`u64`, `Density`, `LowerEnd<V>`, `UpperEnd<V>`, `DensityFor<V>`). During Phase `E1`, `mod sealed` expanded to **8 compiler-private seals** in [ADR-0015](../../../../../docs/design/adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md) row (f) and `crates/frost-domain/src/traits.rs:19-28`: `MachineWord` (`u32`, `u64`, `u128`), `IntWord` (`u32`, `u64`), `Density`, `HasCover`, `LowerEnd<V>`, `UpperEnd<V>`, `DensityFor<V>`, and `CardClass`.

```rust
// crates/frost-domain/src/lib.rs  [pre-E1 5-seal draft; expanded to 8 seals in E1 at crates/frost-domain/src/traits.rs:19-28]

pub trait Domain: Clone + Eq {}

mod sealed {
    pub trait MachineWord {}
    pub trait Density {}
    pub trait LowerEnd<V> {}
    pub trait UpperEnd<V> {}
    pub trait DensityFor<V> {}
}

pub trait MachineWord:
    sealed::MachineWord + Copy + Ord + core::hash::Hash + core::fmt::Debug
    + Send + Sync + TryFrom<u128> + 'static
{
    fn to_u128(self) -> u128;
    fn to_u64(self) -> u64;
}
// Pre-E1 draft restricted MachineWord to `u32` and `u64`; in E1, `MachineWord` covers `u32`/`u64`/`u128` while `IntWord` seals `u32`/`u64`.

/// Sibling Rung 2a: lossless, canonical, strictly order-preserving word embedding ([DOM-CODE]).
pub trait WordCodec: Domain + Ord {
    type Word: Ord + Clone;
    fn encode(&self) -> Self::Word;
    fn decode(word: &Self::Word) -> Option<Self>;
    #[inline]
    fn into_word(self) -> Self::Word { self.encode() }
    #[inline]
    fn with_word<R>(&self, f: impl FnOnce(&Self::Word) -> R) -> R { f(&self.encode()) }
}

/// 4-way sealed topology marker.
pub trait Density: sealed::Density + 'static {
    const USES_SIDE_BITS: bool;
}
pub enum Discrete {}  // succ + pred; Box<[W]> (0 side bits); Extensional
pub enum Covered {}   // upper cover only (String, Vec<u8>); Box<[W]> (0 side bits); Extensional
pub enum Dense {}     // interior witness for all a < b; DenseCuts<W>; Extensional
pub enum Continuum {} // boundary labels in unknown-tick / ambient continuum; !Extensional

pub trait Extensional: Density {}
impl Extensional for Discrete {}
impl Extensional for Covered {}
impl Extensional for Dense {}
// Continuum intentionally omits Extensional!

pub trait DensityFor<V>: Density + sealed::DensityFor<V> {
    fn upper_cover(v: &V) -> Option<V>;
}
// Impl for Discrete requires V: DiscreteDomain; Covered requires V: CoveredDomain;
// Dense requires V: DenseDomain; Continuum unconditional (returns None).

pub enum NoLeast {}
pub enum Least {}
pub enum NoGreatest {}
pub enum Greatest {}

pub trait LowerEnd<V>: sealed::LowerEnd<V> {
    fn least() -> Option<V>;
    fn is_least(v: &V) -> bool;
}
pub trait UpperEnd<V>: sealed::UpperEnd<V> {
    fn greatest() -> Option<V>;
    fn is_greatest(v: &V) -> bool;
}
// `Least` impl requires `V: LowerBounded`; `Greatest` impl requires `V: UpperBounded`.

/// Sibling Rung 2b: inhabited carrier with semantic total order ([DOM-ORDER]).
pub trait OrderedDomain: Domain + Ord {
    type Density: DensityFor<Self>;
    type Lower: LowerEnd<Self>;
    type Upper: UpperEnd<Self>;
}

pub trait CoveredDomain: OrderedDomain { fn succ(&self) -> Option<Self>; }
pub trait DiscreteDomain: CoveredDomain { fn pred(&self) -> Option<Self>; }
pub trait DenseDomain: OrderedDomain {}

pub trait LowerBounded: OrderedDomain<Lower = Least> {
    fn least() -> Self;
    #[inline] fn is_least(&self) -> bool { *self == Self::least() }
}
pub trait UpperBounded: OrderedDomain<Upper = Greatest> {
    fn greatest() -> Self;
    #[inline] fn is_greatest(&self) -> bool { *self == Self::greatest() }
}

pub trait BoundedDomain: LowerBounded + UpperBounded {}
impl<V: LowerBounded + UpperBounded> BoundedDomain for V {}

pub trait ExtensionalDomain: OrderedDomain<Density: Extensional> {}
impl<V: OrderedDomain<Density: Extensional>> ExtensionalDomain for V {}

pub trait IntervalKey: OrderedDomain + WordCodec {}
impl<V: OrderedDomain + WordCodec> IntervalKey for V {}
```

**Verified Compiler Properties (`[verified]` in `evidence/tests/core-lab-probes.md`):**
- Mutual extrema supertrait tie (`OrderedDomain<Lower = Least>` <-> `LowerBounded: OrderedDomain<Lower = Least>`) compiles cleanly across crates on `rustc 1.99.1`, rejecting `<SystemTime as LowerBounded>::least()` with `E0277` at `cargo check` and conflicting `Lower = NoLeast` + `impl LowerBounded` with `E0271`.
- Generic per-carrier seals block downstream `impl LowerEnd<Evil> for Least`, `impl UpperEnd<Evil> for Greatest`, and `impl DensityFor<Evil> for Discrete` with `E0277`.
- Blanket `IntKey` in `frost-integer` (`pub trait IntKey: WordCodec<Word: IntWord> + Copy {}`) uses inline associated-type bound syntax so `K::Word: IntWord` is implied everywhere across derives, GATs, and HRTBs without extra `where` clauses, while rejecting opaque `SnowflakeId` on `IntervalKey` (`E0277`), `BigRational` on `IntKey` (`E0277`), and `Tick(u128)` on `IntWord` (`E0277`).

### 3.2 `Cut`, `Interval<V>`, Allen's 13 Relations, and Zero-Alloc Queries

1. **`Cut<V>` and Maximal-Element Canonicalization (`[verified]`):**
   - Cuts represent Dedekind-style boundary points: `Bottom`, `Below(V)`, `Above(V)`, `Top`.
   - Whenever `!V::Density::USES_SIDE_BITS` (`Discrete` or `Covered`), `Cut::canonicalize` maps `Cut::Above(v)` to `Cut::Below(next)` if `upper_cover(&v) == Some(next)` and to **`Cut::Top`** if `upper_cover(&v) == None`. This defends `!UpperBounded` discrete/covered domains (`SubRange(10)` with `succ(10) == None`) from losing maximal elements when stored in zero-side-bit `Box<[W]>` arrays (`contains(&SubRange(10)) == true` `[verified]`), backed by `debug_assert!(!is_above)` on zero-side-bit builds.
2. **`Interval<V>` Extensionality & Zero-Alloc Containment (`[verified]`):**
   - `Interval<V>` drops unconditional `#[derive(PartialEq, Eq, PartialOrd, Ord, Hash, Default)]`.
   - `PartialEq`, `Eq`, `PartialOrd`, `Ord`, and `Hash` are manually bounded on **`V: OrderedDomain + ExtensionalDomain`**, blocking `Interval::<SystemTime> ==` with **`E0369`** so non-extensional `Continuum` types cannot sneak structural equality past the extensionality firewall.
   - Manual `Default` returns canonical `Interval::empty()` (`{ lo: Cut::Top, hi: Cut::Bottom }`), preserving `[IV-CANON]` single-empty uniqueness.
   - `Interval::contains` and `Interval::intersects` route stored endpoint words through **`v.with_word(|w| ...)`** rather than `&v.encode()`, recording **`0` heap allocations and `0` reallocations** on `Interval<String>` and `Interval<Vec<u8>>` in both debug and `-C opt-level=3` (`[verified]`).
3. **Allen's 13 Interval Relations (`[proposed]`; 169-cell table model-checked `[verified]`):**
   - `Relation`: `Before`, `Meets`, `Overlaps`, `Starts`, `During`, `Finishes`, `Equals`, `FinishedBy`, `Contains`, `StartedBy`, `OverlappedBy`, `MetBy`, `After`.
   - `RelationSet(u16)`: bitset with `BitOr`, `BitAnd`, `Not`, `ALL`, `DISJOINT`, `INTERSECTS`.
   - `Pieces<V>`: `{ Zero, One(Interval<V>), Two(Interval<V>, Interval<V>) }` (`IntoIterator`, `len() <= 2`) returned by `difference`, `symmetric_difference`, and `union`.
   - `Interval::relate(&self, other: &Self) -> Option<Relation>` (`V: OrderedDomain + ExtensionalDomain`) returns `None` if either operand is empty and classifies `Meets` by exact cut equality `self.hi == other.lo`.
   - `Relation::compose(self, rhs: Self) -> RelationSet` implements the exact 169-cell composition table (model-checked across 3,375 6-slot and 9,261 7-slot abstract endpoint triples: 169 nonempty cells, 409 valid ordered triples `[verified]`).
4. **Zero-Alloc Borrowed Interval Queries (`[verified]`):**
   - `DomainQuery<Q: ?Sized + Ord>: IntervalKey` makes **all 5 methods required** (`cmp_word`, `is_min_query`, `is_max_query`, `is_cover_word`, `is_cover_query`; omitting any method fails `E0046`), with zero default `false` implementations.
   - `DomainEndpoint<E>: IntervalKey` provides blanket impls for `V` and `&'a V` (disjoint by occurs check; NO blanket `&'a Q` impl, which breaks `&a..&b` on `u64` with `E0283` `[verified]`), plus explicit forwarding impls for `&'a str` on `String` and `&'a [u8]` on `Vec<u8>` (`alloc`).
   - `QueryRange<V>` covers `RangeFull` (`..` with no `E` parameter, eliminating `E0283`), `Interval<V>`, `&Interval<V>`, standard range types, `(Bound<E>, Bound<E>)`, `ByBounds<'_, Q, R>`, and zero-turbofish `ByEndpointBounds<'_, E, R>`.
   - On `String`/`str` and `Vec<u8>`/`[u8]`, `is_cover_query(lo, hi)` checks `hi.as_bytes().strip_prefix(lo.as_bytes()) == Some(&[0])` in zero heap allocations, normalizing `(Excluded("b"), Excluded("b\0"))` and `..""` to empty even against `FrozenIntervalSet::<String>::all()` (`0` stored cuts).

### 3.3 `u128` Cardinality, `AffineDomain`, Temporal Codecs, and Built-In Carriers

1. **Non-Blanket `Ranked` and `u128` Overflow Safety (`[verified]` / `[proposed]`):**
   - A blanket `impl<V: CoverPreserving> Ranked for V where V::Word: MachineWord` fails with `E0119` when a downstream crate implements `Ranked` for `Tick(u128)` (`[verified]`). Therefore `Ranked` has **no blanket impl** and is emitted explicitly per carrier and by domain macros.
   - `Interval::checked_count(&self) -> Option<u128>` and `FrozenIntervalSet::checked_count(&self) -> Option<u128>` (`V: Ranked`) compute span lengths via `end.map_or_else(|| (V::greatest().rank() - first.rank()).checked_add(1), |e| Some(e.rank() - first.rank()))` and `try_fold(0u128, u128::checked_add)`, returning `None` **if and only if** the exact mathematical cardinality is `2^128` (`all()` over `u128`, `i128`, `Ipv6Addr`, or `FullU128(0..=u128::MAX)`).
   - `BoundedCardinality: Ranked` (`const CARDINALITY: u128`) unlocks infallible `count(&self) -> u128` whenever the full universe fits strictly within `u128` (`<= u128::MAX`). Calling `Interval::<FullU128>::all().count()` fails cleanly at type-check time with **`E0271`** (`<FullU128 as BoundedSpec>::FitsU128 == True` `[verified]`).
2. **Metric `AffineDomain` and Temporal Codec Honesty (`[proposed]`):**
   - `AffineDomain` separates `point_delta(lo, hi)` (used by `hull_extent()` and `nearest()`) from additive cut-space `cut_measure(lo, hi)` (used by `measure()`, so `measure([09:00, 09:30)) == Some(1800s)` rather than `29m 59.999_999_999s`, and discrete `measure([0u32, 10]) == Some(11)`).
   - **`chrono-0_4` explicitly excluded (`RUSTSEC-2026-0543`):** `chrono 0.4.45` was marked unmaintained on `2026-09-14`, failing strict `cargo audit --deny warnings`; Frost removes the optional `chrono-0_4` adapter completely with zero RustSec ignores.
   - **`jiff` (`jiff-0_2`, `core`), `time` (`time-0_3`, `core`), and `EpochNanos(i128)` (`core`) `[proposed]`:** Pure 1-nanosecond civil resolution with no leap-second slots; all implement `Discrete`, `CoverPreserving`, `Ranked`, `BoundedCardinality`, and `AffineDomain<Delta = core::time::Duration>` returning `Some(Duration::MAX)` at the inclusive limit and `Option::None` at `1 ns` above (`> core::time::Duration::MAX`, e.g., full `time::Duration` or `jiff::SignedDuration` universe `2^64 s + 999_999_998 ns`).

| Carrier(s) | Tier | `Density` | `Word` | Bounds & Cardinality | Key Notes |
|---|---|---|---|---|---|
| `bool` | `core` | `Discrete` | `u32` | `BoundedCardinality(2)`, `CoverPreserving`, `FiniteDomain`, `BoundedLattice` | `IntKey` via blanket *(gained vs `key.rs`'s `15` legacy codecs)* |
| `u8..=u32`, `i8..=i32` | `core` | `Discrete` | `u32` | `BoundedCardinality`, `CoverPreserving`, `AffineDomain` | Signed flip MSB; `IntKey` |
| `u64`, `i64`, `usize`, `isize` | `core` | `Discrete` | **`u64`** *(all targets)* | `BoundedCardinality`, `CoverPreserving`, `AffineDomain` | `IntKey`; unconditional `u64` on 32-bit & 64-bit matches `IntKey` impls for `usize`/`isize` in `key.rs` (`commit f707a7b`) |
| `u128`, `i128`, `Ipv6Addr` | `core` | `Discrete` | `u128` | `BoundedDomain`, `CoverPreserving`, `Ranked` (`!BoundedCardinality`), `AffineDomain` | `checked_count() == None` only on `all()` |
| `NonZeroU*` | `core` | `Discrete` | unsigned word | `BoundedCardinality`, `CoverPreserving` | `decode(0) == None`; `u32`/`u64` widths get `IntKey` |
| `NonZeroI*` | `core` | `Discrete` | unsigned word | `BoundedCardinality`, **`!CoverPreserving`** | Custom `succ`/`pred`/`rank` across `0` gap |
| `char` | `core` | `Discrete` | `u32` | `BoundedCardinality(0x10_F800)`, **`!CoverPreserving`** | Skips surrogates `0xD800..=0xDFFF`; `IntKey` |
| `Ipv4Addr` | `core` | `Discrete` | `u32` | `BoundedCardinality(2^32)`, `CoverPreserving`, `AffineDomain` | `IntKey` |
| `NotNanF32`, `NotNanF64` | `core` | `Discrete` | `u32` / `u64` | `BoundedCardinality`, `CoverPreserving` | `NanError: Display + core::error::Error`; `-0.0 -> 0.0`; `IntKey` |
| `core::time::Duration` | `core` | `Discrete` | `u128` | `BoundedCardinality`, `AffineDomain(Duration)` | Tested unconditionally under `alloc`-only & embedded |
| `EpochNanos(pub i128)` | `core` | `Discrete` | `u128` | `BoundedDomain`, `CoverPreserving`, `Ranked`, `AffineDomain(Duration)` | Discrete UTC alternative to `SystemTime`; `TryFrom<SystemTime>` (`std`) |
| `String`, `Vec<u8>` | `alloc` | `Covered` | `String` / `Vec<u8>` | `LowerBounded` (`""` / `[]`), `!UpperBounded`, `Extensional` | `succ = + "\0"` / `+ [0u8]`; `Box<[W]>` (`0` side bits) |
| `SystemTime`, `Instant` | `std` | `Continuum` | identity | `!Extensional`, `!LowerBounded`, `!UpperBounded` | Structural membership only; `==` fails `E0369`, `is_subset` fails `E0277` |
| `jiff::civil::{Date, Time, DateTime}`, `Timestamp`, `SignedDuration` | `jiff-0_2` | `Discrete` | `u32` / `u64` / `u128` | `BoundedCardinality`, `CoverPreserving`, `AffineDomain(Duration)` | 1 ns exact; `Date`/`Time` get `IntKey` |
| `time::{Date, Time, PrimitiveDateTime, UtcDateTime, Duration}` | `time-0_3` | `Discrete` | `u32` / `u64` / `u128` | `BoundedCardinality`, `CoverPreserving`, `AffineDomain(Duration)` | Guard tests against `time/large-dates`; `Date`/`Time` get `IntKey` |
| `(A, B)` (bare tuple) | `core` | — (`!OrderedDomain`) | — | `Domain`, componentwise `Poset`/`Lattice`/`BoundedLattice`, `FiniteDomain` | Prevents accidental 1D stripes when 2D `ProductRegion` is meant |
| `Lex<(A, B)>` | `core` | `Discrete` | `(A::Word, B::Word)` *(when `A, B: WordCodec`)* | Separated bounds: `OrderedDomain`/`DiscreteDomain`/`BoundedDomain` iff `A, B: DiscreteDomain + BoundedDomain`; `WordCodec` adds `A, B: WordCodec`; `Ranked` guarded on stable 5-class `CardClass` (`Singleton`/`Below64`/`Exact64`/`Above64`/`FullU128`) `ProductRankSpec` (zero `generic_const_exprs` — admitting `Lex<((), u128)>`, `Lex<(u128, ())>`, and `Lex<(u64, u64)>` while rejecting `Lex<(NonZeroU128, NonZeroU128)>` and `Lex<(u128, u128)>`); `BoundedCardinality` guarded on `ProductCardSpec` (admitting `<= u128::MAX`, rejecting `u64 x u64`, `NonZeroU128 x NonZeroU128`, `u128 x u128`) | Concrete `Discrete`/`Least`/`Greatest` eliminates `E0275` (`[verified]`) |
| `RealF32`, `RealF64` | *(withheld)* | — | — | Withheld from Phase 1 | Deferred until continuum measurement rounding/overflow policy is specified |

### 3.4 Hardened Macros (`newtype_domain!`, `newtype_codec!`, `bounded_domain!`)

All emitted paths qualify `::core::*` and `$crate::domain::*` so `#![no_std]` `#![no_implicit_prelude]` renamed-facade consumers compile cleanly (`[verified]` in `evidence/tests/core-lab-probes.md`):
- **`newtype_domain!`:** Whole-carrier delegation only (`extrema(...)` narrowing removed). Delegates `Density`, `Lower`, `Upper`, AND **`WordCodec::{into_word, with_word}`** (preserving zero-alloc `Interval::contains`/`intersects` on non-`Copy` `String`/`Vec<u8>` wrappers). Gates `CoverPreserving` and `BoundedCardinality` via `__private::{CoverSpec<Tag = True|False>, BoundedSpec<FitsU128 = True|False>}` associated-type tags — preventing `MyChar(char)` from forging `CoverPreserving` (`E0271`) and `MyU128(u128)` from forging `BoundedCardinality` (`E0271`), while allowing manual downstream impls with zero `E0119` (`[verified]`).
- **`newtype_codec!`:** Emits `Domain` + `WordCodec` only for opaque identifiers (`SnowflakeId(u64)`), automatically satisfying `IntKey` without acquiring `OrderedDomain` or `IntervalKey`.
- **`bounded_domain!`:** Uses `RangeInclusive::start`/`end`, `abs_diff`, compile-time `assert!(LO <= HI)`, private inner field, clamped `succ`/`pred`/`decode`, and `BoolTag` `BoundedSpec` — handling negative signed bounds (`Celsius(i16) in -40..=125`, `CARDINALITY == 166`) AND full `u128` bounds (`FullU128(u128) in 0..=u128::MAX`, `checked_count() == None`, zero `E0600`/`E0080`, `count()` rejected via `E0271`) (`[verified]`).

### 3.5 Unified `Scoped<C, S: ScopeId>` and `Universe<V>`

- `Scoped<C, S: ScopeId>` (`frost-domain`) checks `self.scope == other.scope` **before** any empty, all, or identity shortcut (`[CTX-KEY]`), returning `Err(ScopeMismatch { left, right })` even on empty-vs-empty across distinct scopes or revisions.
- `Universe<V: IntervalKey>` (`frost-interval`) wraps `Shared<FrozenIntervalSet<V>>` with `Arc::ptr_eq` fast-path equality and implements `ScopeId`.
- `Scoped::try_in_universe` returns **`OutOfUniverse<V> { pub outside: Interval<V> }`** (with optional `point_witness() -> Option<V>`), returning `Interval::open(x, y)` cleanly on unbounded `DenseDomain` sets (`[verified]`).
- Blanket `Region`/`BooleanRegion` and recursive `SnapshotValue` impls for `Scoped<C, S>` live in `frost-core` (`#[cfg(feature = "domain")]`), avoiding `E0117` orphan failures (`[verified]`).

---

## 4. Disjoint Collections, `RawIntervalMap`, `FrozenIntervalTree`, Regions, and Integer Bridge

### 4.1 Disjoint Sets (`FrozenIntervalSet<V>`, `IntervalSet<V>`)

- **Zero-slack frozen layouts (`[proposed]`):**
  - `Discrete` and `Covered` (`String`, `Vec<u8>`): `Box<[V::Word]>` + `starts_inside: bool` (**0 side bits**, 0 side-bit branch).
  - `Dense` and `Continuum`: `DenseCuts<V::Word> { words: Box<[V::Word]>, above: Box<[u64]> }` + `starts_inside: bool` (trailing padding bits cleared; published via `into_boxed_slice()`).
- **2-Phase Deferred-`Drop` Owning `Box<Node>` B+tree (`IntervalSet<V>`):**
  - Replaces unsafe/fragile slab structures with owning `Box<Node<E>>` (`Leaf { keys: Vec<E> }`, `Branch { seps: Vec<E>, children: Vec<Box<Node<E>>>, counts: Vec<usize> }`) with bounded live buffer capacities (`L`/`F`) and immediate empty-node reclamation.
  - **Phase 1 (Planning):** Performs joint two-path planning for `toggle_pair(lo, hi)` — all `Ord::cmp`, separator `Clone`, codecs, and `Vec` reservations — before any live mutation.
  - **Phase 2 (Move-only Commit + Deferred `trash`):** Performs move-only tree edits, moves every displaced boundary `E`, separator, and merged `Box<Node>` into a deferred `trash` buffer, publishes `(root, len, starts_inside)`, and drops `trash` afterward.
  - **Phase-split unwind oracle:** Planning-phase panics (`Ord`/`Eq`/`Clone`) MUST leave **pre-commit contents** intact with 0 double drops; deferred-`Drop` panics in `trash` MUST leave **committed contents** structurally valid with 0 double drops.
- **Lifecycle & Read Traits:** `SetContains<Q>`, `BatchContains<Q>`, `ValueElements`, `WideCardinality`, `run_count()` (**never** `Len` on interval sets), `freeze()` / `FreezeWith<Intervals>` / `From<IntervalSet<V>> for FrozenIntervalSet<V>` / `FreezeWith<Shrink>`, `thaw()`, `SnapshotValue` (frozen only; `IntervalSet` fails `E0277`).

### 4.2 Canonical `FrozenIntervalMap<V, T>` vs `RawIntervalMap<V, T>`

- **Strict Canonical Isolation (`[verified]` in lab; production `[proposed]`):**
  - `FrozenIntervalMap<V, T>` (`{ cuts, slots: Box<[Option<T>]>, entry_count }`; optional `PackedSegments<T>` gated on `>= 25%` byte savings via calibration) **ALWAYS** enforces adjacent equal-value coalescing (`[IMAP-COALESCE]`, retaining left-run representative `[SET-REP]`):
    - `from_entries(iter)` (`T: Clone + Eq`): last-writer sweep with use-count move-on-final-use (zero wasted clones on occluded entries).
    - `try_from_disjoint(Vec<(Interval<V>, T)>) -> Result<Self, Rejected<Vec<(Interval<V>, T)>, Overlap<V>>>` (`T: Eq`, **`!Clone` allowed!**): performs index-only pre-move overlap detection AND adjacent `T::eq` coalescing before moving payloads (`!Eq` fails `E0277` `[verified]`), guaranteeing `try_from_disjoint` and `from_entries` produce identical canonical segments and structural `PartialEq`.
  - **`RawIntervalMap<V, T>`:** Isolates `!Eq` payloads and custom-equivalence (`*_by`) uncoalesced segments, exposes `normalize(self) -> FrozenIntervalMap<V, T> where T: Eq`, and is **explicitly excluded from `SnapshotValue` (`E0277`)** so uncoalesced maps cannot bypass canonical snapshot equality.
  - **Mutable `IntervalMap<V, T>`:** Owning full-record `(lo, hi, T)` B+tree with the same 2-phase deferred-`Drop` unwind contract; supports `!Clone`/`!Eq` whole-entry writes (`try_insert`, `remove_entry`, `take_overlapping`) and `T: Clone + Eq` range-splitting writes (`insert`, `remove`, `update_range`).
  - `Vec<(Interval<V>, T)>` `FreezeWith` plan adapters are intentionally omitted to avoid widening `Vec` inference under `interval` and to avoid `LastWins` partial-split `!Clone` conflicts.

### 4.3 Overlapping Containers (`FrozenIntervalTree<V, T>` and `IntervalTree<V, T>`)

`FrozenIntervalTree<V, T>` models a finite multiset `Bag<(Interval<V>, T)>` — a distinct semantic family from single-valued `FrozenMap<V, T, Intervals>` (`FrozenMultimap<_, _, Intervals>` fails `E0277` naming `FrozenIntervalTree`):
- **Frozen Layout (`[proposed]`):** Static centered interval tree partitioning nonempty canonical intervals on the **median canonical lower cut** (bounding depth `<= 32`), emitting nonempty center buckets only: `records: Box<[Record<V::Word, T>]>`, `buckets: Box<[Bucket]>`, `by_lo: Box<[u32]>`, `by_hi: Box<[u32]>`.
- **Preflight & Zero-Alloc Traversal:** Preflights `u32` record, bucket, and offset limits (reserving `u32::MAX` sentinels) before moving `!Clone` payloads; factors build and `[u32; 64]` stack traversal onto payload-erased cut slices (`0` heap allocations, worst-case **`O(log n + k)`** for `stab`/`overlapping` in deterministic bucket order).
- **Exact Query Semantics:** `entries()`/`coverage()` strictly ascending `(lo, hi, ordinal)`; `depth() -> FrozenIntervalMap<V, usize>` omits `0`-depth gaps; `preceding`/`following`/`nearest` (`AffineDomain`) tie-break by `(distance, lo, hi, entry_id)`; empty-query multisets obey `overlapping(∅) == ∅`, `contained_in(∅) == ∅`, `containing(∅) == all`.
- **Mutable `IntervalTree<V, T>`:** Max-end augmented B+tree with generational **`NonZeroU64` `EntryId`** (zero wrapping ABA), atomic slot-table + B+tree 2-phase deferred-`Drop` commit, and **sparse `EntryId` thaw lookup** (compact table rather than dense `max_slot` allocation when thawing a single surviving entry at `slot = 999_999`).

### 4.4 Regions (`frost::region`)

- `Region` (`is_all`, `contains`), `Convex`, `BooleanRegion` (`symmetric_difference`, `complement_in`).
- `CyclicInterval<V>` (`Copy`, `V: CyclicDomain: BoundedDomain`) & `CyclicSet<V>` (wrap-around `arcs()`, `BooleanRegion`).
- `ProductRegion<A, B>` (`Copy`, zero-alloc short-circuit `is_disjoint`, recursive `SnapshotValue` on `A: SnapshotValue, B: SnapshotValue`).
- `ProductSet<V, R>` (`FrozenIntervalMap<V, R>` for `R: BooleanRegion + Eq + Clone`, recursive `SnapshotValue` on `R: SnapshotValue`; index-only empty-fiber filtering inside `try_from_disjoint_filtered` before moving so `OverlapError` returns all input entries including empty fibers with `0` premature drops `[verified]`).
- `LatticeInterval<V>` (`Poset` for `new`/`contains`, `Lattice` for `intersection`/`hull`, `BoundedLattice` for `all`/`Region`), `DownSet<V>`, `UpSet<V>`, and `FiniteSet<V>` (panicking consistently on out-of-range `from_index`).

### 4.5 Acyclic Integer-Interval Bridge (`#[cfg(all(feature = "interval", feature = "int-set"))] -> frost-integer/int-set`)

- **Forward (`FrozenIntSet<K>` -> `FrozenIntervalSet<K>`):** `frost_integer::__private::word_runs(&FrozenIntSet<K>)` streams ascending inclusive `(K::Word, K::Word)` runs across all 4 `Storage<W>` variants in `O(1)` scratch. Bitmap run extraction computes **`lo + (u64::from(run_len) - 1)`** (never `lo + run_len - 1`), verified on forced-`Dense`, `Paged256`, and `Chunked::Bitmap` `{u64::MAX}` singletons in debug and `--release` (`[verified]`).
- `frost-interval` exposes `FrozenIntervalSet::from_int_set(&FrozenIntSet<K>)`, `From<&FrozenIntSet<K>>`, and `FreezeWith<Intervals>` under **`K: IntKey + DiscreteDomain + BoundedDomain`** in one uniform `O(word_runs)` streaming pass (zero specialization), coalescing adjacent runs whenever `prev_hi.succ() == Some(next_lo)` — admitting `char` across `'\u{D7FF}'..='\u{E000}'` into 1 span / 2 cuts while rejecting opaque (`SnowflakeId`), dense (`DenseWord`), and unbounded (`UnboundedSub`) types with `E0277` (`[verified]`).
- **Reverse (`FrozenIntervalSet<K>` -> `FrozenIntSet<K>`):** `try_to_int_set(&self, policy: IntBridgePolicy)` (`K: IntKey + DiscreteDomain + BoundedDomain`) preflights domain cardinality **over borrowed `self.cuts` BEFORE allocating any output `Vec`** via checked `Ranked` difference in `u128` (or allocation-free bounded `succ()` up to `policy.max_members + 1`), asserting **`0` allocs and `0` reallocs** when rejecting `FrozenIntervalSet::<u64>::all()` in debug and `-C opt-level=3` (`[verified]`), then allocates exact output and emits only domain-valid members via `succ()` (never injecting UTF-16 surrogates `0xD800..=0xDFFF`).

---

## 5. Locked Formal Law Catalog (25 Domain & Interval Laws `[proposed]`)

Registered additively in `docs/design/algebra/catalog.json` and `docs/design/algebra/proof-obligations.md` (preserving all 31 existing algebra laws):

| Law ID | Chapter | Formal Contract & Negative Oracle Requirement |
|---|---|---|
| `DOM-ORDER` | `domains.md` | 3 rungs (`Domain`, sibling `WordCodec` and `OrderedDomain`); `[DOM-CODE]` full-field reconstruction, canonical accepted words, strict order preservation, blanket `IntKey` for `Copy` `u32`/`u64` codecs |
| `DOM-STEP` | `domains.md` | `DiscreteDomain`: mutually inverse `succ`/`pred` stopping at extrema; `CoverPreserving`: `code(succ x) == code(x) + 1` (checked on `char` surrogate gap and sparse domains) |
| `DOM-DENSITY` | `domains.md` | `DenseDomain`: interior witness `x < z < y`; `Continuum`: order/membership only (`E0369`/`E0277` on extensional ops); sealed `Extensional` on `Discrete`, `Covered`, `Dense` only |
| `DOM-COVER` | `domains.md` | `CoveredDomain::succ` returns unique least greater key or `None` at max; canonicalizes `Above(x)` -> `Below(y)` or `Top`; tested on `String` (`+ "\0"`), `Vec<u8>`, and finite chains |
| `DOM-RANK` | `domains.md` | Non-blanket `Ranked`: `rank(least()) == 0`, `rank(succ x) == rank(x) + 1` up to `2^128`; `checked_count() -> Option<u128>` returns `None` iff count `> u128::MAX`; `count() -> u128` requires `BoundedCardinality` |
| `DOM-CYCLE` | `domains.md` | `CyclicDomain: BoundedDomain`: fixed orientation, `closed(a, a)` singleton, `(a, a)` empty, complement stays cyclic arc, intersection yields `CyclicSet` (`<= 2` arcs) |
| `DOM-FINITE` | `domains.md` | `FiniteDomain`: `index`/`from_index` bijection with `0..CARDINALITY` (permits `0`), rejects `>= CARDINALITY` including `usize::MAX`, checked finite product cardinality |
| `DOM-POSET` | `domains.md` | Reflexive, antisymmetric mod `Eq`, transitive (rejects string length preorder); `DownSet`/`UpSet` antichain equality; bare `(A, B)` componentwise `Poset` |
| `DOM-LATTICE` | `domains.md` | `meet` GLB / `join` LUB universal properties, `BoundedLattice` bottom/top identities; tested on diamond and non-distributive 5-element lattices |
| `DOM-NEWTYPE` | `domains.md` | `newtype_domain!` delegates full carrier + `WordCodec::{into_word, with_word}` with `__private` `CoverSpec`/`BoundedSpec` gating; `bounded_domain!` enforces private field, `LO <= HI`, clamped `succ`/`pred`/`decode` |
| `RANGE-CUT` | `intervals.md` | All 9 `(Bound, Bound)` pairs map included lower / excluded upper -> `Below` and excluded lower / included upper -> `Above`, preserving point predicate on reversed/equal bounds |
| `RANGE-BORROW` | `intervals.md` | Required 5-method `DomainQuery<Q>` + `DomainEndpoint<E>` + `QueryRange<V>` agree with owned endpoints everywhere (including `0` stored cuts on `all()`), `0` heap allocs, no cross-domain leak |
| `IV-CANON` | `intervals.md` | Canonical cut normalization is idempotent, preserves membership, yields unique `Interval::empty()` (`Default`), and satisfies `Eq <=> equal denotation` + `Hash` coherence on extensional domains |
| `IV-OPS` | `intervals.md` | `intersection` = `A ∩ B`; `difference`/`symmetric_difference`/`union` emit `Pieces` (0, 1, or 2 nonempty maximal intervals); `hull` is least convex superset; `gap` = `hull \ (A ∪ B)` |
| `ALLEN-PARTITION` | `intervals.md` | Two proper extensional canonical spans satisfy exactly 1 of 13 `Relation` variants; empty operand yields `None` |
| `ALLEN-CONVERSE` | `intervals.md` | `Equals` self-converse; 6 forward/converse pairs swap on reversal; `r.converse().converse() == r` |
| `ALLEN-COMPOSE` | `intervals.md` | Full 169-cell `RelationSet` composition table matches 6-endpoint abstract model (3,375 triples, 169 nonempty cells, 409 valid ordered triples; independent oracle rejects any flipped bit) |
| `ISET-BOOLEAN` | `sets.md` | Pointwise OR, AND, difference, XOR, complement-in-`U`, `is_subset`, `is_disjoint`; pre-shortcut `Scoped`/`Universe` validation (`[CTX-KEY]`, `[DOM-IMAGE]`) |
| `ISET-MINIMAL` | `sets.md` | Ordered, nonempty, maximal, pairwise-disjoint runs with an absent member between consecutive runs; representation-independent equality across tree shapes |
| `IMAP-POINT` | `maps.md` | Denotes `U -> Option<T>`; overwrite, erase, last-writer construction, overlay, and lifted `merge_with` match point-table oracle |
| `IMAP-COALESCE` | `maps.md` | Default coalescing requires substitutive `T: Eq` retaining left representative (`[SET-REP]`); uncoalesced `!Eq` / `*_by` segments isolated in `RawIntervalMap` until `normalize()` |
| `IMAP-OWN` | `maps.md` | Read-only combinators (`merge_with`, `intersection_with`, `map_values`, `aggregate`) require no `Clone` on inputs; callbacks run in ascending cut order once per refinement slab; exact drop counts on unwind |
| `IV-PHASE` | `frozen.md` | Consuming `freeze`/`thaw` preserves denotation, entry IDs, partition policy, iteration order, and snapshot immutability after subsequent edits |
| `ITREE-BAG` | `interval-trees.md` | Finite bag of nonempty `(EntryId, Interval<V>, T)` occurrences preserving duplicates; empty insert returns `None` without mutating; remove-by-ID removes only that occurrence |
| `ITREE-QUERY` | `interval-trees.md` | `stab`, `overlapping`, `contained_in`, `containing` match linear scan by sorted `(EntryId, payload)` multiset; empty query: `overlapping(∅) = ∅`, `contained_in(∅) = ∅`, `containing(∅) = all` |

---

## 6. Baseline Defect Disposition Summary (`E0`–`E3`)

| Row Cluster | Scope Closed | Owner Phase & Gate |
|---|---|---|
| `PKG` (`B1`), `EXAMPLE` (`B2`), `FEATURES` (`B3`) | `exclude = ["verification/**", "fuzz/**"]`, facade `examples/interval.rs` (`#[test] fn interval_readme_scenario`), `[workspace.dependencies]` temporal crates (`jiff`, `time`; `chrono-0_4` excluded per `RUSTSEC-2026-0543`), `frost::backend::{jiff,time}`, normal-graph `make feature-isolation`, `thumbv7em`/`thumbv6m` `make embedded` (`[spike-required]`) | `E0` (`T02`, `G0`/`G1`) -> `E1` (`T11`) |
| `REPLAY`, `PRIVATE`, `BOUNDARIES`, `UNWIND` | Pinned `proptest 1.12.0` `Direct` replay (`cases: 0`, count = 1) + minimized histories, `pub(crate)` `kernel`/`tree`, `#[cfg(test)]` `BoundaryTree::check`, `DenseCuts` `0..513` bit seams, 2-phase deferred-`Drop` owning `Box<Node>` B+tree with phase-split unwind sweeps | `E0` (`T03`, `G2`) -> `E2` (`T23`, `G5`) |
| `TIME`, `TOPOLOGY`, `RANK`, `EXTREMA`, `CODEC`, `POSET`, `NEWTYPE`, `CONSUMER` | `jiff-0_2`/`time-0_3` exact 1ns codecs (`chrono-0_4` excluded per `RUSTSEC-2026-0543`), `Continuum` `SystemTime`/`Instant` + `EpochNanos`, non-blanket `Ranked`, `LowerBounded`/`UpperBounded`, density-sealed `ExtensionalDomain`, blanket `IntKey` deleting `15` duplicate codecs (`+ bool`) & updating `13` compiled + `4` doc sites, componentwise `(A, B)` vs separated-bound `Lex`, hardened `newtype_domain!`/`bounded_domain!`, isolated `#![no_implicit_prelude]` `domain-downstream` | `E1` (`T13`–`T15`, `G3`/`G4`) |
| `MAP`, `RETAIN`, `CURSOR`, `WINNER`, `ARENA`, `MOVES`, `WORDS`, `BORROW`, `SCOPE`, `SNAPSHOT`, `TREE-ALLEN` | Canonical `FrozenIntervalMap` vs `RawIntervalMap`, zero-slack `Box<[W]>` (`100k -> 1`), `O(log n)` `DoubleEndedIterator` cursors, move-on-final-use `from_entries`, `{u64::MAX}` bitmap run fix & zero-alloc `try_to_int_set`, `OutOfUniverse<V>` interval witness, recursive `SnapshotValue`, balanced `FrozenIntervalTree` + `NonZeroU64` `IntervalTree` + 169-cell Allen algebra | `E2`–`E4` (`T23`–`T24`, `T34`, `T41`, `G5`–`G7`) |
