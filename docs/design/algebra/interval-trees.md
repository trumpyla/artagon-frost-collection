---
id: FROST-ALG-INTERVAL-TREES
kind: spec
status: active
owner_crate: frost-interval
superseded_by: null
updated: 2026-12-08
---

# Overlapping interval trees

Read [the formal model](formal-model.md), [value domains](domains.md), and
[interval sets, interval maps and regions](intervals.md) first. This chapter
specifies the overlapping interval-tree family landed in Phase `E3` Wave `E3.1`
inside `frost-interval`: `FrozenIntervalTree<V, T>`, `IntervalTree<V, T>`,
`EntryId`, `TreeLimits`, `TreeError`, `TreeRejection`, `TreeEntryRef`, and
`TreeMatches`. Package boundaries are in [CRATES.md](../../../CRATES.md). Names
follow the
[2026-12-01 decision](../decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01).

Status labels in this chapter:

- **Source-backed**: the behavior is in `crates/frost-interval/src/overlap_tree.rs`
  and its submodules `overlap_tree/index.rs` and `overlap_tree/mutable.rs`,
  re-exported at `frost_interval::*` and through the facade at
  `frost::interval::*`, and asserted by catalogued tests in
  `crates/frost-interval/verification/metadata/catalog.json` and
  `crates/frost-collections/verification/metadata/catalog.json`.
- **Deferred / Proposed**: future extensions not part of Phase `E3` (nearest-neighbor
  distance queries, optional tree profile marker, containment comparison
  ceiling). Section 8 lists them explicitly.

## 1. Carrier, identifiers and observations

Unlike a disjoint interval map ([intervals](intervals.md#3-interval-maps)),
where each point maps to at most one value and adjacent equal runs coalesce, an
overlapping interval tree stores a finite keyed collection of nonempty convex
intervals that may overlap or share identical spans.

### 1.1 Domains and abstract value

Let `V` be an ordered value domain satisfying `IntervalKey`, with canonical
half-open cut pairs `Interval<V> = (lo, hi)` denoting `⟦(lo, hi)⟧ = L(hi) \ L(lo)`
([IV-CANON](intervals.md#1-domains-cuts-and-convex-intervals)), and let `T` be
an arbitrary payload type.

Each live record is identified by an opaque non-zero handle
`EntryId(NonZeroU64)` (`EntryId::get() -> u64`). The abstract state of an
overlapping interval tree is a pair `(R, next)` where:

- `R` is a finite partial function from `EntryId` to `(Interval<V>, T)` such
  that every stored interval `I` is nonempty (`!I.is_empty()`), and
- `next: Option<EntryId>` is the monotone next-allocation high-water mark: for
  every live `id ∈ dom(R)`, `id < next` when `next = Some(n)`, and `next = None`
  once `NonZeroU64::MAX` has been issued.

Because each inserted nonempty span receives a fresh `EntryId`, identical
intervals coexist as distinct records, and removing one record deletes only the
entry addressed by its `EntryId`.

### 1.2 Limits, errors and observations

`TreeLimits` caps `max_records: u32`, `max_nodes: u32`, `max_offsets: u32`
(each defaulting to `u32::MAX - 1`), and `max_id: NonZeroU64`
(defaulting to `NonZeroU64::MAX`). Fallible construction, insertion, freeze, and
thaw return `TreeRejection<I> = Rejected<I, TreeError>`, where `#[non_exhaustive]`
`TreeError` distinguishes five unit variants:

- `RecordLimit`
- `NodeLimit`
- `OffsetLimit`
- `IdExhausted`
- `Allocation`

Observations of `FrozenIntervalTree<V, T>`:

- `len() -> usize`, `is_empty() -> bool`, `height() -> u8` (resource/structure
  observation, not part of the logical entry map)
- `entries() -> impl ExactSizeIterator<Item = TreeEntryRef<'_, V, T>> + DoubleEndedIterator + FusedIterator`
  in ascending `EntryId` order
- `stab(&V) -> TreeMatches<'_, V, T>`
- `overlapping(&Interval<V>) -> TreeMatches<'_, V, T>`
- `contained_in(&Interval<V>) -> TreeMatches<'_, V, T>`
- `containing(&Interval<V>) -> TreeMatches<'_, V, T>`
- `depth() -> Vec<(Interval<V>, u32)>`

Observations of mutable `IntervalTree<V, T>`:

- `len() -> usize`, `is_empty() -> bool`
- `get(EntryId) -> Option<TreeEntryRef<'_, V, T>>`
- `entries()` in ascending `EntryId` order
- `overlaps(&Interval<V>) -> bool`

`TreeEntryRef<'a, V, T>` borrows `{ id: EntryId, interval: &'a Interval<V>, value: &'a T }`.

## 2. Multiset identity and mutation laws

[ITREE-BAG] An overlapping interval tree denotes a finite `EntryId`-indexed map
of nonempty intervals and payloads:

1. **Empty intervals are ignored without identity consumption.** In
   `FrozenIntervalTree::try_from_entries` (and `try_from_entries_with_limits`),
   empty input intervals emit no record and consume no `EntryId`. In
   `IntervalTree::try_insert`, inserting an empty interval returns `Ok(None)`
   without advancing `next` or modifying `R`.
2. **Duplicate spans remain distinct records.** Inserting two nonempty entries
   with equal intervals produces two distinct `EntryId` handles; both remain
   present and observable.
3. **Point removal is identity-addressed.** `remove(id) -> Result<bool, TreeError>`
   and `remove_entry(id) -> Result<Option<(Interval<V>, T)>, TreeError>` remove
   only the record keyed by `id` (returning `Ok(false)` / `Ok(None)` for an
   absent or previously removed `EntryId`) and leave every other record,
   including records with identical intervals, untouched.
4. **No payload equality or coalescing.** Adjacent or overlapping intervals with
   equal payloads never merge, and `T` requires neither `Eq` nor `Clone`.

## 3. Canonical cut queries and traversal guarantees

Every query is defined purely over canonical cuts `lo < hi` ([IV-CANON](intervals.md#1-domains-cuts-and-convex-intervals)),
so discrete, covered, dense, and unbounded domains share one exact specification.

[ITREE-QUERY] For a frozen tree with live entries `R`, a point `p: &V` with
singleton cuts `(Below(p), Above(p))`, and a canonical query interval
`Q = (q_lo, q_hi)`:

1. **Point stabbing:**
   `stab(p)` yields every entry `(id, I, v) ∈ R` such that `I.contains(p)`
   (equivalently `I.lo <= Below(p) ∧ Above(p) <= I.hi`).
2. **Overlap:**
   - if `Q.is_empty()`, `overlapping(Q) = ∅`;
   - otherwise `overlapping(Q)` yields every `(id, I, v) ∈ R` with
     `I.lo < q_hi ∧ q_lo < I.hi` (nonempty intersection `⟦I⟧ ∩ ⟦Q⟧ ≠ ∅`).
3. **Contained in (`I ⊆ Q`):**
   - if `Q.is_empty()`, `contained_in(Q) = ∅` (because every stored `I` is
     nonempty);
   - otherwise `contained_in(Q)` yields every `(id, I, v) ∈ R` with
     `q_lo <= I.lo ∧ I.hi <= q_hi`.
4. **Containing (`Q ⊆ I`):**
   - if `Q.is_empty()`, `containing(Q)` yields **all** entries of `R` (the empty
     set is a subset of every interval);
   - otherwise `containing(Q)` yields every `(id, I, v) ∈ R` with
     `I.lo <= q_lo ∧ q_hi <= I.hi`.
5. **Result order and iterator properties:** `TreeMatches` yields each matching
   entry exactly once in an unspecified order (determined by the static centered
   index layout), lends payloads by reference (`TreeEntryRef`), is fused
   (`FusedIterator`), and uses a fixed stack cursor so construction and partial
   or full iteration perform zero heap allocations and zero reallocations.
   `entries()` supplies deterministic ascending `EntryId` order.
6. **Subtree pruning and comparison bound (resource observation):** The static
   index partitions records by median lower cut, stores center buckets sorted by
   ascending `lo` and descending `hi`, and tracks subtree extrema. Emitting a
   subsumed subtree or center bucket skips redundant endpoint comparisons. On
   `N = 1,000` and `N = 10,000` entries, instrumented encoded-cut comparisons
   for `stab` and `overlapping` stay within `4 * ceil(log2(N + 1)) + k + 8`
   (where `k` is the match count), validated against a linear scanner negative
   control. Containment queries share the zero-allocation stack cursor and
   extrema pruning without claiming that numeric ceiling (center buckets can
   contain entries spanning the pivot that are not contained in or do not
   contain `Q`).

## 4. Depth sweep

[ITREE-DEPTH] `depth() -> Vec<(Interval<V>, u32)>` partitions the union of all
stored intervals into maximal canonical runs of constant positive overlap depth:

1. For every point `x ∈ V`, let `d(x) = |{ id ∈ dom(R) | x ∈ ⟦I_id⟧ }|`.
2. The returned runs `(I_1, c_1), …, (I_m, c_m)` are strictly ascending,
   pairwise disjoint, nonempty, and satisfy `c_j > 0` for every `j`.
3. For every `x ∈ V`: if `x ∈ ⟦I_j⟧` then `d(x) = c_j`; if `x` lies in no
   returned run then `d(x) = 0`.
4. **Maximality across tied boundary events:** When one interval closes at a cut
   `c` and another opens at the exact same cut `c` so the net depth does not
   change (for example `[0, 5)` and `[5, 10)` on a dense domain, or `0..=4` and
   `5..=9` on a discrete domain), the event sweep groups all events at `c`
   before emitting a transition, so adjacent runs with equal depth coalesce into
   one maximal interval. Zero-depth gaps are omitted. Duplicate intervals add to
   `d(x)` according to their record count.

## 5. Freeze, thaw and EntryId lifecycle

[ITREE-ID-PHASE] Refines [FROZEN-DENOTE](frozen.md#1-typed-transitions-not-a-universal-unary-operator) for
overlapping interval trees:

1. **Denotation and identity preservation:** `IntervalTree::freeze(self)` and
   `FrozenIntervalTree::thaw(self)` preserve the exact finite map `R` of
   `(EntryId, Interval<V>, T)` triples and ascending `entries()` order without
   cloning payloads.
2. **Monotone high-water mark preservation:** Both `freeze` and `thaw` preserve
   the `next: Option<EntryId>` high-water mark, including when `R` is empty. An
   `EntryId` issued before a removal, freeze, or thaw can never be reissued to a
   later insert after thaw.
3. **Exhaustion boundary:** When `next` exceeds `limits.max_id` (or wraps past
   `NonZeroU64::MAX`), `try_insert` and `try_from_entries_with_limits` fail with
   `TreeError::IdExhausted` and return the input intact.

## 6. Two-phase mutation and ownership recovery

[ITREE-ATOMIC] Refines [REJECT-OWNERSHIP](frozen.md#7-rejected-input-recovery) and
[IV-ATOMIC](intervals.md#24-mutable-interval-set):

1. **Construction recovery:** `FrozenIntervalTree::try_from_entries` and
   `try_from_entries_with_limits` check record count, node count, offset count,
   `EntryId` budget, and layout allocations before moving or dropping any
   payload. On `TreeError::{RecordLimit, NodeLimit, OffsetLimit, IdExhausted, Allocation}`,
   the original `Vec<(Interval<V>, T)>` is returned intact in input order
   (including empty entries) with zero drops and no `Clone` bound on `T`.
2. **Mutable and phase-transition recovery:** `IntervalTree::try_insert`,
   `IntervalTree::freeze`, and `FrozenIntervalTree::thaw` validate limits and
   reserve storage before mutating structure or moving payloads. On rejection,
   the original entry or tree is returned intact with zero premature drops.
3. **Panic safety (two-phase commit and deferred `Drop`):** Mutable
   `try_insert`, `remove`, and `remove_entry` evaluate all key comparisons and
   reserve all arena/directory space in a planning phase before mutating AVL
   links, subtree maxima, counts, or the sorted sparse `(EntryId, slot)`
   directory. An unwind during planning leaves the tree and its `next`
   high-water mark unchanged. Displaced payloads drop only after the commit
   completes, so an unwind in `T::drop` leaves the committed tree, arena links,
   and sparse ID directory internally valid. Panics during by-value transitions
   (`freeze`, `thaw`, `try_from_entries_with_limits`) consume their input safely
   with zero double-drops or leaks.

## 7. Snapshot admission and profile boundary

[ITREE-SNAP] Overlapping interval trees keep structural snapshot admission and
profile boundaries separate from disjoint interval sets and maps:

1. **Snapshot admission:** `FrozenIntervalTree<V, T>` implements `SnapshotValue`
   and inherits ordinary auto traits (`Send`, `Sync`) from `V` and `T` (verified
   with a non-`Send` `Copy`-key compile-fail control). Mutable
   `IntervalTree<V, T>` does not implement `SnapshotValue` (`E0277`).
2. **Disjoint `Intervals` profile separation:** The `Intervals` profile marker
   selects only disjoint point-keyed `FrozenIntervalSet`/`IntervalSet` and
   `FrozenIntervalMap`/`IntervalMap`, and continues to reject `BagProfile`,
   `MultimapProfile`, and `BimapSideProfile` with `E0277`. Overlapping trees
   ship as concrete types (`FrozenIntervalTree`, `IntervalTree`) rather than
   conflating overlap queries with contiguous `&[V]` multimap fibers.

## 8. Source bindings and deferred scope

Source-backed implementation (Phase `E3`, `frost-interval` and facade `frost::interval`):

- [`crates/frost-interval/src/overlap_tree.rs`](../../../crates/frost-interval/src/overlap_tree.rs):
  `EntryId`, `TreeLimits`, `TreeError`, `TreeRejection`, `TreeEntryRef`,
  `FrozenIntervalTree`, `TreeMatches`, `SnapshotValue` impl.
- `crates/frost-interval/src/overlap_tree/index.rs`: static median-cut centered
  index, fixed-stack cursor (`[u32; 64]` stack, depth bound `32`), event-cut
  `depth()` sweep.
- `crates/frost-interval/src/overlap_tree/mutable.rs`: owning augmented AVL
  arena, sorted sparse `(EntryId, slot)` directory, two-phase insert/remove,
  `freeze`/`thaw`.
- Facade re-exports (`crates/frost-collections/src/lib.rs`): all eight items
  re-exported at `frost::interval::*` under `interval`, covered by facade
  zero-allocation tests (`interval_zero_alloc.rs`) and `profile-downstream`
  compile-fail controls.
- Crate reference guide: [`crates/frost-interval/docs/intervals.md`](../../../crates/frost-interval/docs/intervals.md).

Deferred / proposed (outside Phase `E3`):

- **Nearest-neighbor / distance queries:** Preceding/following nearest-interval
  queries over `AffineDomain::point_delta` (distinct from `cut_measure`) remain
  deferred until unbounded-endpoint, unrepresentable-delta, and unattained dense
  endpoint rules are pinned by a spec disposition.
- **Optional tree profile marker:** Any future `IntervalTrees` profile marker
  requires a separate spec and ADR defining its trait contract without altering
  `Intervals` or colliding with the mutable `IntervalTree` type name.
- **Containment comparison ceiling:** Proving a logarithmic numeric comparison
  ceiling for `contained_in` and `containing` would require a separate
  dominance-query index design and memory budget; current implementation
  provides zero-allocation extrema-pruned traversal.

## 9. Evidence

Case identifiers are in
[`crates/frost-interval/verification/metadata/catalog.json`](../../../crates/frost-interval/verification/metadata/catalog.json)
under contract `C-OVERLAPPING-INTERVAL-TREE`.

| Law | Evidence | Cases |
|---|---|---|
| [ITREE-BAG] | empty inserts ignored without ID consumption; duplicate spans get distinct IDs; single-ID removal leaves sibling spans intact; differential `BTreeMap<EntryId, _>` model | `T-OVERLAP_TREE-005`, `T-OVERLAP_TREE-012` |
| [ITREE-QUERY] | dense open/unbounded endpoints and empty query laws; proptest differential linear oracle for all four queries; zero-alloc `stats_alloc` check with positive control; logarithmic stab/overlap comparison ceiling at `N = 1,000` and `N = 10,000` with linear negative control | `T-OVERLAP_TREE-001`, `T-OVERLAP_TREE-007`, `T-OVERLAP_TREE-009`, `T-OVERLAP_TREE-010` |
| [ITREE-DEPTH] | tied open/close cut coalescing and zero-depth gap omission; exhaustive `u8` pointwise membership-count oracle | `T-OVERLAP_TREE-002`, `T-OVERLAP_TREE-007` |
| [ITREE-ID-PHASE] | monotone `EntryId` high-water preservation across freeze/thaw including empty cycles; exhaustion boundary; proptest slot reuse and freeze/thaw identity parity | `T-OVERLAP_TREE-005`, `T-OVERLAP_TREE-012` |
| [ITREE-ATOMIC] | move-only `Vec` recovery on independent record, node, offset, and ID limits; mutable insert and freeze rejection with zero premature drops; planning-comparison panic sweep; deferred-drop panic leaving committed arena and directory valid | `T-OVERLAP_TREE-003`, `T-OVERLAP_TREE-004`, `T-OVERLAP_TREE-006`, `T-OVERLAP_TREE-011` |
| [ITREE-SNAP] | `FrozenIntervalTree` satisfies `SnapshotValue` and ordinary `Send + Sync`; `IntervalTree` and non-`Send` `Copy` keys rejected by compile-fail doctests | `T-OVERLAP_TREE-008` |

A passing Rust test is evidence for the executed domains, limits, and schedules.
It is not a Miri, Kani, Verus, or benchmark proof. No law in this chapter has a
Kani or Verus model.
