//! Bounded filter no-false-negative, exact-length, and owned rejection controls.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    extern crate alloc;

    use alloc::vec::Vec;

    use frost_core::Rejected;
    use frost_core::read::MayContain;
    use frost_filter::{
        BlockedBloomConfig, FilterError, FilterPolicy, FrozenBinaryFuse8, FrozenBlockedBloom,
        FrozenXor8,
    };

    /// A built filter accepts every build key and counts distinct keys. A
    /// failed build returns the input unchanged after every allowed attempt.
    fn covers<F: MayContain<u8>>(
        result: Result<F, Rejected<Vec<u8>, FilterError>>,
        keys: &[u8; 3],
        distinct: usize,
        policy: FilterPolicy,
    ) {
        match result {
            Ok(filter) => {
                assert_eq!(filter.exact_len(), distinct);
                for key in keys {
                    assert!(filter.may_contain(key));
                }
                let bound = filter.false_positive_bound();
                assert!((0.0..=1.0).contains(&bound));
            }
            Err(rejection) => {
                let (input, error) = rejection.into_parts();
                assert_eq!(input, keys.to_vec());
                assert_eq!(
                    error,
                    FilterError::RetryExhausted {
                        attempts: u64::from(policy.max_retries()) + 1
                    }
                );
            }
        }
    }

    fn tiny_xor8(a: u8, b: u8) {
        let a = a % 4;
        let b = b % 4;
        let keys = [a, b, 9];
        let distinct = if a == b { 2 } else { 3 };
        let policy = FilterPolicy::new().with_max_retries(1);

        covers(
            FrozenXor8::try_from_keys_with_policy(keys.to_vec(), policy),
            &keys,
            distinct,
            policy,
        );
    }

    fn tiny_binary_fuse8(a: u8, b: u8) {
        let a = a % 4;
        let b = b % 4;
        let keys = [a, b, 9];
        let distinct = if a == b { 2 } else { 3 };
        let policy = FilterPolicy::new().with_max_retries(1);

        covers(
            FrozenBinaryFuse8::try_from_keys_with_policy(keys.to_vec(), policy),
            &keys,
            distinct,
            policy,
        );
    }

    fn tiny_blocked_bloom(a: u8, b: u8) {
        let a = a % 4;
        let b = b % 4;
        let keys = [a, b, 9];
        let distinct = if a == b { 2 } else { 3 };
        let policy = FilterPolicy::new().with_max_retries(1);
        let config = BlockedBloomConfig::bits_per_key(8).expect("nonzero bits");

        let bloom = FrozenBlockedBloom::try_from_keys_with_policy(keys.to_vec(), config, policy);
        assert!(bloom.is_ok());
        covers(bloom, &keys, distinct, policy);
    }

    fn empty_filters_reject(query: u8) {
        let config = BlockedBloomConfig::bits_per_key(8).expect("nonzero bits");
        let xor = FrozenXor8::<u8>::try_from_keys(Vec::new()).expect("empty xor");
        let fuse = FrozenBinaryFuse8::<u8>::try_from_keys(Vec::new()).expect("empty fuse");
        let bloom = FrozenBlockedBloom::<u8>::try_from_keys(Vec::new(), config).expect("empty");
        assert!(!xor.may_contain(&query));
        assert!(!fuse.may_contain(&query));
        assert!(!bloom.may_contain(&query));
        assert_eq!(MayContain::<u8>::exact_len(&xor), 0);
        assert_eq!(MayContain::<u8>::exact_len(&fuse), 0);
        assert_eq!(MayContain::<u8>::exact_len(&bloom), 0);
    }

    // Enumerate all 16 `(a, b)` pairs in `0..4 x 0..4` concretely per filter
    // family so digest sorting, hypergraph peeling, `f64` sizing, and
    // rejection-sampled Bloom probes stay concrete inside CBMC.
    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(48))]
    fn three_key_xor8_has_no_false_negatives() {
        for a in 0_u8..4 {
            for b in 0_u8..4 {
                tiny_xor8(a, b);
            }
        }
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(36))]
    fn three_key_binary_fuse8_has_no_false_negatives() {
        for a in 0_u8..4 {
            for b in 0_u8..4 {
                tiny_binary_fuse8(a, b);
            }
        }
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(16))]
    fn three_key_blocked_bloom_has_no_false_negatives() {
        for a in 0_u8..4 {
            for b in 0_u8..4 {
                tiny_blocked_bloom(a, b);
            }
        }
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(8))]
    fn empty_filters_reject_every_query() {
        empty_filters_reject(kani::any());
    }

    #[test]
    fn native_three_key_controls() {
        for a in 0..4 {
            for b in 0..4 {
                tiny_xor8(a, b);
                tiny_binary_fuse8(a, b);
                tiny_blocked_bloom(a, b);
            }
        }
    }

    #[test]
    fn native_empty_filter_controls() {
        for query in 0..=u8::MAX {
            empty_filters_reject(query);
        }
    }
}
