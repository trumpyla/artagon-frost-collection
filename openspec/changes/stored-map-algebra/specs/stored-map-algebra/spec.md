## Purpose

Define stored map algebra (`merge_left`, `merge_right`, `union_with`, `union_with_partial`, `try_union_with`, `try_union_with_partial`, `align_with`, `try_align_with`, `inner_join`, `left_join`, `full_join`, `intersection_by_key`, `difference_by_key`, and zero-`Clone` consuming `into_*` variants) across `FrozenOrderedMap` and `FrozenHashMap`.

## ADDED Requirements

### Requirement: Stored map algebra parity, partial/fallible resolvers, and `[MAP-REP]`
`FrozenOrderedMap` (`alloc`) and `FrozenHashMap` (`std`) SHALL provide merge, partial/fallible union, three-way `align_with`/`try_align_with`, joins, and key restrictions matching a `BTreeMap` oracle, retaining left key representatives (`[MAP-REP]`), never passing both-absent states to `align_with`, and preserving `self`'s hasher on `FrozenHashMap`.

#### Scenario: Boundary matrix, `[MAP-LIFT]` counterexamples, and `[MAP-REP]` tags
- GIVEN `FrozenOrderedMap` and `FrozenHashMap` operands across `{0, 1, 2, 3, 17}` boundary sizes, `TaggedKey` equivalence classes, `Option` payloads, and deleting or subtracting resolvers
- WHEN all stored map algebra combinators are executed and compared against `BTreeMap` oracles
- THEN every operation agrees with the oracle, keeps left key tags on overlap and right key tags on right-only keys, preserves `Some(None)` bindings, and deletes colliding keys cleanly without re-inserting right duplicates

### Requirement: Zero-Clone consuming algebra with zero-drop error recovery
Consuming `into_union_with`, `into_try_union_with`, `into_try_union_with_partial`, `into_align_with`, `into_try_align_with`, `into_inner_join`, `into_left_join`, and `into_full_join` SHALL operate without `Clone` on keys or values, and fallible consuming variants SHALL return `Err(Rejected { input: (self, other), error })` with zero drops of input keys or values whenever the resolver returns `Err`.

#### Scenario: Fallible consuming merge and alignment failure on `!Clone` tracked entries
- GIVEN `FrozenOrderedMap` and `FrozenHashMap` holding `!Clone` `DropTracked` keys and values (and a non-`Clone` `BuildHasher` on `into_try_union_with`)
- WHEN `into_try_union_with`, `into_try_union_with_partial`, or `into_try_align_with` encounters an `Err` on any `Left`, `Right`, or `Both` key
- THEN `DropTracker` observes zero dropped input objects at error return, both recovered maps retain their exact original entries and hashers, and dropping the recovered maps drops every tracked object exactly once
