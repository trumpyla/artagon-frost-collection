//! Read-protocol conformance on fixed-size tables, including erased and frozen reads.
#![no_std]

use frost_core::prelude::{
    PrefixCount, PrefixLookup, PrefixMapLookup, RankSelect, SetContains, ValueRef,
};

/// Keys are sorted and unique. Parallel columns retain the same row order.
struct Rows<K, V, const N: usize> {
    keys: [K; N],
    values: [V; N],
}

// Only three-row fixtures are wrapped. The read implementations below must also
// compile for other sizes, whose types implement no workspace seals.
impl<K, V> frost_core::__private::sealed::Eligible for Rows<K, V, 3> {}
impl<K, V> frost_core::Eligible for Rows<K, V, 3> {}

impl<const N: usize> PrefixCount<str> for Rows<&str, (), N> {
    fn prefix_count(&self, prefix: &str) -> usize {
        self.keys
            .iter()
            .filter(|key| key.starts_with(prefix))
            .count()
    }
}

impl<const N: usize> SetContains<str> for Rows<&str, (), N> {
    fn contains(&self, query: &str) -> bool {
        self.keys.contains(&query)
    }
}

impl<const N: usize> PrefixLookup<str> for Rows<&str, (), N> {
    fn longest_prefix<'q>(&self, query: &'q str) -> Option<&'q str> {
        let key = self
            .keys
            .iter()
            .rev()
            .find(|key| query.starts_with(**key))?;
        query.get(..key.len())
    }

    fn common_prefixes<'q>(&self, query: &'q str, visit: &mut dyn FnMut(&'q str)) {
        for key in self.keys {
            if query.starts_with(key) {
                visit(&query[..key.len()]);
            }
        }
    }
}

impl<const N: usize> Rows<&[u8], u8, N> {
    fn matching_rows(&self, prefix: &[u8]) -> core::ops::Range<usize> {
        let start = self.keys.partition_point(|key| *key < prefix);
        let count = self.keys[start..]
            .iter()
            .take_while(|key| key.starts_with(prefix))
            .count();
        start..start + count
    }
}

impl<const N: usize> PrefixCount<[u8]> for Rows<&[u8], u8, N> {
    fn prefix_count(&self, prefix: &[u8]) -> usize {
        self.matching_rows(prefix).len()
    }
}

impl<const N: usize> ValueRef<[u8]> for Rows<&[u8], u8, N> {
    type Value = u8;

    fn get_ref(&self, query: &[u8]) -> Option<&u8> {
        self.keys
            .binary_search(&query)
            .ok()
            .map(|i| &self.values[i])
    }
}

impl<const N: usize> PrefixMapLookup<[u8]> for Rows<&[u8], u8, N> {
    fn longest_prefix_entry<'q>(&self, query: &'q [u8]) -> Option<(&'q [u8], &u8)> {
        let i = self.keys.iter().rposition(|key| query.starts_with(key))?;
        Some((&query[..self.keys[i].len()], &self.values[i]))
    }

    fn values_with_prefix(&self, prefix: &[u8]) -> &[u8] {
        &self.values[self.matching_rows(prefix)]
    }
}

impl<const N: usize> RankSelect<u64> for Rows<u64, (), N> {
    fn rank(&self, key: &u64) -> usize {
        self.keys.partition_point(|k| k < key)
    }

    fn select(&self, index: usize) -> Option<u64> {
        self.keys.get(index).copied()
    }

    fn next_geq(&self, key: &u64) -> Option<u64> {
        self.keys.iter().copied().find(|k| k >= key)
    }

    fn prev_leq(&self, key: &u64) -> Option<u64> {
        self.keys.iter().rev().copied().find(|k| k <= key)
    }
}

#[test]
fn text_prefixes_borrow_the_query_through_frozen_dispatch() {
    let input = *b"caf\xc3\xa9!";
    let query = core::str::from_utf8(&input).unwrap();
    let matched = {
        let set = frost_core::__private::frozen_new(Rows {
            keys: ["", "cafè", "café"],
            values: [(); 3],
        });
        let lookup: &dyn PrefixLookup<str> = &set;
        let counts: &dyn PrefixCount<str> = lookup;
        assert_eq!(counts.prefix_count(""), 3);
        assert_eq!(counts.prefix_count("caf"), 2);
        assert!(!lookup.contains("caf"));
        assert!(lookup.contains("cafè"));
        assert_eq!(lookup.longest_prefix("nothing"), Some(""));
        let mut expected = ["", "café"].into_iter();
        lookup.common_prefixes(query, &mut |part| {
            assert_eq!(Some(part), expected.next());
            assert_eq!(part.as_ptr(), query.as_ptr());
        });
        assert_eq!(expected.next(), None);
        lookup.longest_prefix(query).unwrap()
    };
    assert_eq!(matched, "café");
    assert_eq!(matched.as_ptr(), query.as_ptr());

    let empty = Rows {
        keys: [],
        values: [],
    };
    assert_eq!(PrefixLookup::<str>::longest_prefix(&empty, query), None);
    empty.common_prefixes(query, &mut |_| panic!("unexpected prefix"));
}

#[test]
fn binary_map_distinguishes_ancestor_match_from_descendant_values() {
    let map = frost_core::__private::frozen_new(Rows {
        keys: [b"\0".as_slice(), b"\0\xff", b"\xff\0"],
        values: [9, 4, 2],
    });
    let map: &dyn PrefixMapLookup<[u8], Value = u8> = &map;
    let query = [0, 255, 1];
    let (prefix, value) = map.longest_prefix_entry(&query).unwrap();
    assert_eq!(prefix, &query[..2]);
    assert_eq!(prefix.as_ptr(), query.as_ptr());
    assert!(core::ptr::eq(value, map.get_ref(prefix).unwrap()));
    assert_eq!(map.longest_prefix_entry(&[255]), None);
    assert_eq!(map.get_ref(&[255]), None);
    for (prefix, expected) in [
        (&[][..], &[9, 4, 2][..]),
        (&[0], &[9, 4]),
        (&[255], &[2]),
        (&[7], &[]),
    ] {
        assert_eq!(map.values_with_prefix(prefix), expected);
        assert_eq!(map.prefix_count(prefix), expected.len());
    }
}

#[test]
fn strict_rank_and_zero_based_select_cover_empty_gaps_and_endpoints() {
    let set = frost_core::__private::frozen_new(Rows {
        keys: [0, 7, u64::MAX],
        values: [(); 3],
    });
    let set: &dyn RankSelect<u64> = &set;
    for (rank, key) in [0, 7, u64::MAX].into_iter().enumerate() {
        assert_eq!(set.rank(&key), rank);
        assert_eq!(set.select(rank), Some(key));
        assert_eq!(set.prev_leq(&key), Some(key));
        assert_eq!(set.next_geq(&key), Some(key));
    }
    assert_eq!(set.rank(&6), 1);
    assert_eq!(set.prev_leq(&6), Some(0));
    assert_eq!(set.next_geq(&6), Some(7));
    assert_eq!(set.select(3), None);
    assert_eq!(set.select(usize::MAX), None);
    let single = Rows {
        keys: [7],
        values: [()],
    };
    assert_eq!(single.prev_leq(&6), None);
    assert_eq!(single.next_geq(&8), None);
    assert_eq!(single.rank(&8), 1);
    let empty = Rows {
        keys: [],
        values: [],
    };
    assert_eq!(empty.rank(&0), 0);
    assert_eq!(empty.select(0), None);
    assert_eq!(empty.prev_leq(&u64::MAX), None);
    assert_eq!(empty.next_geq(&0), None);
}
