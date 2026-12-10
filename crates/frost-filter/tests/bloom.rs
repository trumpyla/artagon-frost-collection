//! Membership, ownership and calibration coverage for Blocked Bloom filters.
#![forbid(unsafe_code)]

use std::{
    mem::size_of_val,
    panic::{AssertUnwindSafe, catch_unwind},
};

use frost_core::{SnapshotValue, read::MayContain};
use frost_filter::{BlockedBloomConfig, FilterError, FilterPolicy, FrozenBlockedBloom};
use frost_test_support::{
    exotic_workloads::filter_random_u64_100k_q100k,
    fpr_bounds::{BLOCKED_BLOOM_10_BOUNDS, BLOCKED_BLOOM_12_BOUNDS, ConstantHashKey, FprBounds},
    trackers::DropTracker,
};

fn budget(bits: u32) -> BlockedBloomConfig {
    BlockedBloomConfig::bits_per_key(bits).unwrap()
}

#[test]
fn blocked_bloom_ten_bits_calibration() {
    check_calibration(10, &BLOCKED_BLOOM_10_BOUNDS);
}

#[test]
fn blocked_bloom_twelve_bits_calibration() {
    check_calibration(12, &BLOCKED_BLOOM_12_BOUNDS);
}

#[allow(clippy::cast_precision_loss)] // The corpus has exactly 100,000 build keys.
fn check_calibration(bits: u32, bounds: &FprBounds) {
    let corpus = filter_random_u64_100k_q100k();
    let key_count = corpus.keys.len();
    assert_eq!(key_count, bounds.primary_build_len);
    assert_eq!(corpus.absent_queries.len(), bounds.query_len);
    let filter = FrozenBlockedBloom::try_from_keys(corpus.keys.clone(), budget(bits)).unwrap();

    assert_eq!(filter.exact_len(), key_count);
    assert_eq!(Some(filter.probe_count()), bounds.hash_probes);
    let blocks = (key_count * usize::try_from(bits).unwrap()).div_ceil(512);
    assert_eq!(filter.block_count(), blocks);
    assert_eq!(filter.retained_bytes(), size_of_val(&filter) + blocks * 64);
    let missed_keys = corpus
        .keys
        .iter()
        .filter(|key| !filter.may_contain(key))
        .count();
    let false_positives = corpus
        .absent_queries
        .iter()
        .filter(|key| filter.may_contain(key))
        .count();

    let bits_per_key = filter.bits_per_key();
    println!(
        "{bits} b/k: retained {bits_per_key:.5} b/k, {missed_keys} FN, {false_positives} FP, modeled bound {:.8}",
        filter.false_positive_bound()
    );
    bounds.assert_valid(missed_keys, false_positives, bits_per_key);
    bounds
        .check_within_upper_cap(missed_keys, false_positives, bits_per_key)
        .unwrap();
}

#[test]
fn blocked_bloom_config_rejects_invalid_budgets_and_targets() {
    assert_eq!(
        BlockedBloomConfig::bits_per_key(0),
        Err(FilterError::InvalidBitsPerKey)
    );
    assert!(BlockedBloomConfig::bits_per_key(1).is_ok());
    for invalid in [
        0.0,
        -0.0,
        1.0,
        -0.1,
        1.5,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(
            BlockedBloomConfig::target_fpr(invalid),
            Err(FilterError::InvalidTargetFpr)
        );
    }
}

#[test]
fn blocked_bloom_target_uses_first_satisfying_layout() {
    let keys: Vec<_> = (0_u64..1024).collect();
    let target = 0.02;
    let policy = FilterPolicy::new().with_seed(13).with_max_retries(0);
    let filter = FrozenBlockedBloom::try_from_keys_with_policy(
        keys.clone(),
        BlockedBloomConfig::target_fpr(target).unwrap(),
        policy,
    )
    .unwrap();
    assert!(filter.false_positive_bound() <= target);
    assert!(keys.iter().all(|key| filter.may_contain(key)));

    let mut bits = 1;
    loop {
        let candidate =
            FrozenBlockedBloom::try_from_keys_with_policy(keys.clone(), budget(bits), policy)
                .unwrap();
        if candidate.block_count() == filter.block_count() {
            assert_eq!(candidate.probe_count(), filter.probe_count());
            assert_eq!(
                candidate.false_positive_bound().to_bits(),
                filter.false_positive_bound().to_bits()
            );
            assert!((0..2048).all(|key| candidate.may_contain(&key) == filter.may_contain(&key)));
            break;
        }
        assert!(candidate.false_positive_bound() > target);
        assert!(candidate.block_count() < filter.block_count());
        bits *= 2;
    }
}

#[test]
fn blocked_bloom_unattainable_target_returns_original_nonclone_keys() {
    let tracker = DropTracker::default();
    let keys = vec![
        tracker.track(5_u64),
        tracker.track(1),
        tracker.track(5),
        tracker.track(3),
    ];
    let address = keys.as_ptr();
    let capacity = keys.capacity();
    let rejected = FrozenBlockedBloom::try_from_keys(
        keys,
        BlockedBloomConfig::target_fpr(f64::MIN_POSITIVE).unwrap(),
    )
    .unwrap_err();
    assert_eq!(rejected.error, FilterError::TargetFprUnattainable);
    assert_eq!(rejected.input.as_ptr(), address);
    assert_eq!(rejected.input.capacity(), capacity);
    assert!(
        rejected
            .input
            .iter()
            .map(|key| *key.value())
            .eq([5, 1, 5, 3])
    );
    tracker.assert_counts(4, 0);
    drop(rejected);
    tracker.assert_all_dropped(4);
}

#[test]
fn blocked_bloom_empty_singleton_and_duplicate_only() {
    let tiny = BlockedBloomConfig::target_fpr(f64::MIN_POSITIVE).unwrap();
    for config in [budget(10), tiny] {
        let empty = FrozenBlockedBloom::<u8>::try_from_keys(Vec::new(), config).unwrap();
        assert_eq!(empty.exact_len(), 0);
        assert_eq!(empty.block_count(), 0);
        assert_eq!(empty.probe_count(), 0);
        assert_eq!(empty.retained_bytes(), size_of_val(&empty));
        assert_eq!(empty.bits_per_key().to_bits(), 0);
        assert_eq!(empty.false_positive_bound().to_bits(), 0);
        assert!((0..=u8::MAX).all(|key| !empty.may_contain(&key)));
    }

    let singleton = FrozenBlockedBloom::try_from_keys(vec![7_u8], budget(10)).unwrap();
    let duplicates = FrozenBlockedBloom::try_from_keys(vec![7_u8; 64], budget(10)).unwrap();
    for filter in [&singleton, &duplicates] {
        assert_eq!(filter.exact_len(), 1);
        assert_eq!(filter.block_count(), 1);
        assert!(filter.may_contain(&7));
    }
    assert!((0..=u8::MAX).all(|key| singleton.may_contain(&key) == duplicates.may_contain(&key)));
}

#[test]
fn blocked_bloom_collisions_preserve_distinct_logical_count() {
    let keys: Vec<_> = (0_u64..128).map(ConstantHashKey::new).collect();
    let mut repeated = keys.clone();
    repeated.extend(keys.iter().rev().copied());
    let filter = FrozenBlockedBloom::try_from_keys(repeated, budget(10)).unwrap();

    assert_eq!(filter.exact_len(), 128);
    assert_eq!(filter.block_count(), 3);
    assert!(keys.iter().all(|key| filter.may_contain(key)));
    assert!(filter.may_contain(&ConstantHashKey::new(200)));
}

#[test]
fn blocked_bloom_borrowed_strings_and_bytes_match_owned_queries() {
    fn snapshot<T: SnapshotValue>(_: &T) {}

    let strings = ["", "frost", "é", "prefix\0suffix"].map(str::to_owned);
    let string_filter = FrozenBlockedBloom::try_from_keys(strings.to_vec(), budget(10)).unwrap();
    snapshot(&string_filter);
    for key in &strings {
        assert!(string_filter.may_contain(key.as_str()));
        assert!(string_filter.may_contain(key));
    }
    let borrowed = ["", "frost", "é", "absent"];
    let mut out = [false; 4];
    string_filter.may_contain_ref_batch(&borrowed, &mut out);
    assert_eq!(
        out,
        borrowed.map(|query| string_filter.may_contain(&query.to_owned()))
    );

    let bytes: [&[u8]; 4] = [b"", b"\0\xff", b"\xff\0", b"frost"];
    let byte_filter =
        FrozenBlockedBloom::try_from_keys(bytes.map(<[u8]>::to_vec).to_vec(), budget(10)).unwrap();
    snapshot(&byte_filter);
    for key in bytes {
        assert!(byte_filter.may_contain(key));
        assert!(byte_filter.may_contain(&key.to_vec()));
    }
    let borrowed: [&[u8]; 3] = [b"\xff\0", b"missing", b""];
    let mut out = [false; 3];
    byte_filter.may_contain_ref_batch(&borrowed, &mut out);
    assert_eq!(
        out,
        borrowed.map(|query| byte_filter.may_contain(&query.to_vec()))
    );
}

#[test]
fn blocked_bloom_batches_check_lengths_before_writing() {
    let filter = FrozenBlockedBloom::try_from_keys(vec![1_u64, 2], budget(10)).unwrap();

    let mut slots = [false; 1];
    assert!(
        catch_unwind(AssertUnwindSafe(
            || filter.may_contain_batch(&[1, 2], &mut slots)
        ))
        .is_err()
    );
    assert_eq!(slots, [false]);
    assert!(
        catch_unwind(AssertUnwindSafe(
            || filter.may_contain_ref_batch(&[&1, &2], &mut slots)
        ))
        .is_err()
    );
    assert_eq!(slots, [false]);

    let mut slots = [false; 2];
    assert!(
        catch_unwind(AssertUnwindSafe(
            || filter.may_contain_batch(&[1], &mut slots)
        ))
        .is_err()
    );
    assert_eq!(slots, [false; 2]);
    assert!(
        catch_unwind(AssertUnwindSafe(
            || filter.may_contain_ref_batch(&[&1], &mut slots)
        ))
        .is_err()
    );
    assert_eq!(slots, [false; 2]);

    let queries = [1, 3, 2];
    let mut slots = [false; 3];
    filter.may_contain_batch(&queries, &mut slots);
    assert_eq!(slots, queries.map(|key| filter.may_contain(&key)));
}

#[test]
fn blocked_bloom_20k_unattainable_target_stops_at_block_saturation() {
    let keys: Vec<u64> = (0_u64..20_000).collect();
    let original_ptr = keys.as_ptr();
    let config = BlockedBloomConfig::target_fpr(1e-9).unwrap();
    let rejected = FrozenBlockedBloom::try_from_keys(keys, config).unwrap_err();
    assert_eq!(rejected.error, FilterError::TargetFprUnattainable);
    assert_eq!(rejected.input.as_ptr(), original_ptr);
    assert_eq!(rejected.input.len(), 20_000);
    assert_eq!(rejected.input[0], 0);
    assert_eq!(rejected.input[19_999], 19_999);
}

#[test]
fn blocked_bloom_multi_seed_calibration_and_pipelined_batch_tails() {
    let corpus = filter_random_u64_100k_q100k();
    let seeds = [
        0_u64,
        1,
        7,
        13,
        42,
        99,
        0x5eed_cafe_1234_5678,
        0xcafe_babe_dead_beef,
    ];
    for seed in seeds {
        let policy = FilterPolicy::new().with_seed(seed);
        let filter =
            FrozenBlockedBloom::try_from_keys_with_policy(corpus.keys.clone(), budget(10), policy)
                .unwrap();
        let mut present_out = vec![false; corpus.keys.len()];
        filter.may_contain_batch(&corpus.keys, &mut present_out);
        let missed = present_out.iter().filter(|&&hit| !hit).count();

        let mut absent_out = vec![false; corpus.absent_queries.len()];
        filter.may_contain_batch(&corpus.absent_queries, &mut absent_out);
        let false_positives = absent_out.iter().filter(|&&hit| hit).count();

        BLOCKED_BLOOM_10_BOUNDS.assert_valid(missed, false_positives, filter.bits_per_key());
        BLOCKED_BLOOM_10_BOUNDS
            .check_within_upper_cap(missed, false_positives, filter.bits_per_key())
            .unwrap();
    }

    // Empty-filter batch must clear pre-populated `true` sentinels and preserve sentinels on mismatch.
    let empty = FrozenBlockedBloom::<u64>::try_from_keys(Vec::new(), budget(10)).unwrap();
    let mut empty_out = [true; 7];
    let q7 = [1_u64, 2, 3, 4, 5, 6, 7];
    let q7_refs: [&u64; 7] = [&1, &2, &3, &4, &5, &6, &7];
    empty.may_contain_batch(&q7, &mut empty_out);
    assert_eq!(empty_out, [false; 7]);
    let mut empty_ref_out = [true; 7];
    empty.may_contain_ref_batch(&q7_refs, &mut empty_ref_out);
    assert_eq!(empty_ref_out, [false; 7]);

    // Exercise 4-way batch chunks and all 0..=3 tail remainders across SWAR (10 b/k, k=7)
    // and bitmap fallback (20 b/k, k=14) probe regimes.
    let sample_keys: Vec<u64> = (0_u64..128).map(|i| i * 3).collect();
    for bits in [1, 2, 10, 12, 20] {
        let filter = FrozenBlockedBloom::try_from_keys(sample_keys.clone(), budget(bits)).unwrap();
        let queries: Vec<u64> = (0_u64..25).collect();
        let query_refs: Vec<&u64> = queries.iter().collect();
        for batch_len in 0..=13 {
            let expected: Vec<bool> = queries[..batch_len]
                .iter()
                .map(|q| filter.may_contain(q))
                .collect();

            let mut out_val = vec![!expected.first().copied().unwrap_or(false); batch_len];
            filter.may_contain_batch(&queries[..batch_len], &mut out_val);
            assert_eq!(out_val, expected);

            let mut out_ref = vec![!expected.first().copied().unwrap_or(false); batch_len];
            filter.may_contain_ref_batch(&query_refs[..batch_len], &mut out_ref);
            assert_eq!(out_ref, expected);
        }

        let mut untouched = [true; 5];
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                filter.may_contain_batch(&queries[..4], &mut untouched);
            }))
            .is_err()
        );
        assert_eq!(untouched, [true; 5]);
    }
}
