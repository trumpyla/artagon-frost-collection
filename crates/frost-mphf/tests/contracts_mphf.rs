//! Parameterized P0 contract conformance suite for `frost-mphf`
//! (`MphfIndex`, `FrozenMphfSet`, `FrozenMphfMap`, `MphfBimapSide`,
//! `FrozenStaticFunc`, and `MphfPolicy`/`MphfError`).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::bimap::{BimapEngine, BimapError};
use frost_core::read::{
    BatchContains, BatchValueRef, Elements, Entries, Len, LookupRef, SetContains, SetGet,
    StaticFunction, ValueRef,
};
use frost_mphf::{
    FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc, MphfBimapSide, MphfError, MphfIndex, MphfPolicy,
};
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope};
use frost_test_support::trackers::DropTracked;
use frost_test_support::{
    assert_bimap_pair_conformance, assert_frost_batch, assert_frost_iter, assert_frost_queries,
    assert_frost_read, assert_frost_rejected, assert_frost_value, assert_static_fn,
};

/// Key whose `Hash` streams multi-chunk slices crossing 8-byte block boundaries
/// to exercise partial-buffer and full-block SipHash-1-3-128 absorption.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ChunkedKey {
    head: [u8; 3],
    mid: Vec<u8>,
    tail: [u8; 5],
}

impl ChunkedKey {
    fn from_id(id: usize) -> Self {
        let b = u8::try_from(id % 251).expect("mod 251");
        let b2 = u8::try_from((id / 251) % 251).expect("mod 251");
        Self {
            head: [b, b2, b ^ 0x5a],
            mid: format!("chunk-payload-{id:04}-boundary").into_bytes(),
            tail: [0x11, b, 0x22, b2, 0x33],
        }
    }
}

impl Hash for ChunkedKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write(&self.head);
        state.write(&self.mid[..5]);
        state.write(&self.mid[5..]);
        state.write(&self.tail);
    }
}

#[test]
fn mphf_index_bijection_and_policy_contracts() {
    let scope = ContractScope::new("MphfIndex", "default");
    let empty_default = MphfIndex::default();
    assert_eq!(empty_default, MphfIndex::empty());
    assert!(empty_default.is_empty());
    assert_eq!(empty_default.len(), 0);
    assert_eq!(empty_default.num_buckets(), 0);
    assert_eq!(empty_default.overflow_count(), 0);
    assert_eq!(empty_default.remap_len(), 0);
    assert_eq!(empty_default.index_bits_per_key(), 0.0);
    assert_eq!(empty_default.lookup(&0_u64), None);

    // Exercise streaming SipHash-1-3-128 across 8-byte boundaries.
    let chunked_keys: Vec<ChunkedKey> = (0..32).map(ChunkedKey::from_id).collect();
    let chunked_idx =
        MphfIndex::try_build(&chunked_keys, |k| k, MphfPolicy::default()).expect("chunked build");
    let mut seen_slots = BTreeSet::new();
    for k in &chunked_keys {
        let slot = chunked_idx.lookup(k).expect("non-empty lookup");
        assert!(slot < chunked_keys.len());
        assert!(seen_slots.insert(slot), "MphfIndex must be bijective");
    }
    assert_eq!(seen_slots.len(), chunked_keys.len());
    assert!(chunked_idx.num_buckets() > 0);
    assert!(chunked_idx.index_bits_per_key() > 0.0);
    assert_eq!(chunked_idx.seed(), MphfPolicy::default().seed());
    assert_eq!(chunked_idx.clone(), chunked_idx);
    assert_ne!(format!("{chunked_idx:?}"), "");

    // General query relation: bijection on members and in-bounds slot on non-members across 0/1/2/3/17.
    let fixtures: Vec<(&str, Vec<u64>)> = BOUNDARY_SIZES
        .iter()
        .map(|&n| {
            let label = match n {
                0 => "n0",
                1 => "n1",
                2 => "n2",
                3 => "n3",
                _ => "n17",
            };
            (label, (0..n as u64).map(|x| x * 7 + 1).collect())
        })
        .collect();
    assert_frost_queries!(
        scope: scope,
        step: "index_slot_bounds",
        fixtures: &fixtures,
        build: |keys: &Vec<u64>| MphfIndex::try_build(keys, |k| k, MphfPolicy::default()).expect("build"),
        queries: |keys: &Vec<u64>| {
            let mut qs = keys.clone();
            qs.extend([999_991_u64, 999_992, 999_993]);
            qs
        },
        query: |idx: &MphfIndex, q: &u64| idx.lookup(q),
        trait_query: |idx: &MphfIndex, q: &u64| idx.lookup(q),
        model: |keys: &Vec<u64>, _q: &u64| keys.len(),
        relation: |_q, obs: &Option<usize>, &expected_len| {
            if expected_len == 0 {
                if obs.is_none() { Ok(()) } else { Err("empty index must return None".into()) }
            } else if obs.is_some_and(|slot| slot < expected_len) {
                Ok(())
            } else {
                Err(format!("slot {obs:?} out of 0..{expected_len}"))
            }
        },
    );

    // MphfPolicy accessors and MphfError Display for all 3 variants.
    let policy = MphfPolicy::new()
        .with_seed(0x1234)
        .with_max_retries(2)
        .with_max_pilot(16);
    assert_eq!(policy.seed(), 0x1234);
    assert_eq!(policy.max_retries(), 2);
    assert_eq!(policy.max_pilot(), 16);

    for err in [
        MphfError::DuplicateKey {
            first: 1,
            second: 4,
        },
        MphfError::RetryExhausted { attempts: 3 },
        MphfError::CapacityExceeded,
    ] {
        assert_ne!(err.to_string(), "");
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn mphf_set_read_iter_value_batch_and_rejected_contracts() {
    let scope = ContractScope::new("FrozenMphfSet", "default");
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![u64::MAX]),
        ("pair", vec![0, u64::MAX]),
        ("triple", vec![10, 20, 30]),
        ("n17", (0_u64..17).map(|i| i * 13 + 5).collect()),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| FrozenMphfSet::try_from_unique(xs.clone()).expect("unique set"),
        oracle: |xs: &Vec<u64>| {
            let mut v = xs.clone();
            v.sort_unstable();
            v
        },
        len: FrozenMphfSet::len,
        trait_len: <FrozenMphfSet<u64> as Len>::len,
        is_empty: FrozenMphfSet::is_empty,
        trait_is_empty: <FrozenMphfSet<u64> as Len>::is_empty,
        observe: |s: &FrozenMphfSet<u64>| {
            let via_iter: Vec<u64> = s.iter().copied().collect();
            let via_into: Vec<u64> = s.into_iter().copied().collect();
            let via_slice: Vec<u64> = s.as_slice().to_vec();
            let via_trait: Vec<u64> = <FrozenMphfSet<u64> as Elements>::elements(s).copied().collect();
            assert_eq!(via_iter, via_into);
            assert_eq!(via_iter, via_slice);
            assert_eq!(via_iter, via_trait);
            via_iter
        },
        normalize: |mut v| {
            v.sort_unstable();
            v
        },
    );

    // Value laws (`Eq`, `Clone`, `Debug`) + empty/default/index metadata/shares_keys_with.
    let empty_new: FrozenMphfSet<u64> = FrozenMphfSet::new();
    let empty_def: FrozenMphfSet<u64> = FrozenMphfSet::default();
    assert_eq!(empty_new, empty_def);
    assert!(!empty_new.shares_keys_with(&empty_def));
    assert_eq!(empty_new.index_bits_per_key(), 0.0);
    assert!(empty_new.index_retained_bytes() > 0);
    assert_eq!(empty_new.index().len(), 0);

    let keys: Vec<u64> = (0_u64..17).map(|i| i * 5 + 3).collect();
    let set_a = FrozenMphfSet::try_from_unique(keys.clone()).expect("set_a");
    let mut rev_keys = keys.clone();
    rev_keys.reverse();
    let set_other_seed = FrozenMphfSet::try_from_unique_with_policy(
        rev_keys,
        MphfPolicy::default().with_seed(0x9999_8888),
    )
    .expect("set_other_seed");
    let set_diff = FrozenMphfSet::try_from_unique(vec![1, 2, 3]).expect("set_diff");

    assert!(set_a.shares_keys_with(&set_a.clone()));
    assert!(!set_a.shares_keys_with(&set_other_seed));
    assert!(set_a.index_bits_per_key() > 0.0);
    assert!(set_a.index_retained_bytes() > 0);
    for &k in &keys {
        let slot = set_a.slot_of(&k).expect("member slot");
        assert_eq!(set_a.as_slice()[slot], k);
        assert_eq!(set_a.get(&k), Some(&k));
        assert_eq!(
            <FrozenMphfSet<u64> as SetGet<u64>>::get(&set_a, &k),
            Some(&k)
        );
    }
    assert_eq!(set_a.slot_of(&999_999), None);

    assert_frost_value!(
        scope: scope.clone(),
        a: &set_a,
        equal: &set_other_seed,
        different: &set_diff,
        flags: [eq],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &set_a,
        observe: |s: &FrozenMphfSet<u64>| {
            let mut v: Vec<u64> = s.iter().copied().collect();
            v.sort_unstable();
            v
        },
        mutate_clone: None::<fn(&mut FrozenMphfSet<u64>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_new),
        nonempty: &set_a,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );

    let mut sorted_keys = keys.clone();
    sorted_keys.sort_unstable();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "set_iter",
        model: &sorted_keys,
        make_iter: || set_a.iter().copied(),
        flags: [unordered, exact, fused],
    );

    // Batch contains with borrowed `&str` queries.
    let str_set = FrozenMphfSet::try_from_unique(vec![
        "alpha".to_owned(),
        "beta".to_owned(),
        "gamma".to_owned(),
    ])
    .expect("str set");
    let str_oracle: BTreeSet<&str> = ["alpha", "beta", "gamma"].into_iter().collect();
    let str_queries = vec!["alpha", "delta", "beta", "alpha", "omega"];
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_ref_batch",
        receiver: &str_set,
        queries: &str_queries,
        scalar: |s: &FrozenMphfSet<String>, q: &&str| {
            let i = s.contains(*q);
            let t = <FrozenMphfSet<String> as SetContains<str>>::contains(s, *q);
            assert_eq!(i, t);
            i
        },
        batch: |s: &FrozenMphfSet<String>, qs: &[&str], out: &mut [bool]| {
            <FrozenMphfSet<String> as BatchContains<str>>::contains_ref_batch(s, qs, out);
        },
        trait_batch: |s: &FrozenMphfSet<String>, qs: &[&str], out: &mut [bool]| {
            <FrozenMphfSet<String> as BatchContains<str>>::contains_ref_batch(s, qs, out);
        },
        oracle: |_idx, q: &&str| str_oracle.contains(*q),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // Lossless `!Clone` rejection recovery on duplicate key.
    assert_frost_rejected!(
        scope: scope,
        step: "set_duplicate_recovery",
        fresh: |tracker| {
            let keys = vec![
                tracker.track(10_u64),
                tracker.track(20_u64),
                tracker.track(10_u64),
                tracker.track(30_u64),
            ];
            (keys, vec![10_u64, 20, 10, 30])
        },
        try_build: FrozenMphfSet::<DropTracked<u64>>::try_from_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &MphfError| {
            assert_eq!(*err, MphfError::DuplicateKey { first: 0, second: 2 });
        },
        identities: |v: &Vec<DropTracked<u64>>| v.iter().map(|t| *t.value()).collect(),
        retry: |mut recovered: Vec<DropTracked<u64>>, tracker| {
            let removed = recovered.remove(2);
            drop(removed);
            assert_eq!(tracker.snapshot(), (3, 1));
            let built = FrozenMphfSet::try_from_unique(recovered)?;
            assert_eq!(built.len(), 3);
            assert_eq!(tracker.snapshot(), (3, 1));
            Ok::<_, frost_core::Rejected<_, MphfError>>(built)
        },
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn mphf_map_read_iter_value_batch_and_rejected_contracts() {
    let scope = ContractScope::new("FrozenMphfMap", "default");
    let fixtures: Vec<(&str, Vec<(u64, i32)>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![(42, -1)]),
        ("pair", vec![(1, 10), (2, 20)]),
        ("triple", vec![(7, 70), (8, 80), (9, 90)]),
        (
            "n17",
            (0_u64..17)
                .map(|i| (i * 11, i32::try_from(i).expect("small")))
                .collect(),
        ),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<(u64, i32)>| FrozenMphfMap::try_from_unique_entries(xs.clone()).expect("map"),
        oracle: |xs: &Vec<(u64, i32)>| {
            let mut v = xs.clone();
            v.sort_unstable();
            v
        },
        len: FrozenMphfMap::len,
        trait_len: <FrozenMphfMap<u64, i32> as Len>::len,
        is_empty: FrozenMphfMap::is_empty,
        trait_is_empty: <FrozenMphfMap<u64, i32> as Len>::is_empty,
        observe: |m: &FrozenMphfMap<u64, i32>| {
            let via_iter: Vec<(u64, i32)> = m.iter().map(|(&k, &v)| (k, v)).collect();
            let via_into: Vec<(u64, i32)> = m.into_iter().map(|(&k, &v)| (k, v)).collect();
            let via_trait: Vec<(u64, i32)> =
                <FrozenMphfMap<u64, i32> as Entries>::entries(m).map(|(&k, &v)| (k, v)).collect();
            assert_eq!(via_iter, via_into);
            assert_eq!(via_iter, via_trait);
            via_iter
        },
        normalize: |mut v| {
            v.sort_unstable();
            v
        },
    );

    let empty_new: FrozenMphfMap<String, u32> = FrozenMphfMap::new();
    let empty_def: FrozenMphfMap<String, u32> = FrozenMphfMap::default();
    assert_eq!(empty_new, empty_def);
    assert_eq!(empty_new.index_bits_per_key(), 0.0);
    assert!(empty_new.index_retained_bytes() > 0);
    assert_eq!(empty_new.index().len(), 0);

    let entries: Vec<(String, u32)> = (0..17)
        .map(|i| (format!("key-{i:02}"), u32::try_from(i * 3).expect("small")))
        .collect();
    let map_a = FrozenMphfMap::try_from_unique_entries(entries.clone()).expect("map_a");
    let mut rev_entries = entries.clone();
    rev_entries.reverse();
    let map_other_seed = FrozenMphfMap::try_from_unique_entries_with_policy(
        rev_entries,
        MphfPolicy::default().with_seed(0xdead_beef),
    )
    .expect("map_other_seed");
    let map_diff_val = map_a.map_values(|_, &v| v + 1);
    let map_diff_len =
        FrozenMphfMap::try_from_unique_entries(vec![("only".to_owned(), 1_u32)]).expect("diff");

    assert_ne!(map_a, map_diff_val);
    assert_ne!(map_a, map_diff_len);
    assert!(map_a.keys_set().shares_keys_with(&map_diff_val.keys_set()));
    assert!(map_a.index_bits_per_key() > 0.0);
    assert!(map_a.index_retained_bytes() > 0);
    assert_eq!(map_a.keys().count(), 17);
    assert_eq!(map_a.values().count(), 17);
    assert!(map_a.contains_key("key-05"));
    assert!(!map_a.contains_key("missing"));
    assert_eq!(
        map_a.get_key_value("key-05"),
        <FrozenMphfMap<String, u32> as LookupRef<str>>::get_key_value(&map_a, "key-05")
    );
    assert_eq!(
        map_a.get("key-05"),
        <FrozenMphfMap<String, u32> as ValueRef<str>>::get_ref(&map_a, "key-05")
    );

    assert_frost_value!(
        scope: scope.clone(),
        a: &map_a,
        equal: &map_other_seed,
        different: &map_diff_val,
        flags: [eq],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &map_a,
        observe: |m: &FrozenMphfMap<String, u32>| {
            let mut v: Vec<(String, u32)> = m.iter().map(|(k, &v)| (k.clone(), v)).collect();
            v.sort();
            v
        },
        mutate_clone: None::<fn(&mut FrozenMphfMap<String, u32>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_new),
        nonempty: &map_a,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );

    let mut sorted_model = entries.clone();
    sorted_model.sort();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "map_iter",
        model: &sorted_model,
        make_iter: || map_a.iter().map(|(k, &v)| (k.clone(), v)),
        flags: [unordered, exact, fused],
    );

    let oracle: BTreeMap<&str, u32> = entries.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let queries = vec!["key-00", "absent", "key-16", "key-00", "nope", "key-08"];
    let s0 = 111_u32;
    let s1 = 222_u32;
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_ref_batch",
        receiver: &&map_a,
        queries: &queries,
        scalar: |m: &&FrozenMphfMap<String, u32>, q: &&str| m.get(*q).copied(),
        batch: |m: &&FrozenMphfMap<String, u32>, qs: &[&str], out: &mut [Option<&u32>]| {
            <FrozenMphfMap<String, u32> as BatchValueRef<str>>::get_ref_batch(*m, qs, out);
        },
        trait_batch: |m: &&FrozenMphfMap<String, u32>, qs: &[&str], out: &mut [Option<&u32>]| {
            <FrozenMphfMap<String, u32> as BatchValueRef<str>>::get_ref_batch(*m, qs, out);
        },
        oracle: |_idx, q: &&str| oracle.get(*q).copied(),
        fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
        snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
        project_out: |slot| slot.copied(),
        query_count: || q_count.load(Ordering::Relaxed),
    );

    assert_frost_rejected!(
        scope: scope,
        step: "map_duplicate_recovery",
        fresh: |tracker| {
            let entries = vec![
                (tracker.track(1_u64), tracker.track(100_u32)),
                (tracker.track(2_u64), tracker.track(200_u32)),
                (tracker.track(1_u64), tracker.track(300_u32)),
            ];
            (entries, vec![(1_u64, 100_u32), (2, 200), (1, 300)])
        },
        try_build: FrozenMphfMap::<DropTracked<u64>, DropTracked<u32>>::try_from_unique_entries,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &MphfError| {
            assert_eq!(*err, MphfError::DuplicateKey { first: 0, second: 2 });
        },
        identities: |v: &Vec<(DropTracked<u64>, DropTracked<u32>)>| {
            v.iter().map(|(k, v)| (*k.value(), *v.value())).collect()
        },
        retry: |mut recovered: Vec<(DropTracked<u64>, DropTracked<u32>)>, tracker| {
            let dup = recovered.remove(2);
            drop(dup);
            assert_eq!(tracker.snapshot(), (4, 2));
            let built = FrozenMphfMap::try_from_unique_entries(recovered)?;
            assert_eq!(built.len(), 2);
            Ok::<_, frost_core::Rejected<_, MphfError>>(built)
        },
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn mphf_static_func_domain_batch_value_and_rejected_contracts() {
    let scope = ContractScope::new("FrozenStaticFunc", "default");
    let entries: Vec<(u64, u32)> = (0_u64..17)
        .map(|i| (i * 19 + 3, u32::try_from(i).expect("small") * 100 + 7))
        .collect();
    let nonmembers: Vec<u64> = (0_u64..64).map(|i| 10_000 + i * 29).collect();

    assert_static_fn!(
        scope: scope.clone(),
        entries: &entries,
        nonmembers: &nonmembers,
        build: |es: &[(u64, u32)]| FrozenStaticFunc::try_from_entries(es.to_vec()).expect("static_fn"),
        eval: |sf: &FrozenStaticFunc<u64, u32>, k: &u64| *sf.eval_unchecked_member(k),
        trait_eval: |sf: &FrozenStaticFunc<u64, u32>, k: &u64| {
            *<FrozenStaticFunc<u64, u32> as StaticFunction<u64>>::eval_unchecked_member(sf, k)
        },
        eval_if_nonempty: |sf: &FrozenStaticFunc<u64, u32>, k: &u64| {
            let i = sf.eval_if_nonempty(k).copied();
            let t = <FrozenStaticFunc<u64, u32> as StaticFunction<u64>>::eval_if_nonempty(sf, k).copied();
            assert_eq!(i, t);
            i
        },
    );

    let empty_def: FrozenStaticFunc<String, u32> = FrozenStaticFunc::default();
    assert!(empty_def.is_empty());
    assert_eq!(<FrozenStaticFunc<String, u32> as Len>::len(&empty_def), 0);
    assert_eq!(empty_def.key_retained_bytes(), 0);
    assert_eq!(empty_def.index_bits_per_key(), 0.0);
    assert!(empty_def.index_retained_bytes() > 0);
    assert_eq!(empty_def.index().len(), 0);
    assert_eq!(empty_def.values(), &[0_u32; 0]);

    let str_entries: Vec<(String, u32)> = [("a", 10), ("b", 20), ("c", 30)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let sf = FrozenStaticFunc::try_from_entries(str_entries).expect("str sf");
    assert_eq!(sf.len(), 3);
    assert_eq!(<FrozenStaticFunc<String, u32> as Len>::len(&sf), 3);
    assert_eq!(sf.key_retained_bytes(), 0);
    assert!(sf.index_bits_per_key() > 0.0);
    assert_eq!(sf.values().len(), 3);

    assert_frost_value!(
        scope: scope.clone(),
        original: &sf,
        observe: |f: &FrozenStaticFunc<String, u32>| {
            (f.len(), *f.eval_unchecked_member("a"), *f.eval_unchecked_member("b"), *f.eval_unchecked_member("c"))
        },
        mutate_clone: None::<fn(&mut FrozenStaticFunc<String, u32>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_def),
        nonempty: &sf,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenStaticFunc"));
        },
        flags: [debug],
    );

    // Batch eval on `FrozenStaticFunc` (`assert_frost_batch!`).
    let queries = vec!["a", "b", "c", "a", "c"];
    let oracle: BTreeMap<&str, u32> = [("a", 10), ("b", 20), ("c", 30)].into_iter().collect();
    let s0 = 900_u32;
    let s1 = 901_u32;
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "eval_unchecked_member_ref_batch",
        receiver: &&sf,
        queries: &queries,
        scalar: |f: &&FrozenStaticFunc<String, u32>, q: &&str| *f.eval_unchecked_member(*q),
        batch: |f: &&FrozenStaticFunc<String, u32>, qs: &[&str], out: &mut [&u32]| {
            f.eval_unchecked_member_ref_batch(qs, out);
        },
        trait_batch: |f: &&FrozenStaticFunc<String, u32>, qs: &[&str], out: &mut [&u32]| {
            <FrozenStaticFunc<String, u32> as StaticFunction<str>>::eval_unchecked_member_ref_batch(
                *f, qs, out,
            );
        },
        oracle: |_idx, q: &&str| oracle[*q],
        fresh_slots: |len, pass| vec![if pass == 0 { &s0 } else { &s1 }; len],
        snapshot_slot: |slot: &&u32| (std::ptr::from_ref(*slot) as usize, **slot),
        project_out: |slot: &&u32| **slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // Non-Clone rejection recovery on duplicate entries.
    assert_frost_rejected!(
        scope: scope,
        step: "static_fn_duplicate_recovery",
        fresh: |tracker| {
            let entries = vec![
                (tracker.track(5_u64), tracker.track(50_u32)),
                (tracker.track(5_u64), tracker.track(60_u32)),
            ];
            (entries, vec![(5_u64, 50_u32), (5, 60)])
        },
        try_build: FrozenStaticFunc::<DropTracked<u64>, DropTracked<u32>>::try_from_entries,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &MphfError| {
            assert_eq!(*err, MphfError::DuplicateKey { first: 0, second: 1 });
        },
        identities: |v: &Vec<(DropTracked<u64>, DropTracked<u32>)>| {
            v.iter().map(|(k, v)| (*k.value(), *v.value())).collect()
        },
        retry: |mut recovered: Vec<(DropTracked<u64>, DropTracked<u32>)>, tracker| {
            let dup = recovered.remove(1);
            drop(dup);
            assert_eq!(tracker.snapshot(), (2, 2));
            let built = FrozenStaticFunc::try_from_entries(recovered)?;
            // Keys were dropped during build; only the 1 value remains alive!
            assert_eq!(tracker.snapshot(), (1, 3));
            let probe_tracker = frost_test_support::trackers::DropTracker::default();
            assert_eq!(
                *built.eval_unchecked_member(&probe_tracker.track(5_u64)).value(),
                50
            );
            Ok::<_, frost_core::Rejected<_, MphfError>>(built)
        },
    );
}

#[test]
fn mphf_bimap_side_contracts() {
    type MphfBimap = BimapEngine<MphfBimapSide<u64>, MphfBimapSide<u32>>;

    let pairs: Vec<(u64, u32)> = vec![(10, 100), (20, 200), (30, 300), (40, 400)];
    assert_bimap_pair_conformance!(
        pairs,
        |ps: Vec<(u64, u32)>| MphfBimap::try_from_pairs(ps).expect("mphf bimap"),
        |bimap: &MphfBimap, l: u64| bimap.get_by_left(&l).copied(),
        |bimap: &MphfBimap, r: u32| bimap.get_by_right(&r).copied(),
    );

    let custom_policy = MphfPolicy::default().with_seed(0x4242);
    let left_bm = MphfBimap::try_from_pairs_with(
        &custom_policy,
        &custom_policy,
        vec![(1_u64, 10_u32), (2, 20)],
    )
    .expect("left");
    let right_bm = MphfBimap::try_from_pairs_with(
        &custom_policy,
        &custom_policy,
        vec![(2_u64, 20_u32), (3, 30)],
    )
    .expect("right");

    let cloned_bm = left_bm.clone();
    assert_eq!(left_bm, cloned_bm);
    let (left_side, _right_side) = frost_core::bimap::__private::into_sides(cloned_bm);
    assert_eq!(left_side.policy(), custom_policy);
    assert_eq!(left_side.index().len(), 2);
    assert!(left_side.index_retained_bytes() > 0);
    assert!(left_side.index_bits_per_key() > 0.0);
    assert_ne!(format!("{left_side:?}"), "");

    let union_bm = left_bm.try_union(&right_bm).expect("mphf bimap union");
    assert_eq!(union_bm.len(), 3);
    assert_eq!(union_bm.get_by_left(&3), Some(&30));
    assert_eq!(union_bm.get_by_right(&30), Some(&3));
    let owned_union = left_bm.try_union_owned(right_bm).expect("owned union");
    assert_eq!(owned_union, union_bm);

    let dup =
        MphfBimap::try_from_pairs(vec![(1_u64, 10_u32), (2, 10)]).expect_err("duplicate right key");
    assert!(matches!(
        dup.error,
        BimapError::RightConflict {
            first: 0,
            second: 1
        }
    ));
}
