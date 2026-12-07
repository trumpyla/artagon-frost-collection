---
id: FROST-DOC-MAINTAINER-GUIDE
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Notes to maintainers

Preserve the simple public story: one ordinary family, one frozen partner, and
explicit alternatives for adaptive or native storage. Read the
[philosophy](../design/philosophy.md) and [architecture](../design/architecture.md)
before adding a new profile or changing a feature boundary.

[Code search tools](../../TOOLS.md) documents project search scopes, tgrep
index refresh, and the optional ast-grep rule checks.

[CRATES.md](../../CRATES.md) is the layout and evidence standard. Check it
before adding a test target, benchmark, feature, or verification package: it
defines where each belongs, which dependency section it may use, which public
API obligations it must cover, and the catalog record it needs. The
[testing standard](testing.md) assigns gate tiers. `make catalog` and
`make catalog-inventory` run in `make check`; the
[catalog README](../../verification/catalog/README.md) explains `scaffold`,
`inventory-scaffold`, and the difference between `unreviewed` and `curated`
records. The workspace follows the `Layout F1a` uniform `frost-*` package
topology (`9` active core library crates plus dev-only `frost-test-support`,
preparing the `12 + 1` topology; see [CRATES.md](../../CRATES.md) and the
[2026-12-01 ADR](../design/decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01),
which superseded the historical five-package
[crate split plan](../design/crate-split-plan.md)). For focused runs and local
workflow tools, see [agent testing routing](agent-testing.md),
[build caching](build-cache.md), and `make test-group-list` / `make test-group`.

## Code and invariant map

| Area | Files | Invariants to review |
| --- | --- | --- |
| Public surface | `crates/frost-collections/src/lib.rs`, `crates/frost-core/src/read.rs`, `crates/frost-core/src/write.rs`, `crates/frost-core/src/plan.rs`, `crates/frost-core/src/frozen.rs` | Small capabilities, sealed eligibility, explicit ownership plans |
| Value domains | `crates/frost-domain/src/` | Sibling `WordCodec`/`OrderedDomain`, compiler-sealed 4-way `Density`/`ExtensionalDomain`, canonical cuts, temporal codecs |
| Ordinary families | `crates/frost-stored/src/family/` | Fixed pairings, representative policy, borrowed keys, owned iterator contracts |
| Ordered set kernels | `crates/frost-core/src/set_ops.rs` | Sorted unique input, left representatives, monotonic cursors, balanced/skewed paths |
| Dense and compressed bitmaps | `crates/frost-adapters/src/bitmap.rs` | Natural cardinality width, logical universe, dirty-padding masks, empty/exhausted iteration |
| Adaptive maps | `crates/frost-stored/src/adaptive/{hash_map,ordered_map}/` | Cache lookup only until representation changes; explicit promotion/demotion policy |
| Inline storage | `crates/frost-buf/src/buf.rs` | Initialized prefix, one owner per initialized element, transfer-before-drop, ZST/zero capacity |
| Integer profile | `crates/frost-integer/src/integer/{key,policy,set,storage}.rs` and `storage/word.rs` | Blanket `IntKey`, canonical codecs, checked imports, wide counts/spans, compact pair outputs, retained minimum/left limits, canonical Hash events, policy-compatible root reuse |
| Integer Dense/Chunked storage | `crates/frost-integer/src/integer/{dense,chunked}.rs` | Absolute dense coordinates, immutable shared containers, sorted flat directory, unchanged old versions, partial cursors, bounded conversions |
| Interval collections | `crates/frost-interval/src/{kernel,tree,set,map,interval_set}.rs` | Zero-overhead `Discrete`/`Covered` side-bit elision, `ExtensionalDomain` gating, 2-phase deferred-`Drop` B+tree |
| Frameworks & third-party adapters | `crates/frost-core/src/adapters/`, `crates/frost-stored/src/adapters/`, `crates/frost-adapters/src/` | Logical encoding, canonical strict decoding, safe `#[repr(transparent)]` `Adapter<T>`/`AdapterRef<'a, T: ?Sized>` |
| Live concurrency | `crates/frost-concurrent/src/concurrent/{live,dashmap,scc,skiplist}.rs` | Guard scope, no escaping references, native reentrancy constraints |
| Snapshots | `crates/frost-concurrent/src/concurrent/{snapshot,publication}.rs` | Identity CAS, candidate ownership, exact displaced version, retry callback semantics |

The internal file split does not rename the public `frost::concurrent` module or
ordinary family paths. Integration tests are organized by contract; files under
`crates/frost-concurrent/tests/concurrent/` are submodules of the single Cargo target `concurrent`.

## Match verification to the risk

Run the affected test first. For new set kernels, include arbitrary input
comparison, skew and ratio boundaries, partial hints/count/fold/clone/fusion,
and observable representatives. For adaptive entry changes, include hit/miss
comparison counts, one callback invocation when appropriate, promotion, and
panic/drop cases. For ownership changes run both Miri aliasing configurations.
For concurrency, combine actual ArcSwap tests with the shared-helper scheduler;
the latter is not a model of ArcSwap internals.

Use `make check` for normal review and `make verify` for a release
candidate's host matrix. Run `make embedded` separately to compile the library
for bare-metal targets, so host dev-dependency feature unification cannot conceal
a std dependency. The integer checks cover targets with and without pointer
atomics. `make miri` and the formal-tool targets are also separate gates.
Independent feature checks and all-features tests are complementary; neither
enumerates every possible subset of features.

## Costs applications should see

`AdaptiveOrderedMap` uses a sorted Vec while under its configured threshold.
Inserting into the middle or `pop_first` shifts entries; repeatedly draining the
front is quadratic for an intentionally large sorted threshold. Prefer
consuming `into_iter()` for an ascending full drain, `pop_last()` when reverse
order is acceptable, or a tree policy for repeated endpoint mutation. Extension
currently applies insertion semantics entry by entry. Do not silently change
its panic behavior or representative policy to get a prettier bulk benchmark.

A deque conversion needs a full iterator/range/contiguity design; immutable
ranges cannot call `make_contiguous(&mut self)`. A shared-slice profile needs a
separate cloning/thaw contract; an unsized `Arc<[T]>` cannot be uniquely extracted
using the sized `Arc::try_unwrap` API. Neither is a drop-in storage replacement.
Other proposed frozen layouts remain experiments until correct prototypes beat
native baselines on relevant workloads.

For the integer profile, test forced and inherited result policies on all
representation pairs, including empty/self identities and near-maximum codes.
A tiny snapshot update must not silently expand a large compressed result into
Sorted storage. Equality and Hash must agree across physical layouts and update
histories. Keep the exact Hash event test; a final hash comparison alone can
hide differences in Hasher method calls. Run isolated alloc-only tests and
bare-metal integer builds with and without pointer atomics after changing
ownership or dependency features. Private Shared imports must stay consistent
across the root and chunk implementations. Do not add manual Send/Sync impls.

The implemented Chunked candidate shares container payloads but copies its flat
directory for changed versions. Test every retained version, container identity,
forced result policies, and partial iterator fold states. Measure directory
copying, reference-count traffic, retained memory, and final-owner release. Empty
sets allocate a shared header; clone means a constant-time reference increment,
not zero work. Payload diagnostics are not resident-memory bounds.

The [integer expression proposal](../design/proposals/integer-views.md) and the separate
family/tree-directory parts of the
[persistent-storage proposal](../design/proposals/persistent-integer-storage.md) remain
unimplemented. Keep their acceptance gates separate from current test totals.
In view work, distinguish proven bounds from planner estimates, preserve mixed
Boolean structure, and test partial cursor states. The earlier research and
integration reviews are archived in git history; [design decisions](../design/decisions.md)
summarizes the explicit Chunked decision. No automatic result cache or lazy evaluation
engine is introduced.

## Dependencies and compatibility

Keep direct compatibility-line features and the lockfile together. Review
upstream release notes before updating a backend: representative handling,
wire formats, safety, and minimal supported Rust versions may change. Do not
add a weak hasher globally. Avoid changing optimizer flags for the library to
make one benchmark win. Default Cargo profiles remain the baseline.

Verification and coverage tools never become library dependencies; see the
dependency rules in [CRATES.md](../../CRATES.md#3-dependency-placement-and-leakage).
`crates/frost-buf/verification/kani`, `crates/frost-domain/verification/kani`,
`crates/frost-stored/verification/kani`, `crates/frost-adapters/verification/kani`,
and `crates/frost-concurrent/verification/loom` are isolated tooling packages.
Resolve and record their tool/dependency versions before claiming their results.
Each package's archive excludes verification and fuzz artifacts; the source
distribution contains them. `make package` copies each workspace member's
`cargo package --list` file set into a fresh scratch workspace and builds and
tests it with all features ([CRATES.md](../../CRATES.md) CR-DEP-5) to catch
missing source files or accidentally coupled verification dependencies.

## Release ownership

The owner must supply the canonical repository, security contact, supported
platforms, and release policy. No publishing identity is assumed by this source
bundle. Follow [the release procedure](releasing.md) and record fresh release
validation from actual gate output rather than copying an earlier release's
test count. Keep the
[GitHub import and Make checks](../../verification/archive/revision2-integration/github-import-ci/README.md)
distinct from earlier historical evidence.
