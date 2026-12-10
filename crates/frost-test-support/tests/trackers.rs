//! Verification of the shared instrumentation primitives.

use std::cmp::Ordering;
use std::hash::{BuildHasher, RandomState};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_test_support::trackers::{
    CopyMeasuredKey, Counter, DropTracker, MeasuredKey, Operation, PanicProbe, WorkCounters,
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

    // CopyMeasuredKey: Copy, !needs_drop, exact size parity, thread-local isolation.
    const {
        assert!(!core::mem::needs_drop::<CopyMeasuredKey<u32>>());
        assert!(!core::mem::needs_drop::<CopyMeasuredKey<u64>>());
        assert!(core::mem::size_of::<CopyMeasuredKey<u64>>() == core::mem::size_of::<u64>());
    }
    CopyMeasuredKey::<u64>::reset_all();
    let a = CopyMeasuredKey::new(10_u64);
    let b = CopyMeasuredKey::new(20_u64);
    let a_copy = a; // proves Copy
    assert_eq!(a_copy.value(), &10);
    assert_eq!(a_copy.into_inner(), 10);
    let (ord, delta) = CopyMeasuredKey::<u64>::count_comparisons(|| {
        let r1 = a.cmp(&b);
        let (r2, inner_delta) = CopyMeasuredKey::<u64>::count_comparisons(|| a.partial_cmp(&b));
        assert_eq!(r2, Some(Ordering::Less));
        assert_eq!(inner_delta, 1);
        r1
    });
    assert_eq!(ord, Ordering::Less);
    assert_eq!(delta, 2);
    assert_eq!(CopyMeasuredKey::<u64>::comparisons(), 2);
    assert_ne!(a, b);
    assert_eq!(CopyMeasuredKey::<u64>::eq_calls(), 1);
    assert_eq!(CopyMeasuredKey::<u64>::comparisons(), 2);
    let hasher = RandomState::new();
    assert_eq!(hasher.hash_one(a), hasher.hash_one(10_u64));

    // Separate OS thread has an independent thread-local counter.
    let child_count = std::thread::spawn(|| {
        CopyMeasuredKey::<u64>::reset_all();
        let x = CopyMeasuredKey::new(1_u64);
        let y = CopyMeasuredKey::new(2_u64);
        let _ = x.cmp(&y);
        CopyMeasuredKey::<u64>::comparisons()
    })
    .join()
    .expect("child thread completes");
    assert_eq!(child_count, 1);
    assert_eq!(CopyMeasuredKey::<u64>::comparisons(), 2);
}
