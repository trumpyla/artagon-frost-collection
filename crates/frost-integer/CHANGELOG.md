# Changelog: frost-integer

Changes to this package. Entries from before the package existed are in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Added Phase `E5` (`T51`, `T53`, `ADR-0020`) independent granular `succinct`
  feature (`frost_integer::succinct`, re-exported at `frost::succinct`,
  `frost::profile::EliasFano`, and `frost::family::*`, pulling zero `roaring`
  dependency and keeping `Storage<W>` unchanged at four variants):
  - `FrozenRankSelectBitSet`, `RankSelectLayout`, `ProbeCounts`,
    `CapacityExceeded`, and `Values`: two-level aligned 512-bit superblock
    dense/sparse directory (`S = 1,024`, dense threshold `<= 1,024` aligned
    superblocks), `universe_len() <= u32::MAX` cap returning non-`Clone` inputs
    intact above, deterministic `<= 9` rank probes and `<= 20` select probes,
    `<= 1.25` bits/universe-bit, and local `SnapshotValue`.
  - `EliasFano` frozen-only Option A profile (`SetProfile`, GAT `MapProfile`,
    `BimapSideProfile`; `E0277` firewall on `Mutable*`), `FrozenEliasFanoSet<K>`,
    `FrozenEliasFanoMap<K, V>` (`0` extra rank bytes, O(1) shared `keys_set()`),
    `EliasFanoBimapSide<K>`, `EliasFanoError`, and `Iter` over
    `K: WordCodec<Word: MachineWord> + Copy` with `u128`-safe `{0, u64::MAX}`
    span arithmetic, `RankSelect<K>`, `SnapshotValue`, `SnapshotBimapSide`, and
    optional `#[cfg(feature = "int-set")]` `try_from_int_set`/`try_to_int_set`
    bridge.
  - Added `tests/rank_select.rs` (`T-RANK_SELECT-001`..`010`),
    `tests/elias_fano.rs` (`T-ELIAS_FANO-001`..`016`), unit tests
    `T-LIB-113`..`116`, and `benches/exotic_elias_fano.rs`
    (`B-EXOTIC_ELIAS_FANO-001`, 75 cases). Formal law `[EF-SELECT]` is
    specified in [exotic.md](../../docs/design/algebra/exotic.md) and checked
    by `T-FORMAL_MODELS-072`.
- Added `integer_maps`, `integer_bags`, `integer_multimaps`, and
  `integer_bimaps` benchmark targets and listing inventories.
- Refined ranked budget errors. `BudgetExceeded` returns the input with the
  next sufficient total budget for the budget check. `StagingOverflow`
  reports the stage and wide size for addressability or rank-directory
  limits. The planner checks these limits before committing owned input.
- Added Phase `E3` shared ranked key storage, five frozen encoded collection
  families, `Encoded` profile projections, calibration benchmark, Kani proofs,
  and fuzz target under `frost_integer::integer` (re-exported at
  `frost::integer` and `frost::profile::Encoded`):
  - Shared ranked storage (`storage/rank.rs`, `storage/ranked_plan.rs`,
    `policy.rs`, `set.rs`): private `RankIndex` (`SortedZeroCost`,
    `DenseSuperblocks` with 512-bit exclusive prefix superblocks, and
    `ChunkedDirectory` with `Box<[u64]>` chunk base ranks and `[u16; 128]`
    bitmap prefixes; Roaring excluded), zero-allocation `[usize; 64]` stack
    batch kernel `rank_block` (`RANK_MISS = usize::MAX`), `IntRankedKeys`
    (with crate-internal `try_merge_entries` for single-pass key validation,
    folding, and omission), `IntRankedLayout`, `IntRankRepr`, `IntRankedPolicy`,
    `IntRankedPrice`, `IntRankedPrices`, five-stage checked `u128` +
    `Layout::array` staging ledger `IntRankedLedger`, and
    `IntSetError::{BudgetExceeded, StagingOverflow}` — with zero rank bytes
    added to `FrozenIntSet`.
  - Encoded ranked families (`map.rs`, `bag.rs`, `multimap.rs`, `bimap.rs`,
    `profile.rs`): `FrozenIntMap<K, V>` (`IntMapIter`), `FrozenIntBag<K>`
    (biased `IntBagCountRepr::{AllOne, U8, U16, U32, U64}`,
    `IntBagBuildError::{Count(BagCountOverflow), Keys(IntSetError)}`, and five
    borrowed bag operations returning Tier 1 `BagCountOverflow`),
    `FrozenIntMultimap<K, V>`, `FrozenIntSetMultimap<K, V>` (`IntFibers`,
    relational `compose`), `EncodedBimapSide<K>` (all implementing local
    `SnapshotValue`, plus `SnapshotBimapSide` on `EncodedBimapSide`), and
    frozen-only `MapProfile`, `BagProfile`, `MultimapProfile`, and
    `BimapSideProfile` impls for `Encoded` plus `FrozenMapEngine` for
    `FrozenIntMap`.
  - Verification and benchmarks: added `tests/ranked_storage.rs`
    (`T-RANKED_STORAGE-001`..`020`), `tests/ranked_map.rs`
    (`T-RANKED_MAP-001`..`014`), `tests/ranked_bag.rs`
    (`T-RANKED_BAG-001`..`018`), `tests/ranked_multimap.rs`
    (`T-RANKED_MULTIMAP-001`..`017`), `tests/policy_mutants.rs`
    (`T-POLICY_MUTANTS-001`..`003`), `src/integer/bimap.rs` tests
    (`T-LIB-098`..`102`), `fuzz/fuzz_targets/encoded_ranked_families.rs` with
    deterministic replay corpus (`T-ENCODED_RANKED_FAMILIES-001`), isolated
    `verification/kani/` (`frost-integer-kani`, `T-LIB-081`..`097`), and
    bench-only `benches/ranked_calibration.rs` (`PROBE-RANKED-01`,
    `B-RANKED_CALIBRATION-001`, `1,357` inventory cases).
    `IntRankedPolicy::auto()` crossover constants remain provisional
    (`[spike-required]`) pending dual-host native `aarch64` + `x86_64` `T33`
    calibration.
- Unified `IntKey` as a blanket trait `pub trait IntKey: WordCodec<Word: IntWord> + Copy`
  over Tier 0 `frost-domain` (`T15`), keeping `usize`/`isize` mapped
  deterministically to `Word = u64` across target pointer widths, deleting all
  15 duplicate integer codec implementations while gaining `bool` via
  `frost-domain`, adding `#[diagnostic::on_unimplemented]` guidance on `IntWord`
  and `IntKey`, and migrating all external test, benchmark, example, doc, and
  `int-key-downstream` consumers (`E0119`/`E0277` controls) to `Domain` +
  `WordCodec` / `newtype_codec!`.
- Renamed `frost-collections-integer` to `frost-integer` under Layout F1a (`T12`).
- Replaced the legacy `frost-collections-core/int-set` dependency with direct
  granular `int-set = ["dep:roaring"]` on `frost-integer` (closing `frost-r0a`),
  removing legacy passthrough features and dropping normal dependencies on
  `frost-stored` and `frost-buf`.
- Implemented local `SnapshotValue` for `FrozenIntSet<K>` and plan-side
  `TryFreezePlan<S>` for `IntSetPolicy`.
- Mixed Dense/Chunked cardinality queries borrow the overlapping Dense words.
  This removes the temporary chunk directory and container allocations from
  these queries. See the [measurement record](../../verification/integer-optimizations/mixed-count/README.md).
- Created by splitting `frost-collections` under tracker epic `frost-wlt`.
  The typed integer-set profile (the `integer` module) moved into this
  package.
- Fuzz oracle: an empty result under an `Auto` output policy may be an empty
  operand's storage, with that operand's representation. New seed
  `seed-empty-dense-operands` and a replay test. No library change.
