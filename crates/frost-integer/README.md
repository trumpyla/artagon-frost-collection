# frost-integer

`frost-integer` provides the typed integer-set profile of Frost (`FrozenIntSet`, `IntKey`, `IntSetPolicy`, `IntSetLimits`, and private sorted, dense, Roaring, and explicit chunked storage) together with the Phase `E3` Wave `E3.1` shared ranked key-storage foundation (`IntRankedKeys`, `RankIndex`, `IntRankedPolicy`, `IntRankedLayout`, `IntRankRepr`, `IntRankedPrice`, `IntRankedPrices`, `IntRankedLedger`). The package is `#![no_std]`, always uses `alloc`, enforces `#![forbid(unsafe_code)]`, and depends only on `frost-core` and `frost-domain` within the workspace.

This package is internal. Users depend on [frost-collections](../frost-collections/README.md) only.

## Contents

- The `integer` module (gated on `int-set`): `FrozenIntSet`, blanket
  `IntKey: WordCodec<Word: IntWord> + Copy` (consuming Tier 0 `frost-domain`
  codecs including `bool` and cross-target `usize`/`isize -> u64`, with
  `#[diagnostic::on_unimplemented]` guidance), `IntSetPolicy`, `IntSetLimits`,
  private set storage, and the shared ranked storage foundation
  (`IntRankedKeys`, `IntRankedPolicy`, `IntRankedLayout`, `IntRankRepr`,
  `IntRankedPrice`, `IntRankedPrices`, `IntRankedLedger`, private `RankIndex`,
  and `IntSetError::{BudgetExceeded, StagingOverflow}`). `IntRankedPolicy::auto()`
  crossover constants remain provisional (`[spike-required]`) pending dual-host
  native `aarch64` + `x86_64` `T33` calibration; concrete encoded ranked
  families (`FrozenIntMap`, `FrozenIntBag`, `FrozenIntMultimap`,
  `FrozenIntSetMultimap`, `EncodedBimapSide`) and facade re-exports are planned
  for Wave `E3.2`.
- Local `SnapshotValue` implementation for `FrozenIntSet<K>` and plan-side
  `TryFreezePlan<S>` implementation for `IntSetPolicy`.
- Re-exports `frost-core`'s root surface and `frost_domain as domain` so tests
  and doctests use the same paths as `frost`.

## Features

- `alloc`: fixed-tier marker (this crate always allocates).
- `int-set`: enables the `integer` module and private `roaring` dependency (without exposing `roaring` publicly, closing `frost-r0a`).
- `std`: forwards `std` to `frost-core`, `frost-domain`, and `roaring?`.
- `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1`: framework compatibility lines forwarded to `frost-core` and `frost-domain`.

The default features are `int-set` and `std`.

## Tests, benches and harnesses

- `tests/` holds `integer_sets`, `integer_output`, `metadata_and_factories`, and `ranked_storage` (`required-features = ["int-set"]`).
- `benches/` holds `integer_sets` and `integer_output`.
- `verification/kani/` is the isolated `frost-integer-kani` proof package (wired into `make kani` and `make bounded`, kept outside normal workspace edges).
- `fuzz/` is the isolated fuzz package (`ordered_set_algebra` and `integer_set_algebra`). `make fuzz-check` runs its library tests; `make fuzz-smoke` runs libFuzzer.
- The test catalog is `verification/metadata/catalog.json`; the bench inventory is `verification/metadata/bench-inventory.json`.

Run the package tests with:

    cargo test -p frost-integer --all-features --locked

The root `Makefile` is the only build and verification entry point. Run `make help` to list its targets.

## Documents

- [integer-sets.md](docs/integer-sets.md): Frozen integer profile

Design proposals:

- [integer-roadmap.md](../../docs/design/proposals/integer-roadmap.md): Integer collection roadmap and admission criteria
- [integer-views.md](../../docs/design/proposals/integer-views.md): Borrowed integer expressions
- [persistent-integer-storage.md](../../docs/design/proposals/persistent-integer-storage.md): Persistent integer storage: an adversarial design

Repository documents:

- [CRATES.md](../../CRATES.md): Repository crate rules
- [README.md](../../docs/README.md): Documentation index
- [crate-split-plan.md](../../docs/design/crate-split-plan.md): Crate split plan
