//! Parameterized P0 contract conformance suite for `frost-interval`
//! (`IntervalSet`, `FrozenIntervalSet`, `IntervalMap`, `RawIntervalMap`,
//! `FrozenIntervalMap`, `IntervalTree`, `FrozenIntervalTree`, `BooleanRegion` /
//! `CyclicSet` / `ProductSet` / `Universe`, and the `int-set` bridge).
#![cfg(feature = "interval")]
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::read::{BatchContains, BatchValueRef, SetContains, ValueRef};
use frost_interval::{
    BooleanRegion, Cut, CyclicDomain, CyclicInterval, CyclicIntervalExt, CyclicSet,
    FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree, Interval, IntervalMap, IntervalSet,
    IntervalTree, ProductSet, RawIntervalMap, Region, TreeError, TreeLimits, Universe,
    bounded_domain,
};
use frost_test_support::contracts::{ContractScope, TaggedKey};
use frost_test_support::trackers::DropTracked;
use frost_test_support::{
    assert_frost_algebra, assert_frost_batch, assert_frost_iter, assert_frost_queries,
    assert_frost_read, assert_frost_rejected, assert_frost_representatives,
    assert_frost_round_trip, assert_frost_set_laws, assert_frost_value, assert_interval,
};

bounded_domain!(ClockHour(u8) in 0..=23);
impl CyclicDomain for ClockHour {}

fn discrete_u8_points() -> Vec<u8> {
    (0_u8..=31).collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn interval_set_read_value_round_trip_algebra_batch_and_tree_splits() {
    let scope = ContractScope::new("FrozenIntervalSet", "interval");

    // Read contract (`R`): empty, singleton, pair, coalesced, full u8 range.
    let fixtures: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("singleton_zero", vec![0]),
        ("singleton_max", vec![u8::MAX]),
        ("pair_adjacent", vec![5, 6]),
        ("triple_gapped", vec![1, 3, 5]),
        ("n17_mixed", (0_u8..17).map(|i| i * 3).collect()),
    ];
    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u8>| {
            xs.iter()
                .map(|&v| Interval::singleton(v))
                .collect::<FrozenIntervalSet<u8>>()
        },
        oracle: |xs: &Vec<u8>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: |s: &FrozenIntervalSet<u8>| usize::try_from(s.count()).expect("u8 fits usize"),
        // `Region` exposes `is_empty` (checked below via UFCS) but intentionally has no
        // `len`/`count` trait method because unbounded/128-bit regions can exceed `usize`.
        // Cross-check inherent `count()` against `checked_count()` here instead of repeating `s.count()`.
        trait_len: |s: &FrozenIntervalSet<u8>| {
            usize::try_from(s.checked_count().expect("u8 fits u128")).expect("u8 fits usize")
        },
        is_empty: FrozenIntervalSet::is_empty,
        trait_is_empty: <FrozenIntervalSet<u8> as Region>::is_empty,
        observe: |s: &FrozenIntervalSet<u8>| s.iter().collect(),
        normalize: |v| v,
    );

    // Value laws (`Eq`, `Clone`, `Debug`) + operators (`|`, `&`, `-`, `^`, `!`) + words/edges.
    let empty_f = FrozenIntervalSet::<u8>::empty();
    let full_f = FrozenIntervalSet::<u8>::all();
    assert!(empty_f.is_empty() && !empty_f.is_all());
    assert!(!full_f.is_empty() && full_f.is_all() && full_f.count() == 256);
    assert_eq!(FrozenIntervalSet::<i128>::all().checked_count(), None);
    assert_eq!(
        FrozenIntervalSet::<i128>::of(0..10).checked_count(),
        Some(10)
    );

    let a = FrozenIntervalSet::<u8>::from_intervals([1..=3, 7..=9]);
    let a_other = FrozenIntervalSet::<u8>::from_intervals([7..=8, 9..=9, 1..=2, 2..=3]);
    let diff = FrozenIntervalSet::<u8>::of(1..=4);
    assert_eq!(a.intervals_with_edges().len(), 2);
    assert_ne!(a.words(), &[0_u32; 0]);
    assert!(a.heap_bytes() > 0);
    assert!(a.is_superset(&FrozenIntervalSet::of(2..=3)));
    assert!(a.is_superset_of_interval(2..=3));
    assert!(a.is_disjoint_from_interval(4..=6));
    assert_eq!((&a | &diff), a.union(&diff));
    assert_eq!((&a & &diff), a.intersection(&diff));
    assert_eq!((&a - &diff), a.difference(&diff));
    assert_eq!((&a ^ &diff), a.symmetric_difference(&diff));
    assert_eq!((!&a), a.complement());
    let word_rt = FrozenIntervalSet::<u8>::from_words(&a.to_words());
    assert_eq!(word_rt, a);

    assert_frost_value!(
        scope: scope.clone(),
        a: &a,
        equal: &a_other,
        different: &diff,
        flags: [eq],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &a,
        observe: |s: &FrozenIntervalSet<u8>| s.iter().collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenIntervalSet<u8>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_f),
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

    // Pointwise interval contract (`assert_interval!`) verifying segment count independently of member count.
    let pts = discrete_u8_points();
    let expected_pts: BTreeSet<u8> = [1, 2, 3, 7, 8, 9].into_iter().collect();
    assert_interval!(
        scope: scope.clone(),
        step: "disjoint_two_segments",
        collection: &a,
        domain_points: &pts,
        expected_segments: 2,
        observe_point: |s: &FrozenIntervalSet<u8>, p: &u8| s.contains(p),
        oracle_point: |p: &u8| expected_pts.contains(p),
        segment_count: FrozenIntervalSet::interval_count,
    );

    // Complete Boolean set algebra laws (`A`) across canonical + exhaustive small-universe pairs.
    assert_frost_set_laws!(
        scope: scope.clone(),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| {
            xs.iter()
                .map(|&v| Interval::singleton(u8::try_from(v).expect("small")))
                .collect::<FrozenIntervalSet<u8>>()
        },
        project: |s: &FrozenIntervalSet<u8>| s.iter().map(u64::from).collect(),
        union: FrozenIntervalSet::union,
        intersection: FrozenIntervalSet::intersection,
        difference: FrozenIntervalSet::difference,
        symmetric_difference: FrozenIntervalSet::symmetric_difference,
        union_count: |l: &FrozenIntervalSet<u8>, r: &FrozenIntervalSet<u8>| {
            usize::try_from(l.union(r).count()).expect("u8")
        },
        intersection_count: |l: &FrozenIntervalSet<u8>, r: &FrozenIntervalSet<u8>| {
            usize::try_from(l.intersection(r).count()).expect("u8")
        },
        difference_count: |l: &FrozenIntervalSet<u8>, r: &FrozenIntervalSet<u8>| {
            usize::try_from(l.difference(r).count()).expect("u8")
        },
        symmetric_difference_count: |l: &FrozenIntervalSet<u8>, r: &FrozenIntervalSet<u8>| {
            usize::try_from(l.symmetric_difference(r).count()).expect("u8")
        },
        is_subset: FrozenIntervalSet::is_subset,
        is_superset: FrozenIntervalSet::is_superset,
        is_disjoint: FrozenIntervalSet::is_disjoint,
    );

    // Freeze/thaw round-trip (`F`) between mutable `IntervalSet` and `FrozenIntervalSet`,
    // plus `Default`, `Clone`, `Debug`, `is_empty`, `heap_bytes`, `From<FrozenIntervalSet>`.
    let mut_default: IntervalSet<u8> = IntervalSet::default();
    assert!(mut_default.is_empty());
    assert_eq!(mut_default.boundary_count(), 0);
    assert_eq!(mut_default.interval_count(), 0);
    assert_eq!(mut_default.checked_count(), Some(0));
    assert_eq!(format!("{mut_default:?}"), "{}");
    let mut_from_owned: IntervalSet<u8> = IntervalSet::from(a.clone());
    assert_eq!(mut_from_owned.freeze(), a);
    assert!(!mut_from_owned.is_empty());
    assert!(mut_from_owned.heap_bytes() >= mut_default.heap_bytes());
    assert_eq!(mut_from_owned.clone(), mut_from_owned);
    assert_ne!(format!("{mut_from_owned:?}"), "");
    assert!(IntervalSet::<u8>::all().is_all());
    assert!(IntervalSet::<u8>::empty().complement().is_all());

    assert_frost_round_trip!(
        scope: ContractScope::new("IntervalSet", "interval"),
        fresh: || {
            let mut s: IntervalSet<u8> = [2_u8, 3, 10].into_iter().collect();
            s.extend([4_u8, 11]);
            s
        },
        freeze: |m: IntervalSet<u8>| m.freeze(),
        thaw: IntervalSet::from,
        edit: |m: &mut IntervalSet<u8>| {
            assert!(m.insert(0));
            assert!(!m.insert(0));
            assert!(m.insert(255));
            assert!(m.remove(&3));
            assert!(!m.remove(&3));
        },
        observe_mut: |m: &IntervalSet<u8>| m.freeze().iter().collect::<Vec<_>>(),
        observe_frozen: |f: &FrozenIntervalSet<u8>| f.iter().collect::<Vec<_>>(),
        model: [2_u8, 3, 4, 10, 11].into_iter().collect::<BTreeSet<u8>>(),
        model_edit: |model: &mut BTreeSet<u8>| {
            model.insert(0);
            model.insert(255);
            model.remove(&3);
        },
        model_observe: |model: &BTreeSet<u8>| model.iter().copied().collect::<Vec<_>>(),
    );

    // Batch contains (`B`) on both `FrozenIntervalSet` and `IntervalSet`.
    let batch_queries = vec![0_u8, 1, 2, 4, 7, 9, 10, 255];
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_batch",
        receiver: &a,
        queries: &batch_queries,
        scalar: |s: &FrozenIntervalSet<u8>, q: &u8| {
            let i = s.contains(q);
            let t = <FrozenIntervalSet<u8> as SetContains<u8>>::contains(s, q);
            assert_eq!(i, t);
            i
        },
        batch: |s: &FrozenIntervalSet<u8>, qs: &[u8], out: &mut [bool]| {
            <FrozenIntervalSet<u8> as BatchContains<u8>>::contains_batch(s, qs, out);
        },
        trait_batch: |s: &FrozenIntervalSet<u8>, qs: &[u8], out: &mut [bool]| {
            <FrozenIntervalSet<u8> as BatchContains<u8>>::contains_batch(s, qs, out);
        },
        oracle: |_idx, q: &u8| expected_pts.contains(q),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );
    let mut_batch_recv = IntervalSet::from(&a);
    assert_frost_batch!(
        scope: ContractScope::new("IntervalSet", "interval"),
        method: "contains_batch",
        receiver: &mut_batch_recv,
        queries: &batch_queries,
        scalar: |s: &IntervalSet<u8>, q: &u8| {
            let i = s.contains(q);
            let t = <IntervalSet<u8> as SetContains<u8>>::contains(s, q);
            assert_eq!(i, t);
            i
        },
        batch: |s: &IntervalSet<u8>, qs: &[u8], out: &mut [bool]| {
            <IntervalSet<u8> as BatchContains<u8>>::contains_batch(s, qs, out);
        },
        trait_batch: |s: &IntervalSet<u8>, qs: &[u8], out: &mut [bool]| {
            <IntervalSet<u8> as BatchContains<u8>>::contains_batch(s, qs, out);
        },
        oracle: |_idx, q: &u8| expected_pts.contains(q),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // Coverage target (`tree.rs`): grow `IntervalSet<u16>` past multiple leaf splits (140 isolated
    // even numbers -> 280 boundaries > 4 leaves) and delete across sibling rebalances & root collapse
    // down to empty, checking pointwise parity vs `BTreeSet`!
    let mut tree_set = IntervalSet::<u16>::empty();
    let mut oracle_set = BTreeSet::<u16>::new();
    for k in 0_u16..140 {
        let v = k * 2 + 2;
        assert_eq!(tree_set.insert(v), oracle_set.insert(v));
    }
    assert_eq!(tree_set.boundary_count(), 280);
    assert!(tree_set.heap_bytes() > 0);
    assert_eq!(tree_set.checked_count(), Some(140));
    // Delete from right-to-left and middle-out to exercise sibling borrows, merges, and root collapse.
    for k in (0_u16..140).rev() {
        let v = k * 2 + 2;
        assert_eq!(tree_set.remove(&v), oracle_set.remove(&v));
        if k % 35 == 0 {
            for probe in 0_u16..=284 {
                assert_eq!(tree_set.contains(&probe), oracle_set.contains(&probe));
            }
        }
    }
    assert!(tree_set.is_empty());
    assert_eq!(tree_set.boundary_count(), 0);
}

#[test]
#[allow(clippy::too_many_lines)]
fn interval_map_read_iter_value_representatives_batch_rejected_and_multibranch() {
    let scope = ContractScope::new("FrozenIntervalMap", "interval");

    let empty_f = FrozenIntervalMap::<u8, i32>::empty();
    let empty_m = IntervalMap::<u8, i32>::default();
    assert!(empty_f.is_empty() && empty_f.entry_count() == 0 && empty_f.boundary_count() == 0);
    assert!(empty_m.is_empty() && empty_m.entry_count() == 0 && empty_m.heap_bytes() == 0);
    assert_eq!(empty_m.checked_count(), Some(0));
    assert_eq!(format!("{empty_m:?}"), "{}");

    let fmap: FrozenIntervalMap<u8, i32> = FrozenIntervalMap::from_entries([
        (1_u8..=4, 10),
        (5_u8..=7, 10), // adjacent equal -> coalesces to 1..=7
        (10_u8..=15, 20),
        (12_u8..=14, 30), // overwrites middle -> 10..=11:20, 12..=14:30, 15..=15:20
    ]);
    let fmap_same = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed(1_u8, 7), 10),
        (Interval::closed(10_u8, 11), 20),
        (Interval::closed(12_u8, 14), 30),
        (Interval::closed(15_u8, 15), 20),
    ])
    .expect("disjoint");
    let fmap_diff = fmap.map_values(|v| v + 1);

    assert_eq!(fmap.entry_count(), 4);
    assert_eq!(fmap.checked_count(), Some(13));
    assert!(fmap.heap_bytes() > 0);
    assert!(fmap.boundary_count() > 0);
    assert_eq!(fmap.get_entry(&3).map(|(_, &v)| v), Some(10));
    assert_eq!(fmap.get_entry(&9), None);
    assert_eq!(fmap.gaps().count(), 256 - 13);
    assert_eq!(fmap.overlapping(11_u8..=13).entry_count(), 2);
    assert_eq!(fmap.entries_overlapping(11_u8..=13).rev().count(), 2);
    assert_eq!(fmap.entries_overlapping(Interval::empty()).count(), 0);
    assert_eq!(
        FrozenIntervalMap::from_set(&FrozenIntervalSet::of(2_u8..=5), 7).entry_count(),
        1
    );
    assert_eq!(
        fmap.overlay(&FrozenIntervalMap::from_entries([(8_u8..=9, 10)]))
            .get(&8),
        Some(&10)
    );
    assert_eq!(fmap.union_with(&fmap, |a, b| a + b).get(&13), Some(&60));
    assert_eq!(
        fmap.intersection_with(&fmap_diff, |a, b| a + b).get(&13),
        Some(&61)
    );
    assert_eq!(
        fmap.remove(&FrozenIntervalSet::of(12_u8..=14))
            .entry_count(),
        3
    );

    assert_frost_value!(
        scope: scope.clone(),
        a: &fmap,
        equal: &fmap_same,
        different: &fmap_diff,
        flags: [eq],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &fmap,
        observe: |m: &FrozenIntervalMap<u8, i32>| m.entries().map(|(r, &v)| (r, v)).collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenIntervalMap<u8, i32>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_f),
        nonempty: &fmap,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );

    let entry_model: Vec<(Interval<u8>, i32)> = vec![
        (Interval::closed(1, 7), 10),
        (Interval::closed(10, 11), 20),
        (Interval::closed(12, 14), 30),
        (Interval::closed(15, 15), 20),
    ];
    assert_frost_iter!(
        scope: scope.clone(),
        step: "frozen_map_entries",
        model: &entry_model,
        make_iter: || fmap.entries().map(|(r, &v)| (r, v)),
        flags: [back],
    );

    // Pointwise interval map check (`assert_interval!`).
    let pts = discrete_u8_points();
    let mut point_oracle = BTreeMap::new();
    for p in 1_u8..=7 {
        point_oracle.insert(p, 10_i32);
    }
    for p in 10_u8..=11 {
        point_oracle.insert(p, 20);
    }
    for p in 12_u8..=14 {
        point_oracle.insert(p, 30);
    }
    point_oracle.insert(15, 20);
    assert_interval!(
        scope: scope.clone(),
        step: "frozen_map_pointwise",
        collection: &fmap,
        domain_points: &pts,
        expected_segments: 4,
        observe_point: |m: &FrozenIntervalMap<u8, i32>, p: &u8| m.get(p).copied(),
        oracle_point: |p: &u8| point_oracle.get(p).copied(),
        segment_count: FrozenIntervalMap::entry_count,
    );

    // RawIntervalMap + left-representative retention (`assert_frost_representatives!`) on coalescing.
    let raw_map = RawIntervalMap::from_entries_by(
        [
            (0_u8..=2, TaggedKey::new(1_u8, "left")),
            (3_u8..=5, TaggedKey::new(1_u8, "right")),
        ],
        |a, b| a.key() == b.key(),
    );
    assert_eq!(raw_map.entry_count(), 1);
    assert_eq!(raw_map.get(&4).map(|v| *v.tag()), Some("left"));
    assert!(format!("{raw_map:?}").contains("RawIntervalMap"));
    let normalized = raw_map.normalize();
    assert_eq!(normalized.get(&4).map(|v| *v.tag()), Some("left"));

    let rep_cases = vec![(
        "adjacent_coalesce_keeps_left",
        vec![
            (
                Interval::closed(1_u8, 3),
                TaggedKey::new(7_u8, ("left", 0_usize)),
            ),
            (
                Interval::closed(4_u8, 6),
                TaggedKey::new(7_u8, ("right", 1_usize)),
            ),
            (
                Interval::closed(8_u8, 9),
                TaggedKey::new(9_u8, ("other", 2_usize)),
            ),
        ],
    )];
    assert_frost_representatives!(
        scope: scope.clone(),
        step: "coalesce_left_rep",
        cases: &rep_cases,
        unique_classes: true,
        build: |input: &Vec<(Interval<u8>, TaggedKey<u8>)>| {
            FrozenIntervalMap::try_from_disjoint(input.clone()).expect("disjoint")
        },
        project_tags: |m: &FrozenIntervalMap<u8, TaggedKey<u8>>| {
            m.entries().map(|(_, v)| (*v.key(), *v.tag())).collect()
        },
        expected_tags: |_input| vec![(7_u8, ("left", 0_usize)), (9_u8, ("other", 2_usize))],
        probe: |m: &FrozenIntervalMap<u8, TaggedKey<u8>>, class: &u8| {
            let p = if *class == 7 { 5_u8 } else { 8_u8 };
            m.get(&p).map(|v| *v.tag())
        },
    );

    // Lossless `!Clone` overlap rejection recovery (`O`) on `FrozenIntervalMap::try_from_disjoint`
    // and `IntervalMap::try_insert`.
    assert_frost_rejected!(
        scope: scope.clone(),
        step: "frozen_map_overlap_recovery",
        fresh: |tracker| {
            let entries = vec![
                (Interval::closed(1_u8, 5), tracker.track(10_u32)),
                (Interval::closed(4_u8, 8), tracker.track(20_u32)),
            ];
            (entries, vec![10_u32, 20])
        },
        try_build: FrozenIntervalMap::<u8, DropTracked<u32>>::try_from_disjoint,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |ov: &frost_interval::Overlap<u8>| {
            assert_eq!(ov.interval, Interval::closed(4_u8, 5));
        },
        identities: |v: &Vec<(Interval<u8>, DropTracked<u32>)>| {
            v.iter().map(|(_, t)| *t.value()).collect()
        },
        retry: |mut recovered: Vec<(Interval<u8>, DropTracked<u32>)>, _tracker| {
            recovered[1].0 = Interval::closed(6_u8, 8);
            let built = FrozenIntervalMap::try_from_disjoint(recovered)?;
            assert_eq!(built.entry_count(), 2);
            Ok::<_, frost_interval::DisjointError<u8, DropTracked<u32>>>(built)
        },
    );

    // Batch ValueRef (`B`) on `FrozenIntervalMap` and `IntervalMap`.
    let q_points = vec![0_u8, 1, 7, 8, 10, 13, 15, 16];
    let s0 = -1_i32;
    let s1 = -2_i32;
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_batch",
        receiver: &&fmap,
        queries: &q_points,
        scalar: |m: &&FrozenIntervalMap<u8, i32>, q: &u8| {
            let i = m.get(q).copied();
            let t = <FrozenIntervalMap<u8, i32> as ValueRef<u8>>::get_ref(*m, q).copied();
            assert_eq!(i, t);
            i
        },
        batch: |m: &&FrozenIntervalMap<u8, i32>, qs: &[u8], out: &mut [Option<&i32>]| {
            <FrozenIntervalMap<u8, i32> as BatchValueRef<u8>>::get_batch(*m, qs, out);
        },
        trait_batch: |m: &&FrozenIntervalMap<u8, i32>, qs: &[u8], out: &mut [Option<&i32>]| {
            <FrozenIntervalMap<u8, i32> as BatchValueRef<u8>>::get_batch(*m, qs, out);
        },
        oracle: |_idx, q: &u8| point_oracle.get(q).copied(),
        fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
        snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
        project_out: |slot| slot.copied(),
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // Multi-branch `IntervalMap` (> 64 entries so `Children::Branch` paths execute:
    // `at`, `partition`, `drain_into`, `fill`, `heap_bytes`, `splice`, `update_range`, `remove_entry`,
    // `take_overlapping`, `From<IntervalMap> for FrozenIntervalMap`).
    let mut big = IntervalMap::<u16, u32>::empty();
    for k in 0_u16..90 {
        assert!(big.try_insert(k * 3..=k * 3 + 1, u32::from(k)).unwrap());
    }
    assert!(!big.try_insert(Interval::empty(), 0).unwrap());
    assert!(big.try_insert(3_u16..=4, 999).is_err());
    assert_eq!(big.entry_count(), 90);
    assert!(big.heap_bytes() > 0);
    assert_eq!(big.checked_count(), Some(180));
    assert!(<IntervalMap<u16, u32> as SetContains<u16>>::contains(
        &big, &6
    ));
    assert_eq!(
        <IntervalMap<u16, u32> as ValueRef<u16>>::get_ref(&big, &6),
        Some(&2)
    );
    assert_ne!(format!("{big:?}"), "");

    big.insert(1_u16..=10, 777);
    big.remove(4_u16..=6);
    big.update_range(0_u16..=12, |old| old.map(|&v| v + 1).or(Some(500)));
    assert_eq!(big.get(&5), Some(&500));
    assert!(big.remove_entry(&198).is_some());
    assert!(big.remove_entry(&200).is_none());
    let taken = big.take_overlapping(240_u16..=260);
    assert_ne!(taken, [] as [(Interval<u16>, u32); 0]);
    let frozen_copy = big.freeze();
    let frozen_owned: FrozenIntervalMap<u16, u32> = big.into();
    assert_eq!(frozen_copy, frozen_owned);
}

#[test]
#[allow(clippy::too_many_lines)]
fn interval_tree_read_iter_round_trip_queries_and_rejected_contracts() {
    let scope = ContractScope::new("IntervalTree", "interval");

    let empty_tree: IntervalTree<u16, u32> = IntervalTree::default();
    assert!(empty_tree.is_empty());
    assert!(!empty_tree.overlaps(&Interval::empty()));
    let empty_frozen = empty_tree.freeze().expect("empty freeze");
    assert!(empty_frozen.is_empty() && empty_frozen.height() == 0);
    assert_eq!(empty_frozen.depth(), [] as [(Interval<u16>, u32); 0]);
    assert_eq!(empty_frozen.overlapping(&Interval::empty()).count(), 0);
    assert_eq!(empty_frozen.contained_in(&Interval::empty()).count(), 0);
    assert_eq!(empty_frozen.containing(&Interval::empty()).count(), 0);

    // Round-trip (`F`) on `IntervalTree` <-> `FrozenIntervalTree` preserving stable IDs!
    assert_frost_round_trip!(
        scope: scope.clone(),
        fresh: || {
            let mut t = IntervalTree::<u16, u32>::new();
            assert_eq!(t.try_insert(Interval::empty(), 0).unwrap(), None);
            t.try_insert(Interval::closed(1, 5), 10).unwrap();
            t.try_insert(Interval::closed(3, 8), 20).unwrap();
            t.try_insert(Interval::closed(3, 8), 30).unwrap();
            t
        },
        freeze: |m: IntervalTree<u16, u32>| m.freeze().expect("freeze"),
        thaw: |f: FrozenIntervalTree<u16, u32>| f.thaw().expect("thaw"),
        edit: |m: &mut IntervalTree<u16, u32>| {
            let second_id = m.entries().nth(1).expect("second").id;
            assert!(m.remove(second_id).expect("remove"));
            assert!(!m.remove(second_id).expect("missing remove"));
            m.try_insert(Interval::closed(6, 10), 40).unwrap();
        },
        observe_mut: |m: &IntervalTree<u16, u32>| {
            m.entries()
                .map(|e| (e.id.get(), *e.interval, *e.value))
                .collect::<Vec<_>>()
        },
        observe_frozen: |f: &FrozenIntervalTree<u16, u32>| {
            f.entries()
                .map(|e| (e.id.get(), *e.interval, *e.value))
                .collect::<Vec<_>>()
        },
        model: vec![
            (1_u64, Interval::closed(1_u16, 5), 10_u32),
            (2_u64, Interval::closed(3_u16, 8), 20_u32),
            (3_u64, Interval::closed(3_u16, 8), 30_u32),
        ],
        model_edit: |m: &mut Vec<(u64, Interval<u16>, u32)>| {
            m.retain(|(id, _, _)| *id != 2);
            m.push((4_u64, Interval::closed(6_u16, 10), 40_u32));
        },
        model_observe: |m: &Vec<(u64, Interval<u16>, u32)>| m.clone(),
    );

    // Brute-force overlap/stab/contained_in/containing/depth oracle (`assert_frost_queries!`)
    // plus `entries` DoubleEnded + ExactSize iterator contract.
    let raw_entries = vec![
        (Interval::closed(0_u16, 4), 1_u32),
        (Interval::closed(2_u16, 6), 2),
        (Interval::closed(2_u16, 6), 3),
        (Interval::closed(5_u16, 9), 4),
        (Interval::closed(10_u16, 12), 5),
    ];
    let frozen = FrozenIntervalTree::try_from_entries(raw_entries.clone()).expect("frozen tree");
    assert_eq!(frozen.len(), 5);
    assert!(frozen.height() >= 1);
    let expected_entries: Vec<(u64, Interval<u16>, u32)> = raw_entries
        .iter()
        .enumerate()
        .map(|(i, (iv, v))| ((i + 1) as u64, *iv, *v))
        .collect();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "frozen_tree_entries",
        model: &expected_entries,
        make_iter: || frozen.entries().map(|e| (e.id.get(), *e.interval, *e.value)),
        flags: [back, exact],
    );

    let fixtures = vec![("five_overlapping", raw_entries.clone())];
    assert_frost_queries!(
        scope: scope.clone(),
        step: "tree_overlapping_oracle",
        fixtures: &fixtures,
        build: |es: &Vec<(Interval<u16>, u32)>| {
            FrozenIntervalTree::try_from_entries(es.clone()).expect("tree")
        },
        queries: |_| vec![
            Interval::closed(0_u16, 0),
            Interval::closed(3_u16, 5),
            Interval::closed(7_u16, 8),
            Interval::closed(13_u16, 15),
        ],
        query: |t: &FrozenIntervalTree<u16, u32>, q: &Interval<u16>| {
            let mut ids: Vec<u64> = t.overlapping(q).map(|e| e.id.get()).collect();
            ids.sort_unstable();
            ids
        },
        trait_query: |t: &FrozenIntervalTree<u16, u32>, q: &Interval<u16>| {
            let mut ids: Vec<u64> = t.overlapping(q).map(|e| e.id.get()).collect();
            ids.sort_unstable();
            ids
        },
        model: |es: &Vec<(Interval<u16>, u32)>, q: &Interval<u16>| {
            es.iter()
                .enumerate()
                .filter_map(|(i, (iv, _))| (!iv.intersection(q).is_empty()).then_some((i + 1) as u64))
                .collect::<Vec<_>>()
        },
        relation: |_q, obs: &Vec<u64>, exp: &Vec<u64>| {
            if obs == exp { Ok(()) } else { Err(format!("got {obs:?}, expected {exp:?}")) }
        },
    );

    // Verify stab, contained_in, containing, depth, and FusedIterator on TreeMatches.
    let mut stab_ids: Vec<u64> = frozen.stab(&3).map(|e| e.id.get()).collect();
    stab_ids.sort_unstable();
    assert_eq!(stab_ids, vec![1, 2, 3]);
    let mut inside_ids: Vec<u64> = frozen
        .contained_in(&Interval::closed(1, 7))
        .map(|e| e.id.get())
        .collect();
    inside_ids.sort_unstable();
    assert_eq!(inside_ids, vec![2, 3]);
    let mut cover_ids: Vec<u64> = frozen
        .containing(&Interval::closed(3, 4))
        .map(|e| e.id.get())
        .collect();
    cover_ids.sort_unstable();
    assert_eq!(cover_ids, vec![1, 2, 3]);
    let mut matches = frozen.stab(&99);
    assert!(matches.next().is_none());
    assert!(matches.next().is_none());
    assert_ne!(format!("{matches:?}"), "");
    let depth = frozen.depth();
    assert_ne!(depth, [] as [(Interval<u16>, u32); 0]);

    // Lossless `!Clone` rejection recovery (`O`) on RecordLimit & IdExhausted + Display for all 5 TreeError variants.
    let tight_records = TreeLimits {
        max_records: 1,
        ..TreeLimits::default()
    };
    assert_frost_rejected!(
        scope: scope.clone(),
        step: "tree_record_limit",
        fresh: |tracker| {
            let entries = vec![
                (Interval::closed(1_u16, 2), tracker.track(10_u32)),
                (Interval::closed(3_u16, 4), tracker.track(20_u32)),
            ];
            (entries, vec![10_u32, 20])
        },
        try_build: |es| FrozenIntervalTree::try_from_entries_with_limits(es, tight_records),
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &TreeError| assert_eq!(*err, TreeError::RecordLimit),
        identities: |v: &Vec<(Interval<u16>, DropTracked<u32>)>| {
            v.iter().map(|(_, t)| *t.value()).collect()
        },
        retry: |mut recovered: Vec<(Interval<u16>, DropTracked<u32>)>, _tracker| {
            let second = recovered.pop().unwrap();
            drop(second);
            let built = FrozenIntervalTree::try_from_entries_with_limits(recovered, tight_records)?;
            assert_eq!(built.len(), 1);
            Ok::<_, frost_core::Rejected<_, TreeError>>(built)
        },
    );

    let tight_ids = TreeLimits {
        max_id: NonZeroU64::new(1).expect("nonzero"),
        ..TreeLimits::default()
    };
    assert_frost_rejected!(
        scope: scope,
        step: "tree_id_exhausted",
        fresh: |tracker| {
            let entries = vec![
                (Interval::closed(1_u16, 2), tracker.track(1_u32)),
                (Interval::closed(3_u16, 4), tracker.track(2_u32)),
            ];
            (entries, vec![1_u32, 2])
        },
        try_build: |es| FrozenIntervalTree::try_from_entries_with_limits(es, tight_ids),
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &TreeError| assert_eq!(*err, TreeError::IdExhausted),
        identities: |v: &Vec<(Interval<u16>, DropTracked<u32>)>| {
            v.iter().map(|(_, t)| *t.value()).collect()
        },
        retry: |recovered: Vec<(Interval<u16>, DropTracked<u32>)>, _tracker| {
            let built = FrozenIntervalTree::try_from_entries(recovered)?;
            assert_eq!(built.len(), 2);
            Ok::<_, frost_core::Rejected<_, TreeError>>(built)
        },
    );

    for err in [
        TreeError::RecordLimit,
        TreeError::NodeLimit,
        TreeError::OffsetLimit,
        TreeError::IdExhausted,
        TreeError::Allocation,
    ] {
        assert_ne!(err.to_string(), "");
    }
}

#[test]
fn interval_regions_cyclic_product_and_universe_contracts() {
    let scope = ContractScope::new("Region", "interval");

    // BooleanRegion binary algebra (`A`) on `FrozenIntervalSet<u8>` via Region / BooleanRegion traits.
    let cases = vec![
        ("disjoint", vec![1_u8, 2], vec![5_u8, 6]),
        ("overlap", vec![1_u8, 2, 3], vec![2_u8, 3, 4]),
        ("empty_left", vec![], vec![0_u8, 255]),
    ];
    assert_frost_algebra!(
        scope: scope.clone(),
        op: "boolean_region_union",
        cases: &cases,
        commutative: true,
        build_left: |xs: &Vec<u8>| xs.iter().map(|&v| Interval::singleton(v)).collect::<FrozenIntervalSet<u8>>(),
        build_right: |xs: &Vec<u8>| xs.iter().map(|&v| Interval::singleton(v)).collect::<FrozenIntervalSet<u8>>(),
        apply: <FrozenIntervalSet<u8> as BooleanRegion>::union,
        project: |s: &FrozenIntervalSet<u8>| s.iter().collect::<Vec<_>>(),
        model_op: |l: &Vec<u8>, r: &Vec<u8>| {
            l.iter().chain(r.iter()).copied().collect::<BTreeSet<_>>().into_iter().collect()
        },
    );

    // CyclicInterval + CyclicSet wrapping arcs across ClockHour(0..=23) seam (20..=3).
    let wrap = CyclicInterval::closed(ClockHour(20), ClockHour(3));
    let mid = CyclicInterval::closed(ClockHour(1), ClockHour(8));
    let wrap_set = wrap.to_set();
    assert!(
        wrap_set.contains(&ClockHour(23))
            && wrap_set.contains(&ClockHour(0))
            && !wrap_set.contains(&ClockHour(12))
    );
    let inter = CyclicIntervalExt::intersection(&wrap, &mid);
    assert_eq!(
        inter.iter().collect::<Vec<_>>(),
        vec![ClockHour(1), ClockHour(2), ClockHour(3)]
    );
    let cset = CyclicSet::from(wrap);
    assert_eq!(cset.arcs().len(), 1);
    let cfull = CyclicSet::from_arcs([
        CyclicInterval::closed(ClockHour(0), ClockHour(18)),
        CyclicInterval::closed(ClockHour(15), ClockHour(2)),
    ]);
    assert_eq!(cfull.arcs(), vec![CyclicInterval::full()]);
    let c_two = CyclicSet::from_arcs([
        CyclicInterval::closed(ClockHour(8), ClockHour(12)),
        CyclicInterval::closed(ClockHour(21), ClockHour(2)),
    ]);
    assert_eq!(c_two.arcs().len(), 2);

    // ProductSet & Universe.
    let empty_prod = ProductSet::<u8, FrozenIntervalSet<u8>>::empty();
    assert!(empty_prod.is_empty());
    let prod = ProductSet::try_from_disjoint(vec![
        (Interval::closed(1_u8, 3), FrozenIntervalSet::of(10_u8..=12)),
        (Interval::closed(5_u8, 6), FrozenIntervalSet::of(20_u8..=21)),
    ])
    .expect("disjoint product");
    assert!(!prod.is_empty());
    assert_eq!(prod.fiber(&2).map(FrozenIntervalSet::count), Some(3));
    assert_eq!(prod.fiber(&4), None);
    assert_eq!(prod.entries().count(), 2);
    let prod_from = ProductSet::<u8, FrozenIntervalSet<u8>>::from_entries([(
        1_u8..=3,
        FrozenIntervalSet::of(10_u8..=12),
    )]);
    assert_eq!(prod_from.fiber(&1).map(FrozenIntervalSet::count), Some(3));

    let univ = Universe::new(FrozenIntervalSet::of(0_u8..=9));
    assert_eq!(univ.as_set().count(), 10);
    let scoped = univ
        .try_scope(FrozenIntervalSet::of(2_u8..=5))
        .expect("inside universe");
    assert!(scoped.contains(&3));
    assert!(univ.try_scope(FrozenIntervalSet::of(8_u8..=12)).is_err());

    // Sanity check `Cut::Below` display/comparison.
    assert!(Cut::Below(0_u8) < Cut::Above(0_u8));
}

#[cfg(feature = "int-set")]
#[test]
fn interval_int_set_bridge_contracts() {
    use frost_core::plan::TryFreezePlan;
    use frost_integer::integer::{FrozenIntSet, IntSetError, IntSetPolicy};
    use frost_interval::{IntBridgeError, IntBridgePolicy};
    use std::error::Error as _;

    // Policy builders & Default.
    let def = IntBridgePolicy::default();
    assert_eq!(def.max_members, IntBridgePolicy::DEFAULT_MAX_MEMBERS);
    let custom = IntBridgePolicy::new(10, IntSetPolicy::sorted());
    assert_eq!(
        custom,
        IntBridgePolicy::with_max_members(10).with_set_policy(IntSetPolicy::sorted())
    );

    // Empty round trip & From<&FrozenIntSet> / From<FrozenIntSet>.
    let empty_int: FrozenIntSet<u16> = FrozenIntSet::new();
    let empty_iv = FrozenIntervalSet::from(&empty_int);
    assert!(empty_iv.is_empty());
    let empty_rt = empty_iv.try_to_int_set(def).expect("empty bridge");
    assert!(empty_rt.is_empty());

    // Owned `From<FrozenIntSet>` + char surrogate gap coalescing.
    let chars: FrozenIntSet<char> = ['\u{D7FF}', '\u{E000}', 'a', 'b', 'c']
        .into_iter()
        .collect();
    let char_iv = FrozenIntervalSet::from(chars.clone());
    assert_eq!(char_iv.interval_count(), 2);
    assert_eq!(char_iv.count(), 5);
    let chars_rt = IntBridgePolicy::with_max_members(16)
        .try_freeze(&char_iv)
        .expect("ref try_freeze");
    assert_eq!(chars_rt, chars);

    // Owned `TryFreezePlan<FrozenIntervalSet>` Ok and Rejected recovery (`MemberLimitExceeded` & `IntSet`).
    let ok_owned = IntBridgePolicy::with_max_members(16)
        .try_freeze(char_iv.clone())
        .expect("owned try_freeze");
    assert_eq!(ok_owned, chars);

    let huge = FrozenIntervalSet::<u64>::all();
    let rej_limit = IntBridgePolicy::with_max_members(4)
        .try_freeze(huge)
        .expect_err("member limit exceeded");
    assert_eq!(
        rej_limit.error,
        IntBridgeError::MemberLimitExceeded { max_members: 4 }
    );
    assert!(rej_limit.error.source().is_none());
    assert!(rej_limit.error.to_string().contains('4'));
    assert!(rej_limit.into_input().is_all());

    // Dense policy failure forwarded through `IntBridgeError::IntSet`.
    let spread = FrozenIntervalSet::<u64>::from_intervals([0_u64..=0, 100_000_u64..=100_000]);
    let tiny_dense = IntBridgePolicy::new(10, IntSetPolicy::dense().with_dense_budget(8));
    let dense_err = spread.try_to_int_set(tiny_dense).expect_err("dense budget");
    assert!(matches!(
        dense_err,
        IntBridgeError::IntSet(IntSetError::DenseBudgetExceeded { .. })
    ));
    assert!(dense_err.source().is_some());
    assert_ne!(dense_err.to_string(), "");

    let from_err: IntBridgeError = IntSetError::CardinalityOverflow.into();
    assert_eq!(
        from_err,
        IntBridgeError::IntSet(IntSetError::CardinalityOverflow)
    );
}
