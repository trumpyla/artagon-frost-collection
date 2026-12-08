//! Ordered range parity: borrowed range arguments, double-ended `range_mut`,
//! bounds on empty maps, key lifetimes, and seek comparison ceilings.

#![cfg(feature = "std")]
#![forbid(unsafe_code)]
// The package under test, under the name its users import.
extern crate frost_stored as frost;

use core::cell::Cell;
use core::cmp::Ordering;
use core::ops::Bound::{self, Excluded, Included, Unbounded};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::{CStr, CString, OsStr, OsString};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use frost::adaptive::{AdaptiveOrdered, AdaptiveOrderedMap, OrderedRepr};
use frost::family::ordered::{by_bounds, by_endpoint_bounds};
use frost::family::{FrozenOrderedMap, FrozenOrderedSet, MutableOrderedMap};
use proptest::prelude::*;

type Bounds = (Bound<u8>, Bound<u8>);

// ---------------------------------------------------------------------------
// Subjects: one range entry point of one ordered family, over `u8` keys.
// ---------------------------------------------------------------------------

trait Subject {
    const NAME: &'static str;
    fn build(keys: &[u8]) -> Self;
    /// Run `f` on the keys of `bounds`, as a double-ended iterator.
    fn with_range<T>(
        &mut self,
        bounds: Bounds,
        f: impl FnOnce(&mut dyn DoubleEndedIterator<Item = u8>) -> T,
    ) -> T;
}

fn entries(keys: &[u8]) -> impl Iterator<Item = (u8, u16)> + '_ {
    keys.iter().map(|&key| (key, u16::from(key) * 3))
}

fn adaptive(keys: &[u8], sorted_max: usize) -> AdaptiveOrderedMap<u8, u16> {
    let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(sorted_max));
    for (key, value) in entries(keys) {
        map.insert(key, value);
    }
    map
}

fn adaptive_sorted(keys: &[u8]) -> AdaptiveOrderedMap<u8, u16> {
    let map = adaptive(keys, usize::MAX);
    assert_eq!(map.representation(), OrderedRepr::Sorted);
    map
}

fn adaptive_tree(keys: &[u8]) -> AdaptiveOrderedMap<u8, u16> {
    let map = adaptive(keys, 0);
    // An empty map has no tree yet; any stored key forces one.
    if !map.is_empty() {
        assert_eq!(map.representation(), OrderedRepr::Tree);
    }
    map
}

macro_rules! subject {
    ($name:ident, $inner:ty, $build:expr, |$map:ident, $bounds:ident| $range:expr) => {
        struct $name($inner);

        impl Subject for $name {
            const NAME: &'static str = stringify!($name);
            fn build(keys: &[u8]) -> Self {
                Self($build(keys))
            }
            fn with_range<T>(
                &mut self,
                $bounds: Bounds,
                f: impl FnOnce(&mut dyn DoubleEndedIterator<Item = u8>) -> T,
            ) -> T {
                let $map = &mut self.0;
                let mut keys = $range;
                f(&mut keys)
            }
        }
    };
}

subject!(
    FrozenMapRange,
    FrozenOrderedMap<u8, u16>,
    |keys| entries(keys).collect(),
    |map, bounds| map.range(bounds).map(|(key, _)| *key)
);
subject!(
    FrozenMapRangeByBounds,
    FrozenOrderedMap<u8, u16>,
    |keys| entries(keys).collect(),
    |map, bounds| map.range_by_bounds::<u8, _>(bounds).map(|(key, _)| *key)
);
subject!(
    FrozenSetRange,
    FrozenOrderedSet<u8>,
    |keys: &[u8]| keys.iter().copied().collect(),
    |set, bounds| set.range(bounds).copied()
);
subject!(
    FrozenSetRangeByBounds,
    FrozenOrderedSet<u8>,
    |keys: &[u8]| keys.iter().copied().collect(),
    |set, bounds| set.range_by_bounds::<u8, _>(bounds).copied()
);
subject!(
    MutableMapRange,
    MutableOrderedMap<u8, u16>,
    |keys| entries(keys).collect(),
    |map, bounds| map.range(bounds).map(|(key, _)| *key)
);
subject!(
    MutableMapRangeMut,
    MutableOrderedMap<u8, u16>,
    |keys| entries(keys).collect(),
    |map, bounds| map.range_mut(bounds).map(|(key, _)| *key)
);
subject!(
    MutableMapRangeByBounds,
    MutableOrderedMap<u8, u16>,
    |keys| entries(keys).collect(),
    |map, bounds| map.range_by_bounds::<u8, _>(bounds).map(|(key, _)| *key)
);
subject!(
    MutableMapRangeMutByBounds,
    MutableOrderedMap<u8, u16>,
    |keys| entries(keys).collect(),
    |map, bounds| map
        .range_mut_by_bounds::<u8, _>(bounds)
        .map(|(key, _)| *key)
);
subject!(
    AdaptiveSortedRange,
    AdaptiveOrderedMap<u8, u16>,
    adaptive_sorted,
    |map, bounds| map.range(bounds).map(|(key, _)| *key)
);
subject!(
    AdaptiveSortedRangeMut,
    AdaptiveOrderedMap<u8, u16>,
    adaptive_sorted,
    |map, bounds| map.range_mut(bounds).map(|(key, _)| *key)
);
subject!(
    AdaptiveTreeRange,
    AdaptiveOrderedMap<u8, u16>,
    adaptive_tree,
    |map, bounds| map.range(bounds).map(|(key, _)| *key)
);
subject!(
    AdaptiveTreeRangeMut,
    AdaptiveOrderedMap<u8, u16>,
    adaptive_tree,
    |map, bounds| map.range_mut(bounds).map(|(key, _)| *key)
);
subject!(
    AdaptiveTreeRangeMutByBounds,
    AdaptiveOrderedMap<u8, u16>,
    adaptive_tree,
    |map, bounds| map
        .range_mut_by_bounds::<u8, _>(bounds)
        .map(|(key, _)| *key)
);

/// Call `$check::<Subject>($args)` for every subject.
macro_rules! for_each_subject {
    ($check:ident($($arg:expr),*)) => {
        $check::<FrozenMapRange>($($arg),*);
        $check::<FrozenMapRangeByBounds>($($arg),*);
        $check::<FrozenSetRange>($($arg),*);
        $check::<FrozenSetRangeByBounds>($($arg),*);
        $check::<MutableMapRange>($($arg),*);
        $check::<MutableMapRangeMut>($($arg),*);
        $check::<MutableMapRangeByBounds>($($arg),*);
        $check::<MutableMapRangeMutByBounds>($($arg),*);
        $check::<AdaptiveSortedRange>($($arg),*);
        $check::<AdaptiveSortedRangeMut>($($arg),*);
        $check::<AdaptiveTreeRange>($($arg),*);
        $check::<AdaptiveTreeRangeMut>($($arg),*);
        $check::<AdaptiveTreeRangeMutByBounds>($($arg),*);
    };
}

// ---------------------------------------------------------------------------
// Oracle
// ---------------------------------------------------------------------------

/// The bounds `BTreeMap::range` rejects on a nonempty map: `start > end`,
/// or `start == end` with both excluded.
fn std_rejects((start, end): Bounds) -> bool {
    match (start, end) {
        (Excluded(start), Excluded(end)) => start >= end,
        (Included(start) | Excluded(start), Included(end) | Excluded(end)) => start > end,
        _ => false,
    }
}

/// The nine bound-kind pairs over `start` and `end`.
fn kind_pairs(start: u8, end: u8) -> Vec<Bounds> {
    let starts = [Unbounded, Included(start), Excluded(start)];
    let ends = [Unbounded, Included(end), Excluded(end)];
    starts
        .iter()
        .flat_map(|start| ends.iter().map(move |end| (*start, *end)))
        .collect()
}

/// Every bound pair with endpoints in `0..=limit`.
fn all_bounds(limit: u8) -> Vec<Bounds> {
    let mut sides = vec![Unbounded];
    for value in 0..=limit {
        sides.push(Included(value));
        sides.push(Excluded(value));
    }
    sides
        .iter()
        .flat_map(|start| sides.iter().map(move |end| (*start, *end)))
        .collect()
}

/// Forward, backward and alternating traversal agree with `BTreeSet::range`.
/// A rejected range of a nonempty collection is left to the panic test.
fn check_parity<S: Subject>(keys: &[u8], bounds: Bounds) {
    let model: BTreeSet<u8> = keys.iter().copied().collect();
    if std_rejects(bounds) && !model.is_empty() {
        return;
    }
    let expected: Vec<u8> = if model.is_empty() {
        Vec::new()
    } else {
        model.range(bounds).copied().collect()
    };
    let context = format!("{} keys={keys:?} bounds={bounds:?}", S::NAME);
    let mut subject = S::build(keys);

    let forward = subject.with_range(bounds, |range| range.collect::<Vec<_>>());
    assert_eq!(forward, expected, "forward: {context}");

    let backward = subject.with_range(bounds, |range| range.rev().collect::<Vec<_>>());
    let mut reversed = expected.clone();
    reversed.reverse();
    assert_eq!(backward, reversed, "backward: {context}");

    let alternating = subject.with_range(bounds, |range| {
        let mut taken = Vec::new();
        while let Some(front) = range.next() {
            taken.push(front);
            match range.next_back() {
                Some(back) => taken.push(back),
                None => break,
            }
        }
        assert_eq!(range.next(), None, "exhausted: {context}");
        assert_eq!(range.next_back(), None, "exhausted: {context}");
        taken
    });
    let mut remaining: VecDeque<u8> = expected.into();
    let mut expected_alternating = Vec::new();
    while let Some(front) = remaining.pop_front() {
        expected_alternating.push(front);
        match remaining.pop_back() {
            Some(back) => expected_alternating.push(back),
            None => break,
        }
    }
    assert_eq!(alternating, expected_alternating, "alternating: {context}");
}

/// A nonempty collection panics on exactly the bounds the standard map
/// rejects.
fn check_rejection<S: Subject>(keys: &[u8], bounds: Bounds) {
    let mut subject = S::build(keys);
    let panicked = catch_unwind(AssertUnwindSafe(|| {
        subject.with_range(bounds, |range| range.count())
    }))
    .is_err();
    assert_eq!(
        panicked,
        std_rejects(bounds),
        "{} bounds={bounds:?}",
        S::NAME
    );
}

/// An empty collection never panics and yields nothing.
fn check_empty<S: Subject>(bounds: Bounds) {
    let mut subject = S::build(&[]);
    let count = subject.with_range(bounds, |range| range.count());
    assert_eq!(count, 0, "{} bounds={bounds:?}", S::NAME);
}

// ---------------------------------------------------------------------------
// Parity with the standard tree
// ---------------------------------------------------------------------------

#[test]
fn every_range_entry_point_matches_btreeset_on_a_small_universe() {
    let bounds = all_bounds(5);
    for mask in 0_u8..32 {
        let keys: Vec<u8> = (0..5).filter(|bit| mask & (1 << bit) != 0).collect();
        for &pair in &bounds {
            for_each_subject!(check_parity(&keys, pair));
        }
    }
}

proptest! {
    #[test]
    fn every_range_entry_point_matches_btreeset(
        keys in proptest::collection::vec(any::<u8>(), 0..200),
        start in any::<u8>(),
        end in any::<u8>(),
        kind in 0_usize..9,
    ) {
        let bounds = kind_pairs(start, end)[kind];
        for_each_subject!(check_parity(&keys, bounds));
    }

    #[test]
    fn range_mut_writes_reach_exactly_the_keys_in_range(
        keys in proptest::collection::vec(any::<u8>(), 1..120),
        start in any::<u8>(),
        end in any::<u8>(),
        kind in 0_usize..9,
    ) {
        let bounds = kind_pairs(start, end)[kind];
        prop_assume!(!std_rejects(bounds));
        let mut model: BTreeMap<u8, u16> = entries(&keys).collect();
        for (_, value) in model.range_mut(bounds) {
            *value += 1;
        }
        let expected: Vec<(u8, u16)> = model.into_iter().collect();

        let mut mutable: MutableOrderedMap<u8, u16> = entries(&keys).collect();
        for (_, value) in mutable.range_mut(bounds).rev() {
            *value += 1;
        }
        let actual: Vec<(u8, u16)> = mutable.iter().map(|(key, value)| (*key, *value)).collect();
        prop_assert_eq!(&actual, &expected);

        for mut map in [adaptive_sorted(&keys), adaptive_tree(&keys)] {
            let mut range = map.range_mut(bounds);
            // Alternate ends to drive both halves of the double-ended range.
            while let Some((_, front)) = range.next() {
                *front += 1;
                if let Some((_, back)) = range.next_back() {
                    *back += 1;
                }
            }
            let actual: Vec<(u8, u16)> = map.iter().map(|(key, value)| (*key, *value)).collect();
            prop_assert_eq!(&actual, &expected);
        }
    }
}

#[test]
fn the_rejection_oracle_states_the_standard_rule() {
    let model = BTreeSet::from([1_u8, 3, 5]);
    for bounds in kind_pairs(4, 2).into_iter().chain(kind_pairs(3, 3)) {
        let panicked = catch_unwind(|| model.range(bounds).count()).is_err();
        assert_eq!(panicked, std_rejects(bounds), "bounds={bounds:?}");
    }
}

#[test]
fn a_nonempty_collection_rejects_the_bounds_the_standard_map_rejects() {
    for bounds in kind_pairs(4, 2).into_iter().chain(kind_pairs(3, 3)) {
        for_each_subject!(check_rejection(&[1, 3, 5], bounds));
    }
}

#[test]
fn an_empty_collection_accepts_every_bound_pair() {
    for bounds in kind_pairs(4, 2).into_iter().chain(kind_pairs(3, 3)) {
        for_each_subject!(check_empty(bounds));
    }
}

/// A std tree emptied by removal keeps its root and validates range bounds,
/// unlike `BTreeMap::new()`. `MutableOrderedMap` documents that an empty map
/// never panics, so no way of emptying it may expose that difference.
#[test]
fn a_mutable_ordered_map_emptied_by_removal_accepts_every_bound_pair() {
    let filled = || -> MutableOrderedMap<u8, u16> { entries(&[1, 2, 3]).collect() };
    let emptied: [(&str, MutableOrderedMap<u8, u16>); 5] = [
        ("new", MutableOrderedMap::new()),
        ("remove", {
            let mut map = filled();
            for key in 1..=3 {
                map.remove(&key);
            }
            map
        }),
        ("pop", {
            let mut map = filled();
            map.pop_first();
            map.pop_last();
            map.pop_first();
            map
        }),
        ("retain", {
            let mut map = filled();
            map.retain(|_, _| false);
            map
        }),
        ("clear", {
            let mut map = filled();
            map.clear();
            map
        }),
    ];
    for (how, mut map) in emptied {
        assert!(map.is_empty(), "{how}");
        for bounds in kind_pairs(4, 2).into_iter().chain(kind_pairs(3, 3)) {
            assert_eq!(map.range(bounds).count(), 0, "{how} {bounds:?}");
            assert_eq!(map.range_mut(bounds).count(), 0, "{how} {bounds:?}");
            assert_eq!(
                map.range_by_bounds::<u8, _>(bounds).count(),
                0,
                "{how} {bounds:?}"
            );
            assert_eq!(
                map.range_mut_by_bounds::<u8, _>(bounds).count(),
                0,
                "{how} {bounds:?}"
            );
        }
        let inverted = (Included(5), Excluded(1));
        assert_eq!(map.range(inverted).next_back(), None, "{how}");
        assert_eq!(map.range_mut(..).next_back(), None, "{how}");

        // The map is still usable, and validates bounds again once nonempty.
        map.insert(7, 70);
        assert_eq!(map.range(..).collect::<Vec<_>>(), [(&7, &70)], "{how}");
        assert_eq!(map.range_mut(7..=7).count(), 1, "{how}");
        assert!(
            catch_unwind(AssertUnwindSafe(|| map.range(inverted).count())).is_err(),
            "{how}"
        );
    }
}

// ---------------------------------------------------------------------------
// Borrowed range arguments
// ---------------------------------------------------------------------------

fn names() -> impl Iterator<Item = (String, u32)> {
    ["a", "c", "e", "g"]
        .into_iter()
        .zip(1..)
        .map(|(name, value)| (name.to_owned(), value))
}

fn adaptive_names(sorted_max: usize) -> AdaptiveOrderedMap<String, u32> {
    let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(sorted_max));
    for (name, value) in names() {
        map.insert(name, value);
    }
    map
}

fn map_keys<'a, V>(range: impl Iterator<Item = (&'a String, V)>) -> Vec<&'a str> {
    range.map(|(key, _)| key.as_str()).collect()
}

fn set_keys<'a>(range: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    range.map(String::as_str).collect()
}

/// Every range argument form selects the same keys as the borrowed-key
/// range of the standard map.
macro_rules! borrowed_argument_cases {
    ($collection:expr, $method:ident, $keys:ident) => {{
        let low = String::from("b");
        let high = String::from("f");
        // Borrowed endpoints of a different type than the key.
        assert_eq!($keys($collection.$method("a".."f")), ["a", "c", "e"]);
        assert_eq!($keys($collection.$method("c"..="e")), ["c", "e"]);
        assert_eq!($keys($collection.$method("d"..)), ["e", "g"]);
        assert_eq!($keys($collection.$method(.."c")), ["a"]);
        assert_eq!($keys($collection.$method(..="c")), ["a", "c"]);
        assert_eq!($keys($collection.$method(..)), ["a", "c", "e", "g"]);
        assert_eq!(
            $keys($collection.$method((Excluded("a"), Included("e")))),
            ["c", "e"]
        );
        // Owned keys, and references to owned keys.
        assert_eq!(
            $keys($collection.$method(low.clone()..high.clone())),
            ["c", "e"]
        );
        assert_eq!($keys($collection.$method(&low..&high)), ["c", "e"]);
        assert_eq!(
            $keys($collection.$method((Included(&low), Excluded(&high)))),
            ["c", "e"]
        );
        // Explicit wrappers.
        assert_eq!(
            $keys($collection.$method(by_bounds::<str, _>((Included("b"), Excluded("f"))))),
            ["c", "e"]
        );
        assert_eq!(
            $keys($collection.$method(by_bounds::<str, _>((Excluded(low.as_str()), Unbounded)))),
            ["c", "e", "g"]
        );
        assert_eq!(
            $keys($collection.$method(by_endpoint_bounds("b".."f"))),
            ["c", "e"]
        );
        assert_eq!(
            $keys($collection.$method(by_endpoint_bounds(..=high.as_str()))),
            ["a", "c", "e"]
        );
        // An empty range between two keys, and one past the last key.
        assert!($keys($collection.$method("c1".."d")).is_empty());
        assert!($keys($collection.$method("h"..)).is_empty());
    }};
}

#[test]
fn range_arguments_borrow_from_owned_string_keys() {
    let frozen: FrozenOrderedMap<String, u32> = names().collect();
    borrowed_argument_cases!(frozen, range, map_keys);
    assert_eq!(
        map_keys(frozen.range_by_bounds::<str, _>((Included("b"), Excluded("f")))),
        ["c", "e"]
    );

    let set: FrozenOrderedSet<String> = names().map(|(name, _)| name).collect();
    borrowed_argument_cases!(set, range, set_keys);
    assert_eq!(
        set_keys(set.range_by_bounds::<str, _>((Included("b"), Unbounded))),
        ["c", "e", "g"]
    );

    let mut mutable: MutableOrderedMap<String, u32> = names().collect();
    borrowed_argument_cases!(mutable, range, map_keys);
    borrowed_argument_cases!(mutable, range_mut, map_keys);
    assert_eq!(
        map_keys(mutable.range_by_bounds::<str, _>((Included("b"), Excluded("f")))),
        ["c", "e"]
    );
    assert_eq!(
        map_keys(mutable.range_mut_by_bounds::<str, _>((Unbounded, Included("c")))),
        ["a", "c"]
    );

    for sorted_max in [usize::MAX, 0] {
        let mut map = adaptive_names(sorted_max);
        borrowed_argument_cases!(map, range, map_keys);
        borrowed_argument_cases!(map, range_mut, map_keys);
        assert_eq!(
            map_keys(map.range_by_bounds::<str, _>((Included("b"), Excluded("f")))),
            ["c", "e"]
        );
        assert_eq!(
            map_keys(map.range_mut_by_bounds::<str, _>((Unbounded, Included("c")))),
            ["a", "c"]
        );
    }
}

#[test]
fn range_mut_with_a_borrowed_argument_writes_through() {
    let mut mutable: MutableOrderedMap<String, u32> = names().collect();
    for (_, value) in mutable.range_mut("c"..="e") {
        *value *= 10;
    }
    if let Some((_, value)) = mutable
        .range_mut_by_bounds::<str, _>((Included("f"), Unbounded))
        .next_back()
    {
        *value += 5;
    }
    let values: Vec<u32> = mutable.values().copied().collect();
    assert_eq!(values, [1, 20, 30, 9]);
}

fn frozen_after(map: &FrozenOrderedMap<&'static str, u32>, prefix: &str) -> Vec<&'static str> {
    let by_method = map
        .range_by_bounds::<str, _>((Included(prefix), Unbounded))
        .map(|(key, _)| *key)
        .collect::<Vec<_>>();
    let by_wrapper: Vec<&'static str> = map
        .range(by_bounds::<str, _>((Included(prefix), Unbounded)))
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(by_method, by_wrapper);
    by_method
}

fn set_after(set: &FrozenOrderedSet<&'static str>, prefix: &str) -> Vec<&'static str> {
    set.range_by_bounds::<str, _>((Included(prefix), Unbounded))
        .copied()
        .collect()
}

fn mutable_after(
    map: &mut MutableOrderedMap<&'static str, u32>,
    prefix: &str,
) -> Vec<&'static str> {
    let shared: Vec<&'static str> = map
        .range_by_bounds::<str, _>((Included(prefix), Unbounded))
        .map(|(key, _)| *key)
        .collect();
    let exclusive: Vec<&'static str> = map
        .range_mut(by_bounds::<str, _>((Included(prefix), Unbounded)))
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(shared, exclusive);
    map.range_mut_by_bounds::<str, _>((Included(prefix), Unbounded))
        .map(|(key, _)| *key)
        .collect()
}

fn adaptive_after(
    map: &mut AdaptiveOrderedMap<&'static str, u32>,
    prefix: &str,
) -> Vec<&'static str> {
    let shared: Vec<&'static str> = map
        .range_by_bounds::<str, _>((Included(prefix), Unbounded))
        .map(|(key, _)| *key)
        .collect();
    let exclusive: Vec<&'static str> = map
        .range_mut_by_bounds::<str, _>((Included(prefix), Unbounded))
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(shared, exclusive);
    shared
}

/// A short-lived query does not shorten the lifetime of the keys a range
/// yields: the keys stay `'static` after the query string is dropped.
#[test]
fn a_short_lived_bound_keeps_static_keys_static() {
    const WORDS: [&str; 4] = ["apple", "banana", "cherry", "damson"];
    let pairs = || WORDS.into_iter().zip(1_u32..);

    let frozen: FrozenOrderedMap<&'static str, u32> = pairs().collect();
    let set: FrozenOrderedSet<&'static str> = WORDS.into_iter().collect();
    let mut mutable: MutableOrderedMap<&'static str, u32> = pairs().collect();
    let mut sorted = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(usize::MAX));
    let mut tree = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(0));
    for (word, value) in pairs() {
        sorted.insert(word, value);
        tree.insert(word, value);
    }

    let found: Vec<Vec<&'static str>> = {
        let prefix = String::from("b");
        vec![
            frozen_after(&frozen, &prefix),
            set_after(&set, &prefix),
            mutable_after(&mut mutable, &prefix),
            adaptive_after(&mut sorted, &prefix),
            adaptive_after(&mut tree, &prefix),
        ]
        // `prefix` is dropped here; the keys outlive it.
    };
    for keys in found {
        assert_eq!(keys, ["banana", "cherry", "damson"]);
    }
}

#[test]
fn path_os_str_and_c_str_keys_take_borrowed_bounds() {
    let paths = || {
        ["a/x", "b/y", "c/z"]
            .into_iter()
            .zip(1_u8..)
            .map(|(path, value)| (PathBuf::from(path), value))
    };
    let frozen: FrozenOrderedMap<PathBuf, u8> = paths().collect();
    let mut mutable: MutableOrderedMap<PathBuf, u8> = paths().collect();
    let low = Path::new("a/z");
    let high = Path::new("c");
    let between: Vec<u8> = frozen.range(low..high).map(|(_, value)| *value).collect();
    assert_eq!(between, [2]);
    let through: Vec<u8> = frozen
        .range_by_bounds::<Path, _>((Unbounded, Included(Path::new("b/y"))))
        .map(|(_, value)| *value)
        .collect();
    assert_eq!(through, [1, 2]);
    assert_eq!(mutable.range(low..high).count(), 1);
    for (_, value) in mutable.range_mut(low..) {
        *value += 10;
    }
    let values: Vec<u8> = mutable.values().copied().collect();
    assert_eq!(values, [1, 12, 13]);

    let os: FrozenOrderedSet<OsString> = ["alpha", "beta", "gamma"]
        .into_iter()
        .map(OsString::from)
        .collect();
    let from_beta: Vec<&OsStr> = os
        .range(OsStr::new("b")..)
        .map(OsString::as_os_str)
        .collect();
    assert_eq!(from_beta, [OsStr::new("beta"), OsStr::new("gamma")]);
    assert_eq!(
        os.range_by_bounds::<OsStr, _>((Unbounded, Excluded(OsStr::new("b"))))
            .count(),
        1
    );

    let c_key = |text: &str| CString::new(text).expect("no interior NUL");
    let mut c_map: MutableOrderedMap<CString, u8> = MutableOrderedMap::new();
    let mut c_adaptive = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(0));
    for (text, value) in ["alpha", "beta", "gamma"].into_iter().zip(1_u8..) {
        c_map.insert(c_key(text), value);
        c_adaptive.insert(c_key(text), value);
    }
    let bound = c_key("b");
    let bound: &CStr = bound.as_c_str();
    assert_eq!(c_map.range(bound..).count(), 2);
    assert_eq!(c_map.range_mut(..bound).count(), 1);
    assert_eq!(
        c_map
            .range_mut_by_bounds::<CStr, _>((Included(bound), Unbounded))
            .count(),
        2
    );
    assert_eq!(c_adaptive.range(bound..).count(), 2);
    assert_eq!(c_adaptive.range_mut(..=bound).count(), 1);
}

// ---------------------------------------------------------------------------
// Seek comparison ceilings
// ---------------------------------------------------------------------------

thread_local! {
    /// Key comparisons made by the current test thread.
    static COMPARISONS: Cell<usize> = const { Cell::new(0) };
}

/// A key that counts every comparison through `Ord`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MeasuredKey(u32);

impl Ord for MeasuredKey {
    fn cmp(&self, other: &Self) -> Ordering {
        COMPARISONS.with(|count| count.set(count.get() + 1));
        self.0.cmp(&other.0)
    }
}

impl PartialOrd for MeasuredKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Comparisons `seek` makes.
fn comparisons<T>(seek: impl FnOnce() -> T) -> (T, usize) {
    COMPARISONS.with(|count| count.set(0));
    let out = seek();
    (out, COMPARISONS.with(Cell::get))
}

/// `ceil(log_base(n))` for `n >= 1`, in integers.
fn ceil_log(base: usize, n: usize) -> usize {
    let mut levels = 0;
    let mut reach = 1_usize;
    while reach < n {
        reach = reach.saturating_mul(base);
        levels += 1;
    }
    levels
}

/// The normative ceiling of a seek over `n` keys: two binary searches and
/// the bound check.
fn binary_search_ceiling(n: usize) -> usize {
    2 * ceil_log(2, n + 1) + 4
}

/// The ceiling of a seek in the standard tree, which the tree-backed
/// families delegate to. A tree of `n` keys has at most `ceil(log6(n + 1))`
/// levels, and a node holds at most 11 keys that are searched linearly for
/// each of the two bounds. The standard tree cannot meet
/// [`binary_search_ceiling`]; this bound proves the seek is logarithmic.
fn tree_ceiling(n: usize) -> usize {
    2 * 11 * ceil_log(6, n + 1) + 4
}

/// Probe ranges over keys `0, 2, .., 2 * (n - 1)`: starts across the whole
/// key space, at present and absent keys, with narrow and wide spans.
fn probes(n: u32) -> Vec<(Bound<MeasuredKey>, Bound<MeasuredKey>)> {
    let limit = 2 * n;
    let step = usize::try_from(limit / 61 + 1).expect("step fits");
    let mut out = Vec::new();
    for start in (0..=limit).step_by(step).chain([limit - 1, limit]) {
        for span in [0, 1, 2, limit / 10, limit] {
            let end = start.saturating_add(span).min(limit + 1);
            let starts = [
                Unbounded,
                Included(MeasuredKey(start)),
                Excluded(MeasuredKey(start)),
            ];
            let ends = [
                Unbounded,
                Included(MeasuredKey(end)),
                Excluded(MeasuredKey(end)),
            ];
            for low in starts {
                for high in ends {
                    if !matches!((low, high), (Excluded(a), Excluded(b)) if a.0 == b.0) {
                        out.push((low, high));
                    }
                }
            }
        }
    }
    out
}

fn measured_keys(n: u32) -> impl Iterator<Item = MeasuredKey> {
    (0..n).map(|index| MeasuredKey(2 * index))
}

/// Number of keys of `0, 2, .., 2 * (n - 1)` inside `bounds`.
fn expected_len(n: u32, bounds: (Bound<MeasuredKey>, Bound<MeasuredKey>)) -> usize {
    (0..n)
        .map(|index| 2 * index)
        .filter(|key| {
            let after_start = match bounds.0 {
                Unbounded => true,
                Included(start) => *key >= start.0,
                Excluded(start) => *key > start.0,
            };
            let before_end = match bounds.1 {
                Unbounded => true,
                Included(end) => *key <= end.0,
                Excluded(end) => *key < end.0,
            };
            after_start && before_end
        })
        .count()
}

const SIZES: [u32; 2] = [1_000, 10_000];

/// Assert `seek` stays within `ceiling(n)` comparisons on every probe, and
/// finds the right number of keys.
fn assert_seek_ceiling<C>(
    name: &str,
    build: impl Fn(u32) -> C,
    ceiling: fn(usize) -> usize,
    seek: impl Fn(&mut C, (Bound<MeasuredKey>, Bound<MeasuredKey>)) -> usize,
) {
    for n in SIZES {
        let mut collection = build(n);
        let limit = ceiling(usize::try_from(n).expect("size fits"));
        let mut worst = 0;
        for bounds in probes(n) {
            let (len, used) = comparisons(|| seek(&mut collection, bounds));
            assert!(
                used <= limit,
                "{name} n={n} bounds={bounds:?}: {used} comparisons, ceiling {limit}"
            );
            assert_eq!(
                len,
                expected_len(n, bounds),
                "{name} n={n} bounds={bounds:?}"
            );
            worst = worst.max(used);
        }
        // The seek does compare keys: the counter is live.
        assert!(worst > 0, "{name} n={n}");
    }
}

#[test]
fn the_ceilings_are_the_stated_formulas() {
    assert_eq!(binary_search_ceiling(1_000), 24);
    assert_eq!(binary_search_ceiling(10_000), 32);
    assert_eq!(tree_ceiling(1_000), 92);
    assert_eq!(tree_ceiling(10_000), 136);
}

/// `len()` of a slice-backed range costs no comparison, so the whole call
/// is the seek.
#[test]
fn a_binary_search_seek_meets_the_normative_comparison_ceiling() {
    assert_seek_ceiling(
        "FrozenOrderedMap::range",
        |n| {
            measured_keys(n)
                .map(|key| (key, 0_u8))
                .collect::<FrozenOrderedMap<_, _>>()
        },
        binary_search_ceiling,
        |map, bounds| map.range(bounds).len(),
    );
    assert_seek_ceiling(
        "FrozenOrderedMap::range_by_bounds",
        |n| {
            measured_keys(n)
                .map(|key| (key, 0_u8))
                .collect::<FrozenOrderedMap<_, _>>()
        },
        binary_search_ceiling,
        |map, bounds| map.range_by_bounds::<MeasuredKey, _>(bounds).len(),
    );
    assert_seek_ceiling(
        "FrozenOrderedSet::range",
        |n| measured_keys(n).collect::<FrozenOrderedSet<_>>(),
        binary_search_ceiling,
        |set, bounds| set.range(bounds).len(),
    );
    let sorted = |n| {
        let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(usize::MAX));
        for key in measured_keys(n) {
            map.insert(key, 0_u8);
        }
        assert_eq!(map.representation(), OrderedRepr::Sorted);
        map
    };
    assert_seek_ceiling(
        "AdaptiveOrderedMap(sorted)::range",
        sorted,
        binary_search_ceiling,
        |map, bounds| map.range(bounds).count(),
    );
    assert_seek_ceiling(
        "AdaptiveOrderedMap(sorted)::range_mut",
        sorted,
        binary_search_ceiling,
        |map, bounds| map.range_mut(bounds).count(),
    );
}

/// Traversal of a tree range compares no keys, so `count()` measures the
/// seek alone: the cost is O(log n) for the seek plus O(k) key-free steps.
#[test]
fn a_tree_backed_seek_is_logarithmic_in_comparisons() {
    let bulk = |n| {
        measured_keys(n)
            .map(|key| (key, 0_u8))
            .collect::<MutableOrderedMap<_, _>>()
    };
    let inserted = |n| {
        let mut map = MutableOrderedMap::new();
        // Interleave ends so the tree is built by splits, not by bulk load.
        let (mut low, mut high) = (0, n);
        while low < high {
            high -= 1;
            map.insert(MeasuredKey(2 * high), 0_u8);
            if low < high {
                map.insert(MeasuredKey(2 * low), 0_u8);
                low += 1;
            }
        }
        map
    };
    assert_seek_ceiling(
        "MutableOrderedMap(bulk)::range",
        bulk,
        tree_ceiling,
        |map, bounds| map.range(bounds).count(),
    );
    assert_seek_ceiling(
        "MutableOrderedMap(bulk)::range_mut",
        bulk,
        tree_ceiling,
        |map, bounds| map.range_mut(bounds).count(),
    );
    assert_seek_ceiling(
        "MutableOrderedMap(inserted)::range_mut",
        inserted,
        tree_ceiling,
        |map, bounds| map.range_mut(bounds).rev().count(),
    );
    assert_seek_ceiling(
        "MutableOrderedMap(inserted)::range_mut_by_bounds",
        inserted,
        tree_ceiling,
        |map, bounds| map.range_mut_by_bounds::<MeasuredKey, _>(bounds).count(),
    );
    let tree = |n| {
        let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(0));
        for key in measured_keys(n) {
            map.insert(key, 0_u8);
        }
        assert_eq!(map.representation(), OrderedRepr::Tree);
        map
    };
    assert_seek_ceiling(
        "AdaptiveOrderedMap(tree)::range",
        tree,
        tree_ceiling,
        |map, bounds| map.range(bounds).count(),
    );
    assert_seek_ceiling(
        "AdaptiveOrderedMap(tree)::range_mut",
        tree,
        tree_ceiling,
        |map, bounds| map.range_mut(bounds).count(),
    );
}
