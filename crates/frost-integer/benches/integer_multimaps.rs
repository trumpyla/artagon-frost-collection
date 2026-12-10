//! Benchmark suite for [`FrozenIntMultimap`] and [`FrozenIntSetMultimap`]
//! across CSR value fibers, payload sizes, hit rates, relational composition
//! (`compose`), and cold-cache LLC eviction (`T43`).
//!
//! Compares [`FrozenIntMultimap<u64, V>`] and [`FrozenIntSetMultimap<u64, V>`]
//! against [`FrozenOrderedSetMultimap<u64, V>`] and a native
//! `std::collections::BTreeMap<u64, Vec<V>>` control across:
//! - Sizes `N in {0, 64, 1_024, 16_384, 262_144, 1_048_576}` (`0%` hit only at
//!   `N = 0`, rejecting positive requested hit rates in preflight)
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%`
//! - Payloads `()` (`zst`), `u32` (`4b`), `Payload64B` (`64b`), `Payload256B` (`256b`)
//! - Scalar `get_values`, contiguous `get_values_batch`, `contains_entry`,
//!   zero-copy `keys_set`, `compose` relational join (`Encoded x Encoded` and
//!   cross-profile `Encoded x Ordered`), `build` (`try_from_entries`), and
//!   gated `.cold_get` (`FROST_BENCH_LLC_BYTES >= 65_536`).
//!
//! Every candidate and control is checked fiber-for-fiber and slot-for-slot
//! against independent sequence, set, and relational-join `BTreeMap` oracles
//! outside timed regions.
#![forbid(unsafe_code)]

use frost_integer::integer::{FrozenIntMultimap, FrozenIntSetMultimap};
use frost_stored::family::FrozenOrderedSetMultimap;
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BenchFilter, BenchPayload, BenchWorkloadError, ColdCacheGate, ColdEvictor, KeyRegime,
    MultimapBenchFixture, Payload64B, Payload256B, QueryBatch, build_compose_fixture,
    build_multimap_fixture, try_build_query_batch,
};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;

const SEED_BASE: u64 = 0x494E_545F_4D4D_4150;
const BATCH_LEN: usize = 1000;
const PRIMARY_SIZES: [usize; 6] = [0, 64, 1024, 16_384, 262_144, 1_048_576];
const BUILD_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 262_144];
const COMPOSE_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 65_536];
const SECONDARY_SIZES: [usize; 4] = [0, 1024, 16_384, 262_144];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];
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
        let cold_gate = ColdCacheGate::from_env("integer_multimaps", &filter);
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

fn payload_from_code<V: BenchPayload>(code: u64) -> V {
    let rank = usize::try_from(code & 0x3FFF_FFFF).expect("masked code fits usize");
    V::from_rank(rank)
}

fn build_btree_seq<V: Clone>(entries: &[(u64, V)]) -> BTreeMap<u64, Vec<V>> {
    let mut map: BTreeMap<u64, Vec<V>> = BTreeMap::new();
    for (k, v) in entries {
        map.entry(*k).or_default().push(v.clone());
    }
    map
}

fn build_btree_set<V: Clone + Ord>(entries: &[(u64, V)]) -> BTreeMap<u64, Vec<V>> {
    let mut map = build_btree_seq(entries);
    for fiber in map.values_mut() {
        fiber.sort();
        fiber.dedup();
    }
    map
}

#[inline]
fn fiber_digest<V: BenchPayload>(fiber: &[V]) -> u64 {
    let mut acc = support::as_u64(fiber.len());
    for v in fiber {
        acc = acc.wrapping_add(v.checksum());
    }
    acc
}

fn verify_seq_multimap<V: BenchPayload>(
    fx: &MultimapBenchFixture,
    btree_seq: &BTreeMap<u64, Vec<V>>,
    int_seq: &FrozenIntMultimap<u64, V>,
    batch: &QueryBatch,
) -> u64 {
    assert_eq!(int_seq.distinct_keys_len(), fx.sorted_keys.len());
    let projected = int_seq.keys_set();
    assert_eq!(
        projected.cardinality(),
        support::as_u64(fx.sorted_keys.len())
    );
    if !int_seq.is_empty() {
        assert!(int_seq.shares_storage_with(&projected));
    }

    let mut batch_out: Vec<&[V]> = vec![&[]; batch.queries.len()];
    int_seq.get_values_batch(&batch.queries, &mut batch_out);

    let mut total = 0_u64;
    for (slot, &q) in batch.queries.iter().enumerate() {
        let oracle_vec: Vec<V> = fx
            .sequence_oracle
            .get(&q)
            .map(|codes| codes.iter().copied().map(payload_from_code::<V>).collect())
            .unwrap_or_default();
        let bt_slice = btree_seq.get(&q).map_or(&[][..], Vec::as_slice);
        assert_eq!(bt_slice, oracle_vec.as_slice(), "btree seq slot {slot}");
        assert_eq!(
            int_seq.get_values(&q),
            oracle_vec.as_slice(),
            "int_multimap slot {slot}"
        );
        assert_eq!(
            batch_out[slot],
            oracle_vec.as_slice(),
            "int_multimap batch slot {slot}"
        );
        total = total.wrapping_add(fiber_digest(&oracle_vec));
    }
    total
}

fn verify_set_multimap(
    fx: &MultimapBenchFixture,
    btree_set: &BTreeMap<u64, Vec<u64>>,
    int_set: &FrozenIntSetMultimap<u64, u64>,
    ord_set: &FrozenOrderedSetMultimap<u64, u64>,
    batch: &QueryBatch,
) -> u64 {
    assert_eq!(int_set.distinct_keys_len(), fx.sorted_keys.len());
    assert_eq!(ord_set.distinct_keys_len(), fx.sorted_keys.len());

    let mut batch_out: Vec<&[u64]> = vec![&[]; batch.queries.len()];
    int_set.get_values_batch(&batch.queries, &mut batch_out);

    let mut total = 0_u64;
    for (slot, &q) in batch.queries.iter().enumerate() {
        let expected_slice = fx.distinct_oracle.get(&q).map_or(&[][..], Vec::as_slice);
        let bt_slice = btree_set.get(&q).map_or(&[][..], Vec::as_slice);
        assert_eq!(bt_slice, expected_slice, "btree set slot {slot}");
        assert_eq!(
            int_set.get_values(&q),
            expected_slice,
            "int_set slot {slot}"
        );
        assert_eq!(
            ord_set.get_values(&q),
            expected_slice,
            "ord_set slot {slot}"
        );
        assert_eq!(batch_out[slot], expected_slice, "int_set batch slot {slot}");
        total = total.wrapping_add(
            expected_slice
                .iter()
                .copied()
                .fold(support::as_u64(expected_slice.len()), u64::wrapping_add),
        );
    }

    for &(k, v, present) in &fx.entry_probes {
        let bt_has = btree_set
            .get(&k)
            .is_some_and(|fiber| fiber.binary_search(&v).is_ok());
        assert_eq!(bt_has, present);
        assert_eq!(int_set.contains_entry(&k, &v), present);
    }
    total
}

#[inline]
fn u64_fiber_sum(s: &[u64]) -> u64 {
    s.iter()
        .copied()
        .fold(support::as_u64(s.len()), u64::wrapping_add)
}

fn run_primary_sweep(ctx: &mut BenchCtx) {
    let regime = KeyRegime::UniformGap16;
    for &n in &PRIMARY_SIZES {
        let seed = SEED_BASE ^ support::as_u64(n);
        let fx = build_multimap_fixture(seed, n, regime);
        let btree_set = build_btree_set(&fx.emitted_entries);
        let int_set =
            FrozenIntSetMultimap::try_from_entries(fx.emitted_entries.clone()).expect("int set mm");
        let ord_set: FrozenOrderedSetMultimap<u64, u64> =
            fx.emitted_entries.iter().copied().collect();
        let prefix = format!("int_mm.{}.u64.n{n}", regime.tag());

        let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
        for &pct in hits {
            let batch = try_build_query_batch(
                seed ^ (support::as_u64(pct) << 18),
                &fx.sorted_keys,
                BATCH_LEN,
                pct,
            )
            .expect("valid batch");
            let expected = verify_set_multimap(&fx, &btree_set, &int_set, &ord_set, &batch);

            ctx.run_op(
                &format!("{prefix}.hit_{pct}.btree_multimap.get_values"),
                expected,
                || {
                    batch.queries.iter().fold(0_u64, |acc, q| {
                        let s = btree_set.get(black_box(q)).map_or(&[][..], Vec::as_slice);
                        acc.wrapping_add(u64_fiber_sum(s))
                    })
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.int_set_multimap.get_values"),
                expected,
                || {
                    batch.queries.iter().fold(0_u64, |acc, q| {
                        acc.wrapping_add(u64_fiber_sum(int_set.get_values(black_box(q))))
                    })
                },
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.ordered_set_multimap.get_values"),
                expected,
                || {
                    batch.queries.iter().fold(0_u64, |acc, q| {
                        acc.wrapping_add(u64_fiber_sum(ord_set.get_values(black_box(q))))
                    })
                },
            );
        }

        let batch_pct = if n == 0 { 0 } else { 50 };
        let batch = try_build_query_batch(seed ^ 0x4242, &fx.sorted_keys, BATCH_LEN, batch_pct)
            .expect("batch");
        let expected = verify_set_multimap(&fx, &btree_set, &int_set, &ord_set, &batch);
        let mut out_slices: Vec<&[u64]> = vec![&[]; batch.queries.len()];

        ctx.run_op(
            &format!("{prefix}.btree_multimap.get_values_batch"),
            expected,
            || {
                batch.queries.iter().fold(0_u64, |acc, q| {
                    let s = btree_set.get(black_box(q)).map_or(&[][..], Vec::as_slice);
                    acc.wrapping_add(u64_fiber_sum(s))
                })
            },
        );
        ctx.run_op(
            &format!("{prefix}.int_set_multimap.get_values_batch"),
            expected,
            || {
                int_set.get_values_batch(black_box(&batch.queries), &mut out_slices);
                out_slices
                    .iter()
                    .fold(0_u64, |acc, s| acc.wrapping_add(u64_fiber_sum(s)))
            },
        );

        run_primary_extras(ctx, &prefix, n, &fx, &btree_set, &int_set);
    }
}

fn run_primary_extras(
    ctx: &BenchCtx,
    prefix: &str,
    n: usize,
    fx: &MultimapBenchFixture,
    btree_set: &BTreeMap<u64, Vec<u64>>,
    int_set: &FrozenIntSetMultimap<u64, u64>,
) {
    let expected_hits: u64 = fx
        .entry_probes
        .iter()
        .filter(|&&(_, _, hit)| hit)
        .fold(0_u64, |acc, _| acc + 1);
    ctx.run_op(
        &format!("{prefix}.btree_multimap.contains_entry"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for &(k, v, _) in &fx.entry_probes {
                if btree_set
                    .get(black_box(&k))
                    .is_some_and(|f| f.binary_search(black_box(&v)).is_ok())
                {
                    hits += 1;
                }
            }
            hits
        },
    );
    ctx.run_op(
        &format!("{prefix}.int_set_multimap.contains_entry"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for &(k, v, _) in &fx.entry_probes {
                if int_set.contains_entry(black_box(&k), black_box(&v)) {
                    hits += 1;
                }
            }
            hits
        },
    );

    let expected_distinct = support::as_u64(n);
    ctx.run_op(
        &format!("{prefix}.btree_multimap.keys_set"),
        expected_distinct,
        || {
            let keys: Vec<u64> = black_box(btree_set).keys().copied().collect();
            support::as_u64(black_box(keys).len())
        },
    );
    ctx.run_op(
        &format!("{prefix}.int_set_multimap.keys_set"),
        expected_distinct,
        || {
            let keys = black_box(int_set).keys_set();
            black_box(keys).cardinality()
        },
    );

    if BUILD_SIZES.contains(&n) {
        ctx.run_setup(
            &format!("{prefix}.btree_multimap.build"),
            expected_distinct,
            || fx.emitted_entries.clone(),
            |staged| {
                let built = build_btree_set(&core::mem::take(staged));
                support::as_u64(black_box(built).len())
            },
        );
        ctx.run_setup(
            &format!("{prefix}.int_set_multimap.build"),
            expected_distinct,
            || fx.emitted_entries.clone(),
            |staged| {
                let built =
                    FrozenIntSetMultimap::try_from_entries(core::mem::take(staged)).expect("build");
                support::as_u64(black_box(built).distinct_keys_len())
            },
        );
    }
}

fn btree_relational_join(
    left: &BTreeMap<u64, Vec<u64>>,
    right: &BTreeMap<u64, Vec<u64>>,
) -> BTreeMap<u64, Vec<u64>> {
    let mut out = BTreeMap::new();
    for (&a, bs) in left {
        let mut cs = BTreeSet::new();
        for b in bs {
            if let Some(targets) = right.get(b) {
                cs.extend(targets.iter().copied());
            }
        }
        if !cs.is_empty() {
            out.insert(a, cs.into_iter().collect());
        }
    }
    out
}

fn run_compose_sweep(ctx: &BenchCtx) {
    for &n in &COMPOSE_SIZES {
        let fx = build_compose_fixture(SEED_BASE ^ 0xC04D ^ support::as_u64(n), n);
        let bt_left = build_btree_set(&fx.left_entries);
        let bt_right = build_btree_set(&fx.right_entries);
        let int_left =
            FrozenIntSetMultimap::try_from_entries(fx.left_entries.clone()).expect("left");
        let int_right =
            FrozenIntSetMultimap::try_from_entries(fx.right_entries.clone()).expect("right");
        let ord_right: FrozenOrderedSetMultimap<u64, u64> =
            fx.right_entries.iter().copied().collect();

        let bt_join = btree_relational_join(&bt_left, &bt_right);
        assert_eq!(bt_join, fx.join_oracle, "btree compose oracle");

        let int_join = int_left.compose(&int_right);
        let int_pairs: BTreeMap<u64, Vec<u64>> =
            int_join.iter().map(|(k, s)| (k, s.to_vec())).collect();
        assert_eq!(
            int_pairs, fx.join_oracle,
            "encoded x encoded compose oracle"
        );

        let cross_join = int_left.compose(&ord_right);
        let cross_pairs: BTreeMap<u64, Vec<u64>> =
            cross_join.iter().map(|(k, s)| (k, s.to_vec())).collect();
        assert_eq!(
            cross_pairs, fx.join_oracle,
            "encoded x ordered compose oracle"
        );

        let expected_edges = support::as_u64(fx.join_oracle.values().map(Vec::len).sum::<usize>());
        let prefix = format!("int_mm.compose.n{n}");

        ctx.run_op(
            &format!("{prefix}.btree_multimap.compose"),
            expected_edges,
            || {
                let joined = btree_relational_join(black_box(&bt_left), black_box(&bt_right));
                support::as_u64(black_box(joined).values().map(Vec::len).sum())
            },
        );
        ctx.run_op(
            &format!("{prefix}.int_set_multimap.compose"),
            expected_edges,
            || {
                let joined = black_box(&int_left).compose(black_box(&int_right));
                support::as_u64(black_box(joined).total_values_len())
            },
        );
        ctx.run_op(
            &format!("{prefix}.int_cross_ordered.compose"),
            expected_edges,
            || {
                let joined = black_box(&int_left).compose(black_box(&ord_right));
                support::as_u64(black_box(joined).total_values_len())
            },
        );
    }
}

fn run_seq_payload_cell<V: BenchPayload>(ctx: &BenchCtx, n: usize) {
    let regime = KeyRegime::ClusteredChunks;
    let seed = SEED_BASE ^ 0x6600 ^ support::as_u64(n);
    let fx = build_multimap_fixture(seed, n, regime);
    let entries: Vec<(u64, V)> = fx
        .emitted_entries
        .iter()
        .map(|&(k, code)| (k, payload_from_code::<V>(code)))
        .collect();
    let btree_seq = build_btree_seq(&entries);
    let int_seq = FrozenIntMultimap::try_from_entries(entries).expect("seq multimap");

    let pct = if n == 0 { 0 } else { 50 };
    let batch =
        try_build_query_batch(seed ^ 0x5555, &fx.sorted_keys, BATCH_LEN, pct).expect("seq batch");
    let expected = verify_seq_multimap(&fx, &btree_seq, &int_seq, &batch);
    let prefix = format!("int_mm.seq.{}.{}.n{n}.hit_{pct}", regime.tag(), V::TAG);

    ctx.run_op(
        &format!("{prefix}.btree_multimap.get_values"),
        expected,
        || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                let s = btree_seq.get(black_box(q)).map_or(&[][..], Vec::as_slice);
                acc = acc.wrapping_add(fiber_digest(s));
            }
            acc
        },
    );
    ctx.run_op(
        &format!("{prefix}.int_multimap.get_values"),
        expected,
        || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                acc = acc.wrapping_add(fiber_digest(int_seq.get_values(black_box(q))));
            }
            acc
        },
    );
}

fn run_payload_and_cold_sweeps(ctx: &mut BenchCtx) {
    for &n in &SECONDARY_SIZES {
        run_seq_payload_cell::<()>(ctx, n);
        run_seq_payload_cell::<u32>(ctx, n);
        run_seq_payload_cell::<Payload64B>(ctx, n);
        run_seq_payload_cell::<Payload256B>(ctx, n);
    }

    let regime = KeyRegime::ClusteredChunks;
    for &n in &COLD_SIZES {
        let seed = SEED_BASE ^ 0xC01D ^ support::as_u64(n);
        let fx = build_multimap_fixture(seed, n, regime);
        let entries: Vec<(u64, Payload64B)> = fx
            .emitted_entries
            .iter()
            .map(|&(k, code)| (k, payload_from_code::<Payload64B>(code)))
            .collect();
        let btree_seq = build_btree_seq(&entries);
        let int_seq = FrozenIntMultimap::try_from_entries(entries).expect("cold multimap");
        let batch = try_build_query_batch(seed ^ 0xABCD, &fx.sorted_keys, BATCH_LEN, 50)
            .expect("cold batch");
        let expected = verify_seq_multimap(&fx, &btree_seq, &int_seq, &batch);
        let prefix = format!("int_mm.seq.{}.64b.n{n}.hit_50", regime.tag());

        ctx.run_cold(
            &format!("{prefix}.btree_multimap.cold_get"),
            expected,
            || {
                let mut acc = 0_u64;
                for q in &batch.queries {
                    let s = btree_seq.get(black_box(q)).map_or(&[][..], Vec::as_slice);
                    acc = acc.wrapping_add(fiber_digest(s));
                }
                acc
            },
        );
        ctx.run_cold(&format!("{prefix}.int_multimap.cold_get"), expected, || {
            let mut acc = 0_u64;
            for q in &batch.queries {
                acc = acc.wrapping_add(fiber_digest(int_seq.get_values(black_box(q))));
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
    run_compose_sweep(&ctx);
    run_payload_and_cold_sweeps(&mut ctx);
    support::finish();
}
