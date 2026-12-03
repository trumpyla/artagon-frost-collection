//! Zero-allocation borrowed query verification using the pinned `stats_alloc`
//! global allocator wrapper under `#![forbid(unsafe_code)]`.
//!
//! Run in both debug and `--release`:
//! - `cargo test -p frost-collections --test zero_alloc_queries --all-features --locked`
//! - `cargo test -p frost-collections --test zero_alloc_queries --all-features --release --locked`
#![forbid(unsafe_code)]
#![cfg(all(feature = "std", feature = "domain"))]

use core::hint::black_box;
use core::ops::Bound;
use frost::domain::{
    Interval, OrderedRange, QueryRange, WordCodec, by_bounds, by_endpoint_bounds, newtype_domain,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const CALIBRATION_RUNS: usize = 50;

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

fn main() {
    verify_positive_alloc_and_realloc_controls();
    verify_string_interval_queries();
    verify_bytes_interval_queries();
    verify_newtype_and_ordered_range_queries();
    verify_ordered_range_static_zero_alloc();
}
