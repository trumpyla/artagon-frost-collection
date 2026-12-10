# Proposal: `PersistentIntSet` Structural-Sharing Directory and Admission Gate

## Why

`FrozenIntSet<K>` (`crates/frost-integer`) supports `O(1)` root sharing and explicit flat `Chunked` storage that shares untouched 2^16-code containers, but every update to a flat `Chunked` set copies the entire `O(C)` flat directory array. Retained-version branching workflows over hundreds or thousands of occupied chunks therefore pay linear directory copy costs on every single-key or small-delta derivation, while `std::collections::BTreeSet::clone` copies all `O(N)` keys.

[persistent-integer-storage.md](../../../docs/design/proposals/persistent-integer-storage.md) and [ADR-0024](../../../docs/design/adr/0024-persistent-int-set-admission.md) require:
1. A safe, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, `thumbv6m`-portable persistent B+ tree directory prototype (`PersistentIntSet<K>`) behind an additive Cargo feature (`persistent-int-set`) with a separate `PersistentIntSetError` (`CR-DEP-1`).
2. Comprehensive boundary, multi-version branching oracle, structural-sharing, and `FrozenIntSet` round-trip verification (`>= 92%` lines/regions, `>= 88%` functions per new file).
3. An admission benchmark comparing `PersistentIntSet<K>` against flat `FrozenIntSet::chunked()` and `BTreeSet` controls across single-key derivation, retained branching histories, lookups, algebra, and conversion costs before enabling facade re-export in `frost-collections`.

## What Changes

1. **Additive zero-`roaring` feature `persistent-int-set = []` in `crates/frost-integer`:**
   - Adds `crates/frost-integer/src/persistent/` (`mod.rs`, `limits.rs`, `container.rs`, `tree.rs`, and `#[cfg(feature = "int-set")] convert.rs`) gated strictly on `feature = "persistent-int-set"`.
   - Uses hoisted `crate::shared::Shared` (`Arc` when `target_has_atomic = "ptr"`, `Rc` otherwise) and `crate::layout::*` (`LOW_BITS = 16`, `ARRAY_MAX = 4_096`, `WORDS = 1_024`, `SPAN = 65_536`).
   - Leaves `FrozenIntSet`, `Storage<W>`, `chunked::Container`, and `IntSetError` completely unchanged (`CR-DEP-1`).
2. **Structural-sharing B+ tree directory (`PersistentIntSet<K>`):**
   - Fanout `B = 32` (`MIN_KEYS = 16`, `MAX_KEYS = 32`), immutable `LeafNode` / `InternalNode` wrapped in `Shared<Node>`, canonical 16-bit `Array` / `Bitmap` / `Full` chunk containers, `O(1)` root clone, `O(log_B C)` copy-on-write point insert/remove with full split/borrow/merge/root-collapse rebalancing, bulk insert/remove iterators, whole-subtree-reusing binary set algebra (`split_node` + `join_disjoint`), and zero-allocation stack-only iterators (`PersistentIntSetIter`, `PersistentEncodedValues`).
   - Enforces transactional per-result limits (`PersistentIntSetLimits`, separate `PersistentIntSetError`) across every derivation including no-op, self, and empty shortcuts.
   - Implements `Clone`, `Default`, `Debug`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash` (canonical content-only event stream), `ElementType`, `Cardinality`, `SetContains<K>`, `ValueElements`, and `SnapshotValue` via existing `frost_core::__private::sealed::SnapshotValue` (zero new workspace seals).
   - Provides explicit `#[cfg(feature = "int-set")]` interop (`PersistentIntSet::try_from_frozen`, `PersistentIntSet::try_to_frozen`, and `FrozenIntSet::try_to_persistent`).
3. **Contract suite and admission benchmark:**
   - Adds parameterized boundary, multi-version branching oracle, structural-sharing, limit-inheritance, codec-error, and `FrozenIntSet` interop tests in `crates/frost-integer/tests/contracts_persistent_int.rs` (curated in `catalog.json`, `0` scaffolds).
   - Adds `harness = false` admission benchmark `crates/frost-integer/benches/persistent_int_set.rs` (curated in `bench-inventory.json` and `bench-tags.json`) measuring `clone`, `point_insert`, `point_remove`, `history_v32`, `lookup.hit_50`, `iter`, `union_disjoint`, `union_overlap`, `intersection_overlap`, `difference_overlap`, `build`, `convert_from_frozen`, and `convert_to_frozen`.

## Capabilities

### New Capabilities
- `persistent-int-set`: Structural-sharing persistent integer-set family (`PersistentIntSet<K>`, `PersistentIntSetLimits`, `PersistentIntSetError`, `PersistentIntSetStats`, `PersistentIntSetIter`, `PersistentEncodedValues`), additive `persistent-int-set` feature boundary, optional `int-set` conversion bridge, and retained-version admission benchmark.

### Modified Capabilities
- None (strictly additive under `CR-DEP-1`; existing `int-set` and `succinct` capabilities remain unchanged).

## Impact

- **Workspace & Safety:** Zero new workspace crates, zero new dependencies, zero `unsafe` (`#![forbid(unsafe_code)]`), `#![no_std]` + `alloc` and `thumbv6m-none-eabi` portable via hoisted `crate::shared::Shared`, zero `roaring` resolution under standalone `persistent-int-set`.
- **Admission Evidence (Apple Silicon `aarch64-apple-darwin`, release profile):** Measured `persistent_int_set` benchmark shows `O(log C)` scaling (`point_insert`: `300 ns` at `64` chunks, `302 ns` at `256` chunks, `408 ns` at `1,024` chunks) versus linear `O(C)` flat `FrozenIntSet::chunked()` (`452 ns` -> `1,278 ns` -> `4,741 ns`, **`11.6x` faster** at `1,024` chunks) and `O(N)` `BTreeSet::clone` (`3.2 us` -> `12.5 us` -> `53.5 us`, **`131x` faster** at `1,024` chunks); retained 32-version branching lifecycle (`history_v32`) is **`10.2x` faster** than flat `Chunked` (`15.5 us` vs `158.8 us`) and **`119x` faster** than `BTreeSet` (`1.85 ms`) at `1,024` chunks; disjoint-range `union_disjoint` is **`13.9x` faster** than flat `Chunked` (`172 ns` vs `2.40 us`). Honest trade-offs: random `lookup.hit_50` pays `1.43x` tree-indirection overhead over flat `Chunked` (`15.5 us` vs `10.8 us`, still `1.98x` faster than `BTreeSet`), overlapping algebra pays `1.11x–1.57x` over flat `Chunked`, and explicit `c256` conversions cost `30.7–39.3 us`.
- **Facade Forwarding Handoff:** Wave W2 integration wires `persistent-int-set = ["domain", "frost-domain/alloc", "frost-core/alloc", "dep:frost-integer", "frost-integer/persistent-int-set"]` in `crates/frost-collections/Cargo.toml` and explicit non-glob re-exports under `frost::persistent` (never entering `default`, `alloc`, `advanced`, or `frost::prelude`), plus `Makefile` `feature-isolation`, `feature-forwarding`, and `embedded` lanes.
- **ADR Decision:** Governed by [ADR-0024](../../../docs/design/adr/0024-persistent-int-set-admission.md) and [ADR-0022](../../../docs/design/adr/0022-borrowed-views-and-frost-6am-workspace-placement.md).
