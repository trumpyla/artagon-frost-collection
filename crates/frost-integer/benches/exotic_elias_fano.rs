//! Benchmark suite for the `EliasFano` profile and `FrozenRankSelectBitSet`
//! (`T53`).
//!
//! Candidates are [`FrozenEliasFanoSet<u64>`], [`FrozenEliasFanoMap<u64, u32>`]
//! and [`FrozenRankSelectBitSet`]. The controls are native standard-library
//! operations on the same keys: `BTreeSet`/`BTreeMap` lookups and ranges, and
//! binary search or indexing of a sorted `Vec`. `BTreeSet` has no rank or
//! select, so the sorted `Vec` is the control for those.
//!
//! Corpora: `monotone_gap16`, `monotone_gap256` and
//! `elias_fano_seam_8k_span_32767` (`n = 8,192` each) for the profile, and the
//! long-run bit sets of `262,144` and `1,048,576` bits for rank/select.
//!
//! Every case computes a digest of its answers. The expected digest comes
//! from the `BTreeSet`/`BTreeMap` or bit-position oracle before timing, and
//! `measure` checks it. Query batches and collections are built outside the
//! timed region. The `build` cases time construction and the drop of the
//! result; their input is cloned outside the timed region.
#![forbid(unsafe_code)]

use frost_integer::succinct::{FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::BenchFilter;
use frost_test_support::exotic_workloads::{
    BITSET_UNIVERSE_1M, BITSET_UNIVERSE_256K, EliasFanoCorpus, RankSelectBitSetCorpus,
    dense_long_one_runs_bitset, elias_fano_seam_8k_span_32767, monotone_gap16, monotone_gap16_n,
    monotone_gap256, sparse_long_zero_runs_bitset,
};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;

const BATCH_LEN: usize = 1_024;
const SCALING_SIZES: [usize; 9] = [64, 256, 1_000, 1_024, 4_096, 10_000, 16_384, 50_000, 65_536];

struct Ctx {
    filter: BenchFilter,
}

impl Ctx {
    fn run(&self, name: &str, expected: u64, kernel: impl FnMut() -> u64) {
        if self.filter.matches(name) {
            support::measure(name, expected, kernel);
        }
    }

    fn run_build<T>(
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
}

/// Deterministic `splitmix64` stream.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % support::as_u64(bound)).expect("below a usize bound")
    }
}

fn mix(digest: u64, value: u64) -> u64 {
    (digest ^ value).wrapping_mul(0x0000_0100_0000_01B3)
}

fn digest_keys(answers: impl Iterator<Item = Option<u64>>) -> u64 {
    answers.fold(0xCBF2_9CE4_8422_2325, |digest, answer| {
        mix(digest, answer.map_or(u64::MAX - 1, |key| key ^ 0x5555))
    })
}

fn digest_counts(answers: impl Iterator<Item = usize>) -> u64 {
    answers.fold(0xCBF2_9CE4_8422_2325, |digest, answer| {
        mix(digest, support::as_u64(answer))
    })
}

/// Half stored keys and half absent keys, in a fixed shuffled order.
fn mixed_queries(corpus: &EliasFanoCorpus, seed: u64) -> Vec<u64> {
    let mut rng = Rng(seed);
    (0..BATCH_LEN)
        .map(|slot| {
            if slot % 2 == 0 {
                corpus.keys[rng.below(corpus.keys.len())]
            } else {
                corpus.absent_queries[rng.below(corpus.absent_queries.len())]
            }
        })
        .collect()
}

fn bench_profile(ctx: &Ctx, name: &str, corpus: &EliasFanoCorpus, seed: u64) {
    let keys = &corpus.keys;
    let oracle: BTreeSet<u64> = keys.iter().copied().collect();
    let set = FrozenEliasFanoSet::try_from_sorted_unique(keys.clone())
        .expect("a calibrated corpus ascends strictly");
    assert!(set.iter().eq(oracle.iter().copied()));
    let queries = mixed_queries(corpus, seed);
    let mut rng = Rng(seed ^ 0xA5A5);
    let indexes: Vec<usize> = (0..BATCH_LEN).map(|_| rng.below(keys.len())).collect();

    let hits = digest_counts(queries.iter().map(|q| usize::from(oracle.contains(q))));
    ctx.run(&format!("ef.{name}.contains"), hits, || {
        digest_counts(
            queries
                .iter()
                .map(|q| usize::from(set.contains(black_box(q)))),
        )
    });
    ctx.run(&format!("btree.{name}.contains"), hits, || {
        digest_counts(
            queries
                .iter()
                .map(|q| usize::from(oracle.contains(black_box(q)))),
        )
    });
    ctx.run(&format!("sorted_vec.{name}.contains"), hits, || {
        digest_counts(
            queries
                .iter()
                .map(|q| usize::from(keys.binary_search(black_box(q)).is_ok())),
        )
    });

    let ranks = digest_counts(queries.iter().map(|q| oracle.range(..q).count()));
    ctx.run(&format!("ef.{name}.rank"), ranks, || {
        digest_counts(queries.iter().map(|q| set.rank(black_box(q))))
    });
    ctx.run(&format!("sorted_vec.{name}.rank"), ranks, || {
        digest_counts(
            queries
                .iter()
                .map(|q| keys.partition_point(|key| key < black_box(q))),
        )
    });

    let selected = digest_keys(indexes.iter().map(|&i| oracle.iter().nth(i).copied()));
    ctx.run(&format!("ef.{name}.select"), selected, || {
        digest_keys(indexes.iter().map(|&i| set.select(black_box(i))))
    });
    ctx.run(&format!("sorted_vec.{name}.select"), selected, || {
        digest_keys(indexes.iter().map(|&i| keys.get(black_box(i)).copied()))
    });

    bench_neighbors(ctx, name, &set, &oracle, &queries);
    bench_build(ctx, name, keys);
    bench_map(ctx, name, keys, &queries);
}

/// `next_geq`, `prev_leq` and full traversal against `BTreeSet` ranges.
fn bench_neighbors(
    ctx: &Ctx,
    name: &str,
    set: &FrozenEliasFanoSet<u64>,
    oracle: &BTreeSet<u64>,
    queries: &[u64],
) {
    let successors = digest_keys(queries.iter().map(|q| oracle.range(q..).next().copied()));
    ctx.run(&format!("ef.{name}.next_geq"), successors, || {
        digest_keys(queries.iter().map(|q| set.next_geq(black_box(q))))
    });
    ctx.run(&format!("btree.{name}.next_geq"), successors, || {
        digest_keys(
            queries
                .iter()
                .map(|q| oracle.range(black_box(q)..).next().copied()),
        )
    });

    let predecessors = digest_keys(
        queries
            .iter()
            .map(|q| oracle.range(..=q).next_back().copied()),
    );
    ctx.run(&format!("ef.{name}.prev_leq"), predecessors, || {
        digest_keys(queries.iter().map(|q| set.prev_leq(black_box(q))))
    });
    ctx.run(&format!("btree.{name}.prev_leq"), predecessors, || {
        digest_keys(
            queries
                .iter()
                .map(|q| oracle.range(..=black_box(q)).next_back().copied()),
        )
    });

    let all = digest_keys(oracle.iter().map(|&key| Some(key)));
    ctx.run(&format!("ef.{name}.iter"), all, || {
        digest_keys(black_box(set).iter().map(Some))
    });
    ctx.run(&format!("btree.{name}.iter"), all, || {
        digest_keys(black_box(oracle).iter().map(|&key| Some(key)))
    });
}

/// Construction from sorted unique keys. The timed region includes the drop
/// of the result; the input clone is outside it.
fn bench_build(ctx: &Ctx, name: &str, keys: &[u64]) {
    let len = support::as_u64(keys.len());
    ctx.run_build(
        &format!("ef.{name}.build"),
        len,
        || keys.to_vec(),
        |input| {
            let built = FrozenEliasFanoSet::try_from_sorted_unique(std::mem::take(input))
                .expect("a calibrated corpus ascends strictly");
            support::as_u64(built.len())
        },
    );
    ctx.run_build(
        &format!("btree.{name}.build"),
        len,
        || keys.to_vec(),
        |input| {
            let built: BTreeSet<u64> = std::mem::take(input).into_iter().collect();
            support::as_u64(built.len())
        },
    );
}

/// Map lookups against `BTreeMap::get`.
fn bench_map(ctx: &Ctx, name: &str, keys: &[u64], queries: &[u64]) {
    let value_of = |key: u64| u32::try_from(key % 1_000_003).expect("below 2^20");
    let map_oracle: BTreeMap<u64, u32> = keys.iter().map(|&key| (key, value_of(key))).collect();
    let map = FrozenEliasFanoMap::try_from_sorted_unique(
        keys.iter().map(|&key| (key, value_of(key))).collect(),
    )
    .expect("a calibrated corpus ascends strictly");
    assert!(map.shares_storage_with(&map.keys_set()));
    let values = digest_keys(
        queries
            .iter()
            .map(|q| map_oracle.get(q).map(|&value| u64::from(value))),
    );
    ctx.run(&format!("ef_map.{name}.get"), values, || {
        digest_keys(
            queries
                .iter()
                .map(|q| map.get(black_box(q)).map(|&value| u64::from(value))),
        )
    });
    ctx.run(&format!("btree_map.{name}.get"), values, || {
        digest_keys(
            queries
                .iter()
                .map(|q| map_oracle.get(black_box(q)).map(|&value| u64::from(value))),
        )
    });
}

fn bench_bits(ctx: &Ctx, name: &str, corpus: &RankSelectBitSetCorpus, seed: u64) {
    let universe = corpus.universe_len;
    let bits = FrozenRankSelectBitSet::try_from_words(universe, corpus.words.clone())
        .expect("the corpus universe is below the cap");
    let ones: Vec<usize> = corpus.set_bits.iter().map(|&pos| pos as usize).collect();
    assert!(bits.values().eq(ones.iter().copied()));
    let mut member = vec![false; universe];
    for &pos in &ones {
        member[pos] = true;
    }
    let zeros: Vec<usize> = (0..universe).filter(|&pos| !member[pos]).collect();
    assert_eq!(zeros.len(), corpus.zeros_count);

    let mut rng = Rng(seed);
    let positions: Vec<usize> = (0..BATCH_LEN).map(|_| rng.below(universe + 1)).collect();
    let one_indexes: Vec<usize> = (0..BATCH_LEN).map(|_| rng.below(ones.len())).collect();
    let zero_indexes: Vec<usize> = (0..BATCH_LEN).map(|_| rng.below(zeros.len())).collect();
    let as_key = |pos: Option<usize>| pos.map(support::as_u64);

    let ranks = digest_counts(
        positions
            .iter()
            .map(|&pos| ones.partition_point(|&one| one < pos)),
    );
    ctx.run(&format!("rank_select.{name}.rank1"), ranks, || {
        digest_counts(positions.iter().map(|&pos| bits.rank1(black_box(pos))))
    });
    ctx.run(&format!("sorted_positions.{name}.rank1"), ranks, || {
        digest_counts(
            positions
                .iter()
                .map(|&pos| ones.partition_point(|&one| one < black_box(pos))),
        )
    });

    let selected_ones = digest_keys(one_indexes.iter().map(|&i| as_key(ones.get(i).copied())));
    ctx.run(
        &format!("rank_select.{name}.select1"),
        selected_ones,
        || {
            digest_keys(
                one_indexes
                    .iter()
                    .map(|&i| as_key(bits.select1(black_box(i)))),
            )
        },
    );
    ctx.run(
        &format!("sorted_positions.{name}.select1"),
        selected_ones,
        || {
            digest_keys(
                one_indexes
                    .iter()
                    .map(|&i| as_key(ones.get(black_box(i)).copied())),
            )
        },
    );

    let selected_zeros = digest_keys(zero_indexes.iter().map(|&i| as_key(zeros.get(i).copied())));
    ctx.run(
        &format!("rank_select.{name}.select0"),
        selected_zeros,
        || {
            digest_keys(
                zero_indexes
                    .iter()
                    .map(|&i| as_key(bits.select0(black_box(i)))),
            )
        },
    );
    ctx.run(
        &format!("sorted_positions.{name}.select0"),
        selected_zeros,
        || {
            digest_keys(
                zero_indexes
                    .iter()
                    .map(|&i| as_key(zeros.get(black_box(i)).copied())),
            )
        },
    );
}

fn build_clustered_corpus(n: usize, seed: u64) -> EliasFanoCorpus {
    let mut rng = Rng(seed);
    let mut keys = Vec::with_capacity(n);
    let mut cur = 1_024_u64;
    let mut in_cluster = 0_usize;
    for _ in 0..n {
        keys.push(cur);
        in_cluster += 1;
        if in_cluster >= 64 {
            in_cluster = 0;
            cur += 2_048 + rng.next() % 2_048;
        } else {
            cur += 1 + (rng.next() % 3);
        }
    }
    let min_key = keys[0];
    let max_key = *keys.last().expect("nonempty clustered corpus");
    let span = max_key - min_key;
    let mut absent_queries = Vec::with_capacity(BATCH_LEN);
    let mut probe = min_key.saturating_sub(1);
    absent_queries.push(probe);
    for w in keys.windows(2) {
        if absent_queries.len() >= BATCH_LEN {
            break;
        }
        if w[1] - w[0] > 1 {
            absent_queries.push(w[0] + 1);
        }
    }
    probe = max_key + 1;
    while absent_queries.len() < BATCH_LEN {
        absent_queries.push(probe);
        probe += 1;
    }
    let avg_gap = span / support::as_u64(n);
    let suggested_low_bits = if avg_gap == 0 { 0 } else { avg_gap.ilog2() };
    EliasFanoCorpus {
        keys,
        min_key,
        max_key,
        span,
        universe_len: span + 1,
        suggested_low_bits,
        absent_queries,
    }
}

fn bench_scaling_ef(ctx: &Ctx, n: usize) {
    let prefix = format!("scaling.ef.n{n}");
    let any_selected = support::listing()
        || [
            "ef.contains",
            "sorted_vec.contains",
            "btree.contains",
            "ef.select",
            "sorted_vec.select",
            "ef.build",
            "btree.build",
        ]
        .iter()
        .any(|s| ctx.filter.matches(&format!("{prefix}.{s}")));
    if !any_selected {
        return;
    }
    let seed = 0x5CA7_0000 ^ support::as_u64(n);
    let corpus = monotone_gap16_n(n, seed);
    let keys = &corpus.keys;
    let oracle: BTreeSet<u64> = keys.iter().copied().collect();
    let set = FrozenEliasFanoSet::try_from_sorted_unique(keys.clone())
        .expect("scaling ef corpus ascends strictly");
    let queries = mixed_queries(&corpus, seed ^ 0x1111);
    let mut rng = Rng(seed ^ 0xA5A5);
    let indexes: Vec<usize> = (0..BATCH_LEN).map(|_| rng.below(keys.len())).collect();

    let hits = digest_counts(queries.iter().map(|q| usize::from(oracle.contains(q))));
    ctx.run(&format!("{prefix}.ef.contains"), hits, || {
        digest_counts(
            queries
                .iter()
                .map(|q| usize::from(set.contains(black_box(q)))),
        )
    });
    ctx.run(&format!("{prefix}.sorted_vec.contains"), hits, || {
        digest_counts(
            queries
                .iter()
                .map(|q| usize::from(keys.binary_search(black_box(q)).is_ok())),
        )
    });
    ctx.run(&format!("{prefix}.btree.contains"), hits, || {
        digest_counts(
            queries
                .iter()
                .map(|q| usize::from(oracle.contains(black_box(q)))),
        )
    });

    let selected = digest_keys(indexes.iter().map(|&i| oracle.iter().nth(i).copied()));
    ctx.run(&format!("{prefix}.ef.select"), selected, || {
        digest_keys(indexes.iter().map(|&i| set.select(black_box(i))))
    });
    ctx.run(&format!("{prefix}.sorted_vec.select"), selected, || {
        digest_keys(indexes.iter().map(|&i| keys.get(black_box(i)).copied()))
    });

    let len = support::as_u64(keys.len());
    ctx.run_build(
        &format!("{prefix}.ef.build"),
        len,
        || keys.clone(),
        |input| {
            let built = FrozenEliasFanoSet::try_from_sorted_unique(std::mem::take(input))
                .expect("scaling ef corpus ascends strictly");
            support::as_u64(built.len())
        },
    );
    ctx.run_build(
        &format!("{prefix}.btree.build"),
        len,
        || keys.clone(),
        |input| {
            let built: BTreeSet<u64> = std::mem::take(input).into_iter().collect();
            support::as_u64(built.len())
        },
    );
}

fn main() {
    let ctx = Ctx {
        filter: BenchFilter::from_env(),
    };
    if !support::listing() {
        support::header();
    }
    bench_profile(&ctx, "gap16", &monotone_gap16(), 0xEF16);
    bench_profile(&ctx, "gap256", &monotone_gap256(), 0xEF25);
    bench_profile(&ctx, "seam", &elias_fano_seam_8k_span_32767(), 0xEF5E);
    bench_profile(
        &ctx,
        "clustered",
        &build_clustered_corpus(8_192, 0xEFC1),
        0xEFC1,
    );
    for (label, universe) in [("256k", BITSET_UNIVERSE_256K), ("1m", BITSET_UNIVERSE_1M)] {
        bench_bits(
            &ctx,
            &format!("sparse_{label}"),
            &sparse_long_zero_runs_bitset(universe),
            0xB175,
        );
        bench_bits(
            &ctx,
            &format!("dense_{label}"),
            &dense_long_one_runs_bitset(universe),
            0xB17D,
        );
    }
    if support::scaling_mode() {
        for &n in &SCALING_SIZES {
            bench_scaling_ef(&ctx, n);
        }
    }
    support::finish();
}
