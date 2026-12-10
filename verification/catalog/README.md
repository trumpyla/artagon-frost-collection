# Frost verification catalog

This isolated Rust tool uses `syn` and Cargo target metadata; its dependencies
do not enter the library graph. It needs the package lockfiles and an offline
Cargo cache sufficient for `cargo metadata --locked --offline --no-deps`.

```sh
cargo test --locked --manifest-path verification/catalog/Cargo.toml
cargo run --locked --manifest-path verification/catalog/Cargo.toml -- check --root . --require-curated --require-obligations
cargo run --locked --manifest-path verification/catalog/Cargo.toml -- scaffold --root .
FROST_BENCH_LIST=1 cargo bench --locked --all-features --bench ordered_sets > /tmp/ordered_sets.inventory
cargo run --locked --manifest-path verification/catalog/Cargo.toml -- inventory benches/ordered_sets.rs /tmp/ordered_sets.inventory --root crates/frost-stored
```

Repeat the listing and `inventory` for each [benchmark target](../../CRATES.md#6-test-and-benchmark-metadata). Listing
validates answers and emits names without timing; snapshots enumerate reader
counts 1 through 4 without worker threads. Timed snapshots retain their normal
host-dependent reader selection. `inventory` checks exact two-way name and
timing agreement. `inventory-scaffold <target> <listing>` adds missing entries
as unreviewed; it does not remove stale names.

## Structural discovery

Cargo metadata supplies roots for every package of the root manifest (library,
integration tests, examples, benches) and for each isolated package a catalog
lists under `isolated[]`. See the [canonical harness roster](../../CRATES.md#6-test-and-benchmark-metadata)
for the catalog tool, the integer, interval, trie, and MPHF fuzz packages, the
domain, buf, stored, adapters, integer, interval, trie, and MPHF Kani packages,
the concurrency Loom package, and the `domain-downstream`, `int-key-downstream`,
`profile-downstream`, and `exotic-downstream` consumers.
Negative consumer probes are graded by `make compile-fail-check`. The catalog
also discovers their registered positive test siblings.
The parser follows inline and external modules, including `#[path]`, and uses
fully qualified module names. It records `#[test]`, `#[kani::proof]`, proptest
declarations, fuzz entry macros, and benchmark targets. Target roots without a
discovered case get a `target` marker. `macro:` records are test declarations
inside a macro definition; they do not claim its expansion was executed.
Comments and string contents do not create tests. Macro expansion, conditional
compilation evaluation, doctests, dynamic code, and actual execution are not
proved. The `cfg` field records structural enclosing and item conditions;
conditions inside macro expansions are not resolved. It is not a full
evaluation of feature or target eligibility.

## Catalog schema `frost-verification-catalog/1`

A catalog file is `<base>/verification/metadata/catalog.json`. The repository
root has one; each package of the root manifest may have its own. `check` and
`scaffold` read them all from `--root <repository root>`. Target paths, case
`file` and `target`, and `isolated[]` manifests are relative to the file's
base. A `provenance` or contract `source` path names a file under the base if
one exists there, and otherwise a file relative to the repository root.
Contract and case IDs share one namespace across files. `scaffold` writes a
new record to the file whose base owns the target. The benchmark inventory
follows the same rule; `inventory` takes `--root <package directory>`.

A file contains `schema`, `contracts[]`, `targets[]`, `cases[]`, and
optionally `isolated[]`. Contracts have `id`, `title`, `source` paths, and
`obligations[]`. Names are traceability references: the tool does not resolve
`Type::method` or measure public API obligation coverage.

Targets identify `path`, Cargo `kind`, and `features[]`; required Cargo
features must be included. A case has `id`, `target`, `file`, `selector`,
`status`, `kind`, `tags[]`, `features` (a feature array or `"inherit"`),
`cfg`, `area`, `provenance`, `contracts[]`, `oracle`, `scenario`, `seed`,
and `cost`. A benchmark case also has `timing` and `control`. Case selectors
are `test:<qualified-name>`, `macro:<qualified-template-name>`,
`fuzz:fuzz_target`, `target`, `bench`, `fn:<name>`, or `literal:<text>`.
The latter two describe selected benchmark source text, not executable names.
The `cfg` value `none` means no recorded condition on that structural path;
target feature inheritance and `cfg` must both be considered.

Statuses are `curated` or `unreviewed`; scaffolding never establishes semantic
coverage. Kinds are differential, exhaustive, property, regression, model,
ownership, contract, benchmark, example, and unreviewed. The 14 areas are family,
adaptive, buf, domain, integer, interval, backends, adapters, concurrent, trie,
mphf, filter, verification, and support. Seeds are none, fixed, proptest, factory,
or unreviewed. Costs are fast, bounded, slow, timed, or unreviewed. Timing is
operation, destructive-with-setup, or aggregate-readers. Curated cases require
an oracle, scenario, and contract.

The [crate standard](../../CRATES.md#6-test-and-benchmark-metadata) defines the
42 controlled tags. `ordered`, `hash`, `vec`, `adaptive`, `inline`, `buf`,
`domain`, `integer`, `interval`, `profile`, `bitmap`, `roaring`, `concurrent`,
`snapshot`, `adapters`, `backends`, `prefix`, `mphf`, `succinct`, `lpm`, `filter`,
and `static-func` identify the affected family, profile, storage, or access
area (`profile` marks the Option A profile traits, markers,
and family aliases); `freeze-thaw`, `map-entry`, `iterator`, `ownership`, `zero-alloc`,
`footprint`, and the algebra tags below name contract topics; `factory` and `catalog`
identify verification machinery; `native-control` identifies a native
comparison; `integration`, `benchmark`, and `root-contract` identify the kind
of work; `unreviewed` signals structural metadata awaiting semantic review.
These labels do not assert execution or coverage.

Use `footprint` when the assertion checks a deterministic space bound: exact
retained or payload bytes, rank-directory bytes, a byte budget checked below,
at and above its inclusive limit, or bits per key against a binding threshold
(for example `crates/frost-collections/tests/footprint_bounds.rs`). Use
`zero-alloc` instead when the assertion counts allocations and reallocations
of a query. A case that checks both carries both tags.

### Phase E5 and E6 tags and areas

[ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
schedules vocabulary registration before first use. Phase E5 task `T51`
registered four tags and two areas. Phase E6 task `T61` added two tags and
one area. A registered term is available for catalog validation.

| Term | Vocabulary | When to use it |
| --- | --- | --- |
| `prefix` | tag | The case exercises the `Prefix` profile of `frost-trie`: a prefix trie or a prefix query. |
| `mphf` | tag and area | Tag: the case exercises the runtime exact `Mphf` profile of `frost-mphf`. Area: `frost-mphf` owns the case. |
| `succinct` | tag | The case exercises the `frost-integer/succinct` feature: the `EliasFano` profile or `FrozenRankSelectBitSet`. The area stays `integer`. |
| `lpm` | tag | The case exercises the `frost-interval/lpm` feature: a longest-prefix-match map or set. The area stays `interval`. |
| `trie` | area | `frost-trie` owns the case. |
| `filter` | tag and area | Tag: the case exercises approximate membership or verified exact reads through `Prefiltered`. Area: `frost-filter` owns the case. |
| `static-func` | tag | The case exercises the keyless `StaticFunction` contract or `FrozenStaticFunc`. Use the `mphf` area for cases owned by `frost-mphf`. |

The Phase E6 formal models use `static-func` for `T-FORMAL_MODELS-077`
and `filter` for `T-FORMAL_MODELS-078` through `080`. These tests live in
`frost-core`, so their tags describe the behavior and their area identifies
the owning package. [Exact selectors](../../docs/design/algebra/proof-obligations.md#phase-e6-exotic-models)

### Collection algebra tags

Choose a tag by the behavior the case checks. For example, applying a function
to each element of a list belongs to `list-algebra`. Testing how two maps
resolve a binding for the same key belongs to `map-algebra`.

| Tag | When to use it | Example law IDs |
| --- | --- | --- |
| `set-algebra` | The assertion checks membership, set operations, or which representative an operation retains for an equal key. | `SET-BOOLEAN`, `SET-REP` |
| `list-algebra` | The assertion observes a sequence of occurrences. Concatenation preserves order and duplicates, and zip pairs positions. List is the catalog spelling for the logical sequence `Seq(V)`. | `SEQ-MONOID`, `SEQ-EFFECT` |
| `map-algebra` | The assertion observes a key's presence or bound value through lookup, merge, alignment, or join. A merge case specifies what happens when both maps bind the key. | `MAP-LIFT` |
| `bag-algebra` | The assertion observes a key's multiplicity or the total count: pointwise sum, truncated difference, minimum or maximum of counts, the support, or a count that would exceed the width. | `BAG-LAWS`, `BAG-MONUS`, `BAG-SUPPORT` |
| `multimap-algebra` | The assertion observes a group of values for a key or composes such groups. Name the fiber in the scenario. Set fibers deduplicate, bag fibers count occurrences, and sequence fibers preserve per-key order. | `MM-SUPPORT`, `REL-COMP`, `BAGREL-COMP` |
| `bimap-algebra` | The assertion depends on uniqueness at both ends of a partial bijection, as in inversion, composition, or union that can fail on a key or value conflict. | `BIMAP-CLOSED`, `BIMAP-COMPAT` |
| `allen` | The assertion checks Allen's 13-relation interval algebra: `Interval::relate` carrier classification, `Relation::converse`, `Relation::compose`, `RelationSet`, or the `ExtensionalDomain` relation gate. | `ALLEN-PARTITION`, `ALLEN-CONVERSE`, `ALLEN-COMPOSE` |

A conversion can carry two family tags when its assertions check both families'
contracts. Keep its stable case ID. Use the case's `scenario` and `oracle` to
identify a model or a production API and the observation it checks. The
Multimap and bimap cases can exercise production engines or formal models.
The [algebra chapters and law catalog](../../docs/design/algebra/README.md)
define the laws and their scope.

## Run a group of catalog cases

Set one or more of `TEST_TAG`, `TEST_KIND`, `TEST_AREA`, `TEST_COST` or
`TEST_ID` to exact catalog values. All supplied filters must match the same
case. For example, from the workspace root:

```sh
make test-group-list TEST_TAG=snapshot
make test-group TEST_KIND=property TEST_TAG=set-algebra
make test-group TEST_TAG=bimap-algebra TEST_KIND=regression
make test-group TEST_ID=T-FORMAL_MODELS-046
```

The list shows each stable ID, package, target kind, target name and exact
Rust test name. Listing reads the catalog and locked Cargo metadata without
compiling. To attach metadata, edit the existing case in the owning package's
`verification/metadata/catalog.json`; use the vocabularies above and preserve
its ID. An unreviewed case can be selected by ID before its classification is
complete. A group such as `TEST_KIND=property` selects only cases recorded
with that kind. Use `make catalog` to validate catalog edits.

The run builds the selected workspace targets with all features by default.
For a focused edit, `make test-group TEST_ID=T-HASH_SET_OPS-006 TEST_FEATURES=default`
builds only the package's default features. To add features, pass a Cargo
feature list such as `TEST_FEATURES=frost-concurrent/arc-swap-1`.
Code behind disabled features is outside that run. Discovery and execution
use the same features and `NEXTEST_PROFILE` (default `default`).
The script compares package, target kind, binary and full test name before
execution. Empty selections, ignored tests, and cases missing from the active
target or profile fail the group. Isolated verifier packages and structural
records such as macro templates and benchmark selectors are excluded with
counts. Their dedicated Make targets handle execution. Doctests run through
the normal Cargo test gate.

## Benchmark inventory `frost-bench-inventory/1`

Each package with benchmark targets (`frost-stored`, `frost-collections`,
`frost-integer`, `frost-interval`, `frost-concurrent`, `frost-trie`,
`frost-mphf`, and `frost-filter`) keeps its own
`<package>/verification/metadata/bench-inventory.json` and versioned companion
`<package>/verification/metadata/bench-tags.json` (`frost-bench-tags/1`),
mapping each benchmark target to exact named cases and structured tag metadata
(`family`, `crate`, `op`, `size`, `role`, `hit_rate`, `tier`, `tags[]`). Run
`cargo run --locked --manifest-path verification/catalog/Cargo.toml -- tags-sync --root .`
after updating benchmark inventories; `check` and `inventory` validate exact
two-way parity between `bench-inventory.json` and `bench-tags.json`. Each
inventory record has `name`, `timing`, `status`, `tags`,
`features`, `scenario`, `control`, `area`, `provenance`, `seed`, `cost`, and
`contracts`. Target scope is the enclosing target key; feature inheritance refers
to that target's catalog record. Factory benchmark names carry their full
canonical spec and seed. Controls name a matching sibling, `none` for a reviewed
native control, or `unreviewed: <reason>` when equivalence is unresolved.
Name-derived entries are structural, not semantic reviews. No measurement or
performance claim follows from listing.

The checker rejects malformed JSON or field types, missing or non-array
top-level `contracts`/`targets`/`cases`/`isolated` fields, duplicate IDs
within or across the shared contract/case namespace, invalid vocabularies,
missing paths or target/contract links, stale or missing discovered selectors,
comment/string/nested-`macro_rules!`/disabled-`#[cfg(any())]`/ambiguous-bare
decoys for `fn:` and `literal:` selectors (including expression-level disabled
`#[cfg(any())] if ... else ...` AST nodes), full `(case_id, package, target,
selector)` tuple, non-empty `evidence`, and schema/aggregate drift across
`verification/crate-standards-validation/api-obligations/` when present (and
mandatory when `--require-obligations` is passed), and missing or invalid
benchmark records. Passing `--require-curated` to `check`
additionally fails on any `unreviewed` scaffold or contract lacking a curated
case while preserving `scaffold` authoring under plain `check`. It does not
prove test quality, execution, performance, or unexpanded macro behavior.
