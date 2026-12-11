# Design: Computed-Set Execution Substrate, Delta Overlays, and Audited Set Rewrites

**Change:** `@change:computed-set-substrate`
**Owner Crate:** `crates/frost-stored` (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, `thumbv6m`-safe)
**Governing ADRs:** [ADR-0014](../../../docs/design/adr/0014-interval-package-and-project-direction.md), [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), [ADR-0026](../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md)

## 1. Three-Valued Membership, Structural Facts, and Context Keys (`crates/frost-core/src/computed.rs`)

- **Strong Kleene `Knowledge`:** `Member` (rank 2), `Possible` (rank 1), `NonMember` (rank 0) implement `not`, `or`, `and`, `and_not`, and `xor` matching `[KNOW-BOUNDS]` pointwise. `Member.and_not(Possible)` returns `Possible` (never `Member`), enforcing that an incomplete negative source never certifies absence.
- **Unary `SetFacts` and binary `PairRelation`:** `SetFacts` bundles sound `CountBounds` (capturing emptiness, non-emptiness, and exact cardinality) with proven ascending traversal order. `PairRelation::{Unknown, Disjoint, Subset, Superset, Equal}` provides O(1) ordered-endpoint proving (`from_ordered_endpoints`) and machine-verified exhaustive proving (`prove_from_ordered_sets`, `prove_from_views`).
- **Unified `KnownSetView<L, U>`:**
  - `KnownSetView<L, ExactUpper>` annotates an exact `SetView<L>` with `SetFacts`, short-circuiting `contains`, `is_empty`, `try_count`, `iter`, `is_subset_with_relation`, and `is_disjoint_with_relation` in O(1) with zero leaf probes when `SetFacts` or `PairRelation` settles the answer.
  - `KnownSetView<L, SetView<U>>` enforces `[KNOW-BOUNDS]` (`L ⊆ S ⊆ U`) via checked constructors `try_new_checked` / `try_from_sets` (returning `InvalidKnowledgeBounds::LowerNotSubsetOfUpper` on failure) and an explicitly named opaque constructor `from_opaque_bounds` for membership-only sources.
  - `KnownSetView<L, Unbounded>` represents lower-bounded knowledge (`L ⊆ S`). Subtracting an `Unbounded` view (`difference_against_unbounded` / `difference_unbounded`) collapses the definite lower bound to zero-sized `EmptySet<T>` (`∅`), never asserting definite membership against an incomplete subtrahend.
- **`[CTX-KEY]` `Completeness` and `ContextBound<C, T>`:** `get` and `into_value` require exact `C: Eq` match; `get_complete` additionally requires `Completeness::Complete`; `map` preserves status without upgrading; `try_combine` validates context equality before executing its callback so empty-operand shortcuts cannot mask context mismatches (`ContextMismatch::IncompatibleContext`).

## 2. Strictly Contiguous Ordered Base-Plus-Delta Overlay (`src/computed/overlay.rs`)

- **Checked contiguity (`[DELTA-REPLAY]`):** `DeltaOverlay::try_new`, `try_apply`, and transactional `try_extend` enforce exact contiguous sequence numbers `through + 1`, returning `DeltaError::{OutOfOrder, Gap, WatermarkOverflow}` without mutating state on failure.
- **Minimal normalized delta map (`BTreeMap<K, bool>`):**
  - Absent from `delta` means key retains its exact `base` state and representative.
  - `Insert(k)` into a key already in `base` with no tombstone is a no-op (retaining `base`'s representative without growing `delta`). `Delete(k)` followed by `Insert(k2)` deletes the tombstone and stores `(k2, true)`, preserving last-event-wins replay and `k2`'s representative (counterexample to `(base ∪ inserts) \ deletes`).
  - `net_inserts` and `net_deletes` maintain exact O(1) `len()` and `is_empty()` whenever `B: Len`.
- **Traversal and zero-copy composition:**
  - For `B: OrderedElements + Elements<Item = K>`, `DeltaOverlayIter` performs a zero-allocation ascending merge-join implementing `FusedIterator` and `DoubleEndedIterator` (when `B::Iter<'_>: DoubleEndedIterator`) across arbitrary interleaved `next`/`next_back` calls.
  - For arbitrary unordered `B: Elements<Item = K>` (such as `FrozenHashSet`), `iter_unordered` yields surviving base items absent from `delta`, then `delta` insertions, with zero duplicates and zero allocation.
  - Because `DeltaOverlay` implements `SetContains`, `BatchContains`, `SetGet`, `Len`, `Elements`, `OrderedElements`, and `SetSource` (never `SnapshotValue`), `try_overlay` stacks multi-layer deltas with zero cloning of `base` or parent overlays.
  - `materialize_ordered` and `compact_into_ordered_set` emit a canonical `FrozenOrderedSet` and watermark `c = through` in one `O(N + D)` ascending pass; `try_compact_owned` moves elements out of an owned `FrozenOrderedSet` without requiring `K: Clone`.

## 3. Closed Audited `REWRITE-*` Simplification (`src/computed/rewrite.rs`)

- **Closed audited contract table (`REWRITE_CONTRACTS`):** Contains exactly `20` static `RewriteContract` records (`18` `RepresentativePreserving` rules and `2` explicit `MembershipOnly` rules), matching `docs/design/algebra/rewrite-contracts.md` without exposing any dynamic runtime rewrite-registry API (`ADR-0026`).
- **Zero-allocation `SimplifiedView`:** `simplify_union`, `simplify_intersection`, `simplify_difference`, and `simplify_symmetric_difference` collapse exact `KnownSetView` pairs without heap allocation while respecting `ObservationProfile`.
- **Iterative arena optimizer (`ComputedPlanBuilder` / `ComputedSetPlan`):**
  - Automatically derives O(1) `PairRelation::Disjoint` between ordered leaves via `try_ordered_leaf`, supports checked `try_prove_relation`, and applies bounded structural relation rules bottom-up without recursion.
  - Emits a `RewriteReceipt` recording `ObservationProfile`, original vs live node count, fired `RewriteRule`s, and propagated `SetFacts`.
  - Evaluates `contains` with a 32-frame inline stack and heap fallback for arbitrarily deep trees, and iterates iteratively with reused scratch buffers while preserving `[SET-REP]` under `ObservationProfile::RepresentativePreserving`.
  - Explicitly refuses representative-breaking rewrites (`(B ∩ A) ∪ A -> A`, `(B ∪ A) ∩ A -> A`, `A ∪ B -> B` for `A ⊆ B`, `A ∩ B -> B` for `B ⊆ A`, and 3-way XOR reassociation) under `RepresentativePreserving`.

## 4. Verification Plan

- Parameterized boundary, exhaustive oracle, and negative counterexample tests in `crates/frost-stored/tests/contracts_computed_sets.rs` passing under `--no-default-features` and `--all-features`, achieving `>= 92%` lines/regions and `>= 88%` functions on every new source file.
- Normal benchmark suite `crates/frost-stored/benches/computed_sets.rs` (`44` curated cases) synced to `catalog.json`, `bench-inventory.json`, and `bench-tags.json`.
- Gates: `cargo clippy --locked -p frost-stored --all-targets --all-features -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --locked -p frost-stored --no-deps --all-features`, `gmake fmt-check catalog`, runtime `frost-catalog inventory --require-runtime-tags`, and `openspec validate computed-set-substrate --strict --json`.
