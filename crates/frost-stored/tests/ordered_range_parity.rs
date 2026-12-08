//! Ordered range parity: borrowed range arguments, double-ended `range_mut`,
//! bounds on empty maps and sets, key lifetimes, and seek comparison
//! ceilings.
//!
//! The two ceilings are those of ADR-0019
//! (`docs/design/adr/0019-mutable-ordered-btree-seek-ceiling.md`): the
//! binary-search ceiling for the sorted-slice engines and the B-tree ceiling
//! for the engines that keep the standard tree.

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
use frost::family::ordered::{OrderedBounds, OrderedRange, by_bounds, by_endpoint_bounds};
use frost::family::{FrozenOrderedMap, FrozenOrderedSet, MutableOrderedMap, MutableOrderedSet};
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
    MutableSetRange,
    MutableOrderedSet<u8>,
    |keys: &[u8]| keys.iter().copied().collect(),
    |set, bounds| set.range(bounds).copied()
);
subject!(
    MutableSetRangeByBounds,
    MutableOrderedSet<u8>,
    |keys: &[u8]| keys.iter().copied().collect(),
    |set, bounds| set.range_by_bounds::<u8, _>(bounds).copied()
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
        $check::<MutableSetRange>($($arg),*);
        $check::<MutableSetRangeByBounds>($($arg),*);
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

/// The set form of the test above: `MutableOrderedSet` documents the same
/// rule, and its tree keeps a root after removal in the same way.
#[test]
fn a_mutable_ordered_set_emptied_by_removal_accepts_every_bound_pair() {
    let filled = || -> MutableOrderedSet<u8> { [1, 2, 3].into_iter().collect() };
    let emptied: [(&str, MutableOrderedSet<u8>); 6] = [
        ("new", MutableOrderedSet::new()),
        ("remove", {
            let mut set = filled();
            for key in 1..=3 {
                assert!(set.remove(&key));
            }
            set
        }),
        ("take", {
            let mut set = filled();
            for key in 1..=3 {
                assert_eq!(set.take(&key), Some(key));
            }
            set
        }),
        ("pop", {
            let mut set = filled();
            set.pop_first();
            set.pop_last();
            set.pop_first();
            set
        }),
        ("retain", {
            let mut set = filled();
            set.retain(|_| false);
            set
        }),
        ("clear", {
            let mut set = filled();
            set.clear();
            set
        }),
    ];
    for (how, mut set) in emptied {
        assert!(set.is_empty(), "{how}");
        for bounds in kind_pairs(4, 2).into_iter().chain(kind_pairs(3, 3)) {
            assert_eq!(set.range(bounds).count(), 0, "{how} {bounds:?}");
            assert_eq!(set.range(bounds).rev().count(), 0, "{how} {bounds:?}");
            assert_eq!(
                set.range_by_bounds::<u8, _>(bounds).count(),
                0,
                "{how} {bounds:?}"
            );
        }
        let inverted = (Included(5), Excluded(1));
        assert_eq!(set.range(inverted).next_back(), None, "{how}");
        assert_eq!(set.range(..).next_back(), None, "{how}");

        // The set is still usable, and validates bounds again once nonempty.
        assert!(set.insert(7));
        assert_eq!(set.range(..).collect::<Vec<_>>(), [&7], "{how}");
        assert_eq!(set.range(7..=7).count(), 1, "{how}");
        assert!(
            catch_unwind(AssertUnwindSafe(|| set.range(inverted).count())).is_err(),
            "{how}"
        );
        let both_excluded = (Excluded(3), Excluded(3));
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                set.range_by_bounds::<u8, _>(both_excluded).count()
            }))
            .is_err(),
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

    let mutable_set: MutableOrderedSet<String> = names().map(|(name, _)| name).collect();
    borrowed_argument_cases!(mutable_set, range, set_keys);
    assert_eq!(
        set_keys(mutable_set.range_by_bounds::<str, _>((Included("b"), Unbounded))),
        ["c", "e", "g"]
    );
    assert_eq!(set_keys(mutable_set.range("a".."f").rev()), ["e", "c", "a"]);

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

fn mutable_set_after(set: &MutableOrderedSet<&'static str>, prefix: &str) -> Vec<&'static str> {
    let by_method: Vec<&'static str> = set
        .range_by_bounds::<str, _>((Included(prefix), Unbounded))
        .copied()
        .collect();
    let by_wrapper: Vec<&'static str> = set
        .range(by_bounds::<str, _>((Included(prefix), Unbounded)))
        .copied()
        .collect();
    assert_eq!(by_method, by_wrapper);
    by_method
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
    let mutable_set: MutableOrderedSet<&'static str> = WORDS.into_iter().collect();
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
            mutable_set_after(&mutable_set, &prefix),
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

/// A key that counts every comparison through `Ord`. The ceilings are
/// measured with `MeasuredKey<u32>` and with `MeasuredKey<String>`, the key
/// type the ordered-range requirement names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MeasuredKey<T = u32>(T);

impl<T: Ord> Ord for MeasuredKey<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        COMPARISONS.with(|count| count.set(count.get() + 1));
        self.0.cmp(&other.0)
    }
}

impl<T: Ord> PartialOrd for MeasuredKey<T> {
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

/// The normative ceiling of a seek over `n` keys in a sorted-slice engine:
/// two binary searches and the bound check (ADR-0019).
fn binary_search_ceiling(n: usize) -> usize {
    2 * ceil_log(2, n + 1) + 4
}

/// The normative ceiling of a seek in an engine that keeps the standard
/// tree (ADR-0019). A tree of `n` keys has at most `ceil(log6(n + 1))`
/// levels, and a node holds at most 11 keys that are searched linearly for
/// each of the two bounds. The standard tree does not meet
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

/// A string key that orders as `value` does: fixed width, zero padded.
fn text_key(value: u32) -> MeasuredKey<String> {
    MeasuredKey(format!("{value:08}"))
}

/// The string form of [`measured_keys`].
fn text_keys(n: u32) -> impl Iterator<Item = MeasuredKey<String>> {
    (0..n).map(|index| text_key(2 * index))
}

fn bound_as<K>(bound: Bound<MeasuredKey>, key: impl Fn(u32) -> K) -> Bound<K> {
    match bound {
        Unbounded => Unbounded,
        Included(at) => Included(key(at.0)),
        Excluded(at) => Excluded(key(at.0)),
    }
}

/// Borrowed bounds over a measured key type `K`.
type BorrowedBounds<'a, K> = (Bound<&'a K>, Bound<&'a K>);

/// Assert `seek` stays within `ceiling(n)` comparisons on every probe, and
/// finds the right number of keys. `key` maps a probe value to the key type
/// under test; the bounds are built before the comparisons are counted.
/// Returns the worst count of each size in [`SIZES`].
fn assert_seek_ceiling_of<K, C>(
    name: &str,
    key: fn(u32) -> K,
    build: impl Fn(u32) -> C,
    ceiling: fn(usize) -> usize,
    seek: impl Fn(&mut C, BorrowedBounds<'_, K>) -> usize,
) -> [usize; 2] {
    let mut worst = [0; 2];
    for (worst, n) in worst.iter_mut().zip(SIZES) {
        let mut collection = build(n);
        let limit = ceiling(usize::try_from(n).expect("size fits"));
        for bounds in probes(n) {
            let low = bound_as(bounds.0, key);
            let high = bound_as(bounds.1, key);
            let (len, used) = comparisons(|| seek(&mut collection, (low.as_ref(), high.as_ref())));
            assert!(
                used <= limit,
                "{name} n={n} bounds={bounds:?}: {used} comparisons, ceiling {limit}"
            );
            assert_eq!(
                len,
                expected_len(n, bounds),
                "{name} n={n} bounds={bounds:?}"
            );
            *worst = (*worst).max(used);
        }
        // The seek does compare keys: the counter is live.
        assert!(*worst > 0, "{name} n={n}");
    }
    worst
}

/// [`assert_seek_ceiling_of`] for `MeasuredKey<u32>` keys and owned bounds.
fn assert_seek_ceiling<C>(
    name: &str,
    build: impl Fn(u32) -> C,
    ceiling: fn(usize) -> usize,
    seek: impl Fn(&mut C, (Bound<MeasuredKey>, Bound<MeasuredKey>)) -> usize,
) {
    assert_seek_ceiling_of(
        name,
        MeasuredKey,
        build,
        ceiling,
        |collection, (low, high)| seek(collection, (low.cloned(), high.cloned())),
    );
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

/// `MutableOrderedSet` keeps the standard tree, as `MutableOrderedMap` does:
/// its seek meets the same B-tree ceiling, forward, reversed and through
/// `range_by_bounds`.
#[test]
fn a_mutable_ordered_set_seek_is_logarithmic_in_comparisons() {
    let bulk = |n| measured_keys(n).collect::<MutableOrderedSet<_>>();
    let inserted = |n| {
        let mut set = MutableOrderedSet::new();
        // Interleave ends so the tree is built by splits, not by bulk load.
        let (mut low, mut high) = (0, n);
        while low < high {
            high -= 1;
            set.insert(MeasuredKey(2 * high));
            if low < high {
                set.insert(MeasuredKey(2 * low));
                low += 1;
            }
        }
        set
    };
    assert_seek_ceiling(
        "MutableOrderedSet(bulk)::range",
        bulk,
        tree_ceiling,
        |set, bounds| set.range(bounds).count(),
    );
    assert_seek_ceiling(
        "MutableOrderedSet(bulk)::range reversed",
        bulk,
        tree_ceiling,
        |set, bounds| set.range(bounds).rev().count(),
    );
    assert_seek_ceiling(
        "MutableOrderedSet(inserted)::range",
        inserted,
        tree_ceiling,
        |set, bounds| set.range(bounds).count(),
    );
    assert_seek_ceiling(
        "MutableOrderedSet(inserted)::range_by_bounds",
        inserted,
        tree_ceiling,
        |set, bounds| set.range_by_bounds::<MeasuredKey, _>(bounds).count(),
    );
}

/// The sorted-slice engines meet the binary-search ceiling with
/// `MeasuredKey<String>` keys and borrowed bounds.
#[test]
fn a_binary_search_seek_over_string_keys_meets_the_normative_comparison_ceiling() {
    let frozen_map = |n| {
        text_keys(n)
            .map(|key| (key, 0_u32))
            .collect::<FrozenOrderedMap<_, _>>()
    };
    assert_seek_ceiling_of(
        "FrozenOrderedMap<MeasuredKey<String>>::range",
        text_key,
        frozen_map,
        binary_search_ceiling,
        |map, bounds| map.range(bounds).len(),
    );
    assert_seek_ceiling_of(
        "FrozenOrderedMap<MeasuredKey<String>>::range_by_bounds",
        text_key,
        frozen_map,
        binary_search_ceiling,
        |map, bounds| map.range_by_bounds::<MeasuredKey<String>, _>(bounds).len(),
    );
    assert_seek_ceiling_of(
        "FrozenOrderedSet<MeasuredKey<String>>::range",
        text_key,
        |n| text_keys(n).collect::<FrozenOrderedSet<_>>(),
        binary_search_ceiling,
        |set, bounds| set.range(bounds).len(),
    );
    let sorted = |n| {
        let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(usize::MAX));
        for key in text_keys(n) {
            map.insert(key, 0_u32);
        }
        assert_eq!(map.representation(), OrderedRepr::Sorted);
        map
    };
    assert_seek_ceiling_of(
        "AdaptiveOrderedMap<MeasuredKey<String>>(sorted)::range",
        text_key,
        sorted,
        binary_search_ceiling,
        |map, bounds| map.range(bounds).count(),
    );
    assert_seek_ceiling_of(
        "AdaptiveOrderedMap<MeasuredKey<String>>(sorted)::range_mut",
        text_key,
        sorted,
        binary_search_ceiling,
        |map, bounds| map.range_mut(bounds).count(),
    );
}

/// The engines that keep the standard tree meet the B-tree ceiling with
/// `MeasuredKey<String>` keys: `MutableOrderedMap<MeasuredKey<String>, u32>`
/// is the collection the ordered-range requirement names.
#[test]
fn a_tree_backed_seek_over_string_keys_meets_the_b_tree_comparison_ceiling() {
    let bulk = |n| {
        text_keys(n)
            .map(|key| (key, 0_u32))
            .collect::<MutableOrderedMap<_, _>>()
    };
    let inserted = |n| {
        let mut map = MutableOrderedMap::new();
        // Interleave ends so the tree is built by splits, not by bulk load.
        let (mut low, mut high) = (0, n);
        while low < high {
            high -= 1;
            map.insert(text_key(2 * high), 0_u32);
            if low < high {
                map.insert(text_key(2 * low), 0_u32);
                low += 1;
            }
        }
        map
    };
    assert_seek_ceiling_of(
        "MutableOrderedMap<MeasuredKey<String>>(bulk)::range",
        text_key,
        bulk,
        tree_ceiling,
        |map, bounds| map.range(bounds).count(),
    );
    let worst = assert_seek_ceiling_of(
        "MutableOrderedMap<MeasuredKey<String>>(bulk)::range_mut",
        text_key,
        bulk,
        tree_ceiling,
        |map, bounds| map.range_mut(bounds).count(),
    );
    // The reason ADR-0019 gives the tree its own ceiling: the standard tree
    // searches a node linearly and exceeds the binary-search ceiling. If
    // this fails, the tree improved; revisit the ADR.
    for (worst, n) in worst.into_iter().zip(SIZES) {
        let binary = binary_search_ceiling(usize::try_from(n).expect("size fits"));
        assert!(
            worst > binary,
            "n={n}: worst {worst}, binary ceiling {binary}"
        );
    }
    assert_seek_ceiling_of(
        "MutableOrderedMap<MeasuredKey<String>>(inserted)::range_mut reversed",
        text_key,
        inserted,
        tree_ceiling,
        |map, bounds| map.range_mut(bounds).rev().count(),
    );
    assert_seek_ceiling_of(
        "MutableOrderedMap<MeasuredKey<String>>(inserted)::range_mut_by_bounds",
        text_key,
        inserted,
        tree_ceiling,
        |map, bounds| {
            map.range_mut_by_bounds::<MeasuredKey<String>, _>(bounds)
                .count()
        },
    );
    assert_seek_ceiling_of(
        "MutableOrderedSet<MeasuredKey<String>>::range",
        text_key,
        |n| text_keys(n).collect::<MutableOrderedSet<_>>(),
        tree_ceiling,
        |set, bounds| set.range(bounds).count(),
    );
    let tree = |n| {
        let mut map = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(0));
        for key in text_keys(n) {
            map.insert(key, 0_u32);
        }
        assert_eq!(map.representation(), OrderedRepr::Tree);
        map
    };
    assert_seek_ceiling_of(
        "AdaptiveOrderedMap<MeasuredKey<String>>(tree)::range",
        text_key,
        tree,
        tree_ceiling,
        |map, bounds| map.range(bounds).count(),
    );
    assert_seek_ceiling_of(
        "AdaptiveOrderedMap<MeasuredKey<String>>(tree)::range_mut",
        text_key,
        tree,
        tree_ceiling,
        |map, bounds| map.range_mut(bounds).count(),
    );
}

// ---------------------------------------------------------------------------
// Range argument traits: predicates for slices, bounds for trees
// ---------------------------------------------------------------------------

/// A range type defined outside the library: the keys in `low..=high`. It
/// implements [`OrderedBounds`], so every ordered family accepts it.
struct Span {
    low: u8,
    high: u8,
}

impl OrderedRange<u8> for Span {
    fn satisfies_start(&self, key: &u8) -> bool {
        *key >= self.low
    }
    fn satisfies_end(&self, key: &u8) -> bool {
        *key <= self.high
    }
    fn is_invalid_bounds(&self) -> bool {
        self.low > self.high
    }
}

impl OrderedBounds<u8> for Span {
    type Query = u8;
    fn start_query(&self) -> Bound<&u8> {
        Included(&self.low)
    }
    fn end_query(&self) -> Bound<&u8> {
        Included(&self.high)
    }
}

/// A range type with predicates only: the keys `>= self.0`. It has no
/// bounds a tree can seek by, so only the sorted-slice families accept it.
struct AtLeast(u8);

impl OrderedRange<u8> for AtLeast {
    fn satisfies_start(&self, key: &u8) -> bool {
        *key >= self.0
    }
    fn satisfies_end(&self, _: &u8) -> bool {
        true
    }
    fn is_invalid_bounds(&self) -> bool {
        false
    }
}

fn pair_keys<'a, V>(range: impl Iterator<Item = (&'a u8, V)>) -> Vec<u8> {
    range.map(|(key, _)| *key).collect()
}

/// The keys every ordered family yields for the downstream range `span()`,
/// one list per range entry point.
fn span_in_every_family(keys: &[u8], span: impl Fn() -> Span) -> Vec<(&'static str, Vec<u8>)> {
    let frozen_map: FrozenOrderedMap<u8, u16> = entries(keys).collect();
    let frozen_set: FrozenOrderedSet<u8> = keys.iter().copied().collect();
    let mut mutable_map: MutableOrderedMap<u8, u16> = entries(keys).collect();
    let mutable_set: MutableOrderedSet<u8> = keys.iter().copied().collect();
    let mut sorted = adaptive_sorted(keys);
    let mut tree = adaptive_tree(keys);
    vec![
        (
            "FrozenOrderedMap::range",
            pair_keys(frozen_map.range(span())),
        ),
        (
            "FrozenOrderedSet::range",
            frozen_set.range(span()).copied().collect(),
        ),
        (
            "MutableOrderedMap::range",
            pair_keys(mutable_map.range(span())),
        ),
        (
            "MutableOrderedMap::range_mut",
            pair_keys(mutable_map.range_mut(span())),
        ),
        (
            "MutableOrderedSet::range",
            mutable_set.range(span()).copied().collect(),
        ),
        (
            "AdaptiveOrderedMap(sorted)::range",
            pair_keys(sorted.range(span())),
        ),
        (
            "AdaptiveOrderedMap(sorted)::range_mut",
            pair_keys(sorted.range_mut(span())),
        ),
        (
            "AdaptiveOrderedMap(tree)::range",
            pair_keys(tree.range(span())),
        ),
        (
            "AdaptiveOrderedMap(tree)::range_mut",
            pair_keys(tree.range_mut(span())),
        ),
    ]
}

/// A range type that implements `OrderedBounds` works in the frozen, the
/// mutable and the adaptive families, and selects the keys of the standard
/// set in each. That is the portable form across `freeze` and `thaw`.
#[test]
fn a_downstream_range_type_with_bounds_selects_the_same_keys_in_every_ordered_family() {
    for mask in 0_u8..32 {
        let keys: Vec<u8> = (0..5).filter(|bit| mask & (1 << bit) != 0).collect();
        let model: BTreeSet<u8> = keys.iter().copied().collect();
        for low in 0..=5 {
            for high in low..=5 {
                let expected: Vec<u8> = model.range(low..=high).copied().collect();
                for (family, found) in span_in_every_family(&keys, || Span { low, high }) {
                    assert_eq!(found, expected, "{family} keys={keys:?} {low}..={high}");
                }
            }
        }
    }
}

/// Inverted bounds of a downstream range type follow `[ORD-RANGE-PARITY]`:
/// nothing from an empty collection, a panic from a nonempty one.
#[test]
fn a_downstream_range_type_with_inverted_bounds_is_rejected_when_nonempty() {
    let inverted = || Span { low: 4, high: 2 };
    for (family, found) in span_in_every_family(&[], inverted) {
        assert!(found.is_empty(), "{family}");
    }

    let keys = [1, 3, 5];
    let rejects = |seek: &mut dyn FnMut() -> usize| catch_unwind(AssertUnwindSafe(seek)).is_err();
    let frozen_map: FrozenOrderedMap<u8, u16> = entries(&keys).collect();
    let frozen_set: FrozenOrderedSet<u8> = keys.into_iter().collect();
    let mut mutable_map: MutableOrderedMap<u8, u16> = entries(&keys).collect();
    let mutable_set: MutableOrderedSet<u8> = keys.into_iter().collect();
    assert!(rejects(&mut || frozen_map.range(inverted()).count()));
    assert!(rejects(&mut || frozen_set.range(inverted()).count()));
    assert!(rejects(&mut || mutable_map.range(inverted()).count()));
    assert!(rejects(&mut || mutable_map.range_mut(inverted()).count()));
    assert!(rejects(&mut || mutable_set.range(inverted()).count()));
    for mut map in [adaptive_sorted(&keys), adaptive_tree(&keys)] {
        let repr = map.representation();
        assert!(rejects(&mut || map.range(inverted()).count()), "{repr:?}");
        assert!(
            rejects(&mut || map.range_mut(inverted()).count()),
            "{repr:?}"
        );
    }
}

/// A predicate-only range type is accepted by the sorted-slice families,
/// which locate a range by its two predicates alone.
#[test]
fn a_predicate_only_range_type_selects_keys_in_the_frozen_families() {
    for mask in 0_u8..32 {
        let keys: Vec<u8> = (0..5).filter(|bit| mask & (1 << bit) != 0).collect();
        let model: BTreeSet<u8> = keys.iter().copied().collect();
        let frozen_map: FrozenOrderedMap<u8, u16> = entries(&keys).collect();
        let frozen_set: FrozenOrderedSet<u8> = keys.iter().copied().collect();
        for low in 0..=5 {
            let expected: Vec<u8> = model.range(low..).copied().collect();
            assert_eq!(pair_keys(frozen_map.range(AtLeast(low))), expected);
            let found: Vec<u8> = frozen_set.range(AtLeast(low)).copied().collect();
            assert_eq!(found, expected);
            let backward: Vec<u8> = frozen_set.range(AtLeast(low)).rev().copied().collect();
            assert!(backward.iter().rev().eq(expected.iter()));
        }
    }
}
