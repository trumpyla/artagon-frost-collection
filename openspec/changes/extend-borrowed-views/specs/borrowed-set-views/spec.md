## Purpose

Define core-only borrowed set views (`SetView`, `SetSource`, `CountBounds`, `CountOverflow`) enabling zero-allocation lazy set algebra across compatible Frost and standard-library set sources.

## ADDED Requirements

### Requirement: Core-only borrowed set views without global element bounds
`crates/frost-core/src/set_view.rs` SHALL compile under `--no-default-features` (`#![no_std]`, zero `alloc`, `#![forbid(unsafe_code)]`) and construct `SetView` expressions without requiring `Clone`, `Default`, `Debug`, `Ord`, `Hash`, `Send`, `Sync`, or `'static` on elements or sources.

#### Scenario: Core-only custom SetSource and membership-only right operand
- GIVEN a custom `#![no_std]` `SetSource + Elements` set and a membership-only `SetSource + SetContains<T>` filter without `Elements`
- WHEN `view(&left).intersection(view(&filter))` and `view(&left).difference(view(&filter))` are queried and iterated under `--no-default-features`
- THEN both expressions compile and yield exact members without allocation or `Elements` on the right operand

### Requirement: Representative retention and fused sound iteration
Binary `SetView` combinators SHALL preserve `[SET-REP]` representative provenance (left operand on union, intersection, and difference; sole surviving operand on symmetric difference), fuse leaf iterators at their first `None`, and maintain sound `CountBounds` and remaining `size_hint` bounds at every consumption step.

#### Scenario: Provenance counterexamples and non-fused leaf sources
- GIVEN tagged equivalence-class sets `A`, `B`, `C` sharing key `7` with distinct labels and a non-fused leaf iterator emitting a late decoy after its first `None`
- WHEN `(A \ B) ∪ C`, `(A △ B) △ C`, `A △ (B △ C)`, `(A △ B) △ A`, and the non-fused leaf are iterated
- THEN every expression yields the exact tree-defined representative (`C`, `C`, `A`, `A` respectively) and the non-fused leaf terminates permanently at its first `None` with `(0, Some(0))` `size_hint`

### Requirement: Seal inventory and snapshot non-eligibility
Expression node protocols SHALL use a crate-local private seal so the cross-crate `frost_core::__private::sealed` inventory remains at `22` traits, and `SetView` SHALL NOT implement `SnapshotValue` or `SetSource`.

#### Scenario: Workspace seal count and mixed-backend views
- GIVEN `FrozenOrderedSet`, `MutableOrderedSet`, `BTreeSet`, `Frozen<BTreeSet>`, `FrozenHashSet`, `MutableHashSet`, and `HashSet` implementing `SetSource`
- WHEN heterogeneous views are composed and checked against `BTreeSet` truth oracles across `0/1/2/3/17` and exhaustive small-universe pairs
- THEN all membership, count, predicate, and traversal results match `BTreeSet` with zero new cross-crate seals
