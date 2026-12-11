## Purpose

Define bounded, non-recursive runtime arena set expressions (`PreparedSetExpr` and `PreparedSetExprBuilder`) over a fixed query domain `Q: ?Sized`.

## ADDED Requirements

### Requirement: Bounded topological arena with iterative evaluation and drop
`PreparedSetExprBuilder<'a, T, Q>` SHALL enforce explicit `PreparedExprLimits { max_nodes, max_leaves }` before mutating arena state, reject invalid `NodeId` handles and zero-operand intersections (`PreparedExprError::EmptyOperandList`), and evaluate `contains`, `bounds`, `iter`, and `Drop` iteratively without recursion.

#### Scenario: Deep expression chains and strict limit enforcement
- GIVEN a `PreparedSetExprBuilder` with tight caps and another builder constructing a 96-level nested chain exceeding the inline 32-frame fast path
- WHEN limit-exceeding calls and empty `try_intersection_all(&[])` are attempted, and when the deep expression is queried, iterated, and dropped
- THEN limit and empty-intersection errors leave builder state unchanged and the deep expression matches `BTreeSet` with zero recursion or stack overflow

### Requirement: Exact provenance, borrowed query domains, and SetView lowering
`PreparedSetExpr<'a, T, Q>` SHALL preserve `[SET-REP]` representative provenance identical to `SetView`, support borrowed query domains such as `PreparedSetExpr<'_, String, str>` and non-`'static` local borrows without `Any` downcasts, and support direct lowering via `SetView::try_prepare`.

#### Scenario: Borrowed string queries and heterogeneous arena leaves
- GIVEN `FrozenOrderedSet<String>`, `MutableOrderedSet<String>`, and `FrozenHashSet<String, CustomHasher>` lowered via `SetView::try_prepare::<str>` and built via `PreparedSetExprBuilder`
- WHEN queried with `&str` and iterated repeatedly
- THEN membership, `[SET-REP]` provenance, `bounds()`, `try_count()`, and `workspace_bytes()` match the oracle with reused per-iterator scratch buffers
