---
id: FROST-OPENSPEC-DESIGN-01-WORKSPACE
kind: spec
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Design Chapter 1: `Layout F1a` Workspace Topology, Isolation, Adapters & Concurrency

← [Design Overview](../design.md) | Next: [Chapter 2: Profile & Bimap Algebra](02-profiles-and-bimap-algebra.md) →

- **Change:** `@change:unify-profiles-domains-intervals`
- **Linked Capabilities:** `@spec:workspace-architecture`, `@spec:concurrent-snapshots`, `@spec:profile-type-system`, `@spec:multimap-bimap-collections`

---

## 1. `Layout F1a` Four-Tier Crate Topology (`12` Library Crates + `frost-test-support`)

`Layout F1a` organizes Frost into **12 uniform `frost-*` library crates plus dev-only `frost-test-support`** behind the single supported public facade `frost-collections` (library target `frost`). Phases `E0`–`E4` land `9` library crates (`frost-domain`, `frost-buf`, `frost-core`, `frost-stored`, `frost-integer`, `frost-interval`, `frost-concurrent`, `frost-adapters`, `frost-collections`) + `frost-test-support`; Phases `E5`–`E6` add `frost-trie`, `frost-mphf`, `frost-filter`, and granular features `frost-integer/succinct` and `frost-interval/lpm` strictly above `T45` (see [evidence/research/crate-layout-f1a.md](../evidence/research/crate-layout-f1a.md) and [evidence/tests/f1a-topology-probes.md](../evidence/tests/f1a-topology-probes.md)).

### 1.1 Four-Tier Workspace Dependency DAG

```mermaid
flowchart TD
    FACADE["Tier 3: frost-collections (lib frost) - no_std, forbid(unsafe_code), alloc -> frost-stored + P=Stored aliases"]

    STORED["Tier 2: frost-stored [E1-E4] - no_std + alloc, forbid(unsafe_code) - Stored/Hashed/Adaptive/Inline + Compact/Sorted + P=Stored aliases + Bag/MM/Bimap"]
    INT["Tier 2: frost-integer [E1-E5] - no_std + alloc, forbid(unsafe_code) - int-set (internal roaring) | succinct [E5] (0 ext deps)"]
    IV["Tier 2: frost-interval [E0-E5] - no_std + alloc, forbid(unsafe_code) - interval | lpm [E5] (0 req ext deps, opt ipnet/cidr)"]
    TRIE["Tier 2: frost-trie [E5] - no_std + alloc, forbid(unsafe_code) - Prefix profile, 0 ext deps, 0 domain"]
    MPHF["Tier 2: frost-mphf [E5-E6] - no_std + alloc, forbid(unsafe_code) - Mphf profile + FrozenStaticFunc, 0 ext deps"]
    FLT["Tier 2: frost-filter [E6] - no_std + alloc, forbid(unsafe_code) - BinaryFuse/Xor/BlockedBloom/Prefiltered, 0 ext deps"]
    CONC["Tier 2: frost-concurrent [E1-E4] - std, forbid(unsafe_code) - SnapshotStore (arc-swap-1) + 3 live backends, ZERO workspace engine deps"]
    ADAPT["Tier 2: frost-adapters [E1-E4] - no_std, forbid(unsafe_code) - 10 non-concurrent backends via safe Adapter/AdapterRef + Shrink + ext traits"]

    CORE["Tier 1: frost-core [E1] - no_std, zero-alloc default, forbid(unsafe_code) - Traits, ContiguousSlice, Retain/Shrink/ExactLen, 22 seals, Frozen, BimapEngine, SnapshotValue"]

    DOM["Tier 0: frost-domain [E1] - no_std, zero-alloc default, forbid(unsafe_code) - Domain, 8 seals, WordCodec, OrderedDomain, Interval, temporal"]
    BUF["Tier 0: frost-buf [E1] - no_std + alloc (~300 LOC) - SOLE crate with unsafe in src/ (buf.rs, Miri + forbid-unsafe Kani)"]
    TS["Dev-only: frost-test-support - publish = false, forbid(unsafe_code), 0 Frost deps"]

    FACADE --> CORE
    FACADE -. "domain | alloc | temporal | ..." .-> DOM
    FACADE -. "alloc" .-> STORED
    FACADE -. "int-set | succinct" .-> INT
    FACADE -. "interval | lpm" .-> IV
    FACADE -. "prefix [E5]" .-> TRIE
    FACADE -. "mphf [E5]" .-> MPHF
    FACADE -. "filter [E6]" .-> FLT
    FACADE -. "std" .-> CONC
    FACADE -. "10 backend features" .-> ADAPT

    STORED --> CORE
    STORED --> DOM
    STORED --> BUF

    INT --> CORE
    INT --> DOM

    IV --> CORE
    IV --> DOM
    IV -. "int-set (bridge when all(interval, int-set))" .-> INT

    TRIE --> CORE
    MPHF --> CORE
    FLT --> CORE
    CONC --> CORE
    ADAPT --> CORE

    CORE -. "feature: domain" .-> DOM
```

**Structural properties (core topology `[verified]` in prototype lab; production workspace migration `[proposed]`):**
- **Tier 0 (`frost-domain`, `frost-buf`) -> Tier 1 (`frost-core`) -> Tier 2 (`8` parallel `#![forbid(unsafe_code)]` siblings, with only one optional inter-sibling edge `frost-interval -. int-set .-> frost-integer`) -> Tier 3 (`frost-collections`).**
- **Crate-granular `unsafe` confinement (`CR-BOUND-3`):** Extracting `buf.rs` (`232` LOC `[verified]`) into Tier 0 leaf `frost-buf` (`~300` LOC) allows **11 of 12 library crates**, `frost-test-support`, `frost-buf/tests/` and `frost-buf/verification/kani/` (which depend on `frost-buf`'s public `InlineBuf` API rather than `#[path]`-including `buf.rs`), and every test, benchmark, example, fuzz, and comparison target to enforce `#![forbid(unsafe_code)]`. Existing Kani proofs split cleanly across crates: `InlineBuf` proofs move to `crates/frost-buf/verification/kani/`, `set_laws`/`ordered_set_algebra`/`sorted_validation` move to `crates/frost-stored/verification/kani/`, and `dense_padding` moves to `crates/frost-adapters/verification/kani/`. Bare `no_std`, `domain`, `int-set`, `succinct`, `interval`, `lpm`, `prefix`, `mphf`, and `filter` builds never include `frost-buf` or any `unsafe` block.
- **Optional `frost-core/domain` feature:** `domain = ["dep:frost-domain"]` on `frost-core` keeps `SetContains`/`BatchContains`/`Region`/`SnapshotValue` impls for `Interval<V>` and `Scoped<C, S>` orphan-legal in `frost-core` while ensuring `frost-trie`, `frost-mphf`, `frost-filter`, `frost-concurrent`, and `frost-adapters` pull zero `frost-domain`.

### 1.2 Complete `12 + 1` Package, Feature, Tier & `package.exclude` Matrix `[proposed]`

*Framework orphan-rule note:* Because Rust orphan rules (`E0117`) require optional framework traits (`serde-1`, `borsh-1`, `schemars-1`, `rayon-1`, `arbitrary-1`) to be implemented where each concrete type is defined, each library crate declares optional compatibility-line features for those frameworks (`arbitrary-1` requires `std` matching workspace `Cargo.toml` default features). None are required dependencies; default/`no_std`/`alloc`/`std` builds of `frost-core`, `frost-stored`, `frost-trie`, `frost-mphf`, `frost-filter`, `frost-integer/succinct`, and `frost-interval/lpm` pull zero external crates.

| # | Package (`crates/<name>`) | Phase & Default Tier | Features Owned & Forwarded | `unsafe` Policy | Normal Dependencies (Caret Versions) | `package.exclude` & Owned Harnesses |
|---|---|---|---|---|---|---|
| 1 | `frost-domain` | `E1` / Tier 0 `core` (`#![no_std]`, zero `alloc`) | `alloc = ["serde?/alloc"]` (**never `jiff?/alloc`** — preserves `thumbv6m`), `std = ["alloc", "serde?/std", "borsh?/std", "schemars?/std"]`, `jiff-0_2 = ["dep:jiff"]`, `time-0_3 = ["dep:time"]` (`chrono-0_4` excluded per `RUSTSEC-2026-0543`), `serde-1 = ["dep:serde"]`, `borsh-1 = ["alloc", "dep:borsh"]`, `schemars-1 = ["alloc", "dep:schemars"]`, `arbitrary-1 = ["std", "dep:arbitrary"]` (**no `rayon-1`**) | `#![forbid(unsafe_code)]` | Optional only: `jiff = "0.2.43"`, `time = "0.3.38"`, `serde`, `borsh`, `schemars`, `arbitrary` | `["verification/**"]`; domain, Allen, and split temporal tests; `verification/kani/` |
| 2 | `frost-buf` | `E1` / Tier 0 `no_std + alloc` (~300 LOC) | Fixed-tier: `alloc = []` | `#![deny(unsafe_code)]`; **SOLE crate permitting `#[allow(unsafe_code)]`** in `src/` with `SAFETY` comments (`tests/` & `verification/kani/` `#![forbid(unsafe_code)]`) | **0 workspace deps, 0 external deps** | `["verification/**"]`; `verification/kani/` (`InlineBuf` proofs), Miri `inline_safety` |
| 3 | `frost-core` | `E1` / Tier 1 `core` (`#![no_std]`, zero `alloc`) | `alloc = ["frost-domain?/alloc", "serde?/alloc"]`, `std = ["alloc", "frost-domain?/std", "serde?/std", "borsh?/std", "schemars?/std"]`, `domain = ["dep:frost-domain"]`, 5 optional framework lines (`-> frost-domain?/<f>` except `rayon-1`; `arbitrary-1 = ["std", ...]`). **0 third-party collection backends.** | **`#![forbid(unsafe_code)]`** | Optional `frost-domain`; optional framework crates only (`serde`, `borsh`, `schemars`, `rayon`, `arbitrary`) | `["verification/**"]`; `verification/verus/`, `tests/formal_models/`; owns traits, `ContiguousSlice`, `Retain`/`Shrink`/`ExactLen<N>`/`SealExt`, `22` workspace-convention seals, `Frozen<B>`, `BimapEngine<LS, RS>`, stdlib backends, & `#[cfg(feature = "domain")]` `Interval`/`Scoped` impls |
| 4 | `frost-stored` | `E1`–`E2` / Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`. `std = ["frost-core/std", "frost-domain/std"]`, 5 optional framework lines (`-> frost-core/<f>`, `frost-domain/<f>` except `rayon-1`) | `#![forbid(unsafe_code)]` | `frost-core` (`alloc, domain`), `frost-domain` (`alloc`), `frost-buf` | `["verification/**"]`; owns `Stored`/`Hashed`/`Adaptive*`/`Inline` markers + **`Compact`/`Sorted`/`CompactExt::compact()`** (local RFC 2451 impls for all 14 stdlib/`Frozen<stdlib>` types) + `P = Stored` aliases (incl. `FrozenBimap`), `Bag`/`Multimap`/`SetMultimap`/`Bimap`, `verification/kani/` (`set_laws`) |
| 5 | `frost-integer` | `E1`–`E5` / Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`. Granular: **`int-set = ["dep:roaring"]`** (unified `CR-FEAT-4` feature name for the `Encoded` profile), **`succinct = []`** (`E5`, **0 external deps**, **0 `roaring`**). `std = ["frost-core/std", "frost-domain/std", "roaring?/std"]`, 5 optional framework lines | `#![forbid(unsafe_code)]` | `frost-core` (`alloc, domain`), `frost-domain` (`alloc`), optional `roaring` (`default-features = false`, enabled ONLY by `int-set`) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, benches `integer_{sets,maps,bags,multimaps,bimaps,output}` & `exotic_elias_fano` |
| 6 | `frost-interval` | `E0`–`E5` / Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`. Granular: **`interval = []`**, **`lpm = []`** (`E5`, 0 req ext deps; `lpm` + `interval` unlocks `compile_to_interval_map()`/`set()`). Bridge: **`int-set = ["dep:frost-integer", "frost-integer/int-set"]`** (does **NOT** imply `interval`; bridge gated on `#[cfg(all(feature = "interval", feature = "int-set"))]`). Opt off-by-default interop (`T55`): `ipnet-2 = ["lpm", "dep:ipnet"]` (`TryFrom`), `cidr-0_3 = ["lpm", "dep:cidr", "cidr/no_unsafe"]` (`From`). `std = ["frost-core/std", "frost-domain/std", "frost-integer?/std"]`; 5 framework lines `-> frost-core/<f>, frost-domain/<f> (except rayon-1), frost-integer?/<f>` | `#![forbid(unsafe_code)]` | `frost-core` (`alloc, domain`), `frost-domain` (`alloc`), optional `frost-integer`, optional off-by-default `ipnet`/`cidr` | `["verification/**", "fuzz/**"]` (closes `B1`); retains saved `cc` proptest seeds; `fuzz/`, `verification/kani/`, benches `interval_indexes` & `exotic_lpm` |
| 7 | `frost-trie` | `E5` *(additive)* / Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`. `std = ["frost-core/std"]`, 5 optional framework lines (`-> frost-core/<f>`) | `#![forbid(unsafe_code)]` | `frost-core` (`alloc`) **ONLY** (0 `frost-domain`, 0 external deps) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, bench `exotic_prefix` |
| 8 | `frost-mphf` | `E5`–`E6` *(additive)* / Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`. `std = ["frost-core/std"]`, 5 optional framework lines (`-> frost-core/<f>`) | `#![forbid(unsafe_code)]` | `frost-core` (`alloc`) **ONLY** (0 `frost-domain`, 0 external deps); hosts exact `Mphf` (`E5`) & keyless `FrozenStaticFunc` (`E6`) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, bench `exotic_mphf` |
| 9 | `frost-filter` | `E6` *(additive)* / Tier 2 `no_std + alloc` | Fixed-tier: `alloc = []`. `std = ["frost-core/std"]`, 5 optional framework lines (`-> frost-core/<f>`) | `#![forbid(unsafe_code)]` | `frost-core` (`alloc`) **ONLY** (0 `frost-domain`, 0 external deps) | `["verification/**", "fuzz/**"]`; `fuzz/`, `verification/kani/`, bench `exotic_filters` |
| 10 | `frost-concurrent` | `E1`–`E4` / Tier 2 `std` | Fixed-tier: `alloc = []`, `std = []`. `arc-swap-1 = ["dep:arc-swap"]` (gates `SnapshotStore`), plus the `3` live concurrent backends: `dashmap-6 = ["dep:dashmap"]`, `scc-3 = ["dep:scc"]`, `crossbeam-skiplist-0_1 = ["dep:crossbeam-skiplist"]` (legacy `int-set` removed in `T12`) | `#![forbid(unsafe_code)]` | `frost-core` (`std`) as sole workspace normal dep + optional `arc-swap`/`dashmap`/`scc`/`crossbeam-skiplist`. **0 workspace engine/adapter deps.** | `["verification/**"]`; `verification/loom/`, bench `snapshots` |
| 11 | `frost-adapters` | `E1`–`E4` / Tier 2 `core` (`#![no_std]`) | `alloc = ["frost-core/alloc"]`, `std = ["alloc", "frost-core/std", "indexmap?/std", "roaring?/std"]`, **`10`** non-concurrent third-party backend lines (`core`-tier: `arrayvec-0_7`, `phf-0_14`; `alloc`-tier: `hashbrown-0_17`, `indexmap-2`, `smallvec-1`, `fixedbitset-0_5`, `slotmap-1`; `std`-tier: `imbl-7`, `roaring-0_12`, `fst-0_4`), 5 optional framework lines | `#![forbid(unsafe_code)]` | `frost-core` + optional non-concurrent third-party backend crates | `["verification/**"]`; `FreezeWith<Shrink>` in-place shrinking; `verification/kani/` (`dense_padding`), adapter contract & bitmap benches |
| 12 | `frost-collections` *(lib `frost`, sole public facade)* | `E0`–`E6` / Tier 3 `core` (`default = ["std"]`) | `domain = ["dep:frost-domain", "frost-core/domain"]`; `alloc = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-stored", "frost-adapters?/alloc"]` (re-exports `Stored`, `Compact`/`Sorted`/`CompactExt`, & `P = Stored` aliases); `std = ["alloc", "frost-domain/std", "frost-core/std", "frost-stored/std", "frost-integer?/std", "frost-interval?/std", "frost-trie?/std", "frost-mphf?/std", "frost-filter?/std", "frost-adapters?/std", "dep:frost-concurrent"]`; `int-set = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-integer", "frost-integer/int-set", "frost-interval?/int-set"]`; `succinct = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-integer", "frost-integer/succinct"]`; `interval = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-interval", "frost-interval/interval"]`; `lpm = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-interval", "frost-interval/lpm"]`; `ipnet-2 = ["lpm", "frost-interval/ipnet-2"]`; `cidr-0_3 = ["lpm", "frost-interval/cidr-0_3"]`; `prefix = ["frost-core/alloc", "dep:frost-trie"]`; `mphf = ["frost-core/alloc", "dep:frost-mphf"]`; `filter = ["frost-core/alloc", "dep:frost-filter"]`; decoupled temporal (`jiff-0_2`/`time-0_3` -> `domain` + `frost-domain/<f>` only; `chrono-0_4` excluded per `RUSTSEC-2026-0543`); `10` backend lines (`core`: `arrayvec-0_7`/`phf-0_14` -> `dep:frost-adapters, frost-adapters/<f>`; `alloc`: `hashbrown-0_17`/`indexmap-2`/`smallvec-1`/`fixedbitset-0_5`/`slotmap-1` -> `alloc, dep:frost-adapters, frost-adapters/<f>`; `std`: `imbl-7`/`roaring-0_12`/`fst-0_4` -> `std, dep:frost-adapters, frost-adapters/<f>`); live concurrent (`dashmap-6`/`scc-3`/`crossbeam-skiplist-0_1` -> `std` + `frost-concurrent/<f>` ONLY, zero weak `frost-adapters?` edge; `arc-swap-1` -> `std` + `frost-concurrent/arc-swap-1`); 5 framework lines (`serde-1`/`borsh-1`/`schemars-1` -> `alloc, frost-core/<f>, ...`; `rayon-1` -> `std, frost-core/rayon-1, ...` omitting `frost-domain?/rayon-1`; `arbitrary-1` -> `std, frost-core/arbitrary-1, ...`, weak to optional crates); aggregates `concurrent`, `advanced`, `frameworks` (exotic features stay opt-in, never in `advanced`) | `#![forbid(unsafe_code)]` | `frost-core` (unconditional); optional `frost-domain`, `frost-stored`, `frost-integer`, `frost-interval`, `frost-trie`, `frost-mphf`, `frost-filter`, `frost-concurrent`, `frost-adapters` | `["verification/**"]`; all `examples/*` (incl. `examples/interval.rs`, closes `B2`), `tests/zero_alloc_queries.rs`, `tests/footprint_bounds.rs`, `verification/{int-key-downstream,domain-downstream,exotic-downstream}` |
| 13 | `frost-test-support` | Dev-only (`publish = false`) | — | `#![forbid(unsafe_code)]` | **0 Frost deps** (`CR-BOUND-1`) | `["verification/**"]`; plain-data workload factories & trackers |

### 1.3 Strict `cargo tree` Isolation & Bare-Metal Targets

Checked by roster-aware `make feature-isolation` (`cargo tree -e normal,no-proc-macro --prefix none -f '{p} [{f}]' --locked`). Provenance distinguishes the `7` facade/crate profiles + roaring control actually executed in the prototype lab (`[verified]` in [evidence/tests/f1a-topology-probes.md](../evidence/tests/f1a-topology-probes.md)) from production-only profiles not yet executed in the lab (`[proposed]`):

| Profile (`cargo tree -e normal,no-proc-macro --prefix none -f '{p} [{f}]'`) | Provenance | Resolved Workspace Crates | Explicitly Absent Crates / Features (`0` occurrences) |
|---|---|---|---|
| `frost-collections --no-default-features` *(bare)* | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core` | **`frost-buf`** (`unsafe`), `frost-stored`, `frost-domain`, `frost-concurrent`, `frost-adapters`, `std`, `alloc` |
| `frost-collections --no-default-features --features domain` *(or temporal)* | `[verified]` *(domain)* / `[proposed]` *(temporal)* | `frost-collections`, `frost-core`, `frost-domain` | **`frost-buf`**, `frost-stored`, `frost-interval`, `std`, `alloc` |
| `frost-collections --no-default-features --features filter` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-filter` | **`frost-domain`**, **`frost-buf`**, `roaring`, `std` |
| `frost-collections --no-default-features --features prefix` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-trie` | **`frost-domain`**, **`frost-buf`**, `roaring`, `std` |
| `frost-collections --no-default-features --features mphf` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-mphf` | **`frost-domain`**, **`frost-buf`**, `roaring`, `std` |
| `frost-collections --no-default-features --features succinct` | `[verified]` *(lab)* / `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-integer` | **`roaring`**, **`frost-buf`**, `frost-stored`, `std` |
| `frost-collections --no-default-features --features lpm` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-interval [lpm]` | `frost-integer`, `frost-interval/interval`, `roaring`, **`frost-buf`**, `ipnet`, `cidr`, `std` |
| `frost-collections --no-default-features --features int-set` | `[proposed]` *(lab ran `roaring` control)* | `frost-collections`, `frost-core`, `frost-domain`, `frost-integer` (+ private `roaring` `[]`) | **`frost-buf`**, `frost-adapters`, public `frost::backend::roaring`, `std` |
| `frost-collections --no-default-features --features interval` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-interval [interval]` | **`frost-buf`**, `frost-stored`, `frost-integer`, `roaring`, `std` |
| `frost-collections --no-default-features --features "lpm,int-set"` | `[proposed]` | `frost-collections`, `frost-core`, `frost-domain`, `frost-integer [int-set]`, `frost-interval [lpm,int-set]` | **`frost-interval/interval`**, **`frost-buf`**, `frost-stored`, `ipnet`, `cidr`, `std` |
| `frost-collections --no-default-features --features alloc` | `[proposed]` *(lab `no_std` check only)* | `frost-collections`, `frost-core`, `frost-domain`, `frost-stored`, `frost-buf` | `frost-concurrent`, `frost-adapters`, `roaring`, `std` |
| `cargo tree -p frost-concurrent -e normal` *(bare & with `arc-swap-1`/live backends)* | `[verified]` *(bare lab)* / `[proposed]` *(enabled)* | `frost-concurrent`, `frost-core` (+ permitted external backend crates when features enabled) | **All 7 workspace engine/adapter crates** (`frost-stored`, `frost-integer`, `frost-interval`, `frost-trie`, `frost-mphf`, `frost-filter`, `frost-adapters`), `frost-domain`, `frost-buf` |

Bare-metal embedded builds (`make embedded` `[spike-required]`) verify both `thumbv7em-none-eabihf` (`Arc`, `Send + Sync`) and `thumbv6m-none-eabi` (`Rc` via private `Shared`, no `target_has_atomic = "ptr"`, `!Send + !Sync`) across bare `no_std`, `domain`, `alloc`, `int-set`, `succinct`, `interval`, `lpm`, `lpm,int-set`, `prefix`, `mphf`, `filter`, each temporal feature (`jiff-0_2`, `time-0_3`; `chrono-0_4` excluded per `RUSTSEC-2026-0543`) alone, and combined bridge profiles. On `thumbv6m-none-eabi`, `jiff 0.2.46` pulls `portable-atomic` unconditionally, so `make embedded` builds `--features jiff-0_2` on `thumbv6m-none-eabi` with `RUSTFLAGS="--cfg portable_atomic_unsafe_assume_single_core"` (firmware crates may instead enable `portable-atomic`'s `critical-section` feature), leaving `thumbv7em-none-eabihf` and all non-`jiff` profiles built without extra `RUSTFLAGS`.

### 1.4 Safe `#[repr(transparent)]` `frost-adapters` (`#![forbid(unsafe_code)]`, `10` Non-Concurrent Backends)

Because `frost-adapters` defines neither `frost-core`'s capability traits nor the `10` non-concurrent third-party collection types (`13` total third-party backend crates across the workspace when counting the `3` live concurrent backends owned exclusively by `frost-concurrent`), direct foreign trait impls hit `E0117`, and inherent `impl Frozen<Adapter<B>>` blocks or foreign `Deref`/`AsRef` impls on `Frozen<Adapter<B>>` would fail `E0116`/`E0117`. `frost-adapters` resolves every coherence constraint with zero `unsafe` (`[proposed]`; transparent wrapper layout `[verified]` in [evidence/tests/f1a-topology-probes.md](../evidence/tests/f1a-topology-probes.md)):

```rust
// crates/frost-core/src/frozen.rs (safe Eligible-gated __private helpers + ContiguousSlice):
pub trait ContiguousSlice {
    type Item;
    fn as_slice(&self) -> &[Self::Item];
}
impl<B: Eligible + ContiguousSlice> core::ops::Deref for Frozen<B> {
    type Target = [B::Item];
    fn deref(&self) -> &[B::Item] { self.backend().as_slice() }
}
impl<B: Eligible + ContiguousSlice> AsRef<[B::Item]> for Frozen<B> {
    fn as_ref(&self) -> &[B::Item] { self.backend().as_slice() }
}
// In frost_core::__private (hidden from frost facade via explicit non-glob re-exports):
pub fn frozen_new<B: Eligible>(backend: B) -> Frozen<B> { Frozen::new_unchecked(backend) }
pub fn frozen_backend<B: Eligible>(frozen: &Frozen<B>) -> &B { frozen.backend() }

// crates/frost-adapters/src/lib.rs (#![forbid(unsafe_code)]):
#[repr(transparent)]
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Adapter<T>(T);

#[repr(transparent)]
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdapterRef<'a, T: ?Sized>(&'a T);

impl<T: ?Sized> Copy for AdapterRef<'_, T> {}
impl<T: ?Sized> Clone for AdapterRef<'_, T> {
    #[inline] fn clone(&self) -> Self { *self }
}
impl<'a, T: ?Sized> AdapterRef<'a, T> {
    #[inline] pub const fn new(inner: &'a T) -> Self { Self(inner) }
}
```

- **Zero `unsafe` casts & zero size overhead:** `size_of::<Adapter<T>>() == size_of::<T>()` and `size_of::<AdapterRef<'_, T>>() == size_of::<&T>()`. Callers holding `&hashbrown::HashMap<K, V>` pass `Adapter::borrow(&map)` or `AdapterRef::new(&val)` (manual `?Sized` `Copy + Clone`, zero `T: Clone`/`Copy` bounds) to `&impl LookupRef<Q>` / `&impl SetContains<Q>` / `&dyn LookupRef<Q>` with zero copies, zero allocations, and `#![forbid(unsafe_code)]`.
- **Coherent frozen extension traits (`0` `E0116`) & slice `Deref` (`0` `E0117`):**
  - Instead of forbidden inherent `impl Frozen<Adapter<B>>` blocks, `frost-adapters` exposes crate-local extension traits re-exported through `frost::adapters::*`: **`FstFrozenExt`** (`stream()`), **`RoaringSetOps`** (`union`, `intersection`, `difference`, `symmetric_difference`, `*_len`, `is_subset`, `is_superset`, `is_disjoint`), **`FixedBitSetOps`** (padding-safe set ops, `universe_len`, `ones`), and **`SlotMapFrozenExt`** (`get`, `contains_key`, `iter`), calling `frost_core::__private::{frozen_new, frozen_backend}` safely.
  - `Adapter<SmallVec<A>>` and `Adapter<ArrayVec<T, N>>` implement `frost_core::read::ContiguousSlice`, automatically unlocking `Deref<Target = [T]>` and `AsRef<[T]>` on `Frozen<SmallVecAdapter<A>>` and `Frozen<ArrayVecAdapter<T, N>>` via `frost-core`'s blanket impl (`0` `E0117`).
- **Transparent freezing, `Compact`/`Sorted`/`Shrink` RFC 2451 split & automatic `SnapshotValue`:**
  - `frost-core::plan` retains `Retain`, `ExactLen<N>`, `SealExt::seal()`, and defines **`Shrink`** (in-place capacity shrinking), while **`Compact`, `Sorted`, and `CompactExt::compact()` live in `frost-stored`** (`frost::prelude` re-exports `SealExt` unconditionally and `CompactExt` under `alloc`). Placing `Compact` and `Sorted` in `frost-stored` makes all 14 stdlib/`Frozen<stdlib>` `FreezeWith<Compact>` (13) and `BinaryHeap: FreezeWith<Sorted>` (1) impls producing `frost-stored` targets (`FrozenVec`, `FrozenOrdered*`, `FrozenHash*`) 100% RFC 2451 legal via local trait parameter (`0` `E0117`).
  - `Adapter<B>` implements `frost_core::Eligible` (for the `10` audited non-concurrent backends ONLY), `FreezeWith<Retain>` -> `Frozen<Adapter<B>>`, and **`FreezeWith<Shrink>`** (shrinking in place via `shrink_to_fit()` returning `Frozen<Adapter<B>>` for `hashbrown`, `indexmap`, and `smallvec`, keeping `frost-adapters` decoupled from `frost-stored`; `ArrayVec`/`ArrayString` implement `FreezeWith<Retain>` only; callers wanting `FrozenVec<T>` construct via `FrozenVec::from_iter`). Blanket `impl<B: Eligible> SnapshotValue for Frozen<B>` in `frost-core` makes `Frozen<Adapter<B>>` publishable in `SnapshotStore` with zero coupling between `frost-adapters` and `frost-concurrent`, while `Adapter<MutableExternalMap<_>>` and live concurrent backends fail `Eligible`/`SnapshotValue` with `E0277`.
- **`10` non-concurrent backend aliases (`frost::adapters::*`):** `HashbrownMap`/`Set` (`hashbrown-0_17`), `IndexMapAdapter`/`SetAdapter` (`indexmap-2`), `FstMap`/`Set` (`fst-0_4`, `LookupValue<Q, Value = u64>` + `FstFrozenExt::stream()`), `PhfMap`/`OrderedMap`/`Set`/`OrderedSet` (`phf-0_14`, `IndexedEntries` + `IndexOf`), `RoaringBitmapAdapter`/`TreemapAdapter` (`roaring-0_12`, `RoaringSetOps` + `u64` `Cardinality`), `FixedBitSetAdapter` (`fixedbitset-0_5`, `FixedBitSetOps` + `FixedBitSetValues`), `SlotMapAdapter`/`DenseSlotMapAdapter`/`SecondaryMapAdapter` (`slotmap-1`, `ValueRef` + `SlotMapFrozenExt` without fake `LookupRef`; matching live `slotmap.rs`), `SmallVecAdapter` (`smallvec-1`), `ArrayVecAdapter`/`ArrayStringAdapter` (`arrayvec-0_7`), and `ImblMap`/`Set`/`OrdMap`/`OrdSet`/`Vector` (`imbl-7`).
- **Stdlib types stay direct:** `[T; N]`, `Vec`, `Box<[T]>`, `VecDeque`, `LinkedList`, `BinaryHeap`, `BTreeMap`, `BTreeSet`, `HashMap`, and `HashSet` keep direct zero-wrapper trait, `ContiguousSlice`, `Eligible`, and `FreezeWith<Retain>`/`ExactLen<N>` impls in `frost-core`, while their `FreezeWith<Compact>`/`FreezeWith<Sorted>` impls targeting `frost-stored` types live legally in `frost-stored`.

### 1.5 Zero-Engine-Dep `frost-concurrent`: `SnapshotValue` in `frost-core`, `arc-swap-1` & Local `LiveMapTypes`

- **Decoupled `SnapshotValue` admission & `arc-swap-1` gating:** `frost-core` owns sealed `SnapshotValue` and `SnapshotBimapSide` (with blanket `impl<LS: SnapshotBimapSide, RS: SnapshotBimapSide> SnapshotValue for BimapEngine<LS, RS>` and `impl<B: Eligible> SnapshotValue for Frozen<B>`). Every Tier 2 crate implements `SnapshotValue`/`SnapshotBimapSide` locally for its own frozen types. Consequently, `frost-concurrent` has **`frost-core` as its sole workspace normal dependency** (`0` engine/adapter crate deps; optional external backends `arc-swap-1`, `dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1` only; legacy `frost-concurrent/int-set` deleted in `T12` with snapshot integration tests hosted in `frost-collections`). **`SnapshotStore` remains gated on `arc-swap-1`** (preserving `CR-DEP-1`: no alternate representation when `arc-swap-1` is off). `SnapshotValue` guarantees **structural immutability** of the collection container (not deep immutability of interior-mutable element payloads like `AtomicBool`). Facade-only downstream forgery, mutable collections, `RawIntervalMap<V, T>`, live concurrent collections, and wrapped mutables (`ProductRegion`/`ProductSet`/`Scoped`/`Prefiltered`) all fail `E0277`.
- **Local `LiveMapTypes` / `LiveElementType` coherence fix (`E0117` prevention):** `frost-concurrent` owns the `3` live concurrent backends (`dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1`) and defines local `LiveMapTypes { type Key; type Value; }` and `LiveElementType { type Item; }` supertraits for `ConcurrentLookup<Q>` and `ConcurrentSetLookup<Q>`. Direct impls on bare `dashmap::DashMap`/`DashSet`, `scc::HashMap`/`HashIndex`, and `crossbeam_skiplist::SkipMap`/`SkipSet` remain 100% orphan-legal inside `frost-concurrent` (`[verified]` in [evidence/tests/f1a-topology-probes.md](../evidence/tests/f1a-topology-probes.md)).
- **Atomic CAS & reader retention:** `SnapshotStore::publish_if_current` compares allocation identity (`Arc::ptr_eq`, rejecting distinct allocations with equal logical values) and returns **`Err((input, observed))`** (`Result<Arc<F>, (F, Arc<F>)>`, matching live `SnapshotStore::publish_if_current` in `crates/frost-collections-concurrent/src/snapshot.rs` at commit `f707a7b` `[verified]`) without requiring `Clone` on failure; `update` retries its closure unboundedly on contention until committed and returns the displaced snapshot; retained reader guards and inner-`Arc` projections (`keys_set()`, `support()`, `left_set()`, `right_set()`) remain valid across updates and store drop. Verified with real `arc_swap` tests and `make loom`.

---

← [Design Overview](../design.md) | Next: [Chapter 2: Profile & Bimap Algebra](02-profiles-and-bimap-algebra.md) →
