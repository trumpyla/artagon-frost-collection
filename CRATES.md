# Crate layout and verification standard

This file is the canonical standard for how a Frost crate is laid out, what
each directory may contain, which dependencies may reach which build, and what
evidence a public API needs. It applies now to every package under `crates/`.

The [implementation contracts](docs/maintainers/implementation-contracts.md)
(reached through the [AGENTS.md](AGENTS.md) entry point) and
[CONTRIBUTING.md](CONTRIBUTING.md) state the semantic contracts and the normal
workflow. The
[testing standard](docs/maintainers/testing.md) defines gate tiers and
obligation categories in detail; [verification scope](docs/verification.md)
states what each tool proves; the [crate split plan](docs/design/crate-split-plan.md)
records the executed package graph, decisions, and open follow-ups. When this file and
another document disagree on layout, dependency placement, coverage accounting,
or test metadata, this file wins; fix the other document in the same change.

## Current state and target

| Scope | State | Where it is decided |
| --- | --- | --- |
| A Cargo workspace with twelve library packages under `crates/`. The facade is `frost-collections`, imported as `frost`. Tier 0 has `frost-domain` and `frost-buf`. Tier 1 has `frost-core`. Tier 2 has `frost-stored`, `frost-adapters`, `frost-integer`, `frost-concurrent`, `frost-interval`, `frost-trie`, `frost-mphf`, and `frost-filter`. `frost-test-support` is dev-only. | **`Layout F1a` (12 + 1).** Phases E0–E4 span the initial nine libraries. Phase E5 added `frost-trie` (`Prefix` compressed radix trie) and `frost-mphf` (`Mphf` exact minimal perfect hash). Phase E6 task `T61` activates `frost-filter` under `ADR-0020`. | [Cargo.toml](Cargo.toml), [decisions](docs/design/decisions.md), [ADR-0020](docs/design/adr/0020-exotic-frozen-structures-activation.md) |
| Granular Phase E5 features `frost-integer/succinct` and `frost-interval/lpm` | **Implemented in Phase E5 (`T51`, `T53`, `T55`).** `frost-integer/succinct` (`EliasFano` and `FrozenRankSelectBitSet`) and `frost-interval/lpm` (`BitPrefix`, `FrozenLpmMap`, `FrozenLpmSet`, plus optional `ipnet-2` and `cidr-0_3`) are additive. | [ADR-0020](docs/design/adr/0020-exotic-frozen-structures-activation.md) |
| This standard, the verification catalog, workload factories, coverage and mutation policy, fuzz harness, and issue/PR templates | **Implemented** by standards tasks `frost-wou.1`–`.5` | Beads epic `frost-wou` |
| Automated dependency-isolation guard | **Implemented** by `make dep-isolation` | `frost-wou.10` |
| Full API obligation curation, contract harness, Wave W1 coverage baseline (`97.669%`/`97.370%`/`98.333%` on `aarch64-apple-darwin`), branch/profile/mutation harnesses, normal & Criterion benchmarks, and backend license/ban/source plus advisory gates | **Implemented in Wave W1** (`1,298/1,298` curated catalog cases, `0` scaffolds; `137` API obligations across all 13 packages / `131` public-library obligations with `0` uncovered; offline `make deny` checking `licenses bans sources`, explicit `make deny-advisories` for RustSec advisories, `make coverage-profiles`, `make bench`, `make bench-criterion`). RustSec `make deny-advisories` (requires network or pre-provisioned DB with `DENY_OFFLINE=1`), nightly branch, Linux CI coverage, live mutation shards, `W1-EXT` backend-comparison harness, and live `samply` captures remain pending CI dispatch or follow-up. | `frost-wou.6`–`.9`, `frost-wou.11`–`.13`, `frost-d1s`, `frost-q5l`, [ADR-0033](docs/design/adr/0033-high-performance-external-crate-backends.md), [ADR-0034](docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md) |
| Wave W2 algebra views, bag-multimaps, computed sets, persistent integer sets, fused integer expressions, `M2` `align_with` rename, and `ADR-0033` stored backends (`rapidhash-4`, `foldhash-0_2`, `rpds-1`) | **Implemented in Wave W2 (`frost-6am`):** `frost::{policy, algebra, set, seq, map, computed, persistent}`, `frost::integer::IntSetExpr`, `FrozenOrderedBagMultimap`/`FrozenHashBagMultimap`, `FrozenIntervalMap::align_with` (`M2` rename from `merge_with`), and opt-in `rapidhash-4`, `foldhash-0_2`, `rpds-1` (`hashbrown 0.17.2`) adapters with `deny.toml` feature bans. Catalog reaches `1,426/1,426` curated cases (`0` scaffolds, `67` contracts); `155` API obligations (`149` public-library obligations, `0` uncovered); `29` benchmark targets / `6,253` cases (`437` Wave W2 curated cases across `7` new targets). | `frost-6am.1`–`.7`, [ADR-0022](docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), [ADR-0023](docs/design/adr/0023-integer-expression-arena-and-private-leaf-protocol.md), [ADR-0024](docs/design/adr/0024-persistent-int-set-admission.md), [ADR-0025](docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md), [ADR-0026](docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md), [ADR-0027](docs/design/adr/0027-stored-map-algebra-and-interval-align-with-rename.md), [ADR-0033](docs/design/adr/0033-high-performance-external-crate-backends.md) |
| Initial five-package split (`frost-collections-core`, `-integer`, `-concurrent`, `-test-support` behind `frost-collections`) and adaptive package decision (`frost-adp`) | **Superseded by `Layout F1a`** (originally implemented 2026-11-14 under `frost-wlt.8`–`.14`; replaced by uniform `frost-*` packages in Phase `E1`). **`frost-adp` closed as `KEEP`**: adaptive engines remain in `frost-stored` (`12 + 1` packages unchanged). | Historical record: [crate split plan](docs/design/crate-split-plan.md); current ADRs: [decisions](docs/design/decisions.md), [ADR-0021](docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md) |

`frost-wlt` used these rules and closed on 2026-11-14
([decision](docs/design/decisions.md#crate-split-execution-2026-11-13)). Do
not add or split a package, or create a placeholder for one, without a recorded
design decision. Where a rule below names `src/`, `tests/`, `benches/` or
`crates/frost-collections/examples/`, it means that directory of a package.

Rules carry stable IDs (`CR-<AREA>-<n>`) so reviews, issues, and catalog records
can cite them. Do not renumber a rule; retire it and add a new ID.

## 1. Standard crate-local layout

Every library package uses the same tree and is self-contained (CR-LAYOUT-9).
Directories that a package does not need are omitted, never created empty.

```text
<package>/
  Cargo.toml          manifest; features, targets, lints, package include/exclude
  README.md           package purpose, contracts, and links (every package has its own)
  CHANGELOG.md        changes to this package (internal packages have their own; root CHANGELOG.md serves the facade and repo history)
  docs/               design and contract documents for this package's types
  src/                production code; private unit tests in #[cfg(test)] modules
  tests/              integration and contract tests; one file per contract area
    <area>.rs           one Cargo test target
    <area>/main.rs      a multi-file test target; its modules live beside it
    formal_models/      finite formal models of this package's laws (CR-LAYOUT-10)
    support/mod.rs      helpers private to this package's tests; never a target
  benches/            harness = false benchmark targets
    support/mod.rs      helpers private to this package's benches; shared ones are in the support package
  examples/           executable examples; each declares test = true
  fuzz/               isolated cargo-fuzz package (see CR-LAYOUT-6)
  verification/       isolated verification packages and package-owned metadata
    loom/               Loom model package, own manifest and lockfile
    kani/               Kani harness package, own manifest and lockfile
    verus/              spec-level Verus proofs of this package's laws; not a Cargo package
    <downstream>/       downstream-consumer checks, for example int-key-downstream
    metadata/           catalog and benchmark-inventory records for this package
```

Repository-level files stay at the root: `Makefile`, `rust-toolchain.toml`,
`Cargo.lock`, the workspace manifest, licenses, policy files, `.config/` tool
configuration, repository-wide documents under `docs/` (philosophy,
architecture, decisions, maintainer guides, the research corpus), historical
evidence under `verification/archive/`, active validation records under
`verification/`, and repository tooling such as the catalog
validator in `verification/catalog/`. The root
[verification/metadata/](verification/metadata/catalog.json) catalog records
repository tooling only. The root `docs/` holds repository-wide documents;
each package has its own `README.md`, and internal packages have their own
`CHANGELOG.md` and `docs/`. The root `CHANGELOG.md` serves the facade,
repository-wide changes, and everything from before the packages existed.

- **CR-LAYOUT-1.** `src/` contains code that ships. Test helpers, factories,
  oracles, and benchmark drivers live in
  `crates/frost-test-support/src/`, package-local `tests/support/`
  or `benches/support/`, or an isolated package, never in `src/` behind `pub`,
  `#[doc(hidden)]`, or a feature.
- **CR-LAYOUT-2.** Private invariants are tested in `#[cfg(test)] mod tests`
  next to the code. Public behavior is tested from `tests/` through the public
  API, so a test can fail only on an observable contract.
- **CR-LAYOUT-3.** Each file directly under `tests/` is a separate test crate.
  Name it after a contract area, not after a review round. A multi-file target
  uses `tests/<area>/main.rs` or a root file with `#[path]` modules, as
  `crates/frost-concurrent/tests/concurrent.rs` does; modules in a subdirectory do not become targets.
- **CR-LAYOUT-4.** Every example is an executable scenario with assertions,
  `test = true`, and `required-features` when it needs any. Cargo skips a target
  whose required features are disabled, so a skipped example is never counted
  as passing.
- **CR-LAYOUT-5.** Benchmarks use `harness = false`, declare
  `required-features`, share measurement code through the `bench` module of
  the support package (CR-BOUND-1), and support listing with
  `FROST_BENCH_LIST=1`. They follow
  [benchmark guidance](docs/maintainers/benchmarks.md).
- **CR-LAYOUT-6.** Fuzz, Loom, Kani, catalog, and downstream-consumer harnesses
  are separate packages with their own `Cargo.toml`, `[workspace]` table and
  committed lockfile, and each lives with the package whose code it exercises:
  the `frost-domain` Kani package under `crates/frost-domain/verification/kani`,
  the `InlineBuf` Kani package under `crates/frost-buf/verification/kani`,
  the stored-family Kani package under `crates/frost-stored/verification/kani`,
  the dense-padding Kani package under `crates/frost-adapters/verification/kani`,
  the integer/succinct Kani package under `crates/frost-integer/verification/kani`,
  the interval/LPM Kani package under `crates/frost-interval/verification/kani`,
  the prefix-trie Kani package under `crates/frost-trie/verification/kani`,
  the MPHF Kani package under `crates/frost-mphf/verification/kani`,
  the filter Kani package under `crates/frost-filter/verification/kani`,
  the Verus proofs under `crates/frost-core/verification/verus`, fuzz packages
  for [integer sets](crates/frost-integer/fuzz/README.md),
  [interval collections](crates/frost-interval/fuzz/README.md), prefix tries
  (`crates/frost-trie/fuzz`), minimal perfect hashes
  (`crates/frost-mphf/fuzz`), and filters (`crates/frost-filter/fuzz`), and Loom
  under `crates/frost-concurrent/verification/loom`. The facade owns
  `domain-downstream`, `int-key-downstream`, `profile-downstream`, and
  `exotic-downstream` under `crates/frost-collections/verification/`. Repository
  tooling owns the catalog tool (`verification/catalog`), the isolated SOTA
  comparison runner (`verification/sota-comparisons`), and the isolated
  Criterion pilot (`verification/criterion-pilot`). Each harness has one
  canonical location.
- **CR-LAYOUT-7.** A verification harness that must execute private production
  code includes the exact production file (`#[path]` or `include!`) instead of
  copying the algorithm or widening its visibility. The publication model test
  and the Loom package include `crates/frost-concurrent/src/concurrent/publication.rs` of the
  concurrent package. The `frost-buf` Kani package exercises `InlineBuf`
  directly through `frost-buf`'s public API under `#![forbid(unsafe_code)]`.
  Included files stay self-contained so the harness and the library compile
  the same text.
- **CR-LAYOUT-8.** Historical logs, raw samples, and supplied inputs are
  evidence. They are never moved into a library package during a workspace
  reorganization, and their file bytes remain verbatim. Historical dated
  `verification/` runs may be consolidated verbatim (`git` `R100` renames)
  under `verification/archive/` (indexed in
  [verification/archive/README.md](verification/archive/README.md)), while
  active tooling, policies, and current validation records remain at root
  `verification/`
  ([ADR-0016](docs/design/adr/0016-verification-archive-and-doc-guardrails.md)).
- **CR-LAYOUT-9.** A package is self-contained. Everything that belongs to it
  lives under its directory: code, tests, benchmarks, examples, fuzz targets,
  Loom, Kani, and downstream harnesses, formal models, catalog and inventory
  records, README, changelog, and the design documents for its contracts.
  These refer only to files under the package, workspace-root files, and the
  packages it depends on. A test that needs several packages lives in the
  lowest package that depends on all of them. Examples are the exception: they
  document the supported entry point, so every example lives in the facade.
  Moving a package directory moves everything it owns. Repository-wide
  documents and historical evidence (CR-LAYOUT-8) are not package artifacts.
- **CR-LAYOUT-10.** A package owns the formal artifacts for its laws.
  Executable models are Rust test targets in `crates/frost-core/tests/formal_models/`, one module
  per design chapter, run by `make check`. Proof harnesses for those laws live
  in `<package>/verification/<tool>/` as isolated packages (CR-LAYOUT-6). Model
  reference definitions are never imported from production code. Where the
  package implements an operation, the same inputs also run through the real
  types. Each law check also runs on deliberately wrong definitions, which
  must fail. A model of a proposed operation lives in the package its design
  assigns as owner. Models state their finite domain and are not proofs.
  Formal artifacts are written in Rust or in a tool adopted in section 7, and
  run through the Make gates. Spec-level proofs of the same laws live in
  `<package>/verification/verus/` and are not linked to production code.

## 2. Responsibility boundaries

| Concern | Owner location | Must not |
| --- | --- | --- |
| Semantic contracts and their rustdoc | `src/` of the package that defines the type | Depend on test support or a verification package |
| Contract and differential tests | `tests/` of the defining package; cross-package contracts in the facade package | Mirror the implementation as its own oracle |
| Workload factories and oracles | `crates/frost-test-support/src/` (`publish = false` support package) or package-local `tests/support/` / `benches/support/` | Produce Frost types when a plain `Vec`/`BTreeSet` input suffices |
| Benchmark timing | `benches/` with common support | Validate answers inside the timed region |
| Model checking, proofs, fuzzing, catalog validation | Isolated packages | Become normal or dev-dependencies of the library |
| Test and benchmark metadata | `<package>/verification/metadata/` (section 6) | Live only in comments or test names |
| Formal models | `<package>/tests/formal_models/` (CR-LAYOUT-10) | Import production code into a reference definition, or run outside the Make gates |
| Package design documents | `<package>/docs/` | Duplicate a repository-wide decision instead of linking it |
| Compile-fail probe grading | [`scripts/check-compile-fail.sh`](scripts/check-compile-fail.sh) (`make compile-fail-check`) + `crates/frost-collections/verification/{domain,int-key}-downstream` | Rely on unchecked `compile_fail` doctests alone or bypass `build.rs` `forbid(unexpected_cfgs)` / `dep-info` inventory |
| Orchestration | Root `Makefile` | Hide failures, skip missing tools, or require Python |

- **CR-BOUND-1.** The shared support package, `frost-test-support`,
  is `publish = false`, is used only as a dev-dependency, has an empty
  `[dependencies]` table (enforced by `make feature-isolation`), and depends on
  no Frost package. It generates plain data (seeds, vectors, sorted keys,
  operation scripts), holds the dependency-free benchmark timing helpers, and
  provides the parameterized closure/macro contract conformance harness
  (`crates/frost-test-support/src/contracts/`). If it depended on a crate under
  test, that crate's unit tests could link two distinct copies of its types.
- **CR-BOUND-2.** The facade package (`frost-collections`) re-exports public
  items from `frost-domain`, `frost-core`, `frost-stored`, `frost-adapters`,
  `frost-integer`, `frost-concurrent`, `frost-interval`, `frost-trie`,
  `frost-mphf`, and `frost-filter` explicitly by name
  and forwards features; it holds no algorithms and never re-exports any
  `__private` or `sealed` module. Public paths under `frost::` are part of the
  API contract. Internal packages (`frost-stored`, `frost-integer`,
  `frost-concurrent`) mirror `frost-core` paths at their roots so package-local
  tests and doctests use the paths users write; those internal roots and
  `#[doc(hidden)]` items are not public API.
- **CR-BOUND-3.** Unsafe code stays in
  `crates/frost-buf/src/` (specifically `crates/frost-buf/src/buf.rs`), with
  its safety comments, Miri coverage, and `#![forbid(unsafe_code)]` Kani
  harness. The workspace denies `unsafe_code`; `crates/frost-buf/src/buf.rs`
  alone allows it, and every other crate (`frost-domain`, `frost-core`,
  `frost-stored`, `frost-adapters`, `frost-integer`, `frost-concurrent`,
  `frost-interval`, `frost-trie`, `frost-mphf`, `frost-filter`,
  `frost-collections`, `frost-test-support`, and all tests and verification
  harnesses) forbids it.
  A new unsafe location needs a written invariant and an ownership review first.

## 3. Dependency placement and leakage

- **CR-DEP-1.** `[dependencies]` contains only runtime dependencies. Each is
  optional and activated only by features declared in `Cargo.toml`. A public
  integration that exposes or implements a dependency's API uses a
  compatibility-line feature name (`serde-1`, `roaring-0_12`). A semantic
  profile may also use that dependency privately: `int-set` activates `roaring`
  directly for its private storage, needs only `alloc`, and exposes no `roaring`
  type, while `roaring-0_12` is the separate `std` native adapter. A granular
  profile feature can also activate no dependency: `frost-integer/succinct` is
  independent of `int-set` and never resolves `roaring`. Features that
  share a dependency share its one resolved version; enabling one must not
  change the other's types, bounds, or environment requirement. Features are
  additive and never change an existing type's representation, hasher, bounds,
  or freeze/thaw partner.
- **CR-DEP-2.** Test and benchmark libraries (`proptest`, format crates,
  default-feature backends) are `[dev-dependencies]`. Libraries that generate
  inputs or drive reference models inside a package's own test targets
  (`exhaust`, `itertools`, `proptest-state-machine`) are test libraries in this
  sense, because CR-LAYOUT-10 makes formal models test targets. Cargo does not propagate
  dev-dependencies to dependents ([Cargo: development dependencies][cargo-dev-deps]).
- **CR-DEP-3.** Proof, model-checker, fuzz, mutation, coverage, and catalog
  tools are never normal or dev-dependencies of a library package. They live in isolated
  packages or are external commands invoked by Make.
- **CR-DEP-4.** Host test builds unify dev-dependency features, which can hide
  a `std` requirement. Bare-metal library builds (`make embedded`) are the leak
  check for `core`/`alloc` profiles; a host `--no-default-features` test is not.
- **CR-DEP-5.** The packaged source must build and test on its own.
  `package.exclude` keeps verification and fuzz harnesses (`verification/**`,
  `fuzz/**`) and supplied evidence out of the packaged file set while retaining
  required test regression files (including `frost-interval`'s saved
  `tests/tree.proptest-regressions` `cc` seed records). Nothing is published,
  and `cargo package` cannot resolve unpublished path siblings, so
  `make package` checks each member's parsed `cargo package --list`, copies
  that file set into a fresh scratch workspace, and builds and tests it there
  with all features.
- **CR-DEP-6.** In the workspace root manifest, set `resolver = "3"` explicitly;
  the resolver is a workspace-wide setting ([Cargo resolver
  versions][cargo-resolver]). Isolated verification and fuzz packages are listed
  in `workspace.exclude` or carry their own `[workspace]` table, so they keep
  their own lockfiles. `cargo fuzz init` does not add that table by default.
- **CR-DEP-7.** Shared versions, lints, and package metadata use
  `[workspace.dependencies]`, `[workspace.lints]`, and `[workspace.package]`
  inheritance ([Cargo workspaces][cargo-workspaces]). A member must not loosen an
  inherited lint without a recorded reason.

`make dep-isolation` runs feature isolation, feature forwarding, and isolated
harness validation. The bare facade depends only on `frost-core`. The core-only
`domain` feature adds `frost-domain`. The `int-set` and `interval` features
each allocate internally without enabling facade `alloc` or pulling
`frost-stored` or `frost-buf`. Enabling both activates the one-way optional
`frost-interval` → `frost-integer` bridge. The base `frost-interval`
normal dependencies are `frost-core` and `frost-domain`. The sole workspace
normal dependency for `frost-concurrent` is `frost-core`. The normal graph
excludes isolated harnesses (including `frost-criterion-pilot` and
`criterion`) and hard-excluded crates such as `chrono` (`RUSTSEC-2026-0543`).
[ADR-0033](docs/design/adr/0033-high-performance-external-crate-backends.md)
adds root [deny.toml](deny.toml), `make deny`, and
[verification/backend-features.json](verification/backend-features.json) to
gate external backend licenses, advisories, and feature contracts.

[ADR-0020](docs/design/adr/0020-exotic-frozen-structures-activation.md) binds
the Phase E5 and E6 packages and features to the same isolation. `frost-core`
is the sole normal dependency of `frost-trie`, `frost-mphf`, and `frost-filter`.
These packages use `#![no_std]` with `alloc` and `#![forbid(unsafe_code)]`.
They have no external normal dependency or edge to `frost-domain`, `frost-buf`,
or another Tier 2 package. `frost-integer/succinct` adds nothing to
the normal graph of `frost-integer` (never pulling `roaring`): with `succinct`
alone that graph is `frost-core` and `frost-domain`. `frost-interval/lpm`
similarly adds no third-party crate (`frost-core` and `frost-domain` only);
optional `ipnet-2` activates `ipnet`, optional `cidr-0_3` activates `cidr` with
`cidr/no_unsafe`, and enabling both `lpm` and `int-set` activates the one-way
prefix-to-integer-set bridge without enabling general `interval`.

## 4. Feature and target matrix

Every public item states the profile that provides it. Every test either runs
or is compiled out in each profile; it never fails because a feature is absent.

| Profile or target | Make entry | What it checks |
| --- | --- | --- |
| `core` only (`--no-default-features`) | `make profiles` | Clippy, tests, rustdoc without `alloc` |
| `alloc` only | `make profiles` | Allocating families without `std` |
| default (`std`) | `make profiles`, `make check` | Standard hash families |
| Each optional feature alone | `make features` | Discovered from Cargo metadata; aggregates excluded |
| All features | `make check` | Clippy, rustdoc, tests, examples, catalog |
| Integer profile, debug/release, downstream codec | `make integers` | Codec laws from an external crate |
| `thumbv7em-none-eabihf`, `thumbv6m-none-eabi` | `make embedded` | `core`/`alloc` builds with and without pointer atomics |
| Miri, including `i686-unknown-linux-gnu` | `make miri` | Ownership and aliasing on executed paths |
| Extracted package | `make package` | Missing files, coupled verification dependencies |

- **CR-FEAT-1.** A new feature is added to `Cargo.toml` with its environment
  requirement. `make features` discovers it automatically; an aggregate feature
  is added to that recipe's exclusion list. An `alloc`-compatible feature is
  added to the embedded build list.
- **CR-FEAT-2.** A test file that needs features declares them with
  `#![cfg(feature = "...")]` or a `[[test]]` entry with `required-features`. Its
  catalog target record lists the required features, and the case records the
  structural `cfg` that the catalog discovers (section 6).
- **CR-FEAT-3.** The matrix covers each feature alone and all together, not the
  powerset. A claim about a specific combination needs that combination run.
- **CR-FEAT-4.** Feature forwarding follows two edge-checked rules enforced by
  `make feature-forwarding`, with an explicit fixed-tier marker exemption on
  both rules for registered empty tier markers (`alloc = []` on allocating
  fixed-tier crates, plus `std = []` on `std`-only concurrent crates):
  1. **Facade (`frost-collections`):** Declares every non-default, non-fixed
     feature of every internal library package under the same name, forwards it
     explicitly (`dep/f` on unconditional dependencies; `dep/f` or `dep?/f` on
     optional dependencies), and activates every optional workspace dependency.
  2. **Internal library packages:** Explicitly forward every non-default,
     non-fixed feature they declare to every direct workspace dependency that
     also declares that non-fixed feature (rejecting no-op forwards).

  `make profiles` and `make features` run once per library package, each in its
  own Cargo invocation, so one package's features never reach another's build.
  `make feature-isolation` audits resolved normal dependencies across 39
  profiles (26 facade checks and 13 internal package checks). The facade matrix
  covers core, `domain`, `alloc`, default, `int-set`, `persistent-int-set`,
  `succinct`, `interval`, `lpm`, `int-set,interval`, `int-set,lpm`,
  `lpm,ipnet-2`, `lpm,cidr-0_3`, `prefix`, `mphf`, `filter`, temporal and
  selected adapter features (including `rapidhash-4`, `foldhash-0_2`, and
  `rpds-1`), and all features. Internal library checks cover normal graphs
  separately, plus the `frost-test-support` empty `[dependencies]` and dev-only
  inbound-edge checks (`CR-BOUND-1`). The gate rejects unrequested `std` or
  `alloc`, unrequested adapters or engines, and forbidden crates (including
  `criterion` and `frost-criterion-pilot`).

## 5. Public API coverage

The unit of coverage is a **public API obligation**: one observable promise of
one public item, under the features and targets that provide it. Line and region
percentages show what code executed; they do not show that a promise was
checked.

### Obligation categories

A public item has an obligation in each category that applies to it. The
[testing standard](docs/maintainers/testing.md#2-public-api-semantic-obligations-beyond-percentages)
gives the detailed test requirements for each.

| Category | Required evidence |
| --- | --- |
| Contract mapping | Each obligation names its documented contract (rustdoc, design document, or implementation-contracts rule) and the tests that check it |
| Positive behavior | Results compared with an independent oracle: a standard-library collection, a finite model, or fixed expected values |
| Negative behavior | Rejection, error, and returned-input paths; strict constructors return the rejected item |
| Compile-fail | Forbidden mutation, capability, lifetime, and payload uses, as `compile_fail` doctests with error codes where stable (`make doctest-codes`) and structured JSON downstream probes graded by [`scripts/check-compile-fail.sh`](scripts/check-compile-fail.sh) (`make compile-fail-check`) |
| Representative identity | Keys whose equality ignores metadata, showing first key, last map value, and left representative |
| Ownership and panic | Non-`Clone` and non-`Default` elements, drop counts, panicking user callbacks, partial iteration, `size_hint`, fusion |
| Feature and target | The obligation is exercised in every profile where the item exists, plus the relevant embedded build |
| Concurrency | Native tests plus the stated model bound when the item publishes or shares versions |

- **CR-API-1.** A new or changed public item adds its obligations and at least
  one test per applicable category in the same change.
- **CR-API-2.** An obligation counts as covered only when a test that a person
  has reviewed (a `curated` catalog case) asserts it. Executing the code, or a
  structural catalog record, is not enough.
- **CR-API-3.** Each obligation has one status: `covered` (with case IDs),
  `partial` (what is missing), `uncovered`, `waived`, or `not-applicable` (with
  the reason). Reports give counts per status; they never fold `waived` or
  `not-applicable` into `covered`. The complete 13-package obligation inventory
  lives under
  [verification/crate-standards-validation/api-obligations/index.json](verification/crate-standards-validation/api-obligations/index.json):
  `155` obligations across all 13 packages (`148` `covered`, `6` `partial`,
  `0` `uncovered`, `0` `waived`, `1` `not-applicable` on dev-only
  `frost-test-support`; across the 12 public library packages alone: `149`
  obligations, `143` `covered`, `6` `partial`, `0` `uncovered`).
- **CR-API-4.** Exhaustive finite domains and differential oracles are
  preferred. Timing assertions and sleeps are not used in correctness tests.

### Measured baseline and targets

The historical standards-adoption observations at revision `6ab0918` (Rust
1.99.1, `aarch64-apple-darwin`, `cargo-llvm-cov` 0.9.1, all features, ignore
regex `(^|/)(tests|benches|examples|verification)/`) and the Stage E6-INT-3b
baseline at `278c8413` (`87.408%` lines, `88.041%` regions, `82.445%` functions)
are preserved in [standards evidence](verification/crate-standards-validation/README.md)
and [verification scope](docs/verification.md). The current frozen Wave W1
exact-ratchet [baseline](verification/crate-standards-validation/baseline-coverage.json)
was recorded by `make coverage-gate` at revision `98f50c19`
(`98f50c19f8437b49f0cf99c85bf179b953a0509b`, superseding initial Wave W1 pass
`a228a200`), Rust 1.99.1 (commit `58cf8f9c35b355199727627d07ae34a4e2846d67`),
`aarch64-apple-darwin`, `cargo-llvm-cov` 0.9.3, Homebrew LLVM 23.1.7, all
features, workspace test and example targets, and the live workspace exclusion
regex `(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`.
Benchmarks do not run and doctests are not instrumented.

The denominator covers instrumented code in `src/` files in the stated build
scope, **including inline `#[cfg(test)]` modules inside those files**.
It is file-scoped library-source coverage, not a test-free production-code
denominator. Code excluded by conditional compilation is not counted.

| Metric | Historical baseline (`6ab0918`) | Frozen Wave W1 baseline (`98f50c19`, `aarch64-apple-darwin`) | Target | Status |
| --- | --- | --- | --- | --- |
| Lines | 77.197% (7,089/9,183) | 97.669% (28,156/28,828) | ≥ 90% | Attained (`aarch64-apple-darwin`; Linux CI pending) |
| Regions | 77.772% (11,067/14,230) | 97.370% (44,203/45,397) | ≥ 90% | Attained (`aarch64-apple-darwin`; Linux CI pending) |
| Functions | 70.908% (1,343/1,894) | 98.333% (5,131/5,218) | ≥ 85% | Attained (`aarch64-apple-darwin`; Linux CI pending) |
| Generic instantiations | 63.171% (5,434/8,602) | 74.523% (43,701/58,641) | Report only | Not gated |
| Branch and MC/DC | Unmeasured (a zero denominator, not 0%) | Harness & positive-denominator guard implemented (`scripts/coverage-observe.sh`); nightly run pending CI dispatch | Set after first nightly measurement | Harness ready (`frost-wou.7`) |
| Isolated facade profiles (`10` profiles) | Unmeasured | 10/10 measured via `make coverage-profiles` (`core-only`, `alloc`, `int-set`, `succinct`, `interval`, `lpm`, `prefix`, `mphf`, `filter`, `concurrent`) | Report per scope | Attained locally (`frost-wou.7`); doctests/Linux CI pending |
| Public API obligations | Unmeasured | `137` total across `13` packages (`130` `covered`, `6` `partial`, `0` `uncovered`, `0` `waived`, `1` `not-applicable` on `frost-test-support`; `131` across the `12` public-library packages) | 100% dispositioned, zero `uncovered` | Attained (`frost-wou.6`) |
| Mutation survivors | Unmeasured; `cargo-mutants` not installed on the host | Five-shard harness and `frost-mutation-triage/v2` implemented (`scripts/mutation-baseline.sh`); CI dispatch pending | Every survivor triaged; tier scores in the [mutation policy](verification/mutation/README.md) | Harness ready (`frost-wou.8`) |

Wave W1 (`frost-wou.9`) raised all three matched-scope metrics on
`aarch64-apple-darwin` above the `≥ 90% / ≥ 90% / ≥ 85%` targets and froze the
clean baseline before Wave W2/W3 production changes; Linux CI, nightly branch,
and live mutation baseline measurements remain pending CI workflow dispatch.

- **CR-COV-1.** Report a percentage only with its scope: revision, compiler,
  target, features, tool version, instrumented paths, and exclusions. A number
  from one scope is never quoted for another; a macOS result does not establish
  the Linux CI value.
- **CR-COV-2.** `make coverage-gate` applies two separate checks and records
  which one ran in `scope-metadata.json` beside the JSON summary:
  - **Portable adoption floor**: `--fail-under-lines 77`,
    `--fail-under-functions 70`, `--fail-under-regions 77` (`COVERAGE_MIN_*`).
    The floor sits below the baseline and applies on every host. It is an
    adoption floor, not a non-regression check.
  - **Exact ratchet**: only when the effective target is
    `aarch64-apple-darwin`, `${RUSTC:-rustc} -vV` reports release 1.99.1, any
    `RUSTUP_TOOLCHAIN` is 1.99.1, `RUSTFLAGS` and `CARGO_ENCODED_RUSTFLAGS` are
    empty, the tool is `cargo-llvm-cov 0.9.3`, and `COVERAGE_IGNORE_REGEX`
    equals the live workspace regex
    `(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`
    (which adds `fuzz` and `frost-test-support` beyond the
    historical `6ab0918` baseline regex above). Wave W1 (`frost-wou.9`)
    re-recorded the workspace baseline on `aarch64-apple-darwin` at `98f50c19`
    (`97.669%` lines, `97.370%` regions, `98.333%` functions), superseding the
    Stage E6-INT-3b baseline (`278c8413`: `87.408%` lines, `88.041%` regions,
    `82.445%` functions). Then the gate also fails if any of the three
    percentages falls below the baseline JSON, and the mode is
    `scoped_exact_ratchet_enforced`.
  - **On any scope mismatch** the ratchet is not applied, the floor alone
    decides, and the mode is `portable_adoption_floor_only_cross_target`. A
    mismatched run is never reported as passing the ratchet.

  Raising the floor or replacing the baseline is a reviewed change that reports
  before and after values in the same scope.
- **CR-COV-3.** Do not write "high coverage" or "fully covered" for a metric
  that is below its target or unmeasured.

### No waiver laundering

- **CR-WAIVE-1.** A waiver names the obligation or file, the reason, an owner,
  a tracker issue, and a review date. Expired waivers count as `uncovered`.
- **CR-WAIVE-2.** Changing the coverage denominator (ignore patterns, excluded
  files, `cfg` exclusions, test filters) is a reviewed policy change, recorded in
  [coverage-policy.json](verification/coverage/coverage-policy.json). Report the
  metric before and after it.
- **CR-WAIVE-3.** Moving code into an excluded path, renaming a test to match an
  obligation, marking a record `curated` without review, or splitting a
  function to raise a ratio does not cover an obligation.
- **CR-WAIVE-4.** Quarantined, ignored, filtered, or skipped tests are reported
  separately and never count as passing.

## 6. Test and benchmark metadata

The isolated [catalog tool](verification/catalog/README.md) validates two
sidecar files. Neither adds a runtime or dev-dependency to the library.
`make catalog` runs the tool's own tests and `check`; `make catalog-inventory`
lists every benchmark target and compares the exact case names. Both run in
`make check`.

### Catalog: `frost-verification-catalog/1`

A catalog file holds `schema`, `contracts[]`, `targets[]`, `cases[]`, and
optionally `isolated[]`. There is one per base directory, at
`<base>/verification/metadata/catalog.json`:

- the [root catalog](verification/metadata/catalog.json) records repository
  tooling and the isolated packages under `verification/`;
- each workspace member may have its own, for example
  [the library's](crates/frost-collections/verification/metadata/catalog.json).

`targets[].path`, `cases[].file`, `cases[].target` and `isolated[]` are relative
to the file's base, so a package's records move with it. One `check` reads all
of them. Contract and case IDs share one namespace across files, and a case may
cite a contract defined in another file. `isolated[]` lists the manifests of
isolated packages whose targets the tool also discovers.

| Record | Fields |
| --- | --- |
| Contract | `id` (for example `C-ORDERED-SET-ALGEBRA`), `title`, `source` documents, `obligations[]` (public paths as traceability references, or `law:<ID>` for a law in `docs/design/algebra/catalog.json` that has no public item yet) |
| Target | `path`, Cargo `kind`, `features[]`; must include the target's Cargo `required-features` |
| Case | `id`, `target`, `file`, `selector`, `status`, `kind`, `tags[]`, `features`, `cfg`, `area`, `provenance`, `contracts[]`, `oracle`, `scenario`, `seed`, `cost`; benchmark cases add `timing` and `control` |

| Field | Implemented values and rule |
| --- | --- |
| `id` | Matches `[A-Z]+-[A-Z0-9_]+-[0-9]+` and is unique. Existing IDs use `T-<TARGET>-<NNN>` for tests and `B-<TARGET>-<NNN>` for benchmarks, assigned at registration |
| `selector` | `test:<qualified-name>`, `macro:<qualified-template-name>`, `fuzz:fuzz_target`, `target`, `bench`, `fn:<name>`, or `literal:<text>`; the last two name benchmark source text, not executable names |
| `status` | `curated` (semantics reviewed) or `unreviewed` (structural only) |
| `kind` | `differential`, `exhaustive`, `property`, `regression`, `model`, `ownership`, `contract`, `benchmark`, `example`, `unreviewed` |
| `tags` | Nonempty; each from the 42-tag controlled vocabulary in the [catalog README](verification/catalog/README.md#catalog-schema-frost-verification-catalog1): area terms (`ordered`, `hash`, `vec`, `adaptive`, `inline`, `buf`, `domain`, `integer`, `interval`, `profile`, `bitmap`, `roaring`, `concurrent`, `snapshot`, `adapters`, `backends`, `prefix`, `mphf`, `succinct`, `lpm`, `filter`, `static-func`), contract topics (`freeze-thaw`, `set-algebra`, `list-algebra`, `map-algebra`, `bag-algebra`, `multimap-algebra`, `bimap-algebra`, `allen`, `map-entry`, `iterator`, `ownership`, `zero-alloc`, `footprint`), machinery (`factory`, `catalog`, `native-control`), work kind (`integration`, `benchmark`, `root-contract`), and `unreviewed` |
| `features` | An explicit array of the package's features, or `"inherit"` to take the target record's features |
| `cfg` | The structural enclosing and item conditions the tool discovered, or `none`; must equal the discovered value |
| `area` | One of 14 areas: `family`, `adaptive`, `buf`, `domain`, `integer`, `interval`, `backends`, `adapters`, `concurrent`, `trie`, `mphf`, `filter`, `verification`, `support` |
| `provenance` | An existing path (first token), `review <note>`, or `discovery:scaffold`. The path names a file under the catalog's base if one exists there, and otherwise a file relative to the repository root. A contract's `source` paths resolve the same way |
| `contracts` | Known contract IDs; a curated case must name at least one |
| `oracle`, `scenario` | Nonempty; a curated case names a real oracle and scenario |
| `seed` | `none`, `fixed`, `proptest`, `factory`, `unreviewed` |
| `cost` | `fast`, `bounded`, `slow`, `timed`, `unreviewed` |
| `timing` | Benchmarks: `operation`, `destructive-with-setup`, `aggregate-readers` |
| `control` | Benchmarks: the native control, or `none` |

### Benchmark inventory: `frost-bench-inventory/1`

Each package that owns benchmark targets keeps its own
`<package>/verification/metadata/bench-inventory.json`, and root
[verification/metadata/bench-inventory.json](verification/metadata/bench-inventory.json)
records the isolated `frost-criterion-pilot` target:
([adapters](crates/frost-adapters/verification/metadata/bench-inventory.json):
1 target, 66 cases;
[stored](crates/frost-stored/verification/metadata/bench-inventory.json):
8 targets, 817 cases;
[facade](crates/frost-collections/verification/metadata/bench-inventory.json):
2 targets, 152 cases;
[integer](crates/frost-integer/verification/metadata/bench-inventory.json):
10 targets, 3,326 cases;
[interval](crates/frost-interval/verification/metadata/bench-inventory.json):
3 targets, 1,316 cases;
[concurrent](crates/frost-concurrent/verification/metadata/bench-inventory.json):
1 target, 16 cases;
[trie](crates/frost-trie/verification/metadata/bench-inventory.json):
1 target, 66 cases;
[mphf](crates/frost-mphf/verification/metadata/bench-inventory.json):
1 target, 241 cases;
[filter](crates/frost-filter/verification/metadata/bench-inventory.json):
1 target, 252 cases;
[root](verification/metadata/bench-inventory.json):
1 target, 1 case). Each file maps
its owner's benchmark targets to every exact case name that
`FROST_BENCH_LIST=1` prints. Each entry has `name`, `timing`, `status`, `tags`,
`features`, `scenario`, `control`, `area`, `provenance`, `seed`, `cost` (always
`timed`), and `contracts`. The enclosing target supplies target scope;
`"inherit"` refers to that target's catalog record. `control` names an
equivalent sibling case, `none` for a reviewed native control, or
`unreviewed: <reason>`. Factory case names carry the full canonical
specification and seed, so a name replays its input.

### Rules

- **CR-META-1.** Existing IDs are stable. They are not renamed in bulk, and a
  moved or renamed test keeps its ID. The target stem inside an ID records where
  the case was registered; it is not recomputed from the current path. A
  retired ID is never reused.
- **CR-META-2.** Every discovered test, proof, fuzz entry, and benchmark target
  needs a case record, and every benchmark name needs an inventory entry. Add
  missing records with `scaffold` or `inventory-scaffold`; both add
  `unreviewed` records only.
- **CR-META-3.** `check` and `inventory` fail on malformed JSON or field types,
  unknown fields or vocabulary terms, duplicate IDs or selectors, stale or
  missing selectors, unregistered targets or cases, unknown contracts, `cfg`
  that differs from discovery, and missing or extra benchmark names. A curated
  case without a contract, oracle, scenario, or reviewed kind and seed fails.
- **CR-META-4.** Structural discovery is not semantic review. The tool parses
  source with `syn` and Cargo metadata. It does not expand macros, enumerate
  doctests (including `compile_fail` examples), evaluate `cfg` for a profile, or
  run anything. A `macro:` record names a template, not an executed expansion.
  Positive sibling `#[test]` items in
  `crates/frost-collections/verification/{domain,int-key,profile,exotic}-downstream` are
  registered via `isolated[]` in
  [`crates/frost-collections/verification/metadata/catalog.json`](crates/frost-collections/verification/metadata/catalog.json),
  while negative compile-fail probes are inventoried and compiler-enforced by
  [`scripts/check-compile-fail.sh`](scripts/check-compile-fail.sh)
  ([ADR-0018](docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)).
- **CR-META-5.** Structural registration and semantic coverage are separate.
  The Wave W2 catalog reports 1,345 discovered test functions, 29 benchmark
  targets, and 1,426 catalog cases (1,426 curated, 0 scaffolded) across 22
  isolated harnesses. It tracks 67 contracts, with 0 contracts without a
  curated case. Public API obligations are inventoried across all 13 packages
  (`155` obligations total: `148` `covered`, `6` `partial`, `0` `uncovered`,
  `0` `waived`, `1` `not-applicable` on dev-only `frost-test-support`; `149`
  across the 12 public-library packages: `143` `covered`, `6` `partial`, `0`
  `uncovered`; see
  [api-obligations/index.json](verification/crate-standards-validation/api-obligations/index.json)).
  Historical baselines: Wave W1 had 1,224 discovered test functions, 22
  benchmark targets, 1,298 curated cases (0 scaffolds), and 53 contracts;
  Phase E6 had 1,048 discovered test functions, 19
  benchmark targets, 1,119 cases (442 curated, 677 scaffolded), and 29
  contracts across 21 isolated harnesses; Phase E5 had 951 declarations, 18
  benchmark targets, 998 cases (379 curated, 619 scaffolded), and 26 contracts;
  Phase E4 had 839 declarations, 14 benchmark targets, 874 cases (302 curated,
  572 scaffolded), and 20 contracts; Phase E3 had 803 declarations, 9 benchmark
  targets, 833 cases (217 curated, 616 scaffolded), and 20 contracts; Phase E2
  had 676 declarations, 703 cases (106 curated, 597 scaffolded), and 17
  contracts. Cases by owner appear below.

  | Owner | Cases | Curated | Scaffolded | Contracts |
  | --- | ---: | ---: | ---: | ---: |
  | `frost-adapters` | 86 | 86 | 0 | 4 |
  | `frost-buf` | 19 | 19 | 0 | 0 |
  | `frost-collections` | 126 | 126 | 0 | 3 |
  | `frost-concurrent` | 44 | 44 | 0 | 2 |
  | `frost-core` | 156 | 156 | 0 | 12 |
  | `frost-domain` | 48 | 48 | 0 | 4 |
  | `frost-filter` | 68 | 68 | 0 | 1 |
  | `frost-integer` | 269 | 269 | 0 | 6 |
  | `frost-interval` | 149 | 149 | 0 | 5 |
  | `frost-mphf` | 32 | 32 | 0 | 2 |
  | `frost-stored` | 338 | 338 | 0 | 20 |
  | `frost-test-support` | 30 | 30 | 0 | 3 |
  | `frost-trie` | 33 | 33 | 0 | 3 |
  | Root tooling | 28 | 28 | 0 | 2 |

  The Wave W1 harness roster spans 22 isolated Cargo harnesses (21 registered
  through E6 plus `frost-criterion-pilot` added in Wave W1): the catalog tool
  (`frost-catalog`), the isolated SOTA comparison runner
  (`frost-sota-comparisons`), the isolated Criterion pilot
  (`frost-criterion-pilot`), nine Kani harnesses (`frost-adapters-kani`,
  `frost-buf-kani`, `frost-domain-kani`, `frost-filter-kani`,
  `frost-integer-kani`, `frost-interval-kani`, `frost-mphf-kani`,
  `frost-stored-kani`, `frost-trie-kani`), one Loom model package
  (`frost-loom`), five fuzz workspaces (`frost-fuzz`, `frost-interval-fuzz`,
  `frost-trie-fuzz`, `frost-mphf-fuzz`, `frost-filter-fuzz`), and four facade
  consumers (`frost-domain-downstream`, `frost-exotic-downstream`,
  `frost-int-downstream`, `frost-profile-downstream`). The Verus specifications
  are outside this Cargo harness count. Twenty-nine benchmark targets register
  6,253 names across ten inventories (`frost-adapters` 1/66, `frost-stored`
  8/817, `frost-collections` 2/152, `frost-integer` 10/3,326, `frost-interval`
  3/1,316, `frost-concurrent` 1/16, `frost-trie` 1/66, `frost-mphf` 1/241,
  `frost-filter` 1/252, and root `verification/metadata/bench-inventory.json`
  1/1 for `frost-criterion-pilot`), of which 1,082 entries are `curated` (437
  Wave W2 additions across 7 new targets plus 645 Wave W1/E6 curated entries)
  and 5,171 legacy entries remain `unreviewed`. Normal hash-family fixtures use
  fixed-seed keys paired with a cloned per-pair `RandomState::new()` (`fixed`
  input seed, random per-pair hash state). Historical benchmark baselines:
  perf-wave had 22 targets / 5,816 names across nine inventories; Wave W1 had
  22 targets / 5,436 names; Phase E6 had 19 targets / 5,025 names across eight
  inventories; Phase E5 had 18 targets / 4,885 names across seven inventories;
  Phase E4 had 14 targets / 4,338 names across five inventories; Phase E3 had 9
  targets / 3,030 names across five inventories; Phase E2 had 7 targets / 922
  names across four inventories.
  Measured results appear in [docs/benchmarks.md](docs/benchmarks.md).
- **CR-META-6.** Benchmark records keep raw samples and slower observations,
  and identify the compiler, profile, target CPU, and source revision. Listing
  validates answers and names without timing; it supports no performance claim.
- **CR-META-7.** A new tag, kind, area, seed, or cost value is added to the
  catalog tool's vocabulary, its README, and this section in the same change.
  [ADR-0020](docs/design/adr/0020-exotic-frozen-structures-activation.md)
  schedules the exotic terms. Phase E5 task `T51` registered the tags `prefix`,
  `mphf`, `succinct`, and `lpm` (36 to 40 tags) and the areas `trie` and
  `mphf` (11 to 13 areas). Phase E6 task `T61` registered the tags `filter` and
  `static-func` (40 to 42 tags) and the area `filter` (13 to 14 areas).

## 7. Verification tools and proof boundaries

| Tool | Make entry | Claim it supports |
| --- | --- | --- |
| Standard tests, `proptest`, `proptest-state-machine`, `exhaust` and `itertools` domains | `make check`, `make test` | Behavior on executed and generated inputs; committed failing seeds |
| cargo-nextest with [nextest.toml](.config/nextest.toml) | `make nextest` | The same tests with explicit profiles and zero retries |
| Miri | `make miri` on the pinned diagnostic nightly | Undefined behavior on executed paths, not soundness for all callers |
| Loom | `make loom` | The production retry loop under the stated writer bound and store assumption |
| Kani | `make kani` | Bounded symbolic results with stated unwind limits, only when the verifier ran |
| Verus, pinned by `VERUS_VERSION` | `make verus` | A law holds for its reference definition over vstd types; says nothing about Frost code |
| Fuzzing ([integer harness](crates/frost-integer/fuzz/README.md), [interval harness](crates/frost-interval/fuzz/README.md), `crates/frost-trie/fuzz`, `crates/frost-mphf/fuzz`, `crates/frost-filter/fuzz`) | `make fuzz-check` replays all five seed/unit corpora on stable; `make fuzz-smoke` runs bounded libFuzzer for the selected `FUZZ_DIR`/`FUZZ_TARGET` on `FUZZ_TOOLCHAIN` | Oracle agreement on inputs reached in a recorded run |
| Source coverage ([policy](verification/coverage/README.md)) | `make coverage`, `make coverage-gate`, `make coverage-profiles`; `make coverage-branch` on nightly | Executed code in a stated scope (CR-COV-1, CR-COV-2) |
| Mutation testing ([policy](verification/mutation/README.md)) | `make mutants` with `.config/mutants.toml`, `scripts/mutation-baseline.sh` (five deterministic shards) | Survivors show unasserted behavior; a low survivor count is not proof |
| Dependency policy ([deny.toml](deny.toml), [ADR-0033](docs/design/adr/0033-high-performance-external-crate-backends.md)) | `make deny` | License, advisory, and ban compliance across workspace dependencies |
| Native benchmarks, SOTA comparisons, and Criterion pilot ([results](docs/benchmarks.md), [SOTA runner](verification/sota-comparisons/README.md)) | `make bench`, `make bench-list`, `make bench-quick`, `make bench-criterion`, `make bench-sota`, `make perf-ab`, `make bench-callgrind` | Exactness-checked native or isolated samples on the recorded host and input |
| Catalog | `make catalog`, `make catalog-inventory` | Structural registration and metadata validity (section 6) |
| Compile-fail probe grader ([`scripts/check-compile-fail.sh`](scripts/check-compile-fail.sh)) | `make compile-fail-check` (in `make check`), `make doctest-codes`; shell behavior tested by [`verification/shell/compile-fail-check.bats`](verification/shell/compile-fail-check.bats) and [`verification/shell/check-compile-fail.bats`](verification/shell/check-compile-fail.bats) (`make shell-check`) | Exact Cargo target, normalized relative path, error code, outermost primary span, diagnostic text, forbidden-substring and `unexpected_cfgs` vetoes, wrong-span decoy rejection, `dep-info` source inventory, and `build.rs` anti-vacuity completeness ([ADR-0018](docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)); covers scheduled probes only, not arbitrary caller code |

- **CR-TOOL-1.** A harness, workflow, or annotation is not a result. Record the
  command, versions, target, features, bounds, and output as described in
  [verification scope](docs/verification.md).
- **CR-TOOL-2.** A model states its domain, scheduler bound, dependency
  assumptions, and the production code it executes.
- **CR-TOOL-3.** Do not lower bounds, disable unwind or validity checks, or
  filter cases to turn a gate green.
- **CR-TOOL-4.** Every optional-tool target checks the tool's version first and
  fails when it is absent. On the reference host `cargo-mutants`, Kani and Verus
  are not installed, so `make mutants`, `make kani` and `make verus` fail there
  by design. With Kani 0.68.0 installed, `make kani` still does not pass: two
  harnesses do not finish within the host's memory
  ([recorded run](docs/verification.md#recorded-run-2026-11-13)).
- **CR-TOOL-5.** Proof layers are named by what they cover. Finite models and
  sampled tests cover their stated domains. Kani refinement harnesses tie a real
  operation to its reference definition within their bounds. Verus proves the
  reference definition without bounds and touches no production code. No
  combination is an unbounded proof of Frost code.

## 8. Make orchestration

- **CR-MAKE-1.** The root `Makefile` is the only build and verification entry
  point. `make help` lists targets and runs no Cargo command. No per-package
  Makefiles, dispatcher scripts, or Python.
- **CR-MAKE-2.** Recipes target GNU Make 3.81+ and Bash 3.2+, discover packages,
  features, and targets from `cargo metadata` with `jq` inside recipes, and stop
  on the first failure.
- **CR-MAKE-3.** Optional tools are explicit targets that fail with a clear
  message when the tool is absent. They are never silently skipped or reported
  as passed.
- **CR-MAKE-4.** Recipes iterate packages from Cargo metadata; adding a package
  must not require a hand-edited list unless it is an intentional exclusion.
  A recipe that sets features names its package with `-p` and never relies on
  feature unification across workspace members: at the workspace root,
  `--no-default-features` does not turn `std` off in a package that another
  member builds with it.
- **CR-MAKE-5.** Scripts kept with recorded evidence, such as those under
  `verification/archive/results/crate-split/`, are not build tooling. No recipe calls
  them, and they may use Python.

`make check` runs formatting, `doc-links`, `doc-check`, `dep-isolation`,
Clippy, rustdoc, tests, examples, `zero-alloc`, `compile-fail-check`, `catalog`,
and `catalog-inventory`. `make verify` adds profiles, isolated features,
integers, temporal, examples, and the package test. The
[testing standard](docs/maintainers/testing.md#6-gate-tiers-and-make-commands)
assigns every target to the pull-request, nightly, or release tier, and
[CONTRIBUTING.md](CONTRIBUTING.md#verification-scopes) lists each command.

[.github/workflows/ci.yml](.github/workflows/ci.yml),
[.github/workflows/verification.yml](.github/workflows/verification.yml), and
[.github/workflows/kache-experiment.yml](.github/workflows/kache-experiment.yml)
run these targets in CI (including `make doc-check` and full-ancestry
`make receipt-check`). They have been validated locally with `actionlint`; this
change does not claim that they have run on GitHub.

## 9. Change checklist

| Change | Required in the same change |
| --- | --- |
| New or changed public item | Rustdoc with ownership, panic, complexity, feature, and concurrency notes; obligations; tests per category; curated catalog cases linked to a contract; changelog |
| New or changed formal law | A model module in the owning package's `crates/frost-core/tests/formal_models/` with wrong-definition checks; the law in `docs/design/algebra/catalog.json` and the proof ledger; curated catalog cases |
| New test or benchmark | Catalog case or inventory entry (scaffold, then curate when reviewed); features and `cfg`; benchmark control, timing, and seed; `make catalog` and `make catalog-inventory` pass |
| New or changed compile-fail probe | Update `schedule_probe` in [`scripts/check-compile-fail.sh`](scripts/check-compile-fail.sh), annotate `//^ TARGET(<probe>)` (and `//^ ACTUAL(<probe>)` for decoys), keep downstream `build.rs` scripts synchronized, and pass `make compile-fail-check` and `make shell-check` ([ADR-0018](docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)) |
| New feature | `Cargo.toml` entry, feature catalog in [README.md](crates/frost-collections/README.md), isolated and embedded matrix entries, tests compiled out when disabled |
| New isolated verification package | Own manifest and lockfile; Make target with a tool-version check; exclusion from packaging; proof-scope statement |
| Coverage denominator, floor, or waiver change | Before/after metric in the same scope; policy file and waiver fields |
| Layout or package move (`Layout F1a` / `unified-v1` ADR-authorized only) | Design record, module mapping, preserved catalog IDs, updated links and rule mirrors, full matrix rerun |

[cargo-dev-deps]: https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#development-dependencies
[cargo-resolver]: https://doc.rust-lang.org/cargo/reference/resolver.html#resolver-versions
[cargo-workspaces]: https://doc.rust-lang.org/cargo/reference/workspaces.html
