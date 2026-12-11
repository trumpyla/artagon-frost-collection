//! Admission benchmark suite for [`PersistentIntSet`](frost_integer::persistent::PersistentIntSet)
//! (`ADR-0024`, `frost-6am.1`).
//!
//! Compares the persistent structural-sharing B+ tree directory against:
//! - [`FrozenIntSet`](frost_integer::integer::FrozenIntSet) using explicit flat
//!   `IntSetPolicy::chunked()` storage (which shares chunk containers across a
//!   flat copied directory) and `IntSetPolicy::auto()`, and
//! - `std::collections::BTreeSet<u64>` (`clone` + mutate / native operations)
//!   as the standard-library control.
//!
//! Timing boundaries:
//! - `clone`, `point_insert`, `point_remove`, `union_*`, `intersection_*`,
//!   `difference_*`, `convert_*`, `contains`, and `iter` prepare base sets and
//!   query batches outside the timed region; derived outputs are consumed and
//!   dropped inside `measure` unless noted (`build` uses `measure_with_setup_output`
//!   so input cloning and output drop stay outside timing).
//! - `history_v32` measures the complete retained-version lifecycle: deriving
//!   32 branching snapshots from one base, keeping all 32 alive simultaneously,
//!   probing across them, and dropping the retained version table inside timing.
//!
//! Every case validates its exact digest or cardinality against the `BTreeSet`
//! oracle before timing.
#![forbid(unsafe_code)]

use frost_integer::integer::{FrozenIntSet, IntSetPolicy};
use frost_integer::persistent::{PersistentIntSet, PersistentIntSetLimits};
use frost_test_support::bench as support;
use std::collections::BTreeSet;
use std::hint::black_box;

const KEYS_PER_CHUNK: u64 = 16;
const HISTORY_VERSIONS: usize = 32;
const QUERY_BATCH: usize = 1_024;

/// Deterministic `splitmix64` stream for workload and query generation.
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
        usize::try_from(self.next() % support::as_u64(bound)).expect("below usize bound")
    }
}

fn generate_chunked_keys(chunks: u64, keys_per_chunk: u64, prefix_start: u64) -> Vec<u64> {
    let mut keys = Vec::with_capacity(
        usize::try_from(chunks * keys_per_chunk).expect("benchmark corpus fits usize"),
    );
    for c in 0..chunks {
        let prefix = (prefix_start + c) << 16;
        for i in 0..keys_per_chunk {
            keys.push(prefix | (i * 19 + 3));
        }
    }
    keys
}

const fn make_key(chunk: u64, low: u16) -> u64 {
    (chunk << 16) | (low as u64)
}

#[allow(clippy::too_many_lines)]
fn bench_snapshot_and_updates(label: &str, chunks: u64) {
    let keys = generate_chunked_keys(chunks, KEYS_PER_CHUNK, 0);
    let limits = PersistentIntSetLimits::unbounded();
    let pers = PersistentIntSet::try_from_iter(keys.iter().copied(), limits)
        .expect("build persistent set");
    let frozen_chunked = FrozenIntSet::try_from_iter(keys.iter().copied(), IntSetPolicy::chunked())
        .expect("build chunked frozen set");
    let btree: BTreeSet<u64> = keys.iter().copied().collect();
    let base_card = support::as_u64(keys.len());
    assert_eq!(pers.cardinality(), base_card);
    assert_eq!(frozen_chunked.cardinality(), base_card);

    // 1. O(1) snapshot clone vs BTreeSet::clone.
    support::measure(
        &format!("persistent_int_set.{label}.frost.clone"),
        base_card,
        || black_box(black_box(&pers).clone()).cardinality(),
    );
    support::measure(
        &format!("persistent_int_set.{label}.frozen_chunked.clone"),
        base_card,
        || black_box(black_box(&frozen_chunked).clone()).cardinality(),
    );
    support::measure(
        &format!("persistent_int_set.{label}.btree.clone"),
        base_card,
        || support::as_u64(black_box(black_box(&btree).clone()).len()),
    );

    // 2. Single-key persistent insert preserving base snapshot.
    let mid_chunk = chunks / 2;
    let insert_key = make_key(mid_chunk, 4_001);
    assert!(!btree.contains(&insert_key));
    let insert_singleton_chunked =
        FrozenIntSet::try_from_iter([insert_key], IntSetPolicy::chunked()).expect("singleton");
    let expected_ins = base_card + 1;

    support::measure(
        &format!("persistent_int_set.{label}.frost.point_insert"),
        expected_ins,
        || {
            black_box(
                black_box(&pers)
                    .try_with_inserted(black_box(insert_key))
                    .expect("insert"),
            )
            .cardinality()
        },
    );
    support::measure(
        &format!("persistent_int_set.{label}.frozen_chunked.point_insert"),
        expected_ins,
        || {
            black_box(
                black_box(&frozen_chunked)
                    .union_with_policy(
                        black_box(&insert_singleton_chunked),
                        IntSetPolicy::chunked(),
                    )
                    .expect("chunked union"),
            )
            .cardinality()
        },
    );
    support::measure(
        &format!("persistent_int_set.{label}.btree.point_insert"),
        expected_ins,
        || {
            let mut next = black_box(&btree).clone();
            next.insert(black_box(insert_key));
            support::as_u64(black_box(next).len())
        },
    );

    // 3. Single-key persistent remove preserving base snapshot.
    let remove_key = make_key(mid_chunk, 3);
    assert!(btree.contains(&remove_key));
    let remove_singleton_chunked =
        FrozenIntSet::try_from_iter([remove_key], IntSetPolicy::chunked()).expect("singleton");
    let expected_rem = base_card - 1;

    support::measure(
        &format!("persistent_int_set.{label}.frost.point_remove"),
        expected_rem,
        || {
            black_box(
                black_box(&pers)
                    .try_with_removed(black_box(&remove_key))
                    .expect("remove"),
            )
            .cardinality()
        },
    );
    support::measure(
        &format!("persistent_int_set.{label}.frozen_chunked.point_remove"),
        expected_rem,
        || {
            black_box(
                black_box(&frozen_chunked)
                    .difference_with_policy(
                        black_box(&remove_singleton_chunked),
                        IntSetPolicy::chunked(),
                    )
                    .expect("chunked diff"),
            )
            .cardinality()
        },
    );
    support::measure(
        &format!("persistent_int_set.{label}.btree.point_remove"),
        expected_rem,
        || {
            let mut next = black_box(&btree).clone();
            next.remove(black_box(&remove_key));
            support::as_u64(black_box(next).len())
        },
    );

    // 4. Retained branching multi-version history (`V = 32` versions kept alive + probed + dropped).
    let mut rng = Rng(0xC0FF_EE01 ^ chunks);
    let edit_keys: Vec<u64> = (0..HISTORY_VERSIONS)
        .map(|i| {
            let c = rng.next() % chunks;
            (c << 16) | (2_000 + support::as_u64(i))
        })
        .collect();
    let edit_singletons: Vec<FrozenIntSet<u64>> = edit_keys
        .iter()
        .map(|&k| FrozenIntSet::try_from_iter([k], IntSetPolicy::chunked()).expect("singleton"))
        .collect();
    let expected_history_sum = {
        let mut versions = Vec::with_capacity(HISTORY_VERSIONS + 1);
        versions.push(btree.clone());
        let mut sum = 0_u64;
        for (i, &k) in edit_keys.iter().enumerate() {
            let parent = &versions[i / 2];
            let mut next = parent.clone();
            next.insert(k);
            sum += support::as_u64(next.len()) + u64::from(next.contains(&k));
            versions.push(next);
        }
        sum
    };

    support::measure(
        &format!("persistent_int_set.{label}.frost.history_v32"),
        expected_history_sum,
        || {
            let mut versions = Vec::with_capacity(HISTORY_VERSIONS + 1);
            versions.push(black_box(&pers).clone());
            let mut sum = 0_u64;
            for (i, &k) in edit_keys.iter().enumerate() {
                let next = versions[i / 2].try_with_inserted(k).expect("insert");
                sum += next.cardinality() + u64::from(next.contains(&k));
                versions.push(next);
            }
            black_box(&versions);
            drop(versions);
            sum
        },
    );
    support::measure(
        &format!("persistent_int_set.{label}.frozen_chunked.history_v32"),
        expected_history_sum,
        || {
            let mut versions = Vec::with_capacity(HISTORY_VERSIONS + 1);
            versions.push(black_box(&frozen_chunked).clone());
            let mut sum = 0_u64;
            for (i, singleton) in edit_singletons.iter().enumerate() {
                let next = versions[i / 2]
                    .union_with_policy(singleton, IntSetPolicy::chunked())
                    .expect("chunked union");
                sum += next.cardinality() + u64::from(next.contains(&edit_keys[i]));
                versions.push(next);
            }
            black_box(&versions);
            drop(versions);
            sum
        },
    );
    support::measure(
        &format!("persistent_int_set.{label}.btree.history_v32"),
        expected_history_sum,
        || {
            let mut versions = Vec::with_capacity(HISTORY_VERSIONS + 1);
            versions.push(black_box(&btree).clone());
            let mut sum = 0_u64;
            for (i, &k) in edit_keys.iter().enumerate() {
                let mut next = versions[i / 2].clone();
                next.insert(k);
                sum += support::as_u64(next.len()) + u64::from(next.contains(&k));
                versions.push(next);
            }
            black_box(&versions);
            drop(versions);
            sum
        },
    );
}

#[allow(clippy::too_many_lines)]
fn bench_reads_algebra_and_conversion() {
    let chunks = 256_u64;
    let left_keys = generate_chunked_keys(chunks, KEYS_PER_CHUNK, 0);
    let overlap_keys = generate_chunked_keys(chunks, KEYS_PER_CHUNK, chunks / 2);
    let disjoint_keys = generate_chunked_keys(chunks, KEYS_PER_CHUNK, chunks * 4);
    let limits = PersistentIntSetLimits::unbounded();

    let p_left = PersistentIntSet::try_from_iter(left_keys.iter().copied(), limits).unwrap();
    let p_overlap = PersistentIntSet::try_from_iter(overlap_keys.iter().copied(), limits).unwrap();
    let p_disjoint =
        PersistentIntSet::try_from_iter(disjoint_keys.iter().copied(), limits).unwrap();

    let f_left =
        FrozenIntSet::try_from_iter(left_keys.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let f_overlap =
        FrozenIntSet::try_from_iter(overlap_keys.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let f_disjoint =
        FrozenIntSet::try_from_iter(disjoint_keys.iter().copied(), IntSetPolicy::chunked())
            .unwrap();

    let b_left: BTreeSet<u64> = left_keys.iter().copied().collect();
    let b_overlap: BTreeSet<u64> = overlap_keys.iter().copied().collect();
    let b_disjoint: BTreeSet<u64> = disjoint_keys.iter().copied().collect();

    // 1. Membership lookup (50% hit rate, batch of 1,024).
    let mut rng = Rng(0x000A_11CE_5555);
    let queries: Vec<u64> = (0..QUERY_BATCH)
        .map(|slot| {
            if slot % 2 == 0 {
                left_keys[rng.below(left_keys.len())]
            } else {
                let c = rng.next() % chunks;
                make_key(c, 9_999)
            }
        })
        .collect();
    let expected_hits = queries.iter().filter(|q| b_left.contains(q)).count() as u64;

    support::measure(
        "persistent_int_set.c256.frost.lookup.hit_50",
        expected_hits,
        || {
            queries
                .iter()
                .filter(|q| black_box(&p_left).contains(black_box(*q)))
                .count() as u64
        },
    );
    support::measure(
        "persistent_int_set.c256.frozen_chunked.lookup.hit_50",
        expected_hits,
        || {
            queries
                .iter()
                .filter(|q| black_box(&f_left).contains(black_box(*q)))
                .count() as u64
        },
    );
    support::measure(
        "persistent_int_set.c256.btree.lookup.hit_50",
        expected_hits,
        || {
            queries
                .iter()
                .filter(|q| black_box(&b_left).contains(black_box(*q)))
                .count() as u64
        },
    );

    // 2. Full ordered iteration.
    let expected_xor: u64 = b_left.iter().copied().fold(0, |a, x| a ^ x);
    support::measure("persistent_int_set.c256.frost.iter", expected_xor, || {
        black_box(&p_left).iter().fold(0_u64, |a, x| a ^ x)
    });
    support::measure(
        "persistent_int_set.c256.frozen_chunked.iter",
        expected_xor,
        || black_box(&f_left).iter().fold(0_u64, |a, x| a ^ x),
    );
    support::measure("persistent_int_set.c256.btree.iter", expected_xor, || {
        black_box(&b_left).iter().copied().fold(0_u64, |a, x| a ^ x)
    });

    // 3. Disjoint-range union (subtree-reuse best case) and 50%-overlap algebra.
    let expected_union_disjoint = support::as_u64(b_left.union(&b_disjoint).count());
    let expected_union_overlap = support::as_u64(b_left.union(&b_overlap).count());
    let expected_inter_overlap = support::as_u64(b_left.intersection(&b_overlap).count());
    let expected_diff_overlap = support::as_u64(b_left.difference(&b_overlap).count());

    support::measure(
        "persistent_int_set.c256.frost.union_disjoint",
        expected_union_disjoint,
        || {
            black_box(
                black_box(&p_left)
                    .try_union(black_box(&p_disjoint))
                    .expect("union"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.frozen_chunked.union_disjoint",
        expected_union_disjoint,
        || {
            black_box(
                black_box(&f_left)
                    .union_with_policy(black_box(&f_disjoint), IntSetPolicy::chunked())
                    .expect("union"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.btree.union_disjoint",
        expected_union_disjoint,
        || {
            let out: BTreeSet<u64> = black_box(&b_left)
                .union(black_box(&b_disjoint))
                .copied()
                .collect();
            support::as_u64(black_box(out).len())
        },
    );

    support::measure(
        "persistent_int_set.c256.frost.union_overlap",
        expected_union_overlap,
        || {
            black_box(
                black_box(&p_left)
                    .try_union(black_box(&p_overlap))
                    .expect("union"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.frozen_chunked.union_overlap",
        expected_union_overlap,
        || {
            black_box(
                black_box(&f_left)
                    .union_with_policy(black_box(&f_overlap), IntSetPolicy::chunked())
                    .expect("union"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.btree.union_overlap",
        expected_union_overlap,
        || {
            let out: BTreeSet<u64> = black_box(&b_left)
                .union(black_box(&b_overlap))
                .copied()
                .collect();
            support::as_u64(black_box(out).len())
        },
    );

    support::measure(
        "persistent_int_set.c256.frost.intersection_overlap",
        expected_inter_overlap,
        || {
            black_box(
                black_box(&p_left)
                    .try_intersection(black_box(&p_overlap))
                    .expect("inter"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.frozen_chunked.intersection_overlap",
        expected_inter_overlap,
        || {
            black_box(
                black_box(&f_left)
                    .intersection_with_policy(black_box(&f_overlap), IntSetPolicy::chunked())
                    .expect("inter"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.btree.intersection_overlap",
        expected_inter_overlap,
        || {
            let out: BTreeSet<u64> = black_box(&b_left)
                .intersection(black_box(&b_overlap))
                .copied()
                .collect();
            support::as_u64(black_box(out).len())
        },
    );

    support::measure(
        "persistent_int_set.c256.frost.difference_overlap",
        expected_diff_overlap,
        || {
            black_box(
                black_box(&p_left)
                    .try_difference(black_box(&p_overlap))
                    .expect("diff"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.frozen_chunked.difference_overlap",
        expected_diff_overlap,
        || {
            black_box(
                black_box(&f_left)
                    .difference_with_policy(black_box(&f_overlap), IntSetPolicy::chunked())
                    .expect("diff"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.btree.difference_overlap",
        expected_diff_overlap,
        || {
            let out: BTreeSet<u64> = black_box(&b_left)
                .difference(black_box(&b_overlap))
                .copied()
                .collect();
            support::as_u64(black_box(out).len())
        },
    );

    // 4. Explicit construction and FrozenIntSet <-> PersistentIntSet conversion boundary.
    let exp_card = support::as_u64(left_keys.len());
    support::measure_with_setup_output(
        "persistent_int_set.c256.frost.build",
        exp_card,
        || left_keys.clone(),
        |input| PersistentIntSet::try_from_iter(input, limits).expect("build"),
        PersistentIntSet::cardinality,
    );
    support::measure_with_setup_output(
        "persistent_int_set.c256.frozen_chunked.build",
        exp_card,
        || left_keys.clone(),
        |input| FrozenIntSet::try_from_iter(input, IntSetPolicy::chunked()).expect("build"),
        FrozenIntSet::cardinality,
    );
    support::measure_with_setup_output(
        "persistent_int_set.c256.btree.build",
        exp_card,
        || left_keys.clone(),
        |input| input.into_iter().collect::<BTreeSet<u64>>(),
        |set| support::as_u64(set.len()),
    );

    support::measure(
        "persistent_int_set.c256.frost.convert_from_frozen",
        exp_card,
        || {
            black_box(
                black_box(&f_left)
                    .try_to_persistent(limits)
                    .expect("to_persistent"),
            )
            .cardinality()
        },
    );
    support::measure(
        "persistent_int_set.c256.frost.convert_to_frozen",
        exp_card,
        || {
            black_box(
                black_box(&p_left)
                    .try_to_frozen(IntSetPolicy::chunked())
                    .expect("to_frozen"),
            )
            .cardinality()
        },
    );
}

fn main() {
    support::header();
    bench_snapshot_and_updates("c64", 64);
    if !support::quick_mode() {
        bench_snapshot_and_updates("c256", 256);
        bench_snapshot_and_updates("c1024", 1_024);
    }
    bench_reads_algebra_and_conversion();
    support::finish();
}
