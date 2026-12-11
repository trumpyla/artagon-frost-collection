//! Contract and regression tests for `FrozenIntervalMap::align_with`,
//! `FrozenIntervalMap::try_align_with`, crate-private `lift_with` via
//! `ProductSet::complement`, and `MapView` interop (`ADR-0027` / M2).
#![forbid(unsafe_code)]

use core::cell::Cell;
use std::collections::BTreeMap;

use frost_core::map_view::{Aligned, map_view};
use frost_interval::{
    BooleanRegion, FiniteSet, FrozenIntervalMap, FrozenIntervalSet, Interval, ProductSet, Region,
};
use frost_test_support::trackers::DropTracker;

#[derive(Debug)]
struct TaggedVal {
    class: u8,
    tag: u16,
}

impl PartialEq for TaggedVal {
    fn eq(&self, other: &Self) -> bool {
        self.class == other.class
    }
}

impl Eq for TaggedVal {}

#[test]
fn align_with_matches_point_oracle_and_never_calls_on_gaps() {
    // Disjoint and overlapping segments leaving gaps below, between, and above.
    let left: FrozenIntervalMap<u8, u16> =
        FrozenIntervalMap::from_entries([(2..=4, 10), (10..=15, 20), (25..=28, 30)]);
    let right: FrozenIntervalMap<u8, i16> =
        FrozenIntervalMap::from_entries([(4..=6, -5), (12..=14, 100), (20..=22, 7)]);

    let calls = Cell::new(0_usize);
    let aligned = left.align_with(&right, |slot| {
        calls.set(calls.get() + 1);
        match slot {
            Aligned::Left(&l) => Some(i32::from(l)),
            Aligned::Right(&r) => Some(i32::from(r) * 10),
            Aligned::Both(&l, &r) => {
                let sum = i32::from(l) + i32::from(r);
                (sum != 5).then_some(sum) // partial delete on (4..=4): 10 + (-5) == 5
            }
        }
    });

    // Mapped refinement segments (ascending):
    // [2..=3] Left(10), [4..=4] Both(10,-5)->None, [5..=6] Right(-5),
    // [10..=11] Left(20), [12..=14] Both(20,100), [15..=15] Left(20),
    // [20..=22] Right(7), [25..=28] Left(30) => exactly 8 mapped segments, 0 gap calls!
    assert_eq!(calls.get(), 8);

    // Exhaustive point-table oracle over 0..=255.
    for pt in 0_u8..=u8::MAX {
        let expected = match (left.get(&pt), right.get(&pt)) {
            (Some(&l), None) => Some(i32::from(l)),
            (None, Some(&r)) => Some(i32::from(r) * 10),
            (Some(&l), Some(&r)) => {
                let sum = i32::from(l) + i32::from(r);
                (sum != 5).then_some(sum)
            }
            (None, None) => None,
        };
        assert_eq!(aligned.get(&pt).copied(), expected, "mismatch at {pt}");
    }

    // Two empty maps never invoke the callback.
    let empty_l: FrozenIntervalMap<u8, u16> = FrozenIntervalMap::empty();
    let empty_r: FrozenIntervalMap<u8, i16> = FrozenIntervalMap::empty();
    let empty_calls = Cell::new(0_usize);
    let empty_out: FrozenIntervalMap<u8, i32> = empty_l.align_with(&empty_r, |_| {
        empty_calls.set(empty_calls.get() + 1);
        Some(1)
    });
    assert!(empty_out.is_empty());
    assert_eq!(empty_calls.get(), 0);
}

#[test]
fn align_with_supports_non_clone_inputs_coalesces_left_rep_and_option_payloads() {
    let tracker = DropTracker::default();
    let left = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed(1_u8, 3), tracker.track(10_u8)),
        (Interval::closed(4_u8, 6), tracker.track(20_u8)),
    ])
    .expect("disjoint left");
    let right = FrozenIntervalMap::try_from_disjoint(vec![(
        Interval::closed(4_u8, 6),
        tracker.track(5_u8),
    )])
    .expect("disjoint right");
    assert_eq!(tracker.live(), 3);

    // Adjacent equal output classes coalesce keeping the left representative tag (`[IMAP-COALESCE]`).
    let tag_seq = Cell::new(1_u16);
    let coalesced = left.align_with(&right, |slot| {
        let tag = tag_seq.get();
        tag_seq.set(tag + 1);
        match slot {
            Aligned::Left(l) => Some(TaggedVal {
                class: *l.value() / 10,
                tag,
            }),
            Aligned::Both(l, r) => Some(TaggedVal {
                class: (*l.value() - *r.value()) / 15, // (20 - 5) / 15 == 1 == left class!
                tag,
            }),
            Aligned::Right(_) => None,
        }
    });
    let entries: Vec<_> = coalesced.entries().collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, Interval::closed(1_u8, 6));
    assert_eq!(entries[0].1.class, 1);
    assert_eq!(entries[0].1.tag, 1); // left representative kept

    // Present `Some(None)` is distinct from absent `None`.
    let opt_map: FrozenIntervalMap<u8, Option<u8>> = left.align_with(&right, |slot| match slot {
        Aligned::Left(_) => Some(None),
        Aligned::Both(_, _) => None,
        Aligned::Right(_) => Some(Some(9)),
    });
    assert_eq!(opt_map.get(&2), Some(&None));
    assert_eq!(opt_map.get(&5), None);

    drop(left);
    drop(right);
    tracker.assert_all_dropped(3);
}

#[test]
fn try_align_with_short_circuits_and_skips_gaps() {
    // Include initial segment below first cut via `0..=3` (which touches `u8::MIN`) so both initial and loop arms run.
    let left: FrozenIntervalMap<u8, u8> =
        FrozenIntervalMap::from_entries([(0..=3, 1), (10..=12, 2)]);
    let right: FrozenIntervalMap<u8, u8> =
        FrozenIntervalMap::from_entries([(5..=7, 3), (11..=15, 4)]);

    // Success path matches `align_with`.
    let ok = left
        .try_align_with(&right, |slot| -> Result<Option<u16>, u8> {
            Ok(match slot {
                Aligned::Left(&l) => Some(u16::from(l)),
                Aligned::Right(&r) => Some(u16::from(r) * 10),
                Aligned::Both(&l, &r) => Some(u16::from(l) + u16::from(r) * 10),
            })
        })
        .expect("fallible alignment succeeds");
    let expected = left.align_with(&right, |slot| match slot {
        Aligned::Left(&l) => Some(u16::from(l)),
        Aligned::Right(&r) => Some(u16::from(r) * 10),
        Aligned::Both(&l, &r) => Some(u16::from(l) + u16::from(r) * 10),
    });
    assert_eq!(ok, expected);

    // Error on initial segment stops immediately after 1 call.
    let init_calls = Cell::new(0_usize);
    let err_init = left.try_align_with(&right, |_| -> Result<Option<u8>, &'static str> {
        init_calls.set(init_calls.get() + 1);
        Err("init")
    });
    assert_eq!(err_init, Err("init"));
    assert_eq!(init_calls.get(), 1);

    // Error on middle segment stops immediately and skips gaps.
    let mid_calls = Cell::new(0_usize);
    let err_mid = left.try_align_with(&right, |slot| -> Result<Option<u8>, &'static str> {
        mid_calls.set(mid_calls.get() + 1);
        match slot {
            Aligned::Both(_, _) => Err("both"),
            Aligned::Left(&v) | Aligned::Right(&v) => Ok(Some(v)),
        }
    });
    assert_eq!(err_mid, Err("both"));
    // Calls: [0..=3] Left, [5..=7] Right, [10..=10] Left, [11..=12] Both -> Err (4 calls).
    assert_eq!(mid_calls.get(), 4);

    // Leading gap + empty maps never invoke callback.
    let gapped_l: FrozenIntervalMap<u8, u8> = FrozenIntervalMap::from_entries([(10..=12, 1)]);
    let gapped_r: FrozenIntervalMap<u8, u8> = FrozenIntervalMap::from_entries([(20..=22, 2)]);
    let gapped_calls = Cell::new(0_usize);
    let gapped_ok = gapped_l
        .try_align_with(&gapped_r, |slot| -> Result<Option<u8>, ()> {
            gapped_calls.set(gapped_calls.get() + 1);
            Ok(slot.left().or(slot.right()).copied())
        })
        .expect("gapped succeeds");
    assert_eq!(gapped_calls.get(), 2);
    assert_eq!(gapped_ok.get(&0), None);
    assert_eq!(gapped_ok.get(&11), Some(&1));
    assert_eq!(gapped_ok.get(&15), None);
    assert_eq!(gapped_ok.get(&21), Some(&2));
}

#[test]
fn product_set_complement_preserves_gap_synthesis_via_lift_with() {
    // Regression for O4-H1 / ADR-0027: `ProductSet::complement` must map
    // unmapped `(None, None)` x-domain gaps to `R::all()`.
    let f_true: FiniteSet<bool> = [true].into_iter().collect();
    let f_false: FiniteSet<bool> = [false].into_iter().collect();
    let f_both: FiniteSet<bool> = [false, true].into_iter().collect();

    let empty = ProductSet::<u8, FiniteSet<bool>>::empty();
    let all = empty.complement();
    assert!(all.is_all());
    assert!(all.contains(&(0, false)));
    assert!(all.contains(&(128, true)));
    assert!(all.contains(&(255, false)));
    assert_eq!(all.complement(), empty);

    let p = ProductSet::from_entries([(10_u8..=20, f_true), (30..=40, f_both)]);
    let comp = p.complement();
    // Pointwise oracle across representative x and both bool fibers.
    for x in [0_u8, 9, 10, 15, 20, 21, 29, 30, 35, 40, 41, 255] {
        for y in [false, true] {
            assert_eq!(
                comp.contains(&(x, y)),
                !p.contains(&(x, y)),
                "complement mismatch at ({x}, {y})"
            );
        }
    }
    assert_eq!(comp.complement(), p);

    // De Morgan & superset checks with `align_with`.
    let q = ProductSet::from_entries([(15_u8..=35, f_false)]);
    assert_eq!(
        p.union(&q).complement(),
        p.complement().intersection(&q.complement())
    );
    assert_eq!(
        p.intersection(&q).complement(),
        p.complement().union(&q.complement())
    );
    assert!(p.union(&q).is_superset(&p));
    assert!(p.union(&q).is_superset(&q));
    assert!(!p.is_superset(&q));
    assert!(all.is_superset(&p));

    // Also verify `FrozenIntervalSet` boundary parity for `p` fibers.
    let xs = FrozenIntervalSet::of(10_u8..=20);
    assert!(xs.contains(&15));
}

#[test]
fn map_view_probes_frozen_interval_map_without_entries() {
    // ADR-0022: `FrozenIntervalMap` participates as a `ValueRef` probe side in
    // `MapView` joins without implementing `Entries` or `LookupRef`.
    let keys: BTreeMap<u8, &str> = [(1, "a"), (5, "b"), (10, "c"), (20, "d")]
        .into_iter()
        .collect();
    let intervals: FrozenIntervalMap<u8, u16> =
        FrozenIntervalMap::from_entries([(4..=12, 77), (19..=25, 99)]);

    let inner: Vec<(u8, &str, u16)> = map_view(&keys)
        .inner_join(map_view(&intervals))
        .map(|(&k, &v, &w)| (k, v, w))
        .collect();
    assert_eq!(inner, vec![(5, "b", 77), (10, "c", 77), (20, "d", 99)]);

    let left: Vec<(u8, &str, Option<u16>)> = map_view(&keys)
        .left_join(map_view(&intervals))
        .map(|(&k, &v, w)| (k, v, w.copied()))
        .collect();
    assert_eq!(
        left,
        vec![
            (1, "a", None),
            (5, "b", Some(77)),
            (10, "c", Some(77)),
            (20, "d", Some(99))
        ]
    );

    let inter_keys: Vec<u8> = map_view(&keys)
        .intersection_by_key(map_view(&intervals))
        .map(|(&k, _)| k)
        .collect();
    assert_eq!(inter_keys, vec![5, 10, 20]);

    let diff_keys: Vec<u8> = map_view(&keys)
        .difference_by_key(map_view(&intervals))
        .map(|(&k, _)| k)
        .collect();
    assert_eq!(diff_keys, vec![1]);
}
