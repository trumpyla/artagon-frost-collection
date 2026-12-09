//! Zero-allocation prefix queries on `FrozenPrefixSet` and `FrozenPrefixMap`.
//!
//! Uses `harness = false` so the process-wide `stats_alloc` allocator never
//! observes background allocations from the `libtest` dispatcher. Every hot
//! path runs once to warm up and then 50 times under measurement; each run
//! must report zero allocations, zero reallocations and zero bytes. A fresh
//! allocation and a reallocation are positive controls.
//!
//! Inventory: `contains`, `get`, `longest_prefix`, `longest_prefix_entry`,
//! `common_prefixes`, `common_prefix_entries`, `prefix_count`,
//! `values_with_prefix`, batch `contains_ref_batch` / `get_ref_batch`,
//! `keys_set()`, and `for_each_key_with_prefix` with a buffer of
//! `max_key_len()` capacity. `iter`, `keys_with_prefix` and `select` rebuild
//! owned keys and are not measured.
#![forbid(unsafe_code)]

use core::hint::black_box;
use frost_core::read::{BatchContains, BatchValueRef};
use frost_test_support::exotic_workloads::{binary_edge_prefix_corpus, hierarchical_urn_8k};
use frost_trie::{FrozenPrefixMap, FrozenPrefixSet};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const CALIBRATION_RUNS: usize = 50;

fn assert_zero_alloc<T>(name: &str, mut f: impl FnMut() -> T) -> usize {
    let _ = black_box(f());
    for run in 0..CALIBRATION_RUNS {
        let region = Region::new(GLOBAL);
        let result = black_box(f());
        let delta: Stats = region.change();
        drop(result);
        assert_eq!(delta.allocations, 0, "{name} run {run}: {delta:?}");
        assert_eq!(delta.reallocations, 0, "{name} run {run}: {delta:?}");
        assert_eq!(delta.bytes_allocated, 0, "{name} run {run}: {delta:?}");
    }
    1
}

fn positive_controls() {
    let region = Region::new(GLOBAL);
    let fresh = black_box(Vec::<u8>::with_capacity(64));
    let delta = region.change();
    drop(fresh);
    assert!(
        delta.allocations >= 1,
        "fresh allocation not observed: {delta:?}"
    );

    let mut grow = black_box(Vec::<u8>::with_capacity(1));
    let region = Region::new(GLOBAL);
    grow.extend_from_slice(black_box(&[0_u8; 256]));
    let delta = region.change();
    drop(grow);
    assert!(
        delta.reallocations >= 1,
        "reallocation not observed: {delta:?}"
    );
}

/// Minimal libtest-compatible CLI handling for this `harness = false` binary,
/// so `cargo nextest` (`--list --format terse`, `--ignored`, `--exact`,
/// `--skip`) and `cargo test` (no arguments, or `--nocapture`) both run
/// without libtest threads under the instrumented `#[global_allocator]`.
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
    if !should_run("zero_alloc") {
        return;
    }
    positive_controls();
    let corpus = hierarchical_urn_8k();
    let set = FrozenPrefixSet::try_from_sorted_unique(corpus.keys.clone()).unwrap();
    let map: FrozenPrefixMap<String, u32> = corpus.keys.iter().cloned().zip(0..).collect();
    let present = corpus.present_queries[0].as_str();
    let absent = corpus.absent_queries[0].as_str();
    let ancestor = corpus.ancestor_probes[1].0.as_str();
    let prefix = corpus.prefix_probes[3].0.as_str();
    let batch: Vec<&str> = corpus
        .present_queries
        .iter()
        .take(64)
        .map(String::as_str)
        .collect();
    let mut flags = vec![false; batch.len()];
    let mut values = vec![None; batch.len()];
    let mut buf = Vec::with_capacity(set.max_key_len());

    let mut measured = 0;
    measured += assert_zero_alloc("set.contains hit", || set.contains(present));
    measured += assert_zero_alloc("set.contains miss", || set.contains(absent));
    measured += assert_zero_alloc("set.longest_prefix", || set.longest_prefix(ancestor));
    measured += assert_zero_alloc("set.common_prefixes", || {
        set.common_prefixes(ancestor).count()
    });
    measured += assert_zero_alloc("set.prefix_count", || set.prefix_count(prefix));
    measured += assert_zero_alloc("set.contains_ref_batch", || {
        set.contains_ref_batch(&batch, &mut flags);
        flags[0]
    });
    measured += assert_zero_alloc("set.for_each_key_with_prefix", || {
        let mut total = 0;
        set.for_each_key_with_prefix(prefix, &mut buf, |key| total += key.len());
        total
    });
    measured += assert_zero_alloc("map.get", || map.get(present).copied());
    measured += assert_zero_alloc("map.longest_prefix_entry", || {
        map.longest_prefix_entry(ancestor)
            .map(|(k, v)| (k.len(), *v))
    });
    measured += assert_zero_alloc("map.common_prefix_entries", || {
        map.common_prefix_entries(ancestor).count()
    });
    measured += assert_zero_alloc("map.values_with_prefix", || {
        map.values_with_prefix(prefix).len()
    });
    measured += assert_zero_alloc("map.prefix_count", || map.prefix_count(prefix));
    measured += assert_zero_alloc("map.get_ref_batch", || {
        map.get_ref_batch(&batch, &mut values);
        values[0].copied()
    });
    measured += assert_zero_alloc("map.keys_set", || map.keys_set().len());

    let binary = binary_edge_prefix_corpus();
    let bytes: FrozenPrefixSet<Vec<u8>> = binary.keys.iter().cloned().collect();
    let probe = binary.ancestor_probes[0].0.as_slice();
    measured += assert_zero_alloc("bytes.longest_prefix", || {
        bytes.longest_prefix(probe).map(<[u8]>::len)
    });
    measured += assert_zero_alloc("bytes.prefix_count empty", || bytes.prefix_count(&b""[..]));

    println!("zero_alloc: {measured} hot paths x {CALIBRATION_RUNS} runs, 0 allocations");
}
