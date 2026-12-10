//! Benchmark suite for the frozen approximate filters and the verified
//! `Prefiltered<F, C>` wrapper of `frost-filter` (`T61`, `T63`, `T64`).
//!
//! Compares every filter against the native `std::collections::HashSet`
//! `contains` control across:
//! - Sizes `N in {0, 1_024, 16_384, 262_144}`. `N = 0` runs the `0%` hit cell
//!   only, and preflight rejects a positive requested hit rate.
//! - Exact hit rates `0%`, `10%`, `50%`, `90%`, `100%` over a fixed batch of
//!   `1_000` queries.
//! - Candidates: `FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`,
//!   `FrozenXor16`, `FrozenBlockedBloom` (10 bits per key), and
//!   `Prefiltered<FrozenBinaryFuse8, Frozen<HashSet>>`.
//! - Operations: `may_contain` (filters), `contains` (control and
//!   `Prefiltered`), and `build`. Build cases time construction only: the
//!   setup closure clones the input outside the timed region, and the built
//!   value drops inside it.
//!
//! Every answer is checked outside the timed loops. A filter digest is its
//! exact positive count, and the check also proves that no member query is a
//! false negative. `Prefiltered` and the control must return the exact hit
//! count. With `FROST_BENCH_LIST=1` each case prints its inventory line and
//! timing is skipped.
#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::hint::black_box;

use frost_core::read::{LookupRef, MayContain, SetContains};
use frost_core::{Frozen, SealExt};
use frost_filter::{
    BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
    FrozenXor16, Prefiltered,
};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::{
    BenchFilter, BenchPayload, BenchWorkloadError, QueryBatch, try_build_query_batch,
};
use frost_test_support::exotic_workloads::random_u64_keys;

const SEED_BASE: u64 = 0x4649_4c54_4245_4e43;
const BATCH_LEN: usize = 1_000;
const SIZES: [usize; 4] = [0, 1_024, 16_384, 262_144];
const SCALING_SIZES: [usize; 7] = [64, 256, 1_000, 4_096, 10_000, 50_000, 65_536];
const ALL_HITS: [usize; 5] = [0, 10, 50, 90, 100];
const ZERO_HITS: [usize; 1] = [0];
const BLOOM_BITS: u32 = 10;

type ExactSet = Frozen<HashSet<u64>>;
type ExactMap = Frozen<HashMap<u64, u32>>;
type PrefilteredFuse8 = Prefiltered<FrozenBinaryFuse8<u64>, ExactSet>;
type PrefilteredFuse8Map = Prefiltered<FrozenBinaryFuse8<u64>, ExactMap>;

fn bloom_config() -> BlockedBloomConfig {
    BlockedBloomConfig::bits_per_key(BLOOM_BITS).expect("nonzero bloom bit budget")
}

struct Filters {
    fuse8: FrozenBinaryFuse8<u64>,
    fuse16: FrozenBinaryFuse16<u64>,
    xor8: FrozenXor8<u64>,
    xor16: FrozenXor16<u64>,
    bloom: FrozenBlockedBloom<u64>,
}

impl Filters {
    fn build(keys: &[u64]) -> Self {
        Self {
            fuse8: FrozenBinaryFuse8::try_from_keys(keys.to_vec()).expect("build fuse8"),
            fuse16: FrozenBinaryFuse16::try_from_keys(keys.to_vec()).expect("build fuse16"),
            xor8: FrozenXor8::try_from_keys(keys.to_vec()).expect("build xor8"),
            xor16: FrozenXor16::try_from_keys(keys.to_vec()).expect("build xor16"),
            bloom: FrozenBlockedBloom::try_from_keys(keys.to_vec(), bloom_config())
                .expect("build blocked bloom"),
        }
    }
}

fn build_prefiltered(exact: ExactSet) -> PrefilteredFuse8 {
    Prefiltered::try_build_set(exact, FrozenBinaryFuse8::try_from_keys)
        .expect("build prefiltered fuse8")
}

fn build_prefiltered_map(exact: ExactMap) -> PrefilteredFuse8Map {
    Prefiltered::try_build_map(exact, FrozenBinaryFuse8::try_from_keys)
        .expect("build prefiltered fuse8 map")
}

/// Positive count of `filter` over the batch, after proving that every member
/// query is positive (zero false negatives).
fn verified_positives<F: MayContain<u64>>(
    label: &str,
    filter: &F,
    batch: &QueryBatch,
    members: &HashSet<u64>,
) -> u64 {
    let mut positives = 0_u64;
    for query in &batch.queries {
        let positive = filter.may_contain(query);
        if members.contains(query) {
            assert!(positive, "{label}: false negative for {query}");
        }
        positives += u64::from(positive);
    }
    assert!(positives >= support::as_u64(batch.expected_hits));
    positives
}

fn bench_filter_lookup<F: MayContain<u64>>(
    filter_env: &BenchFilter,
    prefix: &str,
    label: &str,
    filter: &F,
    batch: &QueryBatch,
    members: &HashSet<u64>,
) {
    let expected = verified_positives(label, filter, batch, members);
    let name = format!("{prefix}.{label}.may_contain");
    if filter_env.matches(&name) {
        support::measure(&name, expected, || {
            let mut acc = 0_u64;
            for query in black_box(&batch.queries) {
                acc += u64::from(black_box(filter).may_contain(query));
            }
            acc
        });
    }
}

fn bench_set_contains<C: SetContains<u64>>(
    filter_env: &BenchFilter,
    name: &str,
    set: &C,
    batch: &QueryBatch,
) {
    let expected = support::as_u64(batch.expected_hits);
    let check = batch.queries.iter().filter(|q| set.contains(q)).count();
    assert_eq!(support::as_u64(check), expected, "exact answer: {name}");
    if filter_env.matches(name) {
        support::measure(name, expected, || {
            let mut acc = 0_u64;
            for query in black_box(&batch.queries) {
                acc += u64::from(black_box(set).contains(query));
            }
            acc
        });
    }
}

fn bench_lookups(filter_env: &BenchFilter, n: usize, seed: u64, sorted: &[u64], keys: &[u64]) {
    let members: HashSet<u64> = keys.iter().copied().collect();
    let filters = Filters::build(keys);
    let prefiltered = build_prefiltered(members.clone().seal());
    assert_eq!(MayContain::<u64>::exact_len(&filters.fuse8), n);
    assert_eq!(MayContain::<u64>::exact_len(&filters.bloom), n);

    let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
    for &hit_pct in hits {
        let batch =
            try_build_query_batch(seed ^ support::as_u64(hit_pct), sorted, BATCH_LEN, hit_pct)
                .expect("valid query batch");
        let prefix = format!("filter.random_u64.n{n}.hit_{hit_pct}");

        bench_set_contains(
            filter_env,
            &format!("{prefix}.std_hash_set.contains"),
            &members,
            &batch,
        );
        bench_filter_lookup(
            filter_env,
            &prefix,
            "fuse8",
            &filters.fuse8,
            &batch,
            &members,
        );
        bench_filter_lookup(
            filter_env,
            &prefix,
            "fuse16",
            &filters.fuse16,
            &batch,
            &members,
        );
        bench_filter_lookup(filter_env, &prefix, "xor8", &filters.xor8, &batch, &members);
        bench_filter_lookup(
            filter_env,
            &prefix,
            "xor16",
            &filters.xor16,
            &batch,
            &members,
        );
        bench_filter_lookup(
            filter_env,
            &prefix,
            "blocked_bloom_b10",
            &filters.bloom,
            &batch,
            &members,
        );
        bench_set_contains(
            filter_env,
            &format!("{prefix}.frozen_hash_set.contains"),
            prefiltered.inner(),
            &batch,
        );
        bench_set_contains(
            filter_env,
            &format!("{prefix}.prefiltered_fuse8_hash_set.contains"),
            &prefiltered,
            &batch,
        );
    }
}

fn bench_map_get<C: LookupRef<u64, Value = u32>>(
    filter_env: &BenchFilter,
    name: &str,
    map: &C,
    oracle: &HashMap<u64, u32>,
    batch: &QueryBatch,
) {
    let mut expected = 0_u64;
    let mut hits = 0_usize;
    for query in &batch.queries {
        let want = oracle.get(query).copied();
        let actual = map.get(query).copied();
        assert_eq!(actual, want, "exact map answer: {name}");
        if let Some(v) = want {
            expected = expected.wrapping_add(v.checksum());
            hits += 1;
        }
    }
    assert_eq!(hits, batch.expected_hits, "exact map hit count: {name}");
    if filter_env.matches(name) {
        support::measure(name, expected, || {
            let mut acc = 0_u64;
            for query in black_box(&batch.queries) {
                if let Some(v) = black_box(map).get(query) {
                    acc = acc.wrapping_add(black_box(*v).checksum());
                }
            }
            acc
        });
    }
}

fn bench_prefiltered_maps(
    filter_env: &BenchFilter,
    n: usize,
    seed: u64,
    sorted: &[u64],
    keys: &[u64],
) {
    let entries: Vec<(u64, u32)> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, u32::from_rank(i)))
        .collect();
    let std_map: HashMap<u64, u32> = entries.iter().copied().collect();
    let prefiltered_map = build_prefiltered_map(std_map.clone().seal());

    let hits: &[usize] = if n == 0 { &ZERO_HITS } else { &ALL_HITS };
    for &hit_pct in hits {
        let batch = try_build_query_batch(
            seed ^ 0x4D41 ^ support::as_u64(hit_pct),
            sorted,
            BATCH_LEN,
            hit_pct,
        )
        .expect("valid map query batch");
        let prefix = format!("filter.random_u64.4b.n{n}.hit_{hit_pct}");

        bench_map_get(
            filter_env,
            &format!("{prefix}.std_hash_map.get"),
            &std_map,
            &std_map,
            &batch,
        );
        bench_map_get(
            filter_env,
            &format!("{prefix}.prefiltered_fuse8_hash_map.get"),
            &prefiltered_map,
            &std_map,
            &batch,
        );
    }

    let expected_len = support::as_u64(n);
    let prefix = format!("filter.random_u64.4b.n{n}");
    let ctrl_build = format!("{prefix}.std_hash_map.build");
    if filter_env.matches(&ctrl_build) {
        support::measure_with_setup_output(
            &ctrl_build,
            expected_len,
            || entries.clone(),
            |owned| owned.into_iter().collect::<HashMap<u64, u32>>(),
            |built| support::as_u64(built.len()),
        );
    }
    let cand_build = format!("{prefix}.prefiltered_fuse8_hash_map.build");
    if filter_env.matches(&cand_build) {
        support::measure_with_setup_output(
            &cand_build,
            expected_len,
            || std_map.clone().seal(),
            build_prefiltered_map,
            |built| support::as_u64(built.inner().len()),
        );
    }
}

fn run_build<T>(
    filter_env: &BenchFilter,
    name: &str,
    expected: u64,
    setup: impl FnMut() -> T,
    kernel: impl FnMut(&mut T) -> u64,
) {
    if filter_env.matches(name) {
        support::measure_with_setup(name, expected, setup, kernel);
    }
}

fn bench_builds(filter_env: &BenchFilter, n: usize, keys: &[u64]) {
    let expected = support::as_u64(n);
    let prefix = format!("filter.random_u64.n{n}");

    run_build(
        filter_env,
        &format!("{prefix}.std_hash_set.build"),
        expected,
        || keys.to_vec(),
        |owned| {
            let set: HashSet<u64> = core::mem::take(owned).into_iter().collect();
            support::as_u64(black_box(set).len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.fuse8.build"),
        expected,
        || keys.to_vec(),
        |owned| {
            let filter = FrozenBinaryFuse8::try_from_keys(core::mem::take(owned)).expect("fuse8");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.fuse16.build"),
        expected,
        || keys.to_vec(),
        |owned| {
            let filter = FrozenBinaryFuse16::try_from_keys(core::mem::take(owned)).expect("fuse16");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.xor8.build"),
        expected,
        || keys.to_vec(),
        |owned| {
            let filter = FrozenXor8::try_from_keys(core::mem::take(owned)).expect("xor8");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.xor16.build"),
        expected,
        || keys.to_vec(),
        |owned| {
            let filter = FrozenXor16::try_from_keys(core::mem::take(owned)).expect("xor16");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.blocked_bloom_b10.build"),
        expected,
        || keys.to_vec(),
        |owned| {
            let filter = FrozenBlockedBloom::try_from_keys(core::mem::take(owned), bloom_config())
                .expect("blocked bloom");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.prefiltered_fuse8_hash_set.build"),
        expected,
        || Some(keys.iter().copied().collect::<HashSet<u64>>().seal()),
        |exact| {
            let pair = build_prefiltered(exact.take().expect("setup provides the set"));
            support::as_u64(black_box(pair).inner().len())
        },
    );
}

fn bench_scaling_filter(filter_env: &BenchFilter, n: usize) {
    let prefix = format!("scaling.filter.n{n}");
    let any_selected = support::listing()
        || [
            "hit_50.std_hash_set.contains",
            "hit_50.fuse8.may_contain",
            "hit_50.xor8.may_contain",
            "hit_50.blocked_bloom_b10.may_contain",
            "std_hash_set.build",
            "fuse8.build",
            "xor8.build",
            "blocked_bloom_b10.build",
        ]
        .iter()
        .any(|s| filter_env.matches(&format!("{prefix}.{s}")));
    if !any_selected {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA6_0000 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let members: HashSet<u64> = corpus.keys.iter().copied().collect();
    let fuse8 = FrozenBinaryFuse8::try_from_keys(corpus.keys.clone()).expect("scaling fuse8");
    let xor8 = FrozenXor8::try_from_keys(corpus.keys.clone()).expect("scaling xor8");
    let bloom = FrozenBlockedBloom::try_from_keys(corpus.keys.clone(), bloom_config())
        .expect("scaling bloom");
    let batch = try_build_query_batch(seed ^ 0x0050, &corpus.sorted_keys, BATCH_LEN, 50)
        .expect("valid scaling filter batch");
    let hit_prefix = format!("{prefix}.hit_50");
    bench_set_contains(
        filter_env,
        &format!("{hit_prefix}.std_hash_set.contains"),
        &members,
        &batch,
    );
    bench_filter_lookup(filter_env, &hit_prefix, "fuse8", &fuse8, &batch, &members);
    bench_filter_lookup(filter_env, &hit_prefix, "xor8", &xor8, &batch, &members);
    bench_filter_lookup(
        filter_env,
        &hit_prefix,
        "blocked_bloom_b10",
        &bloom,
        &batch,
        &members,
    );

    let expected = support::as_u64(n);
    run_build(
        filter_env,
        &format!("{prefix}.std_hash_set.build"),
        expected,
        || corpus.keys.clone(),
        |owned| {
            let set: HashSet<u64> = core::mem::take(owned).into_iter().collect();
            support::as_u64(black_box(set).len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.fuse8.build"),
        expected,
        || corpus.keys.clone(),
        |owned| {
            let filter = FrozenBinaryFuse8::try_from_keys(core::mem::take(owned)).expect("fuse8");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.xor8.build"),
        expected,
        || corpus.keys.clone(),
        |owned| {
            let filter = FrozenXor8::try_from_keys(core::mem::take(owned)).expect("xor8");
            support::as_u64(black_box(filter).exact_len())
        },
    );
    run_build(
        filter_env,
        &format!("{prefix}.blocked_bloom_b10.build"),
        expected,
        || corpus.keys.clone(),
        |owned| {
            let filter = FrozenBlockedBloom::try_from_keys(core::mem::take(owned), bloom_config())
                .expect("blocked bloom");
            support::as_u64(black_box(filter).exact_len())
        },
    );
}

fn main() {
    if !support::listing() {
        support::header();
    }
    let filter_env = BenchFilter::from_env();
    for n in SIZES {
        let seed = SEED_BASE ^ support::as_u64(n);
        let corpus = random_u64_keys(n, 0, seed);

        // Preflight invariant: positive hit rates are rejected on N = 0.
        if n == 0 {
            assert_eq!(
                try_build_query_batch(seed ^ 1, &corpus.sorted_keys, BATCH_LEN, 10),
                Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: 10 })
            );
        }

        bench_lookups(&filter_env, n, seed, &corpus.sorted_keys, &corpus.keys);
        bench_builds(&filter_env, n, &corpus.keys);
        bench_prefiltered_maps(&filter_env, n, seed, &corpus.sorted_keys, &corpus.keys);
    }
    if support::scaling_mode() {
        for n in SCALING_SIZES {
            bench_scaling_filter(&filter_env, n);
        }
    }
    support::finish();
}
