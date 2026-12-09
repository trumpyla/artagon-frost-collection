//! Filter no-false-negative checks shared by stable replay and libFuzzer.
#![forbid(unsafe_code)]

pub mod filter_no_false_negatives {
    use std::collections::BTreeSet;

    use frost_core::read::{MayContain, SetContains};
    use frost_core::{Rejected, SealExt};
    use frost_filter::{
        BlockedBloomConfig, FilterError, FilterPolicy, FrozenBinaryFuse8, FrozenBinaryFuse16,
        FrozenBlockedBloom, FrozenXor8, FrozenXor16, PrefilterError, Prefiltered,
    };

    /// Which constructions succeeded, in the order Fuse8, Fuse16, Xor8, Xor16,
    /// blocked Bloom, and `Prefiltered<FrozenXor8, Frozen<BTreeSet>>`.
    pub type Built = [bool; 6];

    fn probes(keys: &[u16]) -> Vec<u16> {
        keys.iter()
            .copied()
            .chain(0..=255)
            .chain([u16::MAX - 1, u16::MAX])
            .collect()
    }

    /// Checks one filter build: no false negatives, exact distinct length,
    /// a bound in `[0, 1]`, batch results equal to scalar results, and an
    /// empty filter that rejects every probe. A failed build must return the
    /// input unchanged with the exhausted attempt count.
    fn check_filter<F: MayContain<u16>>(
        name: &str,
        result: Result<F, Rejected<Vec<u16>, FilterError>>,
        keys: &[u16],
        distinct: &BTreeSet<u16>,
        policy: FilterPolicy,
    ) -> bool {
        let filter = match result {
            Ok(filter) => filter,
            Err(rejection) => {
                let (input, error) = rejection.into_parts();
                assert_eq!(input, keys, "{name}: rejected input changed");
                assert_eq!(
                    error,
                    FilterError::RetryExhausted {
                        attempts: u64::from(policy.max_retries()) + 1
                    },
                    "{name}: unexpected build error"
                );
                return false;
            }
        };

        assert_eq!(filter.exact_len(), distinct.len(), "{name}: exact_len");
        let bound = filter.false_positive_bound();
        assert!((0.0..=1.0).contains(&bound), "{name}: bound {bound}");
        for key in distinct {
            assert!(filter.may_contain(key), "{name}: false negative {key}");
        }

        let queries = probes(keys);
        let mut out = vec![false; queries.len()];
        filter.may_contain_batch(&queries, &mut out);
        let refs: Vec<&u16> = queries.iter().collect();
        let mut ref_out = vec![true; queries.len()];
        filter.may_contain_ref_batch(&refs, &mut ref_out);
        for ((query, &batch), &by_ref) in queries.iter().zip(&out).zip(&ref_out) {
            let scalar = filter.may_contain(query);
            assert_eq!(batch, scalar, "{name}: batch differs for {query}");
            assert_eq!(by_ref, scalar, "{name}: ref batch differs for {query}");
            if distinct.is_empty() {
                assert!(!scalar, "{name}: empty filter accepted {query}");
            }
        }
        true
    }

    /// Checks every filter and a verified `Prefiltered` pair over `keys`.
    pub fn verify(keys: &[u16], seed: u64, bloom_bits: u32) -> Built {
        let distinct: BTreeSet<u16> = keys.iter().copied().collect();
        let policy = FilterPolicy::new().with_seed(seed).with_max_retries(3);
        let config = BlockedBloomConfig::bits_per_key(bloom_bits).expect("bits are nonzero");

        let fuse8 = check_filter(
            "fuse8",
            FrozenBinaryFuse8::try_from_keys_with_policy(keys.to_vec(), policy),
            keys,
            &distinct,
            policy,
        );
        let fuse16 = check_filter(
            "fuse16",
            FrozenBinaryFuse16::try_from_keys_with_policy(keys.to_vec(), policy),
            keys,
            &distinct,
            policy,
        );
        let xor8 = check_filter(
            "xor8",
            FrozenXor8::try_from_keys_with_policy(keys.to_vec(), policy),
            keys,
            &distinct,
            policy,
        );
        let xor16 = check_filter(
            "xor16",
            FrozenXor16::try_from_keys_with_policy(keys.to_vec(), policy),
            keys,
            &distinct,
            policy,
        );
        let bloom = check_filter(
            "bloom",
            FrozenBlockedBloom::try_from_keys_with_policy(keys.to_vec(), config, policy),
            keys,
            &distinct,
            policy,
        );
        // A fixed bit budget only fails on capacity, which these inputs cannot reach.
        assert!(bloom, "blocked Bloom with a bit budget must build");

        let exact = distinct.clone().seal();
        let prefiltered = match Prefiltered::try_build_set(exact, |owned| {
            FrozenXor8::try_from_keys_with_policy(owned, policy)
        }) {
            Ok(pair) => {
                for query in probes(keys) {
                    assert_eq!(
                        pair.contains(&query),
                        distinct.contains(&query),
                        "prefiltered: exact answer differs for {query}"
                    );
                }
                true
            }
            Err(rejection) => {
                let (exact, error) = rejection.into_parts();
                assert_eq!(exact.into_inner(), distinct, "prefiltered: input changed");
                assert_eq!(
                    error,
                    PrefilterError::FilterBuild(FilterError::RetryExhausted {
                        attempts: u64::from(policy.max_retries()) + 1
                    })
                );
                false
            }
        };

        [fuse8, fuse16, xor8, xor16, bloom, prefiltered]
    }

    /// Decodes a seed byte, a Bloom bit-budget byte, and up to 64 `u16` keys.
    pub fn check(data: &[u8]) {
        let (&seed, data) = data.split_first().unwrap_or((&0, &[]));
        let (&bits, data) = data.split_first().unwrap_or((&9, &[]));
        let keys: Vec<u16> = data
            .chunks(2)
            .take(64)
            .map(|word| u16::from_le_bytes([word[0], word.get(1).copied().unwrap_or(0)]))
            .collect();
        verify(&keys, u64::from(seed), 1 + u32::from(bits % 16));
    }

    #[cfg(test)]
    #[test]
    fn replay_filter_no_false_negatives_corpus() {
        for data in [
            include_bytes!("../corpus/filter_no_false_negatives/unique-boundaries").as_slice(),
            include_bytes!("../corpus/filter_no_false_negatives/duplicates").as_slice(),
            &[],
            &[7],
            &[7, 0, 1, 0],
        ] {
            check(data);
        }
        assert_eq!(verify(&[], 0, 1), [true; 6]);
        assert_eq!(verify(&[5], 1, 1), [true; 6]);
        assert_eq!(verify(&[5, 5, 5], 2, 3), [true; 6]);
        assert_eq!(verify(&[0, 2, 255, u16::MAX], 3, 16), [true; 6]);
        let wide: Vec<u16> = (0..64).map(|i| i * 1_021).collect();
        for seed in 0..8 {
            assert!(verify(&wide, seed, 1 + u32::try_from(seed).unwrap())[4]);
        }
    }
}
