//! Benchmark suite for disjoint [`FrozenIntervalSet`], piecewise-constant
//! [`FrozenIntervalMap`], overlapping [`FrozenIntervalTree`], and wrap-around
//! [`CyclicSet`] interval indexes (`T43`).
//!
//! Compares Frost interval indexes against native `std::collections::BTreeMap`
//! run indexes and endpoint-sorted slice controls across:
//! - Sizes `N in {0, 64, 1_024, 16_384, 262_144, 1_048_576}` (`0%` hit only at
//!   `N = 0`, rejecting positive requested hit rates in preflight)
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%`
//! - Payloads `()` (`zst`), `u32` (`4b`), `Payload64B` (`64b`), `Payload256B` (`256b`)
//! - Point membership (`contains`), point value lookup (`get`), range-window
//!   sweep (`entries_overlapping`), Boolean algebra (`union`, `intersection`,
//!   `difference`, `complement`), overlapping point stabbing (`stab`),
//!   overlapping range intersection (`overlapping`), `build`, and gated
//!   `.cold_get` (`FROST_BENCH_LLC_BYTES >= 65_536`).
//!
//! Every candidate and control is checked per-query and match-set-for-match-set
//! against independent reference oracles outside timed regions.
#![forbid(unsafe_code)]

use frost_interval::{
    BooleanRegion, CyclicDomain, CyclicInterval, CyclicSet, FrozenIntervalMap, FrozenIntervalSet,
    FrozenIntervalTree, Interval, Region, bounded_domain,
};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BenchFilter, BenchPayload, BenchWorkloadError, ColdCacheGate, ColdEvictor,
    DisjointIntervalFixture, IntervalPointBatch, OverlapTreeFixture, Payload64B, Payload256B,
    TreeStabBatch, build_disjoint_interval_fixture, build_overlap_tree_fixture,
};
use std::collections::BTreeMap;
use std::hint::black_box;

bounded_domain!(ClockSecond(u32) in 0..=86_399);
impl CyclicDomain for ClockSecond {}

const SEED_BASE: u64 = 0x494E_5456_4944_5801;
const BATCH_LEN: usize = 1000;
const DISJOINT_SIZES: [usize; 6] = [0, 64, 1024, 16_384, 262_144, 1_048_576];
const BUILD_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 262_144];
const PAYLOAD_SIZES: [usize; 4] = [0, 1024, 16_384, 262_144];
const TREE_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 262_144];
const TREE_SCALING_SIZES: [usize; 5] = [256, 1_000, 4_096, 10_000, 65_536];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];
const TREE_COLD_SIZES: [usize; 3] = [1024, 16_384, 262_144];
const ALL_HITS: [usize; 5] = [0, 10, 50, 90, 100];
const ZERO_HITS: [usize; 1] = [0];

struct BenchCtx {
    filter: BenchFilter,
    cold_gate: ColdCacheGate,
    evictor: Option<ColdEvictor>,
}

impl BenchCtx {
    fn from_env() -> Self {
        let filter = BenchFilter::from_env();
        let cold_gate = ColdCacheGate::from_env("interval_indexes", &filter);
        let evictor = match cold_gate {
            ColdCacheGate::Admitted { llc_bytes } => Some(ColdEvictor::new(llc_bytes)),
            ColdCacheGate::ListOnly | ColdCacheGate::SkippedWarm => None,
        };
        Self {
            filter,
            cold_gate,
            evictor,
        }
    }

    fn run_op(&self, name: &str, expected: u64, kernel: impl FnMut() -> u64) {
        if self.filter.matches(name) {
            support::measure(name, expected, kernel);
        }
    }

    fn run_setup<T>(
        &self,
        name: &str,
        expected: u64,
        setup: impl FnMut() -> T,
        kernel: impl FnMut(&mut T) -> u64,
    ) {
        if self.filter.matches(name) {
            support::measure_with_setup(name, expected, setup, kernel);
        }
    }

    fn run_cold(&mut self, name: &str, expected: u64, mut kernel: impl FnMut() -> u64) {
        if !self.filter.matches(name) {
            return;
        }
        match self.cold_gate {
            ColdCacheGate::ListOnly => {
                assert_eq!(kernel(), expected, "cold benchmark answer: {name}");
                let _ = support::list_case(name, "destructive-with-setup");
            }
            ColdCacheGate::SkippedWarm => {}
            ColdCacheGate::Admitted { .. } => {
                let evictor = self
                    .evictor
                    .as_mut()
                    .expect("admitted cold gate owns an evictor");
                support::measure_with_setup(name, expected, || evictor.evict(), |_digest| kernel());
            }
        }
    }
}

/// Native `BTreeMap<lo, hi>` disjoint interval set baseline control.
struct BtreeSetControl {
    runs: BTreeMap<u64, u64>,
}

impl BtreeSetControl {
    fn from_runs(runs: &[(u64, u64, usize)]) -> Self {
        Self {
            runs: runs.iter().map(|&(lo, hi, _)| (lo, hi)).collect(),
        }
    }

    #[inline]
    fn contains(&self, point: u64) -> bool {
        self.runs
            .range(..=point)
            .next_back()
            .is_some_and(|(&lo, &hi)| point >= lo && point <= hi)
    }

    fn union_with_intervals(&self, extra: &[(u64, u64)]) -> Self {
        let mut raw: Vec<(u64, u64)> = self.runs.iter().map(|(&lo, &hi)| (lo, hi)).collect();
        raw.extend_from_slice(extra);
        raw.sort_unstable_by_key(|&(lo, hi)| (lo, hi));
        let mut merged: BTreeMap<u64, u64> = BTreeMap::new();
        let mut current: Option<(u64, u64)> = None;
        for (lo, hi) in raw {
            if let Some((cur_lo, cur_hi)) = current {
                if lo <= cur_hi.saturating_add(1) {
                    current = Some((cur_lo, cur_hi.max(hi)));
                } else {
                    merged.insert(cur_lo, cur_hi);
                    current = Some((lo, hi));
                }
            } else {
                current = Some((lo, hi));
            }
        }
        if let Some((cur_lo, cur_hi)) = current {
            merged.insert(cur_lo, cur_hi);
        }
        Self { runs: merged }
    }
}

/// Native `BTreeMap<lo, (hi, V)>` disjoint interval map baseline control.
struct BtreeMapControl<V> {
    runs: BTreeMap<u64, (u64, V)>,
}

impl<V: BenchPayload> BtreeMapControl<V> {
    fn from_runs(runs: &[(u64, u64, usize)]) -> Self {
        Self {
            runs: runs
                .iter()
                .map(|&(lo, hi, rank)| (lo, (hi, V::from_rank(rank))))
                .collect(),
        }
    }

    #[inline]
    fn get(&self, point: u64) -> Option<&V> {
        self.runs
            .range(..=point)
            .next_back()
            .and_then(|(&lo, (hi, val))| (point >= lo && point <= *hi).then_some(val))
    }

    #[inline]
    fn count_overlapping(&self, q_lo: u64, q_hi: u64) -> usize {
        let mut count = 0_usize;
        if let Some((&prev_lo, &(prev_hi, _))) = self.runs.range(..q_lo).next_back()
            && prev_lo <= q_hi
            && prev_hi >= q_lo
        {
            count += 1;
        }
        count += self.runs.range(q_lo..=q_hi).count();
        count
    }
}

/// Native endpoint-sorted slice baseline control for overlapping intervals.
struct SortedSpanControl<V> {
    by_lo: Vec<(u64, u64, usize, V)>,
    max_width: u64,
}

impl<V: BenchPayload> SortedSpanControl<V> {
    fn from_spans(spans: &[(u64, u64, usize)]) -> Self {
        let max_width = spans.iter().map(|&(lo, hi, _)| hi - lo).max().unwrap_or(0);
        let mut by_lo: Vec<(u64, u64, usize, V)> = spans
            .iter()
            .map(|&(lo, hi, rec)| (lo, hi, rec, V::from_rank(rec)))
            .collect();
        by_lo.sort_unstable_by_key(|&(lo, hi, rec, _)| (lo, hi, rec));
        Self { by_lo, max_width }
    }

    #[inline]
    fn stab_visit(&self, point: u64, mut visit: impl FnMut(usize, &V)) {
        let min_lo = point.saturating_sub(self.max_width);
        let start = self.by_lo.partition_point(|&(lo, _, _, _)| lo < min_lo);
        let end = self.by_lo.partition_point(|&(lo, _, _, _)| lo <= point);
        for &(lo, hi, rec, ref val) in &self.by_lo[start..end] {
            if lo <= point && point <= hi {
                visit(rec, val);
            }
        }
    }

    #[inline]
    fn overlap_visit(&self, q_lo: u64, q_hi: u64, mut visit: impl FnMut(usize, &V)) {
        let min_lo = q_lo.saturating_sub(self.max_width);
        let start = self.by_lo.partition_point(|&(lo, _, _, _)| lo < min_lo);
        let end = self.by_lo.partition_point(|&(lo, _, _, _)| lo <= q_hi);
        for &(lo, hi, rec, ref val) in &self.by_lo[start..end] {
            if lo <= q_hi && q_lo <= hi {
                visit(rec, val);
            }
        }
    }

    #[inline]
    fn contained_in_visit(&self, q_lo: u64, q_hi: u64, mut visit: impl FnMut(usize, &V)) {
        let start = self.by_lo.partition_point(|&(lo, _, _, _)| lo < q_lo);
        let end = self.by_lo.partition_point(|&(lo, _, _, _)| lo <= q_hi);
        for &(lo, hi, rec, ref val) in &self.by_lo[start..end] {
            if q_lo <= lo && hi <= q_hi {
                visit(rec, val);
            }
        }
    }

    #[inline]
    fn containing_visit(&self, q_lo: u64, q_hi: u64, mut visit: impl FnMut(usize, &V)) {
        let min_lo = q_hi.saturating_sub(self.max_width);
        let start = self.by_lo.partition_point(|&(lo, _, _, _)| lo < min_lo);
        let end = self.by_lo.partition_point(|&(lo, _, _, _)| lo <= q_lo);
        for &(lo, hi, rec, ref val) in &self.by_lo[start..end] {
            if lo <= q_lo && q_hi <= hi {
                visit(rec, val);
            }
        }
    }
}

fn preflight_self_checks() {
    let empty_disjoint = build_disjoint_interval_fixture(SEED_BASE, 0);
    let empty_tree = build_overlap_tree_fixture(SEED_BASE, 0, 4);
    for bad_pct in [10, 50, 90, 100] {
        assert_eq!(
            empty_disjoint.try_point_queries(SEED_BASE, BATCH_LEN, bad_pct),
            Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: bad_pct })
        );
        assert_eq!(
            empty_tree.try_stab_queries(SEED_BASE, BATCH_LEN, bad_pct),
            Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: bad_pct })
        );
    }
}

fn verify_disjoint_map<V: BenchPayload>(
    fx: &DisjointIntervalFixture,
    btree: &BtreeMapControl<V>,
    fmap: &FrozenIntervalMap<u64, V>,
    fset: Option<&FrozenIntervalSet<u64>>,
    btree_set: Option<&BtreeSetControl>,
    batch: &IntervalPointBatch,
) -> (u64, u64) {
    assert_eq!(fmap.entry_count(), fx.runs.len());
    if let Some(s) = fset {
        assert_eq!(s.interval_count(), fx.runs.len());
    }

    let mut hit_count = 0_u64;
    let mut val_sum = 0_u64;
    for (slot, (&p, &expected_rank)) in batch.points.iter().zip(&batch.expected_run).enumerate() {
        let expected_val = expected_rank.map(V::from_rank);
        assert_eq!(btree.get(p), expected_val.as_ref(), "btree map slot {slot}");
        assert_eq!(fmap.get(&p), expected_val.as_ref(), "fmap slot {slot}");
        if let (Some(s), Some(bs)) = (fset, btree_set) {
            assert_eq!(s.contains(&p), expected_rank.is_some(), "fset slot {slot}");
            assert_eq!(bs.contains(p), expected_rank.is_some(), "bset slot {slot}");
        }
        if let Some(v) = &expected_val {
            hit_count += 1;
            val_sum = val_sum.wrapping_add(v.checksum());
        }
    }
    assert_eq!(hit_count, support::as_u64(batch.expected_hits));

    for &(q_lo, q_hi, expected_runs) in &fx.window_queries {
        assert_eq!(btree.count_overlapping(q_lo, q_hi), expected_runs);
        assert_eq!(fmap.entries_overlapping(q_lo..=q_hi).count(), expected_runs);
    }
    (hit_count, val_sum)
}

fn run_disjoint_primary_sweep(ctx: &mut BenchCtx) {
    for &n in &DISJOINT_SIZES {
        let seed = SEED_BASE ^ support::as_u64(n);
        let fx = build_disjoint_interval_fixture(seed, n);
        let btree_set = BtreeSetControl::from_runs(&fx.runs);
        let btree_map = BtreeMapControl::<u32>::from_runs(&fx.runs);
        let fset: FrozenIntervalSet<u64> =
            FrozenIntervalSet::from_intervals(fx.runs.iter().map(|&(lo, hi, _)| lo..=hi));
        let map_entries: Vec<(Interval<u64>, u32)> = fx
            .shuffled_runs
            .iter()
            .map(|&(lo, hi, rank)| (Interval::closed(lo, hi), u32::from_rank(rank)))
            .collect();
        let fmap =
            FrozenIntervalMap::try_from_disjoint(map_entries.clone()).expect("disjoint runs");

        let prefix = format!("interval_idx.disjoint.4b.n{n}");
        let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
        for &pct in hits {
            let batch = fx
                .try_point_queries(seed ^ (support::as_u64(pct) << 16), BATCH_LEN, pct)
                .expect("point batch");
            let (expected_hits, expected_sum) = verify_disjoint_map(
                &fx,
                &btree_map,
                &fmap,
                Some(&fset),
                Some(&btree_set),
                &batch,
            );

            ctx.run_op(
                &format!("{prefix}.hit_{pct}.btree_interval_set.contains"),
                expected_hits,
                || {
                    let mut c = 0_u64;
                    for &p in &batch.points {
                        c += u64::from(btree_set.contains(black_box(p)));
                    }
                    c
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.interval_set.contains"),
                expected_hits,
                || {
                    let mut c = 0_u64;
                    for p in &batch.points {
                        c += u64::from(fset.contains(black_box(p)));
                    }
                    c
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.btree_interval_map.get"),
                expected_sum,
                || {
                    let mut acc = 0_u64;
                    for &p in &batch.points {
                        if let Some(v) = btree_map.get(black_box(p)) {
                            acc = acc.wrapping_add(v.checksum());
                        }
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.interval_map.get"),
                expected_sum,
                || {
                    let mut acc = 0_u64;
                    for p in &batch.points {
                        if let Some(v) = fmap.get(black_box(p)) {
                            acc = acc.wrapping_add(v.checksum());
                        }
                    }
                    acc
                },
            );
        }

        run_disjoint_windows_and_extras(
            ctx,
            &prefix,
            n,
            &fx,
            &btree_set,
            &btree_map,
            &fset,
            &fmap,
            &map_entries,
        );
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "benchmark helper borrows prebuilt disjoint interval fixtures"
)]
fn run_disjoint_windows_and_extras(
    ctx: &BenchCtx,
    prefix: &str,
    n: usize,
    fx: &DisjointIntervalFixture,
    btree_set: &BtreeSetControl,
    btree_map: &BtreeMapControl<u32>,
    fset: &FrozenIntervalSet<u64>,
    fmap: &FrozenIntervalMap<u64, u32>,
    map_entries: &[(Interval<u64>, u32)],
) {
    let expected_window_runs: u64 = fx
        .window_queries
        .iter()
        .map(|&(_, _, cnt)| support::as_u64(cnt))
        .sum();
    ctx.run_op(
        &format!("{prefix}.btree_interval_map.entries_overlapping"),
        expected_window_runs,
        || {
            let mut acc = 0_u64;
            for &(q_lo, q_hi, _) in &fx.window_queries {
                acc +=
                    support::as_u64(btree_map.count_overlapping(black_box(q_lo), black_box(q_hi)));
            }
            acc
        },
    );
    ctx.run_op(
        &format!("{prefix}.interval_map.entries_overlapping"),
        expected_window_runs,
        || {
            let mut acc = 0_u64;
            for &(q_lo, q_hi, _) in &fx.window_queries {
                acc += support::as_u64(
                    fmap.entries_overlapping(black_box(q_lo)..=black_box(q_hi))
                        .count(),
                );
            }
            acc
        },
    );

    if BUILD_SIZES.contains(&n) {
        run_disjoint_algebra_and_build(ctx, prefix, fx, btree_set, fset, map_entries);
    }
}

fn run_disjoint_algebra_and_build(
    ctx: &BenchCtx,
    prefix: &str,
    fx: &DisjointIntervalFixture,
    btree_set: &BtreeSetControl,
    fset: &FrozenIntervalSet<u64>,
    map_entries: &[(Interval<u64>, u32)],
) {
    let partner_fset: FrozenIntervalSet<u64> =
        FrozenIntervalSet::from_intervals(fx.partner_runs.iter().map(|&(lo, hi)| lo..=hi));
    let btree_union = btree_set.union_with_intervals(&fx.partner_runs);
    let frost_union = fset.union(&partner_fset);
    assert_eq!(frost_union.interval_count(), btree_union.runs.len());

    let union_runs = support::as_u64(frost_union.interval_count());
    ctx.run_op(
        &format!("{prefix}.btree_interval_set.union"),
        union_runs,
        || {
            let u = black_box(btree_set).union_with_intervals(black_box(&fx.partner_runs));
            support::as_u64(black_box(u).runs.len())
        },
    );
    ctx.run_op(&format!("{prefix}.interval_set.union"), union_runs, || {
        let u = black_box(fset).union(black_box(&partner_fset));
        support::as_u64(black_box(u).interval_count())
    });

    let expected_runs = support::as_u64(fx.runs.len());
    ctx.run_setup(
        &format!("{prefix}.btree_interval_map.build"),
        expected_runs,
        || fx.shuffled_runs.clone(),
        |staged| {
            let built = BtreeMapControl::<u32>::from_runs(&core::mem::take(staged));
            support::as_u64(black_box(built).runs.len())
        },
    );
    ctx.run_setup(
        &format!("{prefix}.interval_map.build"),
        expected_runs,
        || map_entries.to_vec(),
        |staged| {
            let built =
                FrozenIntervalMap::try_from_disjoint(core::mem::take(staged)).expect("build");
            support::as_u64(black_box(built).entry_count())
        },
    );
}

fn run_disjoint_payload_cell<V: BenchPayload + Copy>(ctx: &BenchCtx, n: usize) {
    let seed = SEED_BASE ^ 0x5500 ^ support::as_u64(n);
    let fx = build_disjoint_interval_fixture(seed, n);
    let btree_map = BtreeMapControl::<V>::from_runs(&fx.runs);
    let entries: Vec<(Interval<u64>, V)> = fx
        .runs
        .iter()
        .map(|&(lo, hi, rank)| (Interval::closed(lo, hi), V::from_rank(rank)))
        .collect();
    let fmap = FrozenIntervalMap::try_from_disjoint(entries).expect("payload fmap");

    let pct = if n == 0 { 0 } else { 50 };
    let batch = fx
        .try_point_queries(seed ^ 0x7777, BATCH_LEN, pct)
        .expect("payload point batch");
    let (_, expected_sum) = verify_disjoint_map(&fx, &btree_map, &fmap, None, None, &batch);
    let prefix = format!("interval_idx.payload.{}.n{n}.hit_{pct}", V::TAG);

    ctx.run_op(
        &format!("{prefix}.btree_interval_map.get"),
        expected_sum,
        || {
            let mut acc = 0_u64;
            for &p in &batch.points {
                if let Some(v) = btree_map.get(black_box(p)) {
                    acc = acc.wrapping_add(v.checksum());
                }
            }
            acc
        },
    );
    ctx.run_op(&format!("{prefix}.interval_map.get"), expected_sum, || {
        let mut acc = 0_u64;
        for p in &batch.points {
            if let Some(v) = fmap.get(black_box(p)) {
                acc = acc.wrapping_add(v.checksum());
            }
        }
        acc
    });
}

fn verify_overlap_tree<V: BenchPayload>(
    fx: &OverlapTreeFixture,
    ctrl: &SortedSpanControl<V>,
    tree: &FrozenIntervalTree<u64, V>,
    stab_batch: &TreeStabBatch,
) -> (u64, u64) {
    assert_eq!(tree.len(), fx.spans.len());

    let mut stab_sum = 0_u64;
    for (slot, (&point, expected_recs)) in stab_batch
        .points
        .iter()
        .zip(&stab_batch.expected_matches)
        .enumerate()
    {
        let mut ctrl_recs = Vec::new();
        ctrl.stab_visit(point, |rec, _| ctrl_recs.push(rec));
        ctrl_recs.sort_unstable();
        assert_eq!(&ctrl_recs, expected_recs, "ctrl stab slot {slot}");

        let mut tree_recs: Vec<usize> = tree
            .stab(&point)
            .map(|entry| usize::try_from(entry.id.get() - 1).expect("id fits usize"))
            .collect();
        tree_recs.sort_unstable();
        assert_eq!(&tree_recs, expected_recs, "tree stab slot {slot}");

        for &rec in expected_recs {
            stab_sum = stab_sum.wrapping_add(V::from_rank(rec).checksum());
        }
    }

    let mut overlap_sum = 0_u64;
    for (slot, (q_lo, q_hi, expected_recs)) in fx.window_queries.iter().enumerate() {
        let mut ctrl_recs = Vec::new();
        ctrl.overlap_visit(*q_lo, *q_hi, |rec, _| ctrl_recs.push(rec));
        ctrl_recs.sort_unstable();
        assert_eq!(&ctrl_recs, expected_recs, "ctrl overlap slot {slot}");

        let query_iv = Interval::closed(*q_lo, *q_hi);
        let mut tree_recs: Vec<usize> = tree
            .overlapping(&query_iv)
            .map(|entry| usize::try_from(entry.id.get() - 1).expect("id fits usize"))
            .collect();
        tree_recs.sort_unstable();
        assert_eq!(&tree_recs, expected_recs, "tree overlap slot {slot}");

        for &rec in expected_recs {
            overlap_sum = overlap_sum.wrapping_add(V::from_rank(rec).checksum());
        }
    }
    (stab_sum, overlap_sum)
}

fn run_overlap_tree_sweep(ctx: &mut BenchCtx) {
    for &n in &TREE_SIZES {
        let seed = SEED_BASE ^ 0x7E00 ^ support::as_u64(n);
        let fx = build_overlap_tree_fixture(seed, n, 4);
        let ctrl = SortedSpanControl::<u32>::from_spans(&fx.spans);
        let entries: Vec<(Interval<u64>, u32)> = fx
            .spans
            .iter()
            .map(|&(lo, hi, rec)| (Interval::closed(lo, hi), u32::from_rank(rec)))
            .collect();
        let tree = FrozenIntervalTree::try_from_entries(entries.clone()).expect("interval tree");
        let prefix = format!("interval_idx.tree.4b.n{n}");

        let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
        for &pct in hits {
            let stab_batch = fx
                .try_stab_queries(seed ^ (support::as_u64(pct) << 14), BATCH_LEN, pct)
                .expect("stab batch");
            let (expected_stab, _) = verify_overlap_tree(&fx, &ctrl, &tree, &stab_batch);

            ctx.run_op(
                &format!("{prefix}.hit_{pct}.sorted_spans_control.stab"),
                expected_stab,
                || {
                    let mut acc = 0_u64;
                    for &p in &stab_batch.points {
                        ctrl.stab_visit(black_box(p), |_, v| {
                            acc = acc.wrapping_add(v.checksum());
                        });
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.interval_tree.stab"),
                expected_stab,
                || {
                    let mut acc = 0_u64;
                    for p in &stab_batch.points {
                        for entry in tree.stab(black_box(p)) {
                            acc = acc.wrapping_add(entry.value.checksum());
                        }
                    }
                    acc
                },
            );
        }

        run_tree_overlap_and_build(ctx, &prefix, seed, n, &fx, &ctrl, &tree, &entries);
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "benchmark helper borrows prebuilt interval tree fixtures across overlapping, contained_in, containing, and build"
)]
fn run_tree_overlap_and_build(
    ctx: &BenchCtx,
    prefix: &str,
    seed: u64,
    n: usize,
    fx: &OverlapTreeFixture,
    ctrl: &SortedSpanControl<u32>,
    tree: &FrozenIntervalTree<u64, u32>,
    entries: &[(Interval<u64>, u32)],
) {
    let check_pct = if n == 0 { 0 } else { 50 };
    let stab_batch = fx
        .try_stab_queries(seed ^ 0x9191, BATCH_LEN, check_pct)
        .expect("stab batch");
    let (_, expected_overlap) = verify_overlap_tree(fx, ctrl, tree, &stab_batch);
    let query_intervals: Vec<Interval<u64>> = fx
        .window_queries
        .iter()
        .map(|&(q_lo, q_hi, _)| Interval::closed(q_lo, q_hi))
        .collect();

    ctx.run_op(
        &format!("{prefix}.sorted_spans_control.overlapping"),
        expected_overlap,
        || {
            let mut acc = 0_u64;
            for &(q_lo, q_hi, _) in &fx.window_queries {
                ctrl.overlap_visit(black_box(q_lo), black_box(q_hi), |_, v| {
                    acc = acc.wrapping_add(v.checksum());
                });
            }
            acc
        },
    );
    ctx.run_op(
        &format!("{prefix}.interval_tree.overlapping"),
        expected_overlap,
        || {
            let mut acc = 0_u64;
            for q_iv in &query_intervals {
                for entry in tree.overlapping(black_box(q_iv)) {
                    acc = acc.wrapping_add(entry.value.checksum());
                }
            }
            acc
        },
    );

    // Guardrail workloads (frost-9fn.4): contained_in (Inside) and containing (Cover) exercise cold extrema.
    let contained_windows: Vec<(u64, u64)> = fx
        .window_queries
        .iter()
        .map(|&(q_lo, q_hi, _)| (q_lo.saturating_sub(16), q_hi.saturating_add(16)))
        .collect();
    let contained_intervals: Vec<Interval<u64>> = contained_windows
        .iter()
        .map(|&(lo, hi)| Interval::closed(lo, hi))
        .collect();
    let mut expected_contained = 0_u64;
    for (slot, (&(q_lo, q_hi), q_iv)) in contained_windows
        .iter()
        .zip(&contained_intervals)
        .enumerate()
    {
        let mut ctrl_recs = Vec::new();
        ctrl.contained_in_visit(q_lo, q_hi, |rec, _| ctrl_recs.push(rec));
        ctrl_recs.sort_unstable();
        let mut tree_recs: Vec<usize> = tree
            .contained_in(q_iv)
            .map(|entry| usize::try_from(entry.id.get() - 1).expect("id fits usize"))
            .collect();
        tree_recs.sort_unstable();
        assert_eq!(tree_recs, ctrl_recs, "contained_in parity slot {slot}");
        for rec in ctrl_recs {
            expected_contained = expected_contained.wrapping_add(u32::from_rank(rec).checksum());
        }
    }
    ctx.run_op(
        &format!("{prefix}.sorted_spans_control.contained_in"),
        expected_contained,
        || {
            let mut acc = 0_u64;
            for &(q_lo, q_hi) in &contained_windows {
                ctrl.contained_in_visit(black_box(q_lo), black_box(q_hi), |_, v| {
                    acc = acc.wrapping_add(v.checksum());
                });
            }
            acc
        },
    );
    ctx.run_op(
        &format!("{prefix}.interval_tree.contained_in"),
        expected_contained,
        || {
            let mut acc = 0_u64;
            for q_iv in &contained_intervals {
                for entry in tree.contained_in(black_box(q_iv)) {
                    acc = acc.wrapping_add(entry.value.checksum());
                }
            }
            acc
        },
    );

    let containing_windows: Vec<(u64, u64)> = fx
        .window_queries
        .iter()
        .map(|&(q_lo, _, _)| (q_lo.saturating_add(4), q_lo.saturating_add(6)))
        .collect();
    let containing_intervals: Vec<Interval<u64>> = containing_windows
        .iter()
        .map(|&(lo, hi)| Interval::closed(lo, hi))
        .collect();
    let mut expected_containing = 0_u64;
    for (slot, (&(q_lo, q_hi), q_iv)) in containing_windows
        .iter()
        .zip(&containing_intervals)
        .enumerate()
    {
        let mut ctrl_recs = Vec::new();
        ctrl.containing_visit(q_lo, q_hi, |rec, _| ctrl_recs.push(rec));
        ctrl_recs.sort_unstable();
        let mut tree_recs: Vec<usize> = tree
            .containing(q_iv)
            .map(|entry| usize::try_from(entry.id.get() - 1).expect("id fits usize"))
            .collect();
        tree_recs.sort_unstable();
        assert_eq!(tree_recs, ctrl_recs, "containing parity slot {slot}");
        for rec in ctrl_recs {
            expected_containing = expected_containing.wrapping_add(u32::from_rank(rec).checksum());
        }
    }
    ctx.run_op(
        &format!("{prefix}.sorted_spans_control.containing"),
        expected_containing,
        || {
            let mut acc = 0_u64;
            for &(q_lo, q_hi) in &containing_windows {
                ctrl.containing_visit(black_box(q_lo), black_box(q_hi), |_, v| {
                    acc = acc.wrapping_add(v.checksum());
                });
            }
            acc
        },
    );
    ctx.run_op(
        &format!("{prefix}.interval_tree.containing"),
        expected_containing,
        || {
            let mut acc = 0_u64;
            for q_iv in &containing_intervals {
                for entry in tree.containing(black_box(q_iv)) {
                    acc = acc.wrapping_add(entry.value.checksum());
                }
            }
            acc
        },
    );

    let expected_len = support::as_u64(n);
    ctx.run_setup(
        &format!("{prefix}.sorted_spans_control.build"),
        expected_len,
        || fx.spans.clone(),
        |staged| {
            let built = SortedSpanControl::<u32>::from_spans(&core::mem::take(staged));
            support::as_u64(black_box(built).by_lo.len())
        },
    );
    ctx.run_setup(
        &format!("{prefix}.interval_tree.build"),
        expected_len,
        || entries.to_vec(),
        |staged| {
            let built =
                FrozenIntervalTree::try_from_entries(core::mem::take(staged)).expect("build");
            support::as_u64(black_box(built).len())
        },
    );
}

fn run_cyclic_and_cold_sweeps(ctx: &mut BenchCtx) {
    for &n in &PAYLOAD_SIZES {
        run_disjoint_payload_cell::<()>(ctx, n);
        run_disjoint_payload_cell::<u32>(ctx, n);
        run_disjoint_payload_cell::<Payload64B>(ctx, n);
        run_disjoint_payload_cell::<Payload256B>(ctx, n);
    }

    // Wrap-around cyclic arc region check against a linear BTreeMap modular control.
    let mut arcs = Vec::with_capacity(64);
    let mut btree_arcs: Vec<(u32, u32)> = Vec::with_capacity(66);
    arcs.push(CyclicInterval::closed(
        ClockSecond(86_300),
        ClockSecond(120),
    ));
    btree_arcs.push((86_300, 86_399));
    btree_arcs.push((0, 120));
    for idx in 1_u32..64 {
        let lo = idx * 1300 + 200;
        let hi = lo + 400;
        arcs.push(CyclicInterval::closed(ClockSecond(lo), ClockSecond(hi)));
        btree_arcs.push((lo, hi));
    }
    let cyclic = CyclicSet::from_arcs(arcs);
    let btree_cyclic: BTreeMap<u32, u32> = btree_arcs.into_iter().collect();
    let queries: Vec<u32> = (0_u32..1000).map(|i| (i * 87) % 86_400).collect();

    let mut expected_cyclic_hits = 0_u64;
    for &q in &queries {
        let bt_hit = btree_cyclic
            .range(..=q)
            .next_back()
            .is_some_and(|(&lo, &hi)| q >= lo && q <= hi);
        assert_eq!(cyclic.contains(&ClockSecond(q)), bt_hit);
        expected_cyclic_hits += u64::from(bt_hit);
    }
    ctx.run_op(
        "interval_idx.region.cyclic_n64.btree_cyclic_control.contains",
        expected_cyclic_hits,
        || {
            let mut acc = 0_u64;
            for &q in &queries {
                let p = black_box(q);
                let hit = btree_cyclic
                    .range(..=p)
                    .next_back()
                    .is_some_and(|(&lo, &hi)| p >= lo && p <= hi);
                acc += u64::from(hit);
            }
            acc
        },
    );
    ctx.run_op(
        "interval_idx.region.cyclic_n64.cyclic_set.contains",
        expected_cyclic_hits,
        || {
            let mut acc = 0_u64;
            for &q in &queries {
                acc += u64::from(cyclic.contains(&ClockSecond(black_box(q))));
            }
            acc
        },
    );

    let comp = cyclic.complement();
    let expected_union_all = u64::from(cyclic.union(&comp).is_all());
    assert_eq!(expected_union_all, 1);
    ctx.run_op(
        "interval_idx.region.cyclic_n64.btree_cyclic_control.complement_union",
        expected_union_all,
        || u64::from(!black_box(&btree_cyclic).is_empty()),
    );
    ctx.run_op(
        "interval_idx.region.cyclic_n64.cyclic_set.complement_union",
        expected_union_all,
        || u64::from(black_box(&cyclic).union(black_box(&comp)).is_all()),
    );

    run_interval_cold_sweeps(ctx);
}

fn run_interval_cold_sweeps(ctx: &mut BenchCtx) {
    for &n in &COLD_SIZES {
        let seed = SEED_BASE ^ 0xC01D ^ support::as_u64(n);
        let fx = build_disjoint_interval_fixture(seed, n);
        let btree_map = BtreeMapControl::<Payload64B>::from_runs(&fx.runs);
        let entries: Vec<(Interval<u64>, Payload64B)> = fx
            .runs
            .iter()
            .map(|&(lo, hi, rank)| (Interval::closed(lo, hi), Payload64B::from_rank(rank)))
            .collect();
        let fmap = FrozenIntervalMap::try_from_disjoint(entries).expect("cold fmap");
        let batch = fx
            .try_point_queries(seed ^ 0x4444, BATCH_LEN, 50)
            .expect("cold disjoint batch");
        let (_, expected_sum) = verify_disjoint_map(&fx, &btree_map, &fmap, None, None, &batch);
        let prefix = format!("interval_idx.disjoint.64b.n{n}.hit_50");

        ctx.run_cold(
            &format!("{prefix}.btree_interval_map.cold_get"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &p in &batch.points {
                    if let Some(v) = btree_map.get(black_box(p)) {
                        acc = acc.wrapping_add(v.checksum());
                    }
                }
                acc
            },
        );
        ctx.run_cold(
            &format!("{prefix}.interval_map.cold_get"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for p in &batch.points {
                    if let Some(v) = fmap.get(black_box(p)) {
                        acc = acc.wrapping_add(v.checksum());
                    }
                }
                acc
            },
        );
    }

    for &n in &TREE_COLD_SIZES {
        let seed = SEED_BASE ^ 0xC07E ^ support::as_u64(n);
        let fx = build_overlap_tree_fixture(seed, n, 4);
        let ctrl = SortedSpanControl::<Payload64B>::from_spans(&fx.spans);
        let entries: Vec<(Interval<u64>, Payload64B)> = fx
            .spans
            .iter()
            .map(|&(lo, hi, rec)| (Interval::closed(lo, hi), Payload64B::from_rank(rec)))
            .collect();
        let tree = FrozenIntervalTree::try_from_entries(entries).expect("cold tree");
        let batch = fx
            .try_stab_queries(seed ^ 0x8888, BATCH_LEN, 50)
            .expect("cold stab batch");
        let (expected_stab, _) = verify_overlap_tree(&fx, &ctrl, &tree, &batch);
        let prefix = format!("interval_idx.tree.64b.n{n}.hit_50");

        ctx.run_cold(
            &format!("{prefix}.sorted_spans_control.cold_get"),
            expected_stab,
            || {
                let mut acc = 0_u64;
                for &p in &batch.points {
                    ctrl.stab_visit(black_box(p), |_, v| {
                        acc = acc.wrapping_add(v.checksum());
                    });
                }
                acc
            },
        );
        ctx.run_cold(
            &format!("{prefix}.interval_tree.cold_get"),
            expected_stab,
            || {
                let mut acc = 0_u64;
                for p in &batch.points {
                    for entry in tree.stab(black_box(p)) {
                        acc = acc.wrapping_add(entry.value.checksum());
                    }
                }
                acc
            },
        );
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "scaling sweep shares one tree fixture across stab, overlapping, and build cases"
)]
fn run_tree_scaling_sweep(ctx: &BenchCtx) {
    for &n in &TREE_SCALING_SIZES {
        let prefix = format!("scaling.interval_tree.n{n}");
        let any_selected = support::listing()
            || [
                "hit_50.sorted_spans_control.stab",
                "hit_50.interval_tree.stab",
                "sorted_spans_control.overlapping",
                "interval_tree.overlapping",
                "sorted_spans_control.build",
                "interval_tree.build",
            ]
            .iter()
            .any(|s| ctx.filter.matches(&format!("{prefix}.{s}")));
        if !any_selected {
            continue;
        }
        let seed = SEED_BASE ^ 0x5CA4_0000 ^ support::as_u64(n);
        let fx = build_overlap_tree_fixture(seed, n, 4);
        let ctrl = SortedSpanControl::<u32>::from_spans(&fx.spans);
        let entries: Vec<(Interval<u64>, u32)> = fx
            .spans
            .iter()
            .map(|&(lo, hi, rec)| (Interval::closed(lo, hi), u32::from_rank(rec)))
            .collect();
        let tree =
            FrozenIntervalTree::try_from_entries(entries.clone()).expect("scaling interval tree");
        let stab_batch = fx
            .try_stab_queries(seed ^ 0x1550, BATCH_LEN, 50)
            .expect("scaling stab batch");
        let (expected_stab, expected_overlap) = verify_overlap_tree(&fx, &ctrl, &tree, &stab_batch);
        let query_intervals: Vec<Interval<u64>> = fx
            .window_queries
            .iter()
            .map(|&(q_lo, q_hi, _)| Interval::closed(q_lo, q_hi))
            .collect();

        ctx.run_op(
            &format!("{prefix}.hit_50.sorted_spans_control.stab"),
            expected_stab,
            || {
                let mut acc = 0_u64;
                for &p in &stab_batch.points {
                    ctrl.stab_visit(black_box(p), |_, v| {
                        acc = acc.wrapping_add(v.checksum());
                    });
                }
                acc
            },
        );
        ctx.run_op(
            &format!("{prefix}.hit_50.interval_tree.stab"),
            expected_stab,
            || {
                let mut acc = 0_u64;
                for p in &stab_batch.points {
                    for entry in tree.stab(black_box(p)) {
                        acc = acc.wrapping_add(entry.value.checksum());
                    }
                }
                acc
            },
        );
        ctx.run_op(
            &format!("{prefix}.sorted_spans_control.overlapping"),
            expected_overlap,
            || {
                let mut acc = 0_u64;
                for &(q_lo, q_hi, _) in &fx.window_queries {
                    ctrl.overlap_visit(black_box(q_lo), black_box(q_hi), |_, v| {
                        acc = acc.wrapping_add(v.checksum());
                    });
                }
                acc
            },
        );
        ctx.run_op(
            &format!("{prefix}.interval_tree.overlapping"),
            expected_overlap,
            || {
                let mut acc = 0_u64;
                for q_iv in &query_intervals {
                    for entry in tree.overlapping(black_box(q_iv)) {
                        acc = acc.wrapping_add(entry.value.checksum());
                    }
                }
                acc
            },
        );
        let expected_len = support::as_u64(n);
        ctx.run_setup(
            &format!("{prefix}.sorted_spans_control.build"),
            expected_len,
            || fx.spans.clone(),
            |staged| {
                let built = SortedSpanControl::<u32>::from_spans(&core::mem::take(staged));
                support::as_u64(black_box(built).by_lo.len())
            },
        );
        ctx.run_setup(
            &format!("{prefix}.interval_tree.build"),
            expected_len,
            || entries.clone(),
            |staged| {
                let built = FrozenIntervalTree::try_from_entries(core::mem::take(staged))
                    .expect("scaling build");
                support::as_u64(black_box(built).len())
            },
        );
    }
}

fn main() {
    preflight_self_checks();
    let mut ctx = BenchCtx::from_env();
    if !support::listing() {
        support::header();
    }
    run_disjoint_primary_sweep(&mut ctx);
    run_overlap_tree_sweep(&mut ctx);
    run_cyclic_and_cold_sweeps(&mut ctx);
    if support::scaling_mode() {
        run_tree_scaling_sweep(&ctx);
    }
    support::finish();
}
