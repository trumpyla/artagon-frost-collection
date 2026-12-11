//! Parameterized boundary contract and truth-oracle suite for `SeqView`,
//! `BagMultiMap` (`FrozenOrderedBagMultimap`, `MutableOrderedBagMultimap`, and
//! under `std` `FrozenHashBagMultimap`, `MutableHashBagMultimap`), weighted
//! composition (`[BAGREL-COMP]`), and admitted closure forms
//! (`[CLOSURE-STABLE]`).

#![allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::items_after_statements,
    clippy::assert_is_empty,
    reason = "contract conformance tests exercise dense boundary tables and local helper sources"
)]

use core::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use frost_stored::adaptive::{Inline, InlineFrozenVec, InlineVec};
use frost_stored::family::{
    BagCountOverflow, ClosureError, ClosureStop, FrozenOrderedBagMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, FrozenVec, MutableOrderedBagMultimap, MutableVec,
};
use frost_stored::read::{BatchMultimapSliceRef, ElementType, Elements, Len, MultimapSliceRef};
use frost_stored::seq_view::{SeqSource, SeqViewMaterializeExt, empty_seq, seq_view};
use frost_stored::{Compact, CompactExt, FreezeWith, Frozen, SealExt, SnapshotValue};
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, TaggedKey};
use frost_test_support::trackers::{CountedKey, DropTracker, QueryCounters};
use frost_test_support::workload::Rng;
use frost_test_support::{
    assert_frost_batch, assert_frost_iter, assert_frost_rejected, assert_frost_rep,
    assert_frost_round_trip, assert_frost_value,
};

type OracleBagMm<K, V> = BTreeMap<K, BTreeMap<V, u64>>;

fn assert_snapshot_value<T: SnapshotValue>() {}

fn oracle_from_counts<K: Ord + Clone, V: Ord + Clone>(
    entries: &[(K, V, u64)],
) -> OracleBagMm<K, V> {
    let mut out: OracleBagMm<K, V> = BTreeMap::new();
    for (k, v, c) in entries {
        if *c == 0 {
            continue;
        }
        let fiber = out.entry(k.clone()).or_default();
        let slot = fiber.entry(v.clone()).or_insert(0);
        *slot = slot.checked_add(*c).expect("oracle test input fits u64");
    }
    out
}

fn project_ordered_frozen<K: Ord + Clone, V: Ord + Clone>(
    m: &FrozenOrderedBagMultimap<K, V>,
) -> OracleBagMm<K, V> {
    let mut out = BTreeMap::new();
    for (k, fiber) in m {
        let mut f = BTreeMap::new();
        for (v, c) in fiber {
            assert!(c >= 1, "[MM-SUPPORT] zero count must never be stored");
            f.insert(v.clone(), c);
        }
        assert!(
            !f.is_empty(),
            "[MM-SUPPORT] empty fiber must never be stored"
        );
        out.insert(k.clone(), f);
    }
    assert_eq!(out.len(), m.distinct_keys_len());
    let pairs: usize = out.values().map(BTreeMap::len).sum();
    assert_eq!(pairs, m.distinct_pairs_len());
    let occ: u128 = out
        .values()
        .flat_map(|f| f.values().copied())
        .map(u128::from)
        .sum();
    assert_eq!(occ, m.total_occurrences_wide());
    out
}

fn project_ordered_mutable<K: Ord + Clone, V: Ord + Clone>(
    m: &MutableOrderedBagMultimap<K, V>,
) -> OracleBagMm<K, V> {
    let mut out = BTreeMap::new();
    for (k, fiber) in m {
        let mut f = BTreeMap::new();
        for (v, c) in fiber {
            assert!(c >= 1, "[MM-SUPPORT] zero count must never be stored");
            f.insert(v.clone(), c);
        }
        assert!(
            !f.is_empty(),
            "[MM-SUPPORT] empty fiber must never be stored"
        );
        out.insert(k.clone(), f);
    }
    assert_eq!(out.len(), m.distinct_keys_len());
    let pairs: usize = out.values().map(BTreeMap::len).sum();
    assert_eq!(pairs, m.distinct_pairs_len());
    let occ: u128 = out
        .values()
        .flat_map(|f| f.values().copied())
        .map(u128::from)
        .sum();
    assert_eq!(occ, m.total_occurrences_wide());
    out
}

fn oracle_combine<K: Ord + Clone, V: Ord + Clone>(
    left: &OracleBagMm<K, V>,
    right: &OracleBagMm<K, V>,
    f: impl Fn(u64, u64) -> u64,
) -> OracleBagMm<K, V> {
    let mut all_keys: BTreeSet<K> = left.keys().cloned().collect();
    all_keys.extend(right.keys().cloned());
    let mut out = BTreeMap::new();
    for k in all_keys {
        let lf = left.get(&k);
        let rf = right.get(&k);
        let mut all_vals: BTreeSet<V> = BTreeSet::new();
        if let Some(m) = lf {
            all_vals.extend(m.keys().cloned());
        }
        if let Some(m) = rf {
            all_vals.extend(m.keys().cloned());
        }
        let mut fiber = BTreeMap::new();
        for v in all_vals {
            let a = lf.and_then(|m| m.get(&v).copied()).unwrap_or(0);
            let b = rf.and_then(|m| m.get(&v).copied()).unwrap_or(0);
            let c = f(a, b);
            if c != 0 {
                fiber.insert(v, c);
            }
        }
        if !fiber.is_empty() {
            out.insert(k, fiber);
        }
    }
    out
}

fn oracle_compose<K: Ord + Clone, V: Ord, W: Ord + Clone>(
    left: &OracleBagMm<K, V>,
    right: &OracleBagMm<V, W>,
) -> OracleBagMm<K, W> {
    let mut out = BTreeMap::new();
    for (k, lf) in left {
        let mut fiber: BTreeMap<W, u64> = BTreeMap::new();
        for (v, &rc) in lf {
            if let Some(rf) = right.get(v) {
                for (w, &sc) in rf {
                    let prod = rc.checked_mul(sc).expect("oracle compose mul fits u64");
                    let slot = fiber.entry(w.clone()).or_insert(0);
                    *slot = slot.checked_add(prod).expect("oracle compose add fits u64");
                }
            }
        }
        if !fiber.is_empty() {
            out.insert(k.clone(), fiber);
        }
    }
    out
}

// ============================================================================
// SeqView contracts (`src/seq_view.rs`)
// ============================================================================

#[test]
fn seq_view_sources_monoid_slice_and_reverse_contracts() {
    for n in BOUNDARY_SIZES {
        let raw: Vec<i32> = (0..n).map(|i| ((i * 3) % 7) as i32).collect();
        let slice: &[i32] = &raw;
        let boxed: Box<[i32]> = raw.clone().into_boxed_slice();
        let deque: VecDeque<i32> = raw.iter().copied().collect();
        let frozen_vec_std: Frozen<Vec<i32>> = raw.clone().seal();
        let frozen_deque: Frozen<VecDeque<i32>> = deque.clone().seal();
        let frozen_vec: FrozenVec<i32> = raw.clone().compact();
        let mut_vec: MutableVec<i32> = MutableVec::from(raw.clone());
        let inline_frozen: InlineFrozenVec<i32, 4> = raw.clone().freeze_with(Inline::<4>);
        let inline_mut: InlineVec<i32, 4> = inline_frozen.clone().thaw();

        assert_eq!(seq_view(slice).len_wide(), n as u128);
        assert_eq!(seq_view(slice).is_empty(), n == 0);
        assert_eq!(seq_view(slice).to_frozen_vec(), frozen_vec);
        assert_eq!(seq_view(&raw).iter().copied().collect::<Vec<_>>(), raw);
        assert_eq!(seq_view(&boxed).iter().copied().collect::<Vec<_>>(), raw);
        assert_eq!(seq_view(&deque).iter().copied().collect::<Vec<_>>(), raw);
        assert_eq!(
            seq_view(&frozen_vec_std)
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            raw
        );
        assert_eq!(
            seq_view(&frozen_deque).iter().copied().collect::<Vec<_>>(),
            raw
        );
        assert_eq!(
            seq_view(&frozen_vec).iter().copied().collect::<Vec<_>>(),
            raw
        );
        assert_eq!(seq_view(&mut_vec).iter().copied().collect::<Vec<_>>(), raw);
        assert_eq!(
            seq_view(&inline_frozen).iter().copied().collect::<Vec<_>>(),
            raw
        );
        assert_eq!(
            seq_view(&inline_mut).iter().copied().collect::<Vec<_>>(),
            raw
        );

        let v = seq_view(&frozen_vec);
        assert_eq!(v.first(), raw.first());
        assert_eq!(v.last(), raw.last());
        assert_eq!(v.get(0), raw.first());
        assert_eq!(v.get(n), None);
        if n > 0 {
            assert_eq!(v.get(n - 1), raw.last());
        }

        // IntoIterator for &SeqView and iterator traits.
        let via_into: Vec<i32> = (&v).into_iter().copied().collect();
        assert_eq!(via_into, raw);
        assert_frost_iter!(
            scope: ContractScope::new("seq_view_leaf", "alloc"),
            step: "iter",
            model: &raw,
            make_iter: || v.iter().copied(),
            flags: [back, fused],
        );
        assert_eq!(v.iter().clone().copied().collect::<Vec<_>>(), raw);

        // [SEQ-MONOID] identity laws: ε ++ s == s == s ++ ε.
        let eps = empty_seq::<i32>();
        assert!(eps.is_empty());
        assert_eq!(eps.len_wide(), 0);
        let left_id = eps.concat(v);
        let right_id = v.concat(eps);
        assert_eq!(left_id.len_wide(), n as u128);
        assert_eq!(right_id.len_wide(), n as u128);
        assert_eq!(left_id.iter().copied().collect::<Vec<_>>(), raw);
        assert_eq!(right_id.iter().copied().collect::<Vec<_>>(), raw);
    }

    // Array source, [SEQ-MONOID] associativity, non-commutativity, and homomorphisms.
    let a = [1_i32, 2, 1];
    let b = [2_i32, 3];
    let c = [3_i32, 4, 1];
    let assoc_l = seq_view(&a).concat(seq_view(&b)).concat(seq_view(&c));
    let assoc_r = seq_view(&a).concat(seq_view(&b).concat(seq_view(&c)));
    assert_eq!(assoc_l.len_wide(), 8);
    assert_eq!(assoc_r.len_wide(), 8);
    let expected_abc = vec![1, 2, 1, 2, 3, 3, 4, 1];
    assert_eq!(assoc_l.iter().copied().collect::<Vec<_>>(), expected_abc);
    assert_eq!(assoc_r.iter().copied().collect::<Vec<_>>(), expected_abc);

    // Non-commutativity: a ++ b != b ++ a.
    assert_ne!(
        seq_view(&a)
            .concat(seq_view(&b))
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        seq_view(&b)
            .concat(seq_view(&a))
            .iter()
            .copied()
            .collect::<Vec<_>>()
    );

    // Reverse law: reverse(s ++ t) == reverse(t) ++ reverse(s), double reverse == id.
    let rev_ab = seq_view(&a).concat(seq_view(&b)).rev();
    let rev_b_rev_a = seq_view(&b).rev().concat(seq_view(&a).rev());
    assert_eq!(rev_ab.len_wide(), 5);
    assert_eq!(
        rev_ab.iter().copied().collect::<Vec<_>>(),
        rev_b_rev_a.iter().copied().collect::<Vec<_>>()
    );
    assert_eq!(
        rev_ab.rev().iter().copied().collect::<Vec<_>>(),
        vec![1, 2, 1, 2, 3]
    );
    assert_frost_iter!(
        scope: ContractScope::new("seq_view_concat_rev", "alloc"),
        step: "rev_iter",
        model: &[3, 2, 1, 2, 1],
        make_iter: || rev_ab.iter().copied(),
        flags: [back, fused],
    );

    // Homomorphisms: count(a ++ b) == sum(count(a), count(b)) and
    // support(a ++ b) == union(support(a), support(b)).
    let bag_ab = seq_view(&a).concat(seq_view(&b)).to_ordered_bag();
    let bag_sum = seq_view(&a)
        .to_ordered_bag()
        .sum(&seq_view(&b).to_ordered_bag())
        .expect("small bag sum fits");
    assert_eq!(bag_ab, bag_sum);
    let set_ab = seq_view(&a).concat(seq_view(&b)).to_ordered_set();
    let set_union: FrozenOrderedSet<i32> = seq_view(&a)
        .to_ordered_set()
        .union(&seq_view(&b).to_ordered_set())
        .copied()
        .collect();
    assert_eq!(set_ab, set_union);

    // Checked slicing across Concat, nested Slice, Reverse, and bounds errors.
    let sliced = assoc_l.try_slice(1..7).expect("1..7 in 0..8");
    assert_eq!(sliced.len_wide(), 6);
    assert_eq!(
        sliced.iter().copied().collect::<Vec<_>>(),
        vec![2, 1, 2, 3, 3, 4]
    );
    let nested = sliced.try_slice(1..5).expect("1..5 in 0..6");
    assert_eq!(nested.len_wide(), 4);
    assert_frost_iter!(
        scope: ContractScope::new("seq_view_nested_slice", "alloc"),
        step: "slice_iter",
        model: &[1, 2, 3, 3],
        make_iter: || nested.iter().copied(),
        flags: [back, fused],
    );
    assert_eq!(
        nested.iter().clone().copied().collect::<Vec<_>>(),
        vec![1, 2, 3, 3]
    );
    let empty_slice = assoc_l.try_slice(8..8).expect("8..8 valid empty");
    assert!(empty_slice.is_empty());
    assert_eq!(empty_slice.iter().next(), None);
    assert_eq!(empty_slice.iter().next_back(), None);

    // Error paths & Error/Display/Debug/Copy formatting.
    #[allow(
        clippy::reversed_empty_ranges,
        reason = "intentional inverted range to verify SliceOutOfBounds rejection"
    )]
    let err_inv = assoc_l.try_slice(5..3).expect_err("inverted range");
    assert_eq!((err_inv.start, err_inv.end, err_inv.len), (5, 3, 8));
    assert!(err_inv.to_string().contains("5..3"));
    let _: &dyn core::error::Error = &err_inv;
    let err_oob = assoc_l.try_slice(2..9).expect_err("past end");
    assert_eq!((err_oob.start, err_oob.end, err_oob.len), (2, 9, 8));
    let err_empty = empty_seq::<i32>().try_slice(0..1).expect_err("empty oob");
    assert_eq!(err_empty.len, 0);

    // Debug & Clone coverage on view/node/iter wrappers.
    assert!(!format!("{:?}", empty_seq::<i32>()).is_empty());
    assert!(!format!("{:?}", seq_view(&a)).is_empty());
    assert!(!format!("{assoc_l:?}").is_empty());
    assert!(!format!("{sliced:?}").is_empty());
    assert!(!format!("{rev_ab:?}").is_empty());
    assert!(!format!("{:?}", sliced.iter()).is_empty());
    let mut exhausted = sliced.iter();
    let _ = exhausted.by_ref().count();
    assert_eq!(exhausted.size_hint(), (0, Some(0)));
    assert_eq!(exhausted.next(), None);
    assert_eq!(exhausted.next_back(), None);
    let mut slice_back = seq_view(&a)
        .concat(seq_view(&b))
        .try_slice(1..4)
        .unwrap()
        .iter();
    assert_eq!(slice_back.next_back(), Some(&2));
    assert_eq!(slice_back.next(), Some(&2));
    assert_eq!(slice_back.next_back(), Some(&1));
    assert_eq!(slice_back.next_back(), None);
}

#[test]
fn seq_view_zip_stable_merge_non_clone_and_effect_contracts() {
    // Zip: min length, no padding, and sequences.md misalignment counterexample.
    let s = [1_i32];
    let t = [2_i32];
    let u: [i32; 0] = [];
    let v = [3_i32];
    let lhs_zip = seq_view(&s)
        .concat(seq_view(&t))
        .zip(seq_view(&u).concat(seq_view(&v)));
    let rhs_zip_l = seq_view(&s).zip(seq_view(&u));
    let rhs_zip_r = seq_view(&t).zip(seq_view(&v));
    assert_eq!(lhs_zip.len_wide(), 1);
    assert!(!lhs_zip.is_empty());
    assert!(rhs_zip_l.is_empty());
    let lhs_pairs: Vec<(i32, i32)> = (&lhs_zip).into_iter().map(|(&x, &y)| (x, y)).collect();
    let mut rhs_pairs: Vec<(i32, i32)> = (&rhs_zip_l).into_iter().map(|(&x, &y)| (x, y)).collect();
    rhs_pairs.extend((&rhs_zip_r).into_iter().map(|(&x, &y)| (x, y)));
    assert_eq!(lhs_pairs, vec![(1, 3)]);
    assert_eq!(rhs_pairs, vec![(2, 3)]);
    assert_ne!(lhs_pairs, rhs_pairs);

    // try_zip_exact: equal vs unequal lengths.
    let eq_l = [10_i32, 20, 30];
    let eq_r = ['a', 'b', 'c'];
    let exact = seq_view(&eq_l)
        .try_zip_exact(seq_view(&eq_r))
        .expect("equal lengths");
    assert_eq!(exact.len_wide(), 3);
    assert!(!exact.is_empty());
    let exact_pairs: Vec<(i32, char)> = (&exact).into_iter().map(|(&x, &y)| (x, y)).collect();
    assert_eq!(exact_pairs, vec![(10, 'a'), (20, 'b'), (30, 'c')]);
    let empty_exact = empty_seq::<i32>()
        .try_zip_exact(empty_seq::<char>())
        .expect("both empty");
    assert!(empty_exact.is_empty());
    assert_eq!(empty_exact.iter().next(), None);

    let short_r = ['a', 'b'];
    let mismatch = seq_view(&eq_l)
        .try_zip_exact(seq_view(&short_r))
        .expect_err("length mismatch");
    assert_eq!((mismatch.expected, mismatch.actual), (3, 2));

    let mut zip_it = lhs_zip.iter();
    assert_eq!(zip_it.size_hint(), (1, Some(1)));
    let cloned_zip = zip_it.clone();
    assert_eq!(cloned_zip.count(), 1);
    assert!(zip_it.next().is_some());
    assert!(zip_it.next().is_none());
    assert_eq!(zip_it.size_hint(), (0, Some(0)));
    assert!(zip_it.next().is_none());
    assert!(!format!("{zip_it:?}").is_empty());

    // stable_merge_by_key: tie-breaking takes LEFT first, preserves all duplicates.
    let left_tagged = [
        TaggedKey::new(1_i32, "L1a"),
        TaggedKey::new(1, "L1b"),
        TaggedKey::new(3, "L3"),
        TaggedKey::new(5, "L5"),
    ];
    let right_tagged = [
        TaggedKey::new(1_i32, "R1"),
        TaggedKey::new(2, "R2"),
        TaggedKey::new(3, "R3"),
    ];
    let merge = seq_view(&left_tagged).stable_merge_by_key(seq_view(&right_tagged), |k| *k.key());
    assert_eq!(merge.len_wide(), 7);
    assert!(!merge.is_empty());
    assert!(!format!("{merge:?}").is_empty());
    let tags: Vec<(i32, &str)> = merge.iter().map(|k| (*k.key(), *k.tag())).collect();
    assert_eq!(
        tags,
        vec![
            (1, "L1a"),
            (1, "L1b"),
            (1, "R1"),
            (2, "R2"),
            (3, "L3"),
            (3, "R3"),
            (5, "L5"),
        ]
    );

    // [SEQ-EFFECT]: key callback is invoked at most once per compared element,
    // zero times for trailing elements after opposite side finishes, and stops on early exit.
    let calls = Cell::new(0_usize);
    let merge_count = seq_view(&left_tagged).stable_merge_by_key(seq_view(&right_tagged), |k| {
        calls.set(calls.get() + 1);
        *k.key()
    });
    let mut m_it = merge_count.into_merge_iter();
    assert!(!format!("{m_it:?}").is_empty());
    assert_eq!(m_it.size_hint(), (7, Some(7)));
    let all_merged: Vec<&str> = m_it.by_ref().map(|k| *k.tag()).collect();
    assert_eq!(all_merged.len(), 7);
    // Every element had key() called at most once (7 elements -> 7 calls; cached across comparisons).
    assert_eq!(calls.get(), 7);
    assert_eq!(m_it.size_hint(), (0, Some(0)));
    assert_eq!(m_it.next(), None);

    // Early exit only invokes key on visited prefix + 1 lookahead on opposite side.
    let early_calls = Cell::new(0_usize);
    let early = seq_view(&left_tagged).stable_merge_by_key(seq_view(&right_tagged), |k| {
        early_calls.set(early_calls.get() + 1);
        *k.key()
    });
    let first_two: Vec<&str> = early.into_merge_iter().take(2).map(|k| *k.tag()).collect();
    assert_eq!(first_two, vec!["L1a", "L1b"]);
    assert_eq!(early_calls.get(), 3); // L1a, R1, L1b

    // Right trailing elements when left finishes first, plus empty merge.
    let short_l = [1_i32];
    let long_r = [2_i32, 3, 4];
    let r_calls = Cell::new(0_usize);
    let r_out: Vec<i32> = seq_view(&short_l)
        .stable_merge_by_key(seq_view(&long_r), |&x| {
            r_calls.set(r_calls.get() + 1);
            x
        })
        .into_merge_iter()
        .copied()
        .collect();
    assert_eq!(r_out, vec![1, 2, 3, 4]);
    assert_eq!(r_calls.get(), 2); // only 1 vs 2 compared; 3 and 4 bypass key()
    assert!(
        empty_seq::<i32>()
            .stable_merge_by_key(empty_seq::<i32>(), |&x| x)
            .is_empty()
    );

    // Unsorted inputs: safe, no panic, complete multiset of occurrences.
    let u_l = [5_i32, 1, 4];
    let u_r = [3_i32, 2];
    let mut u_out: Vec<i32> = seq_view(&u_l)
        .stable_merge_by_key(seq_view(&u_r), |&x| x)
        .iter()
        .copied()
        .collect();
    u_out.sort_unstable();
    assert_eq!(u_out, vec![1, 2, 3, 4, 5]);

    // Non-Clone DropTracked payloads across all SeqView operations: zero leaks/double drops.
    let tracker = DropTracker::default();
    {
        let lv: FrozenVec<_> = vec![tracker.track(1_i32), tracker.track(3)].into();
        let rv: InlineFrozenVec<_, 4> =
            vec![tracker.track(2_i32), tracker.track(4)].freeze_with(Inline::<4>);
        let cat = seq_view(&lv).concat(seq_view(&rv));
        let vals: Vec<i32> = cat.iter().map(|t| *t.value()).collect();
        assert_eq!(vals, vec![1, 3, 2, 4]);
        let sl = cat.try_slice(1..3).unwrap();
        assert_eq!(
            sl.iter().map(|t| *t.value()).collect::<Vec<_>>(),
            vec![3, 2]
        );
        let zp = seq_view(&lv).try_zip_exact(seq_view(&rv)).unwrap();
        assert_eq!(
            zp.iter()
                .map(|(a, b)| (*a.value(), *b.value()))
                .collect::<Vec<_>>(),
            vec![(1, 2), (3, 4)]
        );
        let mg: Vec<i32> = seq_view(&lv)
            .stable_merge_by_key(seq_view(&rv), |t| *t.value())
            .iter()
            .map(|t| *t.value())
            .collect();
        assert_eq!(mg, vec![1, 2, 3, 4]);
        assert_eq!(tracker.live(), 4);
    }
    assert_eq!(tracker.live(), 0);
    assert_eq!(tracker.dropped(), 4);

    // Custom SeqSource edge cases: unbounded size_hint, dishonest Len, and >usize::MAX wide len.
    struct UnboundedHintIter<'a>(&'a [i32], usize);
    impl<'a> Iterator for UnboundedHintIter<'a> {
        type Item = &'a i32;
        fn next(&mut self) -> Option<Self::Item> {
            let item = self.0.get(self.1)?;
            self.1 += 1;
            Some(item)
        }
        fn size_hint(&self) -> (usize, Option<usize>) {
            (0, None)
        }
    }
    struct UnboundedSeq<'a>(&'a [i32]);
    impl ElementType for UnboundedSeq<'_> {
        type Item = i32;
    }
    impl Elements for UnboundedSeq<'_> {
        type Iter<'a>
            = UnboundedHintIter<'a>
        where
            Self: 'a;
        fn elements(&self) -> Self::Iter<'_> {
            UnboundedHintIter(self.0, 0)
        }
    }
    impl SeqSource for UnboundedSeq<'_> {}

    let ub = UnboundedSeq(&[1, 2]);
    let bounded = [10, 20, 30];
    assert_eq!(
        seq_view(&ub).zip(seq_view(&bounded)).iter().size_hint(),
        (0, Some(3))
    );
    assert_eq!(
        seq_view(&bounded).zip(seq_view(&ub)).iter().size_hint(),
        (0, Some(3))
    );
    assert_eq!(
        seq_view(&ub).zip(seq_view(&ub)).iter().size_hint(),
        (0, None)
    );

    // Dishonest Len > Elements: SliceIter terminates and fuses safely in both directions.
    struct OverLenSeq<'a>(&'a [i32], usize);
    impl ElementType for OverLenSeq<'_> {
        type Item = i32;
    }
    impl Elements for OverLenSeq<'_> {
        type Iter<'a>
            = core::slice::Iter<'a, i32>
        where
            Self: 'a;
        fn elements(&self) -> Self::Iter<'_> {
            self.0.iter()
        }
    }
    impl Len for OverLenSeq<'_> {
        fn len(&self) -> usize {
            self.1
        }
    }
    impl SeqSource for OverLenSeq<'_> {}

    let dishonest = OverLenSeq(&[7], 5);
    let mut sl_f = seq_view(&dishonest).try_slice(0..4).unwrap().iter();
    assert_eq!(sl_f.len(), 4);
    assert_eq!(sl_f.next(), Some(&7));
    assert_eq!(sl_f.next(), None);
    assert_eq!(sl_f.len(), 0);
    assert_eq!(sl_f.next(), None);

    let mut sl_b = seq_view(&dishonest).try_slice(0..4).unwrap().iter();
    assert_eq!(sl_b.next_back(), None);
    assert_eq!(sl_b.len(), 0);
    assert_eq!(sl_b.next_back(), None);

    // Wide len > usize::MAX saturates LengthMismatch distinctly.
    let huge = OverLenSeq(&[], usize::MAX);
    let wide1 = seq_view(&huge).concat(seq_view(&huge));
    let wide2 = wide1.concat(seq_view(&huge));
    assert!(wide1.len_wide() > usize::MAX as u128);
    assert!(wide2.len_wide() > wide1.len_wide());
    let wide_err = wide1
        .try_zip_exact(wide2)
        .expect_err("distinct wide lengths");
    assert_ne!(wide_err.expected, wide_err.actual);
    let mut wide_sl = wide1.try_slice(0..1).unwrap().iter();
    assert_eq!(wide_sl.next_back(), None);
}

// ============================================================================
// Ordered BagMultiMap contracts (`src/family/bag_multimap.rs`)
// ============================================================================

#[test]
fn ordered_bag_multimap_boundary_oracle_and_mutations_contracts() {
    assert_snapshot_value::<FrozenOrderedBagMultimap<u64, u64>>();

    for n in BOUNDARY_SIZES {
        let mut triples = Vec::new();
        for i in 0..n {
            let k = (i % 5) as u64;
            let v = ((i * 3) % 7) as u64;
            let c = ((i % 4) + 1) as u64;
            triples.push((k, v, c));
        }
        // Include explicit zero-count entries that must be elided ([MM-SUPPORT]).
        triples.push((999, 1, 0));
        if n > 0 {
            triples.push((0, 999, 0));
        }

        let oracle = oracle_from_counts(&triples);
        let frozen = FrozenOrderedBagMultimap::try_from_counts(triples.clone())
            .expect("small counts fit u64");
        assert_eq!(project_ordered_frozen(&frozen), oracle);
        assert_eq!(frozen.is_empty(), oracle.is_empty());
        assert_eq!(
            frozen.keys(),
            &oracle.keys().copied().collect::<Vec<_>>()[..]
        );
        assert_eq!(
            frozen.try_total_occurrences(),
            Ok(u64::try_from(frozen.total_occurrences_wide()).unwrap())
        );

        // Lookup parity: count, contains_key, contains_entry, get_values, fiber, MultimapSliceRef.
        for k in 0_u64..7 {
            let expected_fiber = oracle.get(&k);
            assert_eq!(frozen.contains_key(&k), expected_fiber.is_some());
            let expected_vals: Vec<u64> = expected_fiber
                .map(|m| m.keys().copied().collect())
                .unwrap_or_default();
            assert_eq!(frozen.get_values(&k), &expected_vals[..]);
            assert_eq!(
                <FrozenOrderedBagMultimap<u64, u64> as MultimapSliceRef<u64>>::get_values(
                    &frozen, &k
                ),
                &expected_vals[..]
            );
            let fib = frozen.fiber(&k);
            assert_eq!(fib.values_slice(), &expected_vals[..]);
            let expected_cnts: Vec<u64> = expected_fiber
                .map(|m| m.values().copied().collect())
                .unwrap_or_default();
            assert_eq!(fib.counts_slice(), &expected_cnts[..]);
            let expected_pairs: Vec<(u64, u64)> = expected_fiber
                .map(|m| m.iter().map(|(&v, &c)| (v, c)).collect())
                .unwrap_or_default();
            assert_frost_iter!(
                scope: ContractScope::new("ordered_bag_multimap_fiber", "alloc"),
                step: "fiber",
                model: &expected_pairs,
                make_iter: || frozen.fiber(&k).map(|(&v, c)| (v, c)),
                flags: [back, exact, fused],
            );
            assert_eq!(
                frozen
                    .fiber(&k)
                    .clone()
                    .map(|(&v, c)| (v, c))
                    .collect::<Vec<_>>(),
                expected_pairs
            );
            for v in 0_u64..9 {
                let exp_c = expected_fiber.and_then(|m| m.get(&v).copied()).unwrap_or(0);
                assert_eq!(frozen.count(&k, &v), exp_c);
                assert_eq!(frozen.contains_entry(&k, &v), exp_c != 0);
            }
        }

        // BatchMultimapSliceRef parity, sentinel protection, and zero-query mismatch panic.
        let counters = QueryCounters::default();
        let counted_triples: Vec<(CountedKey<u64>, u64, u64)> = triples
            .iter()
            .map(|&(k, v, c)| (CountedKey::new(k, &counters), v, c))
            .collect();
        let f_counted = FrozenOrderedBagMultimap::try_from_counts(counted_triples).unwrap();
        let batch_queries: Vec<CountedKey<u64>> = [0_u64, 2, 99, 4]
            .into_iter()
            .map(|q| CountedKey::new(q, &counters))
            .collect();
        let sentinel_a: &[u64] = &[777];
        let sentinel_b: &[u64] = &[888];
        let f_ref = &f_counted;
        assert_frost_batch!(
            scope: ContractScope::new("frozen_ordered_bag_multimap", "alloc"),
            method: "get_values_batch",
            receiver: &f_ref,
            queries: &batch_queries,
            scalar: |r: &&FrozenOrderedBagMultimap<CountedKey<u64>, u64>, q: &CountedKey<u64>| {
                r.get_values(q).to_vec()
            },
            batch: |r: &&FrozenOrderedBagMultimap<CountedKey<u64>, u64>,
                    qs: &[CountedKey<u64>],
                    out: &mut [&[u64]]| {
                BatchMultimapSliceRef::get_values_batch(*r, qs, out);
            },
            trait_batch: |r: &&FrozenOrderedBagMultimap<CountedKey<u64>, u64>,
                          qs: &[CountedKey<u64>],
                          out: &mut [&[u64]]| {
                <FrozenOrderedBagMultimap<CountedKey<u64>, u64> as BatchMultimapSliceRef<
                    CountedKey<u64>,
                >>::get_values_batch(*r, qs, out);
            },
            oracle: |_idx, q: &CountedKey<u64>| {
                oracle
                    .get(q.value())
                    .map(|m| m.keys().copied().collect::<Vec<_>>())
                    .unwrap_or_default()
            },
            fresh_slots: |len, pass| vec![if pass == 0 { sentinel_a } else { sentinel_b }; len],
            snapshot_slot: |s: &&[u64]| (s.as_ptr() as usize, s.len()),
            project_out: |s: &&[u64]| s.to_vec(),
            query_count: || counters.total(),
        );

        // Freeze/thaw round-trip + Compact FreezeWith + post-thaw mutation.
        let triples_for_rt = triples.clone();
        assert_frost_round_trip!(
            scope: ContractScope::new("ordered_bag_multimap", "alloc"),
            fresh: || MutableOrderedBagMultimap::try_from_counts(triples_for_rt.clone()).unwrap(),
            freeze: |m: MutableOrderedBagMultimap<u64, u64>| m.freeze_with(Compact),
            thaw: FrozenOrderedBagMultimap::thaw,
            edit: |m: &mut MutableOrderedBagMultimap<u64, u64>| {
                m.try_add(77, 88, 3).unwrap();
                m.remove(&0, &0, 1);
            },
            observe_mut: project_ordered_mutable,
            observe_frozen: project_ordered_frozen,
            model: oracle.clone(),
            model_edit: |om: &mut OracleBagMm<u64, u64>| {
                *om.entry(77).or_default().entry(88).or_insert(0) += 3;
                if let Some(f) = om.get_mut(&0) {
                    if let Some(c) = f.get_mut(&0) {
                        if *c <= 1 {
                            f.remove(&0);
                        } else {
                            *c -= 1;
                        }
                    }
                    if f.is_empty() {
                        om.remove(&0);
                    }
                }
            },
            model_observe: |om: &OracleBagMm<u64, u64>| om.clone(),
        );
    }

    // Mutable operations: try_add, try_insert, remove partial/exact/excess, remove_all, remove_key, clear.
    let mut m = MutableOrderedBagMultimap::<String, String>::new();
    assert!(m.is_empty());
    assert_eq!(m.try_add("a".into(), "x".into(), 0).unwrap(), 0);
    assert!(m.is_empty());
    assert_eq!(m.try_add("a".into(), "x".into(), 3).unwrap(), 3);
    assert_eq!(m.try_add("a".into(), "x".into(), 0).unwrap(), 3);
    assert_eq!(m.try_insert("a".into(), "x".into()).unwrap(), 4);
    assert_eq!(m.try_add("a".into(), "y".into(), 2).unwrap(), 2);
    assert_eq!(m.try_add("b".into(), "z".into(), 5).unwrap(), 5);
    assert_eq!(m.distinct_keys_len(), 2);
    assert_eq!(m.distinct_pairs_len(), 3);
    assert_eq!(m.total_occurrences_wide(), 11);
    assert_eq!(m.try_total_occurrences(), Ok(11));
    assert!(m.contains_key("a"));
    assert!(m.contains_entry("a", "x"));
    assert!(!m.contains_entry("a", "missing"));
    assert_eq!(m.fiber("missing").len(), 0);
    assert_eq!(m.fiber("missing").next(), None);
    assert_eq!(m.fiber("missing").next_back(), None);
    assert_eq!(m.fiber("missing").size_hint(), (0, Some(0)));
    assert_eq!(m.fiber("a").len(), 2);
    assert_eq!(
        m.fiber("a")
            .rev()
            .map(|(v, c)| (v.as_str(), c))
            .collect::<Vec<_>>(),
        vec![("y", 2), ("x", 4)]
    );
    assert!(!format!("{:?}", m.fiber("a")).is_empty());
    assert!(!format!("{:?}", m.iter()).is_empty());
    assert!(!format!("{m:?}").is_empty());
    assert_eq!(m.iter().rev().count(), 2);
    assert_eq!((&m).into_iter().count(), 2);

    // Partial remove, zero remove, absent remove, full remove deleting pair then key.
    assert_eq!(m.remove("a", "x", 0), 0);
    assert_eq!(m.remove("absent", "x", 1), 0);
    assert_eq!(m.remove("a", "absent", 1), 0);
    assert_eq!(m.remove("a", "x", 2), 2);
    assert_eq!(m.count("a", "x"), 2);
    assert_eq!(m.remove("a", "x", 99), 2);
    assert!(!m.contains_entry("a", "x"));
    assert_eq!(m.remove_all("absent", "y"), 0);
    assert_eq!(m.remove_all("a", "absent"), 0);
    assert_eq!(m.remove_all("a", "y"), 2);
    assert!(!m.contains_key("a")); // [MM-SUPPORT]: empty fiber removes key
    assert_eq!(m.remove_key("absent"), None);
    assert_eq!(m.remove_key("b"), Some(vec![("z".into(), 5)]));
    assert!(m.is_empty());
    assert_eq!(m.distinct_pairs_len(), 0);
    assert_eq!(m.total_occurrences_wide(), 0);

    // FromIterator, Extend, clear, Default, Value equality/hash, and wide u128 total > u64::MAX.
    m.extend([("k".to_string(), "v".to_string()), ("k".into(), "v".into())]);
    assert_eq!(m.count("k", "v"), 2);
    m.clear();
    assert!(m.is_empty());

    let from_iter_f: FrozenOrderedBagMultimap<i32, i32> =
        [(1, 10), (2, 20), (1, 10)].into_iter().collect();
    let eq_f = FrozenOrderedBagMultimap::try_from_counts(vec![(2, 20, 1), (1, 10, 2)]).unwrap();
    let diff_f = FrozenOrderedBagMultimap::try_from_counts(vec![(1, 10, 3)]).unwrap();
    assert_frost_value!(
        scope: ContractScope::new("frozen_ordered_bag_multimap_value", "alloc"),
        a: &from_iter_f,
        equal: &eq_f,
        different: &diff_f,
        flags: [eq, hash],
    );
    assert!(!format!("{from_iter_f:?}").is_empty());
    assert!(!format!("{:?}", from_iter_f.iter()).is_empty());
    assert!(!format!("{:?}", from_iter_f.fiber(&1)).is_empty());
    assert_eq!(from_iter_f.iter().rev().count(), 2);
    assert_eq!((&from_iter_f).into_iter().count(), 2);
    assert_eq!(
        from_iter_f.iter().clone().count(),
        from_iter_f.distinct_keys_len()
    );
    assert_eq!(
        MutableOrderedBagMultimap::<i32, i32>::default(),
        MutableOrderedBagMultimap::new()
    );
    assert!(FrozenOrderedBagMultimap::<i32, i32>::default().is_empty());

    // Global total > u64::MAX: total_occurrences_wide succeeds, try_total_occurrences returns Err.
    let wide = FrozenOrderedBagMultimap::try_from_counts(vec![(1_u8, 1_u8, u64::MAX), (2, 1, 5)])
        .expect("per-pair counts fit u64");
    assert_eq!(wide.total_occurrences_wide(), u128::from(u64::MAX) + 5);
    assert_eq!(wide.try_total_occurrences(), Err(BagCountOverflow));
    let wide_mut = wide.thaw();
    assert_eq!(wide_mut.total_occurrences_wide(), u128::from(u64::MAX) + 5);
    assert_eq!(wide_mut.try_total_occurrences(), Err(BagCountOverflow));
}

#[test]
fn ordered_bag_multimap_representatives_ownership_and_rejection_contracts() {
    // 0-drop rejection recovery on FrozenOrderedBagMultimap::try_from_counts overflow.
    assert_frost_rejected!(
        scope: ContractScope::new("frozen_ordered_bag_multimap", "alloc"),
        step: "try_from_counts_overflow",
        fresh: |tracker| {
            let input = vec![
                (tracker.track(1_i32), tracker.track(10_i32), u64::MAX),
                (tracker.track(2), tracker.track(20), 0),
                (tracker.track(1), tracker.track(10), 1),
            ];
            (input, vec![(1, 10, u64::MAX), (2, 20, 0), (1, 10, 1)])
        },
        try_build: FrozenOrderedBagMultimap::try_from_counts,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err| assert_eq!(*err, BagCountOverflow),
        identities: |v| v.iter().map(|(k, val, c)| (*k.value(), *val.value(), *c)).collect(),
        retry: |mut recovered, _tracker| {
            recovered[2].2 = 0;
            let built = FrozenOrderedBagMultimap::try_from_counts(recovered)?;
            assert_eq!(built.distinct_keys_len(), 1);
            assert_eq!(built.distinct_pairs_len(), 1);
            Ok::<_, frost_stored::Rejected<_, BagCountOverflow>>(built)
        },
    );

    // Non-Clone 0-drop rejection on MutableOrderedBagMultimap::try_add and freeze/thaw drop count.
    let tracker = DropTracker::default();
    {
        let mut m = MutableOrderedBagMultimap::new();
        assert_eq!(
            m.try_add(tracker.track(1_i32), tracker.track(10_i32), u64::MAX)
                .unwrap(),
            u64::MAX
        );
        let drops_before = tracker.dropped();
        let err = m
            .try_insert(tracker.track(1), tracker.track(10))
            .expect_err("u64::MAX + 1 must reject");
        assert_eq!(err.error, BagCountOverflow);
        assert_eq!(tracker.dropped(), drops_before);
        let (rk, rv) = err.into_input();
        assert_eq!((*rk.value(), *rv.value()), (1, 10));
        drop((rk, rv));
        assert_eq!(tracker.live(), 2);

        let frozen = m.freeze();
        assert_eq!(tracker.live(), 2);
        let thawed = frozen.thaw();
        assert_eq!(tracker.live(), 2);
        drop(thawed);
    }
    assert_eq!(tracker.live(), 0);
    assert_eq!(tracker.dropped(), 4);

    // Representative retention on construction (including count==0 on first entry of key).
    let built = FrozenOrderedBagMultimap::try_from_counts(vec![
        (
            TaggedKey::new(1, "K1-first"),
            TaggedKey::new(10, "V10-zero"),
            0,
        ),
        (
            TaggedKey::new(1, "K1-second"),
            TaggedKey::new(20, "V20-first"),
            2,
        ),
        (
            TaggedKey::new(1, "K1-third"),
            TaggedKey::new(20, "V20-second"),
            3,
        ),
        (
            TaggedKey::new(2, "K2-zero"),
            TaggedKey::new(30, "V30-zero"),
            0,
        ),
    ])
    .unwrap();
    assert_eq!(built.distinct_keys_len(), 1);
    assert_eq!(*built.keys()[0].tag(), "K1-first");
    let fiber: Vec<(&str, u64)> = built
        .fiber(&TaggedKey::new(1, "probe"))
        .map(|(v, c)| (*v.tag(), c))
        .collect();
    assert_eq!(fiber, vec![("V20-first", 5)]);

    // First input-order key representative must win even when its value sorts later.
    let reversed_val_order = FrozenOrderedBagMultimap::try_from_counts(vec![
        (TaggedKey::new(1, "K-first"), 5_i32, 1),
        (TaggedKey::new(1, "K-second"), 3_i32, 1),
    ])
    .unwrap();
    assert_eq!(reversed_val_order.distinct_keys_len(), 1);
    assert_eq!(*reversed_val_order.keys()[0].tag(), "K-first");
    assert_eq!(
        reversed_val_order
            .fiber(&TaggedKey::new(1, "probe"))
            .map(|(&v, c)| (v, c))
            .collect::<Vec<_>>(),
        vec![(3, 1), (5, 1)]
    );

    // [SET-REP] / multimaps.md §5: binary ops keep left key & left value representatives.
    type PairTagged = (
        Vec<(i32, &'static str, i32, &'static str, u64)>,
        Vec<(i32, &'static str, i32, &'static str, u64)>,
    );
    let rep_cases: Vec<(&str, PairTagged)> = vec![(
        "overlap_left_wins",
        (
            vec![(1, "KL1", 10, "VL10", 2), (2, "KL2", 20, "VL20", 1)],
            vec![
                (1, "KR1", 10, "VR10", 5),
                (1, "KR1", 30, "VR30", 4),
                (3, "KR3", 40, "VR40", 6),
            ],
        ),
    )];
    assert_frost_rep!(
        scope: ContractScope::new("ordered_bag_multimap_rep", "alloc"),
        step: "try_sum_left_key_and_val_rep",
        cases: &rep_cases,
        unique_classes: true,
        build: |(l, r)| {
            let lm = FrozenOrderedBagMultimap::try_from_counts(
                l.iter()
                    .map(|&(k, kt, v, vt, c)| (TaggedKey::new(k, kt), TaggedKey::new(v, vt), c))
                    .collect(),
            )
            .unwrap();
            let rm = FrozenOrderedBagMultimap::try_from_counts(
                r.iter()
                    .map(|&(k, kt, v, vt, c)| (TaggedKey::new(k, kt), TaggedKey::new(v, vt), c))
                    .collect(),
            )
            .unwrap();
            lm.try_sum(&rm).unwrap()
        },
        project_tags: |m| m.keys().iter().map(|k| (*k.key(), *k.tag())).collect(),
        expected_tags: |_| vec![(1, "KL1"), (2, "KL2"), (3, "KR3")],
        probe: |m, class| {
            m.keys()
                .iter()
                .find(|k| *k.key() == *class)
                .map(|k| *k.tag())
        },
    );

    // Value rep on overlap and try_compose first-reached W rep.
    let lm = FrozenOrderedBagMultimap::try_from_counts(vec![
        (TaggedKey::new(1, "KL1"), TaggedKey::new(10, "VL10"), 2),
        (TaggedKey::new(1, "KL1"), TaggedKey::new(20, "VL20"), 3),
    ])
    .unwrap();
    let rm = FrozenOrderedBagMultimap::try_from_counts(vec![
        (
            TaggedKey::new(10, "MR10"),
            TaggedKey::new(100, "W-via-10"),
            4,
        ),
        (
            TaggedKey::new(20, "MR20"),
            TaggedKey::new(100, "W-via-20"),
            5,
        ),
    ])
    .unwrap();
    let comp = lm.try_compose(&rm).unwrap();
    assert_eq!(*comp.keys()[0].tag(), "KL1");
    let comp_f: Vec<(&str, u64)> = comp
        .fiber(&TaggedKey::new(1, "q"))
        .map(|(w, c)| (*w.tag(), c))
        .collect();
    assert_eq!(comp_f, vec![("W-via-10", 23)]);
}

#[test]
fn ordered_bag_multimap_algebra_and_composition_oracle_contracts() {
    let mut rng = Rng::new(0xBA6_0001);
    for case in 0..48_u64 {
        let mut left_in = Vec::new();
        let mut right_in = Vec::new();
        let mut third_in = Vec::new();
        let len_l = (case % 9) as usize;
        let len_r = ((case * 3) % 9) as usize;
        for _ in 0..len_l {
            left_in.push((rng.below(5) as u8, rng.below(5) as u8, rng.below(6)));
        }
        for _ in 0..len_r {
            right_in.push((rng.below(5) as u8, rng.below(5) as u8, rng.below(6)));
            third_in.push((rng.below(5) as u8, rng.below(5) as u8, rng.below(4)));
        }

        let o_l = oracle_from_counts(&left_in);
        let o_r = oracle_from_counts(&right_in);
        let f_l = FrozenOrderedBagMultimap::try_from_counts(left_in).unwrap();
        let f_r = FrozenOrderedBagMultimap::try_from_counts(right_in).unwrap();
        let f_t = FrozenOrderedBagMultimap::try_from_counts(third_in).unwrap();

        let sum = f_l.try_sum(&f_r).unwrap();
        let max_u = f_l.max_union(&f_r);
        let inter = f_l.intersection(&f_r);
        let diff = f_l.difference(&f_r);
        let abs_diff = f_l.absolute_difference(&f_r);

        assert_eq!(
            project_ordered_frozen(&sum),
            oracle_combine(&o_l, &o_r, |a, b| a + b)
        );
        assert_eq!(
            project_ordered_frozen(&max_u),
            oracle_combine(&o_l, &o_r, u64::max)
        );
        assert_eq!(
            project_ordered_frozen(&inter),
            oracle_combine(&o_l, &o_r, u64::min)
        );
        assert_eq!(
            project_ordered_frozen(&diff),
            oracle_combine(&o_l, &o_r, u64::saturating_sub)
        );
        assert_eq!(
            project_ordered_frozen(&abs_diff),
            oracle_combine(&o_l, &o_r, u64::abs_diff)
        );

        // Algebraic identities.
        assert_eq!(sum, f_r.try_sum(&f_l).unwrap());
        assert_eq!(max_u, f_r.max_union(&f_l));
        assert_eq!(inter, f_r.intersection(&f_l));
        assert_eq!(abs_diff, f_r.absolute_difference(&f_l));
        assert_eq!(sum, max_u.try_sum(&inter).unwrap());
        assert!(f_l.difference(&f_l).is_empty());
        assert_eq!(f_l.difference(&FrozenOrderedBagMultimap::default()), f_l);

        // [BAGREL-COMP]: oracle equivalence, associativity, distributivity, and support parity.
        let comp_lr = f_l.try_compose(&f_r).unwrap();
        assert_eq!(project_ordered_frozen(&comp_lr), oracle_compose(&o_l, &o_r));
        let assoc_l = f_l.try_compose(&f_r).unwrap().try_compose(&f_t).unwrap();
        let assoc_r = f_l.try_compose(&f_r.try_compose(&f_t).unwrap()).unwrap();
        assert_eq!(assoc_l, assoc_r);

        let dist_l = f_l.try_sum(&f_r).unwrap().try_compose(&f_t).unwrap();
        let dist_r = f_l
            .try_compose(&f_t)
            .unwrap()
            .try_sum(&f_r.try_compose(&f_t).unwrap())
            .unwrap();
        assert_eq!(dist_l, dist_r);

        // Support law + MultimapSliceRef interop with FrozenOrderedSetMultimap::compose.
        assert_eq!(comp_lr.support(), f_l.support().compose(&f_r.support()));
        assert_eq!(comp_lr.support(), f_l.support().compose(&f_r));
    }

    // Overflow checks for try_sum and try_compose (mul overflow + add overflow).
    let big_a = FrozenOrderedBagMultimap::try_from_counts(vec![(1_u8, 2_u8, u64::MAX)]).unwrap();
    let one_a = FrozenOrderedBagMultimap::try_from_counts(vec![(1_u8, 2_u8, 1)]).unwrap();
    assert_eq!(big_a.try_sum(&one_a), Err(BagCountOverflow));
    assert_eq!(big_a.max_union(&one_a).count(&1, &2), u64::MAX);
    assert_eq!(big_a.intersection(&one_a).count(&1, &2), 1);
    assert_eq!(big_a.difference(&one_a).count(&1, &2), u64::MAX - 1);

    let mul_r = FrozenOrderedBagMultimap::try_from_counts(vec![(1_u8, 2_u8, u64::MAX)]).unwrap();
    let mul_s = FrozenOrderedBagMultimap::try_from_counts(vec![(2_u8, 3_u8, 2)]).unwrap();
    assert_eq!(mul_r.try_compose(&mul_s), Err(BagCountOverflow));

    let add_r =
        FrozenOrderedBagMultimap::try_from_counts(vec![(1_u8, 2_u8, u64::MAX), (1, 3, 1)]).unwrap();
    let add_s =
        FrozenOrderedBagMultimap::try_from_counts(vec![(2_u8, 9_u8, 1), (3, 9, 1)]).unwrap();
    assert_eq!(add_r.try_compose(&add_s), Err(BagCountOverflow));
}

#[test]
fn closure_admitted_forms_and_oracle_contracts() {
    // 1. Boolean transitive_closure on FrozenOrderedSetMultimap.
    let empty_set: FrozenOrderedSetMultimap<u8, u8> = FrozenOrderedSetMultimap::default();
    assert!(empty_set.transitive_closure().is_empty());

    let cyc_set: FrozenOrderedSetMultimap<u8, u8> =
        [(0, 1), (1, 2), (2, 0), (3, 4)].into_iter().collect();
    let tc = cyc_set.transitive_closure();
    assert_eq!(tc.transitive_closure(), tc); // idempotence
    for k in 0..=2_u8 {
        assert_eq!(tc.get_values(&k), &[0, 1, 2]);
    }
    assert_eq!(tc.get_values(&3), &[4]);
    assert!(!tc.contains_key(&4));

    // 2. try_closure_acyclic: DAGs, deep non-recursive chain, cycles, and overflow.
    let empty_bag: FrozenOrderedBagMultimap<u16, u16> = FrozenOrderedBagMultimap::default();
    assert_eq!(empty_bag.try_closure_acyclic(), Ok(empty_bag.clone()));
    assert_eq!(empty_bag.try_closure_checked(0), Ok(empty_bag.clone()));
    assert_eq!(empty_bag.closure_capped(5), empty_bag);

    // Weighted diamond: a --2--> b --3--> d, a --4--> c --5--> d, a --1--> d
    // R^+(a, d) = 1 + 2*3 + 4*5 = 27.
    let diamond = FrozenOrderedBagMultimap::try_from_counts(vec![
        (0_u8, 1_u8, 2),
        (1, 3, 3),
        (0, 2, 4),
        (2, 3, 5),
        (0, 3, 1),
    ])
    .unwrap();
    let dag_cl = diamond.try_closure_acyclic().expect("acyclic diamond");
    assert_eq!(dag_cl.count(&0, &1), 2);
    assert_eq!(dag_cl.count(&0, &2), 4);
    assert_eq!(dag_cl.count(&0, &3), 27);
    assert_eq!(dag_cl.count(&1, &3), 3);
    assert_eq!(dag_cl.count(&2, &3), 5);
    assert_eq!(diamond.try_closure_checked(2), Ok(dag_cl.clone()));
    assert_eq!(diamond.try_closure_checked(1), Err(ClosureStop::RoundLimit));
    assert_eq!(diamond.try_closure_checked(0), Err(ClosureStop::RoundLimit));
    assert_eq!(diamond.closure_capped(100), dag_cl);
    assert_eq!(diamond.closure_capped(10).count(&0, &3), 10);
    assert_eq!(diamond.closure_capped(10).count(&0, &2), 4);
    assert!(diamond.closure_capped(0).is_empty());
    assert_eq!(
        diamond.closure_capped(1).support(),
        diamond.support().transitive_closure()
    );

    // Deep chain (128 edges) verifies iterative topological DP without recursion.
    let deep_edges: Vec<(u16, u16, u64)> = (0..128_u16).map(|i| (i, i + 1, 1)).collect();
    let deep = FrozenOrderedBagMultimap::try_from_counts(deep_edges).unwrap();
    let deep_cl = deep.try_closure_acyclic().expect("deep chain is acyclic");
    assert_eq!(deep_cl.count(&0, &128), 1);
    assert_eq!(deep_cl.distinct_pairs_len(), 128 * 129 / 2);

    // Cycle witness detection (self-loop and stem -> 3-cycle).
    let self_loop = FrozenOrderedBagMultimap::try_from_counts(vec![(7_u8, 7_u8, 1)]).unwrap();
    let err_self = self_loop
        .try_closure_acyclic()
        .expect_err("self-loop must fail");
    assert_eq!(err_self, ClosureError::Cycle { witness: 7 });
    assert!(err_self.to_string().contains("cycle"));
    let _: &dyn core::error::Error = &err_self;

    let stem_cycle = FrozenOrderedBagMultimap::try_from_counts(vec![
        (0_u8, 1_u8, 1),
        (1, 2, 1),
        (2, 3, 1),
        (3, 1, 1),
        (2, 4, 2),
    ])
    .unwrap();
    match stem_cycle.try_closure_acyclic() {
        Err(ClosureError::Cycle { witness }) => {
            assert!([1, 2, 3].contains(&witness));
        }
        other => panic!("expected cycle witness in {{1,2,3}}, got {other:?}"),
    }

    // Overflow in try_closure_acyclic (both mul and add) and try_closure_checked.
    let ov_dag_mul =
        FrozenOrderedBagMultimap::try_from_counts(vec![(0_u8, 1_u8, u64::MAX), (1, 2, 2)]).unwrap();
    let err_ov = ov_dag_mul.try_closure_acyclic().expect_err("mul overflow");
    assert_eq!(err_ov, ClosureError::Overflow);
    assert!(err_ov.to_string().contains("overflow"));
    assert_eq!(
        ov_dag_mul.try_closure_checked(3),
        Err(ClosureStop::Overflow)
    );

    let ov_dag_add = FrozenOrderedBagMultimap::try_from_counts(vec![
        (0_u8, 1_u8, u64::MAX),
        (1, 2, 1),
        (0, 2, 1),
    ])
    .unwrap();
    assert_eq!(
        ov_dag_add.try_closure_acyclic(),
        Err(ClosureError::Overflow)
    );
    assert_eq!(
        ov_dag_add.try_closure_checked(3),
        Err(ClosureStop::Overflow)
    );

    // CX-CLOSURE-N-DIVERGES: unit-weight cycle hits RoundLimit; weight-2 cycle hits Overflow.
    let stop_lim = self_loop
        .try_closure_checked(10)
        .expect_err("unit cycle hits round limit");
    assert_eq!(stop_lim, ClosureStop::RoundLimit);
    assert!(stop_lim.to_string().contains("max_rounds"));
    let _: &dyn core::error::Error = &stop_lim;

    let fast_cycle = FrozenOrderedBagMultimap::try_from_counts(vec![(1_u8, 1_u8, 2)]).unwrap();
    let stop_ov = fast_cycle
        .try_closure_checked(100)
        .expect_err("weight-2 cycle overflows");
    assert_eq!(stop_ov, ClosureStop::Overflow);
    assert!(stop_ov.to_string().contains("overflow"));

    // Kleene closure_capped with cap == u64::MAX on cyclic graph terminates immediately!
    let capped_max = stem_cycle.closure_capped(u64::MAX);
    for u in [0_u8, 1, 2, 3] {
        for v in [1_u8, 2, 3, 4] {
            assert_eq!(capped_max.count(&u, &v), u64::MAX);
        }
    }
    assert_eq!(capped_max.count(&0, &0), 0);

    // Differential check on 32 random small graphs (both DAGs and cyclic):
    // closure_capped(cap) matches 25-round capped fixed point & cap==1 matches Boolean TC.
    let mut rng = Rng::new(0xC105_0002);
    for _ in 0..32 {
        let mut edges = Vec::new();
        let e_count = (rng.below(10) + 1) as usize;
        for _ in 0..e_count {
            edges.push((rng.below(5) as u8, rng.below(5) as u8, rng.below(3) + 1));
        }
        let g = FrozenOrderedBagMultimap::try_from_counts(edges).unwrap();

        // cap == 1 matches Boolean transitive closure exactly.
        let c1 = g.closure_capped(1);
        let tc_bool = g.support().transitive_closure();
        assert_eq!(c1.support(), tc_bool);
        for (_, fib) in &c1 {
            for (_, cnt) in fib {
                assert_eq!(cnt, 1);
            }
        }

        // cap == 5 matches iterative capped fixed-point expansion X_{t+1} = cap(R + X_t * R).
        let cap = 5_u64;
        let kleene = g.closure_capped(cap);
        let base = oracle_from_counts(
            &g.iter()
                .flat_map(|(&k, f)| f.map(move |(&v, c)| (k, v, c.min(cap))))
                .collect::<Vec<_>>(),
        );
        let mut iter_oracle = base.clone();
        for _ in 0..25 {
            let mut next = base.clone();
            for (u, row) in &iter_oracle {
                for (m, &c_um) in row {
                    if let Some(m_row) = base.get(m) {
                        for (w, &c_mw) in m_row {
                            let prod = c_um.saturating_mul(c_mw).min(cap);
                            let slot = next.entry(*u).or_default().entry(*w).or_insert(0);
                            *slot = slot.saturating_add(prod).min(cap);
                        }
                    }
                }
            }
            if next == iter_oracle {
                break;
            }
            iter_oracle = next;
        }
        assert_eq!(project_ordered_frozen(&kleene), iter_oracle);

        // When acyclic, try_closure_acyclic matches try_closure_checked(10) and closure_capped(u64::MAX).
        if let Ok(acyclic) = g.try_closure_acyclic() {
            assert_eq!(g.try_closure_checked(10), Ok(acyclic.clone()));
            assert_eq!(g.closure_capped(u64::MAX), acyclic);
        }
    }
}

// ============================================================================
// Hash BagMultiMap contracts (`#[cfg(feature = "std")]`)
// ============================================================================

#[cfg(feature = "std")]
mod hash_bag_multimap_contracts {
    use std::collections::BTreeMap;

    use frost_stored::family::{
        BagCountOverflow, FrozenHashBagMultimap, FrozenOrderedBagMultimap, MutableHashBagMultimap,
    };
    use frost_stored::read::{BatchMultimapSliceRef, MultimapSliceRef};
    use frost_stored::{Compact, FreezeWith};
    use frost_test_support::contracts::{
        BOUNDARY_SIZES, ConstantBuildHasher, ContractScope, DeterministicBuildHasher, TaggedKey,
    };
    use frost_test_support::trackers::{CountedKey, DropTracker, QueryCounters};
    use frost_test_support::workload::Rng;
    use frost_test_support::{
        assert_frost_batch, assert_frost_rejected, assert_frost_round_trip, assert_frost_value,
    };

    use super::{OracleBagMm, assert_snapshot_value, oracle_from_counts, project_ordered_frozen};

    fn project_hash_frozen<K: Ord + Clone, V: Ord + Clone, S>(
        m: &FrozenHashBagMultimap<K, V, S>,
    ) -> OracleBagMm<K, V> {
        let mut out = BTreeMap::new();
        for (k, fiber) in m {
            let mut f = BTreeMap::new();
            for (v, c) in fiber {
                assert!(c >= 1);
                f.insert(v.clone(), c);
            }
            assert!(!f.is_empty());
            out.insert(k.clone(), f);
        }
        assert_eq!(out.len(), m.distinct_keys_len());
        let pairs: usize = out.values().map(BTreeMap::len).sum();
        assert_eq!(pairs, m.distinct_pairs_len());
        let occ: u128 = out
            .values()
            .flat_map(|f| f.values().copied())
            .map(u128::from)
            .sum();
        assert_eq!(occ, m.total_occurrences_wide());
        out
    }

    fn project_hash_mutable<K: Ord + Clone, V: Ord + Clone, S>(
        m: &MutableHashBagMultimap<K, V, S>,
    ) -> OracleBagMm<K, V> {
        let mut out = BTreeMap::new();
        for (k, fiber) in m {
            let mut f = BTreeMap::new();
            for (v, c) in fiber {
                assert!(c >= 1);
                f.insert(v.clone(), c);
            }
            assert!(!f.is_empty());
            out.insert(k.clone(), f);
        }
        assert_eq!(out.len(), m.distinct_keys_len());
        let pairs: usize = out.values().map(BTreeMap::len).sum();
        assert_eq!(pairs, m.distinct_pairs_len());
        let occ: u128 = out
            .values()
            .flat_map(|f| f.values().copied())
            .map(u128::from)
            .sum();
        assert_eq!(occ, m.total_occurrences_wide());
        out
    }

    #[test]
    fn hash_bag_multimap_boundary_oracle_and_mutations_contracts() {
        assert_snapshot_value::<FrozenHashBagMultimap<u64, u64>>();

        for n in BOUNDARY_SIZES {
            let mut triples = Vec::new();
            for i in 0..n {
                triples.push(((i % 5) as u64, ((i * 3) % 7) as u64, ((i % 4) + 1) as u64));
            }
            triples.push((999, 1, 0));
            let oracle = oracle_from_counts(&triples);

            let frozen: FrozenHashBagMultimap<u64, u64, DeterministicBuildHasher> =
                FrozenHashBagMultimap::try_from_counts_with_hasher(
                    triples.clone(),
                    DeterministicBuildHasher::new(11),
                )
                .unwrap();
            assert_eq!(project_hash_frozen(&frozen), oracle);
            assert_eq!(frozen.is_empty(), oracle.is_empty());
            assert_eq!(*frozen.hasher(), DeterministicBuildHasher::new(11));
            assert_eq!(
                frozen.try_total_occurrences(),
                Ok(u64::try_from(frozen.total_occurrences_wide()).unwrap())
            );

            for k in 0_u64..7 {
                let expected = oracle.get(&k);
                assert_eq!(frozen.contains_key(&k), expected.is_some());
                let exp_vals: Vec<u64> = expected
                    .map(|m| m.keys().copied().collect())
                    .unwrap_or_default();
                assert_eq!(frozen.get_values(&k), &exp_vals[..]);
                assert_eq!(
                    <FrozenHashBagMultimap<_, _, _> as MultimapSliceRef<u64>>::get_values(
                        &frozen, &k
                    ),
                    &exp_vals[..]
                );
                for v in 0_u64..9 {
                    let exp_c = expected.and_then(|m| m.get(&v).copied()).unwrap_or(0);
                    assert_eq!(frozen.count(&k, &v), exp_c);
                    assert_eq!(frozen.contains_entry(&k, &v), exp_c != 0);
                }
            }

            let counters = QueryCounters::default();
            let counted_triples: Vec<(CountedKey<u64>, u64, u64)> = triples
                .iter()
                .map(|&(k, v, c)| (CountedKey::new(k, &counters), v, c))
                .collect();
            let f_counted = FrozenHashBagMultimap::try_from_counts_with_hasher(
                counted_triples,
                DeterministicBuildHasher::new(11),
            )
            .unwrap();
            let qs: Vec<CountedKey<u64>> = [0_u64, 2, 99, 4]
                .into_iter()
                .map(|q| CountedKey::new(q, &counters))
                .collect();
            let sentinel_a: &[u64] = &[777];
            let sentinel_b: &[u64] = &[888];
            let f_ref = &f_counted;
            assert_frost_batch!(
                scope: ContractScope::new("frozen_hash_bag_multimap", "std"),
                method: "get_values_batch",
                receiver: &f_ref,
                queries: &qs,
                scalar: |r: &&FrozenHashBagMultimap<
                    CountedKey<u64>,
                    u64,
                    DeterministicBuildHasher,
                >,
                         q: &CountedKey<u64>| r.get_values(q).to_vec(),
                batch: |r: &&FrozenHashBagMultimap<
                    CountedKey<u64>,
                    u64,
                    DeterministicBuildHasher,
                >,
                        qs: &[CountedKey<u64>],
                        out: &mut [&[u64]]| {
                    BatchMultimapSliceRef::get_values_batch(*r, qs, out);
                },
                trait_batch: |r: &&FrozenHashBagMultimap<
                    CountedKey<u64>,
                    u64,
                    DeterministicBuildHasher,
                >,
                              qs: &[CountedKey<u64>],
                              out: &mut [&[u64]]| {
                    <FrozenHashBagMultimap<
                        CountedKey<u64>,
                        u64,
                        DeterministicBuildHasher,
                    > as BatchMultimapSliceRef<CountedKey<u64>>>::get_values_batch(
                        *r, qs, out,
                    );
                },
                oracle: |_idx, q: &CountedKey<u64>| {
                    oracle
                        .get(q.value())
                        .map(|m| m.keys().copied().collect::<Vec<_>>())
                        .unwrap_or_default()
                },
                fresh_slots: |len, pass| vec![if pass == 0 { sentinel_a } else { sentinel_b }; len],
                snapshot_slot: |s: &&[u64]| (s.as_ptr() as usize, s.len()),
                project_out: |s: &&[u64]| s.to_vec(),
                query_count: || counters.total(),
            );

            // Round-trip via Compact FreezeWith and thaw (including empty & collision hasher).
            let triples_for_rt = triples.clone();
            assert_frost_round_trip!(
                scope: ContractScope::new("hash_bag_multimap", "std"),
                fresh: || MutableHashBagMultimap::try_from_counts_with_hasher(
                    triples_for_rt.clone(),
                    ConstantBuildHasher::new(42),
                )
                .unwrap(),
                freeze: |m: MutableHashBagMultimap<u64, u64, ConstantBuildHasher>| {
                    m.freeze_with(Compact)
                },
                thaw: FrozenHashBagMultimap::thaw,
                edit: |m: &mut MutableHashBagMultimap<u64, u64, ConstantBuildHasher>| {
                    m.try_add(77, 88, 3).unwrap();
                    m.remove(&0, &0, 1);
                },
                observe_mut: project_hash_mutable,
                observe_frozen: project_hash_frozen,
                model: oracle.clone(),
                model_edit: |om: &mut OracleBagMm<u64, u64>| {
                    *om.entry(77).or_default().entry(88).or_insert(0) += 3;
                    if let Some(f) = om.get_mut(&0) {
                        if let Some(c) = f.get_mut(&0) {
                            if *c <= 1 {
                                f.remove(&0);
                            } else {
                                *c -= 1;
                            }
                        }
                        if f.is_empty() {
                            om.remove(&0);
                        }
                    }
                },
                model_observe: |om: &OracleBagMm<u64, u64>| om.clone(),
            );
        }

        // Mutable operations, free-slot reuse, clear, Debug, iterators, default RandomState.
        let mut m = MutableHashBagMultimap::<String, String>::new();
        assert!(m.is_empty());
        assert_eq!(m.try_add("a".into(), "x".into(), 0).unwrap(), 0);
        assert_eq!(m.try_add("a".into(), "x".into(), 3).unwrap(), 3);
        assert_eq!(m.try_insert("a".into(), "x".into()).unwrap(), 4);
        assert_eq!(m.try_add("a".into(), "y".into(), 2).unwrap(), 2);
        assert_eq!(m.try_add("b".into(), "z".into(), 5).unwrap(), 5);
        assert_eq!(m.try_total_occurrences(), Ok(11));
        assert!(m.contains_key("a"));
        assert!(m.contains_entry("a", "y"));
        assert_eq!(m.fiber("missing").len(), 0);
        assert_eq!(m.fiber("a").len(), 2);
        assert!(!format!("{m:?}").is_empty());
        assert!(!format!("{:?}", m.iter()).is_empty());
        assert_eq!(m.iter().clone().len(), 2);
        assert_eq!((&m).into_iter().count(), 2);
        let _ = m.hasher();

        assert_eq!(m.remove("a", "x", 0), 0);
        assert_eq!(m.remove("missing", "x", 1), 0);
        assert_eq!(m.remove("a", "missing", 1), 0);
        assert_eq!(m.remove("a", "x", 2), 2);
        assert_eq!(m.remove("a", "x", 5), 2);
        assert_eq!(m.remove_all("missing", "y"), 0);
        assert_eq!(m.remove_all("a", "missing"), 0);
        assert_eq!(m.remove_all("a", "y"), 2);
        assert!(!m.contains_key("a"));
        assert_eq!(m.remove_key("missing"), None);
        assert_eq!(m.remove_key("b"), Some(vec![("z".into(), 5)]));
        assert!(m.is_empty());

        // Free-slot reuse after deletions + FromIterator/Extend/clear.
        assert_eq!(m.try_insert("c".into(), "w".into()).unwrap(), 1);
        m.extend([("c".to_string(), "w".to_string()), ("d".into(), "v".into())]);
        assert_eq!(m.count("c", "w"), 2);
        let m2: MutableHashBagMultimap<String, String> = [
            ("d".into(), "v".into()),
            ("c".into(), "w".into()),
            ("c".into(), "w".into()),
        ]
        .into_iter()
        .collect();
        assert_eq!(m, m2);
        let mut m3 = MutableHashBagMultimap::<String, String>::default();
        assert_ne!(m, m3);
        m3.try_insert("x".into(), "w".into()).unwrap();
        m3.try_insert("x".into(), "w".into()).unwrap();
        m3.try_insert("d".into(), "v".into()).unwrap();
        assert_ne!(m, m3); // same lengths/totals, different key
        let mut m4 = MutableHashBagMultimap::<String, String>::default();
        m4.try_insert("c".into(), "diff".into()).unwrap();
        m4.try_insert("c".into(), "diff".into()).unwrap();
        m4.try_insert("d".into(), "v".into()).unwrap();
        assert_ne!(m, m4); // same keys/totals, different fiber

        m.clear();
        assert!(m.is_empty());

        // Frozen value equality & iterators & Default.
        let fa: FrozenHashBagMultimap<i32, i32> = [(1, 10), (2, 20), (1, 10)].into_iter().collect();
        let feq: FrozenHashBagMultimap<i32, i32> =
            FrozenHashBagMultimap::try_from_counts(vec![(2, 20, 1), (1, 10, 2)]).unwrap();
        let fdiff: FrozenHashBagMultimap<i32, i32> =
            FrozenHashBagMultimap::try_from_counts(vec![(1, 10, 3)]).unwrap();
        assert_frost_value!(
            scope: ContractScope::new("frozen_hash_bag_multimap_value", "std"),
            a: &fa,
            equal: &feq,
            different: &fdiff,
            flags: [eq],
        );
        let fdiff_val: FrozenHashBagMultimap<i32, i32> =
            FrozenHashBagMultimap::try_from_counts(vec![(2, 20, 1), (1, 99, 2)]).unwrap();
        assert_ne!(fa, fdiff_val);
        assert!(!format!("{fa:?}").is_empty());
        assert!(!format!("{:?}", fa.iter()).is_empty());
        assert_eq!(fa.iter().clone().len(), 2);
        assert_eq!((&fa).into_iter().count(), 2);
        assert!(FrozenHashBagMultimap::<i32, i32>::default().is_empty());

        // Exercise out-of-order span thawing by cloning then thawing a multi-key map.
        let multi: FrozenHashBagMultimap<u32, u32> =
            FrozenHashBagMultimap::try_from_counts((0..24_u32).map(|i| (i, i * 10, 1)).collect())
                .unwrap();
        let back = multi.clone().thaw();
        assert_eq!(back.freeze(), multi);
    }

    #[test]
    fn hash_bag_multimap_representatives_and_rejection_contracts() {
        assert_frost_rejected!(
            scope: ContractScope::new("frozen_hash_bag_multimap", "std"),
            step: "try_from_counts_overflow",
            fresh: |tracker| {
                let input = vec![
                    (tracker.track(1_i32), tracker.track(10_i32), u64::MAX),
                    (tracker.track(2), tracker.track(20), 0),
                    (tracker.track(1), tracker.track(10), 1),
                ];
                (input, vec![(1, 10, u64::MAX), (2, 20, 0), (1, 10, 1)])
            },
            try_build: |input| {
                FrozenHashBagMultimap::<_, _, DeterministicBuildHasher>::try_from_counts(input)
            },
            split_error: |rej| {
                let (input, err) = rej.into_parts();
                (err, input)
            },
            expect_error: |err| assert_eq!(*err, BagCountOverflow),
            identities: |v| v.iter().map(|(k, val, c)| (*k.value(), *val.value(), *c)).collect(),
            retry: |mut recovered, _tracker| {
                recovered[2].2 = 0;
                let built =
                    FrozenHashBagMultimap::<_, _, DeterministicBuildHasher>::try_from_counts(
                        recovered,
                    )?;
                assert_eq!(built.distinct_keys_len(), 1);
                Ok::<_, frost_stored::Rejected<_, BagCountOverflow>>(built)
            },
        );

        // Mutable try_from_counts & try_add non-Clone 0-drop rejection.
        let tracker = DropTracker::default();
        {
            let mut m: MutableHashBagMultimap<_, _, DeterministicBuildHasher> =
                MutableHashBagMultimap::try_from_counts(vec![(
                    tracker.track(1_i32),
                    tracker.track(10_i32),
                    u64::MAX,
                )])
                .unwrap();
            let drops_before = tracker.dropped();
            let err = m
                .try_insert(tracker.track(1), tracker.track(10))
                .expect_err("overflow rejects");
            assert_eq!(err.error, BagCountOverflow);
            assert_eq!(tracker.dropped(), drops_before);
            drop(err.into_input());
            let frozen = m.freeze();
            let thawed = frozen.thaw();
            drop(thawed);
        }
        assert_eq!(tracker.live(), 0);
        assert_eq!(tracker.dropped(), 4);

        // TaggedKey first-rep and left-rep retention.
        let lm: FrozenHashBagMultimap<_, _, DeterministicBuildHasher> =
            FrozenHashBagMultimap::try_from_counts(vec![
                (TaggedKey::new(1, "KL1"), TaggedKey::new(10, "VL10"), 2),
                (
                    TaggedKey::new(1, "KL1-dup"),
                    TaggedKey::new(10, "VL10-dup"),
                    3,
                ),
            ])
            .unwrap();
        let rm: FrozenHashBagMultimap<_, _, DeterministicBuildHasher> =
            FrozenHashBagMultimap::try_from_counts(vec![
                (TaggedKey::new(1, "KR1"), TaggedKey::new(10, "VR10"), 4),
                (TaggedKey::new(2, "KR2"), TaggedKey::new(20, "VR20"), 1),
            ])
            .unwrap();
        let sum = lm.try_sum(&rm).unwrap();
        let k1_tag = *sum.iter().find(|(k, _)| *k.key() == 1).unwrap().0.tag();
        assert_eq!(k1_tag, "KL1");
        let v10_tag = *sum.fiber(&TaggedKey::new(1, "q")).next().unwrap().0.tag();
        assert_eq!(v10_tag, "VL10");
    }

    #[test]
    fn hash_bag_multimap_algebra_composition_and_ordered_parity_contracts() {
        let mut rng = Rng::new(0x4A54_0003);
        for case in 0..32_u64 {
            let mut left_in = Vec::new();
            let mut right_in = Vec::new();
            for _ in 0..((case % 8) as usize) {
                left_in.push((rng.below(5) as u8, rng.below(5) as u8, rng.below(6)));
            }
            for _ in 0..(((case * 5) % 8) as usize) {
                right_in.push((rng.below(5) as u8, rng.below(5) as u8, rng.below(6)));
            }

            let ord_l = FrozenOrderedBagMultimap::try_from_counts(left_in.clone()).unwrap();
            let ord_r = FrozenOrderedBagMultimap::try_from_counts(right_in.clone()).unwrap();
            let h_l: FrozenHashBagMultimap<u8, u8, DeterministicBuildHasher> =
                FrozenHashBagMultimap::try_from_counts_with_hasher(
                    left_in,
                    DeterministicBuildHasher::new(1),
                )
                .unwrap();
            let h_r: FrozenHashBagMultimap<u8, u8, DeterministicBuildHasher> =
                FrozenHashBagMultimap::try_from_counts_with_hasher(
                    right_in,
                    DeterministicBuildHasher::new(2),
                )
                .unwrap();

            assert_eq!(
                project_hash_frozen(&h_l.try_sum(&h_r).unwrap()),
                project_ordered_frozen(&ord_l.try_sum(&ord_r).unwrap())
            );
            assert_eq!(
                project_hash_frozen(&h_l.max_union(&h_r)),
                project_ordered_frozen(&ord_l.max_union(&ord_r))
            );
            assert_eq!(
                project_hash_frozen(&h_l.intersection(&h_r)),
                project_ordered_frozen(&ord_l.intersection(&ord_r))
            );
            assert_eq!(
                project_hash_frozen(&h_l.difference(&h_r)),
                project_ordered_frozen(&ord_l.difference(&ord_r))
            );
            assert_eq!(
                project_hash_frozen(&h_l.absolute_difference(&h_r)),
                project_ordered_frozen(&ord_l.absolute_difference(&ord_r))
            );
            let h_comp = h_l.try_compose(&h_r).unwrap();
            let o_comp = ord_l.try_compose(&ord_r).unwrap();
            assert_eq!(
                project_hash_frozen(&h_comp),
                project_ordered_frozen(&o_comp)
            );
            assert_eq!(h_comp.support(), h_l.support().compose(&h_r.support()));
            assert_eq!(h_comp.support(), h_l.support().compose(&h_r));
        }

        // Wide total > u64::MAX and try_compose overflow.
        let wide: FrozenHashBagMultimap<u8, u8> =
            FrozenHashBagMultimap::try_from_counts(vec![(1, 1, u64::MAX), (2, 1, 7)]).unwrap();
        assert_eq!(wide.total_occurrences_wide(), u128::from(u64::MAX) + 7);
        assert_eq!(wide.try_total_occurrences(), Err(BagCountOverflow));
        let wide_m = wide.thaw();
        assert_eq!(wide_m.try_total_occurrences(), Err(BagCountOverflow));

        let ov_r: FrozenHashBagMultimap<u8, u8> =
            FrozenHashBagMultimap::try_from_counts(vec![(1, 2, u64::MAX), (1, 3, 1)]).unwrap();
        let ov_s: FrozenHashBagMultimap<u8, u8> =
            FrozenHashBagMultimap::try_from_counts(vec![(2, 9, 1), (3, 9, 1)]).unwrap();
        assert_eq!(ov_r.try_compose(&ov_s), Err(BagCountOverflow));
        let ov_s2: FrozenHashBagMultimap<u8, u8> =
            FrozenHashBagMultimap::try_from_counts(vec![(2, 9, 2)]).unwrap();
        assert_eq!(ov_r.try_compose(&ov_s2), Err(BagCountOverflow));
    }
}
