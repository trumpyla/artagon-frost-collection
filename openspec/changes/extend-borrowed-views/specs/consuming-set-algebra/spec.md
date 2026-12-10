## Purpose

Define zero-`Clone` consuming set algebra (`into_union`, `into_intersection`, `into_difference`, `into_symmetric_difference`, and lazy consuming ordered iterators) for Frost's ordinary stored set families.

## ADDED Requirements

### Requirement: Zero-Clone ownership transfer, exact drop counts, and unwind safety
Consuming set operations on `FrozenOrderedSet`, `MutableOrderedSet`, `FrozenHashSet`, and `MutableHashSet` SHALL NOT require `T: Clone`, SHALL preserve `[SET-REP]` representative retention, SHALL drop every discarded element exactly once (including during partial consumption of `FrozenOrderedSet::into_*_iter`), and SHALL leak or double-drop zero elements if key comparison or hashing panics.

#### Scenario: Non-Clone DropTracked drop accounting and armed PanicProbe unwinds
- GIVEN `DropTracked` sets with overlap `k` and `PanicSentinel<DropTracked<u32>>` sets armed to panic during comparison or hashing
- WHEN `into_union`, `into_intersection`, `into_difference`, `into_symmetric_difference`, and partial `into_*_iter` traversals execute
- THEN intermediate drops equal `k`, `|L|-k+|R|`, `k+|R|`, and `2*k` respectively, final drops equal `|L|+|R|`, and every unwound call drops all `|L|+|R|` elements exactly once

### Requirement: Zero-copy fast paths and preserved hashing policies
`FrozenOrderedSet` consuming operations SHALL return the surviving buffer without reallocation when an input is empty, when ordered endpoint ranges are disjoint, or when `into_intersection` retains a subset in place; `FrozenHashSet` and `MutableHashSet` consuming operations SHALL preserve `self`'s hasher `S` without requiring `S: Clone` or `S: Default` across arbitrary right hashers `S2: BuildHasher`.

#### Scenario: Pointer-identical fast paths and non-Default custom hashers
- GIVEN empty/disjoint/subset `FrozenOrderedSet` inputs and `FrozenHashSet`/`MutableHashSet` pairs with distinct non-`Clone`, non-`Default` left hasher `S` and colliding right hasher `S2`
- WHEN consuming set operations run
- THEN pointer identity is preserved on the empty, disjoint-difference, and subset-intersection fast paths and hash-set outputs retain `self`'s hasher identity `S`
