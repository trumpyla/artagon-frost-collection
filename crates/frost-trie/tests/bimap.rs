//! `PrefixBimapSide` through `BimapEngine`: pair round trips, conflicts that
//! return every pair intact, logical equality and hashing, unions, shared key
//! sets, and snapshot admission.
#![forbid(unsafe_code)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasher, BuildHasherDefault};

use frost_core::SnapshotValue;
use frost_core::bimap::{BimapEngine, BimapError, SidePlanError};
use frost_core::profile::BimapSideProfile;
use frost_trie::{Prefix, PrefixBimapSide};

type Text = <Prefix as BimapSideProfile<String>>::Side;
type Bytes = PrefixBimapSide<Vec<u8>>;
type Map = BimapEngine<Text, Bytes>;

fn pairs(raw: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    raw.iter()
        .map(|(l, r)| ((*l).to_owned(), r.to_vec()))
        .collect()
}

fn snapshot<T: SnapshotValue>(_: &T) {}

#[test]
fn pairs_round_trip_in_any_input_order() {
    let raw: &[(&str, &[u8])] = &[
        ("urn:a:b", b"\xFF"),
        ("urn:a", b""),
        ("", b"\x00"),
        ("caf\u{e9}", b"\x00\xFF"),
        ("urn:b", b"b"),
    ];
    let forward = Map::try_from_pairs(pairs(raw)).unwrap();
    let reverse = Map::try_from_pairs(pairs(raw).into_iter().rev().collect()).unwrap();
    snapshot(&forward);
    assert_eq!(forward, reverse);
    assert_eq!(forward.len(), raw.len());
    let hasher = BuildHasherDefault::<DefaultHasher>::default();
    assert_eq!(hasher.hash_one(&forward), hasher.hash_one(&reverse));
    assert_eq!(forward.cmp(&reverse), std::cmp::Ordering::Equal);

    for (pair, (left, right)) in forward.pair_views().enumerate() {
        assert_eq!(left, raw[pair].0);
        assert_eq!(right, raw[pair].1);
    }
    for &(left, right) in raw {
        assert!(forward.contains_left(left));
        assert!(forward.contains_right(right));
        assert_eq!(forward.decode_by_left(left).as_deref(), Some(right));
        assert_eq!(forward.decode_by_right(right).as_deref(), Some(left));
        assert!(forward.left_set().contains(left));
        assert!(forward.right_set().contains(right));
    }
    assert_eq!(forward.decode_by_left("urn:"), None);
    assert!(!forward.contains_right(&b"\xFF\xFF"[..]));

    // Sorted views follow ascending left bytes.
    let sorted: Vec<String> = forward.sorted_pair_views().map(|(l, _)| l).collect();
    let mut expected: Vec<String> = raw.iter().map(|p| p.0.to_owned()).collect();
    expected.sort();
    assert_eq!(sorted, expected);

    // The key sets share the side tries and answer prefix queries.
    let left = forward.left_set();
    assert!(left.shares_storage_with(&forward.left_set()));
    assert_eq!(left.prefix_count("urn:"), 3);
    assert_eq!(left.longest_prefix("urn:a:bc"), Some("urn:a:b"));

    let swapped = forward.clone().inverse();
    assert_eq!(swapped.decode_by_left(&b"b"[..]).as_deref(), Some("urn:b"));
    assert_eq!(swapped.inverse(), reverse);
}

#[test]
fn conflicts_return_every_pair_intact() {
    let input = pairs(&[("a", b"1"), ("b", b"2"), ("a", b"3"), ("c", b"2")]);
    let moved = input.clone();
    let ptr = moved.as_ptr();
    let rejected = Map::try_from_pairs(moved).unwrap_err();
    assert_eq!(
        rejected.error,
        BimapError::BothConflict {
            left: (0, 2),
            right: (1, 3),
        }
    );
    assert_eq!(rejected.input.as_ptr(), ptr);
    assert_eq!(rejected.input, input);

    let exact = pairs(&[("x", b"1"), ("y", b"2"), ("x", b"1")]);
    let rejected = Map::try_from_pairs(exact.clone()).unwrap_err();
    assert_eq!(
        rejected.error,
        BimapError::BothConflict {
            left: (0, 2),
            right: (0, 2),
        }
    );
    assert_eq!(rejected.into_input(), exact);

    // The earliest second witness wins among several duplicates.
    let triple = pairs(&[("k", b"1"), ("k", b"2"), ("k", b"3")]);
    assert_eq!(
        Map::try_from_pairs(triple).unwrap_err().error,
        BimapError::LeftConflict {
            first: 0,
            second: 1
        }
    );
}

#[test]
fn union_keeps_left_pairs_and_detects_conflicts() {
    let a = Map::try_from_pairs(pairs(&[("a", b"1"), ("b", b"2")])).unwrap();
    let b = Map::try_from_pairs(pairs(&[("b", b"2"), ("c", b"3")])).unwrap();
    let union = a.try_union(&b).unwrap();
    assert_eq!(union.len(), 3);
    assert_eq!(union.decode_by_left("c").as_deref(), Some(&b"3"[..]));
    let owned = a.clone().try_union_owned(b).unwrap();
    assert_eq!(owned, union);

    let clash = Map::try_from_pairs(pairs(&[("a", b"9")])).unwrap();
    let rejected = a.try_union_owned(clash).unwrap_err();
    assert_eq!(
        rejected.error,
        BimapError::LeftConflict {
            first: 0,
            second: 2
        }
    );
    let (a, clash) = rejected.input;
    assert_eq!(a.len(), 2);
    assert_eq!(clash.decode_by_left("a").as_deref(), Some(&b"9"[..]));
}

#[test]
fn empty_and_single_sides() {
    let empty = Map::try_from_pairs(Vec::new()).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.left_set().len(), 0);
    assert_eq!(empty.decode_by_left(""), None);
    let one = Map::try_from_pairs(pairs(&[("", b"")])).unwrap();
    assert_eq!(one.decode_by_right(&b""[..]).as_deref(), Some(""));
    assert_ne!(one, empty);
    let side_error = SidePlanError::Duplicate {
        first: 0,
        second: 1,
    };
    assert_eq!(
        side_error.to_string(),
        "input positions 0 and 1 hold equivalent keys"
    );
}
