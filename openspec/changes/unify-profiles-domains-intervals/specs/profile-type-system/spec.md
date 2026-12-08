## Purpose

Define additive concrete-first family aliases, alloc-scoped default resolution, profile-honest mutation, facade-sealed markers, generic map combinators, borrowed ordered ranges, and unsized batch read capabilities.

## ADDED Requirements

### Requirement: Additive Stored-defaulted family aliases under alloc
In every build enabling `alloc`, `FrozenSet<K>`, `FrozenMap<K, V>`, `FrozenBag<K>`, `FrozenMultimap<K, V>`, `FrozenSetMultimap<K, V>`, `FrozenBimap<L, R>`, and `FrozenList<T>` SHALL resolve to identical `Stored` concrete engines across `alloc`, `std`, `alloc`+temporal, framework, `alloc,int-set`, `alloc,interval`, and all-feature builds, preserving concrete-profile covariance and unbounded fields (`Hashed<S>` under `std`).

#### Scenario: Alloc-enabled consumer builds preserve Stored alias identity and std-gated Hashed bounds
- GIVEN separate `alloc`, `std`, `alloc,jiff-0_2`, `alloc,time-0_3`, `alloc,serde-1`, `alloc,int-set`, `alloc,interval`, and all-feature builds compiling unbounded `Holder<K>(FrozenSet<K>)` plus the inference corpus, `HashHolder<K, S>(FrozenSet<K, Hashed<S>>)` in `std` and all-feature builds only, and an `alloc`-only negative probe referencing `Hashed`
- WHEN each build constructs, converts via `Into`/`freeze_with`, and queries `FrozenSet<u32>` and `FrozenMap<String, u32>`
- THEN every `alloc` build resolves identical concrete types, bounds, and thaw partners with zero inference ambiguity, `HashHolder` compiles unbounded under `std`, and `Hashed` fails in `alloc`-only (`E0412`/`E0432`)

#### Scenario: Isolated builds without facade alloc expose concrete engines without pulling frost-stored or frost-buf
- GIVEN isolated builds enabling `--no-default-features --features {int-set,interval}` (which activate internal `frost-core/alloc` and `frost-domain/alloc` without enabling the facade `alloc` feature)
- WHEN consumers construct and query `FrozenIntSet<u32>` and `FrozenIntervalSet<u32>` via concrete types and `<P as SetProfile<K>>::Frozen`
- THEN each build compiles cleanly without the facade `alloc` feature, `frost-stored`, or `frost-buf`, while `Stored`-defaulted aliases remain gated on facade `alloc`

#### Scenario: Lifetime covariance across concrete Stored and Hashed profiles
- GIVEN `FrozenSet<&'static str>`, `FrozenSet<&'static str, Hashed>`, `FrozenMap<&'static str, &'static str>`, `FrozenMap<&'static str, &'static str, Hashed>`, `FrozenMultimap<&'static str, &'static str>`, and `FrozenBimap<&'static str, &'static str>`
- WHEN coerced to a shorter lifetime `'a`
- THEN compilation succeeds without invariance errors

### Requirement: Profile-honest mutation and GAT map combinators
Frozen-only profiles (`Encoded`) MUST reject `MutableSet`, `MutableMap`, `MutableBag`, `MutableMultimap`, and `MutableSetMultimap` with `E0277` naming fallible freeze plans. `FrozenMapEngine` combinators SHALL map `V -> V2` via GAT `MapProfile::Frozen<V2>` while preserving the concrete profile without extra caller bounds.

#### Scenario: All five Mutable Encoded aliases fail E0277 while Mutable Intervals compiles
- GIVEN compile-fail probes for `MutableSet<u32, Encoded>`, `MutableMap<u32, String, Encoded>`, `MutableBag<u32, Encoded>`, `MutableMultimap<u32, String, Encoded>`, and `MutableSetMultimap<u32, String, Encoded>`, plus positive `MutableSet<u32, Intervals>` and `MutableMap<u32, String, Intervals>`
- WHEN compiled
- THEN all five `Encoded` mutable aliases fail with `E0277` naming fallible freeze plans and both `Intervals` mutable aliases compile cleanly

#### Scenario: Profile-preserving heterogeneous map join compiles
- GIVEN a generic function over `E: FrozenMapEngine` joining `&E` with `&FrozenMap<E::Key, V2, E::Profile>`
- WHEN called on `Stored`, `Encoded`, and `Intervals` maps
- THEN compilation succeeds without extra profile bounds

### Requirement: Facade-enforced profile seals and hidden private paths
A downstream crate depending solely on `frost-collections` MUST fail with `E0277` when forging any bounded profile or mutable-profile impl for upstream markers (`Encoded`, `Intervals`) and with `E0119` when forging an unbounded profile impl (`Stored`, `Hashed<LocalS>`), and MUST fail with `E0433` or `E0603` when accessing `frost::__private`, any subcrate `__private`, or internal `sealed` modules. Internal direct `frost-core` dependencies follow the documented `CR-BOUND-2` workspace convention.

#### Scenario: Facade-only consumer cannot forge upstream profile markers or reach private seals
- GIVEN a downstream crate depending only on `frost-collections` attempting `impl SetProfile<Local> for Encoded`, `impl MutableSetProfile<LocalIntKey> for Encoded`, `impl SetProfile<Local> for Intervals`, `impl SetProfile<Local> for Hashed<LocalS>`, paths `frost::__private` / `frost::profile::__private`, and `frost::family::BimapSideBuild`
- WHEN compiled alongside a positive sibling symbol through the same features
- THEN `Encoded` and `Intervals` forgeries fail with `E0277`, `Hashed<LocalS>` forgery fails with `E0119`, `__private` paths fail with `E0433`, and `frost::family::BimapSideBuild` fails with `E0603`

### Requirement: Zero-allocation unsized batch queries with pre-write length checks
`BatchContains<Q: ?Sized>`, `BatchValueRef<Q: ?Sized>`, and `BatchMultimapSliceRef<Q: ?Sized>` SHALL support unsized trait objects and contiguous sized slices with exact per-slot scalar parity and zero heap allocation. Every batch method MUST panic before querying or mutating output when `queries.len() != out.len()`, including on empty collections, leaving every output sentinel unchanged.

#### Scenario: Real map, multimap, and unsized view batch parity with zero allocation
- GIVEN `FrozenSet<String>` behind `&dyn BatchContains<str>`, `FrozenMap<String, String>` behind `&dyn BatchValueRef<str, Value = String>`, an unsized-value view behind `&dyn BatchValueRef<str, Value = str>`, and `FrozenMultimap<String, u32>` behind `&dyn BatchMultimapSliceRef<str, Value = u32>`
- WHEN queried with slices containing hits, misses, and duplicates
- THEN every output slot equals scalar lookup in caller order with zero heap allocations or reallocations

#### Scenario: Shorter and longer output slices panic before touching sentinels even when empty
- GIVEN empty and non-empty collections paired with shorter and longer `out` slices pre-filled with distinguishable sentinels plus a scalar-call counter
- WHEN each `*_batch` or `*_ref_batch` method is called across `BatchContains`, `BatchValueRef`, and `BatchMultimapSliceRef`
- THEN every call panics naming the method and both lengths with zero scalar evaluations and every sentinel slot unchanged

### Requirement: Zero-allocation borrowed ordered ranges with BTreeMap parity
`Stored` ordered sets and maps SHALL accept `.range("a".."f")`, `.range(..)`, `by_bounds`, `by_endpoint_bounds`, and `range_by_bounds` with zero heap allocation, preserve `'static` key lifetimes under short-lived prefixes, match empty non-panic / non-empty panic parity, and satisfy the `design/03-domains-encoded-and-intervals.md` §4.2 and `ADR-0019` seek ceilings.

#### Scenario: Borrowed string ranges preserve static lifetimes, empty parity, and bounded range_mut seeks
- GIVEN empty and populated `FrozenMap<String, u32>`, `FrozenMap<&'static str, u32>`, `FrozenSet<String>`, `MutableOrderedSet<MeasuredKey<String>>`, and `MutableOrderedMap<MeasuredKey<String>, u32>` at sizes `N = 1,000` and `N = 10,000`
- WHEN queried with literals, a short-lived local prefix, inverted or `(Excluded("x"), Excluded("x"))` bounds, and double-ended `range_mut`
- THEN valid ranges match ascending and descending order with zero allocations, `'static` keys stay `'static`, empty collections return empty without panicking, non-empty invalid bounds panic, and range seeks satisfy the `design/03-domains-encoded-and-intervals.md` §4.2 / `ADR-0019` comparison bounds
