//! Parameterized P0 contract conformance suite for `frost-trie`
//! (`FrozenPrefixSet`, `FrozenPrefixMap`, `PrefixBimapSide`, and
//! `PrefixBuildError`).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::NotSortedUnique;
use frost_core::bimap::{BimapEngine, BimapError};
use frost_core::read::{
    BatchContains, BatchValueRef, Len, PrefixCount, PrefixLookup, PrefixMapLookup, SetContains,
    ValueElements, ValueRef,
};
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope};
use frost_test_support::trackers::DropTracked;
use frost_test_support::{
    assert_frost_batch, assert_frost_iter, assert_frost_read, assert_frost_rejected,
    assert_frost_value, assert_prefix,
};
use frost_trie::{FrozenPrefixMap, FrozenPrefixSet, PrefixBimapSide, PrefixBuildError};

fn make_byte_keys(n: usize) -> Vec<Vec<u8>> {
    let mut keys = Vec::with_capacity(n);
    if n >= 1 {
        keys.push(Vec::new());
    }
    if n >= 2 {
        keys.push(vec![0x00]);
    }
    if n >= 3 {
        keys.push(vec![0x00, 0xff, 0x00]);
    }
    for i in 3..n {
        let mut key = format!("k/{:02}", i / 3).into_bytes();
        if i % 2 == 0 {
            key.push(0x00);
        }
        key.push(u8::try_from(i).expect("small test index"));
        if i % 3 == 0 {
            key.push(0xff);
        }
        keys.push(key);
    }
    keys
}

#[test]
fn prefix_set_read_and_value_contracts() {
    let scope = ContractScope::new("FrozenPrefixSet", "default");
    let fixtures: Vec<(&str, Vec<Vec<u8>>)> = vec![
        ("empty", vec![]),
        ("singleton_empty_key", vec![vec![]]),
        ("pair_nul_ff", vec![vec![0xff], vec![0x00]]),
        (
            "triple_dups",
            vec![
                b"ab".to_vec(),
                b"a".to_vec(),
                b"ab".to_vec(),
                b"ac".to_vec(),
            ],
        ),
        ("n17_binary", make_byte_keys(17)),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<Vec<u8>>| xs.iter().cloned().collect::<FrozenPrefixSet<Vec<u8>>>(),
        oracle: |xs: &Vec<Vec<u8>>| {
            let set: BTreeSet<Vec<u8>> = xs.iter().cloned().collect();
            set.into_iter().collect()
        },
        len: FrozenPrefixSet::len,
        trait_len: <FrozenPrefixSet<Vec<u8>> as Len>::len,
        is_empty: FrozenPrefixSet::is_empty,
        trait_is_empty: <FrozenPrefixSet<Vec<u8>> as Len>::is_empty,
        observe: |s: &FrozenPrefixSet<Vec<u8>>| {
            let via_iter: Vec<Vec<u8>> = s.iter().collect();
            let via_into: Vec<Vec<u8>> = s.into_iter().collect();
            let via_trait: Vec<Vec<u8>> = <FrozenPrefixSet<Vec<u8>> as ValueElements>::values(s).collect();
            assert_eq!(via_iter, via_into);
            assert_eq!(via_iter, via_trait);
            via_iter
        },
        normalize: |v| v,
    );

    // Value laws (`Eq`, `Hash`, `Clone`, `Debug`) including distinct allocations vs shared storage.
    let empty_new: FrozenPrefixSet<Vec<u8>> = FrozenPrefixSet::new();
    let empty_default: FrozenPrefixSet<Vec<u8>> = FrozenPrefixSet::default();
    assert_eq!(empty_new, empty_default);
    assert!(!empty_new.shares_storage_with(&empty_default));
    assert_eq!(empty_new.max_key_len(), 0);
    assert!(empty_new.retained_bytes() > 0);

    let a: FrozenPrefixSet<Vec<u8>> = make_byte_keys(17).into_iter().collect();
    let mut reversed = make_byte_keys(17);
    reversed.reverse();
    let equal_other_alloc: FrozenPrefixSet<Vec<u8>> = reversed.into_iter().collect();
    let different: FrozenPrefixSet<Vec<u8>> = make_byte_keys(3).into_iter().collect();

    assert!(!a.shares_storage_with(&equal_other_alloc));
    assert!(a.shares_storage_with(&a.clone()));

    assert_frost_value!(
        scope: scope.clone(),
        a: &a,
        equal: &equal_other_alloc,
        different: &different,
        flags: [eq, hash],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &a,
        observe: |s: &FrozenPrefixSet<Vec<u8>>| s.iter().collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenPrefixSet<Vec<u8>>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope,
        empty: Some(&empty_new),
        nonempty: &a,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn prefix_set_iter_query_and_batch_contracts() {
    let scope = ContractScope::new("FrozenPrefixSet", "default");
    for n in BOUNDARY_SIZES {
        let raw = make_byte_keys(n);
        let model: Vec<Vec<u8>> = raw
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let set: FrozenPrefixSet<Vec<u8>> = raw.into_iter().collect();

        assert_frost_iter!(
            scope: scope.clone(),
            step: "set_iter",
            model: &model,
            make_iter: || set.iter(),
            flags: [exact, fused],
        );

        let keys_dbg = format!("{:?}", set.iter());
        assert!(keys_dbg.contains("Keys"));
        let common_dbg = format!("{:?}", set.common_prefixes(b"k/01\x00"));
        assert!(common_dbg.contains("CommonPrefixes"));

        for (rank, key) in model.iter().enumerate() {
            assert_eq!(set.rank_of(key.as_slice()), Some(rank));
            assert_eq!(set.select(rank).as_ref(), Some(key));
        }
        assert_eq!(set.select(model.len()), None);
        assert_eq!(
            set.max_key_len(),
            model.iter().map(Vec::len).max().unwrap_or(0)
        );

        // Exercise trait PrefixLookup::common_prefixes and for_each_key_with_prefix.
        let mut via_trait = Vec::new();
        <FrozenPrefixSet<Vec<u8>> as PrefixLookup<[u8]>>::common_prefixes(
            &set,
            b"k/01\x00\x04",
            &mut |p| via_trait.push(p.to_vec()),
        );
        let via_inherent: Vec<Vec<u8>> = set
            .common_prefixes(b"k/01\x00\x04")
            .map(<[u8]>::to_vec)
            .collect();
        assert_eq!(via_trait, via_inherent);
        assert_eq!(
            <FrozenPrefixSet<Vec<u8>> as PrefixLookup<[u8]>>::longest_prefix(&set, b"k/01\x00\x04"),
            set.longest_prefix(b"k/01\x00\x04"),
        );

        let mut buf = Vec::with_capacity(set.max_key_len());
        let mut visited = Vec::new();
        set.for_each_key_with_prefix(b"k/".as_slice(), &mut buf, |k| visited.push(k.to_vec()));
        let expected_k: Vec<Vec<u8>> = set.keys_with_prefix(b"k/".as_slice()).collect();
        assert_eq!(visited, expected_k);
        assert_eq!(set.prefix_range(b"k/".as_slice()).len(), expected_k.len());
    }

    // Prefix trie contract oracle (`assert_prefix!`) on empty, NUL, 0xFF, shared, and absent keys.
    let entries: Vec<(Vec<u8>, ())> = vec![
        (vec![], ()),
        (vec![0x00], ()),
        (vec![0x00, 0x00], ()),
        (vec![0x00, 0xff], ()),
        (b"app".to_vec(), ()),
        (b"apple".to_vec(), ()),
        (b"apricot".to_vec(), ()),
        (vec![0xff], ()),
        (vec![0xff, 0xfe], ()),
    ];
    let exact_probes = vec![
        vec![],
        vec![0x00],
        vec![0x00, 0x01],
        b"ap".to_vec(),
        b"app".to_vec(),
        b"apple".to_vec(),
        b"banana".to_vec(),
        vec![0xff, 0xff],
    ];
    let prefix_probes = vec![
        vec![],
        vec![0x00],
        b"ap".to_vec(),
        b"app".to_vec(),
        b"z".to_vec(),
        vec![0xff],
    ];
    let ancestor_probes = vec![
        vec![],
        vec![0x00, 0xff, 0x01],
        b"applesauce".to_vec(),
        b"ap".to_vec(),
        b"zz".to_vec(),
        vec![0xff, 0xfe, 0x00],
    ];
    assert_prefix!(
        scope: scope.clone(),
        step: "set_prefix_oracle",
        entries: &entries,
        exact_probes: &exact_probes,
        prefix_probes: &prefix_probes,
        ancestor_probes: &ancestor_probes,
        build: |es: &[(Vec<u8>, ())]| {
            es.iter()
                .map(|(k, ())| k.clone())
                .collect::<FrozenPrefixSet<Vec<u8>>>()
        },
        get: |s: &FrozenPrefixSet<Vec<u8>>, q: &[u8]| s.contains(q).then_some(()),
        longest_prefix: |s: &FrozenPrefixSet<Vec<u8>>, q: &[u8]| {
            s.longest_prefix(q).map(|p| (p.to_vec(), ()))
        },
        common_prefixes: |s: &FrozenPrefixSet<Vec<u8>>, q: &[u8]| {
            s.common_prefixes(q).map(|p| (p.to_vec(), ())).collect()
        },
        keys_with_prefix: |s: &FrozenPrefixSet<Vec<u8>>, p: &[u8]| {
            s.keys_with_prefix(p).collect()
        },
        prefix_count: |s: &FrozenPrefixSet<Vec<u8>>, p: &[u8]| {
            let count_i = s.prefix_count(p);
            let count_t = <FrozenPrefixSet<Vec<u8>> as PrefixCount<[u8]>>::prefix_count(s, p);
            assert_eq!(count_i, count_t);
            count_i
        },
    );

    // Batch contains (`assert_frost_batch!`) over borrowed `&str` queries.
    let str_set: FrozenPrefixSet<String> = ["", "alpha", "alpine", "beta", "café"]
        .into_iter()
        .map(String::from)
        .collect();
    let expected_str: BTreeSet<&str> = ["", "alpha", "alpine", "beta", "café"]
        .into_iter()
        .collect();
    let queries: Vec<&str> = vec!["", "alpha", "alp", "beta", "alpha", "gamma", "café", "caf"];
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope,
        method: "contains_ref_batch",
        receiver: &str_set,
        queries: &queries,
        scalar: |s: &FrozenPrefixSet<String>, q: &&str| {
            let i = s.contains(*q);
            let t = <FrozenPrefixSet<String> as SetContains<str>>::contains(s, *q);
            assert_eq!(i, t);
            i
        },
        batch: |s: &FrozenPrefixSet<String>, qs: &[&str], out: &mut [bool]| {
            <FrozenPrefixSet<String> as BatchContains<str>>::contains_ref_batch(s, qs, out);
        },
        trait_batch: |s: &FrozenPrefixSet<String>, qs: &[&str], out: &mut [bool]| {
            <FrozenPrefixSet<String> as BatchContains<str>>::contains_ref_batch(s, qs, out);
        },
        oracle: |_idx, q: &&str| expected_str.contains(*q),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );
    assert_eq!(
        <FrozenPrefixSet<String> as BatchContains<str>>::count_ref_present(&str_set, &queries),
        queries
            .iter()
            .filter(|q| expected_str.contains(**q))
            .count()
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn prefix_map_read_iter_value_prefix_and_batch_contracts() {
    type ByteEntryFixture<'a> = (&'a str, Vec<(Vec<u8>, u32)>);
    let scope = ContractScope::new("FrozenPrefixMap", "default");
    let fixtures: Vec<ByteEntryFixture<'_>> = vec![
        ("empty", vec![]),
        ("singleton", vec![(vec![], 10)]),
        (
            "duplicates_last_wins",
            vec![
                (b"b".to_vec(), 1),
                (b"a".to_vec(), 2),
                (b"b".to_vec(), 99),
                (vec![0x00, 0xff], 3),
            ],
        ),
        (
            "n17_binary",
            make_byte_keys(17)
                .into_iter()
                .enumerate()
                .map(|(i, k)| (k, u32::try_from(i * 10 + 1).expect("small")))
                .collect(),
        ),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<(Vec<u8>, u32)>| xs.iter().cloned().collect::<FrozenPrefixMap<Vec<u8>, u32>>(),
        oracle: |xs: &Vec<(Vec<u8>, u32)>| {
            let mut m = BTreeMap::new();
            for (k, v) in xs {
                m.insert(k.clone(), *v);
            }
            m.into_iter().collect()
        },
        len: FrozenPrefixMap::len,
        trait_len: <FrozenPrefixMap<Vec<u8>, u32> as Len>::len,
        is_empty: FrozenPrefixMap::is_empty,
        trait_is_empty: <FrozenPrefixMap<Vec<u8>, u32> as Len>::is_empty,
        observe: |m: &FrozenPrefixMap<Vec<u8>, u32>| {
            let via_iter: Vec<(Vec<u8>, u32)> = m.iter().map(|(k, &v)| (k, v)).collect();
            let via_into: Vec<(Vec<u8>, u32)> = m.into_iter().map(|(k, &v)| (k, v)).collect();
            assert_eq!(via_iter, via_into);
            via_iter
        },
        normalize: |v| v,
    );

    // Value laws + empty/default/max_key_len/keys_with_prefix/map_values/shares_storage_with/Debug.
    let empty_new: FrozenPrefixMap<Vec<u8>, u32> = FrozenPrefixMap::new();
    let empty_def: FrozenPrefixMap<Vec<u8>, u32> = FrozenPrefixMap::default();
    assert!(empty_new.is_empty());
    assert_eq!(empty_new, empty_def);
    assert_eq!(empty_new.max_key_len(), 0);
    assert_eq!(empty_new.keys_with_prefix(b"".as_slice()).count(), 0);
    assert_eq!(empty_new.entries_with_prefix(b"".as_slice()).count(), 0);
    assert!(empty_new.retained_bytes() > 0);

    let base_entries: Vec<(Vec<u8>, u32)> = vec![
        (vec![], 1),
        (vec![0x00], 2),
        (vec![0x00, 0xff], 3),
        (b"a".to_vec(), 4),
        (b"a\x00b".to_vec(), 5),
        (b"ab".to_vec(), 6),
        (vec![0xff], 7),
    ];
    let map_a: FrozenPrefixMap<Vec<u8>, u32> = base_entries.iter().cloned().collect();
    let mut rev_entries = base_entries.clone();
    rev_entries.reverse();
    let map_other_alloc: FrozenPrefixMap<Vec<u8>, u32> = rev_entries.into_iter().collect();
    let map_diff: FrozenPrefixMap<Vec<u8>, u32> = [(b"only".to_vec(), 42)].into_iter().collect();

    assert_eq!(map_a.max_key_len(), 3);
    assert!(map_a.shares_storage_with(&map_a.keys_set()));
    assert!(!map_a.shares_storage_with(&map_other_alloc.keys_set()));
    assert_eq!(map_a.values(), &[1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(
        map_a.keys().collect::<Vec<_>>(),
        map_a.keys_set().iter().collect::<Vec<_>>()
    );
    assert_eq!(
        map_a.keys_with_prefix(b"a".as_slice()).collect::<Vec<_>>(),
        vec![b"a".to_vec(), b"a\x00b".to_vec(), b"ab".to_vec()]
    );
    assert_eq!(
        map_a
            .entries_with_prefix(b"a".as_slice())
            .map(|(k, &v)| (k, v))
            .collect::<Vec<_>>(),
        vec![
            (b"a".to_vec(), 4),
            (b"a\x00b".to_vec(), 5),
            (b"ab".to_vec(), 6),
        ]
    );
    let mut scratch = Vec::with_capacity(map_a.max_key_len());
    let mut visited = Vec::new();
    map_a.for_each_entry_with_prefix(b"a".as_slice(), &mut scratch, |k, &v| {
        visited.push((k.to_vec(), v));
    });
    assert_eq!(
        visited,
        vec![
            (b"a".to_vec(), 4),
            (b"a\x00b".to_vec(), 5),
            (b"ab".to_vec(), 6),
        ]
    );
    let mapped = map_a.clone().map_values(|v| v * 10);
    assert_eq!(mapped.get(b"ab".as_slice()), Some(&60));
    assert!(mapped.shares_storage_with(&map_a.keys_set()));

    // Debug on iterators (`CommonPrefixEntries` and `Iter`) + Value laws on `FrozenPrefixMap`.
    let iter_dbg = format!("{:?}", map_a.iter());
    assert!(iter_dbg.contains("Iter") && iter_dbg.contains("remaining"));
    let cpe_dbg = format!("{:?}", map_a.common_prefix_entries(b"a\x00b\xff"));
    assert!(cpe_dbg.contains("CommonPrefixEntries"));

    assert_frost_value!(
        scope: scope.clone(),
        a: &map_a,
        equal: &map_other_alloc,
        different: &map_diff,
        flags: [eq, hash],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &map_a,
        observe: |m: &FrozenPrefixMap<Vec<u8>, u32>| m.iter().map(|(k, &v)| (k, v)).collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenPrefixMap<Vec<u8>, u32>)>,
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

    assert_frost_iter!(
        scope: scope.clone(),
        step: "map_iter",
        model: &base_entries,
        make_iter: || map_a.iter().map(|(k, &v)| (k, v)),
        flags: [exact, fused],
    );

    // Prefix trie oracle for `FrozenPrefixMap` including UFCS `PrefixMapLookup` & `PrefixCount`.
    let exact_probes = vec![
        vec![],
        vec![0x00],
        vec![0x00, 0x01],
        b"a".to_vec(),
        b"a\x00b".to_vec(),
        b"missing".to_vec(),
    ];
    let prefix_probes = vec![vec![], vec![0x00], b"a".to_vec(), b"b".to_vec(), vec![0xff]];
    let ancestor_probes = vec![
        vec![],
        vec![0x00, 0xff, 0x01],
        b"a\x00b/extra".to_vec(),
        b"abc".to_vec(),
        vec![0xfe],
    ];
    assert_prefix!(
        scope: scope.clone(),
        step: "map_prefix_oracle",
        entries: &base_entries,
        exact_probes: &exact_probes,
        prefix_probes: &prefix_probes,
        ancestor_probes: &ancestor_probes,
        build: |es: &[(Vec<u8>, u32)]| es.iter().cloned().collect::<FrozenPrefixMap<Vec<u8>, u32>>(),
        get: |m: &FrozenPrefixMap<Vec<u8>, u32>, q: &[u8]| {
            let i = m.get(q).copied();
            let t = <FrozenPrefixMap<Vec<u8>, u32> as ValueRef<[u8]>>::get_ref(m, q).copied();
            assert_eq!(i, t);
            assert_eq!(m.contains_key(q), i.is_some());
            i
        },
        longest_prefix: |m: &FrozenPrefixMap<Vec<u8>, u32>, q: &[u8]| {
            let i = m.longest_prefix_entry(q).map(|(p, &v)| (p.to_vec(), v));
            let t = <FrozenPrefixMap<Vec<u8>, u32> as PrefixMapLookup<[u8]>>::longest_prefix_entry(m, q)
                .map(|(p, &v)| (p.to_vec(), v));
            assert_eq!(i, t);
            i
        },
        common_prefixes: |m: &FrozenPrefixMap<Vec<u8>, u32>, q: &[u8]| {
            m.common_prefix_entries(q)
                .map(|(p, &v)| (p.to_vec(), v))
                .collect()
        },
        keys_with_prefix: |m: &FrozenPrefixMap<Vec<u8>, u32>, p: &[u8]| {
            let vals_i = m.values_with_prefix(p);
            let vals_t = <FrozenPrefixMap<Vec<u8>, u32> as PrefixMapLookup<[u8]>>::values_with_prefix(m, p);
            assert_eq!(vals_i, vals_t);
            m.keys_with_prefix(p).collect()
        },
        prefix_count: |m: &FrozenPrefixMap<Vec<u8>, u32>, p: &[u8]| {
            let c_i = m.prefix_count(p);
            let c_t = <FrozenPrefixMap<Vec<u8>, u32> as PrefixCount<[u8]>>::prefix_count(m, p);
            assert_eq!(c_i, c_t);
            c_i
        },
    );

    // Batch value ref contract on `FrozenPrefixMap<String, u32>`.
    let str_map: FrozenPrefixMap<String, u32> = [("a", 1), ("ab", 2), ("b", 3)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let expected: BTreeMap<&str, u32> = [("a", 1), ("ab", 2), ("b", 3)].into_iter().collect();
    let queries: Vec<&str> = vec!["a", "miss", "ab", "a", "z", "b"];
    let sentinel0 = 777_u32;
    let sentinel1 = 888_u32;
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope,
        method: "get_ref_batch",
        receiver: &&str_map,
        queries: &queries,
        scalar: |m: &&FrozenPrefixMap<String, u32>, q: &&str| m.get(*q).copied(),
        batch: |m: &&FrozenPrefixMap<String, u32>, qs: &[&str], out: &mut [Option<&u32>]| {
            <FrozenPrefixMap<String, u32> as BatchValueRef<str>>::get_ref_batch(*m, qs, out);
        },
        trait_batch: |m: &&FrozenPrefixMap<String, u32>, qs: &[&str], out: &mut [Option<&u32>]| {
            <FrozenPrefixMap<String, u32> as BatchValueRef<str>>::get_ref_batch(*m, qs, out);
        },
        oracle: |_idx, q: &&str| expected.get(*q).copied(),
        fresh_slots: |len, pass| {
            let s = if pass == 0 {
                Some(&sentinel0)
            } else {
                Some(&sentinel1)
            };
            vec![s; len]
        },
        snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
        project_out: |slot| slot.copied(),
        query_count: || q_count.load(Ordering::Relaxed),
    );
}

#[test]
fn prefix_rejected_recovery_and_error_contracts() {
    let scope = ContractScope::new("FrozenPrefixMap", "default");

    // Non-Clone DropTracked value recovery on unsorted & duplicate inputs for FrozenPrefixMap.
    assert_frost_rejected!(
        scope: scope.clone(),
        step: "map_unsorted_recovery",
        fresh: |tracker| {
            let entries = vec![
                ("b".to_owned(), tracker.track(10_u32)),
                ("a".to_owned(), tracker.track(20_u32)),
                ("c".to_owned(), tracker.track(30_u32)),
            ];
            let ids = vec![("b".to_owned(), 10_u32), ("a".to_owned(), 20_u32), ("c".to_owned(), 30_u32)];
            (entries, ids)
        },
        try_build: FrozenPrefixMap::<String, DropTracked<u32>>::try_from_sorted_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &PrefixBuildError| {
            assert_eq!(*err, PrefixBuildError::NotSortedUnique(NotSortedUnique::new(1)));
            assert_ne!(err.to_string(), "");
            assert!(err.source().is_some());
        },
        identities: |v: &Vec<(String, DropTracked<u32>)>| {
            v.iter().map(|(k, v)| (k.clone(), *v.value())).collect()
        },
        retry: |mut recovered: Vec<(String, DropTracked<u32>)>, tracker| {
            recovered.sort_by(|a, b| a.0.cmp(&b.0));
            let built = FrozenPrefixMap::try_from_sorted_unique(recovered)
                .expect("sorted unique retry must succeed");
            assert_eq!(built.len(), 3);
            assert_eq!(built.get("a").map(|v| *v.value()), Some(20));
            assert_eq!(tracker.snapshot(), (3, 0));
            drop(built);
        },
    );

    // Set duplicate rejection recovery.
    assert_frost_rejected!(
        scope: ContractScope::new("FrozenPrefixSet", "default"),
        step: "set_duplicate_recovery",
        fresh: |_tracker| {
            let keys = vec!["a".to_owned(), "b".to_owned(), "b".to_owned()];
            let ids = keys.clone();
            (keys, ids)
        },
        try_build: FrozenPrefixSet::<String>::try_from_sorted_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &PrefixBuildError| {
            assert_eq!(*err, PrefixBuildError::NotSortedUnique(NotSortedUnique::new(2)));
        },
        identities: |v: &Vec<String>| v.clone(),
        retry: |mut recovered: Vec<String>, _tracker| {
            recovered.dedup();
            let built = FrozenPrefixSet::try_from_sorted_unique(recovered).expect("dedup retry");
            assert_eq!(built.len(), 2);
        },
    );

    // Format and source-chain check for `PrefixBuildError::CapacityExceeded` without huge alloc.
    let cap_err = PrefixBuildError::CapacityExceeded;
    assert!(cap_err.to_string().contains("u32::MAX"));
    assert!(cap_err.source().is_none());
}

#[test]
fn prefix_bimap_side_contracts() {
    type PrefixBimap = BimapEngine<PrefixBimapSide<String>, PrefixBimapSide<String>>;

    let pairs_sorted: Vec<(String, String)> = vec![
        ("a".into(), "1".into()),
        ("ab".into(), "2".into()),
        ("b".into(), "3".into()),
    ];
    let pairs_unsorted: Vec<(String, String)> = vec![
        ("z".into(), "1".into()),
        ("a".into(), "3".into()),
        ("m".into(), "2".into()),
    ];

    for pairs in [&pairs_sorted, &pairs_unsorted] {
        let forward = PrefixBimap::try_from_pairs(pairs.clone()).expect("forward prefix bimap");
        let rev_pairs: Vec<(String, String)> = pairs.iter().rev().cloned().collect();
        let reverse = PrefixBimap::try_from_pairs(rev_pairs).expect("reverse prefix bimap");
        assert_eq!(forward, reverse);
        assert_eq!(forward.len(), pairs.len());
        assert_eq!(forward.is_empty(), pairs.is_empty());
        assert_eq!(forward.pair_views().len(), pairs.len());
        for ((l_got, r_got), (l_exp, r_exp)) in forward.pair_views().rev().zip(pairs.iter().rev()) {
            assert_eq!(&l_got, l_exp);
            assert_eq!(&r_got, r_exp);
        }
        for (l, r) in pairs {
            assert_eq!(
                forward.decode_by_left(l.as_str()).as_deref(),
                Some(r.as_str())
            );
            assert_eq!(
                forward.decode_by_right(r.as_str()).as_deref(),
                Some(l.as_str())
            );
            assert!(forward.left_set().contains(l.as_str()));
            assert!(forward.right_set().contains(r.as_str()));
        }
        let swapped = forward.inverse();
        for (l, r) in pairs {
            assert!(swapped.left_set().contains(r.as_str()));
            assert!(swapped.right_set().contains(l.as_str()));
        }
        assert_eq!(swapped.inverse(), reverse);
    }

    // Exercise clone, debug, retained_bytes, keys_set, union (plan_union + into_keys), and duplicate error.
    let left_bm = PrefixBimap::try_from_pairs(vec![
        ("k1".to_owned(), "v1".to_owned()),
        ("k2".to_owned(), "v2".to_owned()),
    ])
    .expect("left");
    let right_bm = PrefixBimap::try_from_pairs(vec![
        ("k2".to_owned(), "v2".to_owned()),
        ("k3".to_owned(), "v3".to_owned()),
    ])
    .expect("right");

    let left_clone = left_bm.clone();
    assert_eq!(left_bm, left_clone);
    let (left_side, _right_side) = frost_core::bimap::__private::into_sides(left_clone);
    assert!(format!("{left_side:?}").contains("PrefixBimapSide"));
    assert!(left_side.retained_bytes() > 0);
    assert_eq!(left_side.keys_set().len(), 2);

    let merged = left_bm.try_union(&right_bm).expect("compatible union");
    assert_eq!(merged.len(), 3);
    assert_eq!(merged.decode_by_left("k3").as_deref(), Some("v3"));

    let dup_err = PrefixBimap::try_from_pairs(vec![
        ("dup".to_owned(), "1".to_owned()),
        ("dup".to_owned(), "2".to_owned()),
    ])
    .expect_err("duplicate left key");
    assert!(matches!(
        dup_err.error,
        BimapError::LeftConflict {
            first: 0,
            second: 1
        }
    ));
}
