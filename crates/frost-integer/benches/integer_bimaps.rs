//! Benchmark suite for composable [`BimapEngine`] pairs using
//! [`EncodedBimapSide`] (`T43`).
//!
//! Compares `(Encoded, Encoded)`, `(Encoded, Ordered)`, and `(Encoded, Hashed)`
//! frozen bimaps against `(Ordered, Ordered)` and a dual-`BTreeMap` native
//! control across:
//! - Sizes `N in {0, 64, 1_024, 16_384, 262_144, 1_048_576}` (`0%` hit only at
//!   `N = 0`, rejecting positive requested hit rates in preflight)
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%`
//! - Key regimes `random16`, `dense_contig`, `clustered_chunks`, `sparse_wide`
//! - Forward `by_left` (`decode_by_left` / `get_by_left`), reverse `by_right`
//!   (`decode_by_right`), zero-copy `left_set`, `inverse` swap, `try_union`,
//!   `build` (`try_from_pairs`), and gated `.cold_get`
//!   (`FROST_BENCH_LLC_BYTES >= 65_536`).
//!
//! Every candidate and control is checked per-query and pair-by-pair against
//! independent forward, reverse, and union `BTreeMap` reference oracles outside
//! timed regions.
#![forbid(unsafe_code)]

use frost_core::bimap::BimapEngine;
use frost_integer::integer::EncodedBimapSide;
use frost_stored::family::bimap::{HashedBimapSide, OrderedBimapSide};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BenchFilter, BenchWorkloadError, BimapBenchFixture, ColdCacheGate, ColdEvictor, KeyRegime,
    QueryBatch, build_bimap_fixture, try_build_query_batch,
};
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;
use std::hint::black_box;

type EncSide = EncodedBimapSide<u64>;
type OrdSide = OrderedBimapSide<u64>;
type HashSide = HashedBimapSide<u64, BuildHasherDefault<DefaultHasher>>;

type EncEncBimap = BimapEngine<EncSide, EncSide>;
type EncOrdBimap = BimapEngine<EncSide, OrdSide>;
type EncHashBimap = BimapEngine<EncSide, HashSide>;
type OrdOrdBimap = BimapEngine<OrdSide, OrdSide>;

const SEED_BASE: u64 = 0x494E_545F_424D_4150;
const BATCH_LEN: usize = 1000;
const PRIMARY_SIZES: [usize; 6] = [0, 64, 1024, 16_384, 262_144, 1_048_576];
const BUILD_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 262_144];
const REGIME_SIZES: [usize; 4] = [0, 1024, 16_384, 262_144];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];
const ALL_HITS: [usize; 5] = [0, 10, 50, 90, 100];
const FOCUSED_HITS: [usize; 3] = [0, 50, 100];
const ZERO_HITS: [usize; 1] = [0];

struct DualBtreeControl {
    forward: BTreeMap<u64, u64>,
    reverse: BTreeMap<u64, u64>,
}

impl DualBtreeControl {
    fn from_pairs(pairs: &[(u64, u64)]) -> Self {
        let mut forward = BTreeMap::new();
        let mut reverse = BTreeMap::new();
        for &(l, r) in pairs {
            forward.insert(l, r);
            reverse.insert(r, l);
        }
        Self { forward, reverse }
    }

    fn union(&self, other: &Self) -> Self {
        let mut forward = self.forward.clone();
        let mut reverse = self.reverse.clone();
        for (&l, &r) in &other.forward {
            forward.insert(l, r);
            reverse.insert(r, l);
        }
        Self { forward, reverse }
    }
}

struct BenchCtx {
    filter: BenchFilter,
    cold_gate: ColdCacheGate,
    evictor: Option<ColdEvictor>,
}

impl BenchCtx {
    fn from_env() -> Self {
        let filter = BenchFilter::from_env();
        let cold_gate = ColdCacheGate::from_env("integer_bimaps", &filter);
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

fn verify_bimap_forward(
    fx: &BimapBenchFixture,
    ctrl: &DualBtreeControl,
    enc_enc: &EncEncBimap,
    enc_ord: &EncOrdBimap,
    enc_hash: &EncHashBimap,
    ord_ord: &OrdOrdBimap,
    batch: &QueryBatch,
) -> u64 {
    assert_eq!(enc_enc.len(), fx.sorted_left.len());
    assert_eq!(
        enc_enc.left_set().cardinality(),
        support::as_u64(fx.sorted_left.len())
    );
    assert_eq!(
        enc_enc.right_set().cardinality(),
        support::as_u64(fx.sorted_right.len())
    );

    let mut sum = 0_u64;
    for (slot, &q) in batch.queries.iter().enumerate() {
        let expected = fx.forward_oracle.get(&q).copied();
        assert_eq!(ctrl.forward.get(&q).copied(), expected, "ctrl slot {slot}");
        assert_eq!(enc_enc.decode_by_left(&q), expected, "enc_enc slot {slot}");
        assert_eq!(
            enc_ord.get_by_left(&q).copied(),
            expected,
            "enc_ord slot {slot}"
        );
        assert_eq!(
            enc_hash.get_by_left(&q).copied(),
            expected,
            "enc_hash slot {slot}"
        );
        assert_eq!(
            ord_ord.get_by_left(&q).copied(),
            expected,
            "ord_ord slot {slot}"
        );
        if let Some(r) = expected {
            sum = sum.wrapping_add(r);
        }
    }
    sum
}

fn verify_bimap_reverse(
    fx: &BimapBenchFixture,
    ctrl: &DualBtreeControl,
    enc_enc: &EncEncBimap,
    enc_ord: &EncOrdBimap,
    enc_hash: &EncHashBimap,
    batch: &QueryBatch,
) -> u64 {
    let mut sum = 0_u64;
    for (slot, &q) in batch.queries.iter().enumerate() {
        let expected = fx.reverse_oracle.get(&q).copied();
        assert_eq!(
            ctrl.reverse.get(&q).copied(),
            expected,
            "ctrl rev slot {slot}"
        );
        assert_eq!(
            enc_enc.decode_by_right(&q),
            expected,
            "enc_enc rev slot {slot}"
        );
        assert_eq!(
            enc_ord.decode_by_right(&q),
            expected,
            "enc_ord rev slot {slot}"
        );
        assert_eq!(
            enc_hash.decode_by_right(&q),
            expected,
            "enc_hash rev slot {slot}"
        );
        if let Some(l) = expected {
            sum = sum.wrapping_add(l);
        }
    }
    sum
}

fn run_primary_sweep(ctx: &mut BenchCtx) {
    let regime = KeyRegime::UniformGap16;
    for &n in &PRIMARY_SIZES {
        let seed = SEED_BASE ^ support::as_u64(n);
        let fx = build_bimap_fixture(seed, n, regime);
        let ctrl = DualBtreeControl::from_pairs(&fx.emitted_pairs);
        let enc_enc = EncEncBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("enc_enc");
        let enc_ord = EncOrdBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("enc_ord");
        let enc_hash = EncHashBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("enc_hash");
        let ord_ord = OrdOrdBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("ord_ord");
        let prefix = format!("int_bimap.{}.u64.n{n}", regime.tag());

        let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
        for &pct in hits {
            let batch = try_build_query_batch(
                seed ^ (support::as_u64(pct) << 16),
                &fx.sorted_left,
                BATCH_LEN,
                pct,
            )
            .expect("left batch");
            let expected =
                verify_bimap_forward(&fx, &ctrl, &enc_enc, &enc_ord, &enc_hash, &ord_ord, &batch);

            ctx.run_op(
                &format!("{prefix}.hit_{pct}.btree_bimap.by_left"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        if let Some(&r) = ctrl.forward.get(black_box(q)) {
                            acc = acc.wrapping_add(r);
                        }
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.bimap_enc_enc.by_left"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        if let Some(r) = enc_enc.decode_by_left(black_box(q)) {
                            acc = acc.wrapping_add(r);
                        }
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.bimap_enc_ord.by_left"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        if let Some(&r) = enc_ord.get_by_left(black_box(q)) {
                            acc = acc.wrapping_add(r);
                        }
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.bimap_enc_hash.by_left"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        if let Some(&r) = enc_hash.get_by_left(black_box(q)) {
                            acc = acc.wrapping_add(r);
                        }
                    }
                    acc
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.bimap_ord_ord.by_left"),
                expected,
                || {
                    let mut acc = 0_u64;
                    for q in &batch.queries {
                        if let Some(&r) = ord_ord.get_by_left(black_box(q)) {
                            acc = acc.wrapping_add(r);
                        }
                    }
                    acc
                },
            );
        }

        run_bimap_reverse_and_projections(
            ctx, &prefix, seed, n, &fx, &ctrl, &enc_enc, &enc_ord, &enc_hash,
        );
        if BUILD_SIZES.contains(&n) {
            run_bimap_build_and_union(ctx, &prefix, &fx, &ctrl, &enc_enc);
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "benchmark helper forwards prebuilt bimap fixtures without reallocating"
)]
fn run_bimap_reverse_and_projections(
    ctx: &BenchCtx,
    prefix: &str,
    seed: u64,
    n: usize,
    fx: &BimapBenchFixture,
    ctrl: &DualBtreeControl,
    enc_enc: &EncEncBimap,
    enc_ord: &EncOrdBimap,
    enc_hash: &EncHashBimap,
) {
    let rev_pct = if n == 0 { 0 } else { 50 };
    let rev_batch = try_build_query_batch(seed ^ 0x7E7E, &fx.sorted_right, BATCH_LEN, rev_pct)
        .expect("right batch");
    let rev_expected = verify_bimap_reverse(fx, ctrl, enc_enc, enc_ord, enc_hash, &rev_batch);

    ctx.run_op(
        &format!("{prefix}.hit_{rev_pct}.btree_bimap.by_right"),
        rev_expected,
        || {
            rev_batch.queries.iter().fold(0_u64, |acc, q| {
                ctrl.reverse
                    .get(black_box(q))
                    .map_or(acc, |&l| acc.wrapping_add(l))
            })
        },
    );
    ctx.run_op(
        &format!("{prefix}.hit_{rev_pct}.bimap_enc_enc.by_right"),
        rev_expected,
        || {
            rev_batch.queries.iter().fold(0_u64, |acc, q| {
                enc_enc
                    .decode_by_right(black_box(q))
                    .map_or(acc, |l| acc.wrapping_add(l))
            })
        },
    );
    ctx.run_op(
        &format!("{prefix}.hit_{rev_pct}.bimap_enc_hash.by_right"),
        rev_expected,
        || {
            rev_batch.queries.iter().fold(0_u64, |acc, q| {
                enc_hash
                    .decode_by_right(black_box(q))
                    .map_or(acc, |l| acc.wrapping_add(l))
            })
        },
    );

    let expected_len = support::as_u64(n);
    ctx.run_op(
        &format!("{prefix}.btree_bimap.left_set"),
        expected_len,
        || {
            let keys: Vec<u64> = black_box(&ctrl.forward).keys().copied().collect();
            support::as_u64(black_box(keys).len())
        },
    );
    ctx.run_op(
        &format!("{prefix}.bimap_enc_enc.left_set"),
        expected_len,
        || {
            let set = black_box(enc_enc).left_set();
            black_box(set).cardinality()
        },
    );

    let mut ctrl_pair = (ctrl.forward.clone(), ctrl.reverse.clone());
    ctx.run_op(
        &format!("{prefix}.btree_bimap.inverse"),
        expected_len,
        || {
            core::mem::swap(&mut ctrl_pair.0, &mut ctrl_pair.1);
            support::as_u64(black_box(&ctrl_pair.0).len())
        },
    );
    let mut enc_slot = Some(enc_enc.clone());
    ctx.run_op(
        &format!("{prefix}.bimap_enc_enc.inverse"),
        expected_len,
        || {
            let moved = black_box(enc_slot.take().expect("live bimap slot")).inverse();
            let len = moved.len();
            enc_slot = Some(moved);
            support::as_u64(len)
        },
    );
}

fn run_bimap_build_and_union(
    ctx: &BenchCtx,
    prefix: &str,
    fx: &BimapBenchFixture,
    ctrl: &DualBtreeControl,
    enc_enc: &EncEncBimap,
) {
    let expected_len = support::as_u64(fx.sorted_left.len());
    ctx.run_setup(
        &format!("{prefix}.btree_bimap.build"),
        expected_len,
        || fx.emitted_pairs.clone(),
        |staged| {
            let built = DualBtreeControl::from_pairs(&core::mem::take(staged));
            support::as_u64(black_box(built).forward.len())
        },
    );
    ctx.run_setup(
        &format!("{prefix}.bimap_enc_enc.build"),
        expected_len,
        || fx.emitted_pairs.clone(),
        |staged| {
            let built = EncEncBimap::try_from_pairs(core::mem::take(staged)).expect("build");
            support::as_u64(black_box(built).len())
        },
    );
    ctx.run_setup(
        &format!("{prefix}.bimap_enc_hash.build"),
        expected_len,
        || fx.emitted_pairs.clone(),
        |staged| {
            let built = EncHashBimap::try_from_pairs(core::mem::take(staged)).expect("build");
            support::as_u64(black_box(built).len())
        },
    );

    let partner_ctrl = DualBtreeControl::from_pairs(&fx.partner_pairs);
    let partner_enc = EncEncBimap::try_from_pairs(fx.partner_pairs.clone()).expect("partner bimap");

    let ctrl_union = ctrl.union(&partner_ctrl);
    assert_eq!(ctrl_union.forward, fx.union_forward_oracle);

    let enc_union = enc_enc
        .try_union(&partner_enc)
        .expect("conflict-free union");
    let enc_union_map: BTreeMap<u64, u64> = enc_union.sorted_pair_views().collect();
    assert_eq!(
        enc_union_map, fx.union_forward_oracle,
        "enc_enc union oracle"
    );

    let union_len = support::as_u64(fx.union_forward_oracle.len());
    ctx.run_op(&format!("{prefix}.btree_bimap.union"), union_len, || {
        let u = black_box(ctrl).union(black_box(&partner_ctrl));
        support::as_u64(black_box(u).forward.len())
    });
    ctx.run_op(&format!("{prefix}.bimap_enc_enc.union"), union_len, || {
        let u = black_box(enc_enc)
            .try_union(black_box(&partner_enc))
            .expect("union");
        support::as_u64(black_box(u).len())
    });
}

fn run_regime_and_cold_sweeps(ctx: &mut BenchCtx) {
    for regime in [
        KeyRegime::DenseContiguous,
        KeyRegime::ClusteredChunks,
        KeyRegime::SparseWide64,
    ] {
        for &n in &REGIME_SIZES {
            let seed = SEED_BASE ^ 0x3300 ^ support::as_u64(n);
            let fx = build_bimap_fixture(seed, n, regime);
            let ctrl = DualBtreeControl::from_pairs(&fx.emitted_pairs);
            let enc_enc = EncEncBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("enc_enc");
            let enc_ord = EncOrdBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("enc_ord");
            let enc_hash =
                EncHashBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("enc_hash");
            let ord_ord = OrdOrdBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("ord_ord");
            let prefix = format!("int_bimap.{}.u64.n{n}", regime.tag());

            let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &FOCUSED_HITS };
            for &pct in hits {
                let batch = try_build_query_batch(
                    seed ^ (support::as_u64(pct) << 12),
                    &fx.sorted_left,
                    BATCH_LEN,
                    pct,
                )
                .expect("batch");
                let expected = verify_bimap_forward(
                    &fx, &ctrl, &enc_enc, &enc_ord, &enc_hash, &ord_ord, &batch,
                );

                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.btree_bimap.by_left"),
                    expected,
                    || {
                        let mut acc = 0_u64;
                        for q in &batch.queries {
                            if let Some(&r) = ctrl.forward.get(black_box(q)) {
                                acc = acc.wrapping_add(r);
                            }
                        }
                        acc
                    },
                );
                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.bimap_enc_enc.by_left"),
                    expected,
                    || {
                        let mut acc = 0_u64;
                        for q in &batch.queries {
                            if let Some(r) = enc_enc.decode_by_left(black_box(q)) {
                                acc = acc.wrapping_add(r);
                            }
                        }
                        acc
                    },
                );
                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.bimap_enc_hash.by_left"),
                    expected,
                    || {
                        let mut acc = 0_u64;
                        for q in &batch.queries {
                            if let Some(&r) = enc_hash.get_by_left(black_box(q)) {
                                acc = acc.wrapping_add(r);
                            }
                        }
                        acc
                    },
                );
            }
        }
    }
    run_bimap_cold_sweep(ctx);
}

fn run_bimap_cold_sweep(ctx: &mut BenchCtx) {
    let regime = KeyRegime::ClusteredChunks;
    for &n in &COLD_SIZES {
        let seed = SEED_BASE ^ 0xC01D ^ support::as_u64(n);
        let fx = build_bimap_fixture(seed, n, regime);
        let ctrl = DualBtreeControl::from_pairs(&fx.emitted_pairs);
        let enc_enc = EncEncBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("cold enc_enc");
        let enc_ord = EncOrdBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("cold enc_ord");
        let enc_hash =
            EncHashBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("cold enc_hash");
        let ord_ord = OrdOrdBimap::try_from_pairs(fx.emitted_pairs.clone()).expect("cold ord_ord");
        let batch = try_build_query_batch(seed ^ 0xC0DE, &fx.sorted_left, BATCH_LEN, 50)
            .expect("cold batch");
        let expected =
            verify_bimap_forward(&fx, &ctrl, &enc_enc, &enc_ord, &enc_hash, &ord_ord, &batch);
        let prefix = format!("int_bimap.{}.u64.n{n}.hit_50", regime.tag());

        ctx.run_cold(&format!("{prefix}.btree_bimap.cold_get"), expected, || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                if let Some(&r) = ctrl.forward.get(black_box(q)) {
                    acc = acc.wrapping_add(r);
                }
            }
            acc
        });
        ctx.run_cold(
            &format!("{prefix}.bimap_enc_enc.cold_get"),
            expected,
            || {
                let mut acc = 0_u64;
                for q in &batch.queries {
                    if let Some(r) = enc_enc.decode_by_left(black_box(q)) {
                        acc = acc.wrapping_add(r);
                    }
                }
                acc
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
    run_primary_sweep(&mut ctx);
    run_regime_and_cold_sweeps(&mut ctx);
    support::finish();
}
