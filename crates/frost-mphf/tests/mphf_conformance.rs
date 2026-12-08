//! Conformance, algebraic (`[MPHF-EXACT]`), normative space-bound, non-`Clone`
//! rejection recovery, zero-copy `keys_set()`, borrowed batch read, and
//! cross-crate `MphfBimapSide` tests for `frost-mphf` (`T54` / `G8-mphf`).
#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_core::bimap::{BimapEngine, BimapError};
use frost_core::plan::TryFreezeWith;
use frost_core::profile::{FrozenMapEngine, MapProfile};
use frost_core::read::{
    BatchContains, BatchValueRef, Elements, Entries, Len, LookupRef, SetContains, SetGet, ValueRef,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};
use frost_mphf::{
    FrozenMphfMap, FrozenMphfSet, Mphf, MphfBimapSide, MphfError, MphfIndex, MphfPolicy,
};
use frost_stored::family::bimap::{HashedBimapSide, OrderedBimapSide};
use frost_test_support::exotic_workloads::{random_u64_1k, random_u64_100k, random_u64_keys};
use frost_test_support::trackers::DropTracker;
use proptest::prelude::*;

/// Non-`Clone` key whose `Hash` always emits a constant word, forcing seed
/// retry exhaustion whenever two or more distinct keys are built together.
#[derive(Debug, PartialEq, Eq)]
struct ConstantHashKey(u64);

impl Hash for ConstantHashKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(0xdead_beef);
    }
}

/// Non-`Clone` key whose equality and hash compare only `id`, keeping `tag`
/// observable to verify exact stored-representative retention.
#[derive(Debug)]
struct TaggedKey {
    id: u64,
    tag: &'static str,
}

impl PartialEq for TaggedKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for TaggedKey {}

impl Hash for TaggedKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

fn verify_exact_u64_corpus(keys: &[u64], absent: &[u64]) {
    let n = keys.len();
    let index = MphfIndex::try_build(keys, |k| k, MphfPolicy::default())
        .expect("distinct u64 corpus builds MphfIndex");
    assert_eq!(index.len(), n);
    assert_eq!(index.is_empty(), n == 0);

    // Bijection onto 0..n for all build keys.
    let mut seen = vec![false; n];
    for &k in keys {
        let slot = index.lookup(&k).expect("build key maps to a slot");
        assert!(slot < n, "slot {slot} out of bounds for n={n}");
        assert!(!seen[slot], "duplicate slot {slot} for key {k}");
        seen[slot] = true;
    }
    assert!(seen.iter().all(|&present| present));

    // Absent queries return None iff empty, else a valid in-bounds slot < n.
    for &q in absent {
        match index.lookup(&q) {
            None => assert_eq!(n, 0),
            Some(slot) => assert!(slot < n, "absent query slot {slot} out of bounds"),
        }
    }

    // Exact set differential oracle against HashSet (0 false positives).
    let oracle_set: HashSet<u64> = keys.iter().copied().collect();
    let set = FrozenMphfSet::try_from_unique(keys.to_vec()).expect("build FrozenMphfSet");
    assert_eq!(set.len(), oracle_set.len());
    assert_eq!(set.is_empty(), oracle_set.is_empty());
    for &k in keys {
        assert!(set.contains(&k));
        assert_eq!(set.get(&k), Some(&k));
    }
    for &q in absent {
        assert!(!oracle_set.contains(&q));
        assert!(!set.contains(&q), "false positive on absent key {q}");
        assert_eq!(set.get(&q), None);
    }

    // Exact map differential oracle against HashMap (0 false positives).
    let entries: Vec<(u64, u64)> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            (
                k,
                u64::try_from(i).expect("index fits u64").wrapping_mul(31),
            )
        })
        .collect();
    let oracle_map: HashMap<u64, u64> = entries.iter().copied().collect();
    let map = FrozenMphfMap::try_from_unique_entries(entries).expect("build FrozenMphfMap");
    assert_eq!(map.len(), oracle_map.len());
    assert_eq!(map.is_empty(), oracle_map.is_empty());
    for (&k, &v) in &oracle_map {
        assert!(map.contains_key(&k));
        assert_eq!(map.get(&k), Some(&v));
        assert_eq!(map.get_key_value(&k), Some((&k, &v)));
    }
    for &q in absent {
        assert!(!map.contains_key(&q));
        assert_eq!(map.get(&q), None);
        assert_eq!(map.get_key_value(&q), None);
    }

    // Zero-copy keys_set projection matches exact set and shares storage.
    let projected_a = map.keys_set();
    let projected_b = map.keys_set();
    assert!(projected_a.shares_keys_with(&projected_b));
    assert_eq!(projected_a, set);
}

#[test]
fn mphf_exact_small_and_boundary_sizes() {
    let empty_absent = [0_u64, 1, 42, u64::MAX];
    verify_exact_u64_corpus(&[], &empty_absent);
    verify_exact_u64_corpus(&[99], &[0, 1, 98, 100, u64::MAX]);

    for (idx, n) in [2_usize, 3, 5, 16, 63, 64, 65, 255, 512]
        .into_iter()
        .enumerate()
    {
        let seed = 0x5445_5354_0000_0001_u64.wrapping_add(u64::try_from(idx).unwrap());
        let corpus = random_u64_keys(n, 256, seed);
        verify_exact_u64_corpus(&corpus.keys, &corpus.absent_queries);
    }
}

#[test]
fn mphf_normative_1k_space_and_zero_false_positives() {
    let corpus = random_u64_1k();
    verify_exact_u64_corpus(&corpus.keys, &corpus.absent_queries);

    let set = FrozenMphfSet::try_from_unique(corpus.keys.clone()).expect("build 1k set");
    let bpk = set.index_bits_per_key();
    assert!(
        bpk <= 4.5,
        "1k MPHF index bits/key {bpk:.4} exceeded normative <= 4.5 b/k bound (bytes={}, buckets={}, overflow={}, remap={})",
        set.index_retained_bytes(),
        set.index().num_buckets(),
        set.index().overflow_count(),
        set.index().remap_len(),
    );
    assert_eq!(
        set.index_retained_bytes(),
        set.index().index_retained_bytes()
    );
}

#[test]
fn mphf_normative_100k_space_and_zero_false_positives() {
    let corpus = random_u64_100k();
    verify_exact_u64_corpus(&corpus.keys, &corpus.absent_queries);

    let map_entries: Vec<(u64, u32)> = corpus
        .keys
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, u32::try_from(i).expect("100k fits u32")))
        .collect();
    let map = FrozenMphfMap::try_from_unique_entries(map_entries).expect("build 100k map");
    let bpk = map.index_bits_per_key();
    assert!(
        bpk <= 3.8,
        "100k MPHF index bits/key {bpk:.4} exceeded normative <= 3.8 b/k bound (bytes={}, buckets={}, overflow={}, remap={})",
        map.index_retained_bytes(),
        map.index().num_buckets(),
        map.index().overflow_count(),
        map.index().remap_len(),
    );
}

#[test]
fn non_clone_duplicate_key_rejection_recovers_input_with_zero_drops() {
    let tracker = DropTracker::default();
    let keys = vec![
        tracker.track(10_u64),
        tracker.track(20_u64),
        tracker.track(30_u64),
        tracker.track(20_u64),
        tracker.track(10_u64),
    ];
    tracker.assert_counts(5, 0);

    let err = FrozenMphfSet::try_from_unique(keys).expect_err("duplicate key must fail");
    assert_eq!(
        err.error,
        MphfError::DuplicateKey {
            first: 1,
            second: 3
        }
    );
    tracker.assert_counts(5, 0);
    let recovered = err.into_input();
    let values: Vec<u64> = recovered.iter().map(|item| *item.value()).collect();
    assert_eq!(values, [10, 20, 30, 20, 10]);
    drop(recovered);
    tracker.assert_all_dropped(5);

    // Same guarantee for FrozenMphfMap with non-Clone keys and non-Clone values.
    let key_tracker = DropTracker::default();
    let val_tracker = DropTracker::default();
    let entries = vec![
        (key_tracker.track("a"), val_tracker.track(1_u32)),
        (key_tracker.track("b"), val_tracker.track(2_u32)),
        (key_tracker.track("a"), val_tracker.track(3_u32)),
    ];
    let map_err =
        FrozenMphfMap::try_from_unique_entries(entries).expect_err("duplicate map key must fail");
    assert_eq!(
        map_err.error,
        MphfError::DuplicateKey {
            first: 0,
            second: 2
        }
    );
    key_tracker.assert_counts(3, 0);
    val_tracker.assert_counts(3, 0);
    let recovered_entries = map_err.into_input();
    let pairs: Vec<(&str, u32)> = recovered_entries
        .iter()
        .map(|(k, v)| (*k.value(), *v.value()))
        .collect();
    assert_eq!(pairs, [("a", 1), ("b", 2), ("a", 3)]);
    drop(recovered_entries);
    key_tracker.assert_all_dropped(3);
    val_tracker.assert_all_dropped(3);
}

#[test]
fn non_clone_retry_exhaustion_recovers_input_with_zero_drops() {
    let tracker = DropTracker::default();
    // Distinct keys with identical Hash output cannot be separated by any seed.
    let keys = vec![
        tracker.track(ConstantHashKey(1)),
        tracker.track(ConstantHashKey(2)),
        tracker.track(ConstantHashKey(3)),
    ];
    let policy = MphfPolicy::default().with_max_retries(2).with_max_pilot(16);
    let err = FrozenMphfSet::try_from_unique_with_policy(keys, policy)
        .expect_err("constant-hash distinct keys must exhaust retries");
    assert_eq!(err.error, MphfError::RetryExhausted { attempts: 3 });
    tracker.assert_counts(3, 0);
    let recovered = err.into_input();
    let ids: Vec<u64> = recovered.iter().map(|item| item.value().0).collect();
    assert_eq!(ids, [1, 2, 3]);
    drop(recovered);
    tracker.assert_all_dropped(3);

    // Map retry exhaustion preserves both non-Clone keys and non-Clone values.
    let kt = DropTracker::default();
    let vt = DropTracker::default();
    let entries = vec![
        (kt.track(ConstantHashKey(10)), vt.track(100_u32)),
        (kt.track(ConstantHashKey(20)), vt.track(200_u32)),
    ];
    let map_err = FrozenMphfMap::try_from_unique_entries_with_policy(entries, policy)
        .expect_err("constant-hash map entries must exhaust retries");
    assert_eq!(map_err.error, MphfError::RetryExhausted { attempts: 3 });
    kt.assert_counts(2, 0);
    vt.assert_counts(2, 0);
    let recovered_entries = map_err.into_input();
    let pairs: Vec<(u64, u32)> = recovered_entries
        .iter()
        .map(|(k, v)| (k.value().0, *v.value()))
        .collect();
    assert_eq!(pairs, [(10, 100), (20, 200)]);
    drop(recovered_entries);
    kt.assert_all_dropped(2);
    vt.assert_all_dropped(2);
}

#[test]
fn borrowed_str_and_bytes_lookups_dyn_traits_and_batch_preflight() {
    let entries = vec![
        ("alpha".to_string(), 10_u32),
        ("beta".to_string(), 20),
        ("gamma".to_string(), 30),
        (String::new(), 40),
    ];
    let map = FrozenMphfMap::try_from_unique_entries(entries).expect("build string map");
    let set = map.keys_set();

    // Dyn-compatible trait objects over unsized `str`.
    let dyn_contains: &dyn SetContains<str> = &set;
    let dyn_set_get: &dyn SetGet<str, Item = String> = &set;
    let dyn_batch_set: &dyn BatchContains<str> = &set;
    let dyn_val: &dyn ValueRef<str, Value = u32> = &map;
    let dyn_lookup: &dyn LookupRef<str, Key = String, Value = u32> = &map;
    let dyn_batch_map: &dyn BatchValueRef<str, Value = u32> = &map;

    assert!(dyn_contains.contains("alpha"));
    assert!(dyn_contains.contains(""));
    assert!(!dyn_contains.contains("delta"));
    assert_eq!(dyn_set_get.get("beta").map(String::as_str), Some("beta"));
    assert_eq!(dyn_val.get_ref("gamma"), Some(&30));
    assert_eq!(
        dyn_lookup
            .get_key_value("alpha")
            .map(|(k, v)| (k.as_str(), *v)),
        Some(("alpha", 10))
    );

    let queries = ["alpha", "missing", "", "gamma"];
    let mut bool_out = [false; 4];
    dyn_batch_set.contains_ref_batch(&queries, &mut bool_out);
    assert_eq!(bool_out, [true, false, true, true]);
    assert_eq!(dyn_batch_set.count_ref_present(&queries), 3);

    let mut val_out = [None; 4];
    dyn_batch_map.get_ref_batch(&queries, &mut val_out);
    assert_eq!(val_out, [Some(&10), None, Some(&40), Some(&30)]);

    // Pre-write length mismatch panics without modifying sentinels (non-empty and empty).
    let mut sentinel_bool = [true; 2];
    let res = catch_unwind(AssertUnwindSafe(|| {
        set.contains_ref_batch(&["alpha", "beta", "gamma"], &mut sentinel_bool);
    }));
    assert!(res.is_err());
    assert_eq!(sentinel_bool, [true, true]);

    let empty_set: FrozenMphfSet<String> = FrozenMphfSet::new();
    let mut sentinel_empty_bool = [true; 1];
    let res = catch_unwind(AssertUnwindSafe(|| {
        empty_set.contains_ref_batch(&["a", "b"], &mut sentinel_empty_bool);
    }));
    assert!(res.is_err());
    assert_eq!(sentinel_empty_bool, [true]);

    let empty_map: FrozenMphfMap<String, u32> = FrozenMphfMap::new();
    let sentinel_val = 999_u32;
    let mut sentinel_out = [Some(&sentinel_val); 1];
    let res = catch_unwind(AssertUnwindSafe(|| {
        empty_map.get_ref_batch(&["a", "b"], &mut sentinel_out);
    }));
    assert!(res.is_err());
    assert_eq!(sentinel_out, [Some(&sentinel_val)]);

    // Also verify Len, Elements, and Entries traits.
    assert_eq!(Len::len(&set), 4);
    assert_eq!(Len::len(&map), 4);
    assert_eq!(Elements::elements(&set).count(), 4);
    assert_eq!(Entries::entries(&map).count(), 4);

    // Borrowed `&[u8]` queries over `Vec<u8>` keys.
    let bin_set = FrozenMphfSet::try_from_unique(vec![
        Vec::<u8>::new(),
        vec![0x00, 0xff],
        vec![0x01, 0x02, 0x03],
    ])
    .expect("build binary set");
    assert!(bin_set.contains(&[][..]));
    assert!(bin_set.contains(&[0x00, 0xff][..]));
    assert!(!bin_set.contains(&[0x00, 0xfe][..]));
}

#[test]
fn gat_map_values_try_freeze_and_logical_equality_across_seeds() {
    fn assert_gat_projection<E: FrozenMapEngine>()
    where
        E::Profile: MapProfile<E::Key>,
        <E::Profile as MapProfile<E::Key>>::Frozen<u64>: 'static,
    {
        let _ = core::any::TypeId::of::<<E::Profile as MapProfile<E::Key>>::Frozen<u64>>();
    }
    assert_gat_projection::<FrozenMphfMap<String, u32>>();

    let policy_a = MphfPolicy::default().with_seed(1);
    let policy_b = MphfPolicy::default().with_seed(0x9876_5432_10ab_cdef);

    let set_a: FrozenMphfSet<u64> = vec![10, 20, 30, 40]
        .try_freeze_with(policy_a)
        .expect("freeze set a");
    let set_b: FrozenMphfSet<u64> = vec![40, 30, 20, 10]
        .try_freeze_with(policy_b)
        .expect("freeze set b");
    assert_eq!(set_a, set_b);

    let map_a = FrozenMphfMap::try_from_unique_entries_with_policy(
        vec![(10_u64, 1_u32), (20, 2), (30, 3)],
        policy_a,
    )
    .expect("freeze map a");
    let map_b = FrozenMphfMap::try_from_unique_entries_with_policy(
        vec![(30_u64, 3_u32), (10, 1), (20, 2)],
        policy_b,
    )
    .expect("freeze map b");
    assert_eq!(map_a, map_b);

    let doubled = map_a.map_values(|k, v| *k + u64::from(*v));
    assert!(doubled.keys_set().shares_keys_with(&map_a.keys_set()));
    assert_eq!(doubled.get(&10), Some(&11));
    assert_eq!(doubled.get(&20), Some(&22));
    assert_eq!(doubled.get(&30), Some(&33));
}

#[test]
fn snapshot_value_and_cross_crate_bimap_contracts() {
    type MphfBimap = BimapEngine<MphfBimapSide<String>, MphfBimapSide<u64>>;
    type OrderedMphf = BimapEngine<OrderedBimapSide<u64>, MphfBimapSide<String>>;
    type MphfHashed = BimapEngine<MphfBimapSide<String>, HashedBimapSide<u64>>;

    fn assert_snapshot<T: SnapshotValue>() {}
    fn assert_snapshot_side<T: SnapshotBimapSide>() {}

    assert_snapshot::<MphfIndex>();
    assert_snapshot::<FrozenMphfSet<String>>();
    assert_snapshot::<FrozenMphfMap<String, u64>>();
    assert_snapshot::<MphfBimapSide<String>>();
    assert_snapshot_side::<MphfBimapSide<String>>();
    assert_snapshot::<MphfBimap>();
    assert_snapshot::<OrderedMphf>();

    let bm1 = MphfBimap::try_from_pairs(vec![
        ("alpha".to_string(), 1_u64),
        ("beta".to_string(), 2),
        ("gamma".to_string(), 3),
    ])
    .expect("build Mphf x Mphf bimap");
    let bm2 = MphfBimap::try_from_pairs(vec![
        ("gamma".to_string(), 3_u64),
        ("alpha".to_string(), 1),
        ("beta".to_string(), 2),
    ])
    .expect("build reordered Mphf x Mphf bimap");

    assert_eq!(bm1.len(), 3);
    assert_eq!(bm1, bm2);
    assert!(bm1.contains_left("alpha"));
    assert!(!bm1.contains_left("missing"));
    assert_eq!(bm1.get_by_left("beta"), Some(&2));
    assert_eq!(bm1.get_by_right(&3).map(String::as_str), Some("gamma"));
    assert!(bm1.left_set().contains("gamma"));
    assert!(!bm1.left_set().contains("missing"));
    assert!(bm1.right_set().contains(&1));

    let inv = bm1.clone().inverse();
    assert_eq!(inv.get_by_left(&2).map(String::as_str), Some("beta"));
    assert_eq!(inv.get_by_right("alpha"), Some(&1));

    let om = OrderedMphf::try_from_pairs(vec![
        (10_u64, "ten".to_string()),
        (5, "five".to_string()),
        (20, "twenty".to_string()),
    ])
    .expect("build Ordered x Mphf bimap");
    assert_eq!(om.get_by_left(&10).map(String::as_str), Some("ten"));
    assert_eq!(om.get_by_right("five"), Some(&5));
    let sorted: Vec<(u64, &str)> = om
        .sorted_pair_views()
        .map(|(l, r)| (*l, r.as_str()))
        .collect();
    assert_eq!(sorted, [(5, "five"), (10, "ten"), (20, "twenty")]);

    let mh = MphfHashed::try_from_pairs(vec![("x".to_string(), 100_u64), ("y".to_string(), 200)])
        .expect("build Mphf x Hashed bimap");
    assert_eq!(mh.get_by_left("x"), Some(&100));
    assert_eq!(mh.get_by_right(&200).map(String::as_str), Some("y"));
}

#[test]
fn bimap_union_and_non_clone_conflict_recovery() {
    type TaggedBimap = BimapEngine<MphfBimapSide<TaggedKey>, MphfBimapSide<u64>>;
    type TrackedBimap = BimapEngine<
        MphfBimapSide<frost_test_support::trackers::DropTracked<u64>>,
        MphfBimapSide<frost_test_support::trackers::DropTracked<u64>>,
    >;

    let left_bm = TaggedBimap::try_from_pairs(vec![
        (
            TaggedKey {
                id: 1,
                tag: "left-1",
            },
            10,
        ),
        (
            TaggedKey {
                id: 2,
                tag: "left-2",
            },
            20,
        ),
    ])
    .expect("build left tagged bimap");
    let right_bm = TaggedBimap::try_from_pairs(vec![
        (
            TaggedKey {
                id: 2,
                tag: "right-2",
            },
            20,
        ),
        (
            TaggedKey {
                id: 3,
                tag: "right-3",
            },
            30,
        ),
    ])
    .expect("build right tagged bimap");
    let merged = left_bm
        .try_union_owned(right_bm)
        .expect("compatible union succeeds");
    assert_eq!(merged.len(), 3);
    assert_eq!(merged.get_by_right(&20).map(|k| k.tag), Some("left-2"));
    assert_eq!(merged.get_by_right(&30).map(|k| k.tag), Some("right-3"));

    // Conflicting union returns both non-Clone inputs intact with 0 drops.
    let lt = DropTracker::default();
    let rt = DropTracker::default();
    let a = TrackedBimap::try_from_pairs(vec![(lt.track(1), rt.track(10))]).unwrap();
    let b = TrackedBimap::try_from_pairs(vec![(lt.track(1), rt.track(99))]).unwrap();
    let union_err = a.try_union_owned(b).expect_err("crossed union must fail");
    assert_eq!(
        union_err.error,
        BimapError::LeftConflict {
            first: 0,
            second: 1
        }
    );
    lt.assert_counts(2, 0);
    rt.assert_counts(2, 0);
    drop(union_err);
    lt.assert_all_dropped(2);
    rt.assert_all_dropped(2);

    // Duplicate construction on bimap returns non-Clone pairs intact with 0 drops.
    let lt2 = DropTracker::default();
    let rt2 = DropTracker::default();
    let dup_err = TrackedBimap::try_from_pairs(vec![
        (lt2.track(1), rt2.track(10)),
        (lt2.track(1), rt2.track(10)),
    ])
    .expect_err("duplicate pair must fail");
    assert_eq!(
        dup_err.error,
        BimapError::BothConflict {
            left: (0, 1),
            right: (0, 1)
        }
    );
    lt2.assert_counts(2, 0);
    rt2.assert_counts(2, 0);
    drop(dup_err);
    lt2.assert_all_dropped(2);
    rt2.assert_all_dropped(2);
}

#[test]
fn empty_bimap_and_profile_marker_defaults() {
    type MphfBimap = BimapEngine<MphfBimapSide<u64>, MphfBimapSide<u64>>;
    fn default_of<T: Default>() -> T {
        T::default()
    }

    assert_eq!(Mphf, default_of::<Mphf>());
    let empty = MphfBimap::try_from_pairs(Vec::new()).expect("empty bimap builds");
    assert!(empty.is_empty());
    assert_eq!(empty.get_by_left(&1), None);
    assert_eq!(empty.get_by_right(&1), None);
    assert!(!empty.left_set().contains(&1));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_mphf_matches_hash_map_and_set(
        raw_keys in prop::collection::vec(any::<u64>(), 0..256),
        probes in prop::collection::vec(any::<u64>(), 0..64),
    ) {
        let mut seen = HashSet::new();
        let unique: Vec<u64> = raw_keys.into_iter().filter(|k| seen.insert(*k)).collect();
        let entries: Vec<(u64, u64)> = unique.iter().map(|&k| (k, k.wrapping_mul(17) ^ 0x55)).collect();
        let oracle: HashMap<u64, u64> = entries.iter().copied().collect();

        let map = FrozenMphfMap::try_from_unique_entries(entries).expect("unique proptest keys build");
        let set = map.keys_set();

        prop_assert_eq!(map.len(), oracle.len());
        prop_assert_eq!(set.len(), oracle.len());
        for (&k, &v) in &oracle {
            prop_assert!(set.contains(&k));
            prop_assert_eq!(map.get(&k), Some(&v));
        }
        for q in probes {
            prop_assert_eq!(set.contains(&q), oracle.contains_key(&q));
            prop_assert_eq!(map.get(&q), oracle.get(&q));
        }
    }
}
