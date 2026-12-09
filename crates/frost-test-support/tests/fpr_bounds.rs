//! Conformance tests for Phase E6 `FprBounds`, `ConstantHashKey`, and plain-data
//! filter calibration corpora (`design/05` §6.2, `design/04` §5.1).
#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use frost_test_support::exotic_workloads::{
    FILTER_4K_LEN, FILTER_100K_LEN, FILTER_QUERY_1M_LEN, FILTER_QUERY_100K_LEN, FilterU64Corpus,
    filter_random_u64_4k_q1m, filter_random_u64_4k_q100k, filter_random_u64_100k_q1m,
    filter_random_u64_100k_q100k, filter_random_u64_corpus,
};
use frost_test_support::fpr_bounds::{
    ALL_NORMATIVE_FPR_BOUNDS, BLOCKED_BLOOM_10_BOUNDS, BLOCKED_BLOOM_12_BOUNDS, CONSTANT_HASH_WORD,
    ConstantHashKey, FUSE8_BOUNDS, FUSE16_BOUNDS, FprBounds, FprCheckFailure, FprEnvelope,
    XOR8_BOUNDS, XOR16_BOUNDS,
};
use frost_test_support::trackers::DropTracker;

#[derive(Default)]
struct RecordingHasher {
    events: Vec<u64>,
}

impl Hasher for RecordingHasher {
    fn finish(&self) -> u64 {
        self.events.first().copied().unwrap_or(0)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut acc = 0_u64;
        for &b in bytes {
            acc = (acc << 8) | u64::from(b);
        }
        self.events.push(acc);
    }

    fn write_u64(&mut self, i: u64) {
        self.events.push(i);
    }
}

#[test]
fn normative_fpr_bounds_constants_match_design_table() {
    let fuse8: FprEnvelope = FUSE8_BOUNDS;
    assert_eq!(fuse8.primary_build_len, 100_000);
    assert_eq!(fuse8.secondary_build_len, None);
    assert_eq!(fuse8.query_len, 100_000);
    assert_eq!(fuse8.hash_probes, None);
    assert_eq!((fuse8.min_fp, fuse8.max_fp), (290, 500));
    assert_eq!(fuse8.upper_cap, None);
    assert_eq!(fuse8.effective_upper_cap(), 500);
    assert!((fuse8.max_bits_per_key - 9.6).abs() < f64::EPSILON);
    assert!(fuse8.accepts_build_len(100_000));
    assert!(!fuse8.accepts_build_len(4_000));

    assert_eq!(XOR8_BOUNDS.primary_build_len, 4_000);
    assert_eq!(XOR8_BOUNDS.secondary_build_len, Some(100_000));
    assert_eq!(XOR8_BOUNDS.query_len, 100_000);
    assert_eq!((XOR8_BOUNDS.min_fp, XOR8_BOUNDS.max_fp), (290, 500));
    assert!((XOR8_BOUNDS.max_bits_per_key - 10.2).abs() < f64::EPSILON);
    assert!(XOR8_BOUNDS.accepts_build_len(4_000));
    assert!(XOR8_BOUNDS.accepts_build_len(100_000));
    assert!(!XOR8_BOUNDS.accepts_build_len(1_000));

    assert_eq!(FUSE16_BOUNDS.primary_build_len, 100_000);
    assert_eq!(FUSE16_BOUNDS.secondary_build_len, None);
    assert_eq!(FUSE16_BOUNDS.query_len, 1_000_000);
    assert_eq!((FUSE16_BOUNDS.min_fp, FUSE16_BOUNDS.max_fp), (0, 45));
    assert!((FUSE16_BOUNDS.max_bits_per_key - 19.2).abs() < f64::EPSILON);

    assert_eq!(XOR16_BOUNDS.primary_build_len, 4_000);
    assert_eq!(XOR16_BOUNDS.secondary_build_len, Some(100_000));
    assert_eq!(XOR16_BOUNDS.query_len, 1_000_000);
    assert_eq!((XOR16_BOUNDS.min_fp, XOR16_BOUNDS.max_fp), (0, 45));
    assert!((XOR16_BOUNDS.max_bits_per_key - 20.4).abs() < f64::EPSILON);
    assert!(XOR16_BOUNDS.accepts_build_len(4_000));
    assert!(XOR16_BOUNDS.accepts_build_len(100_000));

    assert_eq!(BLOCKED_BLOOM_10_BOUNDS.primary_build_len, 100_000);
    assert_eq!(BLOCKED_BLOOM_10_BOUNDS.query_len, 100_000);
    assert_eq!(BLOCKED_BLOOM_10_BOUNDS.hash_probes, Some(7));
    assert_eq!(
        (
            BLOCKED_BLOOM_10_BOUNDS.min_fp,
            BLOCKED_BLOOM_10_BOUNDS.max_fp
        ),
        (805, 1_114)
    );
    assert_eq!(BLOCKED_BLOOM_10_BOUNDS.upper_cap, Some(1_150));
    assert_eq!(BLOCKED_BLOOM_10_BOUNDS.effective_upper_cap(), 1_150);
    assert!((BLOCKED_BLOOM_10_BOUNDS.max_bits_per_key - 10.5).abs() < f64::EPSILON);

    assert_eq!(BLOCKED_BLOOM_12_BOUNDS.primary_build_len, 100_000);
    assert_eq!(BLOCKED_BLOOM_12_BOUNDS.query_len, 100_000);
    assert_eq!(BLOCKED_BLOOM_12_BOUNDS.hash_probes, Some(8));
    assert_eq!(
        (
            BLOCKED_BLOOM_12_BOUNDS.min_fp,
            BLOCKED_BLOOM_12_BOUNDS.max_fp
        ),
        (307, 509)
    );
    assert_eq!(BLOCKED_BLOOM_12_BOUNDS.upper_cap, Some(550));
    assert_eq!(BLOCKED_BLOOM_12_BOUNDS.effective_upper_cap(), 550);
    assert!((BLOCKED_BLOOM_12_BOUNDS.max_bits_per_key - 12.5).abs() < f64::EPSILON);

    assert_eq!(ALL_NORMATIVE_FPR_BOUNDS.len(), 6);
}

#[test]
fn fpr_bounds_check_enforces_zero_fn_fp_envelopes_upper_caps_and_bits_per_key() {
    for bounds in ALL_NORMATIVE_FPR_BOUNDS {
        assert_eq!(bounds.check(0, bounds.min_fp, 0.0), Ok(()));
        assert_eq!(
            bounds.check(0, bounds.max_fp, bounds.max_bits_per_key),
            Ok(())
        );
        let mid_fp = usize::midpoint(bounds.min_fp, bounds.max_fp);
        bounds.assert_valid(0, mid_fp, bounds.max_bits_per_key);

        // Mandatory 0 false negatives.
        let fn_err = bounds
            .check(1, mid_fp, bounds.max_bits_per_key)
            .expect_err("fn_count > 0 must fail");
        assert_eq!(fn_err, FprCheckFailure::FalseNegatives { fn_count: 1 });
        assert!(fn_err.to_string().contains("0 false negatives"));
        assert_eq!(
            bounds.check_within_upper_cap(3, mid_fp, 1.0),
            Err(FprCheckFailure::FalseNegatives { fn_count: 3 })
        );
        let panic_res = std::panic::catch_unwind(|| {
            bounds.assert_valid(1, mid_fp, bounds.max_bits_per_key);
        });
        assert!(panic_res.is_err());

        // Lower FP bound when min_fp > 0.
        if bounds.min_fp > 0 {
            let below = bounds
                .check(0, bounds.min_fp - 1, 1.0)
                .expect_err("fp below min_fp must fail");
            assert_eq!(
                below,
                FprCheckFailure::FalsePositivesBelowMin {
                    fp_count: bounds.min_fp - 1,
                    min_fp: bounds.min_fp,
                }
            );
            assert!(below.to_string().contains("below inclusive minimum"));
        }

        // Upper statistical FP bound.
        let above = bounds
            .check(0, bounds.max_fp + 1, 1.0)
            .expect_err("fp above max_fp must fail");
        assert_eq!(
            above,
            FprCheckFailure::FalsePositivesAboveMax {
                fp_count: bounds.max_fp + 1,
                max_fp: bounds.max_fp,
                upper_cap: bounds.upper_cap,
            }
        );
        assert!(above.to_string().contains("exceeds inclusive maximum"));

        // Space bound below, at, and above ceiling, plus NaN / infinity / negative rejections.
        let over_bpk = bounds.max_bits_per_key + 0.001;
        let bpk_err = bounds
            .check(0, mid_fp, over_bpk)
            .expect_err("bits_per_key above ceiling must fail");
        assert_eq!(
            bpk_err,
            FprCheckFailure::BitsPerKeyExceeded {
                bits_per_key: over_bpk,
                max_bits_per_key: bounds.max_bits_per_key,
            }
        );
        assert!(bpk_err.to_string().contains("bits_per_key"));

        for bad_bpk in [-0.000_1_f64, -10.0, f64::INFINITY, f64::NEG_INFINITY] {
            let err = bounds
                .check(0, mid_fp, bad_bpk)
                .expect_err("non-finite or negative bits_per_key must fail");
            assert_eq!(
                err,
                FprCheckFailure::InvalidBitsPerKey {
                    bits_per_key: bad_bpk
                }
            );
            assert!(err.to_string().contains("finite and non-negative"));
        }
        let nan_err = bounds
            .check(0, mid_fp, f64::NAN)
            .expect_err("NaN bits_per_key must fail");
        assert!(
            matches!(nan_err, FprCheckFailure::InvalidBitsPerKey { bits_per_key } if bits_per_key.is_nan())
        );
    }

    // Verify engineering upper_cap window on BlockedBloom 10 b/k ([805, 1114], cap 1150)
    // and 12 b/k ([307, 509], cap 550).
    check_engineering_cap(&BLOCKED_BLOOM_10_BOUNDS, 1_114, 1_150);
    check_engineering_cap(&BLOCKED_BLOOM_12_BOUNDS, 509, 550);
}

fn check_engineering_cap(bounds: &FprBounds, max_fp: usize, cap: usize) {
    assert!(
        bounds
            .check(0, max_fp + 1, bounds.max_bits_per_key)
            .is_err()
    );
    assert_eq!(
        bounds.check_within_upper_cap(0, max_fp + 1, bounds.max_bits_per_key),
        Ok(())
    );
    assert_eq!(
        bounds.check_within_upper_cap(0, cap, bounds.max_bits_per_key),
        Ok(())
    );
    assert_eq!(
        bounds.check_within_upper_cap(0, cap + 1, bounds.max_bits_per_key),
        Err(FprCheckFailure::FalsePositivesAboveMax {
            fp_count: cap + 1,
            max_fp: cap,
            upper_cap: Some(cap),
        })
    );
}

#[test]
fn constant_hash_key_collides_all_hashes_while_preserving_equality_and_order() {
    let mut reference_hasher = DefaultHasher::new();
    ConstantHashKey::new(0_u64).hash(&mut reference_hasher);
    let expected_digest = reference_hasher.finish();

    let mut hash_set = HashSet::new();
    let mut btree_set = BTreeSet::new();
    for raw in 0_u64..128 {
        let key = ConstantHashKey::from(raw);
        assert_eq!(*key.get(), raw);
        assert_eq!(*key.as_ref(), raw);
        assert_eq!(key.into_inner(), raw);

        let mut std_hasher = DefaultHasher::new();
        key.hash(&mut std_hasher);
        assert_eq!(std_hasher.finish(), expected_digest);

        let mut recorder = RecordingHasher::default();
        key.hash(&mut recorder);
        assert_eq!(recorder.events, vec![CONSTANT_HASH_WORD]);

        assert!(hash_set.insert(key));
        assert!(btree_set.insert(key));
        // Duplicate logical key collapses under Eq/Ord despite colliding Hash.
        assert!(!hash_set.insert(ConstantHashKey(raw)));
        assert!(!btree_set.insert(ConstantHashKey(raw)));
    }
    assert_eq!(hash_set.len(), 128);
    assert_eq!(btree_set.len(), 128);
    assert_eq!(ConstantHashKey::<u64>::default(), ConstantHashKey(0));

    let ordered: Vec<u64> = btree_set
        .into_iter()
        .map(ConstantHashKey::into_inner)
        .collect();
    assert!(ordered.windows(2).all(|w| w[0] < w[1]));

    // Non-Clone DropTracked<u64> works inside ConstantHashKey without leaks.
    let tracker = DropTracker::default();
    {
        let k1 = ConstantHashKey::new(tracker.track(10_u64));
        let k2 = ConstantHashKey::new(tracker.track(20_u64));
        assert_ne!(k1, k2);
        assert!(k1 < k2);
        let mut h1 = RecordingHasher::default();
        let mut h2 = RecordingHasher::default();
        k1.hash(&mut h1);
        k2.hash(&mut h2);
        assert_eq!(h1.events, h2.events);
        tracker.assert_counts(2, 0);
    }
    tracker.assert_all_dropped(2);
}

fn assert_corpus_disjoint_and_unique(
    corpus: &FilterU64Corpus,
    expected_n: usize,
    expected_q: usize,
) {
    let FilterU64Corpus {
        keys,
        absent_queries,
    } = corpus;
    assert_eq!(keys.len(), expected_n);
    assert_eq!(absent_queries.len(), expected_q);

    if expected_n >= 8 {
        let mut sorted_keys = keys.clone();
        sorted_keys.sort_unstable();
        assert_ne!(
            keys, &sorted_keys,
            "filter build keys must be in pseudorandom order, not pre-sorted"
        );
    }

    // Sorting the union of build keys and absent queries checks in O((n+Q) log(n+Q))
    // that keys are distinct, absent_queries are distinct, and keys ∩ absent_queries == ∅.
    let mut combined = Vec::with_capacity(expected_n + expected_q);
    combined.extend_from_slice(keys);
    combined.extend_from_slice(absent_queries);
    combined.sort_unstable();
    assert!(
        combined.windows(2).all(|w| w[0] < w[1]),
        "build keys and absent queries must be 100% distinct and mutually disjoint"
    );
}

#[test]
fn filter_random_u64_corpora_are_deterministic_distinct_and_strictly_disjoint() {
    let c_4k_100k = filter_random_u64_4k_q100k();
    assert_eq!(c_4k_100k, filter_random_u64_4k_q100k());
    assert_corpus_disjoint_and_unique(&c_4k_100k, FILTER_4K_LEN, FILTER_QUERY_100K_LEN);

    let c_100k_100k = filter_random_u64_100k_q100k();
    assert_eq!(c_100k_100k, filter_random_u64_100k_q100k());
    assert_corpus_disjoint_and_unique(&c_100k_100k, FILTER_100K_LEN, FILTER_QUERY_100K_LEN);

    let c_100k_1m = filter_random_u64_100k_q1m();
    assert_corpus_disjoint_and_unique(&c_100k_1m, FILTER_100K_LEN, FILTER_QUERY_1M_LEN);

    let c_4k_1m = filter_random_u64_4k_q1m();
    assert_corpus_disjoint_and_unique(&c_4k_1m, FILTER_4K_LEN, FILTER_QUERY_1M_LEN);

    // Check full-width 64-bit avalanche bit balance across 100,000 generated keys.
    let total_ones: u64 = c_100k_100k
        .keys
        .iter()
        .map(|k| u64::from(k.count_ones()))
        .sum();
    let expected_ones = 32_u64 * 100_000;
    assert!(
        total_ones.abs_diff(expected_ones) < 15_000,
        "unexpected bit bias in generated u64 keys: total_ones={total_ones}"
    );

    // Edge sizes (n = 0, n = 1, absent_q = 0) work cleanly without panicking.
    let empty_build = filter_random_u64_corpus(0, 64, 0x1234_5678);
    assert_corpus_disjoint_and_unique(&empty_build, 0, 64);
    let singleton = filter_random_u64_corpus(1, 1, 0x1234_5678);
    assert_corpus_disjoint_and_unique(&singleton, 1, 1);
    let empty_queries = filter_random_u64_corpus(64, 0, 0x1234_5678);
    assert_corpus_disjoint_and_unique(&empty_queries, 64, 0);
}
