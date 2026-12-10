//! Parameterized contract conformance suite for `frost-stored` core families:
//! ordered sets/maps, sequences, bags, multimaps, bimaps, and (`std`) hashed
//! sets/maps, bags, multimaps, and bimaps.

use core::borrow::{Borrow, BorrowMut};
use std::collections::{BTreeMap, BTreeSet};

use frost_stored::adaptive::Inline;
use frost_stored::family::bimap::{BimapThaw, MutableOrderedBimap};
use frost_stored::family::ordered::Entry as OrdEntry;
use frost_stored::family::{
    FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, FrozenVec, MutableOrderedBag, MutableOrderedMap,
    MutableOrderedMultimap, MutableOrderedSet, MutableOrderedSetMultimap, MutableVec,
};
use frost_stored::profile::FrozenBimap;
use frost_stored::read::{
    BatchContains, BatchMultimapSliceRef, BatchValueRef, Elements, Entries, Len, LookupRef,
    MultimapSliceRef, OrderedElements, OrderedEntries, RangeElements, RangeEntries, SetContains,
    SetGet,
};
use frost_stored::write::{MapInsert, MapRemove, Push, SetInsert, SetRemove, TryPush};
use frost_stored::{CompactExt, FreezeWith};
use frost_test_support::contracts::{
    BOUNDARY_SIZES, ContractScope, TaggedKey, assert_inherent_trait_parity,
};
use frost_test_support::trackers::{
    CountedKey, DropTracked, DropTracker, Operation, QueryCounters,
};
use frost_test_support::{
    assert_bimap_pair_conformance, assert_frost_algebra, assert_frost_batch, assert_frost_iter,
    assert_frost_read, assert_frost_reclaim, assert_frost_rejected, assert_frost_rep,
    assert_frost_round_trip, assert_frost_set_laws, assert_frost_unwind, assert_frost_value,
};

// ============================================================================
// Ordered Set (`family/sets.rs`, `family/ordered/frozen.rs`)
// ============================================================================

#[test]
fn ordered_set_read_algebra_rep_batch_and_rejected_contracts() {
    let fixtures: Vec<(&str, Vec<u64>)> = ["empty", "one", "two", "three", "n17"]
        .into_iter()
        .zip(BOUNDARY_SIZES)
        .map(|(name, n)| (name, (0..n).rev().map(|i| (i * 2) as u64).collect()))
        .collect();

    assert_frost_read!(
        scope: ContractScope::new("frozen_ordered_set", "alloc"),
        fixtures: &fixtures,
        build: |xs| xs.iter().copied().collect::<FrozenOrderedSet<u64>>(),
        oracle: |xs| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: FrozenOrderedSet::len,
        trait_len: <FrozenOrderedSet<u64> as Len>::len,
        is_empty: FrozenOrderedSet::is_empty,
        trait_is_empty: <FrozenOrderedSet<u64> as Len>::is_empty,
        observe: |s| {
            assert_inherent_trait_parity(
                "frozen_ordered_set",
                "first",
                &s.first(),
                &OrderedElements::first_element(s),
            );
            assert_inherent_trait_parity(
                "frozen_ordered_set",
                "last",
                &s.last(),
                &OrderedElements::last_element(s),
            );
            Elements::elements(s).copied().collect()
        },
        normalize: |v| v,
    );

    assert_frost_set_laws!(
        scope: ContractScope::new("frozen_ordered_set", "alloc"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<FrozenOrderedSet<u64>>(),
        project: |s: &FrozenOrderedSet<u64>| s.as_slice().to_vec(),
        union: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.union(b).copied().collect()
        },
        intersection: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.intersection(b).copied().collect()
        },
        difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.difference(b).copied().collect()
        },
        symmetric_difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.symmetric_difference(b).copied().collect()
        },
        union_count: FrozenOrderedSet::union_len,
        intersection_count: FrozenOrderedSet::intersection_len,
        difference_count: FrozenOrderedSet::difference_len,
        symmetric_difference_count: FrozenOrderedSet::symmetric_difference_len,
        is_subset: FrozenOrderedSet::is_subset,
        is_superset: FrozenOrderedSet::is_superset,
        is_disjoint: FrozenOrderedSet::is_disjoint,
    );
}

#[test]
fn ordered_set_rep_value_and_rejected_contracts() {
    type PairTagged = (Vec<(i32, &'static str)>, Vec<(i32, &'static str)>);

    let empty: FrozenOrderedSet<u64> = FrozenOrderedSet::default();
    let a: FrozenOrderedSet<u64> = [1, 2, 3].into_iter().collect();
    let eq: FrozenOrderedSet<u64> = [3, 2, 1, 2].into_iter().collect();
    let diff: FrozenOrderedSet<u64> = [1, 2, 4].into_iter().collect();
    assert_frost_value!(
        scope: ContractScope::new("frozen_ordered_set_value", "alloc"),
        a: &a,
        equal: &eq,
        different: &diff,
        ascending: &[empty, a.clone(), diff.clone()],
        flags: [eq, hash, ord],
    );

    // [SET-REP] Union & intersection retain left representative in both operand orders.
    let rep_cases: Vec<(&str, PairTagged)> = vec![
        (
            "lr_union",
            (vec![(1, "L1"), (2, "L2")], vec![(2, "R2"), (3, "R3")]),
        ),
        (
            "rl_union",
            (vec![(2, "R2"), (3, "R3")], vec![(1, "L1"), (2, "L2")]),
        ),
    ];
    assert_frost_rep!(
        scope: ContractScope::new("frozen_ordered_set_rep", "alloc"),
        step: "union_left_rep",
        cases: &rep_cases,
        unique_classes: true,
        build: |(l, r)| {
            let ls: FrozenOrderedSet<_> = l.iter().map(|&(k, t)| TaggedKey::new(k, t)).collect();
            let rs: FrozenOrderedSet<_> = r.iter().map(|&(k, t)| TaggedKey::new(k, t)).collect();
            ls.union(&rs).copied().collect::<FrozenOrderedSet<_>>()
        },
        project_tags: |s| s.iter().map(|k| (*k.key(), *k.tag())).collect(),
        expected_tags: |(l, r)| {
            let mut m: BTreeMap<i32, &'static str> = BTreeMap::new();
            for &(k, t) in l {
                m.entry(k).or_insert(t);
            }
            for &(k, t) in r {
                m.entry(k).or_insert(t);
            }
            m.into_iter().collect()
        },
        probe: |s, class| SetGet::get(s, &TaggedKey::new(*class, "q")).map(|k| *k.tag()),
    );

    // Strict sorted-unique move-only rejection recovery.
    assert_frost_rejected!(
        scope: ContractScope::new("frozen_ordered_set", "alloc"),
        step: "not_sorted_unique",
        fresh: |tracker| {
            let v = vec![tracker.track(10_i32), tracker.track(20), tracker.track(15)];
            (v, vec![10, 20, 15])
        },
        try_build: FrozenOrderedSet::try_from_sorted_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err| assert_eq!(err.index, 2),
        identities: |v| v.iter().map(|t| *t.value()).collect(),
        retry: |mut recovered, _tracker| {
            recovered.sort();
            let built = FrozenOrderedSet::try_from_sorted_unique(recovered)?;
            assert_eq!(built.len(), 3);
            Ok::<_, frost_core::Rejected<_, frost_core::NotSortedUnique>>(built)
        },
    );
}

#[test]
fn ordered_set_iterators_mutations_ranges_and_batch_contracts() {
    let mut set = MutableOrderedSet::from(BTreeSet::from([10_i32, 20, 30, 40]));
    assert_eq!(Len::len(&set), 4);
    assert_eq!(SetGet::get(&set, &20), Some(&20));
    assert!(SetInsert::insert(&mut set, 50));
    assert!(!SetInsert::insert(&mut set, 50));
    assert!(SetRemove::remove(&mut set, &50));
    assert_eq!(set.take(&40), Some(40));
    set.extend([40, 50]);

    let model = [10_i32, 20, 30, 40, 50];
    assert_frost_iter!(
        scope: ContractScope::new("mutable_ordered_set_iter", "alloc"),
        step: "iter",
        model: &model,
        make_iter: || (&set).into_iter().copied(),
        flags: [back, exact, fused],
    );
    assert_eq!(set.iter().count(), 5);
    assert_eq!(set.iter().last(), Some(&50));
    assert_eq!(set.iter().nth(2), Some(&30));
    assert_eq!(set.iter().min(), Some(&10));
    assert_eq!(set.iter().max(), Some(&50));
    assert_eq!(
        set.iter().fold(Vec::new(), |mut acc, &x| {
            acc.push(x);
            acc
        }),
        model
    );
    assert_eq!(
        set.iter().rfold(Vec::new(), |mut acc, &x| {
            acc.push(x);
            acc
        }),
        [50, 40, 30, 20, 10]
    );
    assert!(format!("{:?}", set.iter()).contains("30"));

    assert_frost_iter!(
        scope: ContractScope::new("mutable_ordered_set_range", "alloc"),
        step: "range_elements",
        model: &[20_i32, 30, 40],
        make_iter: || RangeElements::range_elements(&set, 20..=40).copied(),
        flags: [back, fused],
    );
    assert_eq!(
        set.range(20..=40).rfold(Vec::new(), |mut a, x| {
            a.push(*x);
            a
        }),
        [40, 30, 20]
    );
    assert!(format!("{:?}", set.range(20..=40)).contains("20"));

    assert_frost_iter!(
        scope: ContractScope::new("mutable_ordered_set_into", "alloc"),
        step: "into_iter",
        model: &model,
        make_iter: || set.clone().into_iter(),
        flags: [back, exact, fused],
    );
    let owned_it = set.clone().into_iter();
    assert!(format!("{owned_it:?}").contains("10"));
    assert_eq!(set.clone().into_iter().count(), 5);
    assert_eq!(set.clone().into_iter().last(), Some(50));
    assert_eq!(set.clone().into_iter().nth(1), Some(20));
    assert_eq!(set.clone().into_iter().min(), Some(10));
    assert_eq!(set.clone().into_iter().max(), Some(50));

    let frozen: FrozenOrderedSet<i32> = set.clone().compact();
    assert_eq!(
        RangeElements::range_elements(&frozen, 20..=40)
            .copied()
            .collect::<Vec<_>>(),
        [20, 30, 40]
    );
    assert!(format!("{frozen:?}").contains("50"));
    assert_eq!(
        FrozenOrderedSet::from(BTreeSet::from([1, 2])).into_set(),
        BTreeSet::from([1, 2])
    );
    assert_eq!(set.clone().into_set().len(), 5);
    assert_frost_iter!(
        scope: ContractScope::new("frozen_ordered_set_into", "alloc"),
        step: "into_iter",
        model: &model,
        make_iter: || frozen.clone().into_iter(),
        flags: [back, exact, fused],
    );
    assert_eq!((&frozen).into_iter().copied().collect::<Vec<_>>(), model);
}

#[test]
fn ordered_set_batch_and_round_trip_contracts() {
    // BatchContains with CountedKey on FrozenOrderedSet & MutableOrderedSet.
    let counters = QueryCounters::default();
    let f_counted: FrozenOrderedSet<CountedKey<i32>> = [1, 3, 5]
        .into_iter()
        .map(|k| CountedKey::new(k, &counters))
        .collect();
    let qs: Vec<CountedKey<i32>> = [1, 2, 3, 3, 6]
        .into_iter()
        .map(|k| CountedKey::new(k, &counters))
        .collect();
    assert_frost_batch!(
        scope: ContractScope::new("frozen_ordered_set_batch", "alloc"),
        method: "contains_batch",
        receiver: &f_counted,
        queries: &qs,
        scalar: SetContains::contains,
        batch: BatchContains::contains_batch,
        trait_batch: <FrozenOrderedSet<CountedKey<i32>> as BatchContains<CountedKey<i32>>>::contains_batch,
        oracle: |_idx, q| [1, 3, 5].contains(q.value()),
        fresh_slots: |len, pass| vec![pass != 0; len],
        snapshot_slot: |b| *b,
        project_out: |b| *b,
        query_count: || counters.total(),
    );

    assert_frost_round_trip!(
        scope: ContractScope::new("ordered_set_rt", "alloc"),
        fresh: || MutableOrderedSet::from_iter([3_i32, 1, 2]),
        freeze: MutableOrderedSet::freeze,
        thaw: FrozenOrderedSet::thaw,
        edit: |s| {
            s.insert(4);
            s.remove(&1);
        },
        observe_mut: |s| s.iter().copied().collect::<Vec<_>>(),
        observe_frozen: |f| f.as_slice().to_vec(),
        model: BTreeSet::from([1_i32, 2, 3]),
        model_edit: |m| {
            m.insert(4);
            m.remove(&1);
        },
        model_observe: |m| m.iter().copied().collect::<Vec<_>>(),
    );
}

// ============================================================================
// Ordered Map (`family/ordered/{mutable,frozen}.rs`)
// ============================================================================

#[test]
fn ordered_map_read_rank_iter_entry_debug_batch_and_rejected_contracts() {
    let mut map = MutableOrderedMap::default();
    map.extend([(3_i32, 30_i32), (1, 10), (2, 20)]);
    let extra = [(4_i32, 40_i32), (2, 25)];
    map.extend(extra.iter().map(|(k, v)| (k, v)));
    assert_eq!(map[&2], 25);
    map[&2] = 22;
    assert_eq!(MapInsert::insert(&mut map, 5, 50), None);
    assert_eq!(LookupRef::get_key_value(&map, &5), Some((&5, &50)));
    assert_eq!(MapRemove::remove_entry(&mut map, &5), Some((5, 50)));
    assert_eq!(OrderedEntries::first_key_value(&map), Some((&1, &10)));
    assert_eq!(OrderedEntries::last_key_value(&map), Some((&4, &40)));
    assert_eq!(
        RangeEntries::range_entries(&map, 2..=3)
            .map(|(k, v)| (*k, *v))
            .collect::<Vec<_>>(),
        [(2, 22), (3, 30)]
    );
    assert!(format!("{map:?}").contains("22"));

    // Entry Debug for both Occupied and Vacant + Owned/Borrowed IntoIterator.
    {
        let occ = map.entry(1);
        assert!(format!("{occ:?}").contains("Occupied"));
        if let OrdEntry::Occupied(o) = occ {
            assert!(format!("{o:?}").contains("OccupiedEntry"));
        }
        let vac = map.entry(99);
        assert!(format!("{vac:?}").contains("Vacant"));
        if let OrdEntry::Vacant(v) = vac {
            assert!(format!("{v:?}").contains("VacantEntry"));
        }
    }

    let expected = [(1_i32, 10_i32), (2, 22), (3, 30), (4, 40)];
    assert_frost_iter!(
        scope: ContractScope::new("mutable_ordered_map_ref", "alloc"),
        step: "ref_iter",
        model: &expected,
        make_iter: || (&map).into_iter().map(|(k, v)| (*k, *v)),
        flags: [back, exact, fused],
    );
    for (_, v) in &mut map {
        *v += 1;
    }
    let bumped = [(1_i32, 11_i32), (2, 23), (3, 31), (4, 41)];
    assert_frost_iter!(
        scope: ContractScope::new("mutable_ordered_map_into", "alloc"),
        step: "into_iter",
        model: &bumped,
        make_iter: || map.clone().into_iter(),
        flags: [back, exact, fused],
    );

    // FrozenOrderedMap: as_slice, get_index, rank, contains_key, first/last, range_entries, Debug, IntoIter.
    let frozen: FrozenOrderedMap<i32, i32> = map.clone().compact();
    assert_eq!(frozen.as_slice(), &bumped);
    assert_eq!(Len::len(&frozen), 4);
    assert_eq!(frozen.get_index(0), Some((&1, &11)));
    assert_eq!(frozen.get_index(3), Some((&4, &41)));
    assert_eq!(frozen.get_index(4), None);
    assert_eq!(frozen.rank(&2), Ok(1));
    assert_eq!(frozen.rank(&0), Err(0));
    assert_eq!(frozen.rank(&5), Err(4));
    assert!(frozen.contains_key(&3) && !frozen.contains_key(&9));
    assert_eq!(OrderedEntries::first_key_value(&frozen), Some((&1, &11)));
    assert_eq!(OrderedEntries::last_key_value(&frozen), Some((&4, &41)));
    assert_eq!(
        RangeEntries::range_entries(&frozen, 2..=3)
            .map(|(k, v)| (*k, *v))
            .collect::<Vec<_>>(),
        [(2, 23), (3, 31)]
    );
    assert!(format!("{frozen:?}").contains("41"));
    assert!(format!("{:?}", frozen.iter()).contains("31"));
    assert_eq!((&frozen).into_iter().count(), 4);
    assert_eq!(Entries::entries(&frozen).count(), 4);
    assert_frost_iter!(
        scope: ContractScope::new("frozen_ordered_map_into", "alloc"),
        step: "sorted_into_iter",
        model: &bumped,
        make_iter: || frozen.clone().into_iter(),
        flags: [back, exact, fused],
    );
}

#[test]
fn ordered_map_batch_rejected_and_unwind_contracts() {
    // BatchValueRef + move-only try_from_sorted_unique rejection + Ord unwind.
    let counters = QueryCounters::default();
    let f_batch: FrozenOrderedMap<CountedKey<i32>, i32> = [(1, 10), (3, 30), (5, 50)]
        .into_iter()
        .map(|(k, v)| (CountedKey::new(k, &counters), v))
        .collect();
    let qs: Vec<CountedKey<i32>> = [1, 2, 5, 5, 9]
        .into_iter()
        .map(|k| CountedKey::new(k, &counters))
        .collect();
    let s0 = -1_i32;
    let s1 = -2_i32;
    let f_ref = &f_batch;
    assert_frost_batch!(
        scope: ContractScope::new("frozen_ordered_map_batch", "alloc"),
        method: "get_batch",
        receiver: &f_ref,
        queries: &qs,
        scalar: |m: &&FrozenOrderedMap<CountedKey<i32>, i32>, q| (*m).get(q).copied(),
        batch: |m: &&FrozenOrderedMap<CountedKey<i32>, i32>, q, o| BatchValueRef::get_batch(*m, q, o),
        trait_batch: |m: &&FrozenOrderedMap<CountedKey<i32>, i32>, q, o| {
            <FrozenOrderedMap<CountedKey<i32>, i32> as BatchValueRef<CountedKey<i32>>>::get_batch(
                *m, q, o,
            );
        },
        oracle: |_idx, q| ([1, 3, 5].contains(q.value())).then_some(*q.value() * 10),
        fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
        snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
        project_out: |slot| slot.copied(),
        query_count: || counters.total(),
    );

    assert_frost_rejected!(
        scope: ContractScope::new("frozen_ordered_map", "alloc"),
        step: "not_sorted_unique",
        fresh: |tracker| {
            let v = vec![(2_i32, tracker.track(20_usize)), (1, tracker.track(10))];
            (v, vec![(2, 20), (1, 10)])
        },
        try_build: FrozenOrderedMap::try_from_sorted_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err| assert_eq!(err.index, 1),
        identities: |v| v.iter().map(|(k, t)| (*k, *t.value())).collect(),
        retry: |mut recovered, _tracker| {
            recovered.sort_by_key(|(k, _)| *k);
            let built = FrozenOrderedMap::try_from_sorted_unique(recovered)?;
            assert_eq!(built.len(), 2);
            Ok::<_, frost_core::Rejected<_, frost_core::NotSortedUnique>>(built)
        },
    );

    assert_frost_unwind!(
        scope: ContractScope::new("ordered_map_unwind", "alloc"),
        step: "insert_ord_panic",
        operation: Operation::Compare,
        trigger_calls: &[1],
        fresh: |probe, tracker| {
            let mut m = MutableOrderedMap::new();
            m.insert(probe.wrap(1_i32), tracker.track(10_usize));
            (m, probe.wrap(2_i32), Some(tracker.track(20_usize)))
        },
        act: |(m, k, v_opt)| {
            let v = v_opt.take().expect("fresh");
            let _ = m.insert(k.clone(), v);
        },
        check_after: |(m, _, _), _tracker| assert_eq!(m.len(), 1),
    );
}

// ============================================================================
// MutableVec & FrozenVec (`family/vec/{mutable,frozen}.rs`)
// ============================================================================

#[test]
fn vec_family_read_mutations_conversions_reclaim_and_drop_contracts() {
    let mut mv = MutableVec::<i32>::default();
    Push::push(&mut mv, 1);
    TryPush::try_push(&mut mv, 1).expect("try_push");
    mv.extend(&[2, 2, 3, 2]);
    mv.dedup_by(|a, b| *a == *b);
    assert_eq!(mv, [1, 2, 3, 2]);
    mv.resize(6, 9);
    assert_eq!(mv, vec![1, 2, 3, 2, 9, 9]);
    assert_eq!(mv, [1, 2, 3, 2, 9, 9][..]);

    // DerefMut, AsRef, AsMut, Borrow, BorrowMut, From<Box/[T; N]/&[T]>, Debug.
    mv[0] = 10;
    mv.as_mut()[1] = 20;
    let bm: &mut [i32] = mv.borrow_mut();
    bm[2] = 30;
    let br: &[i32] = mv.borrow();
    assert_eq!(br, mv.as_ref());
    assert!(format!("{mv:?}").contains("30"));

    let from_box = MutableVec::from(vec![1_i32, 2].into_boxed_slice());
    let from_arr = MutableVec::from([1_i32, 2]);
    let from_slice = MutableVec::from(&[1_i32, 2][..]);
    assert_eq!(from_box, from_arr);
    assert_eq!(from_arr, from_slice);
    assert_eq!(Len::len(&from_box), 2);
    assert_eq!(
        Elements::elements(&from_box).copied().collect::<Vec<_>>(),
        [1, 2]
    );

    // FreezeWith<Compact> and FreezeWith<Inline<4>>.
    let fv_inline = from_box.clone().freeze_with(Inline::<4>);
    assert!(fv_inline.is_inline());
    let fv: FrozenVec<i32> = from_box.compact();
    assert_eq!(fv, [1, 2]);
    assert_eq!(fv, vec![1, 2]);
    assert_eq!(fv, [1, 2][..]);
    assert_eq!(fv.as_ref(), &[1, 2]);
    let f_br: &[i32] = fv.borrow();
    assert_eq!(f_br, &[1, 2]);
    assert!(format!("{fv:?}").contains('2'));
    assert_eq!(Len::len(&fv), 2);
    assert_eq!(Elements::elements(&fv).copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!((&fv).into_iter().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(
        FrozenVec::from([5_i32, 6]).into_boxed_slice().as_ref(),
        &[5, 6]
    );
    assert!(FrozenVec::<i32>::default().is_empty());

    // Borrowed & mut & owned iterators on MutableVec + FrozenVec.
    let mut seq = MutableVec::from([10_i32, 20, 30, 40]);
    assert_eq!(
        (&seq).into_iter().copied().collect::<Vec<_>>(),
        [10, 20, 30, 40]
    );
    for x in &mut seq {
        *x += 5;
    }
    assert_frost_iter!(
        scope: ContractScope::new("mutable_vec_owned", "alloc"),
        step: "into_iter",
        model: &[15_i32, 25, 35, 45],
        make_iter: || seq.clone().into_iter(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: ContractScope::new("frozen_vec_owned", "alloc"),
        step: "into_iter",
        model: &[15_i32, 25, 35, 45],
        make_iter: || seq.clone().freeze().into_iter(),
        flags: [back, exact, fused],
    );

    assert_frost_reclaim!(
        scope: ContractScope::new("frozen_vec_reclaim", "alloc"),
        fresh: |tracker| (0..4_usize).map(|i| tracker.track(i)).collect::<Vec<_>>(),
        seal: FrozenVec::from,
        reclaim: FrozenVec::into_vec,
        observe_raw: |v| v.iter().map(|t| *t.value()).collect::<Vec<_>>(),
        observe_sealed: |f| f.iter().map(|t| *t.value()).collect::<Vec<_>>(),
        identity_raw: |v| Some(v.as_ptr() as usize),
        identity_sealed: |f| Some(f.as_ptr() as usize),
        expected_drops: 4,
    );

    assert_frost_iter!(
        scope: ContractScope::new("frozen_vec_drop", "alloc"),
        sizes: &[0, 1, 2, 3, 7],
        make_owned_iter: |n, tracker| {
            let fv: FrozenVec<DropTracked<usize>> = (0..n).map(|i| tracker.track(i)).collect();
            fv.into_iter()
        },
        flags: [owned_drop],
    );
}

// ============================================================================
// Bags, Multimaps, and Bimaps (`family/{bag,multimap,bimap}/*`)
// ============================================================================

#[test]
fn ordered_bag_algebra_value_round_trip_and_overflow_contracts() {
    type BagIn = Vec<(u64, u64)>;
    let cases: Vec<(&str, BagIn, BagIn)> = vec![
        ("empty", vec![], vec![]),
        ("disjoint", vec![(1, 2)], vec![(2, 3)]),
        (
            "overlap",
            vec![(1, 3), (2, 1), (3, 0)],
            vec![(1, 1), (2, 4), (4, 2)],
        ),
    ];
    let build = |xs: &BagIn| FrozenOrderedBag::try_from_counts(xs.clone()).expect("valid bag");
    let proj = |b: &FrozenOrderedBag<u64>| b.as_slice().to_vec();

    assert_frost_algebra!(
        scope: ContractScope::new("ordered_bag_sum", "alloc"),
        op: "sum",
        cases: &cases,
        commutative: true,
        build_left: build,
        build_right: build,
        apply: |a, b| a.sum(b).expect("no overflow"),
        project: proj,
        model_op: |l, r| {
            let mut m: BTreeMap<u64, u64> = BTreeMap::new();
            for &(k, c) in l.iter().chain(r.iter()) {
                *m.entry(k).or_insert(0) += c;
            }
            m.into_iter().filter(|&(_, c)| c > 0).collect::<Vec<_>>()
        },
    );

    assert_frost_algebra!(
        scope: ContractScope::new("ordered_bag_diff", "alloc"),
        op: "difference",
        cases: &cases,
        commutative: false,
        build_left: build,
        build_right: build,
        apply: |a, b| a.difference(b).expect("monus never overflows"),
        project: proj,
        model_op: |l, r| {
            let mut ml: BTreeMap<u64, u64> = BTreeMap::new();
            for &(k, c) in l {
                *ml.entry(k).or_insert(0) += c;
            }
            for &(k, c) in r {
                if let Some(slot) = ml.get_mut(&k) {
                    *slot = slot.saturating_sub(c);
                }
            }
            ml.into_iter().filter(|&(_, c)| c > 0).collect::<Vec<_>>()
        },
    );

    // Checked overflow leaves operands unchanged; round-trip & Debug.
    let big = FrozenOrderedBag::try_from_counts(vec![(1_u64, u64::MAX)]).expect("max");
    let one = FrozenOrderedBag::try_from_counts(vec![(1_u64, 1)]).expect("one");
    assert!(big.sum(&one).is_err());

    assert_frost_round_trip!(
        scope: ContractScope::new("ordered_bag_rt", "alloc"),
        fresh: || {
            let mut b = MutableOrderedBag::new();
            b.try_add(1_u64, 2).expect("ok");
            b.try_add(2, 3).expect("ok");
            b
        },
        freeze: MutableOrderedBag::freeze,
        thaw: FrozenOrderedBag::thaw,
        edit: |b| {
            b.try_add(3, 1).expect("ok");
            let _ = b.remove(&1, 1);
        },
        observe_mut: |b| b.iter().map(|(k, c)| (*k, c)).collect::<Vec<_>>(),
        observe_frozen: |f| f.as_slice().to_vec(),
        model: BTreeMap::from([(1_u64, 2_u64), (2, 3)]),
        model_edit: |m| {
            m.insert(3, 1);
            *m.get_mut(&1).expect("k1") -= 1;
        },
        model_observe: |m| m.iter().map(|(k, c)| (*k, *c)).collect::<Vec<_>>(),
    );
}

#[test]
fn ordered_multimap_and_bimap_batch_round_trip_and_conflict_contracts() {
    // Sequence multimap & set multimap BatchMultimapSliceRef + round-trip.
    let counters = QueryCounters::default();
    let mut mm = MutableOrderedMultimap::new();
    mm.insert(CountedKey::new(1_i32, &counters), 10);
    mm.insert(CountedKey::new(1_i32, &counters), 20);
    mm.insert(CountedKey::new(3_i32, &counters), 30);
    let fmm: FrozenOrderedMultimap<CountedKey<i32>, i32> = mm.freeze();
    let qs: Vec<CountedKey<i32>> = [1, 2, 3, 1, 9]
        .into_iter()
        .map(|k| CountedKey::new(k, &counters))
        .collect();
    let s0: &[i32] = &[999];
    let s1: &[i32] = &[888, 777];
    let fmm_ref = &fmm;
    assert_frost_batch!(
        scope: ContractScope::new("ordered_multimap_batch", "alloc"),
        method: "get_values_batch",
        receiver: &fmm_ref,
        queries: &qs,
        scalar: |c: &&FrozenOrderedMultimap<CountedKey<i32>, i32>, q| {
            MultimapSliceRef::get_values(*c, q).to_vec()
        },
        batch: |c: &&FrozenOrderedMultimap<CountedKey<i32>, i32>, q, o| {
            BatchMultimapSliceRef::get_values_batch(*c, q, o);
        },
        trait_batch: |c: &&FrozenOrderedMultimap<CountedKey<i32>, i32>, q, o| {
            <FrozenOrderedMultimap<CountedKey<i32>, i32> as BatchMultimapSliceRef<
                CountedKey<i32>,
            >>::get_values_batch(*c, q, o);
        },
        oracle: |_idx, q| match *q.value() {
            1 => vec![10, 20],
            3 => vec![30],
            _ => vec![],
        },
        fresh_slots: |len, pass| vec![if pass == 0 { s0 } else { s1 }; len],
        snapshot_slot: |slot| (slot.as_ptr() as usize, slot.len()),
        project_out: |slot| slot.to_vec(),
        query_count: || counters.total(),
    );

    let mut set_mm = MutableOrderedSetMultimap::new();
    assert!(set_mm.insert(1_i32, 20));
    assert!(set_mm.insert(1_i32, 10));
    assert!(!set_mm.insert(1_i32, 10));
    let frozen_set_mm: FrozenOrderedSetMultimap<i32, i32> = set_mm.freeze();
    assert_eq!(frozen_set_mm.get_values(&1), &[10, 20]);
    assert!(format!("{:?}", frozen_set_mm.iter()).contains("OrderedFibers"));
    assert_eq!(frozen_set_mm.thaw().get_values(&1), &[10, 20]);

    // Ordered Bimap: assert_bimap_pair_conformance!
    let pairs = [(1_i32, 10_i32), (2, 20), (3, 30)];
    assert_bimap_pair_conformance!(
        pairs,
        |ps: Vec<(i32, i32)>| FrozenBimap::<i32, i32>::try_from_pairs(ps).expect("valid"),
        |b: &FrozenBimap<i32, i32>, l| b.get_by_left(&l).copied(),
        |b: &FrozenBimap<i32, i32>, r| b.get_by_right(&r).copied(),
    );
}

#[test]
fn ordered_bimap_round_trip_and_conflict_recovery_contract() {
    assert_frost_rejected!(
        scope: ContractScope::new("frozen_ordered_bimap", "alloc"),
        step: "duplicate_right_conflict",
        fresh: |tracker| {
            let v = vec![
                (tracker.track(1_i32), tracker.track(10_i32)),
                (tracker.track(2_i32), tracker.track(10_i32)),
            ];
            (v, vec![(1, 10), (2, 10)])
        },
        try_build: FrozenBimap::<DropTracked<i32>, DropTracked<i32>>::try_from_pairs,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &frost_core::bimap::BimapError| {
            assert_eq!(*err, frost_core::bimap::BimapError::RightConflict { first: 0, second: 1 });
        },
        identities: |v| v.iter().map(|(l, r)| (*l.value(), *r.value())).collect(),
        retry: |mut recovered, _tracker| {
            let _ = recovered.pop();
            let bm = FrozenBimap::<DropTracked<i32>, DropTracked<i32>>::try_from_pairs(recovered)?;
            assert_eq!(bm.len(), 1);
            let mut thawed: MutableOrderedBimap<_, _> = bm.thaw();
            assert_eq!(thawed.len(), 1);
            let probe = DropTracker::default();
            assert!(thawed.remove_left(&probe.track(1)).is_some());
            Ok::<_, frost_core::Rejected<_, frost_core::bimap::BimapError>>(thawed)
        },
    );

    assert_frost_round_trip!(
        scope: ContractScope::new("ordered_bimap_rt", "alloc"),
        fresh: || {
            let mut bm = MutableOrderedBimap::default();
            bm.try_insert(1_i32, "a").expect("ok");
            bm.try_insert(2, "b").expect("ok");
            bm
        },
        freeze: MutableOrderedBimap::freeze,
        thaw: BimapThaw::thaw,
        edit: |bm| {
            bm.try_insert(3, "c").expect("ok");
            assert_eq!(bm.remove_right("a"), Some((1, "a")));
        },
        observe_mut: |bm| {
            (bm.len(), bm.get_by_left(&2).copied(), bm.get_by_right("c").copied())
        },
        observe_frozen: |fb| {
            (fb.len(), fb.get_by_left(&2).copied(), fb.get_by_right("c").copied())
        },
        model: BTreeMap::from([(1_i32, "a"), (2, "b")]),
        model_edit: |m| {
            m.insert(3, "c");
            m.remove(&1);
        },
        model_observe: |m| {
            let left_of_c = m.iter().find_map(|(&k, &v)| (v == "c").then_some(k));
            (m.len(), m.get(&2).copied(), left_of_c)
        },
    );
}

// ============================================================================
// Hashed families (`#[cfg(feature = "std")]`): HashMap, HashSet, HashBag,
// HashMultimap, HashBimap
// ============================================================================

#[cfg(feature = "std")]
mod hashed_family_contracts {
    use std::collections::{BTreeMap, HashMap, HashSet};

    use frost_stored::adaptive::AdaptiveHash;
    use frost_stored::family::bimap::{BimapThaw, MutableHashBimap};
    use frost_stored::family::hash_map::Entry as HashEntry;
    use frost_stored::family::{
        FrozenHashBag, FrozenHashMap, FrozenHashMultimap, FrozenHashSet, FrozenHashSetMultimap,
        MutableHashBag, MutableHashMap, MutableHashMultimap, MutableHashSet,
        MutableHashSetMultimap,
    };
    use frost_stored::profile::{FrozenBimap, Hashed, Stored};
    use frost_stored::read::{
        BatchContains, BatchValueRef, Elements, Entries, Len, LookupRef, SetContains, SetGet,
    };
    use frost_stored::write::{MapInsert, MapRemove, SetInsert, SetRemove};
    use frost_stored::{CompactExt, FreezeWith};
    use frost_test_support::contracts::{ContractScope, DeterministicBuildHasher, TaggedKey};
    use frost_test_support::trackers::{CountedKey, Operation, QueryCounters};
    use frost_test_support::{
        assert_bimap_pair_conformance, assert_frost_batch, assert_frost_iter, assert_frost_read,
        assert_frost_rep, assert_frost_round_trip, assert_frost_set_laws, assert_frost_unwind,
        assert_frost_value,
    };

    #[test]
    fn hash_map_entry_api_mutations_iterators_and_batch_contracts() {
        let mut map = MutableHashMap::with_capacity_and_hasher(8, DeterministicBuildHasher::new(1));
        assert!(MutableHashMap::<i32, i32>::with_capacity(4).is_empty());
        assert_eq!(*map.hasher(), DeterministicBuildHasher::new(1));

        // Exhaustive Entry / OccupiedEntry / VacantEntry coverage + Debug.
        assert_eq!(*map.entry(String::from("a")).key(), "a");
        *map.entry(String::from("a")).or_insert(10) += 1;
        assert_eq!(map.get("a"), Some(&11));
        *map.entry(String::from("a"))
            .and_modify(|v| *v += 9)
            .or_insert(999) += 0;
        assert_eq!(map.get("a"), Some(&20));

        assert_eq!(
            *map.entry(String::from("b"))
                .or_insert_with_key(|k| i32::try_from(k.len()).expect("short key")),
            1
        );
        assert_eq!(*map.entry(String::from("c")).or_default(), 0);

        {
            let e_occ = map.entry(String::from("a"));
            assert!(format!("{e_occ:?}").contains("Occupied"));
            if let HashEntry::Occupied(mut o) = e_occ {
                assert_eq!(o.key(), "a");
                assert_eq!(*o.get(), 20);
                *o.get_mut() += 5;
                assert_eq!(o.insert(30), 25);
                assert!(format!("{o:?}").contains("OccupiedEntry"));
                assert_eq!(o.remove_entry(), (String::from("a"), 30));
            }
        }
        {
            let e_vac = map.entry(String::from("vac"));
            assert!(format!("{e_vac:?}").contains("Vacant"));
            if let HashEntry::Vacant(v) = e_vac {
                assert!(format!("{v:?}").contains("VacantEntry"));
                assert_eq!(v.into_key(), "vac");
            }
        }
        map.insert(String::from("d"), 40);
        if let HashEntry::Occupied(o) = map.entry(String::from("d")) {
            assert_eq!(o.remove(), 40);
        }

        // reserve, try_reserve (ok + overflow), shrink_to_fit, retain, iter_mut, values_mut, drain, clear.
        map.reserve(16);
        assert!(map.try_reserve(8).is_ok());
        assert!(map.try_reserve(usize::MAX).is_err());
        map.shrink_to_fit();
        for v in map.values_mut() {
            *v += 100;
        }
        for (_, v) in &mut map {
            *v += 1;
        }
        map.retain(|k, _| k != "c");
        assert_eq!(map.remove_entry("b"), Some((String::from("b"), 102)));
        map.extend([(String::from("x"), 1), (String::from("y"), 2)]);
        assert_eq!(map.drain().count(), 2);
        assert!(map.is_empty());
        map.clear();

        // Extend<(&K, &V)>, IntoIterator, PartialEq, Debug, FreezeWith<Compact> & FreezeWith<AdaptiveHash>.
        let mut imap = MutableHashMap::<i32, i32, DeterministicBuildHasher>::default();
        let pairs = [(1_i32, 10_i32), (2, 20), (3, 30)];
        imap.extend(pairs.iter().map(|(k, v)| (k, v)));
        let imap_eq =
            MutableHashMap::from_iter_with_hasher(pairs, DeterministicBuildHasher::new(0));
        let imap_diff =
            MutableHashMap::from_iter_with_hasher([(1, 10)], DeterministicBuildHasher::new(0));
        assert_frost_value!(
            scope: ContractScope::new("mutable_hash_map", "std"),
            a: &imap,
            equal: &imap_eq,
            different: &imap_diff,
            flags: [eq],
        );
        assert!(format!("{imap:?}").contains("20"));
        let _as_adaptive = imap.clone().freeze_with(AdaptiveHash::default());
        let frozen: FrozenHashMap<i32, i32, DeterministicBuildHasher> = imap.clone().compact();
        assert_eq!(frozen[&2], 20);
        assert_eq!(frozen.keys().count(), 3);
        assert_eq!(frozen.values().count(), 3);
        assert_eq!(frozen.clone().into_map().len(), 3);
        assert_eq!(frozen.clone().into_iter().count(), 3);
        assert_eq!((&frozen).into_iter().count(), 3);
        assert_eq!(imap.clone().into_iter().count(), 3);
        assert_eq!((&imap).into_iter().count(), 3);
        assert_eq!(FrozenHashMap::<i32, i32>::default().len(), 0);
        assert!(FrozenHashMap::<i32, i32>::try_from_unique([(1, 1), (1, 2)]).is_err());
        assert_eq!(FrozenHashMap::from(HashMap::from([(1, 10)])).len(), 1);
    }

    #[test]
    fn hash_map_batch_round_trip_and_unwind_contracts() {
        let counters = QueryCounters::default();
        let fm: FrozenHashMap<CountedKey<i32>, i32, DeterministicBuildHasher> =
            FrozenHashMap::from_iter_with_hasher(
                [(1, 10), (3, 30), (5, 50)]
                    .into_iter()
                    .map(|(k, v)| (CountedKey::new(k, &counters), v)),
                DeterministicBuildHasher::new(42),
            );
        let qs: Vec<CountedKey<i32>> = [1, 2, 5, 5, 9]
            .into_iter()
            .map(|k| CountedKey::new(k, &counters))
            .collect();
        let s0 = -1_i32;
        let s1 = -2_i32;
        let fm_ref = &fm;
        assert_frost_batch!(
            scope: ContractScope::new("frozen_hash_map_batch", "std"),
            method: "get_batch",
            receiver: &fm_ref,
            queries: &qs,
            scalar: |c: &&FrozenHashMap<CountedKey<i32>, i32, DeterministicBuildHasher>, q| {
                (*c).get(q).copied()
            },
            batch: |c: &&FrozenHashMap<CountedKey<i32>, i32, DeterministicBuildHasher>, q, o| {
                BatchValueRef::get_batch(*c, q, o);
            },
            trait_batch: |c: &&FrozenHashMap<CountedKey<i32>, i32, DeterministicBuildHasher>,
                          q,
                          o| {
                <FrozenHashMap<CountedKey<i32>, i32, DeterministicBuildHasher> as BatchValueRef<
                    CountedKey<i32>,
                >>::get_batch(*c, q, o);
            },
            oracle: |_idx, q| ([1, 3, 5].contains(q.value())).then_some(*q.value() * 10),
            fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
            snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
            project_out: |slot| slot.copied(),
            query_count: || counters.total(),
        );

        assert_frost_round_trip!(
            scope: ContractScope::new("hash_map_rt", "std"),
            fresh: || MutableHashMap::from_iter_with_hasher(
                [(1_i32, 10_i32), (2, 20)],
                DeterministicBuildHasher::new(3),
            ),
            freeze: MutableHashMap::freeze,
            thaw: FrozenHashMap::thaw,
            edit: |m| {
                let _ = MapInsert::insert(m, 3, 30);
                let _ = MapRemove::remove_entry(m, &1);
            },
            observe_mut: |m| Entries::entries(m).map(|(k, v)| (*k, *v)).collect::<BTreeMap<_, _>>(),
            observe_frozen: |f| Entries::entries(f).map(|(k, v)| (*k, *v)).collect::<BTreeMap<_, _>>(),
            model: BTreeMap::from([(1_i32, 10_i32), (2, 20)]),
            model_edit: |m| {
                m.insert(3, 30);
                m.remove(&1);
            },
            model_observe: Clone::clone,
        );

        assert_frost_unwind!(
            scope: ContractScope::new("hash_map_unwind", "std"),
            step: "insert_hash_panic",
            operation: Operation::Hash,
            trigger_calls: &[1],
            fresh: |probe, tracker| {
                let mut m = MutableHashMap::with_hasher(DeterministicBuildHasher::new(7));
                m.insert(probe.wrap(1_i32), tracker.track(10_usize));
                (m, probe.wrap(2_i32), Some(tracker.track(20_usize)))
            },
            act: |(m, k, v_opt)| {
                let v = v_opt.take().expect("fresh");
                let _ = m.insert(k.clone(), v);
            },
            check_after: |(m, _, _), _tracker| assert_eq!(m.len(), 1),
        );
    }

    #[test]
    fn hash_set_read_algebra_rep_iter_batch_and_mutations_contracts() {
        let mut ms = MutableHashSet::new();
        assert!(MutableHashSet::<i32>::with_capacity(8).is_empty());
        assert!(SetInsert::insert(&mut ms, 10_i32));
        assert!(SetInsert::insert(&mut ms, 20));
        assert!(SetInsert::insert(&mut ms, 30));
        assert_eq!(Len::len(&ms), 3);
        assert_eq!(SetGet::get(&ms, &20), Some(&20));
        assert!(SetRemove::remove(&mut ms, &30));
        assert_eq!(Elements::elements(&ms).count(), 2);
        assert_eq!(ms.clone().into_set().len(), 2);
        assert_eq!((&ms).into_iter().count(), 2);
        assert_eq!(MutableHashSet::from(HashSet::from([1, 2])).len(), 2);
        assert!(MutableHashSet::<i32>::try_from_unique([1, 1]).is_err());
        ms.clear();
        assert!(ms.is_empty());

        let fixtures: Vec<(&str, Vec<u64>)> = vec![
            ("empty", vec![]),
            ("one", vec![7]),
            ("n17", (0_u64..17).collect()),
        ];
        assert_frost_read!(
            scope: ContractScope::new("frozen_hash_set", "std"),
            fixtures: &fixtures,
            build: |xs| FrozenHashSet::from_iter_with_hasher(
                xs.iter().copied(),
                DeterministicBuildHasher::new(5),
            ),
            oracle: Clone::clone,
            len: FrozenHashSet::len,
            trait_len: <FrozenHashSet<u64, DeterministicBuildHasher> as Len>::len,
            is_empty: FrozenHashSet::is_empty,
            trait_is_empty: <FrozenHashSet<u64, DeterministicBuildHasher> as Len>::is_empty,
            observe: |s| Elements::elements(s).copied().collect(),
            normalize: |mut v| {
                v.sort_unstable();
                v
            },
        );

        assert_frost_set_laws!(
            scope: ContractScope::new("frozen_hash_set", "std"),
            universe: &[0, 1, 2, 3],
            build: |xs: &[u64]| FrozenHashSet::from_iter_with_hasher(
                xs.iter().copied(),
                DeterministicBuildHasher::new(9),
            ),
            project: |s: &FrozenHashSet<u64, DeterministicBuildHasher>| {
                let mut v: Vec<u64> = s.iter().copied().collect();
                v.sort_unstable();
                v
            },
            union: |a: &FrozenHashSet<u64, DeterministicBuildHasher>,
                    b: &FrozenHashSet<u64, DeterministicBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    a.union(b).copied(),
                    DeterministicBuildHasher::new(9),
                )
            },
            intersection: |a: &FrozenHashSet<u64, DeterministicBuildHasher>,
                           b: &FrozenHashSet<u64, DeterministicBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    a.intersection(b).copied(),
                    DeterministicBuildHasher::new(9),
                )
            },
            difference: |a: &FrozenHashSet<u64, DeterministicBuildHasher>,
                         b: &FrozenHashSet<u64, DeterministicBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    a.difference(b).copied(),
                    DeterministicBuildHasher::new(9),
                )
            },
            symmetric_difference: |a: &FrozenHashSet<u64, DeterministicBuildHasher>,
                                   b: &FrozenHashSet<u64, DeterministicBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    a.symmetric_difference(b).copied(),
                    DeterministicBuildHasher::new(9),
                )
            },
            union_count: FrozenHashSet::union_len,
            intersection_count: FrozenHashSet::intersection_len,
            difference_count: FrozenHashSet::difference_len,
            symmetric_difference_count: FrozenHashSet::symmetric_difference_len,
            is_subset: FrozenHashSet::is_subset,
            is_superset: FrozenHashSet::is_superset,
            is_disjoint: FrozenHashSet::is_disjoint,
        );
    }

    #[test]
    fn hash_set_rep_contract() {
        // [SET-REP] left representative retention on intersection + union.
        type PairTagged = (Vec<(i32, &'static str)>, Vec<(i32, &'static str)>);
        let rep_cases: Vec<(&str, PairTagged)> = vec![
            (
                "small_left",
                (
                    vec![(1, "L1"), (2, "L2")],
                    vec![(2, "R2"), (3, "R3"), (4, "R4")],
                ),
            ),
            (
                "large_left",
                (
                    vec![(2, "L2"), (3, "L3"), (4, "L4")],
                    vec![(1, "R1"), (2, "R2")],
                ),
            ),
        ];
        assert_frost_rep!(
            scope: ContractScope::new("frozen_hash_set_rep", "std"),
            step: "intersection_left_rep",
            cases: &rep_cases,
            unique_classes: true,
            build: |(l, r)| {
                let ls = FrozenHashSet::from_iter_with_hasher(
                    l.iter().map(|&(k, t)| TaggedKey::new(k, t)),
                    DeterministicBuildHasher::new(1),
                );
                let rs = FrozenHashSet::from_iter_with_hasher(
                    r.iter().map(|&(k, t)| TaggedKey::new(k, t)),
                    DeterministicBuildHasher::new(2),
                );
                FrozenHashSet::from_iter_with_hasher(
                    ls.intersection(&rs).copied(),
                    DeterministicBuildHasher::new(3),
                )
            },
            project_tags: |s| {
                let mut v: Vec<_> = s.iter().map(|k| (*k.key(), *k.tag())).collect();
                v.sort_by_key(|(k, _)| *k);
                v
            },
            expected_tags: |(l, r)| {
                let r_keys: HashSet<i32> = r.iter().map(|&(k, _)| k).collect();
                let mut out: Vec<_> = l
                    .iter()
                    .filter(|&&(k, _)| r_keys.contains(&k))
                    .copied()
                    .collect();
                out.sort_by_key(|(k, _)| *k);
                out
            },
            probe: |s, class| SetGet::get(s, &TaggedKey::new(*class, "q")).map(|k| *k.tag()),
        );
    }

    #[test]
    fn hash_set_iter_drop_and_batch_contracts() {
        // FrozenHashSet iterators (count/last/nth/min/max/Debug), into_set, into_hash_set, BatchContains.
        let fs: FrozenHashSet<i32, DeterministicBuildHasher> =
            FrozenHashSet::from_iter_with_hasher([10, 20, 30], DeterministicBuildHasher::new(1));
        assert!(format!("{fs:?}").contains("20"));
        assert!(format!("{:?}", fs.iter()).contains("20"));
        assert_eq!(fs.iter().min(), Some(&10));
        assert_eq!(fs.iter().max(), Some(&30));
        assert_eq!(fs.iter().count(), 3);
        assert!(fs.iter().last().is_some());
        assert!(fs.iter().nth(1).is_some());
        assert_eq!(fs.clone().into_set().len(), 3);
        assert_eq!(fs.clone().into_hash_set().len(), 3);
        assert_eq!(fs.clone().thaw().compact(), fs);
        assert_eq!(FrozenHashSet::<i32>::default().len(), 0);
        assert_eq!(FrozenHashSet::from(HashSet::from([1, 2])).len(), 2);

        assert_frost_iter!(
            scope: ContractScope::new("frozen_hash_set_drop", "std"),
            sizes: &[0, 1, 2, 3, 5],
            make_owned_iter: |n, tracker| {
                let s = FrozenHashSet::from_iter_with_hasher(
                    (0..n).map(|i| tracker.track(i)),
                    DeterministicBuildHasher::new(8),
                );
                s.into_iter()
            },
            flags: [owned_drop],
        );

        let counters = QueryCounters::default();
        let fc = FrozenHashSet::from_iter_with_hasher(
            [1_i32, 3, 5]
                .into_iter()
                .map(|k| CountedKey::new(k, &counters)),
            DeterministicBuildHasher::new(11),
        );
        let qs: Vec<CountedKey<i32>> = [1, 2, 5, 5, 9]
            .into_iter()
            .map(|k| CountedKey::new(k, &counters))
            .collect();
        assert_frost_batch!(
            scope: ContractScope::new("frozen_hash_set_batch", "std"),
            method: "contains_batch",
            receiver: &fc,
            queries: &qs,
            scalar: SetContains::contains,
            batch: BatchContains::contains_batch,
            trait_batch: <FrozenHashSet<CountedKey<i32>, DeterministicBuildHasher> as BatchContains<CountedKey<i32>>>::contains_batch,
            oracle: |_idx, q| [1, 3, 5].contains(q.value()),
            fresh_slots: |len, pass| vec![pass != 0; len],
            snapshot_slot: |b| *b,
            project_out: |b| *b,
            query_count: || counters.total(),
        );
    }

    #[test]
    fn hash_bag_multimap_and_bimap_contracts() {
        // HashBag round-trip & checked overflow.
        let mut hb = MutableHashBag::new();
        hb.try_add(1_i32, 2).expect("ok");
        hb.try_add(2, 3).expect("ok");
        let fhb: FrozenHashBag<i32> = hb.freeze();
        assert_eq!(fhb.count(&1), 2);
        assert_eq!(fhb.total_count(), 5);
        assert_eq!(fhb.thaw().count(&2), 3);

        // HashMultimap & HashSetMultimap round-trip.
        let mut hmm = MutableHashMultimap::new();
        hmm.insert(1_i32, 10_i32);
        hmm.insert(1, 20);
        let fhmm: FrozenHashMultimap<i32, i32> = hmm.freeze();
        assert_eq!(fhmm.get_values(&1), &[10, 20]);
        assert_eq!(fhmm.thaw().get_values(&1), &[10, 20]);

        let mut hash_set_mm = MutableHashSetMultimap::new();
        assert!(hash_set_mm.insert(1_i32, 20));
        assert!(hash_set_mm.insert(1, 10));
        assert!(!hash_set_mm.insert(1, 10));
        let frozen_hash_set_mm: FrozenHashSetMultimap<i32, i32> = hash_set_mm.freeze();
        assert_eq!(frozen_hash_set_mm.get_values(&1), &[10, 20]);
        assert_eq!(frozen_hash_set_mm.thaw().get_values(&1), &[10, 20]);

        // MutableHashBimap, FrozenBimap<Hashed, Hashed>, and mixed FrozenBimap<Stored, Hashed>.
        let pairs = [(1_i32, 10_i32), (2, 20), (3, 30)];
        assert_bimap_pair_conformance!(
            pairs,
            |ps: Vec<(i32, i32)>| {
                FrozenBimap::<i32, i32, Hashed, Hashed>::try_from_pairs(ps).expect("valid")
            },
            |b: &FrozenBimap<i32, i32, Hashed, Hashed>, l| b.get_by_left(&l).copied(),
            |b: &FrozenBimap<i32, i32, Hashed, Hashed>, r| b.get_by_right(&r).copied(),
        );
        assert_bimap_pair_conformance!(
            pairs,
            |ps: Vec<(i32, i32)>| {
                FrozenBimap::<i32, i32, Stored, Hashed>::try_from_pairs(ps).expect("valid")
            },
            |b: &FrozenBimap<i32, i32, Stored, Hashed>, l| b.get_by_left(&l).copied(),
            |b: &FrozenBimap<i32, i32, Stored, Hashed>, r| b.get_by_right(&r).copied(),
        );

        let mut mhb = MutableHashBimap::default();
        mhb.try_insert(1_i32, "a").expect("ok");
        mhb.try_insert(2, "b").expect("ok");
        assert!(mhb.try_insert(1, "c").is_err());
        let fhb_map = mhb.freeze();
        assert_eq!(fhb_map.get_by_left(&1), Some(&"a"));
        let mut thawed = fhb_map.thaw();
        assert_eq!(thawed.remove_left(&1), Some((1, "a")));
        assert_eq!(thawed.remove_right("b"), Some((2, "b")));
        assert!(thawed.is_empty());
        let fhm = FrozenHashMap::from(HashMap::from([(1, 2)]));
        assert_eq!(LookupRef::get_key_value(&fhm, &1), Some((&1, &2)));
        assert_eq!(LookupRef::get_key_value(&fhm, &99), None);
    }
}
