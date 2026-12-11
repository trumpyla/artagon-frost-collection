//! Head-to-head benchmark suite for Wave W2 `ADR-0033` opt-in backends:
//!
//! 1. `FrozenHashMap` and `FrozenHashSet` with `std::collections::hash_map::RandomState`
//!    (control) vs `RapidBuildHasher` (`rapidhash-4`) vs `FoldBuildHasher`
//!    (`foldhash-0_2`) vs `Frozen<HashbrownMap/Set>` (`hashbrown-0_17`).
//! 2. `RpdsOrdMap` (`rpds-1`) vs `ImblOrdMap` (`imbl-7`) vs `std::collections::BTreeMap`
//!    (control) for point lookups and structural-sharing snapshot copy-on-write inserts.
//! 3. `RpdsHashMap` (`rpds-1`) vs `imbl::GenericHashMap` (`imbl-7`) under both
//!    matched `RapidBuildHasher` (same seed) and matched `RandomState` (same
//!    state) for unconfounded lookup and persistent snapshot-insert comparisons.
//!
//! Timing scope:
//! - `lookup.*`: warm-cache operation timing over 256 queries; fixture build
//!   and exact oracle validation run outside timing.
//! - `build` and `snapshot_insert`: setup clone and output drop stay outside
//!   timing via `measure_with_setup_output`; internal allocations performed by
//!   the timed operation remain included.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::hash::RandomState;
use std::hint::black_box;

use frost_adapters::backend::{hashbrown, imbl, rpds};
use frost_adapters::read::{Entries, LookupRef, SetContains};
use frost_adapters::write::{MapInsert, SetInsert};
use frost_adapters::{
    FoldBuildHasher, FreezeWith, HashbrownMap, HashbrownSet, ImblMap, ImblOrdMap, RapidBuildHasher,
    Retain, RpdsHashMap, RpdsOrdMap, Shrink,
};
use frost_stored::family::{FrozenHashMap, FrozenHashSet};
use frost_test_support::bench as support;
use frost_test_support::bench_workloads::try_build_query_batch;
use frost_test_support::exotic_workloads::random_u64_keys;

const SEED_BASE: u64 = 0x4652_4f53_5457_3242;
const ALL_SIZES: [usize; 2] = [64, 4_096];
const QUICK_SIZES: [usize; 1] = [64];
const QUERY_BATCH_LEN: usize = 256;

#[inline]
const fn map_value(key: u64) -> u64 {
    key.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x517C_C1B7_2722_0A95
}

fn any_selected(prefix: &str, suffixes: &[&str]) -> bool {
    if support::listing() {
        return true;
    }
    suffixes
        .iter()
        .any(|s| support::matches_filter(&format!("{prefix}.{s}")))
}

fn to_btree_frozen<S: core::hash::BuildHasher>(
    m: &FrozenHashMap<u64, u64, S>,
) -> BTreeMap<u64, u64> {
    m.iter().map(|(&k, &v)| (k, v)).collect()
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash_map head-to-head cases share one corpus, query batch, and oracle"
)]
fn bench_hash_map(n: usize) {
    let prefix = format!("w2_backends.hash_map.n{n}");
    if !any_selected(
        &prefix,
        &[
            "std_random.build",
            "rapidhash.build",
            "foldhash.build",
            "hashbrown_rapid.build",
            "hashbrown_fold.build",
            "std_random.lookup.hit_50",
            "rapidhash.lookup.hit_50",
            "foldhash.lookup.hit_50",
            "hashbrown_rapid.lookup.hit_50",
            "hashbrown_fold.lookup.hit_50",
            "std_random.lookup.hit_100",
            "rapidhash.lookup.hit_100",
            "foldhash.lookup.hit_100",
            "hashbrown_rapid.lookup.hit_100",
            "hashbrown_fold.lookup.hit_100",
        ],
    ) {
        return;
    }

    let seed = SEED_BASE ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(u64, u64)> = corpus.keys.iter().map(|&k| (k, map_value(k))).collect();
    let sorted_keys = &corpus.sorted_keys;
    let oracle: BTreeMap<u64, u64> = entries.iter().copied().collect();
    let expected_len = support::as_u64(n);

    let std_hasher = RandomState::new();
    let rapid_hasher = RapidBuildHasher::with_seed(seed ^ 0x1111);
    let fold_hasher = FoldBuildHasher::with_seed(seed ^ 0x2222);

    let map_std = FrozenHashMap::from_iter_with_hasher(entries.iter().copied(), std_hasher.clone());
    let map_rapid = FrozenHashMap::from_iter_with_hasher(entries.iter().copied(), rapid_hasher);
    let map_fold = FrozenHashMap::from_iter_with_hasher(entries.iter().copied(), fold_hasher);
    let map_hb_rapid = {
        let mut raw = hashbrown::HashMap::with_capacity_and_hasher(entries.len(), rapid_hasher);
        raw.extend(entries.iter().copied());
        HashbrownMap::new(raw).freeze_with(Shrink)
    };
    let map_hb_fold = {
        let mut raw = hashbrown::HashMap::with_capacity_and_hasher(entries.len(), fold_hasher);
        raw.extend(entries.iter().copied());
        HashbrownMap::new(raw).freeze_with(Shrink)
    };
    // Verify complete map entries (not only lengths) against independent BTreeMap oracle.
    assert_eq!(to_btree_frozen(&map_std), oracle);
    assert_eq!(to_btree_frozen(&map_rapid), oracle);
    assert_eq!(to_btree_frozen(&map_fold), oracle);
    assert_eq!(
        Entries::entries(&map_hb_rapid)
            .map(|(&k, &v)| (k, v))
            .collect::<BTreeMap<_, _>>(),
        oracle
    );
    assert_eq!(
        Entries::entries(&map_hb_fold)
            .map(|(&k, &v)| (k, v))
            .collect::<BTreeMap<_, _>>(),
        oracle
    );

    support::measure_with_setup_output(
        &format!("{prefix}.std_random.build"),
        expected_len,
        || entries.clone(),
        |owned| FrozenHashMap::from_iter_with_hasher(owned, std_hasher.clone()),
        |built| {
            assert_eq!(to_btree_frozen(built), oracle);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.rapidhash.build"),
        expected_len,
        || entries.clone(),
        |owned| FrozenHashMap::from_iter_with_hasher(owned, rapid_hasher),
        |built| {
            assert_eq!(to_btree_frozen(built), oracle);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.foldhash.build"),
        expected_len,
        || entries.clone(),
        |owned| FrozenHashMap::from_iter_with_hasher(owned, fold_hasher),
        |built| {
            assert_eq!(to_btree_frozen(built), oracle);
            support::as_u64(built.len())
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.hashbrown_rapid.build"),
        expected_len,
        || entries.clone(),
        |owned| {
            let mut raw = hashbrown::HashMap::with_capacity_and_hasher(owned.len(), rapid_hasher);
            raw.extend(owned);
            HashbrownMap::new(raw).freeze_with(Retain)
        },
        |built| {
            let got: BTreeMap<u64, u64> = Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
            assert_eq!(got, oracle);
            support::as_u64(frost_adapters::read::Len::len(built))
        },
    );
    support::measure_with_setup_output(
        &format!("{prefix}.hashbrown_fold.build"),
        expected_len,
        || entries.clone(),
        |owned| {
            let mut raw = hashbrown::HashMap::with_capacity_and_hasher(owned.len(), fold_hasher);
            raw.extend(owned);
            HashbrownMap::new(raw).freeze_with(Retain)
        },
        |built| {
            let got: BTreeMap<u64, u64> = Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
            assert_eq!(got, oracle);
            support::as_u64(frost_adapters::read::Len::len(built))
        },
    );

    for hit_pct in [50_usize, 100] {
        let batch = try_build_query_batch(
            seed ^ 0x1000 ^ support::as_u64(hit_pct),
            sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_map query batch");
        let mut expected = 0_u64;
        for &q in &batch.queries {
            let want = oracle.get(&q).copied();
            assert_eq!(map_std.get(&q).copied(), want);
            assert_eq!(map_rapid.get(&q).copied(), want);
            assert_eq!(map_fold.get(&q).copied(), want);
            assert_eq!(LookupRef::get(&map_hb_rapid, &q).copied(), want);
            assert_eq!(LookupRef::get(&map_hb_fold, &q).copied(), want);
            if let Some(v) = want {
                expected = expected.wrapping_add(v);
            }
        }

        support::measure(
            &format!("{prefix}.std_random.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&map_std).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.rapidhash.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&map_rapid).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.foldhash.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&map_fold).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.hashbrown_rapid.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(LookupRef::get(black_box(&map_hb_rapid), &q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{prefix}.hashbrown_fold.lookup.hit_{hit_pct}"),
            expected,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(LookupRef::get(black_box(&map_hb_fold), &q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
    }
}

#[allow(clippy::too_many_lines)]
fn bench_hash_set(n: usize) {
    let prefix = format!("w2_backends.hash_set.n{n}");
    if !any_selected(
        &prefix,
        &[
            "std_random.lookup.hit_0",
            "rapidhash.lookup.hit_0",
            "foldhash.lookup.hit_0",
            "hashbrown_fold.lookup.hit_0",
            "std_random.lookup.hit_50",
            "rapidhash.lookup.hit_50",
            "foldhash.lookup.hit_50",
            "hashbrown_fold.lookup.hit_50",
        ],
    ) {
        return;
    }

    let seed = SEED_BASE ^ 0x3000 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let keys = &corpus.keys;
    let sorted_keys = &corpus.sorted_keys;
    let oracle: BTreeSet<u64> = sorted_keys.iter().copied().collect();

    let std_hasher = RandomState::new();
    let rapid_hasher = RapidBuildHasher::with_seed(seed ^ 0x3333);
    let fold_hasher = FoldBuildHasher::with_seed(seed ^ 0x4444);

    let set_std = FrozenHashSet::from_iter_with_hasher(keys.iter().copied(), std_hasher);
    let set_rapid = FrozenHashSet::from_iter_with_hasher(keys.iter().copied(), rapid_hasher);
    let set_fold = FrozenHashSet::from_iter_with_hasher(keys.iter().copied(), fold_hasher);
    let set_hb_fold = {
        let mut s = HashbrownSet::new(hashbrown::HashSet::with_capacity_and_hasher(
            keys.len(),
            fold_hasher,
        ));
        for &k in keys {
            let _ = SetInsert::insert(&mut s, k);
        }
        s.freeze_with(Shrink)
    };

    for hit_pct in [0_usize, 50] {
        let batch = try_build_query_batch(
            seed ^ 0x2000 ^ support::as_u64(hit_pct),
            sorted_keys,
            QUERY_BATCH_LEN,
            hit_pct,
        )
        .expect("valid hash_set query batch");
        let expected_hits = support::as_u64(batch.expected_hits);
        for &q in &batch.queries {
            let want = oracle.contains(&q);
            assert_eq!(set_std.contains(&q), want);
            assert_eq!(set_rapid.contains(&q), want);
            assert_eq!(set_fold.contains(&q), want);
            assert_eq!(SetContains::contains(&set_hb_fold, &q), want);
        }

        support::measure(
            &format!("{prefix}.std_random.lookup.hit_{hit_pct}"),
            expected_hits,
            || {
                let mut hits = 0_u64;
                for &q in black_box(&batch.queries) {
                    hits += u64::from(black_box(black_box(&set_std).contains(&q)));
                }
                hits
            },
        );
        support::measure(
            &format!("{prefix}.rapidhash.lookup.hit_{hit_pct}"),
            expected_hits,
            || {
                let mut hits = 0_u64;
                for &q in black_box(&batch.queries) {
                    hits += u64::from(black_box(black_box(&set_rapid).contains(&q)));
                }
                hits
            },
        );
        support::measure(
            &format!("{prefix}.foldhash.lookup.hit_{hit_pct}"),
            expected_hits,
            || {
                let mut hits = 0_u64;
                for &q in black_box(&batch.queries) {
                    hits += u64::from(black_box(black_box(&set_fold).contains(&q)));
                }
                hits
            },
        );
        support::measure(
            &format!("{prefix}.hashbrown_fold.lookup.hit_{hit_pct}"),
            expected_hits,
            || {
                let mut hits = 0_u64;
                for &q in black_box(&batch.queries) {
                    hits += u64::from(black_box(SetContains::contains(
                        black_box(&set_hb_fold),
                        &q,
                    )));
                }
                hits
            },
        );
    }
}

#[allow(clippy::too_many_lines)]
fn bench_persistent_maps(n: usize) {
    let ord_prefix = format!("w2_backends.persistent_ord_map.n{n}");
    let hash_prefix = format!("w2_backends.persistent_hash_map.n{n}");
    let run_ord = any_selected(
        &ord_prefix,
        &[
            "rpds_ord.lookup.hit_50",
            "imbl_ord.lookup.hit_50",
            "std_btree.lookup.hit_50",
            "rpds_ord.snapshot_insert",
            "imbl_ord.snapshot_insert",
            "std_btree.snapshot_insert",
        ],
    );
    let run_hash = any_selected(
        &hash_prefix,
        &[
            "rpds_hash_rapid.lookup.hit_50",
            "imbl_hash_rapid.lookup.hit_50",
            "rpds_hash_std.lookup.hit_50",
            "imbl_hash.lookup.hit_50",
            "rpds_hash_rapid.snapshot_insert",
            "imbl_hash_rapid.snapshot_insert",
            "rpds_hash_std.snapshot_insert",
            "imbl_hash.snapshot_insert",
        ],
    );
    if !run_ord && !run_hash {
        return;
    }

    let seed = SEED_BASE ^ 0x5000 ^ support::as_u64(n);
    let corpus = random_u64_keys(n, 0, seed);
    let entries: Vec<(u64, u64)> = corpus.keys.iter().map(|&k| (k, map_value(k))).collect();
    let sorted_keys = &corpus.sorted_keys;
    let btree: BTreeMap<u64, u64> = entries.iter().copied().collect();
    let batch = try_build_query_batch(seed ^ 0x6000, sorted_keys, QUERY_BATCH_LEN, 50)
        .expect("valid persistent query batch");
    let expected_sum: u64 = batch
        .queries
        .iter()
        .filter_map(|q| btree.get(q).copied())
        .fold(0_u64, u64::wrapping_add);
    let new_key = sorted_keys.last().copied().unwrap_or(0).wrapping_add(1);
    let new_val = map_value(new_key);
    let mut oracle_after_insert = btree.clone();
    oracle_after_insert.insert(new_key, new_val);
    let expected_after_insert = support::as_u64(oracle_after_insert.len());

    if run_ord {
        let mut rpds_ord = RpdsOrdMap::new(rpds::RedBlackTreeMapSync::new_sync());
        let mut imbl_ord = ImblOrdMap::new(imbl::OrdMap::new());
        for &(k, v) in &entries {
            rpds_ord.inner_mut().insert_mut(k, v);
            let _ = MapInsert::insert(&mut imbl_ord, k, v);
        }
        let frozen_rpds_ord = rpds_ord.clone().freeze_with(Retain);
        let frozen_imbl_ord = imbl_ord.clone().freeze_with(Retain);
        assert_eq!(
            Entries::entries(&frozen_rpds_ord)
                .map(|(&k, &v)| (k, v))
                .collect::<BTreeMap<_, _>>(),
            btree
        );
        assert_eq!(
            Entries::entries(&frozen_imbl_ord)
                .map(|(&k, &v)| (k, v))
                .collect::<BTreeMap<_, _>>(),
            btree
        );
        for &q in &batch.queries {
            let want = btree.get(&q).copied();
            assert_eq!(LookupRef::get(&frozen_rpds_ord, &q).copied(), want);
            assert_eq!(LookupRef::get(&frozen_imbl_ord, &q).copied(), want);
        }

        support::measure(
            &format!("{ord_prefix}.rpds_ord.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(LookupRef::get(black_box(&frozen_rpds_ord), &q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{ord_prefix}.imbl_ord.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(LookupRef::get(black_box(&frozen_imbl_ord), &q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{ord_prefix}.std_btree.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&btree).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure_with_setup_output(
            &format!("{ord_prefix}.rpds_ord.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&rpds_ord).clone();
                next.inner_mut()
                    .insert_mut(black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                let got: BTreeMap<u64, u64> =
                    Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
                assert_eq!(got, oracle_after_insert);
                support::as_u64(frost_adapters::read::Len::len(built))
            },
        );
        support::measure_with_setup_output(
            &format!("{ord_prefix}.imbl_ord.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&imbl_ord).clone();
                let _ = MapInsert::insert(&mut next, black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                let got: BTreeMap<u64, u64> =
                    Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
                assert_eq!(got, oracle_after_insert);
                support::as_u64(frost_adapters::read::Len::len(built))
            },
        );
        support::measure_with_setup_output(
            &format!("{ord_prefix}.std_btree.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&btree).clone();
                let _ = next.insert(black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                assert_eq!(built, &oracle_after_insert);
                support::as_u64(built.len())
            },
        );
    }

    if run_hash {
        let rapid_hasher = RapidBuildHasher::with_seed(seed ^ 0x7777);
        let std_hasher = RandomState::new();
        let mut rpds_hash_rapid = RpdsHashMap::new(
            rpds::HashTrieMapSync::new_with_hasher_and_ptr_kind(rapid_hasher),
        );
        let mut imbl_hash_rapid = imbl::GenericHashMap::<
            u64,
            u64,
            RapidBuildHasher,
            imbl::shared_ptr::DefaultSharedPtr,
        >::with_hasher(rapid_hasher);
        let mut rpds_hash_std = RpdsHashMap::new(
            rpds::HashTrieMapSync::new_with_hasher_and_ptr_kind(std_hasher.clone()),
        );
        let mut imbl_hash_std = ImblMap::new(imbl::HashMap::with_hasher(std_hasher));
        for &(k, v) in &entries {
            rpds_hash_rapid.inner_mut().insert_mut(k, v);
            let _ = imbl_hash_rapid.insert(k, v);
            rpds_hash_std.inner_mut().insert_mut(k, v);
            let _ = MapInsert::insert(&mut imbl_hash_std, k, v);
        }
        let frozen_rpds_hash_rapid = rpds_hash_rapid.clone().freeze_with(Retain);
        let frozen_rpds_hash_std = rpds_hash_std.clone().freeze_with(Retain);
        let frozen_imbl_hash_std = imbl_hash_std.clone().freeze_with(Retain);
        assert_eq!(
            Entries::entries(&frozen_rpds_hash_rapid)
                .map(|(&k, &v)| (k, v))
                .collect::<BTreeMap<_, _>>(),
            btree
        );
        assert_eq!(
            imbl_hash_rapid
                .iter()
                .map(|(&k, &v)| (k, v))
                .collect::<BTreeMap<_, _>>(),
            btree
        );
        assert_eq!(
            Entries::entries(&frozen_rpds_hash_std)
                .map(|(&k, &v)| (k, v))
                .collect::<BTreeMap<_, _>>(),
            btree
        );
        assert_eq!(
            Entries::entries(&frozen_imbl_hash_std)
                .map(|(&k, &v)| (k, v))
                .collect::<BTreeMap<_, _>>(),
            btree
        );
        for &q in &batch.queries {
            let want = btree.get(&q).copied();
            assert_eq!(LookupRef::get(&frozen_rpds_hash_rapid, &q).copied(), want);
            assert_eq!(imbl_hash_rapid.get(&q).copied(), want);
            assert_eq!(LookupRef::get(&frozen_rpds_hash_std, &q).copied(), want);
            assert_eq!(LookupRef::get(&frozen_imbl_hash_std, &q).copied(), want);
        }

        support::measure(
            &format!("{hash_prefix}.rpds_hash_rapid.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) =
                        black_box(LookupRef::get(black_box(&frozen_rpds_hash_rapid), &q))
                    {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{hash_prefix}.imbl_hash_rapid.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) = black_box(black_box(&imbl_hash_rapid).get(&q)) {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{hash_prefix}.rpds_hash_std.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) =
                        black_box(LookupRef::get(black_box(&frozen_rpds_hash_std), &q))
                    {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure(
            &format!("{hash_prefix}.imbl_hash.lookup.hit_50"),
            expected_sum,
            || {
                let mut acc = 0_u64;
                for &q in black_box(&batch.queries) {
                    if let Some(&v) =
                        black_box(LookupRef::get(black_box(&frozen_imbl_hash_std), &q))
                    {
                        acc = acc.wrapping_add(v);
                    }
                }
                acc
            },
        );
        support::measure_with_setup_output(
            &format!("{hash_prefix}.rpds_hash_rapid.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&rpds_hash_rapid).clone();
                next.inner_mut()
                    .insert_mut(black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                let got: BTreeMap<u64, u64> =
                    Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
                assert_eq!(got, oracle_after_insert);
                support::as_u64(frost_adapters::read::Len::len(built))
            },
        );
        support::measure_with_setup_output(
            &format!("{hash_prefix}.imbl_hash_rapid.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&imbl_hash_rapid).clone();
                let _ = next.insert(black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                let got: BTreeMap<u64, u64> = built.iter().map(|(&k, &v)| (k, v)).collect();
                assert_eq!(got, oracle_after_insert);
                support::as_u64(built.len())
            },
        );
        support::measure_with_setup_output(
            &format!("{hash_prefix}.rpds_hash_std.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&rpds_hash_std).clone();
                next.inner_mut()
                    .insert_mut(black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                let got: BTreeMap<u64, u64> =
                    Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
                assert_eq!(got, oracle_after_insert);
                support::as_u64(frost_adapters::read::Len::len(built))
            },
        );
        support::measure_with_setup_output(
            &format!("{hash_prefix}.imbl_hash.snapshot_insert"),
            expected_after_insert,
            || (),
            |()| {
                let mut next = black_box(&imbl_hash_std).clone();
                let _ = MapInsert::insert(&mut next, black_box(new_key), black_box(new_val));
                next
            },
            |built| {
                let got: BTreeMap<u64, u64> =
                    Entries::entries(built).map(|(&k, &v)| (k, v)).collect();
                assert_eq!(got, oracle_after_insert);
                support::as_u64(frost_adapters::read::Len::len(built))
            },
        );
    }
}

fn main() {
    support::set_bench_crate("frost-adapters");
    if !support::listing() {
        support::header();
    }
    let sizes: &[usize] = if support::quick_mode() {
        &QUICK_SIZES
    } else {
        &ALL_SIZES
    };
    for &n in sizes {
        bench_hash_map(n);
        bench_hash_set(n);
        bench_persistent_maps(n);
    }
    support::finish();
}
