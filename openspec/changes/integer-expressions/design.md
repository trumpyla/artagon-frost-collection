# Design: Borrowed Integer Set Expressions (`IntSetExpr`)

**Change:** `@change:integer-expressions`
**ADR Authority:** [ADR-0023](../../../docs/design/adr/0023-integer-expression-arena-and-private-leaf-protocol.md), [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md)
**Crate & Feature:** `crates/frost-integer/src/expr/` (re-exported from `frost_integer::integer` under existing `int-set`; facade re-exports from `frost::integer`)

---

## 1. Layout and Target-Selected Dynamic Leaf Protocol

- `IntSetExpr<'a, K>` keeps single-leaf and ranged-leaf plans inline (`Plan::Empty`, `Plan::Leaf(&'a DynLeaf<W>)`, `Plan::LeafRange { .. }`) so `set.view()` allocates zero heap bytes.
- Compound plans promote into a flat `u32`-indexed acyclic `Arena<'a, W>` (`nodes: Vec<Node<W>>`, `leaves: Vec<&'a DynLeaf<W>>`, `root: u32`) so construction, evaluation, and `Drop` are strictly iterative and never overflow the call stack.
- Crate-private `LeafSource<W>` and `LeafCursor<W>` avoid any `#[cfg]`-gated leaf enum variants (`CR-DEP-1`). Dynamic aliases switch strictly on target pointer atomics:
  - `#[cfg(target_has_atomic = "ptr")]`: `DynLeaf<W> = dyn LeafSource<W> + Send + Sync`, `DynCursor<'a, W> = dyn LeafCursor<W> + Send + 'a`.
  - `#[cfg(not(target_has_atomic = "ptr"))]`: `DynLeaf<W> = dyn LeafSource<W>`, `DynCursor<'a, W> = dyn LeafCursor<W> + 'a`.
- `Shared<Storage<W>>` and `Storage<W>` implement `LeafSource<W>`, preserving pointer-equality identity (`Shared::as_ptr`) across `FrozenIntSet::clone()` handles and leaving the Wave W3 `FrozenIntSetView<'b, K>` seam open via a simple `impl LeafSource` + reference-only `From`.

## 2. Bounded Safe Normalization (`REWRITE-INT-*`)

Every normalization preserves extensional membership over canonical `K: IntKey` codes and avoids CNF/DNF blowup:

- `REWRITE-INT-EMPTY`: empty absorption/identity for `and`, `or`, `and_not`, `xor`, and `within_range`.
- `REWRITE-INT-SELF`: pointer-identical leaf absorption (`A & A -> A`, `A | A -> A`) and cancellation (`A - A -> Empty`, `A ^ A -> Empty`, `(A - B) - A -> Empty`).
- `REWRITE-INT-DISJOINT`: disjoint encoded support envelopes eliminate empty intersections (`A & B -> Empty`) and no-op subtractions (`A - B -> A`).
- `REWRITE-INT-FLATTEN-ALL` / `REWRITE-INT-FLATTEN-ANY`: flatten only adjacent compatible `All`/`Any` groups in amortized `O(1)` per appended leaf.
- `REWRITE-INT-DIFF-CHAIN`: `(A - B) - C -> A - (B | C)` (never invalid `A - (B - C)`).
- `REWRITE-INT-PARITY-FLATTEN-CANCEL`: flatten adjacent `Parity` groups with pair-only cancellation (`A ^ A -> Empty`, `A ^ A ^ A -> A`).
- `REWRITE-INT-RANGE-INTERSECT`: intersect nested encoded range bounds without fabricating codes in restricted codecs.

## 3. Sound `u128` Cardinality Bounds & `size_hint`

- Every node caches `IntSetCardinalityBounds { lower: u128, upper: u128 }` and an inclusive encoded support envelope `Option<(u64, u64)>` maintaining `0 <= lower <= actual <= upper <= U` (`U = 2^32` or `2^64`).
- Disjoint support envelopes tighten binary bounds (`intersection -> [0, 0]`, `difference -> left`, `union/xor -> [la + lb, min(U, ua + ub)]`).
- `combine_range` tightens `within_range` / `iter_range` bounds using `outside` count arithmetic in `u128` without overflow.
- `IntSetExprIter::size_hint` subtracts consumed matching members and remaining `offset` skips from cached bounds, caps by remaining `limit`, clamps `lower` at `usize::MAX`, maps unrepresentable `upper` to `None`, and returns `(0, Some(0))` upon exhaustion.

## 4. Cursor & `2^16`-Windowed Execution

- All four `Storage<W>` backends provide zero-allocation seekable cursors obeying total, idempotent `seek_ge` and `W::MAX`-safe `advance` with absorbing exhaustion:
  - `SortedCursor`: exponential gallop + binary search.
  - `DenseCursor`: `O(1)` block jump + empty-word skipping.
  - `ChunkedCursor`: chunk-key binary search + `Array`/`Bitmap`/`Full` seek and `O(1)` sequential `Array`/`Full` advance.
  - `RoaringCursor`: native `roaring` `advance_to` + `next`.
- Iteration selects the tightest exact driver: `SingleLeaf`, skewed `ProbeAll`, comparable-size seekable `LeapfrogAll`, `CoverSingle`, `CoverLinear` (`<= 8` cover leaves), or `CoverHeap` (`> 8` cover leaves), evaluating candidates via a single reusable `EvalScratch` (inline `[EvalFrame; 32]`, spilling to heap only above depth 32).
- `count_wide` and `materialize` dispatch through exact cached bounds, native two-leaf `Storage::intersection_len` kernels (widened to `u128`), and a `2^16`-windowed 64-bit word-parallel bitwise evaluator over occupied prefixes when all leaves are `Sorted`/`Dense`/`Chunked` with at least one `Dense`/`Chunked` leaf, falling back to `WordDriver` otherwise.
- `materialize(policy)` feeds canonical ascending encoded `Vec<W>` directly to `Storage::from_sorted` (or `Storage::replan_shared` on single-leaf identity) without decoding keys, always checking forced `IntSetPolicy` limits.

## 5. Trait Firewalls & Verification

- Implements `ElementType`, `SetContains<K>`, `ValueElements`, `IntoIterator for &IntSetExpr`, `From<&FrozenIntSet<K>>`, `Default`, `Clone`, and `Debug`.
- Explicitly withholds `SnapshotValue`, `SetSource`, `Elements`, `SetGet`, `Len`, `Cardinality` (`u64`), `Eq`, and `Hash`.
- Verified via exhaustive small-universe bounds tests, wide `2^32`/`2^64` bounds checks, four-backend cursor contract tests, `contracts_int_expr.rs` (`BTreeSet` truth oracle + `proptest` + deep stack-safety + concurrent readers + policy enforcement), and normal `harness = false` benchmark `benches/integer_expr.rs`.
