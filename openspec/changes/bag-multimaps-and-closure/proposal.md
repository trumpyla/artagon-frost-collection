# Proposal: Sequence Views, Bag-Fiber Multimaps, Weighted Composition, and Admitted Closures

## Why

Frost phases `E2`–`E4` landed contiguous sequences (`FrozenVec`/`MutableVec`, `InlineFrozenVec`/`InlineVec`), single-key bags (`FrozenOrderedBag`/`FrozenHashBag`), and sequence-fiber and set-fiber multimaps with Boolean relational composition (`FrozenOrderedSetMultimap::compose`), while deferring borrowed sequence algebra ([algebra/sequences.md](../../../docs/design/algebra/sequences.md)), bag-fiber multimaps with weighted relational composition ([algebra/multimaps.md](../../../docs/design/algebra/multimaps.md)), and terminating closure operators ([algebra/execution-and-computed-sets.md](../../../docs/design/algebra/execution-and-computed-sets.md)) to Wave W2 (`frost-6am.2`).

Closing this gap delivers:

1. **Borrowed positional sequence algebra (`SeqView` / `SeqSource`):** allocation-free concatenation (`[SEQ-MONOID]`), checked slicing (`try_slice`), reversal, positional zipping and checked exact-length zipping (`try_zip_exact`), and left-biased key-sorted stable merge (`[SEQ-EFFECT]`) over slices, arrays, `Vec`, `Box<[T]>`, `VecDeque`, `Frozen<B>`, `FrozenVec`, `MutableVec`, `InlineFrozenVec`, and `InlineVec` without requiring `Clone`, `Eq`, `Ord`, or `Hash` to borrow or concatenate.
2. **CSR bag-fiber multimaps (`BagMultiMap`):** `FrozenOrderedBagMultimap<K, V>` and `MutableOrderedBagMultimap<K, V>` (`#![no_std]` + `alloc`), plus `FrozenHashBagMultimap<K, V, S>` and `MutableHashBagMultimap<K, V, S>` (`std`), enforcing absent-iff-empty fibers (`[MM-SUPPORT]`), checked `u64` per-pair multiplicities with `u128` wide global totals, zero-drop overflow rejection, pointwise bag algebra (`try_sum`, `max_union`, `intersection`, `difference` with `[BAG-MONUS]` semantics, `absolute_difference`), support-slice `MultimapSliceRef`/`BatchMultimapSliceRef` interop, and checked weighted relational composition (`[BAGREL-COMP]`).
3. **Admitted terminating closure forms (`[CLOSURE-STABLE]`):** Boolean `FrozenOrderedSetMultimap::transitive_closure`, iterative DAG `FrozenOrderedBagMultimap::try_closure_acyclic`, budget-checked `try_closure_checked`, and saturated Kleene `closure_capped`, while intentionally omitting unbounded natural-number closure (`CX-CLOSURE-N-DIVERGES`).

## What Changes

1. **Borrowed sequence views (`crates/frost-core/src/seq_view.rs` + `crates/frost-stored/src/seq_view.rs`):** Add core-only open safe `SeqSource: Elements`, crate-local sealed `SeqNode`/`SeqNodeLen`, `SeqView`, `seq_view`, `empty_seq`, `SliceOutOfBounds`, `Zip`, `ZipExact`, and `StableMerge` in `frost-core`, with stored-family `SeqSource` impls and `SeqViewMaterializeExt` bag/set projection homomorphisms (`to_ordered_bag`, `to_ordered_set`, `to_frozen_vec`) in `frost-stored`.
2. **Bag-fiber multimaps and closures (`crates/frost-stored/src/family/bag_multimap.rs`):** Add `FrozenOrderedBagMultimap`, `MutableOrderedBagMultimap`, `BagFibers`, `ClosureError`, `ClosureStop`, `FrozenOrderedSetMultimap::transitive_closure`, and (`std`) `FrozenHashBagMultimap` and `MutableHashBagMultimap`, wired cleanly from `crates/frost-stored/src/family/mod.rs` and `crates/frost-stored/src/lib.rs`.
3. **Parameterized contract suite (`crates/frost-stored/tests/contracts_seq_bag_multimap.rs`):** Add `9` curated contract and truth-oracle test cases (`T-CONTRACTS_SEQ_BAG_MULTIMAP-001`..`009`) against `BTreeMap<K, BTreeMap<V, u64>>` and `Vec<T>` models with `!Clone` drop conservation, `TaggedKey` representative checks, and batch/round-trip conformance.
4. **Normal benchmark and curated metadata (`crates/frost-stored/benches/bag_multimaps.rs`):** Add `96` curated benchmark cases (`B-BAG_MULTIMAPS-001`) comparing ordered and hashed bag multimaps against `BTreeMap<u64, BTreeMap<u64, u64>>` and `HashMap<u64, HashMap<u64, u64>>` across `build`, `freeze`, `lookup` (`0/50/100%`), `iter`, `thaw`, `sum`, and `compose`, registered in `Cargo.toml`, `catalog.json`, `bench-inventory.json`, and `bench-tags.json`.

## Capabilities

### New Capabilities

- `sequence-views`: Borrowed positional sequence views (`SeqView`, `SeqSource`) obeying `[SEQ-MONOID]`, `[SEQ-EFFECT]`, validated slicing, exact/truncated zip, and left-biased key-sorted stable merge without cloning or `SnapshotValue` admission.
- `bag-multimaps-and-closure`: Ordered and hashed CSR bag-fiber multimaps enforcing `[MM-SUPPORT]`, checked `u64` multiplicities with `u128` global totals, zero-drop rejection, `[BAG-MONUS]` subtraction, `[BAGREL-COMP]` weighted composition, support-slice reads, and `[CLOSURE-STABLE]` terminating closure forms.

### Modified Capabilities

- None (both capabilities are `ADDED` inside `#![forbid(unsafe_code)]` `crates/frost-stored` with zero new workspace crates, zero new Cargo features, zero new dependencies, and zero additions to the `22`-trait workspace seal inventory).

## Impact

- **Workspace & Safety:** Zero new crates, zero new normal/dev dependencies, `#![forbid(unsafe_code)]` and `#![no_std]` + `alloc` preserved throughout (`std` gates hashed variants only), zero new workspace seals, and `SnapshotValue` granted only to frozen bag-multimap types (never to mutable types or borrowed views).
- **Facade Wiring:** Exact re-exports reported to Wave W2 integration for `frost::seq` and `frost::family` without modifying `crates/frost-collections/src/lib.rs` in this slice.
- **ADR Governance:** Governed by [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md) and [ADR-0025](../../../docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md).
