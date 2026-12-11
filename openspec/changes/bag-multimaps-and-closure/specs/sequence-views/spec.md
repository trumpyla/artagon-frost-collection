## Purpose

Define borrowed positional sequence views (`SeqView`, `SeqSource`) and positional sequence algebra (`[SEQ-MONOID]`, `[SEQ-EFFECT]`) in `crates/frost-core/src/seq_view.rs` (with `SeqViewMaterializeExt` and stored-family `SeqSource` impls in `crates/frost-stored/src/seq_view.rs`) under [ADR-0022](../../../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md).

## ADDED Requirements

### Requirement: Borrowed sequence views preserve positional order and free-monoid laws without cloning
`SeqView` and the open safe `SeqSource` trait SHALL borrow contiguous and inline sequence sources without requiring `Clone`, `Eq`, `Ord`, or `Hash` for view construction, concatenation, slicing, reversal, or zipping. Concatenation (`concat`) with `empty_seq()` SHALL obey `[SEQ-MONOID]` while preserving duplicates and order, and `SeqView` SHALL never implement `SnapshotValue`.

#### Scenario: Concatenation, slicing, and reversal agree with positional model across all sequence sources
- GIVEN boundary fixtures of sizes `{0, 1, 2, 3, 17}` stored across slices, arrays, `Vec`, `Box<[T]>`, `VecDeque`, `Frozen`, `FrozenVec`, `MutableVec`, `InlineFrozenVec`, and `InlineVec`
- WHEN callers compose `empty_seq()`, `concat`, validated `try_slice`, and `rev`
- THEN `iter()` yields the exact positional sequence in forward and reverse directions, `try_slice` rejects inverted or out-of-bounds ranges with `SliceOutOfBounds`, `to_ordered_bag()` maps `concat` to bag sum, and `to_ordered_set()` maps `concat` to set union

### Requirement: Zip, exact zip, and stable merge obey lazy effect and tie-breaking contracts
`SeqView::zip` SHALL pair positions up to `min(len_left, len_right)` without padding, and `SeqView::try_zip_exact` SHALL fail with `LengthMismatch` on unequal wide lengths. `SeqView::stable_merge_by_key` SHALL keep all duplicates, take the left item first on equal keys, evaluate `key` at most once per compared item (`[SEQ-EFFECT]`), and never panic on unsorted or non-`Clone` inputs.

#### Scenario: Stable merge breaks ties to the left and respects lazy callback frequency on non-Clone elements
- GIVEN key-sorted sequences with duplicate and tied `TaggedKey` items and non-`Clone` `DropTracked` sequences
- WHEN callers execute `zip`, `try_zip_exact`, and `stable_merge_by_key` (including early exit via `.take(k)`)
- THEN ties emit left occurrences first, key callback counts stay bounded by visited comparisons with zero trailing calls, mismatched `try_zip_exact` returns `LengthMismatch`, and `DropTracker` confirms exact drop conservation
