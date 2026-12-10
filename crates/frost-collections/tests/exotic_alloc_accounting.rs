//! Allocation-accounting harness for exotic frozen structures (`frost-mphf`,
//! `frost-filter`, `frost-integer::{succinct,integer}`) using the pinned
//! `stats_alloc` global allocator wrapper under `#![forbid(unsafe_code)]`.
//!
//! Covers:
//! - Strict `0/0/0` allocation checks on scalar and 256-element batch queries
//!   across MPHF, static functions, filters, `Prefiltered`, Elias-Fano, and
//!   rank/select bit sets.
//! - Deterministic build and set-operation `(allocations, reallocations,
//!   bytes_allocated)` baselines for MPHF single-attempt, MPHF multi-retry,
//!   non-`Clone` MPHF rejection recovery, peeling filters (`BinaryFuse8/16`,
//!   `Xor8/16`), `FrozenBlockedBloom`, `Prefiltered`, `FrozenRankSelectBitSet`,
//!   `FrozenEliasFanoSet`, and `FrozenIntSet` (`Chunked` & `Dense`).
//!
//! Run in both debug and `--release`:
//! - `cargo test --locked -p frost-collections --no-default-features --features std,mphf,filter,succinct,int-set --test exotic_alloc_accounting`
//! - `cargo test --locked -p frost-collections --no-default-features --features std,mphf,filter,succinct,int-set --release --test exotic_alloc_accounting`
//!
//! CLI flags:
//! - `--list` (libtest/nextest compatible case listing)
//! - `--case <substr>` or positional substring filter (exits 2 if 0 cases match)
//! - `--json` / `--csv` (emit deterministic machine-readable summary)
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "std",
    feature = "mphf",
    feature = "filter",
    feature = "succinct",
    feature = "int-set"
))]

use core::hash::{Hash, Hasher};
use core::hint::black_box;
use frost::family::FrozenOrderedSet;
use frost::filter::{
    BlockedBloomConfig, FilterError, FilterPolicy, FrozenBinaryFuse8, FrozenBinaryFuse16,
    FrozenBlockedBloom, FrozenXor8, FrozenXor16, Prefiltered,
};
use frost::integer::{FrozenIntSet, IntSetPolicy};
use frost::mphf::{FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc, MphfError, MphfPolicy};
use frost::read::{BatchContains, BatchValueRef, MayContain};
use frost::succinct::{FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, set_hook, take_hook};
use std::sync::atomic::{AtomicUsize, Ordering};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SUITE_NAME: &str = "exotic_alloc_accounting";
const BUILD_N: usize = 4_096;
const SUCCINCT_N: usize = 8_192;
const BATCH_N: usize = 256;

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
    explicit_cases: Vec<String>,
    filters: Vec<String>,
    skips: Vec<String>,
}

fn die_usage(msg: &str) -> ! {
    eprintln!("error: {SUITE_NAME}: {msg}");
    std::process::exit(2);
}

fn parse_cli() -> CliOptions {
    let mut opts = CliOptions {
        list: false,
        ignored: false,
        exact: false,
        format: OutputFormat::Human,
        explicit_cases: Vec::new(),
        filters: Vec::new(),
        skips: Vec::new(),
    };
    let mut after_double_dash = false;
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        if after_double_dash {
            if arg.is_empty() {
                die_usage("empty positional filter");
            }
            opts.filters.push(arg);
            continue;
        }
        if let Some(skip) = arg.strip_prefix("--skip=") {
            if skip.is_empty() {
                die_usage("--skip= requires a non-empty value");
            }
            opts.skips.push(skip.to_owned());
            continue;
        }
        if let Some(case) = arg.strip_prefix("--case=") {
            if case.is_empty() {
                die_usage("--case= requires a non-empty value");
            }
            opts.explicit_cases.push(case.to_owned());
            continue;
        }
        if let Some(val) = arg
            .strip_prefix("--format=")
            .or_else(|| arg.strip_prefix("--color="))
            .or_else(|| arg.strip_prefix("--test-threads="))
            .or_else(|| arg.strip_prefix("--logfile="))
        {
            if val.is_empty() {
                die_usage(&format!("empty value for option {arg:?}"));
            }
            continue;
        }
        match arg.as_str() {
            "--" => after_double_dash = true,
            "--list" => opts.list = true,
            "--ignored" => opts.ignored = true,
            "--include-ignored" | "--nocapture" | "--quiet" | "--show-output" => {}
            "--exact" => opts.exact = true,
            "--json" => opts.format = OutputFormat::Json,
            "--csv" => opts.format = OutputFormat::Csv,
            "--case" => {
                let Some(case) = args.next() else {
                    die_usage("--case requires a value");
                };
                if case.is_empty() {
                    die_usage("--case requires a non-empty value");
                }
                opts.explicit_cases.push(case);
            }
            "--skip" => {
                let Some(skip) = args.next() else {
                    die_usage("--skip requires a value");
                };
                if skip.is_empty() {
                    die_usage("--skip requires a non-empty value");
                }
                opts.skips.push(skip);
            }
            "--format" | "--color" | "--test-threads" | "--logfile" => {
                let Some(val) = args.next() else {
                    die_usage(&format!("{arg} requires a value"));
                };
                if val.is_empty() {
                    die_usage(&format!("{arg} requires a non-empty value"));
                }
            }
            flag if flag.starts_with('-') => {
                die_usage(&format!("unknown option {flag:?}"));
            }
            _ => {
                if arg.is_empty() {
                    die_usage("empty positional filter");
                }
                opts.filters.push(arg);
            }
        }
    }
    opts
}

fn pattern_matches(name: &str, pat: &str, exact: bool) -> bool {
    if pat == SUITE_NAME {
        return true;
    }
    if exact {
        pat == name
    } else {
        name.contains(pat)
    }
}

fn case_selected(name: &str, opts: &CliOptions) -> bool {
    let skipped = opts
        .skips
        .iter()
        .any(|s| pattern_matches(name, s, opts.exact));
    if skipped {
        return false;
    }
    if opts.explicit_cases.is_empty() && opts.filters.is_empty() {
        return true;
    }
    opts.explicit_cases
        .iter()
        .chain(opts.filters.iter())
        .any(|f| pattern_matches(name, f, opts.exact))
}

fn validate_explicit_cases(opts: &CliOptions) {
    for pat in &opts.explicit_cases {
        let matched = CASES.iter().any(|spec| {
            let skipped = opts
                .skips
                .iter()
                .any(|s| pattern_matches(spec.name, s, opts.exact));
            !skipped && pattern_matches(spec.name, pat, opts.exact)
        });
        if !matched {
            die_usage(&format!("--case {pat:?} matched no case"));
        }
    }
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
    let fresh_delta = {
        let region = Region::new(GLOBAL);
        let mut buf: Vec<u8> = Vec::with_capacity(black_box(128));
        buf.push(black_box(19));
        let delta = region.change();
        black_box(&buf);
        drop(buf);
        delta
    };
    assert!(
        fresh_delta.allocations >= 1 && fresh_delta.bytes_allocated >= 128,
        "positive fresh-alloc control failed: {fresh_delta:?}"
    );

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

fn make_unique_u64(n: usize) -> Vec<u64> {
    (0..n).map(|i| mix64(i as u64 + 1)).collect()
}

fn make_entries_u64(n: usize) -> Vec<(u64, u64)> {
    (0..n)
        .map(|i| (mix64(i as u64 + 1), (i as u64).wrapping_mul(7) ^ 0xa5a5))
        .collect()
}

fn make_gap16_sorted(n: usize) -> Vec<u64> {
    (0..n).map(|i| (i as u64) * 16 + (i as u64 % 5)).collect()
}

/// Non-`Clone` drop-counted item verifying rejection paths neither drop nor leak.
struct DropCounter {
    id: u64,
    drops: &'static AtomicUsize,
}

impl PartialEq for DropCounter {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for DropCounter {}

impl Hash for DropCounter {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

static REJECT_DROPS: AtomicUsize = AtomicUsize::new(0);

#[allow(
    clippy::too_many_lines,
    reason = "single zero-alloc sweep across every exotic scalar and batch query path"
)]
fn case_exotic_query_batch_zero() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    let entries = make_entries_u64(BUILD_N);
    let mphf_set = FrozenMphfSet::try_from_unique(keys.clone()).unwrap();
    let mphf_map = FrozenMphfMap::try_from_unique_entries(entries.clone()).unwrap();
    let static_fn = FrozenStaticFunc::try_from_entries(entries).unwrap();
    let bloom = FrozenBlockedBloom::try_from_keys(
        keys.clone(),
        BlockedBloomConfig::bits_per_key(10).unwrap(),
    )
    .unwrap();
    let fuse8 = FrozenBinaryFuse8::try_from_keys(keys.clone()).unwrap();
    let fuse16 = FrozenBinaryFuse16::try_from_keys(keys.clone()).unwrap();
    let xor8 = FrozenXor8::try_from_keys(keys.clone()).unwrap();
    let xor16 = FrozenXor16::try_from_keys(keys.clone()).unwrap();
    let ordered_set: FrozenOrderedSet<u64> = keys.iter().copied().collect();
    let prefiltered =
        Prefiltered::try_build_set(ordered_set, FrozenBinaryFuse8::try_from_keys).unwrap();
    let ef_keys = make_gap16_sorted(SUCCINCT_N);
    let ef_entries: Vec<(u64, u64)> = ef_keys.iter().map(|&k| (k, k ^ 0x55)).collect();
    let ef_set = FrozenEliasFanoSet::try_from_sorted_unique(ef_keys.clone()).unwrap();
    let ef_map = FrozenEliasFanoMap::try_from_sorted_unique(ef_entries).unwrap();
    let rs_ones: Vec<usize> = ef_keys
        .iter()
        .map(|&k| usize::try_from(k).unwrap())
        .collect();
    let universe = rs_ones.last().copied().unwrap_or(0) + 64;
    let rs_bits = FrozenRankSelectBitSet::try_from_ones(universe, rs_ones).unwrap();

    // Build 256-query batch (50% hits, 50% misses) and member-only batch for StaticFunc.
    let mut mixed_queries = [0_u64; BATCH_N];
    let mut member_queries = [0_u64; BATCH_N];
    for i in 0..BATCH_N {
        member_queries[i] = keys[i * 7 % BUILD_N];
        mixed_queries[i] = if i % 2 == 0 {
            keys[i * 7 % BUILD_N]
        } else {
            mix64(9_000_000 + i as u64)
        };
    }
    let mixed_refs: [&u64; BATCH_N] = core::array::from_fn(|i| &mixed_queries[i]);
    let member_refs: [&u64; BATCH_N] = core::array::from_fn(|i| &member_queries[i]);
    let mut bool_out = [false; BATCH_N];
    let mut val_out: [Option<&u64>; BATCH_N] = [None; BATCH_N];
    let dummy: u64 = 0;
    let mut sf_out: [&u64; BATCH_N] = [&dummy; BATCH_N];

    // Warm up once before measuring.
    mphf_set.contains_ref_batch(&mixed_refs, &mut bool_out);
    mphf_map.get_ref_batch(&mixed_refs, &mut val_out);
    static_fn.eval_unchecked_member_ref_batch(&member_refs, &mut sf_out);
    bloom.may_contain_ref_batch(&mixed_refs, &mut bool_out);
    fuse8.may_contain_ref_batch(&mixed_refs, &mut bool_out);
    fuse16.may_contain_ref_batch(&mixed_refs, &mut bool_out);
    xor8.may_contain_ref_batch(&mixed_refs, &mut bool_out);
    xor16.may_contain_ref_batch(&mixed_refs, &mut bool_out);
    prefiltered.contains_ref_batch(&mixed_refs, &mut bool_out);

    let region = Region::new(GLOBAL);
    mphf_set.contains_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);
    mphf_map.get_ref_batch(black_box(&mixed_refs), &mut val_out);
    black_box(&val_out);
    static_fn.eval_unchecked_member_ref_batch(black_box(&member_refs), &mut sf_out);
    black_box(&sf_out);
    bloom.may_contain_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);
    fuse8.may_contain_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);
    fuse16.may_contain_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);
    xor8.may_contain_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);
    xor16.may_contain_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);
    prefiltered.contains_ref_batch(black_box(&mixed_refs), &mut bool_out);
    black_box(&bool_out);

    for i in 0..BATCH_N {
        let q = ef_keys[i * 13 % SUCCINCT_N];
        black_box(ef_set.contains(black_box(&q)));
        black_box(ef_set.rank(black_box(&q)));
        black_box(ef_set.select(black_box(i)));
        black_box(ef_set.next_geq(black_box(&(q + 1))));
        black_box(ef_set.prev_leq(black_box(&(q + 1))));
        black_box(ef_map.get(black_box(&q)));
        let pos = usize::try_from(q).unwrap();
        black_box(rs_bits.contains(black_box(pos)));
        black_box(rs_bits.rank1(black_box(pos)));
        black_box(rs_bits.select1(black_box(i)));
        black_box(rs_bits.select0(black_box(i)));
    }
    region.change()
}

fn case_build_mphf_set_single_attempt() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    let policy = MphfPolicy::new().with_max_retries(0);
    measure_once(|| FrozenMphfSet::try_from_unique_with_policy(keys, policy).unwrap())
}

fn case_build_mphf_map_single_attempt() -> Stats {
    let entries = make_entries_u64(BUILD_N);
    let policy = MphfPolicy::new().with_max_retries(0);
    measure_once(|| FrozenMphfMap::try_from_unique_entries_with_policy(entries, policy).unwrap())
}

fn case_build_static_func_single_attempt() -> Stats {
    let entries = make_entries_u64(BUILD_N);
    let policy = MphfPolicy::new().with_max_retries(0);
    measure_once(|| FrozenStaticFunc::try_from_entries_with_policy(entries, policy).unwrap())
}

fn case_build_mphf_multi_retry() -> Stats {
    // Hardcoded deterministic `(seed, max_pilot, exact_retry)` fixture over
    // `make_unique_u64(1_024)`: fails attempts 0..8 (`RetryExhausted { attempts: 8 }`)
    // and succeeds on attempt 8 (9 total attempts) with zero per-attempt scratch growth.
    const PINNED_SEED: u64 = 0x1234_5678_9abc_def0;
    const PINNED_MAX_PILOT: u32 = 384;
    const PINNED_EXACT_RETRY: usize = 8;

    let keys = make_unique_u64(1_024);
    let fail_prev = MphfPolicy::new()
        .with_seed(PINNED_SEED)
        .with_max_pilot(PINNED_MAX_PILOT)
        .with_max_retries(PINNED_EXACT_RETRY - 1);
    let err = FrozenMphfSet::try_from_unique_with_policy(keys.clone(), fail_prev)
        .expect_err("previous attempt must fail");
    assert_eq!(
        err.error,
        MphfError::RetryExhausted {
            attempts: PINNED_EXACT_RETRY,
        }
    );
    let policy = MphfPolicy::new()
        .with_seed(PINNED_SEED)
        .with_max_pilot(PINNED_MAX_PILOT)
        .with_max_retries(PINNED_EXACT_RETRY);
    measure_once(|| FrozenMphfSet::try_from_unique_with_policy(keys, policy).unwrap())
}

fn case_build_mphf_rejection_nodrop() -> Stats {
    REJECT_DROPS.store(0, Ordering::Relaxed);
    let dup_keys: Vec<DropCounter> = (0..128_u64)
        .map(|i| DropCounter {
            id: if i == 99 { 17 } else { i },
            drops: &REJECT_DROPS,
        })
        .collect();
    let retry_keys: Vec<DropCounter> = (0..128_u64)
        .map(|i| DropCounter {
            id: i + 1_000,
            drops: &REJECT_DROPS,
        })
        .collect();
    let impossible = MphfPolicy::new().with_max_pilot(0).with_max_retries(0);

    let region = Region::new(GLOBAL);
    let err_dup = FrozenMphfSet::try_from_unique(dup_keys)
        .err()
        .expect("duplicate key must be rejected");
    assert!(matches!(err_dup.error, MphfError::DuplicateKey { .. }));
    assert_eq!(
        REJECT_DROPS.load(Ordering::Relaxed),
        0,
        "DuplicateKey rejection must not drop any input key"
    );
    let recovered_dup = err_dup.into_input();
    assert_eq!(recovered_dup.len(), 128);

    let err_retry = FrozenMphfSet::try_from_unique_with_policy(retry_keys, impossible)
        .err()
        .expect("zero-pilot policy must exhaust retries");
    assert!(matches!(err_retry.error, MphfError::RetryExhausted { .. }));
    assert_eq!(
        REJECT_DROPS.load(Ordering::Relaxed),
        0,
        "RetryExhausted rejection must not drop any input key"
    );
    let recovered_retry = err_retry.into_input();
    assert_eq!(recovered_retry.len(), 128);

    let delta = region.change();
    assert_eq!(
        delta.bytes_allocated, delta.bytes_deallocated,
        "MPHF rejection recovery leaked temporary bytes: {delta:?}"
    );
    drop(recovered_dup);
    drop(recovered_retry);
    assert_eq!(REJECT_DROPS.load(Ordering::Relaxed), 256);
    delta
}

fn case_build_binary_fuse8() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    measure_once(|| FrozenBinaryFuse8::try_from_keys(keys).unwrap())
}

fn case_build_binary_fuse16() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    measure_once(|| FrozenBinaryFuse16::try_from_keys(keys).unwrap())
}

fn case_build_xor8() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    measure_once(|| FrozenXor8::try_from_keys(keys).unwrap())
}

fn case_build_xor8_retry_reuse() -> Stats {
    // Production-path retry proof: `0..100_u64` with `seed = 0` leaves a 2-core
    // on attempt 0 (`RetryExhausted { attempts: 1 }` with `max_retries = 0`) and
    // succeeds on attempt 1 (`max_retries = 1`) through `Core::build`.
    let keys: Vec<u64> = (0..100_u64).collect();
    let keys_attempt0 = keys.clone();
    let policy_fail = FilterPolicy::default().with_seed(0).with_max_retries(0);
    let attempt0_err_stats = measure_once(|| {
        let err = FrozenXor8::try_from_keys_with_policy(keys_attempt0, policy_fail)
            .expect_err("0..100 seed=0 must fail peeling on attempt 0");
        assert_eq!(err.error, FilterError::RetryExhausted { attempts: 1 });
        err.into_input()
    });
    let policy_ok = FilterPolicy::default().with_seed(0).with_max_retries(1);
    let retry_stats = measure_once(|| {
        let filter = FrozenXor8::try_from_keys_with_policy(keys, policy_ok)
            .expect("0..100 seed=0 must peel on attempt 1");
        assert_eq!(filter.exact_len(), 100);
        filter
    });
    // Attempt 1 reuses both `digests` and `PeelScratch` with zero fresh scratch
    // allocations; the sole additional allocation over failed attempt 0 is the
    // final `Box<[u8]>` fingerprint table (moving scratch inside the loop adds +2).
    assert_eq!(
        retry_stats.allocations,
        attempt0_err_stats.allocations + 1,
        "attempt 1 must add only the final fingerprint table allocation: attempt0={attempt0_err_stats:?}, retry={retry_stats:?}"
    );
    assert_eq!(retry_stats.reallocations, 0);
    retry_stats
}

fn case_build_xor16() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    measure_once(|| FrozenXor16::try_from_keys(keys).unwrap())
}

fn case_build_blocked_bloom() -> Stats {
    let keys = make_unique_u64(BUILD_N);
    let cfg = BlockedBloomConfig::bits_per_key(10).unwrap();
    measure_once(|| FrozenBlockedBloom::try_from_keys(keys, cfg).unwrap())
}

fn case_build_prefiltered_set() -> Stats {
    let ordered: FrozenOrderedSet<u64> = make_unique_u64(BUILD_N).into_iter().collect();
    measure_once(|| Prefiltered::try_build_set(ordered, FrozenBinaryFuse8::try_from_keys).unwrap())
}

fn case_build_rank_select() -> Stats {
    let ones: Vec<usize> = make_gap16_sorted(SUCCINCT_N)
        .into_iter()
        .map(|v| usize::try_from(v).unwrap())
        .collect();
    let universe = ones.last().copied().unwrap_or(0) + 64;
    measure_once(|| FrozenRankSelectBitSet::try_from_ones(universe, ones).unwrap())
}

fn case_build_elias_fano_set() -> Stats {
    let keys = make_gap16_sorted(SUCCINCT_N);
    measure_once(|| FrozenEliasFanoSet::try_from_sorted_unique(keys).unwrap())
}

fn make_sparse_chunked_u32(chunks: u32, per_chunk: u32, offset: u32) -> Vec<u32> {
    let mut out = Vec::with_capacity((chunks * per_chunk) as usize);
    for c in 0..chunks {
        let base = c << 16;
        for i in 0..per_chunk {
            out.push(base + i * 16 + offset);
        }
    }
    out
}

fn case_int_chunked_from_sorted() -> Stats {
    // 16 sparse chunks x 256 values = 4,096 u32 values.
    let vals = make_sparse_chunked_u32(16, 256, 0);
    measure_once(|| FrozenIntSet::<u32>::try_from_iter(vals, IntSetPolicy::chunked()).unwrap())
}

fn case_int_chunked_from_dense() -> Stats {
    // Dense window spanning 4 chunks (sparse inside each chunk).
    let vals = make_sparse_chunked_u32(4, 512, 0);
    let dense = FrozenIntSet::<u32>::try_from_iter(vals, IntSetPolicy::dense()).unwrap();
    measure_once(|| dense.with_policy(IntSetPolicy::chunked()).unwrap())
}

fn case_int_chunked_array_intersection_disjoint() -> Stats {
    let a = FrozenIntSet::<u32>::try_from_iter(
        make_sparse_chunked_u32(16, 256, 0),
        IntSetPolicy::chunked(),
    )
    .unwrap();
    let b = FrozenIntSet::<u32>::try_from_iter(
        make_sparse_chunked_u32(16, 256, 1),
        IntSetPolicy::chunked(),
    )
    .unwrap();
    measure_once(|| {
        a.intersection_with_policy(&b, IntSetPolicy::chunked())
            .unwrap()
    })
}

fn case_int_chunked_array_intersection_overlap() -> Stats {
    let a_vals: Vec<u32> = (0..16_u32)
        .flat_map(|c| (0..256_u32).map(move |i| (c << 16) + i * 8))
        .collect();
    let b_vals: Vec<u32> = (0..16_u32)
        .flat_map(|c| (128..384_u32).map(move |i| (c << 16) + i * 8))
        .collect();
    let a = FrozenIntSet::<u32>::try_from_iter(a_vals, IntSetPolicy::chunked()).unwrap();
    let b = FrozenIntSet::<u32>::try_from_iter(b_vals, IntSetPolicy::chunked()).unwrap();
    measure_once(|| {
        a.intersection_with_policy(&b, IntSetPolicy::chunked())
            .unwrap()
    })
}

fn case_int_dense_intersection_disjoint() -> Stats {
    let a_vals: Vec<u32> = (0..2_048_u32).map(|i| i * 2).collect();
    let b_vals: Vec<u32> = (0..2_048_u32).map(|i| i * 2 + 1).collect();
    let a = FrozenIntSet::<u32>::try_from_iter(a_vals, IntSetPolicy::dense()).unwrap();
    let b = FrozenIntSet::<u32>::try_from_iter(b_vals, IntSetPolicy::dense()).unwrap();
    measure_once(|| {
        a.intersection_with_policy(&b, IntSetPolicy::dense())
            .unwrap()
    })
}

fn case_int_dense_intersection_trimmed() -> Stats {
    let a_vals: Vec<u32> = (0..8_192_u32).collect();
    let b_vals: Vec<u32> = (4_000..4_256_u32).chain(10_000..12_000_u32).collect();
    let a = FrozenIntSet::<u32>::try_from_iter(a_vals, IntSetPolicy::dense()).unwrap();
    let b = FrozenIntSet::<u32>::try_from_iter(b_vals, IntSetPolicy::dense()).unwrap();
    measure_once(|| {
        a.intersection_with_policy(&b, IntSetPolicy::dense())
            .unwrap()
    })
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

// Iteration-0 baseline-plus-small-headroom ceilings measured identically in
// debug and `--release` on PERF_COMMON_BASE_SHA (tightened as Phase 2 lands).
const CASES: &[CaseSpec] = &[
    // Iter-0: (0, 0, 0)
    CaseSpec {
        name: "exotic.query.batch_zero",
        budget: budget(0, 0, 0),
        run: case_exotic_query_batch_zero,
    },
    // Iter-0: (14, 9, 283_142) -> H-C6a: (10, 1, 250_462)
    CaseSpec {
        name: "exotic.build.mphf_set_single_attempt",
        budget: budget(11, 2, 260_000),
        run: case_build_mphf_set_single_attempt,
    },
    // Iter-0: (15, 10, 348_678) -> H-C6a: (12, 1, 315_998)
    CaseSpec {
        name: "exotic.build.mphf_map_single_attempt",
        budget: budget(13, 2, 326_000),
        run: case_build_mphf_map_single_attempt,
    },
    // Iter-0: (13, 9, 283_038) -> H-C6a: (10, 1, 283_086)
    CaseSpec {
        name: "exotic.build.static_func_single_attempt",
        budget: budget(11, 2, 292_000),
        run: case_build_static_func_single_attempt,
    },
    // Iter-0: (82, 21, 177_585) -> H-C6a: (10, 0, 62_857)
    // Exact allocation ceiling catches any fresh per-attempt scratch allocation.
    CaseSpec {
        name: "exotic.build.mphf_multi_retry",
        budget: budget(10, 0, 64_000),
        run: case_build_mphf_multi_retry,
    },
    // Iter-0: (12, 2, 12_032) -> H-C6a: (7, 0, 12_416)
    CaseSpec {
        name: "exotic.build.mphf_rejection_nodrop",
        budget: budget(8, 0, 14_000),
        run: case_build_mphf_rejection_nodrop,
    },
    // Iter-0: (7, 0, 282_112) -> H-C6b: (5, 0, 243_200)
    CaseSpec {
        name: "exotic.build.binary_fuse8",
        budget: budget(5, 0, 250_000),
        run: case_build_binary_fuse8,
    },
    // Iter-0: (7, 0, 287_744) -> H-C6b: (5, 0, 248_832)
    CaseSpec {
        name: "exotic.build.binary_fuse16",
        budget: budget(5, 0, 256_000),
        run: case_build_binary_fuse16,
    },
    // Iter-0: (7, 0, 270_310) -> H-C6b: (5, 0, 233_646)
    CaseSpec {
        name: "exotic.build.xor8",
        budget: budget(5, 0, 240_000),
        run: case_build_xor8,
    },
    // Production retry loop (`0..100_u64`, `seed = 0`, fails attempt 0, succeeds attempt 1):
    // reusing `PeelScratch` keeps total allocs at 5 (moving scratch inside the loop raises to 7).
    CaseSpec {
        name: "exotic.build.xor8_retry_reuse",
        budget: budget(5, 0, 6_656),
        run: case_build_xor8_retry_reuse,
    },
    // Iter-0: (7, 0, 275_380) -> H-C6b: (5, 0, 238_716)
    CaseSpec {
        name: "exotic.build.xor16",
        budget: budget(5, 0, 246_000),
        run: case_build_xor16,
    },
    // Iter-0: (3, 0, 103_424)
    CaseSpec {
        name: "exotic.build.blocked_bloom",
        budget: budget(5, 0, 124_000),
        run: case_build_blocked_bloom,
    },
    // Iter-0: (8, 0, 314_880) -> H-C6b: (6, 0, 275_968)
    CaseSpec {
        name: "exotic.build.prefiltered_set",
        budget: budget(6, 0, 284_000),
        run: case_build_prefiltered_set,
    },
    // Iter-0: (6, 0, 26_128) -> H-C5: (4, 0, 17_936)
    CaseSpec {
        name: "exotic.build.rank_select",
        budget: budget(4, 0, 18_432),
        run: case_build_rank_select,
    },
    // Iter-0: (8, 0, 14_816) -> H-C5: (6, 0, 6_888)
    CaseSpec {
        name: "exotic.build.elias_fano_set",
        budget: budget(6, 0, 7_424),
        run: case_build_elias_fano_set,
    },
    // Iter-0: (36, 110, 25_560) -> H-C7: (36, 0, 25_560)
    CaseSpec {
        name: "exotic.int.chunked_from_sorted",
        budget: budget(36, 0, 26_624),
        run: case_int_chunked_from_sorted,
    },
    // Iter-0: (16, 0, 62_776) -> H-C7: (11, 0, 4_408)
    CaseSpec {
        name: "exotic.int.chunked_from_dense",
        budget: budget(11, 0, 4_864),
        run: case_int_chunked_from_dense,
    },
    // Iter-0: (3, 0, 344) -> H-C7: (1, 0, 88)
    CaseSpec {
        name: "exotic.int.chunked_array_intersection_disjoint",
        budget: budget(1, 0, 128),
        run: case_int_chunked_array_intersection_disjoint,
    },
    // Iter-0: (35, 80, 5_080) -> H-C7: (35, 0, 5_080)
    CaseSpec {
        name: "exotic.int.chunked_array_intersection_overlap",
        budget: budget(35, 0, 5_632),
        run: case_int_chunked_array_intersection_overlap,
    },
    // Iter-0: (2, 0, 600) -> H-C7: (1, 0, 88)
    CaseSpec {
        name: "exotic.int.dense_intersection_disjoint",
        budget: budget(1, 0, 128),
        run: case_int_dense_intersection_disjoint,
    },
    // Iter-0: (2, 1, 616) -> H-C7: (2, 0, 128)
    CaseSpec {
        name: "exotic.int.dense_intersection_trimmed",
        budget: budget(2, 0, 256),
        run: case_int_dense_intersection_trimmed,
    },
];

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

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
            use std::fmt::Write as _;
            let mut header =
                format!("{{\"schema\":\"frost-alloc-accounting/v1\",\"suite\":\"{SUITE_NAME}\"");
            if let Ok(rev) = std::env::var("FROST_ALLOC_SOURCE_REVISION")
                && !rev.is_empty()
            {
                let _ = write!(header, ",\"source_revision\":\"{}\"", json_escape(&rev));
            }
            if let Ok(dirty) = std::env::var("FROST_ALLOC_SOURCE_DIRTY")
                && (dirty == "true" || dirty == "false")
            {
                let _ = write!(header, ",\"source_dirty\":{dirty}");
            }
            if let Ok(rustc) = std::env::var("FROST_ALLOC_RUSTC")
                && !rustc.is_empty()
            {
                let _ = write!(header, ",\"rustc\":\"{}\"", json_escape(&rustc));
            }
            if let Ok(cmd) = std::env::var("FROST_ALLOC_COMMAND")
                && !cmd.is_empty()
            {
                let _ = write!(header, ",\"command\":\"{}\"", json_escape(&cmd));
            }
            header.push_str(",\"cases\":[");
            println!("{header}");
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
    validate_explicit_cases(&opts);
    let selected: Vec<&CaseSpec> = CASES
        .iter()
        .filter(|spec| case_selected(spec.name, &opts))
        .collect();
    let has_filter =
        !opts.explicit_cases.is_empty() || !opts.filters.is_empty() || !opts.skips.is_empty();

    if opts.list {
        if opts.ignored {
            return;
        }
        if has_filter && selected.is_empty() {
            die_usage("no cases matched filter");
        }
        for spec in &selected {
            println!("{}: test", spec.name);
        }
        return;
    }

    if opts.ignored {
        return;
    }

    if selected.is_empty() {
        die_usage("no cases matched filter");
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
