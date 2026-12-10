//! `PROBE-RANKED-01` calibration harness for ranked integer storage and policies.
//!
//! Compares production [`IntRankedKeys`] forced layouts (`SortedZeroCost`,
//! `DenseSuperblocks`, `ChunkedDirectory`) and [`IntRankedPolicy::auto`]
//! (including [`IntRankedKeys::price_entries`] and [`IntRankedKeys::price_keys`])
//! against a bench-only 256-bit paged bitmap directory (`Paged256RankedMap`),
//! an out-of-line boxed large-payload control, a `u32` word-width control, and
//! a `std::collections::BTreeMap` control across:
//!
//! - Cardinalities `n` in `[0, 1, 31, 32, 33, 64, 1024, 16384, 262144, 1000000, 1048576]`
//! - Exact hit rates `[0, 10, 50, 90, 100]`% (`0%` only at `n = 0`, rejecting
//!   positive requested hit rates before measurement)
//! - Payloads `()` (`0 B`), `u32` (`4 B`), `[u64; 8]` (`64 B`), and
//!   `[u64; 32]` (`256 B`), plus out-of-line `Box<[u64; 32]>` (`256 B`)
//! - Key density regimes (`random16`, `dense_contig`, `clustered_chunks` mixing
//!   `Array`/`Bitmap`/`Full` containers, and `sparse_wide` spanning `> 2^32`)
//! - Scalar `rank` + value lookup (`get`), contiguous batch `rank_batch`,
//!   64-slot stack-block `rank_each`, zero-copy `O(1)` `keys_set` `Arc`
//!   projection, `price_entries`, `try_from_entries` construction, and optional
//!   `ranked_auto.price_entries`, `try_from_entries` construction, and gated
//!   cold-cache LLC eviction (`FROST_BENCH_LLC_BYTES >= 65_536` with optional
//!   `FROST_BENCH_LLC_SOURCE` / `FROST_BENCH_LLC_PROVENANCE`, touching `>= 2x`
//!   configured LLC in `setup` outside the timed interval).
//!
//! Cold-cache admission and reduced-matrix scope (`1,357` registered cases):
//! - `FROST_BENCH_LIST=1` lists all `1,357` registered rows (including the 16
//!   `.cold_get` rows) without running timed loops.
//! - Timed runs require `FROST_BENCH_LLC_BYTES >= 65_536` (`64 KiB`) to execute
//!   `.cold_get` rows. When unset, malformed, or below `64 KiB`, zero
//!   `.cold_get` CSV rows are emitted: unfiltered/warm runs skip `.cold_get`
//!   with a stderr notice, and an explicit cold filter exits non-zero.
//! - The 16-row cold subset samples only `50%` hits at
//!   `n in {1_024, 16_384, 262_144, 1_048_576}` on `64 B` payloads across
//!   `native_sorted`, `dense_superblocks`, `chunked_dir`, and `paged256`. It
//!   omits the `n in {31, 32, 33}` planner crossover (`n >= 32` threshold),
//!   `0 B`/`4 B`/`256 B` cold payloads, and `0%/10%/90%/100%` cold hit-rate
//!   cells. Unmeasured cold crossovers and `IntRankedPolicy::auto()` planner
//!   constants remain provisional (`[spike-required]`) until dual-host
//!   calibration runs.
//!
//! Per-operation allocation and destruction semantics inside timed regions:
//! - `get`, `rank_batch`, `rank_each`: `timing=operation`, `cache=warm`,
//!   `alloc=false`, `drop=false`.
//! - `keys_set`: `timing=operation`, `cache=warm`, `alloc=false`,
//!   `drop_arc_clone=true` (`O(1)` shared `Arc` clone and drop).
//! - `ranked_auto.price_entries`: `timing=operation`, `cache=warm`,
//!   `policy=auto`, `alloc=true`, `drop=true` for `n > 0` (allocates and drops
//!   stages 1–3 order-pair and unique-code staging buffers inside the measured
//!   closure, passing the full `IntRankedPrices` struct through `black_box`).
//! - `build`: `timing=destructive-with-setup`, `cache=warm`, `alloc=true`,
//!   `drop_input=true`, `drop_built_output=true` (input `Vec` is cloned in
//!   `setup` outside timing; construction and destruction of `(keys, values)`
//!   or `Paged256RankedMap` occur inside the timed kernel).
//! - `cold_get`: `timing=destructive-with-setup`, `cache=cold` (only when
//!   admitted), `alloc=false`, `drop=false`, LLC eviction in `setup` outside
//!   the timed region.
//!
//! Run inventory listing without timing:
//! `FROST_BENCH_LIST=1 cargo bench -p frost-integer --all-features --locked --bench ranked_calibration`
//!
//! Run a targeted timed subset on one host without altering inventory registration:
//! `FROST_BENCH_FILTER=random16.64b.n16384 cargo bench -p frost-integer --all-features --locked --bench ranked_calibration`
#![forbid(unsafe_code)]

use frost_integer::integer::{IntRankRepr, IntRankedKeys, IntRankedPolicy, IntSetError};
use frost_test_support::bench as support;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::process::Command;
use support::as_u64;
use support::workload::Rng;

const PROBE_SEED_BASE: u64 = 0x5241_4E4B_4544_0001;
const QUERY_BATCH_LEN: usize = 1000;
const PAGED_BLOCK_LEN: usize = 64;

const CARDINALITIES: [usize; 11] = [
    0, 1, 31, 32, 33, 64, 1024, 16_384, 262_144, 1_000_000, 1_048_576,
];
const NONZERO_HIT_RATES: [usize; 5] = [0, 10, 50, 90, 100];
const ZERO_HIT_RATES: [usize; 1] = [0];
const FOCUSED_NONZERO_HIT_RATES: [usize; 3] = [0, 50, 100];

const REGIME_SIZES: [usize; 7] = [0, 1, 32, 1024, 16_384, 262_144, 1_048_576];
const SECONDARY_SIZES: [usize; 6] = [0, 1, 32, 1024, 16_384, 262_144];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];

// ---------------------------------------------------------------------------
// Payloads
// ---------------------------------------------------------------------------

trait CalPayload: Clone + Eq {
    const TAG: &'static str;

    fn from_rank(index: usize) -> Self;
    fn checksum(&self) -> u64;
}

impl CalPayload for () {
    const TAG: &'static str = "zst";

    #[inline]
    fn from_rank(_index: usize) -> Self {}

    #[inline]
    fn checksum(&self) -> u64 {
        1
    }
}

impl CalPayload for u32 {
    const TAG: &'static str = "4b";

    #[inline]
    fn from_rank(index: usize) -> Self {
        u32::try_from(index & 0x7FFF_FFFF)
            .expect("masked rank index fits u32")
            .wrapping_mul(0x9E37_79B1)
            | 1
    }

    #[inline]
    fn checksum(&self) -> u64 {
        u64::from(*self) | 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Payload64([u64; 8]);

impl CalPayload for Payload64 {
    const TAG: &'static str = "64b";

    #[inline]
    fn from_rank(index: usize) -> Self {
        let base = (as_u64(index).wrapping_add(1)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut words = [0_u64; 8];
        for (slot, word) in words.iter_mut().enumerate() {
            *word = base.wrapping_add(as_u64(slot).wrapping_mul(0xBF58_476D_1CE4_E5B9));
        }
        Self(words)
    }

    #[inline]
    fn checksum(&self) -> u64 {
        (self.0[0] ^ self.0[3].rotate_left(13) ^ self.0[7].rotate_left(29)) | 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Payload256([u64; 32]);

impl CalPayload for Payload256 {
    const TAG: &'static str = "256b";

    #[inline]
    fn from_rank(index: usize) -> Self {
        let base = (as_u64(index).wrapping_add(1)).wrapping_mul(0xD1B5_4A32_D192_ED03);
        let mut words = [0_u64; 32];
        for (slot, word) in words.iter_mut().enumerate() {
            *word = base.wrapping_add(as_u64(slot).wrapping_mul(0x94D0_49BB_1331_11EB));
        }
        Self(words)
    }

    #[inline]
    fn checksum(&self) -> u64 {
        // Touch one word in every 64-byte cache line of the 256-byte value.
        (self.0[0]
            ^ self.0[8].rotate_left(7)
            ^ self.0[16].rotate_left(19)
            ^ self.0[24].rotate_left(31)
            ^ self.0[31].rotate_left(43))
            | 1
    }
}

// ---------------------------------------------------------------------------
// Bench-only Paged256 candidate (strictly local to this benchmark target)
// ---------------------------------------------------------------------------

/// Exclusive page base ranks (`u32` when cardinality fits `u32`, `usize` above,
/// matching `SuperblockCounts` in `storage/rank.rs` and `core-lab-benchmarks.md`:
/// `40 B` storage + `4 B` rank = `44 B` per populated 256-code page).
#[derive(Clone, Debug)]
enum PagedBaseRanks {
    Narrow(Box<[u32]>),
    Wide(Box<[usize]>),
}

impl PagedBaseRanks {
    #[inline]
    fn get(&self, page_idx: usize) -> usize {
        match self {
            Self::Narrow(counts) => counts[page_idx] as usize,
            Self::Wide(counts) => counts[page_idx],
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Self::Narrow(counts) => size_of_val(&**counts),
            Self::Wide(counts) => size_of_val(&**counts),
        }
    }
}

/// Bench-only `Paged256` ranked map candidate: sorted `u64` page IDs (`code >> 8`),
/// 256-bit (`[u64; 4]`) page bitmaps, per-page exclusive base ranks, and dense
/// `Box<[V]>` values in ascending code order.
#[derive(Clone, Debug)]
struct Paged256RankedMap<V> {
    page_keys: Box<[u64]>,
    page_bitmaps: Box<[[u64; 4]]>,
    base_ranks: PagedBaseRanks,
    values: Box<[V]>,
}

impl<V> Paged256RankedMap<V> {
    fn from_entries(entries: Vec<(u64, V)>) -> Self {
        if entries.is_empty() {
            return Self {
                page_keys: Box::new([]),
                page_bitmaps: Box::new([]),
                base_ranks: PagedBaseRanks::Narrow(Box::new([])),
                values: Box::new([]),
            };
        }

        let mut indexed: Vec<(u64, usize)> = entries
            .iter()
            .enumerate()
            .map(|(idx, &(key, _))| (key, idx))
            .collect();
        indexed.sort_unstable();

        let mut unique: Vec<(u64, usize)> = Vec::with_capacity(indexed.len());
        for (pos, &(code, input_idx)) in indexed.iter().enumerate() {
            if indexed.get(pos + 1).is_none_or(|next| next.0 != code) {
                unique.push((code, input_idx));
            }
        }

        let mut staged_vals: Vec<Option<V>> = entries.into_iter().map(|(_, v)| Some(v)).collect();
        let mut out_values = Vec::with_capacity(unique.len());
        let mut page_keys: Vec<u64> = Vec::new();
        let mut page_bitmaps: Vec<[u64; 4]> = Vec::new();

        for &(code, winner_idx) in &unique {
            out_values.push(
                staged_vals[winner_idx]
                    .take()
                    .expect("winning entry taken once"),
            );
            let page = code >> 8;
            let low = (code & 0xFF) as usize;
            let word_slot = low >> 6;
            let bit = 1_u64 << (low & 63);
            if page_keys.last().copied() != Some(page) {
                page_keys.push(page);
                page_bitmaps.push([0_u64; 4]);
            }
            page_bitmaps.last_mut().expect("active page bitmap exists")[word_slot] |= bit;
        }

        let base_ranks = if u32::try_from(out_values.len()).is_ok() {
            let mut prefixes = Vec::with_capacity(page_bitmaps.len());
            let mut running = 0_u32;
            for words in &page_bitmaps {
                prefixes.push(running);
                running += words.iter().map(|w| w.count_ones()).sum::<u32>();
            }
            debug_assert_eq!(running as usize, out_values.len());
            PagedBaseRanks::Narrow(prefixes.into_boxed_slice())
        } else {
            let mut prefixes = Vec::with_capacity(page_bitmaps.len());
            let mut running = 0_usize;
            for words in &page_bitmaps {
                prefixes.push(running);
                running += words.iter().map(|w| w.count_ones() as usize).sum::<usize>();
            }
            debug_assert_eq!(running, out_values.len());
            PagedBaseRanks::Wide(prefixes.into_boxed_slice())
        };

        Self {
            page_keys: page_keys.into_boxed_slice(),
            page_bitmaps: page_bitmaps.into_boxed_slice(),
            base_ranks,
            values: out_values.into_boxed_slice(),
        }
    }

    #[inline]
    fn rank(&self, key: u64) -> Option<usize> {
        let page = key >> 8;
        let page_idx = self.page_keys.binary_search(&page).ok()?;
        let low = usize::try_from(key & 0xFF).expect("page offset fits usize");
        let word_idx = low >> 6;
        let bit_pos = low & 63;
        let bitmap = &self.page_bitmaps[page_idx];
        let word = bitmap[word_idx];
        if (word & (1_u64 << bit_pos)) == 0 {
            return None;
        }
        let mut local = (word & ((1_u64 << bit_pos) - 1)).count_ones() as usize;
        for &prior in &bitmap[..word_idx] {
            local += prior.count_ones() as usize;
        }
        Some(self.base_ranks.get(page_idx) + local)
    }

    #[inline]
    fn get(&self, key: u64) -> Option<&V> {
        self.rank(key).map(|r| &self.values[r])
    }

    #[inline]
    fn rank_each(&self, keys: &[u64], mut visit: impl FnMut(usize, usize)) {
        let mut slots = [IntRankedKeys::<u64>::MISS; PAGED_BLOCK_LEN];
        for (block, chunk) in keys.chunks(PAGED_BLOCK_LEN).enumerate() {
            for (slot, &q) in slots[..chunk.len()].iter_mut().zip(chunk) {
                *slot = self.rank(q).unwrap_or(IntRankedKeys::<u64>::MISS);
            }
            for (offset, &slot) in slots[..chunk.len()].iter().enumerate() {
                visit(block * PAGED_BLOCK_LEN + offset, slot);
            }
        }
    }

    #[inline]
    fn rank_batch(&self, keys: &[u64], out: &mut [usize]) {
        assert_eq!(keys.len(), out.len());
        self.rank_each(keys, |idx, slot| out[idx] = slot);
    }

    fn len(&self) -> usize {
        self.values.len()
    }

    fn storage_bytes(&self) -> usize {
        size_of_val(&*self.page_keys) + size_of_val(&*self.page_bitmaps)
    }

    fn rank_bytes(&self) -> usize {
        self.base_ranks.bytes()
    }
}

// ---------------------------------------------------------------------------
// Query scheduling, cold-cache LLC eviction, and host provenance
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryScheduleError {
    PositiveHitRateAtZeroCardinality { requested_pct: usize },
    NonExactBatchPercentage { batch_len: usize, hit_pct: usize },
    MissingCandidatePoints,
}

fn try_build_query_batch(
    member_keys: &[u64],
    miss_keys: &[u64],
    cardinality: usize,
    hit_pct: usize,
    seed: u64,
) -> Result<Vec<u64>, QueryScheduleError> {
    if cardinality == 0 && hit_pct > 0 {
        return Err(QueryScheduleError::PositiveHitRateAtZeroCardinality {
            requested_pct: hit_pct,
        });
    }
    if !(QUERY_BATCH_LEN * hit_pct).is_multiple_of(100) {
        return Err(QueryScheduleError::NonExactBatchPercentage {
            batch_len: QUERY_BATCH_LEN,
            hit_pct,
        });
    }
    let target_hits = (QUERY_BATCH_LEN * hit_pct) / 100;
    let target_misses = QUERY_BATCH_LEN - target_hits;
    if (target_hits > 0 && member_keys.is_empty()) || (target_misses > 0 && miss_keys.is_empty()) {
        return Err(QueryScheduleError::MissingCandidatePoints);
    }

    let mut rng = Rng::new(seed);
    let mut queries = Vec::with_capacity(QUERY_BATCH_LEN);
    for idx in 0..target_hits {
        let pick = if member_keys.len() <= target_hits {
            idx % member_keys.len()
        } else {
            usize::try_from(rng.below(as_u64(member_keys.len()))).expect("index fits usize")
        };
        queries.push(member_keys[pick]);
    }
    for idx in 0..target_misses {
        let pick = if miss_keys.len() <= target_misses {
            idx % miss_keys.len()
        } else {
            usize::try_from(rng.below(as_u64(miss_keys.len()))).expect("index fits usize")
        };
        queries.push(miss_keys[pick]);
    }
    for i in (1..queries.len()).rev() {
        let j = usize::try_from(rng.below(as_u64(i + 1))).expect("swap index fits usize");
        queries.swap(i, j);
    }
    Ok(queries)
}

const MIN_COLD_LLC_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ColdLlcState {
    Listing,
    Admitted { llc_bytes: usize, source: String },
    Rejected { reason: String },
}

fn parse_cold_llc_config(raw_bytes: Option<&str>, raw_source: Option<&str>) -> ColdLlcState {
    let explicit_source = raw_source
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let Some(raw) = raw_bytes.map(str::trim).filter(|s| !s.is_empty()) else {
        return ColdLlcState::Rejected {
            reason: "FROST_BENCH_LLC_BYTES_unset".to_string(),
        };
    };
    let Ok(bytes) = raw.parse::<usize>() else {
        return ColdLlcState::Rejected {
            reason: format!("FROST_BENCH_LLC_BYTES_malformed({raw})"),
        };
    };
    if bytes < MIN_COLD_LLC_BYTES {
        return ColdLlcState::Rejected {
            reason: format!("FROST_BENCH_LLC_BYTES_below_64kib({bytes}<{MIN_COLD_LLC_BYTES})"),
        };
    }
    let source = explicit_source
        .unwrap_or_else(|| "env:FROST_BENCH_LLC_BYTES(host_llc_unverified)".to_string());
    ColdLlcState::Admitted {
        llc_bytes: bytes,
        source,
    }
}

struct ColdEvictor {
    state: ColdLlcState,
    buffer: Vec<u64>,
    salt: u64,
}

impl ColdEvictor {
    fn from_env() -> Self {
        if support::listing() {
            return Self {
                state: ColdLlcState::Listing,
                buffer: Vec::new(),
                salt: 1,
            };
        }
        let raw_bytes = std::env::var("FROST_BENCH_LLC_BYTES").ok();
        let raw_source = std::env::var("FROST_BENCH_LLC_SOURCE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("FROST_BENCH_LLC_PROVENANCE")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });
        let state = parse_cold_llc_config(raw_bytes.as_deref(), raw_source.as_deref());
        let buffer = if let ColdLlcState::Admitted { llc_bytes, .. } = &state {
            let target_bytes = llc_bytes.saturating_mul(2).max(16 * 1024 * 1024);
            let words = target_bytes.div_ceil(size_of::<u64>());
            (0..words)
                .map(|i| as_u64(i).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
                .collect()
        } else {
            Vec::new()
        };
        Self {
            state,
            buffer,
            salt: 0xC01D_5241_4E4B_0001,
        }
    }

    fn is_admitted(&self) -> bool {
        matches!(self.state, ColdLlcState::Admitted { .. })
    }

    fn rejection_reason(&self) -> &str {
        match &self.state {
            ColdLlcState::Rejected { reason } => reason.as_str(),
            ColdLlcState::Admitted { .. } => "admitted",
            ColdLlcState::Listing => "listing_mode",
        }
    }

    /// Touches every 64-byte cache line (`stride = 8` `u64` words) outside the
    /// timed window when `ColdLlcState::Admitted` is active.
    fn evict_outside_timed(&mut self) -> u64 {
        debug_assert!(
            !self.buffer.is_empty(),
            "cold_get timed execution requires a non-empty LLC eviction buffer"
        );
        self.salt = self.salt.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut acc = self.salt;
        let mut idx = 0_usize;
        while idx < self.buffer.len() {
            let next = self.buffer[idx].wrapping_add(self.salt);
            self.buffer[idx] = next;
            acc ^= next;
            idx += 8;
        }
        black_box(acc)
    }
}

#[derive(Default)]
struct RunAccounting {
    warm_measured: usize,
    cold_measured: usize,
    cold_skipped: usize,
}

fn read_sysctl(key: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let output = Command::new("sysctl").args(["-n", key]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn emit_host_provenance(evictor: &ColdEvictor, filter: Option<&str>) {
    let arch = std::env::consts::ARCH;
    let os = std::env::consts::OS;
    let host_model = std::env::var("FROST_BENCH_HOST_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_sysctl("hw.model"))
        .unwrap_or_else(|| "unknown".to_string());
    let l2_bytes = read_sysctl("hw.l2cachesize").unwrap_or_else(|| "unknown".to_string());
    let cpu_pin = std::env::var("FROST_BENCH_CPU_PIN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unpinned".to_string());
    let freq_mode = std::env::var("FROST_BENCH_FREQ_MODE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "uncontrolled".to_string());
    let (cache_modes, cold_status) = match &evictor.state {
        ColdLlcState::Listing => ("listing", "listing_only(not_timed)".to_string()),
        ColdLlcState::Admitted { llc_bytes, source } => (
            "warm+cold",
            format!(
                "admitted(llc_bytes={llc_bytes},evict_buffer_bytes={},source={source})",
                evictor.buffer.len() * size_of::<u64>()
            ),
        ),
        ColdLlcState::Rejected { reason } => (
            "warm_only",
            format!("skipped_without_valid_llc(reason={reason},l2_hint={l2_bytes})"),
        ),
    };
    eprintln!(
        "probe=PROBE-RANKED-01 seed=0x{PROBE_SEED_BASE:016x} batch_len={QUERY_BATCH_LEN} \
         arch={arch} os={os} host_model={host_model} cpu_pin={cpu_pin} freq_mode={freq_mode} \
         cache_modes={cache_modes} cold_cache={cold_status} filter={} \
         cold_matrix_scope=reduced_16_rows(n=[1024,16384,262144,1048576],hit_pct=[50],payloads=[64b],omits=[n0_1_31_32_33_64_1000000,zst,4b,256b,hit_0_10_90_100],planner_constants=provisional_spike_required) \
         op_semantics={{get|rank_batch|rank_each:timing=operation/cache=warm/alloc=false/drop=false/evict=false, \
         keys_set:timing=operation/cache=warm/alloc=false/drop_arc_clone=true/evict=false, \
         ranked_auto.price_entries:timing=operation/cache=warm/policy=auto/alloc=true_nonempty/drop_staging=true_nonempty/evict=false, \
         build:timing=destructive-with-setup/cache=warm/alloc=true/drop_input=true/drop_built_output=true/evict=false, \
         cold_get:timing=destructive-with-setup/cache=cold_when_admitted/alloc=false/drop=false/evict_in_setup_outside_timed=true}}",
        filter.unwrap_or("none")
    );
}

// ---------------------------------------------------------------------------
// Key density regime generators
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyRegime {
    /// Mean stride ~16 (`step in 2..=30`, ~6.25% bit density, `< 4 MiB` dense
    /// window even at `n = 1,048,576`, all 4 layouts eligible at every `n`).
    Random16,
    /// Dense stride-2 codes (`2*i + 2`, 50% bit density, odd interior misses).
    DenseContig,
    /// Multi-cluster `2^16`-chunk mix (`Bitmap`, `Array`, and `Full` containers
    /// separated by `1 << 27` cluster gaps exceeding the 8 MiB dense window).
    ClusteredChunks,
    /// Sparse wide-span `u64` codes striding across `> 2^32` partitions.
    SparseWide,
}

impl KeyRegime {
    fn tag(self) -> &'static str {
        match self {
            Self::Random16 => "random16",
            Self::DenseContig => "dense_contig",
            Self::ClusteredChunks => "clustered_chunks",
            Self::SparseWide => "sparse_wide",
        }
    }
}

struct GeneratedKeys {
    keys: Vec<u64>,
    member_samples: Vec<u64>,
    miss_samples: Vec<u64>,
}

#[allow(
    clippy::too_many_lines,
    reason = "keeps all four PROBE-RANKED-01 key-distribution generators together for side-by-side audit"
)]
fn generate_keys(regime: KeyRegime, n: usize, seed: u64) -> GeneratedKeys {
    if n == 0 {
        let mut rng = Rng::new(seed ^ 0xEEEE_0001);
        let miss_samples = (0..QUERY_BATCH_LEN)
            .map(|i| as_u64(i).wrapping_mul(31) ^ (rng.next_u64() & 0xFFFF_FFFF))
            .collect();
        return GeneratedKeys {
            keys: Vec::new(),
            member_samples: Vec::new(),
            miss_samples,
        };
    }

    let mut keys = Vec::with_capacity(n);
    let sample_cap = n.clamp(1, 4096);
    let sample_stride = (n / sample_cap).max(1);
    let mut member_samples = Vec::with_capacity(sample_cap);
    let mut miss_samples = Vec::with_capacity(sample_cap + 8);
    miss_samples.push(1);

    match regime {
        KeyRegime::Random16 => {
            let mut rng = Rng::new(seed ^ 0x1616_1616);
            let mut cursor = 16_u64;
            for i in 0..n {
                // Step >= 2 guarantees `cursor - 1` is an interior nonmember.
                let step = 2 + rng.below(29);
                cursor += step;
                keys.push(cursor);
                if i % sample_stride == 0 {
                    member_samples.push(cursor);
                    miss_samples.push(cursor - 1);
                }
            }
            miss_samples.push(cursor + 1);
        }
        KeyRegime::DenseContig => {
            for i in 0..n {
                let code = as_u64(i) * 2 + 2;
                keys.push(code);
                if i % sample_stride == 0 {
                    member_samples.push(code);
                    miss_samples.push(code - 1);
                }
            }
            miss_samples.push(as_u64(n) * 2 + 3);
        }
        KeyRegime::ClusteredChunks => {
            // Separate clusters by 2^27 codes (16 MiB bitmap span per gap) so
            // multi-cluster sets exceed the 8 MiB default dense cap while
            // mixing Bitmap (>4096), Array (<=4096), and Full (65536) chunks.
            let mut remaining = n;
            let mut cluster = 0_u64;
            while remaining > 0 {
                let base = (cluster + 1) << 27;
                let mode = cluster % 3;
                if mode == 0 {
                    // Bitmap chunk when remaining > 4096 (up to 15,360 even codes),
                    // leaving room for a second Array outlier chunk at n = 16,384.
                    let take = if remaining > 15_360 {
                        15_360
                    } else if remaining > 4096 {
                        remaining - 512.min(remaining - 4097)
                    } else {
                        remaining
                    };
                    for j in 0..take {
                        let code = base + as_u64(j) * 2;
                        if keys.len() % sample_stride == 0 {
                            member_samples.push(code);
                            miss_samples.push(code + 1);
                        }
                        keys.push(code);
                    }
                    remaining -= take;
                } else if mode == 1 && remaining >= 65_536 {
                    // Full 2^16 container (all 65,536 low parts present).
                    for low in 0..65_536_u64 {
                        let code = base + low;
                        if keys.len() % sample_stride == 0 {
                            member_samples.push(code);
                        }
                        keys.push(code);
                    }
                    // Misses just above this full chunk.
                    miss_samples.push(base + 65_536 + 1);
                    remaining -= 65_536;
                } else {
                    // Sparse Array container (<= 2,048 members, stride 32).
                    let take = remaining.min(2048);
                    for j in 0..take {
                        let code = base + as_u64(j) * 32;
                        if keys.len() % sample_stride == 0 {
                            member_samples.push(code);
                            miss_samples.push(code + 1);
                        }
                        keys.push(code);
                    }
                    remaining -= take;
                }
                cluster += 1;
            }
        }
        KeyRegime::SparseWide => {
            for i in 0..n {
                // Stride 131,073 (> 2^16) puts at most 1 key per 2^16 chunk and
                // crosses upper-32-bit partitions at large n.
                let code = 1_048_576_u64 + as_u64(i) * 131_073;
                keys.push(code);
                if i % sample_stride == 0 {
                    member_samples.push(code);
                    miss_samples.push(code - 1);
                }
            }
            miss_samples.push(1_048_576_u64 + as_u64(n) * 131_073 + 7);
        }
    }

    assert_eq!(keys.len(), n);
    GeneratedKeys {
        keys,
        member_samples,
        miss_samples,
    }
}

fn build_entries<P: CalPayload>(keys: &[u64]) -> Vec<(u64, P)> {
    keys.iter()
        .enumerate()
        .map(|(i, &k)| (k, P::from_rank(i)))
        .collect()
}

// ---------------------------------------------------------------------------
// Preflight self-checks (run once before any benchmark case)
// ---------------------------------------------------------------------------

#[allow(
    clippy::too_many_lines,
    reason = "runs all preflight n=0, cap-boundary, and cross-layout parity assertions together before timing"
)]
fn preflight_self_checks() {
    // 1. At n = 0, positive requested hit counts MUST be rejected before timing.
    for bad_pct in [10_usize, 50, 90, 100] {
        let err = try_build_query_batch(&[], &[0, 1, 2, 3], 0, bad_pct, PROBE_SEED_BASE)
            .expect_err("n = 0 must reject positive requested hit rates");
        assert_eq!(
            err,
            QueryScheduleError::PositiveHitRateAtZeroCardinality {
                requested_pct: bad_pct
            }
        );
    }
    let zero_batch = try_build_query_batch(&[], &[7, 14, 21], 0, 0, PROBE_SEED_BASE)
        .expect("n = 0 with 0% hit rate is valid");
    assert_eq!(zero_batch.len(), QUERY_BATCH_LEN);

    // 2. Cap-minus-one, cap, and cap-plus-one boundary checks against production calculator.
    let sample_entries: Vec<(u64, u32)> = (0..128_u32).map(|i| (u64::from(i) * 4, i + 1)).collect();
    let prices = IntRankedKeys::price_entries(&sample_entries, IntRankedPolicy::auto())
        .expect("pricing sample entries succeeds");

    for (repr, base_policy) in [
        (IntRankRepr::SortedZeroCost, IntRankedPolicy::sorted()),
        (IntRankRepr::DenseSuperblocks, IntRankedPolicy::dense()),
        (IntRankRepr::ChunkedDirectory, IntRankedPolicy::chunked()),
    ] {
        let cap = usize::try_from(prices.price(repr).total_bytes()).expect("cap fits usize");
        assert!(cap > 0);
        let under = IntRankedKeys::try_from_entries(
            sample_entries.clone(),
            base_policy.with_total_budget(cap - 1),
        )
        .expect_err("cap - 1 must reject forced layout");
        assert_eq!(under.into_input(), sample_entries);
        let exact = IntRankedKeys::try_from_entries(
            sample_entries.clone(),
            base_policy.with_total_budget(cap),
        )
        .expect("exact cap must admit forced layout");
        assert_eq!(exact.0.rank_repr(), repr);
        assert!(exact.0.shares_storage_with(&exact.0.keys_set()));
        let over = IntRankedKeys::try_from_entries(
            sample_entries.clone(),
            base_policy.with_total_budget(cap + 1),
        )
        .expect("cap + 1 must admit forced layout");
        assert_eq!(over.0.rank_repr(), repr);
    }

    let dense_storage_cap =
        usize::try_from(prices.price(IntRankRepr::DenseSuperblocks).storage_bytes())
            .expect("dense storage bytes fit usize");
    let dense_under = IntRankedKeys::try_from_entries(
        sample_entries.clone(),
        IntRankedPolicy::dense().with_dense_budget(dense_storage_cap - 1),
    )
    .expect_err("dense cap - 1 must reject");
    assert!(matches!(
        dense_under.error,
        IntSetError::DenseBudgetExceeded { .. }
    ));

    let min_any_cap = [
        IntRankRepr::SortedZeroCost,
        IntRankRepr::DenseSuperblocks,
        IntRankRepr::ChunkedDirectory,
    ]
    .into_iter()
    .map(|r| usize::try_from(prices.price(r).total_bytes()).expect("price fits usize"))
    .min()
    .expect("three candidates");
    let empty_elig = IntRankedKeys::try_from_entries(
        sample_entries.clone(),
        IntRankedPolicy::auto().with_total_budget(min_any_cap - 1),
    )
    .expect_err("empty eligibility under auto() must return BudgetExceeded");
    assert!(matches!(
        empty_elig.error,
        IntSetError::BudgetExceeded { .. }
    ));
    assert_eq!(empty_elig.into_input(), sample_entries);

    // 3. Pointwise and batch parity across Sorted, Dense (narrow window), Chunked, and Paged256
    // including page and chunk boundaries and u64::MAX.
    let extreme_entries = vec![
        (0_u64, 10_u32),
        (255, 20),
        (256, 30),
        (65_535, 40),
        (65_536, 50),
        (u64::from(u32::MAX), 60),
        (u64::MAX, 70),
    ];
    let (sorted_k, sorted_v) =
        IntRankedKeys::try_from_entries(extreme_entries.clone(), IntRankedPolicy::sorted())
            .expect("sorted extreme build");
    let (chunked_k, chunked_v) =
        IntRankedKeys::try_from_entries(extreme_entries.clone(), IntRankedPolicy::chunked())
            .expect("chunked extreme build");
    let paged = Paged256RankedMap::from_entries(extreme_entries);

    let probes = [
        0_u64,
        1,
        255,
        256,
        257,
        65_535,
        65_536,
        65_537,
        u64::from(u32::MAX) - 1,
        u64::from(u32::MAX),
        u64::MAX - 1,
        u64::MAX,
    ];
    for &p in &probes {
        let s_val = sorted_k.rank(&p).map(|r| sorted_v[r]);
        let c_val = chunked_k.rank(&p).map(|r| chunked_v[r]);
        let p_val = paged.get(p).copied();
        assert_eq!(s_val, c_val);
        assert_eq!(s_val, p_val);
    }
    let mut s_ranks = [0_usize; 12];
    let mut c_ranks = [0_usize; 12];
    let mut p_ranks = [0_usize; 12];
    sorted_k.rank_batch(&probes, &mut s_ranks);
    chunked_k.rank_batch(&probes, &mut c_ranks);
    paged.rank_batch(&probes, &mut p_ranks);
    assert_eq!(s_ranks, c_ranks);
    assert_eq!(s_ranks, p_ranks);

    // 4. Cold-cache admission parser rejects unset, malformed, and < 64 KiB values.
    assert!(matches!(
        parse_cold_llc_config(None, None),
        ColdLlcState::Rejected { .. }
    ));
    assert!(matches!(
        parse_cold_llc_config(Some("invalid"), Some("manual")),
        ColdLlcState::Rejected { .. }
    ));
    assert!(matches!(
        parse_cold_llc_config(Some("65535"), Some("manual")),
        ColdLlcState::Rejected { .. }
    ));
    assert_eq!(
        parse_cold_llc_config(Some("65536"), None),
        ColdLlcState::Admitted {
            llc_bytes: 65_536,
            source: "env:FROST_BENCH_LLC_BYTES(host_llc_unverified)".to_string(),
        }
    );
    assert_eq!(
        parse_cold_llc_config(Some("25165824"), Some("sysfs:index3")),
        ColdLlcState::Admitted {
            llc_bytes: 25_165_824,
            source: "sysfs:index3".to_string(),
        }
    );
}

// ---------------------------------------------------------------------------
// Measurement helpers with optional timed-mode substring filter
// ---------------------------------------------------------------------------

fn active_filter() -> Option<String> {
    if support::listing() {
        return None;
    }
    if let Ok(val) = std::env::var("FROST_BENCH_FILTER") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .filter(|arg| !arg.trim().is_empty())
}

fn measure_filtered(
    filter: Option<&str>,
    accounting: &mut RunAccounting,
    name: &str,
    expected: u64,
    kernel: impl FnMut() -> u64,
) {
    if !support::listing() {
        if let Some(pat) = filter
            && !name.contains(pat)
        {
            return;
        }
        accounting.warm_measured += 1;
    }
    support::measure(name, expected, kernel);
}

fn measure_with_setup_filtered<T>(
    filter: Option<&str>,
    accounting: &mut RunAccounting,
    name: &str,
    expected: u64,
    setup: impl FnMut() -> T,
    kernel: impl FnMut(&mut T) -> u64,
) {
    if !support::listing() {
        if let Some(pat) = filter
            && !name.contains(pat)
        {
            return;
        }
        accounting.warm_measured += 1;
    }
    support::measure_with_setup(name, expected, setup, kernel);
}

fn measure_cold_filtered(
    filter: Option<&str>,
    evictor: &mut ColdEvictor,
    accounting: &mut RunAccounting,
    name: &str,
    expected: u64,
    mut kernel: impl FnMut() -> u64,
) {
    if support::listing() {
        assert_eq!(kernel(), expected, "benchmark answer: {name}");
        let listed = support::list_case(name, "destructive-with-setup");
        debug_assert!(listed);
        return;
    }
    if let Some(pat) = filter
        && !name.contains(pat)
    {
        return;
    }
    if !evictor.is_admitted() {
        accounting.cold_skipped += 1;
        return;
    }
    accounting.cold_measured += 1;
    support::measure_with_setup(
        name,
        expected,
        || evictor.evict_outside_timed(),
        |_evict_tag| kernel(),
    );
}

#[inline]
fn eval_ranked_get<P: CalPayload>(keys: &IntRankedKeys<u64>, values: &[P], queries: &[u64]) -> u64 {
    let mut sum = 0_u64;
    for q in queries {
        if let Some(rank) = keys.rank(q) {
            sum = sum.wrapping_add(values[rank].checksum());
        }
    }
    sum
}

#[inline]
fn eval_paged_get<P: CalPayload>(map: &Paged256RankedMap<P>, queries: &[u64]) -> u64 {
    let mut sum = 0_u64;
    for &q in queries {
        if let Some(val) = map.get(q) {
            sum = sum.wrapping_add(val.checksum());
        }
    }
    sum
}

#[inline]
fn eval_ranked_batch<P: CalPayload>(
    keys: &IntRankedKeys<u64>,
    values: &[P],
    queries: &[u64],
    slots: &mut [usize],
) -> u64 {
    keys.rank_batch(queries, slots);
    let mut sum = 0_u64;
    for &slot in &*slots {
        if slot != IntRankedKeys::<u64>::MISS {
            sum = sum.wrapping_add(values[slot].checksum());
        }
    }
    sum
}

#[inline]
fn eval_ranked_each<P: CalPayload>(
    keys: &IntRankedKeys<u64>,
    values: &[P],
    queries: &[u64],
) -> u64 {
    let mut sum = 0_u64;
    keys.rank_each(queries, |_, slot| {
        if slot != IntRankedKeys::<u64>::MISS {
            sum = sum.wrapping_add(values[slot].checksum());
        }
    });
    sum
}

// ---------------------------------------------------------------------------
// Primary full PROBE-RANKED-01 matrix + operational & density regime rows
// ---------------------------------------------------------------------------

struct RankedQueryBatch<P> {
    pct: usize,
    queries: Vec<u64>,
    expected_checksum: u64,
    ref_ranks: Vec<Option<usize>>,
    ref_vals: Vec<Option<P>>,
}

fn verify_ranked_candidate_against_batch<P: CalPayload>(
    layout_label: &str,
    keys: &IntRankedKeys<u64>,
    values: &[P],
    batch: &RankedQueryBatch<P>,
    n: usize,
) {
    for (idx, &q) in batch.queries.iter().enumerate() {
        let actual_rank = keys.rank(&q);
        assert_eq!(
            actual_rank,
            batch.ref_ranks[idx],
            "{layout_label} rank mismatch at payload={}, n={n}, pct={}, idx={idx}, q={q}",
            P::TAG,
            batch.pct
        );
        let actual_val = actual_rank.map(|r| &values[r]);
        assert!(
            actual_val == batch.ref_vals[idx].as_ref(),
            "{layout_label} value mismatch at payload={}, n={n}, pct={}, idx={idx}, q={q}",
            P::TAG,
            batch.pct
        );
    }
}

fn verify_ranked_batch_and_each<P: CalPayload>(
    layout_label: &str,
    keys: &IntRankedKeys<u64>,
    values: &[P],
    batch: &RankedQueryBatch<P>,
    slots: &mut [usize],
    check_each: bool,
    n: usize,
) {
    keys.rank_batch(batch.queries.as_slice(), slots);
    for (idx, (&slot, &exp_rank)) in slots.iter().zip(&batch.ref_ranks).enumerate() {
        let exp_slot = exp_rank.unwrap_or(IntRankedKeys::<u64>::MISS);
        assert_eq!(
            slot,
            exp_slot,
            "{layout_label}::rank_batch slot {idx} mismatch at payload={}, n={n}",
            P::TAG
        );
        let actual_val = (slot != IntRankedKeys::<u64>::MISS).then(|| &values[slot]);
        assert!(
            actual_val == batch.ref_vals[idx].as_ref(),
            "{layout_label}::rank_batch value slot {idx} mismatch at payload={}, n={n}",
            P::TAG
        );
    }
    if check_each {
        let mut visited = 0_usize;
        keys.rank_each(batch.queries.as_slice(), |idx, slot| {
            assert_eq!(idx, visited, "{layout_label}::rank_each out-of-order index");
            visited += 1;
            let exp_slot = batch.ref_ranks[idx].unwrap_or(IntRankedKeys::<u64>::MISS);
            assert_eq!(
                slot,
                exp_slot,
                "{layout_label}::rank_each slot {idx} mismatch at payload={}, n={n}",
                P::TAG
            );
            let actual_val = (slot != IntRankedKeys::<u64>::MISS).then(|| &values[slot]);
            assert!(
                actual_val == batch.ref_vals[idx].as_ref(),
                "{layout_label}::rank_each value slot {idx} mismatch at payload={}, n={n}",
                P::TAG
            );
        });
        assert_eq!(visited, batch.queries.len());
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "single linear cell driver drops one layout candidate before building the next so 1M x 256B peak RSS stays bounded"
)]
fn run_primary_random16_matrix<P: CalPayload>(
    filter: Option<&str>,
    evictor: &mut ColdEvictor,
    accounting: &mut RunAccounting,
    run_projection_and_word_width: bool,
    run_each_and_cold: bool,
    run_boxed_and_btree: bool,
) {
    for &n in &CARDINALITIES {
        let cell_seed = PROBE_SEED_BASE
            ^ as_u64(n).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ as_u64(size_of::<P>());
        let generated = generate_keys(KeyRegime::Random16, n, cell_seed);
        let hit_rates: &[usize] = if n == 0 {
            &ZERO_HIT_RATES
        } else {
            &NONZERO_HIT_RATES
        };

        // 1. Native baseline control: SortedZeroCost (`IntRankedPolicy::sorted()`).
        let (sorted_keys, sorted_vals) = IntRankedKeys::try_from_entries(
            build_entries::<P>(&generated.keys),
            IntRankedPolicy::sorted(),
        )
        .expect("sorted random16 build succeeds");
        assert_eq!(sorted_keys.len(), n);
        assert_eq!(sorted_keys.rank_repr(), IntRankRepr::SortedZeroCost);
        assert_eq!(sorted_keys.rank_bytes(), 0);

        let mut query_batches: Vec<RankedQueryBatch<P>> = Vec::with_capacity(hit_rates.len());
        for &pct in hit_rates {
            let batch_seed = cell_seed ^ as_u64(pct).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let queries = try_build_query_batch(
                &generated.member_samples,
                &generated.miss_samples,
                n,
                pct,
                batch_seed,
            )
            .expect("valid (n, hit_pct) query schedule");
            let mut actual_hits = 0_usize;
            let mut ref_ranks = Vec::with_capacity(queries.len());
            let mut ref_vals = Vec::with_capacity(queries.len());
            for &q in &queries {
                let exp_rank = generated.keys.binary_search(&q).ok();
                let exp_val = exp_rank.map(P::from_rank);
                if exp_rank.is_some() {
                    actual_hits += 1;
                }
                ref_ranks.push(exp_rank);
                ref_vals.push(exp_val);
            }
            assert_eq!(
                actual_hits * 100,
                queries.len() * pct,
                "exact hit percentage mismatch at payload={}, n={n}, pct={pct}",
                P::TAG
            );
            let expected_checksum = eval_ranked_get(&sorted_keys, &sorted_vals, &queries);
            let batch = RankedQueryBatch {
                pct,
                queries,
                expected_checksum,
                ref_ranks,
                ref_vals,
            };
            verify_ranked_candidate_against_batch(
                "native_sorted",
                &sorted_keys,
                &sorted_vals,
                &batch,
                n,
            );
            query_batches.push(batch);
        }

        for batch in &query_batches {
            let name = format!(
                "integer.ranked.random16.{}.n{n}.hit_{}.native_sorted.get",
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_ranked_get(
                    black_box(&sorted_keys),
                    black_box(sorted_vals.as_ref()),
                    black_box(batch.queries.as_slice()),
                )
            });
        }

        let mid_batch = query_batches
            .iter()
            .find(|b| b.pct == if n == 0 { 0 } else { 50 })
            .expect("0% or 50% batch present");

        if SECONDARY_SIZES.contains(&n) {
            let mut rank_slots = vec![IntRankedKeys::<u64>::MISS; mid_batch.queries.len()];
            verify_ranked_batch_and_each(
                "native_sorted",
                &sorted_keys,
                &sorted_vals,
                mid_batch,
                &mut rank_slots,
                run_each_and_cold,
                n,
            );
            let batch_name = format!(
                "integer.ranked.random16.{}.n{n}.native_sorted.rank_batch",
                P::TAG
            );
            measure_filtered(
                filter,
                accounting,
                &batch_name,
                mid_batch.expected_checksum,
                || {
                    eval_ranked_batch(
                        black_box(&sorted_keys),
                        black_box(sorted_vals.as_ref()),
                        black_box(mid_batch.queries.as_slice()),
                        black_box(rank_slots.as_mut_slice()),
                    )
                },
            );

            if run_each_and_cold {
                let each_name = format!(
                    "integer.ranked.random16.{}.n{n}.native_sorted.rank_each",
                    P::TAG
                );
                measure_filtered(
                    filter,
                    accounting,
                    &each_name,
                    mid_batch.expected_checksum,
                    || {
                        eval_ranked_each(
                            black_box(&sorted_keys),
                            black_box(sorted_vals.as_ref()),
                            black_box(mid_batch.queries.as_slice()),
                        )
                    },
                );
            }
        }

        if run_projection_and_word_width {
            assert!(sorted_keys.shares_storage_with(&sorted_keys.keys_set()));
            let proj_name = format!(
                "integer.ranked.random16.{}.n{n}.native_sorted.keys_set",
                P::TAG
            );
            measure_filtered(filter, accounting, &proj_name, as_u64(n), || {
                let projected = black_box(&sorted_keys).keys_set();
                black_box(&projected).cardinality()
            });
        }

        if run_each_and_cold && size_of::<P>() == 64 && COLD_SIZES.contains(&n) {
            let cold_name = format!(
                "integer.ranked.random16.{}.n{n}.hit_50.native_sorted.cold_get",
                P::TAG
            );
            measure_cold_filtered(
                filter,
                evictor,
                accounting,
                &cold_name,
                mid_batch.expected_checksum,
                || {
                    eval_ranked_get(
                        black_box(&sorted_keys),
                        black_box(sorted_vals.as_ref()),
                        black_box(mid_batch.queries.as_slice()),
                    )
                },
            );
        }

        let sorted_storage_b = sorted_keys.payload_bytes();
        let sorted_rank_b = sorted_keys.rank_bytes();
        drop(sorted_keys);
        drop(sorted_vals);

        // 2. Production DenseSuperblocks (`IntRankedPolicy::dense()`).
        let (dense_keys, dense_vals) = IntRankedKeys::try_from_entries(
            build_entries::<P>(&generated.keys),
            IntRankedPolicy::dense(),
        )
        .expect("dense random16 fits 8 MiB dense window");
        assert_eq!(dense_keys.len(), n);
        assert_eq!(dense_keys.rank_repr(), IntRankRepr::DenseSuperblocks);

        for batch in &query_batches {
            verify_ranked_candidate_against_batch(
                "dense_superblocks",
                &dense_keys,
                &dense_vals,
                batch,
                n,
            );
            let name = format!(
                "integer.ranked.random16.{}.n{n}.hit_{}.dense_superblocks.get",
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_ranked_get(
                    black_box(&dense_keys),
                    black_box(dense_vals.as_ref()),
                    black_box(batch.queries.as_slice()),
                )
            });
        }

        if SECONDARY_SIZES.contains(&n) {
            let mut rank_slots = vec![IntRankedKeys::<u64>::MISS; mid_batch.queries.len()];
            verify_ranked_batch_and_each(
                "dense_superblocks",
                &dense_keys,
                &dense_vals,
                mid_batch,
                &mut rank_slots,
                run_each_and_cold,
                n,
            );
            let batch_name = format!(
                "integer.ranked.random16.{}.n{n}.dense_superblocks.rank_batch",
                P::TAG
            );
            measure_filtered(
                filter,
                accounting,
                &batch_name,
                mid_batch.expected_checksum,
                || {
                    eval_ranked_batch(
                        black_box(&dense_keys),
                        black_box(dense_vals.as_ref()),
                        black_box(mid_batch.queries.as_slice()),
                        black_box(rank_slots.as_mut_slice()),
                    )
                },
            );

            if run_each_and_cold {
                let each_name = format!(
                    "integer.ranked.random16.{}.n{n}.dense_superblocks.rank_each",
                    P::TAG
                );
                measure_filtered(
                    filter,
                    accounting,
                    &each_name,
                    mid_batch.expected_checksum,
                    || {
                        eval_ranked_each(
                            black_box(&dense_keys),
                            black_box(dense_vals.as_ref()),
                            black_box(mid_batch.queries.as_slice()),
                        )
                    },
                );
            }
        }

        if run_projection_and_word_width {
            assert!(dense_keys.shares_storage_with(&dense_keys.keys_set()));
            let proj_name = format!(
                "integer.ranked.random16.{}.n{n}.dense_superblocks.keys_set",
                P::TAG
            );
            measure_filtered(filter, accounting, &proj_name, as_u64(n), || {
                let projected = black_box(&dense_keys).keys_set();
                black_box(&projected).cardinality()
            });
        }

        if run_each_and_cold && size_of::<P>() == 64 && COLD_SIZES.contains(&n) {
            let cold_name = format!(
                "integer.ranked.random16.{}.n{n}.hit_50.dense_superblocks.cold_get",
                P::TAG
            );
            measure_cold_filtered(
                filter,
                evictor,
                accounting,
                &cold_name,
                mid_batch.expected_checksum,
                || {
                    eval_ranked_get(
                        black_box(&dense_keys),
                        black_box(dense_vals.as_ref()),
                        black_box(mid_batch.queries.as_slice()),
                    )
                },
            );
        }

        let dense_storage_b = dense_keys.payload_bytes();
        let dense_rank_b = dense_keys.rank_bytes();
        drop(dense_keys);
        drop(dense_vals);

        // 3. Production ChunkedDirectory (`IntRankedPolicy::chunked()`).
        let (chunked_keys, chunked_vals) = IntRankedKeys::try_from_entries(
            build_entries::<P>(&generated.keys),
            IntRankedPolicy::chunked(),
        )
        .expect("chunked random16 build succeeds");
        assert_eq!(chunked_keys.len(), n);
        assert_eq!(chunked_keys.rank_repr(), IntRankRepr::ChunkedDirectory);

        for batch in &query_batches {
            verify_ranked_candidate_against_batch(
                "chunked_dir",
                &chunked_keys,
                &chunked_vals,
                batch,
                n,
            );
            let name = format!(
                "integer.ranked.random16.{}.n{n}.hit_{}.chunked_dir.get",
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_ranked_get(
                    black_box(&chunked_keys),
                    black_box(chunked_vals.as_ref()),
                    black_box(batch.queries.as_slice()),
                )
            });
        }

        if SECONDARY_SIZES.contains(&n) {
            let mut rank_slots = vec![IntRankedKeys::<u64>::MISS; mid_batch.queries.len()];
            verify_ranked_batch_and_each(
                "chunked_dir",
                &chunked_keys,
                &chunked_vals,
                mid_batch,
                &mut rank_slots,
                run_each_and_cold,
                n,
            );
            let batch_name = format!(
                "integer.ranked.random16.{}.n{n}.chunked_dir.rank_batch",
                P::TAG
            );
            measure_filtered(
                filter,
                accounting,
                &batch_name,
                mid_batch.expected_checksum,
                || {
                    eval_ranked_batch(
                        black_box(&chunked_keys),
                        black_box(chunked_vals.as_ref()),
                        black_box(mid_batch.queries.as_slice()),
                        black_box(rank_slots.as_mut_slice()),
                    )
                },
            );

            if run_each_and_cold {
                let each_name = format!(
                    "integer.ranked.random16.{}.n{n}.chunked_dir.rank_each",
                    P::TAG
                );
                measure_filtered(
                    filter,
                    accounting,
                    &each_name,
                    mid_batch.expected_checksum,
                    || {
                        eval_ranked_each(
                            black_box(&chunked_keys),
                            black_box(chunked_vals.as_ref()),
                            black_box(mid_batch.queries.as_slice()),
                        )
                    },
                );
            }
        }

        if run_projection_and_word_width {
            assert!(chunked_keys.shares_storage_with(&chunked_keys.keys_set()));
            let proj_name = format!(
                "integer.ranked.random16.{}.n{n}.chunked_dir.keys_set",
                P::TAG
            );
            measure_filtered(filter, accounting, &proj_name, as_u64(n), || {
                let projected = black_box(&chunked_keys).keys_set();
                black_box(&projected).cardinality()
            });
        }

        if run_each_and_cold && size_of::<P>() == 64 && COLD_SIZES.contains(&n) {
            let cold_name = format!(
                "integer.ranked.random16.{}.n{n}.hit_50.chunked_dir.cold_get",
                P::TAG
            );
            measure_cold_filtered(
                filter,
                evictor,
                accounting,
                &cold_name,
                mid_batch.expected_checksum,
                || {
                    eval_ranked_get(
                        black_box(&chunked_keys),
                        black_box(chunked_vals.as_ref()),
                        black_box(mid_batch.queries.as_slice()),
                    )
                },
            );
        }

        let chunked_storage_b = chunked_keys.payload_bytes();
        let chunked_rank_b = chunked_keys.rank_bytes();
        drop(chunked_keys);
        drop(chunked_vals);

        // 4. Bench-only Paged256 candidate (`Paged256RankedMap<P>`).
        let paged_map = Paged256RankedMap::from_entries(build_entries::<P>(&generated.keys));
        assert_eq!(paged_map.len(), n);
        let paged_storage_b = paged_map.storage_bytes();
        let paged_rank_b = paged_map.rank_bytes();

        if !support::listing()
            && filter.is_none_or(|pat| {
                let cell = format!("integer.ranked.random16.{}.n{n}.", P::TAG);
                cell.contains(pat) || pat.starts_with(&cell)
            })
        {
            eprintln!(
                "footprint regime=random16 payload={} n={n} logical_payload_bytes={} \
                 sorted_bytes=({sorted_storage_b}+{sorted_rank_b}) \
                 dense_bytes=({dense_storage_b}+{dense_rank_b}) \
                 chunked_bytes=({chunked_storage_b}+{chunked_rank_b}) \
                 paged256_bytes=({paged_storage_b}+{paged_rank_b}) out_of_line_bytes=0",
                P::TAG,
                n * size_of::<P>()
            );
        }

        for batch in &query_batches {
            for (idx, &q) in batch.queries.iter().enumerate() {
                assert_eq!(
                    paged_map.rank(q),
                    batch.ref_ranks[idx],
                    "Paged256::rank mismatch at payload={}, n={n}, pct={}, idx={idx}, q={q}",
                    P::TAG,
                    batch.pct
                );
                assert!(
                    paged_map.get(q) == batch.ref_vals[idx].as_ref(),
                    "Paged256::get mismatch at payload={}, n={n}, pct={}, idx={idx}, q={q}",
                    P::TAG,
                    batch.pct
                );
            }
            let name = format!(
                "integer.ranked.random16.{}.n{n}.hit_{}.paged256.get",
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_paged_get(black_box(&paged_map), black_box(batch.queries.as_slice()))
            });
        }

        if SECONDARY_SIZES.contains(&n) {
            let mut rank_slots = vec![IntRankedKeys::<u64>::MISS; mid_batch.queries.len()];
            paged_map.rank_batch(mid_batch.queries.as_slice(), &mut rank_slots);
            for (idx, (&slot, &exp_rank)) in rank_slots.iter().zip(&mid_batch.ref_ranks).enumerate()
            {
                let exp_slot = exp_rank.unwrap_or(IntRankedKeys::<u64>::MISS);
                assert_eq!(
                    slot,
                    exp_slot,
                    "Paged256::rank_batch slot {idx} mismatch at payload={}, n={n}",
                    P::TAG
                );
                let actual_val =
                    (slot != IntRankedKeys::<u64>::MISS).then(|| &paged_map.values[slot]);
                assert!(
                    actual_val == mid_batch.ref_vals[idx].as_ref(),
                    "Paged256::rank_batch value slot {idx} mismatch at payload={}, n={n}",
                    P::TAG
                );
            }
            let batch_name = format!(
                "integer.ranked.random16.{}.n{n}.paged256.rank_batch",
                P::TAG
            );
            measure_filtered(
                filter,
                accounting,
                &batch_name,
                mid_batch.expected_checksum,
                || {
                    black_box(&paged_map).rank_batch(
                        black_box(mid_batch.queries.as_slice()),
                        black_box(rank_slots.as_mut_slice()),
                    );
                    let mut sum = 0_u64;
                    for &slot in black_box(rank_slots.as_slice()) {
                        if slot != IntRankedKeys::<u64>::MISS {
                            sum = sum.wrapping_add(paged_map.values[slot].checksum());
                        }
                    }
                    sum
                },
            );
        }

        if run_each_and_cold && size_of::<P>() == 64 && COLD_SIZES.contains(&n) {
            let cold_name = format!(
                "integer.ranked.random16.{}.n{n}.hit_50.paged256.cold_get",
                P::TAG
            );
            measure_cold_filtered(
                filter,
                evictor,
                accounting,
                &cold_name,
                mid_batch.expected_checksum,
                || {
                    eval_paged_get(
                        black_box(&paged_map),
                        black_box(mid_batch.queries.as_slice()),
                    )
                },
            );
        }
        drop(paged_map);

        // 5. Pricing (`ranked_auto.price_entries`), construction (`try_from_entries` / `Paged256`),
        // word-width (`u32`), out-of-line `Box`, and stdlib `BTreeMap` controls.
        if SECONDARY_SIZES.contains(&n) && size_of::<P>() > 0 {
            let template = build_entries::<P>(&generated.keys);
            let priced = IntRankedKeys::price_entries(&template, IntRankedPolicy::auto())
                .expect("price_entries succeeds");
            assert_eq!(priced.distinct_keys(), as_u64(n));

            if !support::listing()
                && filter.is_none_or(|pat| {
                    let cell = format!("integer.ranked.random16.{}.n{n}.", P::TAG);
                    cell.contains(pat) || pat.starts_with(&cell)
                })
            {
                eprintln!(
                    "prices regime=random16 payload={} n={n} auto_selected={:?} \
                     sorted_total={} dense_total={} chunked_total={} ledger_peak={}",
                    P::TAG,
                    priced.selected(),
                    priced.price(IntRankRepr::SortedZeroCost).total_bytes(),
                    priced.price(IntRankRepr::DenseSuperblocks).total_bytes(),
                    priced.price(IntRankRepr::ChunkedDirectory).total_bytes(),
                    priced.ledger().peak()
                );
            }

            // Note: `IntRankedKeys::price_entries(..., IntRankedPolicy::auto())`
            // allocates and drops stages 1–3 staging buffers inside the measured
            // closure whenever `n > 0` (`alloc=true, drop=true`), and the full
            // `IntRankedPrices` struct is passed through `black_box`.
            let price_name = format!(
                "integer.ranked.random16.{}.n{n}.ranked_auto.price_entries",
                P::TAG
            );
            measure_filtered(filter, accounting, &price_name, as_u64(n), || {
                let p = black_box(
                    IntRankedKeys::price_entries(
                        black_box(template.as_slice()),
                        black_box(IntRankedPolicy::auto()),
                    )
                    .expect("price_entries succeeds"),
                );
                p.distinct_keys()
            });

            // Note: `setup` clones the input `Vec` outside timing; the timed
            // kernel allocates, builds, and drops `(k, v)` (`alloc=true, drop_input=true, drop_built_output=true`).
            for (label, policy) in [
                ("native_sorted", IntRankedPolicy::sorted()),
                ("dense_superblocks", IntRankedPolicy::dense()),
                ("chunked_dir", IntRankedPolicy::chunked()),
                ("ranked_auto", IntRankedPolicy::auto()),
            ] {
                let build_name = format!("integer.ranked.random16.{}.n{n}.{label}.build", P::TAG);
                measure_with_setup_filtered(
                    filter,
                    accounting,
                    &build_name,
                    as_u64(n),
                    || template.clone(),
                    |input| {
                        let (k, v) = IntRankedKeys::try_from_entries(std::mem::take(input), policy)
                            .expect("ranked build succeeds");
                        black_box(&v);
                        as_u64(black_box(&k).len())
                    },
                );
            }

            let paged_build_name =
                format!("integer.ranked.random16.{}.n{n}.paged256.build", P::TAG);
            measure_with_setup_filtered(
                filter,
                accounting,
                &paged_build_name,
                as_u64(n),
                || template.clone(),
                |input| {
                    let built = Paged256RankedMap::from_entries(std::mem::take(input));
                    as_u64(black_box(&built).len())
                },
            );
        }

        if run_projection_and_word_width && SECONDARY_SIZES.contains(&n) {
            let u32_entries: Vec<(u32, P)> = generated
                .keys
                .iter()
                .enumerate()
                .map(|(i, &k)| {
                    (
                        u32::try_from(k).expect("random16 <= 262k fits u32"),
                        P::from_rank(i),
                    )
                })
                .collect();
            let (u32_keys, u32_vals) =
                IntRankedKeys::try_from_entries(u32_entries, IntRankedPolicy::sorted())
                    .expect("u32 sorted build");
            let u32_queries: Vec<u32> = mid_batch
                .queries
                .iter()
                .map(|&q| u32::try_from(q).expect("random16 query fits u32"))
                .collect();
            for (idx, &q32) in u32_queries.iter().enumerate() {
                let r = u32_keys.rank(&q32);
                assert_eq!(r, mid_batch.ref_ranks[idx], "u32_word_sorted rank mismatch");
                assert!(
                    r.map(|slot| &u32_vals[slot]) == mid_batch.ref_vals[idx].as_ref(),
                    "u32_word_sorted value mismatch"
                );
            }
            let u32_name = format!(
                "integer.ranked.random16.{}.n{n}.hit_{}.u32_word_sorted.get",
                P::TAG,
                if n == 0 { 0 } else { 50 }
            );
            measure_filtered(
                filter,
                accounting,
                &u32_name,
                mid_batch.expected_checksum,
                || {
                    let mut sum = 0_u64;
                    for q in black_box(u32_queries.as_slice()) {
                        if let Some(r) = black_box(&u32_keys).rank(q) {
                            sum = sum.wrapping_add(black_box(u32_vals.as_ref())[r].checksum());
                        }
                    }
                    sum
                },
            );
        }

        if run_boxed_and_btree && SECONDARY_SIZES.contains(&n) {
            let pct = if n == 0 { 0 } else { 50 };
            let boxed_entries: Vec<(u64, Box<Payload256>)> = generated
                .keys
                .iter()
                .enumerate()
                .map(|(i, &k)| (k, Box::new(Payload256::from_rank(i))))
                .collect();
            let (boxed_keys, boxed_vals) =
                IntRankedKeys::try_from_entries(boxed_entries, IntRankedPolicy::sorted())
                    .expect("boxed sorted build");
            for (idx, &q) in mid_batch.queries.iter().enumerate() {
                let r = boxed_keys.rank(&q);
                assert_eq!(r, mid_batch.ref_ranks[idx], "boxed 256B rank mismatch");
                let exp_256 = mid_batch.ref_ranks[idx].map(Payload256::from_rank);
                assert_eq!(
                    r.map(|slot| boxed_vals[slot].as_ref()),
                    exp_256.as_ref(),
                    "boxed 256B value mismatch"
                );
            }
            let inline_b = usize::try_from(boxed_keys.payload_bytes()).expect("bytes fit usize")
                + boxed_keys.rank_bytes()
                + size_of_val(&*boxed_vals);
            let out_of_line_b = boxed_vals.len() * size_of::<Payload256>();
            if !support::listing() && filter.is_none() {
                eprintln!(
                    "footprint_boxed regime=random16 payload=256b n={n} \
                     inline_heap_bytes={inline_b} out_of_line_payload_bytes={out_of_line_b}"
                );
            }
            let boxed_name =
                format!("integer.ranked.random16.256b.n{n}.hit_{pct}.native_sorted_boxed.get");
            measure_filtered(
                filter,
                accounting,
                &boxed_name,
                mid_batch.expected_checksum,
                || {
                    let mut sum = 0_u64;
                    for q in black_box(mid_batch.queries.as_slice()) {
                        if let Some(r) = black_box(&boxed_keys).rank(q) {
                            sum = sum.wrapping_add(black_box(boxed_vals.as_ref())[r].checksum());
                        }
                    }
                    sum
                },
            );
            drop(boxed_keys);
            drop(boxed_vals);

            let btree: BTreeMap<u64, Payload256> = generated
                .keys
                .iter()
                .enumerate()
                .map(|(i, &k)| (k, Payload256::from_rank(i)))
                .collect();
            for (idx, &q) in mid_batch.queries.iter().enumerate() {
                let exp_256 = mid_batch.ref_ranks[idx].map(Payload256::from_rank);
                assert_eq!(
                    btree.get(&q),
                    exp_256.as_ref(),
                    "BTreeMap 256B control value mismatch"
                );
            }
            let btree_name = format!("integer.ranked.random16.256b.n{n}.hit_{pct}.std_btree.get");
            measure_filtered(
                filter,
                accounting,
                &btree_name,
                mid_batch.expected_checksum,
                || {
                    let mut sum = 0_u64;
                    for q in black_box(mid_batch.queries.as_slice()) {
                        if let Some(val) = black_box(&btree).get(q) {
                            sum = sum.wrapping_add(val.checksum());
                        }
                    }
                    sum
                },
            );
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "drives all candidate layouts sequentially in one scope to drop previous buffers before the next build"
)]
fn run_density_regime_sweep<P: CalPayload>(
    filter: Option<&str>,
    accounting: &mut RunAccounting,
    regime: KeyRegime,
    include_dense_forced: bool,
) {
    for &n in &REGIME_SIZES {
        let cell_seed = PROBE_SEED_BASE
            ^ as_u64(n).wrapping_mul(0xD1B5_4A32_D192_ED03)
            ^ as_u64(size_of::<P>())
            ^ as_u64(regime.tag().len());
        let generated = generate_keys(regime, n, cell_seed);
        let rates: &[usize] = if n == 0 {
            &ZERO_HIT_RATES
        } else if n == 16_384 {
            &FOCUSED_NONZERO_HIT_RATES
        } else {
            &[50]
        };

        let (sorted_keys, sorted_vals) = IntRankedKeys::try_from_entries(
            build_entries::<P>(&generated.keys),
            IntRankedPolicy::sorted(),
        )
        .expect("sorted build succeeds");

        let mut query_batches: Vec<RankedQueryBatch<P>> = Vec::with_capacity(rates.len());
        for &pct in rates {
            let queries = try_build_query_batch(
                &generated.member_samples,
                &generated.miss_samples,
                n,
                pct,
                cell_seed ^ as_u64(pct).wrapping_mul(0x94D0_49BB_1331_11EB),
            )
            .expect("valid regime query schedule");
            let mut actual_hits = 0_usize;
            let mut ref_ranks = Vec::with_capacity(queries.len());
            let mut ref_vals = Vec::with_capacity(queries.len());
            for &q in &queries {
                let exp_rank = generated.keys.binary_search(&q).ok();
                let exp_val = exp_rank.map(P::from_rank);
                if exp_rank.is_some() {
                    actual_hits += 1;
                }
                ref_ranks.push(exp_rank);
                ref_vals.push(exp_val);
            }
            assert_eq!(actual_hits * 100, queries.len() * pct);
            let expected_checksum = eval_ranked_get(&sorted_keys, &sorted_vals, &queries);
            let batch = RankedQueryBatch {
                pct,
                queries,
                expected_checksum,
                ref_ranks,
                ref_vals,
            };
            verify_ranked_candidate_against_batch(
                "regime_sorted",
                &sorted_keys,
                &sorted_vals,
                &batch,
                n,
            );
            query_batches.push(batch);
        }

        for batch in &query_batches {
            let name = format!(
                "integer.ranked.{}.{}.n{n}.hit_{}.native_sorted.get",
                regime.tag(),
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_ranked_get(
                    black_box(&sorted_keys),
                    black_box(sorted_vals.as_ref()),
                    black_box(batch.queries.as_slice()),
                )
            });
        }
        drop(sorted_keys);
        drop(sorted_vals);

        if include_dense_forced {
            let (dense_keys, dense_vals) = IntRankedKeys::try_from_entries(
                build_entries::<P>(&generated.keys),
                IntRankedPolicy::dense(),
            )
            .expect("dense_contig fits dense budget");
            for batch in &query_batches {
                verify_ranked_candidate_against_batch(
                    "regime_dense",
                    &dense_keys,
                    &dense_vals,
                    batch,
                    n,
                );
                let name = format!(
                    "integer.ranked.{}.{}.n{n}.hit_{}.dense_superblocks.get",
                    regime.tag(),
                    P::TAG,
                    batch.pct
                );
                measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                    eval_ranked_get(
                        black_box(&dense_keys),
                        black_box(dense_vals.as_ref()),
                        black_box(batch.queries.as_slice()),
                    )
                });
            }
            drop(dense_keys);
            drop(dense_vals);
        }

        let (chunked_keys, chunked_vals) = IntRankedKeys::try_from_entries(
            build_entries::<P>(&generated.keys),
            IntRankedPolicy::chunked(),
        )
        .expect("chunked build succeeds");
        for batch in &query_batches {
            verify_ranked_candidate_against_batch(
                "regime_chunked",
                &chunked_keys,
                &chunked_vals,
                batch,
                n,
            );
            let name = format!(
                "integer.ranked.{}.{}.n{n}.hit_{}.chunked_dir.get",
                regime.tag(),
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_ranked_get(
                    black_box(&chunked_keys),
                    black_box(chunked_vals.as_ref()),
                    black_box(batch.queries.as_slice()),
                )
            });
        }
        drop(chunked_keys);
        drop(chunked_vals);

        let (auto_keys, auto_vals) = IntRankedKeys::try_from_entries(
            build_entries::<P>(&generated.keys),
            IntRankedPolicy::auto(),
        )
        .expect("auto() build succeeds");
        if !support::listing()
            && filter.is_none_or(|pat| {
                let cell = format!("integer.ranked.{}.{}.n{n}.", regime.tag(), P::TAG);
                cell.contains(pat) || pat.starts_with(&cell)
            })
        {
            eprintln!(
                "auto_selection regime={} payload={} n={n} selected={:?} storage_bytes={} rank_bytes={}",
                regime.tag(),
                P::TAG,
                auto_keys.rank_repr(),
                auto_keys.payload_bytes(),
                auto_keys.rank_bytes()
            );
        }
        for batch in &query_batches {
            verify_ranked_candidate_against_batch("regime_auto", &auto_keys, &auto_vals, batch, n);
            let name = format!(
                "integer.ranked.{}.{}.n{n}.hit_{}.ranked_auto.get",
                regime.tag(),
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_ranked_get(
                    black_box(&auto_keys),
                    black_box(auto_vals.as_ref()),
                    black_box(batch.queries.as_slice()),
                )
            });
        }
        drop(auto_keys);
        drop(auto_vals);

        let paged_map = Paged256RankedMap::from_entries(build_entries::<P>(&generated.keys));
        for batch in &query_batches {
            for (idx, &q) in batch.queries.iter().enumerate() {
                assert_eq!(
                    paged_map.rank(q),
                    batch.ref_ranks[idx],
                    "Paged256 regime={} rank mismatch",
                    regime.tag()
                );
                assert!(
                    paged_map.get(q) == batch.ref_vals[idx].as_ref(),
                    "Paged256 regime={} value mismatch",
                    regime.tag()
                );
            }
            let name = format!(
                "integer.ranked.{}.{}.n{n}.hit_{}.paged256.get",
                regime.tag(),
                P::TAG,
                batch.pct
            );
            measure_filtered(filter, accounting, &name, batch.expected_checksum, || {
                eval_paged_get(black_box(&paged_map), black_box(batch.queries.as_slice()))
            });
        }
    }
}

fn enforce_explicit_cold_filter_guard(evictor: &ColdEvictor, filter: Option<&str>) {
    let explicit_cold =
        filter.is_some_and(|pat| pat.contains("cold")) || support::tags_select_cold();
    if !support::listing() && !evictor.is_admitted() && explicit_cold {
        eprintln!(
            "error: explicit cold_get benchmark selection ({:?}) requires valid FROST_BENCH_LLC_BYTES >= {MIN_COLD_LLC_BYTES} ({})",
            filter.unwrap_or("FROST_BENCH_TAGS"),
            evictor.rejection_reason()
        );
        std::process::exit(2);
    }
}

fn finish_cold_accounting(evictor: &ColdEvictor, accounting: &RunAccounting, filter: Option<&str>) {
    if !support::listing() && !evictor.is_admitted() && accounting.cold_skipped > 0 {
        if accounting.warm_measured == 0 {
            eprintln!(
                "error: filter {:?} matched only cold_get rows ({}) without valid FROST_BENCH_LLC_BYTES >= {MIN_COLD_LLC_BYTES} ({})",
                filter.unwrap_or(""),
                accounting.cold_skipped,
                evictor.rejection_reason()
            );
            std::process::exit(2);
        }
        eprintln!(
            "cold_cache_skip skipped_cold_get_rows={} warm_measured_rows={} reason={}",
            accounting.cold_skipped,
            accounting.warm_measured,
            evictor.rejection_reason()
        );
    }
}

fn main() {
    preflight_self_checks();
    let filter = active_filter();
    let mut evictor = ColdEvictor::from_env();
    emit_host_provenance(&evictor, filter.as_deref());
    enforce_explicit_cold_filter_guard(&evictor, filter.as_deref());

    support::header();
    let mut accounting = RunAccounting::default();

    // Full 11-cardinality x 5-hit-rate x 4-payload PROBE-RANKED-01 matrix + controls.
    run_primary_random16_matrix::<()>(
        filter.as_deref(),
        &mut evictor,
        &mut accounting,
        false,
        false,
        false,
    );
    run_primary_random16_matrix::<u32>(
        filter.as_deref(),
        &mut evictor,
        &mut accounting,
        true,
        true,
        false,
    );
    run_primary_random16_matrix::<Payload64>(
        filter.as_deref(),
        &mut evictor,
        &mut accounting,
        false,
        true,
        false,
    );
    run_primary_random16_matrix::<Payload256>(
        filter.as_deref(),
        &mut evictor,
        &mut accounting,
        false,
        false,
        true,
    );

    // Key density regime crossovers (dense_contig, clustered_chunks, sparse_wide) on 4B and 64B.
    run_density_regime_sweep::<u32>(
        filter.as_deref(),
        &mut accounting,
        KeyRegime::DenseContig,
        true,
    );
    run_density_regime_sweep::<Payload64>(
        filter.as_deref(),
        &mut accounting,
        KeyRegime::DenseContig,
        true,
    );
    run_density_regime_sweep::<u32>(
        filter.as_deref(),
        &mut accounting,
        KeyRegime::ClusteredChunks,
        false,
    );
    run_density_regime_sweep::<Payload64>(
        filter.as_deref(),
        &mut accounting,
        KeyRegime::ClusteredChunks,
        false,
    );
    run_density_regime_sweep::<u32>(
        filter.as_deref(),
        &mut accounting,
        KeyRegime::SparseWide,
        false,
    );
    run_density_regime_sweep::<Payload64>(
        filter.as_deref(),
        &mut accounting,
        KeyRegime::SparseWide,
        false,
    );

    finish_cold_accounting(&evictor, &accounting, filter.as_deref());
}
