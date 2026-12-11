## Purpose

Define CSR bag-fiber multimaps (`FrozenOrderedBagMultimap`, `MutableOrderedBagMultimap`, `FrozenHashBagMultimap`, `MutableHashBagMultimap`), weighted relational composition (`[BAGREL-COMP]`), and admitted terminating closure forms (`[CLOSURE-STABLE]`) in `crates/frost-stored/src/family/bag_multimap.rs` under [ADR-0025](../../../../../docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md).

## ADDED Requirements

### Requirement: Bag-fiber multimaps enforce absent-iff-empty support, checked multiplicities, and zero-drop rejection
Ordered and (`std`) hashed bag-fiber multimaps SHALL store only nonzero `u64` multiplicities and nonempty fibers (`[MM-SUPPORT]`), track exact `u128` global totals with fallible `u64` projection, reject overflowing builds or inserts with `BagCountOverflow` and zero drops, expose support slices via `MultimapSliceRef`/`BatchMultimapSliceRef` on frozen types, and implement `SnapshotValue` on frozen types only.

#### Scenario: Boundary CRUD, freeze/thaw round-trips, and overflow rejection match the nested-map oracle
- GIVEN ordered and hashed bag-fiber multimap fixtures across boundary sizes `{0, 1, 2, 3, 17}`, zero-count entries, `u64::MAX` overflow probes over non-`Clone` `DropTracked` payloads, and `TaggedKey` provenance pairs
- WHEN callers build, mutate, remove to zero, freeze, thaw, batch-query, and reject overflowing inputs
- THEN every live state matches `BTreeMap<K, BTreeMap<V, u64>>`, zero counts and empty fibers never persist, overflowing calls drop zero inputs and leave prior state unchanged, and first/left key and value representatives are retained

### Requirement: Bag-fiber algebra and weighted composition satisfy natural-number semiring and monus laws
Frozen bag-fiber multimaps SHALL provide checked `try_sum` (`BagCountOverflow` on per-pair `u64` overflow), infallible `max_union`, `intersection`, `difference` (pointwise monus subtraction `[BAG-MONUS]`), `absolute_difference`, `support()` projection to set-fiber multimaps, and checked weighted relational composition `try_compose` computing `(S ∘ R)(k, w) = Σ_v R(k, v) * S(v, w)` (`[BAGREL-COMP]`).

#### Scenario: Pointwise algebra and weighted composition agree with the exact double-sum oracle
- GIVEN pairs and triples of ordered and hashed bag-fiber multimaps (including multi-witness paths, dead-end keys, and `u64::MAX` multiplication and addition overflow boundaries)
- WHEN callers compute `try_sum`, `max_union`, `intersection`, `difference`, `absolute_difference`, `try_compose`, and `support()`
- THEN every result matches the independent `BTreeMap<K, BTreeMap<V, u64>>` oracle, `try_compose` is associative and distributes over `try_sum`, `support()` agrees with Boolean set-multimap composition through `MultimapSliceRef`, and overflows return `Err(BagCountOverflow)`

### Requirement: Only terminating closure forms admitted by `[CLOSURE-STABLE]` are exposed
The crate SHALL expose `FrozenOrderedSetMultimap::transitive_closure`, `FrozenOrderedBagMultimap::try_closure_acyclic`, `FrozenOrderedBagMultimap::try_closure_checked`, and `FrozenOrderedBagMultimap::closure_capped`, and SHALL NOT expose any unbounded natural-number closure method.

#### Scenario: Admitted closures handle DAGs, cycles, overflows, and extreme caps soundly
- GIVEN empty relations, weighted DAGs, deep chains, self-loops, multi-node directed cycles, and overflow-inducing weighted relations
- WHEN callers execute `transitive_closure`, `try_closure_acyclic`, `try_closure_checked(max_rounds)`, and `closure_capped(cap)` (including `cap = 0`, `cap = 1`, `cap = 5`, and `cap = u64::MAX`)
- THEN `transitive_closure` is idempotent and agrees with `closure_capped(1).support()`, `try_closure_acyclic` computes exact path multiplicities on DAGs and returns `ClosureError::Cycle { witness }` on cycles or `ClosureError::Overflow` on overflow without stack recursion, `try_closure_checked` stops cleanly with `ClosureStop::{RoundLimit, Overflow}`, and `closure_capped` terminates for all `cap` including `u64::MAX` on cyclic graphs matching the saturated `min(cap, ·)` fixed point
