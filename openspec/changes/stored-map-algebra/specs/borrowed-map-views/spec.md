## Purpose

Define core-only borrowed map views (`MapView`, `MapSource`, `Aligned<L, R>`) and lazy fused join/restriction/alignment iterators across compatible Frost and standard-library maps.

## ADDED Requirements

### Requirement: Core-only borrowed map views with minimal probe bounds
`crates/frost-core/src/map_view.rs` SHALL compile under `--no-default-features` (`#![no_std]`, zero `alloc`, `#![forbid(unsafe_code)]`), require only `ValueRef<M::Key>` on right-hand probe sides (`inner_join`, `left_join`, `intersection_by_key`, `difference_by_key`) with independent borrowing lifetimes, and restrict `full_join`, `align_with`, and `try_align_with` to two `Entries`-capable sides.

#### Scenario: Probe-only right source and independent lifetimes under no_std
- GIVEN a `#![no_std]` `MapSource + Entries` left map with non-`Clone` values and a `MapSource + ValueRef` probe-only right map (such as `FrozenIntervalMap` or a custom probe map) living in a shorter lexical scope
- WHEN `map_view(&left).inner_join(map_view(&right))`, `left_join`, `intersection_by_key`, and `difference_by_key` are iterated
- THEN all four iterators compile and yield exact matches without cloning, allocating, or requiring `Entries` or `LookupRef` on the right operand

### Requirement: Fused iteration and left-key representative provenance
`MapView` iterators SHALL retain the left operand's stored key representative on overlapping keys (`[MAP-REP]`) and the right operand's key on right-only keys, wrap underlying entry iterators in `core::iter::Fuse` so non-fused sources terminate permanently at their first `None`, and fuse `try_align_with` permanently on the first `Err`.

#### Scenario: Tagged equivalence classes and non-fused entry sources
- GIVEN two maps with logically equal keys carrying distinct provenance tags and a non-fused `Entries` source that emits a decoy entry after its first `None`
- WHEN `full_join`, `align_with`, and `try_align_with` are consumed
- THEN overlapping keys emit left key tags, right-only keys emit right key tags, non-fused leaves stop permanently at the first `None` with `(0, Some(0))` `size_hint`, and `try_align_with` stops invoking its callback after the first `Err`
