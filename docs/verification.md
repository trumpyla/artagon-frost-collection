---
id: FROST-DOC-VERIFICATION
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# Verification scope and reproducible checks

Frost uses executable finite models, property tests, native concurrency tests,
and Miri checks. Optional Loom and Kani harnesses add independent verification
tools. A green unit-test run does not establish memory safety for every safe
caller, and a model of the publication policy does not establish the
correctness of arc-swap's implementation.

Use the root [Makefile](../Makefile) for current execution: `make check` is the
normal gate, `make verify` runs the broader host matrix, and `make embedded`,
`make doctest-codes`, `make miri`, `make miri-survey`, `make bounded`,
`make loom`, `make kani`, `make verus`, `make test-group-list`,
`make test-group`, `make nextest`, `make coverage`, `make coverage-gate`,
`make coverage-branch`, `make mutants`, `make fuzz-check`, `make fuzz-smoke`,
`make catalog`, `make catalog-inventory`, and `make integer-ab` are explicit
additional scopes. `make check` itself includes `make test-examples`,
`make zero-alloc`, `make compile-fail-check`, `make catalog`, and
`make catalog-inventory`; `make bench-footprint`, `make isolated-harnesses`,
and `make shell-check` run separately. `make help` lists the targets. The
[Phase `E4` gate record](#phase-e4-local-gate-record) gives the counts these
targets reported on one revision, and
[open and provisional status](#open-and-provisional-verification-status) lists
the lanes that have not run. The contributor guide describes
[tool prerequisites and shell checks](../CONTRIBUTING.md), while
[maintainer testing standards](maintainers/testing.md) and the
[Rust verification strategy report](research/reports/rust-verification-strategy.md)
define the coverage denominators, mutation triage rules, and gate tiers for
epic `frost-wou`.
Older reports retain the exact historical `scripts/verify*.sh` commands; those
dispatchers have been replaced by Make recipes. The current documentation-link
check uses Bash and the metadata recipes use `jq`, with no Python dependency.

The release report records which commands actually ran, their toolchain, and
their results. The presence of a harness, workflow, or proof annotation is not a
successful verification result. Do not describe an unavailable, unsupported,
timed-out, or partially explored check as passing.

The shared-storage and explicit Chunked integration retains its raw execution
evidence under `verification/archive/revision2-integration/` (its standalone narrative
validation report `docs/revision2-integration-validation.md` is archived in git
history). The subsequent
[GitHub import and Make checks](../verification/archive/revision2-integration/github-import-ci/README.md)
record the PR checkout's verification separately. Earlier integer validation
reports (`integer-output-validation.md`, `integer-validation.md`, archived in
git history) and logs under `verification/archive/results/` remain historical evidence
for their recorded source revisions.

### Historical optional-tool status

The Kani package's ordinary helper test passed with Rust 1.99.1 on
`x86_64-unknown-linux-gnu`; see the
[native helper log](../verification/archive/results/kani-native-smoke.log). Its isolated
lockfile records the tested dependency resolution. This is a native test result,
not a Kani proof result. The verifier command was unavailable
([log](../verification/archive/results/kani-availability.log)), and offline resolution
could not find Loom ([log](../verification/archive/results/loom-availability.log)).
Therefore that review did not execute the six symbolic Kani proofs or the two
Loom explorations. These historical logs do not establish a result for a later
checkout; record any fresh execution separately.

## Coverage map

| Target | What is executed | Domain or bound | What the result does not establish |
| --- | --- | --- | --- |
| `crates/frost-stored/tests/exhaustive_collections.rs`: ordered algebra | Actual public frozen-set constructors, iterators, folds, counts, and predicates | All 4,096 pairs of subsets of six ordered values; every consumed iterator prefix | Correctness for arbitrary sizes, arbitrary `Ord` implementations, or every galloping path |
| Same file: dense algebra | Actual public bitmap operations and full-word kernels | Six membership positions at word boundaries; eight logical lengths; all valid masks; independent clean/all-one input padding | Every possible multiword bitmap, every padding pattern, or every architecture |
| Same file: inline ownership | Actual `InlineVec` mutation, retention, spill, shrink, freeze, and thaw | All 7^5 operation traces at capacities 0 and 2; 33,614 traces total | Arbitrary capacities, arbitrary destructors, or panic behavior |
| `crates/frost-concurrent/tests/publication_model.rs` | The exact production `publication::update` loop | All modeled load/CAS orders for three one-shot writers, and a two-writer equal-value publication case | arc-swap internals, weak-memory behaviors inside a primitive, fairness, or unbounded writer progress |
| `crates/frost-integer/tests/integer_sets.rs` | Actual typed constructors, all 16 ordered storage pairs, all four materialized operations, counts, predicates, and cached bounds | All pairs of subsets of five boundary values for both unsigned widths: 32,768 input/representation combinations, plus generated, codec, sharing, and adversarial cases | Arbitrary codecs, every integer input, all allocations, or internals of the Roaring dependency |
| `crates/frost-integer/tests/integer_output.rs` and integer storage unit tests | Actual result planning, byte promotion, minimum/left limit inheritance, native equality, canonical Hash, policy-compatible sharing, and snapshot updates | All 16 input representation pairs and four forced outputs across four boundary windows; explicit budget/identity cases; endian/chunk regressions; exact Hasher event sequences | Minimal memory for every workload, bounded process memory, arbitrary codecs, or the complete dependency implementation |
| Integer Dense/Chunked unit regressions | Actual shared containers, saved iterator cursors, conversion kernels, and run visitors | Empty and maximum-code boundaries, overlapping-container reuse, partial Array/Bitmap/Full folds, and early breaks; six bounded cases also selected by `make miri` | Persistent-tree complexity, every container size or cursor position, or all allocator behavior |
| `crates/frost-concurrent/tests/concurrent.rs` (modules `concurrent/live.rs` and `concurrent/snapshot.rs`) | Actual snapshot wrapper and the real arc-swap dependency | Native regression histories, forced conflict/retry, and bounded concurrent writer workloads. `T-CONCURRENT-023`–`T-CONCURRENT-027` add a drop-counted guard that outlives the store, rejection of an equal value in a distinct allocation, one winner among racing conditional publications, and one forced `update` retry | Exhaustive operating-system schedules or a proof of the dependency |
| `crates/frost-stored/tests/inline_safety.rs` and `crates/frost-buf/tests/inline_buf.rs` under Miri | Actual unsafe inline storage through public APIs | Concrete ownership, alignment, zero-sized-value, partial-iterator, and panic paths | Soundness for every safe caller or a complete model of Rust's semantics |
| Three-operation inline test under Miri | Actual inline transitions and per-element ownership counters | All 7^3 traces at capacities 0 and 2; 686 traces total | The larger native five-operation domain, arbitrary capacities, or every unwind path |
| `crates/frost-concurrent/verification/loom` | The production `publication::update` retry loop and `publication::publish_if_current` ownership policy with Loom-instrumented synchronization. The model store is a Loom mutex that holds Loom `Arc` version handles | Six models: two and three one-shot incrementing writers (`T-LIB-031`, `T-LIB-030`), conditional publication race (`T-LIB-110`), equal-value distinct-allocation rejection (`T-LIB-109`), update retry under contention (`T-LIB-112`), and reader survival across store drop (`T-LIB-111`); no preemption, permutation, or duration truncation | arc-swap's pointer publication, memory ordering, reference counting, reclamation, or lock-free progress. The std tests in `crates/frost-concurrent/tests/concurrent/snapshot.rs` run the real `arc_swap` store |
| `crates/frost-buf/verification/kani`, `crates/frost-domain/verification/kani`, `crates/frost-stored/verification/kani`, `crates/frost-adapters/verification/kani`, and `crates/frost-integer/verification/kani` | Public `InlineBuf` (`frost-buf`), value domains (`frost-domain`), stored collections (`frost-stored`), and dense adapters (`frost-adapters`) under `#![forbid(unsafe_code)]`; for `frost-integer`, the production ranked-storage arithmetic file `ranked_math.rs`, included by path | Bounded harnesses across the isolated Kani packages, described below | Unbounded collection correctness, arbitrary callbacks/destructors, or concurrent memory ordering |
| `crates/frost-stored/tests/api_contracts.rs` | Public `MutableVec`, `MutableOrderedMap` entries/ranges/iterators, and generic `MapInsert`/`MapRemove`/`LookupRef` capabilities | Five initial vectors across all 16^3 three-step traces (20,480 traces); deterministic `usize::MAX` reservation overflow; 8-element non-`Clone` partial drain drop counters; explicit key-representative tags and lazy callback counters ([obligations](../verification/crate-standards-validation/api-contracts.md)) | Arbitrary trace lengths, allocator OOM behavior, panic unwinding, or unexercised families |
| `crates/frost-integer/fuzz` (`make fuzz-check`, `make fuzz-smoke`) | Public `MutableOrderedSet`, `FrozenOrderedSet`, `MutableOrderedMap`, `FrozenOrderedMap`, and `FrozenIntSet<i32>` across all five `IntSetPolicy` modes | Deterministic seed-corpus and boundary replay on stable 1.99.1 plus coverage-guided `libFuzzer` runs on `nightly-2026-11-08` against `BTreeMap`/`BTreeSet` and `Hasher` event-stream oracles | Exhaustive proof over unbounded inputs or non-instrumented target architectures |
| `crates/frost-collections/tests/zero_alloc_queries.rs` and `interval_zero_alloc.rs` (`make zero-alloc`, which also runs the `frost-interval` `int_bridge` test) | Borrowed query hot paths of the stored, hashed, adaptive, inline, encoded, ranked, bimap, domain, and interval families, counted by the pinned `stats_alloc` global allocator wrapper | `186 + 12` enumerated hot paths. Each runs once to warm up and then 50 measured times, in debug and in `--release`; each measured run must report zero allocations and zero reallocations. A fresh-allocation control and a reallocation control prove that the assertion rejects both | Materializing reads (`depth()`, `intervals()`, conversions), construction, paths that are not enumerated, or timing |
| `crates/frost-collections/tests/footprint_bounds.rs` (`make bench-footprint`) | Exact `FrozenIntSet<u64>` payload bytes, zero rank bytes, the dense-cap boundary, and the `FrozenIntervalSet` retain bound from the binding footprint table | Three tests on fixed-seed, fixed-layout workloads. Each bound is checked below, at, and above its inclusive limit, in debug and in `--release` | Footprint of other families, allocator overhead, process memory, or arbitrary workloads |
| [`scripts/check-compile-fail.sh`](../scripts/check-compile-fail.sh) over the downstream crates in `crates/frost-collections/verification/` (`make compile-fail-check`) | Negative compile probes graded from structured `rustc` JSON: exact Cargo target, relative path, error code, and `TARGET` marker | 134 probes in 180 scheduled runs across feature profiles, with 15 compiling positive siblings, 1 decoy, 3 `unexpected_cfgs` gates, 3 dep-info inventory checks, and 4 dependency-graph checks | That every forbidden use has a probe. One probe shows one rejection at one site with the pinned compiler |
| `crates/frost-collections/examples/` (`make test-examples`) | The 13 facade examples, compiled with their required features and run as tests | 13 example targets, including the exact `interval_readme_scenario` test of `examples/interval.rs` | Behavior outside the scripted scenarios |
| `verification/shell/*.bats` (`make shell-check`) | The repository shell scripts and Make recipes | 175 Bats cases on Bash 5, and the same 175 on Bash 3.2 (`make SHELL=/bin/bash shell-check`) | The Rust results that those scripts report, or shells that were not run |

The ordinary tests and the standalone Kani property helpers are executable
without installing Loom or Kani. The optional Loom and Kani packages are
isolated from the main dependency graph. Installing a verifier must not change
the crate's runtime dependencies or supported Rust version.

## Finite exhaustive collection checks

Run from the repository root:

```sh
make bounded
```

This target also runs the snapshot retry model and the ordinary Kani property
helpers. Those native helper tests do not invoke a symbolic verifier.

The ordered-set oracle encodes membership in a six-bit integer. It independently
specifies union, intersection, difference, symmetric difference, subset,
superset, and disjointness with Boolean operations. For each resulting iterator,
the test checks every possible already-consumed prefix, the remaining sequence,
`size_hint` bounds, specialized `count` and `fold`, and repeated exhaustion.
This gives complete input coverage for that finite domain; the larger generated
and adversarial tests cover shapes that six-element sets cannot reach.

The bitmap domain places independent membership bits at positions
`0`, `W-1`, `W`, `W+1`, `2W-1`, and `2W`, where `W = usize::BITS`. Logical lengths
are `0`, `1`, `W-1`, `W`, `W+1`, `2W-1`, `2W`, and `2W+1`. There are 129 valid
length/membership configurations. Every pair is checked with four independent
choices of clean or all-one trailing padding: 66,564 input cases. These cases
exercise empty, one-word, two-word, and multiword paths. Result enumeration,
cardinality, logical universe, and the underlying backend's sanitized padding
must agree with the independent membership oracle.

The inline test uses non-`Clone` values with individually tracked ownership.
Its seven operations are push-zero, push-one, pop, remove-first, retain-zero,
freeze/thaw, and shrink. After every transition, a plain sequence model checks
the contents and a per-element counter checks that every removed element was
dropped once and every retained element remains alive. Final destruction checks
all remaining owners. The separate panic regressions cover unwinding behavior.

## Snapshot retry model

The retry model runs as part of `make bounded`.

Both the real store and the model call
[`crates/frost-concurrent/src/concurrent/publication.rs`](../crates/frost-concurrent/src/concurrent/publication.rs). The test
includes that file directly; it does not maintain a second copy of the retry
algorithm. Only the atomic store is replaced.

Each worker runs the production loop on a real thread. Channels stop it before
each modeled load or CAS. A deterministic scheduler chooses the next enabled
atomic operation, executes it, and lets that worker run its pure local work
until the next atomic boundary. The explorer replays every alternative enabled
choice at each prefix. Local derivation and return steps do not access shared
model state, so collapsing those steps preserves the modeled outcomes.

The three writers use noncommuting transformations `4*x + 1`, `4*x + 2`, and
`4*x + 3`. The successful commit order therefore determines a distinct serial
result. Every run checks that each writer commits exactly once, derives once
per attempt, returns its own displaced version, and produces that serial
result. Another case includes a publication that preserves the value while
changing version identity. Native wrapper tests independently check the real
pointer-identity contract. The tests also require the exact number of terminal
schedules: 198 for three writers and six for two writers. These independent
expected counts detect accidental pruning in the explorer.

### Trusted primitive and finite bounds

The model assumes all of the following:

1. A load returns a coherent immutable version handle.
2. CAS compares handle identity in one atomic step. On success it publishes the
   candidate and returns the displaced handle. On failure it leaves the store
   unchanged and returns the candidate plus the version observed by that CAS.
3. A retained handle stays valid and its identity is not reused while live.
4. Derivation terminates, has no shared side effects, and does not panic.
5. Each of the two or three writers performs exactly one successful update;
   no other writer or unconditional publication exists in the model.

Under these assumptions, a failed attempt observes another successful commit.
For `n` one-shot writers there are at most `n(n-1)/2` failed attempts, `n`
successful attempts, and `n` initial loads. The scheduler asserts the resulting
bound of `n + n(n+1)/2` atomic steps: at most nine for three writers. An exceeded
bound fails the test; it is not a cutoff that silently discards paths.

The expected handle may become stale immediately after any load or failed CAS.
The scheduler allows another writer between that observation and the next CAS.
The model proves no fairness or starvation property for an unbounded workload.
Allocation, callback execution, destruction, and the dependency's internal
progress properties remain outside this model.

### Optional Loom lane

```sh
make loom
```

This isolated package pins Loom 0.7.3 and includes the production file
[`publication.rs`](../crates/frost-concurrent/src/concurrent/publication.rs)
by path. That file holds the retry loop (`publication::update`) and the
conditional-publication ownership policy (`publication::publish_if_current`)
behind the crate-private `VersionHandle` trait. `SnapshotStore` and the Loom
model both call those two functions, so the model runs the production policy
and not a copy.

The trusted store is the only replaced part. `ModelStore` holds its current
version behind `loom::sync::Mutex`, so each load, swap, and compare-and-swap is
one atomic step. Version handles are `loom::sync::Arc`: Loom explores every
order of their clones and drops, and fails an execution that leaks one. A model
guard is an owned handle, which is the form a production guard can always fall
back to.

`make loom` runs six models:

| Catalog ID | Model | Threads | What every explored schedule must show |
| --- | --- | ---: | --- |
| `T-LIB-031`, `T-LIB-030` | Two and three one-shot incrementing writers | 3, 4 | The final value and identity equal the writer count, and the set of displaced versions is complete: no lost update |
| `T-LIB-110` | Conditional publication race | 3 | Two `publish_if_current` writers from one loaded version have exactly one winner. The winner receives the displaced version; the loser receives its own input back, undropped, with the published version |
| `T-LIB-109` | Equal-value distinct-allocation rejection | 3 | An equal value in an allocation that the store never held does not match the current version, in any order with an unconditional publication of an equal value. The candidate returns undropped |
| `T-LIB-112` | Update retry under contention | 3 | `update` against a concurrent `publish` returns the version it displaced. A rejected candidate is dropped once and is never published; each version is released once. The run also asserts that both commit orders, including a forced retry, were reached |
| `T-LIB-111` | Reader survival across store drop | 2 | A loaded version stays intact after the store is dropped on either thread and is released once. The run also asserts that both the old and the new version were read |

The thread column is the model's `max_threads`, which counts the main thread.
It is not a preemption bound. The builder explicitly clears permutation,
duration, preemption, and checkpoint limits inherited from the environment.
Its 256-branch ceiling is a failure condition if exceeded. Do not lower the
exploration coverage to obtain a green release check. The Make target uses the
isolated package's committed lockfile with `--locked` and `--release`; preserve
that dependency resolution with the recorded result.

Loom can only observe operations implemented using its instrumented types.
Merely running ordinary `std` atomics or arc-swap under `loom::model` would not
verify those operations. This harness deliberately claims coverage of the
publication policy under an atomic-store assumption: it does not verify
arc-swap's memory ordering, reference counting, or reclamation. The real
`arc_swap` store is exercised by the std tests in
[`crates/frost-concurrent/tests/concurrent/snapshot.rs`](../crates/frost-concurrent/tests/concurrent/snapshot.rs),
including the counterparts `T-CONCURRENT-023`–`T-CONCURRENT-027` of the four
newer models; those tests run native schedules and are not exhaustive. See the
[Loom documentation][loom] and [builder controls][loom-builder].

## Unsafe storage under Miri

The only runtime module allowed to use `unsafe` is
[`crates/frost-buf/src/buf.rs`](../crates/frost-buf/src/buf.rs). Its invariant is that an
inline buffer owns exactly the initialized prefix, and an owning iterator owns
exactly its remaining contiguous range. Moving storage must transfer that
ownership before any destructor can run.

The default diagnostic nightly is `nightly-2026-11-08`. Install its components,
then run the complete ownership target:

```sh
rustup toolchain install nightly-2026-11-08 --component miri --component rust-src
cargo +nightly-2026-11-08 miri setup
make miri
```

The `inline_ownership_exhausts_three_operation_traces` test is also an ordinary native test.
It uses the same ownership-checking helper as the five-operation test, crosses
the capacity-two spill boundary, and keeps interpreter runtime manageable. The
five-operation test remains unchanged and is not silently reduced under Miri.

The same Make target includes a separate 32-bit arithmetic and alignment lane:
alloc-only `int-set` on `i686-unknown-linux-gnu` with strict provenance. Its four
`integer_sets` tests selected by `dense_` execute constructors and operations near
signed zero, `u64::MAX`, and distant dense windows. They verify checked rejection
of a full-width dense allocation before narrowing to the 32-bit address size.
They are not exhaustive over all 64-bit inputs. Historical revision-2 Miri
evidence lives under `verification/archive/revision2-integration/` (the standalone
`docs/revision2-integration-validation.md` report is archived in git history);
later Make-based results belong in the separate
[GitHub import record](../verification/archive/revision2-integration/github-import-ci/README.md).

The earlier integration review's complete `scripts/verify.sh miri` gate passed using the
installed `nightly` alias for that dated toolchain; see the
[historical Miri log](../verification/archive/results/miri-current.log). Strict-provenance
Stacked Borrows passed 37 cases across `core_review`, `families`, and
`inline_safety`, excluding two named random-operation cases. Strict-provenance
Tree Borrows passed all 12 inline-safety cases again and the separately named
686-trace ownership test. The same gate also passed 51 native nightly doctests;
those doctests are compiler checks, not Miri executions.

The current target also runs two private conversion unit tests and selected
public output tests on the 32-bit Miri target. The conversion test instantiates
the same private chunking function with small chunks to exercise splitting
without allocating an 8 MiB scratch buffer in the interpreter. Native tests keep
the production-sized path and the explicit greater-than-8-MiB result-budget case.
Six additional bounded Dense/Chunked regressions cover saved fold cursors,
full-container runs and early breaks, unchanged overlapping allocations,
Dense-to-Chunked boundaries, empty Dense deletion, and maximum-code endpoints.
Selected Miri names and executed counts belong in the corresponding execution
record; large native-only or unselected cases are not counted as Miri passes.

The complete early-survey planner matrix runs as 88 separate 32-bit Miri
processes: eleven unchanged input shapes, both word widths, and four policies.
`make miri` includes `make miri-survey`; the latter can also run alone and uses
`MIRI_SURVEY_JOBS=4` by default. The original single-process matrix exhausted
the interpreter's simulated 32-bit address space: Miri does not reuse stack
addresses. Fresh processes retain every original input and comparison without
disabling validation. Native tests always execute the complete matrix in one
test, including the aggregate assertion that every automatic backend is chosen.
The test accepts the fixed shape-width-policy selector only under `cfg(miri)`;
the Make recipe forwards only that selector into the isolated interpreter.
See the historical integer-optimizations merge review (archived in git history)
and the
[Miri flag documentation](https://github.com/rust-lang/miri/blob/master/README.md#miri--z-flags-and-environment-variables).

Keep alignment, validity, aliasing, race, and leak checks enabled. If the target
or toolchain rejects an operation, record the unsupported check and investigate;
do not disable validation and report an equivalent result. Additional Miri seeds
or Tree Borrows runs can find different issues, but must be identified separately
in the results. A normal unit-test pass is not evidence of a Miri pass.

Miri detects violations on executed paths. Its own documentation explicitly
distinguishes that from a proof of soundness and describes incomplete concurrent
schedule and weak-memory exploration. See the [official Miri guide][miri].

## Embedded integer ownership branches

Install both default bare-metal targets and `llvm-tools-preview` (for bundled
`llvm-nm` and `llvm-readobj` used by `scripts/check-embedded-link.sh`), then run:

```sh
rustup component add llvm-tools-preview
rustup target add thumbv7em-none-eabihf thumbv6m-none-eabi
make embedded
```

The integer profile uses `Arc` on targets with pointer-width atomics and `Rc`
otherwise. The first target exercises the Arc branch; `thumbv6m-none-eabi`
exercises the Rc branch that an unconditional `alloc::sync::Arc` import would
break. The Make target also builds core-only and the alloc-compatible integration
set on `thumbv7em-none-eabihf`. These are compilation checks, not embedded-hardware
execution. Neither target replaces isolated host feature checks.

## Optional Kani proofs

The workspace has nine isolated Kani packages under
`crates/<crate>/verification/kani`. The stored-set and dense-bitset harnesses
call the production APIs. Their reference masks describe the expected members
independently of the implementation.
The integer package includes the production arithmetic file
`crates/frost-integer/src/integer/storage/ranked_math.rs` by path.
Its `bitmap_run_end_no_wrap` harness checks the run-end formula used by the
dense and chunked run visitors. The visitors' private code is outside that proof.

| Package / Harness | Symbolic domain | Assertions and checks | Unwind limit |
| --- | --- | --- | --- |
| `frost-stored`: `ordered_set_algebra_union`, `ordered_set_algebra_symmetric_difference` (two harnesses) | Two symbolic four-bit masks select fixed-size operands (256 subset pairs) | Union and symmetric difference each yield the expected ascending members and counts | 9 |
| `frost-stored`: `ordered_set_algebra_intersection`, `ordered_set_algebra_difference` (two harnesses) | Each enumerates all 64 concrete pairs of three-key subsets | Each iterator and its length agree with the corresponding mask operation | 9 |
| `frost-stored`: `ordered_set_algebra_relations` | All 64 concrete pairs of three-key subsets | Subset, superset and disjointness agree with the masks | 9 |
| `frost-stored`: `sorted_constructor_preserves_or_rejects_input` | Four arbitrary bytes, length 0 through 4 | Accept exactly strict ascending inputs; preserve accepted or rejected input; report first invalid adjacent pair | 16 |
| `frost-buf`: `inline_prefix_preserved` | Five arbitrary operation bytes and five arbitrary value bytes, capacity 3 | Push rejection, pop, truncate, mutable access, initialized prefix, length, and full-state invariants | 16 |
| `frost-buf`: `inline_transfer_drops_each_owner_once` | Length and consumed count 0 through 3, arbitrary front/back choices, heap/iterator transfer | Every original owner is destroyed exactly once; source ownership becomes empty | 16 |
| `frost-buf`: `inline_zero_capacity` | Capacity zero | Rejected push, empty pop/slice/iterator, and empty heap transfer | 4 |
| `frost-adapters`: `dense_padding_union`, `dense_padding_intersection`, `dense_padding_difference`, `dense_padding_symmetric_difference` (four harnesses) | Each selects one of 25 length pairs (0 through 4 per operand) and two arbitrary machine words. Each length selects a fixed-size bitset. | Each operation checks its logical universe, ascending members, count, cardinality and raw result padding | 7 |
| `frost-adapters`: `dense_padding_relations` | The same symbolic pair of lengths and words | Subset, superset and disjointness agree with scalar membership masks | 7 |
| `frost-stored`: `set_laws::ordered_{union,symmetric_difference}_refines_the_representative_rule` (two harnesses) | Every pair of subsets of three keys, symbolic masks, fixed distinct labels per operand | `SET-REP` refinement: the label stored per key in the real result equals the reference rule on the operands; keys strictly ascending | 8 |
| `frost-stored`: `set_laws::ordered_{intersection,difference}_refines_the_representative_rule` (two harnesses) | The same 64 pairs, enumerated concretely inside the model checker | The same assertions. Only the merge strategy runs at this size | 9 |
| `frost-stored`: `set_laws::nested_ordered_union_keeps_the_first_representative` | Every triple of subsets of three keys, symbolic masks, fixed distinct labels | Both groupings, with materialized intermediate frozen sets, select the objects the reference selects left to right | 8 |
| `frost-domain`: `signed_i32_word_codec`, `nonzero_i8_word_codec`, `not_nan_f32_codec` (three harnesses) | Symbolic `i32`, `NonZeroI8`, and non-NaN `f32` values | Order-preserving `WordCodec` round-trip, canonical decode, and `-0.0 -> 0.0` normalization | 1 |
| `frost-domain`: `cut_canonicalize_subrange` | Symbolic `SubRange(0..=10)` cuts (`Discrete`, `Lower = Least`, `Upper = NoGreatest`) | Maximal upper cut canonicalization (`Cut::Above(10) -> Cut::Top`), absence of `Cut::Above`, idempotence, `le_below`/`ge_above` comparison preservation, and `Interval::closed(0, 10)` membership | 4 |
| `frost-domain`: `interval_u8_allen_laws`, `temporal_duration_max_boundary`, `scoped_empty_mismatch` (three harnesses) | Symbolic `u8` intervals, `Duration::MAX`/`+1ns` boundaries, and `Scoped` pairs | Allen converse/symmetry laws, non-wrapping `AffineDomain` bounds, and pre-shortcut scope mismatch rejection | 1 |
| `frost-integer`: `array_bytes_64_bit`, `array_bytes_32_bit`, `array_cap_boundaries_both_widths` (three harnesses) | Symbolic `u64` element count and `u16` element size against `isize::MAX` of a 64-bit and of a 32-bit target; 32 representative concrete element sizes (including all powers of two up to `32,768` and `u16::MAX`) for exact cap boundaries | `array_bytes` is the exact product at or below the allocation limit, else `None`; the largest legal count, one less, and one more | 34 for `array_cap_boundaries_both_widths`; 1 otherwise |
| `frost-integer`: `add_bytes_checked` | Symbolic byte counts and stage parts for both allocation limits; the longest stage has eight parts | `add_bytes` never wraps and never exceeds the limit; the budget clamp is bounded; a stage sum is exact or `None` and monotone; the stage selections of the five-stage ledger nest | 10 |
| `frost-integer`: `dense_rank_width`, `dense_window_covers`, `dense_local_rank`, `superblock_floor` (four harnesses) | Symbolic member counts, word counts, window bounds, 64-bit words, and bit positions | Dense rank width, aligned window coverage, local rank equal to a naive count of lower bits (a reference model), and 8-word superblock floors | 65 for `dense_local_rank`; 1 otherwise |
| `frost-integer`: `bitmap_run_end_no_wrap` | Symbolic block, start bit, and run length inside one 64-bit word | The run end `lo + (run_len - 1)` cannot overflow, including at `u64::MAX`. This is the model harness named above | 1 |
| `frost-integer`: `chunk_kinds`, `census_totals`, `chunked_prices` (three harnesses) | Symbolic member counts, chunk census, node shape, and both allocation limits | Container shapes switch at 4,097 and 65,536 members; the census accounts for every member and container once; chunked directory, storage, and rank prices are exact | 4 for `census_totals`; 1 otherwise |
| `frost-integer`: `auto_choice`, `least_minimum` (two harnesses) | Symbolic candidate prices, each present or absent | `auto()` returns an eligible candidate, or `None` exactly when none is eligible; `least` is the minimum of its present arguments | 4 for `least_minimum`; 1 otherwise |
| `frost-integer`: `succinct::layout_rejects_above_u32_max_without_allocating`, `succinct::small_rank_select_clamps_and_obeys_counted_bounds`, `succinct::elias_fano_extreme_span_preserves_rank_and_selection` (three harnesses) | Symbolic `u64` universe length; 9 concrete `(len, word)` bitsets with symbolic `usize` probe and `u8` index; 8 concrete extreme `u64` bases with symbolic `u64` query | `RankSelectLayout` caps above `u32::MAX`; counted rank/select clamp probes and stay within 9/20 array reads; Elias-Fano rank/select/`next_geq` agree across extreme 64-bit spans | 2 for layout; 16 otherwise |
| `frost-interval`: `four_bit_prefix_mask_and_errors`, `longest_match_and_compiled_lookup_agree`, `touching_discrete_spans_coalesce` (three harnesses) | Symbolic 4-bit address/prefix length; 8 concrete LPM tables with symbolic `u8` query; 16 concrete `(start, length)` touching spans with symbolic `u8` query | Canonical masking/errors; LPM lookup agrees with compiled interval set/map; touching discrete spans coalesce into one closed interval | 2, 16, 8 |
| `frost-trie`: `utf8_ends_on_character_boundaries`, `small_binary_trie_matches_prefix_oracle` (two harnesses) | All 16 concrete UTF-8 subsets with symbolic 5-way query; concrete empty/non-empty binary tries with symbolic `[u8; 2]` query | Prefix results stay on UTF-8 character boundaries; binary trie longest-prefix, exact get, and prefix count match oracle | 20, 12 |
| `frost-mphf`: `three_key_bijection_exact_reads_and_duplicate_rejection` | All 16 concrete `(a, b)` pairs in `0..4 x 0..4` (`[a, b, 9]`) across queries `0..=10` | Duplicate inputs return owned input with earliest `(first, second)`; distinct keys form a bijection and exact set/map reads | 24 |
| `frost-filter`: `three_key_xor8_has_no_false_negatives`, `three_key_binary_fuse8_has_no_false_negatives`, `three_key_blocked_bloom_has_no_false_negatives`, `empty_filters_reject_every_query` (four harnesses) | All 16 concrete `(a, b)` pairs in `0..4 x 0..4` (`[a, b, 9]`) per filter family; symbolic `u8` query against empty filters | Zero false negatives, exact distinct count, valid FP bound, and owned input preservation on retry exhaustion; empty filters reject every query | 48, 36, 16, 8 |

Kani also checks the supported classes of memory errors, panics, and arithmetic
errors in the explored program. The inline destruction harness uses a bounded
nonpanicking destructor; panic/unwind ownership is covered separately by native
and Miri tests. The dense proof domain is intentionally small; word-boundary and
longer kernels remain covered by the executable exhaustive and property suites.

The verifier is installed separately according to the [Kani installation
guide][kani-install]. Run the native property helpers first, then the verifier:

```sh
make bounded
make kani
```

The first target includes a check that the property helpers compile and execute
against the real implementations. It does not exercise `kani::any`, the proof
attributes, or symbolic verification. A release requires a separate solver
result for every harness. The nine packages declare 53 in total (7 domain,
3 buf, 11 stored, 5 adapters, 17 integer, 3 interval, 2 trie, 1 mphf and
4 filter). Use `make kani KANI_CRATE=frost-stored` to select one package.

As reviewed on 2026-11-09, Kani 0.68.0 is the published release and uses its own
nightly compiler dated 2026-08-21. This crate requires Rust 1.99.1. Compatibility
of that verifier/compiler with this package must be established by running it;
the ordinary Rust toolchain's success does not establish compatibility. The
review environment did not initially have Kani or its solver installed. Do not
lower `rust-version`, remove checks, or describe a blocked verifier run as a
successful proof. See the [Kani release notes][kani-releases].

### Recorded run, 2026-11-13

Kani 0.68.0 with its bundled `nightly-2026-08-21` (rustc `1.100.0-nightly`)
compiled this edition-2024 package, which settles the compatibility question
above for that release. Each harness ran alone on a 4-CPU, 15 GB Linux host.
Memory is the peak resident size of the `cbmc` process, sampled every two
seconds.

| Harness | Result | Time | Peak memory |
| --- | --- | ---: | ---: |
| `ordered_set_algebra` | **Not verified**: stopped at 1,500 s, still in symbolic execution | — | 10.3 GB |
| `sorted_constructor_preserves_or_rejects_input` | Verified | 12 s | 0.8 GB |
| `inline_prefix_preserved` | Verified | 6 s | 0.3 GB |
| `inline_transfer_drops_each_owner_once` | Verified | 121 s | 9.9 GB |
| `inline_zero_capacity` | Verified | under 1 s | not sampled |
| `dense_padding_does_not_create_members` | **Not verified**: stopped at 420 s | — | 4.6 GB at stop |
| `set_laws::ordered_union_refines_the_representative_rule` | Verified | 19 s | 0.6 GB |
| `set_laws::ordered_symmetric_difference_refines_the_representative_rule` | Verified | 126 s | 3.0 GB |
| `set_laws::ordered_intersection_refines_the_representative_rule` | Verified | 393 s | 4.2 GB |
| `set_laws::ordered_difference_refines_the_representative_rule` | Verified | 428 s | 4.3 GB |
| `set_laws::nested_ordered_union_keeps_the_first_representative` | Verified | 129 s | 2.2 GB |

On 2026-11-14, after the Kani package moved to the historical
`crates/frost-collections-core/verification/kani` location (later split into
`frost-buf`, `frost-stored`, and `frost-adapters` alongside `frost-domain`
under `Layout F1a`) and began depending on the
core package, the nine harnesses listed as verified were run again, one at a
time on the same host, and all nine verified with the same check counts.
The intersection and difference harnesses took 440 s and 478 s, about 12%
longer than in the table, while other work ran on the host; the others were
within 6% of the table in time and peak memory. The two harnesses that did
not finish were not re-run.

`make kani` therefore does not pass on that host: two harnesses that predate the
`set_laws` module do not finish, and the repository records no earlier solver
run of them, only native helper runs. They
build a `Vec` whose length depends on a symbolic value; the `set_laws` harnesses
ran out of memory the same way until each operand mask was dispatched to an
allocation of fixed size. `inline_transfer_drops_each_owner_once` needs most of
the host's memory, so the harnesses cannot run in parallel there.

Limits of the `set_laws` results:

- Three keys. Intersection and difference pick a seeking strategy only when one
  operand is at least 32 times longer than the other, so only their merge
  strategy is covered.
- Intersection and difference enumerate the 64 mask pairs concretely. With
  symbolic masks the verifier explored the seeking strategies and ran out of
  memory.
- Nested intersection has no Kani harness; it would cost about eight times the
  intersection harness per operation. The native test
  `set_laws::tests::representative_helpers_execute_against_production_code` and
  the finite models cover it.
- The union harness was also run against a deliberately wrong reference that
  prefers the right operand, and failed as expected at the refinement
  assertion.

### Stored and adapter proof split (`frost-k4n`)

Commit `833cf6b1` introduced fixed-size operand allocations. The stored
harness still checked 25 cardinality pairs and 11 operations in one formula.
The adapter harness checked 49 length pairs and four materialized results in
one formula.

On `main` at `914307d7`, CI run `48334982395`, job `148413445081`, used Kani
0.68.0 and CBMC 6.11.0. All seven domain harnesses, all three buf harnesses
and the stored sorted-constructor harness passed. CBMC spent **41m15s** on
`ordered_set_algebra` before the 45-minute job timed out.

The five stored algebra harnesses and five adapter padding harnesses above
split those formulas. The native tests still exercise all 256 ordered subset
pairs and all 49 bitset length pairs.

Live Kani `0.68.0` / CBMC `6.11.0` CI runs on `2026-12-09` recorded:

- Run `48399396611` (`71dae80`): `frost-domain` `7/7` PASS (`40s`), `frost-buf`
  `3/3` PASS (`3m10s`), and `frost-stored` `10/10` PASS (`43m16s`).
- Run `48413117080` (`a965170`, after splitting `ordered_set_algebra_union` and
  `ordered_set_algebra_symmetric_difference`): `frost-domain` `7/7` PASS
  (`43s`), `frost-buf` `3/3` PASS (`3m42s`), and `frost-stored` `11/11` PASS
  (`38m31s`).

By maintainer decision of `2026-12-09` ([design decisions](design/decisions.md#ci-proof-and-nightly-verification-policy-2026-12-09)),
the manually dispatched [`proofs.yml` workflow](../.github/workflows/proofs.yml)
defaults to only the fast verified crates (`frost-domain` and `frost-buf`,
`timeout-minutes: 15`, ~4 minutes total), while the seven slow SAT-heavy crates
(`frost-stored`, `frost-adapters`, `frost-integer`, `frost-interval`,
`frost-trie`, `frost-mphf`, `frost-filter`) run only when explicitly opted in
via `include-slow-crates: true` (`default: false`, `timeout-minutes: 45`). The
same decision removed the automatic daily `schedule` (`cron`) trigger from
[`.github/workflows/verification.yml`](../.github/workflows/verification.yml),
keeping `nightly-ownership`, `nightly-mutation`, and `nightly-deep-verification`
strictly manual `workflow_dispatch` (`tier: nightly` / `tier: release`) while
preserving the Tier 1 PR checks on `pull_request`.

Every harness outside `frost-integer` states an unwind limit; nine of the
seventeen `frost-integer` harnesses use the package default. Each package
defaults to one iteration so newly added loops cannot silently receive an
arbitrary generous bound. Keep unwinding assertions enabled. If a bound fails, inspect why, increase
it only to cover the intended finite execution, and rerun. Never disable
unwinding assertions to turn an incomplete analysis into a green result. See
[Kani's bounded-proof and loop-unwinding explanation][kani-unwind].

## Spec-level Verus proofs

[`crates/frost-core/verification/verus`](../crates/frost-core/verification/verus/README.md) proves algebra laws for
their reference definitions over vstd's finite `Set`, `Map` and `Seq` and over
natural-number counts. It is not a Cargo package and does not link to Frost, so
it says nothing about Frost code; the Kani `set_laws` harnesses are the bounded
link between the two for ordered sets. `make verus` checks that the installed
release is `VERUS_VERSION` and verifies the file. The pinned release,
0.2026.11.02.8bf68ee, is built against Rust 1.99.1.

## Source coverage, mutation testing, and gate tiers

Source coverage and mutation score complement finite models and property tests;
neither metric replaces public API semantic obligations. See
[`verification/coverage/README.md`](../verification/coverage/README.md),
[`verification/mutation/README.md`](../verification/mutation/README.md), and
[maintainer testing standards](maintainers/testing.md) for the complete rules.

### Observed coverage baseline, portable floor, and scoped ratchet

The pre-split baseline observation at commit
`6ab0918dbbf655894d8d3176b81091bd28899c5f` on `aarch64-apple-darwin` (Rust
`1.99.1`, `cargo-llvm-cov 0.9.1`, `--all-features`, excluding `tests/`,
`benches/`, `examples/`, and `verification/` from the denominator) is recorded
in [`verification/crate-standards-validation/baseline-coverage.json`](../verification/crate-standards-validation/baseline-coverage.json).
That historical `6ab0918` measurement used
`--ignore-filename-regex '(^|/)(tests|benches|examples|verification)/'`. The
live workspace [`Makefile`](../Makefile) uses `--workspace` with
`COVERAGE_IGNORE_REGEX` set to
`(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`,
filtering `crates/*/src/**/*.rs` by file path. Both give a **file-scoped
library-source denominator** that includes inline `#[cfg(test)]` modules inside
`src/` (such as unit tests in `crates/frost-integer/src/integer/**`),
not test-free production code. Custom `harness = false` benchmark targets in
`benches/` do not run during default `cargo llvm-cov` execution.

- **Lines (`6ab0918` baseline)**: `7,089 / 9,183` (`77.197%`)
- **Functions (`6ab0918` baseline)**: `1,343 / 1,894` (`70.908%`)
- **Regions (`6ab0918` baseline)**: `11,067 / 14,230` (`77.772%`)
- **Instantiations (`6ab0918` baseline)**: `5,434 / 8,602` (`63.171%`, report-only; not gated)
- **Same-scope observation with `crates/frost-stored/tests/api_contracts.rs`**
  ([`after-coverage.json`](../verification/crate-standards-validation/after-coverage.json)):
  `79.157%` lines (`7,269 / 9,183`), `73.759%` functions (`1,397 / 1,894`), and
  `79.431%` regions (`11,303 / 14,230`) on `aarch64-apple-darwin` (still below
  the `90% / 85% / 90%` target).
- **Unmeasured in baseline**: `x86_64-unknown-linux-gnu` Linux baseline (not
  proven by macOS), branch coverage (`0 / 0` on stable `1.99.1`; requires
  `make coverage-branch` with `+nightly-2026-11-08 --branch`; target provisional
  until first measurement), MC/DC, doctest coverage, isolated feature-profile
  coverage, mutation score, and complete public API obligation coverage.

`make coverage-gate` enforces two distinct checks and always writes both
`target/coverage/source-summary.json` and `target/coverage/scope-metadata.json`:
1. A **portable integer adoption floor** (`--fail-under-lines 77`,
   `--fail-under-functions 70`, `--fail-under-regions 77`), which is below the
   `aarch64-apple-darwin` baseline (`77.197% / 70.908% / 77.772%`) and runs
   across host targets including `ubuntu-latest` in
   [`.github/workflows/verification.yml`](../.github/workflows/verification.yml).
2. A **scoped exact non-regression ratchet** when the host target
   (`aarch64-apple-darwin`), compiler (`rustc 1.99.1`), coverage tool
   (`cargo-llvm-cov 0.9.3`), and live workspace exclusion regex
   (`(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`)
   all match the pinned ratchet scope, comparing against
   [`verification/crate-standards-validation/baseline-coverage.json`](../verification/crate-standards-validation/baseline-coverage.json).

Reorganization epic `frost-wlt` closed on 2026-11-14. Under maintainer decision
`A1` (`2026-12-09`), issue `frost-c7b` updated the pinned tool to
`cargo-llvm-cov 0.9.3` and re-recorded
[`baseline-coverage.json`](../verification/crate-standards-validation/baseline-coverage.json)
on `aarch64-apple-darwin` at Phase `E6` revision `278c8413` (`143` instrumented
library files across `12` library crates,
`ratchet_mode = "scoped_exact_ratchet_enforced"`, `exit 0`):

- **Lines (`278c8413` Layout F1a baseline)**: `25,198 / 28,828` (`87.408%`)
- **Functions (`278c8413` Layout F1a baseline)**: `4,302 / 5,218` (`82.445%`)
- **Regions (`278c8413` Layout F1a baseline)**: `39,967 / 45,396` (`88.041%`)
- **Instantiations (`278c8413`, report-only)**: `32,269 / 46,158` (`69.910%`)
- **Sole `unsafe` module (`crates/frost-buf/src/buf.rs`)**: `194 / 195` lines
  (`99.487%`), `329 / 330` regions (`99.697%`), `29 / 29` functions (`100.000%`)

Follow-up Beads tasks `frost-wou.6` through `frost-wou.10` own raising the
adoption floor toward the [`CRATES.md`](../CRATES.md) §5 high-coverage targets
(`>= 90%` lines, `>= 85%` functions, `>= 90%` regions). High coverage is **not**
claimed as achieved at the baseline.

### Workspace-layout dry run during Phase `E4` (`frost-c7b`): not a baseline

A dry run of the coverage gate on `aarch64-apple-darwin` (Rust `1.99.1`,
`--all-features`, the live exclusion regex) was recorded with Phase `E4`
benchmark commit `62218b80`. It is an observation for `frost-c7b`. It is not
the exact-ratchet baseline, and
[`baseline-coverage.json`](../verification/crate-standards-validation/baseline-coverage.json)
is unchanged.

- **Tool:** the host had `cargo-llvm-cov 0.9.3`; the pinned ratchet scope
  then required `0.9.1`. `make coverage-gate` therefore selected
  `portable_adoption_floor_only_cross_target`, and the exact ratchet did not
  run.
- **Blocker of the bare run:** exit code `2`. The `1.99.1-aarch64-apple-darwin`
  toolchain lacked the rustup component `llvm-tools-preview`. With the host
  `LLVM_COV` and `LLVM_PROFDATA` tools supplied from a separate LLVM
  installation, the run exited `0`. Those tools are not the pinned toolchain's
  own.
- **Lines:** `20,381 / 23,722` (`85.92%`)
- **Regions:** `31,851 / 36,805` (`86.54%`)
- **Functions:** `3,548 / 4,403` (`80.58%`)
- **Instantiations:** `25,207 / 36,913` (`68.29%`, report-only; not gated)

These values are above the portable floor (`77 / 70 / 77`) and below the
[`CRATES.md`](../CRATES.md) §5 targets (`90 / 85 / 90`). Do not compare them
with the `6ab0918` baseline as a trend: the workspace denominator is about 2.6
times larger in lines, and the tool version and LLVM tools differ. The
current `frost-c7b` baseline refresh is tracked under the 2026-12-09
[A1 decision](design/decisions.md#coverage-pin-and-crossover-waiver-2026-12-09).

### Mutation status (`frost-m8d`)

Tracker issue `frost-m8d` lists eight uncaught mutants from the crate-split
baseline: the `Display`, `Debug`, and `Error::source` implementations of
`Rejected` and the `Display` of `LengthMismatch` in
`crates/frost-core/src/plan.rs`, and in
`crates/frost-integer/src/integer/policy.rs` the `Display` of `IntSetError`,
`IntSetPolicy::max_roaring_partitions` replaced by `0` and by `1`, and one
operator in the default dense budget of `IntSetPolicy::auto`.

Commit `44732d65` added seven cataloged tests that target all eight:
[`plan_mutants.rs`](../crates/frost-core/tests/plan_mutants.rs) (4 tests) and
[`policy_mutants.rs`](../crates/frost-integer/tests/policy_mutants.rs)
(3 tests; `roaring_partition_caps_are_reported_and_enforced` targets both
partition-cap mutants). All eight were caught by standalone `rustc` controls.
The overnight `cargo-mutants 25.3.1` CI run also caught all eight. The other
survivors and the exact artifact are recorded in the
[mutation evidence](../verification/mutation/README.md#current-host-and-frost-m8d-status).

### Tool availability and fail-closed recipes

Every optional verification target in [`Makefile`](../Makefile) checks the
required tool binary first (`cargo nextest --version`, `cargo llvm-cov --version`,
`cargo mutants --version`, `cargo fuzz --version`, `cargo kani --version`,
`verus --version` matching `VERUS_VERSION`) and exits non-zero if the tool is
absent. As checked on 2026-12-08, the `aarch64-apple-darwin` validation host
had `cargo-llvm-cov 0.9.3`,
`cargo-nextest 0.9.152`, `cargo-fuzz 0.13.2`, and `nightly-2026-11-08`. Its
`1.99.1` toolchain does not have the `llvm-tools-preview` component.
`cargo-mutants`, `kani-verifier`, and `verus` (`frost-v3s`) are not installed
there and fail closed when invoked. An earlier revision of this section
recorded `cargo-llvm-cov 0.9.1`, `cargo-nextest 0.9.151`, and
`llvm-tools-preview` on that host; that state no longer holds.

## Phase `E4` local gate record

These counts were recorded on revision
`5b307fa700751eee2826d22406581970407203cd` on the `aarch64-apple-darwin`
validation host with Rust `1.99.1`, after the Phase `E4` implementation tasks
`T41`–`T44` were integrated. They describe that revision only. They are not
the `T45` single-revision release verification, and no `frost-receipt/v1`
receipt for Phase `E4` exists yet.

| Command | Recorded result |
| --- | --- |
| `make catalog` | `839` test functions, `14` benchmark targets, `874` cases (`302` curated, `572` scaffolded), `36` controlled tags (the `footprint` tag is new), `20` contracts, `0` contracts without a curated case |
| `make catalog-inventory` | `14` of `14` benchmark targets and `4,338` measured cases: `frost-collections` 2 targets / 152 cases, `frost-concurrent` 1 / 16, `frost-integer` 7 / 3,034, `frost-interval` 2 / 999, `frost-stored` 2 / 137 |
| `make compile-fail-check` | `180` runs across `134` probes: `15` positive siblings, `1` decoy, `3` `unexpected_cfgs` gates, `3` dep-info checks, `4` dependency-graph checks |
| `make zero-alloc` | `186 + 12` hot paths, `50` of `50` runs each, in debug and in release; the fresh-allocation and the reallocation failure controls passed |
| `make bench-footprint` | `3` of `3` tests, in debug and in release |
| `make test-examples` | `13` of `13` example targets, including the exact `interval_readme_scenario` |
| `make loom` | `6` of `6` models |
| `make shell-check` | `175` of `175` Bats cases on Bash 5, and `175` of `175` on Bash 3.2 |

A benchmark inventory count shows that each case is listed by
`FROST_BENCH_LIST=1` and matches its inventory record. It is not a timing
result; [benchmarks](maintainers/benchmarks.md) governs measurements. A
scaffolded catalog case is discovered and recorded but has not had a
maintainer's curation review.

## Phase `E5` exotic verification summary

Phase `E5` ([ADR-0020](design/adr/0020-exotic-frozen-structures-activation.md))
activated `frost-trie` (`prefix`), `frost-mphf` (`mphf`),
`frost-integer/succinct` (`EliasFano` and `FrozenRankSelectBitSet`), and
`frost-interval/lpm` (`BitPrefix`, `FrozenLpmSet`, `FrozenLpmMap`, optional
`ipnet-2`/`cidr-0_3`), bringing the then-current workspace to `11+1` packages.

- **Formal models (`crates/frost-core/tests/formal_models`):** `76` cases
  (`T-FORMAL_MODELS-001`..`076`), adding six Phase `E5` exotic models
  (`T-FORMAL_MODELS-071`..`076`) mapped 1:1 to `[PREFIX-COMMON]`, `[EF-SELECT]`,
  `[MPHF-EXACT]`, `[LPM-CANON]`, `[LPM-SPECIFICITY]`, and `[LPM-INTERVAL-PARITY]`
  in [exotic.md](design/algebra/exotic.md) and
  [catalog.json](design/algebra/catalog.json) (67 laws registered at the end
  of Phase `E5`).
- **Benchmark inventories (`18` of `18` targets, `4,885` listed cases):**
  Phase `E5` added four exotic benchmark targets alongside the 14 Phase `E4`
  targets:
  - `frost-trie`: `1` target (`exotic_prefix`), `66` cases
  - `frost-mphf`: `1` target (`exotic_mphf`), `172` cases
  - `frost-integer`: `8` targets (`+exotic_elias_fano`, `75` new cases), `3,109` cases
  - `frost-interval`: `3` targets (`+exotic_lpm`, `234` new cases), `1,233` cases
  - `frost-stored` (`2` / `137`), `frost-concurrent` (`1` / `16`), and
    `frost-collections` (`2` / `152`) unchanged.
- **Per-crate conformance, space, and zero-allocation suites:**
  - `frost-trie`: `T-PREFIX-001`..`016`, `T-BIMAP-001`..`004`, and
    `T-ZERO_ALLOC-001` (`16` prefix hot paths, `<= 0.55x` `Box<[String]>` on
    `hierarchical_urn_8k`).
  - `frost-integer` (`succinct`): `T-ELIAS_FANO-001`..`016`,
    `T-RANK_SELECT-001`..`010`, `T-LIB-113`..`116` (`<= 9` rank / `<= 20`
    select probes, `u32::MAX` cap, calibrated bits/key bounds, zero `roaring`
    dependency).
  - `frost-mphf`: `T-MPHF_CONFORMANCE-001`..`011` (`0..n` bijection, `0` false
    positives, `<= 4.5` at `1k` / `<= 3.8` at `100k` bits/key index bounds,
    `!Clone` zero-drop recovery).
  - `frost-interval` (`lpm`): `T-LPM-001`..`008` and `T-LPM_ZERO_ALLOC-001`
    (canonical `BitPrefix`, exhaustive 4-bit and IPv4/IPv6 oracles, interval
    compilation parity, optional `ipnet-2`/`cidr-0_3` interop).
- **Composable bimap matrix and Wave `E5.3` integration:** `FrozenBimap`
  covers `6 x 6 = 36` side combinations across `Stored`, `Hashed<S>`,
  `Encoded`, `Prefix`, `EliasFano`, and `Mphf`. Downstream facade probes,
  exotic fuzz/Kani harnesses, and the Phase `E5` single-revision release
  receipt are assembled in Wave `E5.3` (`T56` + `E5-DOCS`).

## Phase `E6` verification scope

`frost-filter` brings the workspace to `12+1` active packages. The Phase E6
verification scope includes keyless `FrozenStaticFunc`, the five
`MayContain` filters, and exact `Prefiltered` reads. Finite-model cases
`T-FORMAL_MODELS-077` through `080` register the four Phase E6 laws and bring
the exotic law count to 10 of 10. [Model selectors](design/algebra/proof-obligations.md#phase-e6-exotic-models)

The combined integration scope includes `crates/frost-filter/benches/exotic_filters.rs`,
the isolated `crates/frost-filter/fuzz/` and `crates/frost-filter/verification/kani/`
harnesses, and the facade example `crates/frost-collections/examples/filters.rs`.
Install the appropriate verifier before running its lane. These paths identify
the intended coverage for Stage E6-INT-3.

`make bench-sota` runs the isolated standard-library comparisons with
answer parity checked before timing. Set `FROST_BENCH_LIST=1` to list cases
and `AB_ROUNDS` to at least 3. `make perf-ab` runs the same executable for
paired wall-clock calibration. `make bench-callgrind` requires Valgrind and
fails when it is unavailable. [Comparison runner](../verification/sota-comparisons/README.md)

## Wave `W1` local coverage and curation record

Recorded on revision `98f50c19f8437b49f0cf99c85bf179b953a0509b` (superseding
initial Wave `W1` pass `a228a200`) on `aarch64-apple-darwin` with Rust `1.99.1`
(commit `58cf8f9c35b355199727627d07ae34a4e2846d67`) and `cargo-llvm-cov 0.9.3`
(external Homebrew LLVM `23.1.7` `llvm-cov` and `llvm-profdata`, empty
`RUSTFLAGS`, exclusion regex
`(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/`,
`ratchet_mode = scoped_exact_ratchet_enforced`):

- **Lines:** `28,156 / 28,828` (`97.669%`, target `>= 90%` achieved)
- **Regions:** `44,203 / 45,397` (`97.370%`, target `>= 90%` achieved)
- **Functions:** `5,131 / 5,218` (`98.333%`, target `>= 85%` achieved)
- **Instantiations:** `43,701 / 58,641` (`74.523%`, report-only; not gated)
- **Sole `unsafe` module (`crates/frost-buf/src/buf.rs`):** `194 / 195` lines (`99.487%`), `329 / 330` regions (`99.697%`), `29 / 29` functions (`100.000%`).
- **Isolated 10-profile facade coverage (`make coverage-profiles`):** all `10/10` profiles (`core-only`, `alloc`, `int-set`, `succinct`, `interval`, `lpm`, `prefix`, `mphf`, `filter`, `concurrent`) exited `0` with `status: "measured"` and zero `std` dev-dependency leakage on `aarch64-apple-darwin`.
- **Catalog and obligations (`frost-wou.6`, `frost-wou.12`):** `1,224` test functions, `22` benchmark targets (`5,436` registered benchmark cases), `1,298 / 1,298` curated catalog cases (`0` scaffolds, `53` contracts, `0` contracts without a curated case), and `137` dispositioned public API obligations across `13` package inventories (`131` across the `12` public-library packages; `0` `uncovered`) under [`verification/crate-standards-validation/api-obligations/index.json`](../verification/crate-standards-validation/api-obligations/index.json).
- **Still separate or deferred:** nightly branch coverage (`branches.count == 0` on stable `1.99.1`), Linux `x86_64` CI baseline (`ubuntu-24.04` workflow dispatch), full workspace mutation score (`cargo-mutants` not installed locally), and Miri/Kani/Verus/Loom runs on the Wave `W1` revision.

## Open and provisional verification status

No item below is a passing result. Each one names what landed, what did not
run, and the event that closes it.

| Item | Landed | Not run or not settled | Closes when |
| --- | --- | --- | --- |
| `frost-k4n` (Kani) | [Four stored algebra and five adapter padding harnesses](#stored-and-adapter-proof-split-frost-k4n), with a nine-crate CI matrix | Run `48334982395` timed out after 41m15s in the monolithic `ordered_set_algebra` harness. The split has native coverage only. | CI Kani verifies all nine replacement harnesses with unwind assertions enabled |
| `frost-m8d` (mutation) | CI caught all eight historical mutants ([evidence](#mutation-status-frost-m8d)) | The job had 77 other survivors. A full workspace mutation score remains unmeasured on the local host | Triage survivors against the mutation policy |
| `frost-c7b` / `frost-wou.9` (coverage ratchet) | Wave `W1` (`98f50c19`) frozen on `aarch64-apple-darwin` at `97.669%` lines, `97.370%` regions, `98.333%` functions (`scoped_exact_ratchet_enforced`) and `10/10` local isolated facade profiles | Nightly branch coverage and Linux `x86_64` CI baseline require manual `workflow_dispatch` on `ubuntu-24.04` | Reference-host `90/90/85` target closed; Linux CI & branch baselines tracked in `frost-wou.7` |
| `G5-p3-cal` | Ranked and packed calibration harnesses and an `aarch64-apple-darwin` warm smoke run ([E3 receipt](../openspec/changes/unify-profiles-domains-intervals/evidence/receipts/E3/4bda272.json)) | `[spike-required]`. The dated A3 waiver permits local `T45` and `T65` closure on the reference host. `IntRankedPolicy::auto()` and `Prefiltered` crossover constants remain provisional. | Complete paired native `x86_64` and `aarch64` cold-cache calibration with at least 2× LLC eviction, raw samples, and host metadata |
| `LpmPolicy::fast_ipv4()` (`D5-4`) | Canonical compact Patricia `FrozenLpmSet`/`FrozenLpmMap` (`LpmPolicy::compact()`) landed in `frost-interval/lpm` | `[spike-required]`: stride-table IPv4 acceleration is deferred and unimplemented | Stride-table benchmark spike and ADR update authorize implementation |

The Phase `E3` receipt also lists the `embedded`, `doctest-codes`, `miri`,
and `fuzz-smoke` lanes as pending for that revision. This document records no
run of those lanes on the Phase `E4` revision above.

## Recording and maintaining evidence

For a verification result, record the exact revision or source digest, command,
toolchain/verifier version, enabled features, target, input or schedule bounds,
and full success/failure output. Record unavailable dependencies and unsupported
toolchain combinations as open gates. Keep timing benchmarks separate from
sanitizers, interpreters, and model-checking processes so they do not compete for
CPU or memory.

Any change to unsafe ownership, iterator state, bitmap padding, or snapshot
publication must preserve the relevant invariants and run the corresponding
checks. Expand a finite domain when it exposes a new representation boundary;
do not relabel a finite result as a proof over arbitrary sizes. A change to the
atomic publication dependency also needs upstream evidence and native wrapper
regressions, because the protocol models intentionally trust that primitive.

[loom]: https://docs.rs/loom/0.7.3/loom/
[loom-builder]: https://docs.rs/loom/0.7.3/loom/model/struct.Builder.html
[miri]: https://github.com/rust-lang/miri/
[kani-install]: https://model-checking.github.io/kani/install-guide.html
[kani-releases]: https://github.com/model-checking/kani/releases/tag/kani-0.68.0
[kani-unwind]: https://model-checking.github.io/kani/tutorial-loop-unwinding.html
