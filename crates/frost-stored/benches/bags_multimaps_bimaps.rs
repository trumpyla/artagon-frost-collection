//! Normal stored bag, multimap, and bimap benchmark suite (`frost-wou.11`).
//!
//! Compares `FrozenOrderedBag<u64>`, `FrozenHashBag<u64>`,
//! `FrozenOrderedMultimap<u64, u64>`, `FrozenHashMultimap<u64, u64>`, and
//! `FrozenBimap<u64, u64>` against `std::collections` controls across sizes
//! `N in {64, 4_096, 65_536}` and hit rates `{0%, 50%, 100%}` (256 queries per
//! batch for bags and multimaps; 512 bidirectional queries per batch for
//! bimaps).
//!
//! Within each hash family/size pair, Frost and `std` share clones of the same
//! `RandomState` builder. Standard randomized hash layouts still vary across
//! processes even with fixed input seeds.
//!
//! Timing scope:
//! - `lookup.*` and `iter`: warm-cache operation timing only; fixture build,
//!   query generation, and exact per-query / full-traversal oracle validation
//!   run outside timing.
//! - `build`, `freeze`, `thaw`: per-invocation setup and final drop of the
//!   produced collection stay outside timing via `measure_with_setup_output`;
//!   internal allocations and drops executed by the timed operation remain
//!   included.
#![forbid(unsafe_code)]

extern crate frost_stored as frost;

use frost::family::bimap::{BimapThaw, MutableOrderedBimap};
use frost::family::{
    FrozenHashBag, FrozenHashMultimap, FrozenOrderedBag, FrozenOrderedMultimap, MutableHashBag,
    MutableHashMultimap, MutableOrderedBag, MutableOrderedMultimap,
};
use frost::profile::FrozenBimap;
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::try_build_query_batch;
use frost_test_support::exotic_workloads::random_u64_keys;
use frost_test_support::workload::Rng;
use std::collections::{BTreeMap, HashMap};
use std::hash::RandomState;
use std::hint::black_box;

const SEED_BASE: u64 = 0x4652_4f53_5457_3131;
const ALL_SIZES: [usize; 3] = [64, 4_096, 65_536];
const QUICK_SIZES: [usize; 1] = [64];
const SCALING_POW2_GAP_SIZES: [usize; 3] = [256, 1_024, 16_384];
const SCALING_NON_POW2_SIZES: [usize; 5] = [1_000, 4_095, 4_097, 10_000, 50_000];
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
const fn right_of(left: u64) -> u64 {
    left.rotate_left(17) ^ 0xA5A5_5A5A_F0F0_0F0F
}

#[inline]
const fn pair_digest(left: u64, right: u64) -> u64 {
    left.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ right
}

fn shuffle_slice<T>(rng: &mut Rng, slice: &mut [T]) {
    for i in (1..slice.len()).rev() {
        let j = usize::try_from(rng.below(support::as_u64(i + 1))).expect("index fits usize");
        slice.swap(i, j);
    }
}

fn family_size_selected(family: &str, n: usize) -> bool {
    if support::listing() {
        return true;
    }
    FAMILY_CASE_SUFFIXES
        .iter()
        .any(|suffix| support::matches_filter(&format!("normal.{family}.n{n}.{suffix}")))
}

struct BagFixture {
    sorted_keys: Vec<u64>,
    contributions: Vec<(u64, u64)>,
    oracle: BTreeMap<u64, u64>,
    sorted_entries: Vec<(u64, u64)>,
    iter_checksum: u64,
    total_count: u64,
}

fn build_bag_fixture(seed: u64, n: usize) -> BagFixture {
    let corpus = random_u64_keys(n, 0, seed);
    let mut rng = Rng::new(seed ^ 0x4241_4731);
    let mut contributions = Vec::with_capacity(n + (n / 4));
    for (rank, &key) in corpus.keys.iter().enumerate() {
        let count = 1_u64 + (support::as_u64(rank) % 7);
        if rank % 4 == 0 && count >= 2 {
            let first = count / 2;
            contributions.push((key, first));
            contributions.push((key, count - first));
        } else if rank % 8 == 1 {
            contributions.push((key, 1));
            contributions.push((key, count));
        } else {
            contributions.push((key, count));
        }
    }
    shuffle_slice(&mut rng, &mut contributions);

    let mut oracle = BTreeMap::new();
    for &(k, c) in &contributions {
        if c > 0 {
            *oracle.entry(k).or_insert(0_u64) += c;
        }
    }
    assert_eq!(oracle.len(), n);
    let sorted_entries: Vec<(u64, u64)> = oracle.iter().map(|(&k, &c)| (k, c)).collect();
    let iter_checksum = sorted_entries
        .iter()
        .fold(0_u64, |acc, &(k, c)| acc.wrapping_add(k ^ c));
    let total_count = sorted_entries.iter().map(|&(_, c)| c).sum();

    BagFixture {
        sorted_keys: corpus.sorted_keys,
        contributions,
        oracle,
        sorted_entries,
        iter_checksum,
        total_count,
    }
}

fn verify_bag_entries(
    label: &str,
    mut actual: Vec<(u64, u64)>,
    expected_sorted: &[(u64, u64)],
    sort_actual: bool,
) -> u64 {
    if sort_actual {
        actual.sort_unstable_by_key(|&(k, _)| k);
    }
    assert_eq!(actual, expected_sorted, "exact bag output: {label}");
    actual.iter().map(|&(_, c)| c).sum()
}

#[allow(
    clippy::too_many_lines,
    reason = "paired ordered_bag build/freeze/lookup/iter/thaw cases share one fixture"
)]
fn bench_ordered_bag(n: usize) {
    let family = "ordered_bag";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let fx = build_bag_fixture(seed, n);
    let frozen = FrozenOrderedBag::try_from_counts(fx.contributions.clone())
        .expect("ordered bag build fits u64");
    let mut std_bag = BTreeMap::new();
    for &(k, c) in &fx.contributions {
        if c > 0 {
            *std_bag.entry(k).or_insert(0_u64) += c;
        }
    }
    assert_eq!(
        verify_bag_entries(
            "ordered_bag.frost",
            frozen.iter().map(|(&k, c)| (k, c)).collect(),
            &fx.sorted_entries,
            false,
        ),
        fx.total_count
    );
    assert_eq!(
        verify_bag_entries(
            "ordered_bag.std",
            std_bag.iter().map(|(&k, &c)| (k, c)).collect(),
            &fx.sorted_entries,
            false,
        ),
        fx.total_count
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_count,
        || fx.contributions.clone(),
        |owned| FrozenOrderedBag::try_from_counts(owned).expect("ordered bag build fits u64"),
        |built| {
            verify_bag_entries(
                "ordered_bag.frost.build",
                built.iter().map(|(&k, c)| (k, c)).collect(),
                &fx.sorted_entries,
                false,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_count,
        || fx.contributions.clone(),
        |owned| {
            let mut map = BTreeMap::new();
            for (k, c) in owned {
                if c > 0 {
                    *map.entry(k).or_insert(0_u64) += c;
                }
            }
            map
        },
        |built| {
            verify_bag_entries(
                "ordered_bag.std.build",
                built.iter().map(|(&k, &c)| (k, c)).collect(),
                &fx.sorted_entries,
                false,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        fx.total_count,
        || {
            MutableOrderedBag::try_from_counts(fx.contributions.clone())
                .expect("mutable ordered bag fits u64")
        },
        MutableOrderedBag::freeze,
        |built| {
            verify_bag_entries(
                "ordered_bag.frost.freeze",
                built.iter().map(|(&k, c)| (k, c)).collect(),
                &fx.sorted_entries,
                false,
            )
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x4100 ^ support::as_u64(hit_pct),
            &fx.sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid ordered_bag query batch");
        let mut expected_sum = 0_u64;
        let mut verified_hits = 0_usize;
        for &q in &batch.queries {
            let want = fx.oracle.get(&q).copied().unwrap_or(0);
            assert_eq!(frozen.count(&q), want);
            assert_eq!(std_bag.get(&q).copied().unwrap_or(0), want);
            expected_sum = expected_sum.wrapping_add(want);
            if want > 0 {
                verified_hits += 1;
            }
        }
        assert_eq!(verified_hits, batch.expected_hits);

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    acc = acc.wrapping_add(black_box(black_box(&frozen).count(&q)));
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    let count = black_box(&std_bag).get(&q).copied().unwrap_or(0);
                    acc = acc.wrapping_add(black_box(count));
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, c) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k ^ c));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, &c) in black_box(&std_bag) {
            acc = acc.wrapping_add(black_box(k ^ c));
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        fx.total_count,
        || frozen.clone(),
        FrozenOrderedBag::thaw,
        |thawed| {
            verify_bag_entries(
                "ordered_bag.frost.thaw",
                thawed.iter().map(|(&k, c)| (k, c)).collect(),
                &fx.sorted_entries,
                false,
            )
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash_bag build/freeze/lookup/iter/thaw cases share one fixture and RandomState"
)]
fn bench_hash_bag(n: usize) {
    let family = "hash_bag";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let fx = build_bag_fixture(seed, n);
    let hasher = RandomState::new();
    let frozen =
        FrozenHashBag::try_from_counts_with_hasher(fx.contributions.clone(), hasher.clone())
            .expect("hash bag build fits u64");
    let mut std_bag = HashMap::with_capacity_and_hasher(n, hasher.clone());
    for &(k, c) in &fx.contributions {
        if c > 0 {
            *std_bag.entry(k).or_insert(0_u64) += c;
        }
    }
    assert_eq!(
        verify_bag_entries(
            "hash_bag.frost",
            frozen.iter().map(|(&k, c)| (k, c)).collect(),
            &fx.sorted_entries,
            true,
        ),
        fx.total_count
    );
    assert_eq!(
        verify_bag_entries(
            "hash_bag.std",
            std_bag.iter().map(|(&k, &c)| (k, c)).collect(),
            &fx.sorted_entries,
            true,
        ),
        fx.total_count
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_count,
        || fx.contributions.clone(),
        |owned| {
            FrozenHashBag::try_from_counts_with_hasher(owned, hasher.clone())
                .expect("hash bag build fits u64")
        },
        |built| {
            verify_bag_entries(
                "hash_bag.frost.build",
                built.iter().map(|(&k, c)| (k, c)).collect(),
                &fx.sorted_entries,
                true,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_count,
        || fx.contributions.clone(),
        |owned| {
            let mut map = HashMap::with_capacity_and_hasher(n, hasher.clone());
            for (k, c) in owned {
                if c > 0 {
                    *map.entry(k).or_insert(0_u64) += c;
                }
            }
            map
        },
        |built| {
            verify_bag_entries(
                "hash_bag.std.build",
                built.iter().map(|(&k, &c)| (k, c)).collect(),
                &fx.sorted_entries,
                true,
            )
        },
    );
    let freeze_batch_k = if n <= 64 {
        256
    } else if n <= 4_096 {
        64
    } else {
        16
    };
    support::measure_batched_setup_output(
        &format!("{prefix}.frost.freeze"),
        fx.total_count,
        freeze_batch_k,
        || {
            MutableHashBag::try_from_counts_with_hasher(fx.contributions.clone(), hasher.clone())
                .expect("mutable hash bag fits u64")
        },
        MutableHashBag::freeze,
        |built| {
            verify_bag_entries(
                "hash_bag.frost.freeze",
                built.iter().map(|(&k, c)| (k, c)).collect(),
                &fx.sorted_entries,
                true,
            )
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x4200 ^ support::as_u64(hit_pct),
            &fx.sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_bag query batch");
        let mut expected_sum = 0_u64;
        let mut verified_hits = 0_usize;
        for &q in &batch.queries {
            let want = fx.oracle.get(&q).copied().unwrap_or(0);
            assert_eq!(frozen.count(&q), want);
            assert_eq!(std_bag.get(&q).copied().unwrap_or(0), want);
            expected_sum = expected_sum.wrapping_add(want);
            if want > 0 {
                verified_hits += 1;
            }
        }
        assert_eq!(verified_hits, batch.expected_hits);

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    acc = acc.wrapping_add(black_box(black_box(&frozen).count(&q)));
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.std.lookup.hit_{hit_pct}"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    let count = black_box(&std_bag).get(&q).copied().unwrap_or(0);
                    acc = acc.wrapping_add(black_box(count));
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, c) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k ^ c));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, &c) in black_box(&std_bag) {
            acc = acc.wrapping_add(black_box(k ^ c));
        }
        acc
    });
    support::measure_batched_setup_output(
        &format!("{prefix}.frost.thaw"),
        fx.total_count,
        freeze_batch_k,
        || frozen.clone(),
        FrozenHashBag::thaw,
        |thawed| {
            verify_bag_entries(
                "hash_bag.frost.thaw",
                thawed.iter().map(|(&k, c)| (k, c)).collect(),
                &fx.sorted_entries,
                true,
            )
        },
    );
}

struct MultimapFixture {
    sorted_keys: Vec<u64>,
    entries: Vec<(u64, u64)>,
    oracle: BTreeMap<u64, Vec<u64>>,
    sorted_fibers: Vec<(u64, Vec<u64>)>,
    iter_checksum: u64,
    total_values: u64,
}

fn fiber_checksum(fiber: &[u64]) -> u64 {
    let mut acc = 0_u64;
    for (idx, &v) in fiber.iter().enumerate() {
        acc = acc.wrapping_add(v.wrapping_mul(support::as_u64(idx + 1)));
    }
    acc
}

fn build_multimap_fixture(seed: u64, n: usize) -> MultimapFixture {
    let corpus = random_u64_keys(n, 0, seed ^ 0x02);
    let mut rng = Rng::new(seed ^ 0x4D4D_3131);
    let mut entries = Vec::with_capacity(n.saturating_mul(3));
    for (rank, &key) in corpus.keys.iter().enumerate() {
        let degree = 1 + (rank % 4);
        let base_val = (support::as_u64(rank) + 1).wrapping_mul(100);
        for slot in 0..degree {
            let val = if slot == 3 {
                // Deliberate intra-fiber duplicate to preserve sequence semantics.
                base_val + 1
            } else {
                base_val + support::as_u64(degree - slot)
            };
            entries.push((key, val));
        }
    }
    shuffle_slice(&mut rng, &mut entries);

    let mut oracle: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &(k, v) in &entries {
        oracle.entry(k).or_default().push(v);
    }
    assert_eq!(oracle.len(), n);
    let sorted_fibers: Vec<(u64, Vec<u64>)> = oracle
        .iter()
        .map(|(&k, fiber)| (k, fiber.clone()))
        .collect();
    let iter_checksum = sorted_fibers.iter().fold(0_u64, |acc, (k, fiber)| {
        acc.wrapping_add(*k ^ fiber_checksum(fiber))
    });
    let total_values = support::as_u64(entries.len());

    MultimapFixture {
        sorted_keys: corpus.sorted_keys,
        entries,
        oracle,
        sorted_fibers,
        iter_checksum,
        total_values,
    }
}

fn verify_multimap_fibers(
    label: &str,
    mut actual: Vec<(u64, Vec<u64>)>,
    expected_sorted: &[(u64, Vec<u64>)],
    sort_actual: bool,
) -> u64 {
    if sort_actual {
        actual.sort_unstable_by_key(|(k, _)| *k);
    }
    assert_eq!(actual, expected_sorted, "exact multimap output: {label}");
    support::as_u64(actual.iter().map(|(_, fiber)| fiber.len()).sum())
}

#[allow(
    clippy::too_many_lines,
    reason = "paired ordered_multimap build/freeze/lookup/iter/thaw cases share one fixture"
)]
fn bench_ordered_multimap(n: usize) {
    let family = "ordered_multimap";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let fx = build_multimap_fixture(seed, n);
    let frozen: FrozenOrderedMultimap<u64, u64> = fx.entries.iter().copied().collect();
    let mut std_mm: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &(k, v) in &fx.entries {
        std_mm.entry(k).or_default().push(v);
    }
    assert_eq!(
        verify_multimap_fibers(
            "ordered_multimap.frost",
            frozen.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
            &fx.sorted_fibers,
            false,
        ),
        fx.total_values
    );
    assert_eq!(
        verify_multimap_fibers(
            "ordered_multimap.std",
            std_mm.iter().map(|(&k, f)| (k, f.clone())).collect(),
            &fx.sorted_fibers,
            false,
        ),
        fx.total_values
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_values,
        || fx.entries.clone(),
        |owned| {
            owned
                .into_iter()
                .collect::<FrozenOrderedMultimap<u64, u64>>()
        },
        |built| {
            verify_multimap_fibers(
                "ordered_multimap.frost.build",
                built.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
                &fx.sorted_fibers,
                false,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_values,
        || fx.entries.clone(),
        |owned| {
            let mut map: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
            for (k, v) in owned {
                map.entry(k).or_default().push(v);
            }
            map
        },
        |built| {
            verify_multimap_fibers(
                "ordered_multimap.std.build",
                built.iter().map(|(&k, f)| (k, f.clone())).collect(),
                &fx.sorted_fibers,
                false,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        fx.total_values,
        || {
            fx.entries
                .iter()
                .copied()
                .collect::<MutableOrderedMultimap<u64, u64>>()
        },
        MutableOrderedMultimap::freeze,
        |built| {
            verify_multimap_fibers(
                "ordered_multimap.frost.freeze",
                built.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
                &fx.sorted_fibers,
                false,
            )
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x5100 ^ support::as_u64(hit_pct),
            &fx.sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid ordered_multimap query batch");
        let mut expected_checksum = 0_u64;
        let mut verified_hits = 0_usize;
        for &q in &batch.queries {
            let want = fx.oracle.get(&q).map_or(&[][..], Vec::as_slice);
            let frost_slice = frozen.get_values(&q);
            let std_slice = std_mm.get(&q).map_or(&[][..], Vec::as_slice);
            assert_eq!(frost_slice, want);
            assert_eq!(std_slice, want);
            expected_checksum = expected_checksum.wrapping_add(fiber_checksum(want));
            if !want.is_empty() {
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
                    let fiber = black_box(black_box(&frozen).get_values(&q));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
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
                    let fiber =
                        black_box(black_box(&std_mm).get(&q).map_or(&[][..], Vec::as_slice));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k ^ fiber_checksum(fiber)));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&std_mm) {
            acc = acc.wrapping_add(black_box(k ^ fiber_checksum(fiber)));
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        fx.total_values,
        || frozen.clone(),
        FrozenOrderedMultimap::thaw,
        |thawed| {
            verify_multimap_fibers(
                "ordered_multimap.frost.thaw",
                thawed.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
                &fx.sorted_fibers,
                false,
            )
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash_multimap build/freeze/lookup/iter/thaw cases share one fixture and RandomState"
)]
fn bench_hash_multimap(n: usize) {
    let family = "hash_multimap";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let fx = build_multimap_fixture(seed, n);
    let hasher = RandomState::new();
    let frozen =
        FrozenHashMultimap::from_iter_with_hasher(fx.entries.iter().copied(), hasher.clone());
    let mut std_mm: HashMap<u64, Vec<u64>, RandomState> =
        HashMap::with_capacity_and_hasher(n, hasher.clone());
    for &(k, v) in &fx.entries {
        std_mm.entry(k).or_default().push(v);
    }
    assert_eq!(
        verify_multimap_fibers(
            "hash_multimap.frost",
            frozen.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
            &fx.sorted_fibers,
            true,
        ),
        fx.total_values
    );
    assert_eq!(
        verify_multimap_fibers(
            "hash_multimap.std",
            std_mm.iter().map(|(&k, f)| (k, f.clone())).collect(),
            &fx.sorted_fibers,
            true,
        ),
        fx.total_values
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_values,
        || fx.entries.clone(),
        |owned| FrozenHashMultimap::from_iter_with_hasher(owned, hasher.clone()),
        |built| {
            verify_multimap_fibers(
                "hash_multimap.frost.build",
                built.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
                &fx.sorted_fibers,
                true,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_values,
        || fx.entries.clone(),
        |owned| {
            let mut map: HashMap<u64, Vec<u64>, RandomState> =
                HashMap::with_capacity_and_hasher(n, hasher.clone());
            for (k, v) in owned {
                map.entry(k).or_default().push(v);
            }
            map
        },
        |built| {
            verify_multimap_fibers(
                "hash_multimap.std.build",
                built.iter().map(|(&k, f)| (k, f.clone())).collect(),
                &fx.sorted_fibers,
                true,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        fx.total_values,
        || MutableHashMultimap::from_iter_with_hasher(fx.entries.iter().copied(), hasher.clone()),
        MutableHashMultimap::freeze,
        |built| {
            verify_multimap_fibers(
                "hash_multimap.frost.freeze",
                built.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
                &fx.sorted_fibers,
                true,
            )
        },
    );

    for hit_pct in HIT_RATES {
        let batch = try_build_query_batch(
            seed ^ 0x5200 ^ support::as_u64(hit_pct),
            &fx.sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_multimap query batch");
        let mut expected_checksum = 0_u64;
        let mut verified_hits = 0_usize;
        for &q in &batch.queries {
            let want = fx.oracle.get(&q).map_or(&[][..], Vec::as_slice);
            let frost_slice = frozen.get_values(&q);
            let std_slice = std_mm.get(&q).map_or(&[][..], Vec::as_slice);
            assert_eq!(frost_slice, want);
            assert_eq!(std_slice, want);
            expected_checksum = expected_checksum.wrapping_add(fiber_checksum(want));
            if !want.is_empty() {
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
                    let fiber = black_box(black_box(&frozen).get_values(&q));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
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
                    let fiber =
                        black_box(black_box(&std_mm).get(&q).map_or(&[][..], Vec::as_slice));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&frozen) {
            acc = acc.wrapping_add(black_box(k ^ fiber_checksum(fiber)));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), fx.iter_checksum, || {
        let mut acc = 0_u64;
        for (&k, fiber) in black_box(&std_mm) {
            acc = acc.wrapping_add(black_box(k ^ fiber_checksum(fiber)));
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        fx.total_values,
        || frozen.clone(),
        FrozenHashMultimap::thaw,
        |thawed| {
            verify_multimap_fibers(
                "hash_multimap.frost.thaw",
                thawed.iter().map(|(&k, f)| (k, f.to_vec())).collect(),
                &fx.sorted_fibers,
                true,
            )
        },
    );
}

fn verify_bimap_pairs(
    label: &str,
    mut actual: Vec<(u64, u64)>,
    expected_sorted: &[(u64, u64)],
) -> u64 {
    actual.sort_unstable();
    assert_eq!(actual, expected_sorted, "exact bimap pairs: {label}");
    support::as_u64(actual.len())
}

#[allow(
    clippy::too_many_lines,
    reason = "paired bimap build/freeze/lookup/iter/thaw cases share one bijective fixture"
)]
fn bench_bimap(n: usize) {
    let family = "bimap";
    if !family_size_selected(family, n) {
        return;
    }
    let seed = SEED_BASE ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed ^ 0x03);
    let pairs: Vec<(u64, u64)> = corpus.keys.iter().map(|&l| (l, right_of(l))).collect();
    let sorted_left = corpus.sorted_keys;
    let mut sorted_right: Vec<u64> = pairs.iter().map(|&(_, r)| r).collect();
    sorted_right.sort_unstable();
    sorted_right.dedup();
    assert_eq!(sorted_right.len(), n);

    let std_left: BTreeMap<u64, u64> = pairs.iter().copied().collect();
    let std_right: BTreeMap<u64, u64> = pairs.iter().map(|&(l, r)| (r, l)).collect();
    let sorted_pairs: Vec<(u64, u64)> = std_left.iter().map(|(&l, &r)| (l, r)).collect();
    let expected_iter = sorted_pairs
        .iter()
        .fold(0_u64, |acc, &(l, r)| acc.wrapping_add(pair_digest(l, r)));
    let expected_len = support::as_u64(n);

    let frozen: FrozenBimap<u64, u64> = FrozenBimap::<u64, u64>::try_from_pairs(pairs.clone())
        .expect("bijective pairs build FrozenBimap");

    // Verify `MutableOrderedBimap::try_insert` followed by `freeze` agrees on the exact fixture.
    if n <= 64 {
        let mut via_insert = MutableOrderedBimap::new();
        for &(l, r) in &pairs {
            via_insert
                .try_insert(l, r)
                .expect("unique pair inserts cleanly");
        }
        assert_eq!(via_insert.freeze(), frozen);
    }
    assert_eq!(
        verify_bimap_pairs(
            "bimap.frost",
            frozen.pair_views().map(|(&l, &r)| (l, r)).collect(),
            &sorted_pairs,
        ),
        expected_len
    );
    assert_eq!(
        verify_bimap_pairs(
            "bimap.std",
            std_left.iter().map(|(&l, &r)| (l, r)).collect(),
            &sorted_pairs,
        ),
        expected_len
    );

    let prefix = format!("normal.{family}.n{n}");
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        expected_len,
        || pairs.clone(),
        |owned| FrozenBimap::<u64, u64>::try_from_pairs(owned).expect("bijective pairs"),
        |built| {
            verify_bimap_pairs(
                "bimap.frost.build",
                built.pair_views().map(|(&l, &r)| (l, r)).collect(),
                &sorted_pairs,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        expected_len,
        || pairs.clone(),
        |owned| {
            let forward: BTreeMap<u64, u64> = owned.iter().copied().collect();
            let reverse: BTreeMap<u64, u64> = owned.into_iter().map(|(l, r)| (r, l)).collect();
            (forward, reverse)
        },
        |(forward, reverse)| {
            assert_eq!(forward.len(), reverse.len());
            for (&r, &l) in reverse {
                assert_eq!(forward.get(&l), Some(&r));
            }
            verify_bimap_pairs(
                "bimap.std.build",
                forward.iter().map(|(&l, &r)| (l, r)).collect(),
                &sorted_pairs,
            )
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.frost.freeze"),
        expected_len,
        || {
            if n <= 64 {
                let mut mutable = MutableOrderedBimap::new();
                for &(l, r) in &pairs {
                    mutable
                        .try_insert(l, r)
                        .expect("unique pair inserts cleanly");
                }
                mutable
            } else {
                // Equivalent layout to `try_insert` without O(N^2) setup shifts.
                BimapThaw::thaw(frozen.clone())
            }
        },
        MutableOrderedBimap::freeze,
        |built| {
            verify_bimap_pairs(
                "bimap.frost.freeze",
                built.pair_views().map(|(&l, &r)| (l, r)).collect(),
                &sorted_pairs,
            )
        },
    );

    for hit_pct in HIT_RATES {
        let left_batch = try_build_query_batch(
            seed ^ 0x6100 ^ support::as_u64(hit_pct),
            &sorted_left,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid bimap left query batch");
        let right_batch = try_build_query_batch(
            seed ^ 0x6200 ^ support::as_u64(hit_pct),
            &sorted_right,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid bimap right query batch");

        let mut expected_checksum = 0_u64;
        let mut left_hits = 0_usize;
        for &q in &left_batch.queries {
            let want = std_left.get(&q).copied();
            assert_eq!(frozen.get_by_left(&q).copied(), want);
            if let Some(r) = want {
                expected_checksum = expected_checksum.wrapping_add(r);
                left_hits += 1;
            }
        }
        assert_eq!(left_hits, left_batch.expected_hits);

        let mut right_hits = 0_usize;
        for &q in &right_batch.queries {
            let want = std_right.get(&q).copied();
            assert_eq!(frozen.get_by_right(&q).copied(), want);
            if let Some(l) = want {
                expected_checksum = expected_checksum.wrapping_add(l);
                right_hits += 1;
            }
        }
        assert_eq!(right_hits, right_batch.expected_hits);

        support::measure(
            &format!("{prefix}.frost.lookup.hit_{hit_pct}"),
            expected_checksum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&left_batch.queries) {
                    if let Some(&r) = black_box(black_box(&frozen).get_by_left(&q)) {
                        acc = acc.wrapping_add(r);
                    }
                }
                for &q in black_box(&right_batch.queries) {
                    if let Some(&l) = black_box(black_box(&frozen).get_by_right(&q)) {
                        acc = acc.wrapping_add(l);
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
                for &q in black_box(&left_batch.queries) {
                    if let Some(&r) = black_box(black_box(&std_left).get(&q)) {
                        acc = acc.wrapping_add(r);
                    }
                }
                for &q in black_box(&right_batch.queries) {
                    if let Some(&l) = black_box(black_box(&std_right).get(&q)) {
                        acc = acc.wrapping_add(l);
                    }
                }
                acc
            },
        );
    }

    support::measure(&format!("{prefix}.frost.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (&l, &r) in black_box(&frozen).pair_views() {
            acc = acc.wrapping_add(black_box(pair_digest(l, r)));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.iter"), expected_iter, || {
        let mut acc = 0_u64;
        for (&l, &r) in black_box(&std_left) {
            acc = acc.wrapping_add(black_box(pair_digest(l, r)));
        }
        acc
    });
    support::measure_with_setup_output(
        &format!("{prefix}.frost.thaw"),
        expected_len,
        || frozen.clone(),
        BimapThaw::thaw,
        |thawed| {
            assert_eq!(thawed.len(), n);
            for &(l, r) in &sorted_pairs {
                assert_eq!(thawed.get_by_left(&l), Some(&r));
                assert_eq!(thawed.get_by_right(&r), Some(&l));
            }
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

fn bench_scaling_ordered_bag(n: usize, with_build: bool) {
    let prefix = format!("scaling.ordered_bag.n{n}");
    let suffixes: &[&str] = if with_build {
        &[
            "frost.build",
            "std.build",
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
        ]
    } else {
        &["frost.lookup.hit_50", "std.lookup.hit_50"]
    };
    if !scaling_prefix_selected(&prefix, suffixes) {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA2_0001 ^ support::as_u64(n);
    let fx = build_bag_fixture(seed, n);
    let frozen = FrozenOrderedBag::try_from_counts(fx.contributions.clone())
        .expect("scaling ordered bag fits u64");
    let mut std_bag = BTreeMap::new();
    for &(k, c) in &fx.contributions {
        if c > 0 {
            *std_bag.entry(k).or_insert(0_u64) += c;
        }
    }
    if with_build {
        support::measure_with_setup_output(
            &format!("{prefix}.frost.build"),
            fx.total_count,
            || fx.contributions.clone(),
            |owned| FrozenOrderedBag::try_from_counts(owned).expect("scaling ordered bag fits u64"),
            |built| built.iter().map(|(_, c)| c).sum(),
        );
        support::measure_with_setup_output(
            &format!("{prefix}.std.build"),
            fx.total_count,
            || fx.contributions.clone(),
            |owned| {
                let mut map = BTreeMap::new();
                for (k, c) in owned {
                    if c > 0 {
                        *map.entry(k).or_insert(0_u64) += c;
                    }
                }
                map
            },
            |built| built.values().copied().sum(),
        );
    }
    let batch = try_build_query_batch(seed ^ 0x4150, &fx.sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid scaling ordered_bag query batch");
    let expected: u64 = batch
        .queries
        .iter()
        .map(|q| fx.oracle.get(q).copied().unwrap_or(0))
        .fold(0_u64, u64::wrapping_add);
    support::measure(&format!("{prefix}.frost.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&batch.queries) {
            acc = acc.wrapping_add(black_box(black_box(&frozen).count(&q)));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&batch.queries) {
            let count = black_box(&std_bag).get(&q).copied().unwrap_or(0);
            acc = acc.wrapping_add(black_box(count));
        }
        acc
    });
}

fn bench_scaling_hash_bag(n: usize) {
    let prefix = format!("scaling.hash_bag.n{n}");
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
    let seed = SEED_BASE ^ 0x5CA2_0002 ^ support::as_u64(n);
    let fx = build_bag_fixture(seed, n);
    let hasher = RandomState::new();
    let frozen =
        FrozenHashBag::try_from_counts_with_hasher(fx.contributions.clone(), hasher.clone())
            .expect("scaling hash bag fits u64");
    let mut std_bag = HashMap::with_capacity_and_hasher(n, hasher.clone());
    for &(k, c) in &fx.contributions {
        if c > 0 {
            *std_bag.entry(k).or_insert(0_u64) += c;
        }
    }
    support::measure_with_setup_output(
        &format!("{prefix}.frost.build"),
        fx.total_count,
        || fx.contributions.clone(),
        |owned| {
            FrozenHashBag::try_from_counts_with_hasher(owned, hasher.clone())
                .expect("scaling hash bag fits u64")
        },
        |built| built.iter().map(|(_, c)| c).sum(),
    );
    support::measure_with_setup_output(
        &format!("{prefix}.std.build"),
        fx.total_count,
        || fx.contributions.clone(),
        |owned| {
            let mut map = HashMap::with_capacity_and_hasher(n, hasher.clone());
            for (k, c) in owned {
                if c > 0 {
                    *map.entry(k).or_insert(0_u64) += c;
                }
            }
            map
        },
        |built| built.values().copied().sum(),
    );
    let batch = try_build_query_batch(seed ^ 0x4250, &fx.sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid scaling hash_bag query batch");
    let expected: u64 = batch
        .queries
        .iter()
        .map(|q| fx.oracle.get(q).copied().unwrap_or(0))
        .fold(0_u64, u64::wrapping_add);
    support::measure(&format!("{prefix}.frost.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&batch.queries) {
            acc = acc.wrapping_add(black_box(black_box(&frozen).count(&q)));
        }
        acc
    });
    support::measure(&format!("{prefix}.std.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&batch.queries) {
            let count = black_box(&std_bag).get(&q).copied().unwrap_or(0);
            acc = acc.wrapping_add(black_box(count));
        }
        acc
    });
}

#[allow(
    clippy::too_many_lines,
    reason = "paired ordered/hash multimap scaling cases share one fixture and query batch"
)]
fn bench_scaling_multimaps(n: usize) {
    let ord_prefix = format!("scaling.ordered_multimap.n{n}");
    let hash_prefix = format!("scaling.hash_multimap.n{n}");
    let suffixes = [
        "frost.build",
        "std.build",
        "frost.lookup.hit_50",
        "std.lookup.hit_50",
    ];
    let want_ord = scaling_prefix_selected(&ord_prefix, &suffixes);
    let want_hash = scaling_prefix_selected(&hash_prefix, &suffixes);
    if !want_ord && !want_hash {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA2_0003 ^ support::as_u64(n);
    let fx = build_multimap_fixture(seed, n);
    let batch = try_build_query_batch(seed ^ 0x5150, &fx.sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid scaling multimap query batch");
    let expected: u64 = batch
        .queries
        .iter()
        .map(|q| fiber_checksum(fx.oracle.get(q).map_or(&[][..], Vec::as_slice)))
        .fold(0_u64, u64::wrapping_add);

    if want_ord {
        let frozen: FrozenOrderedMultimap<u64, u64> = fx.entries.iter().copied().collect();
        let mut std_mm: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for &(k, v) in &fx.entries {
            std_mm.entry(k).or_default().push(v);
        }
        support::measure_with_setup_output(
            &format!("{ord_prefix}.frost.build"),
            fx.total_values,
            || fx.entries.clone(),
            |owned| {
                owned
                    .into_iter()
                    .collect::<FrozenOrderedMultimap<u64, u64>>()
            },
            |built| support::as_u64(built.total_values_len()),
        );
        support::measure_with_setup_output(
            &format!("{ord_prefix}.std.build"),
            fx.total_values,
            || fx.entries.clone(),
            |owned| {
                let mut map: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
                for (k, v) in owned {
                    map.entry(k).or_default().push(v);
                }
                map
            },
            |built| support::as_u64(built.values().map(Vec::len).sum()),
        );
        support::measure(
            &format!("{ord_prefix}.frost.lookup.hit_50"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    let fiber = black_box(black_box(&frozen).get_values(&q));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
                }
                acc
            },
        );
        support::measure(&format!("{ord_prefix}.std.lookup.hit_50"), expected, || {
            let mut acc = 0_u64;
            for &q in black_box(&batch.queries) {
                let fiber = black_box(black_box(&std_mm).get(&q).map_or(&[][..], Vec::as_slice));
                acc = acc.wrapping_add(fiber_checksum(fiber));
            }
            acc
        });
    }

    if want_hash {
        let hasher = RandomState::new();
        let frozen =
            FrozenHashMultimap::from_iter_with_hasher(fx.entries.iter().copied(), hasher.clone());
        let mut std_mm: HashMap<u64, Vec<u64>, RandomState> =
            HashMap::with_capacity_and_hasher(n, hasher.clone());
        for &(k, v) in &fx.entries {
            std_mm.entry(k).or_default().push(v);
        }
        support::measure_with_setup_output(
            &format!("{hash_prefix}.frost.build"),
            fx.total_values,
            || fx.entries.clone(),
            |owned| FrozenHashMultimap::from_iter_with_hasher(owned, hasher.clone()),
            |built| support::as_u64(built.total_values_len()),
        );
        support::measure_with_setup_output(
            &format!("{hash_prefix}.std.build"),
            fx.total_values,
            || fx.entries.clone(),
            |owned| {
                let mut map: HashMap<u64, Vec<u64>, RandomState> =
                    HashMap::with_capacity_and_hasher(n, hasher.clone());
                for (k, v) in owned {
                    map.entry(k).or_default().push(v);
                }
                map
            },
            |built| support::as_u64(built.values().map(Vec::len).sum()),
        );
        support::measure(
            &format!("{hash_prefix}.frost.lookup.hit_50"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    let fiber = black_box(black_box(&frozen).get_values(&q));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
                }
                acc
            },
        );
        support::measure(
            &format!("{hash_prefix}.std.lookup.hit_50"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    let fiber =
                        black_box(black_box(&std_mm).get(&q).map_or(&[][..], Vec::as_slice));
                    acc = acc.wrapping_add(fiber_checksum(fiber));
                }
                acc
            },
        );
    }
}

fn bench_scaling_bimap(n: usize, with_build: bool) {
    let prefix = format!("scaling.bimap.n{n}");
    let suffixes: &[&str] = if with_build {
        &[
            "frost.build",
            "std.build",
            "frost.lookup.hit_50",
            "std.lookup.hit_50",
        ]
    } else {
        &["frost.lookup.hit_50", "std.lookup.hit_50"]
    };
    if !scaling_prefix_selected(&prefix, suffixes) {
        return;
    }
    let seed = SEED_BASE ^ 0x5CA2_0004 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed ^ 0x03);
    let pairs: Vec<(u64, u64)> = corpus.keys.iter().map(|&l| (l, right_of(l))).collect();
    let sorted_left = corpus.sorted_keys;
    let mut sorted_right: Vec<u64> = pairs.iter().map(|&(_, r)| r).collect();
    sorted_right.sort_unstable();
    let expected_len = support::as_u64(n);
    let frozen: FrozenBimap<u64, u64> =
        FrozenBimap::<u64, u64>::try_from_pairs(pairs.clone()).expect("bijective pairs");
    let std_left: BTreeMap<u64, u64> = pairs.iter().copied().collect();
    let std_right: BTreeMap<u64, u64> = pairs.iter().map(|&(l, r)| (r, l)).collect();

    if with_build {
        support::measure_with_setup_output(
            &format!("{prefix}.frost.build"),
            expected_len,
            || pairs.clone(),
            |owned| FrozenBimap::<u64, u64>::try_from_pairs(owned).expect("bijective pairs"),
            |built| support::as_u64(built.len()),
        );
        support::measure_with_setup_output(
            &format!("{prefix}.std.build"),
            expected_len,
            || pairs.clone(),
            |owned| {
                let left: BTreeMap<u64, u64> = owned.iter().copied().collect();
                let right: BTreeMap<u64, u64> = owned.into_iter().map(|(l, r)| (r, l)).collect();
                (left, right)
            },
            |(left, _)| support::as_u64(left.len()),
        );
    }

    let left_batch = try_build_query_batch(seed ^ 0x6150, &sorted_left, QUERY_BATCH_LEN, 50)
        .expect("valid scaling bimap left batch");
    let right_batch = try_build_query_batch(seed ^ 0x6250, &sorted_right, QUERY_BATCH_LEN, 50)
        .expect("valid scaling bimap right batch");
    let mut expected = 0_u64;
    for &q in &left_batch.queries {
        if let Some(&r) = std_left.get(&q) {
            expected = expected.wrapping_add(r);
        }
    }
    for &q in &right_batch.queries {
        if let Some(&l) = std_right.get(&q) {
            expected = expected.wrapping_add(l);
        }
    }
    support::measure(&format!("{prefix}.frost.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&left_batch.queries) {
            if let Some(&r) = black_box(black_box(&frozen).get_by_left(&q)) {
                acc = acc.wrapping_add(r);
            }
        }
        for &q in black_box(&right_batch.queries) {
            if let Some(&l) = black_box(black_box(&frozen).get_by_right(&q)) {
                acc = acc.wrapping_add(l);
            }
        }
        acc
    });
    support::measure(&format!("{prefix}.std.lookup.hit_50"), expected, || {
        let mut acc = 0_u64;
        for &q in black_box(&left_batch.queries) {
            if let Some(&r) = black_box(black_box(&std_left).get(&q)) {
                acc = acc.wrapping_add(r);
            }
        }
        for &q in black_box(&right_batch.queries) {
            if let Some(&l) = black_box(black_box(&std_right).get(&q)) {
                acc = acc.wrapping_add(l);
            }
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
        bench_ordered_bag(n);
        bench_hash_bag(n);
        bench_ordered_multimap(n);
        bench_hash_multimap(n);
        bench_bimap(n);
    }
    if support::scaling_mode() {
        for &n in &SCALING_POW2_GAP_SIZES {
            bench_scaling_ordered_bag(n, true);
            bench_scaling_hash_bag(n);
            bench_scaling_multimaps(n);
            bench_scaling_bimap(n, true);
        }
        for &n in &SCALING_NON_POW2_SIZES {
            bench_scaling_ordered_bag(n, false);
            bench_scaling_bimap(n, false);
        }
    }
    support::finish();
}
