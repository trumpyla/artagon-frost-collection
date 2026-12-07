---
id: FROST-OPENSPEC-RESEARCH-CRATE-LAYOUT-F1A
kind: research
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Promoted Research: `Layout F1a` 12-Crate Uniform Workspace Architecture

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:workspace-architecture`, `@spec:concurrent-snapshots`, `@spec:profile-type-system`, `@spec:multimap-bimap-collections` (`E0`–`E6`)  
**Provenance Legend:**
- `[verified]` — Directly observed in repository manifests/source (`Cargo.toml`, `Makefile`, `CRATES.md`, `docs/design/decisions.md`) or empirically proven in the offline 12-crate `rustc 1.99.1` Edition `2024` `Layout F1a` topology proof lab (`evidence/tests/f1a-topology-probes.md`: `19/19` probes + `E0425`, `11/11` `cargo tree` checks, `3/3` integration suites / `31` test targets).
- `[proposed]` — Approved target workspace architecture awaiting phased implementation across `E0`–`E6`.
- `[spike-required]` — Bare-metal Cortex-M (`thumbv7em-none-eabihf`, `thumbv6m-none-eabi`) cross-builds and dual-host (`aarch64` + `x86_64`) calibration during implementation.

---

## 1. Architectural Rationale & Core Design Shifts

`Layout F1a` establishes **12 uniform `frost-*` library crates + dev-only `frost-test-support`** behind the single supported public facade `frost-collections` (library name `frost`, `CR-BOUND-2`). Public API and package-boundary compatibility are explicitly waived (`docs/design/decisions.md`, `2026-11-12` `[verified]`), enabling four decisive structural improvements:

1. **Crate-Granular `unsafe` Confinement (`frost-buf`, strengthened `CR-BOUND-3`):** Relocating `crates/frost-collections-core/src/adaptive/seq/buf.rs` (`232` LOC `[verified]`) into Tier 0 leaf **`frost-buf`** (`~300` LOC, 0 workspace deps, 0 external deps; `InlineBuf`-only Kani proofs in `#![forbid(unsafe_code)]` `crates/frost-buf/verification/kani/`, with `set_laws` split to `frost-stored/verification/kani/` and `dense_padding` to `frost-adapters/verification/kani/`) allows **11 of 12 library crates** (including Tier 1 **`frost-core`**), `frost-test-support`, `frost-buf` tests/Kani, and every test/bench/example/fuzz/comparison target to enforce **`#![forbid(unsafe_code)]`**. Bare `#![no_std]` (`--no-default-features`), `domain`, `succinct`, `prefix`, `mphf`, and `filter` builds pull **zero `frost-buf` and zero `unsafe`** (`[verified]` in `evidence/tests/f1a-topology-probes.md`; `int-set`, `interval`, `lpm`, and `lpm,int-set` zero-`frost-buf` production profiles `[proposed]`).
2. **Zero-Engine-Dependency `frost-concurrent` (Relocated `SnapshotValue` + `arc-swap-1` + `LiveMapTypes`):** Moving the workspace-sealed `Eligible`, `SnapshotValue`, and `SnapshotBimapSide` traits into Tier 1 **`frost-core`** lets every Tier 2 engine crate implement `SnapshotValue` / `SnapshotBimapSide` locally for its own frozen types. **`frost-concurrent` has `frost-core` as its sole workspace normal dependency** (`0` workspace engine or adapter deps; `arc-swap-1` gates `SnapshotStore`, and `frost-concurrent` owns the `3` live concurrent external backends `dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1`), while `SnapshotStore<T: SnapshotValue>` automatically admits every frozen engine, `Frozen<Adapter<B>>`, and all `6 x 6 = 36` cross-crate `FrozenBimap` pairs, rejecting every mutable type, wrapped mutable, `RawIntervalMap`, or facade-only downstream forgery with `E0277` (`[verified]`). Defining local `LiveMapTypes` / `LiveElementType` inside `frost-concurrent` makes direct `ConcurrentLookup` / `ConcurrentSetLookup` impls on bare `dashmap`, `scc`, and `crossbeam-skiplist` 100% orphan-legal (`0` `E0117`) without adding external dependencies to `frost-core` (`[verified]`).
3. **Zero-Dep Tier 1 Kernel + Cohesive Tier 2 Siblings:**
   - The legacy monolithic core splits cleanly into `frost-buf` (sole `unsafe` in `src/`), `frost-core` (`#![forbid(unsafe_code)]`, 0 external collection deps, traits + `ContiguousSlice` + `Retain`/`Shrink`/`ExactLen<N>`/`SealExt` + `22` workspace-convention seals + `Frozen<B>` + `BimapEngine<LS, RS>` + `tests/formal_models/`), `frost-stored` (owns `Stored`/`Hashed`/`Adaptive*`/`Inline` markers, `Compact`/`Sorted`/`CompactExt::compact()` with local RFC 2451 impls for all 14 stdlib/`Frozen<stdlib>` types, `P = Stored` aliases, and `Bag`/`Multimap`/`Bimap`), and `frost-adapters` (`10` non-concurrent third-party backends via safe `#[repr(transparent)]` `Adapter<T>` + `AdapterRef<'a, T: ?Sized>`, `FreezeWith<Shrink>`, extension traits, and `ContiguousSlice`).
   - `frost-integer` unifies integer-word structures under granular `int-set` (4-variant `Storage<W>` + `RankIndex`, internal `roaring`) and `succinct` (`EliasFano` + `FrozenRankSelectBitSet`, **0 external deps**, **0 `roaring`**).
   - `frost-interval` unifies ordered/bit-range structures under granular `interval` (`Intervals`, `RawIntervalMap`, `FrozenIntervalTree`, `Regions`) and `lpm` (`BitPrefix`, `FrozenLpmMap`/`Set`, `compile_to_interval_map()`, **0 req external deps**, opt off-by-default `ipnet-2`/`cidr-0_3`), with `int-set` bridge gated strictly on `#[cfg(all(feature = "interval", feature = "int-set"))]`.
   - `frost-trie`, `frost-mphf`, and `frost-filter` stand as lean, zero-external-dep, zero-`frost-domain` Tier 2 siblings.
4. **Optional `frost-core/domain` Feature:** Making `frost-domain` an optional `domain = ["dep:frost-domain"]` feature on `frost-core` keeps `SetContains`/`BatchContains`/`Region`/`SnapshotValue` impls for `Interval<V>` and `Scoped<C, S>` orphan-legal inside `frost-core` while ensuring `frost-trie`, `frost-mphf`, `frost-filter`, `frost-concurrent`, `frost-adapters`, and facade `--no-default-features --features {filter,prefix,mphf}` genuinely pull **zero `frost-domain`** in `cargo tree` (`[verified]`).

---

## 2. Four-Tier `Layout F1a` Dependency DAG (`12` Library Crates + `frost-test-support`)

```mermaid
flowchart TD
    FACADE["Tier 3: frost-collections (lib frost)<br/>no_std, forbid(unsafe_code)<br/>alloc -> frost-stored + P=Stored aliases"]

    STORED["frost-stored [E1-E4]<br/>no_std + alloc, forbid(unsafe_code)<br/>Stored/Hashed/Adaptive/Inline + Compact/Sorted + P=Stored aliases + Bag/MM/Bimap"]
    INT["frost-integer [E1-E5]<br/>no_std + alloc, forbid(unsafe_code)<br/>int-set (internal roaring) | succinct [E5] (0 ext deps)"]
    IV["frost-interval [E0-E5]<br/>no_std + alloc, forbid(unsafe_code)<br/>interval | lpm [E5] (0 req ext deps, opt ipnet/cidr)"]
    TRIE["frost-trie [E5 Additive]<br/>no_std + alloc, forbid(unsafe_code)<br/>Prefix profile, 0 ext deps, 0 domain"]
    MPHF["frost-mphf [E5-E6 Additive]<br/>no_std + alloc, forbid(unsafe_code)<br/>Mphf profile + FrozenStaticFunc, 0 ext deps"]
    FLT["frost-filter [E6 Additive]<br/>no_std + alloc, forbid(unsafe_code)<br/>BinaryFuse/Xor/BlockedBloom/Prefiltered, 0 ext deps"]
    CONC["frost-concurrent [E1-E4]<br/>std, forbid(unsafe_code)<br/>SnapshotStore (arc-swap-1) + 3 live backends, ZERO workspace engine deps"]
    ADAPT["frost-adapters [E1-E4]<br/>no_std, forbid(unsafe_code)<br/>10 non-concurrent backends via safe Adapter&lt;T&gt;/AdapterRef + Shrink + ext traits"]

    CORE["Tier 1: frost-core [E1]<br/>no_std, zero-alloc default, forbid(unsafe_code)<br/>Traits, ContiguousSlice, Retain/Shrink/ExactLen, 22 seals, Frozen&lt;B&gt;, BimapEngine, SnapshotValue"]

    DOM["Tier 0: frost-domain [E1]<br/>no_std, zero-alloc default, forbid(unsafe_code)<br/>Domain, WordCodec, OrderedDomain, Interval, temporal"]
    BUF["Tier 0: frost-buf [E1]<br/>no_std + alloc (~300 LOC)<br/>SOLE crate with unsafe (buf.rs, Miri + Kani)"]
    TS["Dev-only: frost-test-support<br/>publish = false, forbid(unsafe_code), 0 Frost deps"]

    FACADE --> CORE
    FACADE -. "domain | alloc | temporal | ..." .-> DOM
    FACADE -. "alloc" .-> STORED
    FACADE -. "int-set | succinct" .-> INT
    FACADE -. "interval | lpm" .-> IV
    FACADE -. "prefix [E5]" .-> TRIE
    FACADE -. "mphf [E5]" .-> MPHF
    FACADE -. "filter [E6]" .-> FLT
    FACADE -. "std" .-> CONC
    FACADE -. "backend features" .-> ADAPT

    STORED --> CORE
    STORED --> DOM
    STORED --> BUF

    INT --> CORE
    INT --> DOM

    IV --> CORE
    IV --> DOM
    IV -. "int-set (bridge)" .-> INT

    TRIE --> CORE
    MPHF --> CORE
    FLT --> CORE
    CONC --> CORE
    ADAPT --> CORE

    CORE -. "feature: domain" .-> DOM
```

**Acyclicity & Build Parallelism:** Tier 0 (`frost-domain`, `frost-buf`) -> Tier 1 (`frost-core`) -> Tier 2 (`8` parallel `#![forbid(unsafe_code)]` siblings with only 1 optional inter-sibling edge `frost-interval -. int-set .-> frost-integer`) -> Tier 3 (`frost-collections`). Phases `E0`–`E4` land `9` library crates + `frost-test-support`; additive Phases `E5`–`E6` append `frost-trie`, `frost-mphf`, `frost-filter`, and granular `frost-integer/succinct` + `frost-interval/lpm` strictly above `T45`.

---

## 3. Complete `12 + 1` Package, Feature, Tier & `package.exclude` Matrix (`[proposed]`)

*Orphan-rule note:* Optional framework traits (`serde-1`, `borsh-1`, `schemars-1`, `rayon-1`, `arbitrary-1`) are implemented in each crate defining its concrete types. None are required dependencies; default / `no_std` / `alloc` / `std` builds of `frost-core`, `frost-stored`, `frost-trie`, `frost-mphf`, `frost-filter`, `frost-integer/succinct`, and `frost-interval/lpm` pull **zero external crates**.

| # | Package (`crates/<name>`) | Tier & Default Env | Features Owned & Forwarded | `unsafe` Policy | Normal Dependencies | `package.exclude` & Owned Harnesses |
|---|---|---|---|---|---|---|
| 1 | `frost-domain` | Tier 0 `core` (`#![no_std]`, zero `alloc`) | `alloc = ["serde?/alloc"]` (**NEVER `jiff?/alloc`**), `std = ["alloc", "serde?/std", "borsh?/std", "schemars?/std"]`, `jiff-0_2`, `time-0_3` (`chrono-0_4` excluded per `RUSTSEC-2026-0543`), `serde-1`, `borsh-1`, `schemars-1`, `arbitrary-1 = ["std", "dep:arbitrary"]` (**NO `rayon-1`**) | `#![forbid(unsafe_code)]` | Optional only: `jiff`, `time`, `serde`, `borsh`, `schemars`, `arbitrary` | `["verification/**"]`; domain/temporal/Allen tests, `verification/kani/` |
| 2 | `frost-buf` | Tier 0 `no_std + alloc` (~300 LOC) | Fixed-tier: `alloc = []` | `#![deny(unsafe_code)]`; **SOLE crate permitting `#[allow(unsafe_code)]`** in `src/` with `SAFETY` comments (`tests/` & `verification/kani/` `#![forbid(unsafe_code)]`) | **0 workspace deps, 0 external deps** | `["verification/**"]`; `verification/kani/` (`InlineBuf` proofs), Miri `inline_safety` |
| 3 | `frost-core` | Tier 1 `core` (`#![no_std]`, zero `alloc`) | `alloc = ["frost-domain?/alloc", "serde?/alloc"]`, `std = ["alloc", "frost-domain?/std", "serde?/std", "borsh?/std", "schemars?/std"]`, `domain = ["dep:frost-domain"]`, optional 5 framework lines (`-> frost-domain?/<f>` except `rayon-1`; `arbitrary-1` requires `std`). **0 third-party collection backends.** | **`#![forbid(unsafe_code)]`** | Optional `frost-domain`; optional framework crates only | `["verification/**"]`; `verification/verus/`, `tests/formal_models/`, traits, `ContiguousSlice`, `Retain`/`Shrink`/`ExactLen<N>`/`SealExt`, `22` workspace-convention seals, `Frozen<B>`, `BimapEngine<LS, RS>`, stdlib backends |
| 4 | `frost-stored` | Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`; `std = ["frost-core/std", "frost-domain/std"]`, optional 5 framework lines (`-> frost-core/<f>`, `frost-domain/<f>` except `rayon-1`) | `#![forbid(unsafe_code)]` | `frost-core` (`alloc, domain`), `frost-domain` (`alloc`), `frost-buf` | `["verification/**"]`; owns `Stored`/`Hashed`/`Adaptive*`/`Inline` markers + **`Compact`/`Sorted`/`CompactExt::compact()`** (local RFC 2451 stdlib impls) + `P = Stored` aliases, ordered/hash/adaptive/inline/bag/multimap/bimap tests & benches, `verification/kani/` (`set_laws`) |
| 5 | `frost-integer` | Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`; granular **`int-set = ["dep:roaring"]`** (unified `CR-FEAT-4` name for `Encoded`), **`succinct = []`** (0 ext deps, 0 `roaring`); `std`, 5 framework lines | `#![forbid(unsafe_code)]` | `frost-core` (`alloc, domain`), `frost-domain` (`alloc`), optional `roaring` (`default-features = false`, enabled ONLY by `int-set`) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, `integer_*` & `exotic_elias_fano` benches |
| 6 | `frost-interval` | Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`; granular **`interval = []`**, **`lpm = []`** (`lpm` + `interval` unlocks `compile_to_interval_map()`/`set()`); bridge **`int-set = ["dep:frost-integer", "frost-integer/int-set"]`** (NO `"interval"` implication; gated on `all(interval, int-set)`); opt off-by-default `ipnet-2 = ["lpm", "dep:ipnet"]`, `cidr-0_3 = ["lpm", "dep:cidr", "cidr/no_unsafe"]`; `std = ["frost-core/std", "frost-domain/std", "frost-integer?/std"]`; 5 framework lines `-> frost-core/<f>, frost-domain/<f> (except rayon-1), frost-integer?/<f>` | `#![forbid(unsafe_code)]` | `frost-core` (`alloc, domain`), `frost-domain` (`alloc`), optional `frost-integer`, optional off-by-default `ipnet`/`cidr` | **`["verification/**", "fuzz/**"]`** (closes `B1`); retains saved `cc` proptest seeds; `fuzz/`, `verification/kani/`, `interval_indexes` & `exotic_lpm` benches |
| 7 | `frost-trie` | Tier 2 `no_std + alloc` (`E5`) | Fixed-tier: `alloc = []`; `std = ["frost-core/std"]`, 5 framework lines | `#![forbid(unsafe_code)]` | `frost-core` (`alloc`) **ONLY** (`0` `frost-domain`, `0` ext deps) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, `exotic_prefix` bench |
| 8 | `frost-mphf` | Tier 2 `no_std + alloc` (`E5`–`E6`) | Fixed-tier: `alloc = []`; `std = ["frost-core/std"]`, 5 framework lines | `#![forbid(unsafe_code)]` | `frost-core` (`alloc`) **ONLY** (`0` `frost-domain`, `0` ext deps); hosts exact `Mphf` (`E5`) & keyless `FrozenStaticFunc` (`E6`) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, `exotic_mphf` bench |
| 9 | `frost-filter` | Tier 2 `no_std + alloc` (`E6`) | Fixed-tier: `alloc = []`; `std = ["frost-core/std"]`, 5 framework lines | `#![forbid(unsafe_code)]` | `frost-core` (`alloc`) **ONLY** (`0` `frost-domain`, `0` ext deps) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, `exotic_filters` bench |
| 10 | `frost-concurrent` | Tier 2 `std` | Fixed-tier: `alloc = []`, `std = []`; `arc-swap-1` (gates `SnapshotStore`), `dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1` (legacy `int-set` removed in `T12`) | `#![forbid(unsafe_code)]` | `frost-core` (`std`) as sole workspace normal dep + optional `arc-swap`/live-concurrent crates (**0 workspace engine/adapter deps**) | `["verification/**"]`; `verification/loom/`, `snapshots` bench |
| 11 | `frost-adapters` | Tier 2 `core` (`#![no_std]`) | `alloc`, `std`, **`10`** non-concurrent third-party backend lines (`core`: `arrayvec-0_7`, `phf-0_14`; `alloc`: `hashbrown-0_17`, `indexmap-2`, `smallvec-1`, `fixedbitset-0_5`, `slotmap-1`; `std`: `imbl-7`, `roaring-0_12`, `fst-0_4`), 5 framework lines | `#![forbid(unsafe_code)]` | `frost-core` + optional non-concurrent third-party backend crates | `["verification/**"]`; `FreezeWith<Shrink>`; `verification/kani/` (`dense_padding`), adapter contract & bitmap benches |
| 12 | `frost-collections` *(lib `frost`, sole facade)* | Tier 3 `core` (`default = ["std"]`) | `domain`, `alloc` (`-> frost-stored`, re-exports `Compact`/`Sorted`/`CompactExt` & `P = Stored` aliases), `std` (`-> frost-concurrent`), `int-set`, `succinct`, `interval`, `lpm`, `ipnet-2`, `cidr-0_3`, `prefix`, `mphf`, `filter`, decoupled temporal (`jiff-0_2`/`time-0_3` -> `domain` + `frost-domain/<f>` only; `chrono-0_4` excluded per `RUSTSEC-2026-0543`), `10` backend lines (`core`: `arrayvec-0_7`/`phf-0_14`; `alloc`: `hashbrown-0_17`/`indexmap-2`/`smallvec-1`/`fixedbitset-0_5`/`slotmap-1`; `std`: `imbl-7`/`roaring-0_12`/`fst-0_4` -> `dep:frost-adapters`), live concurrent lines (`-> std + frost-concurrent/<f>` ONLY), 5 framework lines (`serde-1`/`borsh-1`/`schemars-1` require `alloc`; `rayon-1`/`arbitrary-1` require `std`, omitting `frost-domain?/rayon-1`), aggregates `concurrent`/`advanced`/`frameworks` (exotic features stay opt-in, NEVER in `advanced`) | `#![forbid(unsafe_code)]` | `frost-core` (unconditional); optional `frost-domain`, `frost-stored`, `frost-integer`, `frost-interval`, `frost-trie`, `frost-mphf`, `frost-filter`, `frost-concurrent`, `frost-adapters` | `["verification/**"]`; all `examples/*` (incl. `examples/interval.rs`, closes `B2`), `tests/zero_alloc_queries.rs`, `tests/footprint_bounds.rs`, `verification/{int-key-downstream,domain-downstream,exotic-downstream}` |
| 13 | `frost-test-support` | Dev-only (`publish = false`) | — | `#![forbid(unsafe_code)]` | **0 Frost deps** (`CR-BOUND-1`) | `["verification/**"]`; plain-data workload factories & trackers |

---

## 4. `cargo tree` Feature Isolation Matrix & Simplified Governance

### 4.1 `cargo tree` Isolation Guarantees (`[verified]` lab subset vs `[proposed]` production rows)

| Profile (`cargo tree -e normal,no-proc-macro --prefix none -f '{p} [{f}]'`) | Provenance | Resolved Workspace Crates | Explicitly Absent Crates / Features (`0` occurrences) |
|---|---|---|---|
| `frost-collections --no-default-features` *(bare)* | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core` | **`frost-buf`** (`unsafe`), `frost-stored`, `frost-domain`, `frost-concurrent`, `frost-adapters`, `std`, `alloc` |
| `frost-collections --no-default-features --features domain` *(or temporal)* | `[verified]` *(domain)* / `[proposed]` *(temporal)* | `frost-collections`, `frost-core`, `frost-domain` | **`frost-buf`**, `frost-stored`, `frost-interval`, `std`, `alloc` |
| `frost-collections --no-default-features --features filter` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-filter` | **`frost-domain`**, **`frost-buf`**, `roaring`, `std` |
| `frost-collections --no-default-features --features prefix` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-trie` | **`frost-domain`**, **`frost-buf`**, `roaring`, `std` |
| `frost-collections --no-default-features --features mphf` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-mphf` | **`frost-domain`**, **`frost-buf`**, `roaring`, `std` |
| `frost-collections --no-default-features --features succinct` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-integer` | **`roaring`**, **`frost-buf`**, `frost-stored`, `std` |
| `frost-collections --no-default-features --features lpm` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-interval [lpm]` | `frost-integer`, `frost-interval/interval`, `roaring`, **`frost-buf`**, `ipnet`, `cidr`, `std` |
| `frost-collections --no-default-features --features int-set` | `[proposed]` *(lab ran `roaring` control)* | `frost-collections`, `frost-core`, `frost-domain`, `frost-integer` (+ private `roaring`) | **`frost-buf`**, `frost-adapters`, public `frost::backend::roaring`, `std` |
| `frost-collections --no-default-features --features interval` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-interval [interval]` | **`frost-buf`**, `frost-stored`, `frost-integer`, `roaring`, `std` |
| `frost-collections --no-default-features --features "lpm,int-set"` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-integer [int-set]`, `frost-interval [lpm,int-set]` | **`frost-interval/interval`**, **`frost-buf`**, `frost-stored`, `ipnet`, `cidr`, `std` |
| `frost-collections --no-default-features --features alloc` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-stored`, `frost-buf` | `frost-concurrent`, `frost-adapters`, `roaring`, `std` |
| `cargo tree -p frost-concurrent -e normal` | `[verified]` *(bare lab)* / `[proposed]` *(enabled)* | `frost-concurrent`, `frost-core` (+ permitted external backends when enabled) | **ALL 7 workspace engine/adapter crates**, `frost-domain`, `frost-buf` |

### 4.2 Simplified 2-Rule `CR-FEAT-4` & Strengthened `CR-BOUND-3`

Because `frost-core` carries zero third-party collection features and `frost-concurrent` has `frost-core` as its sole workspace normal dependency, Tier 2 engine crates never re-declare `frost-adapters`'s `10` non-concurrent third-party backend lines. `CR-FEAT-4` (checked by `make feature-forwarding` and negative `verification/shell/makefile.bats` tests) collapses to two clean rules (registered fixed-tier markers `alloc = []` on Tier 2 alloc crates / `frost-buf` and `alloc = []`, `std = []` on `frost-concurrent` are explicitly exempted from both Rule 1 and Rule 2):
1. **Facade (`frost-collections`):** MUST declare every non-default, non-fixed-tier public feature `f` of every internal library crate (with unified `int-set` across `frost-collections`, `frost-integer`, and `frost-interval`, and zero redundant empty flags on single-purpose `frost-trie`/`frost-mphf`/`frost-filter`) and forward via strong `dep/f` (unconditional deps) or weak `dep?/f` (optional deps) plus `dep:<crate>` activation and declared tier prerequisites (`core`/`alloc`/`std`).
2. **Internal crates:** MUST forward every declared non-fixed shared feature `f` (`alloc`, `std`, `domain`, the 5 framework lines `serde-1`/`borsh-1`/`schemars-1`/`rayon-1`/`arbitrary-1`, and `frost-interval/int-set -> frost-integer/int-set` plus `frost-interval`'s weak `frost-integer?/std` and `frost-integer?/<f>`) to every direct workspace dep declaring `f`.

---

## 5. Safe `#[repr(transparent)]` `frost-adapters` & `frost-concurrent` Live-Guard Coherence

### 5.1 Zero-`unsafe` Third-Party Adaptation (`frost-adapters`, `10` Non-Concurrent Backends)

Because `frost-adapters` defines neither `frost-core`'s traits nor third-party types, direct foreign trait impls hit `E0117` and inherent `impl Frozen<Adapter<B>>` or foreign `Deref`/`AsRef` impls hit `E0116`/`E0117`. `frost-adapters` resolves every constraint under `#![forbid(unsafe_code)]` (`[proposed]`; transparent wrapper layout `[verified]` in `evidence/tests/f1a-topology-probes.md`):
- **`frost_core::__private::{frozen_new, frozen_backend}` & `ContiguousSlice`:** Safe `B: Eligible`-bounded helpers allow `frost-adapters` to construct and read `Frozen<Adapter<B>>`; `frost-core::read::ContiguousSlice` powers blanket `Deref<Target = [T]>` / `AsRef<[T]>` on `Frozen<B: Eligible + ContiguousSlice>` (`SmallVecAdapter`, `ArrayVecAdapter`) with zero `E0117`.
- **Extension traits (`0` `E0116`):** Instead of forbidden inherent `impl Frozen<Adapter<B>>` blocks, `frost-adapters` exposes `FstFrozenExt`, `RoaringSetOps`, `FixedBitSetOps`, and `SlotMapFrozenExt` (re-exported via `frost::adapters::*`).
- **`#[repr(transparent)] pub struct Adapter<T>(T);` & `Compact`/`Sorted`/`Shrink` RFC 2451 split:** `frost-core::plan` keeps `Retain`, `ExactLen<N>`, `SealExt`, and defines **`Shrink`**, while `Compact`, `Sorted`, and `CompactExt::compact()` live in **`frost-stored`** so all 14 stdlib/`Frozen<stdlib>` impls targeting `frost-stored` types are RFC 2451 legal via local trait parameter (`0` `E0117`). `Adapter<T>` (`size_of::<Adapter<T>>() == size_of::<T>()`, `align_of == align_of::<T>()`) owns a non-concurrent third-party collection, implements `frost_core::Eligible` (for the `10` audited non-concurrent backends ONLY), `FreezeWith<Retain>` -> `Frozen<Adapter<B>>`, and in-place `shrink_to_fit()` **`FreezeWith<Shrink>`** -> `Frozen<Adapter<B>>` (`hashbrown`, `indexmap`, `smallvec`; `ArrayVec`/`ArrayString` implement `Retain` only). Because `frost-core` provides blanket `impl<B: Eligible> SnapshotValue for Frozen<B>`, **`Frozen<Adapter<B>>` publishes cleanly in `SnapshotStore` with zero coupling between `frost-adapters` and `frost-concurrent`**. Live concurrent types (`DashMap`, `scc::HashMap`, `SkipMap`) live solely in `frost-concurrent` and are never `Eligible` (`E0277`).
- **`#[repr(transparent)] pub struct AdapterRef<'a, T: ?Sized>(&'a T);`** (manual `impl<T: ?Sized> Copy + Clone`, `AdapterRef::new(&T)`, `size_of == size_of::<&T>()`): allows callers holding `&hashbrown::HashMap<K, V>` to pass `Adapter::borrow(&map)` or `AdapterRef::new(&v)` to `&impl LookupRef<Q>` / `&impl SetContains<Q>` / `&dyn LookupRef<Q>` with zero copies, zero allocations, and **zero `unsafe` `&T -> &Adapter<T>` casts**.
- **Named aliases (`frost::adapters::*`, `10` non-concurrent backend crates):** `HashbrownMap`/`Set` (`hashbrown-0_17`), `IndexMapAdapter`/`SetAdapter` (`indexmap-2`), `FstMap`/`Set` (`fst-0_4`), `PhfMap`/`OrderedMap`/`Set`/`OrderedSet` (`phf-0_14`), `RoaringBitmapAdapter`/`TreemapAdapter` (`roaring-0_12`), `FixedBitSetAdapter` (`fixedbitset-0_5`), `SlotMapAdapter`/`DenseSlotMapAdapter`/`SecondaryMapAdapter` (`slotmap-1`), `SmallVecAdapter` (`smallvec-1`), `ArrayVecAdapter`/`ArrayStringAdapter` (`arrayvec-0_7`), and `ImblMap`/`Set`/`OrdMap`/`OrdSet`/`Vector` (`imbl-7`).
- Core/alloc/std types (`[T; N]`, `Vec`, `Box<[T]>`, `VecDeque`, `LinkedList`, `BinaryHeap`, `BTreeMap`, `BTreeSet`, `HashMap`, `HashSet`) keep direct zero-wrapper trait, `ContiguousSlice`, `Eligible`, and `FreezeWith<Retain>`/`ExactLen<N>` impls inside `frost-core`, while their `FreezeWith<Compact>`/`FreezeWith<Sorted>` impls targeting `frost-stored` live in `frost-stored`.

### 5.2 `frost-concurrent` Live-Guard Coherence (`E0117` Prevention)

Defining local `LiveMapTypes { type Key; type Value; }` and `LiveElementType { type Item; }` (or direct associated types on `ConcurrentLookup<Q>` / `ConcurrentSetLookup<Q>`) inside `frost-concurrent` lets bare `dashmap::DashMap`, `dashmap::DashSet`, `scc::HashMap`, `scc::HashIndex`, `crossbeam_skiplist::SkipMap`, and `crossbeam_skiplist::SkipSet` implement `ConcurrentLookup`/`ConcurrentSetLookup` directly with zero `E0117` and zero third-party deps in `frost-core` (`[verified]`).

---

## 6. Comparison Against Rejected Workspace Topologies

| Topology Alternative | Crate Count (Lib + Dev) | `unsafe` Isolation (`CR-BOUND-3`) | `frost-concurrent` Deps | Tier 2 Backend Forwarding (`CR-FEAT-4`) | Why Rejected vs `Layout F1a` |
|---|---|---|---|---|---|
| **`Layout F1a` (Approved)** | **`12 + 1`** | **11/12 `#![forbid(unsafe_code)]`** (`frost-buf` sole `unsafe` in `src/`; bare `no_std` has 0 `frost-buf`) | **`frost-core` sole workspace normal dep** (0 workspace engine deps) | **Zero** backend forwarding across Tier 2 | **Selected:** maximal safety, minimal dependency cones, clean mathematical domain cohesion, verified `19/19` probes + `11/11` `cargo tree` checks. |
| **Rejected `Layout 2` (`7 -> 9` + `frost-index`)** | `8 + 1` (`E6`) | `frost-collections-core` cannot `#![forbid(unsafe_code)]` (`buf.rs` inside `-core`) | Depends on **every** engine crate (`-integer`, `-interval`, `-index`, `-filter`) | Heavy backend feature pollution across `-core` consumers | Conflated trait kernel, `buf.rs`, `Stored`/`Hashed`, and `13` third-party backend crates in `-core`; coupled `-concurrent` to all engines; bundled 4 heterogeneous exotic engines into `frost-index`. |
| **Rejected `F1b` (14+ Granular Split)** | `14 + 1` | 13/14 `#![forbid(unsafe_code)]` | `frost-core` ONLY | Zero Tier 2 backend forwarding | Splits `succinct` out of `frost-integer` and `lpm` out of `frost-interval`, duplicating manifest/catalog/`Makefile` boilerplate and separating `lpm` from its natural `compile_to_interval_map()` sibling without improving `cargo tree` isolation over `Layout F1a`'s granular `succinct`/`lpm` features. |
| **Rejected `F2` (Fold `adapters` or `stored` into `frost-core`)** | `10–11 + 1` | Folding `stored` pulls `frost-buf` (`unsafe`) into bare `no_std` builds | `frost-core` ONLY | Folding `adapters` re-pollutes `frost-core` with `10` external crates | Destroys either zero-dep Tier 1 `frost-core` (breaking simplified `CR-FEAT-4`) or bare `no_std` zero-`unsafe` isolation (`tree_facade_bare_no_std_no_buf`). |
| **Rejected `F3` (Monolithic Consolidation / `frost-exotic`)** | `5–8 + 1` | Weak: multiple engines share `deny(unsafe_code)` crate | Coupled to monolithic engine crate | Monolithic feature surface | Violates crate-granular `#![forbid(unsafe_code)]`, mixes exact profiles with approximate non-set filters (`[FILTER-NON-SET]`), and couples tiny `filter`/`prefix`/`mphf` consumers to `frost-domain` and `roaring`. |

---

## 7. Exact `E0`–`E6` Crate Ownership & Rollback Isolation

| Phase | Tasks | `Layout F1a` Crates Introduced / Updated | Exit Gate(s) |
|---|---|---|---|
| **`E0`** | `T01`–`T03` | `Layout F1a` superseding ADR (`docs/design/decisions.md`), baseline blockers `B1`–`B3`, `frost-interval` deferred-`Drop` B+tree + pinned `Direct` replay | `G0-reconcile`, `G0`, `G1`, `G2` |
| **`E1`** | `T11`–`T15` | Scaffold `frost-domain`, `frost-buf` (sole `unsafe` + Kani), `frost-test-support`; 3-way split into `frost-core`, `frost-stored`, `frost-adapters`; rename `frost-integer` & `frost-concurrent` (`-> frost-core` only); close `frost-r0a`; unify `frost-domain` & blanket `IntKey` | `G1`, `G3-*`, `G4-*` |
| **`E2`** | `T21`–`T24` | `frost-core::profile` + `BimapEngine`; `frost-stored` `Stored`/`Hashed`/`Adaptive`/`Inline`/`Bag`/`Multimap`/`Bimap`; `frost-interval` disjoint maps, `RawIntervalMap`, `Regions`, `int-set` bridge | `G1`, `G3-core-ext`, `G4-p2`, `G5-p2-*` |
| **`E3`** | `T31`–`T34` | `frost-integer/int-set` (`RankIndex`, `FrozenIntMap`/`Bag`/`Multimap`/`EncodedBimapSide`), dual-host `T33` calibration (`[spike-required]`), `frost-interval` `FrozenIntervalTree` + 169-cell Allen | `G5-p3-*` |
| **`E4`** | `T41`–`T45` | Zero-engine-dep `frost-concurrent` `SnapshotStore` + Loom, explicit non-glob `frost-collections` facade (`E0433`), `zero_alloc_queries` & `footprint_bounds`, `frost-core/tests/formal_models/`, target docs & full `G0`–`G7` receipt | `G6`, `G7-*`, Full `G0`–`G7` |
| **`E5`** *(additive)* | `T51`–`T56` | `frost-trie` (`Prefix`), `frost-mphf` (`Mphf`), `frost-integer/succinct` (`EliasFano` + `FrozenRankSelectBitSet`, 0 `roaring`), `frost-interval/lpm` (`BitPrefix`, `FrozenLpm*`, `compile_to_interval_map()`, opt `ipnet-2`/`cidr-0_3`), `6 x 6` cross-crate bimaps | `G1-exotic`, `G8-*` |
| **`E6`** *(additive)* | `T61`–`T65` | `frost-filter` (`BinaryFuse8/16`, `Xor8/16`, `BlockedBloom`, `C: SnapshotValue` `Prefiltered`), `frost-mphf` keyless `FrozenStaticFunc` (`StaticFunction<Q>` only), isolated `verification/sota-comparisons/`, final docs (`E6-DOCS`) & post-`E6-DOCS` `G0`–`G9` receipt (`T65`) | `G1-filter`, `G9-*` |

*Strict rollback isolation (`E5`–`E6` strictly above `T45`):* `(T65 + E6-DOCS + T64) -> {T63, T62} -> T61 -> (T56 + E5-DOCS) -> {T55, T54, T53, T52} -> T51 -> (T45 + E4-DOCS) -> ... -> T01`.
