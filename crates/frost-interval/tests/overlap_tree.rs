//! Overlapping interval tree contracts and ownership checks.
#![forbid(unsafe_code)]

use core::cell::Cell;
use core::cmp::Ordering;
use core::num::NonZeroU64;
use frost_core::SnapshotValue;
use frost_interval::{
    Dense, DenseDomain, Domain, EntryId, FrozenIntervalTree, Interval, IntervalTree, NoGreatest,
    NoLeast, OrderedDomain, TreeEntryRef, TreeError, TreeLimits, WordCodec, identity_encoding,
};
use proptest::prelude::*;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

#[global_allocator]
static ALLOC: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn values<'a, V: 'a>(matches: impl Iterator<Item = TreeEntryRef<'a, V, usize>>) -> Vec<usize> {
    let mut result: Vec<_> = matches.map(|entry| *entry.value).collect();
    result.sort_unstable();
    result
}

type DiscreteTree = FrozenIntervalTree<u8, usize>;

fn verify_depth(tree: &DiscreteTree, spans: &[Interval<u8>]) {
    let depth = tree.depth();
    for pair in depth.windows(2) {
        let [(left, a), (right, b)] = pair else {
            unreachable!()
        };
        assert!(left.hi() <= right.lo());
        if left.hi() == right.lo() {
            assert_ne!(a, b);
        }
    }
    for point in u8::MIN..=u8::MAX {
        let answer = spans.iter().filter(|span| span.contains(&point)).count();
        let observed = depth
            .iter()
            .find_map(|(span, depth)| span.contains(&point).then_some(*depth))
            .unwrap_or(0);
        assert_eq!(usize::try_from(observed), Ok(answer));
    }
    assert!(
        depth
            .iter()
            .all(|(span, count)| !span.is_empty() && *count > 0)
    );
}

fn from_bounds((a, b, shape): (u8, u8, u8)) -> Interval<u8> {
    match shape {
        0 => Interval::closed(a, b),
        1 => Interval::open(a, b),
        2 => Interval::closed_open(a, b),
        3 => Interval::open_closed(a, b),
        4 => Interval::greater_than(a),
        5 => Interval::at_most(b),
        _ => Interval::all(),
    }
}

proptest! {
    #[test]
    fn frozen_queries_and_depth_match_linear_oracles(
        bounds in proptest::collection::vec((0u8..24, 0u8..24, 0u8..7), 0..70),
        query in (0u8..24, 0u8..24, 0u8..7),
        point in any::<u8>(),
    ) {
        let spans: Vec<_> = bounds.into_iter().map(from_bounds).collect();
        let tree = FrozenIntervalTree::try_from_entries(
            spans.iter().copied().enumerate().map(|(value, span)| (span, value)).collect(),
        ).unwrap();
        let query = from_bounds(query);
        let satisfying = |f: &dyn Fn(&Interval<u8>) -> bool| -> Vec<usize> {
            spans.iter().enumerate()
                .filter_map(|(i, span)| (!span.is_empty() && f(span)).then_some(i))
                .collect()
        };
        assert_eq!(values(tree.stab(&point)), satisfying(&|span| span.contains(&point)));
        assert_eq!(values(tree.overlapping(&query)), satisfying(&|span| span.intersects(&query)));
        assert_eq!(values(tree.contained_in(&query)), satisfying(&|span| {
            !query.is_empty() && (u8::MIN..=u8::MAX).all(|x| !span.contains(&x) || query.contains(&x))
        }));
        assert_eq!(values(tree.containing(&query)), satisfying(&|span| {
            (u8::MIN..=u8::MAX).all(|x| !query.contains(&x) || span.contains(&x))
        }));
        verify_depth(&tree, &spans);
    }

    #[test]
    fn mutable_slot_reuse_and_freeze_thaw_match_identity_model(
        operations in proptest::collection::vec((0u8..24, 0u8..24, 0u8..7, 0u8..5), 0..120),
    ) {
        let mut tree = IntervalTree::new();
        let mut model: BTreeMap<EntryId, (Interval<u8>, usize)> = BTreeMap::new();
        let mut seen_ids = Vec::<EntryId>::new();
        let mut next_id = 1;
        for (step, (lo, hi, shape, action)) in operations.into_iter().enumerate() {
            let span = from_bounds((lo, hi, shape));
            match action {
                0..=2 => {
                    let inserted = tree.try_insert(span, step).unwrap();
                    if span.is_empty() {
                        assert_eq!(inserted, None);
                    } else {
                        let id = inserted.unwrap();
                        assert_eq!(id.get(), next_id);
                        next_id += 1;
                        assert!(model.insert(id, (span, step)).is_none());
                        seen_ids.push(id);
                    }
                }
                3 if !seen_ids.is_empty() => {
                    let id = seen_ids[usize::from(lo) % seen_ids.len()];
                    assert_eq!(tree.remove_entry(id).unwrap(), model.remove(&id));
                    assert!(tree.get(id).is_none());
                }
                _ => {
                    let frozen = tree.freeze().unwrap();
                    let observed: Vec<_> = frozen.entries()
                        .map(|entry| (entry.id, (*entry.interval, *entry.value))).collect();
                    assert_eq!(observed, model.iter().map(|(&id, &data)| (id, data)).collect::<Vec<_>>());
                    tree = frozen.thaw().unwrap();
                }
            }
            let observed: Vec<_> = tree.entries()
                .map(|entry| (entry.id, (*entry.interval, *entry.value))).collect();
            assert_eq!(observed, model.iter().map(|(&id, &data)| (id, data)).collect::<Vec<_>>());
            assert_eq!(tree.overlaps(&span), model.values().any(|(iv, _)| iv.intersects(&span)));
        }
    }
}

// Lexicographic words over {a, b} ending in b form an unbounded dense order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct DenseKey(&'static str);

impl Domain for DenseKey {}
impl WordCodec for DenseKey {
    identity_encoding!();
}
impl OrderedDomain for DenseKey {
    type Density = Dense;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl DenseDomain for DenseKey {}

#[test]
fn dense_tails_endpoints_and_empty_queries() {
    let a = DenseKey("ab");
    let b = DenseKey("abb");
    let c = DenseKey("b");
    let tree = FrozenIntervalTree::try_from_entries(vec![
        (Interval::less_than(b), 0),
        (Interval::singleton(b), 1),
        (Interval::greater_than(b), 2),
        (Interval::open(a, c), 3),
        (Interval::all(), 4),
        (Interval::open(b, b), 5),
    ])
    .unwrap();
    assert_eq!(values(tree.stab(&b)), [1, 3, 4]);
    assert_eq!(values(tree.overlapping(&Interval::open(b, c))), [2, 3, 4]);
    assert_eq!(values(tree.contained_in(&Interval::closed(a, b))), [1]);
    assert_eq!(values(tree.containing(&Interval::closed(a, b))), [4]);
    assert_eq!(tree.overlapping(&Interval::empty()).count(), 0);
    assert_eq!(tree.contained_in(&Interval::empty()).count(), 0);
    assert_eq!(values(tree.containing(&Interval::empty())), [0, 1, 2, 3, 4]);
}

#[test]
fn depth_merges_equal_counts_across_tied_events_and_omits_gaps() {
    let tree = FrozenIntervalTree::try_from_entries(vec![
        (Interval::closed_open(1u8, 3), ()),
        (Interval::closed_open(3, 5), ()),
        (Interval::singleton(6), ()),
        (Interval::singleton(6), ()),
    ])
    .unwrap();
    assert_eq!(
        tree.depth(),
        [
            (Interval::closed_open(1, 5), 1),
            (Interval::singleton(6), 2),
        ]
    );
    assert_eq!(
        FrozenIntervalTree::<u8, ()>::try_from_entries(vec![])
            .unwrap()
            .depth(),
        []
    );
}

#[derive(Debug)]
struct DropProbe(Rc<Cell<u32>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn frozen_capacity_failures_recover_original_move_only_inputs() {
    for (limits, expected) in [
        (
            TreeLimits {
                max_records: 2,
                ..TreeLimits::default()
            },
            TreeError::RecordLimit,
        ),
        (
            TreeLimits {
                max_nodes: 2,
                ..TreeLimits::default()
            },
            TreeError::NodeLimit,
        ),
        (
            TreeLimits {
                max_offsets: 2,
                ..TreeLimits::default()
            },
            TreeError::OffsetLimit,
        ),
        (
            TreeLimits {
                max_id: NonZeroU64::new(2).unwrap(),
                ..TreeLimits::default()
            },
            TreeError::IdExhausted,
        ),
    ] {
        let drops = Rc::new(Cell::new(0));
        let spans = [
            Interval::singleton(7u8),
            Interval::empty(),
            Interval::singleton(3),
            Interval::singleton(5),
        ];
        let entries = spans
            .into_iter()
            .map(|span| (span, DropProbe(Rc::clone(&drops))))
            .collect::<Vec<_>>();
        let input_ptr = entries.as_ptr();
        let err = FrozenIntervalTree::try_from_entries_with_limits(entries, limits).unwrap_err();
        assert_eq!(err.error, expected);
        assert_eq!(err.input.as_ptr(), input_ptr);
        assert!(err.input.iter().map(|(span, _)| *span).eq(spans));
        assert_eq!(drops.get(), 0);
        drop(err);
        assert_eq!(drops.get(), 4);
    }
}

#[test]
fn exhausted_ids_and_empty_cycles_preserve_the_high_water_mark() {
    let mut tree = IntervalTree::with_limits(TreeLimits {
        max_id: NonZeroU64::new(3).unwrap(),
        ..TreeLimits::default()
    });
    let span = Interval::singleton(2u8);
    let first = tree.try_insert(span, 10).unwrap().unwrap();
    let second = tree.try_insert(span, 20).unwrap().unwrap();
    assert_ne!(first, second);
    assert_eq!(tree.remove_entry(first).unwrap(), Some((span, 10)));
    assert_eq!(tree.get(second).unwrap().value, &20);
    assert_eq!(tree.remove_entry(second).unwrap(), Some((span, 20)));
    let mut tree = tree.freeze().unwrap().thaw().unwrap();
    assert_eq!(tree.try_insert(Interval::empty(), 40).unwrap(), None);
    let third = tree.try_insert(span, 30).unwrap().unwrap();
    assert_eq!(third.get(), 3);
    assert!(tree.remove(third).unwrap());
    let mut tree = tree.freeze().unwrap().thaw().unwrap();
    let err = tree.try_insert(span, 99).unwrap_err();
    assert_eq!(err.error, TreeError::IdExhausted);
    assert_eq!(err.input, (span, 99));
    assert!(tree.is_empty());
}

#[test]
fn mutable_insert_and_freeze_rejections_return_all_move_only_data() {
    let mut tree = IntervalTree::with_limits(TreeLimits {
        max_id: NonZeroU64::MIN,
        max_nodes: 0,
        ..TreeLimits::default()
    });
    let drops = Rc::new(Cell::new(0));
    tree.try_insert(Interval::singleton(1u8), DropProbe(Rc::clone(&drops)))
        .unwrap();
    let err = tree
        .try_insert(Interval::singleton(2u8), DropProbe(Rc::clone(&drops)))
        .unwrap_err();
    assert_eq!(err.error, TreeError::IdExhausted);
    assert_eq!(drops.get(), 0);
    let err2 = tree.freeze().unwrap_err();
    assert_eq!(err2.error, TreeError::NodeLimit);
    assert_eq!(err2.input.len(), 1);
    assert_eq!(drops.get(), 0);
    drop(err);
    drop(err2);
    assert_eq!(drops.get(), 2);
}

thread_local! {
    static COMPARISONS: Cell<usize> = const { Cell::new(0) };
    static PANIC_AT: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MeasuredKey(u32);

impl Ord for MeasuredKey {
    fn cmp(&self, other: &Self) -> Ordering {
        let count = COMPARISONS.with(|counter| {
            let next = counter.get() + 1;
            counter.set(next);
            next
        });
        assert_ne!(
            PANIC_AT.with(Cell::get),
            count,
            "injected planning comparison panic"
        );
        self.0.cmp(&other.0)
    }
}
impl PartialOrd for MeasuredKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
frost_interval::newtype_domain!(MeasuredKey(u32));

fn comparisons(run: impl FnOnce() -> usize) -> (usize, usize) {
    COMPARISONS.with(|counter| counter.set(0));
    let count = run();
    (count, COMPARISONS.with(Cell::get))
}

fn measured_tree(n: u32) -> FrozenIntervalTree<MeasuredKey, ()> {
    FrozenIntervalTree::try_from_entries(
        (0..n)
            .map(|i| {
                let lo = (i + 1) * 4;
                let extent = if i % 7 == 0 { 25 } else { 2 };
                (
                    Interval::closed_open(MeasuredKey(lo), MeasuredKey(lo + extent)),
                    (),
                )
            })
            .collect(),
    )
    .unwrap()
}

#[test]
fn logarithmic_ceilings_and_linear_negative_controls() {
    for n in [1_000u32, 10_000] {
        let tree = measured_tree(n);
        let log = n.ilog2() + 1; // ceil(log2(n + 1))
        assert!(u32::from(tree.height()) <= log);
        let budget = 4 * log as usize + 8;
        for x in [1, n * 2, n * 4, n * 2 + 17, n * 4 + 100] {
            let point = MeasuredKey(x);
            let (matches, used) = comparisons(|| tree.stab(&point).count());
            let (oracle, _) = comparisons(|| {
                tree.entries()
                    .filter(|entry| entry.interval.contains(&point))
                    .count()
            });
            assert_eq!(matches, oracle);
            assert!(
                used <= budget + matches,
                "stab used {used} with {matches} matches at {x}"
            );
        }
        for (lo, hi) in [
            (0, 2),
            (3, n * 2),
            (n * 2, n * 2 + 13),
            (n + 1, n * 3 + 1),
            (n * 4, n * 4 + 96),
            (0, n * 4 + 100),
        ] {
            let query = Interval::closed_open(MeasuredKey(lo), MeasuredKey(hi));
            let (matches, used) = comparisons(|| tree.overlapping(&query).count());
            let (oracle, linear) = comparisons(|| {
                tree.entries()
                    .filter(|entry| entry.interval.intersects(&query))
                    .count()
            });
            assert_eq!(matches, oracle);
            assert!(
                used <= budget + matches,
                "overlap used {used} with {matches} matches at {lo}..{hi}"
            );
            if lo == 0 && hi == 2 {
                assert!(
                    linear > budget + matches,
                    "a linear overlap scan must fail the ceiling"
                );
            }
        }
        let (miss_count, linear) = comparisons(|| {
            tree.entries()
                .filter(|entry| entry.interval.contains(&MeasuredKey(0)))
                .count()
        });
        assert!(
            linear > budget + miss_count,
            "a linear stab scan must fail the ceiling"
        );
    }
}

fn interval_for(value: u32) -> Interval<MeasuredKey> {
    Interval::closed(MeasuredKey(value), MeasuredKey(value + 3))
}

fn planning_fixture() -> IntervalTree<MeasuredKey, u32> {
    let mut tree = IntervalTree::new();
    for v in [30, 10, 50, 40, 60, 35, 20, 43] {
        tree.try_insert(interval_for(v), v).unwrap();
    }
    tree
}

fn observe(tree: &IntervalTree<MeasuredKey, u32>) -> Vec<(EntryId, Interval<MeasuredKey>, u32)> {
    tree.entries()
        .map(|e| (e.id, *e.interval, *e.value))
        .collect()
}

fn plan_edit(tree: &mut IntervalTree<MeasuredKey, u32>, insert: bool) {
    if insert {
        tree.try_insert(interval_for(41), 41).unwrap();
    } else {
        let id = tree.entries().find(|entry| *entry.value == 40).unwrap().id;
        assert!(tree.remove(id).unwrap());
    }
}

#[test]
fn every_planning_comparison_can_panic_without_committing_an_edit() {
    for insert in [true, false] {
        let mut control = planning_fixture();
        COMPARISONS.with(|counter| counter.set(0));
        plan_edit(&mut control, insert);
        let count = COMPARISONS.with(Cell::get);
        assert!(count > 0);
        for fail_at in 1..=count {
            let mut tree = planning_fixture();
            let before = observe(&tree);
            COMPARISONS.with(|counter| counter.set(0));
            PANIC_AT.with(|point| point.set(fail_at));
            let result = catch_unwind(AssertUnwindSafe(|| plan_edit(&mut tree, insert)));
            PANIC_AT.with(|point| point.set(0));
            assert!(
                result.is_err(),
                "planning comparison {fail_at} did not panic"
            );
            assert_eq!(observe(&tree), before);
            assert!(tree.overlaps(&interval_for(40)));
            let id = tree.try_insert(interval_for(80), 80).unwrap().unwrap();
            assert_eq!(id.get(), 9);
        }
    }
}

#[derive(Debug)]
struct DropBomb {
    flag: bool,
    drops: Rc<Cell<u32>>,
}

impl Drop for DropBomb {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
        assert!(!self.flag, "injected destructor panic");
    }
}

#[test]
fn destructor_panic_leaves_the_committed_index_and_directory_valid() {
    let drops = Rc::new(Cell::new(0));
    let mut tree = IntervalTree::new();
    let mut ids = Vec::new();
    for v in [9u8, 4, 16, 12, 20] {
        ids.push(
            tree.try_insert(
                Interval::singleton(v),
                DropBomb {
                    flag: v == 9,
                    drops: Rc::clone(&drops),
                },
            )
            .unwrap()
            .unwrap(),
        );
    }
    let result = catch_unwind(AssertUnwindSafe(|| tree.remove(ids[0])));
    assert!(result.is_err());
    assert_eq!(drops.get(), 1);
    assert!(tree.get(ids[0]).is_none());
    assert_eq!(tree.entries().map(|e| e.id).collect::<Vec<_>>(), ids[1..]);
    assert!(!tree.overlaps(&Interval::singleton(9)));
    assert!(tree.overlaps(&Interval::singleton(20)));
    let tree = tree.freeze().unwrap().thaw().unwrap();
    assert_eq!(tree.len(), 4);
    drop(tree);
    assert_eq!(drops.get(), 5);
}

#[test]
fn iterator_queries_do_not_allocate() {
    const CHILD: &str = "FROST_OVERLAP_ALLOC_CHILD";
    if std::env::var_os(CHILD).is_none() {
        // The manifest uses libtest. Isolate the global allocator from sibling tests.
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "iterator_queries_do_not_allocate",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child allocator check: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }

    let control = Region::new(ALLOC);
    let mut storage = Vec::with_capacity(4);
    storage.push(0u8);
    core::hint::black_box(&storage);
    assert!(control.change().allocations > 0);
    drop(storage);

    let tree = FrozenIntervalTree::try_from_entries(
        (0..500u32)
            .map(|x| (Interval::closed_open(x * 3, x * 3 + 10), x))
            .collect(),
    )
    .unwrap();
    let query = Interval::closed(20, 60);
    let empty = Interval::empty();
    let region = Region::new(ALLOC);
    let counts = [
        tree.stab(&21).count(),
        tree.overlapping(&query).count(),
        tree.contained_in(&query).count(),
        tree.containing(&query).count(),
        tree.containing(&empty).count(),
        tree.contained_in(&empty).count(),
        tree.overlapping(&empty).count(),
    ];
    let actual = region.change();
    assert_eq!(actual, Stats::default());
    assert_eq!(counts, [4, 17, 11, 0, 500, 0, 0]);
}

#[test]
fn frozen_tree_admits_structural_snapshots_and_auto_traits() {
    fn snapshot<T: SnapshotValue + Send + Sync>() {}
    snapshot::<FrozenIntervalTree<u8, ()>>();
}
