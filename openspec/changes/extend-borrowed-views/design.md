# Design: Borrowed Set Views, Prepared Set Expressions, and Consuming Set Algebra

**Change:** `@change:extend-borrowed-views`
**Target Toolchain:** Rust `1.99.1`, Edition `2024`, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`
**Capabilities (`3` `ADDED`):**
- `@spec:borrowed-set-views`
- `@spec:prepared-set-expressions`
- `@spec:consuming-set-algebra`

---

## 1. Borrowed Set Views (`@spec:borrowed-set-views`)

- `crates/frost-core/src/set_view.rs` provides the core-only (`no_std`, zero `alloc`) view layer.
- `SetSource: ElementType` is a safe, open semantic opt-in promising finite, duplicate-free, coherent membership and traversal. Incorrect external implementations may yield wrong logical answers but never undefined behavior.
- Crate-local `private::Sealed` seals the expression node traits (`NodeItem`, `SetNode<'s>`, `NodeContains<Q>`, `NodeBounds`) without adding any entry to `frost_core::__private::sealed` (preserving the 22-trait cross-crate seal inventory).
- `SetView` construction (`view`, `union`, `intersection`, `difference`, `symmetric_difference`) imposes zero `Clone`, `Default`, `Debug`, `Ord`, `Hash`, `Send`, `Sync`, or `'static` bounds. Bound-bearing terminals enforce only minimum per-operation capabilities plus common `NodeItem::Item` equality across binary nodes.
- Leaf iterators wrap `S::elements()` in `core::iter::Fuse` so non-fused underlying iterators terminate permanently at the first `None` and report `(0, Some(0))` once exhausted.
- `CountBounds` uses checked `u128` unknown-overlap interval arithmetic (`max(la, lb)`, `min(ua, ub)`, `gap(l, u)`) and projects onto `usize` `size_hint` without truncation (saturating oversized lower bounds at `usize::MAX` and mapping oversized upper bounds to `None`).
- Traversal order is unspecified; `[SET-REP]` provenance is preserved strictly by tree structure (including XOR grouping, nonlocal XOR cancellation, `(A \ B) ∪ C`, and mirror absorption counterexamples).

## 2. Prepared Set Expressions (`@spec:prepared-set-expressions`)

- Under `#[cfg(feature = "alloc")]`, `crates/frost-core/src/set_view.rs` provides `PreparedSetExprBuilder<'a, T, Q>` and `PreparedSetExpr<'a, T, Q>` (default `Q = T`).
- Nodes are stored in topological order (`child < parent`) in a flat boxed slice (`Box<[ExprNode]>`), paired with borrowed `&'a dyn PreparedLeaf<T, Q>` trait objects (zero `Any` downcasts, zero `'static` requirement, zero `unsafe`).
- `PreparedExprLimits { max_nodes, max_leaves }` is checked before mutating builder state. Zero-operand `try_intersection_all(&[])` is rejected with `PreparedExprError::EmptyOperandList` because arbitrary `T` has no implicit universe.
- `try_build` computes bottom-up `CountBounds` iteratively in O(N), making `bounds()` O(1).
- `contains(&Q)` uses an inline 32-frame stack buffer for zero-allocation queries on shallow trees and spills iteratively to `Vec` for arbitrarily deep trees.
- `PreparedSetExprIter` traverses nodes via an explicit task and guard stack, reusing its evaluation scratch buffers across all candidates while preserving exact `[SET-REP]` provenance and reporting `workspace_bytes()` separately from output collections.
- `SetView::try_prepare` lowers any compatible typed `SetView` directly into a `PreparedSetExpr`.

## 3. Consuming Set Algebra (`@spec:consuming-set-algebra`)

- `crates/frost-stored/src/set_view.rs` binds `SetSource` for `FrozenOrderedSet`, `MutableOrderedSet`, `FrozenHashSet`, and `MutableHashSet`, and implements owning `into_union`, `into_intersection`, `into_difference`, and `into_symmetric_difference` on all four families without requiring `T: Clone`.
- `FrozenOrderedSet` also exposes fused lazy consuming iterators (`into_union_iter`, `into_intersection_iter`, `into_difference_iter`, `into_symmetric_difference_iter`) with exact partial-drop cleanup and sound `size_hint`.
- Zero-copy fast paths return the surviving buffer directly without reallocation or element moves when an operand is empty, when ordered endpoint ranges are disjoint, or when in-place `Vec::retain` keeps all elements of a subset.
- `MutableOrderedSet` reuses the larger tree (using `replace` when folding `self` into a larger `other` during `into_union`, and `take` when intersecting a large `self` with a small `other`) while always retaining `self`'s representatives.
- `FrozenHashSet` and `MutableHashSet` (`std`) preserve `self`'s hashing policy `S` without requiring `S: Clone` or `S: Default`, and accept any `S2: BuildHasher` on the right operand.

## 4. Verification Gates

- Unit tests in `crates/frost-core/src/set_view.rs` under `--no-default-features` and `--all-features`.
- Parameterized boundary contracts and `BTreeSet` truth-oracle parity in `crates/frost-stored/tests/contracts_set_views.rs` under `--no-default-features` and `--all-features`.
- Per-file LLVM coverage `>= 92%` lines/regions and `>= 88%` functions on both `crates/frost-core/src/set_view.rs` and `crates/frost-stored/src/set_view.rs`.
- Normal benchmark `crates/frost-stored/benches/set_views.rs` (`harness = false`) with curated `bench-inventory.json`, `bench-tags.json`, and `catalog.json` (`0` scaffolds).
