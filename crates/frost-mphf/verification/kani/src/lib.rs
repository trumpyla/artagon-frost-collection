//! Bounded MPHF placement, exact lookup, and owned rejection controls.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    extern crate alloc;

    use frost_mphf::{FrozenMphfMap, FrozenMphfSet, MphfError, MphfIndex, MphfPolicy};

    fn tiny_index(a: u8, b: u8) {
        let a = a % 4;
        let b = b % 4;
        let keys = [a, b, 9];
        let pairs = [(a, 11), (b, 12), (9, 13)];
        let policy = MphfPolicy::new().with_max_retries(2).with_max_pilot(15);
        let index = MphfIndex::try_build(&keys, |key| key, policy);
        let set = FrozenMphfSet::try_from_unique_with_policy(keys.to_vec(), policy);
        let map = FrozenMphfMap::try_from_unique_entries_with_policy(pairs.to_vec(), policy);

        if a == b {
            let duplicate = MphfError::DuplicateKey {
                first: 0,
                second: 1,
            };
            assert_eq!(index.unwrap_err(), duplicate);
            assert_eq!(set.unwrap_err().into_parts(), (keys.to_vec(), duplicate));
            assert_eq!(map.unwrap_err().into_parts(), (pairs.to_vec(), duplicate));
            return;
        }

        let index = index.unwrap();
        let set = set.unwrap();
        let map = map.unwrap();
        let mut seen = [false; 3];
        for key in keys {
            let slot = index.lookup(&key).unwrap();
            assert!(slot < seen.len() && !seen[slot]);
            seen[slot] = true;
        }
        assert_eq!(seen, [true; 3]);
        for query in 0..=10 {
            let expected = pairs.iter().find(|(key, _)| *key == query).map(|(_, v)| v);
            assert_eq!(set.contains(&query), expected.is_some());
            assert_eq!(map.get(&query), expected);
        }
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(24))]
    fn three_key_bijection_exact_reads_and_duplicate_rejection() {
        // Enumerate all 16 `(a, b)` pairs in `0..4 x 0..4` concretely inside
        // CBMC so SipHash-1-3-128, `order.sort_unstable`, `detect_duplicates`,
        // and pilot search stay concrete instead of exploding symbolic sort
        // and duplicate-scan unwinding.
        for a in 0_u8..4 {
            for b in 0_u8..4 {
                tiny_index(a, b);
            }
        }
    }

    #[test]
    fn native_three_key_controls() {
        for a in 0..4 {
            for b in 0..4 {
                tiny_index(a, b);
            }
        }
    }
}
