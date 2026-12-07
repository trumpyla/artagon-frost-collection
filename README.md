# Frost

Frost gives Rust applications dependable collection semantics as their storage
and execution needs change: mutable and frozen collection families, frozen set
algebra, typed integer sets, adaptive storage, and snapshot publication, with
explicit rules for representatives, traversal, ownership, and cost.

This repository is a Cargo workspace. The library is the package
`frost-collections`, imported as `frost`. Its
[README](crates/frost-collections/README.md) is the crate documentation:
start there for what Frost is, the contracts it keeps, the feature catalog,
and code examples.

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
| `frost-integer` | [`crates/frost-integer`](crates/frost-integer/README.md) | Internal Tier 2 `#![no_std]` + `alloc` `#![forbid(unsafe_code)]`. Typed integer-set profile (`int-set`), blanket `IntKey`, policies, private storage |
| `frost-concurrent` | [`crates/frost-concurrent`](crates/frost-concurrent/README.md) | Internal Tier 2 `std` `#![forbid(unsafe_code)]`. Live guarded access and snapshot publication (`frost-core` sole workspace normal dep) |
| `frost-interval` | [`crates/frost-interval`](crates/frost-interval/README.md) | Internal Tier 2 `#![no_std]` + `alloc` `#![forbid(unsafe_code)]`. Interval sets and maps over `frost-domain`. Re-exported as `frost::interval` (feature `interval`) |
| `frost-test-support` | [`crates/frost-test-support`](crates/frost-test-support/README.md) | Internal, dev-dependency only (`#![forbid(unsafe_code)]`, zero Frost deps). Workload factories and benchmark timing helpers |

The workspace follows the superseding `Layout F1a` ADR
([decisions](docs/design/decisions.md); historical `frost-wlt` split record in
[crate split plan](docs/design/crate-split-plan.md)). Each package owns its
tests, benchmarks, and isolated verification harnesses: Kani harnesses under
`crates/frost-{buf,domain,stored,adapters}/verification/kani`, Verus under
`crates/frost-core/verification/verus`, fuzz under `crates/frost-integer/fuzz`,
Loom under `crates/frost-concurrent/verification/loom`, and downstream
coherence harnesses (`domain-downstream`, `int-key-downstream`) under
`crates/frost-collections/verification/` ([CRATES.md](CRATES.md) CR-LAYOUT-6).
Root `verification/` holds repository tooling (`verification/catalog`) and
historical evidence. Depend on `frost-collections` only: the other packages are
internal.

## Working in the repository

| Read | For |
| --- | --- |
| [Documentation index](docs/README.md) | Design, contracts, verification, research |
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
```

For a focused run, `make test-group-list TEST_TAG=hash TEST_KIND=property`
lists matching case IDs. Replace `test-group-list` with `test-group` to
execute them. The [build and test workflow](docs/design/proposals/build-and-test-workflow.md)
also covers opt-in compiler caching, CPU profiling, and measured comparisons.

## License

MIT OR Apache-2.0. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).
