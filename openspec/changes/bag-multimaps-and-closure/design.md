# Design: Sequence Views, Bag-Fiber Multimaps, and Admitted Closures

**Change:** `@change:bag-multimaps-and-closure`
**Owner Crate:** `crates/frost-stored` (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, optional `std` for hashed families)
**Governing ADRs:** [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md), [ADR-0025](../../../docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md)

## 1. Borrowed Sequence Views (`crates/frost-core/src/seq_view.rs` + `crates/frost-stored/src/seq_view.rs`)

- **Open marker and private node seal:** `SeqSource: Elements` is a safe open marker implemented for `[T]`, `[T; N]`, `Vec<T>`, `Box<[T]>`, `VecDeque<T>`, `Frozen<B>`, `FrozenVec<T>`, `MutableVec<T>`, `InlineFrozenVec<T, N>`, and `InlineVec<T, N>` (excluding `LinkedList` and non-positional `BinaryHeap`). Expression node protocols (`SeqNode<'a>`, `SeqNodeLen`) use a module-local private supertrait, leaving the `22`-trait `frost_core::__private::sealed` inventory untouched.
- **Algebraic nodes:** `Empty<T>` (`ε`), `Leaf<'a, S>`, `Concat<L, R>`, `Slice<N>`, and `Reverse<N>` preserve positional order and duplicates with zero allocation. `try_slice` validates `start <= end && (end as u128) <= len_wide()` and computes `back_skip = len_wide - end` so `SliceIter` supports double-ended, exact-size, fused traversal.
- **Zip and stable merge:** `zip` truncates at `min(len_l, len_r)` without padding; `try_zip_exact` validates equal wide lengths and reports `frost_core::LengthMismatch` on difference. `StableMergeIter` caches the extracted key per peeked head so `key(x)` runs at most once per compared element, skips `key` on trailing elements after one side ends, stops cleanly on early exit (`[SEQ-EFFECT]`), and picks the left element on ties.
- **Homomorphisms:** `to_ordered_bag` (`count: Seq(K) -> Bag(K)`) maps concatenation to bag sum; `to_ordered_set` (`support ∘ count`) maps concatenation to set union. Borrowed views never implement `SnapshotValue`.

## 2. CSR Bag-Fiber Multimaps (`crates/frost-stored/src/family/bag_multimap.rs`)

- **Canonical CSR representation (`[MM-SUPPORT]`):**
  - `FrozenOrderedBagMultimap<K, V>` stores strictly ascending `keys: Box<[K]>`, `offsets: Box<[usize]>` (empty iff no keys), `values: Box<[V]>` (strictly ascending within each fiber), parallel `counts: Box<[u64]>` (every count `>= 1`), and exact `total_occurrences: u128`.
  - `FrozenHashBagMultimap<K, V, S>` (`std`) stores `index: HashMap<K, (usize, usize), S>` mapping each key to its `(start, len)` span into parallel `values: Box<[V]>` and `counts: Box<[u64]>`, plus exact `total_occurrences: u128`.
  - Parallel `values`/`counts` buffers allow `get_values(&self, key) -> &[V]` and `MultimapSliceRef`/`BatchMultimapSliceRef` to borrow each fiber's support slice with zero allocation and zero copying (dropping multiplicities as documented in [ADR-0025](../../../docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md)).
- **Mutable partners and zero-rehash transitions:** `MutableOrderedBagMultimap<K, V>` uses `BTreeMap<K, BTreeMap<V, u64>>`. `MutableHashBagMultimap<K, V, S>` uses `HashMap<K, (usize, usize), S>` over a free-listed `Vec<BTreeMap<V, u64>>` so `freeze` and `thaw` reuse the hash table and hasher in place without rehashing keys or requiring `S: Clone`.
- **Zero-drop overflow rejection and representative rules:**
  - `try_from_counts` validates every `(K, V)` multiplicity sum against `u64::MAX` before moving or dropping any element, returning `Err(Rejected { input, error: BagCountOverflow })` with `input` in its original order (including zero-count entries) and zero drops on `!Clone` payloads.
  - `try_add`/`try_insert` check overflow before mutation and return `(key, value)` intact on rejection.
  - Construction keeps first key and value representatives; binary operations (`try_sum`, `max_union`, `intersection`, `difference` `[BAG-MONUS]`, `absolute_difference`) keep left key and value representatives on overlap. Because global totals are tracked in `u128`, `max_union`, `intersection`, `difference`, and `absolute_difference` are infallible; `try_total_occurrences` projects to `u64` fallibly.
- **Weighted composition (`[BAGREL-COMP]`):** `try_compose` computes `(S ∘ R)(k, w) = Σ_v R(k, v) * S(v, w)` with `checked_mul` and `checked_add`, omitting keys with empty images and retaining the left key representative and first `W` representative reached in ascending `(v, w)` order.

## 3. Admitted Terminating Closures (`[CLOSURE-STABLE]`)

Only the terminating closure forms authorized by [ADR-0025](../../../docs/design/adr/0025-bag-fiber-multimaps-and-weighted-closure.md) are exposed:

1. `FrozenOrderedSetMultimap<K, K>::transitive_closure(&self) -> Self` — semi-naive Boolean fixed-point propagation over the 0-stable Boolean semiring.
2. `FrozenOrderedBagMultimap<K, K>::try_closure_acyclic(&self) -> Result<Self, ClosureError<K>>` — iterative 3-color DFS cycle detection (returning `ClosureError::Cycle { witness }` with a cycle vertex) followed by a single reverse-topological DP pass `R^+(u, w) = R(u, w) + Σ_v R(u, v) * R^+(v, w)` using checked `u64` arithmetic (no recursion).
3. `FrozenOrderedBagMultimap<K, K>::try_closure_checked(&self, max_rounds: u32) -> Result<Self, ClosureStop>` — executes at most `max_rounds` weighted composition rounds, returning `ClosureStop::Overflow` or `ClosureStop::RoundLimit` (neither representing a negative membership answer).
4. `FrozenOrderedBagMultimap<K, K>::closure_capped(&self, cap: u64) -> Self` — Kleene closed-semiring elimination over `( {0..=cap}, min(cap, +), min(cap, *), 0, 1 )` where `0* = 1` and `a* = cap` for `a >= 1`. Terminates in `O(|V|^3)` operations for every `cap: u64` including `u64::MAX` on cyclic graphs, returns empty for `cap == 0`, and agrees with Boolean transitive closure for `cap == 1`.

## 4. Verification Plan

- Parameterized contract & differential oracle tests (`crates/frost-stored/tests/contracts_seq_bag_multimap.rs`) passing under `--no-default-features` and `--all-features`, achieving `>= 92%` lines/regions and `>= 88%` functions on `crates/frost-core/src/seq_view.rs`, `crates/frost-stored/src/seq_view.rs`, and `crates/frost-stored/src/family/bag_multimap.rs`.
- Normal benchmark suite (`crates/frost-stored/benches/bag_multimaps.rs`, `96` curated cases) validated against `std` controls and synced to `bench-inventory.json` and `bench-tags.json`.
- Gates: `cargo clippy -p frost-stored --all-targets --all-features -- -D warnings`, `gmake fmt-check`, `gmake catalog`, runtime `frost-catalog inventory --require-runtime-tags`, and `openspec validate bag-multimaps-and-closure --strict --json`.
