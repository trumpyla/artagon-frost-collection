//! Zero-allocation borrowed query verification using the pinned `stats_alloc`
//! global allocator wrapper under `#![forbid(unsafe_code)]`.
//!
//! Every enumerated borrowed hot path runs once to warm up and then 50 times
//! under measurement. Each measured run must report zero allocations and,
//! separately, zero reallocations. Two positive controls prove that the
//! allocator records a fresh allocation and a reallocation, and a harness
//! self-check proves that the assertion rejects each of them.
//!
//! Inventory (this file; disjoint interval sets, maps and the overlap tree are
//! in `interval_zero_alloc.rs`):
//! - stored ordered and hashed sets, maps, bags, multimaps, set multimaps and
//!   bimaps, including `&str` / `&[u8]` borrowed queries and batch traits;
//! - adaptive ordered maps in sorted and tree mode, adaptive hash maps in
//!   linear and table mode (mutable and frozen), and inline sequences;
//! - encoded `FrozenIntSet` in each representation, ranked maps, bags,
//!   multimaps, set multimaps, ranked key ranks, and every stored, hashed and
//!   encoded bimap side pair with `inverse()`;
//! - domain intervals, `with_word`, `OrderedRange`, `Scoped` and
//!   `ProductRegion`;
//! - prefix, MPHF, succinct integer and longest-prefix match queries;
//! - keyless evaluation and all five membership filters on `str` and `[u8]`,
//!   plus verified set and map reads on hits and definite misses.
//!
//! Materializing reads such as `depth()`, `intervals()` and conversions are
//! not borrowed hot paths and are not measured here.
//!
//! Run in both debug and `--release`:
//! - `cargo test -p frost-collections --test zero_alloc_queries --all-features --locked`
//! - `cargo test -p frost-collections --test zero_alloc_queries --all-features --release --locked`
#![forbid(unsafe_code)]
#![cfg(all(feature = "std", feature = "domain"))]

use core::hint::black_box;
use core::ops::Bound;
use frost::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap, AdaptiveOrderedMap};
use frost::bimap::BimapEngine;
use frost::domain::{
    Interval, OrderedRange, ProductRegion, QueryRange, Scoped, WordCodec, by_bounds,
    by_endpoint_bounds, newtype_domain,
};
use frost::family::bimap::{
    HashedBimapSide, MutableHashBimap, MutableOrderedBimap, OrderedBimapSide,
};
use frost::family::{
    FrozenHashBag, FrozenHashMap, FrozenHashMultimap, FrozenHashSet, FrozenHashSetMultimap,
    FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, MutableHashBag, MutableHashMap, MutableHashMultimap, MutableHashSet,
    MutableHashSetMultimap, MutableOrderedBag, MutableOrderedMap, MutableOrderedMultimap,
    MutableOrderedSet, MutableOrderedSetMultimap,
};
use frost::read::{
    BatchContains, BatchMultimapSliceRef, BatchValueRef, MultimapSliceRef, SetContains, ValueRef,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const CALIBRATION_RUNS: usize = 50;

/// Hot paths that passed all calibrated runs, for the closing summary line.
static MEASURED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Label(String);
newtype_domain!(Label(String): covered);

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
        for i in 0..64u64 {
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

fn verify_string_interval_queries() {
    let iv = Interval::closed_open(String::from("alpha"), String::from("omega"));
    let other = Interval::closed(String::from("beta"), String::from("zeta"));
    let all = Interval::<String>::all();
    let owned_hit = String::from("gamma");
    let owned_miss = String::from("zzz");

    assert!(iv.contains(&owned_hit));
    assert!(!iv.contains(&owned_miss));
    assert!(iv.contains_query("gamma"));
    assert!(!iv.contains_query("zzz"));
    assert!(iv.intersects(&other));
    assert!(iv.intersects_query(&("beta".."delta")));
    assert!(!iv.intersects_query(&("omega".."zzz")));
    assert!(!all.intersects_query(&(Bound::Excluded("b"), Bound::Excluded("b\0"))));
    assert!(!all.intersects_query(&(.."")));
    assert!(all.intersects_query(&(Bound::Excluded("b"), Bound::Excluded("b\0\0"))));

    assert_zero_alloc("Interval<String>::contains (hit)", || {
        assert!(iv.contains(black_box(&owned_hit)));
    });
    assert_zero_alloc("Interval<String>::contains (miss)", || {
        assert!(!iv.contains(black_box(&owned_miss)));
    });
    assert_zero_alloc("Interval<String>::contains_query (&str hit)", || {
        assert!(iv.contains_query(black_box("gamma")));
    });
    assert_zero_alloc("Interval<String>::contains_query (&str miss)", || {
        assert!(!iv.contains_query(black_box("zzz")));
    });
    assert_zero_alloc("Interval<String>::intersects", || {
        assert!(iv.intersects(black_box(&other)));
    });
    assert_zero_alloc("Interval<String>::intersects_query (Range<&str>)", || {
        let r = black_box("beta")..black_box("delta");
        assert!(iv.intersects_query(&r));
    });
    assert_zero_alloc(
        "Interval<String>::all().intersects_query (cover-empty)",
        || {
            let r = (
                Bound::Excluded(black_box("b")),
                Bound::Excluded(black_box("b\0")),
            );
            assert!(!all.intersects_query(&r));
        },
    );
    assert_zero_alloc(
        "Interval<String>::all().intersects_query (min-excluded empty)",
        || {
            let r = ..black_box("");
            assert!(!all.intersects_query(&r));
        },
    );
    assert_zero_alloc("Interval<String>::intersects_query (by_bounds)", || {
        let r = by_bounds::<str, _>((
            Bound::Included(black_box("beta")),
            Bound::Excluded(black_box("delta")),
        ));
        assert!(iv.intersects_query(&r));
    });
    assert_zero_alloc(
        "Interval<String>::intersects_query (by_endpoint_bounds)",
        || {
            let r = by_endpoint_bounds(black_box("beta")..=black_box("delta"));
            assert!(iv.intersects_query(&r));
        },
    );
    assert_zero_alloc("QueryRange<String>::contains_word", || {
        let r = black_box("alpha")..black_box("omega");
        assert!(
            <core::ops::Range<&str> as QueryRange<String>>::contains_word(
                &r,
                black_box(&owned_hit),
            )
        );
    });

    verify_string_excluded_bound_queries(&iv, &all);
}

fn verify_string_excluded_bound_queries(iv: &Interval<String>, all: &Interval<String>) {
    // Regression guard (`E1-R2-NTM-01` / `E1-R3-NTM-06`): excluded lower/upper bounds
    // over `&String` and owned `String` (direct tuples, `by_bounds`, and
    // `by_endpoint_bounds`) MUST stay strictly zero-allocation (never calling
    // `String::succ()`).
    let s_beta = String::from("beta");
    let s_empty = String::new();
    let owned_excl_lo = (Bound::Excluded(String::from("beta")), Bound::Unbounded);
    let owned_excl_hi = (Bound::Unbounded, Bound::Excluded(String::new()));
    let bounds_owned_lo = by_bounds::<String, _>((
        Bound::Excluded(String::from("beta")),
        Bound::Unbounded::<String>,
    ));
    let bounds_owned_hi = by_bounds::<String, _>((
        Bound::Unbounded::<String>,
        Bound::Excluded(String::from("beta")),
    ));
    let bounds_owned_hi_empty =
        by_bounds::<String, _>((Bound::Unbounded::<String>, Bound::Excluded(String::new())));
    let endpoint_owned_lo =
        by_endpoint_bounds::<String, _>((Bound::Excluded(String::from("beta")), Bound::Unbounded));
    let endpoint_owned_hi =
        by_endpoint_bounds::<String, _>((Bound::Unbounded, Bound::Excluded(String::from("beta"))));
    let endpoint_owned_hi_empty =
        by_endpoint_bounds::<String, _>((Bound::Unbounded, Bound::Excluded(String::new())));
    assert_zero_alloc(
        "Interval<String>::intersects_query (Excluded(&String), Unbounded)",
        || {
            let r = (Bound::Excluded(black_box(&s_beta)), Bound::Unbounded);
            assert!(iv.intersects_query(&r));
        },
    );
    assert_zero_alloc(
        "Interval<String>::intersects_query (Unbounded, Excluded(&String))",
        || {
            let r = (Bound::Unbounded, Bound::Excluded(black_box(&s_beta)));
            assert!(iv.intersects_query(&r));
            let empty_r = (Bound::Unbounded, Bound::Excluded(black_box(&s_empty)));
            assert!(!all.intersects_query(&empty_r));
        },
    );
    assert_zero_alloc(
        "Interval<String>::intersects_query (borrowed by_bounds / by_endpoint_bounds)",
        || {
            let bounds_lo = by_bounds::<String, _>((
                Bound::Excluded(black_box(&s_beta)),
                Bound::Unbounded::<&String>,
            ));
            assert!(iv.intersects_query(&bounds_lo));
            let bounds_hi = by_bounds::<String, _>((
                Bound::Unbounded::<&String>,
                Bound::Excluded(black_box(&s_beta)),
            ));
            assert!(iv.intersects_query(&bounds_hi));
            let bounds_hi_empty = by_bounds::<String, _>((
                Bound::Unbounded::<&String>,
                Bound::Excluded(black_box(&s_empty)),
            ));
            assert!(!all.intersects_query(&bounds_hi_empty));
            let endpoint_lo = by_endpoint_bounds::<&String, _>((
                Bound::Excluded(black_box(&s_beta)),
                Bound::Unbounded,
            ));
            assert!(iv.intersects_query(&endpoint_lo));
            let endpoint_hi = by_endpoint_bounds::<&String, _>((
                Bound::Unbounded,
                Bound::Excluded(black_box(&s_beta)),
            ));
            assert!(iv.intersects_query(&endpoint_hi));
            let endpoint_hi_empty = by_endpoint_bounds::<&String, _>((
                Bound::Unbounded,
                Bound::Excluded(black_box(&s_empty)),
            ));
            assert!(!all.intersects_query(&endpoint_hi_empty));
        },
    );
    assert_zero_alloc(
        "Interval<String>::intersects_query (owned Excluded(String) / by_bounds / by_endpoint_bounds)",
        || {
            assert!(iv.intersects_query(black_box(&owned_excl_lo)));
            assert!(!all.intersects_query(black_box(&owned_excl_hi)));
            assert!(iv.intersects_query(black_box(&bounds_owned_lo)));
            assert!(iv.intersects_query(black_box(&bounds_owned_hi)));
            assert!(!all.intersects_query(black_box(&bounds_owned_hi_empty)));
            assert!(iv.intersects_query(black_box(&endpoint_owned_lo)));
            assert!(iv.intersects_query(black_box(&endpoint_owned_hi)));
            assert!(!all.intersects_query(black_box(&endpoint_owned_hi_empty)));
        },
    );
}

fn verify_bytes_interval_queries() {
    let iv = Interval::closed_open(b"alpha".to_vec(), b"omega".to_vec());
    let other = Interval::closed(b"beta".to_vec(), b"zeta".to_vec());
    let all = Interval::<Vec<u8>>::all();
    let owned_hit = b"gamma".to_vec();

    assert!(iv.contains(&owned_hit));
    assert!(iv.contains_query(b"gamma".as_slice()));
    assert!(!iv.contains_query(b"zzz".as_slice()));
    assert!(iv.intersects(&other));
    assert!(iv.intersects_query(&(b"beta".as_slice()..=b"delta".as_slice())));
    assert!(!all.intersects_query(&(
        Bound::Excluded(b"b".as_slice()),
        Bound::Excluded(b"b\0".as_slice()),
    )));
    assert!(!all.intersects_query(&(..b"".as_slice())));

    assert_zero_alloc("Interval<Vec<u8>>::contains", || {
        assert!(iv.contains(black_box(&owned_hit)));
    });
    assert_zero_alloc("Interval<Vec<u8>>::contains_query (&[u8])", || {
        assert!(iv.contains_query(black_box(b"gamma".as_slice())));
    });
    assert_zero_alloc("Interval<Vec<u8>>::intersects", || {
        assert!(iv.intersects(black_box(&other)));
    });
    assert_zero_alloc(
        "Interval<Vec<u8>>::intersects_query (RangeInclusive<&[u8]>)",
        || {
            let r = black_box(b"beta".as_slice())..=black_box(b"delta".as_slice());
            assert!(iv.intersects_query(&r));
        },
    );
    assert_zero_alloc(
        "Interval<Vec<u8>>::all().intersects_query (cover-empty)",
        || {
            let r = (
                Bound::Excluded(black_box(b"b".as_slice())),
                Bound::Excluded(black_box(b"b\0".as_slice())),
            );
            assert!(!all.intersects_query(&r));
        },
    );
    verify_bytes_excluded_bound_queries(&iv, &all);
}

fn verify_bytes_excluded_bound_queries(iv: &Interval<Vec<u8>>, all: &Interval<Vec<u8>>) {
    // Regression guard (`E1-R2-NTM-01` / `E1-R3-NTM-06`): excluded lower/upper bounds
    // over `&Vec<u8>` and owned `Vec<u8>` (direct tuples, `by_bounds`, and
    // `by_endpoint_bounds`) MUST stay strictly zero-allocation (never calling
    // `Vec<u8>::succ()`).
    let b_beta = b"beta".to_vec();
    let b_empty = Vec::<u8>::new();
    let owned_b_excl_lo = (Bound::Excluded(b"beta".to_vec()), Bound::Unbounded);
    let owned_b_excl_hi = (Bound::Unbounded, Bound::Excluded(Vec::<u8>::new()));
    let bounds_owned_lo = by_bounds::<Vec<u8>, _>((
        Bound::Excluded(b"beta".to_vec()),
        Bound::Unbounded::<Vec<u8>>,
    ));
    let bounds_owned_hi = by_bounds::<Vec<u8>, _>((
        Bound::Unbounded::<Vec<u8>>,
        Bound::Excluded(b"beta".to_vec()),
    ));
    let bounds_owned_hi_empty =
        by_bounds::<Vec<u8>, _>((Bound::Unbounded::<Vec<u8>>, Bound::Excluded(Vec::new())));
    let endpoint_owned_lo =
        by_endpoint_bounds::<Vec<u8>, _>((Bound::Excluded(b"beta".to_vec()), Bound::Unbounded));
    let endpoint_owned_hi =
        by_endpoint_bounds::<Vec<u8>, _>((Bound::Unbounded, Bound::Excluded(b"beta".to_vec())));
    let endpoint_owned_hi_empty =
        by_endpoint_bounds::<Vec<u8>, _>((Bound::Unbounded, Bound::Excluded(Vec::new())));
    assert_zero_alloc(
        "Interval<Vec<u8>>::intersects_query (Excluded(&Vec<u8>), Unbounded)",
        || {
            let r = (Bound::Excluded(black_box(&b_beta)), Bound::Unbounded);
            assert!(iv.intersects_query(&r));
        },
    );
    assert_zero_alloc(
        "Interval<Vec<u8>>::intersects_query (Unbounded, Excluded(&Vec<u8>))",
        || {
            let r = (Bound::Unbounded, Bound::Excluded(black_box(&b_beta)));
            assert!(iv.intersects_query(&r));
            let empty_r = (Bound::Unbounded, Bound::Excluded(black_box(&b_empty)));
            assert!(!all.intersects_query(&empty_r));
        },
    );
    assert_zero_alloc(
        "Interval<Vec<u8>>::intersects_query (borrowed by_bounds / by_endpoint_bounds)",
        || {
            let bounds_lo = by_bounds::<Vec<u8>, _>((
                Bound::Excluded(black_box(&b_beta)),
                Bound::Unbounded::<&Vec<u8>>,
            ));
            assert!(iv.intersects_query(&bounds_lo));
            let bounds_hi = by_bounds::<Vec<u8>, _>((
                Bound::Unbounded::<&Vec<u8>>,
                Bound::Excluded(black_box(&b_beta)),
            ));
            assert!(iv.intersects_query(&bounds_hi));
            let bounds_hi_empty = by_bounds::<Vec<u8>, _>((
                Bound::Unbounded::<&Vec<u8>>,
                Bound::Excluded(black_box(&b_empty)),
            ));
            assert!(!all.intersects_query(&bounds_hi_empty));
            let endpoint_lo = by_endpoint_bounds::<&Vec<u8>, _>((
                Bound::Excluded(black_box(&b_beta)),
                Bound::Unbounded,
            ));
            assert!(iv.intersects_query(&endpoint_lo));
            let endpoint_hi = by_endpoint_bounds::<&Vec<u8>, _>((
                Bound::Unbounded,
                Bound::Excluded(black_box(&b_beta)),
            ));
            assert!(iv.intersects_query(&endpoint_hi));
            let endpoint_hi_empty = by_endpoint_bounds::<&Vec<u8>, _>((
                Bound::Unbounded,
                Bound::Excluded(black_box(&b_empty)),
            ));
            assert!(!all.intersects_query(&endpoint_hi_empty));
        },
    );
    assert_zero_alloc(
        "Interval<Vec<u8>>::intersects_query (owned Excluded(Vec<u8>) / by_bounds / by_endpoint_bounds)",
        || {
            assert!(iv.intersects_query(black_box(&owned_b_excl_lo)));
            assert!(!all.intersects_query(black_box(&owned_b_excl_hi)));
            assert!(iv.intersects_query(black_box(&bounds_owned_lo)));
            assert!(iv.intersects_query(black_box(&bounds_owned_hi)));
            assert!(!all.intersects_query(black_box(&bounds_owned_hi_empty)));
            assert!(iv.intersects_query(black_box(&endpoint_owned_lo)));
            assert!(iv.intersects_query(black_box(&endpoint_owned_hi)));
            assert!(!all.intersects_query(black_box(&endpoint_owned_hi_empty)));
        },
    );
}

fn verify_newtype_and_ordered_range_queries() {
    let iv = Interval::closed_open(Label(String::from("alpha")), Label(String::from("omega")));
    let other = Interval::closed(Label(String::from("beta")), Label(String::from("zeta")));
    let probe = Label(String::from("gamma"));
    let key = String::from("gamma");

    assert_zero_alloc("Label(String) newtype_domain! with_word", || {
        let len = black_box(&probe).with_word(String::len);
        assert_eq!(len, 5);
    });
    assert_zero_alloc("Interval<Label>::contains_query (via with_word)", || {
        assert!(iv.contains_query(black_box(&probe)));
    });
    assert_zero_alloc("Interval<Label>::intersects", || {
        assert!(iv.intersects(black_box(&other)));
    });
    assert_zero_alloc("OrderedRange<String> (Range<&str>)", || {
        let r = black_box("alpha")..black_box("omega");
        assert!(!<core::ops::Range<&str> as OrderedRange<String>>::is_invalid_bounds(&r));
        assert!(
            <core::ops::Range<&str> as OrderedRange<String>>::contains_key(&r, black_box(&key),)
        );
    });
}

fn verify_ordered_range_static_zero_alloc() {
    let local_lo = String::from("alpha");
    let local_hi = String::from("omega");
    let static_key: &'static str = "gamma";

    assert_zero_alloc("OrderedRange<&'static str> (by_bounds borrowed)", || {
        let r = by_bounds::<str, _>((
            Bound::Included(black_box(local_lo.as_str())),
            Bound::Excluded(black_box(local_hi.as_str())),
        ));
        assert!(!OrderedRange::<&'static str>::is_invalid_bounds(&r));
        assert!(OrderedRange::<&'static str>::contains_key(
            &r,
            black_box(&static_key),
        ));
    });
}

fn assert_str_iter_eq<'a>(mut iter: impl Iterator<Item = &'a str>, expected: &[&str]) {
    for &want in expected {
        assert_eq!(iter.next(), Some(want));
    }
    assert_eq!(iter.next(), None);
}

fn assert_entry_iter_eq<'a>(
    mut iter: impl Iterator<Item = (&'a str, u32)>,
    expected: &[(&str, u32)],
) {
    for &want in expected {
        assert_eq!(iter.next(), Some(want));
    }
    assert_eq!(iter.next(), None);
}

const RANGE_KEYS: [&str; 5] = ["a", "c", "e", "f", "h"];
const RANGE_ENTRIES: [(&str, u32); 5] = [("a", 1), ("c", 2), ("e", 3), ("f", 4), ("h", 5)];

macro_rules! ordered_set_range_queries {
    ($($set:ident),+ $(,)?) => {$({
        let set: $set<String> = RANGE_KEYS.into_iter().map(str::to_owned).collect();
        assert_zero_alloc(concat!(stringify!($set), "::range(\"a\"..\"f\") fwd+rev"), || {
            let r = black_box("a")..black_box("f");
            assert_str_iter_eq(set.range(r.clone()).map(String::as_str), &["a", "c", "e"]);
            assert_str_iter_eq(set.range(r).rev().map(String::as_str), &["e", "c", "a"]);
        });
        assert_zero_alloc(concat!(stringify!($set), "::range(..) fwd+rev"), || {
            assert_str_iter_eq(set.range(..).map(String::as_str), &RANGE_KEYS);
            assert_str_iter_eq(
                set.range(..).rev().map(String::as_str),
                &["h", "f", "e", "c", "a"],
            );
        });
        assert_zero_alloc(concat!(stringify!($set), "::range(by_bounds) fwd+rev"), || {
            let fwd = by_bounds::<str, _>((
                Bound::Excluded(black_box("a")),
                Bound::Included(black_box("f")),
            ));
            let rev = by_bounds::<str, _>((
                Bound::Excluded(black_box("a")),
                Bound::Included(black_box("f")),
            ));
            assert_str_iter_eq(set.range(fwd).map(String::as_str), &["c", "e", "f"]);
            assert_str_iter_eq(
                set.range(rev).rev().map(String::as_str),
                &["f", "e", "c"],
            );
        });
        assert_zero_alloc(
            concat!(stringify!($set), "::range(by_endpoint_bounds) fwd+rev"),
            || {
                let bounds = by_endpoint_bounds(black_box("a")..=black_box("f"));
                assert_str_iter_eq(
                    set.range(bounds.clone()).map(String::as_str),
                    &["a", "c", "e", "f"],
                );
                assert_str_iter_eq(
                    set.range(bounds).rev().map(String::as_str),
                    &["f", "e", "c", "a"],
                );
            },
        );
        assert_zero_alloc(concat!(stringify!($set), "::range_by_bounds fwd+rev"), || {
            let bounds = (
                Bound::Included(black_box("a")),
                Bound::Excluded(black_box("f")),
            );
            assert_str_iter_eq(
                set.range_by_bounds::<str, _>(bounds).map(String::as_str),
                &["a", "c", "e"],
            );
            assert_str_iter_eq(
                set.range_by_bounds::<str, _>(bounds)
                    .rev()
                    .map(String::as_str),
                &["e", "c", "a"],
            );
        });
    })+};
}

macro_rules! ordered_map_range_queries {
    ($($map:ident),+ $(,)?) => {$({
        let map: $map<String, u32> = RANGE_ENTRIES
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        assert_zero_alloc(concat!(stringify!($map), "::range(\"a\"..\"f\") fwd+rev"), || {
            let r = black_box("a")..black_box("f");
            assert_entry_iter_eq(
                map.range(r.clone()).map(|(k, v)| (k.as_str(), *v)),
                &[("a", 1), ("c", 2), ("e", 3)],
            );
            assert_entry_iter_eq(
                map.range(r).rev().map(|(k, v)| (k.as_str(), *v)),
                &[("e", 3), ("c", 2), ("a", 1)],
            );
        });
        assert_zero_alloc(concat!(stringify!($map), "::range(..) fwd+rev"), || {
            assert_entry_iter_eq(
                map.range(..).map(|(k, v)| (k.as_str(), *v)),
                &RANGE_ENTRIES,
            );
            assert_entry_iter_eq(
                map.range(..).rev().map(|(k, v)| (k.as_str(), *v)),
                &[("h", 5), ("f", 4), ("e", 3), ("c", 2), ("a", 1)],
            );
        });
        assert_zero_alloc(concat!(stringify!($map), "::range(by_bounds) fwd+rev"), || {
            let fwd = by_bounds::<str, _>((
                Bound::Excluded(black_box("a")),
                Bound::Included(black_box("f")),
            ));
            let rev = by_bounds::<str, _>((
                Bound::Excluded(black_box("a")),
                Bound::Included(black_box("f")),
            ));
            assert_entry_iter_eq(
                map.range(fwd).map(|(k, v)| (k.as_str(), *v)),
                &[("c", 2), ("e", 3), ("f", 4)],
            );
            assert_entry_iter_eq(
                map.range(rev).rev().map(|(k, v)| (k.as_str(), *v)),
                &[("f", 4), ("e", 3), ("c", 2)],
            );
        });
        assert_zero_alloc(
            concat!(stringify!($map), "::range(by_endpoint_bounds) fwd+rev"),
            || {
                let bounds = by_endpoint_bounds(black_box("a")..=black_box("f"));
                assert_entry_iter_eq(
                    map.range(bounds.clone()).map(|(k, v)| (k.as_str(), *v)),
                    &[("a", 1), ("c", 2), ("e", 3), ("f", 4)],
                );
                assert_entry_iter_eq(
                    map.range(bounds).rev().map(|(k, v)| (k.as_str(), *v)),
                    &[("f", 4), ("e", 3), ("c", 2), ("a", 1)],
                );
            },
        );
        assert_zero_alloc(concat!(stringify!($map), "::range_by_bounds fwd+rev"), || {
            let bounds = (
                Bound::Included(black_box("a")),
                Bound::Excluded(black_box("f")),
            );
            assert_entry_iter_eq(
                map.range_by_bounds::<str, _>(bounds)
                    .map(|(k, v)| (k.as_str(), *v)),
                &[("a", 1), ("c", 2), ("e", 3)],
            );
            assert_entry_iter_eq(
                map.range_by_bounds::<str, _>(bounds)
                    .rev()
                    .map(|(k, v)| (k.as_str(), *v)),
                &[("e", 3), ("c", 2), ("a", 1)],
            );
        });
    })+};
}

fn verify_stored_ordered_range_queries() {
    ordered_set_range_queries!(FrozenOrderedSet, MutableOrderedSet);
    ordered_map_range_queries!(FrozenOrderedMap, MutableOrderedMap);

    let mut mutable_map: MutableOrderedMap<String, u32> = RANGE_ENTRIES
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    assert_zero_alloc("MutableOrderedMap::range_mut(\"a\"..\"f\") fwd+rev", || {
        let r = black_box("a")..black_box("f");
        assert_entry_iter_eq(
            mutable_map
                .range_mut(r.clone())
                .map(|(k, v)| (k.as_str(), *v)),
            &[("a", 1), ("c", 2), ("e", 3)],
        );
        assert_entry_iter_eq(
            mutable_map
                .range_mut(r)
                .rev()
                .map(|(k, v)| (k.as_str(), *v)),
            &[("e", 3), ("c", 2), ("a", 1)],
        );
    });
    assert_zero_alloc("MutableOrderedMap::range_mut_by_bounds fwd+rev", || {
        let bounds = (
            Bound::Excluded(black_box("a")),
            Bound::Included(black_box("f")),
        );
        assert_entry_iter_eq(
            mutable_map
                .range_mut_by_bounds::<str, _>(bounds)
                .map(|(k, v)| (k.as_str(), *v)),
            &[("c", 2), ("e", 3), ("f", 4)],
        );
        assert_entry_iter_eq(
            mutable_map
                .range_mut_by_bounds::<str, _>(bounds)
                .rev()
                .map(|(k, v)| (k.as_str(), *v)),
            &[("f", 4), ("e", 3), ("c", 2)],
        );
    });

    // Borrowed short-lived local prefix against `'static` keys stays zero-alloc
    // and preserves `&'static str` element lifetimes.
    let prefix = String::from("c");
    let static_frozen_set: FrozenOrderedSet<&'static str> = RANGE_KEYS.into_iter().collect();
    let static_mutable_set: MutableOrderedSet<&'static str> = RANGE_KEYS.into_iter().collect();
    let static_frozen_map: FrozenOrderedMap<&'static str, u32> =
        RANGE_ENTRIES.into_iter().collect();
    let static_mutable_map: MutableOrderedMap<&'static str, u32> =
        RANGE_ENTRIES.into_iter().collect();
    assert_zero_alloc(
        "Stored ordered &'static str range_by_bounds (short prefix)",
        || {
            let bounds = (
                Bound::Included(black_box(prefix.as_str())),
                Bound::Unbounded,
            );
            let mut s_out: [&'static str; 4] = [""; 4];
            for (slot, &key) in s_out
                .iter_mut()
                .zip(static_frozen_set.range_by_bounds::<str, _>(bounds))
            {
                *slot = key;
            }
            assert_eq!(s_out, ["c", "e", "f", "h"]);
            assert_str_iter_eq(
                static_mutable_set
                    .range_by_bounds::<str, _>(bounds)
                    .rev()
                    .copied(),
                &["h", "f", "e", "c"],
            );
            assert_entry_iter_eq(
                static_frozen_map
                    .range_by_bounds::<str, _>(bounds)
                    .map(|(&k, &v)| (k, v)),
                &[("c", 2), ("e", 3), ("f", 4), ("h", 5)],
            );
            assert_entry_iter_eq(
                static_mutable_map
                    .range_by_bounds::<str, _>(bounds)
                    .rev()
                    .map(|(&k, &v)| (k, v)),
                &[("h", 5), ("f", 4), ("e", 3), ("c", 2)],
            );
        },
    );
}

// ---------------------------------------------------------------------------
// Stored families: borrowed `&str` queries against owned `String` keys
// ---------------------------------------------------------------------------

/// Keys of every stored fixture. `beta` occurs twice.
const WORDS: [&str; 4] = ["beta", "alpha", "gamma", "beta"];
/// A hit, a miss, and a second hit, in an order that is not the key order.
const QUERIES: [&str; 3] = ["gamma", "zzz", "alpha"];

fn words<C: FromIterator<String>>() -> C {
    WORDS.into_iter().map(str::to_owned).collect()
}

/// `alpha -> 1`, `beta -> 0` then `3`, `gamma -> 2`: the input index.
fn word_entries<C: FromIterator<(String, u32)>>() -> C {
    (0..)
        .zip(WORDS)
        .map(|(at, word)| (word.to_owned(), at))
        .collect()
}

/// As `word_entries`, with the value `0` for `beta` given twice more.
fn word_fibers<C: FromIterator<(String, u32)>>() -> C {
    word_entries::<Vec<_>>()
        .into_iter()
        .chain([("beta".to_owned(), 0), ("beta".to_owned(), 0)])
        .collect()
}

macro_rules! bag_queries {
    ($($bag:ident),+ $(,)?) => {$({
        let bag: $bag<String> = words();
        let name = stringify!($bag);
        assert_eq!((bag.total_count(), bag.distinct_len()), (4, 3), "{name}");
        assert_zero_alloc(concat!(stringify!($bag), "::count (&str)"), || {
            assert_eq!(bag.count(black_box("beta")), 2);
            assert_eq!(bag.count(black_box("alpha")), 1);
            assert_eq!(bag.count(black_box("zzz")), 0);
        });
        assert_zero_alloc(concat!(stringify!($bag), "::contains (&str)"), || {
            assert!(bag.contains(black_box("gamma")));
            assert!(!bag.contains(black_box("zzz")));
            assert!(SetContains::contains(&bag, black_box("beta")));
        });
        assert_zero_alloc(concat!(stringify!($bag), "::get (&str)"), || {
            let held = bag.get(black_box("beta"));
            assert_eq!(held.map(|(key, count)| (key.as_str(), count)), Some(("beta", 2)));
            assert!(bag.get(black_box("zzz")).is_none());
        });
        assert_zero_alloc(concat!(stringify!($bag), " totals"), || {
            assert_eq!(black_box(&bag).total_count(), 4);
            assert_eq!(black_box(&bag).iter().map(|(_, count)| count).sum::<u64>(), 4);
        });
    })+};
}

fn verify_stored_bag_queries() {
    bag_queries!(
        FrozenOrderedBag,
        MutableOrderedBag,
        FrozenHashBag,
        MutableHashBag
    );
}

macro_rules! multimap_queries {
    ($beta:expr; $($map:ident),+ $(,)?) => {$({
        let map: $map<String, u32> = word_fibers();
        let beta: &[u32] = &$beta;
        let name = stringify!($map);
        assert_eq!(map.distinct_keys_len(), 3, "{name}");
        assert_eq!(map.total_values_len(), 2 + beta.len(), "{name}");
        assert_zero_alloc(concat!(stringify!($map), "::get_values (&str)"), || {
            assert_eq!(map.get_values(black_box("beta")), beta);
            assert_eq!(map.get_values(black_box("gamma")), [2]);
            assert!(map.get_values(black_box("zzz")).is_empty());
        });
        assert_zero_alloc(concat!(stringify!($map), "::contains_key (&str)"), || {
            assert!(map.contains_key(black_box("alpha")));
            assert!(!map.contains_key(black_box("zzz")));
        });
        assert_zero_alloc(concat!(stringify!($map), " as MultimapSliceRef<str>"), || {
            let source: &dyn MultimapSliceRef<str, Value = u32> = black_box(&map);
            assert_eq!(source.get_values(black_box("beta")), beta);
            assert!(source.get_values(black_box("zzz")).is_empty());
        });
    })+};
}

macro_rules! set_multimap_entry_queries {
    ($($map:ident),+ $(,)?) => {$({
        let map: $map<String, String> = [("k", "x"), ("k", "y"), ("j", "x")]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        assert_zero_alloc(concat!(stringify!($map), "::contains_entry (&str, &str)"), || {
            assert!(map.contains_entry(black_box("k"), black_box("y")));
            assert!(!map.contains_entry(black_box("j"), black_box("y")));
            assert!(!map.contains_entry(black_box("zzz"), black_box("x")));
        });
    })+};
}

fn verify_stored_multimap_queries() {
    // Sequence fibers keep insertion order and duplicates.
    multimap_queries!(
        [0, 3, 0, 0];
        FrozenOrderedMultimap, MutableOrderedMultimap, FrozenHashMultimap, MutableHashMultimap,
    );
}

fn verify_stored_set_multimap_queries() {
    // Set fibers are ascending and distinct.
    multimap_queries!(
        [0, 3];
        FrozenOrderedSetMultimap, MutableOrderedSetMultimap, FrozenHashSetMultimap,
        MutableHashSetMultimap,
    );
    set_multimap_entry_queries!(
        FrozenOrderedSetMultimap,
        MutableOrderedSetMultimap,
        FrozenHashSetMultimap,
        MutableHashSetMultimap,
    );
}

const PAIRS: [(&str, &[u8]); 3] = [("beta", b"two"), ("alpha", b"one"), ("gamma", b"three")];

macro_rules! bimap_queries {
    ($name:literal, $map:expr) => {{
        let map = $map;
        assert_eq!(map.len(), PAIRS.len(), $name);
        assert_zero_alloc(concat!($name, "::get_by_left (&str)"), || {
            let right = map.get_by_left(black_box("alpha"));
            assert_eq!(right.map(Vec::as_slice), Some(b"one".as_slice()));
            assert!(map.get_by_left(black_box("zzz")).is_none());
        });
        assert_zero_alloc(concat!($name, "::get_by_right (&[u8])"), || {
            let left = map.get_by_right(black_box(b"three".as_slice()));
            assert_eq!(left.map(String::as_str), Some("gamma"));
            assert!(map.get_by_right(black_box(b"zzz".as_slice())).is_none());
        });
        map
    }};
}

fn verify_stored_bimap_queries() {
    let pairs = || -> Vec<(String, Vec<u8>)> {
        PAIRS
            .into_iter()
            .map(|(left, right)| (left.to_owned(), right.to_vec()))
            .collect()
    };

    let mut ordered = MutableOrderedBimap::new();
    let mut hashed = MutableHashBimap::new();
    for (left, right) in pairs() {
        assert!(ordered.try_insert(left.clone(), right.clone()).is_ok());
        assert!(hashed.try_insert(left, right).is_ok());
    }
    let ordered = bimap_queries!("MutableOrderedBimap", ordered);
    let hashed = bimap_queries!("MutableHashBimap", hashed);
    let frozen_ordered = bimap_queries!("FrozenBimap<Ordered, Ordered>", ordered.freeze());
    let frozen_hashed = bimap_queries!("FrozenBimap<Hashed, Hashed>", hashed.freeze());

    let Ok(mixed) =
        BimapEngine::<OrderedBimapSide<String>, HashedBimapSide<Vec<u8>>>::try_from_pairs(pairs())
    else {
        panic!("distinct endpoints build a bimap");
    };
    let mixed = bimap_queries!("FrozenBimap<Ordered, Hashed>", mixed);

    assert_zero_alloc("FrozenBimap endpoint sets (&str, &[u8])", || {
        assert!(frozen_ordered.left_set().contains(black_box("beta")));
        assert!(
            !frozen_ordered
                .right_set()
                .contains(black_box(b"zzz".as_slice()))
        );
        assert!(frozen_hashed.left_set().contains(black_box("gamma")));
        assert!(
            frozen_hashed
                .right_set()
                .contains(black_box(b"two".as_slice()))
        );
        let lefts = mixed.left_set();
        assert!(SetContains::contains(&lefts, black_box("alpha")));
        assert!(!SetContains::contains(
            &mixed.right_set(),
            black_box(b"".as_slice())
        ));
    });
}

fn batch_contains(name: &str, set: &dyn BatchContains<str>) {
    assert_zero_alloc(name, || {
        let mut out = [false, true, false];
        black_box(set).contains_ref_batch(black_box(&QUERIES), &mut out);
        assert_eq!(out, [true, false, true]);
        assert_eq!(black_box(set).count_ref_present(black_box(&QUERIES)), 2);
    });
}

const BATCH_QUERIES_WITH_DUP: [&str; 4] = ["gamma", "zzz", "alpha", "gamma"];

/// An unsized view exposing `String` map values as borrowed `&str`.
struct StrValues<'a, M>(&'a M);

impl<M: ValueRef<str, Value = String>> ValueRef<str> for StrValues<'_, M> {
    type Value = str;
    fn get_ref(&self, query: &str) -> Option<&str> {
        self.0.get_ref(query).map(String::as_str)
    }
}

impl<M: ValueRef<str, Value = String>> BatchValueRef<str> for StrValues<'_, M> {}

fn batch_values(name: &str, map: &dyn BatchValueRef<str, Value = u32>) {
    assert_zero_alloc(name, || {
        let mut out = [None; 3];
        black_box(map).get_ref_batch(black_box(&QUERIES), &mut out);
        assert_eq!(out, [Some(&2), None, Some(&1)]);
    });
}

fn batch_string_values(name: &str, map: &dyn BatchValueRef<str, Value = String>) {
    assert_zero_alloc(name, || {
        let mut out = [None; 4];
        let erased = black_box(map);
        let queries = black_box(&BATCH_QUERIES_WITH_DUP);
        erased.get_ref_batch(queries, &mut out);
        assert_eq!(
            out.map(|v| v.map(String::as_str)),
            [Some("GAMMA"), None, Some("ALPHA"), Some("GAMMA")]
        );
        assert_eq!(out, queries.map(|q| erased.get_ref(q)));
    });
}

fn batch_str_values(name: &str, view: &dyn BatchValueRef<str, Value = str>) {
    assert_zero_alloc(name, || {
        let mut out: [Option<&str>; 4] = [None; 4];
        let erased = black_box(view);
        let queries = black_box(&BATCH_QUERIES_WITH_DUP);
        erased.get_ref_batch(queries, &mut out);
        assert_eq!(out, [Some("GAMMA"), None, Some("ALPHA"), Some("GAMMA")]);
        assert_eq!(out, queries.map(|q| erased.get_ref(q)));
    });
}

fn word_string_pairs<C: FromIterator<(String, String)>>() -> C {
    [("alpha", "ALPHA"), ("beta", "BETA"), ("gamma", "GAMMA")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn batch_fibers(name: &str, map: &dyn BatchMultimapSliceRef<str, Value = u32>) {
    assert_zero_alloc(name, || {
        let mut out: [&[u32]; 3] = [&[9]; 3];
        black_box(map).get_values_ref_batch(black_box(&QUERIES), &mut out);
        assert_eq!(out, [&[2][..], &[], &[1]]);
    });
}

/// A map of distinct keys: the last three words.
fn distinct_entries<C: FromIterator<(String, u32)>>() -> C {
    word_entries::<Vec<_>>().into_iter().skip(1).collect()
}

fn verify_stored_batch_queries() {
    macro_rules! each {
        ($check:ident, $build:ident, $trait_name:literal; $($ty:ty),+ $(,)?) => {$({
            let collection: $ty = $build();
            $check(concat!(stringify!($ty), " as ", $trait_name), &collection);
        })+};
    }
    each!(
        batch_contains, words, "BatchContains<str>";
        FrozenOrderedSet<String>, MutableOrderedSet<String>, FrozenHashSet<String>,
        MutableHashSet<String>, FrozenOrderedBag<String>, MutableOrderedBag<String>,
        FrozenHashBag<String>, MutableHashBag<String>,
    );
    each!(
        batch_values, distinct_entries, "BatchValueRef<str>";
        FrozenOrderedMap<String, u32>, MutableOrderedMap<String, u32>, FrozenHashMap<String, u32>,
        MutableHashMap<String, u32>, AdaptiveOrderedMap<String, u32>, AdaptiveHashMap<String, u32>,
    );
    let adaptive: AdaptiveFrozenHashMap<String, u32> =
        distinct_entries::<AdaptiveHashMap<String, u32>>().freeze();
    batch_values("AdaptiveFrozenHashMap as BatchValueRef<str>", &adaptive);

    macro_rules! each_string_and_str_values {
        ($($ty:ty),+ $(,)?) => {$({
            let map: $ty = word_string_pairs();
            batch_string_values(
                concat!(stringify!($ty), " as BatchValueRef<str, Value = String>"),
                &map,
            );
            let view = StrValues(&map);
            batch_str_values(
                concat!(stringify!($ty), " StrValues as BatchValueRef<str, Value = str>"),
                &view,
            );
        })+};
    }
    each_string_and_str_values!(
        FrozenOrderedMap<String, String>,
        MutableOrderedMap<String, String>,
        FrozenHashMap<String, String>,
        MutableHashMap<String, String>,
        AdaptiveOrderedMap<String, String>,
        AdaptiveHashMap<String, String>,
    );
    let adaptive_strings: AdaptiveFrozenHashMap<String, String> =
        word_string_pairs::<AdaptiveHashMap<String, String>>().freeze();
    batch_string_values(
        "AdaptiveFrozenHashMap as BatchValueRef<str, Value = String>",
        &adaptive_strings,
    );
    let adaptive_str_view = StrValues(&adaptive_strings);
    batch_str_values(
        "AdaptiveFrozenHashMap StrValues as BatchValueRef<str, Value = str>",
        &adaptive_str_view,
    );
    each!(
        batch_fibers, distinct_entries, "BatchMultimapSliceRef<str>";
        FrozenOrderedMultimap<String, u32>, MutableOrderedMultimap<String, u32>,
        FrozenHashMultimap<String, u32>, MutableHashMultimap<String, u32>,
        FrozenOrderedSetMultimap<String, u32>, MutableOrderedSetMultimap<String, u32>,
        FrozenHashSetMultimap<String, u32>, MutableHashSetMultimap<String, u32>,
    );

    // The domain regions answer the same batch through their own bounds.
    let interval = Interval::closed(String::from("alpha"), String::from("omega"));
    batch_contains("Interval<String> as BatchContains<str>", &interval);
    batch_contains(
        "Scoped<Interval<String>> as BatchContains<str>",
        &Scoped::new(7_u8, interval),
    );
    batch_contains(
        "Scoped<FrozenHashSet<String>> as BatchContains<str>",
        &Scoped::new(7_u8, words::<FrozenHashSet<String>>()),
    );
    let product = ProductRegion::new(Interval::closed(0_u8, 3), Interval::closed(5_u8, 9));
    assert_zero_alloc("ProductRegion as BatchContains<(u8, u8)>", || {
        let mut out = [false; 3];
        black_box(&product).contains_batch(black_box(&[(1, 5), (4, 5), (3, 9)]), &mut out);
        assert_eq!(out, [true, false, true]);
    });
}

/// Adaptive maps in both of their representations, and inline sequences on
/// both sides of their spill point.
fn verify_adaptive_and_inline_queries() {
    use frost::adaptive::{
        AdaptiveHash, AdaptiveOrdered, HashRepr, InlineFrozenVec, InlineVec, OrderedRepr,
    };

    for (policy, repr) in [
        (AdaptiveOrdered::sorted_up_to(8), OrderedRepr::Sorted),
        (AdaptiveOrdered::sorted_up_to(0), OrderedRepr::Tree),
    ] {
        let mut map = AdaptiveOrderedMap::with_policy(policy);
        for (key, value) in word_entries::<Vec<(String, u32)>>() {
            map.insert(key, value);
        }
        assert_eq!(map.representation(), repr);
        assert_zero_alloc(
            &format!("AdaptiveOrderedMap ({repr:?}) get, contains_key, iter"),
            || {
                assert_eq!(map.get(black_box("gamma")), Some(&2));
                assert_eq!(map.get(black_box("zzz")), None);
                assert!(map.contains_key(black_box("beta")));
                assert_eq!(
                    black_box(&map).iter().map(|(_, value)| value).sum::<u32>(),
                    6
                );
            },
        );
    }

    for (policy, repr) in [
        (AdaptiveHash::linear_up_to(8), HashRepr::Linear),
        (AdaptiveHash::linear_up_to(0), HashRepr::Table),
    ] {
        let mut map = AdaptiveHashMap::with_policy(policy);
        for (key, value) in word_entries::<Vec<(String, u32)>>() {
            map.insert(key, value);
        }
        assert_eq!(map.representation(), repr);
        assert_zero_alloc(
            &format!("AdaptiveHashMap ({repr:?}) get, contains_key"),
            || {
                assert_eq!(map.get(black_box("gamma")), Some(&2));
                assert_eq!(map.get(black_box("zzz")), None);
                assert!(map.contains_key(black_box("alpha")));
            },
        );
        let frozen = map.freeze();
        assert_eq!(frozen.representation(), repr);
        assert_zero_alloc(
            &format!("AdaptiveFrozenHashMap ({repr:?}) get, contains_key"),
            || {
                assert_eq!(frozen.get(black_box("beta")), Some(&3));
                assert!(!frozen.contains_key(black_box("zzz")));
                assert_eq!(
                    black_box(&frozen)
                        .iter()
                        .map(|(_, value)| value)
                        .sum::<u32>(),
                    6
                );
            },
        );
    }

    for (values, inline) in [(&[1_u32, 2][..], true), (&[3, 4, 5, 6, 7][..], false)] {
        let mutable: InlineVec<u32, 4> = values.iter().copied().collect();
        assert_eq!(mutable.is_inline(), inline);
        let frozen: InlineFrozenVec<u32, 4> =
            values.iter().copied().collect::<InlineVec<_, 4>>().freeze();
        assert_eq!(frozen.is_inline(), inline);
        let last = values[values.len() - 1];
        assert_zero_alloc(
            &format!("InlineVec / InlineFrozenVec (inline = {inline}) reads"),
            || {
                assert_eq!(black_box(&mutable).as_slice(), values);
                assert_eq!(black_box(&frozen).as_slice(), values);
                assert!(frozen.as_slice().contains(black_box(&last)));
                assert_eq!(black_box(&mutable).len(), values.len());
            },
        );
    }
}

/// Scalar region and codec reads beside the batch forms above.
fn verify_region_and_codec_queries() {
    let product = ProductRegion::new(Interval::closed(0_u8, 3), Interval::closed(5_u8, 9));
    let scoped = Scoped::new(7_u8, Interval::closed(10_u32, 20));
    assert_zero_alloc("ProductRegion and Scoped scalar contains", || {
        assert!(black_box(&product).contains(black_box(&(2, 6))));
        assert!(!black_box(&product).contains(black_box(&(4, 6))));
        assert!(SetContains::contains(black_box(&scoped), black_box(&15)));
        assert!(!SetContains::contains(black_box(&scoped), black_box(&21)));
    });
    assert_zero_alloc("u64 and Interval<u32> with_word and relate", || {
        assert_eq!(black_box(41_u64).with_word(|word| *word + 1), 42);
        let left = Interval::closed(black_box(1_u32), 4);
        let right = Interval::closed(black_box(4_u32), 9);
        assert!(left.relate(&right).is_some());
        assert!(left.intersects(&right));
    });
}

#[cfg(feature = "int-set")]
fn verify_int_set_queries() {
    use frost::integer::{FrozenIntSet, IntRankedKeys, IntRankedPolicy, IntSetPolicy, IntSetRepr};

    let keys: Vec<u64> = (0..300).map(|i| 1_000 + i * 3).collect();
    for (policy, repr) in [
        (IntSetPolicy::sorted(), IntSetRepr::Sorted),
        (IntSetPolicy::dense(), IntSetRepr::Dense),
        (IntSetPolicy::roaring(), IntSetRepr::Roaring),
        (IntSetPolicy::chunked(), IntSetRepr::Chunked),
    ] {
        let set = FrozenIntSet::try_from_iter(keys.iter().copied(), policy).unwrap();
        assert_eq!(set.representation(), repr);
        assert_zero_alloc(
            &format!("FrozenIntSet<u64> ({repr:?}) contains, cardinality"),
            || {
                assert!(set.contains(black_box(&1_003)));
                assert!(!set.contains(black_box(&1_004)));
                assert!(!set.contains(black_box(&u64::MAX)));
                assert!(SetContains::contains(black_box(&set), black_box(&1_897)));
                assert_eq!(black_box(&set).cardinality(), 300);
                assert_eq!(black_box(&set).payload_bytes(), set.payload_bytes());
            },
        );
    }

    let queries = [1_003_u64, 1_004, 1_000, 1_897];
    for policy in [
        IntRankedPolicy::sorted(),
        IntRankedPolicy::dense(),
        IntRankedPolicy::chunked(),
    ] {
        let ranked = IntRankedKeys::try_from_keys(keys.clone(), policy).unwrap();
        let projected = ranked.keys_set();
        assert_zero_alloc("IntRankedKeys rank, rank_batch and key projection", || {
            let mut out = [0_usize; 4];
            ranked.rank_batch(black_box(&queries), &mut out);
            assert_eq!(out, [1, IntRankedKeys::<u64>::MISS, 0, 299]);
            assert_eq!(ranked.rank(black_box(&1_006)), Some(2));
            assert_eq!(ranked.rank(black_box(&7)), None);
            assert!(projected.contains(black_box(&1_000)));
        });
    }
}

#[cfg(feature = "int-set")]
fn verify_ranked_queries() {
    use frost::integer::{
        FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSetMultimap, IntRankedPolicy,
    };

    let queries = [7_u32, 9, 3, 7];
    for policy in [
        IntRankedPolicy::sorted(),
        IntRankedPolicy::dense(),
        IntRankedPolicy::chunked(),
    ] {
        let map =
            FrozenIntMap::try_from_entries_with_policy(vec![(3, 30), (7, 70)], policy).unwrap();
        let bag = FrozenIntBag::try_from_counts_with_policy(vec![(3, 2), (7, 1)], policy).unwrap();
        let entries = vec![(7_u32, 5), (3, 4), (7, 1), (7, 5)];
        let multi =
            FrozenIntMultimap::try_from_entries_with_policy(entries.clone(), policy).unwrap();
        let unique = FrozenIntSetMultimap::try_from_entries_with_policy(entries, policy).unwrap();

        assert_zero_alloc("FrozenIntMap scalar, batch and projection", || {
            let mut out = [None; 4];
            map.get_batch(black_box(&queries), &mut out);
            assert_eq!(out, [Some(&70), None, Some(&30), Some(&70)]);
            assert_eq!(map.get(black_box(&7)), Some(&70));
            assert_eq!(map.get(black_box(&9)), None);
            assert!(map.shares_storage_with(&black_box(map.keys_set())));
        });
        assert_zero_alloc("FrozenIntBag scalar, batch and projection", || {
            let mut out = [u64::MAX; 4];
            bag.count_batch(black_box(&queries), &mut out);
            assert_eq!(out, [1, 0, 2, 1]);
            assert_eq!(bag.count(black_box(&3)), 2);
            assert_eq!(bag.count(black_box(&9)), 0);
            assert!(bag.shares_storage_with(&black_box(bag.keys_set())));
        });

        macro_rules! check_fibers {
            ($map:ident, $expected:expr) => {{
                assert_zero_alloc(stringify!($map), || {
                    let expected: &[i32] = $expected;
                    let mut out: [&[i32]; 4] = [&[-1]; 4];
                    $map.get_values_batch(black_box(&queries), &mut out);
                    assert_eq!(out, [expected, &[], &[4], expected]);
                    assert_eq!($map.get_values(black_box(&7)), expected);
                    assert!($map.get_values(black_box(&9)).is_empty());
                    assert!($map.shares_storage_with(&black_box($map.keys_set())));
                });
            }};
        }
        check_fibers!(multi, &[5, 1, 5]);
        check_fibers!(unique, &[1, 5]);
    }
}

#[cfg(feature = "int-set")]
fn verify_profile_bimap_queries_and_inverse() {
    use frost::profile::{Encoded, FrozenBimap, Hashed, Stored};
    use std::hash::{BuildHasherDefault, DefaultHasher};
    type H = Hashed<BuildHasherDefault<DefaultHasher>>;

    macro_rules! lookup {
        ($map:expr, $key:expr, $method:ident, borrowed) => {
            $map.$method(black_box(&$key)).copied()
        };
        ($map:expr, $key:expr, $method:ident, decoded) => {
            $map.$method(black_box(&$key))
        };
    }
    macro_rules! check {
        ($left:ty, $right:ty, $get_right:ident $right_view:ident, $get_left:ident $left_view:ident) => {{
            type Map = FrozenBimap<u32, u32, $left, $right>;
            let model = Map::try_from_pairs(vec![(1, 90), (7, 30)]).unwrap();
            let mut map = Some(Map::try_from_pairs(vec![(7, 30), (1, 90)]).unwrap());
            assert_zero_alloc(
                concat!(stringify!($left), " x ", stringify!($right)),
                || {
                    let current = black_box(map.take().unwrap());
                    assert_eq!(current, model);
                    assert_eq!(lookup!(current, 1, $get_right, $right_view), Some(90));
                    assert_eq!(lookup!(current, 30, $get_left, $left_view), Some(7));
                    assert_eq!(lookup!(current, 0, $get_right, $right_view), None);
                    assert_eq!(lookup!(current, 0, $get_left, $left_view), None);
                    assert!(black_box(current.left_set()).contains(&7));
                    assert!(black_box(current.right_set()).contains(&90));
                    let inverse = black_box(current.inverse());
                    assert!(inverse.contains_left(black_box(&30)));
                    assert!(inverse.contains_right(black_box(&7)));
                    map = Some(inverse.inverse());
                },
            );
        }};
    }
    check!(Stored, Stored, get_by_left borrowed, get_by_right borrowed);
    check!(Stored, H, get_by_left borrowed, get_by_right borrowed);
    check!(Stored, Encoded, decode_by_left decoded, get_by_right borrowed);
    check!(H, Stored, get_by_left borrowed, get_by_right borrowed);
    check!(H, H, get_by_left borrowed, get_by_right borrowed);
    check!(H, Encoded, decode_by_left decoded, get_by_right borrowed);
    check!(Encoded, Stored, get_by_left borrowed, decode_by_right decoded);
    check!(Encoded, H, get_by_left borrowed, decode_by_right decoded);
    check!(Encoded, Encoded, decode_by_left decoded, decode_by_right decoded);
}

#[cfg(feature = "prefix")]
fn verify_prefix_queries() {
    use frost::prefix::{FrozenPrefixMap, FrozenPrefixSet};
    let set: FrozenPrefixSet<String> = ["a", "abc", "z"].map(String::from).into_iter().collect();
    let map: FrozenPrefixMap<String, u32> = [(String::from("a"), 1), (String::from("abc"), 2)]
        .into_iter()
        .collect();
    assert_zero_alloc("prefix contains", || {
        assert!(set.contains(black_box("abc")));
    });
    assert_zero_alloc("prefix get_ref", || {
        assert_eq!(map.get_ref(black_box("abc")), Some(&2));
    });
    assert_zero_alloc("longest_prefix", || {
        assert_eq!(set.longest_prefix(black_box("abcd")), Some("abc"));
    });
    assert_zero_alloc("longest_prefix_entry", || {
        assert_eq!(
            map.longest_prefix_entry(black_box("abcd")),
            Some(("abc", &2))
        );
    });
    assert_zero_alloc("common_prefixes", || {
        assert!(set.common_prefixes(black_box("abcd")).eq(["a", "abc"]));
    });
    assert_zero_alloc("prefix_count", || {
        assert_eq!(set.prefix_count(black_box("a")), 2);
    });
    assert_zero_alloc("values_with_prefix", || {
        assert_eq!(map.values_with_prefix(black_box("a")), &[1, 2]);
    });
}

#[cfg(feature = "mphf")]
fn verify_mphf_queries() {
    use frost::mphf::{FrozenMphfMap, FrozenMphfSet};
    let set = FrozenMphfSet::try_from_unique(vec![String::from("abc")]).unwrap();
    let map = FrozenMphfMap::try_from_unique_entries(vec![(String::from("abc"), 42)]).unwrap();
    assert_zero_alloc("mphf contains", || assert!(set.contains(black_box("abc"))));
    assert_zero_alloc("mphf get_ref", || {
        assert_eq!(map.get_ref(black_box("abc")), Some(&42));
    });
    assert_zero_alloc("mphf get", || {
        assert_eq!(set.get(black_box("abc")).map(String::as_str), Some("abc"));
    });
    assert_zero_alloc("mphf map get", || {
        assert_eq!(map.get(black_box("abc")), Some(&42));
    });
    assert_zero_alloc("mphf contains_ref_batch", || {
        let mut out = [false, true];
        set.contains_ref_batch(black_box(&["abc", "absent"]), &mut out);
        assert_eq!(out, [true, false]);
    });
}

#[cfg(feature = "succinct")]
fn verify_succinct_queries() {
    use frost::succinct::{FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet};
    let set = FrozenEliasFanoSet::try_from_iter([2u32, 8, 130]).unwrap();
    let map = FrozenEliasFanoMap::try_from_iter([(8u32, 42)]).unwrap();
    let bits = FrozenRankSelectBitSet::try_from_ones(160, [2, 8, 130]).unwrap();
    assert_zero_alloc("elias-fano contains", || {
        assert!(set.contains(black_box(&8)));
    });
    assert_zero_alloc("elias-fano get_ref", || {
        assert_eq!(map.get_ref(black_box(&8)), Some(&42));
    });
    assert_zero_alloc("elias-fano rank", || assert_eq!(set.rank(black_box(&8)), 1));
    assert_zero_alloc("elias-fano select", || {
        assert_eq!(set.select(black_box(2)), Some(130));
    });
    assert_zero_alloc("next_geq", || {
        assert_eq!(set.next_geq(black_box(&9)), Some(130));
    });
    assert_zero_alloc("prev_leq", || {
        assert_eq!(set.prev_leq(black_box(&9)), Some(8));
    });
    assert_zero_alloc("bitset contains", || assert!(bits.contains(black_box(130))));
    assert_zero_alloc("rank1", || assert_eq!(bits.rank1(black_box(130)), 2));
    assert_zero_alloc("rank0", || assert_eq!(bits.rank0(black_box(130)), 128));
    assert_zero_alloc("select1", || {
        assert_eq!(bits.select1(black_box(2)), Some(130));
    });
    assert_zero_alloc("select0", || {
        assert_eq!(bits.select0(black_box(2)), Some(3));
    });
}

#[cfg(feature = "lpm")]
fn verify_lpm_queries() {
    use frost::lpm::{BatchLpm, FrozenLpmMap, FrozenLpmSet, Ipv4Net};
    use std::net::Ipv4Addr;
    let addr = Ipv4Addr::new(10, 1, 2, 3);
    let broad = Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 8).unwrap();
    let narrow = Ipv4Net::new(Ipv4Addr::new(10, 1, 0, 0), 16).unwrap();
    let rules = FrozenLpmMap::try_from_entries(vec![(broad, 1), (narrow, 2)]).unwrap();
    let set = FrozenLpmSet::try_from_prefixes(vec![broad, narrow]).unwrap();
    assert_zero_alloc("lpm contains", || assert!(set.contains(black_box(&narrow))));
    assert_zero_alloc("contains_addr", || {
        assert!(rules.contains_addr(black_box(&addr)));
    });
    assert_zero_alloc("longest_match", || {
        assert_eq!(rules.longest_match(black_box(&addr)), Some((&narrow, &2)));
    });
    assert_zero_alloc("exact_match", || {
        assert_eq!(rules.exact_match(black_box(&broad)), Some((&broad, &1)));
    });
    assert_zero_alloc("all_matches", || {
        assert!(
            rules
                .all_matches(black_box(&addr))
                .eq([(&narrow, &2), (&broad, &1)])
        );
    });
    assert_zero_alloc("subnets", || {
        assert!(
            rules
                .subnets(black_box(&broad))
                .eq([(&broad, &1), (&narrow, &2)])
        );
    });
    assert_zero_alloc("supernets", || {
        assert!(
            rules
                .supernets(black_box(&narrow))
                .eq([(&narrow, &2), (&broad, &1)])
        );
    });
    assert_zero_alloc("longest_match_batch", || {
        let mut out = [None; 2];
        rules.longest_match_batch(black_box(&[addr, Ipv4Addr::LOCALHOST]), &mut out);
        assert_eq!(out, [Some((&narrow, &2)), None]);
    });
}

#[cfg(feature = "mphf")]
fn verify_static_function_queries() {
    use frost::mphf::FrozenStaticFunc;
    let strings = FrozenStaticFunc::try_from_entries(vec![("alpha".to_owned(), 17)]).unwrap();
    let bytes = FrozenStaticFunc::try_from_entries(vec![(b"alpha".to_vec(), 23)]).unwrap();
    assert_zero_alloc("static function str member", || {
        assert_eq!(strings.eval_unchecked_member(black_box("alpha")), &17);
    });
    assert_zero_alloc("static function str nonempty", || {
        assert_eq!(strings.eval_if_nonempty(black_box("alpha")), Some(&17));
    });
    assert_zero_alloc("static function bytes member", || {
        assert_eq!(
            bytes.eval_unchecked_member(black_box(b"alpha".as_slice())),
            &23
        );
    });
    assert_zero_alloc("static function bytes nonempty", || {
        assert_eq!(
            bytes.eval_if_nonempty(black_box(b"alpha".as_slice())),
            Some(&23)
        );
    });
}

#[cfg(feature = "filter")]
fn verify_filter_queries() {
    use frost::filter::{
        BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
        FrozenXor16, Prefiltered,
    };
    use frost::read::MayContain;

    macro_rules! borrowed_reads {
        ($filter:ident $(, $config:expr)?) => {{
            let strings = $filter::try_from_keys(vec!["alpha".to_owned()] $(, $config)?).unwrap();
            let bytes = $filter::try_from_keys(vec![b"alpha".to_vec()] $(, $config)?).unwrap();
            assert_zero_alloc(concat!(stringify!($filter), " str"), || {
                assert!(strings.may_contain(black_box("alpha")));
            });
            assert_zero_alloc(concat!(stringify!($filter), " bytes"), || {
                assert!(bytes.may_contain(black_box(b"alpha".as_slice())));
            });
        }};
    }
    borrowed_reads!(FrozenBinaryFuse8);
    borrowed_reads!(FrozenBinaryFuse16);
    borrowed_reads!(FrozenXor8);
    borrowed_reads!(FrozenXor16);
    borrowed_reads!(
        FrozenBlockedBloom,
        BlockedBloomConfig::bits_per_key(10).unwrap()
    );

    let set = Prefiltered::try_build_set(
        words::<FrozenOrderedSet<String>>(),
        FrozenBinaryFuse8::try_from_keys,
    )
    .unwrap();
    let map = Prefiltered::try_build_map(
        word_entries::<FrozenOrderedMap<String, u32>>(),
        FrozenBinaryFuse8::try_from_keys,
    )
    .unwrap();
    let (hit, expected) = map.inner().iter().next().unwrap();
    let hit = hit.as_str();
    assert!(set.inner().contains(hit));
    let miss = ["absent", "unused", "missing"]
        .into_iter()
        .find(|q| !set.filter().may_contain(*q) && !map.filter().may_contain(*q))
        .expect("fixture includes a definite negative in both filters");
    assert_zero_alloc("prefilter set hit", || {
        assert!(set.contains(black_box(hit)));
    });
    assert_zero_alloc("prefilter set definite negative", || {
        assert!(!set.contains(black_box(miss)));
    });
    assert_zero_alloc("prefilter map hit", || {
        assert_eq!(map.get_ref(black_box(hit)), Some(expected));
    });
    assert_zero_alloc("prefilter map definite negative", || {
        assert!(map.get_ref(black_box(miss)).is_none());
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
    if !should_run("zero_alloc_queries") {
        return;
    }
    #[cfg(feature = "prefix")]
    verify_prefix_queries();
    #[cfg(feature = "mphf")]
    verify_mphf_queries();
    #[cfg(feature = "mphf")]
    verify_static_function_queries();
    #[cfg(feature = "filter")]
    verify_filter_queries();
    #[cfg(feature = "succinct")]
    verify_succinct_queries();
    #[cfg(feature = "lpm")]
    verify_lpm_queries();
    verify_positive_alloc_and_realloc_controls();
    #[cfg(feature = "int-set")]
    {
        verify_int_set_queries();
        verify_ranked_queries();
        verify_profile_bimap_queries_and_inverse();
    }
    verify_adaptive_and_inline_queries();
    verify_region_and_codec_queries();
    verify_string_interval_queries();
    verify_bytes_interval_queries();
    verify_newtype_and_ordered_range_queries();
    verify_ordered_range_static_zero_alloc();
    verify_stored_ordered_range_queries();
    verify_stored_bag_queries();
    verify_stored_multimap_queries();
    verify_stored_set_multimap_queries();
    verify_stored_bimap_queries();
    verify_stored_batch_queries();
    let measured = MEASURED.load(std::sync::atomic::Ordering::Relaxed);
    println!(
        "zero_alloc_queries: {measured} hot paths x {CALIBRATION_RUNS}/{CALIBRATION_RUNS} runs, \
         0 allocations and 0 reallocations each; fresh-allocation and reallocation controls passed"
    );
}
