//! The succinct integer profile: monotone `EliasFano` collections and a
//! standalone rank/select bit set.
//!
//! This module is the `succinct` feature of `frost-integer`. Phase `E5` task
//! `T51` adds the feature gate and this module. The module defines no item
//! yet: task `T53` adds the items listed under "Planned items". Until then,
//! `succinct` adds no public item and changes no existing type.
//!
//! # Feature contract
//!
//! These rules hold now, and `T53` must keep them:
//!
//! - `succinct` and `int-set` are independent. Each builds alone, and both
//!   build together.
//! - `succinct` builds under `no_std` and does not need `std`. Its items will
//!   allocate; the crate links `alloc` for this feature when the first one
//!   lands.
//! - `succinct` activates no dependency. It never resolves `roaring`; only
//!   `int-set` does.
//! - The crate forbids `unsafe` code, so this module has none.
//! - The feature is additive. It does not change the representation, bounds
//!   or freeze partner of `FrozenIntSet` or of any other `int-set` type. The
//!   private `Storage<W>` of `int-set` keeps its four variants (`Sorted`,
//!   `Dense`, `Roaring`, `Chunked`). `EliasFano` is a separate profile, not
//!   a fifth variant.
//!
//! # Planned items
//!
//! ADR-0020 (decision `D5-3`) and the `succinct-elias-fano` specification
//! record the decisions below. None of them is implemented in this module.
//!
//! - **`EliasFano` profile.** `FrozenEliasFanoSet<K>`,
//!   `FrozenEliasFanoMap<K, V>` and `EliasFanoBimapSide<K>`, for keys with
//!   `K: WordCodec<Word: MachineWord> + Copy`. The queries are `contains`,
//!   `rank`, `select`, `next_geq` and `prev_leq`. `rank(x)` counts the keys
//!   strictly less than `x`. A query outside the stored range returns `None`.
//! - **`FrozenRankSelectBitSet`.** A standalone bit set that keeps
//!   `universe_len()` separate from `cardinality()`. It accepts
//!   `universe_len() <= u32::MAX` and returns a typed `CapacityExceeded`
//!   error above that limit. A `rank` query reads at most 9 array elements
//!   and a `select` query at most 20.
//! - **Frozen only.** No `Mutable*` family accepts the `EliasFano` profile.
