//! Benchmark suite for [`FrozenIntBag`] across biased count-column widths
//! (`AllOne`, `U8`, `U16`, `U32`, `U64`), hit rates, all five multiset
//! operations, and cold-cache LLC eviction (`T43`).
//!
//! Compares [`FrozenIntBag<u64>`] against [`FrozenOrderedBag<u64>`] and a
//! native `std::collections::BTreeMap<u64, u64>` control across:
//! - Sizes `N in {0, 64, 1_024, 16_384, 262_144, 1_048_576}` (`0%` hit only at
//!   `N = 0`, rejecting positive requested hit rates in preflight)
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%`
//! - Count widths `AllOne` (`0 B`), `U8` (`1 B`), `U16` (`2 B`), `U32` (`4 B`),
//!   and `U64` (`8 B`)
//! - Scalar `count`, contiguous `count_batch`, `support` zero-copy set
//!   projection, `build` (`try_from_counts`), all five bag algebraic operations
//!   (`sum`, `max_union`, `intersection`, `difference`, `absolute_difference`),
//!   and gated `.cold_get` (`FROST_BENCH_LLC_BYTES >= 65_536`).
//!
//! Every candidate and control is checked per-slot and element-by-element
//! against an independent `BTreeMap<u64, u64>` oracle outside timed regions.
#![forbid(unsafe_code)]

use frost_integer::integer::{FrozenIntBag, IntBagCountRepr};
use frost_stored::family::FrozenOrderedBag;
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BagBenchFixture, BagCountWidth, BagOpKind, BenchFilter, BenchWorkloadError, ColdCacheGate,
    ColdEvictor, KeyRegime, QueryBatch, build_bag_fixture, try_build_query_batch,
};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;

const SEED_BASE: u64 = 0x494E_545F_4241_4701;
const BATCH_LEN: usize = 1000;
const PRIMARY_SIZES: [usize; 6] = [0, 64, 1024, 16_384, 262_144, 1_048_576];
const ALGEBRA_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 262_144];
const WIDTH_SIZES: [usize; 4] = [0, 1024, 16_384, 262_144];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];
const ALL_HITS: [usize; 5] = [0, 10, 50, 90, 100];
const FOCUSED_HITS: [usize; 3] = [0, 50, 100];
const ZERO_HITS: [usize; 1] = [0];
const ALL_WIDTHS: [BagCountWidth; 5] = [
    BagCountWidth::AllOne,
    BagCountWidth::U8,
    BagCountWidth::U16,
    BagCountWidth::U32,
    BagCountWidth::U64,
];
const ALL_OPS: [BagOpKind; 5] = [
    BagOpKind::Sum,
    BagOpKind::MaxUnion,
    BagOpKind::Intersection,
    BagOpKind::Difference,
    BagOpKind::AbsoluteDifference,
];

struct BenchCtx {
    filter: BenchFilter,
    cold_gate: ColdCacheGate,
    evictor: Option<ColdEvictor>,
}

impl BenchCtx {
    fn from_env() -> Self {
        let filter = BenchFilter::from_env();
        let cold_gate = ColdCacheGate::from_env("integer_bags", &filter);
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

fn preflight_self_checks() {
    for bad_pct in [10, 50, 90, 100] {
        assert_eq!(
            try_build_query_batch(SEED_BASE, &[], BATCH_LEN, bad_pct),
            Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: bad_pct })
        );
    }
}

const fn expected_count_repr(width: BagCountWidth, n: usize) -> IntBagCountRepr {
    if n == 0 {
        return IntBagCountRepr::AllOne;
    }
    match width {
        BagCountWidth::AllOne => IntBagCountRepr::AllOne,
        BagCountWidth::U8 => IntBagCountRepr::U8,
        BagCountWidth::U16 => IntBagCountRepr::U16,
        BagCountWidth::U32 => IntBagCountRepr::U32,
        BagCountWidth::U64 => IntBagCountRepr::U64,
    }
}

fn build_btree_bag(pairs: &[(u64, u64)]) -> BTreeMap<u64, u64> {
    let mut map = BTreeMap::new();
    for &(key, count) in pairs {
        if count == 0 {
            continue;
        }
        *map.entry(key).or_insert(0_u64) += count;
    }
    map
}

fn combine_btree_bags(
    left: &BTreeMap<u64, u64>,
    right: &BTreeMap<u64, u64>,
    op: BagOpKind,
) -> BTreeMap<u64, u64> {
    let mut keys: BTreeSet<u64> = left.keys().copied().collect();
    if matches!(
        op,
        BagOpKind::Sum | BagOpKind::MaxUnion | BagOpKind::AbsoluteDifference
    ) {
        keys.extend(right.keys().copied());
    }
    let mut out = BTreeMap::new();
    for key in keys {
        let a = left.get(&key).copied().unwrap_or(0);
        let b = right.get(&key).copied().unwrap_or(0);
        let c = match op {
            BagOpKind::Sum => a + b,
            BagOpKind::MaxUnion => a.max(b),
            BagOpKind::Intersection => a.min(b),
            BagOpKind::Difference => a.saturating_sub(b),
            BagOpKind::AbsoluteDifference => a.abs_diff(b),
        };
        if c > 0 {
            out.insert(key, c);
        }
    }
    out
}

fn verify_bag_queries(
    fx: &BagBenchFixture,
    width: BagCountWidth,
    btree: &BTreeMap<u64, u64>,
    int_bag: &FrozenIntBag<u64>,
    ordered: Option<&FrozenOrderedBag<u64>>,
    batch: &QueryBatch,
) -> u64 {
    assert_eq!(int_bag.distinct_len(), fx.sorted_keys.len());
    assert_eq!(int_bag.total_count(), fx.total_count);
    assert_eq!(
        int_bag.count_repr(),
        expected_count_repr(width, fx.sorted_keys.len())
    );
    let support_set = int_bag.support();
    assert_eq!(
        support_set.cardinality(),
        support::as_u64(fx.sorted_keys.len())
    );
    if !int_bag.is_empty() {
        assert!(int_bag.shares_storage_with(&support_set));
    }

    let mut batch_out = vec![0_u64; batch.queries.len()];
    int_bag.count_batch(&batch.queries, &mut batch_out);

    let mut sum_counts = 0_u64;
    for (slot, &q) in batch.queries.iter().enumerate() {
        let oracle_c = fx.oracle.get(&q).copied().unwrap_or(0);
        assert_eq!(
            btree.get(&q).copied().unwrap_or(0),
            oracle_c,
            "btree bag slot {slot}"
        );
        assert_eq!(int_bag.count(&q), oracle_c, "int_bag slot {slot}");
        assert_eq!(batch_out[slot], oracle_c, "count_batch slot {slot}");
        if let Some(ord) = ordered {
            assert_eq!(ord.count(&q), oracle_c, "ordered_bag slot {slot}");
        }
        sum_counts = sum_counts.wrapping_add(oracle_c);
    }
    sum_counts
}

fn apply_int_bag_op(
    left: &FrozenIntBag<u64>,
    right: &FrozenIntBag<u64>,
    op: BagOpKind,
) -> FrozenIntBag<u64> {
    match op {
        BagOpKind::Sum => left.sum(right).expect("bag sum fits u64"),
        BagOpKind::MaxUnion => left.max_union(right).expect("bag max_union fits u64"),
        BagOpKind::Intersection => left.intersection(right).expect("bag intersection"),
        BagOpKind::Difference => left.difference(right).expect("bag difference"),
        BagOpKind::AbsoluteDifference => left
            .absolute_difference(right)
            .expect("bag absolute_difference fits u64"),
    }
}

fn apply_ordered_bag_op(
    left: &FrozenOrderedBag<u64>,
    right: &FrozenOrderedBag<u64>,
    op: BagOpKind,
) -> FrozenOrderedBag<u64> {
    match op {
        BagOpKind::Sum => left.sum(right).expect("ordered bag sum"),
        BagOpKind::MaxUnion => left.max_union(right).expect("ordered bag max_union"),
        BagOpKind::Intersection => left.intersection(right).expect("ordered bag intersection"),
        BagOpKind::Difference => left.difference(right).expect("ordered bag difference"),
        BagOpKind::AbsoluteDifference => left
            .absolute_difference(right)
            .expect("ordered bag absolute_difference"),
    }
}

fn run_primary_sweep(ctx: &mut BenchCtx) {
    let regime = KeyRegime::UniformGap16;
    let width = BagCountWidth::U16;
    for &n in &PRIMARY_SIZES {
        let seed = SEED_BASE ^ support::as_u64(n);
        let fx = build_bag_fixture(seed, n, regime, width);
        let btree = build_btree_bag(&fx.emitted_counts);
        let int_bag = FrozenIntBag::try_from_counts(fx.emitted_counts.clone()).expect("int bag");
        let ord_bag =
            FrozenOrderedBag::try_from_counts(fx.emitted_counts.clone()).expect("ordered bag");
        let prefix = format!("int_bag.{}.{}.n{n}", regime.tag(), width.tag());

        let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
        for &pct in hits {
            let batch = try_build_query_batch(
                seed ^ (support::as_u64(pct) << 20),
                &fx.sorted_keys,
                BATCH_LEN,
                pct,
            )
            .expect("valid query batch");
            let expected = verify_bag_queries(&fx, width, &btree, &int_bag, Some(&ord_bag), &batch);

            ctx.run_op(
                &format!("{prefix}.hit_{pct}.btree_bag.count"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        acc = acc.wrapping_add(btree.get(black_box(q)).copied().unwrap_or(0));
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.int_bag_auto.count"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        acc = acc.wrapping_add(int_bag.count(black_box(q)));
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.ordered_bag.count"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        acc = acc.wrapping_add(ord_bag.count(black_box(q)));
                    }
                    acc
                },
            );
        }

        let batch_pct = if n == 0 { 0 } else { 50 };
        let batch = try_build_query_batch(seed ^ 0x5150, &fx.sorted_keys, BATCH_LEN, batch_pct)
            .expect("batch");
        let expected = verify_bag_queries(&fx, width, &btree, &int_bag, Some(&ord_bag), &batch);
        let mut out_counts = vec![0_u64; batch.queries.len()];

        ctx.run_op(&format!("{prefix}.btree_bag.count_batch"), expected, || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                acc = acc.wrapping_add(btree.get(black_box(q)).copied().unwrap_or(0));
            }
            acc
        });
        ctx.run_op(
            &format!("{prefix}.int_bag_auto.count_batch"),
            expected,
            || {
                int_bag.count_batch(black_box(&batch.queries), &mut out_counts);
                out_counts.iter().copied().fold(0_u64, u64::wrapping_add)
            },
        );

        let expected_distinct = support::as_u64(n);
        ctx.run_op(
            &format!("{prefix}.btree_bag.support"),
            expected_distinct,
            || {
                let keys: Vec<u64> = black_box(&btree).keys().copied().collect();
                support::as_u64(black_box(keys).len())
            },
        );
        ctx.run_op(
            &format!("{prefix}.int_bag_auto.support"),
            expected_distinct,
            || {
                let sup = black_box(&int_bag).support();
                black_box(sup).cardinality()
            },
        );

        if ALGEBRA_SIZES.contains(&n) {
            run_primary_algebra_and_build(ctx, &prefix, &fx, &btree, &int_bag, &ord_bag);
        }
    }
}

fn run_primary_algebra_and_build(
    ctx: &BenchCtx,
    prefix: &str,
    fx: &BagBenchFixture,
    btree: &BTreeMap<u64, u64>,
    int_bag: &FrozenIntBag<u64>,
    ord_bag: &FrozenOrderedBag<u64>,
) {
    let expected_total = fx.total_count;
    ctx.run_setup(
        &format!("{prefix}.btree_bag.build"),
        expected_total,
        || fx.emitted_counts.clone(),
        |staged| {
            let built = build_btree_bag(&core::mem::take(staged));
            black_box(built).values().copied().sum()
        },
    );
    ctx.run_setup(
        &format!("{prefix}.int_bag_auto.build"),
        expected_total,
        || fx.emitted_counts.clone(),
        |staged| {
            let built =
                FrozenIntBag::try_from_counts(core::mem::take(staged)).expect("int bag build");
            black_box(built).total_count()
        },
    );

    let partner_btree = build_btree_bag(&fx.partner_counts);
    let partner_int =
        FrozenIntBag::try_from_counts(fx.partner_counts.clone()).expect("partner int bag");
    let partner_ord =
        FrozenOrderedBag::try_from_counts(fx.partner_counts.clone()).expect("partner ordered bag");

    for op in ALL_OPS {
        let oracle_res = fx.oracle_apply(op);
        let oracle_total: u64 = oracle_res.values().copied().sum();

        let btree_res = combine_btree_bags(btree, &partner_btree, op);
        assert_eq!(btree_res, oracle_res, "btree bag {} oracle", op.tag());

        let int_res = apply_int_bag_op(int_bag, &partner_int, op);
        let int_vec: Vec<(u64, u64)> = int_res.iter().collect();
        let oracle_vec: Vec<(u64, u64)> = oracle_res.iter().map(|(&k, &c)| (k, c)).collect();
        assert_eq!(int_vec, oracle_vec, "int_bag {} exact sequence", op.tag());

        let ord_res = apply_ordered_bag_op(ord_bag, &partner_ord, op);
        let ord_vec: Vec<(u64, u64)> = ord_res.iter().map(|(&k, c)| (k, c)).collect();
        assert_eq!(
            ord_vec,
            oracle_vec,
            "ordered_bag {} exact sequence",
            op.tag()
        );

        ctx.run_op(
            &format!("{prefix}.btree_bag.{}", op.tag()),
            oracle_total,
            || {
                let combined = combine_btree_bags(black_box(btree), black_box(&partner_btree), op);
                black_box(combined).values().copied().sum()
            },
        );
        ctx.run_op(
            &format!("{prefix}.int_bag_auto.{}", op.tag()),
            oracle_total,
            || {
                let combined = apply_int_bag_op(black_box(int_bag), black_box(&partner_int), op);
                black_box(combined).total_count()
            },
        );
        ctx.run_op(
            &format!("{prefix}.ordered_bag.{}", op.tag()),
            oracle_total,
            || {
                let combined =
                    apply_ordered_bag_op(black_box(ord_bag), black_box(&partner_ord), op);
                black_box(combined).total_count()
            },
        );
    }
}

fn run_width_and_cold_sweeps(ctx: &mut BenchCtx) {
    let regime = KeyRegime::ClusteredChunks;
    for width in ALL_WIDTHS {
        for &n in &WIDTH_SIZES {
            let seed = SEED_BASE ^ 0x3300 ^ support::as_u64(n);
            let fx = build_bag_fixture(seed, n, regime, width);
            let btree = build_btree_bag(&fx.emitted_counts);
            let int_bag = FrozenIntBag::try_from_counts(fx.emitted_counts.clone()).expect("bag");
            let prefix = format!("int_bag.{}.{}.n{n}", regime.tag(), width.tag());

            let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &FOCUSED_HITS };
            for &pct in hits {
                let batch = try_build_query_batch(
                    seed ^ (support::as_u64(pct) << 12),
                    &fx.sorted_keys,
                    BATCH_LEN,
                    pct,
                )
                .expect("batch");
                let expected = verify_bag_queries(&fx, width, &btree, &int_bag, None, &batch);

                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.btree_bag.count"),
                    expected,
                    || {
                        let mut acc = 0_u64;
                        for q in &batch.queries {
                            acc = acc.wrapping_add(btree.get(black_box(q)).copied().unwrap_or(0));
                        }
                        acc
                    },
                );
                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.int_bag_auto.count"),
                    expected,
                    || {
                        let mut acc = 0_u64;
                        for q in &batch.queries {
                            acc = acc.wrapping_add(int_bag.count(black_box(q)));
                        }
                        acc
                    },
                );
            }
        }
    }

    let cold_width = BagCountWidth::U32;
    for &n in &COLD_SIZES {
        let seed = SEED_BASE ^ 0xC01D ^ support::as_u64(n);
        let fx = build_bag_fixture(seed, n, regime, cold_width);
        let btree = build_btree_bag(&fx.emitted_counts);
        let int_bag = FrozenIntBag::try_from_counts(fx.emitted_counts.clone()).expect("cold bag");
        let batch = try_build_query_batch(seed ^ 0x9999, &fx.sorted_keys, BATCH_LEN, 50)
            .expect("cold batch");
        let expected = verify_bag_queries(&fx, cold_width, &btree, &int_bag, None, &batch);
        let prefix = format!("int_bag.{}.{}.n{n}.hit_50", regime.tag(), cold_width.tag());

        ctx.run_cold(&format!("{prefix}.btree_bag.cold_get"), expected, || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                acc = acc.wrapping_add(btree.get(black_box(q)).copied().unwrap_or(0));
            }
            acc
        });
        ctx.run_cold(&format!("{prefix}.int_bag_auto.cold_get"), expected, || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                acc = acc.wrapping_add(int_bag.count(black_box(q)));
            }
            acc
        });
    }
}

fn main() {
    preflight_self_checks();
    let mut ctx = BenchCtx::from_env();
    if !support::listing() {
        support::header();
    }
    run_primary_sweep(&mut ctx);
    run_width_and_cold_sweeps(&mut ctx);
    support::finish();
}
