//! Plain-data E0–E4 benchmark workload generators, independent reference
//! oracles, exact hit-rate query schedulers, and cold-cache LLC eviction
//! helpers (`CR-BOUND-1`).
//!
//! Everything in this module depends strictly on `std` and returns plain Rust
//! data (`u64` codes, closed `(lo, hi)` interval endpoints, and `BTreeMap`
//! reference oracles) so benchmark suites across `frost-integer` and
//! `frost-interval` share deterministic inputs without linking any Frost
//! library crate into `frost-test-support`.
//!
//! # Examples
//!
//! ```
//! use frost_test_support::bench_workloads::{
//!     BagCountWidth, BagOpKind, BenchWorkloadError, KeyRegime, build_bag_fixture,
//!     build_bimap_fixture, build_compose_fixture, build_disjoint_interval_fixture,
//!     build_map_fixture, build_multimap_fixture, build_overlap_tree_fixture,
//!     generate_unique_keys, try_build_query_batch,
//! };
//!
//! // Empty sets reject positive hit rates and admit 0% hit (100% miss).
//! assert_eq!(
//!     try_build_query_batch(1, &[], 100, 10),
//!     Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: 10 })
//! );
//! let empty_q = try_build_query_batch(1, &[], 100, 0).unwrap();
//! assert_eq!(empty_q.expected_hits, 0);
//! assert!(empty_q.expected_ranks.iter().all(Option::is_none));
//!
//! // Nonempty keys produce exact hit counts across all normative hit rates.
//! let keys = generate_unique_keys(0xA11C_E001, 64, KeyRegime::ClusteredChunks);
//! assert_eq!(keys.len(), 64);
//! for pct in [0, 10, 50, 90, 100] {
//!     let batch = try_build_query_batch(0xB22D_F002, &keys, 100, pct).unwrap();
//!     assert_eq!(batch.expected_hits, pct);
//!     assert_eq!(
//!         batch.expected_ranks.iter().filter(|r| r.is_some()).count(),
//!         pct
//!     );
//! }
//!
//! // Map, bag, multimap, compose, bimap, and interval fixtures build deterministic oracles.
//! let map_fx = build_map_fixture(7, 32, KeyRegime::UniformGap16);
//! assert_eq!(map_fx.oracle.len(), 32);
//!
//! let bag_fx = build_bag_fixture(9, 24, KeyRegime::DenseContiguous, BagCountWidth::U16);
//! assert_eq!(bag_fx.oracle.len(), 24);
//! let sum_oracle = bag_fx.oracle_apply(BagOpKind::Sum);
//! assert!(sum_oracle.len() >= 24);
//!
//! let mm_fx = build_multimap_fixture(11, 16, KeyRegime::UniformGap16);
//! assert_eq!(mm_fx.sequence_oracle.len(), 16);
//! assert_eq!(mm_fx.distinct_oracle.len(), 16);
//!
//! let comp_fx = build_compose_fixture(13, 20);
//! assert!(!comp_fx.join_oracle.is_empty());
//!
//! let bm_fx = build_bimap_fixture(15, 20, KeyRegime::SparseWide64);
//! assert_eq!(bm_fx.forward_oracle.len(), 20);
//! assert_eq!(bm_fx.reverse_oracle.len(), 20);
//!
//! let iv_fx = build_disjoint_interval_fixture(17, 16);
//! assert_eq!(iv_fx.runs.len(), 16);
//! assert_eq!(iv_fx.try_point_queries(18, 100, 50).unwrap().expected_hits, 50);
//! assert!(build_disjoint_interval_fixture(17, 0).try_point_queries(18, 100, 10).is_err());
//!
//! let tree_fx = build_overlap_tree_fixture(19, 24, 4);
//! assert_eq!(tree_fx.spans.len(), 24);
//! assert_eq!(tree_fx.try_stab_queries(20, 100, 90).unwrap().expected_hits, 90);
//! assert!(build_overlap_tree_fixture(19, 0, 4).try_stab_queries(20, 100, 50).is_err());
//! ```

use crate::bench::listing;
use crate::workload::Rng;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Minimum host LLC byte size (`64 KiB`) required to admit cold-cache timed cases.
pub const MIN_LLC_BYTES: usize = 65_536;

const CACHE_LINE_U64S: usize = 8;

/// Error returned when a benchmark workload or hit-rate query batch violates
/// structural preconditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchWorkloadError {
    /// Query batch length must be strictly positive.
    ZeroBatchLen,
    /// Hit percentage must lie in `0..=100`.
    HitPercentOutOfRange(usize),
    /// `batch_len * hit_pct` is not divisible by `100`, preventing an exact hit count.
    NonExactHitCount {
        /// Number of queries in the batch.
        batch_len: usize,
        /// Requested hit percentage.
        hit_pct: usize,
    },
    /// A positive hit percentage was requested on an empty collection (`N = 0`).
    PositiveHitRateOnEmptySet {
        /// Requested positive hit percentage.
        hit_pct: usize,
    },
}

impl fmt::Display for BenchWorkloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ZeroBatchLen => f.write_str("query batch_len must be at least 1"),
            Self::HitPercentOutOfRange(pct) => {
                write!(f, "hit_pct={pct} lies outside 0..=100")
            }
            Self::NonExactHitCount { batch_len, hit_pct } => write!(
                f,
                "batch_len={batch_len} and hit_pct={hit_pct} do not yield an exact integer hit count"
            ),
            Self::PositiveHitRateOnEmptySet { hit_pct } => write!(
                f,
                "cannot satisfy positive hit_pct={hit_pct} against an empty N=0 fixture"
            ),
        }
    }
}

impl std::error::Error for BenchWorkloadError {}

// ---------------------------------------------------------------------------
// Standard benchmark payload carriers (ZST, 4 B, 64 B, 256 B)
// ---------------------------------------------------------------------------

/// Deterministic payload constructor and non-zero checksum used across map,
/// multimap, and interval benchmarks.
pub trait BenchPayload: Clone + Eq + fmt::Debug {
    /// Short dot-segment tag (`"zst"`, `"4b"`, `"64b"`, `"256b"`).
    const TAG: &'static str;

    /// Construct a deterministic payload value from a canonical rank or index.
    fn from_rank(rank: usize) -> Self;

    /// Non-trivial `u64` digest of the payload value for timed loop accumulation.
    fn checksum(&self) -> u64;
}

impl BenchPayload for () {
    const TAG: &'static str = "zst";

    #[inline]
    fn from_rank(_rank: usize) -> Self {}

    #[inline]
    fn checksum(&self) -> u64 {
        1
    }
}

impl BenchPayload for u32 {
    const TAG: &'static str = "4b";

    #[inline]
    fn from_rank(rank: usize) -> Self {
        u32::try_from(rank & 0x7FFF_FFFF)
            .expect("masked rank fits u32")
            .wrapping_mul(0x9E37_79B1)
            | 1
    }

    #[inline]
    fn checksum(&self) -> u64 {
        u64::from(*self)
    }
}

/// Inline `64 B` (`8 x u64`) cache-line payload carrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Payload64B(pub [u64; 8]);

impl BenchPayload for Payload64B {
    const TAG: &'static str = "64b";

    #[inline]
    fn from_rank(rank: usize) -> Self {
        let base = u64::try_from(rank)
            .expect("rank fits u64")
            .wrapping_add(1)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut words = [0_u64; 8];
        for (slot, word) in words.iter_mut().enumerate() {
            let offset = u64::try_from(slot).expect("slot fits u64");
            *word = base.rotate_left(u32::try_from(slot * 7).expect("shift fits u32")) ^ offset;
        }
        Self(words)
    }

    #[inline]
    fn checksum(&self) -> u64 {
        self.0[0].wrapping_add(self.0[3]).wrapping_add(self.0[7]) | 1
    }
}

/// Inline `256 B` (`32 x u64`) four-cache-line payload carrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Payload256B(pub [u64; 32]);

impl BenchPayload for Payload256B {
    const TAG: &'static str = "256b";

    #[inline]
    fn from_rank(rank: usize) -> Self {
        let base = u64::try_from(rank)
            .expect("rank fits u64")
            .wrapping_add(1)
            .wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mut words = [0_u64; 32];
        for (slot, word) in words.iter_mut().enumerate() {
            let offset = u64::try_from(slot).expect("slot fits u64");
            *word = base.wrapping_add(offset.wrapping_mul(0x94D0_49BB_1331_11EB));
        }
        Self(words)
    }

    #[inline]
    fn checksum(&self) -> u64 {
        self.0[0]
            .wrapping_add(self.0[11])
            .wrapping_add(self.0[23])
            .wrapping_add(self.0[31])
            | 1
    }
}

// ---------------------------------------------------------------------------
// Key distribution regimes & exact hit-rate query batch scheduler
// ---------------------------------------------------------------------------

/// Key distribution regime for integer-coded benchmarks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRegime {
    /// Monotone sequence with pseudorandom positive gaps in `1..=31` (mean gap ~16).
    UniformGap16,
    /// Contiguous dense run `[base, base + n)` exercising dense bitmaps and superblocks.
    DenseContiguous,
    /// `2^16`-aligned chunks alternating sparse, medium, and dense populations.
    ClusteredChunks,
    /// Wide `u64` codes spanning `> 2^32` to exercise sorted rank indexes.
    SparseWide64,
}

impl KeyRegime {
    /// Canonical dot-separated benchmark case segment for this regime.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::UniformGap16 => "random16",
            Self::DenseContiguous => "dense_contig",
            Self::ClusteredChunks => "clustered_chunks",
            Self::SparseWide64 => "sparse_wide",
        }
    }
}

/// Generate `n` strictly ascending distinct `u64` keys under `regime`.
///
/// # Panics
///
/// Panics only if `n` exceeds `u64` capacity on an impossible target architecture.
pub fn generate_unique_keys(seed: u64, n: usize, regime: KeyRegime) -> Vec<u64> {
    if n == 0 {
        return Vec::new();
    }
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(n);
    match regime {
        KeyRegime::UniformGap16 => {
            let mut cur = 16 + rng.below(64);
            for _ in 0..n {
                out.push(cur);
                cur = cur.checked_add(1 + rng.below(31)).expect("key fits u64");
            }
        }
        KeyRegime::DenseContiguous => {
            let base = 1024 + rng.below(4096);
            for idx in 0..n {
                let offset = u64::try_from(idx).expect("index fits u64");
                out.push(base + offset);
            }
        }
        KeyRegime::ClusteredChunks => {
            let mut chunk_idx = 1_u64;
            while out.len() < n {
                let remaining = n - out.len();
                let mode = chunk_idx % 3;
                let target_in_chunk = match mode {
                    0 => remaining.min(16),
                    1 => remaining.min(512),
                    _ => remaining.min(8192),
                };
                let chunk_base = chunk_idx << 16;
                let stride = match mode {
                    0 => 1024_u64,
                    1 => 64_u64,
                    _ => 1_u64,
                };
                for slot in 0..target_in_chunk {
                    let step = u64::try_from(slot).expect("slot fits u64") * stride;
                    out.push(chunk_base + step);
                }
                chunk_idx += 2 + rng.below(3);
            }
        }
        KeyRegime::SparseWide64 => {
            let mut cur = (1_u64 << 33) + rng.below(1 << 20);
            for _ in 0..n {
                out.push(cur);
                let jump = (1_u64 << 18) + rng.below(1 << 20);
                cur = cur.checked_add(jump).expect("wide key fits u64");
            }
        }
    }
    debug_assert_eq!(out.len(), n);
    debug_assert!(out.windows(2).all(|w| w[0] < w[1]));
    out
}

/// Deterministic query batch with exact verified hit count and per-slot expected ranks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryBatch {
    /// Query keys in execution order.
    pub queries: Vec<u64>,
    /// Exact rank (`0..sorted_unique.len()`) expected for each query slot, or `None` on miss.
    pub expected_ranks: Vec<Option<usize>>,
    /// Exact number of present queries in `queries`.
    pub expected_hits: usize,
}

/// Build a deterministic query batch of length `batch_len` with an exact
/// `hit_pct` (`0..=100`) hit rate against strictly ascending `sorted_unique`.
///
/// # Errors
///
/// Returns [`BenchWorkloadError`] when `batch_len == 0`, `hit_pct > 100`,
/// `(batch_len * hit_pct) % 100 != 0`, or `sorted_unique.is_empty() && hit_pct > 0`.
///
/// # Panics
///
/// Panics if `sorted_unique` is not strictly ascending or if an internal sanity
/// check on the generated hit count fails.
pub fn try_build_query_batch(
    seed: u64,
    sorted_unique: &[u64],
    batch_len: usize,
    hit_pct: usize,
) -> Result<QueryBatch, BenchWorkloadError> {
    if batch_len == 0 {
        return Err(BenchWorkloadError::ZeroBatchLen);
    }
    if hit_pct > 100 {
        return Err(BenchWorkloadError::HitPercentOutOfRange(hit_pct));
    }
    if !(batch_len * hit_pct).is_multiple_of(100) {
        return Err(BenchWorkloadError::NonExactHitCount { batch_len, hit_pct });
    }
    if sorted_unique.is_empty() && hit_pct > 0 {
        return Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct });
    }
    assert!(
        sorted_unique.windows(2).all(|w| w[0] < w[1]),
        "sorted_unique must be strictly ascending"
    );

    let expected_hits = (batch_len * hit_pct) / 100;
    let miss_count = batch_len - expected_hits;
    let mut rng = Rng::new(seed);
    let mut slots: Vec<(u64, Option<usize>)> = Vec::with_capacity(batch_len);

    if !sorted_unique.is_empty() {
        let len_u64 = u64::try_from(sorted_unique.len()).expect("len fits u64");
        for _ in 0..expected_hits {
            let rank = usize::try_from(rng.below(len_u64)).expect("rank fits usize");
            slots.push((sorted_unique[rank], Some(rank)));
        }
    }

    let misses = generate_guaranteed_misses(&mut rng, sorted_unique, miss_count);
    for miss in misses {
        slots.push((miss, None));
    }

    shuffle_slice(&mut rng, &mut slots);

    let mut queries = Vec::with_capacity(batch_len);
    let mut expected_ranks = Vec::with_capacity(batch_len);
    let mut verified_hits = 0_usize;
    for (q, rank) in slots {
        let oracle_rank = sorted_unique.binary_search(&q).ok();
        assert_eq!(oracle_rank, rank, "query batch oracle rank mismatch");
        if oracle_rank.is_some() {
            verified_hits += 1;
        }
        queries.push(q);
        expected_ranks.push(oracle_rank);
    }
    assert_eq!(verified_hits, expected_hits, "exact hit count mismatch");

    Ok(QueryBatch {
        queries,
        expected_ranks,
        expected_hits,
    })
}

fn generate_guaranteed_misses(rng: &mut Rng, sorted_unique: &[u64], count: usize) -> Vec<u64> {
    let mut out = Vec::with_capacity(count);
    if sorted_unique.is_empty() {
        for idx in 0..count {
            let base = u64::try_from(idx).expect("idx fits u64") * 17 + 1;
            out.push(base + rng.below(16));
        }
        return out;
    }

    let min_key = sorted_unique[0];
    let max_key = sorted_unique[sorted_unique.len() - 1];
    let span = max_key.saturating_sub(min_key).saturating_add(1_048_576);
    let mut fallback = max_key.checked_add(1).unwrap_or(1);

    while out.len() < count {
        let probe = if rng.below(4) == 0 && min_key > 1 {
            rng.below(min_key)
        } else {
            min_key.saturating_add(rng.below(span))
        };
        if sorted_unique.binary_search(&probe).is_err() {
            out.push(probe);
        } else {
            while sorted_unique.binary_search(&fallback).is_ok() {
                fallback = fallback.wrapping_add(1);
            }
            out.push(fallback);
            fallback = fallback.wrapping_add(1);
        }
    }
    out
}

fn shuffle_slice<T>(rng: &mut Rng, slice: &mut [T]) {
    for i in (1..slice.len()).rev() {
        let bound = u64::try_from(i + 1).expect("index fits u64");
        let j = usize::try_from(rng.below(bound)).expect("index fits usize");
        slice.swap(i, j);
    }
}

// ---------------------------------------------------------------------------
// 1. Map workload & oracle
// ---------------------------------------------------------------------------

/// Plain-data workload and `BTreeMap` reference oracle for `FrozenIntMap` benchmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapBenchFixture {
    /// Strictly ascending distinct keys of cardinality `n`.
    pub sorted_keys: Vec<u64>,
    /// Shuffled `(key, value_rank)` input entries (including overwritten earlier duplicates).
    pub emitted_entries: Vec<(u64, usize)>,
    /// Reference last-value-wins oracle mapping each distinct key to its canonical rank `0..n`.
    pub oracle: BTreeMap<u64, usize>,
}

/// Build a deterministic map workload of `n` distinct keys under `regime`.
///
/// Emits `~n / 16` earlier duplicate keys with stale ranks before the winning
/// final `(key, rank)` entries so last-value-wins deduplication is exercised
/// and verified against the independent `BTreeMap` oracle.
///
/// # Panics
///
/// Panics if the independent `BTreeMap` oracle disagrees with the canonical rank assignment.
pub fn build_map_fixture(seed: u64, n: usize, regime: KeyRegime) -> MapBenchFixture {
    let sorted_keys = generate_unique_keys(seed, n, regime);
    let mut rng = Rng::new(seed ^ 0x4D41_505F_4649_5854);
    let mut winners: Vec<(u64, usize)> = sorted_keys
        .iter()
        .copied()
        .enumerate()
        .map(|(rank, key)| (key, rank))
        .collect();
    shuffle_slice(&mut rng, &mut winners);

    let dup_count = (n / 16).min(1024);
    let mut emitted_entries = Vec::with_capacity(n + dup_count);
    for &(key, winner_rank) in winners.iter().take(dup_count) {
        let stale_rank = (winner_rank + 1) % n.max(1);
        emitted_entries.push((key, stale_rank));
    }
    emitted_entries.extend_from_slice(&winners);

    let oracle: BTreeMap<u64, usize> = emitted_entries.iter().copied().collect();
    assert_eq!(oracle.len(), n);
    for (rank, &key) in sorted_keys.iter().enumerate() {
        assert_eq!(oracle.get(&key), Some(&rank));
    }

    MapBenchFixture {
        sorted_keys,
        emitted_entries,
        oracle,
    }
}

// ---------------------------------------------------------------------------
// 2. Bag workload & 5-op multiset algebra oracle
// ---------------------------------------------------------------------------

/// Target count-column width regime for `FrozenIntBag` benchmarks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BagCountWidth {
    /// Every support key has multiplicity `1` (`0` count bytes).
    AllOne,
    /// Maximum multiplicity in `2..=256` (`1 B` per support key).
    U8,
    /// Maximum multiplicity in `257..=65_536` (`2 B` per support key).
    U16,
    /// Maximum multiplicity in `65_537..=(u32::MAX as u64 + 1)` (`4 B` per support key).
    U32,
    /// Maximum multiplicity above `u32::MAX as u64 + 1` (`8 B` per support key).
    U64,
}

impl BagCountWidth {
    /// Canonical dot-separated benchmark tag for this count width.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::AllOne => "all_one",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
        }
    }

    fn count_for_rank(self, rank: usize, rng: &mut Rng) -> u64 {
        match self {
            Self::AllOne => 1,
            Self::U8 => {
                if rank == 0 {
                    200
                } else {
                    1 + rng.below(256)
                }
            }
            Self::U16 => {
                if rank == 0 {
                    40_000
                } else {
                    1 + rng.below(65_536)
                }
            }
            Self::U32 => {
                if rank == 0 {
                    100_000_000
                } else {
                    1 + rng.below(1_000_000)
                }
            }
            Self::U64 => {
                if rank == 0 {
                    (1_u64 << 34) + 7
                } else {
                    1 + rng.below(1_u64 << 24)
                }
            }
        }
    }
}

/// The five pointwise multiset operations on bags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BagOpKind {
    /// Pointwise addition (`a + b`).
    Sum,
    /// Pointwise maximum (`max(a, b)`).
    MaxUnion,
    /// Pointwise minimum (`min(a, b)`).
    Intersection,
    /// Pointwise saturating subtraction (`a.saturating_sub(b)`).
    Difference,
    /// Pointwise absolute difference (`a.abs_diff(b)`).
    AbsoluteDifference,
}

impl BagOpKind {
    /// Canonical benchmark operation suffix.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::MaxUnion => "max_union",
            Self::Intersection => "intersection",
            Self::Difference => "difference",
            Self::AbsoluteDifference => "absolute_difference",
        }
    }
}

/// Plain-data workload and multiset reference oracle for `FrozenIntBag` benchmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BagBenchFixture {
    /// Strictly ascending distinct support keys of cardinality `n`.
    pub sorted_keys: Vec<u64>,
    /// Emitted `(key, count)` pairs (including split repeated keys and zero-count entries).
    pub emitted_counts: Vec<(u64, u64)>,
    /// Partner `(key, count)` pairs sharing ~50% of keys with disjoint extras for binary algebra.
    pub partner_counts: Vec<(u64, u64)>,
    /// Reference support map (`count >= 1`) for the primary bag.
    pub oracle: BTreeMap<u64, u64>,
    /// Reference support map (`count >= 1`) for the partner bag.
    pub partner_oracle: BTreeMap<u64, u64>,
    /// Exact sum of all multiplicities in `oracle`.
    pub total_count: u64,
}

impl BagBenchFixture {
    /// Compute the exact reference support map (`count >= 1`) for `op` between
    /// `self.oracle` and `self.partner_oracle`.
    ///
    /// # Panics
    ///
    /// Panics if `BagOpKind::Sum` overflows `u64`.
    pub fn oracle_apply(&self, op: BagOpKind) -> BTreeMap<u64, u64> {
        let mut all_keys: BTreeSet<u64> = self.oracle.keys().copied().collect();
        all_keys.extend(self.partner_oracle.keys().copied());
        let mut result = BTreeMap::new();
        for key in all_keys {
            let a = self.oracle.get(&key).copied().unwrap_or(0);
            let b = self.partner_oracle.get(&key).copied().unwrap_or(0);
            let c = match op {
                BagOpKind::Sum => a.checked_add(b).expect("benchmark bag sum fits u64"),
                BagOpKind::MaxUnion => a.max(b),
                BagOpKind::Intersection => a.min(b),
                BagOpKind::Difference => a.saturating_sub(b),
                BagOpKind::AbsoluteDifference => a.abs_diff(b),
            };
            if c > 0 {
                result.insert(key, c);
            }
        }
        result
    }
}

/// Build a deterministic bag workload of `n` distinct support keys under
/// `regime` and `width`.
///
/// # Panics
///
/// Panics if the summed counts overflow `u64` or disagree with the oracle.
pub fn build_bag_fixture(
    seed: u64,
    n: usize,
    regime: KeyRegime,
    width: BagCountWidth,
) -> BagBenchFixture {
    let total_pool = generate_unique_keys(seed, n + (n / 2), regime);
    let sorted_keys: Vec<u64> = total_pool.iter().copied().take(n).collect();
    let mut rng = Rng::new(seed ^ 0x4241_475F_4649_5854);

    let mut emitted_counts = Vec::with_capacity(n + (n / 16) + 2);
    for (rank, &key) in sorted_keys.iter().enumerate() {
        let count = width.count_for_rank(rank, &mut rng);
        if count >= 2 && rank % 16 == 1 {
            let first_half = count / 2;
            emitted_counts.push((key, first_half));
            emitted_counts.push((key, count - first_half));
        } else {
            emitted_counts.push((key, count));
        }
    }
    if !total_pool.is_empty() && total_pool.len() > n {
        emitted_counts.push((total_pool[n], 0));
    }
    shuffle_slice(&mut rng, &mut emitted_counts);

    let partner_start = n / 2;
    let mut partner_counts = Vec::with_capacity(n);
    for (idx, &key) in total_pool.iter().skip(partner_start).take(n).enumerate() {
        let count = width.count_for_rank(idx, &mut rng);
        partner_counts.push((key, count));
    }
    shuffle_slice(&mut rng, &mut partner_counts);

    let oracle = fold_bag_oracle(&emitted_counts);
    let partner_oracle = fold_bag_oracle(&partner_counts);
    assert_eq!(oracle.len(), n);
    let total_count = oracle.values().copied().fold(0_u64, |acc, c| {
        acc.checked_add(c).expect("bag total fits u64")
    });

    BagBenchFixture {
        sorted_keys,
        emitted_counts,
        partner_counts,
        oracle,
        partner_oracle,
        total_count,
    }
}

fn fold_bag_oracle(pairs: &[(u64, u64)]) -> BTreeMap<u64, u64> {
    let mut map = BTreeMap::new();
    for &(key, count) in pairs {
        if count == 0 {
            continue;
        }
        let entry = map.entry(key).or_insert(0_u64);
        *entry = entry.checked_add(count).expect("oracle bag count fits u64");
    }
    map
}

// ---------------------------------------------------------------------------
// 3. Multimap & relational composition workloads & oracles
// ---------------------------------------------------------------------------

/// Plain-data workload and dual sequence/set reference oracles for
/// `FrozenIntMultimap` and `FrozenIntSetMultimap`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultimapBenchFixture {
    /// Strictly ascending distinct keys of cardinality `n`.
    pub sorted_keys: Vec<u64>,
    /// Shuffled `(key, value_code)` pairs with `1..=4` values per key and intra-fiber repeats.
    pub emitted_entries: Vec<(u64, u64)>,
    /// Reference sequence-multimap fibers (input order, duplicates retained).
    pub sequence_oracle: BTreeMap<u64, Vec<u64>>,
    /// Reference set-multimap fibers (strictly ascending, duplicates removed).
    pub distinct_oracle: BTreeMap<u64, Vec<u64>>,
    /// Deterministic `(key, value_code, expected_present)` probes for `contains_entry`.
    pub entry_probes: Vec<(u64, u64, bool)>,
}

/// Build a deterministic multimap workload of `n` distinct keys under `regime`.
///
/// # Panics
///
/// Panics only if an index exceeds `u64` capacity on an impossible target architecture.
pub fn build_multimap_fixture(seed: u64, n: usize, regime: KeyRegime) -> MultimapBenchFixture {
    let sorted_keys = generate_unique_keys(seed, n, regime);
    let mut rng = Rng::new(seed ^ 0x4D4D_4150_4649_5854);

    let mut emitted_entries = Vec::with_capacity(n.saturating_mul(3));
    for (rank, &key) in sorted_keys.iter().enumerate() {
        let degree = 1 + (rank % 4);
        let base_val = (u64::try_from(rank).expect("rank fits u64") + 1) * 100;
        for slot in 0..degree {
            let val = if slot == 3 {
                // Deliberate intra-fiber repeat so sequence vs set fibers diverge observably.
                base_val + 1
            } else {
                // Emit out of order within the fiber so set-fiber sorting does real work.
                base_val + u64::try_from(degree - slot).expect("degree fits u64")
            };
            emitted_entries.push((key, val));
        }
    }
    shuffle_slice(&mut rng, &mut emitted_entries);

    let mut sequence_oracle: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &(k, v) in &emitted_entries {
        sequence_oracle.entry(k).or_default().push(v);
    }
    let mut distinct_oracle: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (k, fiber) in &sequence_oracle {
        let mut sorted = fiber.clone();
        sorted.sort_unstable();
        sorted.dedup();
        distinct_oracle.insert(*k, sorted);
    }

    let probe_len = 256_usize;
    let mut entry_probes = Vec::with_capacity(probe_len);
    for idx in 0..probe_len {
        if !sorted_keys.is_empty() && idx % 2 == 0 {
            let key = sorted_keys[idx % sorted_keys.len()];
            let fiber = &distinct_oracle[&key];
            let val = fiber[idx % fiber.len()];
            entry_probes.push((key, val, true));
        } else if !sorted_keys.is_empty() && idx % 4 == 1 {
            let key = sorted_keys[idx % sorted_keys.len()];
            let absent_val = u64::MAX - u64::try_from(idx).expect("idx fits u64");
            entry_probes.push((key, absent_val, false));
        } else {
            let absent_key = u64::MAX - u64::try_from(idx).expect("idx fits u64");
            entry_probes.push((absent_key, 101, false));
        }
    }

    MultimapBenchFixture {
        sorted_keys,
        emitted_entries,
        sequence_oracle,
        distinct_oracle,
        entry_probes,
    }
}

/// Plain-data two-hop relational composition workload and independent join oracle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeBenchFixture {
    /// Left relation `(a, b)` pairs.
    pub left_entries: Vec<(u64, u64)>,
    /// Right relation `(b, c)` pairs.
    pub right_entries: Vec<(u64, u64)>,
    /// Exact reference relational join `a -> sorted_unique({ c | exists b: (a, b) in L and (b, c) in R })`.
    pub join_oracle: BTreeMap<u64, Vec<u64>>,
}

/// Build a deterministic relational composition workload with diamond joins
/// (`a -> b1 -> c` and `a -> b2 -> c`) and unmatched middle keys.
///
/// # Panics
///
/// Panics only if an index exceeds `u64` capacity on an impossible target architecture.
pub fn build_compose_fixture(seed: u64, distinct_left: usize) -> ComposeBenchFixture {
    let left_keys = generate_unique_keys(seed, distinct_left, KeyRegime::UniformGap16);
    let middle_pool = generate_unique_keys(
        seed ^ 0x1111_2222,
        distinct_left.saturating_mul(2).max(4),
        KeyRegime::DenseContiguous,
    );
    let right_pool = generate_unique_keys(
        seed ^ 0x3333_4444,
        distinct_left.saturating_mul(2).max(4),
        KeyRegime::UniformGap16,
    );
    let mut rng = Rng::new(seed ^ 0x434F_4D50_4F53_4531);

    let mut left_entries = Vec::with_capacity(distinct_left.saturating_mul(3));
    for (idx, &a) in left_keys.iter().enumerate() {
        let m0 = middle_pool[idx % middle_pool.len()];
        let m1 = middle_pool[(idx + 1) % middle_pool.len()];
        left_entries.push((a, m0));
        left_entries.push((a, m1));
        if idx % 3 == 0 {
            // Unmatched dead-end middle key.
            left_entries.push((a, u64::MAX - u64::try_from(idx).expect("idx fits u64")));
        }
    }
    shuffle_slice(&mut rng, &mut left_entries);

    let mut right_entries = Vec::with_capacity(middle_pool.len().saturating_mul(2));
    for (idx, &b) in middle_pool.iter().enumerate() {
        // Omit every 5th middle key so some left keys have partial or empty images.
        if idx % 5 == 4 {
            continue;
        }
        // Adjacent middle keys `m0` and `m1` share `c_shared` to force diamond deduplication.
        let c_shared = right_pool[(idx / 2) % right_pool.len()];
        let c_extra = right_pool[(idx + 3) % right_pool.len()];
        right_entries.push((b, c_shared));
        right_entries.push((b, c_extra));
    }
    shuffle_slice(&mut rng, &mut right_entries);

    let mut left_rel: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for &(a, b) in &left_entries {
        left_rel.entry(a).or_default().insert(b);
    }
    let mut right_rel: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for &(b, c) in &right_entries {
        right_rel.entry(b).or_default().insert(c);
    }
    let mut join_oracle: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (a, bs) in &left_rel {
        let mut cs = BTreeSet::new();
        for b in bs {
            if let Some(targets) = right_rel.get(b) {
                cs.extend(targets.iter().copied());
            }
        }
        if !cs.is_empty() {
            join_oracle.insert(*a, cs.into_iter().collect());
        }
    }

    ComposeBenchFixture {
        left_entries,
        right_entries,
        join_oracle,
    }
}

// ---------------------------------------------------------------------------
// 4. Bijective bimap workload & union oracle
// ---------------------------------------------------------------------------

/// Plain-data bijective `(left, right)` workload and forward/reverse/union
/// `BTreeMap` reference oracles for `BimapEngine` benchmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BimapBenchFixture {
    /// Strictly ascending distinct left keys of cardinality `n`.
    pub sorted_left: Vec<u64>,
    /// Strictly ascending distinct right keys of cardinality `n`.
    pub sorted_right: Vec<u64>,
    /// Shuffled bijective `(left, right)` input pairs.
    pub emitted_pairs: Vec<(u64, u64)>,
    /// Conflict-free union partner `(left, right)` pairs (sharing ~25% identical pairs + disjoint pairs).
    pub partner_pairs: Vec<(u64, u64)>,
    /// Reference forward bijection `left -> right`.
    pub forward_oracle: BTreeMap<u64, u64>,
    /// Reference reverse bijection `right -> left`.
    pub reverse_oracle: BTreeMap<u64, u64>,
    /// Reference forward bijection after `self.try_union(partner)`.
    pub union_forward_oracle: BTreeMap<u64, u64>,
}

/// Build a deterministic bijective bimap workload of `n` pairs under `regime`.
///
/// # Panics
///
/// Panics if the generated forward or reverse bijection has any collision.
pub fn build_bimap_fixture(seed: u64, n: usize, regime: KeyRegime) -> BimapBenchFixture {
    let extra = n / 4;
    let left_pool = generate_unique_keys(seed, n + extra, regime);
    let right_pool = generate_unique_keys(seed ^ 0x5249_4748_545F_4B45, n + extra, regime);
    let mut rng = Rng::new(seed ^ 0x4249_4D41_505F_4658);

    let sorted_left: Vec<u64> = left_pool.iter().copied().take(n).collect();
    let sorted_right: Vec<u64> = right_pool.iter().copied().take(n).collect();

    let mut right_perm = sorted_right.clone();
    shuffle_slice(&mut rng, &mut right_perm);

    let mut emitted_pairs: Vec<(u64, u64)> = sorted_left.iter().copied().zip(right_perm).collect();
    shuffle_slice(&mut rng, &mut emitted_pairs);

    let shared_take = n / 4;
    let mut partner_pairs: Vec<(u64, u64)> =
        emitted_pairs.iter().copied().take(shared_take).collect();
    for idx in 0..extra {
        partner_pairs.push((left_pool[n + idx], right_pool[n + idx]));
    }
    shuffle_slice(&mut rng, &mut partner_pairs);

    let forward_oracle: BTreeMap<u64, u64> = emitted_pairs.iter().copied().collect();
    let reverse_oracle: BTreeMap<u64, u64> = emitted_pairs.iter().map(|&(l, r)| (r, l)).collect();
    assert_eq!(forward_oracle.len(), n);
    assert_eq!(reverse_oracle.len(), n);

    let mut union_forward_oracle = forward_oracle.clone();
    for &(l, r) in &partner_pairs {
        let prev = union_forward_oracle.insert(l, r);
        if let Some(existing) = prev {
            assert_eq!(existing, r, "union partner must be conflict-free");
        }
    }

    BimapBenchFixture {
        sorted_left,
        sorted_right,
        emitted_pairs,
        partner_pairs,
        forward_oracle,
        reverse_oracle,
        union_forward_oracle,
    }
}

// ---------------------------------------------------------------------------
// 5. Disjoint & overlapping interval workloads & reference oracles
// ---------------------------------------------------------------------------

/// Exact hit-rate point query batch for disjoint interval sets and maps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntervalPointBatch {
    /// Query points in execution order.
    pub points: Vec<u64>,
    /// Expected run index (`0..runs.len()`) containing each point, or `None` on gap miss.
    pub expected_run: Vec<Option<usize>>,
    /// Exact number of point hits in `points`.
    pub expected_hits: usize,
}

/// Plain-data disjoint interval workload (`[lo, hi]` closed runs) and oracle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisjointIntervalFixture {
    /// Canonical strictly separated closed runs `(lo, hi, rank)` (`hi + 2 <= next_lo`).
    pub runs: Vec<(u64, u64, usize)>,
    /// Shuffled runs for unsorted construction benchmarks.
    pub shuffled_runs: Vec<(u64, u64, usize)>,
    /// Partner closed intervals `(lo, hi)` shifted across run boundaries for Boolean algebra.
    pub partner_runs: Vec<(u64, u64)>,
    /// Deterministic range-overlap windows `(q_lo, q_hi, expected_overlapping_runs)`.
    pub window_queries: Vec<(u64, u64, usize)>,
}

impl DisjointIntervalFixture {
    /// Locate the canonical run index containing `point` via binary search.
    #[inline]
    pub fn oracle_find_point(&self, point: u64) -> Option<usize> {
        let idx = self.runs.partition_point(|&(lo, _, _)| lo <= point);
        if idx == 0 {
            return None;
        }
        let (lo, hi, rank) = self.runs[idx - 1];
        (point >= lo && point <= hi).then_some(rank)
    }

    /// Build a deterministic point query batch with an exact `hit_pct` (`0..=100`) hit rate.
    ///
    /// # Errors
    ///
    /// Rejects `batch_len == 0`, `hit_pct > 100`, non-integer hit counts, and
    /// `self.runs.is_empty() && hit_pct > 0`.
    ///
    /// # Panics
    ///
    /// Panics if the generated hit count disagrees with `oracle_find_point`.
    pub fn try_point_queries(
        &self,
        seed: u64,
        batch_len: usize,
        hit_pct: usize,
    ) -> Result<IntervalPointBatch, BenchWorkloadError> {
        if batch_len == 0 {
            return Err(BenchWorkloadError::ZeroBatchLen);
        }
        if hit_pct > 100 {
            return Err(BenchWorkloadError::HitPercentOutOfRange(hit_pct));
        }
        if !(batch_len * hit_pct).is_multiple_of(100) {
            return Err(BenchWorkloadError::NonExactHitCount { batch_len, hit_pct });
        }
        if self.runs.is_empty() && hit_pct > 0 {
            return Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct });
        }

        let expected_hits = (batch_len * hit_pct) / 100;
        let miss_count = batch_len - expected_hits;
        let mut rng = Rng::new(seed);
        let mut slots: Vec<(u64, Option<usize>)> = Vec::with_capacity(batch_len);

        if self.runs.is_empty() {
            for idx in 0..miss_count {
                let p = u64::try_from(idx).expect("idx fits u64") * 13 + 5;
                slots.push((p, None));
            }
        } else {
            let n_u64 = u64::try_from(self.runs.len()).expect("len fits u64");
            for _ in 0..expected_hits {
                let idx = usize::try_from(rng.below(n_u64)).expect("idx fits usize");
                let (lo, hi, rank) = self.runs[idx];
                let width = hi - lo + 1;
                let point = lo + rng.below(width);
                slots.push((point, Some(rank)));
            }
            for _ in 0..miss_count {
                let idx = usize::try_from(rng.below(n_u64)).expect("idx fits usize");
                let (_, hi, _) = self.runs[idx];
                // Every canonical run leaves a guaranteed gap of width >= 4 above `hi`.
                let gap_point = hi + 1 + rng.below(3);
                slots.push((gap_point, None));
            }
        }

        shuffle_slice(&mut rng, &mut slots);

        let mut points = Vec::with_capacity(batch_len);
        let mut expected_run = Vec::with_capacity(batch_len);
        let mut hits = 0_usize;
        for (p, expected) in slots {
            let oracle = self.oracle_find_point(p);
            assert_eq!(oracle, expected, "disjoint interval point oracle mismatch");
            if oracle.is_some() {
                hits += 1;
            }
            points.push(p);
            expected_run.push(oracle);
        }
        assert_eq!(hits, expected_hits);

        Ok(IntervalPointBatch {
            points,
            expected_run,
            expected_hits,
        })
    }
}

/// Build a deterministic disjoint-interval workload of `n` separated closed runs.
///
/// # Panics
///
/// Panics only if an index exceeds `u64` capacity on an impossible target architecture.
pub fn build_disjoint_interval_fixture(seed: u64, n: usize) -> DisjointIntervalFixture {
    let mut rng = Rng::new(seed ^ 0x4449_534A_494E_5456);
    let mut runs = Vec::with_capacity(n);
    let mut cur = 32_u64;
    for rank in 0..n {
        let len = 1 + rng.below(16);
        let lo = cur;
        let hi = lo + len - 1;
        runs.push((lo, hi, rank));
        // Leave a gap of at least 6 codes (`hi + 1 ..= hi + 6`) so adjacent runs
        // never coalesce and gap misses always exist between consecutive runs.
        cur = hi + 7 + rng.below(12);
    }

    let mut shuffled_runs = runs.clone();
    shuffle_slice(&mut rng, &mut shuffled_runs);

    let mut partner_runs = Vec::with_capacity(n);
    for &(lo, hi, _) in &runs {
        // Shift half the runs across the trailing gap to exercise boundary splits.
        partner_runs.push((lo + 2, hi + 4));
    }

    let window_count = 128_usize;
    let mut window_queries = Vec::with_capacity(window_count);
    for idx in 0..window_count {
        let (q_lo, q_hi) = if runs.is_empty() {
            let base = u64::try_from(idx).expect("idx fits u64") * 32;
            (base, base + 15)
        } else {
            let start_run = (idx * 7) % runs.len();
            let lo = runs[start_run].0.saturating_sub(2);
            let hi = lo + 64 + rng.below(128);
            (lo, hi)
        };
        let first = runs.partition_point(|&(_, hi, _)| hi < q_lo);
        let end = runs.partition_point(|&(lo, _, _)| lo <= q_hi);
        let expected_count = end.saturating_sub(first);
        window_queries.push((q_lo, q_hi, expected_count));
    }

    DisjointIntervalFixture {
        runs,
        shuffled_runs,
        partner_runs,
        window_queries,
    }
}

/// Exact hit-rate point-stabbing query batch for overlapping interval trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeStabBatch {
    /// Query points in execution order.
    pub points: Vec<u64>,
    /// Sorted record indices (`0..spans.len()`) containing each query point.
    pub expected_matches: Vec<Vec<usize>>,
    /// Exact number of query points that match at least one interval (`!matches.is_empty()`).
    pub expected_hits: usize,
}

/// Plain-data overlapping interval workload and exact stabbing/overlap oracles
/// for `FrozenIntervalTree` benchmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlapTreeFixture {
    /// Closed overlapping spans `(lo, hi, record_index)` in input order (`0..n`).
    pub spans: Vec<(u64, u64, usize)>,
    /// Range-overlap query windows `(q_lo, q_hi, sorted_matching_record_indices)`.
    pub window_queries: Vec<(u64, u64, Vec<usize>)>,
    /// Guaranteed uncovered gap points used to synthesize exact misses.
    uncovered_points: Vec<u64>,
}

impl OverlapTreeFixture {
    /// Build a deterministic point-stabbing batch of `batch_len` queries with
    /// exact `hit_pct` (`0..=100`) non-empty stab hit rate.
    ///
    /// # Errors
    ///
    /// Rejects `batch_len == 0`, `hit_pct > 100`, non-integer hit counts, and
    /// `self.spans.is_empty() && hit_pct > 0`.
    ///
    /// # Panics
    ///
    /// Panics if any generated hit or miss disagrees with the exact set of
    /// overlapping spans.
    pub fn try_stab_queries(
        &self,
        seed: u64,
        batch_len: usize,
        hit_pct: usize,
    ) -> Result<TreeStabBatch, BenchWorkloadError> {
        if batch_len == 0 {
            return Err(BenchWorkloadError::ZeroBatchLen);
        }
        if hit_pct > 100 {
            return Err(BenchWorkloadError::HitPercentOutOfRange(hit_pct));
        }
        if !(batch_len * hit_pct).is_multiple_of(100) {
            return Err(BenchWorkloadError::NonExactHitCount { batch_len, hit_pct });
        }
        if self.spans.is_empty() && hit_pct > 0 {
            return Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct });
        }

        let expected_hits = (batch_len * hit_pct) / 100;
        let miss_count = batch_len - expected_hits;
        let mut rng = Rng::new(seed);
        let mut raw_points: Vec<(u64, bool)> = Vec::with_capacity(batch_len);

        if !self.spans.is_empty() {
            let n_u64 = u64::try_from(self.spans.len()).expect("len fits u64");
            for _ in 0..expected_hits {
                let idx = usize::try_from(rng.below(n_u64)).expect("idx fits usize");
                let (lo, hi, _) = self.spans[idx];
                let p = lo + rng.below(hi - lo + 1);
                raw_points.push((p, true));
            }
        }
        let g_u64 = u64::try_from(self.uncovered_points.len()).expect("len fits u64");
        for _ in 0..miss_count {
            let idx = usize::try_from(rng.below(g_u64)).expect("idx fits usize");
            raw_points.push((self.uncovered_points[idx], false));
        }
        shuffle_slice(&mut rng, &mut raw_points);

        // Build an endpoint-sorted index once so oracle verification stays fast even at large N.
        let mut by_lo: Vec<(u64, u64, usize)> = self.spans.clone();
        by_lo.sort_unstable_by_key(|&(lo, hi, idx)| (lo, hi, idx));
        let max_width = self
            .spans
            .iter()
            .map(|&(lo, hi, _)| hi - lo)
            .max()
            .unwrap_or(0);

        let mut points = Vec::with_capacity(batch_len);
        let mut expected_matches = Vec::with_capacity(batch_len);
        let mut verified_hits = 0_usize;
        for (p, want_hit) in raw_points {
            let min_lo = p.saturating_sub(max_width);
            let start = by_lo.partition_point(|&(lo, _, _)| lo < min_lo);
            let end = by_lo.partition_point(|&(lo, _, _)| lo <= p);
            let mut matches: Vec<usize> = by_lo[start..end]
                .iter()
                .filter_map(|&(lo, hi, rec)| (lo <= p && p <= hi).then_some(rec))
                .collect();
            matches.sort_unstable();
            assert_eq!(!matches.is_empty(), want_hit, "tree stab hit/miss mismatch");
            if !matches.is_empty() {
                verified_hits += 1;
            }
            points.push(p);
            expected_matches.push(matches);
        }
        assert_eq!(verified_hits, expected_hits);

        Ok(TreeStabBatch {
            points,
            expected_matches,
            expected_hits,
        })
    }
}

/// Build a deterministic overlapping-interval workload of `n` records organized
/// into overlapping clusters of target concurrency `target_depth` separated by
/// guaranteed uncovered gaps (so exact miss queries exist at every size).
///
/// # Panics
///
/// Panics only if an index exceeds `u64` capacity on an impossible target architecture.
pub fn build_overlap_tree_fixture(seed: u64, n: usize, target_depth: usize) -> OverlapTreeFixture {
    let depth = target_depth.max(2);
    let mut rng = Rng::new(seed ^ 0x5452_4545_4F56_4C50);
    let mut spans = Vec::with_capacity(n);
    let mut uncovered_points = vec![2_u64, 7_u64];

    // Divide records into clusters of size `depth * 2` inside `[cluster_base, cluster_base + 96]`,
    // leaving `[cluster_base + 100 ..= cluster_base + 119]` completely uncovered!
    let cluster_records = depth * 2;
    let mut rec = 0_usize;
    let mut cluster_idx = 0_u64;
    while rec < n {
        let cluster_base = 16 + cluster_idx * 128;
        let take = (n - rec).min(cluster_records);
        for slot in 0..take {
            let (lo, hi) = if slot == 0 {
                // Wide umbrella span across the whole cluster (`<= cluster_base + 96`).
                (cluster_base, cluster_base + 96)
            } else if slot == 1 && take >= 3 {
                // Exact duplicate span of slot 2 to exercise multiset record identity.
                (cluster_base + 12, cluster_base + 44)
            } else if slot == 2 && take >= 3 {
                (cluster_base + 12, cluster_base + 44)
            } else {
                let offset = rng.below(64);
                let width = 8 + rng.below(32);
                let l = cluster_base + offset;
                let h = (l + width).min(cluster_base + 96);
                (l, h)
            };
            spans.push((lo, hi, rec));
            rec += 1;
        }
        uncovered_points.push(cluster_base + 104);
        uncovered_points.push(cluster_base + 112);
        cluster_idx += 1;
    }
    shuffle_slice(&mut rng, &mut spans);
    // Re-number record indices to match final input order `0..n`.
    for (idx, entry) in spans.iter_mut().enumerate() {
        entry.2 = idx;
    }

    let mut by_lo = spans.clone();
    by_lo.sort_unstable_by_key(|&(lo, hi, idx)| (lo, hi, idx));
    let max_width = spans.iter().map(|&(lo, hi, _)| hi - lo).max().unwrap_or(0);

    let window_count = 64_usize;
    let mut window_queries = Vec::with_capacity(window_count);
    for idx in 0..window_count {
        let (q_lo, q_hi) = if cluster_idx == 0 {
            let b = u64::try_from(idx).expect("idx fits u64") * 16;
            (b, b + 8)
        } else {
            let c = u64::try_from(idx).expect("idx fits u64") % cluster_idx;
            let base = 16 + c * 128 + rng.below(48);
            (base, base + 24)
        };
        let min_lo = q_lo.saturating_sub(max_width);
        let start = by_lo.partition_point(|&(lo, _, _)| lo < min_lo);
        let end = by_lo.partition_point(|&(lo, _, _)| lo <= q_hi);
        let mut matches: Vec<usize> = by_lo[start..end]
            .iter()
            .filter_map(|&(lo, hi, r)| (lo <= q_hi && q_lo <= hi).then_some(r))
            .collect();
        matches.sort_unstable();
        window_queries.push((q_lo, q_hi, matches));
    }

    OverlapTreeFixture {
        spans,
        window_queries,
        uncovered_points,
    }
}

// ---------------------------------------------------------------------------
// Shared filter & cold-cache LLC eviction helpers (`FROST_BENCH_LLC_BYTES`)
// ---------------------------------------------------------------------------

/// Optional `FROST_BENCH_FILTER` substring matcher for targeted local runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BenchFilter {
    needle: Option<String>,
    use_env_tags: bool,
}

impl BenchFilter {
    /// Read `FROST_BENCH_FILTER` from the process environment.
    ///
    /// Inventory mode (`FROST_BENCH_LIST=1`) takes priority over filtering so
    /// catalog discovery always enumerates every registered case.
    pub fn from_env() -> Self {
        if listing() {
            return Self {
                needle: None,
                use_env_tags: false,
            };
        }
        let needle = std::env::var("FROST_BENCH_FILTER")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            needle,
            use_env_tags: true,
        }
    }

    /// Construct a filter directly from an optional literal substring.
    pub fn from_needle(needle: Option<&str>) -> Self {
        Self {
            needle: needle
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            use_env_tags: false,
        }
    }

    /// Return `true` when a non-empty filter pattern is active.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.needle.is_some()
    }

    /// Borrow the active literal substring pattern, if any.
    #[inline]
    pub fn needle(&self) -> Option<&str> {
        self.needle.as_deref()
    }

    /// Return `true` when `case_name` matches only the literal substring pattern.
    #[inline]
    pub fn matches_name_only(&self, case_name: &str) -> bool {
        self.needle
            .as_deref()
            .is_none_or(|sub| case_name.contains(sub))
    }

    /// Return `true` when `case_name` matches the active filter (and active
    /// `FROST_BENCH_TAGS` / tier gate when constructed via `from_env`).
    #[inline]
    pub fn matches(&self, case_name: &str) -> bool {
        if !self.matches_name_only(case_name) {
            return false;
        }
        if self.use_env_tags && !listing() {
            return crate::bench::matches_tags_and_tier(case_name);
        }
        true
    }

    /// Return `true` when the active filter equals `case_name` exactly.
    #[inline]
    pub fn matches_exact(&self, case_name: &str) -> bool {
        self.needle.as_deref().is_some_and(|sub| case_name == sub)
    }

    /// Return `true` when the caller explicitly requested cold-cache cases via
    /// `FROST_BENCH_FILTER` or `FROST_BENCH_TAGS`.
    #[inline]
    pub fn explicitly_selects_cold(&self) -> bool {
        let by_name = self
            .needle
            .as_deref()
            .is_some_and(|sub| sub.contains("cold"));
        if by_name {
            return true;
        }
        self.use_env_tags && !listing() && crate::bench::tags_select_cold()
    }
}

/// Admission policy for `.cold_get` benchmark rows (`FROST_BENCH_LLC_BYTES >= 65_536`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColdCacheGate {
    /// Inventory mode (`FROST_BENCH_LIST=1`): emit `case<TAB>name<TAB>destructive-with-setup` without allocating an LLC thrash buffer.
    ListOnly,
    /// Timed cold-cache mode admitted with validated host LLC size in bytes.
    Admitted {
        /// Validated host LLC byte size (`>= MIN_LLC_BYTES`).
        llc_bytes: usize,
    },
    /// Warm timed run where `FROST_BENCH_LLC_BYTES` was omitted or below `MIN_LLC_BYTES`: skip `.cold_get` rows without emitting fake warm CSV data.
    SkippedWarm,
}

impl ColdCacheGate {
    /// Evaluate cold-cache admission from `FROST_BENCH_LIST`, `FROST_BENCH_LLC_BYTES`,
    /// and `filter`.
    ///
    /// Exits the benchmark process with status `2` when `filter` explicitly
    /// targets `"cold"` without a valid `FROST_BENCH_LLC_BYTES >= 65_536`.
    pub fn from_env(bench_name: &str, filter: &BenchFilter) -> Self {
        if listing() {
            return Self::ListOnly;
        }
        let parsed = std::env::var("FROST_BENCH_LLC_BYTES")
            .ok()
            .and_then(|raw| raw.trim().parse::<usize>().ok())
            .filter(|&bytes| bytes >= MIN_LLC_BYTES);

        if let Some(llc_bytes) = parsed {
            Self::Admitted { llc_bytes }
        } else if filter.explicitly_selects_cold() {
            eprintln!(
                "error: {bench_name} cold-cache cases require FROST_BENCH_LLC_BYTES >= {MIN_LLC_BYTES}"
            );
            std::process::exit(2);
        } else {
            eprintln!(
                "note: {bench_name} skipping .cold_get timed rows (set FROST_BENCH_LLC_BYTES >= {MIN_LLC_BYTES} to measure cold LLC eviction)"
            );
            Self::SkippedWarm
        }
    }
}

/// Stride-64 LLC eviction scratch buffer (`>= 2x` configured host LLC bytes)
/// touched inside `measure_with_setup`'s `setup` closure outside the timed region.
#[derive(Debug)]
pub struct ColdEvictor {
    words: Vec<u64>,
    salt: u64,
}

impl ColdEvictor {
    /// Allocate and initialize an eviction buffer of at least `2 * llc_bytes` bytes.
    ///
    /// # Panics
    ///
    /// Panics only if the buffer length exceeds `u64` capacity on an impossible target architecture.
    pub fn new(llc_bytes: usize) -> Self {
        let target_bytes = llc_bytes
            .saturating_mul(2)
            .max(MIN_LLC_BYTES.saturating_mul(2));
        let word_len = target_bytes.div_ceil(size_of::<u64>());
        let words = (0..word_len)
            .map(|i| {
                u64::try_from(i)
                    .expect("index fits u64")
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    | 1
            })
            .collect();
        Self { words, salt: 1 }
    }

    /// Touch every 64-byte cache line across the `>= 2x` LLC buffer and pass
    /// the digest through `black_box` before returning.
    #[inline]
    pub fn evict(&mut self) -> u64 {
        self.salt = self.salt.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut acc = self.salt;
        let mut idx = 0_usize;
        while idx < self.words.len() {
            let updated = self.words[idx].wrapping_add(self.salt);
            self.words[idx] = updated;
            acc ^= updated;
            idx += CACHE_LINE_U64S;
        }
        std::hint::black_box(acc)
    }
}
