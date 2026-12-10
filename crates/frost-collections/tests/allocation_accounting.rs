//! Allocation-accounting harness for normal stored and interval collection
//! families using the pinned `stats_alloc` global allocator wrapper under
//! `#![forbid(unsafe_code)]`.
//!
//! Measures deterministic `(allocations, reallocations, bytes_allocated)` on
//! `build`, `freeze`, `thaw`, and materializing algebra operations at
//! `N = 1,024` (degree 2.5 = 2,560 values for multimaps) using a fixed
//! deterministic `BuildHasher`.
//!
//! Positive controls verify that fresh allocations, reallocations, and budget
//! breaches (count, realloc, and bytes) are detected in both debug and
//! `--release`.
//!
//! Run in both debug and `--release`:
//! - `cargo test --locked -p frost-collections --no-default-features --features std,interval --test allocation_accounting`
//! - `cargo test --locked -p frost-collections --no-default-features --features std,interval --release --test allocation_accounting`
//!
//! CLI flags:
//! - `--list` (libtest/nextest compatible case listing)
//! - `--case <substr>` or positional substring filter (exits 2 if 0 cases match)
//! - `--json` / `--csv` (emit deterministic machine-readable summary)
#![forbid(unsafe_code)]
#![cfg(all(feature = "std", feature = "interval"))]

use core::hash::{BuildHasher, Hasher};
use core::hint::black_box;
use frost::bimap::BimapEngine;
use frost::domain::Interval;
use frost::family::bimap::{
    BimapThaw, HashedBimapSide, MutableHashBimap, MutableOrderedBimap, OrderedBimapSide,
};
use frost::family::{
    FrozenHashBag, FrozenHashMap, FrozenHashMultimap, FrozenHashSet, FrozenHashSetMultimap,
    FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, MutableHashBag, MutableHashMap, MutableHashMultimap, MutableHashSet,
    MutableOrderedBag, MutableOrderedMap, MutableOrderedMultimap,
};
use frost::interval::{FrozenIntervalSet, FrozenIntervalTree};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, set_hook, take_hook};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SUITE_NAME: &str = "allocation_accounting";
const N: usize = 1_024;
const MULTIMAP_VALUES: usize = 2_560;

/// Deterministic pure-safe 64-bit FNV-1a hasher so hash-table allocation
/// counts and bucket byte totals are reproducible across runs and profiles.
#[derive(Clone, Copy, Debug, Default)]
struct FixedFnvBuildHasher;

struct FixedFnvHasher(u64);

impl Hasher for FixedFnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

impl BuildHasher for FixedFnvBuildHasher {
    type Hasher = FixedFnvHasher;

    fn build_hasher(&self) -> Self::Hasher {
        FixedFnvHasher(0xcbf2_9ce4_8422_2325)
    }
}

#[derive(Clone, Copy, Debug)]
struct AllocBudget {
    allocs: usize,
    reallocs: usize,
    bytes: usize,
}

#[derive(Clone, Debug)]
struct CaseRecord {
    name: &'static str,
    allocs: usize,
    reallocs: usize,
    bytes: usize,
    budget: AllocBudget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputFormat {
    Human,
    Json,
    Csv,
}

struct CliOptions {
    list: bool,
    ignored: bool,
    exact: bool,
    format: OutputFormat,
    filters: Vec<String>,
    skips: Vec<String>,
}

fn parse_cli() -> CliOptions {
    let mut opts = CliOptions {
        list: false,
        ignored: false,
        exact: false,
        format: OutputFormat::Human,
        filters: Vec::new(),
        skips: Vec::new(),
    };
    let mut after_double_dash = false;
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        if after_double_dash {
            opts.filters.push(arg);
            continue;
        }
        if let Some(skip) = arg.strip_prefix("--skip=") {
            opts.skips.push(skip.to_owned());
            continue;
        }
        if let Some(case) = arg.strip_prefix("--case=") {
            opts.filters.push(case.to_owned());
            continue;
        }
        match arg.as_str() {
            "--" => after_double_dash = true,
            "--list" => opts.list = true,
            "--ignored" => opts.ignored = true,
            "--exact" => opts.exact = true,
            "--json" => opts.format = OutputFormat::Json,
            "--csv" => opts.format = OutputFormat::Csv,
            "--case" => {
                if let Some(case) = args.next() {
                    opts.filters.push(case);
                }
            }
            "--skip" => {
                if let Some(skip) = args.next() {
                    opts.skips.push(skip);
                }
            }
            "--format" | "--color" | "--test-threads" | "--logfile" => {
                let _ = args.next();
            }
            flag if flag.starts_with('-') => {}
            _ => opts.filters.push(arg),
        }
    }
    opts
}

fn case_selected(name: &str, opts: &CliOptions) -> bool {
    let matches_pat = |pat: &str| {
        if pat == SUITE_NAME {
            return true;
        }
        if opts.exact {
            pat == name
        } else {
            name.contains(pat)
        }
    };
    let skipped = opts.skips.iter().any(|s| matches_pat(s));
    if skipped {
        return false;
    }
    opts.filters.is_empty() || opts.filters.iter().any(|f| matches_pat(f))
}

fn measure_once<T>(f: impl FnOnce() -> T) -> Stats {
    let region = Region::new(GLOBAL);
    let output = black_box(f());
    let delta = region.change();
    drop(output);
    delta
}

fn assert_alloc_budget(name: &str, delta: Stats, budget: AllocBudget) {
    assert!(
        delta.allocations <= budget.allocs,
        "{name}: allocation budget exceeded: observed {} > max {} ({delta:?})",
        delta.allocations,
        budget.allocs
    );
    assert!(
        delta.reallocations <= budget.reallocs,
        "{name}: reallocation budget exceeded: observed {} > max {} ({delta:?})",
        delta.reallocations,
        budget.reallocs
    );
    assert!(
        delta.bytes_allocated <= budget.bytes,
        "{name}: byte budget exceeded: observed {} > max {} ({delta:?})",
        delta.bytes_allocated,
        budget.bytes
    );
}

fn expect_budget_panic(f: impl FnOnce()) -> String {
    let err = catch_unwind(AssertUnwindSafe(f)).expect_err("budget breach must panic");
    err.downcast_ref::<String>()
        .cloned()
        .or_else(|| err.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

fn verify_positive_controls() {
    // Control 1: fresh heap allocation detected.
    let fresh_delta = {
        let region = Region::new(GLOBAL);
        let mut buf: Vec<u8> = Vec::with_capacity(black_box(128));
        buf.push(black_box(7));
        let delta = region.change();
        black_box(&buf);
        drop(buf);
        delta
    };
    assert!(
        fresh_delta.allocations >= 1 && fresh_delta.bytes_allocated >= 128,
        "positive fresh-alloc control failed: {fresh_delta:?}"
    );

    // Control 2: Vec growth reallocation detected with 0 fresh allocations.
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
        realloc_delta.reallocations >= 1 && realloc_delta.allocations == 0,
        "positive realloc control failed: {realloc_delta:?}"
    );

    // Control 3: assert_alloc_budget rejects alloc, realloc, and byte breaches.
    let hook = take_hook();
    set_hook(Box::new(|_| {}));

    let alloc_msg = expect_budget_panic(|| {
        let d = measure_once(|| vec![black_box(1_u64); 8]);
        assert_alloc_budget(
            "ctrl.alloc_breach",
            d,
            AllocBudget {
                allocs: 0,
                reallocs: 16,
                bytes: 1 << 20,
            },
        );
    });

    let buf = RefCell::new(vec![black_box(1_u64)]);
    let realloc_msg = expect_budget_panic(|| {
        let d = measure_once(|| {
            let mut b = buf.borrow_mut();
            let extra = b.capacity();
            b.reserve_exact(extra);
        });
        assert_alloc_budget(
            "ctrl.realloc_breach",
            d,
            AllocBudget {
                allocs: 16,
                reallocs: 0,
                bytes: 1 << 20,
            },
        );
    });

    let byte_msg = expect_budget_panic(|| {
        let d = measure_once(|| vec![black_box(1_u64); 64]);
        assert_alloc_budget(
            "ctrl.byte_breach",
            d,
            AllocBudget {
                allocs: 16,
                reallocs: 16,
                bytes: 64,
            },
        );
    });

    set_hook(hook);

    assert!(
        alloc_msg.contains("allocation budget exceeded"),
        "{alloc_msg}"
    );
    assert!(
        realloc_msg.contains("reallocation budget exceeded"),
        "{realloc_msg}"
    );
    assert!(byte_msg.contains("byte budget exceeded"), "{byte_msg}");
}

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn make_kv_pairs(n: usize) -> Vec<(u64, u64)> {
    (0..n)
        .map(|i| {
            let k = mix64(i as u64 + 1);
            (k, (i as u64).wrapping_mul(3) ^ 0x55aa)
        })
        .collect()
}

fn make_multimap_pairs() -> Vec<(u64, u64)> {
    (0..MULTIMAP_VALUES)
        .map(|i| {
            let k = mix64((i % N) as u64 + 101);
            (k, mix64(i as u64 + 9_001))
        })
        .collect()
}

fn make_counts(n: usize, offset: u64) -> Vec<(u64, u64)> {
    (0..n)
        .map(|i| (mix64(i as u64 + offset), ((i % 7) + 1) as u64))
        .collect()
}

fn make_bimap_pairs(n: usize) -> Vec<(u64, u64)> {
    (0..n)
        .map(|i| {
            let l = mix64(i as u64 + 17);
            let r = mix64(i as u64 + 100_017);
            (l, r)
        })
        .collect()
}

fn make_overlapping_intervals(n: usize) -> Vec<(Interval<u64>, u64)> {
    (0..n)
        .map(|i| {
            let lo = (i as u64).wrapping_mul(17) % 2_000;
            let width = ((i as u64 % 64) + 1) * 5;
            (Interval::closed(lo, lo + width), i as u64)
        })
        .collect()
}

fn make_disjoint_intervals(n: usize, shift: u64) -> Vec<Interval<u64>> {
    (0..n)
        .map(|i| {
            let base = (i as u64) * 10 + shift;
            Interval::closed_open(base, base + 4)
        })
        .collect()
}

struct CaseSpec {
    name: &'static str,
    budget: AllocBudget,
    run: fn() -> Stats,
}

const fn budget(allocs: usize, reallocs: usize, bytes: usize) -> AllocBudget {
    AllocBudget {
        allocs,
        reallocs,
        bytes,
    }
}

fn case_build_hash_multimap() -> Stats {
    let pairs = make_multimap_pairs();
    measure_once(|| FrozenHashMultimap::from_iter_with_hasher(pairs, FixedFnvBuildHasher))
}

fn case_build_hash_set_multimap() -> Stats {
    let pairs = make_multimap_pairs();
    measure_once(|| FrozenHashSetMultimap::from_iter_with_hasher(pairs, FixedFnvBuildHasher))
}

fn case_build_ordered_multimap() -> Stats {
    let pairs = make_multimap_pairs();
    measure_once(|| FrozenOrderedMultimap::from_iter(pairs))
}

fn case_build_ordered_map() -> Stats {
    let pairs = make_kv_pairs(N);
    measure_once(|| FrozenOrderedMap::from_iter(pairs))
}

fn case_build_ordered_bag() -> Stats {
    let counts = make_counts(N, 1);
    measure_once(|| FrozenOrderedBag::try_from_counts(counts).unwrap())
}

fn case_build_hash_bag() -> Stats {
    let counts = make_counts(N, 1);
    measure_once(|| {
        FrozenHashBag::try_from_counts_with_hasher(counts, FixedFnvBuildHasher).unwrap()
    })
}

fn case_build_ordered_bimap() -> Stats {
    let pairs = make_bimap_pairs(N);
    measure_once(|| {
        BimapEngine::<OrderedBimapSide<u64>, OrderedBimapSide<u64>>::try_from_pairs(pairs).unwrap()
    })
}

fn case_build_interval_tree() -> Stats {
    let entries = make_overlapping_intervals(N);
    measure_once(|| FrozenIntervalTree::try_from_entries(entries).unwrap())
}

fn case_freeze_hash_set() -> Stats {
    let mut m = MutableHashSet::with_hasher(FixedFnvBuildHasher);
    for i in 0..N {
        m.insert(mix64(i as u64 + 1));
    }
    measure_once(|| m.freeze())
}

fn case_freeze_hash_map() -> Stats {
    let mut m = MutableHashMap::with_hasher(FixedFnvBuildHasher);
    for (k, v) in make_kv_pairs(N) {
        m.insert(k, v);
    }
    measure_once(|| m.freeze())
}

fn case_freeze_hash_bag() -> Stats {
    let m = MutableHashBag::try_from_counts_with_hasher(make_counts(N, 1), FixedFnvBuildHasher)
        .unwrap();
    measure_once(|| m.freeze())
}

fn case_mutate_ordered_bimap_ascending() -> Stats {
    let mut m = MutableOrderedBimap::new();
    measure_once(|| {
        for i in 0..N as u64 {
            m.try_insert(i * 2, i * 3).unwrap();
        }
        m
    })
}

fn case_freeze_ordered_bimap() -> Stats {
    let mut m = MutableOrderedBimap::new();
    for (l, r) in make_bimap_pairs(N) {
        m.try_insert(l, r).unwrap();
    }
    measure_once(|| m.freeze())
}

fn case_freeze_hash_bimap() -> Stats {
    let mut m = MutableHashBimap::with_hashers(FixedFnvBuildHasher, FixedFnvBuildHasher);
    for (l, r) in make_bimap_pairs(N) {
        m.try_insert(l, r).unwrap();
    }
    measure_once(|| m.freeze())
}

fn case_freeze_hash_multimap() -> Stats {
    let mut m = MutableHashMultimap::with_hasher(FixedFnvBuildHasher);
    for (k, v) in make_multimap_pairs() {
        m.insert(k, v);
    }
    measure_once(|| m.freeze())
}

fn case_freeze_ordered_map() -> Stats {
    let m: MutableOrderedMap<u64, u64> = make_kv_pairs(N).into_iter().collect();
    measure_once(|| m.freeze())
}

fn case_freeze_ordered_bag() -> Stats {
    let m = MutableOrderedBag::try_from_counts(make_counts(N, 1)).unwrap();
    measure_once(|| m.freeze())
}

fn case_freeze_ordered_multimap() -> Stats {
    let m: MutableOrderedMultimap<u64, u64> = make_multimap_pairs().into_iter().collect();
    measure_once(|| m.freeze())
}

fn case_thaw_hash_set() -> Stats {
    let keys: Vec<u64> = (0..N).map(|i| mix64(i as u64 + 1)).collect();
    let frozen = FrozenHashSet::from_iter_with_hasher(keys, FixedFnvBuildHasher);
    measure_once(|| frozen.thaw())
}

fn case_thaw_hash_map() -> Stats {
    let frozen = FrozenHashMap::from_iter_with_hasher(make_kv_pairs(N), FixedFnvBuildHasher);
    measure_once(|| frozen.thaw())
}

fn case_thaw_hash_bag() -> Stats {
    let frozen =
        FrozenHashBag::try_from_counts_with_hasher(make_counts(N, 1), FixedFnvBuildHasher).unwrap();
    measure_once(|| frozen.thaw())
}

fn case_thaw_hash_multimap() -> Stats {
    let frozen =
        FrozenHashMultimap::from_iter_with_hasher(make_multimap_pairs(), FixedFnvBuildHasher);
    measure_once(|| frozen.thaw())
}

fn case_thaw_ordered_bimap() -> Stats {
    let frozen = BimapEngine::<OrderedBimapSide<u64>, OrderedBimapSide<u64>>::try_from_pairs(
        make_bimap_pairs(N),
    )
    .unwrap();
    measure_once(|| frozen.thaw())
}

fn case_thaw_hash_bimap() -> Stats {
    let mut m = MutableHashBimap::with_hashers(FixedFnvBuildHasher, FixedFnvBuildHasher);
    for (l, r) in make_bimap_pairs(N) {
        m.try_insert(l, r).unwrap();
    }
    let frozen: BimapEngine<
        HashedBimapSide<u64, FixedFnvBuildHasher>,
        HashedBimapSide<u64, FixedFnvBuildHasher>,
    > = m.freeze();
    measure_once(|| frozen.thaw())
}

fn case_thaw_ordered_map() -> Stats {
    let frozen = FrozenOrderedMap::from_iter(make_kv_pairs(N));
    measure_once(|| frozen.thaw())
}

fn case_thaw_ordered_bag() -> Stats {
    let frozen = FrozenOrderedBag::try_from_counts(make_counts(N, 1)).unwrap();
    measure_once(|| frozen.thaw())
}

fn case_thaw_ordered_multimap() -> Stats {
    let frozen = FrozenOrderedMultimap::from_iter(make_multimap_pairs());
    measure_once(|| frozen.thaw())
}

fn case_algebra_ordered_set_union() -> Stats {
    let a: FrozenOrderedSet<u64> = (0..N as u64).map(|i| i * 2).collect();
    let b: FrozenOrderedSet<u64> = (0..N as u64).map(|i| i * 2 + 1).collect();
    measure_once(|| a.union(&b).copied().collect::<FrozenOrderedSet<u64>>())
}

fn case_algebra_ordered_set_intersection() -> Stats {
    let a: FrozenOrderedSet<u64> = (0..N as u64).collect();
    let b: FrozenOrderedSet<u64> = ((N as u64 / 2)..(N as u64 + N as u64 / 2)).collect();
    measure_once(|| {
        a.intersection(&b)
            .copied()
            .collect::<FrozenOrderedSet<u64>>()
    })
}

fn case_algebra_ordered_set_difference() -> Stats {
    let a: FrozenOrderedSet<u64> = (0..N as u64).collect();
    let b: FrozenOrderedSet<u64> = ((N as u64 / 2)..(N as u64 + N as u64 / 2)).collect();
    measure_once(|| a.difference(&b).copied().collect::<FrozenOrderedSet<u64>>())
}

fn case_algebra_ordered_bag_sum() -> Stats {
    let a = FrozenOrderedBag::try_from_counts(make_counts(N, 1)).unwrap();
    let b = FrozenOrderedBag::try_from_counts(make_counts(N, (N / 2) as u64)).unwrap();
    measure_once(|| a.sum(&b).unwrap())
}

fn case_algebra_ordered_bag_intersection() -> Stats {
    let a = FrozenOrderedBag::try_from_counts(make_counts(N, 1)).unwrap();
    let b = FrozenOrderedBag::try_from_counts(make_counts(N, (N / 2) as u64)).unwrap();
    measure_once(|| a.intersection(&b).unwrap())
}

fn case_algebra_ordered_bag_difference() -> Stats {
    let a = FrozenOrderedBag::try_from_counts(make_counts(N, 1)).unwrap();
    let b = FrozenOrderedBag::try_from_counts(make_counts(N, (N / 2) as u64)).unwrap();
    measure_once(|| a.difference(&b).unwrap())
}

fn case_algebra_hash_bag_sum() -> Stats {
    let a =
        FrozenHashBag::try_from_counts_with_hasher(make_counts(N, 1), FixedFnvBuildHasher).unwrap();
    let b = FrozenHashBag::try_from_counts_with_hasher(
        make_counts(N, (N / 2) as u64),
        FixedFnvBuildHasher,
    )
    .unwrap();
    measure_once(|| a.sum(&b).unwrap())
}

fn case_algebra_hash_bag_intersection() -> Stats {
    let a =
        FrozenHashBag::try_from_counts_with_hasher(make_counts(N, 1), FixedFnvBuildHasher).unwrap();
    let b = FrozenHashBag::try_from_counts_with_hasher(
        make_counts(N, (N / 2) as u64),
        FixedFnvBuildHasher,
    )
    .unwrap();
    measure_once(|| a.intersection(&b).unwrap())
}

fn case_algebra_hash_bag_difference() -> Stats {
    let a =
        FrozenHashBag::try_from_counts_with_hasher(make_counts(N, 1), FixedFnvBuildHasher).unwrap();
    let b = FrozenHashBag::try_from_counts_with_hasher(
        make_counts(N, (N / 2) as u64),
        FixedFnvBuildHasher,
    )
    .unwrap();
    measure_once(|| a.difference(&b).unwrap())
}

fn case_algebra_ordered_set_multimap_compose() -> Stats {
    let left_pairs: Vec<(u64, u64)> = (0..N as u64)
        .flat_map(|k| [(k, k % 512), (k, (k + 1) % 512)])
        .collect();
    let right_pairs: Vec<(u64, u64)> = (0..512_u64)
        .flat_map(|k| [(k, k * 3), (k, k * 3 + 1)])
        .collect();
    let left = FrozenOrderedSetMultimap::from_iter(left_pairs);
    let right = FrozenOrderedSetMultimap::from_iter(right_pairs);
    measure_once(|| left.compose(&right))
}

fn case_algebra_hash_set_multimap_compose() -> Stats {
    let left_pairs: Vec<(u64, u64)> = (0..N as u64)
        .flat_map(|k| [(k, k % 512), (k, (k + 1) % 512)])
        .collect();
    let right_pairs: Vec<(u64, u64)> = (0..512_u64)
        .flat_map(|k| [(k, k * 3), (k, k * 3 + 1)])
        .collect();
    let left = FrozenHashSetMultimap::from_iter_with_hasher(left_pairs, FixedFnvBuildHasher);
    let right = FrozenHashSetMultimap::from_iter_with_hasher(right_pairs, FixedFnvBuildHasher);
    measure_once(|| left.compose(&right))
}

fn case_algebra_interval_tree_depth() -> Stats {
    let tree = FrozenIntervalTree::try_from_entries(make_overlapping_intervals(N)).unwrap();
    measure_once(|| tree.depth())
}

fn case_algebra_interval_set_union() -> Stats {
    let a = FrozenIntervalSet::from_intervals(make_disjoint_intervals(N, 0));
    let b = FrozenIntervalSet::from_intervals(make_disjoint_intervals(N, 5));
    measure_once(|| a.union(&b))
}

// Iteration-0 baseline-plus-small-headroom ceilings measured identically in
// debug and `--release` on PERF_COMMON_BASE_SHA (tightened as Phase 2 lands).
const CASES: &[CaseSpec] = &[
    // Post H-N1+H-N2a: (4, 0, 86_024) [Iter-0: (1037, 8, 155_668)]
    CaseSpec {
        name: "build.hash_multimap",
        budget: budget(6, 0, 104_000),
        run: case_build_hash_multimap,
    },
    // Post H-N1+H-N2a: (4, 0, 86_024) [Iter-0: (1037, 8, 155_668)]
    CaseSpec {
        name: "build.hash_set_multimap",
        budget: budget(6, 0, 104_000),
        run: case_build_hash_set_multimap,
    },
    // Post H-N7: (4, 0, 77_832) [Iter-0: (4, 19, 86_016)]
    CaseSpec {
        name: "build.ordered_multimap",
        budget: budget(6, 0, 86_016),
        run: case_build_ordered_multimap,
    },
    // Iter-0: (1, 0, 16_384)
    CaseSpec {
        name: "build.ordered_map",
        budget: budget(3, 0, 24_576),
        run: case_build_ordered_map,
    },
    // Iter-0: (1, 0, 16_384)
    CaseSpec {
        name: "build.ordered_bag",
        budget: budget(3, 0, 24_576),
        run: case_build_ordered_bag,
    },
    // Iter-0: (1, 0, 34_824)
    CaseSpec {
        name: "build.hash_bag",
        budget: budget(3, 2, 48_000),
        run: case_build_hash_bag,
    },
    // Post H-N6: (4, 0, 24_576) [Iter-0: (4, 0, 32_768)]
    CaseSpec {
        name: "build.ordered_bimap",
        budget: budget(5, 0, 28_672),
        run: case_build_ordered_bimap,
    },
    // Post H-N6: ascending MutableOrderedBimap keeps Identity (0 rank-index allocs; 2 Vecs grow for keys).
    CaseSpec {
        name: "mutate.ordered_bimap_ascending",
        budget: budget(2, 20, 40_960),
        run: case_mutate_ordered_bimap_ascending,
    },
    // Post H-N5a: (9, 2, 102_400) [Iter-0: (9, 0, 110_592)]
    CaseSpec {
        name: "build.interval_tree",
        budget: budget(11, 2, 116_000),
        run: case_build_interval_tree,
    },
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "freeze.hash_set",
        budget: budget(0, 0, 0),
        run: case_freeze_hash_set,
    },
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "freeze.hash_map",
        budget: budget(0, 0, 0),
        run: case_freeze_hash_map,
    },
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "freeze.hash_bag",
        budget: budget(0, 0, 0),
        run: case_freeze_hash_bag,
    },
    // Post H-N6: (0, 0, 0) [Iter-0: (2, 0, 16_384)]
    CaseSpec {
        name: "freeze.ordered_bimap",
        budget: budget(0, 0, 0),
        run: case_freeze_ordered_bimap,
    },
    // Post H-N6: (0, 0, 0) [Iter-0: (2, 0, 16_384)]
    CaseSpec {
        name: "freeze.hash_bimap",
        budget: budget(0, 0, 0),
        run: case_freeze_hash_bimap,
    },
    // Post H-N1+H-N2a: (1, 0, 20_480) [Iter-0: (2, 0, 28_680)]
    CaseSpec {
        name: "freeze.hash_multimap",
        budget: budget(2, 0, 28_000),
        run: case_freeze_hash_multimap,
    },
    // Iter-0: (1, 0, 16_384)
    CaseSpec {
        name: "freeze.ordered_map",
        budget: budget(3, 0, 24_576),
        run: case_freeze_ordered_map,
    },
    // Iter-0: (1, 0, 16_384)
    CaseSpec {
        name: "freeze.ordered_bag",
        budget: budget(3, 0, 24_576),
        run: case_freeze_ordered_bag,
    },
    // Iter-0: (3, 0, 36_872)
    CaseSpec {
        name: "freeze.ordered_multimap",
        budget: budget(5, 0, 48_000),
        run: case_freeze_ordered_multimap,
    },
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "thaw.hash_set",
        budget: budget(0, 0, 0),
        run: case_thaw_hash_set,
    },
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "thaw.hash_map",
        budget: budget(0, 0, 0),
        run: case_thaw_hash_map,
    },
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "thaw.hash_bag",
        budget: budget(0, 0, 0),
        run: case_thaw_hash_bag,
    },
    // Post H-N1+H-N2a: (513, 0, 36_864) [Iter-0: (1025, 0, 45_056)]
    CaseSpec {
        name: "thaw.hash_multimap",
        budget: budget(540, 0, 48_000),
        run: case_thaw_hash_multimap,
    },
    // Post H-N6: (0, 0, 0) [Iter-0: (1, 0, 16_384)]
    CaseSpec {
        name: "thaw.ordered_bimap",
        budget: budget(0, 0, 0),
        run: case_thaw_ordered_bimap,
    },
    // Post H-N6: (0, 0, 0) [Iter-0: (1, 0, 16_384)]
    CaseSpec {
        name: "thaw.hash_bimap",
        budget: budget(0, 0, 0),
        run: case_thaw_hash_bimap,
    },
    // Iter-0: (96, 0, 35_488)
    CaseSpec {
        name: "thaw.ordered_map",
        budget: budget(112, 2, 48_000),
        run: case_thaw_ordered_map,
    },
    // Iter-0: (96, 0, 35_488)
    CaseSpec {
        name: "thaw.ordered_bag",
        budget: budget(112, 2, 48_000),
        run: case_thaw_ordered_bag,
    },
    // Post H-N8-lite: (609, 0, 113_648) [Iter-0: (1122, 0, 146_416)]
    CaseSpec {
        name: "thaw.ordered_multimap",
        budget: budget(640, 2, 128_000),
        run: case_thaw_ordered_multimap,
    },
    // Iter-0: (2, 2, 32_784)
    CaseSpec {
        name: "algebra.ordered_set_union",
        budget: budget(4, 4, 44_000),
        run: case_algebra_ordered_set_union,
    },
    // Iter-0: (1, 7, 4_096)
    CaseSpec {
        name: "algebra.ordered_set_intersection",
        budget: budget(3, 9, 12_288),
        run: case_algebra_ordered_set_intersection,
    },
    // Iter-0: (1, 7, 4_096)
    CaseSpec {
        name: "algebra.ordered_set_difference",
        budget: budget(3, 9, 12_288),
        run: case_algebra_ordered_set_difference,
    },
    // Post H-N7: (1, 1, 32_768) [Iter-0: (1, 10, 32_768)]
    CaseSpec {
        name: "algebra.ordered_bag_sum",
        budget: budget(2, 2, 36_864),
        run: case_algebra_ordered_bag_sum,
    },
    // Post H-N7: (1, 1, 16_384) [Iter-0: (1, 9, 16_384)]
    CaseSpec {
        name: "algebra.ordered_bag_intersection",
        budget: budget(2, 2, 20_480),
        run: case_algebra_ordered_bag_intersection,
    },
    // Post H-N7: (1, 1, 16_384) [Iter-0: (1, 8, 8_192)]
    CaseSpec {
        name: "algebra.ordered_bag_difference",
        budget: budget(2, 2, 16_384),
        run: case_algebra_ordered_bag_difference,
    },
    // Post H-N7: (1, 0, 69_640) [Iter-0: (10, 0, 69_644)]
    CaseSpec {
        name: "algebra.hash_bag_sum",
        budget: budget(2, 0, 78_000),
        run: case_algebra_hash_bag_sum,
    },
    // Post H-N7: (1, 0, 34_824) [Iter-0: (9, 0, 34_820)]
    CaseSpec {
        name: "algebra.hash_bag_intersection",
        budget: budget(2, 0, 40_000),
        run: case_algebra_hash_bag_intersection,
    },
    // Post H-N7: (1, 0, 34_824) [Iter-0: (9, 0, 34_820)]
    CaseSpec {
        name: "algebra.hash_bag_difference",
        budget: budget(2, 0, 40_000),
        run: case_algebra_hash_bag_difference,
    },
    // Post H-N7: (4, 2, 49_192) [Iter-0: (4, 29, 57_376)]
    CaseSpec {
        name: "algebra.ordered_set_multimap_compose",
        budget: budget(6, 4, 58_000),
        run: case_algebra_ordered_set_multimap_compose,
    },
    // Post H-N7: (5, 2, 84_016) [Iter-0: (5, 29, 92_200)]
    CaseSpec {
        name: "algebra.hash_set_multimap_compose",
        budget: budget(7, 4, 96_000),
        run: case_algebra_hash_set_multimap_compose,
    },
    // Post H-N5a: (2, 0, 78_448) [Iter-0: (2, 18, 114_688)]
    CaseSpec {
        name: "algebra.interval_tree_depth",
        budget: budget(4, 0, 96_000),
        run: case_algebra_interval_tree_depth,
    },
    // Iter-0: (2, 10, 65_528)
    CaseSpec {
        name: "algebra.interval_set_union",
        budget: budget(4, 12, 82_000),
        run: case_algebra_interval_set_union,
    },
];

fn emit_results(records: &[CaseRecord], format: OutputFormat) {
    match format {
        OutputFormat::Csv => {
            println!("case,allocs,reallocs,bytes,max_allocs,max_reallocs,max_bytes");
            for r in records {
                println!(
                    "{},{},{},{},{},{},{}",
                    r.name,
                    r.allocs,
                    r.reallocs,
                    r.bytes,
                    r.budget.allocs,
                    r.budget.reallocs,
                    r.budget.bytes
                );
            }
        }
        OutputFormat::Json => {
            println!("{{\"suite\":\"{SUITE_NAME}\",\"cases\":[");
            for (idx, r) in records.iter().enumerate() {
                let comma = if idx + 1 == records.len() { "" } else { "," };
                println!(
                    "  {{\"case\":\"{}\",\"allocs\":{},\"reallocs\":{},\"bytes\":{},\"max_allocs\":{},\"max_reallocs\":{},\"max_bytes\":{}}}{comma}",
                    r.name,
                    r.allocs,
                    r.reallocs,
                    r.bytes,
                    r.budget.allocs,
                    r.budget.reallocs,
                    r.budget.bytes
                );
            }
            println!("]}}");
        }
        OutputFormat::Human => {
            println!(
                "{SUITE_NAME}: {}/{} cases passed within allocation budgets (fresh, realloc, and breach controls passed)",
                records.len(),
                CASES.len()
            );
        }
    }
}

fn main() {
    let opts = parse_cli();
    let selected: Vec<&CaseSpec> = CASES
        .iter()
        .filter(|spec| case_selected(spec.name, &opts))
        .collect();

    if opts.list {
        if !opts.ignored {
            for spec in &selected {
                println!("{}: test", spec.name);
            }
        }
        return;
    }

    if opts.ignored {
        return;
    }

    if selected.is_empty() {
        eprintln!("error: {SUITE_NAME}: no cases matched filter");
        std::process::exit(2);
    }

    verify_positive_controls();

    let mut records = Vec::with_capacity(selected.len());
    for spec in selected {
        let delta = (spec.run)();
        assert_alloc_budget(spec.name, delta, spec.budget);
        records.push(CaseRecord {
            name: spec.name,
            allocs: delta.allocations,
            reallocs: delta.reallocations,
            bytes: delta.bytes_allocated,
            budget: spec.budget,
        });
    }

    emit_results(&records, opts.format);
}
