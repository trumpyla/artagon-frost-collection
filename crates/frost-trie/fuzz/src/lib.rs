//! Prefix-trie differential checks shared by stable replay and libFuzzer.
#![forbid(unsafe_code)]

pub mod prefix_trie {
    use frost_trie::{FrozenPrefixMap, FrozenPrefixSet, PrefixBytes, PrefixKey};
    use std::collections::{BTreeMap, BTreeSet};
    use std::fmt::Debug;

    fn verify<'q, K>(keys: &[K], queries: impl IntoIterator<Item = &'q K::Query>)
    where
        K: PrefixKey + Clone + Debug + Ord,
        K::Query: Debug + Ord + 'q,
    {
        let reference: BTreeMap<_, _> = keys.iter().cloned().zip(0..).collect();
        let members: BTreeSet<_> = keys.iter().cloned().collect();
        let set =
            FrozenPrefixSet::try_from_sorted_unique(members.iter().cloned().collect()).unwrap();
        let map = FrozenPrefixMap::try_from_sorted_unique(
            reference
                .iter()
                .map(|(key, &value)| (key.clone(), value))
                .collect(),
        )
        .unwrap();
        assert!(set.iter().eq(members.iter().cloned()));
        assert!(
            map.iter()
                .eq(reference.iter().map(|(key, value)| (key.clone(), value)))
        );

        for query in queries {
            let query_bytes = query.prefix_bytes();
            assert_eq!(set.contains(query), members.contains(query));
            assert_eq!(map.get(query), reference.get(query));
            let mut ancestors: Vec<_> = reference
                .iter()
                .filter(|(key, _)| query_bytes.starts_with(key.prefix_bytes()))
                .collect();
            ancestors.sort_unstable_by_key(|(key, _)| key.prefix_bytes().len());
            assert!(
                set.common_prefixes(query)
                    .eq(ancestors.iter().map(|(key, _)| key.borrow()))
            );
            assert!(
                map.common_prefix_entries(query)
                    .eq(ancestors.iter().map(|(key, value)| (key.borrow(), *value)))
            );
            assert_eq!(
                set.longest_prefix(query),
                ancestors.last().map(|(key, _)| key.borrow())
            );
            assert_eq!(
                map.longest_prefix_entry(query),
                ancestors.last().map(|(key, value)| (key.borrow(), *value))
            );
            let descendants = members
                .iter()
                .filter(|key| key.prefix_bytes().starts_with(query_bytes));
            assert_eq!(set.prefix_count(query), descendants.clone().count());
            assert!(set.keys_with_prefix(query).eq(descendants.cloned()));
            assert!(
                map.values_with_prefix(query).iter().eq(reference
                    .iter()
                    .filter(|(key, _)| key.prefix_bytes().starts_with(query_bytes))
                    .map(|(_, value)| value))
            );
        }
    }

    /// Exercises binary keys and well-formed UTF-8 keys from the same bytes.
    pub fn check(data: &[u8]) {
        let data = &data[..data.len().min(512)];
        let binary: Vec<_> = data
            .split(|&byte| byte == b'|')
            .take(24)
            .map(|key| key[..key.len().min(32)].to_vec())
            .collect();
        let strings: Vec<_> = binary
            .iter()
            .map(|key| String::from_utf8_lossy(key).into_owned())
            .collect();
        let binary_queries = binary
            .iter()
            .flat_map(|key| (0..=key.len()).map(move |end| &key[..end]))
            .chain([&[0xff, 0x7f][..]]);
        let string_queries = strings
            .iter()
            .flat_map(|key| {
                key.char_indices()
                    .map(|(end, _)| end)
                    .chain([key.len()])
                    .map(move |end| &key[..end])
            })
            .chain(["é𝄞"]);
        verify(&binary, binary_queries);
        verify(&strings, string_queries);
        verify::<Vec<u8>>(&[], [b"missing".as_slice()]);
    }

    #[cfg(test)]
    #[test]
    fn replay_prefix_trie_corpus() {
        for data in [
            include_bytes!("../corpus/prefix_trie/utf8-branches").as_slice(),
            include_bytes!("../corpus/prefix_trie/binary-edges").as_slice(),
        ] {
            check(data);
        }
    }
}
