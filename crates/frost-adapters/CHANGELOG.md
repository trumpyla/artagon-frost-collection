# Changelog: frost-adapters

All notable changes to `frost-adapters` are recorded here. This crate is internal
to the Frost workspace and follows the workspace version in the root `Cargo.toml`.

## [Unreleased]

- Curated adapter contract cases in the E4 catalog. Facade tests now
  verify snapshot publication of admitted frozen adapter values across
  the versioned backends.
- Created by splitting `frost-collections-core` into `frost-core`, `frost-stored`,
  and `frost-adapters` under Layout F1a (`frost-wlt`).
- Added safe `#[repr(transparent)]` `Adapter<T>` and `Copy + Clone` `AdapterRef<'a, T: ?Sized>`
  with `#![forbid(unsafe_code)]` for all 10 non-concurrent third-party backends.
- Added extension traits (`FstFrozenExt`, `RoaringSetOps`, `FixedBitSetOps`,
  `SlotMapFrozenExt`, `SmallVecFrozenExt`, `ArrayVecFrozenExt`, `IndexSetFrozenExt`),
  `ContiguousSlice` for `SmallVecAdapter`/`ArrayVecAdapter`, and in-place
  `FreezeWith<Shrink>` on `Hashbrown*`, `Index*`, and `SmallVecAdapter`.
- Isolated the `dense_padding` Kani proof in `crates/frost-adapters/verification/kani/`.
