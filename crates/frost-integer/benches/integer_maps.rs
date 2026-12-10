//! Benchmark suite for [`FrozenIntMap`] across ranked key policies, payload
//! sizes, hit rates, key regimes, and cold-cache LLC eviction (`T43`).
//!
//! Compares [`FrozenIntMap<u64, V>`] (`auto`, `sorted`, `dense`, `chunked`)
//! against [`FrozenOrderedMap<u64, V>`] and a native `std::collections::BTreeMap`
//! control across:
//! - Sizes `N in {0, 64, 1_024, 16_384, 262_144, 1_048_576}` (`0%` hit only at
//!   `N = 0`, rejecting positive requested hit rates in preflight)
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%`
//! - Payloads `()` (`zst`), `u32` (`4b`), `Payload64B` (`64b`), `Payload256B` (`256b`)
//! - Scalar `get`, contiguous `get_batch`, zero-copy `keys_set`, `build`
//!   (`try_from_entries`), and gated `.cold_get` (`FROST_BENCH_LLC_BYTES >= 65_536`).
//!
//! Every candidate and control is validated per-slot against the independent
//! `BTreeMap` oracle outside timed regions before measurement or listing.
#![forbid(unsafe_code)]

use frost_integer::integer::{FrozenIntMap, IntRankedPolicy, IntSetError};
use frost_stored::family::FrozenOrderedMap;
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BenchFilter, BenchPayload, BenchWorkloadError, ColdCacheGate, ColdEvictor, KeyRegime,
    MapBenchFixture, Payload64B, Payload256B, QueryBatch, build_map_fixture, try_build_query_batch,
};
use std::collections::BTreeMap;
use std::hint::black_box;

const SEED_BASE: u64 = 0x494E_545F_4D41_5001;
const BATCH_LEN: usize = 1000;
const PRIMARY_SIZES: [usize; 6] = [0, 64, 1024, 16_384, 262_144, 1_048_576];
const BUILD_SIZES: [usize; 5] = [0, 64, 1024, 16_384, 262_144];
const SECONDARY_SIZES: [usize; 4] = [0, 1024, 16_384, 262_144];
const COLD_SIZES: [usize; 4] = [1024, 16_384, 262_144, 1_048_576];
const ALL_HITS: [usize; 5] = [0, 10, 50, 90, 100];
const FOCUSED_HITS: [usize; 3] = [0, 50, 100];
const ZERO_HITS: [usize; 1] = [0];

struct BenchCtx {
    filter: BenchFilter,
    cold_gate: ColdCacheGate,
    evictor: Option<ColdEvictor>,
}

impl BenchCtx {
    fn from_env() -> Self {
        let filter = BenchFilter::from_env();
        let cold_gate = ColdCacheGate::from_env("integer_maps", &filter);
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
                support::measure_with_setup(
                    name,
                    expected,
                    || evictor.evict(),
                    |_evict_digest| kernel(),
                );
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
    let wide_entries = vec![(0_u64, 1_u32), (1_u64 << 40, 2_u32)];
    let rejected =
        FrozenIntMap::try_from_entries_with_policy(wide_entries, IntRankedPolicy::dense())
            .expect_err("2^40 dense window must exceed default dense rank budget");
    assert!(matches!(
        rejected.error,
        IntSetError::DenseBudgetExceeded { .. }
    ));
}

fn materialize_entries<V: BenchPayload>(fixture: &MapBenchFixture) -> Vec<(u64, V)> {
    fixture
        .emitted_entries
        .iter()
        .map(|&(k, rank)| (k, V::from_rank(rank)))
        .collect()
}

fn verify_map_oracle<V: BenchPayload>(
    fixture: &MapBenchFixture,
    btree: &BTreeMap<u64, V>,
    int_map: &FrozenIntMap<u64, V>,
    ordered: Option<&FrozenOrderedMap<u64, V>>,
    batch: &QueryBatch,
) -> u64 {
    assert_eq!(btree.len(), fixture.sorted_keys.len());
    assert_eq!(int_map.len(), fixture.sorted_keys.len());
    let projected = int_map.keys_set();
    assert_eq!(
        projected.cardinality(),
        support::as_u64(fixture.sorted_keys.len())
    );
    if !int_map.is_empty() {
        assert!(int_map.shares_storage_with(&projected));
    }

    let mut int_out: Vec<Option<&V>> = vec![None; batch.queries.len()];
    int_map.get_batch(&batch.queries, &mut int_out);

    let mut expected_digest = 0_u64;
    for (slot, (&q, &expected_rank)) in batch.queries.iter().zip(&batch.expected_ranks).enumerate()
    {
        let oracle_val = expected_rank.map(V::from_rank);
        assert_eq!(btree.get(&q), oracle_val.as_ref(), "btree slot {slot}");
        assert_eq!(int_map.get(&q), oracle_val.as_ref(), "int_map slot {slot}");
        assert_eq!(int_out[slot], oracle_val.as_ref(), "get_batch slot {slot}");
        if let Some(ord) = ordered {
            assert_eq!(ord.get(&q), oracle_val.as_ref(), "ordered_map slot {slot}");
        }
        if let Some(v) = &oracle_val {
            expected_digest = expected_digest.wrapping_add(v.checksum());
        }
    }
    expected_digest
}

#[inline]
fn scalar_get_btree<V: BenchPayload>(map: &BTreeMap<u64, V>, queries: &[u64]) -> u64 {
    let mut acc = 0_u64;
    for q in queries {
        if let Some(v) = map.get(black_box(q)) {
            acc = acc.wrapping_add(v.checksum());
        }
    }
    acc
}

#[inline]
fn scalar_get_int<V: BenchPayload>(map: &FrozenIntMap<u64, V>, queries: &[u64]) -> u64 {
    let mut acc = 0_u64;
    for q in queries {
        if let Some(v) = map.get(black_box(q)) {
            acc = acc.wrapping_add(v.checksum());
        }
    }
    acc
}

#[inline]
fn scalar_get_ordered<V: BenchPayload>(map: &FrozenOrderedMap<u64, V>, queries: &[u64]) -> u64 {
    let mut acc = 0_u64;
    for q in queries {
        if let Some(v) = map.get(black_box(q)) {
            acc = acc.wrapping_add(v.checksum());
        }
    }
    acc
}

fn run_primary_sweep(ctx: &mut BenchCtx) {
    let regime = KeyRegime::UniformGap16;
    for &n in &PRIMARY_SIZES {
        let seed = SEED_BASE ^ support::as_u64(n);
        let fx = build_map_fixture(seed, n, regime);
        let entries = materialize_entries::<u32>(&fx);
        let btree: BTreeMap<u64, u32> = entries.iter().copied().collect();
        let int_auto = FrozenIntMap::try_from_entries(entries.clone()).expect("valid map");
        let ordered: FrozenOrderedMap<u64, u32> = entries.iter().copied().collect();
        let prefix = format!("int_map.{}.{}.n{n}", regime.tag(), u32::TAG);

        let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
        for &pct in hits {
            let qseed = seed ^ (support::as_u64(pct) << 24) ^ 0xA5A5;
            let batch = try_build_query_batch(qseed, &fx.sorted_keys, BATCH_LEN, pct)
                .expect("valid hit rate");
            let expected = verify_map_oracle(&fx, &btree, &int_auto, Some(&ordered), &batch);

            ctx.run_op(
                &format!("{prefix}.hit_{pct}.btree_map.get"),
                expected,
                || scalar_get_btree(&btree, &batch.queries),
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.int_map_auto.get"),
                expected,
                || scalar_get_int(&int_auto, &batch.queries),
            );
            ctx.run_op(
                &format!("{prefix}.hit_{pct}.ordered_map.get"),
                expected,
                || scalar_get_ordered(&ordered, &batch.queries),
            );
        }

        let batch_pct = if n == 0 { 0 } else { 50 };
        let batch = try_build_query_batch(seed ^ 0xBEEF, &fx.sorted_keys, BATCH_LEN, batch_pct)
            .expect("valid batch hit rate");
        let expected = verify_map_oracle(&fx, &btree, &int_auto, Some(&ordered), &batch);
        let mut out_buf: Vec<Option<&u32>> = vec![None; batch.queries.len()];

        ctx.run_op(&format!("{prefix}.btree_map.get_batch"), expected, || {
            scalar_get_btree(&btree, &batch.queries)
        });
        ctx.run_op(
            &format!("{prefix}.int_map_auto.get_batch"),
            expected,
            || {
                int_auto.get_batch(black_box(&batch.queries), &mut out_buf);
                let mut acc = 0_u64;
                for v in out_buf.iter().flatten() {
                    acc = acc.wrapping_add(v.checksum());
                }
                acc
            },
        );

        let expected_len = support::as_u64(n);
        ctx.run_op(
            &format!("{prefix}.btree_map.keys_set"),
            expected_len,
            || {
                let keys: Vec<u64> = black_box(&btree).keys().copied().collect();
                support::as_u64(black_box(keys).len())
            },
        );
        ctx.run_op(
            &format!("{prefix}.int_map_auto.keys_set"),
            expected_len,
            || {
                let set = black_box(&int_auto).keys_set();
                black_box(set).cardinality()
            },
        );

        if BUILD_SIZES.contains(&n) {
            ctx.run_setup(
                &format!("{prefix}.btree_map.build"),
                expected_len,
                || entries.clone(),
                |staged| {
                    let built: BTreeMap<u64, u32> = core::mem::take(staged).into_iter().collect();
                    support::as_u64(black_box(built).len())
                },
            );
            ctx.run_setup(
                &format!("{prefix}.int_map_auto.build"),
                expected_len,
                || entries.clone(),
                |staged| {
                    let built = FrozenIntMap::try_from_entries(core::mem::take(staged))
                        .expect("valid build");
                    support::as_u64(black_box(built).len())
                },
            );
            ctx.run_setup(
                &format!("{prefix}.ordered_map.build"),
                expected_len,
                || entries.clone(),
                |staged| {
                    let built: FrozenOrderedMap<u64, u32> =
                        core::mem::take(staged).into_iter().collect();
                    support::as_u64(black_box(built).len())
                },
            );
        }
    }
}

fn run_policy_and_regime_sweep(ctx: &mut BenchCtx) {
    for regime in [
        KeyRegime::DenseContiguous,
        KeyRegime::ClusteredChunks,
        KeyRegime::SparseWide64,
    ] {
        for &n in &SECONDARY_SIZES {
            let seed = SEED_BASE ^ 0x2200 ^ support::as_u64(n);
            let fx = build_map_fixture(seed, n, regime);
            let entries = materialize_entries::<Payload64B>(&fx);
            let btree: BTreeMap<u64, Payload64B> = entries.iter().copied().collect();
            let m_auto = FrozenIntMap::try_from_entries_with_policy(
                entries.clone(),
                IntRankedPolicy::auto(),
            )
            .expect("auto map");
            let m_sorted = FrozenIntMap::try_from_entries_with_policy(
                entries.clone(),
                IntRankedPolicy::sorted(),
            )
            .expect("sorted map");
            let m_chunked = FrozenIntMap::try_from_entries_with_policy(
                entries.clone(),
                IntRankedPolicy::chunked(),
            )
            .expect("chunked map");
            let m_dense = (regime == KeyRegime::DenseContiguous).then(|| {
                FrozenIntMap::try_from_entries_with_policy(entries, IntRankedPolicy::dense())
                    .expect("dense map")
            });

            let prefix = format!("int_map.{}.{}.n{n}", regime.tag(), Payload64B::TAG);
            let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &FOCUSED_HITS };
            for &pct in hits {
                let batch = try_build_query_batch(
                    seed ^ (support::as_u64(pct) << 16),
                    &fx.sorted_keys,
                    BATCH_LEN,
                    pct,
                )
                .expect("valid batch");
                let expected = verify_map_oracle(&fx, &btree, &m_auto, None, &batch);
                let _ = verify_map_oracle(&fx, &btree, &m_sorted, None, &batch);
                let _ = verify_map_oracle(&fx, &btree, &m_chunked, None, &batch);
                if let Some(dense) = &m_dense {
                    let _ = verify_map_oracle(&fx, &btree, dense, None, &batch);
                }

                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.btree_map.get"),
                    expected,
                    || scalar_get_btree(&btree, &batch.queries),
                );
                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.int_map_auto.get"),
                    expected,
                    || scalar_get_int(&m_auto, &batch.queries),
                );
                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.int_map_sorted.get"),
                    expected,
                    || scalar_get_int(&m_sorted, &batch.queries),
                );
                ctx.run_op(
                    &format!("{prefix}.hit_{pct}.int_map_chunked.get"),
                    expected,
                    || scalar_get_int(&m_chunked, &batch.queries),
                );
                if let Some(dense) = &m_dense {
                    ctx.run_op(
                        &format!("{prefix}.hit_{pct}.int_map_dense.get"),
                        expected,
                        || scalar_get_int(dense, &batch.queries),
                    );
                }
            }
        }
    }
}

fn run_payload_cell<V: BenchPayload + Copy>(ctx: &mut BenchCtx, n: usize) {
    let regime = KeyRegime::ClusteredChunks;
    let seed = SEED_BASE ^ 0x4400 ^ support::as_u64(n);
    let fx = build_map_fixture(seed, n, regime);
    let entries = materialize_entries::<V>(&fx);
    let btree: BTreeMap<u64, V> = entries.iter().copied().collect();
    let int_auto = FrozenIntMap::try_from_entries(entries).expect("valid payload map");

    let pct = if n == 0 { 0 } else { 50 };
    let batch = try_build_query_batch(seed ^ 0x7777, &fx.sorted_keys, BATCH_LEN, pct)
        .expect("valid payload batch");
    let expected = verify_map_oracle(&fx, &btree, &int_auto, None, &batch);
    let prefix = format!("int_map.payload.{}.{}.n{n}", regime.tag(), V::TAG);

    ctx.run_op(
        &format!("{prefix}.hit_{pct}.btree_map.get"),
        expected,
        || scalar_get_btree(&btree, &batch.queries),
    );
    ctx.run_op(
        &format!("{prefix}.hit_{pct}.int_map_auto.get"),
        expected,
        || scalar_get_int(&int_auto, &batch.queries),
    );
}

fn run_payload_and_cold_sweeps(ctx: &mut BenchCtx) {
    for &n in &SECONDARY_SIZES {
        run_payload_cell::<()>(ctx, n);
        run_payload_cell::<u32>(ctx, n);
        run_payload_cell::<Payload64B>(ctx, n);
        run_payload_cell::<Payload256B>(ctx, n);
    }

    let regime = KeyRegime::ClusteredChunks;
    for &n in &COLD_SIZES {
        let seed = SEED_BASE ^ 0x8800 ^ support::as_u64(n);
        let fx = build_map_fixture(seed, n, regime);
        let entries = materialize_entries::<Payload64B>(&fx);
        let btree: BTreeMap<u64, Payload64B> = entries.iter().copied().collect();
        let m_auto = FrozenIntMap::try_from_entries(entries.clone()).expect("cold auto map");
        let m_chunked =
            FrozenIntMap::try_from_entries_with_policy(entries, IntRankedPolicy::chunked())
                .expect("cold chunked map");
        let batch = try_build_query_batch(seed ^ 0xC01D, &fx.sorted_keys, BATCH_LEN, 50)
            .expect("cold batch");
        let expected = verify_map_oracle(&fx, &btree, &m_auto, None, &batch);
        let _ = verify_map_oracle(&fx, &btree, &m_chunked, None, &batch);

        let prefix = format!("int_map.{}.{}.n{n}.hit_50", regime.tag(), Payload64B::TAG);
        ctx.run_cold(&format!("{prefix}.btree_map.cold_get"), expected, || {
            scalar_get_btree(&btree, &batch.queries)
        });
        ctx.run_cold(&format!("{prefix}.int_map_auto.cold_get"), expected, || {
            scalar_get_int(&m_auto, &batch.queries)
        });
        ctx.run_cold(
            &format!("{prefix}.int_map_chunked.cold_get"),
            expected,
            || scalar_get_int(&m_chunked, &batch.queries),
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
    run_policy_and_regime_sweep(&mut ctx);
    run_payload_and_cold_sweeps(&mut ctx);
    support::finish();
}
