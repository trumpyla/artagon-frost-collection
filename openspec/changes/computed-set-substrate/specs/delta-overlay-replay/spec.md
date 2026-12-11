## Purpose

Define strictly ordered base-plus-delta overlays (`DeltaOverlay`, `SetEvent`, `DeltaError`) in `crates/frost-stored/src/computed/overlay.rs` obeying `[DELTA-REPLAY]` under [ADR-0026](../../../../../docs/design/adr/0026-computed-set-substrate-and-non-authz-boundary.md).

## ADDED Requirements

### Requirement: Delta overlays enforce contiguous replay, last-event-wins semantics, exact cardinality, and ordered/unordered traversal
`DeltaOverlay::try_new`, `try_apply`, and `try_extend` SHALL accept only contiguous sequence numbers `through + 1`, rejecting violations with `DeltaError` without mutating state. Last event per key SHALL win (`delete(k); insert(k)` retains `k`), `len()` SHALL run in O(1) when `B: Len`, `iter()` SHALL stream ordered bases via a double-ended fused merge-join, `iter_unordered()` SHALL support unordered bases, and `DeltaOverlay` SHALL never implement `SnapshotValue`.

#### Scenario: Exhaustive histories, boundary sizes, and error paths match `BTreeSet` oracle
- GIVEN boundary fixtures of sizes `{0, 1, 2, 3, 17}` and all `341` event histories of length `0..=4` over all `4` two-key bases
- WHEN callers apply contiguous sequences, full deletes, delete-then-reinsert sequences, and malformed out-of-order/gap/overflow sequences
- THEN `contains`, `get`, `BatchContains`, `len`, `first`, `last`, double-ended `iter`, and `iter_unordered` agree identically with `BTreeSet` fold replay, malformed batches fail transactionally, and `TaggedKey` checks confirm base retention on redundant insert vs new representative after delete-then-insert

### Requirement: Zero-copy overlay stacking and compaction preserve answers at every intermediate watermark cut
`DeltaOverlay::try_overlay` SHALL compose layered overlays without cloning the base or parent delta map. `compact_into_ordered_set`, `materialize_ordered`, and `try_compact_owned` (without requiring `K: Clone`) SHALL produce a canonical `FrozenOrderedSet` at `c = through` such that replaying any remaining suffix `(c, r]` over the compacted base agrees with full replay `(b, r]`.

#### Scenario: Multi-layer stacking, intermediate compaction cuts, and non-Clone owned compaction conserve drops and equivalence
- GIVEN 3-layer stacked overlays, every intermediate cut `c in 0..=events.len()` on exhaustive 4-event histories, and non-`Clone` `DropTracked` sets
- WHEN callers query stacked overlays, compact at cut `c` and replay the suffix, or run `try_compact_owned`
- THEN every cut reproduces the exact final set, stacked overlays compose cleanly with `SetView`, and `DropTracker` observes exact drop conservation with zero leaks
