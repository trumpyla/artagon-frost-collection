---
id: FROST-RULES-IMPLEMENTATION
kind: contract
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Implementation contracts

This is the canonical location of the implementation, tooling, and verification
rules. The regular `AGENTS.md` at `27b1439` supplied the original contracts.
The repository now routes through the short [entry point](agent-rules.md).
Paths in code spans are repository-root-relative.

These are semantic, safety, and process contracts. They do not freeze the public
API shape: by the maintainer decision of 2026-11-12 in
[design decisions](../design/decisions.md#api-compatibility-is-not-a-constraint-2026-11-12),
names, paths, signatures, bounds, and type parameters may change. Changing a
contract listed here needs its own recorded decision.
[CRATES.md](../../CRATES.md) stays authoritative for its scope.

Frost is a Rust library, not an application. Make changes that preserve its
semantic contracts and make their costs observable. Start with
`docs/design/philosophy.md`, `docs/design/architecture.md`, and the relevant
module. `docs/maintainers/guide.md` is the maintainer entry point.

## Toolchain and layout

- Normal builds use **Rust 1.99.1**, **edition 2024**. Keep Cargo's rust-version,
  the toolchain file, and CI aligned. Nightly is for diagnostics only.
- [CRATES.md](../../CRATES.md) is the canonical standard for package layout,
  dependency placement, the feature/target matrix, public API obligations,
  coverage accounting, and test/benchmark metadata. Follow it for every new
  test, benchmark, feature, or verification package.
- The repository is a Cargo workspace with its packages under `crates/`. The
  packages follow [design decisions](../design/decisions.md) (`Layout F1a` ADR)
  and the [crate split plan](../design/crate-split-plan.md); do not add a
  package without a design record. `crates/frost-collections` is the facade: it
  holds re-exports, feature forwarding, crate documentation, cross-crate tests
  and benches, and the examples. Tier 0 `crates/frost-domain` holds value
  domains, word codecs, canonical cuts, intervals, and temporal codecs
  (`#![no_std]`, zero-`alloc` default, `#![forbid(unsafe_code)]`); Tier 0
  `crates/frost-buf` isolates `unsafe` inline buffer storage (`src/buf.rs`).
  Tier 1 `crates/frost-core` (`#![forbid(unsafe_code)]`, zero 3p collection
  deps) owns capability traits, freeze plans (`Retain`, `Shrink`, `ExactLen`),
  `Frozen<B>`, workspace seals (`Eligible`, `SnapshotValue`, etc.), and stdlib
  backends. Tier 2 `crates/frost-stored` owns ordinary mutable/frozen families,
  adaptive profiles, and `Compact`/`Sorted`; `crates/frost-adapters` provides
  safe `#[repr(transparent)]` `Adapter<T>`/`AdapterRef<'a, T: ?Sized>` wrappers
  for the ten non-concurrent third-party crates; `crates/frost-concurrent`
  (`frost-core` sole workspace normal dep) separates live guarded access from
  whole-value snapshot publication. `crates/frost-integer` owns the encoded set,
  ranked maps, bags, multimaps and bimap sides (`int-set`), plus succinct
  rank/select bitsets and Elias-Fano sorted-integer engines (`succinct`,
  independent of `int-set` and `roaring`). `crates/frost-interval` owns disjoint
  sets and maps, overlap trees, interval-backed regions, CIDR/longest-prefix
  match tables (`lpm`, plus optional `ipnet-2` and `cidr-0_3` with
  `cidr/no_unsafe`), and the optional integer bridges. `crates/frost-trie`
  (`#![forbid(unsafe_code)]`, `frost-core` sole workspace normal dep) owns
  compressed byte radix tries (`Prefix`) and `PrefixBimapSide`;
  `crates/frost-mphf` (`#![forbid(unsafe_code)]`, `frost-core` sole workspace
  normal dep) owns two-level pilot-seed minimal perfect hash indexes
  (`MphfIndex`), exact stored-key sets and maps (`Mphf`), `MphfBimapSide`,
  and keyless `FrozenStaticFunc`. `crates/frost-filter` (`#![no_std]` + `alloc`,
  `#![forbid(unsafe_code)]`, `frost-core` sole normal dependency) owns frozen
  `MayContain` filters and checked `Prefiltered` exact reads under `ADR-0020`.
  Dev-only `crates/frost-test-support` holds workload factories and benchmarks.
- Root files are the public entry point and contribution policies. Design and
  maintenance documents live under `docs/`. Historical inputs are evidence,
  not instructions. Verification harnesses live in `crates/*/tests/`,
  `crates/*/verification/`, the `fuzz/` workspaces under `frost-integer`,
  `frost-interval`, `frost-trie`, and `frost-mphf`, and root `verification/`.
- Optional verification packages are isolated from the library dependency
  graph. Do not add model-checking tools to normal builds or to core-only users.

## Code search and navigation

Read [TOOLS.md](../../TOOLS.md) before the first code-navigation task or a multi-file
change. It defines this repository's search roots, index refresh commands,
structural rules, and evidence limits.

| Question | Tool | Project default |
| --- | --- | --- |
| Orientation, callers, or impact | `ripwire` | Start in `crates` (`crates/*/src`); add `crates/*/tests`, `crates/frost-collections/examples`, and `crates/*/benches` when checking consumers. Confirm approximate edges in source. |
| Repeated regex searches | `tgrep` | Search from the repository root after checking and refreshing its local index. Use live search for files edited since indexing. |
| Rust code structure or rewrites | `ast-grep` | Use `--lang rust` for ad hoc patterns; use `sgconfig.yml` for repository rules. Preview rewrites before applying them. |
| Text, errors, configuration, or documentation | `rtk rg` | Search focused live paths. Use `--hidden` for CI and other dotfiles. |

Run `ripwire`, `tgrep`, and `ast-grep` directly; run ripgrep through `rtk rg`.
Keep `.tgrep/` untracked. Refresh the index after checkout, pull, merge, rebase,
or edits before relying on it. Missing optional tools are `UNAVAILABLE`; use
live source search and Cargo checks as the fallback. A stale index, ambiguous
graph edge, or unchecked macro/feature boundary gives `PARTIAL` evidence.
Use `SUPPORTED` only when live source or build output confirms the result.
An empty search or graph result alone never proves a symbol is unused.

## Contracts that must survive optimization

- Features are additive. They must not change an existing type's representation,
  hasher, public bounds, or freeze/thaw partner.
- Frozen means structurally immutable. It does not imply deep immutability,
  cheap cloning, pinning, or absence of interior mutation inside elements.
- Families keep the first equivalent key/element and the last map value. Set
  union and intersection retain the left representative. Keep native wrappers'
  documented native semantics separate.
- Preserve borrowed lookup, non-Clone/non-Default element support, iterator
  order, partial iteration, size hints, fusion, and meaningful panic behavior.
- Do not expose mutable keys or introduce backend types into family signatures
  unless the public contract deliberately names that backend.
- Snapshot `publish` is unconditional. `publish_if_current` compares allocation
  identity. A mismatch returns `Err((input, observed))`, preserving the input
  without cloning it. A reader guard keeps its version alive after store drop.
  `update` may retry its callback and returns the version it displaced. Both
  the real store and the Loom model use the publication logic in `publication.rs`.
- No manual Send/Sync implementations or new unsafe blocks without a written
  invariant and a focused ownership review. Unsafe is confined to
  `crates/frost-buf/src/buf.rs`; retain its safety comments and Miri coverage.
  Workspace-convention seals (`frost_core::__private::sealed::*`) hold by
  encapsulation for supported `frost-collections` facade dependents only; no
  `unsafe` block anywhere in Frost may rely on a workspace-convention seal for
  soundness.
- The `integer` profile uses a safe blanket `IntKey: WordCodec<Word: IntWord> + Copy`
  bound over Tier 0 `frost-domain` and sealed unsigned widths (`u32`/`u64`,
  mapping `usize`/`isize` deterministically to `u64` across target pointer
  widths, with `bool` supplied by `frost-domain`). Codec laws never justify
  unsafe access. Preserve canonical codes, checked imports, logical-domain type
  separation, and by-value traversal.
  Dense offsets use absolute aligned coordinates; span arithmetic uses `u128`.
  Count queries and materialized algebra must not decode every member. The
  complete `int-set` feature has fixed Sorted, Dense, Roaring, and Chunked
  candidates and requires alloc; std enables the dependency's optional runtime
  CPU dispatch and std APIs. Chunked is explicitly selected, never chosen by
  automatic construction. Retain the memory score and 128-byte Dense preference.
  Preserve IntSetLimits and all *_with_policy APIs: commutative operations take
  the smaller limits; difference keeps the left limits. Every identity shortcut
  must check result eligibility. Keep Hash event streams identical across all
  representations and sharing histories.
- Integer storage uses the private Shared alias: Arc with pointer atomics, Rc
  otherwise. Clones share immutable storage; changed Chunked results share
  untouched containers but copy the flat directory. No logarithmic path-copy
  claim is valid for that index. Keep published containers immutable and retain
  old-version tests, partial-iterator tests, and both atomic/non-atomic embedded
  builds. FrozenIntSet::new allocates its shared header. Reference counts and
  final-owner release are observable costs, not free operations.
- Shared ranked storage and encoded ranked families
  (`crates/frost-integer/src/integer/storage/{rank.rs,ranked_plan.rs}`,
  `policy.rs`, `map.rs`, `bag.rs`, `multimap.rs`, `bimap.rs`, `profile.rs`,
  Phase `E3`) provide `RankIndex`, `IntRankedKeys` (including crate-internal
  `try_merge_entries` for single-pass key validation, folding, and omission
  with zero-drop recovery), `IntRankedPolicy`, `IntRankedLayout`,
  `IntRankRepr`, `IntRankedPrice`, `IntRankedPrices`, `IntRankedLedger`,
  `FrozenIntMap`, `FrozenIntBag` (`IntBagBuildError::{Count(BagCountOverflow),
  Keys(IntSetError)}` on general fallible builders; `IntBagCountRepr` biased
  count column; borrowed ops returning Tier 1 `BagCountOverflow`),
  `FrozenIntMultimap`, `FrozenIntSetMultimap` (with `compose`), and
  `EncodedBimapSide` — with zero rank bytes added to `FrozenIntSet`. `RankIndex`
  supports `SortedZeroCost` (0 rank bytes, binary search), `DenseSuperblocks`
  (exclusive prefix counts every 512 bits / 8 `u64` words in boxed `u32` or
  `usize`), and `ChunkedDirectory` (`Box<[u64]>` chunk base ranks plus
  `[u16; 128]` bitmap prefixes, array binary search, and full chunk
  arithmetic). Roaring is excluded from ranked layouts. The word-only batch
  kernel `rank_block` uses a fixed `[usize; 64]` stack block (`RANK_BATCH = 64`)
  with `RANK_MISS = usize::MAX` and zero heap allocations. Candidate pricing
  and five-stage live-byte staging preflight (`IntRankedLedger`) use checked
  `u128` arithmetic and `Layout::array` checks against `isize::MAX` before
  moving payloads; empty eligibility sets return `IntSetError::BudgetExceeded`
  and aggregate staging overflow returns `IntSetError::StagingOverflow`.
  `IntRankedPolicy::auto()` crossover constants remain provisional.
  `G5-p3-cal` is `[spike-required]` pending paired native `aarch64` and `x86_64`
  runs of `PROBE-RANKED-01` (`ranked_calibration.rs`) and `PROBE-PACKED-06`
  (`packed_calibration.rs`) with verified cold-cache eviction of at least twice
  the host LLC. The
  isolated proof package `crates/frost-integer/verification/kani/`
  (`frost-integer-kani`, wired into `make kani` and `make bounded`) and fuzz
  target `crates/frost-integer/fuzz/fuzz_targets/encoded_ranked_families.rs`
  (replayed in `make fuzz-check`) stay outside normal workspace edges; grade
  native tests and Kani proofs separately.

## Profile and region contracts

- Option A profiles select concrete engines at compile time. `Stored` remains
  the alias default. `Hashed<S>`, `Encoded`, `Intervals`, `Inline<N>`, `Prefix`,
  `Mphf`, and `EliasFano` select explicit engines (`FrozenBimap<L, R, PL, PR>`
  supports all `6 x 6 = 36` side combinations across `Stored`, `Hashed<S>`,
  `Encoded`, `Prefix`, `Mphf`, and `EliasFano`). Mutable projections require a
  corresponding mutable engine.
  The facade keeps the workspace-convention seals inaccessible to supported
  downstream users. Match each profile seal's bounds to its public
  implementation. Keep bimap side protocols private at the facade.
  The E0–E5 `frost::prelude` exports the core profile bounds in a bare build.
  `alloc` adds stored family aliases, `int-set` adds `Encoded` and ranked
  families, `succinct` adds `EliasFano` and `FrozenRankSelectBitSet`, `interval`
  adds `Intervals` and concrete interval collections, `lpm` adds `BitPrefix`,
  `FrozenLpmMap`, and `FrozenLpmSet`, `prefix` adds `Prefix`, `FrozenPrefixSet`,
  and `FrozenPrefixMap`, and `mphf` adds `Mphf`, `MphfIndex`, `FrozenMphfSet`,
  and `FrozenMphfMap`. `std` adds live concurrent traits. `arc-swap-1` adds
  `SnapshotStore` and `SnapshotGuard`. Keep `backend::roaring` gated on
  `roaring-0_12`.
- `BatchContains`, `BatchValueRef`, and `BatchMultimapSliceRef` keep caller
  order and support borrowed unsized queries. Check input and output lengths
  before the first lookup or write, including empty input. Report a mismatch
  at the call site with `#[track_caller]`.
- Ordered frozen ranges use `OrderedRange` predicates. Tree-backed ranges
  obtain borrowed queries through `OrderedBounds`. Keep malformed-bound panic
  parity with `BTreeMap`, including its empty-map behavior. Mutable map ranges
  seek in logarithmic time and traverse linearly in the number of entries
  returned via a double-ended iterator.
- Bags use checked `u64` counts with canonical Tier 1
  `frost_core::BagCountOverflow` (re-exported unchanged by `frost-stored` and
  `frost`). Preserve per-key and total overflow checks, zero-count elision, and
  promised ownership recovery. Frozen multimaps use offset-indexed contiguous
  fibers. Sequence fibers preserve encounter order and duplicates. Set fibers
  deduplicate and compose as relations. Both expose borrowed slices through
  `MultimapSliceRef`. `BimapEngine` composes two sides under the bijection
  invariant, using `BimapSideInspect::KeyView<'a>`, `SortedBimapSide::sorted_pair`,
  and `SidePlanError::Invalid { index, cause }` (`BimapError::LeftInvalid`/
  `RightInvalid`) to support both reference and decoding sides without
  masquerading codec/domain failures as duplicates. Preserve symmetric lookup
  and conflict rejection.
- `Intervals` supplies disjoint set and map projections and rejects bag,
  multimap, and bimap projections (`E0277`). Frozen interval maps coalesce
  adjacent equal payloads using the left representative. Validate disjoint
  construction before moving payloads. Keep mutable set and map updates in
  separate planning and commit phases. Reject an oversized integer bridge
  expansion before allocating output storage. Overlapping interval trees
  (`FrozenIntervalTree<V, T>`, `IntervalTree<V, T>`, `EntryId`, `TreeLimits`,
  `TreeError` in `crates/frost-interval/src/overlap_tree.rs`) remain concrete
  types separate from `Intervals`, preserve monotone `EntryId` high-water marks
  across freeze/thaw including empty trees, execute two-phase commits with
  deferred `Drop` and move-only recovery, and serve zero-allocation stack-cursor
  cut queries (`stab`, `overlapping`, `contained_in`, `containing`). `depth()`
  allocates its event sweep buffers.
- Phase E5 exotic frozen engines (`ADR-0020`) preserve exactness, ownership
  recovery, zero-allocation hot queries, and deterministic space/probe bounds:
  - **Prefix tries (`frost-trie`, `prefix`):** `FrozenPrefixSet<K>`,
    `FrozenPrefixMap<K, V>`, and `PrefixBimapSide<K>` store keys in a compressed
    byte radix trie. `PrefixKey` preserves every byte for binary keys and
    enforces UTF-8 character boundaries for `str`/`String` prefix queries
    (`longest_prefix`, `common_prefixes`, `keys_with_prefix`, `prefix_count`).
    Hot borrowed lookups allocate zero heap bytes, and `hierarchical_urn_8k`
    retained bytes stay `<= 0.55x` raw `Box<[String]>` payload.
  - **Minimal perfect hashing (`frost-mphf`, `mphf`):** `MphfIndex<K>` maps `N`
    distinct keys bijectively onto `0..N` via a two-level pilot-seed hash
    (`index_bits_per_key <= 4.5` at `1k` and `<= 3.8` at `100k` on
    `random_u64_*`). `FrozenMphfSet<K, S>` and `FrozenMphfMap<K, V, S>` retain
    stored keys and verify key equality on every query (`0` false positives).
    `keys_set()` and `MphfBimapSide::keys_set` share key storage zero-copy.
  - **Succinct bitsets and Elias-Fano (`frost-integer`, `succinct`):**
    `FrozenRankSelectBitSet` enforces `universe_len <= u32::MAX` (returning
    `CapacityExceeded` with caller `Box<[u64]>` intact above the cap), `<= 1.25`
    stored bits per universe bit at `262,144` and `1,048,576` bits, and
    deterministic `<= 9` array reads for `rank1`/`rank0` and `<= 20` array reads
    for `select1`/`select0`. `FrozenEliasFanoSet<K>`,
    `FrozenEliasFanoMap<K, V>`, and `EliasFanoBimapSide<K>` resolve no `roaring`
    dependency, obey `EF-SELECT` and `BTreeSet`/`BTreeMap` range parity, and
    stay `<= 6.8` bits/key on `monotone_gap16`, `<= 10.8` bits/key on
    `monotone_gap256`, and `<= 3.85 + l` bits/key worst-case.
  - **CIDR and longest-prefix match (`frost-interval`, `lpm`):**
    `BitPrefix<const BITS: usize>` enforces canonical zero host bits
    (`LPM-CANON`). `FrozenLpmMap<P, V>` and `FrozenLpmSet<P>` preserve
    overlapping `/0..=/128` hierarchies and select the unique maximum-length
    matching prefix (`LPM-SPECIFICITY`) with zero-allocation hot lookups and
    canonical disjoint-interval compilation (`LPM-INTERVAL-PARITY`). `cidr-0_3`
    activates `cidr/no_unsafe`, and `lpm + int-set` bridges prefixes to
    `FrozenIntSet` without requiring `interval`.
- Snapshot admission is structural. `FrozenIntervalSet`, `FrozenIntervalMap`,
  `FrozenIntervalTree`, `CyclicSet`, `FrozenIntSet`, `IntRankedKeys`,
  `FrozenIntMap`, `FrozenIntBag`, `FrozenIntMultimap`, `FrozenIntSetMultimap`,
  `EncodedBimapSide`, `FrozenRankSelectBitSet`, `FrozenEliasFanoSet`,
  `FrozenEliasFanoMap`, `EliasFanoBimapSide`, `FrozenPrefixSet`,
  `FrozenPrefixMap`, `PrefixBimapSide`, `MphfIndex`, `FrozenMphfSet`,
  `FrozenMphfMap`, `MphfBimapSide`, `FrozenLpmSet`, and `FrozenLpmMap` (with the
  six bimap sides also implementing `SnapshotBimapSide`) implement
  `SnapshotValue` (mutable `IntervalSet`, `IntervalMap`, and `IntervalTree` do
  not).
  `ProductSet` requires a `SnapshotValue` fiber. `ProductRegion` requires both
  components to implement the marker. `Scoped` requires a snapshot inner value
  and a scope that is both a `ScopeId` and a `SnapshotValue`. The built-in
  identity tags qualify; a custom `Clone + Eq` scope does not.
  `BimapEngine` requires two audited snapshot sides. Normalize `RawIntervalMap`
  or freeze a mutable interval collection before publishing it.
  [Interval contracts](../../crates/frost-interval/docs/intervals.md)

## Verification and review

Run `make check` for changes before review. Use the smallest
relevant target while developing; run `make verify` for release
candidates. Feature or dependency changes also require the isolated feature
matrix and embedded build. Ownership changes require `make miri`.
The exact commands and evidence limits are in `docs/verification.md`; gate
tiers are in `docs/maintainers/testing.md`. `make check` includes `make catalog`
and `make catalog-inventory`, so a new test or benchmark needs its catalog or
inventory record in the same change.
Use `make zero-alloc` to check hot query paths and `make bench-footprint` to
check retained-space bounds in debug and release. The [E4 host results](testing.md#e4-host-verification-at-5b307fa7)
record these checks separately from pending proof, mutation, coverage and calibration evidence.

Run `make dep-isolation` to verify resolved normal dependency graphs, feature
forwarding, and isolated harness linkage. Its `isolated-harnesses` stage checks
registered manifests and lockfiles outside the library graph. The `profile-downstream` and `exotic-downstream` consumers exercise facade seals
and concrete engines in isolated feature configurations.
`make compile-fail-check` grades negative downstream probes against compiler
diagnostics. `make fuzz-check` replays all four fuzz workspaces (`frost-integer`,
`frost-interval`, `frost-trie`, and `frost-mphf`). See the
[crate standard](../../CRATES.md) and
[interval harness](../../crates/frost-interval/fuzz/README.md).

Use the root Makefile for build and verification tasks. `make help` lists
targets. Do not restore verification dispatcher scripts or add Python to the
build tooling. Shell helpers target Bash 3.2+ on macOS/Linux and follow the
Artagon shell-authoring guidance when available. Run `make shell-check` for
shell or Makefile changes, including the minimum Bash version available on the
host. Keep Cargo metadata parsing in recipes with `jq`, not Make expansion.

Add regression tests for changed semantics or a demonstrated risk. Prefer
standard-library differential tests, exhaustive small domains, comparison/drop
counts, deterministic barriers, and recorded failing property-test seeds.
Do not add timing assertions or sleeps to correctness tests. Map each changed
public obligation to asserting tests, as CRATES.md requires. Scaffolded catalog
records are `unreviewed`; mark a record `curated` only after reviewing its
contract, oracle, and scenario. Keep existing catalog IDs. Report coverage only
with its scope; never present a target, waiver, or catalog count as measured
coverage. A model must state
its domain, scheduler bound, dependency assumptions, and the production code it
executes; a passing model is not proof of unmodeled dependency internals.

Use the common benchmark support and native controls. Validate answers before
timing, run competing versions serially with identical compiler/profile flags,
and preserve raw samples and slower observations. Report measured workloads,
not universal speedups. Do not change adaptive thresholds on one machine's
timings alone. Keep allocation, construction, destruction, and thread startup
inside or outside timing consistently and document that choice.

Update public rustdoc, changelog, and design decisions when contracts change.
Keep historical evidence labeled as historical. Report commands actually run,
failures, unavailable tools, and remaining release gates accurately. Do not
publish a crate or invent maintainer/repository metadata as part of a code edit.
