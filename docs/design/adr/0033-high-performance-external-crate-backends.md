---
id: FROST-DOC-ADR-0033
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# ADR-0033: High-performance external crate backends policy and admission matrix

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#high-performance-external-crate-backends-policy-and-admission-matrix-2026-12-09).

Establishes Frost's Two-Tier Opt-In External Backend Architecture (rules
`A1`–`A10`), offline supply-chain license/ban/source gate (`deny.toml` +
`make deny`), explicit RustSec advisory gate (`make deny-advisories`, online or
with a pre-provisioned advisory DB), paired two-host A/B benchmark gate, and
complete 89-crate ecosystem disposition matrix so Frost can integrate high-performance published Rust engines as
feature-gated wrappers without violating `#![forbid(unsafe_code)]`, `CR-DEP-1`,
or `thumbv6m-none-eabi` portability. Workspace layout follows
[CRATES.md](../../../CRATES.md),
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md), and
[ADR-0034](0034-additive-features-and-adaptive-policy-builders.md).

## Context

- `[verified]` Frost enforces `#![forbid(unsafe_code)]` outside
  `crates/frost-buf/src/buf.rs` (`CR-BOUND-3`), additive Cargo features
  (`CR-DEP-1`), `MIT OR Apache-2.0` licensing, Rust MSRV `1.99.1` (edition
  `2024`), and verified `no_std + alloc` builds on `thumbv6m-none-eabi` and
  `thumbv7em-none-eabihf` (`make embedded`).
- `[verified]` A primary-source audit of `89` Rust collection, filter, MPHF,
  trie, interval, LPM, hasher, spatial, decimal, succinct, and persistent crates
  (inspected against `index.crates.io`, `crates.io`, `docs.rs` published source,
  RustSec advisories, and the workspace `Cargo.toml`/`Cargo.lock`) established
  three hard engineering constraints:
  1. **Zero silent type mutation under Cargo feature unification (`CR-DEP-1`):**
     Enabling an optional backend feature must never alter an existing Frost
     type's layout, size, auto traits, bounds, default hasher, error variants,
     false-positive set, or freeze/thaw partner.
  2. **Embedded `thumbv6m-none-eabi` lacks pointer-width atomics:** Crates that
     unconditionally import `alloc::sync::Arc` (`archery`/`rpds`, `smol_str`),
     pull `bytes` with native pointer atomics (`sucds`), or rely on atomic CAS
     without a safe fallback (`fastbloom 0.17.0` `AtomicU64::fetch_or`) cannot
     claim Tier A (`alloc` + `thumbv6m`) status without a real compiled and
     linked `make embedded` consumer using zero `portable_atomic_unsafe_*`
     flags.
  3. **Current `Makefile` isolation rosters forbid `19` candidate crates as
     normal dependencies:** Every runtime admission must co-update
     `verification/backend-features.json` and `Makefile` allowlist rows
     atomically while keeping rejected and comparison-only crates permanently
     forbidden.

## Decision

Adopt a **Two-Tier Opt-In External Backend Architecture** governed by ten
mandatory admission rules (`A1`–`A10`), a strict license/advisory/MSRV gate, an
isolated spike-first two-host A/B benchmark gate, and full boundary
parameterized contract verification (`frost-wou.12`).

### 1. Mandatory admission rules (`A1`–`A10`)

| Rule | Normative requirement |
| --- | --- |
| **A1. Optional feature-activated dependency** | Every external backend is declared `optional = true` with `default-features = false` and minimal explicit upstream features in root `[workspace.dependencies]`, activated solely by its own Cargo feature (`dep:<crate>`). |
| **A2. Exact feature naming** | Feature IDs use exact upstream crate name plus `-` plus Cargo compatibility line: e.g. `xorf-0_13`, `fastbloom-0_17`, `ph-0_11`, `prefix-trie-0_10`, `superintervals-1`, `vers-vecs-1`, `patricia_tree-0_10`, `crawdad-0_4`, `daachorse-5`, `rstar-0_14`, `rust_decimal-1`, `rapidhash-4`, `foldhash-0_2`, `hashbrown-0_17`, `rpds-1`. |
| **A3. Distinct Frost wrapper types** | Each backend feature introduces distinct Frost wrapper and plan types in an explicit module (`src/ext_<crate>.rs` or `src/backends/<crate>.rs`). Enabling the feature adds zero fields, zero enum variants, zero trait bounds, zero default-hasher changes, and zero impls to any type that exists without the feature. |
| **A4. Private engine, Frost surface** | Wrappers never expose `0.x` backend types via public signatures, `Deref`, `AsRef`, `into_inner`, or backend `Debug` formatting, except compatibility-line adapters in `frost-adapters`. All Frost crates outside `crates/frost-buf/src/buf.rs` retain `#![forbid(unsafe_code)]`. |
| **A5. Registry and isolation co-update** | Every admission updates `verification/backend-features.json`, moves only the admitted package out of `Makefile` `forbidden_normal`/`forbidden_roster`, adds an exact `check_pkg_profile` allowlist row, and passes a two-consumer feature-unification check (`--all-features`). |
| **A6. Real two-target embedded gate** | A backend earns **Tier A (`alloc` + `thumbv6m`)** only after `make embedded` compiles and links a real consumer calling its public operations on both `thumbv6m-none-eabi` and `thumbv7em-none-eabihf` with zero `portable_atomic_unsafe_*` flags and zero empty-`cfg` modules. Backends requiring `std` or unconditional atomics start in **Tier B (`std`)** with `"std"` in their Cargo feature RHS. |
| **A7. Spike-first two-host A/B benchmark gate** | Every candidate is measured first in isolated `verification/backend-comparisons/` (or `verification/sota-comparisons/`) on native `aarch64` (macOS) and native `x86_64` (Linux) with `>= 12` alternating AB/BA paired rounds, 95% bootstrap intervals, and exact oracle checks. Opt-in promotion requires `>= 10%` measured latency or retained-bytes benefit on both hosts (or a documented non-substitutable capability with `<= 3%` wrapper overhead). Replacing an existing native default requires a separate [ADR-0008](0008-api-compatibility-not-a-constraint.md) record and `>= 20%` median gain (`>= 10%` lower 95% bound) with `<= 3%` p50/p95 regression on all protected controls. |
| **A8. Full boundary parameterized contracts** | Every admitted wrapper passes `crates/frost-test-support/src/contracts/` (`assert_backend_differential_parity!`, `assert_policy_rejected_recovery!`, plus family runners) across `n in {0, 1, 2, 3, N}`, duplicates, misses, extreme bounds, `!Clone` `DropTracked` recovery (`0` clones, `0` extra drops), single-arm `PanicProbe` unwind, `E0277` firewalls (`[FILTER-NON-SET]`, `[STATIC-FUNC-DOMAIN]`, `Band`), and `>= 90.5%` lines / `>= 90.5%` regions / `>= 85.5%` functions (`1000*covered >= 905*total`, `855*total`) on every new library file with `0` unreviewed scaffolds. |
| **A9. Zero bleed into defaults** | No new external backend feature enters bare `no_std`, `domain`, `alloc`, `default = ["std"]`, `advanced`, or `frameworks`. |
| **A10. Exact facade forwarding and framework hygiene** | `frost-collections` forwards every public backend feature under its exact name (`CR-FEAT-4`). New external dependencies begin with `[]` upstream framework edges (`serde`/`rayon`/`arbitrary`/`borsh`/`schemars`); enabling facade `rayon-1` never activates `ph-0_11`. |

### 2. License, advisory, MSRV, and lockfile policy

1. **SPDX license matrix:**
   - **Auto-eligible:** `MIT`, `Apache-2.0`, `Unlicense` (and `OR` combinations).
   - **Explicitly approved by ADR-0033:** `Zlib` for `foldhash 0.2.0` (both
     direct `foldhash-0_2` and transitive via `fastbloom 0.17.0`).
   - **Quarantined adapter-only (`std`, off by default):** `MPL-2.0+`
     exclusively for existing `imbl 7.0.2` in `frost-adapters` (`imbl-7`),
     never in core or default profiles.
   - **Hard rejected:** `GPL-*`, `AGPL-*`, `LGPL-*`, and unlicensed crates
     (`pthash`, `btree-vec`, `algebra`).
2. **Advisory and tooling gates (`deny.toml`, `make deny`, and `make deny-advisories`):**
   - Wave W1 adds root `deny.toml`, offline `make deny` (`cargo deny --offline
     check licenses bans sources`), and explicit `make deny-advisories`
     (`cargo deny check advisories` online by default, or with a pre-provisioned
     advisory DB via `DENY_OFFLINE=1`) alongside standalone
     `verification/backend-comparisons/` (`frost-backend-comparisons`, added to
     `forbidden_isolated`).
   - Zero open RustSec vulnerabilities across the root workspace lockfile
     (`make deny-advisories`) and every isolated harness lockfile (checked
     separately per isolated manifest directory before admission).
   - Retain lockfile pin `imbl-sized-chunks >= 0.2.0` (`RUSTSEC-2026-0292`).
3. **MSRV, duplicate lines, and Tier A FFI ban:**
   - Upstream MSRV must be `<= 1.99.1` (hard-rejecting `blart 0.7.0` at MSRV
     `1.100`).
   - Every duplicate major line in
     `cargo tree --locked --workspace --all-features -d` requires a recorded
     owner and migration trigger (existing known duplicate: `dashmap 6.2.1`
     pulling `hashbrown 0.14.5` beside workspace `hashbrown 0.17.2`).
   - Zero C/C++ FFI in Tier A (`croaring` is rejected from `frost-integer`).

### 3. Complete backend disposition matrix (89 audited crates)

#### 3.1 Existing workspace crates (retained / patched)

| Crate | Locked -> target | Owner & feature | Tier | Disposition & notes |
| --- | --- | --- | --- | --- |
| `roaring` | `0.12.0` | `frost-integer/int-set` (`roaring-0_12`), `frost-adapters/roaring-0_12` | Tier A (private) / Tier B (adapter) | **KEEP.** Pure Rust + `fearless_simd`, `thumbv6m` verified. |
| `hashbrown` | `0.17.1 -> 0.17.2` | `frost-adapters/hashbrown-0_17` + new `frost-stored/hashbrown-0_17` | Tier A (`alloc`) | **ADOPT-TIER-A (separate opt-in types in `frost-stored`).** Unlocks `no_std + alloc` SwissTable maps/sets with explicit `S` without breaking `O(1)` `From<std::HashMap>` on existing `std` `FrozenHashMap`. |
| `indexmap`, `smallvec`, `arrayvec`, `fixedbitset`, `slotmap`, `phf` | `2.14.2`, `1.16.6`, `0.7.9`, `0.5.9`, `1.1.1`, `0.14.0` | `frost-adapters` | Existing | **KEEP** (patch updates `smallvec 1.16.6`, `arrayvec 0.7.9`). **HARD REJECT `phf/ptrhash`** as a Frost feature (mutates `phf` layout globally via Cargo unification, violating `CR-DEP-1`). |
| `imbl`, `fst`, `ipnet`, `cidr`, `jiff`, `time`, `dashmap`, `scc`, `crossbeam-skiplist`, `arc-swap` | Existing pins | `frost-adapters`, `frost-interval`, `frost-domain`, `frost-concurrent` | Existing | **KEEP.** `imbl 7.0.2` (`MPL-2.0+`) stays quarantined in `frost-adapters/imbl-7` with `imbl-sized-chunks >= 0.2.0`. |

#### 3.2 Wave W3 ratified and spike-gated external backend admissions

| Domain | Crate & pinned ver | License | Owner crate & exact feature | Initial tier | Frost wrapper type(s) & guardrails | Spike / admission gate |
| --- | --- | --- | --- | --- | --- | --- |
| Spatial | `rstar =0.14.0` | `MIT OR Apache-2.0` | `frost-adapters` / `rstar-0_14` | Tier A (pending A6) | `FrozenSpatialIndex` ([ADR-0030](0030-rstar-spatial-adapter-and-checked-geometry-boundary.md)): owned immutable validated `FiniteCoords`, checked distance, no `as_rtree()`, no `Adapter<RTree<T>>`. | `make embedded`; stage to `std` if `thumbv6m` fails. |
| Decimal | `rust_decimal =1.43.0` | `MIT` | `frost-domain` / `rust_decimal-1` (`frost-interval?/rust_decimal-1`) | Tier A (pending A6) | `Continuum` `OrderedDomain` ([ADR-0031](0031-value-domain-residual-dispositions.md)). | Scale-insensitive `Eq`/`Ord`/`Hash`, `-0.0 == +0.0`, `[SET-REP]` pin, `make embedded`. |
| Hashers | `rapidhash =4.5.1` | `MIT OR Apache-2.0` | `frost-adapters` / `rapidhash-4` | Tier A (`no_std_core`) | `RapidBuildHasher { seed: u64 }` & `RapidQualityBuildHasher` (`0` `unsafe`; never enable `rapidhash/unsafe`; `Default`/`new_random` under `std` only; non-HashDoS doc notice). | Paired A/B in `w2_backends.rs` + linked downstream `make embedded` (`thumbv6m` + `thumbv7em`). |
| Hashers | `foldhash =0.2.0` | `Zlib` (approved) | `frost-adapters` / `foldhash-0_2` | Tier A-atomic (`no_std_core_pointer_atomic`, `thumbv7em`; excluded from `thumbv6m`) | `FoldBuildHasher { seed: u64 }` & `FoldQualityBuildHasher` (private wrappers, no leaked `foldhash` types; upstream `seed.rs` imports `AtomicUsize`, requiring pointer-width atomics; non-HashDoS doc notice). | Paired A/B in `w2_backends.rs` + linked downstream `make embedded` (`thumbv7em`) + `deny.toml` `Zlib` row. |
| Filters | `xorf =0.13.0` (`["binary-fuse"]`) | `MIT` | `frost-filter` / `xorf-0_13` | Tier A (pending A6) | `XorfBinaryFuse8<K>`, `XorfBinaryFuse16<K>` **only** (never unbounded `Xor8/16`). Explicit `INNER_ATTEMPT_CAP = 1_000`; SipHash-1-3 digests + pre-dedup; `MayContain` only (`[FILTER-NON-SET]`). | `>= 1.25x` `may_contain` or `>= 2x` build on both hosts + `make embedded` + determinism pin. |
| Filters | `fastbloom =0.17.0` | `MIT OR Apache-2.0` (+ `foldhash` `Zlib`) | `frost-filter` / `fastbloom-0_17` | **Tier B (`std`)** *(initial)* | `FastBloom<K>` using Frost `SipBuild` (`BuildHasher`), never runtime `foldhash`; `MayContain` only (`[FILTER-NON-SET]`). Cannot claim Tier A until linked `thumbv6m` passes without `portable_atomic_unsafe_*`. | `>= 1.25x` `may_contain` at equal bits/key on both hosts; `0` false negatives. |
| MPHF | `ph =0.11.0` | `MIT OR Apache-2.0` | `frost-mphf` / `ph-0_11` | **Tier B (`std`)** | `FrozenPhastSet<K>`, `FrozenPhastMap<K, V>`, `PhastPolicy` (`PhastThreads::{One, Pool}`). Pre-deduplicate keys with exact `DuplicateKey { first, second }`. Never replaces native `MphfIndex` or `Mphf`. | `<= 2.2` bits/key at `10^5`/`10^6`, `get <= native`, `build <= 2x native`, byte-identical across 1/2/8 threads. |
| LPM | `prefix-trie =0.10.2` (`["ipnet"]`) | `MIT OR Apache-2.0` | `frost-interval` / `prefix-trie-0_10` | **Tier B (`std`)** | `PrefixTrieLpmMap<P, T>` (frozen, IPv4/IPv6). Targets IPv6 acceleration beside native `lpm-fast-ipv4`. | `>= 2.0x` compact on IPv6 or `>= 1.25x` `fast_ipv4` on IPv4 at `>= 16,384` rules; 100% L1–L6 parity. |
| Intervals | `superintervals =1.0.3` | `MIT` | `frost-interval` / `superintervals-1` | **Tier B (`std`)** | `SuperIntervalsI32<V>` (`i32` in type signature; generic `OrderedDomain` stays native). Checked `i32::MIN..=i32::MAX` bounds. | `>= 1.5x` overlap query vs `FrozenIntervalTree<i32, V>` at `>= 65,536` intervals on both hosts. |
| RMQ / Succinct | `vers-vecs =1.10.2` | `MIT OR Apache-2.0` | `frost-range` / `vers-vecs-1` (opt `frost-integer/vers-vecs-1`) | **Tier B (`std`)** | `VersRmq` (`BinaryRmq` over `Box<[u64]>`, leftmost-argmin verified; `simd` feature OFF so upstream is `#![forbid(unsafe_code)]`; `0` req deps). | `>= 1.25x` query or `<= 0.5x` retained bytes vs `FrozenRmq<u64>`, 100% leftmost-argmin parity. |
| Tries | `patricia_tree =0.10.2` | `MIT` | `frost-adapters` / `patricia_tree-0_10` | Tier A (pending A6) | `Adapter<PatriciaMap<V>>` (mutable byte-radix adapter beside native `frost-trie`; `#![deny(unsafe_code)]`, `0` deps). | `make embedded` + contract parity (`frost-trie` keeps `0` external deps). |
| Tries | `crawdad =0.4.1` (`["alloc"]`) | `MIT OR Apache-2.0` | `frost-adapters` / `crawdad-0_4` | Tier A (pending A6) | `Adapter<crawdad::Trie>` (UTF-8 keys + `u32` IDs only; `0` `unsafe`, `0` deps). | `>= 1.5x` `get` vs `FrozenPrefixMap<String, u32>` at `>= 16,384` + `make embedded`. |
| Tries | `daachorse =5.1.0` (`["alloc"]`) | `MIT OR Apache-2.0` | `frost-adapters` / `daachorse-5` | Tier A (pending A6) | `FrozenPatternScanner` (multi-pattern Aho-Corasick haystack scanner; **never** implements `SetContains`; `0` deps). | `make embedded` + naive window-scan parity across empty/NUL/`0xFF`/overlapping matches. |
| Persistent | `rpds =1.2.1` | `MIT` | `frost-adapters` / `rpds-1` | **Tier B (`std`)** | MIT-licensed persistent adapter (`RpdsHashMap`, `RpdsOrdMap`, `RpdsHashSet`, `RpdsOrdSet`, `RpdsVector`). Must imply `std` (`archery` unconditionally imports `alloc::sync::Arc`). Deliberately withholds `MapInsert`/`MapRemove` on map adapters (`rpds` `1.2` lacks move-out removal and clones shared keys under `get_mut`). Never backs `PersistentIntSet`. | Contract parity + zero `thumbv6m` bleed + withheld-trait `E0277` checks. |

#### 3.3 Keep-native engines (unchanged portable defaults)

- Native `frost-integer` (`Sorted`/`Dense`/`Roaring`/`Chunked`, `PersistentIntSet`
  hoisted `Shared`, `EliasFano` `u128`, `RankSelectBitSet`, `#1/#7` `FROSTFI\0`
  flat blob, `#4a` Fence, `#8` pure-Rust `dict`), `frost-trie`, `frost-mphf`
  (`MphfIndex`, `FrozenStaticFunc`), `frost-filter` (`FrozenBinaryFuse8/16`,
  `FrozenXor8/16`, `FrozenBlockedBloom`), `frost-interval` (generic
  `OrderedDomain` sets/maps/trees, Patricia LPM + `lpm-fast-ipv4`),
  `frost-range` (`Band`/`Semigroup`/`Monoid`, `FrozenSegmentTree`,
  `FrozenSparseTable`, `FrozenRmq<T>`), and `frost-stored` (`FrozenOrdered*`,
  `FrozenBimap`, `Frozen*Bag`, `Frozen*Multimap`, `InlineVec`/`InlineFrozenVec`
  over `frost_buf::InlineBuf`) remain native portable defaults.

#### 3.4 Deferred / isolated-comparison-only catalog (no workspace dependency in W3)

- `sucds 0.11.0` (`usize` universe cannot back `u128` `EliasFano`, `bytes`
  pointer atomics fail `thumbv6m`), `fastlanes 0.8.3` (no bit-packed column in
  v1 `#4a`/`#8`), `ptr_hash 2.1.5` (`13` unconditional deps), plus deferred
  candidates (`immutable-chunkmap 2.1.8`, `hi_sparse_bitset 0.10.1`,
  `croaring 2.9.0` [C FFI], `sux 0.15.6`, `kiddo 6.3.2`, `spade 2.15.1`,
  `coitrees 0.4.0`, `rangemap 1.9.0`, `nodit 0.10.2`, `range-set-blaze 0.8.0`,
  `ftree 1.3.0`, `qfilter 0.3.1`, `sbbf-rs 0.2.8`, `tinyvec 1.13.3`,
  `compact_str 0.10.0`, `ordermap 1.2.2`).

#### 3.5 Hard rejects (permanently forbidden)

- **Copyleft / unlicensed:** `pthash 0.4.0` (`GPL-3.0-or-later` + C++ FFI),
  `btree-vec 0.3.4` (`GPL-3.0-or-later`), `algebra 0.2.0` (unlicensed).
- **RUSTSEC / yanked / MSRV / portability:** `im` and `im-rc`
  (`RUSTSEC-2026-0248`/`0250`), `treebitmap` (yanked), `blart 0.7.0` (MSRV
  `1.100 > 1.99.1`), `smol_str 0.3.7` (unconditional `Arc`), `gxhash 3.5.0`
  (AES hardware required), `bitvec 1.1.1` (`funty`/Miri friction), and
  `phf/ptrhash` as a Frost feature (`CR-DEP-1` unification mutation).
- **Algorithmic / abandoned:** `rust-lapper 2.0.1` (nesting collapse),
  `elias-fano`, `segment-tree`, `alga`, `cuckoofilter`, `bplustree`, `bimap`,
  `btree-slab`, `intervaltree`, `boomphf`, `qp-trie` (`MPL-2.0`),
  `ip_network_table`/`ip_network`, `qwt`, `trie-rs`, `louds-rs`, `yada`,
  `bitpacking`, `bloomfilter`, `multimap`, `ahash`, `rotonda-store`.

- **Scope:** Workspace external-backend admission policy, `deny.toml`,
  `verification/backend-features.json`, `verification/backend-comparisons/`,
  and Wave W3 opt-in wrappers across `frost-stored`, `frost-filter`,
  `frost-mphf`, `frost-interval`, `frost-range`, `frost-adapters`, and
  `frost-domain`.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]` on
  all Frost crates outside `crates/frost-buf/src/buf.rs`), additive features
  (`CR-DEP-1`), and unbroken compile-time semantic firewalls.
- **Supersession:** Amends [CRATES.md](../../../CRATES.md) external-dependency
  clauses for Tier 2 crates upon Wave W3 admission to permit explicit,
  optional, feature-activated (`dep:<crate>`) backends while keeping default
  and native profiles zero-external-dep.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Replace native engines in place behind Cargo features | Swap native filter/MPHF/hash implementations when a feature is enabled | Violates `CR-DEP-1`: Cargo feature unification silently changes layout, FPR, or behavior of existing types across workspace consumers |
| Prohibit all external performance backends outside `frost-adapters` | Keep every Tier 2 exotic crate permanently zero-dep | Denies opt-in users proven ecosystem performance wins (e.g. PHast MPHF, `xorf` binary fuse, `prefix-trie` IPv6, `superintervals`) that can be isolated safely behind distinct wrappers |
| Admit crates directly without isolated two-host spikes | Add workspace dependencies first and benchmark later | Risks bloating `Cargo.lock`, introducing embedded/MSRV regressions, or maintaining wrappers that fail to outperform native engines |

## Consequences and verification

- **Consequences:** Frost gains structured opt-in access to top ecosystem
  engines while protecting bare, `alloc`, `default`, and `thumbv6m` builds,
  supply-chain hygiene, and `#![forbid(unsafe_code)]`.
- **Co-updates required:** Wave W1 lands `deny.toml`, offline `make deny`,
  explicit `make deny-advisories`, `verification/backend-features.json`, and
  standalone `verification/backend-comparisons/`. Each Wave W3 admission
  co-updates `openspec/changes/qualify-external-collection-backends/` (planned),
  `Cargo.toml`, `Makefile` allowlists, `CRATES.md`, `CHANGELOG.md`, rustdoc,
  benchmarks, and `verification/metadata/` catalogs.
- **Verification gates:** offline `make deny` (`licenses bans sources`),
  `make deny-advisories` (online or pre-provisioned DB via `DENY_OFFLINE=1`,
  plus separate advisory audits for any isolated harness lockfiles), isolated
  two-host A/B spikes (`>= 12` alternating rounds), `make check`,
  `make feature-forwarding`, `make feature-isolation`, `make embedded`,
  `make compile-fail-check`, `assert_backend_differential_parity!`,
  `make catalog`, `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5`
  coverage.
