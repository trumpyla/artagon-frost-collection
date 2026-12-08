//! `PROBE-PACKED-06` calibration harness for disjoint interval map layouts.
//!
//! Compares production [`FrozenIntervalMap`] (`Option<T>` per segment, including
//! unmapped gap segments) and [`FrozenIntervalSet`] against bench-only packed
//! segment layouts (`PackedSegments<T>` and `InterleavedSegments<T>`), an
//! out-of-line boxed large-payload control, and a `std::collections::BTreeMap`
//! run control across:
//!
//! - Cardinalities `n` in `[0, 1, 31, 32, 33, 64, 1024, 16384, 262144, 1000000, 1048576]`
//! - Exact hit rates `[0, 10, 50, 90, 100]`% (`0%` only at `n = 0`, rejecting
//!   positive requested hit rates before measurement)
//! - By-value payloads `()` (`0 B`), `u32` (`4 B`), `[u64; 8]` (`64 B`), and
//!   `[u64; 32]` (`256 B`), plus `Box<[u64; 32]>` out-of-line `256 B` control
//! - Occupancy and coalescing regimes (`gapped`, `dense_adj`, `coalesced_eq`,
//!   `skewed_gaps`), scalar `get`, batch `get_batch`, key-domain projection
//!   (`key_set` and zero-allocation identity projection), construction
//!   (`try_from_disjoint` vs `PackedSegments::from_disjoint`), and optional
//!   cold-cache LLC eviction (`FROST_BENCH_LLC_BYTES`, `>= 2x` host LLC touched
//!   in `setup` outside the timed interval).
//!
//! Run inventory listing without timing:
//! `FROST_BENCH_LIST=1 cargo bench -p frost-interval --all-features --locked --bench packed_calibration`
//!
//! Run a targeted timed subset on one host without altering inventory registration:
//! `FROST_BENCH_FILTER=gapped.256b.n16384 cargo bench -p frost-interval --all-features --locked --bench packed_calibration`

#![forbid(unsafe_code)]

use frost_core::read::BatchValueRef;
use frost_interval::{Cut, FrozenIntervalMap, FrozenIntervalSet, Interval};
use frost_test_support::bench as support;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::process::Command;
use support::as_u64;
use support::workload::Rng;

const PROBE_SEED_BASE: u64 = 0x5041_434B_4544_0006;
const QUERY_BATCH_LEN: usize = 1000;

const CARDINALITIES: [usize; 11] = [
    0, 1, 31, 32, 33, 64, 1024, 16_384, 262_144, 1_000_000, 1_048_576,
];
const NONZERO_HIT_RATES: [usize; 5] = [0, 10, 50, 90, 100];
const ZERO_HIT_RATES: [usize; 1] = [0];
const FOCUSED_NONZERO_HIT_RATES: [usize; 3] = [0, 50, 100];

const INTERLEAVED_SIZES: [usize; 7] = [0, 1, 32, 1024, 16_384, 262_144, 1_048_576];
const SECONDARY_SIZES: [usize; 6] = [0, 1, 32, 1024, 16_384, 262_144];
const COALESCE_SIZES: [usize; 6] = [0, 1, 32, 1024, 16_384, 100_000];
const SKEWED_SIZES: [usize; 5] = [1, 32, 1024, 16_384, 262_144];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];

// ---------------------------------------------------------------------------
// Payloads
// ---------------------------------------------------------------------------

trait CalPayload: Clone + Eq {
    const TAG: &'static str;

    fn from_run(index: usize, equal_values: bool) -> Self;
    fn checksum(&self) -> u64;
}

impl CalPayload for () {
    const TAG: &'static str = "zst";

    #[inline]
    fn from_run(_index: usize, _equal_values: bool) -> Self {}

    #[inline]
    fn checksum(&self) -> u64 {
        1
    }
}

impl CalPayload for u32 {
    const TAG: &'static str = "4b";

    #[inline]
    fn from_run(index: usize, equal_values: bool) -> Self {
        if equal_values {
            0xA5A5_5A5A
        } else {
            u32::try_from(index & 0x7FFF_FFFF)
                .expect("masked run index fits u32")
                .wrapping_mul(0x9E37_79B1)
                | 1
        }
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
    fn from_run(index: usize, equal_values: bool) -> Self {
        let base = if equal_values {
            0x6464_6464_6464_6464
        } else {
            (as_u64(index).wrapping_add(1)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        };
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
    fn from_run(index: usize, equal_values: bool) -> Self {
        let base = if equal_values {
            0x0256_0256_0256_0256
        } else {
            (as_u64(index).wrapping_add(1)).wrapping_mul(0xD1B5_4A32_D192_ED03)
        };
        let mut words = [0_u64; 32];
        for (slot, word) in words.iter_mut().enumerate() {
            *word = base.wrapping_add(as_u64(slot).wrapping_mul(0x94D0_49BB_1331_11EB));
        }
        Self(words)
    }

    #[inline]
    fn checksum(&self) -> u64 {
        // Read one word from every 64-byte cache line of the 256-byte value.
        (self.0[0]
            ^ self.0[8].rotate_left(7)
            ^ self.0[16].rotate_left(19)
            ^ self.0[24].rotate_left(31)
            ^ self.0[31].rotate_left(43))
            | 1
    }
}

// ---------------------------------------------------------------------------
// Bench-only candidate layouts (strictly local to this benchmark target)
// ---------------------------------------------------------------------------

/// Closed discrete `u64` span `[lo, hi]` with `lo <= hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClosedSpan {
    lo: u64,
    hi: u64,
}

impl ClosedSpan {
    fn from_interval(interval: &Interval<u64>) -> Option<Self> {
        if interval.is_empty() {
            return None;
        }
        let lo = match interval.lo() {
            Cut::Bottom => 0,
            Cut::Below(v) => *v,
            Cut::Above(v) => v.checked_add(1).expect("nonempty u64 interval lower bound"),
            Cut::Top => unreachable!("nonempty interval cannot start at Top"),
        };
        let hi = match interval.hi() {
            Cut::Top => u64::MAX,
            Cut::Above(v) => *v,
            Cut::Below(v) => v.checked_sub(1).expect("nonempty u64 interval upper bound"),
            Cut::Bottom => unreachable!("nonempty interval cannot end at Bottom"),
        };
        assert!(lo <= hi, "canonical u64 span satisfies lo <= hi");
        Some(Self { lo, hi })
    }

    fn to_interval(self) -> Interval<u64> {
        Interval::closed(self.lo, self.hi)
    }
}

/// Bench-only `PackedSegments<T>` candidate: sorted discrete cut words, a
/// 1-bit-per-segment occupancy bitmap with 64-segment prefix popcounts, and a
/// dense `Box<[T]>` payload array holding only occupied runs (zero `Option<T>`
/// discriminant padding and zero unmapped gap slots).
#[derive(Clone, Debug)]
struct PackedSegments<T> {
    cuts: Box<[u64]>,
    occupied_words: Box<[u64]>,
    rank_prefix: Box<[usize]>,
    values: Box<[T]>,
}

impl<T: Eq> PackedSegments<T> {
    fn from_disjoint(entries: Vec<(Interval<u64>, T)>) -> Self {
        let mut spans: Vec<(ClosedSpan, T)> = entries
            .into_iter()
            .filter_map(|(iv, val)| ClosedSpan::from_interval(&iv).map(|s| (s, val)))
            .collect();
        spans.sort_unstable_by_key(|(span, _)| span.lo);

        let mut coalesced: Vec<(ClosedSpan, T)> = Vec::with_capacity(spans.len());
        for (span, val) in spans {
            if let Some((prev_span, prev_val)) = coalesced.last_mut() {
                assert!(
                    prev_span.hi < span.lo,
                    "PackedSegments::from_disjoint requires disjoint intervals"
                );
                if prev_span.hi.checked_add(1) == Some(span.lo) && *prev_val == val {
                    // Coalesce adjacent equal runs, keeping the left representative.
                    prev_span.hi = span.hi;
                    continue;
                }
            }
            coalesced.push((span, val));
        }

        if coalesced.is_empty() {
            return Self {
                cuts: Box::new([]),
                occupied_words: Box::new([]),
                rank_prefix: Box::new([]),
                values: Box::new([]),
            };
        }

        let mut cuts = Vec::with_capacity(coalesced.len().saturating_mul(2));
        let mut occupied_flags = Vec::with_capacity(coalesced.len().saturating_mul(2) + 1);
        let mut values = Vec::with_capacity(coalesced.len());
        let mut cursor: Option<u64> = Some(0);

        for (span, val) in coalesced {
            let cur = cursor.expect("disjoint u64 spans remain within domain");
            if cur < span.lo {
                occupied_flags.push(false);
                cuts.push(span.lo);
            }
            occupied_flags.push(true);
            values.push(val);
            if span.hi < u64::MAX {
                cuts.push(span.hi + 1);
                cursor = Some(span.hi + 1);
            } else {
                cursor = None;
            }
        }
        if cursor.is_some() {
            occupied_flags.push(false);
        }
        assert_eq!(occupied_flags.len(), cuts.len() + 1);

        let word_len = occupied_flags.len().div_ceil(64);
        let mut occupied_words = Vec::with_capacity(word_len);
        let mut rank_prefix = Vec::with_capacity(word_len);
        let mut running_ones = 0_usize;

        for word_idx in 0..word_len {
            rank_prefix.push(running_ones);
            let base = word_idx * 64;
            let end = (base + 64).min(occupied_flags.len());
            let mut mask = 0_u64;
            for (bit_offset, &is_occupied) in occupied_flags[base..end].iter().enumerate() {
                if is_occupied {
                    mask |= 1_u64 << bit_offset;
                }
            }
            occupied_words.push(mask);
            running_ones += mask.count_ones() as usize;
        }
        assert_eq!(running_ones, values.len());

        Self {
            cuts: cuts.into_boxed_slice(),
            occupied_words: occupied_words.into_boxed_slice(),
            rank_prefix: rank_prefix.into_boxed_slice(),
            values: values.into_boxed_slice(),
        }
    }
}

impl<T> PackedSegments<T> {
    #[inline]
    fn segment_occupied(&self, seg: usize) -> bool {
        let word = self.occupied_words[seg >> 6];
        ((word >> (seg & 63)) & 1) == 1
    }

    #[inline]
    fn get(&self, x: u64) -> Option<&T> {
        if self.values.is_empty() {
            return None;
        }
        let seg = self.cuts.partition_point(|&c| c <= x);
        let word_idx = seg >> 6;
        let bit = 1_u64 << (seg & 63);
        let word = self.occupied_words[word_idx];
        if (word & bit) == 0 {
            return None;
        }
        let rank = self.rank_prefix[word_idx] + (word & (bit - 1)).count_ones() as usize;
        Some(&self.values[rank])
    }

    #[inline]
    fn contains(&self, x: u64) -> bool {
        if self.values.is_empty() {
            return false;
        }
        let seg = self.cuts.partition_point(|&c| c <= x);
        self.segment_occupied(seg)
    }

    #[inline]
    fn get_batch<'a>(&'a self, queries: &[u64], out: &mut [Option<&'a T>]) {
        assert_eq!(queries.len(), out.len());
        for (slot, &query) in out.iter_mut().zip(queries) {
            *slot = self.get(query);
        }
    }

    fn entry_count(&self) -> usize {
        self.values.len()
    }

    fn boundary_count(&self) -> usize {
        self.cuts.len()
    }

    fn cuts_slice(&self) -> &[u64] {
        &self.cuts
    }

    fn heap_bytes(&self) -> usize {
        size_of_val(&*self.cuts)
            + size_of_val(&*self.occupied_words)
            + size_of_val(&*self.rank_prefix)
            + size_of_val(&*self.values)
    }

    /// Projects the occupied key domain to `(starts_inside, toggle_boundary_words)`
    /// without touching `self.values`.
    fn key_set_words(&self) -> (bool, Box<[u64]>) {
        if self.values.is_empty() {
            return (false, Box::new([]));
        }
        let starts_inside = self.segment_occupied(0);
        let mut prev = starts_inside;
        let mut out = Vec::with_capacity(self.cuts.len());
        for (idx, &cut) in self.cuts.iter().enumerate() {
            let cur = self.segment_occupied(idx + 1);
            if cur != prev {
                out.push(cut);
                prev = cur;
            }
        }
        (starts_inside, out.into_boxed_slice())
    }
}

/// Bench-only interleaved `(cut, Option<T>)` control: co-locates each boundary
/// cut word with the `Option<T>` of the segment starting at that cut.
#[derive(Clone, Debug)]
struct InterleavedSegments<T> {
    head: Option<T>,
    tail: Box<[(u64, Option<T>)]>,
    entries: usize,
}

impl<T: Clone + Eq> InterleavedSegments<T> {
    fn from_packed(packed: &PackedSegments<T>) -> Self {
        if packed.values.is_empty() {
            return Self {
                head: None,
                tail: Box::new([]),
                entries: 0,
            };
        }
        let mut val_iter = packed.values.iter().cloned();
        let head = if packed.segment_occupied(0) {
            Some(val_iter.next().expect("occupied head value present"))
        } else {
            None
        };
        let mut tail = Vec::with_capacity(packed.cuts.len());
        for (idx, &cut) in packed.cuts.iter().enumerate() {
            let slot = if packed.segment_occupied(idx + 1) {
                Some(val_iter.next().expect("occupied tail value present"))
            } else {
                None
            };
            tail.push((cut, slot));
        }
        assert!(val_iter.next().is_none());
        Self {
            head,
            tail: tail.into_boxed_slice(),
            entries: packed.entry_count(),
        }
    }

    #[inline]
    fn get(&self, x: u64) -> Option<&T> {
        let seg = self.tail.partition_point(|&(cut, _)| cut <= x);
        if seg == 0 {
            self.head.as_ref()
        } else {
            self.tail[seg - 1].1.as_ref()
        }
    }

    fn heap_bytes(&self) -> usize {
        size_of_val(&*self.tail)
    }
}

// ---------------------------------------------------------------------------
// Query generation, cold-cache LLC eviction, and host provenance
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryScheduleError {
    PositiveHitRateAtZeroCardinality { requested_pct: usize },
    NonExactBatchPercentage { batch_len: usize, hit_pct: usize },
    MissingCandidatePoints,
}

fn try_build_query_batch(
    member_points: &[u64],
    miss_points: &[u64],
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
    if (target_hits > 0 && member_points.is_empty())
        || (target_misses > 0 && miss_points.is_empty())
    {
        return Err(QueryScheduleError::MissingCandidatePoints);
    }

    let mut rng = Rng::new(seed);
    let mut queries = Vec::with_capacity(QUERY_BATCH_LEN);
    for idx in 0..target_hits {
        // Deterministic coverage with wraparound repetition when n < target_hits
        // (for example at n = 1, repeating the member point to hit exact rates).
        let pick = if member_points.len() <= target_hits {
            idx % member_points.len()
        } else {
            usize::try_from(rng.below(as_u64(member_points.len()))).expect("index fits usize")
        };
        queries.push(member_points[pick]);
    }
    for idx in 0..target_misses {
        let pick = if miss_points.len() <= target_misses {
            idx % miss_points.len()
        } else {
            usize::try_from(rng.below(as_u64(miss_points.len()))).expect("index fits usize")
        };
        queries.push(miss_points[pick]);
    }
    for i in (1..queries.len()).rev() {
        let j = usize::try_from(rng.below(as_u64(i + 1))).expect("swap index fits usize");
        queries.swap(i, j);
    }
    Ok(queries)
}

struct ColdEvictor {
    llc_bytes: Option<usize>,
    provenance: String,
    buffer: Vec<u64>,
    salt: u64,
}

impl ColdEvictor {
    fn from_env() -> Self {
        let provenance = std::env::var("FROST_BENCH_LLC_PROVENANCE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "unverified(FROST_BENCH_LLC_BYTES unset)".to_string());
        if support::listing() {
            return Self {
                llc_bytes: None,
                provenance,
                buffer: Vec::new(),
                salt: 1,
            };
        }
        let llc_bytes = std::env::var("FROST_BENCH_LLC_BYTES")
            .ok()
            .and_then(|raw| raw.trim().parse::<usize>().ok())
            .filter(|&bytes| bytes >= 64 * 1024);
        let buffer = if let Some(llc) = llc_bytes {
            // Allocate >= 2x verified host LLC and touch every 64-byte cache line.
            let target_bytes = llc.saturating_mul(2).max(16 * 1024 * 1024);
            let words = target_bytes.div_ceil(size_of::<u64>());
            (0..words)
                .map(|i| as_u64(i).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
                .collect()
        } else {
            Vec::new()
        };
        Self {
            llc_bytes,
            provenance,
            buffer,
            salt: 0xC01D_CAFE_BAAD_F00D,
        }
    }

    /// Touches every 64-byte cache line (`stride = 8` `u64` words) outside the
    /// timed window when verified `FROST_BENCH_LLC_BYTES` is configured.
    fn evict_outside_timed(&mut self) -> u64 {
        if self.buffer.is_empty() {
            return 0;
        }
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
    let cold_status = match evictor.llc_bytes {
        Some(llc) => format!(
            "active(llc_bytes={llc},evict_buffer_bytes={},provenance={})",
            evictor.buffer.len() * size_of::<u64>(),
            evictor.provenance
        ),
        None => format!(
            "unavailable_without_verified_llc(l2_hint={l2_bytes},provenance={})",
            evictor.provenance
        ),
    };
    eprintln!(
        "probe=PROBE-PACKED-06 seed=0x{PROBE_SEED_BASE:016x} batch_len={QUERY_BATCH_LEN} \
         arch={arch} os={os} host_model={host_model} cpu_pin={cpu_pin} freq_mode={freq_mode} \
         cold_cache={cold_status} filter={} \
         timed_semantics={{operation:alloc=false/drop=false/evict=false, \
         build_destructive:alloc=true/drop_input=true/evict=false, \
         cold_get_destructive:alloc=false/drop=false/evict_in_setup_outside_timed=true}}",
        filter.unwrap_or("none")
    );
}

// ---------------------------------------------------------------------------
// Dataset generators across occupancy and coalescing regimes
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Regime {
    /// `n` runs `[4*i + 2, 4*i + 3]` separated by 2-value gaps (`~50%` slot occupancy).
    Gapped,
    /// `n` adjacent distinct-value runs `[2*i + 2, 2*i + 3]` (`~100%` interior occupancy).
    DenseAdjacent,
    /// `n` adjacent equal-value runs `[2*i + 2, 2*i + 3]` coalescing to `1` stored run.
    CoalescedEqual,
    /// Seeded alternating singleton (`width = 1`) and wide (`width = 1024`) runs with variable gaps.
    SkewedGaps,
}

impl Regime {
    fn tag(self) -> &'static str {
        match self {
            Self::Gapped => "gapped",
            Self::DenseAdjacent => "dense_adj",
            Self::CoalescedEqual => "coalesced_eq",
            Self::SkewedGaps => "skewed_gaps",
        }
    }
}

struct GeneratedSpans {
    spans: Vec<ClosedSpan>,
    member_points: Vec<u64>,
    miss_points: Vec<u64>,
}

fn generate_spans(regime: Regime, n: usize, seed: u64) -> GeneratedSpans {
    if n == 0 {
        let mut rng = Rng::new(seed ^ 0xEEEE_0000);
        let miss_points = (0..QUERY_BATCH_LEN)
            .map(|i| as_u64(i).wrapping_mul(17) ^ (rng.next_u64() & 0xFFFF_FFFF))
            .collect();
        return GeneratedSpans {
            spans: Vec::new(),
            member_points: Vec::new(),
            miss_points,
        };
    }

    let mut spans = Vec::with_capacity(n);
    let sample_cap = n.clamp(1, 4096);
    let sample_stride = (n / sample_cap).max(1);
    let mut member_points = Vec::with_capacity(sample_cap * 2);
    let mut miss_points = Vec::with_capacity(sample_cap * 2 + 4);
    miss_points.push(0);
    miss_points.push(1);

    match regime {
        Regime::Gapped => {
            for i in 0..n {
                let lo = as_u64(i) * 4 + 2;
                let hi = lo + 1;
                spans.push(ClosedSpan { lo, hi });
                if i % sample_stride == 0 {
                    member_points.push(lo);
                    member_points.push(hi);
                    miss_points.push(lo - 1);
                    miss_points.push(hi + 1);
                }
            }
            miss_points.push(as_u64(n) * 4 + 8);
        }
        Regime::DenseAdjacent | Regime::CoalescedEqual => {
            for i in 0..n {
                let lo = as_u64(i) * 2 + 2;
                let hi = lo + 1;
                spans.push(ClosedSpan { lo, hi });
                if i % sample_stride == 0 {
                    member_points.push(lo);
                    member_points.push(hi);
                }
            }
            let after = as_u64(n) * 2 + 2;
            for offset in 0..sample_cap {
                miss_points.push(after + as_u64(offset));
            }
        }
        Regime::SkewedGaps => {
            let mut rng = Rng::new(seed ^ 0x51CE_ED00);
            let mut cursor = 16_u64;
            for i in 0..n {
                let gap = 1 + rng.below(64);
                let lo = cursor + gap;
                let width = if i % 4 == 0 {
                    1024_u64
                } else if i % 2 == 0 {
                    1_u64
                } else {
                    2 + rng.below(16)
                };
                let hi = lo + width - 1;
                spans.push(ClosedSpan { lo, hi });
                if i % sample_stride == 0 {
                    member_points.push(lo);
                    member_points.push(lo + (width / 2));
                    miss_points.push(lo - 1);
                    miss_points.push(hi + 1);
                }
                cursor = hi + 1;
            }
            miss_points.push(cursor + 32);
        }
    }

    GeneratedSpans {
        spans,
        member_points,
        miss_points,
    }
}

fn build_entries<P: CalPayload>(spans: &[ClosedSpan], regime: Regime) -> Vec<(Interval<u64>, P)> {
    let equal_values = regime == Regime::CoalescedEqual;
    spans
        .iter()
        .enumerate()
        .map(|(i, span)| (span.to_interval(), P::from_run(i, equal_values)))
        .collect()
}

// ---------------------------------------------------------------------------
// Preflight self-checks (run once before any benchmark case)
// ---------------------------------------------------------------------------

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
    let zero_batch = try_build_query_batch(&[], &[10, 20, 30], 0, 0, PROBE_SEED_BASE)
        .expect("n = 0 with 0% hit rate is valid");
    assert_eq!(zero_batch.len(), QUERY_BATCH_LEN);

    // 2. Domain-extremum parity (0, u64::MAX, full domain, coalesced neighbors).
    let edge_entries = vec![
        (Interval::closed(0_u64, 3), 11_u32),
        (Interval::closed(4_u64, 7), 11_u32),
        (Interval::closed(8_u64, 10), 22_u32),
        (Interval::closed(u64::MAX - 2, u64::MAX), 33_u32),
    ];
    let frozen = FrozenIntervalMap::try_from_disjoint(edge_entries.clone())
        .expect("disjoint edge entries succeed");
    let packed = PackedSegments::from_disjoint(edge_entries);
    let interleaved = InterleavedSegments::from_packed(&packed);
    assert_eq!(frozen.entry_count(), 3);
    assert_eq!(packed.entry_count(), 3);
    assert_eq!(interleaved.entries, 3);
    assert_eq!(frozen.boundary_count(), packed.boundary_count());
    assert_eq!(frozen.key_set().words(), &*packed.key_set_words().1);
    for probe in [
        0_u64,
        3,
        4,
        7,
        8,
        10,
        11,
        100,
        u64::MAX - 3,
        u64::MAX - 2,
        u64::MAX,
    ] {
        assert_eq!(frozen.get(&probe), packed.get(probe));
        assert_eq!(frozen.get(&probe), interleaved.get(probe));
        assert_eq!(frozen.contains(&probe), packed.contains(probe));
    }

    let full_entries = vec![(Interval::closed(0_u64, u64::MAX), 99_u32)];
    let full_frozen =
        FrozenIntervalMap::try_from_disjoint(full_entries.clone()).expect("full domain map");
    let full_packed = PackedSegments::from_disjoint(full_entries);
    for probe in [0_u64, 1, u64::MAX / 2, u64::MAX] {
        assert_eq!(full_frozen.get(&probe), Some(&99));
        assert_eq!(full_packed.get(probe), Some(&99));
    }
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

fn measure_filtered(filter: Option<&str>, name: &str, expected: u64, kernel: impl FnMut() -> u64) {
    if !support::listing()
        && let Some(pat) = filter
        && !name.contains(pat)
    {
        return;
    }
    support::measure(name, expected, kernel);
}

fn measure_with_setup_filtered<T>(
    filter: Option<&str>,
    name: &str,
    expected: u64,
    setup: impl FnMut() -> T,
    kernel: impl FnMut(&mut T) -> u64,
) {
    if !support::listing()
        && let Some(pat) = filter
        && !name.contains(pat)
    {
        return;
    }
    support::measure_with_setup(name, expected, setup, kernel);
}

#[inline]
fn eval_frozen_get<P: CalPayload>(map: &FrozenIntervalMap<u64, P>, queries: &[u64]) -> u64 {
    let mut sum = 0_u64;
    for q in queries {
        if let Some(val) = map.get(q) {
            sum = sum.wrapping_add(val.checksum());
        }
    }
    sum
}

#[inline]
fn eval_packed_get<P: CalPayload>(map: &PackedSegments<P>, queries: &[u64]) -> u64 {
    let mut sum = 0_u64;
    for &q in queries {
        if let Some(val) = map.get(q) {
            sum = sum.wrapping_add(val.checksum());
        }
    }
    sum
}

#[inline]
fn eval_interleaved_get<P: CalPayload>(map: &InterleavedSegments<P>, queries: &[u64]) -> u64 {
    let mut sum = 0_u64;
    for &q in queries {
        if let Some(val) = map.get(q) {
            sum = sum.wrapping_add(val.checksum());
        }
    }
    sum
}

// ---------------------------------------------------------------------------
// Primary full PROBE-PACKED-06 matrix + focused structural & operational rows
// ---------------------------------------------------------------------------

#[allow(
    clippy::too_many_lines,
    reason = "single linear benchmark cell driver keeps peak RSS bounded by dropping one candidate before building the next"
)]
fn run_gapped_payload_matrix<P: CalPayload>(
    filter: Option<&str>,
    evictor: &mut ColdEvictor,
    include_zst_set_control: bool,
    include_boxed_and_btree_controls: bool,
) {
    for &n in &CARDINALITIES {
        let cell_seed = PROBE_SEED_BASE
            ^ (as_u64(n).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ as_u64(size_of::<P>());
        let generated = generate_spans(Regime::Gapped, n, cell_seed);
        let hit_rates: &[usize] = if n == 0 {
            &ZERO_HIT_RATES
        } else {
            &NONZERO_HIT_RATES
        };

        // Prebuild and verify exact hit-rate query batches once per (payload, n).
        let entries = build_entries::<P>(&generated.spans, Regime::Gapped);
        let frozen_map = FrozenIntervalMap::try_from_disjoint(entries)
            .expect("generated gapped spans are disjoint");
        assert_eq!(frozen_map.entry_count(), n);

        let mut query_batches: Vec<(usize, Vec<u64>, u64)> = Vec::with_capacity(hit_rates.len());
        for &pct in hit_rates {
            let batch_seed = cell_seed ^ as_u64(pct).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let queries = try_build_query_batch(
                &generated.member_points,
                &generated.miss_points,
                n,
                pct,
                batch_seed,
            )
            .expect("valid (n, hit_pct) query schedule");
            let actual_hits = queries.iter().filter(|q| frozen_map.contains(q)).count();
            assert_eq!(
                actual_hits * 100,
                queries.len() * pct,
                "exact hit percentage mismatch at payload={}, n={n}, pct={pct}",
                P::TAG
            );
            let expected = eval_frozen_get(&frozen_map, &queries);
            query_batches.push((pct, queries, expected));
        }

        let logical_payload_bytes = n * size_of::<P>();
        let frozen_inline_bytes = frozen_map.heap_bytes();
        let expected_key_words_len = as_u64(frozen_map.key_set().words().len());
        let expected_ident_len = as_u64(frozen_map.boundary_count());

        // 1. Native production FrozenIntervalMap<u64, P> scalar lookup rows.
        for (pct, queries, expected) in &query_batches {
            let name = format!(
                "interval.packed.gapped.{}.n{n}.hit_{pct}.native_frozen_map.get",
                P::TAG
            );
            measure_filtered(filter, &name, *expected, || {
                eval_frozen_get(black_box(&frozen_map), black_box(queries.as_slice()))
            });
        }

        // Batch, projection, and cold-cache rows on FrozenIntervalMap before dropping it.
        let (_, mid_queries, mid_expected) = query_batches
            .iter()
            .find(|(pct, _, _)| *pct == if n == 0 { 0 } else { 50 })
            .expect("0% or 50% batch present");

        if SECONDARY_SIZES.contains(&n) {
            let mut batch_out: Vec<Option<&P>> = vec![None; mid_queries.len()];
            let batch_name = format!(
                "interval.packed.gapped.{}.n{n}.native_frozen_map.get_batch",
                P::TAG
            );
            measure_filtered(filter, &batch_name, *mid_expected, || {
                black_box(&frozen_map).get_batch(
                    black_box(mid_queries.as_slice()),
                    black_box(batch_out.as_mut_slice()),
                );
                let mut sum = 0_u64;
                for val in black_box(batch_out.as_slice()).iter().flatten() {
                    sum = sum.wrapping_add(val.checksum());
                }
                sum
            });
            drop(batch_out);

            if size_of::<P>() >= 64 || n == 16_384 {
                let key_set_name = format!(
                    "interval.packed.gapped.{}.n{n}.native_frozen_map.key_set",
                    P::TAG
                );
                measure_filtered(filter, &key_set_name, expected_key_words_len, || {
                    let projected = black_box(&frozen_map).key_set();
                    as_u64(black_box(projected.words()).len())
                });

                let ident_name = format!(
                    "interval.packed.gapped.{}.n{n}.native_frozen_map.proj_ident",
                    P::TAG
                );
                measure_filtered(filter, &ident_name, expected_ident_len, || {
                    as_u64(black_box(&frozen_map).boundary_count())
                });
            }
        }

        if size_of::<P>() >= 64 && COLD_SIZES.contains(&n) {
            let cold_name = format!(
                "interval.packed.gapped.{}.n{n}.hit_50.native_frozen_map.cold_get",
                P::TAG
            );
            measure_with_setup_filtered(
                filter,
                &cold_name,
                *mid_expected,
                || evictor.evict_outside_timed(),
                |_evict_tag| {
                    eval_frozen_get(black_box(&frozen_map), black_box(mid_queries.as_slice()))
                },
            );
        }

        // Drop FrozenIntervalMap before building PackedSegments to keep peak RSS bounded.
        drop(frozen_map);

        // 2. Bench-only PackedSegments<P> candidate across all 11 cardinalities x hit rates.
        let packed_map =
            PackedSegments::from_disjoint(build_entries::<P>(&generated.spans, Regime::Gapped));
        assert_eq!(packed_map.entry_count(), n);
        assert_eq!(
            as_u64(packed_map.key_set_words().1.len()),
            expected_key_words_len
        );
        let packed_inline_bytes = packed_map.heap_bytes();

        if !support::listing()
            && filter.is_none_or(|pat| {
                let cell = format!("interval.packed.gapped.{}.n{n}.", P::TAG);
                cell.contains(pat) || pat.starts_with(&cell)
            })
        {
            eprintln!(
                "footprint regime=gapped payload={} n={n} logical_payload_bytes={logical_payload_bytes} \
                 frozen_inline_heap_bytes={frozen_inline_bytes} packed_inline_heap_bytes={packed_inline_bytes} \
                 out_of_line_bytes=0",
                P::TAG
            );
        }

        for (pct, queries, expected) in &query_batches {
            let name = format!(
                "interval.packed.gapped.{}.n{n}.hit_{pct}.packed_map.get",
                P::TAG
            );
            measure_filtered(filter, &name, *expected, || {
                eval_packed_get(black_box(&packed_map), black_box(queries.as_slice()))
            });
        }

        if SECONDARY_SIZES.contains(&n) {
            let mut batch_out: Vec<Option<&P>> = vec![None; mid_queries.len()];
            let batch_name = format!(
                "interval.packed.gapped.{}.n{n}.packed_map.get_batch",
                P::TAG
            );
            measure_filtered(filter, &batch_name, *mid_expected, || {
                black_box(&packed_map).get_batch(
                    black_box(mid_queries.as_slice()),
                    black_box(batch_out.as_mut_slice()),
                );
                let mut sum = 0_u64;
                for val in black_box(batch_out.as_slice()).iter().flatten() {
                    sum = sum.wrapping_add(val.checksum());
                }
                sum
            });
            drop(batch_out);

            if size_of::<P>() >= 64 || n == 16_384 {
                let key_set_name =
                    format!("interval.packed.gapped.{}.n{n}.packed_map.key_set", P::TAG);
                measure_filtered(filter, &key_set_name, expected_key_words_len, || {
                    let (_, words) = black_box(&packed_map).key_set_words();
                    as_u64(black_box(&words).len())
                });

                let ident_name = format!(
                    "interval.packed.gapped.{}.n{n}.packed_map.proj_ident",
                    P::TAG
                );
                measure_filtered(filter, &ident_name, expected_ident_len, || {
                    as_u64(black_box(&packed_map).cuts_slice().len())
                });
            }
        }

        if size_of::<P>() >= 64 && COLD_SIZES.contains(&n) {
            let cold_name = format!(
                "interval.packed.gapped.{}.n{n}.hit_50.packed_map.cold_get",
                P::TAG
            );
            measure_with_setup_filtered(
                filter,
                &cold_name,
                *mid_expected,
                || evictor.evict_outside_timed(),
                |_evict_tag| {
                    eval_packed_get(black_box(&packed_map), black_box(mid_queries.as_slice()))
                },
            );
        }

        // 3. Bench-only InterleavedSegments<P> `(cut, Option<P>)` control.
        if INTERLEAVED_SIZES.contains(&n) {
            let interleaved = InterleavedSegments::from_packed(&packed_map);
            drop(packed_map);
            let interleaved_bytes = interleaved.heap_bytes();
            if !support::listing() && filter.is_none() {
                eprintln!(
                    "footprint_interleaved regime=gapped payload={} n={n} \
                     interleaved_inline_heap_bytes={interleaved_bytes} out_of_line_bytes=0",
                    P::TAG
                );
            }
            let target_rates: &[usize] = if n == 0 {
                &ZERO_HIT_RATES
            } else if n == 16_384 || n == 262_144 {
                &FOCUSED_NONZERO_HIT_RATES
            } else {
                &[50]
            };
            for &pct in target_rates {
                let (_, queries, expected) = query_batches
                    .iter()
                    .find(|(p, _, _)| *p == pct)
                    .expect("requested hit rate exists");
                let name = format!(
                    "interval.packed.gapped.{}.n{n}.hit_{pct}.interleaved_map.get",
                    P::TAG
                );
                measure_filtered(filter, &name, *expected, || {
                    eval_interleaved_get(black_box(&interleaved), black_box(queries.as_slice()))
                });
            }
        } else {
            drop(packed_map);
        }

        // 4. Construction (`try_from_disjoint` vs `PackedSegments::from_disjoint`) on representative sizes.
        if SECONDARY_SIZES.contains(&n) {
            let template = build_entries::<P>(&generated.spans, Regime::Gapped);
            let expected_entries = as_u64(n);
            let build_frozen_name = format!(
                "interval.packed.gapped.{}.n{n}.native_frozen_map.build",
                P::TAG
            );
            measure_with_setup_filtered(
                filter,
                &build_frozen_name,
                expected_entries,
                || template.clone(),
                |input| {
                    let built = FrozenIntervalMap::try_from_disjoint(std::mem::take(input))
                        .expect("disjoint build succeeds");
                    as_u64(black_box(&built).entry_count())
                },
            );

            let build_packed_name =
                format!("interval.packed.gapped.{}.n{n}.packed_map.build", P::TAG);
            measure_with_setup_filtered(
                filter,
                &build_packed_name,
                expected_entries,
                || template.clone(),
                |input| {
                    let built = PackedSegments::from_disjoint(std::mem::take(input));
                    as_u64(black_box(&built).entry_count())
                },
            );
        }

        // 5. ZST pure-set control (`FrozenIntervalSet<u64>`, zero payload slots).
        if include_zst_set_control {
            let frozen_set =
                FrozenIntervalSet::from_intervals(generated.spans.iter().map(|s| s.to_interval()));
            assert_eq!(frozen_set.interval_count(), n);
            let rates: &[usize] = if n == 0 {
                &ZERO_HIT_RATES
            } else {
                &FOCUSED_NONZERO_HIT_RATES
            };
            for &pct in rates {
                let (_, queries, expected) = query_batches
                    .iter()
                    .find(|(p, _, _)| *p == pct)
                    .expect("hit rate batch present");
                let name =
                    format!("interval.packed.gapped.zst.n{n}.hit_{pct}.native_frozen_set.get");
                measure_filtered(filter, &name, *expected, || {
                    let mut hits = 0_u64;
                    for q in black_box(queries.as_slice()) {
                        hits += u64::from(black_box(&frozen_set).contains(q));
                    }
                    hits
                });
            }
        }

        // 6. 256B out-of-line `Box<Payload256>` control & stdlib `BTreeMap` control.
        if include_boxed_and_btree_controls && SECONDARY_SIZES.contains(&n) {
            let boxed_entries: Vec<(Interval<u64>, Box<Payload256>)> = generated
                .spans
                .iter()
                .enumerate()
                .map(|(i, span)| (span.to_interval(), Box::new(Payload256::from_run(i, false))))
                .collect();
            let boxed_map = FrozenIntervalMap::try_from_disjoint(boxed_entries)
                .expect("disjoint boxed entries succeed");
            let inline_bytes = boxed_map.heap_bytes();
            let out_of_line_bytes = boxed_map.entry_count() * size_of::<Payload256>();
            if !support::listing() && filter.is_none() {
                eprintln!(
                    "footprint_boxed regime=gapped payload=256b n={n} \
                     inline_heap_bytes={inline_bytes} out_of_line_payload_bytes={out_of_line_bytes}"
                );
            }
            let rates: &[usize] = if n == 0 {
                &ZERO_HIT_RATES
            } else {
                &FOCUSED_NONZERO_HIT_RATES
            };
            for &pct in rates {
                let (_, queries, expected) = query_batches
                    .iter()
                    .find(|(p, _, _)| *p == pct)
                    .expect("hit rate batch present");
                let name =
                    format!("interval.packed.gapped.256b.n{n}.hit_{pct}.native_frozen_boxed.get");
                measure_filtered(filter, &name, *expected, || {
                    let mut sum = 0_u64;
                    for q in black_box(queries.as_slice()) {
                        if let Some(val) = black_box(&boxed_map).get(q) {
                            sum = sum.wrapping_add(val.checksum());
                        }
                    }
                    sum
                });
            }
            drop(boxed_map);

            let btree: BTreeMap<u64, (u64, Payload256)> = generated
                .spans
                .iter()
                .enumerate()
                .map(|(i, span)| (span.lo, (span.hi, Payload256::from_run(i, false))))
                .collect();
            for &pct in rates {
                let (_, queries, expected) = query_batches
                    .iter()
                    .find(|(p, _, _)| *p == pct)
                    .expect("hit rate batch present");
                let name = format!("interval.packed.gapped.256b.n{n}.hit_{pct}.std_btree.get");
                measure_filtered(filter, &name, *expected, || {
                    let mut sum = 0_u64;
                    for q in black_box(queries.as_slice()) {
                        if let Some((_, (hi, val))) = black_box(&btree).range(..=*q).next_back()
                            && *q <= *hi
                        {
                            sum = sum.wrapping_add(val.checksum());
                        }
                    }
                    sum
                });
            }
        }
    }
}

fn run_occupancy_regime_sweep<P: CalPayload>(
    filter: Option<&str>,
    regime: Regime,
    sizes: &[usize],
) {
    for &n in sizes {
        let seed = PROBE_SEED_BASE
            ^ as_u64(n).wrapping_mul(0xD1B5_4A32_D192_ED03)
            ^ as_u64(size_of::<P>())
            ^ as_u64(regime.tag().len());
        let generated = generate_spans(regime, n, seed);
        let pct = if n == 0 { 0 } else { 50 };
        let queries = try_build_query_batch(
            &generated.member_points,
            &generated.miss_points,
            n,
            pct,
            seed ^ 0x5050,
        )
        .expect("valid regime query schedule");

        let frozen_map =
            FrozenIntervalMap::try_from_disjoint(build_entries::<P>(&generated.spans, regime))
                .expect("regime spans are disjoint");
        let expected_entries = match regime {
            Regime::CoalescedEqual => usize::from(n > 0),
            _ => n,
        };
        assert_eq!(frozen_map.entry_count(), expected_entries);
        let actual_hits = queries.iter().filter(|q| frozen_map.contains(q)).count();
        assert_eq!(actual_hits * 100, queries.len() * pct);
        let expected = eval_frozen_get(&frozen_map, &queries);
        let frozen_bytes = frozen_map.heap_bytes();

        let frozen_name = format!(
            "interval.packed.{}.{}.n{n}.hit_{pct}.native_frozen_map.get",
            regime.tag(),
            P::TAG
        );
        measure_filtered(filter, &frozen_name, expected, || {
            eval_frozen_get(black_box(&frozen_map), black_box(queries.as_slice()))
        });
        drop(frozen_map);

        let packed_map =
            PackedSegments::from_disjoint(build_entries::<P>(&generated.spans, regime));
        assert_eq!(packed_map.entry_count(), expected_entries);
        let packed_bytes = packed_map.heap_bytes();

        if !support::listing() && filter.is_none() {
            eprintln!(
                "footprint regime={} payload={} input_n={n} stored_entries={expected_entries} \
                 frozen_inline_heap_bytes={frozen_bytes} packed_inline_heap_bytes={packed_bytes} \
                 out_of_line_bytes=0",
                regime.tag(),
                P::TAG
            );
        }

        let packed_name = format!(
            "interval.packed.{}.{}.n{n}.hit_{pct}.packed_map.get",
            regime.tag(),
            P::TAG
        );
        measure_filtered(filter, &packed_name, expected, || {
            eval_packed_get(black_box(&packed_map), black_box(queries.as_slice()))
        });
    }
}

fn main() {
    preflight_self_checks();
    let filter = active_filter();
    let mut evictor = ColdEvictor::from_env();
    emit_host_provenance(&evictor, filter.as_deref());
    support::header();

    // Full 11-cardinality x 5-hit-rate x 4-payload PROBE-PACKED-06 matrix + controls.
    run_gapped_payload_matrix::<()>(filter.as_deref(), &mut evictor, true, false);
    run_gapped_payload_matrix::<u32>(filter.as_deref(), &mut evictor, false, false);
    run_gapped_payload_matrix::<Payload64>(filter.as_deref(), &mut evictor, false, false);
    run_gapped_payload_matrix::<Payload256>(filter.as_deref(), &mut evictor, false, true);

    // Occupancy, equal-run coalescing, and skewed-gap controls on 64B and 256B payloads.
    run_occupancy_regime_sweep::<Payload64>(
        filter.as_deref(),
        Regime::DenseAdjacent,
        &SECONDARY_SIZES,
    );
    run_occupancy_regime_sweep::<Payload256>(
        filter.as_deref(),
        Regime::DenseAdjacent,
        &SECONDARY_SIZES,
    );
    run_occupancy_regime_sweep::<Payload64>(
        filter.as_deref(),
        Regime::CoalescedEqual,
        &COALESCE_SIZES,
    );
    run_occupancy_regime_sweep::<Payload256>(
        filter.as_deref(),
        Regime::CoalescedEqual,
        &COALESCE_SIZES,
    );
    run_occupancy_regime_sweep::<Payload64>(filter.as_deref(), Regime::SkewedGaps, &SKEWED_SIZES);
    run_occupancy_regime_sweep::<Payload256>(filter.as_deref(), Regime::SkewedGaps, &SKEWED_SIZES);
}
