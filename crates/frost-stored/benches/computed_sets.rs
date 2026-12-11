//! Normal computed-set substrate benchmark suite (`ADR-0026`).
//!
//! Compares:
//! 1. [`DeltaOverlay`](frost::computed::DeltaOverlay) point reads, ordered
//!    scans, batch delta application, zero-copy stacked overlays, and
//!    compaction against cloning/rebuilding full [`FrozenOrderedSet`] and
//!    `std::collections::BTreeSet` baselines.
//! 2. [`KnownSetView`](frost::computed::KnownSetView) and
//!    [`ComputedSetPlan`](frost::computed::ComputedSetPlan) audited `REWRITE-*`
//!    short-circuits against unoptimized [`SetView`] / [`ComputedSetPlan`] and
//!    `BTreeSet` baselines across `N in {64, 4_096}` (quick smoke mode:
//!    `N = 64`).
//!
//! Timing scope:
//! - Lookup, iteration, and cardinality cases (`operation`): warm-cache
//!   operation timing only; fixture build, overlay/plan construction, query
//!   batch generation, and exact oracle verification stay outside timing.
//! - Delta application and compaction cases (`destructive-with-setup`):
//!   per-invocation base/event setup and final output drop stay outside timing
//!   via `measure_with_setup_output`; internal allocations and mutations inside
//!   each timed operation remain included.
#![forbid(unsafe_code)]

extern crate frost_stored as frost;

use frost::computed::{
    ComputedPlanBuilder, DeltaOverlay, KnownSetView, ObservationProfile, PairRelation, SetEvent,
};
use frost::family::{FrozenOrderedSet, MutableOrderedSet};
use frost::set_view::view;
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::try_build_query_batch;
use std::collections::BTreeSet;
use std::hint::black_box;

const SEED_BASE: u64 = 0x4652_4f53_5436_4133;
const ALL_SIZES: [usize; 2] = [64, 4_096];
const QUICK_SIZES: [usize; 1] = [64];
const QUERY_BATCH_LEN: usize = 256;

const CASE_SUFFIXES: [&str; 22] = [
    "overlay.apply_batch",
    "frozen_clone.apply_batch",
    "std.apply_batch",
    "overlay.lookup.hit_50",
    "frozen_clone.lookup.hit_50",
    "std.lookup.hit_50",
    "overlay.iter",
    "frozen_clone.iter",
    "std.iter",
    "overlay_stacked.lookup.hit_50",
    "std_stacked.lookup.hit_50",
    "overlay.compact",
    "std.compact",
    "known.disjoint_inter_count",
    "view.disjoint_inter_count",
    "std.disjoint_inter_count",
    "known.subset_diff_count",
    "view.subset_diff_count",
    "std.subset_diff_count",
    "plan.rewrite_chain_contains",
    "unopt.rewrite_chain_contains",
    "std.rewrite_chain_contains",
];

fn size_selected(n: usize) -> bool {
    if support::listing() {
        return true;
    }
    CASE_SUFFIXES
        .iter()
        .any(|suffix| support::matches_filter(&format!("normal.computed_sets.n{n}.{suffix}")))
}

fn sum_u64<'a>(iter: impl Iterator<Item = &'a u64>) -> u64 {
    iter.fold(0_u64, |acc, &k| acc.wrapping_add(k))
}

fn make_delta_batch(n: u64) -> Vec<(u64, SetEvent<u64>)> {
    // 16 contiguous events: 6 deletes, 2 delete+re-inserts, 6 new inserts.
    let stride = (n / 8).max(1);
    vec![
        (1, SetEvent::Delete(0)),
        (2, SetEvent::Delete(stride * 2)),
        (3, SetEvent::Delete(stride * 4)),
        (4, SetEvent::Delete(stride * 6)),
        (5, SetEvent::Insert(0)), // re-insert deleted base key
        (6, SetEvent::Delete(stride * 8)),
        (7, SetEvent::Insert(stride * 8)), // re-insert deleted base key
        (8, SetEvent::Delete(stride * 10)),
        (9, SetEvent::Delete(stride * 12)),
        (10, SetEvent::Insert(1)),
        (11, SetEvent::Insert(3)),
        (12, SetEvent::Insert(5)),
        (13, SetEvent::Insert(n * 2 + 11)),
        (14, SetEvent::Insert(n * 2 + 13)),
        (15, SetEvent::Insert(n * 2 + 15)),
        (16, SetEvent::Insert(n * 2 + 17)),
    ]
}

fn make_second_layer_batch(n: u64) -> Vec<(u64, SetEvent<u64>)> {
    vec![
        (17, SetEvent::Delete(1)),
        (18, SetEvent::Insert(7)),
        (19, SetEvent::Delete(n * 2 + 11)),
        (20, SetEvent::Insert(n * 2 + 21)),
    ]
}

fn apply_to_btree(base: &BTreeSet<u64>, events: &[(u64, SetEvent<u64>)]) -> BTreeSet<u64> {
    let mut out = base.clone();
    for &(_, ev) in events {
        match ev {
            SetEvent::Insert(k) => {
                out.insert(k);
            }
            SetEvent::Delete(k) => {
                out.remove(&k);
            }
        }
    }
    out
}

fn apply_to_frozen_clone(
    base: &FrozenOrderedSet<u64>,
    events: &[(u64, SetEvent<u64>)],
) -> FrozenOrderedSet<u64> {
    let mut mutable: MutableOrderedSet<u64> = base.iter().copied().collect();
    for &(_, ev) in events {
        match ev {
            SetEvent::Insert(k) => {
                mutable.insert(k);
            }
            SetEvent::Delete(k) => {
                mutable.remove(&k);
            }
        }
    }
    mutable.freeze()
}

fn build_chain<'a>(
    pb: &mut ComputedPlanBuilder<'a, u64>,
    base: &'a FrozenOrderedSet<u64>,
    disjoint: &'a FrozenOrderedSet<u64>,
    mid: &'a FrozenOrderedSet<u64>,
    high: &'a FrozenOrderedSet<u64>,
) -> frost::computed::PlanNodeId {
    let na = pb.try_ordered_leaf(base).expect("leaf a");
    let nd1 = pb.try_ordered_leaf(disjoint).expect("leaf d1");
    let nc = pb.try_ordered_leaf(mid).expect("leaf c");
    let nd2 = pb.try_ordered_leaf(high).expect("leaf d2");
    let inter = pb.try_intersection(&na, &nd1).expect("inter");
    let uni = pb.try_union(&inter, &nc).expect("union");
    pb.try_difference(&uni, &nd2).expect("diff")
}

#[allow(
    clippy::too_many_lines,
    reason = "paired overlay, full-clone, known-view, rewrite-plan, and std cases share one fixture per size"
)]
fn bench_size(n: usize) {
    if !size_selected(n) {
        return;
    }
    let n_u64 = support::as_u64(n);

    // Base even keys `[0, 2, 4, ..., 2*(n-1)]`.
    let base_keys: Vec<u64> = (0..n_u64).map(|i| i * 2).collect();
    let base_frost: FrozenOrderedSet<u64> = base_keys.iter().copied().collect();
    let base_std: BTreeSet<u64> = base_keys.iter().copied().collect();

    let batch1 = make_delta_batch(n_u64);
    let batch2 = make_second_layer_batch(n_u64);

    let overlay1 = DeltaOverlay::try_new(&base_frost, 0, batch1.iter().copied())
        .expect("build benchmark delta overlay");
    let overlay2 = overlay1
        .try_overlay(batch2.iter().copied())
        .expect("build stacked benchmark delta overlay");

    let rebuilt1_frost = apply_to_frozen_clone(&base_frost, &batch1);
    let rebuilt1_std = apply_to_btree(&base_std, &batch1);
    let rebuilt2_std = apply_to_btree(&rebuilt1_std, &batch2);

    let expected_sum1 = sum_u64(rebuilt1_std.iter());
    let expected_len1 = support::as_u64(rebuilt1_std.len());
    assert_eq!(sum_u64(overlay1.iter()), expected_sum1);
    assert_eq!(sum_u64(rebuilt1_frost.iter()), expected_sum1);

    let members1: Vec<u64> = rebuilt1_std.iter().copied().collect();
    let queries1 = try_build_query_batch(SEED_BASE ^ n_u64, &members1, QUERY_BATCH_LEN, 50)
        .expect("build overlay query batch")
        .queries;
    let hits1 = support::as_u64(queries1.iter().filter(|k| rebuilt1_std.contains(k)).count());

    let members2: Vec<u64> = rebuilt2_std.iter().copied().collect();
    let queries2 = try_build_query_batch(SEED_BASE ^ (n_u64 << 1), &members2, QUERY_BATCH_LEN, 50)
        .expect("build stacked query batch")
        .queries;
    let hits2 = support::as_u64(queries2.iter().filter(|k| rebuilt2_std.contains(k)).count());

    // 1. Applying a 16-event delta batch: DeltaOverlay vs cloning FrozenOrderedSet / BTreeSet.
    support::measure_with_setup_output(
        &format!("normal.computed_sets.n{n}.overlay.apply_batch"),
        expected_len1,
        || batch1.clone(),
        |events| DeltaOverlay::try_new(black_box(&base_frost), 0, events).expect("overlay apply"),
        |out| support::as_u64(out.len()),
    );
    support::measure_with_setup_output(
        &format!("normal.computed_sets.n{n}.frozen_clone.apply_batch"),
        expected_len1,
        || batch1.clone(),
        |events| apply_to_frozen_clone(black_box(&base_frost), &events),
        |out| support::as_u64(out.len()),
    );
    support::measure_with_setup_output(
        &format!("normal.computed_sets.n{n}.std.apply_batch"),
        expected_len1,
        || batch1.clone(),
        |events| apply_to_btree(black_box(&base_std), &events),
        |out| support::as_u64(out.len()),
    );

    // 2. Point lookup batch (50% hit) on single-layer overlay vs materialized sets.
    support::measure(
        &format!("normal.computed_sets.n{n}.overlay.lookup.hit_50"),
        hits1,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries1) {
                hits += u64::from(black_box(&overlay1).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.frozen_clone.lookup.hit_50"),
        hits1,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries1) {
                hits += u64::from(black_box(&rebuilt1_frost).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.std.lookup.hit_50"),
        hits1,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries1) {
                hits += u64::from(black_box(&rebuilt1_std).contains(q));
            }
            hits
        },
    );

    // 3. Ascending ordered scan across overlay vs materialized sets.
    support::measure(
        &format!("normal.computed_sets.n{n}.overlay.iter"),
        expected_sum1,
        || sum_u64(black_box(&overlay1).iter()),
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.frozen_clone.iter"),
        expected_sum1,
        || sum_u64(black_box(&rebuilt1_frost).iter()),
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.std.iter"),
        expected_sum1,
        || sum_u64(black_box(&rebuilt1_std).iter()),
    );

    // 4. Two-layer zero-copy stacked overlay point lookups vs BTreeSet.
    support::measure(
        &format!("normal.computed_sets.n{n}.overlay_stacked.lookup.hit_50"),
        hits2,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries2) {
                hits += u64::from(black_box(&overlay2).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.std_stacked.lookup.hit_50"),
        hits2,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries2) {
                hits += u64::from(black_box(&rebuilt2_std).contains(q));
            }
            hits
        },
    );

    // 5. Compaction of DeltaOverlay into FrozenOrderedSet vs BTreeSet clone+apply.
    support::measure_with_setup_output(
        &format!("normal.computed_sets.n{n}.overlay.compact"),
        expected_sum1,
        || (),
        |()| black_box(&overlay1).compact_into_ordered_set().0,
        |out| sum_u64(out.iter()),
    );
    support::measure_with_setup_output(
        &format!("normal.computed_sets.n{n}.std.compact"),
        expected_sum1,
        || batch1.clone(),
        |events| apply_to_btree(black_box(&base_std), &events),
        |out| sum_u64(out.iter()),
    );

    // 6. KnownSetView O(1) disjoint intersection short-circuit vs raw SetView & BTreeSet.
    let disjoint_keys: Vec<u64> = (0..n_u64).map(|i| n_u64 * 4 + i * 2).collect();
    let disjoint_frost: FrozenOrderedSet<u64> = disjoint_keys.iter().copied().collect();
    let disjoint_std: BTreeSet<u64> = disjoint_keys.iter().copied().collect();

    let dis_rel = PairRelation::from_ordered_endpoints(
        base_frost.first().zip(base_frost.last()),
        disjoint_frost.first().zip(disjoint_frost.last()),
    );
    assert_eq!(dis_rel, PairRelation::Disjoint);

    let known_dis_inter = KnownSetView::from_ordered_set(&base_frost)
        .intersection_with_relation(KnownSetView::from_ordered_set(&disjoint_frost), dis_rel);
    let raw_dis_inter = view(&base_frost).intersection(view(&disjoint_frost));

    support::measure(
        &format!("normal.computed_sets.n{n}.known.disjoint_inter_count"),
        0,
        || {
            u64::try_from(
                black_box(&known_dis_inter)
                    .try_count()
                    .expect("known disjoint count"),
            )
            .expect("u64 count")
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.view.disjoint_inter_count"),
        0,
        || {
            u64::try_from(
                black_box(&raw_dis_inter)
                    .try_count()
                    .expect("raw disjoint count"),
            )
            .expect("u64 count")
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.std.disjoint_inter_count"),
        0,
        || {
            support::as_u64(
                black_box(&base_std)
                    .intersection(black_box(&disjoint_std))
                    .count(),
            )
        },
    );

    // 7. KnownSetView O(1) subset difference short-circuit vs raw SetView & BTreeSet.
    let subset_keys: Vec<u64> = (0..(n_u64 / 2).max(1)).map(|i| i * 4).collect();
    let subset_frost: FrozenOrderedSet<u64> = subset_keys.iter().copied().collect();
    let subset_std: BTreeSet<u64> = subset_keys.iter().copied().collect();
    let sub_rel = PairRelation::prove_from_ordered_sets(&subset_frost, &base_frost);
    assert_eq!(sub_rel, PairRelation::Subset);

    let known_sub_diff = KnownSetView::from_ordered_set(&subset_frost)
        .difference_with_relation(KnownSetView::from_ordered_set(&base_frost), sub_rel);
    let raw_sub_diff = view(&subset_frost).difference(view(&base_frost));

    support::measure(
        &format!("normal.computed_sets.n{n}.known.subset_diff_count"),
        0,
        || {
            u64::try_from(
                black_box(&known_sub_diff)
                    .try_count()
                    .expect("known subset diff"),
            )
            .expect("u64 count")
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.view.subset_diff_count"),
        0,
        || {
            u64::try_from(
                black_box(&raw_sub_diff)
                    .try_count()
                    .expect("raw subset diff"),
            )
            .expect("u64 count")
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.std.subset_diff_count"),
        0,
        || {
            support::as_u64(
                black_box(&subset_std)
                    .difference(black_box(&base_std))
                    .count(),
            )
        },
    );

    // 8. Multi-step `REWRITE-*` plan simplification `((A ∩ D1) ∪ C) \ D2 -> C`
    //    vs unoptimized plan & BTreeSet expression.
    let mid_keys: Vec<u64> = (0..n_u64).map(|i| i * 2 + 1).collect();
    let mid_frost: FrozenOrderedSet<u64> = mid_keys.iter().copied().collect();
    let mid_std: BTreeSet<u64> = mid_keys.iter().copied().collect();
    let high_keys: Vec<u64> = (0..n_u64).map(|i| n_u64 * 8 + i * 2).collect();
    let high_frost: FrozenOrderedSet<u64> = high_keys.iter().copied().collect();
    let high_std: BTreeSet<u64> = high_keys.iter().copied().collect();

    let mut pb_opt = ComputedPlanBuilder::new();
    let r_opt = build_chain(
        &mut pb_opt,
        &base_frost,
        &disjoint_frost,
        &mid_frost,
        &high_frost,
    );
    let plan_opt = pb_opt
        .try_optimize(&r_opt, ObservationProfile::RepresentativePreserving)
        .expect("optimize chain");
    assert_eq!(plan_opt.receipt().simplified_nodes(), 1);

    let mut pb_unopt = ComputedPlanBuilder::new();
    let r_unopt = build_chain(
        &mut pb_unopt,
        &base_frost,
        &disjoint_frost,
        &mid_frost,
        &high_frost,
    );
    let plan_unopt = pb_unopt
        .try_build_unoptimized(&r_unopt)
        .expect("unoptimized chain");

    let chain_queries =
        try_build_query_batch(SEED_BASE ^ (n_u64 << 2), &mid_keys, QUERY_BATCH_LEN, 50)
            .expect("build chain queries")
            .queries;
    let chain_hits = support::as_u64(
        chain_queries
            .iter()
            .filter(|q| {
                ((base_std.contains(q) && disjoint_std.contains(q)) || mid_std.contains(q))
                    && !high_std.contains(q)
            })
            .count(),
    );

    support::measure(
        &format!("normal.computed_sets.n{n}.plan.rewrite_chain_contains"),
        chain_hits,
        || {
            let mut hits = 0_u64;
            for q in black_box(&chain_queries) {
                hits += u64::from(black_box(&plan_opt).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.unopt.rewrite_chain_contains"),
        chain_hits,
        || {
            let mut hits = 0_u64;
            for q in black_box(&chain_queries) {
                hits += u64::from(black_box(&plan_unopt).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.computed_sets.n{n}.std.rewrite_chain_contains"),
        chain_hits,
        || {
            let mut hits = 0_u64;
            for q in black_box(&chain_queries) {
                let present = ((black_box(&base_std).contains(q)
                    && black_box(&disjoint_std).contains(q))
                    || black_box(&mid_std).contains(q))
                    && !black_box(&high_std).contains(q);
                hits += u64::from(present);
            }
            hits
        },
    );
}

fn main() {
    support::set_bench_crate("frost-stored");
    support::header();
    let sizes: &[usize] = if support::quick_mode() {
        &QUICK_SIZES
    } else {
        &ALL_SIZES
    };
    for &n in sizes {
        bench_size(n);
    }
    support::finish();
}
