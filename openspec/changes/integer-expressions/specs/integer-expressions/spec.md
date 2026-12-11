## Purpose

Define the borrowed composable integer set expression engine (`IntSetExpr<'a, K>`), guaranteed `u128` cardinality bounds (`IntSetCardinalityBounds`), target-selected crate-private leaf/cursor protocol (`DynLeaf`/`DynCursor`), and cursor/windowed execution in `crates/frost-integer` under the existing `int-set` feature (`frost-6am.5`, `ADR-0023`).

## ADDED Requirements

### Requirement: Borrowed expression arena, safe normalization, and iterative execution
`IntSetExpr<'a, K>` SHALL compose borrowed integer sets via `and`, `or`, `and_not`, `xor`, `complement_in`, and `within_range` without materializing intermediates. Single-leaf views SHALL allocate zero heap bytes. Compound plans SHALL use a `u32`-indexed acyclic arena with iterative evaluation, bounded `REWRITE-INT-*` rewrites (no CNF/DNF blowup), and iterative `Drop`.

#### Scenario: Deep and nested expressions agree with `BTreeSet` without stack overflow
- GIVEN `FrozenIntSet<K>` operands across `Sorted`, `Dense`, `Roaring`, and `Chunked` representations (including signed keys, `u32`/`u64` extremes, and restricted codecs such as `char` and `NonZeroU32`)
- WHEN expressions combine `and`, `or`, `and_not`, `xor`, `complement_in`, and `within_range` across nested trees and chains of `>= 2,000` operations
- THEN every terminal (`contains`, `is_empty`, `first`, `iter`, `count_wide`, `try_cardinality`, `materialize`) matches the `BTreeSet<K>` truth oracle, `(A - B) - C` equals `A - (B | C)`, `A ^ A ^ A` equals `A`, and construction, evaluation, and drop complete iteratively without stack overflow

### Requirement: Target-selected crate-private `DynLeaf` and `DynCursor` protocol
`crates/frost-integer` SHALL define crate-private object-safe `LeafSource<W>` and `LeafCursor<W>` traits with target-atomic aliases (`DynLeaf<W>` and `DynCursor<'a, W>`). `IntSetExpr` layout SHALL remain invariant across Cargo features (`CR-DEP-1`), `Send + Sync` on atomic host targets, and buildable with `Rc` storage on `thumbv6m-none-eabi` with zero `unsafe`.

#### Scenario: All four storage cursors obey total, idempotent, `MAX`-safe seek semantics
- GIVEN `SortedCursor`, `DenseCursor`, `ChunkedCursor`, and `RoaringCursor` over `u32` and `u64` sets including empty sets, singletons, container boundaries (`4096`, `65536`), and `u32::MAX`/`u64::MAX`
- WHEN callers execute `seek_ge` (from `BeforeFirst`, at exact matches, in gaps, backward, repeatedly, and at `MAX`) and `advance` through exhaustion
- THEN every seek is total and idempotent, backward seeks retain the current element, `advance` never overflows at `MAX`, exhaustion is absorbing, and host `IntSetExpr<'static, u64>` satisfies `Send + Sync`

### Requirement: Guaranteed `u128` cardinality bounds and overflow-free wide counts
`IntSetExpr::cardinality_bounds()` SHALL return `O(1)` `u128` bounds satisfying `0 <= lower() <= actual <= upper() <= U` (`U = 2^32` or `2^64`). `count_wide()` SHALL return exact `u128` counts, `try_cardinality()` SHALL reject only actual counts `> u64::MAX`, and `IntSetExprIter::size_hint()` SHALL remain sound through `next`, `nth`, windowing, and exhaustion.

#### Scenario: Bounds and iterator `size_hint` enclose actual counts across small and wide universes
- GIVEN exhaustive small universes (`U = 0..=6`), wide synthetic intervals (`U = 2^32` and `2^64`), and arbitrary differential expression trees
- WHEN `cardinality_bounds()`, `count_wide()`, `try_cardinality()`, and per-step `IntSetExprIter::size_hint()` are inspected
- THEN `lower() <= actual <= upper() <= U` holds for every operation and range restriction, `exact()` agrees with `count_wide()` whenever `lower() == upper()`, and `size_hint()` remains valid at every iterator step including `nth` and `(0, Some(0))` upon exhaustion

### Requirement: Seekable cursor, range/window slicing, `2^16`-windowed fusion, and policy-checked materialization
`IntSetExpr` SHALL execute via seekable cursors (`SingleLeaf`, `ProbeAll`, `LeapfrogAll`, candidate-cover frontiers) and `2^16`-windowed 64-bit word-parallel evaluation over occupied prefixes. `iter_range`, `iter_window`, and `iter_range_window` SHALL slice without decoding skipped matches. `materialize(policy)` SHALL validate `IntSetPolicy` budgets on all paths.

#### Scenario: Windowed slicing and policy-checked materialization enforce exact contracts
- GIVEN multi-way expressions across `Sorted`, `Dense`, `Roaring`, and `Chunked` sets including tight dense-byte and roaring-partition policies
- WHEN callers invoke `iter_range`, `iter_window`, `iter_range_window`, `first`, `is_empty`, `count_wide`, and `materialize(policy)`
- THEN windowed iterators match exact oracle slices, `materialize` returns `DenseBudgetExceeded` or `RoaringPartitionLimit` whenever the requested policy forbids the result (including on single-leaf views), and compatible explicit single-leaf materialization shares storage without copying

### Requirement: Trait firewalls and normal benchmark coverage
`IntSetExpr<'a, K>` SHALL implement `ElementType`, `SetContains<K>`, and `ValueElements`, and SHALL withhold `SnapshotValue`, `SetSource`, `Elements`, `SetGet`, `Len`, `Cardinality`, `Eq`, and `Hash`. A `harness = false` benchmark (`benches/integer_expr.rs`) SHALL compare fused execution against eager intermediates and `BTreeSet` with curated metadata (`0` scaffolds).

#### Scenario: OpenSpec, catalog, and benchmark inventory validation pass with zero scaffolds
- GIVEN `crates/frost-integer/tests/contracts_int_expr.rs`, `crates/frost-integer/benches/integer_expr.rs`, and `openspec/changes/integer-expressions/`
- WHEN `gmake catalog`, benchmark listing validation (`--require-runtime-tags`), and `openspec validate integer-expressions --strict --json` execute
- THEN all checks pass with zero unreviewed scaffolds and `>= 92%` lines/regions and `>= 88%` functions coverage on every new file under `crates/frost-integer/src/expr/`
