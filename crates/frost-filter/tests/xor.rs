//! Behavior and §6.2 calibration tests for `FrozenXor8` and `FrozenXor16`
//! (`T63`, `[FILTER-NO-FN]`, `[FILTER-NON-SET]`).

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_core::SnapshotValue;
use frost_core::read::MayContain;
use frost_filter::{FilterError, FilterPolicy, FrozenXor8, FrozenXor16};
use frost_test_support::exotic_workloads::{
    FilterU64Corpus, filter_random_u64_4k_q1m, filter_random_u64_4k_q100k,
    filter_random_u64_100k_q1m, filter_random_u64_100k_q100k,
};
use frost_test_support::fpr_bounds::{ConstantHashKey, FprBounds, XOR8_BOUNDS, XOR16_BOUNDS};
use frost_test_support::trackers::DropTracker;

macro_rules! filter_suite {
    ($module:ident, $filter:ident, $bits:expr) => {
        mod $module {
            use super::*;

            fn build(keys: Vec<u64>, seed: u64) -> $filter<u64> {
                $filter::try_from_keys_with_policy(keys, FilterPolicy::new().with_seed(seed))
                    .unwrap_or_else(|rejected| {
                        panic!("build failed: {:?}", rejected.into_parts().1)
                    })
            }

            /// Smallest seed whose policy with `max_retries` fails on `keys`.
            fn failing_seed(keys: &[u64], max_retries: u32) -> u64 {
                (0..400_000_u64)
                    .find(|&seed| {
                        let policy = FilterPolicy::new()
                            .with_seed(seed)
                            .with_max_retries(max_retries);
                        $filter::try_from_keys_with_policy(keys.to_vec(), policy).is_err()
                    })
                    .expect("a seed whose attempts all fail exists for 100 keys")
            }

            #[test]
            fn empty_input_builds_an_empty_filter() {
                let filter = $filter::<u64>::try_from_keys(Vec::new()).expect("empty build");
                assert_eq!(filter.exact_len(), 0);
                assert!(filter.is_empty());
                assert_eq!(filter.slots(), 0);
                assert_eq!(filter.retained_bytes(), size_of::<$filter<u64>>());
                assert_eq!(filter.bits_per_key(), 0.0);
                assert_eq!(filter.false_positive_bound(), 0.0);
                assert!((0..10_000_u64).all(|key| !filter.may_contain(&key)));
                let empty_strings =
                    $filter::<String>::try_from_keys(Vec::new()).expect("empty build");
                assert!(!empty_strings.may_contain(""));
            }

            #[test]
            fn singleton_and_duplicate_only_inputs_keep_their_key() {
                let single = build(vec![42], 1);
                assert_eq!(single.exact_len(), 1);
                assert!(single.may_contain(&42));

                let duplicates = build(vec![7; 64], 2);
                assert_eq!(duplicates.exact_len(), 1);
                assert!(duplicates.may_contain(&7));

                let mixed = build(vec![1, 2, 2, 3, 3, 3], 3);
                assert_eq!(mixed.exact_len(), 3);
                assert!([1, 2, 3].iter().all(|key| mixed.may_contain(key)));
            }

            #[test]
            fn no_false_negatives_across_sizes_and_seeds() {
                for n in 1..=96_u64 {
                    for seed in 0..6 {
                        let keys: Vec<u64> =
                            (0..n).map(|key| key.wrapping_mul(0x9e37_79b9)).collect();
                        let filter = build(keys.clone(), seed);
                        assert_eq!(filter.exact_len(), keys.len());
                        assert!(
                            keys.iter().all(|key| filter.may_contain(key)),
                            "n={n} seed={seed}"
                        );
                    }
                }
                let keys: Vec<u64> = (0..20_000).map(|key| key * 3 + 1).collect();
                let filter = build(keys.clone(), 0xfeed);
                assert!(keys.iter().all(|key| filter.may_contain(key)));
            }

            #[test]
            fn borrowed_str_and_byte_queries_match_owned_queries() {
                let names: Vec<String> =
                    (0..500).map(|index| format!("urn:frost:{index}")).collect();
                let filter = $filter::try_from_keys(names.clone()).expect("build strings");
                let bytes: Vec<Vec<u8>> =
                    names.iter().map(|name| name.clone().into_bytes()).collect();
                let byte_filter = $filter::try_from_keys(bytes).expect("build bytes");
                for index in 0..2_000 {
                    let owned = format!("urn:frost:{index}");
                    let borrowed = filter.may_contain(owned.as_str());
                    assert_eq!(borrowed, filter.may_contain(&owned));
                    let owned_bytes = owned.clone().into_bytes();
                    assert_eq!(
                        byte_filter.may_contain(owned_bytes.as_slice()),
                        byte_filter.may_contain(&owned_bytes)
                    );
                    if index < 500 {
                        assert!(borrowed);
                        assert!(byte_filter.may_contain(owned_bytes.as_slice()));
                    }
                }
            }

            #[test]
            fn batch_queries_match_scalar_queries() {
                let empty = $filter::<u64>::try_from_keys(Vec::new()).expect("empty build");
                let mut empty_out = [true; 7];
                empty.may_contain_batch(&[1_u64, 2, 3, 4, 5, 6, 7], &mut empty_out);
                assert_eq!(empty_out, [false; 7]);
                let mut empty_ref_out = [true; 7];
                empty.may_contain_ref_batch(&[&1, &2, &3, &4, &5, &6, &7], &mut empty_ref_out);
                assert_eq!(empty_ref_out, [false; 7]);

                let filter = build((0..1_000).collect(), 9);
                let queries: Vec<u64> = (0..4_003).collect();
                let refs: Vec<&u64> = queries.iter().collect();
                for len in [0_usize, 1, 2, 3, 4, 5, 6, 7, 13, queries.len()] {
                    let mut out = vec![true; len];
                    filter.may_contain_batch(&queries[..len], &mut out);
                    let mut ref_out = vec![true; len];
                    filter.may_contain_ref_batch(&refs[..len], &mut ref_out);
                    for (index, query) in queries[..len].iter().enumerate() {
                        assert_eq!(out[index], filter.may_contain(query));
                        assert_eq!(ref_out[index], out[index]);
                    }
                }
            }

            #[test]
            fn batch_length_mismatch_panics_before_writing() {
                let filter = build((0..100).collect(), 4);
                let mut out = [false, true, false];
                let result = catch_unwind(AssertUnwindSafe(|| {
                    filter.may_contain_batch(&[1_u64, 2], &mut out);
                }));
                assert!(result.is_err());
                assert_eq!(out, [false, true, false]);

                let (one, two) = (1_u64, 2_u64);
                let mut ref_out = [true];
                let result = catch_unwind(AssertUnwindSafe(|| {
                    filter.may_contain_ref_batch(&[&one, &two], &mut ref_out);
                }));
                assert!(result.is_err());
                assert_eq!(ref_out, [true]);
            }

            #[test]
            fn retry_exhaustion_returns_non_clone_input_without_drops() {
                let values: Vec<u64> = (0..100).collect();
                let seed = failing_seed(&values, 0);
                let tracker = DropTracker::default();
                let keys: Vec<_> = values.iter().map(|&value| tracker.track(value)).collect();
                let policy = FilterPolicy::new().with_seed(seed).with_max_retries(0);
                let rejected = $filter::try_from_keys_with_policy(keys, policy)
                    .expect_err("the failing seed fails again");
                let (input, error) = rejected.into_parts();
                assert_eq!(error, FilterError::RetryExhausted { attempts: 1 });
                tracker.assert_counts(values.len(), 0);
                let recovered: Vec<u64> = input.iter().map(|key| *key.value()).collect();
                assert_eq!(recovered, values);

                // The same input succeeds with retries and then drops each key once.
                let retried = FilterPolicy::new().with_seed(seed).with_max_retries(32);
                let filter =
                    $filter::try_from_keys_with_policy(input, retried).expect("retry build");
                tracker.assert_all_dropped(values.len());
                let probes = DropTracker::default();
                assert!(
                    values
                        .iter()
                        .all(|&value| filter.may_contain(&probes.track(value)))
                );
                probes.assert_all_dropped(values.len());
            }

            #[test]
            fn retry_exhaustion_reports_every_attempt() {
                let values: Vec<u64> = (0..100).collect();
                let seed = failing_seed(&values, 1);
                let policy = FilterPolicy::new().with_seed(seed).with_max_retries(1);
                let error = $filter::try_from_keys_with_policy(values, policy)
                    .expect_err("both attempts fail")
                    .into_parts()
                    .1;
                assert_eq!(error, FilterError::RetryExhausted { attempts: 2 });
            }

            #[test]
            fn constant_hash_keys_keep_exact_len_and_no_false_negatives() {
                let keys: Vec<ConstantHashKey<u32>> = (0..1_000).map(ConstantHashKey).collect();
                let mut with_duplicates = keys.clone();
                with_duplicates.extend(keys.iter().take(10).copied());
                let filter = $filter::try_from_keys(with_duplicates).expect("colliding build");
                assert_eq!(filter.exact_len(), 1_000);
                assert!(keys.iter().all(|key| filter.may_contain(key)));
                // Every key shares the single digest, so absent keys collide too.
                assert!(filter.may_contain(&ConstantHashKey(5_000)));
            }

            #[test]
            fn construction_is_deterministic() {
                let keys: Vec<u64> = (0..5_000).map(|key| key * 11).collect();
                let first = build(keys.clone(), 77);
                let second = build(keys, 77);
                assert_eq!(first.slots(), second.slots());
                assert!(
                    (0..50_000_u64).all(|key| first.may_contain(&key) == second.may_contain(&key))
                );
                let cloned = first.clone();
                assert!(
                    (0..50_000_u64).all(|key| first.may_contain(&key) == cloned.may_contain(&key))
                );
            }

            #[test]
            fn footprint_and_bound_reporting() {
                let filter = build((0..10_000).collect(), 5);
                let bytes = u32::try_from(filter.retained_bytes()).expect("small filter");
                let expected = 8.0 * f64::from(bytes) / 10_000.0;
                assert_eq!(filter.bits_per_key(), expected);
                assert!(filter.retained_bytes() > size_of::<$filter<u64>>());
                let model = 1.0 / f64::from(1_u32 << $bits);
                let bound = filter.false_positive_bound();
                assert!(bound > model && bound < model + 1e-12, "bound={bound}");
                assert_eq!(MayContain::<u64>::false_positive_bound(&filter), bound);
                assert_eq!(MayContain::<u64>::exact_len(&filter), 10_000);
                let debug = format!("{filter:?}");
                assert!(debug.contains("exact_len: 10000"), "{debug}");
                assert!(!debug.contains("seed"), "{debug}");
            }

            #[test]
            fn snapshot_value_auto_traits_and_dyn_compatibility() {
                fn snapshot<T: SnapshotValue + Send + Sync + Unpin>() {}
                snapshot::<$filter<u64>>();
                snapshot::<$filter<String>>();
                let filter = build(vec![1, 2, 3], 0);
                let as_dyn: &dyn MayContain<u64> = &filter;
                assert!(as_dyn.may_contain(&2));
                assert_eq!(as_dyn.exact_len(), 3);
            }
        }
    };
}

filter_suite!(xor8, FrozenXor8, 8);
filter_suite!(xor16, FrozenXor16, 16);

/// Counts false negatives over the build keys and false positives over the
/// disjoint absent queries.
fn calibrate<F: MayContain<u64>>(filter: &F, corpus: &FilterU64Corpus) -> (usize, usize) {
    let false_negatives = corpus
        .keys
        .iter()
        .filter(|key| !filter.may_contain(key))
        .count();
    let false_positives = corpus
        .absent_queries
        .iter()
        .filter(|key| filter.may_contain(key))
        .count();
    (false_negatives, false_positives)
}

fn check_corpus(bounds: &FprBounds, corpus: &FilterU64Corpus, fn_fp_bits: (usize, usize, f64)) {
    assert!(bounds.accepts_build_len(corpus.keys.len()));
    assert_eq!(corpus.absent_queries.len(), bounds.query_len);
    let distinct: HashSet<u64> = corpus.keys.iter().copied().collect();
    assert_eq!(distinct.len(), corpus.keys.len());
    let (false_negatives, false_positives, bits_per_key) = fn_fp_bits;
    eprintln!(
        "{} n={} Q={}: bits/key={bits_per_key:.4} FN={false_negatives} FP={false_positives}",
        bounds.name,
        corpus.keys.len(),
        bounds.query_len
    );
    bounds.assert_valid(false_negatives, false_positives, bits_per_key);
}

#[test]
fn xor8_calibration_n4k_q100k() {
    let corpus = filter_random_u64_4k_q100k();
    let filter = FrozenXor8::try_from_keys(corpus.keys.clone()).expect("build");
    let (missed, spurious) = calibrate(&filter, &corpus);
    check_corpus(
        &XOR8_BOUNDS,
        &corpus,
        (missed, spurious, filter.bits_per_key()),
    );
}

#[test]
fn xor8_calibration_n100k_q100k() {
    let corpus = filter_random_u64_100k_q100k();
    let filter = FrozenXor8::try_from_keys(corpus.keys.clone()).expect("build");
    let (missed, spurious) = calibrate(&filter, &corpus);
    check_corpus(
        &XOR8_BOUNDS,
        &corpus,
        (missed, spurious, filter.bits_per_key()),
    );
}

#[test]
fn xor16_calibration_n4k_q1m() {
    let corpus = filter_random_u64_4k_q1m();
    let filter = FrozenXor16::try_from_keys(corpus.keys.clone()).expect("build");
    let (missed, spurious) = calibrate(&filter, &corpus);
    check_corpus(
        &XOR16_BOUNDS,
        &corpus,
        (missed, spurious, filter.bits_per_key()),
    );
}

#[test]
fn xor16_calibration_n100k_q1m() {
    let corpus = filter_random_u64_100k_q1m();
    let filter = FrozenXor16::try_from_keys(corpus.keys.clone()).expect("build");
    let (missed, spurious) = calibrate(&filter, &corpus);
    check_corpus(
        &XOR16_BOUNDS,
        &corpus,
        (missed, spurious, filter.bits_per_key()),
    );
}
