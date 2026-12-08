//! Exact MPHF differential checks shared by stable replay and libFuzzer.
#![forbid(unsafe_code)]

pub mod mphf_exact {
    use frost_mphf::{FrozenMphfMap, FrozenMphfSet, MphfError, MphfIndex, MphfPolicy};
    use std::collections::{HashMap, HashSet};

    fn verify(keys: &[u16], policy: MphfPolicy) -> bool {
        let pairs: Vec<_> = keys.iter().copied().zip(0..).collect();
        let members: HashSet<_> = keys.iter().copied().collect();
        let reference: HashMap<_, _> = pairs.iter().copied().collect();
        let duplicate = keys.iter().enumerate().find_map(|(second, key)| {
            keys[..second]
                .iter()
                .position(|earlier| earlier == key)
                .map(|first| MphfError::DuplicateKey { first, second })
        });

        let index = MphfIndex::try_build(keys, |key| key, policy);
        let set = FrozenMphfSet::try_from_unique_with_policy(keys.to_vec(), policy);
        let map = FrozenMphfMap::try_from_unique_entries_with_policy(pairs.clone(), policy);
        match (index, set, map) {
            (Ok(index), Ok(set), Ok(map)) => {
                assert!(duplicate.is_none());
                let slots: HashSet<_> = keys.iter().map(|key| index.lookup(key).unwrap()).collect();
                assert_eq!(slots, (0..keys.len()).collect());
                assert_eq!(set.iter().copied().collect::<HashSet<_>>(), members);
                assert_eq!(
                    map.iter()
                        .map(|(&key, &value)| (key, value))
                        .collect::<HashMap<_, _>>(),
                    reference
                );
                for key in keys.iter().copied().chain(0..=255).chain([u16::MAX]) {
                    assert_eq!(set.contains(&key), members.contains(&key));
                    assert_eq!(map.get(&key), reference.get(&key));
                    if members.contains(&key) {
                        assert_eq!(set.slot_of(&key), index.lookup(&key));
                    } else {
                        assert_eq!(set.slot_of(&key), None);
                    }
                }
                true
            }
            (Err(error), Err(set), Err(map)) => {
                assert_eq!(set.into_parts(), (keys.to_vec(), error));
                assert_eq!(map.into_parts(), (pairs, error));
                if let Some(duplicate) = duplicate {
                    assert_eq!(error, duplicate);
                } else {
                    assert_eq!(
                        error,
                        MphfError::RetryExhausted {
                            attempts: policy.max_retries() + 1
                        }
                    );
                }
                false
            }
            _ => panic!("index, map, and set disagree on construction"),
        }
    }

    /// Compares a bounded key set, including duplicate inputs and absent probes.
    pub fn check(data: &[u8]) {
        let (&seed, data) = data.split_first().unwrap_or((&0, &[]));
        let keys: Vec<_> = data
            .chunks(2)
            .take(48)
            .map(|word| u16::from_le_bytes([word[0], word.get(1).copied().unwrap_or(0)]))
            .collect();
        verify(
            &keys,
            MphfPolicy::new()
                .with_seed(u64::from(seed))
                .with_max_retries(3)
                .with_max_pilot(63),
        );
    }

    #[cfg(test)]
    #[test]
    fn replay_mphf_exact_corpus() {
        for data in [
            include_bytes!("../corpus/mphf_exact/unique-boundaries").as_slice(),
            include_bytes!("../corpus/mphf_exact/duplicates").as_slice(),
        ] {
            check(data);
        }
        assert!(verify(&[0, 2, 255, u16::MAX], MphfPolicy::new()));
        assert!(verify(&[], MphfPolicy::new()));
        assert!(!verify(&[1, 2, 1], MphfPolicy::new()));
    }
}
