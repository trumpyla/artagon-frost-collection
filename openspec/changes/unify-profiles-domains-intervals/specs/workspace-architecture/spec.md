## Purpose

Define crate-granular unsafe confinement in `frost-buf`, safe transparent third-party adapters, packaged file lists, simplified feature forwarding, normal-graph isolation, and bare-metal target compatibility across core (`E0`–`E4`) and additive exotic (`E5`–`E6`) packages.

## ADDED Requirements

### Requirement: Core crate-granular unsafe confinement in frost-buf
Eight of nine `E0`–`E4` library packages (`frost-domain`, `frost-core`, `frost-stored`, `frost-integer`, `frost-interval`, `frost-concurrent`, `frost-adapters`, `frost-collections`), `frost-test-support`, `frost-buf` tests/Kani, and all tests, benches, examples, and fuzz packages SHALL enforce `#![forbid(unsafe_code)]`; `unsafe` MUST stay solely in `crates/frost-buf/src/`.

#### Scenario: Core workspace lints and bare no_std graph exclude unsafe outside frost-buf
- GIVEN all nine `E0`–`E4` library packages, `frost-test-support`, `frost-buf/verification/kani`, examples, and fuzz crates plus `cargo tree -p frost-collections --no-default-features -e normal`
- WHEN checked with `make check`, `make tools-check`, and `make feature-isolation`
- THEN only `crates/frost-buf/src/` contains `unsafe` and bare `no_std` builds exclude `frost-buf` completely

### Requirement: Safe transparent third-party adapters without unsafe casts
`frost-adapters` SHALL adapt its ten non-concurrent third-party crates via `#![forbid(unsafe_code)]` `#[repr(transparent)]` `Adapter<T>` and `Copy + Clone` `AdapterRef<'a, T: ?Sized>` with `size_of::<Adapter<T>>() == size_of::<T>()`, using extension traits and `ContiguousSlice` for frozen ops/`Deref` (`0` `E0116`/`E0117`), `SnapshotValue` via `Frozen<Adapter<T>>`, and `E0277` on live concurrent types.

#### Scenario: Transparent adapters wrap foreign collections safely and freeze into snapshots
- GIVEN owned and borrowed third-party collections wrapped via `Adapter::new`, `Adapter::borrow`, and `AdapterRef::new` in `frost-adapters` (including `SmallVec`/`ArrayVec` slice `Deref`, `Fst`/`Roaring`/`FixedBitSet` extension ops)
- WHEN queried, sealed via `FreezeWith<Retain>` or `FreezeWith<Shrink>` (with `Compact`/`Sorted` owned in `frost-stored` for stdlib conversions), and published to `SnapshotStore`
- THEN layout sizes match inner types, extension traits and `Deref<[T]>` compile with zero `unsafe` and zero `E0117`, and live concurrent types fail `Eligible` with `E0277`

### Requirement: Packaged file lists, regression seeds, and executable facade examples
Every package's parsed `cargo package --list` SHALL include required test regression files and exclude `verification/**` and `fuzz/**` prefixes, AND the packaged `frost-interval` `tests/tree.proptest-regressions` file SHALL contain both required saved `cc` seed records. `crates/frost-collections/examples/interval.rs` SHALL compile and pass its exact named test under `--no-default-features --features interval`.

#### Scenario: Parsed package lists enforce seed records, fuzz/verification exclusion, and example execution
- GIVEN `make package`, negative fixtures deleting each saved `cc` seed record in turn (while preserving the filename), injecting a missing seed file, and injecting a leaked `fuzz/` file, plus `cargo test -p frost-collections --no-default-features --features interval --example interval -- interval_readme_scenario --exact`
- WHEN executed
- THEN production packages retain both parsed `cc` seed records with zero `verification/**` or `fuzz/**` paths, every negative fixture fails, and exactly 1 example test passes

### Requirement: Core E0-E4 feature forwarding, graph isolation, and bare-metal targets
`frost-collections` SHALL forward core features per `CR-FEAT-4` (`jiff-0_2`, `time-0_3`; `chrono-0_4` excluded per `RUSTSEC-2026-0543`). Bare `no_std` and `domain`/temporal builds MUST pull zero `frost-buf`, `int-set` alone MUST reject public `roaring`, temporal features MUST NOT enable `alloc`/`std`, and Cortex-M builds SHALL pass (`jiff-0_2` on `thumbv6m-none-eabi` via `portable-atomic` single-core/critical-section config).

#### Scenario: Core isolated graphs, roaring visibility controls, and Cortex-M builds pass
- GIVEN `cargo tree --color never -e normal,no-proc-macro --prefix none -f '{p} [{f}]'`, downstream `int-set`-only vs `roaring-0_12` compile fixtures, and `make embedded`
- WHEN executed across `""`, `domain`, `alloc`, `int-set`, `interval`, `int-set,interval`, `jiff-0_2` (with `--cfg portable_atomic_unsafe_assume_single_core` on `thumbv6m-none-eabi` only), and `time-0_3`
- THEN every core isolation invariant holds even under `CARGO_TERM_COLOR=always`, `int-set`-only rejects public `roaring`, `chrono` is absent, and both Cortex-M targets compile

### Requirement: Additive E5-E6 exotic package unsafe confinement, isolation, and interop
Additive `E5`–`E6` packages (`frost-trie`, `frost-mphf`, `frost-filter`) SHALL enforce `#![forbid(unsafe_code)]` and depend solely on `frost-core`. `succinct` MUST pull zero `roaring`, `filter`/`prefix`/`mphf` MUST pull zero `frost-domain`/`frost-buf`, `lpm` MUST pull zero `ipnet`/`cidr`/`frost-integer`, `lpm,int-set` MUST NOT enable `frost-interval/interval`, and all exotic `no_std + alloc` profiles SHALL build on Cortex-M.

#### Scenario: Exotic E5-E6 normal-graph isolation and bare-metal targets pass
- GIVEN `cargo tree -e normal,no-proc-macro --prefix none -f '{p} [{f}]'` and `make embedded` across `succinct`, `lpm`, `lpm,int-set`, `lpm,ipnet-2`, `lpm,cidr-0_3`, `prefix`, `mphf`, and `filter`
- WHEN executed alongside `make check`
- THEN `frost-trie`, `frost-mphf`, and `frost-filter` forbid `unsafe` and depend only on `frost-core`, `lpm,int-set` omits `frost-interval/interval`, every exotic exclusion holds, and both Cortex-M targets compile
