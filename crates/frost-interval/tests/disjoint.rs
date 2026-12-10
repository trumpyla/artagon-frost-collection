//! Disjoint map ownership, cursor and retained-storage regressions.
use frost_interval::{
    FrozenIntervalMap, FrozenIntervalSet, Interval, IntervalMap, IntervalSet, RawIntervalMap,
};
use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

#[test]
fn retain_collapses_one_hundred_thousand_inputs() {
    let spans = (1..=100_000u64).map(|i| i..i + 1);
    let set = FrozenIntervalSet::from_intervals(spans.clone());
    let reference = FrozenIntervalSet::of(1..100_001u64);
    assert_eq!(set, reference);
    assert_eq!(set.interval_count(), 1);
    assert!(set.heap_bytes() <= reference.heap_bytes() + 256);
    assert_eq!(reference.heap_bytes(), 2 * size_of::<u64>());
    let map = FrozenIntervalMap::from_entries(spans.map(|r| (r, 42u32)));
    let reference = FrozenIntervalMap::from_entries([(1..100_001u64, 42u32)]);
    assert_eq!(map, reference);
    assert_eq!(map.entry_count(), 1);
    assert!(map.heap_bytes() <= reference.heap_bytes() + 256);
    assert_eq!(
        reference.heap_bytes(),
        2 * size_of::<u64>() + 3 * size_of::<Option<u32>>()
    );
    let dense = FrozenIntervalSet::from_intervals((1..=100_000).map(|i| Key(i)..Key(i + 1)));
    assert_eq!(dense.interval_count(), 1);
    assert_eq!(dense.heap_bytes(), 2 * size_of::<Key>() + size_of::<u64>());
    let narrow = &set & &FrozenIntervalSet::of(400..401);
    assert_eq!(narrow.heap_bytes(), 2 * size_of::<u64>());
}

#[test]
fn winner_tracks_latest_live_input_across_tied_events() {
    let input = [
        (1..12, 0),
        (2..9, 1),
        (2..6, 2),
        (6..9, 3),
        (3..3, 4),
        (9..11, 0),
    ];
    let map = FrozenIntervalMap::from_entries(input.clone());
    for point in 0..15 {
        assert_eq!(
            map.get(&point),
            input
                .iter()
                .rev()
                .find(|(r, _)| r.contains(&point))
                .map(|(_, v)| v)
        );
    }
    assert_eq!(map.entry_count(), 4);
}

#[derive(Debug)]
struct Counted {
    class: u8,
    id: u8,
    clones: Rc<Cell<usize>>,
}
impl Clone for Counted {
    fn clone(&self) -> Self {
        self.clones.set(self.clones.get() + 1);
        Self {
            class: self.class,
            id: self.id,
            clones: self.clones.clone(),
        }
    }
}
impl PartialEq for Counted {
    fn eq(&self, other: &Self) -> bool {
        self.class == other.class
    }
}
impl Eq for Counted {}

#[test]
fn moves_only_clone_winners_with_multiple_surviving_runs() {
    let counts: [_; 5] = std::array::from_fn(|_| Rc::new(Cell::new(0)));
    let entries = [(1..15, 1), (1..15, 2), (4..7, 3), (7..8, 3), (14..14, 4)]
        .into_iter()
        .zip(&counts)
        .enumerate()
        .map(|(id, ((run, class), clones))| {
            (
                run,
                Counted {
                    class,
                    id: u8::try_from(id).unwrap(),
                    clones: clones.clone(),
                },
            )
        });
    let map = FrozenIntervalMap::from_entries(entries);
    assert_eq!(counts.map(|c| c.get()), [0, 1, 0, 0, 0]);
    assert_eq!(
        map.entries().map(|(_, v)| v.id).collect::<Vec<_>>(),
        [1, 2, 1]
    );
}

#[derive(Clone, Debug)]
struct Rep(u8, u8, Rc<Cell<usize>>);
impl Drop for Rep {
    fn drop(&mut self) {
        self.2.set(self.2.get() + 1);
    }
}
impl PartialEq for Rep {
    fn eq(&self, rhs: &Self) -> bool {
        self.0 == rhs.0
    }
}
impl Eq for Rep {}

#[test]
fn disjoint_recovery_and_normalization_preserve_left_representatives() {
    #[derive(Clone)]
    struct Label(u8);
    let drops = Rc::new(Cell::new(0));
    let make = |lo, hi, tag| (Interval::closed_open(lo, hi), Rep(1, tag, drops.clone()));
    let input = vec![make(5, 10, 2), make(4, 4, 3), make(0, 6, 1)];
    let rejected = FrozenIntervalMap::try_from_disjoint(input).unwrap_err();
    assert_eq!(rejected.error.interval, Interval::closed_open(5, 6));
    assert_eq!(drops.get(), 0);
    assert_eq!(
        rejected.input.iter().map(|(_, v)| v.1).collect::<Vec<_>>(),
        [2, 3, 1]
    );
    drop(rejected);
    assert_eq!(drops.get(), 3);
    let canonical =
        FrozenIntervalMap::try_from_disjoint(vec![make(5, 10, 2), make(0, 5, 1)]).unwrap();
    let raw =
        RawIntervalMap::try_from_disjoint_by(vec![make(5, 10, 2), make(0, 5, 1)], |_, _| false)
            .unwrap();
    assert_eq!(raw.entry_count(), 2);
    let normalized = raw.normalize();
    assert_eq!(canonical, normalized);
    assert_eq!(canonical.get(&7).unwrap().1, 1);
    assert_eq!(normalized.get(&7).unwrap().1, 1);
    let raw = RawIntervalMap::from_entries_by([make(0, 5, 4), make(5, 10, 5)], |_, _| false);
    assert_eq!(raw.entry_count(), 2);
    let normalized = raw.normalize();
    assert_eq!(normalized.entry_count(), 1);
    assert_eq!(normalized.get(&7).unwrap().1, 4);

    let raw = RawIntervalMap::from_entries_by([(1..4, Label(11)), (4..8, Label(12))], |a, b| {
        a.0 / 10 == b.0 / 10
    });
    assert_eq!(raw.get(&7).unwrap().0, 11);
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key(u32);
thread_local! {
    static COMPARISONS: Cell<usize> = const { Cell::new(0) };
    static PANIC_AT: Cell<usize> = const { Cell::new(0) };
}
impl Ord for Key {
    fn cmp(&self, rhs: &Self) -> Ordering {
        let step = COMPARISONS.get() + 1;
        COMPARISONS.set(step);
        assert_ne!(step, PANIC_AT.get(), "planned key comparison");
        self.0.cmp(&rhs.0)
    }
}
impl PartialOrd for Key {
    fn partial_cmp(&self, rhs: &Self) -> Option<Ordering> {
        Some(self.cmp(rhs))
    }
}
impl frost_interval::Domain for Key {}
impl frost_interval::WordCodec for Key {
    frost_interval::identity_encoding!();
}
impl frost_interval::OrderedDomain for Key {
    type Density = frost_interval::Dense;
    type Lower = frost_interval::NoLeast;
    type Upper = frost_interval::NoGreatest;
}
impl frost_interval::DenseDomain for Key {}

#[test]
fn cursor_seeks_logarithmically_and_alternates_ends() {
    let map = FrozenIntervalMap::from_entries((0..5000).map(|i| (Key(3 * i)..Key(3 * i + 2), i)));
    COMPARISONS.set(0);
    let mut cursor = map.entries_overlapping(Key(12_000)..Key(12_011));
    assert!(COMPARISONS.get() < 100);
    assert_eq!(cursor.next().map(|(_, v)| *v), Some(4000));
    assert_eq!(cursor.next_back().map(|(_, v)| *v), Some(4003));
    assert_eq!(cursor.next_back().map(|(_, v)| *v), Some(4002));
    assert_eq!(cursor.next().map(|(_, v)| *v), Some(4001));
    assert!(cursor.next_back().is_none());
    assert!(map.entries_overlapping(Key(1)..Key(1)).next().is_none());
}

#[test]
fn arena_reclaims_branches_after_cross_leaf_removal() {
    struct Token(u32);
    let mut map = IntervalMap::empty();
    for i in 0..4200 {
        assert!(map.try_insert(i * 2..i * 2 + 1, Token(i)).unwrap());
    }
    let before = map.heap_bytes();
    let bad = map.try_insert(120..125, Token(9999)).unwrap_err();
    assert_eq!(bad.input.1.0, 9999);
    let removed = map.take_overlapping(1..8399);
    assert_eq!(removed.len(), 4199);
    assert!(removed.iter().map(|(_, v)| v.0).eq(1..4200));
    assert_eq!(map.get(&0).unwrap().0, 0);
    assert_eq!(map.entry_count(), 1);
    assert!(map.heap_bytes() < before / 100);
    assert_eq!(map.remove_entry(&0).unwrap().1.0, 0);
    assert_eq!(map.heap_bytes(), 0);
}

#[test]
fn wide_cardinality_across_adjacent_distinct_values() {
    let mut map = IntervalMap::<u128, u8>::empty();
    map.insert(..1u128 << 100, 1);
    map.insert(1u128 << 100.., 2);
    assert_eq!(map.checked_count(), None);
    assert_eq!(map.freeze().checked_count(), None);
    map.remove(0..1);
    assert_eq!(map.checked_count(), Some(u128::MAX));
    assert_eq!(map.freeze().checked_count(), Some(u128::MAX));
    assert_eq!(
        FrozenIntervalMap::from_entries([(.., 1u8)]).get(&0u64),
        Some(&1)
    );
    let full = IntervalSet::<u64>::all();
    assert_eq!(full.checked_count(), Some(1u128 << 64));
    assert_eq!(full.freeze().checked_count(), full.checked_count());
}

#[test]
fn mutable_range_updates_match_a_finite_point_model() {
    let mut map = IntervalMap::empty();
    let mut model = [None; 31];
    for step in 0..250usize {
        let a = step * 7 % 32;
        let b = (step * 13 + 9) % 32;
        let (lo, hi) = (a.min(b), a.max(b));
        match step % 3 {
            0 => {
                map.insert(lo..hi, step % 5);
                model[lo..hi].fill(Some(step % 5));
            }
            1 => {
                map.remove(lo..hi);
                model[lo..hi].fill(None);
            }
            _ => {
                let update = |v: Option<&usize>| v.map_or(Some(0), |v| (*v != 4).then_some(*v + 1));
                map.update_range(lo..hi, update);
                for v in &mut model[lo..hi] {
                    *v = update(v.as_ref());
                }
            }
        }
        let frozen = map.freeze();
        assert_eq!(frozen.entry_count(), map.entry_count());
        for (point, want) in model.iter().enumerate() {
            assert_eq!(map.get(&point), want.as_ref());
            assert_eq!(frozen.get(&point), want.as_ref());
        }
    }
}

#[test]
fn every_planning_comparison_preserves_the_original_map() {
    for fail in 1.. {
        let mut map = IntervalMap::empty();
        for i in 0..100 {
            map.try_insert(Key(2 * i)..Key(2 * i + 1), i).unwrap();
        }
        COMPARISONS.set(0);
        PANIC_AT.set(fail);
        let result = catch_unwind(AssertUnwindSafe(|| map.insert(Key(50)..Key(150), 999)));
        PANIC_AT.set(0);
        if result.is_ok() {
            assert!(fail > 1);
            assert_eq!(map.get(&Key(149)), Some(&999));
            break;
        }
        assert_eq!(map.entry_count(), 100);
        for i in 0..100 {
            assert_eq!(map.get(&Key(2 * i)), Some(&i));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hook {
    Equal,
    Clone,
    Drop,
}
#[derive(Default)]
struct Ledger {
    armed: Option<(Hook, usize)>,
    steps: usize,
    dropped: Vec<bool>,
}
impl Ledger {
    fn hit(&mut self, hook: Hook) {
        if let Some((h, n)) = self.armed
            && hook == h
        {
            self.steps += 1;
            if self.steps == n {
                self.armed = None;
                panic!("injected payload callback");
            }
        }
    }
}
struct Value {
    tag: u8,
    id: usize,
    ledger: Rc<RefCell<Ledger>>,
}
impl Value {
    fn new(tag: u8, ledger: &Rc<RefCell<Ledger>>) -> Self {
        let id = ledger.borrow().dropped.len();
        ledger.borrow_mut().dropped.push(false);
        Self {
            tag,
            id,
            ledger: ledger.clone(),
        }
    }
}
impl PartialEq for Value {
    fn eq(&self, v: &Self) -> bool {
        self.ledger.borrow_mut().hit(Hook::Equal);
        self.tag == v.tag
    }
}
impl Eq for Value {}
impl Clone for Value {
    fn clone(&self) -> Self {
        self.ledger.borrow_mut().hit(Hook::Clone);
        Self::new(self.tag, &self.ledger)
    }
}
impl Drop for Value {
    fn drop(&mut self) {
        let mut ledger = self.ledger.borrow_mut();
        assert!(!std::mem::replace(&mut ledger.dropped[self.id], true));
        ledger.hit(Hook::Drop);
    }
}

#[test]
fn planning_and_deferred_drop_sweeps_have_distinct_commit_oracles() {
    for hook in [Hook::Equal, Hook::Clone, Hook::Drop] {
        for fail in 1.. {
            let ledger = Rc::new(RefCell::new(Ledger::default()));
            let mut map = IntervalMap::empty();
            for i in 0..70 {
                map.try_insert(4 * i..4 * i + 3, Value::new(1, &ledger))
                    .unwrap();
            }
            // Cloning is needed when one existing entry survives on both sides.
            let range = if hook == Hook::Clone { 1..2 } else { 1..250 };
            ledger.borrow_mut().armed = Some((hook, fail));
            let result = catch_unwind(AssertUnwindSafe(|| {
                map.insert(range.clone(), Value::new(2, &ledger));
            }));
            ledger.borrow_mut().armed = None;
            let committed = result.is_ok() || hook == Hook::Drop;
            for i in 0..280 {
                let want = if committed && range.contains(&i) {
                    Some(2)
                } else {
                    (i % 4 < 3).then_some(1)
                };
                assert_eq!(map.get(&i).map(|v| v.tag), want);
            }
            assert_eq!(map.entry_count(), map.entries().count());
            map.remove(..);
            assert!(map.is_empty());
            drop(map);
            assert!(ledger.borrow().dropped.iter().all(|v| *v));
            if result.is_ok() {
                assert!(fail > 1);
                break;
            }
        }
    }
}

#[test]
fn update_callback_panic_rolls_back_across_multiple_leaves() {
    for fail in 1.. {
        let mut map = IntervalMap::empty();
        for i in 0..100 {
            map.try_insert(4 * i..4 * i + 3, i).unwrap();
        }
        let calls = Cell::new(0);
        let result = catch_unwind(AssertUnwindSafe(|| {
            map.update_range(1..350, |value| {
                let step = calls.get() + 1;
                calls.set(step);
                assert_ne!(step, fail, "planned update callback");
                value.map(|v| v + 1000)
            });
        }));
        if result.is_ok() {
            assert!(fail > 2, "positive control must observe multiple callbacks");
            assert_eq!(map.get(&2), Some(&1000));
            assert_eq!(map.get(&348), Some(&1087));
            break;
        }
        assert_eq!(
            calls.get(),
            fail,
            "an unexpected panic preceded the injected failure"
        );
        assert_eq!(map.entry_count(), 100);
        for i in 0..100 {
            assert_eq!(map.get(&(4 * i)), Some(&i));
            assert_eq!(map.get(&(4 * i + 3)), None);
        }
    }
}

#[test]
fn try_from_disjoint_covers_empty_coalesced_fragmented_and_overlap_recovery() {
    // 1. Empty and all-empty inputs across inline (u64) and indexed (u128) arms.
    assert!(
        FrozenIntervalMap::<u64, u32>::try_from_disjoint(Vec::new())
            .unwrap()
            .is_empty()
    );
    assert!(
        FrozenIntervalMap::<u64, u32>::try_from_disjoint(vec![
            (Interval::empty(), 1),
            (Interval::empty(), 2),
        ])
        .unwrap()
        .is_empty()
    );
    assert!(
        FrozenIntervalMap::<u128, u32>::try_from_disjoint(vec![(Interval::empty(), 1)])
            .unwrap()
            .is_empty()
    );

    // 2. Sorted fast path: all-coalesced, touching-distinct, fragmented, and overlap recovery.
    let sorted_coalesced = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed_open(0_u64, 5), 7_u32),
        (Interval::closed_open(5, 10), 7),
        (Interval::closed_open(10, 15), 7),
    ])
    .unwrap();
    assert_eq!(sorted_coalesced.entry_count(), 1);
    assert_eq!(sorted_coalesced.get(&12), Some(&7));

    let sorted_mixed = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed_open(0_u64, 4), 1_u32),
        (Interval::closed_open(4, 8), 2),
        (Interval::closed_open(10, 14), 3),
    ])
    .unwrap();
    assert_eq!(sorted_mixed.entry_count(), 3);
    assert_eq!(sorted_mixed.get(&8), None);
    assert_eq!(sorted_mixed.get(&11), Some(&3));

    let drops = Rc::new(Cell::new(0));
    let sorted_overlap_input = vec![
        (
            Interval::closed_open(0_u64, 6),
            Rep(1, 1, Rc::clone(&drops)),
        ),
        (Interval::closed_open(4, 10), Rep(2, 2, Rc::clone(&drops))),
    ];
    let err = FrozenIntervalMap::try_from_disjoint(sorted_overlap_input).unwrap_err();
    assert_eq!(err.error.interval, Interval::closed_open(4_u64, 6));
    assert_eq!(drops.get(), 0);
    assert_eq!(err.input.len(), 2);
    drop(err);
    assert_eq!(drops.get(), 2);

    // 3. Shuffled inline (u64) and indexed (u128) arms: coalesced, fragmented, overlap recovery.
    let shuffled_u64 = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed_open(20_u64, 25), 9_u32),
        (Interval::empty(), 99),
        (Interval::closed_open(5, 10), 4),
        (Interval::closed_open(0, 5), 4),
        (Interval::closed_open(10, 15), 8),
    ])
    .unwrap();
    assert_eq!(shuffled_u64.entry_count(), 3);
    assert_eq!(shuffled_u64.get(&3), Some(&4));
    assert_eq!(shuffled_u64.get(&12), Some(&8));
    assert_eq!(shuffled_u64.get(&18), None);
    assert_eq!(shuffled_u64.get(&22), Some(&9));

    let shuffled_u128 = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed_open(20_u128, 25), 9_u32),
        (Interval::closed_open(5, 10), 4),
        (Interval::closed_open(0, 5), 4),
        (Interval::closed_open(10, 15), 8),
    ])
    .unwrap();
    assert_eq!(shuffled_u128.entry_count(), 3);
    assert_eq!(shuffled_u128.get(&7_u128), Some(&4));
    assert_eq!(shuffled_u128.get(&12_u128), Some(&8));
    assert_eq!(shuffled_u128.get(&16_u128), None);

    let err_u128 = FrozenIntervalMap::try_from_disjoint(vec![
        (Interval::closed_open(10_u128, 20), 1_u32),
        (Interval::closed_open(0, 15), 2),
    ])
    .unwrap_err();
    assert_eq!(err_u128.error.interval, Interval::closed_open(10_u128, 15));
    assert_eq!(err_u128.input.len(), 2);
}
