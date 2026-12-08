//! Allocation checks for point queries on frozen disjoint intervals.
#![cfg(feature = "interval")]
#![forbid(unsafe_code)]

use core::hint::black_box;
use frost::interval::{FrozenIntervalMap, FrozenIntervalSet};
use frost::prelude::BatchContains;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn check_batch(collection: &impl BatchContains<u32>, queries: &[u32; 5]) {
    let refs = queries.each_ref();
    let mut out = [false; 5];
    let expected = [true, false, true, true, false];
    collection.contains_batch(queries, &mut out);
    assert_eq!(out, expected);
    out.fill(false);
    collection.contains_ref_batch(&refs, &mut out);
    assert_eq!(out, expected);
    assert_eq!(collection.count_present(queries), 3);
    assert_eq!(collection.count_ref_present(&refs), 3);
}

// One test owns the process-wide allocator counters throughout the measurement.
#[test]
fn frozen_interval_queries_allocate_nothing() {
    let control = Region::new(GLOBAL);
    let mut buffer = Vec::<u8>::with_capacity(black_box(1));
    buffer.push(1);
    black_box(&buffer);
    buffer.reserve_exact(black_box(127));
    black_box(&buffer);
    let measured = control.change();
    assert!(measured.allocations > 0 && measured.reallocations > 0);

    let set = FrozenIntervalSet::from_iter([2..5, 8..10]);
    let map = FrozenIntervalMap::from_entries([(2..5, 10), (8..10, 20)]);
    let queries = [8, 7, 2, 8, 10];
    for _ in 0..50 {
        let region = Region::new(GLOBAL);
        assert!(set.contains(black_box(&2)));
        assert!(!set.contains(black_box(&5)));
        assert!(map.contains(black_box(&9)));
        assert!(!map.contains(black_box(&10)));
        assert_eq!(map.get(black_box(&4)), Some(&10));
        assert_eq!(map.get(black_box(&7)), None);
        check_batch(&set, black_box(&queries));
        check_batch(&map, black_box(&queries));
        let delta = region.change();
        assert_eq!(
            (
                delta.allocations,
                delta.reallocations,
                delta.bytes_allocated
            ),
            (0, 0, 0)
        );
    }
}
