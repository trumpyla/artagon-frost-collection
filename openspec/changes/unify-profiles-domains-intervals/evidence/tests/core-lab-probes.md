# Test Evidence: Core Architecture Prototype Lab Probe & Test Receipt

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:profile-type-system`, `@spec:value-domains`, `@spec:encoded-collections`, `@spec:multimap-bimap-collections`, `@spec:interval-collections`, `@spec:concurrent-snapshots`  
**Status:** `[verified]` in the offline 12-crate core architecture prototype lab (`rustc 1.99.1`, LLVM `23.1.1`, Edition `2024`, `--offline`); production workspace landing remains `[proposed]`.

---

## 1. Execution Environment, Safety Boundary & Verification Methodology (`[verified]`)

- **Toolchain & Host:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`, `cargo 1.99.1`, Rust Edition `2024`, `--offline`, `Darwin arm64` (`Apple M2 Pro`).
- **Safety Boundary:** `#![forbid(unsafe_code)]` across all **12 prototype workspace crates** (`lab-domain`, `lab-core`, `lab-integer`, `lab-interval`, `lab-concurrent`, `lab-facade`, `lab-consumer-alloc`, `lab-consumer-isolated`, `lab-consumer-direct-core`, `lab-consumer-infer-min`, `lab-consumer-infer-all`, `lab-consumer`). One isolated non-workspace standalone fixture mocked an external `GlobalAlloc` dev-dependency to verify `#![forbid(unsafe_code)]` Edition `2024` `#[global_allocator]` behavior honestly.
- **Hardened Non-Vacuous Probe Grader:**
  - Removed `#![allow(dead_code, unexpected_cfgs)]`; every compile probe is invoked via `fn main() { probe(); }` with `--cfg probe_active --cfg probe_<name>` + `-D unexpected-cfgs` + exact `--check-cfg` lists.
  - Built-in self-test `anti_vacuity_sentinel` fails with **`E0425`** (`cannot find function probe in this scope`), proving zero vacuous `PASS` verdicts.
  - Diagnostic substring checks inspect ONLY structured compiler JSON (`message`, `children`, `spans[*].label`) — **never** `rendered` source echo.
  - Every `FAIL` probe requires non-empty `expected_codes` (`BORROWCK` for borrow-checker diagnostics with `code: null`).
- **Execution Totals:**
  - **Strictly-graded compile & standalone probes:** **`104 / 104`** matched expectations PLUS `anti_vacuity_sentinel -> E0425` (`0` vacuous passes, `0` source-echo matches, `0` ungraded failures).
  - **Workspace test suites (`cargo test --offline --workspace`):** **`18 passed, 0 failed`** in both debug (`0.50s`) and `--release` (`0.04s`) across 27 suites (`0` warnings).
  - **Feature-tier & inference corpus checks:** `lab-domain --no-default-features`, `lab-core --no-default-features`, `lab-consumer-infer-min`, and `lab-consumer-infer-all` all compiled and passed with `0` warnings.

---

## 2. Key Verified Runtime & Structural Invariants (`18/18` Debug & Release Tests)

1. **Edition 2024 `#[global_allocator]` under `#![forbid(unsafe_code)]` & Zero-Alloc Queries:** Both direct `std::alloc::System` and an external `GlobalAlloc` wrapper crate compile with `0` errors and `0` warnings under `#![forbid(unsafe_code)]` in Rust `1.99.1` Edition `2024`. Executed in BOTH debug and `-C opt-level=3`, separate positive controls verified fresh-alloc (`after_alloc > before_alloc`) and full `Vec` realloc (`after_realloc > before_realloc`, `allocs=8 reallocs=6 deallocs=1`) fail `is_zero_alloc_delta`, while `Interval::<String>::{contains, intersects}`, `Interval::<Vec<u8>>::{contains, intersects}` (via `with_word`), and `FrozenIntervalSet::<u64>::all().try_to_int_set(...)` rejection preflight recorded **`0` allocations and `0` reallocations**.
2. **`{u64::MAX}` Bitmap Run Extraction:** Fixed bitmap run extraction to `lo + (u64::from(run_len) - 1)`; verified `{u64::MAX}` forced `Dense` and `Paged256` singletons plus `(u64::MAX - 4096)..=u64::MAX` forced `Chunked::Bitmap` in debug and `--release`.
3. **5-Phase Simultaneous-Live Staging `Layout` Preflight:** Verified both individual-layout overflow (`16,777,216 * 128 B > i32::MAX`) and aggregate-only 32-bit overflow across simultaneously-live staging phases (`25M * (32 + 64) B = 2.4 GB > i32::MAX -> Err(BuildError::Size)`) prior to allocation or `SetStorage::build`.
4. **`u128` Eligibility-First `auto()` Selector:** Verified `110M` stride-64 (`880 MB * 5 > u32::MAX`) selects `Dense` without 32-bit overflow; `18 KiB`-capped `random16` selects eligible `Chunked`; uncapped `random16` selects `Dense`.
5. **Pre-Move Recovery, Canonicality, Bags, Ranges & Batch Sentinels:** Verified 4-check `NonCanonicalCode` validation, 5-op bag oracle (`sum`/`max_union`/`intersection`/`difference`/`absolute_difference`) + `u64` total-only overflow (`u64::MAX + 1`), `ProductSet` index-only empty-fiber filtering (`0` premature drops on `OverlapError`), `!Clone` `try_union_owned` & `SnapshotStore::publish_if_current` (`0` drops), inner-`Arc` `keys_set()` survival after store drop, `O(log n + k)` `MutableOrderedMap::range_mut` (`< 250` comparisons on `10,000` keys) + empty-collection non-panic `[ORD-RANGE-PARITY]`, and `#[track_caller]` `Batch*` length-mismatch panics (shorter & longer `out`, distinguishable sentinels, `0` scalar `Ord` evaluations).

---

## 3. Probe Summary by Functional Category (`104 / 104` + Sentinel)

| Functional Category | Probes | Passed / Matched | Key Verified Diagnostic Codes |
|---|---:|---:|---|
| Anti-vacuity self-test sentinel | 1 | 1 / 1 | `E0425` |
| Option A projection inference, covariance & `A2` elimination (`A1`/`A2`/`INTKEY`) | 16 | 16 / 16 | `E0283`, `E0599`, `E0277`, `E0116`, `BORROWCK` |
| Unbounded fields, `FrozenSetEngine`, adaptive & multimap/seq profiles (`PROF`) | 9 | 9 / 9 | `E0277`, `E0284`, `BORROWCK` |
| Generic per-`(marker, K)` profile & domain topology seals (`SEAL`) | 13 | 13 / 13 | `E0277` (plus legacy single-param bypass proof) |
| Facade non-glob `__private` & bimap protocol privacy (`PRIV`) | 8 | 8 / 8 | `E0433`, `E0603` (plus direct-core convention boundary proof) |
| GAT `MapProfile` vs non-GAT, `?Sized` `Batch*` & `OrderedRange` (`GAT`/`BATCH`/`RANGE`) | 6 | 6 / 6 | `E0277`, `E0521`, `BORROWCK` |
| Composable `BimapEngine` (`9` pairs, `E0117` tuple elimination, hidden protocols) (`BIMAP`) | 6 | 6 / 6 | `E0117`, `E0277`, `E0599` |
| Leaf diagnostics (`Mutable*`, `Intervals`, `Hashed` list, manual `IntKey`, bare alias) (`DIAG`) | 9 | 9 / 9 | `E0277`, `E0119`, `E0599` |
| Recursive `SnapshotValue` & `PhantomData<K>` `Send + Sync` (`SNAP`/`SYNC`) | 6 | 6 / 6 | `E0277` |
| Domain topology, extrema, `Lex`, macros (`bounded_domain!`/`newtype_domain!`) (`DOM`/`B1`–`B3`) | 19 | 19 / 19 | `E0277`, `E0271`, `E0369`, `E0046`, `E0283`, `E0117`, `E0210` |
| Acyclic integer-interval bridge & canonical vs raw interval maps (`BRIDGE`/`IVMAP`) | 10 | 10 / 10 | `E0116`, `E0277` |
| Standalone Edition `2024` `#[global_allocator]` + zero-alloc queries (`ALLOC`) | 2 | 2 / 2 | Debug & `-C opt-level=3` (`0` allocs, `0` reallocs) |
| **Total Graded Probes (excl. sentinel)** | **104** | **104 / 104** | **`100%` exact status, code & structured diagnostic match** |

---

## 4. Complete Strictly-Graded Probe Classification Table (`104 / 104` + Sentinel)

| # | Functional Probe ID | Group | Expected / Actual | Code(s) | Exact Structured Diagnostic / Verified Property |
|---:|---|---|---|---|---|
| 0 | `anti_vacuity_sentinel` | `SELF-TEST` | FAIL / **FAIL** | `E0425` | `cannot find function probe in this scope` (anti-vacuity proof) |
| 1 | `a1_infer_default_stored` | `A1` | PASS / **PASS** | — | `fn f<K: Ord>(&FrozenSet<K>)` infers `K` with zero `E0283` |
| 2 | `a1_infer_encoded` | `A1` | PASS / **PASS** | — | `fn f<K: IntKey>(&FrozenSet<K, Encoded>)` infers `K` (0 extra `where`) |
| 3 | `a1_infer_intervals` | `A1` | PASS / **PASS** | — | `fn f<V: IntervalKey>(&FrozenSet<V, Intervals>)` infers `V` |
| 4 | `a1_infer_hashed_custom` | `A1` | PASS / **PASS** | — | `fn f<K, S>(&FrozenSet<K, Hashed<S>>)` infers `(K, S)` |
| 5 | `a1_infer_generic_kp` | `A1` | FAIL / **FAIL** | `E0283` | `type annotations needed` (simultaneous generic `(K, P)` uses capability traits) |
| 6 | `a1_infer_map_gat` | `A1` | PASS / **PASS** | — | GAT `FrozenMap<K, V>` infers `(K, V)` |
| 7 | `a1_infer_map_kv` | `A1` | PASS / **PASS** | — | Non-GAT `FrozenMapKV<K, V>` infers `(K, V)` |
| 8 | `a1_covariance_set_map_hashed` | `A1` | PASS / **PASS** | — | `&'static str -> &'a str` covariance across `Set`, `Map`, `Hashed` |
| 9 | `a1_value_path_bare` | `A1` | FAIL / **FAIL** | `E0599` | Bare `FrozenSet::from_iter_sorted` rejected without `::<_>` |
| 10 | `a1_value_path_inferred_arg` | `A1` | PASS / **PASS** | — | `FrozenSet::<_>::from_iter_sorted` and `FrozenSet::<_, Encoded>::from_keys` pass |
| 11 | `a1_snapshots_all_and_reject_mutable` | `A1` | PASS / **PASS** | — | `SnapshotStore::new` accepts `Stored`, `Encoded`, `Intervals` |
| 12 | `a1_snapshot_reject_mutable` | `A1` | FAIL / **FAIL** | `E0277` | `IntervalSet<u32>: SnapshotValue` not satisfied |
| 13 | `a2_covariance_set_fail` | `A2` | FAIL / **FAIL** | `BORROWCK` | `lifetime may not live long enough` (nominal `A2` wrapper is invariant) |
| 14 | `a2_cross_crate_inherent_e0116` | `A2` | FAIL / **FAIL** | `E0116` | `outside of the crate` (nominal wrapper blocks cross-crate inherent impls) |
| 15 | `a_generic_int_map_no_extra_bound` | `INTKEY` | PASS / **PASS** | — | Generic `FrozenIntMap<K, String>::get` needs zero `Into<u64>` / `IntWord` clause |
| 16 | `profile_unconditional_struct_fields` | `PROF` | PASS / **PASS** | — | All 10 unbounded `Stored`/`Hashed` struct fields compile (`Set`/`Map`/`Bag`/`Multimap`/`Bimap`) |
| 17 | `profile_frozen_set_engine_no_cycle` | `PROF` | PASS / **PASS** | — | `FrozenSetEngine` round-trip passes across all 4 profiles (`0` `E0391`/`E0275`) |
| 18 | `seal_profile_reject_downstream` | `SEAL` | FAIL / **FAIL** | `E0277` | Downstream `EvilProfile: __private::sealed::SetProfile` rejected |
| 19 | `seal_legacy_single_param_bypass_pass` | `SEAL` | PASS / **PASS** | — | Proves legacy single-param seal allowed downstream `impl LowerEnd<Evil> for Least` |
| 20 | `seal_generic_blocks_lower` | `SEAL` | FAIL / **FAIL** | `E0277` | `LowerBounded` not satisfied (generic `sealed::LowerEnd<V>` blocks forgery) |
| 21 | `seal_generic_blocks_upper` | `SEAL` | FAIL / **FAIL** | `E0277` | `UpperBounded` not satisfied (generic `sealed::UpperEnd<V>` blocks forgery) |
| 22 | `seal_generic_blocks_density` | `SEAL` | FAIL / **FAIL** | `E0277` | `DiscreteDomain` not satisfied (generic `sealed::DensityFor<V>` blocks forgery) |
| 23 | `profile_nongat_map_covariance` | `PROF` | PASS / **PASS** | — | `FrozenMapKV<&'static str, &'static str>` covariant baseline check |
| 24 | `diag_mutable_encoded_profile` | `DIAG` | FAIL / **FAIL** | `E0277` | Diagnostic names `TryFreezeWith<IntSetPolicy>` |
| 25 | `profile_mutable_intervals_pass` | `PROF` | PASS / **PASS** | — | `MutableSet<u32, Intervals>` & `MutableMap<u32, String, Intervals>` pass |
| 26 | `diag_bag_intervals_fail` | `DIAG` | FAIL / **FAIL** | `E0277` | `Intervals` does not support `FrozenBag` |
| 27 | `priv_direct_core_convention_pass` | `PRIV` | PASS / **PASS** | — | Direct `-core` path dep reaches `__private::sealed::StrictEntries` (workspace-convention seal) |
| 28 | `priv_facade_hides_core_private_fail` | `PRIV` | FAIL / **FAIL** | `E0433` | `cannot find __private in facade` |
| 29 | `batch_dyn_unsized_pass` | `BATCH` | PASS / **PASS** | — | `&dyn BatchContains<str>`, `&dyn BatchValueRef<str, Value = str>`, `&[u32]` |
| 30 | `gat_map_join_pass` | `GAT` | PASS / **PASS** | — | GAT `join_same_profile<E: FrozenMapEngine, V2>` passes all profiles |
| 31 | `nongat_map_join_fail` | `GAT` | FAIL / **FAIL** | `E0277` | Non-GAT `MapProfileKV` fails heterogeneous-value combinator |
| 32 | `range_naive_static_downgrade_fail` | `RANGE` | FAIL / **FAIL** | `BORROWCK` | `lifetime may not live long enough` on naive `m.range(prefix..)` |
| 33 | `range_naive_range_mut_e0521_fail` | `RANGE` | FAIL / **FAIL** | `E0521` | `escapes outside of function` on naive `m.range_mut(prefix..)` |
| 34 | `range_by_bounds_and_endpoints_pass` | `RANGE` | PASS / **PASS** | — | `by_bounds`, `range_by_bounds`, `range_mut(by_bounds)`, `by_endpoint_bounds`, smart pointers |
| 35 | `lex_discrete_bounded_pass` | `DOM` | PASS / **PASS** | — | `Lex<(u8, u8)>` (`Discrete + Bounded` both sides, `0` `E0275`) |
| 36 | `lex_dense_right_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `Lex<(u8, DenseUnit)>` rejected (`OrderedDomain` not satisfied) |
| 37 | `bridge_try_freeze_disjoint_pass` | `BRIDGE` | PASS / **PASS** | — | RFC 2451 `Vec<(Interval<V>, NonClone)>::try_freeze_with(Disjoint)` legality check |
| 38 | `bridge_from_int_set_pass` | `BRIDGE` | PASS / **PASS** | — | `FrozenIntervalSet::from_int_set`, `From`, `FreezeWith<Intervals>` pass |
| 39 | `bridge_inherent_int_set_e0116` | `BRIDGE` | FAIL / **FAIL** | `E0116` | Inherent `impl FrozenIntSet<u32>` outside `-integer` rejected |
| 40 | `dom_orphan_setcontains_on_interval_e0210` | `DOM` | FAIL / **FAIL** | `E0210` | `local type` — generic `SetContains<Q> for Interval<V>` must live in `-core` |
| 41 | `intkey_derive_gat_hrtb_pass` | `INTKEY` | PASS / **PASS** | — | `NestedIndex<K: IntKey>` derive + GAT + HRTB compiles with 0 extra `where` |
| 42 | `multimap_profiles_pass` | `PROF` | PASS / **PASS** | — | `FrozenMultimap` (`Stored`/`Hashed`/`Encoded` CSR), inference, covariance, snapshots |
| 43 | `diag_multimap_intervals_fail` | `DIAG` | FAIL / **FAIL** | `E0277` | Diagnostic explicitly names `FrozenIntervalTree` |
| 44 | `bimap_composable_sides_pass` | `BIMAP` | PASS / **PASS** | — | Composable `(Encoded, Stored)`, `(Stored, Encoded)`, `(Encoded, Encoded)`, `(Encoded, Hashed)`, `inverse()`, covariance, snapshots |
| 45 | `bimap_tuple_orphan_e0117_fail` | `BIMAP` | FAIL / **FAIL** | `E0117` | `only traits defined in the current crate` (tuple `(Encoded, Stored)` rejected) |
| 46 | `bimap_intervals_fail` | `BIMAP` | FAIL / **FAIL** | `E0277` | `Intervals` rejected as `bimap side profile` |
| 47 | `bimap_snapshot_reject_evil_side` | `BIMAP` | FAIL / **FAIL** | `E0277` | `Vec<u32>` fails `SnapshotValue` / `SnapshotBimapSide` |
| 48 | `b1_unbounded_least_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `SystemTime: LowerBounded` not satisfied at `cargo check` |
| 49 | `b1_lower_least_without_impl_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `MissingBound: LowerBounded` not satisfied |
| 50 | `b1_lowerbounded_with_noleast_fail` | `DOM` | FAIL / **FAIL** | `E0271` | `Lower == Least` mismatch caught at compile time |
| 51 | `b2_snowflake_intervals_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `SnowflakeId: IntervalKey` not satisfied (opaque `WordCodec` isolation) |
| 52 | `b2_bigrational_encoded_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `BigRational: IntKey` not satisfied |
| 53 | `b2_tick_u128_encoded_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `u128: IntWord` not satisfied |
| 54 | `b2_continuum_extensional_fail` | `DOM` | FAIL / **FAIL** | `E0277` | `Continuum: Extensional` not satisfied |
| 55 | `b3_missing_query_method_fail` | `DOM` | FAIL / **FAIL** | `E0046` | Missing `is_cover_query` on `DomainQuery` rejected |
| 56 | `b3_neg_blanket_query_ref_e0283_fail` | `DOM` | FAIL / **FAIL** | `E0283` | Blanket `DomainQuery<&Q>` breaks `&a..&b` inference on `u64` |
| 57 | `seal_encoded_set_local_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Encoded: sealed::SetProfile<Local>` not satisfied |
| 58 | `seal_encoded_mutable_set_local_intkey_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Encoded: sealed::MutableSetProfile<LocalIntKey>` not satisfied |
| 59 | `seal_encoded_mutable_map_local_intkey_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Encoded: sealed::MutableMapProfile<LocalIntKey>` not satisfied |
| 60 | `seal_encoded_mutable_bag_local_intkey_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Encoded: sealed::MutableBagProfile<LocalIntKey>` not satisfied |
| 61 | `seal_encoded_mutable_multimap_local_intkey_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Encoded: sealed::MutableMultimapProfile<LocalIntKey>` not satisfied |
| 62 | `seal_intervals_map_local_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Intervals: sealed::MapProfile<Local>` not satisfied |
| 63 | `seal_intervals_set_local_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Intervals: sealed::SetProfile<Local>` not satisfied |
| 64 | `seal_encoded_bimap_side_local_fail` | `SEAL` | FAIL / **FAIL** | `E0277` | `Encoded: sealed::BimapSideProfile<Local>` not satisfied |
| 65 | `priv_facade_hides_integer_private_fail` | `PRIV` | FAIL / **FAIL** | `E0433` | `cannot find __private in integer` |
| 66 | `priv_facade_hides_domain_private_fail` | `PRIV` | FAIL / **FAIL** | `E0433` | `cannot find __private in domain` |
| 67 | `priv_facade_hides_interval_private_fail` | `PRIV` | FAIL / **FAIL** | `E0433` | `cannot find __private in interval` |
| 68 | `priv_facade_hides_concurrent_private_fail` | `PRIV` | FAIL / **FAIL** | `E0433` | `cannot find __private in concurrent` |
| 69 | `prof_multimap_set_and_seq_profiles_pass` | `PROF` | PASS / **PASS** | — | `FrozenSetMultimap`/`MutableSetMultimap`/`MutableBag`/`FrozenList`/`Inline<8>` |
| 70 | `prof_adaptive_profile_and_value_policy_pass` | `PROF` | PASS / **PASS** | — | `AdaptiveHash` (`Copy+Eq+Hash`) + `AdaptiveHashProfile<S>` + `AdaptiveOrderedProfile` |
| 71 | `bimap_all_9_pairs_and_logical_eq_pass` | `BIMAP` | PASS / **PASS** | — | All 9 `{Stored, Hashed<CustomS>, Encoded}^2` via 2-phase `try_from_pairs[_with]` |
| 72 | `bimap_no_public_from_sides_fail` | `BIMAP` | FAIL / **FAIL** | `E0599` | `no associated function or constant named from_sides` |
| 73 | `prof_generic_profile_invariance_fail` | `PROF` | FAIL / **FAIL** | `E0284` | `cannot satisfy <P as SetProfile<&'static str>>::Frozen == _` |
| 74 | `prof_generic_profile_hrtb_invariance_fail` | `PROF` | FAIL / **FAIL** | `BORROWCK` | `lifetime may not live long enough` (generic `P: for<'x> SetProfile<&'x str>`) |
| 75 | `diag_mutable_bag_encoded_fail` | `DIAG` | FAIL / **FAIL** | `E0277` | `Encoded` does not support `MutableBag` |
| 76 | `diag_mutable_multimap_encoded_fail` | `DIAG` | FAIL / **FAIL** | `E0277` | `Encoded` does not support `MutableMultimap` / `MutableSetMultimap` |
| 77 | `diag_set_multimap_intervals_fail` | `DIAG` | FAIL / **FAIL** | `E0277` | `Intervals` set-multimap diagnostic names `FrozenIntervalTree` |
| 78 | `diag_list_hashed_fail` | `DIAG` | FAIL / **FAIL** | `E0277` | `Hashed` list diagnostic names `Inline` |
| 79 | `diag_intkey_manual_impl_fail` | `DIAG` | FAIL / **FAIL** | `E0119` | `conflicting implementations` of blanket `IntKey` |
| 80 | `diag_bare_alias_map_e0599_fail` | `DIAG` | FAIL / **FAIL** | `E0599` | Bare `FrozenMap::from_entries` fails without `::<_, _>` |
| 81 | `snap_reject_product_region_evil_fail` | `SNAP` | FAIL / **FAIL** | `E0277` | `ProductRegion` with mutable component fails `SnapshotValue` |
| 82 | `snap_reject_product_set_evil_fail` | `SNAP` | FAIL / **FAIL** | `E0277` | `ProductSet` with mutable fiber fails `SnapshotValue` |
| 83 | `snap_reject_scoped_mutable_fail` | `SNAP` | FAIL / **FAIL** | `E0277` | `Scoped<IntervalSet<u32>, _>` fails `SnapshotValue` |
| 84 | `snap_accept_recursive_composites_pass` | `SNAP` | PASS / **PASS** | — | `ProductRegion`, `ProductSet`, `Scoped` with frozen components accepted |
| 85 | `sync_phantom_send_sync_positive_pass` | `SYNC` | PASS / **PASS** | — | `Send + Sync` verified across all 10 encoded/interval/bimap/universe types |
| 86 | `sync_phantom_non_send_key_fail` | `SYNC` | FAIL / **FAIL** | `E0277` | `*const u8` (`Copy + !Send`) key rejected on `EncodedBimapSide` (`PhantomData<K>`) |
| 87 | `dom_continuum_interval_eq_e0369_fail` | `DOM` | FAIL / **FAIL** | `E0369` | `Interval::<SystemTime> ==` blocked (`Extensional` bound) |
| 88 | `dom_bounded_domain_negative_and_u128_pass` | `DOM` | PASS / **PASS** | — | `Celsius(-40..=125)`, `FullU128(0..=u128::MAX)`, `SubU128`, `OrderId::count()` |
| 89 | `dom_bounded_domain_full_u128_no_bounded_card_fail` | `DOM` | FAIL / **FAIL** | `E0271` | `FitsU128 == True` mismatch blocks `Interval::<FullU128>::all().count()` |
| 90 | `bridge_char_pass` | `BRIDGE` | PASS / **PASS** | — | `char` `from_int_set` + `try_to_int_set` across `'\u{D7FF}'..='\u{E000}'` (0 surrogates) |
| 91 | `bridge_additivity_into_pass` | `BRIDGE` | PASS / **PASS** | — | `(&set).into()` and `set.freeze_with(Intervals)` resolve cleanly |
| 92 | `bridge_reject_opaque_intkey_fail` | `BRIDGE` | FAIL / **FAIL** | `E0277` | `SnowflakeId: DiscreteDomain` not satisfied |
| 93 | `bridge_reject_dense_intkey_fail` | `BRIDGE` | FAIL / **FAIL** | `E0277` | `DenseWord: DiscreteDomain` not satisfied |
| 94 | `bridge_reject_unbounded_discrete_fail` | `BRIDGE` | FAIL / **FAIL** | `E0277` | `UnboundedSub: UpperBounded` not satisfied |
| 95 | `dom_scoped_region_orphan_e0117_fail` | `DOM` | FAIL / **FAIL** | `E0117` | Foreign `impl Region for Scoped<Local, Local>` blocked (must reside in `-core`) |
| 96 | `ivmap_disjoint_requires_eq_fail` | `IVMAP` | FAIL / **FAIL** | `E0277` | `NotEq: Eq` required on canonical `FrozenIntervalMap::try_from_disjoint` |
| 97 | `ivmap_raw_non_eq_pass` | `IVMAP` | PASS / **PASS** | — | `RawIntervalMap` accepts `!Eq` disjoint payloads |
| 98 | `priv_bimap_protocol_hidden_from_family_fail` | `PRIV` | FAIL / **FAIL** | `E0603` | `BimapSideBuild` `is private` (hidden from `family`) |
| 99 | `priv_bimap_borrowed_hidden_from_family_fail` | `PRIV` | FAIL / **FAIL** | `E0603` | `BorrowedBimapSide` `is private` (hidden from `family`) |
| 100 | `dom_newtype_char_not_cover_preserving_fail` | `DOM` | FAIL / **FAIL** | `E0271` | `Tag == True` mismatch blocks `MyChar(char): CoverPreserving` |
| 101 | `dom_newtype_u128_not_bounded_card_fail` | `DOM` | FAIL / **FAIL** | `E0271` | `FitsU128 == True` mismatch blocks `MyU128(u128): BoundedCardinality` |
| 102 | `dom_newtype_char_u128_and_manual_local_pass` | `DOM` | PASS / **PASS** | — | `MyChar`/`MyU128` + manual downstream `CoverPreserving`/`BoundedCardinality` (`0` `E0119`) |
| 103 | `standalone_global_alloc_and_zero_alloc_debug` | `ALLOC` | PASS / **PASS** | — | Edition `2024` `#![forbid(unsafe_code)]` `#[global_allocator]` + `0` alloc/realloc queries (debug) |
| 104 | `standalone_global_alloc_and_zero_alloc_release` | `ALLOC` | PASS / **PASS** | — | Edition `2024` `#![forbid(unsafe_code)]` `#[global_allocator]` + `0` alloc/realloc queries (`-C opt-level=3`) |
