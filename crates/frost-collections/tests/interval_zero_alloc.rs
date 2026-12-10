//! Zero-allocation point and batch query checks on frozen disjoint intervals
//! using the pinned `stats_alloc` global allocator wrapper under
//! `#![forbid(unsafe_code)]`.
//!
//! Uses `harness = false` so `stats_alloc`'s process-wide `#[global_allocator]`
//! never observes background allocations from `libtest`'s multi-threaded test
//! dispatcher.
//!
//! Every hot path runs once to warm up and then 50 times under measurement;
//! each measured run must report zero allocations and, separately, zero
//! reallocations. Inventory: disjoint `FrozenIntervalSet` / `FrozenIntervalMap`
//! scalar and batch reads (sized and `dyn`), the `FrozenIntervalTree` entry
//! iterator, its four query iterators (`stab`, `overlapping`, `contained_in`,
//! `containing`) and Allen `relate` over their matches, and, with `int-set`,
//! reads of an interval set bridged from a `FrozenIntSet`. The bridge
//! conversion and `depth()` materialize and are not measured.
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

/// Hot paths that passed all calibrated runs, for the closing summary line.
static MEASURED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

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
    MEASURED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    assert_eq!(
        realloc_delta.allocations, 0,
        "growing an existing buffer reallocates without a fresh allocation: {realloc_delta:?}"
    );

    verify_harness_rejects_allocating_queries();
}

/// The measured assertion itself must fail for a query that allocates and,
/// separately, for a query that only reallocates.
fn verify_harness_rejects_allocating_queries() {
    use std::cell::RefCell;
    use std::panic::{AssertUnwindSafe, catch_unwind, set_hook, take_hook};

    fn failure(run: impl FnOnce()) -> String {
        let outcome = catch_unwind(AssertUnwindSafe(run));
        let payload = outcome.expect_err("the zero-allocation assertion must fail");
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            })
            .unwrap_or_default()
    }

    let hook = take_hook();
    set_hook(Box::new(|_| {}));
    let fresh =
        failure(|| assert_zero_alloc("fresh-allocation control", || Box::new(black_box(7_u64))));
    let buffer = RefCell::new(vec![black_box(1_u64)]);
    let grown = failure(|| {
        assert_zero_alloc("reallocation control", || {
            let mut buffer = buffer.borrow_mut();
            let additional = buffer.capacity();
            buffer.reserve_exact(additional);
        });
    });
    set_hook(hook);
    assert!(fresh.contains("unexpected allocation"), "{fresh}");
    assert!(grown.contains("unexpected reallocation"), "{grown}");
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
    assert_zero_alloc("FrozenIntervalTree::entries fwd+rev, len, height", || {
        let tree = black_box(&tree);
        assert_eq!(tree.entries().map(|entry| *entry.value).sum::<u32>(), 7);
        assert_eq!(
            tree.entries().rev().map(|entry| *entry.value).next(),
            Some(4)
        );
        assert_eq!((tree.len(), tree.is_empty()), (3, false));
        assert!(tree.height() >= 1);
    });
    assert_zero_alloc("FrozenIntervalTree matches with Allen relate", || {
        let query = black_box(&query);
        let related = tree
            .overlapping(query)
            .filter(|entry| entry.interval.relate(query).is_some())
            .count();
        assert_eq!(related, 2);
        let equal = tree
            .stab(black_box(&4))
            .filter(|entry| entry.interval == query)
            .map(|entry| entry.value)
            .sum::<u32>();
        assert_eq!(equal, 2);
    });

    // Indexed pivot layout (`size_of::<Cut<u128>>() > 16`) must also stay zero-alloc.
    let wide_tree = FrozenIntervalTree::try_from_entries(vec![
        (Interval::closed(1_u128, 8), 1_u32),
        (Interval::closed(3, 5), 2),
        (Interval::closed(9, 11), 4),
    ])
    .unwrap();
    let wide_query = Interval::closed(3_u128, 5);
    assert_zero_alloc("FrozenIntervalTree<u128> indexed layout queries", || {
        assert_eq!(
            wide_tree
                .stab(black_box(&4_u128))
                .map(|entry| entry.value)
                .sum::<u32>(),
            3
        );
        assert_eq!(
            wide_tree
                .overlapping(black_box(&wide_query))
                .map(|entry| entry.value)
                .sum::<u32>(),
            3
        );
        assert_eq!(
            wide_tree
                .contained_in(black_box(&wide_query))
                .map(|entry| entry.value)
                .sum::<u32>(),
            2
        );
        assert_eq!(
            wide_tree
                .containing(black_box(&wide_query))
                .map(|entry| entry.value)
                .sum::<u32>(),
            3
        );
    });
}

/// Reads of a disjoint set bridged from an encoded integer set. The bridge
/// conversion materializes and runs outside the measurement.
#[cfg(feature = "int-set")]
fn verify_bridged_queries() {
    use frost::integer::{FrozenIntSet, IntSetPolicy};

    let encoded = FrozenIntSet::try_from_iter([2_u32, 3, 4, 8, 9], IntSetPolicy::auto()).unwrap();
    let bridged = FrozenIntervalSet::from(&encoded);
    assert_eq!(bridged.interval_count(), 2);
    let queries = [8, 7, 2, 8, 10];
    assert_zero_alloc("FrozenIntervalSet bridged from FrozenIntSet", || {
        assert!(bridged.contains(black_box(&3)));
        assert!(!bridged.contains(black_box(&5)));
        check_batch_sized(black_box(&bridged), black_box(&queries));
        assert!(encoded.contains(black_box(&9)));
    });
}

/// Minimal libtest-compatible CLI handling for `harness = false` test binaries
/// so `cargo nextest` (`--list --format terse`, `--ignored`, `--exact`) and
/// `cargo test` (no arguments) both run cleanly without spawning libtest
/// threads under `#[global_allocator]`.
fn should_run(test_name: &str) -> bool {
    let mut list = false;
    let mut ignored = false;
    let mut exact = false;
    let mut after_double_dash = false;
    let mut filters: Vec<String> = Vec::new();
    let mut skips: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        if after_double_dash {
            filters.push(arg);
            continue;
        }
        if let Some(skip) = arg.strip_prefix("--skip=") {
            skips.push(skip.to_owned());
            continue;
        }
        match arg.as_str() {
            "--" => after_double_dash = true,
            "--list" => list = true,
            "--ignored" => ignored = true,
            "--exact" => exact = true,
            "--skip" => {
                if let Some(skip) = args.next() {
                    skips.push(skip);
                }
            }
            "--format" | "--color" | "--test-threads" | "--logfile" => {
                let _ = args.next();
            }
            flag if flag.starts_with('-') => {}
            _ => filters.push(arg),
        }
    }

    let matches_pattern = |pattern: &str| {
        if exact {
            pattern == test_name
        } else {
            test_name.contains(pattern)
        }
    };
    let selected = !skips.iter().any(|skip| matches_pattern(skip))
        && (filters.is_empty() || filters.iter().any(|filter| matches_pattern(filter)));

    if list {
        if !ignored && selected {
            println!("{test_name}: test");
        }
        return false;
    }
    !ignored && selected
}

fn main() {
    if !should_run("interval_zero_alloc") {
        return;
    }
    verify_positive_alloc_and_realloc_controls();
    verify_frozen_interval_queries();
    verify_frozen_tree_queries();
    #[cfg(feature = "int-set")]
    verify_bridged_queries();
    let measured = MEASURED.load(std::sync::atomic::Ordering::Relaxed);
    println!(
        "interval_zero_alloc: {measured} hot paths x {CALIBRATION_RUNS}/{CALIBRATION_RUNS} runs, \
         0 allocations and 0 reallocations each; fresh-allocation and reallocation controls passed"
    );
}
