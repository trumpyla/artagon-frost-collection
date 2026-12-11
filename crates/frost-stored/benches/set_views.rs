//! Normal borrowed-view, prepared-expression, and consuming set-algebra
//! benchmark suite (`frost-6am.4`).
//!
//! Compares Frost's borrowed [`SetView`](frost::set_view::SetView), runtime
//! [`PreparedSetExpr`](frost::set_view::PreparedSetExpr), and consuming
//! `FrozenOrderedSet::into_*` algebra against `std::collections::BTreeSet`
//! across sizes `N in {64, 4_096}` (quick smoke mode: `N = 64`).
//!
//! Timing scope:
//! - Borrowed `SetView`, `PreparedSetExpr`, and `BTreeSet` iteration / query
//!   cases (`operation`): warm-cache operation timing only; fixture build,
//!   expression preparation, query batch generation, and exact oracle
//!   verification stay outside timing.
//! - Consuming `FrozenOrderedSet::into_*` and `BTreeSet` rebuild controls
//!   (`destructive-with-setup`): per-invocation input cloning and final output
//!   destruction stay outside timing via `measure_with_setup_output`; internal
//!   allocations, moves, and duplicate drops inside each operation remain
//!   included.
#![forbid(unsafe_code)]

extern crate frost_stored as frost;

use frost::family::FrozenOrderedSet;
use frost::set_view::{PreparedExprLimits, view};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::try_build_query_batch;
use std::collections::BTreeSet;
use std::hint::black_box;

const SEED_BASE: u64 = 0x4652_4f53_5436_4134;
const ALL_SIZES: [usize; 2] = [64, 4_096];
const QUICK_SIZES: [usize; 1] = [64];
const QUERY_BATCH_LEN: usize = 256;

const CASE_SUFFIXES: [&str; 23] = [
    "view.union_iter",
    "prepared.union_iter",
    "std.union_iter",
    "view.intersection_iter",
    "prepared.intersection_iter",
    "std.intersection_iter",
    "view.difference_iter",
    "prepared.difference_iter",
    "std.difference_iter",
    "view.sym_diff_iter",
    "prepared.sym_diff_iter",
    "std.sym_diff_iter",
    "view.chain_contains",
    "prepared.chain_contains",
    "std.chain_contains",
    "consuming.into_union",
    "std.into_union",
    "consuming.into_intersection",
    "std.into_intersection",
    "consuming.into_difference",
    "std.into_difference",
    "consuming.into_sym_diff",
    "std.into_sym_diff",
];

fn size_selected(n: usize) -> bool {
    if support::listing() {
        return true;
    }
    CASE_SUFFIXES
        .iter()
        .any(|suffix| support::matches_filter(&format!("normal.set_views.n{n}.{suffix}")))
}

fn sum_u64<'a>(iter: impl Iterator<Item = &'a u64>) -> u64 {
    iter.fold(0_u64, |acc, &k| acc.wrapping_add(k))
}

#[allow(
    clippy::too_many_lines,
    reason = "paired borrowed/prepared/consuming/std set-view cases share one deterministic fixture per size"
)]
fn bench_size(n: usize) {
    if !size_selected(n) {
        return;
    }
    let n_u64 = support::as_u64(n);
    // Construct deterministic 50%-overlap operands A, B and a third mask C.
    let left_keys: Vec<u64> = (0..n_u64).map(|i| i * 2).collect();
    let right_keys: Vec<u64> = (0..n_u64).map(|i| i * 2 + (n_u64 / 2) * 2).collect();
    let mask_keys: Vec<u64> = (0..n_u64).map(|i| i * 4).collect();

    let left_std: BTreeSet<u64> = left_keys.iter().copied().collect();
    let right_std: BTreeSet<u64> = right_keys.iter().copied().collect();
    let mask_std: BTreeSet<u64> = mask_keys.iter().copied().collect();

    let left_frost: FrozenOrderedSet<u64> = left_keys.iter().copied().collect();
    let right_frost: FrozenOrderedSet<u64> = right_keys.iter().copied().collect();
    let mask_frost: FrozenOrderedSet<u64> = mask_keys.iter().copied().collect();

    // Oracle sums for exact verification before timing.
    let union_sum = sum_u64(left_std.union(&right_std));
    let inter_sum = sum_u64(left_std.intersection(&right_std));
    let diff_sum = sum_u64(left_std.difference(&right_std));
    let xor_sum = sum_u64(left_std.symmetric_difference(&right_std));

    let union_view = view(&left_frost).union(view(&right_frost));
    let inter_view = view(&left_frost).intersection(view(&right_frost));
    let diff_view = view(&left_frost).difference(view(&right_frost));
    let xor_view = view(&left_frost).symmetric_difference(view(&right_frost));
    let chain_view = view(&left_frost)
        .union(view(&right_frost))
        .difference(view(&mask_frost));

    let limits = PreparedExprLimits::default();
    let union_prep = union_view
        .try_prepare::<u64>(limits)
        .expect("prepare union");
    let inter_prep = inter_view
        .try_prepare::<u64>(limits)
        .expect("prepare intersection");
    let diff_prep = diff_view
        .try_prepare::<u64>(limits)
        .expect("prepare difference");
    let xor_prep = xor_view
        .try_prepare::<u64>(limits)
        .expect("prepare symmetric_difference");
    let chain_prep = chain_view
        .try_prepare::<u64>(limits)
        .expect("prepare chain");

    // 50%-hit query batch against `(left ∪ right) \ mask`.
    let chain_members: Vec<u64> = left_std
        .union(&right_std)
        .copied()
        .filter(|k| !mask_std.contains(k))
        .collect();
    let queries = try_build_query_batch(SEED_BASE ^ n_u64, &chain_members, QUERY_BATCH_LEN, 50)
        .expect("build set-view query batch")
        .queries;
    let expected_hits = support::as_u64(
        queries
            .iter()
            .filter(|k| (left_std.contains(k) || right_std.contains(k)) && !mask_std.contains(k))
            .count(),
    );

    // 1. Union traversal
    support::measure(
        &format!("normal.set_views.n{n}.view.union_iter"),
        union_sum,
        || sum_u64(black_box(&union_view).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.prepared.union_iter"),
        union_sum,
        || sum_u64(black_box(&union_prep).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.std.union_iter"),
        union_sum,
        || sum_u64(black_box(&left_std).union(black_box(&right_std))),
    );

    // 2. Intersection traversal
    support::measure(
        &format!("normal.set_views.n{n}.view.intersection_iter"),
        inter_sum,
        || sum_u64(black_box(&inter_view).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.prepared.intersection_iter"),
        inter_sum,
        || sum_u64(black_box(&inter_prep).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.std.intersection_iter"),
        inter_sum,
        || sum_u64(black_box(&left_std).intersection(black_box(&right_std))),
    );

    // 3. Difference traversal
    support::measure(
        &format!("normal.set_views.n{n}.view.difference_iter"),
        diff_sum,
        || sum_u64(black_box(&diff_view).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.prepared.difference_iter"),
        diff_sum,
        || sum_u64(black_box(&diff_prep).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.std.difference_iter"),
        diff_sum,
        || sum_u64(black_box(&left_std).difference(black_box(&right_std))),
    );

    // 4. Symmetric-difference traversal
    support::measure(
        &format!("normal.set_views.n{n}.view.sym_diff_iter"),
        xor_sum,
        || sum_u64(black_box(&xor_view).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.prepared.sym_diff_iter"),
        xor_sum,
        || sum_u64(black_box(&xor_prep).iter()),
    );
    support::measure(
        &format!("normal.set_views.n{n}.std.sym_diff_iter"),
        xor_sum,
        || sum_u64(black_box(&left_std).symmetric_difference(black_box(&right_std))),
    );

    // 5. Nested 3-set chain `(A ∪ B) \ C` membership batch
    support::measure(
        &format!("normal.set_views.n{n}.view.chain_contains"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries) {
                hits += u64::from(black_box(&chain_view).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.set_views.n{n}.prepared.chain_contains"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries) {
                hits += u64::from(black_box(&chain_prep).contains(q));
            }
            hits
        },
    );
    support::measure(
        &format!("normal.set_views.n{n}.std.chain_contains"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for q in black_box(&queries) {
                let present = (black_box(&left_std).contains(q)
                    || black_box(&right_std).contains(q))
                    && !black_box(&mask_std).contains(q);
                hits += u64::from(present);
            }
            hits
        },
    );

    // 6. Consuming set algebra (`FrozenOrderedSet::into_*` vs owned `BTreeSet` rebuild)
    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.consuming.into_union"),
        union_sum,
        || (left_frost.clone(), right_frost.clone()),
        |(l, r)| l.into_union(r),
        |out| sum_u64(out.iter()),
    );
    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.std.into_union"),
        union_sum,
        || (left_std.clone(), right_std.clone()),
        |(mut l, r)| {
            l.extend(r);
            l
        },
        |out| sum_u64(out.iter()),
    );

    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.consuming.into_intersection"),
        inter_sum,
        || (left_frost.clone(), right_frost.clone()),
        |(l, r)| l.into_intersection(r),
        |out| sum_u64(out.iter()),
    );
    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.std.into_intersection"),
        inter_sum,
        || (left_std.clone(), right_std.clone()),
        |(mut l, r)| {
            l.retain(|k| r.contains(k));
            l
        },
        |out| sum_u64(out.iter()),
    );

    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.consuming.into_difference"),
        diff_sum,
        || (left_frost.clone(), right_frost.clone()),
        |(l, r)| l.into_difference(r),
        |out| sum_u64(out.iter()),
    );
    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.std.into_difference"),
        diff_sum,
        || (left_std.clone(), right_std.clone()),
        |(mut l, r)| {
            l.retain(|k| !r.contains(k));
            l
        },
        |out| sum_u64(out.iter()),
    );

    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.consuming.into_sym_diff"),
        xor_sum,
        || (left_frost.clone(), right_frost.clone()),
        |(l, r)| l.into_symmetric_difference(r),
        |out| sum_u64(out.iter()),
    );
    support::measure_with_setup_output(
        &format!("normal.set_views.n{n}.std.into_sym_diff"),
        xor_sum,
        || (left_std.clone(), right_std.clone()),
        |(mut l, r)| {
            for k in r {
                if !l.remove(&k) {
                    l.insert(k);
                }
            }
            l
        },
        |out| sum_u64(out.iter()),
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
