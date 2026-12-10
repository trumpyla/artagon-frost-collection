//! Normal stored hash-set, hash-map, and ordered-map benchmark suite (`frost-wou.11`).
//!
//! Compares `FrozenHashSet<u64>`, `FrozenHashMap<u64, u64>`, and
//! `FrozenOrderedMap<u64, u64>` against `std::collections::{HashSet, HashMap,
//! BTreeMap}` across sizes `N in {64, 4_096, 65_536}` and hit rates
//! `{0%, 50%, 100%}` (256 queries per batch).
//!
//! Within each hash family/size pair, Frost and `std` share clones of the same
//! `RandomState` builder so per-pair probe costs are comparable. Note that
//! randomized hash layouts still vary across processes even for fixed input
//! seeds; run multiple rounds to measure cross-process variance.
//!
//! Timing scope:
//! - `lookup.*` and `iter`: warm-cache operation timing only; fixture build,
//!   query generation, and exact per-query / full-traversal oracle validation
//!   run outside timing.
//! - `build`, `freeze`, `thaw`: per-invocation setup (`Vec` clone or prebuilt
//!   partner) and final drop of the produced collection stay outside timing via
//!   `measure_with_setup_output`; internal allocations and drops performed by
//!   the timed operation itself remain included.
#![forbid(unsafe_code)]

extern crate frost_stored as frost;

use frost::family::{
    FrozenHashMap, FrozenHashSet, FrozenOrderedMap, MutableHashMap, MutableHashSet,
    MutableOrderedMap,
};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::try_build_query_batch;
use frost_test_support::exotic_workloads::random_u64_keys;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::RandomState;
use std::hint::black_box;

const SEED_BASE: u64 = 0x4652_4f53_5457_3131;
const ALL_SIZES: [usize; 3] = [64, 4_096, 65_536];
const QUICK_SIZES: [usize; 1] = [64];
const SCALING_POW2_GAP_SIZES: [usize; 3] = [256, 1_024, 16_384];
const SCALING_NON_POW2_SIZES: [usize; 5] = [1_000, 4_095, 4_097, 10_000, 50_000];
const SCALING_STRING_SIZES: [usize; 3] = [1_000, 4_096, 16_384];
const HIT_RATES: [usize; 3] = [0, 50, 100];
const QUERY_BATCH_LEN: usize = 256;

const FAMILY_CASE_SUFFIXES: [&str; 12] = [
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
];

#[inline]
const fn map_value(key: u64) -> u64 {
    key.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x517C_C1B7_2722_0A95
}

fn family_size_selected(family: &str, n: usize) -> bool {
    if support::listing() {
        return true;
    }
    FAMILY_CASE_SUFFIXES
        .iter()
        .any(|suffix| support::matches_filter(&format!("normal.{family}.n{n}.{suffix}")))
}

fn verify_set_exact(label: &str, actual: Vec<u64>, expected_sorted: &[u64]) -> u64 {
    let mut canonical = actual;
    canonical.sort_unstable();
    assert_eq!(canonical, expected_sorted, "exact set output: {label}");
    canonical.iter().fold(0_u64, |acc, &k| acc.wrapping_add(k))
}

fn verify_map_exact(
    label: &str,
    mut actual: Vec<(u64, u64)>,
    expected_sorted: &[(u64, u64)],
    sort_actual: bool,
) -> u64 {
    if sort_actual {
        actual.sort_unstable_by_key(|&(k, _)| k);
    }
    assert_eq!(actual, expected_sorted, "exact map output: {label}");
    actual
        .iter()
        .fold(0_u64, |acc, &(k, v)| acc.wrapping_add(k ^ v))
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash_set build/freeze/lookup/iter/thaw cases share one fixture and RandomState"
)]
fn bench_hash_set(n: usize) {
    let family = "hash_set";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let keys = &corpus.keys;
    let sorted_keys = &corpus.sorted_keys;
    let oracle: BTreeSet<u64> = sorted_keys.iter().copied().collect();
    let expected_sum = sorted_keys
        .iter()
        .fold(0_u64, |acc, &k| acc.wrapping_add(k));
    let expected_len = support::as_u64(n);

    let hasher = RandomState::new();
    let frozen = FrozenHashSet::from_iter_with_hasher(keys.iter().copied(), hasher.clone());
    let mut std_set = HashSet::with_capacity_and_hasher(keys.len(), hasher.clone());
    std_set.extend(keys.iter().copied());

    assert_eq!(
        verify_set_exact(
            "hash_set.frost",
            frozen.iter().copied().collect(),
            sorted_keys
        ),
        expected_sum
    );
    assert_eq!(
        verify_set_exact(
            "hash_set.std",
            std_set.iter().copied().collect(),
            sorted_keys
        ),
        expected_sum
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        expected_len,
        || keys.clone(),
        |owned| FrozenHashSet::from_iter_with_hasher(owned, hasher.clone()),
        |built| {
            let sum = verify_set_exact(
                "hash_set.frost.build",
                built.iter().copied().collect(),
                sorted_keys,
            );
            assert_eq!(sum, expected_sum);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        expected_len,
        || keys.clone(),
        |owned| {
            let mut set = HashSet::with_capacity_and_hasher(owned.len(), hasher.clone());
            set.extend(owned);
            set
        },
        |built| {
            let sum = verify_set_exact(
                "hash_set.std.build",
                built.iter().copied().collect(),
                sorted_keys,
            );
            assert_eq!(sum, expected_sum);
            support::as_u64(built.len())
        },
    );
    let move_batch_k = if n <= 64 {
        256
    } else if n <= 4_096 {
        64
    } else {
        16
    };
    support::measure_batched_setup_output(
        &format!("{prefix}.frost.freeze"),
        expected_len,
        move_batch_k,
        || MutableHashSet::from_iter_with_hasher(keys.iter().copied(), hasher.clone()),
        MutableHashSet::freeze,
        |built| {
            let sum = verify_set_exact(
                "hash_set.frost.freeze",
                built.iter().copied().collect(),
                sorted_keys,
            );
            assert_eq!(sum, expected_sum);
            support::as_u64(built.len())
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x1000 ^ support::as_u64(hit_pct),
            sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_set query batch");
        let expected_hits = support::as_u64(batch.expected_hits);
        for (&query, expected_rank) in batch.queries.iter().zip(&batch.expected_ranks) {
            let want = expected_rank.is_some();
            assert_eq!(oracle.contains(&query), want);
            assert_eq!(frozen.contains(&query), want);
            assert_eq!(std_set.contains(&query), want);
        }
        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected_hits,
            || {
                let mut hits = 0_u64;
                for &q in black_box(&batch.queries) {
                    hits += u64::from(black_box(black_box(&frozen).contains(&q)));
                }
                hits
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected_hits,
            || {
                let mut hits = 0_u64;
                for &q in black_box(&batch.queries) {
                    hits += u64::from(black_box(black_box(&std_set).contains(&q)));
                }
                hits
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), expected_sum, || {
        let mut acc = 0_u64;
        for &k in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), expected_sum, || {
        let mut acc = 0_u64;
        for &k in black_box(&std_set) {
            acc = acc.wrapping_add(black_box(k));
        }
        acc
    });
    support::measure_batched_setup_output(
        &format!("{prefix}.frost.thaw"),
        expected_len,
        move_batch_k,
        || frozen.clone(),
        FrozenHashSet::thaw,
        |thawed| {
            let sum = verify_set_exact(
                "hash_set.frost.thaw",
                thawed.iter().copied().collect(),
                sorted_keys,
            );
            assert_eq!(sum, expected_sum);
            support::as_u64(thawed.len())
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash_map build/freeze/lookup/iter/thaw cases share one fixture and RandomState"
)]
fn bench_hash_map(n: usize) {
    let family = "hash_map";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(u64, u64)> = corpus.keys.iter().map(|&k| (k, map_value(k))).collect();
    let sorted_keys = &corpus.sorted_keys;
    let sorted_entries: Vec<(u64, u64)> = sorted_keys.iter().map(|&k| (k, map_value(k))).collect();
    let oracle: BTreeMap<u64, u64> = sorted_entries.iter().copied().collect();
    let expected_iter = sorted_entries
        .iter()
        .fold(0_u64, |acc, &(k, v)| acc.wrapping_add(k ^ v));
    let expected_len = support::as_u64(n);

    let hasher = RandomState::new();
    let frozen = FrozenHashMap::from_iter_with_hasher(entries.iter().copied(), hasher.clone());
    let mut std_map = HashMap::with_capacity_and_hasher(entries.len(), hasher.clone());
    std_map.extend(entries.iter().copied());

    assert_eq!(
        verify_map_exact(
            "hash_map.frost",
            frozen.iter().map(|(&k, &v)| (k, v)).collect(),
            &sorted_entries,
            true,
        ),
        expected_iter
    );
    assert_eq!(
        verify_map_exact(
            "hash_map.std",
            std_map.iter().map(|(&k, &v)| (k, v)).collect(),
            &sorted_entries,
            true,
        ),
        expected_iter
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        expected_len,
        || entries.clone(),
        |owned| FrozenHashMap::from_iter_with_hasher(owned, hasher.clone()),
        |built| {
            let sum = verify_map_exact(
                "hash_map.frost.build",
                built.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                true,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        expected_len,
        || entries.clone(),
        |owned| {
            let mut map = HashMap::with_capacity_and_hasher(owned.len(), hasher.clone());
            map.extend(owned);
            map
        },
        |built| {
            let sum = verify_map_exact(
                "hash_map.std.build",
                built.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                true,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(built.len())
        },
    );
    let move_batch_k = if n <= 64 {
        256
    } else if n <= 4_096 {
        64
    } else {
        16
    };
    support::measure_batched_setup_output(
        &format!("{prefix}.frost.freeze"),
        expected_len,
        move_batch_k,
        || MutableHashMap::from_iter_with_hasher(entries.iter().copied(), hasher.clone()),
        MutableHashMap::freeze,
        |built| {
            let sum = verify_map_exact(
                "hash_map.frost.freeze",
                built.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                true,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(built.len())
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x2000 ^ support::as_u64(hit_pct),
            sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_map query batch");
        let mut expected_checksum = 0_u64;
        let mut verified_hits = 0_usize;
        for &q in &batch.queries {
            let want = oracle.get(&q).copied();
            assert_eq!(frozen.get(&q).copied(), want);
            assert_eq!(std_map.get(&q).copied(), want);
            if let Some(v) = want {
                expected_checksum = expected_checksum.wrapping_add(v);
                verified_hits += 1;
            }
        }
        assert_eq!(verified_hits, batch.expected_hits);

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected_checksum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&frozen).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected_checksum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&std_map).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (&k, &v) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k ^ v));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (&k, &v) in black_box(&std_map) {
            acc = acc.wrapping_add(black_box(k ^ v));
        }
        acc
    });
    support::measure_batched_setup_output(
        &format!("{prefix}.frost.thaw"),
        expected_len,
        move_batch_k,
        || frozen.clone(),
        FrozenHashMap::thaw,
        |thawed| {
            let sum = verify_map_exact(
                "hash_map.frost.thaw",
                thawed.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                true,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(thawed.len())
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "paired ordered_map build/freeze/lookup/iter/thaw cases share one fixture"
)]
fn bench_ordered_map(n: usize) {
    let family = "ordered_map";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(u64, u64)> = corpus.keys.iter().map(|&k| (k, map_value(k))).collect();
    let sorted_keys = &corpus.sorted_keys;
    let sorted_entries: Vec<(u64, u64)> = sorted_keys.iter().map(|&k| (k, map_value(k))).collect();
    let expected_iter = sorted_entries
        .iter()
        .fold(0_u64, |acc, &(k, v)| acc.wrapping_add(k ^ v));
    let expected_len = support::as_u64(n);

    let frozen: FrozenOrderedMap<u64, u64> = entries.iter().copied().collect();
    let std_map: BTreeMap<u64, u64> = entries.iter().copied().collect();

    // Ordered traversal semantics: check exact ascending order without sorting.
    assert_eq!(
        verify_map_exact(
            "ordered_map.frost",
            frozen.iter().map(|(&k, &v)| (k, v)).collect(),
            &sorted_entries,
            false,
        ),
        expected_iter
    );
    assert_eq!(
        verify_map_exact(
            "ordered_map.std",
            std_map.iter().map(|(&k, &v)| (k, v)).collect(),
            &sorted_entries,
            false,
        ),
        expected_iter
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        expected_len,
        || entries.clone(),
        |owned| owned.into_iter().collect::<FrozenOrderedMap<u64, u64>>(),
        |built| {
            let sum = verify_map_exact(
                "ordered_map.frost.build",
                built.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                false,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        expected_len,
        || entries.clone(),
        |owned| owned.into_iter().collect::<BTreeMap<u64, u64>>(),
        |built| {
            let sum = verify_map_exact(
                "ordered_map.std.build",
                built.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                false,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        expected_len,
        || {
            entries
                .iter()
                .copied()
                .collect::<MutableOrderedMap<u64, u64>>()
        },
        MutableOrderedMap::freeze,
        |built| {
            let sum = verify_map_exact(
                "ordered_map.frost.freeze",
                built.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                false,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(built.len())
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x3000 ^ support::as_u64(hit_pct),
            sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid ordered_map query batch");
        let mut expected_checksum = 0_u64;
        let mut verified_hits = 0_usize;
        for &q in &batch.queries {
            let want = std_map.get(&q).copied();
            assert_eq!(frozen.get(&q).copied(), want);
            if let Some(v) = want {
                expected_checksum = expected_checksum.wrapping_add(v);
                verified_hits += 1;
            }
        }
        assert_eq!(verified_hits, batch.expected_hits);

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected_checksum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&frozen).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected_checksum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&std_map).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (&k, &v) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k ^ v));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (&k, &v) in black_box(&std_map) {
            acc = acc.wrapping_add(black_box(k ^ v));
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        expected_len,
        || frozen.clone(),
        FrozenOrderedMap::thaw,
        |thawed| {
            let sum = verify_map_exact(
                "ordered_map.frost.thaw",
                thawed.iter().map(|(&k, &v)| (k, v)).collect(),
                &sorted_entries,
                false,
            );
            assert_eq!(sum, expected_iter);
            support::as_u64(thawed.len())
        },
    );
}

fn scaling_prefix_selected(prefix: &str, suffixes: &[&str]) -> bool {
    if support::listing() {
        return true;
    }
    suffixes
        .iter()
        .any(|suffix| support::matches_filter(&format!("{prefix}.{suffix}")))
}

fn bench_scaling_hash_set(n: usize) {
    let prefix = format!("scaling.hash_set.n{n}");
    if !scaling_prefix_selected(
        &prefix,
        &[
            "frost.build",
            "std.build",
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
        ],
    ) {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA1_0001 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let keys = &corpus.keys;
    let sorted_keys = &corpus.sorted_keys;
    let expected_len = support::as_u64(n);
    let hasher = RandomState::new();
    let frozen = FrozenHashSet::from_iter_with_hasher(keys.iter().copied(), hasher.clone());
    let mut std_set = HashSet::with_capacity_and_hasher(keys.len(), hasher.clone());
    std_set.extend(keys.iter().copied());

    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        expected_len,
        || keys.clone(),
        |owned| FrozenHashSet::from_iter_with_hasher(owned, hasher.clone()),
        |built| support::as_u64(built.len()),
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        expected_len,
        || keys.clone(),
        |owned| {
            let mut set = HashSet::with_capacity_and_hasher(owned.len(), hasher.clone());
            set.extend(owned);
            set
        },
        |built| support::as_u64(built.len()),
    );

    let batch = try_build_query_batch(seed ^ 0x1050, sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid scaling hash_set query batch");
    let expected_hits = support::as_u64(batch.expected_hits);
    support::measure(
        &format!("{prefix}.frost.lookup.hit_50"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for &q in black_box(&batch.queries) {
                hits += u64::from(black_box(black_box(&frozen).contains(&q)));
            }
            hits
        },
    );
    support::measure(
        &format!("{prefix}.std.lookup.hit_50"),
        expected_hits,
        || {
            let mut hits = 0_u64;
            for &q in black_box(&batch.queries) {
                hits += u64::from(black_box(black_box(&std_set).contains(&q)));
            }
            hits
        },
    );
}

fn bench_scaling_hash_map(n: usize) {
    let prefix = format!("scaling.hash_map.n{n}");
    if !scaling_prefix_selected(
        &prefix,
        &[
            "frost.build",
            "std.build",
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
        ],
    ) {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA1_0002 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(u64, u64)> = corpus.keys.iter().map(|&k| (k, map_value(k))).collect();
    let sorted_keys = &corpus.sorted_keys;
    let expected_len = support::as_u64(n);
    let hasher = RandomState::new();
    let frozen = FrozenHashMap::from_iter_with_hasher(entries.iter().copied(), hasher.clone());
    let mut std_map = HashMap::with_capacity_and_hasher(entries.len(), hasher.clone());
    std_map.extend(entries.iter().copied());

    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        expected_len,
        || entries.clone(),
        |owned| FrozenHashMap::from_iter_with_hasher(owned, hasher.clone()),
        |built| support::as_u64(built.len()),
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        expected_len,
        || entries.clone(),
        |owned| {
            let mut map = HashMap::with_capacity_and_hasher(owned.len(), hasher.clone());
            map.extend(owned);
            map
        },
        |built| support::as_u64(built.len()),
    );

    let batch = try_build_query_batch(seed ^ 0x2050, sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid scaling hash_map query batch");
    let expected: u64 = batch
        .queries
        .iter()
        .filter_map(|q| std_map.get(q).copied())
        .fold(0_u64, u64::wrapping_add);
    support::measure(&format!("{prefix}.frost.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&batch.queries) {
            if let Some(&v) = black_box(black_box(&frozen).get(&q)) {
                acc = acc.wrapping_add(v);
            }
        }
        acc
    });
    support::measure(&format!("{prefix}.std.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&batch.queries) {
            if let Some(&v) = black_box(black_box(&std_map).get(&q)) {
                acc = acc.wrapping_add(v);
            }
        }
        acc
    });
}

fn bench_scaling_ordered_map(n: usize, all_hits: bool, with_build: bool) {
    let prefix = format!("scaling.ordered_map.n{n}");
    let suffixes: &[&str] = if all_hits {
        &[
            "frost.lookup.hit_0",
            "std.lookup.hit_0",
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
            "frost.lookup.hit_100",
            "std.lookup.hit_100",
        ]
    } else {
        &[
            "frost.build",
            "std.build",
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
        ]
    };
    if !scaling_prefix_selected(&prefix, suffixes) {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA1_0003 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(u64, u64)> = corpus.keys.iter().map(|&k| (k, map_value(k))).collect();
    let sorted_keys = &corpus.sorted_keys;
    let expected_len = support::as_u64(n);
    let frozen: FrozenOrderedMap<u64, u64> = entries.iter().copied().collect();
    let std_map: BTreeMap<u64, u64> = entries.iter().copied().collect();

    if with_build {
        support::measure_with_setup_output(
            &format!("{prefix}.frost.build"),
            expected_len,
            || entries.clone(),
            |owned| owned.into_iter().collect::<FrozenOrderedMap<u64, u64>>(),
            |built| support::as_u64(built.len()),
        );
        support::measure_with_setup_output(
            &format!("{prefix}.std.build"),
            expected_len,
            || entries.clone(),
            |owned| owned.into_iter().collect::<BTreeMap<u64, u64>>(),
            |built| support::as_u64(built.len()),
        );
    }

    let rates: &[usize] = if all_hits { &HIT_RATES } else { &[50] };
    for &hit_pct in rates {
        let batch = try_build_query_batch(
            seed ^ 0x3050 ^ support::as_u64(hit_pct),
            sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid scaling ordered_map query batch");
        let expected: u64 = batch
            .queries
            .iter()
            .filter_map(|q| std_map.get(q).copied())
            .fold(0_u64, u64::wrapping_add);
        for &q in &batch.queries {
            assert_eq!(frozen.get(&q), std_map.get(&q));
        }
        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&frozen).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&std_map).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
    }
}

fn bench_scaling_ordered_map_str(n: usize) {
    let prefix = format!("scaling.ordered_map_str.n{n}");
    if !scaling_prefix_selected(
        &prefix,
        &[
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
            "frost.iter",
            "std.iter",
        ],
    ) {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA1_5752 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(String, u64)> = corpus
        .keys
        .iter()
        .map(|&k| (format!("frost-key-{k:016x}"), map_value(k)))
        .collect();
    let frozen: FrozenOrderedMap<String, u64> = entries.iter().cloned().collect();
    let std_map: BTreeMap<String, u64> = entries.iter().cloned().collect();

    let batch = try_build_query_batch(seed ^ 0x3150, &corpus.sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid string ordered_map query batch");
    let query_strings: Vec<String> = batch
        .queries
        .iter()
        .map(|&k| format!("frost-key-{k:016x}"))
        .collect();
    let expected: u64 = query_strings
        .iter()
        .filter_map(|q| std_map.get(q.as_str()).copied())
        .fold(0_u64, u64::wrapping_add);
    for q in &query_strings {
        assert_eq!(frozen.get(q.as_str()), std_map.get(q.as_str()));
    }
    support::measure(&format!("{prefix}.frost.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for q in black_box(&query_strings) {
            if let Some(&v) = black_box(black_box(&frozen).get(q.as_str())) {
                acc = acc.wrapping_add(v);
            }
        }
        acc
    });
    support::measure(&format!("{prefix}.std.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for q in black_box(&query_strings) {
            if let Some(&v) = black_box(black_box(&std_map).get(q.as_str())) {
                acc = acc.wrapping_add(v);
            }
        }
        acc
    });

    let expected_iter: u64 = std_map.iter().fold(0_u64, |acc, (k, &v)| {
        acc.wrapping_add(support::as_u64(k.len()) ^ v)
    });
    support::measure(&format!("{prefix}.frost.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (k, &v) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(support::as_u64(k.len()) ^ v));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (k, &v) in black_box(&std_map) {
            acc = acc.wrapping_add(black_box(support::as_u64(k.len()) ^ v));
        }
        acc
    });
}

fn main() {
    support::header();
    let sizes: &[usize] = if support::quick_mode() {
        &QUICK_SIZES
    } else {
        &ALL_SIZES
    };
    for &n in sizes {
        bench_hash_set(n);
        bench_hash_map(n);
        bench_ordered_map(n);
    }
    if support::scaling_mode() {
        for &n in &SCALING_POW2_GAP_SIZES {
            bench_scaling_hash_set(n);
            bench_scaling_hash_map(n);
            bench_scaling_ordered_map(n, false, true);
        }
        for &n in &SCALING_NON_POW2_SIZES {
            bench_scaling_ordered_map(n, true, false);
        }
        for &n in &SCALING_STRING_SIZES {
            bench_scaling_ordered_map_str(n);
        }
    }
    support::finish();
}
