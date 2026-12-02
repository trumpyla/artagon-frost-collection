# Test Evidence: Exotic Frozen Structures Lab Probe & Test Receipt

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:prefix-trie-profile`, `@spec:mphf-and-static-functions`, `@spec:succinct-elias-fano`, `@spec:cidr-lpm-collections`, `@spec:probabilistic-filters`  
**Status:** `[verified]` in the offline 7-crate exotic frozen structures prototype lab (`rustc 1.99.1`, LLVM `23.1.1`, Edition `2024`, `--offline`); production `Layout F1a` crate landing remains `[proposed]`.

---

## 1. Execution Environment, Safety Boundary & Receipts (`[verified]`)

- **Toolchain & Host:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`, `cargo 1.99.1`, Rust Edition `2024`, `--offline` (zero crates.io downloads), `Darwin arm64` (`Apple M2 Pro`).
- **Safety Boundary:** `#![forbid(unsafe_code)]` across **all 7 prototype workspace crates** (`lab-exotic-elias-fano`, `lab-exotic-lpm`, `lab-exotic-prefix`, `lab-exotic-mphf`, `lab-exotic-filter`, `lab-exotic-facade`, `lab-exotic-consumer`) — **`0` `unsafe` blocks or impls** anywhere.
- **`#![no_std]` + `alloc` Verification:** All 5 exotic engine crates compiled cleanly under `#![no_std]` + `alloc` (`lab-exotic-facade --no-default-features --features alloc` compiled all 10 dependency-graph crates — the 7 exotic workspace crates plus 3 shared core prototype crates — with `0` warnings).
- **Hardened Grader Totals:**
  - **Strictly-graded compile probes:** **`28 / 28`** matched expectations PLUS `nonexistent_anti_vacuity_sentinel -> E0425` (`--cfg probe_active --cfg probe_<name> -D unexpected-cfgs`, exact `--check-cfg` lists, structured JSON `message`/`children`/`spans[*].label` matching only, `0` vacuous passes, `0` source-echo matches).
  - **Workspace test suites (`cargo test --offline --workspace`):** **`8 passed, 0 failed`** in both debug (`0.30s`) and `--release` (`0.02s`) across 15 suites (`0` warnings).

---

## 2. Verified Correctness, Accuracy & Provenance Receipts (`[verified]`)

| Family | Prototype Types Verified | Empirical Correctness & Accuracy Receipt (`rustc 1.99.1`) | Production Delta (`[proposed]`) |
|---|---|---|---|
| **1. Elias-Fano** | `EliasFanoSet<K>`, `EliasFanoMap<K, V>`, frozen-only `EliasFano` profile (`SetProfile`, `MapProfile`) | 100% parity vs `BTreeSet`/`BTreeMap` on empty, singleton, `{0, u64::MAX}`, dense, bimodal clustered, and 4,096 random 64-bit sets (`contains`/`rank`/`select`/`next_geq`/`prev_leq`/`get`). Rejects `String`, `Mutable{Set,Map}`, and downstream forgery (`E0277`). | Production widens bound to `WordCodec<Word: MachineWord> + Copy` (implied by `IntKey`) under `frost-integer/succinct` with 0 `roaring`, plus standalone `FrozenRankSelectBitSet` and `EliasFanoBimapSide`. |
| **2. CIDR / LPM** | `Ipv4Net`, `Ipv6Net`, `FrozenLpmMap<P, T>`, `FrozenLpmSet<P>` + `compile_to_interval_map()` | Canonical host-bit masking + strict rejection of non-canonical inputs; **100% lookup parity** between `lpm.longest_match(&ip)` and `compiled.get(&ip)` across **10,200+ distinct overlapping IPv4 `/0..=/32` rules** (25,000+ probe IPs) and **1,000+ IPv6 `/0..=/128` rules** (`all_matches` strictly descending specificity; `subnets` exact). Rejects `SetContains<Ipv4Addr>` & `ValueRef<Ipv4Addr>` (`E0277`). | Production adds `BitNet<W>`, `supernets`, `BatchLpm`, optional `LpmPolicy::fast_ipv4()` (`[spike-required]`), and optional off-by-default `ipnet-2` (`TryFrom`) / `cidr-0_3` (`no_unsafe` `From`). |
| **3. Compact Prefix / Radix** | `FrozenPrefixSet`, `FrozenPrefixMap<V>`, `PrefixBimapSide`, frozen-only `Prefix` profile (`Set`/`Map`/`BimapSide`) | 100% parity vs `BTreeSet`/`BTreeMap` across `""`, shared prefixes, multi-byte UTF-8 (`"café"`, emoji), `contains`, `longest_prefix`, `common_prefixes`, `with_prefix`, `prefix_count`, `for_each_with_prefix`. Cross-crate RFC 2451 `FrozenBimap<u64, String, Encoded, Prefix>` + covariance + `SnapshotValue` pass; `u64` key / `MutableSet` / forgery fail `E0277`. | Production lands in Tier 2 `frost-trie` with generic `PrefixKey` (`String`, `Box<str>`, `Vec<u8>`, `Box<[u8]>`) + `newtype_prefix_key!` and `PrefixCount`/`PrefixLookup`/`PrefixMapLookup`. |
| **4. Runtime MPHF & Keyless `StaticFunc`** | `FrozenMphfSet<K>`, `FrozenMphfMap<K, V>`, `MphfBimapSide<K>`, frozen-only `Mphf` profile + separate keyless `FrozenStaticFunc<K, V>` (`StaticFunction<Q>::eval_member`) | Pure-`core` 2-level CHD pilot table + occupied bitmap + 256-bit rank: **100% exact verification (`0` false positives over 20,000 absent probes)** on `FrozenMphfSet`/`Map`; cross-crate `FrozenBimap<u64, String, Encoded, Mphf>` + covariance + `SnapshotValue` pass. Keyless `FrozenStaticFunc` FAILS **`E0277`** on `ValueRef`, `LookupRef`, `SetContains`, and `MapProfile`. | Production renames `StaticFunction` method to `eval_unchecked_member` + `eval_if_nonempty` + `eval_unchecked_member_ref_batch` (`[proposed]`) inside `frost-mphf`. |
| **5. Binary Fuse8 & `Prefiltered`** | `FrozenBinaryFuse8<K>`, `dyn`-compatible `MayContain<Q: ?Sized>`, `Prefiltered<F, C>` | Pure-`core` 3-segment peeling Binary Fuse8: **`0 / 100,000` false negatives (`fn = 0`)**, empirical FPR = **`390 / 100,000 = 0.3900%`** (theoretical `0.3906%`). `FrozenBinaryFuse8` FAILS **`E0277`** on `SetContains`, `BatchContains`, `SetProfile`, and `ValueRef`. `Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedSet<u64>>` passes exact `SetContains` (`0%` FPR) + `SnapshotValue`; mutable inner FAILS `SnapshotValue` (`E0277`). | Production lands full 5-filter suite (`BinaryFuse8/16`, `Xor8/16`, `#[repr(align(64))]` `BlockedBloom`) + `try_build_set`/`try_build_map`/`try_from_parts_checked` in `frost-filter`. |

---

## 3. Complete Strictly-Graded Compile Probe Table (`28 / 28` + Sentinel, `[verified]`)

| # | Probe | Group | Expected / Actual | Code(s) | Exact Structured Diagnostic / Verified Property |
|---:|---|---|---|---|---|
| 0 | `nonexistent_anti_vacuity_sentinel` | `SELF-TEST` | FAIL / **FAIL** | `E0425` | `cannot find function probe in this scope` (proves zero vacuous `PASS`) |
| 1 | `ef_profile_set_map_snapshot_pass` | `ELIAS-FANO` | PASS / **PASS** | — | `FrozenSet/Map<u64, EliasFano>`, covariance in `V`, `FrozenSetEngine`/`FrozenMapEngine`, `Send+Sync`, `SnapshotValue` |
| 2 | `ef_reject_non_intkey_string_fail` | `ELIAS-FANO` | FAIL / **FAIL** | `E0277` | `` `String` does not satisfy `IntKey` `` |
| 3 | `ef_reject_mutable_set_fail` | `ELIAS-FANO` | FAIL / **FAIL** | `E0277` | `` `EliasFano` does not support `MutableSet` for key type `u64` `` |
| 4 | `ef_reject_mutable_map_fail` | `ELIAS-FANO` | FAIL / **FAIL** | `E0277` | `` `EliasFano` does not support `MutableMap` for key type `u64` `` |
| 5 | `ef_seal_reject_downstream_forgery_fail` | `ELIAS-FANO` | FAIL / **FAIL** | `E0277` | Downstream `impl SetProfile<LocalKey> for EliasFano` blocked by generic seal |
| 6 | `ef_seal_reject_mutable_forgery_local_intkey_fail` | `ELIAS-FANO` | FAIL / **FAIL** | `E0277` | `` `EliasFano: MutableSetProfile<LocalInt>` is not satisfied `` (valid local `IntKey` still blocked) |
| 7 | `lpm_family_bridge_and_snapshot_pass` | `LPM` | PASS / **PASS** | — | `FrozenLpmMap<Ipv4Net/Ipv6Net, T>` + `compile_to_interval_map()`, covariance in `T`, `Send+Sync`, `SnapshotValue` |
| 8 | `lpm_not_set_contains_fail` | `LPM` | FAIL / **FAIL** | `E0277` | `` `FrozenLpmSet<Ipv4Net>: SetContains<Ipv4Addr>` is not satisfied `` |
| 9 | `lpm_not_value_ref_fail` | `LPM` | FAIL / **FAIL** | `E0277` | `` `FrozenLpmMap<Ipv4Net, u32>: ValueRef<Ipv4Addr>` is not satisfied `` |
| 10 | `prefix_profile_covariance_bimap_snapshot_pass` | `PREFIX` | PASS / **PASS** | — | `FrozenSet/Map<String, Prefix>`, covariance in `V`, `SetContains<str>`, `ValueRef<str>`, `FrozenBimap<u64, String, Encoded, Prefix>`, `Send+Sync`, `SnapshotValue` |
| 11 | `prefix_reject_u64_key_fail` | `PREFIX` | FAIL / **FAIL** | `E0277` | `` `Prefix` does not support `FrozenSet` for key type `u64` `` |
| 12 | `prefix_reject_mutable_set_fail` | `PREFIX` | FAIL / **FAIL** | `E0277` | `` `Prefix` does not support `MutableSet` for key type `String` `` |
| 13 | `prefix_seal_reject_downstream_forgery_fail` | `PREFIX` | FAIL / **FAIL** | `E0277` | `` `Prefix: SetProfile<LocalStr>` is not satisfied `` |
| 14 | `mphf_exact_profile_covariance_bimap_snapshot_pass` | `MPHF` | PASS / **PASS** | — | `FrozenSet/Map<K, Mphf>`, covariance in `K` and `V`, `ValueRef`/`LookupRef`, `StaticFunction` on `FrozenStaticFunc`, `FrozenBimap<u64, String, Encoded, Mphf>`, `Send+Sync`, `SnapshotValue` |
| 15 | `static_func_not_value_ref_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | `` `FrozenStaticFunc<u64, u32>: ValueRef<u64>` is not satisfied `` |
| 16 | `static_func_not_lookup_ref_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | `` `FrozenStaticFunc<u64, u32>: LookupRef<u64>` is not satisfied `` |
| 17 | `static_func_not_set_contains_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | `` `FrozenStaticFunc<u64, u32>: SetContains<u64>` is not satisfied `` |
| 18 | `static_func_not_map_profile_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | `` `FrozenStaticFunc<u64, u32>` does not support `FrozenMap` `` |
| 19 | `mphf_reject_mutable_map_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | `` `Mphf` does not support `MutableMap` for key type `u64` `` |
| 20 | `mphf_seal_reject_downstream_forgery_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | Downstream `impl SetProfile<LocalUnHashable> for Mphf` blocked |
| 21 | `mphf_seal_reject_mutable_forgery_local_hash_fail` | `MPHF` | FAIL / **FAIL** | `E0277` | `` `Mphf: MutableSetProfile<LocalHash>` is not satisfied `` (valid `Eq+Hash` key still blocked) |
| 22 | `filter_may_contain_dyn_and_prefiltered_exact_pass` | `FILTER` | PASS / **PASS** | — | `&dyn MayContain<u64>`, `&dyn MayContain<str>`, exact `Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedSet<u64>>: SetContains<u64> + BatchContains<u64> + SnapshotValue` |
| 23 | `binary_fuse8_not_set_contains_fail` | `FILTER` | FAIL / **FAIL** | `E0277` | `` `FrozenBinaryFuse8<u64>: SetContains<u64>` is not satisfied `` |
| 24 | `binary_fuse8_not_batch_contains_fail` | `FILTER` | FAIL / **FAIL** | `E0277` | `` `FrozenBinaryFuse8<u64>: BatchContains<u64>` is not satisfied `` |
| 25 | `binary_fuse8_not_set_profile_fail` | `FILTER` | FAIL / **FAIL** | `E0277` | `` `FrozenBinaryFuse8<u64>` does not support `FrozenSet` `` |
| 26 | `binary_fuse8_not_value_ref_fail` | `FILTER` | FAIL / **FAIL** | `E0277` | `` `FrozenBinaryFuse8<u64>: ValueRef<u64>` is not satisfied `` |
| 27 | `prefiltered_mutable_not_snapshot_fail` | `FILTER` | FAIL / **FAIL** | `E0277` | `` `MutableOrderedSet<u64>` cannot be published in `SnapshotStore` `` (recursive seal on `Prefiltered`) |
| 28 | `facade_hides_private_fail` | `PRIVACY` | FAIL / **FAIL** | `E0433` | `` cannot find `__private` in `lab_exotic_facade` `` |
