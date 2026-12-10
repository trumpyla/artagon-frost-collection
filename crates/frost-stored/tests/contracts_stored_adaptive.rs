//! Parameterized contract conformance suite for `frost-stored` adaptive profiles,
//! stored freeze plans (`Compact`, `Sorted`, `CompactExt`), and profile markers.

use std::collections::{BTreeMap, BinaryHeap, LinkedList, VecDeque};

use frost_stored::adaptive::{
    AdaptiveOrdered, AdaptiveOrderedMap, Inline, InlineFrozenVec, InlineVec, OrderedRepr,
};
use frost_stored::family::{FrozenOrderedMap, FrozenVec, MutableOrderedMap};
use frost_stored::profile::{AdaptiveOrderedProfile, Stored};
use frost_stored::read::{BatchValueRef, Elements, Entries, Len, OrderedEntries, RangeEntries};
use frost_stored::write::{MapInsert, MapRemove, Push};
use frost_stored::{Compact, CompactExt, FreezeWith, SealExt, Sorted};
use frost_test_support::contracts::{
    ContractScope, TaggedKey, assert_inherent_trait_parity, threshold_neighbors,
};
use frost_test_support::trackers::{CountedKey, DropTracked, Operation, QueryCounters};
use frost_test_support::{
    assert_frost_batch, assert_frost_iter, assert_frost_read, assert_frost_rep,
    assert_frost_round_trip, assert_frost_unwind, assert_frost_value,
};

// ============================================================================
// InlineVec / InlineFrozenVec contracts (`adaptive/seq/{mutable,frozen}.rs`)
// ============================================================================

#[test]
fn inline_vec_read_threshold_crossovers_and_mutations() {
    let sizes = threshold_neighbors(&[0, 1, 3]);
    let fixtures: Vec<(&str, Vec<i32>)> = sizes
        .iter()
        .map(|&n| {
            (
                "seq",
                (0..n)
                    .map(|i| i32::try_from(i * 3).expect("small"))
                    .collect(),
            )
        })
        .collect();

    assert_frost_read!(
        scope: ContractScope::new("inline_vec_n3", "alloc"),
        fixtures: &fixtures,
        build: |xs| {
            let mut v = InlineVec::<i32, 3>::new();
            for &x in xs {
                Push::push(&mut v, x);
            }
            assert_eq!(v.is_inline(), xs.len() <= 3);
            v
        },
        oracle: Clone::clone,
        len: InlineVec::len,
        trait_len: <InlineVec<i32, 3> as Len>::len,
        is_empty: InlineVec::is_empty,
        trait_is_empty: <InlineVec<i32, 3> as Len>::is_empty,
        observe: |v| Elements::elements(v).copied().collect(),
        normalize: |v| v,
    );

    // Exercise with_capacity, from_vec, insert, remove, swap_remove, truncate,
    // clear, retain, reserve, shrink_to_fit, extend_from_slice, Extend<&T>, into_vec, Compact.
    let small_cap = InlineVec::<i32, 3>::with_capacity(2);
    assert!(small_cap.is_inline() && small_cap.capacity() == 3);
    let large_cap = InlineVec::<i32, 3>::with_capacity(8);
    assert!(!large_cap.is_inline() && large_cap.capacity() >= 8);

    let mut v = InlineVec::<i32, 3>::default();
    v.extend_from_slice(&[10, 20]);
    assert!(v.is_inline());
    v.insert(1, 15);
    assert_eq!(v.as_slice(), &[10, 15, 20]);
    assert_eq!(v.swap_remove(0), 10);
    assert_eq!(v.as_slice(), &[20, 15]);
    v.extend(&[30, 40, 50]);
    assert!(!v.is_inline());
    v.extend_from_slice(&[60]);
    assert_eq!(v.remove(1), 15);
    v.retain(|x| *x >= 30);
    assert_eq!(v.as_slice(), &[30, 40, 50, 60]);
    v.truncate(2);
    v.shrink_to_fit();
    assert!(v.is_inline());
    assert_eq!(v.as_slice(), &[30, 40]);

    // Heap shrink_to_fit while still > N, plus reserve on inline/heap.
    let mut heap = InlineVec::<i32, 2>::from(vec![1, 2, 3, 4]);
    assert!(!heap.is_inline());
    heap.reserve(32);
    heap.shrink_to_fit();
    assert!(!heap.is_inline());
    assert_eq!(heap.as_slice(), &[1, 2, 3, 4]);
    let compacted: FrozenVec<i32> = heap.compact();
    assert_eq!(compacted.as_slice(), &[1, 2, 3, 4]);

    let mut inline_for_vec = InlineVec::<i32, 3>::from_vec(vec![7, 8]);
    assert!(inline_for_vec.is_inline());
    inline_for_vec.reserve(1);
    assert!(inline_for_vec.is_inline());
    inline_for_vec.as_mut()[0] = 70;
    assert_eq!(inline_for_vec.as_ref(), &[70, 8]);
    assert_eq!(inline_for_vec.clone().into_vec(), vec![70, 8]);
    inline_for_vec.clear();
    assert!(inline_for_vec.is_empty());

    // Zero-capacity InlineVec<T, 0> always spills on first push.
    let mut z = InlineVec::<i32, 0>::new();
    assert!(z.is_inline());
    z.push(99);
    assert!(!z.is_inline());
    assert_eq!(z.into_vec(), vec![99]);
}

#[test]
fn inline_vec_and_frozen_value_iter_round_trip_and_drop_contracts() {
    let inline_m: InlineVec<i32, 4> = [1, 2, 3].into_iter().collect();
    let heap_m: InlineVec<i32, 2> = [1, 2, 3].into_iter().collect();
    assert!(!heap_m.is_inline() && inline_m.is_inline());
    assert_eq!(inline_m, heap_m);
    assert_eq!(inline_m, [1, 2, 3]);
    assert_eq!(inline_m, vec![1, 2, 3]);
    assert_eq!(inline_m, [1, 2, 3][..]);

    let equal_m = InlineVec::<i32, 4>::from_vec(vec![1, 2, 3]);
    let diff_m = InlineVec::<i32, 4>::from_vec(vec![1, 2, 4]);
    let asc_m = [
        InlineVec::<i32, 4>::new(),
        InlineVec::from_vec(vec![1]),
        inline_m.clone(),
        diff_m.clone(),
    ];
    assert_frost_value!(
        scope: ContractScope::new("inline_vec", "alloc"),
        a: &inline_m,
        equal: &equal_m,
        different: &diff_m,
        ascending: &asc_m,
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: ContractScope::new("inline_vec", "alloc"),
        original: &heap_m,
        observe: |v: &InlineVec<i32, 2>| v.as_slice().to_vec(),
        mutate_clone: Some(|v: &mut InlineVec<i32, 2>| v.push(99)),
        flags: [clone],
    );
    assert_frost_value!(
        scope: ContractScope::new("inline_vec", "alloc"),
        empty: Some(&InlineVec::<i32, 4>::new()),
        nonempty: &inline_m,
        check_debug: |is_empty, compact, _| {
            assert_eq!(compact == "[]", is_empty);
        },
        flags: [debug],
    );

    // InlineFrozenVec value laws (inline vs heap), FreezeWith<Inline<N>>, cross-eq, into_vec.
    let f_inline: InlineFrozenVec<i32, 4> = vec![1, 2, 3].freeze_with(Inline::<4>);
    let f_from_sealed: InlineFrozenVec<i32, 4> = vec![1, 2, 3].seal().freeze_with(Inline::<4>);
    let f_heap: InlineFrozenVec<i32, 2> = [1, 2, 3].into_iter().collect();
    assert!(f_inline.is_inline() && !f_heap.is_inline());
    assert_eq!(f_inline, f_heap);
    assert_eq!(f_inline, inline_m);
    assert_eq!(inline_m, f_inline);
    assert_eq!(f_inline, [1, 2, 3]);
    assert_eq!(f_inline, vec![1, 2, 3]);
    assert_eq!(f_inline, [1, 2, 3][..]);
    assert_eq!(f_inline.as_ref(), &[1, 2, 3]);
    assert_eq!(f_inline.clone().into_vec(), vec![1, 2, 3]);
    assert_eq!(f_heap.clone().into_vec(), vec![1, 2, 3]);

    let f_diff: InlineFrozenVec<i32, 4> = [1, 2, 4].into_iter().collect();
    assert_frost_value!(
        scope: ContractScope::new("inline_frozen_vec", "alloc"),
        a: &f_inline,
        equal: &f_from_sealed,
        different: &f_diff,
        ascending: &[InlineFrozenVec::default(), f_inline.clone(), f_diff.clone()],
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: ContractScope::new("inline_frozen_vec", "alloc"),
        empty: Some(&InlineFrozenVec::<i32, 2>::default()),
        nonempty: &f_heap,
        check_debug: |is_empty, compact, _| {
            assert_eq!(compact == "[]", is_empty);
        },
        flags: [debug],
    );
}

#[test]
fn inline_vec_round_trip_iter_and_drop_contracts() {
    // Round trip for both inline and spilled representations.
    for init in [vec![1_i32, 2], vec![1, 2, 3, 4, 5]] {
        let model = init.clone();
        assert_frost_round_trip!(
            scope: ContractScope::new("inline_vec", "alloc"),
            fresh: || InlineVec::<i32, 3>::from_vec(init.clone()),
            freeze: InlineVec::freeze,
            thaw: InlineFrozenVec::thaw,
            edit: |v| {
                v.push(99);
                let _ = v.remove(0);
            },
            observe_mut: |v| v.as_slice().to_vec(),
            observe_frozen: |f| f.as_slice().to_vec(),
            model: model,
            model_edit: |m| {
                m.push(99);
                let _ = m.remove(0);
            },
            model_observe: Clone::clone,
        );
    }

    // Iterator contracts (inline + heap, borrowed, mut, owned, as_slice, Debug, partial drop).
    for (label, model) in [
        ("inline_n2", vec![10_i32, 20]),
        ("heap_n5", vec![1, 2, 3, 4, 5]),
    ] {
        let mut mv = InlineVec::<i32, 3>::from_vec(model.clone());
        assert_frost_iter!(
            scope: ContractScope::new("inline_vec_ref", "alloc"),
            step: label,
            model: &model,
            make_iter: || (&mv).into_iter().copied(),
            flags: [back, exact, fused],
        );
        for x in &mut mv {
            *x += 1;
        }
        let bumped: Vec<i32> = model.iter().map(|x| x + 1).collect();
        let fv = mv.clone().freeze();
        assert_frost_iter!(
            scope: ContractScope::new("inline_vec_owned", "alloc"),
            step: label,
            model: &bumped,
            make_iter: || mv.clone().into_iter(),
            flags: [back, exact, fused],
        );
        assert_frost_iter!(
            scope: ContractScope::new("inline_frozen_owned", "alloc"),
            step: label,
            model: &bumped,
            make_iter: || fv.clone().into_iter(),
            flags: [back, exact, fused],
        );
        assert_frost_iter!(
            scope: ContractScope::new("inline_frozen_ref", "alloc"),
            step: label,
            model: &bumped,
            make_iter: || (&fv).into_iter().copied(),
            flags: [back, exact, fused],
        );
        let mut it = mv.into_iter();
        let _ = it.next();
        assert_eq!(it.as_slice(), &bumped[1..]);
        assert!(format!("{it:?}").contains("IntoIter"));
    }

    assert_frost_iter!(
        scope: ContractScope::new("inline_vec_drop", "alloc"),
        sizes: &[0, 1, 2, 3, 4, 7],
        make_owned_iter: |n, tracker| {
            let mut v = InlineVec::<DropTracked<usize>, 3>::new();
            for i in 0..n {
                v.push(tracker.track(i));
            }
            v.into_iter()
        },
        flags: [owned_drop],
    );
}

#[test]
fn inline_vec_retain_unwind_preserves_every_owner() {
    assert_frost_unwind!(
        scope: ContractScope::new("inline_vec_retain", "alloc"),
        step: "inline_retain_eq_panic",
        operation: Operation::Eq,
        trigger_calls: &[1, 3],
        fresh: |probe, tracker| {
            let mut v = InlineVec::<_, 4>::new();
            for i in 0..4_usize {
                v.push(probe.wrap(tracker.track(i)));
            }
            v
        },
        act: |v| {
            let target = 2_usize;
            v.retain(|elem| {
                // Compare against another wrapped probe value to trigger Operation::Eq.
                let same = *elem.value().value() == target;
                let probe_eq = elem == elem;
                probe_eq && !same
            });
        },
        check_after: |v, tracker| {
            // Every unrejected owner stays alive in v; total live + dropped == 4.
            assert!(v.is_inline());
            assert_eq!(v.len(), tracker.live());
            assert_eq!(tracker.live() + tracker.dropped(), 4);
        },
    );
}

// ============================================================================
// AdaptiveOrderedMap contracts (`adaptive/ordered_map/mutable.rs`)
// ============================================================================

#[test]
fn adaptive_ordered_map_read_thresholds_ranges_and_batch_contracts() {
    let sizes = threshold_neighbors(&[3]);
    let fixtures: Vec<(&str, Vec<(i32, i32)>)> = sizes
        .iter()
        .map(|&n| {
            (
                "ordered",
                (0..n)
                    .rev()
                    .map(|i| {
                        let k = i32::try_from(i).expect("small");
                        (k * 2, k * 10)
                    })
                    .collect(),
            )
        })
        .collect();

    // Sweep default AdaptiveOrdered::default() (`sorted_max = 32`) across {31, 32, 33}.
    for n in threshold_neighbors(&[32]) {
        let mut m = AdaptiveOrderedMap::default();
        assert_eq!(m.policy(), AdaptiveOrdered::default());
        assert_eq!(m.policy(), AdaptiveOrdered::sorted_up_to(32));
        for i in (0..n).rev() {
            let k = i32::try_from(i).expect("small");
            let _ = MapInsert::insert(&mut m, k, k * 10);
        }
        let expect_repr = if n <= 32 {
            OrderedRepr::Sorted
        } else {
            OrderedRepr::Tree
        };
        assert_eq!(m.len(), n);
        assert_eq!(m.representation(), expect_repr);
        assert_eq!(m.policy(), AdaptiveOrdered::default());
        for i in 0..n {
            let k = i32::try_from(i).expect("small");
            assert_eq!(m.get(&k), Some(&(k * 10)));
        }
    }

    assert_frost_read!(
        scope: ContractScope::new("adaptive_ordered_map", "alloc"),
        fixtures: &fixtures,
        build: |pairs| {
            let mut m = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(3));
            assert_eq!(m.policy(), AdaptiveOrdered::sorted_up_to(3));
            for &(k, v) in pairs {
                let _ = MapInsert::insert(&mut m, k, v);
            }
            let expect_repr = if pairs.len() <= 3 {
                OrderedRepr::Sorted
            } else {
                OrderedRepr::Tree
            };
            assert_eq!(m.representation(), expect_repr);
            m
        },
        oracle: |pairs| {
            let b: BTreeMap<i32, i32> = pairs.iter().copied().collect();
            b.into_iter().collect()
        },
        len: AdaptiveOrderedMap::len,
        trait_len: <AdaptiveOrderedMap<i32, i32> as Len>::len,
        is_empty: AdaptiveOrderedMap::is_empty,
        trait_is_empty: <AdaptiveOrderedMap<i32, i32> as Len>::is_empty,
        observe: |m| {
            assert_inherent_trait_parity(
                "adaptive_ordered",
                "first_key_value",
                &m.first_key_value(),
                &OrderedEntries::first_key_value(m),
            );
            assert_inherent_trait_parity(
                "adaptive_ordered",
                "last_key_value",
                &m.last_key_value(),
                &OrderedEntries::last_key_value(m),
            );
            Entries::entries(m).map(|(k, v)| (*k, *v)).collect()
        },
        normalize: |v| v,
    );
}

#[test]
fn adaptive_ordered_map_batch_contracts() {
    // BatchValueRef contract for both Sorted and Tree variants (get_batch + get_ref_batch).
    for (label, policy_max) in [("sorted", 16), ("tree", 2)] {
        let counters = QueryCounters::default();
        let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(policy_max));
        for k in [1_i32, 3, 5, 7, 9] {
            map.insert(CountedKey::new(k, &counters), k * 100);
        }
        let queries: Vec<CountedKey<i32>> = [1, 2, 5, 5, 9, 10]
            .into_iter()
            .map(|k| CountedKey::new(k, &counters))
            .collect();
        let sentinel_a = -1_i32;
        let sentinel_b = -2_i32;
        let map_ref = &map;
        assert_frost_batch!(
            scope: ContractScope::new("adaptive_ordered_batch", label),
            method: "get_batch",
            receiver: &map_ref,
            queries: &queries,
            scalar: |m: &&AdaptiveOrderedMap<CountedKey<i32>, i32>, q| (*m).get(q).copied(),
            batch: |m: &&AdaptiveOrderedMap<CountedKey<i32>, i32>, qs, out| {
                BatchValueRef::get_batch(*m, qs, out);
            },
            trait_batch: |m: &&AdaptiveOrderedMap<CountedKey<i32>, i32>, qs, out| {
                <AdaptiveOrderedMap<CountedKey<i32>, i32> as BatchValueRef<CountedKey<i32>>>::get_batch(
                    *m, qs, out,
                );
            },
            oracle: |_idx, q| {
                let k = *q.value();
                ([1, 3, 5, 7, 9].contains(&k)).then_some(k * 100)
            },
            fresh_slots: |len, pass| {
                let s = if pass == 0 { &sentinel_a } else { &sentinel_b };
                vec![Some(s); len]
            },
            snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
            project_out: |slot| slot.copied(),
            query_count: || counters.total(),
        );
        let q_refs: Vec<&CountedKey<i32>> = queries.iter().collect();
        let mut ref_out = vec![None; q_refs.len()];
        BatchValueRef::get_ref_batch(&map, &q_refs, &mut ref_out);
        assert_eq!(ref_out[0], Some(&100));
        assert_eq!(ref_out[1], None);
    }
}

#[test]
fn adaptive_ordered_map_iterators_ranges_value_and_mutation_contracts() {
    // Exercise Sorted and Tree variants thoroughly: iter, range, iter_mut, range_mut,
    // into_iter, keys, values, values_mut, get_mut, get_or_insert_with, pop_first/last,
    // retain, shrink_to_fit, clear, from_frozen, From<MutableOrderedMap>, From<array>, Index.
    for (label, max) in [("sorted", 8), ("tree", 2)] {
        let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(max));
        map.extend([(4_i32, 40_i32), (1, 10), (3, 30), (2, 20), (5, 50)]);
        assert_eq!(map[&3], 30);
        *map.get_mut(&3).expect("key 3") += 3;
        assert_eq!(map.get_mut(&99), None);
        *map.get_or_insert_with(6, || 60) += 6;
        *map.get_or_insert_with(2, || 999) += 2;

        let expected: Vec<(i32, i32)> = vec![(1, 10), (2, 22), (3, 33), (4, 40), (5, 50), (6, 66)];
        assert_eq!(map.keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(
            map.values().copied().collect::<Vec<_>>(),
            [10, 22, 33, 40, 50, 66]
        );

        assert_frost_iter!(
            scope: ContractScope::new("adaptive_ordered_iter", label),
            step: "iter",
            model: &expected,
            make_iter: || (&map).into_iter().map(|(k, v)| (*k, *v)),
            flags: [back, exact, fused],
        );
        assert_eq!(map.iter().count(), 6);
        assert_eq!(map.iter().last(), Some((&6, &66)));
        assert_eq!(map.iter().nth(2), Some((&3, &33)));
        assert_eq!(map.iter().min(), Some((&1, &10)));
        assert_eq!(map.iter().max(), Some((&6, &66)));
        assert!(format!("{:?}", map.iter()).contains("66"));

        let range_expected = vec![(2, 22), (3, 33), (4, 40)];
        assert_frost_iter!(
            scope: ContractScope::new("adaptive_ordered_range", label),
            step: "range_entries",
            model: &range_expected,
            make_iter: || RangeEntries::range_entries(&map, 2..=4).map(|(k, v)| (*k, *v)),
            flags: [back, fused],
        );
        assert!(format!("{:?}", map.range(2..=4)).contains("33"));

        // IterMut & RangeMut & values_mut.
        for v in map.values_mut() {
            *v += 1;
        }
        assert!(format!("{:?}", map.iter_mut()).contains("IterMut"));
        assert!(format!("{:?}", map.range_mut(2..=4)).contains("RangeMut"));
        {
            let mut im = (&mut map).into_iter();
            assert_eq!(im.len(), 6);
            assert_eq!(im.size_hint(), (6, Some(6)));
            let _ = im.next();
            let _ = im.next_back();
            assert_eq!(im.len(), 4);
            let sum = im.fold(0_i32, |acc, (_, v)| acc + *v);
            assert!(sum > 0);
        }
        {
            let mut rm = map.range_mut_by_bounds::<i32, _>(2..=4);
            let _ = rm.size_hint();
            if let Some((_, v)) = rm.next() {
                *v += 100;
            }
            if let Some((_, v)) = rm.next_back() {
                *v += 100;
            }
        }
        assert_eq!(map.get(&2), Some(&123));
        assert_eq!(map.get(&4), Some(&141));

        let owned_expected: Vec<(i32, i32)> = map.iter().map(|(k, v)| (*k, *v)).collect();
        assert_frost_iter!(
            scope: ContractScope::new("adaptive_ordered_into_iter", label),
            step: "into_iter",
            model: &owned_expected,
            make_iter: || map.clone().into_iter(),
            flags: [back, exact, fused],
        );
        assert!(format!("{:?}", map.clone().into_iter()).contains("IntoIter"));

        // retain, pop_first, pop_last, remove_entry, shrink_to_fit, clear.
        map.retain(|k, _| *k <= 5);
        assert_eq!(map.pop_first().map(|(k, _)| k), Some(1));
        assert_eq!(map.pop_last().map(|(k, _)| k), Some(5));
        assert!(MapRemove::remove_entry(&mut map, &3).is_some());
        map.shrink_to_fit();
        assert_eq!(map.representation(), OrderedRepr::Sorted);
        map.clear();
        assert!(map.is_empty());
        assert_eq!(
            map.range((std::ops::Bound::Included(5), std::ops::Bound::Excluded(1)))
                .count(),
            0
        );
        assert_eq!(
            map.range_mut((std::ops::Bound::Included(5), std::ops::Bound::Excluded(1)))
                .count(),
            0
        );
    }
}

#[test]
fn adaptive_ordered_map_value_round_trip_rep_and_unwind_contracts() {
    // Cross-policy Eq, Ord, PartialOrd (with NaN), Hash, Debug, Clone, round-trip, Compact.
    let mut sorted = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(8));
    let mut tree = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(1));
    for (k, v) in [(3, "c"), (1, "a"), (2, "b")] {
        sorted.insert(k, v);
        tree.insert(k, v);
    }
    assert_eq!(sorted.representation(), OrderedRepr::Sorted);
    assert_eq!(tree.representation(), OrderedRepr::Tree);
    let diff = AdaptiveOrderedMap::from([(1, "a"), (2, "b"), (3, "z")]);
    assert_frost_value!(
        scope: ContractScope::new("adaptive_ordered_value", "alloc"),
        a: &sorted,
        equal: &tree,
        different: &diff,
        ascending: &[AdaptiveOrderedMap::default(), sorted.clone(), diff.clone()],
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: ContractScope::new("adaptive_ordered_value", "alloc"),
        empty: Some(&AdaptiveOrderedMap::<i32, &str>::default()),
        nonempty: &tree,
        check_debug: |is_empty, compact, _| assert_eq!(compact == "{}", is_empty),
        flags: [debug],
    );
    let nan_a = AdaptiveOrderedMap::from([(1_i32, f64::NAN)]);
    let nan_b = AdaptiveOrderedMap::from([(1_i32, 1.0_f64)]);
    let ok_a = AdaptiveOrderedMap::from([(1_i32, 1.0_f64)]);
    let ok_b = AdaptiveOrderedMap::from([(1_i32, 2.0_f64)]);
    assert_frost_value!(
        scope: ContractScope::new("adaptive_ordered_partial_ord", "alloc"),
        equal_pair: (&ok_a, &nan_b),
        ascending: &[ok_a.clone(), ok_b],
        incomparable: &[(&nan_a, &nan_b)],
        flags: [partial_ord],
    );

    let from_mut: AdaptiveOrderedMap<i32, &str> = MutableOrderedMap::from([(1, "x")]).into();
    let frozen_compact: FrozenOrderedMap<i32, &str> = from_mut.compact();
    assert_eq!(frozen_compact.get(&1), Some(&"x"));
    let thawed_tree = AdaptiveOrderedMap::from_frozen(
        [(1, 10), (2, 20), (3, 30)].into_iter().collect(),
        AdaptiveOrdered::sorted_up_to(1),
    );
    assert_eq!(thawed_tree.representation(), OrderedRepr::Tree);

    // Round-trip + Representative retention + Unwind safety.
    let mut model = BTreeMap::from([(1_i32, 10_i32), (2, 20)]);
    assert_frost_round_trip!(
        scope: ContractScope::new("adaptive_ordered_rt", "alloc"),
        fresh: || AdaptiveOrderedMap::from([(1_i32, 10_i32), (2, 20)]),
        freeze: AdaptiveOrderedMap::freeze,
        thaw: |f| AdaptiveOrderedMap::from_frozen(f, AdaptiveOrdered::sorted_up_to(2)),
        edit: |m| {
            m.insert(3, 30);
            m.remove(&1);
        },
        observe_mut: |m| m.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
        observe_frozen: |f| f.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
        model: model.clone(),
        model_edit: |m| {
            m.insert(3, 30);
            m.remove(&1);
        },
        model_observe: |m| {
            model = m.clone();
            m.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>()
        },
    );
}

#[test]
fn adaptive_ordered_map_rep_and_unwind_contracts() {
    type RepIn = Vec<(i32, (&'static str, usize), i32)>;
    let rep_cases: Vec<(&str, RepIn)> = vec![(
        "update_and_promote",
        vec![
            (1, ("first", 0), 10),
            (2, ("first", 1), 20),
            (1, ("dup", 2), 100),
            (3, ("promote", 3), 30),
            (2, ("dup_tree", 4), 200),
        ],
    )];
    assert_frost_rep!(
        scope: ContractScope::new("adaptive_ordered_rep", "alloc"),
        step: "first_key_last_value",
        cases: &rep_cases,
        unique_classes: true,
        build: |xs| {
            let mut m = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(2));
            for &(k, tag, v) in xs {
                m.insert(TaggedKey::new(k, tag), v);
            }
            m
        },
        project_tags: |m| m.iter().map(|(k, v)| (*k.key(), (*k.tag(), *v))).collect(),
        expected_tags: |_| {
            vec![
                (1, (("first", 0), 100)),
                (2, (("first", 1), 200)),
                (3, (("promote", 3), 30)),
            ]
        },
        probe: |m, class| {
            m.get_key_value(&TaggedKey::new(*class, ("q", 0)))
                .map(|(k, v)| (*k.tag(), *v))
        },
    );

    assert_frost_unwind!(
        scope: ContractScope::new("adaptive_ordered_unwind", "alloc"),
        step: "insert_compare_panic",
        operation: Operation::Compare,
        trigger_calls: &[1, 2],
        fresh: |probe, tracker| {
            let mut m = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(2));
            m.insert(probe.wrap(1_i32), tracker.track(10_usize));
            m.insert(probe.wrap(2_i32), tracker.track(20_usize));
            (m, probe.wrap(3_i32), Some(tracker.track(30_usize)))
        },
        act: |(m, k, v_opt)| {
            let v = v_opt.take().expect("fresh tracked value");
            let _ = m.insert(k.clone(), v);
        },
        check_after: |(m, _, _), _tracker| {
            let _ = m.len();
        },
    );
}

// ============================================================================
// AdaptiveHashMap / AdaptiveFrozenHashMap contracts (`#[cfg(feature = "std")]`)
// ============================================================================

#[cfg(feature = "std")]
mod adaptive_hash_contracts {
    use std::collections::{BTreeMap, HashMap};

    use frost_stored::adaptive::{AdaptiveFrozenHashMap, AdaptiveHash, AdaptiveHashMap, HashRepr};
    use frost_stored::profile::{AdaptiveHashProfile, Hashed};
    use frost_stored::read::{BatchValueRef, Entries, Len, LookupRef};
    use frost_stored::write::{MapInsert, MapRemove};
    use frost_stored::{FreezeWith, SealExt};
    use frost_test_support::contracts::{
        ContractScope, DeterministicBuildHasher, TaggedKey, threshold_neighbors,
    };
    use frost_test_support::trackers::{CountedKey, Operation, QueryCounters};
    use frost_test_support::{
        assert_frost_batch, assert_frost_iter, assert_frost_read, assert_frost_rep,
        assert_frost_round_trip, assert_frost_unwind, assert_frost_value,
    };

    #[test]
    fn adaptive_hash_map_read_thresholds_and_batch_contracts() {
        let sizes = threshold_neighbors(&[3]);
        let fixtures: Vec<(&str, Vec<(i32, i32)>)> = sizes
            .iter()
            .map(|&n| {
                (
                    "hash",
                    (0..n)
                        .map(|i| {
                            let k = i32::try_from(i).expect("small");
                            (k, k * 10)
                        })
                        .collect(),
                )
            })
            .collect();

        // Sweep default AdaptiveHash::default() (`linear_max = 8`) across {7, 8, 9}.
        for n in threshold_neighbors(&[8]) {
            let mut m = AdaptiveHashMap::with_hasher_and_policy(
                DeterministicBuildHasher::new(11),
                AdaptiveHash::default(),
            );
            assert_eq!(m.policy(), AdaptiveHash::default());
            assert_eq!(m.policy(), AdaptiveHash::linear_up_to(8));
            for i in 0..n {
                let k = i32::try_from(i).expect("small");
                let _ = MapInsert::insert(&mut m, k, k * 10);
            }
            let expect = if n <= 8 {
                HashRepr::Linear
            } else {
                HashRepr::Table
            };
            assert_eq!(m.len(), n);
            assert_eq!(m.representation(), expect);
            assert_eq!(m.policy(), AdaptiveHash::default());
            for i in 0..n {
                let k = i32::try_from(i).expect("small");
                assert_eq!(m.get(&k), Some(&(k * 10)));
            }
        }

        assert_frost_read!(
            scope: ContractScope::new("adaptive_hash_map", "std"),
            fixtures: &fixtures,
            build: |pairs| {
                let mut m = AdaptiveHashMap::with_hasher_and_policy(
                    DeterministicBuildHasher::new(7),
                    AdaptiveHash::linear_up_to(3),
                );
                assert_eq!(m.policy(), AdaptiveHash::linear_up_to(3));
                for &(k, v) in pairs {
                    let _ = MapInsert::insert(&mut m, k, v);
                }
                let expect = if pairs.len() <= 3 {
                    HashRepr::Linear
                } else {
                    HashRepr::Table
                };
                assert_eq!(m.representation(), expect);
                m
            },
            oracle: |pairs| pairs.iter().copied().collect::<BTreeMap<_, _>>().into_iter().collect(),
            len: AdaptiveHashMap::len,
            trait_len: <AdaptiveHashMap<i32, i32, DeterministicBuildHasher> as Len>::len,
            is_empty: AdaptiveHashMap::is_empty,
            trait_is_empty: <AdaptiveHashMap<i32, i32, DeterministicBuildHasher> as Len>::is_empty,
            observe: |m| Entries::entries(m).map(|(k, v)| (*k, *v)).collect(),
            normalize: |mut v| {
                v.sort_unstable();
                v
            },
        );
    }

    #[test]
    fn adaptive_hash_map_batch_contracts() {
        // BatchValueRef for both Linear and Table variants on mutable and frozen maps.
        for (label, max) in [("linear", 16), ("table", 2)] {
            let counters = QueryCounters::default();
            let mut m = AdaptiveHashMap::with_hasher_and_policy(
                DeterministicBuildHasher::new(9),
                AdaptiveHash::linear_up_to(max),
            );
            for k in [1_i32, 3, 5, 7] {
                m.insert(CountedKey::new(k, &counters), k * 10);
            }
            let qs: Vec<CountedKey<i32>> = [1, 2, 5, 5, 7, 8]
                .into_iter()
                .map(|k| CountedKey::new(k, &counters))
                .collect();
            let s0 = -1_i32;
            let s1 = -2_i32;
            let m_ref = &m;
            assert_frost_batch!(
                scope: ContractScope::new("adaptive_hash_mut_batch", label),
                method: "get_batch",
                receiver: &m_ref,
                queries: &qs,
                scalar: |c: &&AdaptiveHashMap<CountedKey<i32>, i32, DeterministicBuildHasher>, q| {
                    (*c).get(q).copied()
                },
                batch: |c: &&AdaptiveHashMap<CountedKey<i32>, i32, DeterministicBuildHasher>, q, o| {
                    BatchValueRef::get_batch(*c, q, o);
                },
                trait_batch: |c: &&AdaptiveHashMap<CountedKey<i32>, i32, DeterministicBuildHasher>,
                              q,
                              o| {
                    <AdaptiveHashMap<CountedKey<i32>, i32, DeterministicBuildHasher> as BatchValueRef<
                        CountedKey<i32>,
                    >>::get_batch(*c, q, o);
                },
                oracle: |_idx, q| ([1, 3, 5, 7].contains(q.value())).then_some(*q.value() * 10),
                fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
                snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
                project_out: |slot| slot.copied(),
                query_count: || counters.total(),
            );

            let fm = m.freeze();
            let fm_ref = &fm;
            assert_frost_batch!(
                scope: ContractScope::new("adaptive_hash_frozen_batch", label),
                method: "get_batch",
                receiver: &fm_ref,
                queries: &qs,
                scalar: |c: &&AdaptiveFrozenHashMap<
                    CountedKey<i32>,
                    i32,
                    DeterministicBuildHasher,
                >,
                         q| (*c).get(q).copied(),
                batch: |c: &&AdaptiveFrozenHashMap<
                    CountedKey<i32>,
                    i32,
                    DeterministicBuildHasher,
                >,
                        q,
                        o| BatchValueRef::get_batch(*c, q, o),
                trait_batch: |c: &&AdaptiveFrozenHashMap<
                    CountedKey<i32>,
                    i32,
                    DeterministicBuildHasher,
                >,
                              q,
                              o| {
                    <AdaptiveFrozenHashMap<CountedKey<i32>, i32, DeterministicBuildHasher> as BatchValueRef<
                        CountedKey<i32>,
                    >>::get_batch(*c, q, o);
                },
                oracle: |_idx, q| ([1, 3, 5, 7].contains(q.value())).then_some(*q.value() * 10),
                fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
                snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
                project_out: |slot| slot.copied(),
                query_count: || counters.total(),
            );
        }
    }

    #[test]
    fn adaptive_hash_mutable_and_frozen_mutations_iterators_and_value_contracts() {
        for (label, max) in [("linear", 10), ("table", 2)] {
            let mut m = AdaptiveHashMap::with_hasher_and_policy(
                DeterministicBuildHasher::new(11),
                AdaptiveHash::linear_up_to(max),
            );
            m.extend([(1_i32, 10_i32), (2, 20), (3, 30), (4, 40)]);
            let extra = [(5_i32, 50_i32)];
            m.extend(extra.iter().map(|(k, v)| (k, v)));
            assert_eq!(*m.hasher(), DeterministicBuildHasher::new(11));
            assert_eq!(m[&2], 20);
            *m.get_mut(&2).expect("key 2") += 2;
            assert_eq!(m.get_mut(&99), None);
            *m.get_or_insert_with(6, || 60) += 6;
            *m.get_or_insert_with(1, || 999) += 1;
            assert!(m.contains_key(&6));

            for v in m.values_mut() {
                *v += 1;
            }
            let mut expected: Vec<(i32, i32)> =
                vec![(1, 12), (2, 23), (3, 31), (4, 41), (5, 51), (6, 67)];
            expected.sort_unstable();

            assert_frost_iter!(
                scope: ContractScope::new("adaptive_hash_iter", label),
                step: "ref_iter",
                model: &expected,
                make_iter: || (&m).into_iter().map(|(k, v)| (*k, *v)),
                flags: [unordered, exact, fused],
            );
            let mut im_collected: Vec<(i32, i32)> = {
                let mut im = (&mut m).into_iter();
                assert_eq!(im.len(), expected.len());
                assert_eq!(im.size_hint(), (expected.len(), Some(expected.len())));
                let mut acc = Vec::new();
                for (k, v) in im.by_ref() {
                    acc.push((*k, *v));
                }
                assert_eq!(im.next(), None);
                acc
            };
            im_collected.sort_unstable();
            assert_eq!(im_collected, expected);
            let mut im_folded = (&mut m).into_iter().fold(Vec::new(), |mut acc, (k, v)| {
                acc.push((*k, *v));
                acc
            });
            im_folded.sort_unstable();
            assert_eq!(im_folded, expected);
            assert!(format!("{:?}", m.iter_mut()).contains("IterMut"));
            assert_frost_iter!(
                scope: ContractScope::new("adaptive_hash_into_iter", label),
                step: "into_iter",
                model: &expected,
                make_iter: || m.clone().into_iter(),
                flags: [unordered, exact, fused],
            );
            assert!(format!("{:?}", m.clone().into_iter()).contains("IntoIter"));

            // Freeze -> AdaptiveFrozenHashMap: for_each_lookup, keys, values, iter, into_iter, into_hash_map.
            let fm = m.clone().freeze();
            assert_eq!(*fm.hasher(), DeterministicBuildHasher::new(11));
            assert_eq!(fm[&3], 31);
            assert!(fm.contains_key(&3) && !fm.contains_key(&99));
            let mut batch_hits = Vec::new();
            fm.for_each_lookup([&1, &99, &6], |k, v| batch_hits.push((*k, v.copied())));
            assert_eq!(batch_hits, vec![(1, Some(12)), (99, None), (6, Some(67))]);
            assert_eq!(fm.keys().count(), 6);
            assert_eq!(fm.values().count(), 6);
            assert!(format!("{:?}", fm.iter()).contains("67"));
            assert_frost_iter!(
                scope: ContractScope::new("adaptive_frozen_hash_iter", label),
                step: "ref_iter",
                model: &expected,
                make_iter: || (&fm).into_iter().map(|(k, v)| (*k, *v)),
                flags: [unordered, exact, fused],
            );
            assert_frost_iter!(
                scope: ContractScope::new("adaptive_frozen_hash_into", label),
                step: "owned_iter",
                model: &expected,
                make_iter: || fm.clone().into_iter(),
                flags: [unordered, exact, fused],
            );
            let std_map = fm.clone().into_hash_map();
            assert_eq!(std_map.len(), 6);

            // retain, reserve, remove_entry, shrink_to_fit, clear.
            m.retain(|k, _| *k <= 4);
            assert!(MapRemove::remove_entry(&mut m, &4).is_some());
            m.reserve(1);
            m.shrink_to_fit();
            m.clear();
            assert!(m.is_empty());
        }
    }

    #[test]
    fn adaptive_hash_value_round_trip_drop_and_profile_contracts() {
        // Cross-variant Eq, Clone, Debug, FromIterator, Default, FreezeWith<AdaptiveHash> from HashMap/Frozen<HashMap>.
        let mut lin_m = AdaptiveHashMap::with_hasher_and_policy(
            DeterministicBuildHasher::new(1),
            AdaptiveHash::linear_up_to(8),
        );
        let mut tbl_m = AdaptiveHashMap::with_hasher_and_policy(
            DeterministicBuildHasher::new(1),
            AdaptiveHash::linear_up_to(1),
        );
        for (k, v) in [(1, 10), (2, 20), (3, 30)] {
            lin_m.insert(k, v);
            tbl_m.insert(k, v);
        }
        let mut diff_m = lin_m.clone();
        diff_m.insert(3, 99);
        assert_frost_value!(
            scope: ContractScope::new("adaptive_hash_mut_eq", "std"),
            a: &lin_m,
            equal: &tbl_m,
            different: &diff_m,
            flags: [eq],
        );
        let empty_det = AdaptiveHashMap::<i32, i32, DeterministicBuildHasher>::default();
        let _empty_rand = AdaptiveHashMap::<i32, i32>::new();
        assert_frost_value!(
            scope: ContractScope::new("adaptive_hash_mut_dbg", "std"),
            empty: Some(&empty_det),
            nonempty: &tbl_m,
            check_debug: |is_empty, compact, _| assert_eq!(compact == "{}", is_empty),
            flags: [debug],
        );

        let f_lin = lin_m.clone().freeze_with(AdaptiveHash::linear_up_to(8));
        let f_tbl = lin_m.clone().freeze_with(AdaptiveHash::linear_up_to(1));
        assert_eq!(f_lin.representation(), HashRepr::Linear);
        assert_eq!(f_tbl.representation(), HashRepr::Table);
        let f_diff = diff_m.freeze_with(AdaptiveHash::linear_up_to(8));
        assert_frost_value!(
            scope: ContractScope::new("adaptive_hash_frozen_eq", "std"),
            a: &f_lin,
            equal: &f_tbl,
            different: &f_diff,
            flags: [eq],
        );
        let empty_f_det = AdaptiveFrozenHashMap::<i32, i32, DeterministicBuildHasher>::default();
        assert_frost_value!(
            scope: ContractScope::new("adaptive_hash_frozen_dbg", "std"),
            empty: Some(&empty_f_det),
            nonempty: &f_tbl,
            check_debug: |is_empty, compact, _| assert_eq!(compact == "{}", is_empty),
            flags: [debug],
        );

        let raw_std: HashMap<i32, i32> = HashMap::from([(1, 10), (2, 20)]);
        let from_sealed = raw_std.clone().seal().freeze_with(AdaptiveHash::default());
        let from_iter: AdaptiveFrozenHashMap<i32, i32> = [(1, 10), (2, 20)].into_iter().collect();
        assert_eq!(from_sealed.len(), 2);
        assert_eq!(from_iter.len(), 2);
        let _from_arr = AdaptiveHashMap::from([(1, 10), (2, 20)]);
        let _with_pol = AdaptiveHashMap::<i32, i32>::with_policy(AdaptiveHash::linear_up_to(4));
    }

    #[test]
    fn adaptive_hash_round_trip_drop_and_profile_contracts() {
        // Round-trip with thaw + thaw_with, partial drop on owned iter, profile markers.
        assert_frost_round_trip!(
            scope: ContractScope::new("adaptive_hash_rt", "std"),
            fresh: || {
                let mut m = AdaptiveHashMap::with_hasher_and_policy(
                    DeterministicBuildHasher::new(3),
                    AdaptiveHash::linear_up_to(2),
                );
                m.insert(1_i32, 10_i32);
                m.insert(2, 20);
                m
            },
            freeze: AdaptiveHashMap::freeze,
            thaw: |f| f.thaw_with(AdaptiveHash::linear_up_to(2)),
            edit: |m| {
                m.insert(3, 30);
                m.remove(&1);
            },
            observe_mut: |m| m.iter().map(|(k, v)| (*k, *v)).collect::<BTreeMap<_, _>>(),
            observe_frozen: |f| f.iter().map(|(k, v)| (*k, *v)).collect::<BTreeMap<_, _>>(),
            model: BTreeMap::from([(1_i32, 10_i32), (2, 20)]),
            model_edit: |m| {
                m.insert(3, 30);
                m.remove(&1);
            },
            model_observe: Clone::clone,
        );

        assert_frost_iter!(
            scope: ContractScope::new("adaptive_hash_drop", "std"),
            sizes: &[0, 1, 2, 3, 5],
            make_owned_iter: |n, tracker| {
                let mut m = AdaptiveHashMap::with_hasher_and_policy(
                    DeterministicBuildHasher::new(5),
                    AdaptiveHash::linear_up_to(2),
                );
                for i in 0..n {
                    m.insert(i, tracker.track(i));
                }
                m.into_iter()
            },
            flags: [owned_drop],
        );

        // Profile markers (`profile.rs`): Hashed & AdaptiveHashProfile Debug format.
        let h1 = Hashed::<DeterministicBuildHasher>::new();
        let h2 = Hashed::<DeterministicBuildHasher>::default();
        assert_eq!(format!("{h1:?}"), format!("{h2:?}"));
        assert_eq!(format!("{h1:?}"), "Hashed");
        let ah1 = AdaptiveHashProfile::<DeterministicBuildHasher>::new();
        let ah2 = AdaptiveHashProfile::<DeterministicBuildHasher>::default();
        assert_eq!(format!("{ah1:?}"), format!("{ah2:?}"));
        assert_eq!(format!("{ah1:?}"), "AdaptiveHashProfile");
    }

    #[test]
    fn adaptive_hash_representative_and_unwind_contracts() {
        type RepIn = Vec<(i32, (&'static str, usize), i32)>;
        let rep_cases: Vec<(&str, RepIn)> = vec![(
            "linear_then_promote",
            vec![
                (1, ("first", 0), 10),
                (2, ("first", 1), 20),
                (1, ("dup_lin", 2), 100),
                (3, ("promote", 3), 30),
                (2, ("dup_tbl", 4), 200),
            ],
        )];
        assert_frost_rep!(
            scope: ContractScope::new("adaptive_hash_rep", "std"),
            step: "first_key_last_value",
            cases: &rep_cases,
            unique_classes: true,
            build: |xs| {
                let mut m = AdaptiveHashMap::with_hasher_and_policy(
                    DeterministicBuildHasher::new(13),
                    AdaptiveHash::linear_up_to(2),
                );
                for &(k, tag, v) in xs {
                    m.insert(TaggedKey::new(k, tag), v);
                }
                m
            },
            project_tags: |m| {
                let mut v: Vec<_> = m.iter().map(|(k, v)| (*k.key(), (*k.tag(), *v))).collect();
                v.sort_by_key(|(k, _)| *k);
                v
            },
            expected_tags: |_| {
                vec![
                    (1, (("first", 0), 100)),
                    (2, (("first", 1), 200)),
                    (3, (("promote", 3), 30)),
                ]
            },
            probe: |m, class| {
                LookupRef::get_key_value(m, &TaggedKey::new(*class, ("q", 0)))
                    .map(|(k, v)| (*k.tag(), *v))
            },
        );

        assert_frost_unwind!(
            scope: ContractScope::new("adaptive_hash_unwind", "std"),
            step: "promote_hash_panic",
            operation: Operation::Hash,
            trigger_calls: &[1, 2],
            fresh: |probe, tracker| {
                let mut m = AdaptiveHashMap::with_hasher_and_policy(
                    DeterministicBuildHasher::new(17),
                    AdaptiveHash::linear_up_to(2),
                );
                m.insert(probe.wrap(1_i32), tracker.track(10_usize));
                m.insert(probe.wrap(2_i32), tracker.track(20_usize));
                (m, probe.wrap(3_i32), Some(tracker.track(30_usize)))
            },
            act: |(m, k, v_opt)| {
                let v = v_opt.take().expect("fresh tracked value");
                let _ = m.insert(k.clone(), v);
            },
            check_after: |(m, _, _), _tracker| {
                let _ = m.len();
            },
        );
    }
}

// ============================================================================
// Stored freeze plans (`plan.rs`) & profile markers (`profile.rs`)
// ============================================================================

#[test]
fn stored_compact_and_sorted_plans_cover_all_stdlib_backends() {
    use std::collections::BTreeSet;

    assert_eq!(format!("{Stored:?}"), "Stored");
    assert_eq!(
        format!("{AdaptiveOrderedProfile:?}"),
        "AdaptiveOrderedProfile"
    );

    let from_vec = vec![3_i32, 1, 2].compact();
    assert_eq!(from_vec.as_slice(), &[3, 1, 2]);
    let from_boxed: FrozenVec<i32> = vec![3, 1, 2].into_boxed_slice().freeze_with(Compact);
    assert_eq!(from_boxed.as_slice(), &[3, 1, 2]);
    let mut dq = VecDeque::from([1_i32, 2, 3]);
    dq.rotate_left(1);
    assert_eq!(dq.compact().as_slice(), &[2, 3, 1]);
    let list: LinkedList<i32> = [4, 5, 6].into_iter().collect();
    assert_eq!(list.compact().as_slice(), &[4, 5, 6]);
    assert_eq!(vec![7, 8].seal().compact().as_slice(), &[7, 8]);

    let heap = BinaryHeap::from([5_i32, 1, 4, 2, 3]);
    let sorted: FrozenVec<i32> = heap.freeze_with(Sorted);
    assert_eq!(sorted.as_slice(), &[1, 2, 3, 4, 5]);

    let bmap = BTreeMap::from([(2_i32, "b"), (1, "a")]);
    assert_eq!(bmap.clone().compact().get(&1), Some(&"a"));
    assert_eq!(bmap.seal().compact().get(&2), Some(&"b"));

    let bset = BTreeSet::from([3_i32, 1, 2]);
    assert!(bset.clone().compact().contains(&2));
    assert!(bset.seal().compact().contains(&3));

    #[cfg(feature = "std")]
    {
        use std::collections::{HashMap, HashSet};
        let std_hash_map = HashMap::from([(1_i32, "one"), (2, "two")]);
        assert_eq!(std_hash_map.clone().compact().get(&1), Some(&"one"));
        assert_eq!(std_hash_map.seal().compact().get(&2), Some(&"two"));

        let hset = HashSet::from([10_i32, 20]);
        assert!(hset.clone().compact().contains(&10));
        assert!(hset.seal().compact().contains(&20));
    }
}
