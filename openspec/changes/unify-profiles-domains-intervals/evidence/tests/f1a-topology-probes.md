# Test Evidence: `Layout F1a` 12-Crate Topology Proof Lab Receipt

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:workspace-architecture`, `@spec:concurrent-snapshots`, `@spec:profile-type-system`, `@spec:multimap-bimap-collections`  
**Status:** Sanitized reported prototype summary from the offline 12-library-crate `Layout F1a` topology proof lab (`rustc 1.99.1`, LLVM `23.1.1`, Edition `2024`, `--offline`); production workspace refactoring remains `[proposed]`; bare-metal Cortex-M (`thumbv7em`/`thumbv6m`) cross-builds remain `[spike-required]`.

---

## 1. Execution Environment, Safety Boundary & Totals (`[verified]`)

- **Toolchain & Host:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`, `cargo 1.99.1`, Rust Edition `2024`, `--offline` (zero crates.io downloads), `Darwin arm64` (`Apple M2 Pro`).
- **Safety Boundary (`CR-BOUND-3`):** **`11 / 12` library crates** (`f1a-domain`, `f1a-core`, `f1a-stored`, `f1a-integer`, `f1a-interval`, `f1a-trie`, `f1a-mphf`, `f1a-filter`, `f1a-concurrent`, `f1a-adapters`, `f1a-facade`) plus the consumer and both offline mock crates enforce **`#![forbid(unsafe_code)]`**; **ONLY `f1a-buf`** (`#[deny(unsafe_op_in_unsafe_fn)]`) contains `unsafe` (`InlineBuf<T, N>`).
- **Receipts:**
  - **Strictly-graded compile probes:** **`19 / 19`** matched expectations PLUS `nonexistent_anti_vacuity_sentinel -> E0425` (`0` vacuous passes, `0` source-echo matches, `jq -e` validated).
  - **`cargo tree --offline -e normal` isolation checks:** **`11 / 11`** passed.
  - **Workspace integration suites (`RUSTFLAGS="-D warnings" cargo test --offline --workspace`):** **`3 / 3` integration suites passed** (**`31` test targets**, `0` warnings) in both debug and `--release`, exercising all 6 engine crates, all **`6 x 6 = 36`** cross-crate `FrozenBimap` pairs, `#[repr(transparent)]` adapter layout proofs, and foreign `ConcurrentLookup`.
  - **Feature-tier `#![no_std]` checks under `RUSTFLAGS="-D warnings"`:** **`6 / 6`** passed with `0` warnings (`f1a-facade --no-default-features`, `--features domain`, `--features filter`, `--features succinct`, `--features alloc`; `f1a-adapters --no-default-features --features thirdparty`).

---

## 2. Five Verified `Layout F1a` Topology Proofs (`[verified]` on `rustc 1.99.1`)

| Proof # | Requirement | Empirical Receipt |
|---|---|---|
| **1. `unsafe` Isolation** | `11/12` library crates `#![forbid(unsafe_code)]`; ONLY `f1a-buf` contains `unsafe` | `f1a-stored::InlineFrozenVec<T, N>` consumes `f1a-buf::InlineBuf<T, N>` under `#![forbid(unsafe_code)]` with `-D warnings`. Bare `f1a-facade --no-default-features` and `--features {domain,filter,succinct,prefix,mphf}` contain **ZERO `f1a-buf`** in `cargo tree`. |
| **2. Zero-Engine-Dep `f1a-concurrent`** | `f1a-concurrent` depends ONLY on `f1a-core`, yet `SnapshotStore::new` accepts all frozen engines + 36-pair bimap and rejects mutables & forgery | `tree_concurrent_only_core` confirms `f1a-concurrent` pulls ONLY `{f1a-concurrent, f1a-core}`. Moving workspace-sealed `SnapshotValue` + `SnapshotBimapSide` into Tier 1 `f1a-core` lets `SnapshotStore::new` accept frozen types from `f1a-stored`, `f1a-integer` (`Encoded`, `EliasFano`, `FrozenRankSelectBitSet`), `f1a-interval` (`Intervals`, `Lpm`, `ProductRegion`), `f1a-trie`, `f1a-mphf` (`Mphf`, `FrozenStaticFunc`), `f1a-filter` (`BinaryFuse8`, `Prefiltered`), `f1a-adapters`, and `FrozenBimap<u64, String, Encoded, Prefix>`. All 7 negative probes (mutables, wrapped mutables in `Prefiltered`/`Scoped`/`ProductRegion`/`Adapter`, downstream `EvilLocal` forgery) fail **`E0277`**. Foreign `ExternalMap` implements `f1a-concurrent::ConcurrentLookup` directly with zero `E0117` via local `type Key; type Value;`. |
| **3. 36-Pair Cross-Crate `BimapEngine`** | All `6 x 6 = 36` `(PL, PR)` pairs compile across `{f1a-stored, f1a-integer, f1a-trie, f1a-mphf}` with zero inter-engine deps | All **36 pairs** across `{Stored, Hashed, Encoded, EliasFano, Prefix, Mphf}^2` compile and pass runtime `BimapEngine::try_from_pairs`, `get_value_by_left`/`right`, logical pair-ID-independent `PartialEq`, `Send + Sync`, and `SnapshotStore::new`. |
| **4. Safe `f1a-adapters`** | `#[repr(transparent)]` owned `Adapter<T>` + borrowed `AdapterRef<'a, T>` under `#![forbid(unsafe_code)]`, zero `E0117` | Verified `size_of::<Adapter<T>>() == size_of::<T>()`, `align_of::<Adapter<T>>() == align_of::<T>()`, and `size_of::<AdapterRef<'_, T>>() == size_of::<&T>()` on foreign `ExternalSet`/`ExternalMap<u64>` with `SetContains<str>`, `LookupRef<str>`, `ValueRef<str>`, `FreezeWith<Compact>` *(corresponding to production `FreezeWith<Shrink>` in `frost-adapters`, since `Compact` lives in `frost-stored`)*, `SnapshotValue` (frozen only; mutable wrapper fails `E0277`), zero `unsafe` casts, and zero `E0117`. |
| **5. `cargo tree` Feature Isolation** | Bare `--no-default-features` zero `f1a-buf`/unsafe; `--features succinct` zero `roaring`; `--features filter`/`prefix`/`mphf` zero `f1a-domain`; non-glob facade `E0433` | Optional `domain = ["dep:f1a-domain"]` on `f1a-core` and `f1a-facade` satisfies all **11 / 11** `cargo tree` checks simultaneously, including positive control `--features roaring` pulling `f1a-mock-roaring`. Both `frost::__private` and `frost::profile::__private` fail **`E0433`**. |

---

## 3. Complete Strictly-Graded Compile Probe Matrix (`19 / 19` + Sentinel, `[verified]`)

| # | Probe | Group | Expected / Actual | Code(s) | Exact Structured Diagnostic / Verified Property |
|---:|---|---|---|---|---|
| 0 | `nonexistent_anti_vacuity_sentinel` | `SELF-TEST` | FAIL / **FAIL** | `E0425` | `cannot find function probe in this scope` (proves zero vacuous `PASS`) |
| 1 | `f1a_snapshot_accepts_all_engines_pass` | `F1A-SNAP` | PASS / **PASS** | — | `SnapshotValue` satisfied across all 6 engine crates, `f1a-adapters`, and cross-crate `FrozenBimap` |
| 2 | `f1a_snapshot_reject_mutable_ordered_set_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `MutableOrderedSet<u64>` cannot be published in `SnapshotStore` `` |
| 3 | `f1a_snapshot_reject_mutable_interval_set_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `MutableIntervalSet<u64>` cannot be published in `SnapshotStore` `` |
| 4 | `f1a_snapshot_reject_prefiltered_mutable_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `MutableOrderedSet<u64>` cannot be published in `SnapshotStore` `` (recursive seal) |
| 5 | `f1a_snapshot_reject_scoped_mutable_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `MutableOrderedSet<u64>` cannot be published in `SnapshotStore` `` (recursive seal) |
| 6 | `f1a_snapshot_reject_product_region_mutable_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `MutableOrderedSet<u64>` cannot be published in `SnapshotStore` `` (recursive seal) |
| 7 | `f1a_snapshot_reject_mutable_adapter_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `Adapter<MutableExternalMap<u32>>` cannot be published in `SnapshotStore` `` |
| 8 | `f1a_snapshot_reject_downstream_forgery_fail` | `F1A-SNAP` | FAIL / **FAIL** | `E0277` | `` `EvilLocal: f1a_core::__private::sealed::SnapshotValue` is not satisfied `` |
| 9 | `f1a_bimap_36_pairs_compile_pass` | `F1A-BIMAP` | PASS / **PASS** | — | All `6 x 6 = 36` `(PL, PR)` `FrozenBimap` pairs satisfy `SnapshotValue + Send + Sync` |
| 10 | `f1a_seal_reject_encoded_forgery_fail` | `F1A-SEAL` | FAIL / **FAIL** | `E0277` | Downstream `impl SetProfile<LocalKey> for Encoded` blocked (`WordCodec`) |
| 11 | `f1a_seal_reject_elias_fano_mutable_forgery_fail` | `F1A-SEAL` | FAIL / **FAIL** | `E0277` | `` `EliasFano: MutableSetProfile<LocalInt>` is not satisfied `` |
| 12 | `f1a_seal_reject_prefix_forgery_fail` | `F1A-SEAL` | FAIL / **FAIL** | `E0277` | `` `Prefix: SetProfile<LocalStr>` is not satisfied `` |
| 13 | `f1a_seal_reject_mphf_mutable_forgery_fail` | `F1A-SEAL` | FAIL / **FAIL** | `E0277` | `` `Mphf: MutableMapProfile<LocalHash>` is not satisfied `` |
| 14 | `f1a_adapters_and_live_lookup_pass` | `F1A-ADAPT` | PASS / **PASS** | — | Safe `Adapter<T>` + `AdapterRef<'a, T>` (`SetContains`/`LookupRef`/`ValueRef`/`FreezeWith`) + `ConcurrentLookup` |
| 15 | `f1a_filter_not_set_contains_fail` | `F1A-WALL` | FAIL / **FAIL** | `E0277` | `` `FrozenBinaryFuse8<u64>: SetContains<u64>` is not satisfied `` |
| 16 | `f1a_static_func_not_value_ref_fail` | `F1A-WALL` | FAIL / **FAIL** | `E0277` | `` `FrozenStaticFunc<u64, u32>: ValueRef<u64>` is not satisfied `` |
| 17 | `f1a_lpm_not_value_ref_fail` | `F1A-WALL` | FAIL / **FAIL** | `E0277` | `` `FrozenLpmMap<u32>: ValueRef<Ipv4Addr>` is not satisfied `` |
| 18 | `f1a_facade_hides_private_fail` | `F1A-PRIV` | FAIL / **FAIL** | `E0433` | `` cannot find `__private` in `frost` `` |
| 19 | `f1a_facade_hides_core_private_fail` | `F1A-PRIV` | FAIL / **FAIL** | `E0433` | `` cannot find `__private` in `profile` `` |

---

## 4. Verified `cargo tree --offline -e normal` Isolation Matrix (`11 / 11`, `[verified]`)

| # | Check ID | Command Flags | Exact Resolved Package Set | Key Excluded Crates Confirmed Absent |
|---:|---|---|---|---|
| 1 | `tree_concurrent_only_core` | `-p f1a-concurrent --no-default-features` | `f1a-concurrent`, `f1a-core` | ZERO engine crates, `f1a-domain`, `f1a-buf` |
| 2 | `tree_facade_bare_no_std_no_buf` | `-p f1a-facade --no-default-features` | `f1a-core`, `f1a-facade` | ZERO `f1a-buf` (`unsafe`), `f1a-stored`, `f1a-domain`, `f1a-mock-roaring` |
| 3 | `tree_facade_bare_domain_no_buf` | `-p f1a-facade --no-default-features --features domain` | `f1a-core`, `f1a-domain`, `f1a-facade` | ZERO `f1a-buf` (`unsafe`), `f1a-stored`, `f1a-mock-roaring` |
| 4 | `tree_facade_succinct_no_roaring_no_buf` | `-p f1a-facade --no-default-features --features succinct` | `f1a-core`, `f1a-domain`, `f1a-facade`, `f1a-integer` | ZERO `f1a-mock-roaring`, `f1a-buf`, `f1a-stored` |
| 5 | `tree_integer_succinct_no_roaring` | `-p f1a-integer --no-default-features --features succinct` | `f1a-core`, `f1a-domain`, `f1a-integer` | ZERO `f1a-mock-roaring`, `f1a-buf` |
| 6 | `tree_facade_filter_no_domain_no_buf` | `-p f1a-facade --no-default-features --features filter` | `f1a-core`, `f1a-facade`, `f1a-filter` | ZERO `f1a-domain`, `f1a-buf`, `f1a-mock-roaring`, `f1a-stored` |
| 7 | `tree_filter_crate_no_domain_no_buf` | `-p f1a-filter --no-default-features` | `f1a-core`, `f1a-filter` | ZERO `f1a-domain`, `f1a-buf`, `f1a-mock-roaring` |
| 8 | `tree_adapters_only_core` | `-p f1a-adapters --no-default-features` | `f1a-adapters`, `f1a-core` | ZERO `f1a-domain`, `f1a-buf`, `f1a-stored` |
| 9 | `tree_facade_prefix_no_domain_no_buf` | `-p f1a-facade --no-default-features --features prefix` | `f1a-core`, `f1a-facade`, `f1a-trie` | ZERO `f1a-domain`, `f1a-buf`, `f1a-mock-roaring` |
| 10 | `tree_facade_mphf_no_domain_no_buf` | `-p f1a-facade --no-default-features --features mphf` | `f1a-core`, `f1a-facade`, `f1a-mphf` | ZERO `f1a-domain`, `f1a-buf`, `f1a-mock-roaring` |
| 11 | `tree_facade_roaring_positive_control` | `-p f1a-facade --no-default-features --features roaring` | `f1a-core`, `f1a-domain`, `f1a-facade`, `f1a-integer`, `f1a-mock-roaring` | Positive control confirming `roaring` dep is live under `--features roaring`; ZERO `f1a-buf` |
