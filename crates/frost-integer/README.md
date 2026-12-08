# frost-integer

`frost-integer` provides the typed integer-set profile of Frost (`FrozenIntSet`, `IntKey`, `IntSetPolicy`, `IntSetLimits`, and private sorted, dense, Roaring, and explicit chunked storage), the Phase `E3` shared ranked key-storage and frozen encoded families (`IntRankedKeys`, `RankIndex`, `IntRankedPolicy`, `IntRankedLayout`, `IntRankRepr`, `IntRankedPrice`, `IntRankedPrices`, `IntRankedLedger`, `FrozenIntMap`, `FrozenIntBag`, `IntBagBuildError`, `IntBagCountRepr`, `FrozenIntMultimap`, `FrozenIntSetMultimap`, `EncodedBimapSide`, and the `Encoded` `*Profile` impls), and the Phase `E5` independent `succinct` module (`EliasFano`, `FrozenEliasFanoSet`, `FrozenEliasFanoMap`, `EliasFanoBimapSide`, `FrozenRankSelectBitSet`, `RankSelectLayout`, `ProbeCounts`, `CapacityExceeded`, `EliasFanoError`). The package is `#![no_std]`, always uses `alloc`, enforces `#![forbid(unsafe_code)]`, and depends only on `frost-core` and `frost-domain` within the workspace.

This package is internal. Users depend on [frost-collections](../frost-collections/README.md) only.

## Contents

- The `integer` module (gated on `int-set`, re-exported at `frost::integer`):
  `FrozenIntSet`, blanket `IntKey: WordCodec<Word: IntWord> + Copy` (consuming
  Tier 0 `frost-domain` codecs including `bool` and cross-target
  `usize`/`isize -> u64`, with `#[diagnostic::on_unimplemented]` guidance),
  `IntSetPolicy`, `IntSetLimits`, private set storage, shared ranked storage
  (`IntRankedKeys`, `IntRankedPolicy`, `IntRankedLayout`, `IntRankRepr`,
  `IntRankedPrice`, `IntRankedPrices`, `IntRankedLedger`, private `RankIndex`,
  and `IntSetError::{BudgetExceeded, StagingOverflow}`), and the five frozen
  encoded ranked families (`FrozenIntMap`, `FrozenIntBag` with
  `IntBagBuildError`/`IntBagCountRepr`, `FrozenIntMultimap`,
  `FrozenIntSetMultimap`, and `EncodedBimapSide`). `Encoded` implements
  `SetProfile`, `MapProfile`, `BagProfile`, `MultimapProfile`, and
  `BimapSideProfile` (frozen-only). `IntRankedPolicy::auto()` crossover
  constants remain provisional (`[spike-required]`) pending dual-host native
  `aarch64` + `x86_64` `T33` calibration.
  A ranked `BudgetExceeded` reports the total byte budget required to
  retry with the recovered input. The candidate must still satisfy staging
  limits. `StagingOverflow` gives the stage and wide size when the layout
  or its construction exceeds an addressability limit.
- The `succinct` module (Phase `E5`, gated on `succinct`, re-exported at
  `frost::succinct`, `frost::profile::EliasFano`, and `frost::family::*`,
  pulling zero `roaring` dependency and leaving `Storage<W>` strictly at its
  four variants):
  - `EliasFano` frozen-only Option A profile (`SetProfile`, GAT `MapProfile`,
    `BimapSideProfile`; `Mutable*`, bag, and multimap aliases fail `E0277`)
    over `K: WordCodec<Word: MachineWord> + Copy`, backing
    `FrozenEliasFanoSet<K>`, `FrozenEliasFanoMap<K, V>` (0 extra rank bytes,
    O(1) shared `keys_set()`), and `EliasFanoBimapSide<K>` (`SnapshotValue`,
    `SnapshotBimapSide`, `RankSelect<K>`). Worst-case footprint envelope:
    `<= 3.65625 + l <= 3.85 + l` bits/key within the `u32::MAX` high-bits cap
    (calibrated uniform corpora: `<= 6.8` b/k at `gap16`, `<= 10.8` b/k at
    `gap256`).
  - Standalone `FrozenRankSelectBitSet` (`universe_len() <= u32::MAX`,
    returning typed `Err(CapacityExceeded)` intact above), distinguishing
    `universe_len()` from `cardinality()`, guaranteeing `<= 9` probes for
    `rank1`/`rank0` and `<= 20` probes for `select1`/`select0` (measured via
    `ProbeCounts` and `*_counted`), at `<= 1.25` bits/universe-bit, with
    `RankSelectLayout` and local `SnapshotValue`.
  - When both `succinct` and `int-set` are enabled, `try_from_int_set` and
    `try_to_int_set` bridge `FrozenIntSet` and `FrozenEliasFanoSet` explicitly.
- Local `SnapshotValue` implementations for `FrozenIntSet<K>`, `IntRankedKeys<K>`,
  `FrozenIntMap<K, V>`, `FrozenIntBag<K>`, `FrozenIntMultimap<K, V>`,
  `FrozenIntSetMultimap<K, V>`, `EncodedBimapSide<K>` (also
  `SnapshotBimapSide`), `FrozenEliasFanoSet<K>`, `FrozenEliasFanoMap<K, V>`,
  `EliasFanoBimapSide<K>` (also `SnapshotBimapSide`), and
  `FrozenRankSelectBitSet`, plus plan-side `TryFreezePlan<S>` for `IntSetPolicy`.
- Re-exports `frost-core`'s root surface and `frost_domain as domain` so tests
  and doctests use the same paths as `frost`.

## Features

- `alloc`: fixed-tier marker (this crate always allocates).
- `int-set`: enables the `integer` module and private `roaring` dependency (without exposing `roaring` publicly, closing `frost-r0a`).
- `succinct`: enables the independent `succinct` module (`EliasFano`, `FrozenRankSelectBitSet`) with zero external dependencies and zero `roaring` dependency.
- `std`: forwards `std` to `frost-core`, `frost-domain`, and `roaring?`.
- `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1`: framework compatibility lines forwarded to `frost-core` and `frost-domain`.

The default features are `int-set` and `std`.

## Tests, benches and harnesses

- `tests/` holds `integer_sets`, `integer_output`, `metadata_and_factories`, `ranked_storage`, `ranked_map`, `ranked_bag`, `ranked_multimap`, and `policy_mutants` (`required-features = ["int-set"]`), plus `elias_fano` and `rank_select` (`required-features = ["succinct"]`).
- Set and output benchmarks are `integer_sets` and `integer_output`.
  `ranked_calibration` is the `PROBE-RANKED-01` harness. E4 adds
  `integer_maps`, `integer_bags`, `integer_multimaps`, and `integer_bimaps`
  with deterministic fixtures and checked inventories (`required-features = ["int-set"]`; `integer_output` also requires `std`). Phase `E5` adds
  `exotic_elias_fano` (`B-EXOTIC_ELIAS_FANO-001`, 75 cases,
  `required-features = ["succinct"]`).
- `verification/kani/` is the isolated `frost-integer-kani` proof package (wired into `make kani` and `make bounded`, kept outside normal workspace edges).
- `fuzz/` is the isolated fuzz package (`ordered_set_algebra`, `integer_set_algebra`, and `encoded_ranked_families`). `make fuzz-check` runs its library tests; `make fuzz-smoke` runs libFuzzer.
- The test catalog is `verification/metadata/catalog.json`; the bench inventory is `verification/metadata/bench-inventory.json`.

Run the package tests with:

    cargo test -p frost-integer --all-features --locked

The root `Makefile` is the only build and verification entry point. Run `make help` to list its targets.

## Documents

- [integer-sets.md](docs/integer-sets.md): Frozen integer profile
- [exotic.md](../../docs/design/algebra/exotic.md): Formal `[EF-SELECT]` contract for `EliasFano` and `FrozenRankSelectBitSet`

Design proposals:

- [integer-roadmap.md](../../docs/design/proposals/integer-roadmap.md): Integer collection roadmap and admission criteria
- [integer-views.md](../../docs/design/proposals/integer-views.md): Borrowed integer expressions
- [persistent-integer-storage.md](../../docs/design/proposals/persistent-integer-storage.md): Persistent integer storage: an adversarial design

Repository documents:

- [CRATES.md](../../CRATES.md): Repository crate rules
- [README.md](../../docs/README.md): Documentation index
- [crate-split-plan.md](../../docs/design/crate-split-plan.md): Crate split plan
