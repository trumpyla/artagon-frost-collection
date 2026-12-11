//! Normal stored bag-fiber multimap benchmark suite (`frost-6am.2`, `ADR-0025`).
//!
//! Compares `FrozenOrderedBagMultimap<u64, u64>` against
//! `std::collections::BTreeMap<u64, BTreeMap<u64, u64>>` and
//! `FrozenHashBagMultimap<u64, u64>` against
//! `std::collections::HashMap<u64, HashMap<u64, u64>>` across key counts
//! `N in {64, 1_024, 4_096}` (with ~4 distinct values per key and repeated
//! contributions) and hit rates `{0%, 50%, 100%}` (256 queries per batch).
//!
//! Within each hash family/size pair, Frost and `std` share clones of the same
//! `RandomState` builder. Standard randomized hash layouts still vary across
//! processes even with fixed input seeds.
//!
//! Timing scope:
//! - `lookup.*`, `iter`, `sum`, and `compose`: warm-cache operation timing
//!   only; fixture build, query generation, and exact oracle verification run
//!   outside timing.
//! - `build`, `freeze`, `thaw`: per-invocation setup and final drop of the
//!   produced collection stay outside timing via `measure_with_setup_output`;
//!   internal allocations and drops inside the timed operation remain included.
#![forbid(unsafe_code)]

extern crate frost_stored as frost;

use frost::family::{
    FrozenHashBagMultimap, FrozenOrderedBagMultimap, MutableHashBagMultimap,
    MutableOrderedBagMultimap,
};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::try_build_query_batch;
use frost_test_support::exotic_workloads::random_u64_keys;
use frost_test_support::workload::Rng;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::hint::black_box;

const SEED_BASE: u64 = 0x4652_4f53_5457_3232;
const ALL_SIZES: [usize; 3] = [64, 1_024, 4_096];
const QUICK_SIZES: [usize; 1] = [64];
const HIT_RATES: [usize; 3] = [0, 50, 100];
const QUERY_BATCH_LEN: usize = 256;

const CASE_SUFFIXES: [&str; 16] = [
    "frost.build",
    "std.build",
    "frost.freeze",
    "frost.lookup.hit_0",
    "std.lookup.hit_0",
    "frost.lookup.hit_50",
    "std.lookup.hit_50",
    "frost.lookup.hit_100",
    "std.lookup.hit_100",
    "frost.iter",
    "std.iter",
    "frost.thaw",
    "frost.sum",
    "std.sum",
    "frost.compose",
    "std.compose",
];

fn family_size_selected(family: &str, n: usize) -> bool {
    if support::listing() {
        return true;
    }
    CASE_SUFFIXES
        .iter()
        .any(|suffix| support::matches_filter(&format!("normal.{family}.n{n}.{suffix}")))
}

fn shuffle_slice<T>(rng: &mut Rng, slice: &mut [T]) {
    for i in (1..slice.len()).rev() {
        let j = usize::try_from(rng.below(support::as_u64(i + 1))).expect("index fits usize");
        slice.swap(i, j);
    }
}

struct BagMultimapFixture {
    sorted_keys: Vec<u64>,
    triples_left: Vec<(u64, u64, u64)>,
    triples_right: Vec<(u64, u64, u64)>,
    triples_compose_rhs: Vec<(u64, u64, u64)>,
    oracle_left: BTreeMap<u64, BTreeMap<u64, u64>>,
    total_occ_left: u64,
    iter_checksum: u64,
    sum_total_occ: u64,
    compose_total_occ: u64,
}

fn build_btree_oracle(triples: &[(u64, u64, u64)]) -> BTreeMap<u64, BTreeMap<u64, u64>> {
    let mut map: BTreeMap<u64, BTreeMap<u64, u64>> = BTreeMap::new();
    for &(k, v, c) in triples {
        if c > 0 {
            *map.entry(k).or_default().entry(v).or_insert(0_u64) += c;
        }
    }
    map
}

fn btree_total_occ(map: &BTreeMap<u64, BTreeMap<u64, u64>>) -> u64 {
    map.values().flat_map(|f| f.values().copied()).sum()
}

fn btree_sum(
    left: &BTreeMap<u64, BTreeMap<u64, u64>>,
    right: &BTreeMap<u64, BTreeMap<u64, u64>>,
) -> BTreeMap<u64, BTreeMap<u64, u64>> {
    let mut out = left.clone();
    for (&k, rf) in right {
        let lf = out.entry(k).or_default();
        for (&v, &c) in rf {
            *lf.entry(v).or_insert(0) += c;
        }
    }
    out
}

fn btree_compose(
    left: &BTreeMap<u64, BTreeMap<u64, u64>>,
    right: &BTreeMap<u64, BTreeMap<u64, u64>>,
) -> BTreeMap<u64, BTreeMap<u64, u64>> {
    let mut out: BTreeMap<u64, BTreeMap<u64, u64>> = BTreeMap::new();
    for (&k, lf) in left {
        let mut fiber: BTreeMap<u64, u64> = BTreeMap::new();
        for (&v, &rc) in lf {
            if let Some(rf) = right.get(&v) {
                for (&w, &sc) in rf {
                    *fiber.entry(w).or_insert(0) += rc * sc;
                }
            }
        }
        if !fiber.is_empty() {
            out.insert(k, fiber);
        }
    }
    out
}

fn build_hash_oracle<S: BuildHasher + Clone>(
    triples: &[(u64, u64, u64)],
    hasher: &S,
) -> HashMap<u64, HashMap<u64, u64, S>, S> {
    let mut map: HashMap<u64, HashMap<u64, u64, S>, S> = HashMap::with_hasher(hasher.clone());
    for &(k, v, c) in triples {
        if c > 0 {
            let fiber = map
                .entry(k)
                .or_insert_with(|| HashMap::with_hasher(hasher.clone()));
            *fiber.entry(v).or_insert(0_u64) += c;
        }
    }
    map
}

fn hash_total_occ<S>(map: &HashMap<u64, HashMap<u64, u64, S>, S>) -> u64 {
    map.values().flat_map(|f| f.values().copied()).sum()
}

fn hash_sum<S: BuildHasher + Clone>(
    left: &HashMap<u64, HashMap<u64, u64, S>, S>,
    right: &HashMap<u64, HashMap<u64, u64, S>, S>,
) -> HashMap<u64, HashMap<u64, u64, S>, S> {
    let mut out = left.clone();
    let hasher = left.hasher().clone();
    for (&k, rf) in right {
        let lf = out
            .entry(k)
            .or_insert_with(|| HashMap::with_hasher(hasher.clone()));
        for (&v, &c) in rf {
            *lf.entry(v).or_insert(0) += c;
        }
    }
    out
}

fn hash_compose<S: BuildHasher + Clone>(
    left: &HashMap<u64, HashMap<u64, u64, S>, S>,
    right: &HashMap<u64, HashMap<u64, u64, S>, S>,
) -> HashMap<u64, HashMap<u64, u64, S>, S> {
    let hasher = left.hasher().clone();
    let mut out: HashMap<u64, HashMap<u64, u64, S>, S> = HashMap::with_hasher(hasher.clone());
    for (&k, lf) in left {
        let mut fiber: HashMap<u64, u64, S> = HashMap::with_hasher(hasher.clone());
        for (&v, &rc) in lf {
            if let Some(rf) = right.get(&v) {
                for (&w, &sc) in rf {
                    *fiber.entry(w).or_insert(0) += rc * sc;
                }
            }
        }
        if !fiber.is_empty() {
            out.insert(k, fiber);
        }
    }
    out
}

fn build_fixture(seed: u64, n: usize) -> BagMultimapFixture {
    let corpus = random_u64_keys(n, 0, seed);
    let mut rng = Rng::new(seed ^ 0x424D_4D31);
    let mut triples_left = Vec::with_capacity(n * 5);
    let mut triples_right = Vec::with_capacity(n * 4);
    let mut triples_compose_rhs = Vec::with_capacity(n * 3);

    for (rank, &key) in corpus.keys.iter().enumerate() {
        let base_val = support::as_u64(rank % 64);
        for off in 0_u64..4 {
            let v = base_val.wrapping_add(off * 7) % 128;
            let c = 1_u64 + ((support::as_u64(rank) + off) % 5);
            triples_left.push((key, v, c));
            if (rank + usize::try_from(off).expect("small")) % 3 == 0 {
                triples_left.push((key, v, 1));
            }
        }
        if rank % 2 == 0 {
            for off in 0_u64..3 {
                let v = base_val.wrapping_add(off * 11) % 128;
                triples_right.push((key, v, 1 + (off % 3)));
            }
        }
    }
    // Middle universe 0..128 -> 2..3 outputs each for bounded, dense composition.
    for mid in 0_u64..128 {
        triples_compose_rhs.push((mid, (mid * 3) % 64, 1 + (mid % 4)));
        triples_compose_rhs.push((mid, (mid * 5 + 1) % 64, 2));
    }
    shuffle_slice(&mut rng, &mut triples_left);
    shuffle_slice(&mut rng, &mut triples_right);
    shuffle_slice(&mut rng, &mut triples_compose_rhs);

    let oracle_left = build_btree_oracle(&triples_left);
    let oracle_right = build_btree_oracle(&triples_right);
    let oracle_rhs = build_btree_oracle(&triples_compose_rhs);
    assert_eq!(oracle_left.len(), n);

    let total_occ_left = btree_total_occ(&oracle_left);
    let iter_checksum = oracle_left.iter().fold(0_u64, |acc, (&k, fiber)| {
        fiber
            .iter()
            .fold(acc, |a, (&v, &c)| a.wrapping_add(k ^ v.rotate_left(13) ^ c))
    });
    let sum_total_occ = btree_total_occ(&btree_sum(&oracle_left, &oracle_right));
    let compose_total_occ = btree_total_occ(&btree_compose(&oracle_left, &oracle_rhs));

    BagMultimapFixture {
        sorted_keys: corpus.sorted_keys,
        triples_left,
        triples_right,
        triples_compose_rhs,
        oracle_left,
        total_occ_left,
        iter_checksum,
        sum_total_occ,
        compose_total_occ,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "paired ordered_bag_multimap benchmark cases share one fixture"
)]
fn bench_ordered_bag_multimap(n: usize) {
    let family = "ordered_bag_multimap";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let fx = build_fixture(seed, n);
    let frozen_left = FrozenOrderedBagMultimap::try_from_counts(fx.triples_left.clone())
        .expect("ordered bag multimap fits u64");
    let frozen_right = FrozenOrderedBagMultimap::try_from_counts(fx.triples_right.clone())
        .expect("ordered bag multimap rhs fits u64");
    let frozen_comp_rhs = FrozenOrderedBagMultimap::try_from_counts(fx.triples_compose_rhs.clone())
        .expect("compose rhs fits u64");
    let std_left = fx.oracle_left.clone();
    let std_right = build_btree_oracle(&fx.triples_right);
    let std_comp_rhs = build_btree_oracle(&fx.triples_compose_rhs);

    assert_eq!(
        frozen_left.try_total_occurrences().unwrap(),
        fx.total_occ_left
    );
    // Verify complete normalized fibers (not only total multiplicity) against BTreeMap oracle.
    let ordered_to_btree =
        |mm: &FrozenOrderedBagMultimap<u64, u64>| -> BTreeMap<u64, BTreeMap<u64, u64>> {
            let mut out: BTreeMap<u64, BTreeMap<u64, u64>> = BTreeMap::new();
            for k in mm.keys() {
                let fiber: BTreeMap<u64, u64> = mm.fiber(k).map(|(&v, c)| (v, c)).collect();
                out.insert(*k, fiber);
            }
            out
        };
    assert_eq!(ordered_to_btree(&frozen_left), std_left);
    let frozen_sum = frozen_left.try_sum(&frozen_right).unwrap();
    let expected_sum_oracle = btree_sum(&std_left, &std_right);
    assert_eq!(ordered_to_btree(&frozen_sum), expected_sum_oracle);
    assert_eq!(
        frozen_sum.try_total_occurrences().unwrap(),
        fx.sum_total_occ
    );
    let frozen_comp = frozen_left.try_compose(&frozen_comp_rhs).unwrap();
    let expected_comp_oracle = btree_compose(&std_left, &std_comp_rhs);
    assert_eq!(ordered_to_btree(&frozen_comp), expected_comp_oracle);
    assert_eq!(
        frozen_comp.try_total_occurrences().unwrap(),
        fx.compose_total_occ
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_occ_left,
        || fx.triples_left.clone(),
        |owned| {
            FrozenOrderedBagMultimap::try_from_counts(owned).expect("ordered bag multimap fits")
        },
        |built| built.try_total_occurrences().unwrap(),
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_occ_left,
        || fx.triples_left.clone(),
        |owned| build_btree_oracle(&owned),
        btree_total_occ,
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        fx.total_occ_left,
        || {
            MutableOrderedBagMultimap::try_from_counts(fx.triples_left.clone())
                .expect("mutable ordered bag multimap fits")
        },
        MutableOrderedBagMultimap::freeze,
        |built| built.try_total_occurrences().unwrap(),
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x4100 ^ support::as_u64(hit_pct),
            &fx.sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid ordered_bag_multimap query batch");
        let query_pairs: Vec<(u64, u64)> = batch
            .queries
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                let v = fx
                    .oracle_left
                    .get(&k)
                    .and_then(|f| f.keys().nth(i % f.len()).copied())
                    .unwrap_or(0);
                (k, v)
            })
            .collect();
        let mut expected = 0_u64;
        for &(k, v) in &query_pairs {
            let want = std_left
                .get(&k)
                .and_then(|f| f.get(&v).copied())
                .unwrap_or(0);
            assert_eq!(frozen_left.count(&k, &v), want);
            expected = expected.wrapping_add(want);
        }

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &(k, v) in black_box(&query_pairs) {
                    acc = acc.wrapping_add(black_box(black_box(&frozen_left).count(&k, &v)));
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &(k, v) in black_box(&query_pairs) {
                    let c = black_box(&std_left)
                        .get(&k)
                        .and_then(|f| f.get(&v).copied())
                        .unwrap_or(0);
                    acc = acc.wrapping_add(black_box(c));
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&frozen_left) {
            for (&v, c) in fiber {
                acc = acc.wrapping_add(black_box(k ^ v.rotate_left(13) ^ c));
            }
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&std_left) {
            for (&v, &c) in fiber {
                acc = acc.wrapping_add(black_box(k ^ v.rotate_left(13) ^ c));
            }
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        fx.total_occ_left,
        || frozen_left.clone(),
        FrozenOrderedBagMultimap::thaw,
        |thawed| thawed.try_total_occurrences().unwrap(),
    );

    support::measure(&format!("{prefix}.frost.sum"), fx.sum_total_occ, || {
        let res = black_box(&frozen_left)
            .try_sum(black_box(&frozen_right))
            .expect("sum fits u64");
        black_box(res.try_total_occurrences().unwrap())
    });
    support::measure(&format!("{prefix}.std.sum"), fx.sum_total_occ, || {
        let res = btree_sum(black_box(&std_left), black_box(&std_right));
        black_box(btree_total_occ(&res))
    });

    support::measure(
        &format!("{prefix}.frost.compose"),
        fx.compose_total_occ,
        || {
            let res = black_box(&frozen_left)
                .try_compose(black_box(&frozen_comp_rhs))
                .expect("compose fits u64");
            black_box(res.try_total_occurrences().unwrap())
        },
    );
    support::measure(
        &format!("{prefix}.std.compose"),
        fx.compose_total_occ,
        || {
            let res = btree_compose(black_box(&std_left), black_box(&std_comp_rhs));
            black_box(btree_total_occ(&res))
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash_bag_multimap benchmark cases share one fixture"
)]
fn bench_hash_bag_multimap(n: usize) {
    let family = "hash_bag_multimap";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ 0x4841_5348 ^ support::as_u64(n);
    let fx = build_fixture(seed, n);
    let hasher = RandomState::new();
    let frozen_left =
        FrozenHashBagMultimap::try_from_counts_with_hasher(fx.triples_left.clone(), hasher.clone())
            .expect("hash bag multimap fits");
    let frozen_right = FrozenHashBagMultimap::try_from_counts_with_hasher(
        fx.triples_right.clone(),
        hasher.clone(),
    )
    .expect("hash bag multimap rhs fits");
    let frozen_comp_rhs = FrozenHashBagMultimap::try_from_counts_with_hasher(
        fx.triples_compose_rhs.clone(),
        hasher.clone(),
    )
    .expect("hash compose rhs fits");
    let std_left = build_hash_oracle(&fx.triples_left, &hasher);
    let std_right = build_hash_oracle(&fx.triples_right, &hasher);
    let std_comp_rhs = build_hash_oracle(&fx.triples_compose_rhs, &hasher);

    assert_eq!(
        frozen_left.try_total_occurrences().unwrap(),
        fx.total_occ_left
    );
    assert_eq!(hash_total_occ(&std_left), fx.total_occ_left);
    let hash_to_btree =
        |mm: &FrozenHashBagMultimap<u64, u64, RandomState>| -> BTreeMap<u64, BTreeMap<u64, u64>> {
            let mut out: BTreeMap<u64, BTreeMap<u64, u64>> = BTreeMap::new();
            for (&k, fiber) in mm {
                let norm: BTreeMap<u64, u64> = fiber.map(|(&v, c)| (v, c)).collect();
                out.insert(k, norm);
            }
            out
        };
    let oracle_right = build_btree_oracle(&fx.triples_right);
    let oracle_compose_rhs = build_btree_oracle(&fx.triples_compose_rhs);
    assert_eq!(hash_to_btree(&frozen_left), fx.oracle_left);
    let frozen_sum = frozen_left.try_sum(&frozen_right).unwrap();
    assert_eq!(
        hash_to_btree(&frozen_sum),
        btree_sum(&fx.oracle_left, &oracle_right)
    );
    assert_eq!(
        frozen_sum.try_total_occurrences().unwrap(),
        fx.sum_total_occ
    );
    let frozen_comp = frozen_left.try_compose(&frozen_comp_rhs).unwrap();
    assert_eq!(
        hash_to_btree(&frozen_comp),
        btree_compose(&fx.oracle_left, &oracle_compose_rhs)
    );
    assert_eq!(
        frozen_comp.try_total_occurrences().unwrap(),
        fx.compose_total_occ
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_occ_left,
        || (fx.triples_left.clone(), hasher.clone()),
        |(owned, h)| {
            FrozenHashBagMultimap::try_from_counts_with_hasher(owned, h)
                .expect("hash bag multimap fits")
        },
        |built| built.try_total_occurrences().unwrap(),
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_occ_left,
        || (fx.triples_left.clone(), hasher.clone()),
        |(owned, h)| build_hash_oracle(&owned, &h),
        hash_total_occ,
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        fx.total_occ_left,
        || {
            MutableHashBagMultimap::try_from_counts_with_hasher(
                fx.triples_left.clone(),
                hasher.clone(),
            )
            .expect("mutable hash bag multimap fits")
        },
        MutableHashBagMultimap::freeze,
        |built| built.try_total_occurrences().unwrap(),
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x4200 ^ support::as_u64(hit_pct),
            &fx.sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_bag_multimap query batch");
        let query_pairs: Vec<(u64, u64)> = batch
            .queries
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                let v = fx
                    .oracle_left
                    .get(&k)
                    .and_then(|f| f.keys().nth(i % f.len()).copied())
                    .unwrap_or(0);
                (k, v)
            })
            .collect();
        let mut expected = 0_u64;
        for &(k, v) in &query_pairs {
            let want = std_left
                .get(&k)
                .and_then(|f| f.get(&v).copied())
                .unwrap_or(0);
            assert_eq!(frozen_left.count(&k, &v), want);
            expected = expected.wrapping_add(want);
        }

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &(k, v) in black_box(&query_pairs) {
                    acc = acc.wrapping_add(black_box(black_box(&frozen_left).count(&k, &v)));
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &(k, v) in black_box(&query_pairs) {
                    let c = black_box(&std_left)
                        .get(&k)
                        .and_then(|f| f.get(&v).copied())
                        .unwrap_or(0);
                    acc = acc.wrapping_add(black_box(c));
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&frozen_left) {
            for (&v, c) in fiber {
                acc = acc.wrapping_add(black_box(k ^ v.rotate_left(13) ^ c));
            }
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&std_left) {
            for (&v, &c) in fiber {
                acc = acc.wrapping_add(black_box(k ^ v.rotate_left(13) ^ c));
            }
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        fx.total_occ_left,
        || frozen_left.clone(),
        FrozenHashBagMultimap::thaw,
        |thawed| thawed.try_total_occurrences().unwrap(),
    );

    support::measure(&format!("{prefix}.frost.sum"), fx.sum_total_occ, || {
        let res = black_box(&frozen_left)
            .try_sum(black_box(&frozen_right))
            .expect("hash sum fits u64");
        black_box(res.try_total_occurrences().unwrap())
    });
    support::measure(&format!("{prefix}.std.sum"), fx.sum_total_occ, || {
        let res = hash_sum(black_box(&std_left), black_box(&std_right));
        black_box(hash_total_occ(&res))
    });

    support::measure(
        &format!("{prefix}.frost.compose"),
        fx.compose_total_occ,
        || {
            let res = black_box(&frozen_left)
                .try_compose(black_box(&frozen_comp_rhs))
                .expect("hash compose fits u64");
            black_box(res.try_total_occurrences().unwrap())
        },
    );
    support::measure(
        &format!("{prefix}.std.compose"),
        fx.compose_total_occ,
        || {
            let res = hash_compose(black_box(&std_left), black_box(&std_comp_rhs));
            black_box(hash_total_occ(&res))
        },
    );
}

fn main() {
    support::header();
    let sizes: &[usize] = if support::quick_mode() {
        &QUICK_SIZES
    } else {
        &ALL_SIZES
    };
    for &n in sizes {
        bench_ordered_bag_multimap(n);
        bench_hash_bag_multimap(n);
    }
    support::finish();
}
