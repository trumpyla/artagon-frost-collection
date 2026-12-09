//! Small public-API prefix-trie proofs and native controls.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    extern crate alloc;

    use self::alloc::{string::String, vec, vec::Vec};
    use frost_trie::{FrozenPrefixMap, FrozenPrefixSet};

    fn utf8_boundary_and_prefix(mask: u8, choice: u8) {
        let candidates = ["", "é", "éβ", "ê"];
        let query = ["", "é", "éβγ", "êz", "ë"][usize::from(choice % 5)];
        let entries: Vec<_> = candidates
            .into_iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(i, key)| (String::from(key), i))
            .collect();
        let set = FrozenPrefixSet::try_from_sorted_unique(
            entries.iter().map(|(key, _)| key.clone()).collect(),
        )
        .unwrap();
        let map = FrozenPrefixMap::try_from_sorted_unique(entries.clone()).unwrap();
        let mut expected_last: Option<(&str, usize)> = None;
        let mut observed = map.common_prefix_entries(query);
        for (key, v) in &entries {
            if query.starts_with(key.as_str()) {
                expected_last = Some((key.as_str(), *v));
                let (prefix, value) = observed.next().unwrap();
                assert!(query.is_char_boundary(prefix.len()));
                assert_eq!((prefix, value), (key.as_str(), v));
            }
        }
        assert_eq!(observed.next(), None);
        assert_eq!(set.longest_prefix(query), expected_last.map(|(key, _)| key));
        assert_eq!(
            map.longest_prefix_entry(query)
                .map(|(key, &value)| (key, value)),
            expected_last
        );
    }

    fn binary_prefix(first: u8, second: u8, include_empty: bool) {
        let mut entries = Vec::new();
        if include_empty {
            entries.push((vec![], 0));
        }
        entries.push((vec![0], 1));
        entries.push((vec![0, 255], 2));
        let query = [first, second];
        let expected = if query == [0, 255] {
            Some((&query[..], 2))
        } else if first == 0 {
            Some((&query[..1], 1))
        } else {
            include_empty.then_some((&query[..0], 0))
        };
        let set = FrozenPrefixSet::try_from_sorted_unique(
            entries.iter().map(|(key, _)| key.clone()).collect(),
        )
        .unwrap();
        let map = FrozenPrefixMap::try_from_sorted_unique(entries).unwrap();
        assert_eq!(set.longest_prefix(&query), expected.map(|(key, _)| key));
        assert_eq!(
            map.longest_prefix_entry(&query).map(|(key, &v)| (key, v)),
            expected
        );
        assert_eq!(map.get(&query[..]), (query == [0, 255]).then_some(&2));
        assert_eq!(
            set.prefix_count(&query[..1]),
            if first == 0 { 2 } else { 0 }
        );
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(20))]
    fn utf8_ends_on_character_boundaries() {
        // Concrete masks keep `Trie::build` inputs concrete across all 16
        // subsets while `choice` stays symbolic across all five UTF-8 queries.
        let choice: u8 = kani::any();
        for mask in 0_u8..16 {
            utf8_boundary_and_prefix(mask, choice);
        }
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(12))]
    fn small_binary_trie_matches_prefix_oracle() {
        // Concrete `include_empty` keeps `Trie::build` concrete while
        // `(first, second)` stays symbolic over all 65,536 two-byte queries.
        let first: u8 = kani::any();
        let second: u8 = kani::any();
        for include_empty in [false, true] {
            binary_prefix(first, second, include_empty);
        }
    }

    #[test]
    fn native_utf8_boundary_controls() {
        for mask in 0..16 {
            for query in 0..5 {
                utf8_boundary_and_prefix(mask, query);
            }
        }
    }

    #[test]
    fn native_binary_prefix_controls() {
        for first in [0, 1, 255] {
            for second in [0, 1, 255] {
                for empty in [false, true] {
                    binary_prefix(first, second, empty);
                }
            }
        }
    }
}
