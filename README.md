# Frost

Frost is a Rust library for mutable and frozen collections with explicit
rules for traversal, ownership, and cost. It provides set algebra, adaptive
maps, bags, multimaps, bimaps, typed integer collections, interval indexes,
atomic publication of whole snapshots, prefix and routing indexes, keyless
static functions, and frozen membership filters.

This repository is a Cargo workspace. The library is the package
`frost-collections`, imported as `frost`. Its
[README](crates/frost-collections/README.md) is the crate documentation:
start there for what Frost is, the contracts it keeps, the feature catalog,
and code examples.

Start with the [prelude](crates/frost-collections/README.md#modules-and-prelude)
for common traits and types. Use `frost::profile` to choose an engine and
`frost::bimap` for bidirectional maps. Use `frost::domain` and `frost::region`
for values and regions, `frost::integer` for encoded collections,
`frost::interval` for disjoint runs and overlapping indexes, and
`frost::concurrent` for live access and publication. Stored collection
parallel iterators live at `frost::adapters::rayon` with `rayon-1`.

Use `frost::prefix`, `frost::succinct`, `frost::mphf`, and `frost::lpm` for
specialized frozen indexes. `frost::mphf::FrozenStaticFunc` evaluates build
keys without storing them. `frost::filter` provides approximate membership
and `Prefiltered` for exact reads backed by a checked filter.

Run [profiles.rs](crates/frost-collections/examples/profiles.rs) to see engine
selection and snapshot publication. Run
[interval.rs](crates/frost-collections/examples/interval.rs) for interval
construction, algebra, and lookup.
The `filters.rs` example shows false-positive verification against an exact
store through `Prefiltered`.

```sh
cargo run -p frost-collections --example profiles --features std,int-set,interval,arc-swap-1
cargo run -p frost-collections --no-default-features --features interval --example interval
```

**Target:** Rust 1.99.1, edition 2024, pinned by `rust-toolchain.toml`.
Nothing is published to a registry.

## Packages

| Package | Directory | Role |
| --- | --- | --- |
| `frost-collections` | [`crates/frost-collections`](crates/frost-collections/README.md) | The library and the only supported entry point: explicit re-exports of the packages below, feature forwarding, crate documentation, cross-crate tests/benches, examples |
| `frost-domain` | [`crates/frost-domain`](crates/frost-domain/README.md) | Internal Tier 0 `#![no_std]` zero-`alloc` `#![forbid(unsafe_code)]` leaf. Unified value domains, order-preserving `WordCodec`, canonical cuts, intervals, Allen algebra, and temporal domains (re-exported as `frost::domain` under feature `domain`) |
| `frost-buf` | [`crates/frost-buf`](crates/frost-buf/README.md) | Internal Tier 0 `#![no_std]` + `alloc` leaf. Sole workspace crate permitted to contain `unsafe` (`src/buf.rs`) |
| `frost-core` | [`crates/frost-core`](crates/frost-core/README.md) | Internal Tier 1 `#![no_std]` zero-`alloc` `#![forbid(unsafe_code)]`. Capability traits, freeze plans (`Retain`, `Shrink`, `ExactLen`), `Frozen<B>`, workspace seals, stdlib backends, formal models |
| `frost-stored` | [`crates/frost-stored`](crates/frost-stored/README.md) | Internal Tier 2 `#![no_std]` + `alloc` `#![forbid(unsafe_code)]`. Mutable/frozen collection families, adaptive profiles, `Compact`/`Sorted` |
| `frost-adapters` | [`crates/frost-adapters`](crates/frost-adapters/README.md) | Internal Tier 2 `#![no_std]` zero-`alloc` `#![forbid(unsafe_code)]`. Safe `#[repr(transparent)]` `Adapter<T>`/`AdapterRef<'a, T: ?Sized>` wrappers for the ten non-concurrent third-party backends |
| `frost-integer` | [`crates/frost-integer`](crates/frost-integer/README.md) | Internal Tier 2. Typed integer sets, ranked frozen maps, bags, multimaps, and bimap sides (`int-set`) |
| `frost-concurrent` | [`crates/frost-concurrent`](crates/frost-concurrent/README.md) | Internal Tier 2. Live guarded access and pointer-identity snapshot publication (`arc-swap-1`) |
| `frost-interval` | [`crates/frost-interval`](crates/frost-interval/README.md) | Internal Tier 2. Disjoint sets and maps, overlapping interval trees, interval-backed regions, and an integer bridge |
| `frost-trie` | [`crates/frost-trie`](crates/frost-trie/README.md) | Internal Tier 2. Frozen prefix sets, maps, and bimap sides (`prefix`) |
| `frost-mphf` | [`crates/frost-mphf`](crates/frost-mphf/README.md) | Internal Tier 2. Exact minimal perfect hash collections and keyless static functions (`mphf`) |
| `frost-filter` | [`crates/frost-filter`](crates/frost-filter/README.md) | Internal Tier 2. Frozen approximate membership and verified prefilters (`filter`) |
| `frost-test-support` | [`crates/frost-test-support`](crates/frost-test-support/README.md) | Internal, dev-dependency only (`#![forbid(unsafe_code)]`, zero Frost deps). Workload factories and benchmark timing helpers |

The workspace follows the superseding `Layout F1a` ADR
([decisions](docs/design/decisions.md); historical `frost-wlt` split record in
[crate split plan](docs/design/crate-split-plan.md)). Each package owns its
tests, benchmarks, and isolated verification harnesses.
[CRATES.md](CRATES.md) lists the Kani, Verus, fuzz, Loom, and downstream
harnesses. Root `verification/` holds repository tooling and historical
evidence. Depend on `frost-collections` only. The other packages are internal.

## Working in the repository

| Read | For |
| --- | --- |
| [Documentation index](docs/README.md) | Design, contracts, verification, research |
| [Benchmarks](docs/benchmarks.md) | Live Frost vs `std::collections`, SOTA, and Criterion pilot measurements |
| [CRATES.md](CRATES.md) | Package layout, dependency, feature, test and benchmark rules |
| [AGENTS.md](AGENTS.md) and [implementation contracts](docs/maintainers/implementation-contracts.md) | Rules for every change |
| [TOOLS.md](TOOLS.md) | Search and verification tools |
| [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) | Contributions and reports |
| [CHANGELOG.md](CHANGELOG.md) | Changes |

The root `Makefile` is the only build and verification entry point:

```sh
make help     # list targets; runs nothing
make check    # formatting, links, Clippy, rustdoc, tests, examples, catalog
make verify   # check plus profiles, isolated features, integer lanes, examples, package test
make bench            # run native workspace benchmarks (supports BENCH_PKG, BENCH, BENCH_FILTER, BENCH_TAGS, BENCH_SCALING=1)
make bench-list       # verify bench inventories & tag sidecars and list all 5,815 workspace cases
make bench-quick      # run the 7-target non-publishable benchmark smoke roster
make bench-viz        # generate deterministic offline SVG charts (docs/benchmark-assets/) and HTML dashboard
make bench-criterion  # run the isolated Criterion 0.5.1 vs native paired pilot
make bench-footprint  # run binding footprint checks in debug and release
make bench-sota       # run paired comparisons against standard-library controls
make zero-alloc       # run debug + release zero-alloc query and stats_alloc accounting checks
make perf-ab          # run paired wall-clock calibration
make bench-callgrind  # capture Callgrind data when Valgrind is installed
make deny             # audit licenses, crate bans, and sources offline via deny.toml
```

The performance optimization wave (`frost-9fn`) adds structured benchmark
tagging (`BENCH_TAGS`, `bench-tags.json`), opt-in multi-size scaling sweeps,
pure-stdlib offline SVG/HTML benchmark visualization (`make bench-viz`),
paired quiet-host `BAAB` and shared-lock tooling, deterministic `stats_alloc`
build/freeze/thaw, removal, and algebra accounting suites
(`allocation_accounting`, `exotic_alloc_accounting`) with checked-in roster
verification, and pure-safe hot-path and allocation optimizations across
`frost-stored`, `frost-interval`, `frost-mphf`, `frost-filter`,
`frost-integer`, and `frost-adapters` — with paired `BAAB` headline gains,
reverted hypotheses, and remaining regressions/trade-offs documented honestly
in [docs/benchmarks.md](docs/benchmarks.md).
Wave W1 established the zero-dependency parameterized contract conformance
harness, 100% curated catalog (`0` scaffolds across `53` contracts),
13-package public API obligation inventories (`137` obligations total / `131`
public-library obligations, `0` uncovered), and baseline benchmark suites.
[CRATES.md](CRATES.md) records the canonical counts and verification scope.

For a focused run, `make test-group-list TEST_TAG=hash TEST_KIND=property`
lists matching case IDs. Replace `test-group-list` with `test-group` to
execute them. The [build and test workflow](docs/design/proposals/build-and-test-workflow.md)
also covers opt-in compiler caching, CPU profiling, and measured comparisons.

## License

MIT OR Apache-2.0. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).
