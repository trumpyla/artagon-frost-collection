//! Zero-allocation point and batch query checks on frozen disjoint intervals
//! using the pinned `stats_alloc` global allocator wrapper under
//! `#![forbid(unsafe_code)]`.
//!
//! Uses `harness = false` so `stats_alloc`'s process-wide `#[global_allocator]`
//! never observes background allocations from `libtest`'s multi-threaded test
//! dispatcher.
//!
//! Run in both debug and `--release`:
//! - `cargo test -p frost-collections --test interval_zero_alloc --all-features --locked`
//! - `cargo test -p frost-collections --test interval_zero_alloc --all-features --release --locked`
#![cfg(feature = "interval")]
#![forbid(unsafe_code)]

use core::hint::black_box;
use frost::interval::{FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree, Interval};
use frost::prelude::BatchContains;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const CALIBRATION_RUNS: usize = 50;

fn assert_zero_alloc<T>(name: &str, mut f: impl FnMut() -> T) {
    // Warm up once before measuring, then assert 50/50 calibrated runs allocate
    // zero bytes with zero allocations and zero reallocations.
    let _ = black_box(f());
    for run in 0..CALIBRATION_RUNS {
        let region = Region::new(GLOBAL);
        let result = black_box(f());
        let delta: Stats = region.change();
        drop(result);
        assert_eq!(
            delta.allocations, 0,
            "{name} run {run}: unexpected allocation(s): {delta:?}"
        );
        assert_eq!(
            delta.reallocations, 0,
            "{name} run {run}: unexpected reallocation(s): {delta:?}"
        );
        assert_eq!(
            delta.bytes_allocated, 0,
            "{name} run {run}: unexpected allocated bytes: {delta:?}"
        );
    }
}

fn verify_positive_alloc_and_realloc_controls() {
    // Positive control 1: fresh heap allocation MUST be detected in both debug
    // and `--release` (guarded by `black_box` against dead-store elimination).
    let fresh_delta = {
        let region = Region::new(GLOBAL);
        let mut buf: Vec<u8> = Vec::with_capacity(black_box(128));
        buf.push(black_box(42));
        let delta = region.change();
        black_box(&buf);
        drop(buf);
        delta
    };
    assert!(
        fresh_delta.allocations >= 1 && fresh_delta.bytes_allocated >= 128,
        "positive fresh-alloc control failed to record allocation: {fresh_delta:?}"
    );

    // Positive control 2: Vec growth reallocation MUST be detected in both
    // debug and `--release`.
    let mut growing: Vec<u64> = Vec::with_capacity(black_box(2));
    growing.push(black_box(1));
    growing.push(black_box(2));
    let realloc_delta = {
        let region = Region::new(GLOBAL);
        for i in 0..64_u64 {
            growing.push(black_box(i));
        }
        let delta = region.change();
        black_box(&growing);
        delta
    };
    drop(growing);
    assert!(
        realloc_delta.reallocations >= 1,
        "positive realloc control failed to record reallocation: {realloc_delta:?}"
    );
}

fn check_batch_sized(collection: &impl BatchContains<u32>, queries: &[u32; 5]) {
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

fn check_batch_erased(collection: &dyn BatchContains<u32>, queries: &[u32; 5]) {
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

fn verify_frozen_interval_queries() {
    let set = FrozenIntervalSet::from_iter([2..5, 8..10]);
    let map = FrozenIntervalMap::from_entries([(2..5, 10), (8..10, 20)]);
    let queries = [8, 7, 2, 8, 10];

    assert_zero_alloc("FrozenIntervalSet/Map scalar contains and get", || {
        assert!(set.contains(black_box(&2)));
        assert!(!set.contains(black_box(&5)));
        assert!(map.contains(black_box(&9)));
        assert!(!map.contains(black_box(&10)));
        assert_eq!(map.get(black_box(&4)), Some(&10));
        assert_eq!(map.get(black_box(&7)), None);
    });

    assert_zero_alloc("FrozenIntervalSet sized BatchContains<u32>", || {
        check_batch_sized(black_box(&set), black_box(&queries));
    });
    assert_zero_alloc("FrozenIntervalMap sized BatchContains<u32>", || {
        check_batch_sized(black_box(&map), black_box(&queries));
    });

    let erased_set: &dyn BatchContains<u32> = &set;
    let erased_map: &dyn BatchContains<u32> = &map;
    assert_zero_alloc("FrozenIntervalSet as &dyn BatchContains<u32>", || {
        check_batch_erased(black_box(erased_set), black_box(&queries));
    });
    assert_zero_alloc("FrozenIntervalMap as &dyn BatchContains<u32>", || {
        check_batch_erased(black_box(erased_map), black_box(&queries));
    });
}

fn verify_frozen_tree_queries() {
    let tree = FrozenIntervalTree::try_from_entries(vec![
        (Interval::closed(1_u32, 8), 1_u32),
        (Interval::closed(3, 5), 2),
        (Interval::closed(9, 11), 4),
    ])
    .unwrap();
    let query = Interval::closed(3, 5);
    // Payload bits identify the complete set of hits, independent of visit order.
    assert_zero_alloc("FrozenIntervalTree::stab", || {
        assert_eq!(
            tree.stab(black_box(&4))
                .map(|entry| entry.value)
                .sum::<u32>(),
            3
        );
    });
    assert_zero_alloc("FrozenIntervalTree::overlapping", || {
        assert_eq!(
            tree.overlapping(black_box(&query))
                .map(|entry| entry.value)
                .sum::<u32>(),
            3
        );
    });
    assert_zero_alloc("FrozenIntervalTree::contained_in", || {
        assert_eq!(
            tree.contained_in(black_box(&query))
                .map(|entry| entry.value)
                .sum::<u32>(),
            2
        );
    });
    assert_zero_alloc("FrozenIntervalTree::containing", || {
        assert_eq!(
            tree.containing(black_box(&query))
                .map(|entry| entry.value)
                .sum::<u32>(),
            3
        );
    });
}

fn main() {
    verify_positive_alloc_and_realloc_controls();
    verify_frozen_interval_queries();
    verify_frozen_tree_queries();
}
