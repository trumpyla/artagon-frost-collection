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
    BatchContains, BatchValueRef, Elements, Entries, Len, LookupRef, SetContains, SetGet,
    StaticFunction, ValueRef,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};
use frost_mphf::{
    FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc, Mphf, MphfBimapSide, MphfError, MphfIndex,
    MphfPolicy,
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

#[test]
#[allow(clippy::too_many_lines)]
fn pipelined_batch_tails_mismatch_canaries_and_overflow_pilots() {
    // 1. Empty (N=0), singleton (N=1), p1=0 (N=3), and skewed (N=37) batch parity across tails 0..=11.
    for n in [0_usize, 1, 3, 37] {
        let keys: Vec<u64> = (0..n as u64).map(|i| i.wrapping_mul(131) + 7).collect();
        let entries: Vec<(u64, u64)> = keys.iter().map(|&k| (k, k ^ 0x5a5a)).collect();
        let oracle: HashMap<u64, u64> = entries.iter().copied().collect();

        let set = FrozenMphfSet::try_from_unique(keys.clone()).expect("set");
        let map = FrozenMphfMap::try_from_unique_entries(entries.clone()).expect("map");
        let sf = FrozenStaticFunc::try_from_entries(entries).expect("sf");

        let mut pool = Vec::new();
        for i in 0..12_usize {
            if !keys.is_empty() && i % 2 == 0 {
                pool.push(keys[i % keys.len()]);
            } else {
                pool.push(900_000 + (i as u64) * 17);
            }
        }

        for batch_len in 0..=11 {
            let qs = &pool[..batch_len];
            let q_refs: Vec<&u64> = qs.iter().collect();

            let mut out_set_val = vec![true; batch_len];
            let mut out_set_ref = vec![true; batch_len];
            set.contains_batch(qs, &mut out_set_val);
            set.contains_ref_batch(&q_refs, &mut out_set_ref);
            assert_eq!(out_set_val, out_set_ref);

            let canary = 0xdead_beef_u64;
            let mut out_map_val: Vec<Option<&u64>> = vec![Some(&canary); batch_len];
            let mut out_map_ref: Vec<Option<&u64>> = vec![Some(&canary); batch_len];
            map.get_batch(qs, &mut out_map_val);
            map.get_ref_batch(&q_refs, &mut out_map_ref);
            assert_eq!(out_map_val, out_map_ref);

            for (idx, q) in qs.iter().enumerate() {
                let want = oracle.get(q);
                assert_eq!(out_set_val[idx], want.is_some());
                assert_eq!(out_map_val[idx].copied(), want.copied());
            }

            if n > 0 {
                let member_qs: Vec<u64> = (0..batch_len).map(|i| keys[i % keys.len()]).collect();
                let member_refs: Vec<&u64> = member_qs.iter().collect();
                let mut out_sf: Vec<&u64> = vec![&canary; batch_len];
                sf.eval_unchecked_member_ref_batch(&member_refs, &mut out_sf);
                for (idx, q) in member_qs.iter().enumerate() {
                    assert_eq!(*out_sf[idx], oracle[q]);
                }
            } else if batch_len == 0 {
                let mut empty_out: [&u64; 0] = [];
                sf.eval_unchecked_member_ref_batch(&[], &mut empty_out);
            } else {
                let mut canary_sf: Vec<&u64> = vec![&canary; batch_len];
                let panicked = catch_unwind(AssertUnwindSafe(|| {
                    sf.eval_unchecked_member_ref_batch(&q_refs, &mut canary_sf);
                }));
                assert!(panicked.is_err());
                assert!(
                    canary_sf
                        .iter()
                        .all(|&p| std::ptr::eq(p, &raw const canary))
                );
            }
        }

        // Pre-write length mismatch canary checks across all 5 batch entry points.
        let qs3 = [1_u64, 2, 3];
        let qrefs3 = [&qs3[0], &qs3[1], &qs3[2]];
        let canary_val = 0xcafe_babe_u64;

        let mut bool_canary = [true, true];
        assert!(
            catch_unwind(AssertUnwindSafe(
                || set.contains_batch(&qs3, &mut bool_canary)
            ))
            .is_err()
        );
        assert_eq!(bool_canary, [true, true]);

        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                set.contains_ref_batch(&qrefs3, &mut bool_canary);
            }))
            .is_err()
        );
        assert_eq!(bool_canary, [true, true]);

        let mut opt_canary: [Option<&u64>; 2] = [Some(&canary_val), Some(&canary_val)];
        assert!(catch_unwind(AssertUnwindSafe(|| map.get_batch(&qs3, &mut opt_canary))).is_err());
        assert!(opt_canary.iter().all(|o| o == &Some(&canary_val)));

        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                map.get_ref_batch(&qrefs3, &mut opt_canary);
            }))
            .is_err()
        );
        assert!(opt_canary.iter().all(|o| o == &Some(&canary_val)));

        let mut sf_canary: [&u64; 2] = [&canary_val, &canary_val];
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                sf.eval_unchecked_member_ref_batch(&qrefs3, &mut sf_canary);
            }))
            .is_err()
        );
        assert!(
            sf_canary
                .iter()
                .all(|&p| std::ptr::eq(p, &raw const canary_val))
        );
    }

    // 2. Deterministic overflow-pilot exercise across all 4 pipelined lanes and remainder tail.
    let ovf_keys = random_u64_keys(4_096, 0, 0x5150_4f56_4634).keys;
    let mut ovf_entries: Option<(Vec<(u64, u64)>, MphfPolicy)> = None;
    for seed in 0_u64..64 {
        let policy = MphfPolicy::default().with_seed(0x7700_0000 + seed);
        let idx = MphfIndex::try_build(&ovf_keys, |k| k, policy).expect("build 4k");
        if idx.overflow_count() > 0 {
            let entries = ovf_keys.iter().map(|&k| (k, k.wrapping_mul(3))).collect();
            ovf_entries = Some((entries, policy));
            break;
        }
    }
    let (entries, policy) = ovf_entries.expect("at least one 4k seed produces an overflow pilot");
    let map =
        FrozenMphfMap::try_from_unique_entries_with_policy(entries.clone(), policy).expect("map");
    let set = map.keys_set();
    let sf = FrozenStaticFunc::try_from_entries_with_policy(entries, policy).expect("sf");
    assert!(map.index().overflow_count() > 0);

    for &k in &ovf_keys {
        let q5 = [k, k, k, k, k];
        let q5_refs = [&k, &k, &k, &k, &k];
        let mut b_out = [false; 5];
        set.contains_batch(&q5, &mut b_out);
        assert_eq!(b_out, [true; 5]);

        let mut m_out: [Option<&u64>; 5] = [None; 5];
        map.get_batch(&q5, &mut m_out);
        let expected = k.wrapping_mul(3);
        assert!(m_out.iter().all(|o| o.copied() == Some(expected)));

        let dummy = 0_u64;
        let mut sf_out: [&u64; 5] = [&dummy; 5];
        <FrozenStaticFunc<u64, u64> as StaticFunction<u64>>::eval_unchecked_member_ref_batch(
            &sf,
            &q5_refs,
            &mut sf_out,
        );
        assert!(sf_out.iter().all(|&&v| v == expected));
    }
}

#[test]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_lines
)]
fn hasher_word_fast_paths_match_byte_stream_across_all_widths_and_borrow() {
    struct ByteStreamRaw<'a>(&'a [u8]);
    impl Hash for ByteStreamRaw<'_> {
        fn hash<H: Hasher>(&self, state: &mut H) {
            for b in self.0 {
                state.write(core::slice::from_ref(b));
            }
        }
    }

    fn assert_word_matches_bytes<K: Eq + Hash>(keys: Vec<K>, to_bytes: impl Fn(&K) -> Vec<u8>) {
        for seed in [0_u64, 0x4652_4f53_544d_5048, 0x9e37_79b9_7f4a_7c15] {
            let policy = MphfPolicy::default().with_seed(seed);
            let idx = MphfIndex::try_build(&keys, |k| k, policy).expect("build index");
            for k in &keys {
                let raw = to_bytes(k);
                assert_eq!(
                    idx.lookup(k),
                    idx.lookup(&ByteStreamRaw(&raw)),
                    "Hasher write_* diverged from byte-by-byte stream under seed {seed:#x}"
                );
            }
        }
    }

    // All aligned primitive integer widths (u8..=u128, i8..=i128, usize, isize).
    assert_word_matches_bytes((0_u8..=127).collect(), |v| vec![*v]);
    assert_word_matches_bytes((-64_i8..64).collect(), |v| v.to_ne_bytes().to_vec());
    assert_word_matches_bytes((0_u16..256).map(|i| i * 251).collect(), |v| {
        v.to_ne_bytes().to_vec()
    });
    assert_word_matches_bytes((-128_i16..128).map(|i| i * 199).collect(), |v| {
        v.to_ne_bytes().to_vec()
    });
    assert_word_matches_bytes(
        (0_u32..256).map(|i| i.wrapping_mul(0x9e37_79b9)).collect(),
        |v| v.to_ne_bytes().to_vec(),
    );
    assert_word_matches_bytes(
        (-128_i32..128)
            .map(|i| i.wrapping_mul(0x1357_9bdf))
            .collect(),
        |v| v.to_ne_bytes().to_vec(),
    );
    assert_word_matches_bytes(random_u64_keys(512, 0, 0x1122_3344).keys, |v| {
        v.to_ne_bytes().to_vec()
    });
    assert_word_matches_bytes(
        random_u64_keys(512, 0, 0x5566_7788)
            .keys
            .into_iter()
            .map(|x| x as i64)
            .collect(),
        |v| v.to_ne_bytes().to_vec(),
    );
    assert_word_matches_bytes(
        (0_u128..256)
            .map(|i| (i << 71) ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15))
            .collect(),
        |v| v.to_ne_bytes().to_vec(),
    );
    assert_word_matches_bytes(
        (-128_i128..128)
            .map(|i| (i << 69) ^ i.wrapping_mul(0x517c_c1b7_2722_0a95))
            .collect(),
        |v| v.to_ne_bytes().to_vec(),
    );
    assert_word_matches_bytes((0_usize..256).map(|i| i * 997).collect(), |v| {
        v.to_ne_bytes().to_vec()
    });
    assert_word_matches_bytes((-128_isize..128).map(|i| i * 991).collect(), |v| {
        v.to_ne_bytes().to_vec()
    });

    // Unaligned (`buf_len != 0`) prefixes followed by u64, i64, u128, i128 writes.
    let mixed_tuples: Vec<(u8, u64, i16, i64, u32, u128, u8, i128)> = (0..256_u64)
        .map(|i| {
            (
                i as u8,
                i.wrapping_mul(0xbf58_476d_1ce4_e5b9),
                -(i as i16),
                -(i as i64 * 1_000_003),
                (i as u32).rotate_left(7),
                (u128::from(i) << 80) | u128::from(i ^ 0xdead_beef),
                (i as u8) ^ 0x5a,
                -(i128::from(i) << 73),
            )
        })
        .collect();
    assert_word_matches_bytes(mixed_tuples, |(a, b, c, d, e, f, g, h)| {
        let mut out = Vec::new();
        out.extend_from_slice(&a.to_ne_bytes());
        out.extend_from_slice(&b.to_ne_bytes());
        out.extend_from_slice(&c.to_ne_bytes());
        out.extend_from_slice(&d.to_ne_bytes());
        out.extend_from_slice(&e.to_ne_bytes());
        out.extend_from_slice(&f.to_ne_bytes());
        out.extend_from_slice(&g.to_ne_bytes());
        out.extend_from_slice(&h.to_ne_bytes());
        out
    });

    // Golden slot parity on canonical seed for u64 corpus + String/&str Borrow equivalence.
    let golden_idx =
        MphfIndex::try_build(&[0_u64, 1, 42, u64::MAX], |k| k, MphfPolicy::default()).unwrap();
    for k in [0_u64, 1, 42, u64::MAX] {
        assert_eq!(
            golden_idx.lookup(&k),
            golden_idx.lookup(&ByteStreamRaw(&k.to_ne_bytes()))
        );
    }

    let strings: Vec<String> = (0..128)
        .map(|i| format!("str-borrow-key-{i:04}-len-{}", "x".repeat(i % 19)))
        .collect();
    let str_set = FrozenMphfSet::try_from_unique(strings.clone()).unwrap();
    for s in &strings {
        assert!(str_set.contains(s.as_str()));
        assert_eq!(str_set.slot_of(s), str_set.slot_of(s.as_str()));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn reusable_scratch_zero_rehash_and_inplace_permutation_recovery() {
    use std::cell::Cell;
    use std::rc::Rc;

    struct CountedKey {
        id: u64,
        hashes: Rc<Cell<usize>>,
    }

    impl PartialEq for CountedKey {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }
    impl Eq for CountedKey {}
    impl Hash for CountedKey {
        fn hash<H: Hasher>(&self, state: &mut H) {
            self.hashes.set(self.hashes.get() + 1);
            self.id.hash(state);
        }
    }

    // 1. Single-attempt builds across Set, Map, and StaticFunc must hash each
    // key ONCE (zero post-placement re-hashes) across singleton and multi-cycle sizes.
    for n in [1_usize, 2, 3, 4, 5, 17, 63, 64, 65, 256] {
        let counter = Rc::new(Cell::new(0));
        let keys: Vec<CountedKey> = (0..n)
            .map(|i| CountedKey {
                id: (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x55aa,
                hashes: Rc::clone(&counter),
            })
            .collect();
        let set = FrozenMphfSet::try_from_unique(keys).expect("set build");
        if n == 1 {
            assert_eq!(counter.get(), 0, "singleton build needs 0 hash calls");
        } else {
            assert_eq!(
                counter.get(),
                n,
                "single-attempt FrozenMphfSet build at n={n} must hash each key once"
            );
        }
        assert_eq!(set.len(), n);

        let map_counter = Rc::new(Cell::new(0));
        let tracker = DropTracker::default();
        let entries: Vec<(CountedKey, _)> = (0..n)
            .map(|i| {
                let id = (i as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9) ^ 0x1234;
                (
                    CountedKey {
                        id,
                        hashes: Rc::clone(&map_counter),
                    },
                    tracker.track(id ^ 0xdead_beef),
                )
            })
            .collect();
        let map = FrozenMphfMap::try_from_unique_entries(entries).expect("map build");
        if n >= 2 {
            assert_eq!(map_counter.get(), n);
        }
        tracker.assert_counts(n, 0);
        for i in 0..n {
            let id = (i as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9) ^ 0x1234;
            let probe = CountedKey {
                id,
                hashes: Rc::new(Cell::new(0)),
            };
            assert_eq!(
                map.get(&probe).map(|tracked| *tracked.value()),
                Some(id ^ 0xdead_beef)
            );
        }
        drop(map);
        tracker.assert_all_dropped(n);

        let sf_counter = Rc::new(Cell::new(0));
        let sf_tracker = DropTracker::default();
        let sf_entries: Vec<(CountedKey, _)> = (0..n)
            .map(|i| {
                let id = (i as u64).wrapping_mul(0x94d0_49bb_1331_11eb) ^ 0x7777;
                (
                    CountedKey {
                        id,
                        hashes: Rc::clone(&sf_counter),
                    },
                    sf_tracker.track(id.wrapping_add(99)),
                )
            })
            .collect();
        let sf = FrozenStaticFunc::try_from_entries(sf_entries).expect("sf build");
        if n >= 2 {
            assert_eq!(sf_counter.get(), n);
        }
        sf_tracker.assert_counts(n, 0);
        for i in 0..n {
            let id = (i as u64).wrapping_mul(0x94d0_49bb_1331_11eb) ^ 0x7777;
            let probe = CountedKey {
                id,
                hashes: Rc::new(Cell::new(0)),
            };
            assert_eq!(
                *sf.eval_unchecked_member(&probe).value(),
                id.wrapping_add(99)
            );
        }
        drop(sf);
        sf_tracker.assert_all_dropped(n);
    }

    // 2. Multi-retry build hashes keys `attempts * n` times (zero extra rehash pass)
    // and rejected !Clone inputs return in their exact original order with 0 drops.
    let raw_keys = random_u64_keys(512, 0, 0x6a06_a06a).keys;
    let mut chosen = None;
    'search: for max_pilot in [24_u32, 32, 48, 64, 96, 128, 192, 256, 384, 512] {
        for seed in 0_u64..16 {
            let p0 = MphfPolicy::default()
                .with_seed(0x9900 + seed)
                .with_max_pilot(max_pilot)
                .with_max_retries(0);
            if MphfIndex::try_build(&raw_keys, |k| k, p0).is_err() {
                let pr = MphfPolicy::default()
                    .with_seed(0x9900 + seed)
                    .with_max_pilot(max_pilot)
                    .with_max_retries(32);
                if MphfIndex::try_build(&raw_keys, |k| k, pr).is_ok() {
                    chosen = Some((p0, pr));
                    break 'search;
                }
            }
        }
    }
    let (first_only, tight_policy) = chosen.expect("multi-retry (seed, max_pilot) exists");
    let rej_tracker = DropTracker::default();
    let rej_entries: Vec<(u64, _)> = raw_keys
        .iter()
        .enumerate()
        .map(|(idx, &k)| (k, rej_tracker.track(idx)))
        .collect();
    let orig_ptr = rej_entries.as_ptr();
    let failed = FrozenMphfMap::try_from_unique_entries_with_policy(rej_entries, first_only)
        .expect_err("attempt 0 fails under first_only policy");
    rej_tracker.assert_counts(512, 0);
    let recovered = failed.into_input();
    assert_eq!(recovered.as_ptr(), orig_ptr);
    for (idx, &(k, ref v)) in recovered.iter().enumerate() {
        assert_eq!(k, raw_keys[idx]);
        assert_eq!(*v.value(), idx);
    }
    let retried = FrozenMphfMap::try_from_unique_entries_with_policy(recovered, tight_policy)
        .expect("succeeds across reusable PlacementScratch retries");
    for (idx, &k) in raw_keys.iter().enumerate() {
        assert_eq!(retried.get(&k).map(|v| *v.value()), Some(idx));
    }
    drop(retried);
    rej_tracker.assert_all_dropped(512);
}
