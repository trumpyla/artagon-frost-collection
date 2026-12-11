//! End-to-end parameterized contract conformance suite exercised solely through
//! the supported `frost` (`frost-collections`) public facade (`frost::*` and
//! `frost::prelude::*`).
//!
//! Every test is an explicit `#[test] fn` invoking expression-position contract
//! macros from `frost_test_support` (`C-CONTRACT-HARNESS`) under its minimal
//! feature gate so every profile (`--no-default-features`, `alloc`, `std`,
//! isolated exotic features, and `--all-features`) compiles and verifies cleanly.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

#[cfg(any(
    feature = "alloc",
    feature = "int-set",
    feature = "succinct",
    feature = "prefix",
    feature = "mphf",
))]
use frost::Rejected;
use frost::prelude::*;
use frost_test_support::contracts::ContractScope;
use frost_test_support::trackers::{CountedKey, DropTracked, DropTracker, QueryCounters};
use frost_test_support::{assert_frost_batch, assert_frost_iter, assert_frost_read};

/// Bridge a borrowed-reference batch method (`&mut [Option<&'a T>]`) into
/// `assert_frost_batch!` using owned `Option<T>` slots while preserving both
/// exact length-mismatch panics and zero-write-before-panic verification.
#[cfg(any(
    feature = "alloc",
    feature = "int-set",
    feature = "succinct",
    feature = "interval",
    feature = "mphf",
))]
fn bridge_borrowed_batch<'a, T: Copy>(
    out: &mut [Option<T>],
    sentinel: &'a T,
    f: impl FnOnce(&mut [Option<&'a T>]),
) {
    let mut refs: Vec<Option<&'a T>> = vec![Some(sentinel); out.len()];
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f(&mut refs);
    }));
    match outcome {
        Ok(()) => {
            for (dst, src) in out.iter_mut().zip(refs) {
                *dst = src.copied();
            }
        }
        Err(payload) => {
            for (dst, src) in out.iter_mut().zip(refs) {
                if !src.is_some_and(|r| core::ptr::eq(r, sentinel)) {
                    *dst = None;
                }
            }
            std::panic::resume_unwind(payload);
        }
    }
}

/// Bridge a borrowed-pair batch method (`&mut [Option<(&'a K, &'a V)>]`) into
/// `assert_frost_batch!` while preserving mismatch panics and zero-write checks.
#[cfg(feature = "lpm")]
fn bridge_borrowed_pair_batch<'a, K: Copy, V: Copy>(
    out: &mut [Option<(K, V)>],
    sentinel: (&'a K, &'a V),
    f: impl FnOnce(&mut [Option<(&'a K, &'a V)>]),
) {
    let mut refs: Vec<Option<(&'a K, &'a V)>> = vec![Some(sentinel); out.len()];
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f(&mut refs);
    }));
    match outcome {
        Ok(()) => {
            for (dst, src) in out.iter_mut().zip(refs) {
                *dst = src.map(|(&k, &v)| (k, v));
            }
        }
        Err(payload) => {
            for (dst, src) in out.iter_mut().zip(refs) {
                let intact = src.is_some_and(|(k, v)| {
                    core::ptr::eq(k, sentinel.0) && core::ptr::eq(v, sentinel.1)
                });
                if !intact {
                    *dst = None;
                }
            }
            std::panic::resume_unwind(payload);
        }
    }
}

/// Core-only slice-backed set wrapper verifying default `BatchContains`
/// behavior without `alloc` or `std` features on the facade.
struct CoreSliceSet<'a, K>(&'a [K]);

impl<K: Ord> SetContains<K> for CoreSliceSet<'_, K> {
    fn contains(&self, query: &K) -> bool {
        self.0.binary_search(query).is_ok()
    }
}

impl<K: Ord> BatchContains<K> for CoreSliceSet<'_, K> {}

#[test]
fn facade_core_seal_read_iter_reclaim_and_batch() {
    let scope = ContractScope::new("facade_core_array", "core");
    let fixtures: [(&str, [u32; 4]); 2] =
        [("sorted", [10, 20, 30, 40]), ("unsorted", [40, 10, 30, 20])];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |arr: &[u32; 4]| (*arr).seal(),
        oracle: |arr: &[u32; 4]| arr.to_vec(),
        len: |s: &Frozen<[u32; 4]>| s.as_array().len(),
        trait_len: <Frozen<[u32; 4]> as Len>::len,
        is_empty: |s: &Frozen<[u32; 4]>| s.as_array().is_empty(),
        trait_is_empty: <Frozen<[u32; 4]> as Len>::is_empty,
        observe: |s: &Frozen<[u32; 4]>| Elements::elements(s.as_array()).copied().collect(),
        normalize: |v| v,
    );

    let sealed = [10_u32, 20, 30, 40].seal();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "elements",
        model: &[10_u32, 20, 30, 40],
        make_iter: || Elements::elements(sealed.as_array()).copied(),
        flags: [back, exact, fused],
    );

    frost_test_support::assert_frost_reclaim!(
        scope: scope.clone(),
        fresh: |tracker: &DropTracker| [tracker.track(1_u32), tracker.track(2), tracker.track(3)],
        seal: |raw: [DropTracked<u32>; 3]| raw.freeze_with(Retain),
        reclaim: Frozen::into_inner,
        observe_raw: |raw: &[DropTracked<u32>; 3]| raw.iter().map(|t| *t.value()).collect::<Vec<_>>(),
        observe_sealed: |s: &Frozen<[DropTracked<u32>; 3]>| {
            s.as_array().iter().map(|t| *t.value()).collect::<Vec<_>>()
        },
        identity_raw: |_: &[DropTracked<u32>; 3]| None,
        identity_sealed: |_: &Frozen<[DropTracked<u32>; 3]>| None,
        expected_drops: 3,
    );

    let counters = QueryCounters::default();
    let members = [
        CountedKey::new(10_u32, &counters),
        CountedKey::new(20, &counters),
        CountedKey::new(30, &counters),
    ]
    .seal();
    let view = CoreSliceSet(members.as_array());
    let queries = [
        CountedKey::new(5_u32, &counters),
        CountedKey::new(10, &counters),
        CountedKey::new(25, &counters),
        CountedKey::new(30, &counters),
        CountedKey::new(10, &counters),
    ];
    let expected_members: BTreeSet<u32> = [10, 20, 30].into_iter().collect();

    assert_frost_batch!(
        scope: scope,
        method: "contains_batch",
        receiver: &view,
        queries: &queries,
        scalar: |c: &CoreSliceSet<'_, CountedKey<u32>>, q: &CountedKey<u32>| {
            <CoreSliceSet<'_, CountedKey<u32>> as SetContains<CountedKey<u32>>>::contains(c, q)
        },
        batch: |c: &CoreSliceSet<'_, CountedKey<u32>>, qs: &[CountedKey<u32>], out: &mut [bool]| {
            c.contains_batch(qs, out);
        },
        trait_batch: <CoreSliceSet<'_, CountedKey<u32>> as BatchContains<CountedKey<u32>>>::contains_batch,
        oracle: |_idx: usize, q: &CountedKey<u32>| expected_members.contains(q.value()),
        fresh_slots: |len: usize, pass: usize| vec![pass != 0; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || counters.total(),
    );
}

#[cfg(feature = "alloc")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_ordered_set_map_and_vec_contracts() {
    use std::collections::BTreeMap;

    use frost::adaptive::InlineVec;
    use frost::family::{
        DuplicateElement, FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap,
        MutableOrderedSet, MutableVec, NotSortedUnique,
    };
    use frost::plan::LengthMismatch;
    use frost::profile::{FrozenMap, FrozenSet, Stored};
    use frost_test_support::contracts::TaggedKey;
    use frost_test_support::{
        assert_frost_reclaim, assert_frost_rejected, assert_frost_rep, assert_frost_round_trip,
        assert_frost_set_laws, assert_frost_value,
    };

    type TaggedPair = (
        Vec<TaggedKey<u8, &'static str>>,
        Vec<TaggedKey<u8, &'static str>>,
    );
    const REF_SENTINEL: u64 = 999;

    let scope = ContractScope::new("facade_ordered_set", "alloc");
    let seq17: Vec<u64> = (0_u64..17).map(|i| (i * 7 + 3) % 23).collect();
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![42]),
        ("pair_dup", vec![9, 9]),
        ("triple_rev", vec![30, 10, 20]),
        ("n17_dups", seq17),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| xs.iter().copied().collect::<FrozenSet<u64, Stored>>(),
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: FrozenOrderedSet::len,
        trait_len: <FrozenOrderedSet<u64> as Len>::len,
        is_empty: FrozenOrderedSet::is_empty,
        trait_is_empty: <FrozenOrderedSet<u64> as Len>::is_empty,
        observe: |s: &FrozenOrderedSet<u64>| s.iter().copied().collect(),
        normalize: |v| v,
    );

    let sample: FrozenOrderedSet<u64> = [5_u64, 1, 9, 3, 7].into_iter().collect();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "borrowed_iter",
        model: &[1_u64, 3, 5, 7, 9],
        make_iter: || sample.iter().copied(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        sizes: &[0, 1, 2, 3, 17],
        make_owned_iter: |n: usize, tracker: &DropTracker| {
            let set: FrozenOrderedSet<DropTracked<usize>> =
                (0..n).map(|i| tracker.track(i)).collect();
            set.into_iter()
        },
        flags: [owned_drop],
    );

    let a: FrozenOrderedSet<u64> = [3_u64, 1, 2].into_iter().collect();
    let b: FrozenOrderedSet<u64> = MutableOrderedSet::from_iter([2_u64, 3, 1, 1]).freeze();
    let c: FrozenOrderedSet<u64> = [1_u64, 2, 4].into_iter().collect();
    let asc: Vec<FrozenOrderedSet<u64>> = vec![
        FrozenOrderedSet::default(),
        [1_u64].into_iter().collect(),
        a.clone(),
        c.clone(),
    ];
    assert_frost_value!(
        scope: scope.clone(),
        a: &a,
        equal: &b,
        different: &c,
        ascending: &asc,
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&FrozenOrderedSet::<u64>::default()),
        nonempty: &a,
        check_debug: |is_empty: bool, compact: &str, _pretty: &str| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert_eq!(compact, "{1, 2, 3}");
            }
        },
        flags: [debug],
    );

    assert_frost_round_trip!(
        scope: scope.clone(),
        fresh: || MutableOrderedSet::from_iter([4_u64, 2, 6]),
        freeze: MutableOrderedSet::freeze,
        thaw: FrozenOrderedSet::thaw,
        edit: |m: &mut MutableOrderedSet<u64>| {
            m.insert(5);
            m.remove(&2);
        },
        observe_mut: |m: &MutableOrderedSet<u64>| m.iter().copied().collect::<Vec<_>>(),
        observe_frozen: |f: &FrozenOrderedSet<u64>| f.iter().copied().collect::<Vec<_>>(),
        model: BTreeSet::from([2_u64, 4, 6]),
        model_edit: |model: &mut BTreeSet<u64>| {
            model.insert(5);
            model.remove(&2);
        },
        model_observe: |model: &BTreeSet<u64>| model.iter().copied().collect::<Vec<_>>(),
    );

    assert_frost_set_laws!(
        scope: scope.clone(),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<FrozenOrderedSet<u64>>(),
        project: |s: &FrozenOrderedSet<u64>| s.iter().copied().collect(),
        union: |l: &FrozenOrderedSet<u64>, r: &FrozenOrderedSet<u64>| l.union(r).copied().collect(),
        intersection: |l: &FrozenOrderedSet<u64>, r: &FrozenOrderedSet<u64>| {
            l.intersection(r).copied().collect()
        },
        difference: |l: &FrozenOrderedSet<u64>, r: &FrozenOrderedSet<u64>| {
            l.difference(r).copied().collect()
        },
        symmetric_difference: |l: &FrozenOrderedSet<u64>, r: &FrozenOrderedSet<u64>| {
            l.symmetric_difference(r).copied().collect()
        },
        union_count: FrozenOrderedSet::union_len,
        intersection_count: FrozenOrderedSet::intersection_len,
        difference_count: FrozenOrderedSet::difference_len,
        symmetric_difference_count: FrozenOrderedSet::symmetric_difference_len,
        is_subset: FrozenOrderedSet::is_subset,
        is_superset: FrozenOrderedSet::is_superset,
        is_disjoint: FrozenOrderedSet::is_disjoint,
    );

    // `[SET-REP]` left-representative preservation on union and intersection.
    let rep_cases: [(&str, TaggedPair); 2] = [
        (
            "left_right",
            (
                vec![TaggedKey::new(1, "L1"), TaggedKey::new(2, "L2")],
                vec![TaggedKey::new(2, "R2"), TaggedKey::new(3, "R3")],
            ),
        ),
        (
            "right_left",
            (
                vec![TaggedKey::new(2, "R2"), TaggedKey::new(3, "R3")],
                vec![TaggedKey::new(1, "L1"), TaggedKey::new(2, "L2")],
            ),
        ),
    ];
    assert_frost_rep!(
        scope: scope.clone(),
        step: "ordered_set_union_left_rep",
        cases: &rep_cases,
        unique_classes: true,
        build: |(l, r): &TaggedPair| {
            let ls: FrozenOrderedSet<_> = l.iter().copied().collect();
            let rs: FrozenOrderedSet<_> = r.iter().copied().collect();
            ls.union(&rs).copied().collect::<FrozenOrderedSet<_>>()
        },
        project_tags: |s: &FrozenOrderedSet<TaggedKey<u8, &'static str>>| {
            s.iter().map(|k| (*k.key(), *k.tag())).collect()
        },
        expected_tags: |(l, r): &TaggedPair| {
            let mut map: BTreeMap<u8, &'static str> = BTreeMap::new();
            for k in l {
                map.entry(*k.key()).or_insert(*k.tag());
            }
            for k in r {
                map.entry(*k.key()).or_insert(*k.tag());
            }
            map.into_iter().collect()
        },
        probe: |s: &FrozenOrderedSet<TaggedKey<u8, &'static str>>, class: &u8| {
            s.get(&TaggedKey::new(*class, "")).map(|k| *k.tag())
        },
    );

    // Ordered set batch contract with CountedKey proving zero-query precheck.
    let set_counters = QueryCounters::default();
    let counted_set: FrozenOrderedSet<CountedKey<u64>> = [10_u64, 20, 30]
        .into_iter()
        .map(|k| CountedKey::new(k, &set_counters))
        .collect();
    let set_queries = [
        CountedKey::new(5, &set_counters),
        CountedKey::new(10, &set_counters),
        CountedKey::new(25, &set_counters),
        CountedKey::new(30, &set_counters),
        CountedKey::new(10, &set_counters),
    ];
    let set_oracle: BTreeSet<u64> = [10, 20, 30].into_iter().collect();
    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_batch",
        receiver: &counted_set,
        queries: &set_queries,
        scalar: |c: &FrozenOrderedSet<CountedKey<u64>>, q: &CountedKey<u64>| c.contains(q),
        batch: |c: &FrozenOrderedSet<CountedKey<u64>>, qs: &[CountedKey<u64>], out: &mut [bool]| {
            c.contains_batch(qs, out);
        },
        trait_batch: <FrozenOrderedSet<CountedKey<u64>> as BatchContains<CountedKey<u64>>>::contains_batch,
        oracle: |_idx: usize, q: &CountedKey<u64>| set_oracle.contains(q.value()),
        fresh_slots: |len: usize, pass: usize| vec![pass != 0; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || set_counters.total(),
    );

    // Strict sorted-unique rejection returns `!Clone` tracked input intact.
    assert_frost_rejected!(
        scope: scope,
        step: "try_from_sorted_unique_dup",
        fresh: |tracker: &DropTracker| {
            let input = vec![tracker.track(1_u32), tracker.track(2), tracker.track(2)];
            (input, vec![1_u32, 2, 2])
        },
        try_build: FrozenOrderedSet::try_from_sorted_unique,
        split_error: |rej: Rejected<Vec<DropTracked<u32>>, NotSortedUnique>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &NotSortedUnique| {
            assert_eq!(err.index, 2);
        },
        identities: |input: &Vec<DropTracked<u32>>| input.iter().map(|t| *t.value()).collect(),
        retry: |mut recovered: Vec<DropTracked<u32>>, tracker: &DropTracker| {
            let removed = recovered.pop().expect("duplicate element");
            drop(removed);
            tracker.assert_counts(2, 1);
            let built = FrozenOrderedSet::try_from_sorted_unique(recovered)?;
            assert_eq!(built.len(), 2);
            Ok::<_, Rejected<Vec<DropTracked<u32>>, NotSortedUnique>>(built)
        },
    );

    // Ordered map: first-key/last-value, round-trip, batch ValueRef, and unique rejection.
    let map_scope = ContractScope::new("facade_ordered_map", "alloc");
    let map_rep_cases = [(
        "dup_keys_keep_first_key_last_val",
        vec![
            (TaggedKey::new(1_u8, "K1_first"), 100_u32),
            (TaggedKey::new(2_u8, "K2_first"), 200),
            (TaggedKey::new(1_u8, "K1_second"), 101),
        ],
    )];
    assert_frost_rep!(
        scope: map_scope.clone(),
        step: "first_key_last_value",
        cases: &map_rep_cases,
        unique_classes: true,
        build: |entries: &Vec<(TaggedKey<u8, &'static str>, u32)>| {
            entries
                .iter()
                .copied()
                .collect::<FrozenMap<TaggedKey<u8, &'static str>, u32, Stored>>()
        },
        project_tags: |m: &FrozenOrderedMap<TaggedKey<u8, &'static str>, u32>| {
            m.iter().map(|(k, v)| (*k.key(), (*k.tag(), *v))).collect()
        },
        expected_tags: |_: &Vec<(TaggedKey<u8, &'static str>, u32)>| {
            vec![(1, ("K1_first", 101)), (2, ("K2_first", 200))]
        },
        probe: |m: &FrozenOrderedMap<TaggedKey<u8, &'static str>, u32>, class: &u8| {
            m.get_key_value(&TaggedKey::new(*class, ""))
                .map(|(k, v)| (*k.tag(), *v))
        },
    );

    assert_frost_round_trip!(
        scope: map_scope.clone(),
        fresh: || MutableOrderedMap::from_iter([(1_u32, "a"), (3, "c")]),
        freeze: MutableOrderedMap::freeze,
        thaw: FrozenOrderedMap::thaw,
        edit: |m: &mut MutableOrderedMap<u32, &str>| {
            m.insert(2, "b");
            m.insert(3, "C");
        },
        observe_mut: |m: &MutableOrderedMap<u32, &str>| {
            m.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>()
        },
        observe_frozen: |f: &FrozenOrderedMap<u32, &str>| {
            f.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>()
        },
        model: BTreeMap::from([(1_u32, "a"), (3, "c")]),
        model_edit: |model: &mut BTreeMap<u32, &str>| {
            model.insert(2, "b");
            model.insert(3, "C");
        },
        model_observe: |model: &BTreeMap<u32, &str>| {
            model.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>()
        },
    );

    let map_counters = QueryCounters::default();
    let counted_map: FrozenOrderedMap<CountedKey<u64>, u64> = [(10_u64, 100_u64), (30, 300)]
        .into_iter()
        .map(|(k, v)| (CountedKey::new(k, &map_counters), v))
        .collect();
    let map_queries = [
        CountedKey::new(5, &map_counters),
        CountedKey::new(10, &map_counters),
        CountedKey::new(30, &map_counters),
        CountedKey::new(99, &map_counters),
    ];
    let map_oracle = BTreeMap::from([(10_u64, 100_u64), (30, 300)]);
    assert_frost_batch!(
        scope: map_scope,
        method: "get_batch",
        receiver: &counted_map,
        queries: &map_queries,
        scalar: |m: &FrozenOrderedMap<CountedKey<u64>, u64>, q: &CountedKey<u64>| m.get(q).copied(),
        batch: |m: &FrozenOrderedMap<CountedKey<u64>, u64>,
                qs: &[CountedKey<u64>],
                out: &mut [Option<u64>]| {
            bridge_borrowed_batch(out, &REF_SENTINEL, |refs| m.get_batch(qs, refs));
        },
        trait_batch: |m: &FrozenOrderedMap<CountedKey<u64>, u64>,
                      qs: &[CountedKey<u64>],
                      out: &mut [Option<u64>]| {
            bridge_borrowed_batch(out, &REF_SENTINEL, |refs| {
                <FrozenOrderedMap<CountedKey<u64>, u64> as BatchValueRef<CountedKey<u64>>>::get_batch(
                    m, qs, refs,
                );
            });
        },
        oracle: |_idx: usize, q: &CountedKey<u64>| map_oracle.get(q.value()).copied(),
        fresh_slots: |len: usize, pass: usize| vec![Some(if pass == 0 { 777 } else { 888 }); len],
        snapshot_slot: |slot: &Option<u64>| *slot,
        project_out: |slot: &Option<u64>| *slot,
        query_count: || map_counters.total(),
    );

    // FrozenVec / MutableVec / InlineVec reclaim, round-trip, and ExactLen rejection.
    let vec_scope = ContractScope::new("facade_vec_inline", "alloc");
    assert_frost_reclaim!(
        scope: vec_scope.clone(),
        fresh: |tracker: &DropTracker| {
            vec![tracker.track(10_u32), tracker.track(20), tracker.track(30)]
        },
        seal: FrozenVec::from,
        reclaim: FrozenVec::into_vec,
        observe_raw: |v: &Vec<DropTracked<u32>>| v.iter().map(|t| *t.value()).collect::<Vec<_>>(),
        observe_sealed: |f: &FrozenVec<DropTracked<u32>>| {
            f.iter().map(|t| *t.value()).collect::<Vec<_>>()
        },
        identity_raw: |v: &Vec<DropTracked<u32>>| Some(v.as_ptr() as usize),
        identity_sealed: |f: &FrozenVec<DropTracked<u32>>| Some(f.as_slice().as_ptr() as usize),
        expected_drops: 3,
    );

    assert_frost_rejected!(
        scope: vec_scope.clone(),
        step: "exact_len_mismatch",
        fresh: |tracker: &DropTracker| {
            (vec![tracker.track(1_u32), tracker.track(2)], vec![1_u32, 2])
        },
        try_build: |v: Vec<DropTracked<u32>>| v.try_freeze_with(ExactLen::<3>),
        split_error: |rej: Rejected<Vec<DropTracked<u32>>, LengthMismatch>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &LengthMismatch| {
            assert_eq!((err.expected, err.actual), (3, 2));
        },
        identities: |v: &Vec<DropTracked<u32>>| v.iter().map(|t| *t.value()).collect(),
        retry: |recovered: Vec<DropTracked<u32>>, _tracker: &DropTracker| {
            let built = recovered.try_freeze_with(ExactLen::<2>)?;
            assert_eq!(built.as_array().len(), 2);
            let _ = DuplicateElement::new(0_u8);
            Ok::<_, Rejected<Vec<DropTracked<u32>>, LengthMismatch>>(built)
        },
    );

    // InlineVec round-trip across inline -> spilled -> thawed -> refrozen.
    assert_frost_round_trip!(
        scope: vec_scope,
        fresh: || InlineVec::<u32, 2>::from_iter([10_u32, 20]),
        freeze: InlineVec::freeze,
        thaw: |f: InlineFrozenVec<u32, 2>| f.thaw(),
        edit: |m: &mut InlineVec<u32, 2>| {
            m.push(30);
        },
        observe_mut: |m: &InlineVec<u32, 2>| m.as_slice().to_vec(),
        observe_frozen: |f: &InlineFrozenVec<u32, 2>| f.as_slice().to_vec(),
        model: vec![10_u32, 20],
        model_edit: |model: &mut Vec<u32>| model.push(30),
        model_observe: |model: &Vec<u32>| model.clone(),
    );
    let mut mv = MutableVec::new();
    mv.push(1_u32);
    assert_eq!(mv.freeze().as_slice(), &[1]);
}

#[cfg(feature = "std")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_hash_set_map_and_adaptive_contracts() {
    use std::collections::BTreeMap;

    use frost::adaptive::{AdaptiveHash, AdaptiveHashMap, AdaptiveOrdered, AdaptiveOrderedMap};
    use frost::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};
    use frost::profile::{FrozenMap, FrozenSet, Hashed};
    use frost_test_support::contracts::{DeterministicBuildHasher, TaggedKey};
    use frost_test_support::{
        assert_frost_rep, assert_frost_round_trip, assert_frost_set_laws, assert_frost_value,
    };

    type DetSet<K> = FrozenHashSet<K, DeterministicBuildHasher>;
    type DetMutSet<K> = MutableHashSet<K, DeterministicBuildHasher>;
    type DetMap<K, V> = FrozenHashMap<K, V, DeterministicBuildHasher>;
    type TaggedPair = (
        Vec<TaggedKey<u8, &'static str>>,
        Vec<TaggedKey<u8, &'static str>>,
    );
    const HASH_SENTINEL: u64 = 333;

    let scope = ContractScope::new("facade_hash_set", "std");
    let seq17: Vec<u64> = (0_u64..17).map(|i| (i * 5 + 1) % 19).collect();
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![7]),
        ("pair_dup", vec![4, 4]),
        ("triple", vec![9, 1, 5]),
        ("n17_dups", seq17),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| {
            let mut m = DetMutSet::with_hasher(DeterministicBuildHasher::new(0x1234));
            m.extend(xs.iter().copied());
            m.freeze()
        },
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: DetSet::len,
        trait_len: <DetSet<u64> as Len>::len,
        is_empty: DetSet::is_empty,
        trait_is_empty: <DetSet<u64> as Len>::is_empty,
        observe: |s: &DetSet<u64>| s.iter().copied().collect(),
        normalize: |mut v: Vec<u64>| {
            v.sort_unstable();
            v
        },
    );

    let sample: FrozenSet<u64, Hashed> = [10_u64, 20, 30, 40].into_iter().collect();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "unordered_iter",
        model: &[10_u64, 20, 30, 40],
        make_iter: || sample.iter().copied(),
        flags: [unordered, exact, fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        sizes: &[0, 1, 2, 3, 17],
        make_owned_iter: |n: usize, tracker: &DropTracker| {
            let set: FrozenHashSet<DropTracked<usize>> = (0..n).map(|i| tracker.track(i)).collect();
            set.into_iter()
        },
        flags: [owned_drop],
    );

    assert_frost_round_trip!(
        scope: scope.clone(),
        fresh: || MutableHashSet::from_iter([1_u64, 3, 5]),
        freeze: MutableHashSet::freeze,
        thaw: FrozenHashSet::thaw,
        edit: |m: &mut MutableHashSet<u64>| {
            m.insert(7);
            m.remove(&3);
        },
        observe_mut: |m: &MutableHashSet<u64>| {
            let mut v: Vec<_> = m.iter().copied().collect();
            v.sort_unstable();
            v
        },
        observe_frozen: |f: &FrozenHashSet<u64>| {
            let mut v: Vec<_> = f.iter().copied().collect();
            v.sort_unstable();
            v
        },
        model: BTreeSet::from([1_u64, 3, 5]),
        model_edit: |model: &mut BTreeSet<u64>| {
            model.insert(7);
            model.remove(&3);
        },
        model_observe: |model: &BTreeSet<u64>| model.iter().copied().collect::<Vec<_>>(),
    );

    assert_frost_set_laws!(
        scope: scope.clone(),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<FrozenHashSet<u64>>(),
        project: |s: &FrozenHashSet<u64>| {
            let mut v: Vec<_> = s.iter().copied().collect();
            v.sort_unstable();
            v
        },
        union: |l: &FrozenHashSet<u64>, r: &FrozenHashSet<u64>| l.union(r).copied().collect(),
        intersection: |l: &FrozenHashSet<u64>, r: &FrozenHashSet<u64>| {
            l.intersection(r).copied().collect()
        },
        difference: |l: &FrozenHashSet<u64>, r: &FrozenHashSet<u64>| {
            l.difference(r).copied().collect()
        },
        symmetric_difference: |l: &FrozenHashSet<u64>, r: &FrozenHashSet<u64>| {
            l.symmetric_difference(r).copied().collect()
        },
        union_count: FrozenHashSet::union_len,
        intersection_count: FrozenHashSet::intersection_len,
        difference_count: FrozenHashSet::difference_len,
        symmetric_difference_count: FrozenHashSet::symmetric_difference_len,
        is_subset: FrozenHashSet::is_subset,
        is_superset: FrozenHashSet::is_superset,
        is_disjoint: FrozenHashSet::is_disjoint,
    );

    let rep_cases = [(
        "left_wins_on_intersection",
        (
            vec![TaggedKey::new(1_u8, "L1"), TaggedKey::new(2, "L2")],
            vec![TaggedKey::new(2_u8, "R2"), TaggedKey::new(3, "R3")],
        ),
    )];
    assert_frost_rep!(
        scope: scope.clone(),
        step: "hash_set_intersection_left_rep",
        cases: &rep_cases,
        unique_classes: true,
        build: |(l, r): &TaggedPair| {
            let ls: FrozenHashSet<_> = l.iter().copied().collect();
            let rs: FrozenHashSet<_> = r.iter().copied().collect();
            ls.intersection(&rs).copied().collect::<FrozenHashSet<_>>()
        },
        project_tags: |s: &FrozenHashSet<TaggedKey<u8, &'static str>>| {
            let mut v: Vec<_> = s.iter().map(|k| (*k.key(), *k.tag())).collect();
            v.sort_unstable();
            v
        },
        expected_tags: |_: &TaggedPair| {
            vec![(2, "L2")]
        },
        probe: |s: &FrozenHashSet<TaggedKey<u8, &'static str>>, class: &u8| {
            s.get(&TaggedKey::new(*class, "")).map(|k| *k.tag())
        },
    );

    // HashMap + AdaptiveHashMap + AdaptiveOrderedMap value, batch, and round-trip contracts.
    let map_scope = ContractScope::new("facade_hash_map", "std");
    let mut m1 = MutableHashMap::with_hasher(DeterministicBuildHasher::new(1));
    m1.insert(1_u32, 10_u32);
    m1.insert(2, 20);
    let f1: DetMap<u32, u32> = m1.freeze();
    let mut m2 = MutableHashMap::with_hasher(DeterministicBuildHasher::new(1));
    m2.insert(2_u32, 20_u32);
    m2.insert(1, 10);
    let f2: DetMap<u32, u32> = m2.freeze();
    let mut m3 = MutableHashMap::with_hasher(DeterministicBuildHasher::new(1));
    m3.insert(1_u32, 99_u32);
    let f3: DetMap<u32, u32> = m3.freeze();
    assert_frost_value!(
        scope: map_scope.clone(),
        a: &f1,
        equal: &f2,
        different: &f3,
        flags: [eq],
    );

    let counters = QueryCounters::default();
    let cmap: FrozenMap<CountedKey<u64>, u64, Hashed> = [(1_u64, 11_u64), (2, 22)]
        .into_iter()
        .map(|(k, v)| (CountedKey::new(k, &counters), v))
        .collect();
    let cqueries = [
        CountedKey::new(1, &counters),
        CountedKey::new(9, &counters),
        CountedKey::new(2, &counters),
        CountedKey::new(1, &counters),
    ];
    let coracle = BTreeMap::from([(1_u64, 11_u64), (2, 22)]);
    assert_frost_batch!(
        scope: map_scope.clone(),
        method: "get_batch",
        receiver: &cmap,
        queries: &cqueries,
        scalar: |m: &FrozenHashMap<CountedKey<u64>, u64>, q: &CountedKey<u64>| m.get(q).copied(),
        batch: |m: &FrozenHashMap<CountedKey<u64>, u64>,
                qs: &[CountedKey<u64>],
                out: &mut [Option<u64>]| {
            bridge_borrowed_batch(out, &HASH_SENTINEL, |refs| m.get_batch(qs, refs));
        },
        trait_batch: |m: &FrozenHashMap<CountedKey<u64>, u64>,
                      qs: &[CountedKey<u64>],
                      out: &mut [Option<u64>]| {
            bridge_borrowed_batch(out, &HASH_SENTINEL, |refs| {
                <FrozenHashMap<CountedKey<u64>, u64> as BatchValueRef<CountedKey<u64>>>::get_batch(
                    m, qs, refs,
                );
            });
        },
        oracle: |_idx: usize, q: &CountedKey<u64>| coracle.get(q.value()).copied(),
        fresh_slots: |len: usize, pass: usize| vec![Some(if pass == 0 { 111 } else { 222 }); len],
        snapshot_slot: |slot: &Option<u64>| *slot,
        project_out: |slot: &Option<u64>| *slot,
        query_count: || counters.total(),
    );

    assert_frost_round_trip!(
        scope: ContractScope::new("facade_adaptive_hash", "std"),
        fresh: || {
            let mut m = AdaptiveHashMap::with_policy(AdaptiveHash::linear_up_to(2));
            m.insert(1_u32, "one");
            m.insert(2, "two");
            m
        },
        freeze: AdaptiveHashMap::freeze,
        thaw: |f| f.thaw_with(AdaptiveHash::linear_up_to(2)),
        edit: |m| {
            m.insert(3, "three");
        },
        observe_mut: |m| {
            let mut v: Vec<_> = m.iter().map(|(&k, &v)| (k, v)).collect();
            v.sort_unstable();
            v
        },
        observe_frozen: |f| {
            let mut v: Vec<_> = f.iter().map(|(&k, &v)| (k, v)).collect();
            v.sort_unstable();
            v
        },
        model: BTreeMap::from([(1_u32, "one"), (2, "two")]),
        model_edit: |model| {
            model.insert(3, "three");
        },
        model_observe: |model| model.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
    );

    assert_frost_round_trip!(
        scope: ContractScope::new("facade_adaptive_ordered", "std"),
        fresh: || {
            let mut m = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(2));
            m.insert(3_u32, "c");
            m.insert(1, "a");
            m
        },
        freeze: AdaptiveOrderedMap::freeze,
        thaw: |f| AdaptiveOrderedMap::from_frozen(f, AdaptiveOrdered::sorted_up_to(2)),
        edit: |m| {
            m.insert(2, "b");
        },
        observe_mut: |m| m.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
        observe_frozen: |f| f.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
        model: BTreeMap::from([(1_u32, "a"), (3, "c")]),
        model_edit: |model| {
            model.insert(2, "b");
        },
        model_observe: |model| model.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
    );
}

#[cfg(feature = "int-set")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_int_collections_contracts() {
    use std::collections::BTreeMap;

    use frost::integer::{
        FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap,
        IntRankedPolicy, IntSetError, IntSetPolicy,
    };
    use frost_test_support::{assert_frost_rejected, assert_frost_set_laws, assert_frost_value};

    const INT_SENTINEL: u64 = 77;

    let scope = ContractScope::new("facade_int_set", "int-set");
    let seq17: Vec<u64> = (0_u64..17).map(|i| i * 37 + 5).collect();
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![u64::MAX]),
        ("extremes", vec![u64::MAX, u64::MIN, u64::MIN]),
        ("triple", vec![100, 1, 50]),
        ("n17", seq17),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| FrozenIntSet::try_from_iter(xs.iter().copied(), IntSetPolicy::auto()).unwrap(),
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: |s: &FrozenIntSet<u64>| usize::try_from(s.cardinality()).unwrap(),
        trait_len: |s: &FrozenIntSet<u64>| usize::try_from(<FrozenIntSet<u64> as Cardinality>::cardinality(s)).unwrap(),
        is_empty: FrozenIntSet::is_empty,
        trait_is_empty: |s: &FrozenIntSet<u64>| <FrozenIntSet<u64> as Cardinality>::cardinality(s) == 0,
        observe: |s: &FrozenIntSet<u64>| s.iter().collect(),
        normalize: |v| v,
    );

    let signed: FrozenIntSet<i64> =
        FrozenIntSet::try_from_iter([i64::MAX, 0, i64::MIN, -1], IntSetPolicy::sorted()).unwrap();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "signed_extremes_iter",
        model: &[i64::MIN, -1, 0, i64::MAX],
        make_iter: || signed.iter(),
        flags: [fused],
    );

    // Cross-policy equality & hash invariance across sorted, dense, chunked, and roaring.
    let sorted = FrozenIntSet::try_from_iter([2_u32, 65, 130], IntSetPolicy::sorted()).unwrap();
    let dense = FrozenIntSet::try_from_iter([130_u32, 2, 65], IntSetPolicy::dense()).unwrap();
    let chunked = FrozenIntSet::try_from_iter([65_u32, 130, 2], IntSetPolicy::chunked()).unwrap();
    let roaring = FrozenIntSet::try_from_iter([2_u32, 65, 130], IntSetPolicy::roaring()).unwrap();
    let diff = FrozenIntSet::try_from_iter([2_u32, 65, 131], IntSetPolicy::sorted()).unwrap();
    assert_eq!(sorted, chunked);
    assert_eq!(sorted, roaring);
    assert_frost_value!(
        scope: scope.clone(),
        a: &sorted,
        equal: &dense,
        different: &diff,
        ascending: &[
            FrozenIntSet::<u32>::new(),
            FrozenIntSet::try_from_iter([2_u32], IntSetPolicy::sorted()).unwrap(),
            sorted.clone(),
            diff.clone(),
        ],
        flags: [eq, hash, ord],
    );

    assert_frost_set_laws!(
        scope: scope.clone(),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| FrozenIntSet::try_from_iter(xs.iter().copied(), IntSetPolicy::auto()).unwrap(),
        project: |s: &FrozenIntSet<u64>| s.iter().collect(),
        union: FrozenIntSet::union,
        intersection: FrozenIntSet::intersection,
        difference: FrozenIntSet::difference,
        symmetric_difference: FrozenIntSet::symmetric_difference,
        union_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.union_len(r)).unwrap(),
        intersection_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.intersection_len(r)).unwrap(),
        difference_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.difference_len(r)).unwrap(),
        symmetric_difference_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.symmetric_difference_len(r)).unwrap(),
        is_subset: FrozenIntSet::is_subset,
        is_superset: FrozenIntSet::is_superset,
        is_disjoint: FrozenIntSet::is_disjoint,
    );

    // FrozenIntBag batch contains.
    let bag = FrozenIntBag::try_from_counts(vec![(2_u32, 1_u64), (65, 2), (130, 3)]).unwrap();
    let set_queries = [1_u32, 2, 65, 99, 130];
    let set_oracle = BTreeSet::from([2_u32, 65, 130]);
    assert_frost_batch!(
        scope: scope,
        method: "contains_batch",
        receiver: &bag,
        queries: &set_queries,
        scalar: FrozenIntBag::contains,
        batch: |b: &FrozenIntBag<u32>, qs: &[u32], out: &mut [bool]| b.contains_batch(qs, out),
        trait_batch: <FrozenIntBag<u32> as BatchContains<u32>>::contains_batch,
        oracle: |_idx: usize, q: &u32| set_oracle.contains(q),
        fresh_slots: |len: usize, pass: usize| vec![pass != 0; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || 0,
    );
    assert_eq!((bag.count(&2), bag.count(&65), bag.count(&9)), (1, 2, 0));

    // FrozenIntMap batch ValueRef & `!Clone` budget rejection recovery.
    let imap_scope = ContractScope::new("facade_int_map", "int-set");
    let imap = FrozenIntMap::try_from_entries(vec![(10_u32, 100_u64), (30, 300)]).unwrap();
    let imap_oracle = BTreeMap::from([(10_u32, 100_u64), (30, 300)]);
    assert_frost_batch!(
        scope: imap_scope.clone(),
        method: "get_batch",
        receiver: &imap,
        queries: &[5_u32, 10, 20, 30],
        scalar: |m: &FrozenIntMap<u32, u64>, q: &u32| m.get(q).copied(),
        batch: |m: &FrozenIntMap<u32, u64>, qs: &[u32], out: &mut [Option<u64>]| {
            bridge_borrowed_batch(out, &INT_SENTINEL, |refs| m.get_batch(qs, refs));
        },
        trait_batch: |m: &FrozenIntMap<u32, u64>, qs: &[u32], out: &mut [Option<u64>]| {
            bridge_borrowed_batch(out, &INT_SENTINEL, |refs| {
                <FrozenIntMap<u32, u64> as BatchValueRef<u32>>::get_batch(m, qs, refs);
            });
        },
        oracle: |_idx: usize, q: &u32| imap_oracle.get(q).copied(),
        fresh_slots: |len: usize, pass: usize| vec![Some(if pass == 0 { 55 } else { 66 }); len],
        snapshot_slot: |slot: &Option<u64>| *slot,
        project_out: |slot: &Option<u64>| *slot,
        query_count: || 0,
    );

    assert_frost_rejected!(
        scope: imap_scope,
        step: "int_map_budget_exceeded_non_clone",
        fresh: |tracker: &DropTracker| {
            (
                vec![(1_u32, tracker.track(10_u32)), (2, tracker.track(20))],
                vec![(1_u32, 10_u32), (2, 20)],
            )
        },
        try_build: |entries: Vec<(u32, DropTracked<u32>)>| {
            FrozenIntMap::try_from_entries_with_policy(
                entries,
                IntRankedPolicy::sorted().with_total_budget(0),
            )
        },
        split_error: |rej: Rejected<Vec<(u32, DropTracked<u32>)>, IntSetError>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &IntSetError| {
            assert!(matches!(err, IntSetError::BudgetExceeded { .. }));
        },
        identities: |entries: &Vec<(u32, DropTracked<u32>)>| {
            entries.iter().map(|(k, v)| (*k, *v.value())).collect()
        },
        retry: |recovered: Vec<(u32, DropTracked<u32>)>, _tracker: &DropTracker| {
            let built = FrozenIntMap::try_from_entries(recovered)?;
            assert_eq!(built.get(&2).map(|t| *t.value()), Some(20));
            Ok::<_, Rejected<Vec<(u32, DropTracked<u32>)>, IntSetError>>(built)
        },
    );

    // FrozenIntMultimap and FrozenIntSetMultimap through facade.
    let mm = FrozenIntMultimap::try_from_entries(vec![(1_u32, 9_u8), (1, 4), (1, 9)]).unwrap();
    assert_eq!(mm.get_values(&1), &[9, 4, 9]);
    let smm = FrozenIntSetMultimap::try_from_entries(vec![(1_u32, 9_u8), (1, 4), (1, 9)]).unwrap();
    assert_eq!(smm.get_values(&1), &[4, 9]);
}

#[cfg(feature = "succinct")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_succinct_elias_fano_and_rank_select_contracts() {
    use std::collections::BTreeMap;

    use frost::succinct::{
        EliasFanoError, FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet,
    };
    use frost_test_support::contracts::exotic::RANK_SELECT_BOUNDARY_LENS;
    use frost_test_support::{
        assert_frost_queries, assert_frost_rejected, assert_frost_value, assert_rank_select,
    };

    const EF_SENTINEL: u32 = 92;

    let scope = ContractScope::new("facade_elias_fano", "succinct");
    let seq17: Vec<u64> = (0_u64..17).map(|i| i * 19 + 11).collect();
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![7]),
        ("pair", vec![50, 10]),
        ("triple_dup", vec![30, 10, 20, 10]),
        ("n17", seq17),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| FrozenEliasFanoSet::try_from_iter(xs.iter().copied()).unwrap(),
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: FrozenEliasFanoSet::len,
        trait_len: <FrozenEliasFanoSet<u64> as Len>::len,
        is_empty: FrozenEliasFanoSet::is_empty,
        trait_is_empty: <FrozenEliasFanoSet<u64> as Len>::is_empty,
        observe: |s: &FrozenEliasFanoSet<u64>| s.iter().collect(),
        normalize: |v| v,
    );

    let ef = FrozenEliasFanoSet::try_from_iter([10_u64, 25, 40, 100]).unwrap();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "ef_iter",
        model: &[10_u64, 25, 40, 100],
        make_iter: || ef.iter(),
        flags: [exact, fused],
    );

    let ef_same = FrozenEliasFanoSet::try_from_sorted_unique(vec![10_u64, 25, 40, 100]).unwrap();
    let ef_diff = FrozenEliasFanoSet::try_from_iter([10_u64, 25, 41, 100]).unwrap();
    assert_frost_value!(
        scope: scope.clone(),
        a: &ef,
        equal: &ef_same,
        different: &ef_diff,
        ascending: &[
            FrozenEliasFanoSet::new(),
            FrozenEliasFanoSet::try_from_iter([10_u64]).unwrap(),
            ef.clone(),
            ef_diff.clone(),
        ],
        flags: [eq, hash, ord],
    );

    // Rank/select/next_geq/prev_leq queries against sorted Vec oracle.
    let q_fixtures = [
        ("empty", vec![]),
        ("spaced", vec![5_u64, 17, 64, 129, 1024]),
    ];
    assert_frost_queries!(
        scope: scope.clone(),
        step: "rank_pred_succ",
        fixtures: &q_fixtures,
        build: |xs: &Vec<u64>| FrozenEliasFanoSet::try_from_iter(xs.iter().copied()).unwrap(),
        queries: |_: &Vec<u64>| vec![0_u64, 5, 6, 17, 63, 64, 65, 1024, 2000],
        query: |s: &FrozenEliasFanoSet<u64>, q: &u64| {
            (s.contains(q), s.rank(q), s.next_geq(q), s.prev_leq(q))
        },
        trait_query: |s: &FrozenEliasFanoSet<u64>, q: &u64| {
            (
                <FrozenEliasFanoSet<u64> as SetContains<u64>>::contains(s, q),
                <FrozenEliasFanoSet<u64> as RankSelect<u64>>::rank(s, q),
                s.next_geq(q),
                s.prev_leq(q),
            )
        },
        model: |xs: &Vec<u64>, q: &u64| {
            let contains = xs.binary_search(q).is_ok();
            let rank = xs.partition_point(|x| x < q);
            let next_geq = xs.get(rank).copied();
            let prev_leq = xs.iter().rev().find(|&&x| x <= *q).copied();
            (contains, rank, next_geq, prev_leq)
        },
        relation: |_q, obs, exp| {
            if obs == exp {
                Ok(())
            } else {
                Err(format!("observed {obs:?} != expected {exp:?}"))
            }
        },
    );

    // FrozenEliasFanoMap batch ValueRef and strict sorted-unique rejection.
    let ef_map = FrozenEliasFanoMap::try_from_iter([(10_u64, 1_u32), (40, 4)]).unwrap();
    let ef_map_oracle = BTreeMap::from([(10_u64, 1_u32), (40, 4)]);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_batch",
        receiver: &ef_map,
        queries: &[5_u64, 10, 25, 40],
        scalar: |m: &FrozenEliasFanoMap<u64, u32>, q: &u64| m.get(q).copied(),
        batch: |m: &FrozenEliasFanoMap<u64, u32>, qs: &[u64], out: &mut [Option<u32>]| {
            bridge_borrowed_batch(out, &EF_SENTINEL, |refs| m.get_batch(qs, refs));
        },
        trait_batch: |m: &FrozenEliasFanoMap<u64, u32>, qs: &[u64], out: &mut [Option<u32>]| {
            bridge_borrowed_batch(out, &EF_SENTINEL, |refs| {
                <FrozenEliasFanoMap<u64, u32> as BatchValueRef<u64>>::get_batch(m, qs, refs);
            });
        },
        oracle: |_idx: usize, q: &u64| ef_map_oracle.get(q).copied(),
        fresh_slots: |len: usize, pass: usize| vec![Some(if pass == 0 { 90 } else { 91 }); len],
        snapshot_slot: |slot: &Option<u32>| *slot,
        project_out: |slot: &Option<u32>| *slot,
        query_count: || 0,
    );

    assert_frost_rejected!(
        scope: scope,
        step: "ef_map_unsorted_non_clone",
        fresh: |tracker: &DropTracker| {
            (
                vec![(20_u64, tracker.track(2_u32)), (10, tracker.track(1))],
                vec![(20_u64, 2_u32), (10, 1)],
            )
        },
        try_build: FrozenEliasFanoMap::try_from_sorted_unique,
        split_error: |rej: Rejected<Vec<(u64, DropTracked<u32>)>, EliasFanoError>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &EliasFanoError| {
            assert!(matches!(err, EliasFanoError::NotSortedUnique { index: 1 }));
        },
        identities: |entries: &Vec<(u64, DropTracked<u32>)>| {
            entries.iter().map(|(k, v)| (*k, *v.value())).collect()
        },
        retry: |mut recovered: Vec<(u64, DropTracked<u32>)>, _tracker: &DropTracker| {
            recovered.sort_by_key(|(k, _)| *k);
            let built = FrozenEliasFanoMap::try_from_sorted_unique(recovered)?;
            assert_eq!(built.len(), 2);
            Ok::<_, Rejected<Vec<(u64, DropTracked<u32>)>, EliasFanoError>>(built)
        },
    );

    // FrozenRankSelectBitSet across word (64) and superblock (512) boundaries.
    let rs_fixtures: Vec<(&str, Vec<bool>)> = RANK_SELECT_BOUNDARY_LENS
        .iter()
        .map(|&len| {
            let bits = (0..len)
                .map(|i| i == 0 || i + 1 == len || i % 13 == 0 || i % 64 == 63)
                .collect();
            let label = match len {
                0 => "len_0",
                1 => "len_1",
                63 => "len_63",
                64 => "len_64",
                65 => "len_65",
                511 => "len_511",
                512 => "len_512",
                _ => "len_513",
            };
            (label, bits)
        })
        .collect();
    assert_rank_select!(
        scope: ContractScope::new("facade_rank_select", "succinct"),
        fixtures: &rs_fixtures,
        build: |bits: &[bool]| {
            let ones: Vec<usize> = bits
                .iter()
                .enumerate()
                .filter_map(|(i, &b)| b.then_some(i))
                .collect();
            FrozenRankSelectBitSet::try_from_ones(bits.len(), ones).unwrap()
        },
        universe_len: FrozenRankSelectBitSet::universe_len,
        ones_count: FrozenRankSelectBitSet::cardinality,
        rank1: FrozenRankSelectBitSet::rank1,
        rank0: FrozenRankSelectBitSet::rank0,
        select1: FrozenRankSelectBitSet::select1,
        select0: FrozenRankSelectBitSet::select0,
    );
}

#[cfg(feature = "interval")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_interval_set_map_and_tree_contracts() {
    use frost::interval::{
        DisjointError, FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree, Interval,
        IntervalMap, IntervalSet, IntervalTree,
    };
    use frost_test_support::{
        assert_frost_queries, assert_frost_rejected, assert_frost_round_trip,
        assert_frost_set_laws, assert_interval,
    };

    const IV_SENTINEL: u16 = 702;

    let domain: Vec<u8> = (0..=20).collect();
    let set_scope = ContractScope::new("facade_interval_set", "interval");

    // Coalescing adjacent intervals `[2..=5]` and `[6..=8]` into 1 segment plus `[12..=14]`.
    let iset = FrozenIntervalSet::from_intervals([2_u8..=5, 6..=8, 12..=14]);
    let iset_oracle: BTreeSet<u8> = (2..=8).chain(12..=14).collect();
    assert_interval!(
        scope: set_scope.clone(),
        step: "coalesced_segments",
        collection: &iset,
        domain_points: &domain,
        expected_segments: 2,
        observe_point: FrozenIntervalSet::contains,
        oracle_point: |pt: &u8| iset_oracle.contains(pt),
        segment_count: FrozenIntervalSet::interval_count,
    );

    assert_frost_round_trip!(
        scope: set_scope.clone(),
        fresh: || IntervalSet::from_iter((2_u8..=4).chain(10..=12)),
        freeze: |m: IntervalSet<u8>| m.freeze(),
        thaw: IntervalSet::from,
        edit: |m: &mut IntervalSet<u8>| {
            m.extend(5_u8..=9);
        },
        observe_mut: |m: &IntervalSet<u8>| domain.iter().filter(|p| m.contains(p)).copied().collect::<Vec<_>>(),
        observe_frozen: |f: &FrozenIntervalSet<u8>| domain.iter().filter(|p| f.contains(p)).copied().collect::<Vec<_>>(),
        model: (2_u8..=4).chain(10..=12).collect::<BTreeSet<_>>(),
        model_edit: |model: &mut BTreeSet<u8>| model.extend(5_u8..=9),
        model_observe: |model: &BTreeSet<u8>| model.iter().copied().collect::<Vec<_>>(),
    );

    assert_frost_set_laws!(
        scope: set_scope.clone(),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| FrozenIntervalSet::from_intervals(xs.iter().map(|&x| x..=x)),
        project: |s: &FrozenIntervalSet<u64>| {
            (0_u64..=60).filter(|x| s.contains(x)).collect()
        },
        union: FrozenIntervalSet::union,
        intersection: FrozenIntervalSet::intersection,
        difference: FrozenIntervalSet::difference,
        symmetric_difference: FrozenIntervalSet::symmetric_difference,
        union_count: |l: &FrozenIntervalSet<u64>, r: &FrozenIntervalSet<u64>| usize::try_from(l.union(r).count()).unwrap(),
        intersection_count: |l: &FrozenIntervalSet<u64>, r: &FrozenIntervalSet<u64>| usize::try_from(l.intersection(r).count()).unwrap(),
        difference_count: |l: &FrozenIntervalSet<u64>, r: &FrozenIntervalSet<u64>| usize::try_from(l.difference(r).count()).unwrap(),
        symmetric_difference_count: |l: &FrozenIntervalSet<u64>, r: &FrozenIntervalSet<u64>| usize::try_from(l.symmetric_difference(r).count()).unwrap(),
        is_subset: FrozenIntervalSet::is_subset,
        is_superset: FrozenIntervalSet::is_superset,
        is_disjoint: FrozenIntervalSet::is_disjoint,
    );

    // IntervalMap pointwise coalescing + batch ValueRef + `!Clone` overlap rejection.
    let imap_scope = ContractScope::new("facade_interval_map", "interval");
    let imap: FrozenIntervalMap<u8, u16> = [(1_u8..=3, 10_u16), (4..=6, 10), (10..=12, 20)]
        .into_iter()
        .collect();
    assert_interval!(
        scope: imap_scope.clone(),
        step: "coalesced_equal_values",
        collection: &imap,
        domain_points: &domain,
        expected_segments: 2,
        observe_point: |m: &FrozenIntervalMap<u8, u16>, pt: &u8| m.get(pt).copied(),
        oracle_point: |pt: &u8| match *pt {
            1..=6 => Some(10),
            10..=12 => Some(20),
            _ => None,
        },
        segment_count: FrozenIntervalMap::entry_count,
    );

    let mut mut_imap = IntervalMap::empty();
    mut_imap.insert(1_u8..=3, 10_u16);
    assert_eq!(mut_imap.freeze().get(&2), Some(&10));

    assert_frost_batch!(
        scope: imap_scope.clone(),
        method: "get_batch",
        receiver: &imap,
        queries: &[0_u8, 3, 7, 11],
        scalar: |m: &FrozenIntervalMap<u8, u16>, q: &u8| m.get(q).copied(),
        batch: |m: &FrozenIntervalMap<u8, u16>, qs: &[u8], out: &mut [Option<u16>]| {
            bridge_borrowed_batch(out, &IV_SENTINEL, |refs| m.get_batch(qs, refs));
        },
        trait_batch: |m: &FrozenIntervalMap<u8, u16>, qs: &[u8], out: &mut [Option<u16>]| {
            bridge_borrowed_batch(out, &IV_SENTINEL, |refs| {
                <FrozenIntervalMap<u8, u16> as BatchValueRef<u8>>::get_batch(m, qs, refs);
            });
        },
        oracle: |_idx: usize, q: &u8| match *q {
            1..=6 => Some(10),
            10..=12 => Some(20),
            _ => None,
        },
        fresh_slots: |len: usize, pass: usize| vec![Some(if pass == 0 { 700 } else { 701 }); len],
        snapshot_slot: |slot: &Option<u16>| *slot,
        project_out: |slot: &Option<u16>| *slot,
        query_count: || 0,
    );

    assert_frost_rejected!(
        scope: imap_scope,
        step: "overlap_rejected_non_clone",
        fresh: |tracker: &DropTracker| {
            let input = vec![
                (Interval::closed(1_u8, 5), tracker.track(10_u32)),
                (Interval::closed(4_u8, 8), tracker.track(20_u32)),
            ];
            (input, vec![10_u32, 20])
        },
        try_build: FrozenIntervalMap::try_from_disjoint,
        split_error: |rej: DisjointError<u8, DropTracked<u32>>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err| {
            assert_eq!(err.interval, Interval::closed(4_u8, 5));
        },
        identities: |entries: &Vec<(Interval<u8>, DropTracked<u32>)>| {
            entries.iter().map(|(_, v)| *v.value()).collect()
        },
        retry: |mut recovered: Vec<(Interval<u8>, DropTracked<u32>)>, _tracker: &DropTracker| {
            recovered[1].0 = Interval::closed(6_u8, 8);
            let built = FrozenIntervalMap::try_from_disjoint(recovered)?;
            assert_eq!(built.get(&7).map(|t| *t.value()), Some(20));
            Ok::<_, DisjointError<u8, DropTracked<u32>>>(built)
        },
    );

    // Overlapping IntervalTree / FrozenIntervalTree stabbing vs brute-force oracle.
    let tree_fixtures = [(
        "overlapping",
        vec![
            (Interval::closed(1_u8, 5), 10_u32),
            (Interval::closed(3_u8, 8), 20_u32),
            (Interval::closed(5_u8, 10), 30_u32),
        ],
    )];
    assert_frost_queries!(
        scope: ContractScope::new("facade_interval_tree", "interval"),
        step: "stab_matches_scan",
        fixtures: &tree_fixtures,
        build: |entries: &Vec<(Interval<u8>, u32)>| {
            let mut tree = IntervalTree::new();
            for &(iv, v) in entries {
                tree.try_insert(iv, v).unwrap();
            }
            tree.freeze().unwrap()
        },
        queries: |_: &Vec<(Interval<u8>, u32)>| (0_u8..=12).collect(),
        query: |tree: &FrozenIntervalTree<u8, u32>, pt: &u8| {
            let mut hits: Vec<u32> = tree.stab(pt).map(|e| *e.value).collect();
            hits.sort_unstable();
            hits
        },
        trait_query: |tree: &FrozenIntervalTree<u8, u32>, pt: &u8| {
            let mut hits: Vec<u32> = tree.stab(pt).map(|e| *e.value).collect();
            hits.sort_unstable();
            hits
        },
        model: |entries: &Vec<(Interval<u8>, u32)>, pt: &u8| {
            let mut hits: Vec<u32> = entries
                .iter()
                .filter_map(|(iv, v)| iv.contains(pt).then_some(*v))
                .collect();
            hits.sort_unstable();
            hits
        },
        relation: |_pt, obs, exp| {
            if obs == exp {
                Ok(())
            } else {
                Err(format!("stab mismatch {obs:?} != {exp:?}"))
            }
        },
    );
}

#[cfg(feature = "lpm")]
#[test]
fn facade_lpm_routing_and_batch_contracts() {
    use frost::lpm::{BatchLpm, FrozenLpmMap, FrozenLpmSet, Ipv4Net};
    use frost_test_support::assert_lpm;
    use std::net::Ipv4Addr;

    let net0 = Ipv4Net::new(Ipv4Addr::UNSPECIFIED, 0).unwrap();
    let net8 = Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 8).unwrap();
    let net16 = Ipv4Net::new(Ipv4Addr::new(10, 1, 0, 0), 16).unwrap();
    let host32 = Ipv4Net::new(Ipv4Addr::new(10, 1, 2, 3), 32).unwrap();
    let absent_net = Ipv4Net::new(Ipv4Addr::new(192, 168, 0, 0), 16).unwrap();

    // Includes duplicate `net16` rule proving last-value-wins semantics.
    let rules = vec![
        (net0, 1_u32),
        (net8, 8),
        (net16, 160),
        (net16, 16),
        (host32, 32),
    ];
    let probe_addrs = [
        Ipv4Addr::new(10, 1, 2, 3),
        Ipv4Addr::new(10, 1, 2, 4),
        Ipv4Addr::new(10, 9, 0, 1),
        Ipv4Addr::new(192, 168, 1, 1),
    ];

    let scope = ContractScope::new("facade_lpm_map", "lpm");
    assert_lpm!(
        scope: scope.clone(),
        step: "ipv4_hierarchy_with_default",
        rules: &rules,
        probe_addrs: &probe_addrs,
        exact_probes: &[net0, net8, net16, host32, absent_net],
        build: |rs: &[(Ipv4Net, u32)]| FrozenLpmMap::try_from_entries(rs.to_vec()).unwrap(),
        prefix_matches: |p: &Ipv4Net, addr: &Ipv4Addr| {
            let plen = p.prefix_len();
            if plen == 0 {
                true
            } else {
                let mask = u32::MAX << (32 - plen);
                (p.network().to_bits() & mask) == (addr.to_bits() & mask)
            }
        },
        prefix_len: |p: &Ipv4Net| p.prefix_len(),
        longest_match: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            tbl.longest_match(addr).map(|(&p, &v)| (p, v))
        },
        trait_longest_match: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            <FrozenLpmMap<Ipv4Net, u32> as BatchLpm>::longest_match(tbl, addr)
                .map(|(&p, &v)| (p, v))
        },
        get_exact: |tbl: &FrozenLpmMap<Ipv4Net, u32>, p: &Ipv4Net| {
            ValueRef::get_ref(tbl, p).copied()
        },
    );

    // BatchLpm::longest_match_batch with dual sentinels and mismatch guards.
    let map = FrozenLpmMap::try_from_entries(rules).unwrap();
    let set = FrozenLpmSet::try_from_prefixes(vec![net8, net16, host32]).unwrap();
    assert_eq!(
        set.longest_match(&Ipv4Addr::new(10, 1, 2, 3)),
        Some(&host32)
    );
    assert_eq!(set.longest_match(&Ipv4Addr::new(192, 168, 1, 1)), None);

    let sentinel_net_a = absent_net;
    let sentinel_net_b = net0;
    let ref_sentinel_val: u32 = 902;
    assert_frost_batch!(
        scope: scope,
        method: "longest_match_batch",
        receiver: &map,
        queries: &probe_addrs,
        scalar: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            tbl.longest_match(addr).map(|(&p, &v)| (p, v))
        },
        batch: |tbl: &FrozenLpmMap<Ipv4Net, u32>,
                addrs: &[Ipv4Addr],
                out: &mut [Option<(Ipv4Net, u32)>]| {
            bridge_borrowed_pair_batch(out, (&sentinel_net_a, &ref_sentinel_val), |refs| {
                tbl.longest_match_batch(addrs, refs);
            });
        },
        trait_batch: |tbl: &FrozenLpmMap<Ipv4Net, u32>,
                      addrs: &[Ipv4Addr],
                      out: &mut [Option<(Ipv4Net, u32)>]| {
            bridge_borrowed_pair_batch(out, (&sentinel_net_a, &ref_sentinel_val), |refs| {
                <FrozenLpmMap<Ipv4Net, u32> as BatchLpm>::longest_match_batch(tbl, addrs, refs);
            });
        },
        oracle: |idx: usize, _addr: &Ipv4Addr| match idx {
            0 => Some((host32, 32)),
            1 => Some((net16, 16)),
            2 => Some((net8, 8)),
            _ => Some((net0, 1)),
        },
        fresh_slots: |len: usize, pass: usize| {
            if pass == 0 {
                vec![Some((sentinel_net_a, 900)); len]
            } else {
                vec![Some((sentinel_net_b, 901)); len]
            }
        },
        snapshot_slot: |slot: &Option<(Ipv4Net, u32)>| *slot,
        project_out: |slot: &Option<(Ipv4Net, u32)>| *slot,
        query_count: || 0,
    );
}

#[cfg(feature = "prefix")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_prefix_trie_contracts() {
    use frost::prefix::{FrozenPrefixMap, FrozenPrefixSet, PrefixBuildError};
    use frost_test_support::{assert_frost_rejected, assert_frost_value, assert_prefix};

    let scope = ContractScope::new("facade_prefix_trie", "prefix");
    let entries: Vec<(Vec<u8>, u32)> = vec![
        (b"".to_vec(), 0),
        (b"a".to_vec(), 1),
        (b"a\0b".to_vec(), 2),
        (b"api".to_vec(), 3),
        (b"api/v1".to_vec(), 4),
        (b"api/v2".to_vec(), 5),
        (vec![0xff], 6),
    ];
    let exact_probes: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"a".to_vec(),
        b"a\0b".to_vec(),
        b"a\0c".to_vec(),
        b"api/v2".to_vec(),
        b"api/v3".to_vec(),
        vec![0xff],
        vec![0xfe],
    ];
    let prefix_probes: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"a".to_vec(),
        b"api".to_vec(),
        b"api/v".to_vec(),
        b"z".to_vec(),
    ];
    let ancestor_probes: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"a\0bc".to_vec(),
        b"api/v2/items".to_vec(),
        b"zzz".to_vec(),
        vec![0xff, 0x00],
    ];

    assert_prefix!(
        scope: scope.clone(),
        step: "binary_and_hierarchical",
        entries: &entries,
        exact_probes: &exact_probes,
        prefix_probes: &prefix_probes,
        ancestor_probes: &ancestor_probes,
        build: |es: &[(Vec<u8>, u32)]| FrozenPrefixMap::try_from_sorted_unique(es.to_vec()).unwrap(),
        get: |m: &FrozenPrefixMap<Vec<u8>, u32>, q: &[u8]| m.get(q).copied(),
        longest_prefix: |m: &FrozenPrefixMap<Vec<u8>, u32>, q: &[u8]| {
            m.longest_prefix_entry(q).map(|(p, &v)| (p.to_vec(), v))
        },
        common_prefixes: |m: &FrozenPrefixMap<Vec<u8>, u32>, q: &[u8]| {
            m.common_prefix_entries(q)
                .map(|(p, &v)| (p.to_vec(), v))
                .collect()
        },
        keys_with_prefix: |m: &FrozenPrefixMap<Vec<u8>, u32>, prefix: &[u8]| {
            m.keys_with_prefix(prefix).collect()
        },
        prefix_count: |m: &FrozenPrefixMap<Vec<u8>, u32>, prefix: &[u8]| m.prefix_count(prefix),
    );

    let set_a: FrozenPrefixSet<String> = ["api", "api/v2", "web"]
        .into_iter()
        .map(String::from)
        .collect();
    let set_b = FrozenPrefixSet::try_from_sorted_unique(vec![
        String::from("api"),
        String::from("api/v2"),
        String::from("web"),
    ])
    .unwrap();
    let set_c: FrozenPrefixSet<String> = ["api", "web"].into_iter().map(String::from).collect();
    assert_frost_value!(
        scope: scope.clone(),
        a: &set_a,
        equal: &set_b,
        different: &set_c,
        flags: [eq, hash],
    );

    let set_oracle = BTreeSet::from(["api", "api/v2", "web"]);
    let str_queries = [
        String::from("api"),
        String::from("missing"),
        String::from("api/v2"),
        String::from("web"),
    ];
    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_batch",
        receiver: &set_a,
        queries: &str_queries,
        scalar: |s: &FrozenPrefixSet<String>, q: &String| s.contains(q.as_str()),
        batch: |s: &FrozenPrefixSet<String>, qs: &[String], out: &mut [bool]| {
            s.contains_batch(qs, out);
        },
        trait_batch: <FrozenPrefixSet<String> as BatchContains<String>>::contains_batch,
        oracle: |_idx: usize, q: &String| set_oracle.contains(q.as_str()),
        fresh_slots: |len: usize, pass: usize| vec![pass != 0; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || 0,
    );

    assert_frost_rejected!(
        scope: scope,
        step: "prefix_map_unsorted_non_clone",
        fresh: |tracker: &DropTracker| {
            (
                vec![
                    (String::from("b"), tracker.track(2_u32)),
                    (String::from("a"), tracker.track(1_u32)),
                ],
                vec![(String::from("b"), 2_u32), (String::from("a"), 1_u32)],
            )
        },
        try_build: FrozenPrefixMap::try_from_sorted_unique,
        split_error: |rej: Rejected<Vec<(String, DropTracked<u32>)>, PrefixBuildError>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &PrefixBuildError| {
            assert!(matches!(err, PrefixBuildError::NotSortedUnique(inner) if inner.index == 1));
        },
        identities: |entries: &Vec<(String, DropTracked<u32>)>| {
            entries.iter().map(|(k, v)| (k.clone(), *v.value())).collect()
        },
        retry: |mut recovered: Vec<(String, DropTracked<u32>)>, _tracker: &DropTracker| {
            recovered.sort_by(|a, b| a.0.cmp(&b.0));
            let built = FrozenPrefixMap::try_from_sorted_unique(recovered)?;
            assert_eq!(built.get("a").map(|t| *t.value()), Some(1));
            Ok::<_, Rejected<Vec<(String, DropTracked<u32>)>, PrefixBuildError>>(built)
        },
    );
}

#[cfg(feature = "mphf")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_mphf_and_static_func_contracts() {
    use std::collections::BTreeMap;

    use frost::mphf::{FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc, MphfError};
    use frost_test_support::{assert_frost_rejected, assert_frost_value, assert_static_fn};

    const MPHF_SENTINEL: u32 = 82;

    let scope = ContractScope::new("facade_mphf", "mphf");
    let seq17: Vec<u64> = (0_u64..17).map(|i| i * 97 + 13).collect();
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![11]),
        ("pair", vec![22, 11]),
        ("triple", vec![33, 11, 22]),
        ("n17", seq17),
    ];

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| FrozenMphfSet::try_from_unique(xs.clone()).unwrap(),
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: FrozenMphfSet::len,
        trait_len: <FrozenMphfSet<u64> as Len>::len,
        is_empty: FrozenMphfSet::is_empty,
        trait_is_empty: <FrozenMphfSet<u64> as Len>::is_empty,
        observe: |s: &FrozenMphfSet<u64>| s.iter().copied().collect(),
        normalize: |mut v: Vec<u64>| {
            v.sort_unstable();
            v
        },
    );

    let set = FrozenMphfSet::try_from_unique(vec![10_u64, 20, 30, 40]).unwrap();
    let set_rev = FrozenMphfSet::try_from_unique(vec![40_u64, 30, 20, 10]).unwrap();
    let set_diff = FrozenMphfSet::try_from_unique(vec![10_u64, 20, 99]).unwrap();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "mphf_set_iter",
        model: &[10_u64, 20, 30, 40],
        make_iter: || set.iter().copied(),
        flags: [unordered, exact, fused],
    );
    assert_frost_value!(
        scope: scope.clone(),
        a: &set,
        equal: &set_rev,
        different: &set_diff,
        flags: [eq],
    );

    let map =
        FrozenMphfMap::try_from_unique_entries(vec![(1_u64, 10_u32), (2, 20), (3, 30)]).unwrap();
    let map_oracle = BTreeMap::from([(1_u64, 10_u32), (2, 20), (3, 30)]);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_batch",
        receiver: &map,
        queries: &[0_u64, 1, 3, 99],
        scalar: |m: &FrozenMphfMap<u64, u32>, q: &u64| m.get(q).copied(),
        batch: |m: &FrozenMphfMap<u64, u32>, qs: &[u64], out: &mut [Option<u32>]| {
            bridge_borrowed_batch(out, &MPHF_SENTINEL, |refs| m.get_batch(qs, refs));
        },
        trait_batch: |m: &FrozenMphfMap<u64, u32>, qs: &[u64], out: &mut [Option<u32>]| {
            bridge_borrowed_batch(out, &MPHF_SENTINEL, |refs| {
                <FrozenMphfMap<u64, u32> as BatchValueRef<u64>>::get_batch(m, qs, refs);
            });
        },
        oracle: |_idx: usize, q: &u64| map_oracle.get(q).copied(),
        fresh_slots: |len: usize, pass: usize| vec![Some(if pass == 0 { 80 } else { 81 }); len],
        snapshot_slot: |slot: &Option<u32>| *slot,
        project_out: |slot: &Option<u32>| *slot,
        query_count: || 0,
    );

    // Keyless FrozenStaticFunc: `[STATIC-FUNC-DOMAIN]` + zero stored key bytes.
    let sf_entries: Vec<(u64, u32)> = (0_u32..17)
        .map(|i| (u64::from(i) * 13 + 7, i * 10))
        .collect();
    let sf_nonmembers: Vec<u64> = (0_u64..32).map(|i| i * 13 + 8).collect();
    assert_static_fn!(
        scope: ContractScope::new("facade_static_func", "mphf"),
        entries: &sf_entries,
        nonmembers: &sf_nonmembers,
        build: |es: &[(u64, u32)]| {
            let sf = FrozenStaticFunc::try_from_entries(es.to_vec()).unwrap();
            assert_eq!(sf.key_retained_bytes(), 0);
            sf
        },
        eval: |sf: &FrozenStaticFunc<u64, u32>, k: &u64| *sf.eval_unchecked_member(k),
        trait_eval: |sf: &FrozenStaticFunc<u64, u32>, k: &u64| {
            *<FrozenStaticFunc<u64, u32> as StaticFunction<u64>>::eval_unchecked_member(sf, k)
        },
        eval_if_nonempty: |sf: &FrozenStaticFunc<u64, u32>, k: &u64| {
            sf.eval_if_nonempty(k).copied()
        },
    );

    // `!Clone` duplicate key rejection returns input intact with 0 drops.
    assert_frost_rejected!(
        scope: scope,
        step: "static_func_dup_non_clone",
        fresh: |tracker: &DropTracker| {
            (
                vec![
                    (1_u64, tracker.track(10_u32)),
                    (1_u64, tracker.track(20_u32)),
                ],
                vec![(1_u64, 10_u32), (1_u64, 20_u32)],
            )
        },
        try_build: FrozenStaticFunc::try_from_entries,
        split_error: |rej: Rejected<Vec<(u64, DropTracked<u32>)>, MphfError>| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &MphfError| {
            assert!(matches!(err, MphfError::DuplicateKey { .. }));
        },
        identities: |entries: &Vec<(u64, DropTracked<u32>)>| {
            entries.iter().map(|(k, v)| (*k, *v.value())).collect()
        },
        retry: |mut recovered: Vec<(u64, DropTracked<u32>)>, _tracker: &DropTracker| {
            recovered[1].0 = 2;
            let built = FrozenStaticFunc::try_from_entries(recovered)?;
            assert_eq!(built.eval_unchecked_member(&2).value(), &20);
            Ok::<_, Rejected<Vec<(u64, DropTracked<u32>)>, MphfError>>(built)
        },
    );
}

#[cfg(feature = "filter")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_all_five_filters_amq_and_batch_contracts() {
    use frost::filter::{
        BlockedBloomConfig, FilterError, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom,
        FrozenXor8, FrozenXor16,
    };
    use frost_test_support::assert_amq;
    use frost_test_support::contracts::policy::assert_invalid_fpr_targets_rejected;

    let members: Vec<u64> = (0_u64..128)
        .map(|i| i * 31 + 7)
        .chain([7_u64, 38]) // duplicates verify exact_len counts distinct keys
        .collect();
    let absent: Vec<u64> = (0_u64..128).map(|i| i * 31 + 8).collect();

    assert_amq!(
        scope: ContractScope::new("facade_binary_fuse8", "filter"),
        members: &members,
        absent: &absent,
        fpr_envelope: None,
        build: |ks: &[u64]| FrozenBinaryFuse8::try_from_keys(ks.to_vec()).unwrap(),
        exact_len: FrozenBinaryFuse8::exact_len,
        trait_exact_len: <FrozenBinaryFuse8<u64> as MayContain<u64>>::exact_len,
        may_contain: |f: &FrozenBinaryFuse8<u64>, k: &u64| f.may_contain(k),
        trait_may_contain: <FrozenBinaryFuse8<u64> as MayContain<u64>>::may_contain,
    );
    assert_amq!(
        scope: ContractScope::new("facade_binary_fuse16", "filter"),
        members: &members,
        absent: &absent,
        fpr_envelope: None,
        build: |ks: &[u64]| FrozenBinaryFuse16::try_from_keys(ks.to_vec()).unwrap(),
        exact_len: FrozenBinaryFuse16::exact_len,
        trait_exact_len: <FrozenBinaryFuse16<u64> as MayContain<u64>>::exact_len,
        may_contain: |f: &FrozenBinaryFuse16<u64>, k: &u64| f.may_contain(k),
        trait_may_contain: <FrozenBinaryFuse16<u64> as MayContain<u64>>::may_contain,
    );
    assert_amq!(
        scope: ContractScope::new("facade_xor8", "filter"),
        members: &members,
        absent: &absent,
        fpr_envelope: None,
        build: |ks: &[u64]| FrozenXor8::try_from_keys(ks.to_vec()).unwrap(),
        exact_len: FrozenXor8::exact_len,
        trait_exact_len: <FrozenXor8<u64> as MayContain<u64>>::exact_len,
        may_contain: |f: &FrozenXor8<u64>, k: &u64| f.may_contain(k),
        trait_may_contain: <FrozenXor8<u64> as MayContain<u64>>::may_contain,
    );
    assert_amq!(
        scope: ContractScope::new("facade_xor16", "filter"),
        members: &members,
        absent: &absent,
        fpr_envelope: None,
        build: |ks: &[u64]| FrozenXor16::try_from_keys(ks.to_vec()).unwrap(),
        exact_len: FrozenXor16::exact_len,
        trait_exact_len: <FrozenXor16<u64> as MayContain<u64>>::exact_len,
        may_contain: |f: &FrozenXor16<u64>, k: &u64| f.may_contain(k),
        trait_may_contain: <FrozenXor16<u64> as MayContain<u64>>::may_contain,
    );
    assert_amq!(
        scope: ContractScope::new("facade_blocked_bloom", "filter"),
        members: &members,
        absent: &absent,
        fpr_envelope: None,
        build: |ks: &[u64]| {
            FrozenBlockedBloom::try_from_keys(
                ks.to_vec(),
                BlockedBloomConfig::bits_per_key(10).unwrap(),
            )
            .unwrap()
        },
        exact_len: FrozenBlockedBloom::exact_len,
        trait_exact_len: <FrozenBlockedBloom<u64> as MayContain<u64>>::exact_len,
        may_contain: |f: &FrozenBlockedBloom<u64>, k: &u64| f.may_contain(k),
        trait_may_contain: <FrozenBlockedBloom<u64> as MayContain<u64>>::may_contain,
    );

    // Invalid TargetFpr and zero bits-per-key rejection via BlockedBloomConfig.
    assert_eq!(
        BlockedBloomConfig::bits_per_key(0),
        Err(FilterError::InvalidBitsPerKey)
    );
    assert_invalid_fpr_targets_rejected(
        &ContractScope::new("facade_blocked_bloom_fpr", "filter"),
        BlockedBloomConfig::target_fpr,
    );

    // Batch MayContain contract with CountedKey proving zero-query precheck on mismatch.
    let counters = QueryCounters::default();
    let counted_keys: Vec<CountedKey<u64>> = (0_u64..16)
        .map(|i| CountedKey::new(i * 3, &counters))
        .collect();
    let fuse8 = FrozenBinaryFuse8::try_from_keys(counted_keys).unwrap();
    let probe_qs = [
        CountedKey::new(0, &counters),
        CountedKey::new(1, &counters),
        CountedKey::new(6, &counters),
        CountedKey::new(999, &counters),
    ];
    let expected_probe: Vec<bool> = probe_qs.iter().map(|q| fuse8.may_contain(q)).collect();
    assert_frost_batch!(
        scope: ContractScope::new("facade_filter_batch", "filter"),
        method: "may_contain_batch",
        receiver: &fuse8,
        queries: &probe_qs,
        scalar: |f: &FrozenBinaryFuse8<CountedKey<u64>>, q: &CountedKey<u64>| f.may_contain(q),
        batch: |f: &FrozenBinaryFuse8<CountedKey<u64>>,
                qs: &[CountedKey<u64>],
                out: &mut [bool]| {
            f.may_contain_batch(qs, out);
        },
        trait_batch: <FrozenBinaryFuse8<CountedKey<u64>> as MayContain<CountedKey<u64>>>::may_contain_batch,
        oracle: |idx: usize, _q: &CountedKey<u64>| expected_probe[idx],
        fresh_slots: |len: usize, pass: usize| vec![pass != 0; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || counters.total(),
    );
}

#[cfg(all(feature = "alloc", feature = "filter"))]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_prefiltered_exact_composition_contracts() {
    use frost::family::{FrozenOrderedMap, FrozenOrderedSet};
    use frost::filter::{FrozenBinaryFuse8, PrefilterError, Prefiltered};
    use frost_test_support::{assert_frost_reclaim, assert_prefiltered};

    /// Legal always-positive filter forcing every absent key through exact inner verification.
    struct AlwaysPositiveFilter(usize);

    impl MayContain<u64> for AlwaysPositiveFilter {
        fn may_contain(&self, _query: &u64) -> bool {
            true
        }

        fn exact_len(&self) -> usize {
            self.0
        }

        fn false_positive_bound(&self) -> f64 {
            1.0
        }
    }

    /// Move-only deliberately incomplete filter returning `false` for key `20`.
    struct IncompleteTrackedFilter {
        _token: DropTracked<u8>,
    }

    impl MayContain<u64> for IncompleteTrackedFilter {
        fn may_contain(&self, query: &u64) -> bool {
            *query != 20
        }

        fn exact_len(&self) -> usize {
            1
        }

        fn false_positive_bound(&self) -> f64 {
            0.0
        }
    }

    enum FacadeMapPrefilter {
        AlwaysPos(Prefiltered<AlwaysPositiveFilter, FrozenOrderedMap<u64, u32>>),
        Fuse8(Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedMap<u64, u32>>),
    }

    impl FacadeMapPrefilter {
        fn get_inherent(&self, key: u64) -> Option<u32> {
            match self {
                Self::AlwaysPos(pf) => pf.get(&key).copied(),
                Self::Fuse8(pf) => pf.get(&key).copied(),
            }
        }

        fn get_ufcs(&self, key: u64) -> Option<u32> {
            match self {
                Self::AlwaysPos(pf) => ValueRef::get_ref(pf, &key).copied(),
                Self::Fuse8(pf) => ValueRef::get_ref(pf, &key).copied(),
            }
        }
    }

    let members: Vec<(u64, u32)> = (0_u32..17)
        .map(|i| (u64::from(i) * 5 + 1, i * 100))
        .collect();
    let absent: Vec<u64> = (0_u64..17).map(|i| i * 5 + 2).collect();

    assert_prefiltered!(
        scope: ContractScope::new("facade_prefiltered_map", "alloc,filter"),
        members: &members,
        absent: &absent,
        build_always_positive: |es: &[(u64, u32)]| {
            let map: FrozenOrderedMap<u64, u32> = es.iter().copied().collect();
            let filter = AlwaysPositiveFilter(map.len());
            FacadeMapPrefilter::AlwaysPos(
                Prefiltered::try_from_map_parts_checked(filter, map).unwrap(),
            )
        },
        build_real: |es: &[(u64, u32)]| {
            let map: FrozenOrderedMap<u64, u32> = es.iter().copied().collect();
            FacadeMapPrefilter::Fuse8(
                Prefiltered::try_build_map(map, FrozenBinaryFuse8::try_from_keys).unwrap(),
            )
        },
        lookup: |pf: &FacadeMapPrefilter, k: &u64| pf.get_inherent(*k),
        trait_lookup: |pf: &FacadeMapPrefilter, k: &u64| pf.get_ufcs(*k),
        make_incomplete_pair: |tracker: &DropTracker| {
            let bad = IncompleteTrackedFilter {
                _token: tracker.track(1_u8),
            };
            let map: FrozenOrderedMap<u64, DropTracked<u8>> = [
                (10_u64, tracker.track(2_u8)),
                (20_u64, tracker.track(3_u8)),
            ]
            .into_iter()
            .collect();
            (bad, map)
        },
        try_from_incomplete: |bad: IncompleteTrackedFilter,
                              map: FrozenOrderedMap<u64, DropTracked<u8>>| {
            match Prefiltered::try_from_map_parts_checked(bad, map) {
                Ok(_) => unreachable!("incomplete filter must be rejected"),
                Err(rej) => {
                    let ((returned_f, returned_m), err) = rej.into_parts();
                    assert_eq!(err, PrefilterError::MissingExactKey);
                    Err((err, returned_f, returned_m))
                }
            }
        },
    );

    // Reclaim contract on Prefiltered::into_inner for FrozenOrderedSet.
    let set_scope = ContractScope::new("facade_prefiltered_set", "alloc,filter");
    assert_frost_reclaim!(
        scope: set_scope.clone(),
        fresh: |tracker: &DropTracker| {
            [1_u64, 2, 3]
                .into_iter()
                .map(|k| (k, tracker.track(k)))
                .collect::<FrozenOrderedMap<u64, DropTracked<u64>>>()
        },
        seal: |inner: FrozenOrderedMap<u64, DropTracked<u64>>| {
            Prefiltered::try_build_map(inner, FrozenBinaryFuse8::try_from_keys).unwrap()
        },
        reclaim: |pf: Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedMap<u64, DropTracked<u64>>>| {
            pf.into_inner().1
        },
        observe_raw: |m: &FrozenOrderedMap<u64, DropTracked<u64>>| {
            m.iter().map(|(&k, v)| (k, *v.value())).collect::<Vec<_>>()
        },
        observe_sealed: |pf: &Prefiltered<
            FrozenBinaryFuse8<u64>,
            FrozenOrderedMap<u64, DropTracked<u64>>,
        >| {
            pf.inner()
                .iter()
                .map(|(&k, v)| (k, *v.value()))
                .collect::<Vec<_>>()
        },
        identity_raw: |_: &FrozenOrderedMap<u64, DropTracked<u64>>| None,
        identity_sealed: |_: &Prefiltered<
            FrozenBinaryFuse8<u64>,
            FrozenOrderedMap<u64, DropTracked<u64>>,
        >| None,
        expected_drops: 3,
    );

    // BatchContains through Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedSet<u64>>.
    let exact_set: FrozenOrderedSet<u64> = [10_u64, 20, 30].into_iter().collect();
    let pre_set = Prefiltered::try_build_set(exact_set, FrozenBinaryFuse8::try_from_keys).unwrap();
    let oracle_set = BTreeSet::from([10_u64, 20, 30]);
    assert_frost_batch!(
        scope: set_scope,
        method: "contains_batch",
        receiver: &pre_set,
        queries: &[5_u64, 10, 25, 30],
        scalar: |p: &Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedSet<u64>>, q: &u64| {
            p.contains(q)
        },
        batch: |p: &Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedSet<u64>>,
                qs: &[u64],
                out: &mut [bool]| {
            p.contains_batch(qs, out);
        },
        trait_batch: <Prefiltered<FrozenBinaryFuse8<u64>, FrozenOrderedSet<u64>> as BatchContains<u64>>::contains_batch,
        oracle: |_idx: usize, q: &u64| oracle_set.contains(q),
        fresh_slots: |len: usize, pass: usize| vec![pass != 0; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || 0,
    );
}

#[cfg(feature = "arc-swap-1")]
#[test]
fn facade_snapshot_store_publication_contracts() {
    use frost::concurrent::{SnapshotGuard, SnapshotStore};
    use frost::family::FrozenVec;
    use frost_test_support::assert_snapshot_store;
    use std::sync::Arc;

    type Gen = FrozenVec<DropTracked<i64>>;

    struct Handle {
        arc: Option<Arc<Gen>>,
        val: i64,
    }

    impl Handle {
        fn owned(arc: Arc<Gen>) -> Self {
            let val = *arc[0].value();
            Self {
                arc: Some(arc),
                val,
            }
        }
    }

    assert_snapshot_store!(
        scope: ContractScope::new("facade_snapshot_store", "arc-swap-1"),
        make_gen: |val: i64, tracker: &DropTracker| {
            core::iter::once(tracker.track(val)).collect::<Gen>()
        },
        new_store: SnapshotStore::new,
        load_owned: |store: &SnapshotStore<Gen>| Handle::owned(store.load()),
        load_guard: SnapshotStore::load_guard,
        publish: |store: &SnapshotStore<Gen>, next: Gen| Handle::owned(store.publish(next)),
        publish_if_current: |store: &SnapshotStore<Gen>, expected: &Handle, next: Gen| {
            let exp_arc = expected.arc.as_ref().expect("owned handle carries Arc");
            match store.publish_if_current(exp_arc, next) {
                Ok(displaced) => Ok(Handle::owned(displaced)),
                Err((candidate, observed)) => Err((candidate, Handle::owned(observed))),
            }
        },
        update: |store: &SnapshotStore<Gen>, derive: &dyn Fn(&Handle) -> Gen| {
            let displaced = store.update(|cur| {
                let view = Handle {
                    arc: None,
                    val: *cur[0].value(),
                };
                derive(&view)
            });
            Handle::owned(displaced)
        },
        observe_owned: |h: &Handle| h.val,
        observe_guard: |guard: &SnapshotGuard<Gen>| *guard[0].value(),
        same_version: |a: &Handle, b: &Handle| {
            Arc::ptr_eq(
                a.arc.as_ref().expect("owned handle carries Arc"),
                b.arc.as_ref().expect("owned handle carries Arc"),
            )
        },
    );
}

#[cfg(all(
    feature = "std",
    feature = "int-set",
    feature = "prefix",
    feature = "mphf",
    feature = "succinct"
))]
#[test]
fn facade_mixed_profile_bimap_contracts() {
    use frost::profile::{EliasFano, Encoded, FrozenBimap, Hashed, Mphf, Prefix, Stored};
    use frost_test_support::assert_bimap_pair_conformance;

    const INT_PAIRS: [(u32, u32); 4] = [(10, 100), (2, 200), (7, 300), (42, 400)];
    type EncMphf = FrozenBimap<u32, u32, Encoded, Mphf>;
    type EfHashed = FrozenBimap<u32, u32, EliasFano, Hashed>;
    type PrefixStored = FrozenBimap<String, u32, Prefix, Stored>;

    assert_bimap_pair_conformance!(
        INT_PAIRS,
        |pairs| EncMphf::try_from_pairs(pairs).unwrap(),
        |m: &EncMphf, l| m.get_by_left(&l).copied(),
        |m: &EncMphf, r| m.decode_by_right(&r),
    );

    assert_bimap_pair_conformance!(
        INT_PAIRS,
        |pairs| EfHashed::try_from_pairs(pairs).unwrap(),
        |m: &EfHashed, l| m.get_by_left(&l).copied(),
        |m: &EfHashed, r| m.decode_by_right(&r),
    );

    let str_pairs = vec![
        (String::from("svc/auth"), 443_u32),
        (String::from("svc/db"), 5432),
        (String::from("svc/web"), 80),
    ];
    let pmap = PrefixStored::try_from_pairs(str_pairs.clone()).unwrap();
    let pmap_rev = PrefixStored::try_from_pairs(str_pairs.into_iter().rev().collect()).unwrap();
    assert_eq!(pmap, pmap_rev);
    assert_eq!(pmap.get_by_left("svc/auth"), Some(&443));
    assert_eq!(pmap.decode_by_right(&5432).as_deref(), Some("svc/db"));
}

#[test]
fn facade_w2_core_policy_algebra_set_map_views() {
    use frost::algebra::{Monoid, Semigroup, Sum};
    use frost::map::{Aligned, MapSource, map_view};
    use frost::policy::{MemoryBudget, OptimizeFor, TargetFpr};
    use frost::set::{CountBounds, SetSource, view};

    struct SliceSet<'a>(&'a [u32]);
    impl ElementType for SliceSet<'_> {
        type Item = u32;
    }
    impl Len for SliceSet<'_> {
        fn len(&self) -> usize {
            self.0.len()
        }
    }
    impl SetContains<u32> for SliceSet<'_> {
        fn contains(&self, query: &u32) -> bool {
            self.0.binary_search(query).is_ok()
        }
    }
    impl Elements for SliceSet<'_> {
        type Iter<'a>
            = core::slice::Iter<'a, u32>
        where
            Self: 'a;
        fn elements(&self) -> Self::Iter<'_> {
            self.0.iter()
        }
    }
    impl SetSource for SliceSet<'_> {}

    struct SliceMap<'a>(&'a [(u32, u32)]);
    impl MapTypes for SliceMap<'_> {
        type Key = u32;
        type Value = u32;
    }
    impl Len for SliceMap<'_> {
        fn len(&self) -> usize {
            self.0.len()
        }
    }
    impl ValueRef<u32> for SliceMap<'_> {
        type Value = u32;
        fn get_ref(&self, key: &u32) -> Option<&u32> {
            self.0
                .binary_search_by_key(key, |(k, _)| *k)
                .ok()
                .map(|idx| &self.0[idx].1)
        }
    }
    impl Entries for SliceMap<'_> {
        type Iter<'a>
            = core::iter::Map<core::slice::Iter<'a, (u32, u32)>, fn(&(u32, u32)) -> (&u32, &u32)>
        where
            Self: 'a;
        fn entries(&self) -> Self::Iter<'_> {
            self.0.iter().map(|(k, v)| (k, v))
        }
    }
    impl MapSource for SliceMap<'_> {}

    assert_eq!(OptimizeFor::Latency, OptimizeFor::Latency);
    assert_eq!(MemoryBudget::bytes(1024).get(), 1024);
    assert!(TargetFpr::new(0.01).is_ok());
    assert!(TargetFpr::new(0.0).is_err());
    assert_eq!(Sum::<u32>::identity().combine(&Sum(5)), Sum(5));

    let a = SliceSet(&[1, 2, 3]);
    let b = SliceSet(&[2, 3, 4]);
    let expr = view(&a).union(view(&b));
    assert_eq!(expr.try_count(), Ok(4));
    let bounds = expr.bounds();
    assert!(bounds.lower() <= 4 && bounds.upper().is_none_or(|u| 4 <= u));
    assert_eq!(CountBounds::exact(4).lower(), 4);
    assert_eq!(CountBounds::exact(4).upper(), Some(4));

    let ml = SliceMap(&[(1, 10), (2, 20)]);
    let mr = SliceMap(&[(2, 200), (3, 300)]);
    let joined: Vec<(u32, Aligned<u32, u32>)> = map_view(&ml)
        .full_join(map_view(&mr))
        .map(|(k, v)| (*k, v.copied()))
        .collect();
    assert_eq!(
        joined,
        vec![
            (1, Aligned::Left(10)),
            (2, Aligned::Both(20, 200)),
            (3, Aligned::Right(300)),
        ]
    );
}

#[cfg(feature = "alloc")]
#[test]
#[allow(clippy::too_many_lines)]
fn facade_w2_alloc_views_computed_and_bag_multimap() {
    use frost::computed::{
        ComputedPlanBuilder, DeltaOverlay, EmptySet, Knowledge, KnownSetView, ObservationProfile,
        PairRelation, REWRITE_CONTRACTS, SetEvent, simplify_intersection, simplify_union,
    };
    use frost::family::{
        FrozenOrderedBagMultimap, FrozenOrderedMap, FrozenOrderedSet, MutableOrderedBagMultimap,
    };
    use frost::map::{Aligned, map_view};
    use frost::seq::{empty_seq, seq_view};
    use frost::set::{PreparedSetExprBuilder, view};

    fn clone_value<T: Clone>(value: &T) -> T {
        value.clone()
    }

    let s1: FrozenOrderedSet<u32> = [1, 2, 3].into_iter().collect();
    let s2: FrozenOrderedSet<u32> = [2, 3, 4].into_iter().collect();
    let mut pb = PreparedSetExprBuilder::new();
    let n1 = pb.try_leaf(&s1).unwrap();
    let n2 = pb.try_leaf(&s2).unwrap();
    let root = pb.try_intersection(&n1, &n2).unwrap();
    let prepared = pb.try_build(&root).unwrap();
    assert_eq!(prepared.iter().copied().collect::<Vec<_>>(), vec![2, 3]);

    let v1: frost::family::FrozenVec<u32> = [10, 20].into_iter().collect();
    let v2: frost::family::FrozenVec<u32> = [30].into_iter().collect();
    let empty_s = empty_seq::<u32>();
    let empty_s_copy = clone_value(&empty_s);
    let leaf_v1 = seq_view(&v1);
    let leaf_v1_copy = clone_value(&leaf_v1);
    let slice_v1 = leaf_v1_copy.try_slice(0..1).unwrap();
    assert_ne!(format!("{:?}", slice_v1.iter()), "");
    assert_eq!(slice_v1.iter().copied().collect::<Vec<_>>(), vec![10]);
    let seq_items: Vec<u32> = empty_s_copy
        .concat(leaf_v1)
        .concat(seq_view(&v2))
        .iter()
        .copied()
        .collect();
    assert_eq!(seq_items, vec![10, 20, 30]);

    let mut mbm = MutableOrderedBagMultimap::new();
    mbm.try_insert(1_u32, 10_u32).unwrap();
    mbm.try_insert(1_u32, 10_u32).unwrap();
    mbm.try_insert(2_u32, 20_u32).unwrap();
    let fbm: FrozenOrderedBagMultimap<u32, u32> = mbm.freeze();
    assert_eq!(fbm.count(&1, &10), 2);
    assert_eq!(fbm.total_occurrences_wide(), 3);

    let es = EmptySet::<u32>::default();
    let es_clone = clone_value(&es);
    assert_eq!(es, es_clone);
    {
        use core::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        es.hash(&mut h);
        let _ = h.finish();
    }
    let known = KnownSetView::exact(view(&s1));
    assert_eq!(known.bounds().lower(), 3);
    assert_eq!(known.classify(&2), Knowledge::Member);
    assert_eq!(known.classify(&99), Knowledge::NonMember);

    let overlay = DeltaOverlay::try_new(
        &s1,
        10,
        [(11, SetEvent::Insert(4)), (12, SetEvent::Delete(1))],
    )
    .unwrap();
    assert_eq!(overlay.through(), 12);
    assert_eq!(overlay.delta_len(), 2);
    assert_eq!(
        <DeltaOverlay<'_, FrozenOrderedSet<u32>, u32> as frost::read::SetGet<u32>>::get(
            &overlay, &2
        ),
        Some(&2)
    );
    let mut ov_iter = overlay.iter();
    assert_eq!(ov_iter.by_ref().copied().collect::<Vec<_>>(), vec![2, 3, 4]);
    assert_eq!(ov_iter.size_hint(), (0, Some(0)));

    let (empty_compacted, empty_wm) = DeltaOverlay::try_compact_owned(
        FrozenOrderedSet::<u32>::default(),
        0,
        core::iter::empty::<(u64, SetEvent<u32>)>(),
    )
    .unwrap();
    assert!(empty_compacted.is_empty());
    assert_eq!(empty_wm, 0);
    let (tail_compacted, tail_wm) = DeltaOverlay::try_compact_owned(
        [10_u32, 20].into_iter().collect::<FrozenOrderedSet<u32>>(),
        5,
        [(6, SetEvent::Insert(1))],
    )
    .unwrap();
    assert_eq!(
        tail_compacted.iter().copied().collect::<Vec<_>>(),
        vec![1, 10, 20]
    );
    assert_eq!(tail_wm, 6);

    let s3: FrozenOrderedSet<u32> = [10, 11].into_iter().collect();
    let simp_disjoint = simplify_intersection(
        KnownSetView::exact(view(&s1)),
        KnownSetView::exact(view(&s3)),
        PairRelation::Disjoint,
        ObservationProfile::RepresentativePreserving,
    );
    assert!(!simp_disjoint.contains(&1));
    assert_eq!(simp_disjoint.iter().next(), None);
    assert!(simp_disjoint.facts().is_known_empty());
    let simp_union = simplify_union(
        KnownSetView::exact(view(&s1)),
        KnownSetView::exact(view(&s1)),
        PairRelation::Equal,
        ObservationProfile::RepresentativePreserving,
    );
    assert!(simp_union.contains(&2));
    assert_eq!(simp_union.facts().exact_cardinality(), Some(3));

    assert_eq!(REWRITE_CONTRACTS.len(), 20);
    let mut cb = ComputedPlanBuilder::new();
    let c1 = cb.try_leaf(&s1).unwrap();
    let c2 = cb.try_leaf(&s2).unwrap();
    let cu = cb.try_union(&c1, &c2).unwrap();
    let plan = cb
        .try_optimize(&cu, ObservationProfile::RepresentativePreserving)
        .unwrap();
    assert_eq!(plan.iter().copied().collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    assert_eq!(plan.receipt().applied_rules(), []);
    assert!(plan.receipt().root_facts().bounds().lower() >= 3);
    assert!(!plan.receipt().was_simplified());

    let m1: FrozenOrderedMap<u32, u32> = [(1, 10), (2, 20)].into_iter().collect();
    let m2: FrozenOrderedMap<u32, u32> = [(2, 200), (3, 300)].into_iter().collect();
    let merged = m1.align_with(&m2, |_k, a| match a {
        Aligned::Left(&l) => Some(l),
        Aligned::Right(&r) => Some(r),
        Aligned::Both(&l, &r) => Some(l + r),
    });
    assert_eq!(merged.get(&2), Some(&220));
    assert_eq!(map_view(&m1).inner_join(map_view(&m2)).count(), 1);
}

#[cfg(feature = "persistent-int-set")]
#[test]
fn facade_w2_persistent_int_set_exports() {
    use frost::persistent::{PersistentIntSet, PersistentIntSetLimits};

    let base: PersistentIntSet<u32> =
        PersistentIntSet::try_from_iter([1_u32, 2, 3], PersistentIntSetLimits::default()).unwrap();
    let branch = base.try_with_inserted(4).unwrap();
    assert!(!base.contains(&4));
    assert!(branch.contains(&4));
    assert_eq!(branch.iter().collect::<Vec<_>>(), vec![1, 2, 3, 4]);
}

#[cfg(feature = "int-set")]
#[test]
fn facade_w2_int_set_expr_exports() {
    use frost::integer::{FrozenIntSet, IntSetExpr};

    let a: FrozenIntSet<u32> = [1, 2, 3, 5].into_iter().collect();
    let b: FrozenIntSet<u32> = [2, 3, 4, 5].into_iter().collect();
    let expr = IntSetExpr::from(&a).and(&b);
    assert_eq!(expr.count_wide(), 3);
    assert_eq!(expr.iter().collect::<Vec<_>>(), vec![2, 3, 5]);
}

#[cfg(feature = "interval")]
#[test]
fn facade_w2_interval_align_with_exports() {
    use frost::interval::{FrozenIntervalMap, Interval};
    use frost::map::Aligned;

    let left: FrozenIntervalMap<u32, u32> =
        FrozenIntervalMap::from_iter([(Interval::closed(1, 5), 10)]);
    let right: FrozenIntervalMap<u32, u32> =
        FrozenIntervalMap::from_iter([(Interval::closed(3, 7), 20)]);
    let aligned = left.align_with(&right, |a| match a {
        Aligned::Left(&l) => Some(l),
        Aligned::Right(&r) => Some(r),
        Aligned::Both(&l, &r) => Some(l + r),
    });
    assert_eq!(aligned.get(&2), Some(&10));
    assert_eq!(aligned.get(&4), Some(&30));
    assert_eq!(aligned.get(&6), Some(&20));
}

#[cfg(all(feature = "rapidhash-4", feature = "foldhash-0_2", feature = "rpds-1"))]
#[test]
fn facade_w2_stored_backends_exports() {
    use frost::adapters::{
        FoldBuildHasher, RapidBuildHasher, RpdsHashMap, RpdsOrdMap, RpdsOrdSet, RpdsVector,
    };
    use frost::backend::rpds;

    let rapid = RapidBuildHasher::with_seed(42);
    let fold = FoldBuildHasher::with_seed(42);
    assert_eq!(rapid.seed(), 42);
    assert_eq!(fold.seed(), 42);

    let m = RpdsHashMap::new(
        rpds::HashTrieMapSync::new_with_hasher_and_ptr_kind(rapid).insert(1_u32, 10_u32),
    )
    .freeze_with(Retain);
    assert_eq!(m.get(&1), Some(&10));

    let om = RpdsOrdMap::new(rpds::RedBlackTreeMapSync::new_sync().insert(2_u32, 20_u32))
        .freeze_with(Retain);
    assert_eq!(om.get(&2), Some(&20));

    let os =
        RpdsOrdSet::new(rpds::RedBlackTreeSetSync::new_sync().insert(3_u32)).freeze_with(Retain);
    assert!(os.contains(&3));

    let v = RpdsVector::new(rpds::VectorSync::new_sync().push_back(7_u32)).freeze_with(Retain);
    assert_eq!(v.len(), 1);
}

#[test]
fn facade_w2_core_seq_and_computed_exports() {
    use frost::computed::{
        BoundedSymmetricDifference, BoundedUnboundedDifference, Completeness, ContextBound,
        ContextMismatch, EmptySet, ExactUpper, InvalidKnowledgeBounds, Knowledge, KnownExactIter,
        KnownSetView, PairRelation, SetFacts, Unbounded, empty_known_view, empty_view,
    };
    use frost::seq::{
        Concat, Empty, Leaf, Reverse, SeqNode, SeqNodeLen, SeqSource, SeqView, SeqViewIter, Slice,
        SliceIter, SliceOutOfBounds, StableMerge, StableMergeIter, Zip, ZipExact, ZipIter,
        empty_seq, seq_view,
    };
    use frost::set::SortedSetSource;

    type LeftLeaf<'a> = Leaf<'a, [u32; 3]>;
    type RightLeaf<'a> = Leaf<'a, [u32; 2]>;
    type EmptyLeaf = frost::set::Leaf<'static, EmptySet<u32>>;
    type SliceIterU32<'a> = core::slice::Iter<'a, u32>;
    type MergeIterProbe<'a> =
        StableMergeIter<'a, SliceIterU32<'a>, SliceIterU32<'a>, fn(&u32) -> u32, u32, u32>;

    fn assert_seq_source<S: SeqSource + ?Sized>() {}
    fn assert_sorted_set_source<S: SortedSetSource + ?Sized>() {}
    fn check_seq_traits<'a, N: SeqNode<'a> + SeqNodeLen>(_v: &SeqView<N>) {}
    assert_seq_source::<[u32]>();
    assert_seq_source::<[u32; 3]>();
    assert_sorted_set_source::<EmptySet<u32>>();

    // Exercise core-only SeqView over arrays/slices with zero alloc required.
    let left = [1_u32, 3, 5];
    let right = [2_u32, 4];
    let cat: SeqView<Concat<LeftLeaf<'_>, RightLeaf<'_>>> =
        seq_view(&left).concat(seq_view(&right));
    assert_eq!(cat.len_wide(), 5);
    let mut out = [0_u32; 5];
    for (slot, &val) in out.iter_mut().zip(cat.iter()) {
        *slot = val;
    }
    assert_eq!(out, [1, 3, 5, 2, 4]);
    let sliced: SeqView<Slice<LeftLeaf<'_>>> = seq_view(&left).try_slice(1..3).unwrap();
    let _: Result<SeqView<Slice<LeftLeaf<'_>>>, SliceOutOfBounds> =
        seq_view(&left).try_slice(0..10);
    let rev: SeqView<Reverse<Slice<LeftLeaf<'_>>>> = sliced.rev();
    let mut rev_out = [0_u32; 2];
    for (slot, &val) in rev_out.iter_mut().zip(rev.iter()) {
        *slot = val;
    }
    assert_eq!(rev_out, [5, 3]);
    let _empty: SeqView<Empty<u32>> = empty_seq();
    let _zip: Zip<_, _> = seq_view(&left).zip(seq_view(&right));
    let _zip_ex: ZipExact<_, _> = seq_view(&right).try_zip_exact(seq_view(&right)).unwrap();
    let _merge: StableMerge<_, _, _> =
        seq_view(&left).stable_merge_by_key(seq_view(&right), |&x| x);
    let _: Option<SeqViewIter<'_, LeftLeaf<'_>>> = None;
    let _: Option<SliceIter<SliceIterU32<'_>>> = None;
    let _: Option<ZipIter<SliceIterU32<'_>, SliceIterU32<'_>>> = None;
    let _: Option<MergeIterProbe<'_>> = None;
    check_seq_traits(&cat);

    // Exercise core-only computed primitives with zero alloc required.
    assert_eq!(
        Knowledge::Member.and(Knowledge::Possible),
        Knowledge::Possible
    );
    assert_eq!(
        Knowledge::NonMember.or(Knowledge::Member),
        Knowledge::Member
    );
    let ek: KnownSetView<EmptyLeaf, ExactUpper> = empty_known_view();
    assert_eq!(ek.classify(&42), Knowledge::NonMember);
    assert_eq!(ek.facts(), SetFacts::empty());
    let _ev = empty_view::<u32>();
    assert_eq!(
        PairRelation::prove_from_ordered_sets(
            &EmptySet::<u32>::default(),
            &EmptySet::<u32>::default()
        ),
        PairRelation::Equal
    );
    let ctx = ContextBound::complete("tenant-a", 7_u32);
    assert_eq!(ctx.get(&"tenant-a"), Some((&7_u32, Completeness::Complete)));
    let mismatch: Result<ContextBound<&str, u32>, ContextMismatch> =
        ctx.try_combine(ContextBound::complete("tenant-b", 9_u32), |a, b| a + b);
    assert_eq!(mismatch, Err(ContextMismatch::IncompatibleContext));
    let _: Option<InvalidKnowledgeBounds> = None;
    let _: Option<Unbounded> = None;
    let _: Option<KnownExactIter<'_, EmptyLeaf>> = None;
    let _: Option<BoundedSymmetricDifference<EmptyLeaf, EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<BoundedUnboundedDifference<EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
}

#[cfg(feature = "alloc")]
#[test]
fn facade_w2_alloc_complete_export_surface_probe() {
    use frost::computed::{
        BoundedSymmetricDifference, BoundedUnboundedDifference, ComputedPlanBuilder,
        ComputedSetPlan, ComputedSetPlanIter, DeltaError, DeltaOverlay, DeltaOverlayIter,
        DeltaOverlayUnorderedIter, ObservationProfile, PlanNodeId, REWRITE_CONTRACTS,
        RewriteContract, RewriteReceipt, RewriteRule, SetEvent, SimplifiedView, SimplifiedViewIter,
        simplify_difference, simplify_intersection, simplify_symmetric_difference, simplify_union,
    };
    use frost::family::FrozenOrderedSet;
    use frost::seq::{SeqViewMaterializeExt, seq_view};
    use frost::set::{
        DEFAULT_MAX_LEAVES, DEFAULT_MAX_NODES, IntoSetDifference, IntoSetIntersection,
        IntoSetSymmetricDifference, IntoSetUnion, NodeId, PrepareNode, PreparedExprError,
        PreparedExprLimits, PreparedSetExpr, PreparedSetExprBuilder, PreparedSetExprIter,
        SortedSetSource,
    };

    type EmptyLeaf = frost::set::Leaf<'static, frost::computed::EmptySet<u32>>;

    fn assert_sorted<S: SortedSetSource>() {}
    fn assert_prepare_node<'a, P: PrepareNode<'a, u32>>() {}
    assert_sorted::<FrozenOrderedSet<u32>>();
    assert_prepare_node::<frost::set::Leaf<'_, FrozenOrderedSet<u32>>>();
    const {
        assert!(DEFAULT_MAX_LEAVES > 0);
        assert!(DEFAULT_MAX_NODES > 0);
    }
    let _limits = PreparedExprLimits::new(DEFAULT_MAX_NODES, DEFAULT_MAX_LEAVES);
    let _: Option<PreparedExprError> = None;
    let _: Option<NodeId> = None;
    let _: Option<PreparedSetExpr<'_, u32>> = None;
    let _: Option<PreparedSetExprBuilder<'_, u32>> = None;
    let _: Option<PreparedSetExprIter<'_, '_, u32>> = None;
    let s: FrozenOrderedSet<u32> = seq_view(&[3_u32, 1, 2]).to_ordered_set();
    let overlay = DeltaOverlay::try_new(&s, 0, [(1, SetEvent::Delete(2))]).unwrap();
    let mut unord: DeltaOverlayUnorderedIter<'_, FrozenOrderedSet<u32>, u32> =
        overlay.iter_unordered();
    assert_eq!(unord.by_ref().count(), 2);
    let _: Option<DeltaOverlayIter<'_, FrozenOrderedSet<u32>, u32>> = None;
    let _: Option<DeltaError> = None;
    let _: Option<ComputedPlanBuilder<'_, u32>> = None;
    let _: Option<ComputedSetPlan<'_, u32>> = None;
    let _: Option<ComputedSetPlanIter<'_, '_, u32>> = None;
    let _: Option<PlanNodeId> = None;
    let _: Option<RewriteContract> = None;
    let _: Option<RewriteReceipt> = None;
    let _: Option<RewriteRule> = None;
    let _: Option<ObservationProfile> = None;
    let _: Option<SimplifiedView<EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<SimplifiedViewIter<'_, EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<BoundedSymmetricDifference<EmptyLeaf, EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<BoundedUnboundedDifference<EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<IntoSetUnion<u32>> = None;
    let _: Option<IntoSetIntersection<u32>> = None;
    let _: Option<IntoSetDifference<u32>> = None;
    let _: Option<IntoSetSymmetricDifference<u32>> = None;
    let _ = (
        REWRITE_CONTRACTS.len(),
        simplify_union::<
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
        >,
        simplify_intersection::<
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
        >,
        simplify_difference::<
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
        >,
        simplify_symmetric_difference::<
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
            frost::set::Leaf<'_, FrozenOrderedSet<u32>>,
        >,
    );
}

#[cfg(feature = "rapidhash-4")]
#[test]
fn facade_w2_rapidhash_independent_feature_export() {
    use core::hash::BuildHasher;
    use frost::adapters::{
        RapidBuildHasher, RapidHasher, RapidQualityBuildHasher, RapidQualityHasher,
    };

    let fast = RapidBuildHasher::with_seed(11);
    let qual = RapidQualityBuildHasher::with_seed(11);
    let _: RapidHasher = fast.build_hasher();
    let _: RapidQualityHasher = qual.build_hasher();
    assert_eq!(
        fast.hash_one(42_u64),
        RapidBuildHasher::with_seed(11).hash_one(42_u64)
    );
    assert_eq!(
        qual.hash_one(42_u64),
        RapidQualityBuildHasher::with_seed(11).hash_one(42_u64)
    );
}

#[cfg(feature = "foldhash-0_2")]
#[test]
fn facade_w2_foldhash_independent_feature_export() {
    use core::hash::BuildHasher;
    use frost::adapters::{FoldBuildHasher, FoldHasher, FoldQualityBuildHasher, FoldQualityHasher};

    let fast = FoldBuildHasher::with_seed(23);
    let qual = FoldQualityBuildHasher::with_seed(23);
    let _: FoldHasher = fast.build_hasher();
    let _: FoldQualityHasher = qual.build_hasher();
    assert_eq!(
        fast.hash_one(42_u64),
        FoldBuildHasher::with_seed(23).hash_one(42_u64)
    );
    assert_eq!(
        qual.hash_one(42_u64),
        FoldQualityBuildHasher::with_seed(23).hash_one(42_u64)
    );
}

#[cfg(feature = "rpds-1")]
#[test]
fn facade_w2_rpds_independent_feature_export() {
    use frost::adapters::{RpdsHashMap, RpdsHashSet, RpdsOrdMap, RpdsOrdSet, RpdsVector};
    use frost::backend::rpds;

    let hm = RpdsHashMap::new(rpds::HashTrieMapSync::new_sync().insert(1_u32, 10_u32))
        .freeze_with(Retain);
    assert_eq!(hm.get(&1), Some(&10));
    let hs = RpdsHashSet::new(rpds::HashTrieSetSync::new_sync().insert(2_u32)).freeze_with(Retain);
    assert!(hs.contains(&2));
    let om = RpdsOrdMap::new(rpds::RedBlackTreeMapSync::new_sync().insert(3_u32, 30_u32))
        .freeze_with(Retain);
    assert_eq!(om.get(&3), Some(&30));
    let os =
        RpdsOrdSet::new(rpds::RedBlackTreeSetSync::new_sync().insert(4_u32)).freeze_with(Retain);
    assert!(os.contains(&4));
    let v = RpdsVector::new(rpds::VectorSync::new_sync().push_back(5_u32)).freeze_with(Retain);
    assert_eq!(v.len(), 1);
}
