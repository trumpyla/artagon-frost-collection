# Tasks: `persistent-int-set-admission` (Wave W2, `frost-6am.1`)

## Phase 1: Core Structural-Sharing Implementation (`frost-integer`)

- [x] `P1-FEAT` Add additive zero-`roaring` feature `persistent-int-set = []` to `crates/frost-integer/Cargo.toml` and wire `crates/frost-integer/src/lib.rs` using hoisted `crate::shared::Shared` and `crate::layout::*`.
- [x] `P1-CORE` Implement `crates/frost-integer/src/persistent/{limits,container,tree,convert,mod}.rs`: canonical 16-bit `Array`/`Bitmap`/`Full` containers, persistent B+ tree directory (`B = 32`) with split/borrow/merge/root-collapse rebalancing, subtree-reusing binary algebra (`split_node` + `join_disjoint`), zero-alloc stack iterators, transactional limits, canonical `Eq`/`Ord`/`Hash`, `SnapshotValue`, and `#[cfg(feature = "int-set")]` `FrozenIntSet` interop.

## Phase 2: Verification, Admission Benchmark, and Metadata

- [x] `P2-TEST` Add parameterized boundary, multi-version branching oracle, structural-sharing, limit-inheritance, codec-error, and `FrozenIntSet` round-trip tests in `crates/frost-integer/tests/contracts_persistent_int.rs`, achieving `>= 92%` lines/regions and `>= 88%` functions on every new file in `crates/frost-integer/src/persistent/`.
- [x] `P2-BENCH` Add and run `harness = false` admission benchmark `crates/frost-integer/benches/persistent_int_set.rs` comparing `PersistentIntSet` against `FrozenIntSet::chunked()` and `BTreeSet` controls, and curate `bench-inventory.json`, `bench-tags.json`, and `catalog.json` (`0` scaffolds).
- [x] `P2-SPEC` Author and validate `openspec/changes/persistent-int-set-admission/` (`openspec validate persistent-int-set-admission --strict --json`).

## Phase 3: Wave W2 Serial Facade Integration (Deferred to Integrator)

- [ ] `P3-FACADE` Forward `persistent-int-set` in `crates/frost-collections/Cargo.toml`, re-export `frost::persistent::{DEFAULT_MAX_CHUNKS, DEFAULT_MAX_PAYLOAD_BYTES, PersistentEncodedValues, PersistentIntSet, PersistentIntSetError, PersistentIntSetIter, PersistentIntSetLimits, PersistentIntSetStats}` in `crates/frost-collections/src/lib.rs`, and add `persistent-int-set` lanes to `Makefile` (`feature-forwarding`, `feature-isolation`, `embedded`) and `verification/crate-standards-validation/api-obligations/frost-integer.json`.
