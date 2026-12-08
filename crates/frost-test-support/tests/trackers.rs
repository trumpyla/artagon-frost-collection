//! Verification of the shared instrumentation primitives.

use std::cmp::Ordering;
use std::hash::{BuildHasher, RandomState};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_test_support::trackers::{
    Counter, DropTracker, MeasuredKey, Operation, PanicProbe, WorkCounters,
};

#[test]
fn ownership_counts_final_drop_and_detects_a_live_value() {
    let tracker = DropTracker::default();
    let first = tracker.track(3);
    let second = tracker.track(4);
    assert!(first < second);
    assert_eq!(first.value(), &3);
    tracker.assert_counts(2, 0);
    drop(first);
    tracker.assert_counts(1, 1);

    assert!(catch_unwind(|| tracker.assert_all_dropped(2)).is_err());
    drop(second);
    tracker.assert_all_dropped(2);
}

#[test]
fn each_panic_sentinel_fires_once_at_its_selected_call() {
    fn check(probe: &PanicProbe, operation: Operation, mut run: impl FnMut()) {
        probe.arm(operation, 2);
        run();
        assert!(catch_unwind(AssertUnwindSafe(&mut run)).is_err());
        run();
        assert_eq!(probe.calls(operation), 3);
    }
    let probe = PanicProbe::default();
    let left = probe.wrap(1);
    let right = probe.wrap(2);
    let hasher = RandomState::new();
    check(&probe, Operation::Clone, || drop(left.clone()));
    check(&probe, Operation::Compare, || {
        assert_eq!(left.cmp(&right), Ordering::Less);
    });
    check(&probe, Operation::Eq, || assert_ne!(left, right));
    check(&probe, Operation::Hash, || {
        assert_eq!(hasher.hash_one(&left), hasher.hash_one(1));
    });
    check(&probe, Operation::Drop, || drop(probe.wrap(3)));
}

#[test]
fn comparison_allocation_and_copy_counts_are_independent() {
    let comparisons = Counter::default();
    let key = MeasuredKey::new(2, &comparisons);
    let other = MeasuredKey::new(3, &comparisons);
    assert_eq!(key.cmp(&other), Ordering::Less);
    assert_eq!(key.partial_cmp(&other), Some(Ordering::Less));
    assert_eq!(comparisons.get(), 2);
    assert_ne!(key, other);
    assert_eq!(comparisons.get(), 2);
    comparisons.reset();

    let work = WorkCounters::default();
    work.record_allocation(8);
    work.record_reallocation(16);
    let mut dest = [0; 3];
    work.copy_slice(&mut dest, &[1, 2, 3]);
    assert_eq!(dest, [1, 2, 3]);
    assert_eq!(work.allocations.get(), 1);
    assert_eq!(work.reallocations.get(), 1);
    assert_eq!(work.bytes_allocated.get(), 24);
    assert_eq!(work.elements_copied.get(), 3);
    assert_eq!(comparisons.get(), 0);
}
