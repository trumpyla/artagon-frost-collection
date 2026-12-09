//! `[PREFIX-COMMON]` differential tests for `FrozenPrefixSet` and
//! `FrozenPrefixMap` against `BTreeSet` / `BTreeMap` byte-prefix oracles,
//! exhaustive 2-byte and 3-byte UTF-8 boundaries, binary edge keys,
//! `[SET-REP]` duplicate rules, `Rejected` recovery, and the
//! `hierarchical_urn_8k` space bound.
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use frost_core::profile::{FrozenMapEngine, FrozenSetEngine, MapProfile, SetProfile};
use frost_core::read::{
    BatchContains, BatchValueRef, Len, PrefixCount, PrefixLookup, PrefixMapLookup, SetContains,
    ValueElements, ValueRef,
};
use frost_core::{NotSortedUnique, SnapshotValue};
use frost_test_support::exotic_workloads::{
    PrefixStringCorpus, binary_edge_prefix_corpus, hierarchical_urn_8k,
    utf8_multibyte_prefix_corpus,
};
use frost_trie::{
    FrozenPrefixMap, FrozenPrefixSet, Prefix, PrefixBuildError, PrefixKey, newtype_prefix_key,
};

// ---------------------------------------------------------------------------
// Oracles
// ---------------------------------------------------------------------------

fn oracle_prefixes<'q>(keys: &BTreeSet<Vec<u8>>, query: &'q [u8]) -> Vec<&'q [u8]> {
    (0..=query.len())
        .map(|len| &query[..len])
        .filter(|prefix| keys.contains(*prefix))
        .collect()
}

fn oracle_with_prefix(keys: &BTreeSet<Vec<u8>>, prefix: &[u8]) -> Vec<Vec<u8>> {
    keys.range(prefix.to_vec()..)
        .take_while(|key| key.starts_with(prefix))
        .cloned()
        .collect()
}

/// Every prefix of every key and of every query, plus one-byte extensions.
fn probe_prefixes(keys: &BTreeSet<Vec<u8>>, extra: &[Vec<u8>]) -> BTreeSet<Vec<u8>> {
    let mut probes = BTreeSet::new();
    for key in keys.iter().chain(extra) {
        for len in 0..=key.len() {
            probes.insert(key[..len].to_vec());
        }
        for byte in [0x00, 0x2F, 0x7F, 0x80, 0xFF] {
            let mut longer = key.clone();
            longer.push(byte);
            probes.insert(longer);
        }
    }
    probes
}

fn check_bytes_set(keys: &BTreeSet<Vec<u8>>, extra: &[Vec<u8>]) {
    let set: FrozenPrefixSet<Vec<u8>> = keys.iter().cloned().collect();
    assert_eq!(set.len(), keys.len());
    assert_eq!(set.is_empty(), keys.is_empty());
    assert!(set.iter().eq(keys.iter().cloned()));
    for (rank, key) in keys.iter().enumerate() {
        assert_eq!(set.rank_of(key.as_slice()), Some(rank));
        assert_eq!(set.select(rank).as_ref(), Some(key));
    }
    assert_eq!(set.select(keys.len()), None);
    let mut buf = Vec::with_capacity(set.max_key_len());
    for probe in probe_prefixes(keys, extra) {
        let q = probe.as_slice();
        assert_eq!(set.contains(q), keys.contains(q), "contains {q:?}");
        let expected = oracle_prefixes(keys, q);
        let common: Vec<&[u8]> = set.common_prefixes(q).collect();
        assert_eq!(common, expected, "common_prefixes {q:?}");
        assert_eq!(
            set.longest_prefix(q),
            expected.last().copied(),
            "longest_prefix {q:?}"
        );
        let with = oracle_with_prefix(keys, q);
        assert_eq!(set.prefix_count(q), with.len(), "prefix_count {q:?}");
        assert!(
            set.keys_with_prefix(q).eq(with.iter().cloned()),
            "keys_with_prefix {q:?}"
        );
        let mut visited = Vec::new();
        set.for_each_key_with_prefix(q, &mut buf, |key| visited.push(key.to_vec()));
        assert_eq!(visited, with, "for_each_key_with_prefix {q:?}");
        let range = set.prefix_range(q);
        assert_eq!(range.len(), with.len());
        if let Some(first) = with.first() {
            assert_eq!(set.rank_of(first.as_slice()), Some(range.start));
        }
    }
}

fn check_string_corpus(corpus: &PrefixStringCorpus) {
    let keys: BTreeSet<String> = corpus.keys.iter().cloned().collect();
    let set: FrozenPrefixSet<String> = corpus.shuffled_keys.iter().cloned().collect();
    let sorted = FrozenPrefixSet::try_from_sorted_unique(corpus.keys.clone()).unwrap();
    assert_eq!(set, sorted);
    assert_eq!(set.len(), keys.len());
    assert!(set.iter().eq(keys.iter().cloned()));
    for query in &corpus.present_queries {
        assert!(set.contains(query.as_str()));
    }
    for query in &corpus.absent_queries {
        assert!(!set.contains(query.as_str()), "absent {query}");
    }
    for (prefix, count) in &corpus.prefix_probes {
        assert_eq!(set.prefix_count(prefix.as_str()), *count, "probe {prefix}");
    }
    for (query, longest, common) in &corpus.ancestor_probes {
        assert_eq!(set.longest_prefix(query.as_str()), longest.as_deref());
        let found: Vec<&str> = set.common_prefixes(query.as_str()).collect();
        assert_eq!(found, common.iter().map(String::as_str).collect::<Vec<_>>());
    }

    // String answers equal the byte oracle on every probe.
    let bytes: BTreeSet<Vec<u8>> = keys.iter().map(|k| k.as_bytes().to_vec()).collect();
    let mut probes: BTreeSet<String> = BTreeSet::new();
    for key in keys
        .iter()
        .chain(&corpus.absent_queries)
        .chain(corpus.prefix_probes.iter().map(|p| &p.0))
    {
        for (cut, _) in key.char_indices().chain([(key.len(), ' ')]) {
            probes.insert(key[..cut].to_string());
        }
        probes.insert(format!("{key}~"));
    }
    for probe in &probes {
        let expected = oracle_prefixes(&bytes, probe.as_bytes());
        let common: Vec<&str> = set.common_prefixes(probe.as_str()).collect();
        assert_eq!(
            common.iter().map(|s| s.as_bytes()).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            set.prefix_count(probe.as_str()),
            oracle_with_prefix(&bytes, probe.as_bytes()).len()
        );
    }
}

// ---------------------------------------------------------------------------
// Sets
// ---------------------------------------------------------------------------

#[test]
fn empty_set_and_empty_key() {
    let empty: FrozenPrefixSet<String> = FrozenPrefixSet::new();
    assert!(empty.is_empty());
    assert!(!empty.contains(""));
    assert_eq!(empty.longest_prefix("abc"), None);
    assert_eq!(empty.common_prefixes("").count(), 0);
    assert_eq!(empty.prefix_count(""), 0);
    assert_eq!(empty.iter().count(), 0);
    assert_eq!(empty.max_key_len(), 0);
    assert_eq!(empty, FrozenPrefixSet::default());
    check_bytes_set(&BTreeSet::new(), &[b"abc".to_vec(), Vec::new()]);

    let only_empty: FrozenPrefixSet<String> = [String::new()].into_iter().collect();
    assert!(only_empty.contains(""));
    assert_eq!(only_empty.longest_prefix("abc"), Some(""));
    assert_eq!(only_empty.prefix_count(""), 1);
    assert_eq!(only_empty.prefix_count("a"), 0);
    assert!(only_empty.iter().eq([String::new()]));

    let with_empty: BTreeSet<Vec<u8>> = [&b""[..], b"a", b"ab", b"b"]
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect();
    check_bytes_set(&with_empty, &[b"abc".to_vec(), b"c".to_vec()]);
}

#[test]
fn in_edge_prefixes_and_strict_prefix_misses() {
    let set: FrozenPrefixSet<String> = ["foobar", "foobaz", "fox"]
        .into_iter()
        .map(String::from)
        .collect();
    // "foo" ends inside the compressed edge "ba" + "r"/"z" path.
    assert!(!set.contains("foo"));
    assert!(!set.contains("fooba"));
    assert_eq!(set.prefix_count("foo"), 2);
    assert_eq!(set.prefix_count("fooba"), 2);
    assert_eq!(set.prefix_count("fo"), 3);
    assert_eq!(set.prefix_count("foobarx"), 0);
    assert_eq!(set.longest_prefix("foobarbaz"), Some("foobar"));
    assert_eq!(set.longest_prefix("fooba"), None);
    assert!(
        set.keys_with_prefix("foob")
            .eq(["foobar", "foobaz"].map(String::from))
    );

    let map: FrozenPrefixMap<String, u32> = [("café", 1), ("cafè", 2), ("cafeteria", 3)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    assert_eq!(map.get_ref("caf"), None);
    assert_eq!(PrefixCount::prefix_count(&map, "caf"), 3);
    // Byte order: "cafe…" (0x65) < "cafè" (C3 A8) < "café" (C3 A9).
    assert_eq!(map.values_with_prefix("caf"), &[3, 2, 1]);
}

#[test]
fn binary_keys_keep_every_byte() {
    let corpus = binary_edge_prefix_corpus();
    let keys: BTreeSet<Vec<u8>> = corpus.keys.iter().cloned().collect();
    let mut extra = corpus.absent_queries.clone();
    extra.extend(corpus.ancestor_probes.iter().map(|p| p.0.clone()));
    check_bytes_set(&keys, &extra);

    let set: FrozenPrefixSet<Vec<u8>> = corpus.shuffled_keys.iter().cloned().collect();
    for (prefix, count) in &corpus.prefix_probes {
        assert_eq!(set.prefix_count(prefix.as_slice()), *count);
    }
    for (query, longest, common) in &corpus.ancestor_probes {
        assert_eq!(set.longest_prefix(query.as_slice()), longest.as_deref());
        let found: Vec<&[u8]> = set.common_prefixes(query.as_slice()).collect();
        assert_eq!(found, common.iter().map(Vec::as_slice).collect::<Vec<_>>());
    }
    for query in &corpus.absent_queries {
        assert!(!set.contains(query.as_slice()));
    }

    let boxed: FrozenPrefixSet<Box<[u8]>> = corpus
        .keys
        .iter()
        .map(|k| k.clone().into_boxed_slice())
        .collect();
    assert!(boxed.iter().map(Vec::from).eq(corpus.keys.iter().cloned()));
}

#[test]
fn generated_byte_sets_match_the_oracle() {
    // Deterministic small-alphabet sets give deep shared prefixes, in-edge
    // splits and terminal internal nodes.
    let mut state = 0x5EED_0052_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..120 {
        let n = usize::try_from(next() % 40).unwrap();
        let mut keys = BTreeSet::new();
        for _ in 0..n {
            let len = usize::try_from(next() % 7).unwrap();
            let key: Vec<u8> = (0..len)
                .map(|_| [0x00, b'a', b'b', 0xFF][usize::try_from(next() % 4).unwrap()])
                .collect();
            keys.insert(key);
        }
        let extra: Vec<Vec<u8>> = (0..5)
            .map(|_| {
                (0..(round % 9))
                    .map(|_| b"ab"[usize::try_from(next() % 2).unwrap()])
                    .collect()
            })
            .collect();
        check_bytes_set(&keys, &extra);
    }
}

#[test]
fn string_corpora_match_the_oracle() {
    check_string_corpus(&utf8_multibyte_prefix_corpus());
    check_string_corpus(&hierarchical_urn_8k());
}

fn utf8_boundaries(chars: impl Iterator<Item = char> + Clone) {
    let keys: BTreeSet<String> = chars
        .clone()
        .flat_map(|c| [c.to_string(), format!("{c}{c}"), format!("x{c}")])
        .collect();
    let set: FrozenPrefixSet<String> = keys.iter().cloned().collect();
    assert_eq!(set.len(), keys.len());
    let mut buf = Vec::with_capacity(set.max_key_len());
    for c in chars {
        let one = c.to_string();
        let query = format!("{c}{c}{c}");
        assert!(set.contains(one.as_str()));
        // Every reported prefix is a whole number of characters of the query.
        let common: Vec<&str> = set.common_prefixes(query.as_str()).collect();
        assert_eq!(common, [&query[..c.len_utf8()], &query[..2 * c.len_utf8()]]);
        assert_eq!(
            set.longest_prefix(query.as_str()),
            Some(&query[..2 * c.len_utf8()])
        );
        assert_eq!(set.prefix_count(one.as_str()), 2);
        set.for_each_key_with_prefix(one.as_str(), &mut buf, |key| {
            assert!(key.starts_with(c));
        });
        // A sibling character sharing the lead byte is not a prefix.
        let mut sibling = [0_u8; 4];
        let bytes = c.encode_utf8(&mut sibling).as_bytes().to_vec();
        let x = format!("x{c}y");
        assert_eq!(set.longest_prefix(x.as_str()), Some(&x[..=bytes.len()]));
    }
}

#[test]
fn exhaustive_two_byte_utf8_boundaries() {
    let chars = (0x80_u32..0x800).filter_map(char::from_u32);
    assert_eq!(chars.clone().count(), 1920);
    utf8_boundaries(chars);
}

#[test]
fn exhaustive_three_byte_utf8_boundaries() {
    let chars = (0x800_u32..0x1_0000).filter_map(char::from_u32);
    assert_eq!(chars.clone().count(), 61_440);
    utf8_boundaries(chars);
}

#[test]
fn split_codepoints_never_produce_a_partial_match() {
    // "é" is C3 A9 and "è" is C3 A8: the trie splits after the shared C3 byte,
    // and that split node holds no key.
    let set: FrozenPrefixSet<String> = ["é", "è", "éa"].into_iter().map(String::from).collect();
    assert_eq!(set.longest_prefix("ê"), None);
    assert_eq!(set.prefix_count("ê"), 0);
    assert_eq!(set.common_prefixes("éab").collect::<Vec<_>>(), ["é", "éa"]);
}

// ---------------------------------------------------------------------------
// Maps
// ---------------------------------------------------------------------------

#[test]
fn map_matches_btreemap() {
    let corpus = hierarchical_urn_8k();
    let oracle: BTreeMap<String, usize> = corpus.keys.iter().cloned().zip(0..).collect();
    let map: FrozenPrefixMap<String, usize> = corpus
        .shuffled_keys
        .iter()
        .map(|k| (k.clone(), oracle[k]))
        .collect();
    assert_eq!(map.len(), oracle.len());
    assert!(map.iter().map(|(k, v)| (k, *v)).eq(oracle.clone()));
    assert!(map.keys().eq(oracle.keys().cloned()));
    assert_eq!(map.values(), oracle.values().copied().collect::<Vec<_>>());
    for (prefix, count) in &corpus.prefix_probes {
        let expected: Vec<usize> = oracle
            .iter()
            .filter(|(k, _)| k.starts_with(prefix.as_str()))
            .map(|(_, v)| *v)
            .collect();
        assert_eq!(expected.len(), *count);
        assert_eq!(map.values_with_prefix(prefix.as_str()), expected);
        assert_eq!(
            PrefixMapLookup::values_with_prefix(&map, prefix.as_str()).len(),
            *count
        );
        assert!(
            map.entries_with_prefix(prefix.as_str())
                .map(|(_, v)| *v)
                .eq(expected)
        );
    }
    for (query, longest, common) in &corpus.ancestor_probes {
        let entry = map.longest_prefix_entry(query.as_str());
        assert_eq!(entry.map(|(k, _)| k), longest.as_deref());
        if let Some((k, v)) = entry {
            assert_eq!(oracle[k], *v);
        }
        let found: Vec<(&str, usize)> = map
            .common_prefix_entries(query.as_str())
            .map(|(k, v)| (k, *v))
            .collect();
        assert_eq!(found.len(), common.len());
        for ((k, v), expected) in found.into_iter().zip(common) {
            assert_eq!(k, expected);
            assert_eq!(v, oracle[expected]);
        }
    }
    for query in &corpus.absent_queries {
        assert_eq!(map.get(query.as_str()), None);
        assert!(!map.contains_key(query.as_str()));
    }
    let mut buf = Vec::new();
    let mut seen = 0;
    map.for_each_entry_with_prefix("urn:frost:", &mut buf, |k, v| {
        assert_eq!(oracle[k], *v);
        seen += 1;
    });
    assert_eq!(seen, map.prefix_count("urn:frost:"));

    let doubled = map.clone().map_values(|v| v * 2);
    assert!(doubled.keys_set().shares_storage_with(&map.keys_set()));
    assert_eq!(doubled.get("missing"), None);
}

#[test]
fn map_duplicates_keep_the_last_value() {
    let map: FrozenPrefixMap<String, u32> = [("b", 1), ("a", 2), ("b", 3), ("a", 4), ("c", 5)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let oracle: BTreeMap<String, u32> = [("b", 1), ("a", 2), ("b", 3), ("a", 4), ("c", 5)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    assert!(map.iter().map(|(k, v)| (k, *v)).eq(oracle));
    assert_eq!(map.values(), &[4, 3, 5]);
}

#[test]
fn keys_set_shares_the_trie() {
    let map: FrozenPrefixMap<Vec<u8>, ()> = [(vec![1, 2], ()), (vec![1], ()), (vec![], ())]
        .into_iter()
        .collect();
    let keys = map.keys_set();
    assert!(map.shares_storage_with(&keys));
    assert!(keys.shares_storage_with(&keys.clone()));
    assert!(keys.iter().eq([vec![], vec![1], vec![1, 2]]));
    let rebuilt: FrozenPrefixSet<Vec<u8>> = keys.iter().collect();
    assert_eq!(rebuilt, keys);
    assert!(!rebuilt.shares_storage_with(&keys));
}

// ---------------------------------------------------------------------------
// Construction rules
// ---------------------------------------------------------------------------

thread_local! {
    static DROPS: Cell<usize> = const { Cell::new(0) };
}

/// A non-`Clone` key that counts its drops.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Tracked(String);
newtype_prefix_key!(Tracked(String));

impl Drop for Tracked {
    fn drop(&mut self) {
        DROPS.with(|d| d.set(d.get() + 1));
    }
}

fn drops() -> usize {
    DROPS.with(Cell::get)
}

#[test]
fn sorted_unique_rejection_returns_non_clone_input_intact() {
    for (input, index) in [
        (vec!["a", "c", "b"], 2),
        (vec!["a", "b", "b"], 2),
        (vec!["", ""], 1),
        (vec!["b", "a"], 1),
    ] {
        let keys: Vec<Tracked> = input.iter().map(|k| Tracked((*k).to_owned())).collect();
        let ptr = keys.as_ptr();
        let before = drops();
        let rejected = FrozenPrefixSet::try_from_sorted_unique(keys).unwrap_err();
        assert_eq!(drops(), before, "a rejected key was dropped");
        assert_eq!(
            rejected.error,
            PrefixBuildError::NotSortedUnique(NotSortedUnique::new(index))
        );
        let keys = rejected.into_input();
        assert_eq!(keys.as_ptr(), ptr);
        assert!(keys.iter().map(|k| k.0.as_str()).eq(input.iter().copied()));
        drop(keys);
        assert_eq!(drops(), before + input.len());

        let entries: Vec<(Tracked, Tracked)> = input
            .iter()
            .map(|k| (Tracked((*k).to_owned()), Tracked(format!("v{k}"))))
            .collect();
        let before = drops();
        let rejected = FrozenPrefixMap::try_from_sorted_unique(entries).unwrap_err();
        assert_eq!(drops(), before);
        assert_eq!(rejected.input.len(), input.len());
    }

    let ok =
        FrozenPrefixSet::try_from_sorted_unique(vec![Tracked("a".into()), Tracked("ab".into())])
            .unwrap();
    assert!(ok.contains("ab"));
    let none: Vec<&str> = ok.common_prefixes("abc").collect();
    assert_eq!(none, ["a", "ab"]);
}

#[test]
fn set_duplicates_collapse() {
    let set: FrozenPrefixSet<String> = ["b", "a", "b", "", ""]
        .into_iter()
        .map(String::from)
        .collect();
    assert!(set.iter().eq(["", "a", "b"].map(String::from)));
}

#[test]
fn newtype_and_boxed_keys() {
    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    struct Urn(Box<str>);
    newtype_prefix_key!(Urn(Box<str>));

    let set: FrozenPrefixSet<Urn> = [Urn("urn:a".into()), Urn("urn:a:b".into())]
        .into_iter()
        .collect();
    assert!(set.contains("urn:a"));
    assert!(set.contains(&Urn("urn:a:b".into())));
    assert_eq!(set.longest_prefix("urn:a:bc"), Some("urn:a:b"));
    assert_eq!(set.longest_prefix("urn:a:c"), Some("urn:a"));
    assert_eq!(Urn::from_query("x"), Urn("x".into()));
    assert_eq!(format!("{set:?}"), r#"{Urn("urn:a"), Urn("urn:a:b")}"#);
}

// ---------------------------------------------------------------------------
// Read traits, profile projections and snapshot admission
// ---------------------------------------------------------------------------

fn snapshot<T: SnapshotValue>(_: &T) {}

#[test]
fn read_traits_and_profile_projections() {
    type Set = <Prefix as SetProfile<String>>::Frozen;
    type Map = <Prefix as MapProfile<String>>::Frozen<u8>;
    fn engine<E: FrozenSetEngine<Profile = Prefix>>() {}
    fn map_engine<E: FrozenMapEngine<Profile = Prefix>>() {}
    engine::<Set>();
    map_engine::<Map>();

    let set: Set = ["a", "ab"].into_iter().map(String::from).collect();
    let map: Map = [("a".to_owned(), 1), ("ab".to_owned(), 2)]
        .into_iter()
        .collect();
    snapshot(&set);
    snapshot(&map);

    assert_eq!(Len::len(&set), 2);
    assert!(SetContains::<str>::contains(&set, "ab"));
    assert!(SetContains::<String>::contains(&set, &"a".to_owned()));
    let erased: &dyn BatchContains<str> = &set;
    let mut out = [false; 3];
    erased.contains_ref_batch(&["a", "b", "ab"], &mut out);
    assert_eq!(out, [true, false, true]);
    let mut prefixes = Vec::new();
    PrefixLookup::common_prefixes(&set, "abc", &mut |p| prefixes.push(p));
    assert_eq!(prefixes, ["a", "ab"]);
    assert_eq!(PrefixLookup::longest_prefix(&set, "abc"), Some("ab"));
    assert!(set.values().eq(["a", "ab"].map(String::from)));

    assert_eq!(ValueRef::<str>::get_ref(&map, "ab"), Some(&2));
    let mut values = [None; 2];
    map.get_ref_batch(&["ab", "zz"], &mut values);
    assert_eq!(values, [Some(&2), None]);
    assert_eq!(
        PrefixMapLookup::longest_prefix_entry(&map, "abz"),
        Some(("ab", &2))
    );
}

// ---------------------------------------------------------------------------
// Space bound (`design/05` section 6.2)
// ---------------------------------------------------------------------------

#[test]
fn hierarchical_urn_8k_fits_the_space_bound() {
    let corpus = hierarchical_urn_8k();
    assert_eq!(corpus.keys.len(), 8192);
    let baseline: Box<[String]> = corpus.keys.iter().map(|k| k.as_str().to_owned()).collect();
    let baseline_bytes = size_of::<Box<[String]>>()
        + baseline.len() * size_of::<String>()
        + baseline.iter().map(String::capacity).sum::<usize>();
    let set = FrozenPrefixSet::try_from_sorted_unique(corpus.keys.clone()).unwrap();
    let retained = set.retained_bytes();
    // Ratio in basis points (1/10,000), computed in integers.
    let ratio_bp = 10_000 * retained / baseline_bytes;
    println!(
        "hierarchical_urn_8k: trie {retained} B, Box<[String]> {baseline_bytes} B, ratio {ratio_bp} bp"
    );
    // Inclusive bound `<= 0.55x`: 100 * trie <= 55 * baseline.
    assert!(
        100 * retained <= 55 * baseline_bytes,
        "ratio {ratio_bp} bp exceeds 5500 bp"
    );

    let map =
        FrozenPrefixMap::try_from_sorted_unique(corpus.keys.iter().cloned().zip(0_u32..).collect())
            .unwrap();
    assert_eq!(
        map.retained_bytes(),
        retained - size_of::<FrozenPrefixSet<String>>()
            + size_of::<FrozenPrefixMap<String, u32>>()
            + 4 * 8192
    );
}

#[test]
fn inconsistent_prefix_bytes_uses_sealed_borrow_query() {
    use core::borrow::Borrow;
    use frost_core::bimap::BimapEngine;
    use frost_trie::{PrefixBimapSide, PrefixBytes, PrefixKey};

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct MismatchedKey(String);

    impl Borrow<str> for MismatchedKey {
        fn borrow(&self) -> &str {
            self.0.as_str()
        }
    }

    impl PrefixBytes for MismatchedKey {
        fn prefix_bytes(&self) -> &[u8] {
            // Deliberately invalid UTF-8 leading byte; construction must route
            // through sealed `Borrow<str>::borrow().prefix_bytes()` instead.
            &[0xc3]
        }
    }

    impl PrefixKey for MismatchedKey {
        type Query = str;

        fn from_query(query: &str) -> Self {
            Self(query.to_owned())
        }
    }

    type Side = PrefixBimapSide<MismatchedKey>;

    let sorted = vec![
        MismatchedKey("é".to_owned()),
        MismatchedKey("é/a".to_owned()),
    ];
    let set = FrozenPrefixSet::try_from_sorted_unique(sorted.clone()).unwrap();
    assert_eq!(set.longest_prefix("é/b"), Some("é"));
    assert_eq!(set.iter().collect::<Vec<_>>(), sorted);
    let mut visited = Vec::new();
    let mut scratch = Vec::new();
    set.for_each_key_with_prefix("", &mut scratch, |k| visited.push(k.to_owned()));
    assert_eq!(visited, ["é", "é/a"]);

    let collected: FrozenPrefixSet<MismatchedKey> = sorted.iter().rev().cloned().collect();
    assert_eq!(collected, set);

    let sorted_entries = vec![
        (MismatchedKey("é".to_owned()), 1_u32),
        (MismatchedKey("é/a".to_owned()), 2_u32),
    ];
    let map = FrozenPrefixMap::try_from_sorted_unique(sorted_entries.clone()).unwrap();
    assert_eq!(map.longest_prefix_entry("é/b"), Some(("é", &1)));
    assert_eq!(
        map.iter().map(|(k, &v)| (k, v)).collect::<Vec<_>>(),
        sorted_entries
    );
    let collected_map: FrozenPrefixMap<MismatchedKey, u32> =
        sorted_entries.iter().rev().cloned().collect();
    assert_eq!(collected_map, map);

    let bimap = BimapEngine::<Side, PrefixBimapSide<String>>::try_from_pairs(vec![
        (MismatchedKey("é/a".to_owned()), "two".to_owned()),
        (MismatchedKey("é".to_owned()), "one".to_owned()),
    ])
    .unwrap();
    assert_eq!(
        bimap.decode_by_right("one"),
        Some(MismatchedKey("é".to_owned()))
    );
    assert_eq!(bimap.decode_by_left("é/a"), Some("two".to_owned()));
}
