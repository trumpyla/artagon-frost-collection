//! The succinct integer profile: monotone `EliasFano` collections and a
//! standalone rank/select bit set.
//!
//! This module is the `succinct` feature of `frost-integer`.
//!
//! # Items
//!
//! - **[`EliasFano`] profile.** [`FrozenEliasFanoSet<K>`],
//!   [`FrozenEliasFanoMap<K, V>`] and [`EliasFanoBimapSide<K>`], for keys
//!   with `K: WordCodec<Word: MachineWord> + Copy`. The queries are
//!   `contains`, `rank`, `select`, `next_geq` and `prev_leq`. `rank(x)`
//!   counts the keys strictly less than `x`. `select`, `next_geq` and
//!   `prev_leq` return `None` when no key qualifies. The sets implement
//!   [`RankSelect`](crate::read::RankSelect).
//! - **[`FrozenRankSelectBitSet`].** A standalone bit set that keeps
//!   `universe_len()` separate from `cardinality()`. It accepts
//!   `universe_len() <= u32::MAX` and returns the typed [`CapacityExceeded`]
//!   error above that limit. A `rank` query reads at most 9 stored array
//!   elements and a `select` query at most 20, for every bit pattern.
//!   [`ProbeCounts`] and the `*_counted` queries report those reads.
//!   [`RankSelectLayout`] gives the array sizes of a universe before any bit
//!   is known.
//! - **Frozen only.** No `Mutable*` family accepts the [`EliasFano`]
//!   profile, and the profile has no bag and no multimap.
//!
//! # Size
//!
//! A [`FrozenRankSelectBitSet`] stores at most 1.25 bits for each universe
//! bit: the bits, 32 bits for each 512-bit superblock, 32 bits for each
//! 1,024 equal bits, and the explicit positions of sparse select blocks.
//!
//! An `EliasFano` set of `n` keys stores `l` low bits for each key, with
//! `l = floor(log2(span / n))`, and fewer than `3n + 1` high bits with their
//! rank/select directories. A map adds only its values.
//!
//! # Feature contract
//!
//! - `succinct` and `int-set` are independent. Each builds alone, and both
//!   build together. With both, `FrozenEliasFanoSet::try_from_int_set` and
//!   `FrozenEliasFanoSet::try_to_int_set` copy keys between the two sets.
//! - `succinct` builds under `no_std` with `alloc` and does not need `std`.
//! - `succinct` activates no dependency. It never resolves `roaring`; only
//!   `int-set` does.
//! - The crate forbids `unsafe` code, so this module has none.
//! - The feature is additive. It does not change the representation, bounds
//!   or freeze partner of `FrozenIntSet` or of any other `int-set` type. The
//!   private `Storage<W>` of `int-set` keeps its four variants (`Sorted`,
//!   `Dense`, `Roaring`, `Chunked`). `EliasFano` is a separate profile, not
//!   a fifth variant.

mod bimap;
#[cfg(feature = "int-set")]
mod bridge;
mod elias_fano;
mod map;
mod profile;
mod rank_select;

pub use bimap::EliasFanoBimapSide;
pub use elias_fano::{EliasFanoError, FrozenEliasFanoSet, Iter};
pub use map::FrozenEliasFanoMap;
pub use profile::EliasFano;
pub use rank_select::{
    CapacityExceeded, FrozenRankSelectBitSet, ProbeCounts, RankSelectLayout, Values,
};
