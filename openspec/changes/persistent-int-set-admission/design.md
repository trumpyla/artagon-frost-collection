# Design: `PersistentIntSet` Structural-Sharing Directory and Admission Gate

**Change:** `@change:persistent-int-set-admission`
**Target Toolchain:** Rust `1.99.1`, Edition `2024`, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`
**Capabilities (`1` `ADDED`):**
- `@spec:persistent-int-set` (`frost-6am.1`, [ADR-0024](../../../docs/design/adr/0024-persistent-int-set-admission.md))

**Provenance Tags:**
- `[verified]` — Implemented and measured directly in `crates/frost-integer/src/persistent/`, `crates/frost-integer/tests/contracts_persistent_int.rs`, and `crates/frost-integer/benches/persistent_int_set.rs` on `aarch64-apple-darwin`.
- `[proposed]` — Final Wave W2 facade wiring (`crates/frost-collections/Cargo.toml`, `crates/frost-collections/src/lib.rs`, `Makefile` isolation/forwarding/embedded lanes) applied during Wave W2 serial integration.

---

## 1. Module Layout and Feature Additivity

- `[verified]` `crates/frost-integer/Cargo.toml` defines additive feature `persistent-int-set = []`, completely independent of `int-set` and `succinct`, activating zero dependencies and resolving zero `roaring` crates.
- `[verified]` `crates/frost-integer/src/lib.rs` enables `extern crate alloc`, `pub(crate) mod shared`, and `pub mod persistent` under `#[cfg(feature = "persistent-int-set")]`.
- `[verified]` `PersistentIntSet<K>` bounds keys by `K: frost_domain::WordCodec<Word: frost_domain::IntWord> + Copy`, matching the exact `u32`/`u64` type domain of `integer::IntKey` without coupling `persistent-int-set` to `roaring`.
- `[verified]` `PersistentIntSetError` is a standalone `#[non_exhaustive]` enum with zero `#[cfg]`-gated variants (`CodecRoundTrip`, `InvalidCode`, `NonCanonicalCode`, `NonMonotonicEncoding`, `CardinalityOverflow`, `ChunkLimit`, `PayloadLimit`), leaving `IntSetError` and `chunked::Container` untouched (`CR-DEP-1`).
- `[verified]` `crates/frost-integer/src/persistent/convert.rs` compiles strictly under `#[cfg(feature = "int-set")]` and implements `PersistentIntSet::try_from_frozen`, `PersistentIntSet::try_to_frozen`, and `FrozenIntSet::try_to_persistent`.

## 2. Persistent B+ Tree Directory and Chunk Representation

- `[verified]` **Chunk payloads (`container.rs`):** Reuses `crate::layout::{ARRAY_MAX, LOW_BITS, SPAN, WORDS}` (`16`-bit low parts, `ARRAY_MAX = 4_096`, `WORDS = 1_024`, `SPAN = 65_536`) across canonical `Array(Box<[u16]>)` (`1..=4_096`), `Bitmap(Box<[u64; 1_024]>, u32)` (`4_097..=65_535`), and `Full` (`65_536`, `0` payload bytes). Empty containers are forbidden. All 9 container-pair binary combinations return `BinaryChunk::{Empty, Left, Right, Owned}` to reuse unchanged `Shared<Container>` handles whenever one operand absorbs the result.
- `[verified]` **Tree directory (`tree.rs`):** Immutable B+ tree with fanout `MAX_KEYS = 32`, `MIN_KEYS = 16`, downward-only `Shared<Node>` pointers (`Arc` with `target_has_atomic = "ptr"`, `Rc` otherwise). Every `LeafNode` and `InternalNode` caches `cardinality: u128`, `payload_bytes: u128`, `bounds: (u64, u64)`, and (on internal nodes) `min_prefixes`, `max_prefixes`, `height`, and `chunk_count`.
- `[verified]` **Point updates:** `insert_word_checked` checks monotonic decoded order against exact predecessor/successor neighbors in the same root-to-leaf descent before copying `O(log_B C)` path nodes (splitting when `len > 32`). `remove_word` copies the `O(log_B C)` path and rebalances underfull non-root nodes (`len == 15`) via `borrow_from_left`, `borrow_from_right`, or `merge_siblings`, collapsing a 1-child internal root automatically.
- `[verified]` **Subtree-reusing bulk algebra:** `binary_trees` uses `Shared::ptr_eq` and disjoint `[min_prefix, max_prefix]` bounds to reuse whole `Shared<Node>` subtrees in `O(1)` per subtree, splitting overlapping spans via `split_node` and assembling strictly ordered output subtrees via `join_disjoint` while maintaining every B+ tree height and fill invariant.
- `[verified]` **Zero-allocation iteration:** `TreeChunkIter` and `TreeWordIter` use a fixed stack array of `MAX_TREE_HEIGHT = 16` (`16^15 = 2^60 > 2^48` prefixes), requiring zero heap allocation for `iter()`, `encoded_values()`, `Clone`, or `O(log C)` prefix seeks.

## 3. Transactional Limits, Canonical Hashing, and Admission Evidence

- `[verified]` Every constructor, update, and algebra result passes through `Root::from_tree_checked` or `from_existing_root_checked`, validating `u64` cardinality, `max_chunks`, and `max_payload_bytes` before returning a handle so failed derivations never mutate prior snapshots and no-op/self/empty shortcuts cannot bypass tight limits.
- `[verified]` `PartialEq`, `Eq`, `PartialOrd`, `Ord`, and `Hash` depend strictly on logical members (never tree shape, container variants, pointer identity, or limits).
- `[verified]` **Admission benchmark (`benches/persistent_int_set.rs`, `aarch64-apple-darwin`, release):**
  - `clone`: `4.0 ns` (`PersistentIntSet`) vs `4.0 ns` (`FrozenIntSet::chunked()`) vs `3.1–53.8 us` (`BTreeSet`).
  - `point_insert` / `point_remove`: `300/302 ns` (`c64`), `302/295 ns` (`c256`), `408/385 ns` (`c1024`) vs flat `Chunked` `452/422 ns`, `1,278/1,259 ns`, `4,741/4,760 ns` (`11.6x–12.4x` speedup at `c1024`) and `BTreeSet` `3.2/3.1 us`, `12.5/12.5 us`, `53.5/53.8 us` (`131x–140x` speedup at `c1024`).
  - `history_v32` (32 retained branching versions incl. final release): `9.8 us` (`c64`), `10.8 us` (`c256`), `15.5 us` (`c1024`) vs flat `Chunked` `14.9 us`, `42.7 us`, `158.8 us` (`10.2x` speedup at `c1024`) and `BTreeSet` `119.7 us`, `447.8 us`, `1,847.8 us` (`119x` speedup at `c1024`).
  - `union_disjoint` (`c256`): `172 ns` vs flat `Chunked` `2,398 ns` (`13.9x` speedup) vs `BTreeSet` `69.0 us` (`400x` speedup).
  - Measured costs / slower cases: `c256` `lookup.hit_50` is `15.5 us` vs flat `Chunked` `10.8 us` (`1.43x` indirection cost; `1.98x` faster than `BTreeSet`); `c256` overlapping `union`/`intersection`/`difference` are `1.11x–1.57x` slower than flat `Chunked` (`4.5x–6.5x` faster than `BTreeSet`); explicit `c256` conversions cost `39.3 us` (`from_frozen`) and `30.7 us` (`to_frozen`).
- `[proposed]` Because retained-version updates and branching histories clear `10x+` over flat `Chunked` and `100x+` over `BTreeSet` at `c1024` with clean `#![no_std]` + `alloc` isolation and zero `roaring` dependency, the workload evidence supports admitting `persistent-int-set` to `frost-collections` during Wave W2 integration.
