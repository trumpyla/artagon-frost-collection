//! Benchmark suite for runtime-constructed [`FrozenMphfSet`] and
//! [`FrozenMphfMap`] minimal perfect hash collections (`T54`).
//!
//! Compares Frost MPHF collections against native `std::collections::HashSet`
//! and `std::collections::HashMap` controls across:
//! - Sizes `N in {0, 64, 1_024, 16_384, 262_144}` (`0%` hit only at `N = 0`,
//!   rejecting positive requested hit rates in preflight)
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%`
//! - Payloads `()` (`zst`), `u32` (`4b`), `Payload64B` (`64b`)
//! - Operations: `contains`, `get`, `get_batch`, `build`, and gated `.cold_get`
//!   (`FROST_BENCH_LLC_BYTES >= 65_536`).
//!
//! Every candidate and control is checked against exact expected digests
//! outside timed loops.
#![forbid(unsafe_code)]

use frost_core::read::BatchValueRef;
use frost_mphf::{FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BenchFilter, BenchPayload, BenchWorkloadError, ColdCacheGate, ColdEvictor, Payload64B,
    try_build_query_batch,
};
use frost_test_support::exotic_workloads::random_u64_keys;
use std::collections::{HashMap, HashSet};
use std::hint::black_box;

const SEED_BASE: u64 = 0x4d50_4846_4245_4e43;
const BATCH_LEN: usize = 1_000;
const SIZES: [usize; 5] = [0, 64, 1_024, 16_384, 262_144];
const SCALING_SIZES: [usize; 6] = [256, 1_000, 4_096, 10_000, 50_000, 65_536];
const PAYLOAD_SIZES: [usize; 4] = [0, 1_024, 16_384, 262_144];
const COLD_SIZES: [usize; 3] = [1_024, 16_384, 262_144];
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
        let cold_gate = ColdCacheGate::from_env("exotic_mphf", &filter);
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

fn bench_set_size(ctx: &mut BenchCtx, n: usize) {
    let seed = SEED_BASE ^ u64::try_from(n).expect("n fits u64");
    let corpus = random_u64_keys(n, 0, seed);
    let sorted = &corpus.sorted_keys;

    // Preflight invariant: positive hit rates MUST be rejected on N = 0.
    if n == 0 {
        assert_eq!(
            try_build_query_batch(seed ^ 1, sorted, BATCH_LEN, 10),
            Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: 10 })
        );
    }

    let std_set: HashSet<u64> = corpus.keys.iter().copied().collect();
    let mphf_set =
        FrozenMphfSet::try_from_unique(corpus.keys.clone()).expect("build FrozenMphfSet");
    assert_eq!(mphf_set.len(), std_set.len());

    let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
    for &hit_pct in hits {
        let batch = try_build_query_batch(
            seed ^ u64::try_from(hit_pct).expect("hit fits u64"),
            sorted,
            BATCH_LEN,
            hit_pct,
        )
        .expect("valid query batch");
        let expected = u64::try_from(batch.expected_hits).expect("hits fit u64");

        // Exact answer verification outside timed loops.
        let std_hits: u64 = batch.queries.iter().filter(|k| std_set.contains(k)).count() as u64;
        let mphf_hits: u64 = batch
            .queries
            .iter()
            .filter(|k| mphf_set.contains(k))
            .count() as u64;
        assert_eq!(std_hits, expected);
        assert_eq!(mphf_hits, expected);

        let ctrl_name = format!("mphf.random_u64.n{n}.hit_{hit_pct}.std_hash_set.contains");
        ctx.run_op(&ctrl_name, expected, || {
            let mut acc = 0_u64;
            for &q in black_box(&batch.queries) {
                acc += u64::from(black_box(&std_set).contains(&q));
            }
            acc
        });

        let cand_name = format!("mphf.random_u64.n{n}.hit_{hit_pct}.mphf_set.contains");
        ctx.run_op(&cand_name, expected, || {
            let mut acc = 0_u64;
            for &q in black_box(&batch.queries) {
                acc += u64::from(black_box(&mphf_set).contains(&q));
            }
            acc
        });
    }

    // Build benchmark (amortized setup clones plain Vec<u64> outside timed region).
    let expected_len = u64::try_from(n).expect("n fits u64");
    let ctrl_build = format!("mphf.random_u64.n{n}.std_hash_set.build");
    ctx.run_setup(
        &ctrl_build,
        expected_len,
        || corpus.keys.clone(),
        |keys| {
            let set: HashSet<u64> = keys.iter().copied().collect();
            black_box(set).len() as u64
        },
    );

    let cand_build = format!("mphf.random_u64.n{n}.mphf_set.build");
    ctx.run_setup(
        &cand_build,
        expected_len,
        || corpus.keys.clone(),
        |keys| {
            let owned = core::mem::take(keys);
            let set = FrozenMphfSet::try_from_unique(owned).expect("build set");
            black_box(set).len() as u64
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "map and static_func cases share one corpus, std_map oracle, and hit-rate query batch"
)]
fn bench_map_payload<V: BenchPayload>(ctx: &mut BenchCtx, n: usize) {
    let payload_label = V::TAG;
    let seed = SEED_BASE ^ 0x2222_0000 ^ u64::try_from(n).expect("n fits u64");
    let corpus = random_u64_keys(n, 0, seed);
    let sorted = &corpus.sorted_keys;

    let entries: Vec<(u64, V)> = corpus
        .keys
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, V::from_rank(i)))
        .collect();
    let std_map: HashMap<u64, V> = entries.iter().cloned().collect();
    let mphf_map =
        FrozenMphfMap::try_from_unique_entries(entries.clone()).expect("build FrozenMphfMap");
    let static_func =
        FrozenStaticFunc::try_from_entries(entries.clone()).expect("build FrozenStaticFunc");
    assert_eq!(static_func.len(), std_map.len());
    assert_eq!(static_func.key_retained_bytes(), 0);

    let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
    for &hit_pct in hits {
        let batch = try_build_query_batch(
            seed ^ 0x3333 ^ u64::try_from(hit_pct).expect("hit fits u64"),
            sorted,
            BATCH_LEN,
            hit_pct,
        )
        .expect("valid map query batch");

        let expected: u64 = batch
            .queries
            .iter()
            .filter_map(|q| std_map.get(q))
            .fold(0_u64, |acc, v| acc.wrapping_add(v.checksum()));
        let check: u64 = batch
            .queries
            .iter()
            .filter_map(|q| mphf_map.get(q))
            .fold(0_u64, |acc, v| acc.wrapping_add(v.checksum()));
        assert_eq!(check, expected);

        let ctrl_get =
            format!("mphf.random_u64.{payload_label}.n{n}.hit_{hit_pct}.std_hash_map.get");
        ctx.run_op(&ctrl_get, expected, || {
            let mut acc = 0_u64;
            for &q in black_box(&batch.queries) {
                if let Some(v) = black_box(&std_map).get(&q) {
                    acc = acc.wrapping_add(v.checksum());
                }
            }
            acc
        });

        let cand_get = format!("mphf.random_u64.{payload_label}.n{n}.hit_{hit_pct}.mphf_map.get");
        ctx.run_op(&cand_get, expected, || {
            let mut acc = 0_u64;
            for &q in black_box(&batch.queries) {
                if let Some(v) = black_box(&mphf_map).get(&q) {
                    acc = acc.wrapping_add(v.checksum());
                }
            }
            acc
        });

        if hit_pct == 50 || n == 0 {
            let mut slots: Vec<Option<&V>> = vec![None; batch.queries.len()];
            mphf_map.get_batch(&batch.queries, &mut slots);
            let batch_check: u64 = slots
                .iter()
                .filter_map(|opt| *opt)
                .fold(0_u64, |acc, v| acc.wrapping_add(v.checksum()));
            assert_eq!(batch_check, expected);

            let cand_batch =
                format!("mphf.random_u64.{payload_label}.n{n}.hit_{hit_pct}.mphf_map.get_batch");
            ctx.run_op(&cand_batch, expected, || {
                slots.fill(None);
                black_box(&mphf_map).get_batch(black_box(&batch.queries), &mut slots);
                slots
                    .iter()
                    .filter_map(|opt| *opt)
                    .fold(0_u64, |acc, v| acc.wrapping_add(v.checksum()))
            });
        }

        // FrozenStaticFunc is member-only on non-empty functions (`[STATIC-FUNC-DOMAIN]`).
        // Non-member queries return an unspecified stored value, so only `hit_100`
        // (n > 0) and empty `eval_if_nonempty` (n == 0) have exact answers.
        if n == 0 && hit_pct == 0 {
            assert!(
                batch
                    .queries
                    .iter()
                    .all(|q| static_func.eval_if_nonempty(q).is_none())
            );
            let empty_eval =
                format!("mphf.random_u64.{payload_label}.n0.hit_0.static_func.eval_if_nonempty");
            ctx.run_op(&empty_eval, 0, || {
                let mut acc = 0_u64;
                for q in black_box(&batch.queries) {
                    if let Some(v) = black_box(&static_func).eval_if_nonempty(q) {
                        acc = acc.wrapping_add(v.checksum());
                    }
                }
                acc
            });
        } else if n > 0 && hit_pct == 100 {
            assert_eq!(batch.expected_hits, BATCH_LEN);
            for q in &batch.queries {
                let want = std_map.get(q).expect("hit_100 query is a member");
                assert_eq!(static_func.eval_unchecked_member(q), want);
            }
            let refs: Vec<&u64> = batch.queries.iter().collect();
            let mut out: Vec<&V> = vec![&static_func.values()[0]; refs.len()];
            static_func.eval_unchecked_member_ref_batch(&refs, &mut out);
            for (q, &actual) in batch.queries.iter().zip(&out) {
                let want = std_map.get(q).expect("hit_100 query is a member");
                assert_eq!(actual, want);
            }

            let eval_name =
                format!("mphf.random_u64.{payload_label}.n{n}.hit_100.static_func.eval");
            ctx.run_op(&eval_name, expected, || {
                let mut acc = 0_u64;
                for q in black_box(&batch.queries) {
                    acc = acc.wrapping_add(
                        black_box(black_box(&static_func).eval_unchecked_member(q)).checksum(),
                    );
                }
                acc
            });

            let eval_batch_name =
                format!("mphf.random_u64.{payload_label}.n{n}.hit_100.static_func.eval_batch");
            ctx.run_op(&eval_batch_name, expected, || {
                black_box(&static_func)
                    .eval_unchecked_member_ref_batch(black_box(&refs), black_box(&mut out));
                out.iter()
                    .fold(0_u64, |acc, v| acc.wrapping_add(black_box(v).checksum()))
            });
        }

        if COLD_SIZES.contains(&n) && payload_label == "4b" && (hit_pct == 0 || hit_pct == 50) {
            bench_map_cold(
                ctx,
                n,
                payload_label,
                hit_pct,
                expected,
                &batch.queries,
                &std_map,
                &mphf_map,
            );
        }
    }

    if payload_label == "4b" {
        let expected_len = support::as_u64(n);
        let ctrl_build = format!("mphf.random_u64.{payload_label}.n{n}.std_hash_map.build");
        if ctx.filter.matches(&ctrl_build) {
            support::measure_with_setup_output(
                &ctrl_build,
                expected_len,
                || entries.clone(),
                |owned| owned.into_iter().collect::<HashMap<u64, V>>(),
                |built| support::as_u64(built.len()),
            );
        }
        let map_build = format!("mphf.random_u64.{payload_label}.n{n}.mphf_map.build");
        if ctx.filter.matches(&map_build) {
            support::measure_with_setup_output(
                &map_build,
                expected_len,
                || entries.clone(),
                |owned| FrozenMphfMap::try_from_unique_entries(owned).expect("build mphf_map"),
                |built| support::as_u64(built.len()),
            );
        }
        let sf_build = format!("mphf.random_u64.{payload_label}.n{n}.static_func.build");
        if ctx.filter.matches(&sf_build) {
            support::measure_with_setup_output(
                &sf_build,
                expected_len,
                || entries.clone(),
                |owned| FrozenStaticFunc::try_from_entries(owned).expect("build static_func"),
                |built| support::as_u64(built.len()),
            );
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "cold benchmark helper receives explicit dataset dimensions and maps"
)]
fn bench_map_cold<V: BenchPayload>(
    ctx: &mut BenchCtx,
    n: usize,
    payload_label: &str,
    hit_pct: usize,
    expected: u64,
    queries: &[u64],
    std_map: &HashMap<u64, V>,
    mphf_map: &FrozenMphfMap<u64, V>,
) {
    let ctrl_cold =
        format!("mphf.random_u64.{payload_label}.n{n}.hit_{hit_pct}.std_hash_map.cold_get");
    ctx.run_cold(&ctrl_cold, expected, || {
        let mut acc = 0_u64;
        for &q in black_box(queries) {
            if let Some(v) = black_box(std_map).get(&q) {
                acc = acc.wrapping_add(v.checksum());
            }
        }
        acc
    });

    let cand_cold = format!("mphf.random_u64.{payload_label}.n{n}.hit_{hit_pct}.mphf_map.cold_get");
    ctx.run_cold(&cand_cold, expected, || {
        let mut acc = 0_u64;
        for &q in black_box(queries) {
            if let Some(v) = black_box(mphf_map).get(&q) {
                acc = acc.wrapping_add(v.checksum());
            }
        }
        acc
    });
}

fn bench_scaling_mphf_map(ctx: &BenchCtx, n: usize) {
    let prefix = format!("scaling.mphf_map.n{n}");
    let any_selected = support::listing()
        || [
            "hit_50.std_hash_map.get",
            "hit_50.mphf_map.get",
            "hit_100.std_hash_map.get",
            "hit_100.mphf_map.get",
            "std_hash_map.build",
            "mphf_map.build",
        ]
        .iter()
        .any(|s| ctx.filter.matches(&format!("{prefix}.{s}")));
    if !any_selected {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA5_0000 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let sorted = &corpus.sorted_keys;
    let entries: Vec<(u64, u32)> = corpus
        .keys
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, u32::from_rank(i)))
        .collect();
    let std_map: HashMap<u64, u32> = entries.iter().copied().collect();
    let mphf_map =
        FrozenMphfMap::try_from_unique_entries(entries.clone()).expect("scaling mphf_map");

    for hit_pct in [50_usize, 100] {
        let batch = try_build_query_batch(
            seed ^ 0x3355 ^ support::as_u64(hit_pct),
            sorted,
            BATCH_LEN,
            hit_pct,
        )
        .expect("valid scaling mphf query batch");
        let expected: u64 = batch
            .queries
            .iter()
            .filter_map(|q| std_map.get(q))
            .fold(0_u64, |acc, v| acc.wrapping_add(v.checksum()));
        let check: u64 = batch
            .queries
            .iter()
            .filter_map(|q| mphf_map.get(q))
            .fold(0_u64, |acc, v| acc.wrapping_add(v.checksum()));
        assert_eq!(check, expected);

        ctx.run_op(
            &format!("{prefix}.hit_{hit_pct}.std_hash_map.get"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(v) = black_box(&std_map).get(&q) {
                        acc = acc.wrapping_add(v.checksum());
                    }
                }
                acc
            },
        );
        ctx.run_op(
            &format!("{prefix}.hit_{hit_pct}.mphf_map.get"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(v) = black_box(&mphf_map).get(&q) {
                        acc = acc.wrapping_add(v.checksum());
                    }
                }
                acc
            },
        );
    }

    let expected_len = support::as_u64(n);
    let ctrl_build = format!("{prefix}.std_hash_map.build");
    if ctx.filter.matches(&ctrl_build) {
        support::measure_with_setup_output(
            &ctrl_build,
            expected_len,
            || entries.clone(),
            |owned| owned.into_iter().collect::<HashMap<u64, u32>>(),
            |built| support::as_u64(built.len()),
        );
    }
    let cand_build = format!("{prefix}.mphf_map.build");
    if ctx.filter.matches(&cand_build) {
        support::measure_with_setup_output(
            &cand_build,
            expected_len,
            || entries.clone(),
            |owned| FrozenMphfMap::try_from_unique_entries(owned).expect("scaling mphf build"),
            |built| support::as_u64(built.len()),
        );
    }
}

fn main() {
    if !support::listing() {
        support::header();
    }
    let mut ctx = BenchCtx::from_env();

    for &n in &SIZES {
        bench_set_size(&mut ctx, n);
    }

    for &n in &PAYLOAD_SIZES {
        bench_map_payload::<()>(&mut ctx, n);
        bench_map_payload::<u32>(&mut ctx, n);
        bench_map_payload::<Payload64B>(&mut ctx, n);
    }
    if support::scaling_mode() {
        for &n in &SCALING_SIZES {
            bench_scaling_mphf_map(&ctx, n);
        }
    }
    support::finish();
}
