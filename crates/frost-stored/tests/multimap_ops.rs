//! Multimaps: sequence and set fibers against a model, the absent-iff-empty
//! rule under mutation and under panicking callbacks, and relational
//! composition against a join oracle.

#![cfg(feature = "std")]
#![forbid(unsafe_code)]
// The package under test, under the name its users import.
extern crate frost_stored as frost;

use core::cell::Cell;
use core::cmp::Ordering;
use core::fmt::Debug;
use core::hash::{BuildHasherDefault, Hash, Hasher};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use frost::family::{
    FrozenHashMultimap, FrozenHashSetMultimap, FrozenOrderedMultimap, FrozenOrderedSetMultimap,
    MutableHashMultimap, MutableHashSetMultimap, MutableOrderedMultimap, MutableOrderedSetMultimap,
};
use frost::read::MultimapSliceRef;
use proptest::prelude::*;

type Entries = Vec<(i8, i8)>;
/// Key to fiber. A model never holds an empty fiber.
type Fibers = BTreeMap<i8, Vec<i8>>;

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

/// Sequence fibers: insertion order, duplicates kept.
fn sequence_model(entries: &[(i8, i8)]) -> Fibers {
    let mut fibers = Fibers::new();
    for &(key, value) in entries {
        fibers.entry(key).or_default().push(value);
    }
    fibers
}

/// Set fibers: ascending, distinct.
fn set_model(entries: &[(i8, i8)]) -> Fibers {
    let mut sets: BTreeMap<i8, BTreeSet<i8>> = BTreeMap::new();
    for &(key, value) in entries {
        sets.entry(key).or_default().insert(value);
    }
    sets.into_iter()
        .map(|(key, set)| (key, set.into_iter().collect()))
        .collect()
}

fn total(fibers: &Fibers) -> usize {
    fibers.values().map(Vec::len).sum()
}

// ---------------------------------------------------------------------------
// The eight multimap types behind one test-side adapter.
// ---------------------------------------------------------------------------

trait Multimap: Sized + Clone + PartialEq + Debug {
    const NAME: &'static str;
    const SET: bool;
    fn build(entries: &[(i8, i8)]) -> Self;
    /// Fibers by key. Panics on an empty fiber, a repeated key, or (for an
    /// ordered type) keys out of order.
    fn fibers(&self) -> Fibers;
    fn get(&self, key: i8) -> &[i8];
    fn has_key(&self, key: i8) -> bool;
    fn keys_len(&self) -> usize;
    fn values_len(&self) -> usize;
    fn empty(&self) -> bool;

    fn model(entries: &[(i8, i8)]) -> Fibers {
        if Self::SET {
            set_model(entries)
        } else {
            sequence_model(entries)
        }
    }
}

macro_rules! impl_multimap {
    ($($map:ident: set = $set:literal, sorted = $sorted:literal;)*) => {$(
        impl Multimap for $map<i8, i8> {
            const NAME: &'static str = stringify!($map);
            const SET: bool = $set;
            fn build(entries: &[(i8, i8)]) -> Self {
                entries.iter().copied().collect()
            }
            fn fibers(&self) -> Fibers {
                let mut keys = Vec::new();
                let mut fibers = Fibers::new();
                for (key, fiber) in self {
                    assert!(!fiber.is_empty(), "{}: empty fiber for {key}", Self::NAME);
                    keys.push(*key);
                    assert!(
                        fibers.insert(*key, fiber.to_vec()).is_none(),
                        "{}: key {key} yielded twice",
                        Self::NAME
                    );
                }
                assert!(!$sorted || keys.is_sorted(), "{}: keys out of order", Self::NAME);
                assert_eq!(self.iter().len(), fibers.len());
                fibers
            }
            fn get(&self, key: i8) -> &[i8] {
                self.get_values(&key)
            }
            fn has_key(&self, key: i8) -> bool {
                self.contains_key(&key)
            }
            fn keys_len(&self) -> usize {
                self.distinct_keys_len()
            }
            fn values_len(&self) -> usize {
                self.total_values_len()
            }
            fn empty(&self) -> bool {
                self.is_empty()
            }
        }
    )*};
}

impl_multimap! {
    FrozenOrderedMultimap: set = false, sorted = true;
    MutableOrderedMultimap: set = false, sorted = true;
    FrozenHashMultimap: set = false, sorted = false;
    MutableHashMultimap: set = false, sorted = false;
    FrozenOrderedSetMultimap: set = true, sorted = true;
    MutableOrderedSetMultimap: set = true, sorted = true;
    FrozenHashSetMultimap: set = true, sorted = false;
    MutableHashSetMultimap: set = true, sorted = false;
}

/// Call `$check::<Multimap>($args)` for each of the eight types.
macro_rules! for_each_multimap {
    ($check:ident($($arg:expr),*)) => {
        $check::<FrozenOrderedMultimap<i8, i8>>($($arg),*);
        $check::<MutableOrderedMultimap<i8, i8>>($($arg),*);
        $check::<FrozenHashMultimap<i8, i8>>($($arg),*);
        $check::<MutableHashMultimap<i8, i8>>($($arg),*);
        $check::<FrozenOrderedSetMultimap<i8, i8>>($($arg),*);
        $check::<MutableOrderedSetMultimap<i8, i8>>($($arg),*);
        $check::<FrozenHashSetMultimap<i8, i8>>($($arg),*);
        $check::<MutableHashSetMultimap<i8, i8>>($($arg),*);
    };
}

/// Every observation of `map` agrees with `model`.
fn check_state<M: Multimap>(map: &M, model: &Fibers, context: &str) {
    let name = M::NAME;
    assert_eq!(map.fibers(), *model, "{name} fibers: {context}");
    assert_eq!(map.keys_len(), model.len(), "{name} keys: {context}");
    assert_eq!(map.values_len(), total(model), "{name} values: {context}");
    assert_eq!(map.empty(), model.is_empty(), "{name} empty: {context}");
    for key in -9..=9 {
        let expected: &[i8] = model.get(&key).map_or(&[], Vec::as_slice);
        assert_eq!(map.get(key), expected, "{name} get({key}): {context}");
        assert_eq!(
            map.has_key(key),
            !expected.is_empty(),
            "{name} has_key({key}): {context}"
        );
    }
    if M::SET {
        for fiber in model.values() {
            assert!(fiber.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }
}

fn check_construction<M: Multimap>(entries: &[(i8, i8)]) {
    let map = M::build(entries);
    check_state(&map, &M::model(entries), &format!("entries={entries:?}"));
    // Equality is over fibers: entry order across keys does not matter.
    let mut by_key = entries.to_vec();
    by_key.sort_by_key(|(key, _)| *key); // stable: each fiber keeps its order
    assert_eq!(M::build(&by_key), map, "{} entries={entries:?}", M::NAME);
}

// ---------------------------------------------------------------------------
// Construction and lookup
// ---------------------------------------------------------------------------

#[test]
fn sequence_fibers_keep_order_and_duplicates_and_set_fibers_do_not() {
    let entries = [(7, 2), (7, 1), (7, 2)];
    let sequence = |map: &dyn Fn(i8) -> Vec<i8>, len: (usize, usize)| {
        assert_eq!(map(7), [2, 1, 2]);
        assert_eq!(len, (1, 3));
    };
    let set = |map: &dyn Fn(i8) -> Vec<i8>, len: (usize, usize)| {
        assert_eq!(map(7), [1, 2]);
        assert_eq!(len, (1, 2));
    };
    macro_rules! observe {
        ($check:ident, $($map:ident),*) => {$(
            let map: $map<i8, i8> = entries.into_iter().collect();
            $check(
                &|key| map.get_values(&key).to_vec(),
                (map.distinct_keys_len(), map.total_values_len()),
            );
            assert!(map.get_values(&8).is_empty());
        )*};
    }
    observe!(
        sequence,
        FrozenOrderedMultimap,
        MutableOrderedMultimap,
        FrozenHashMultimap,
        MutableHashMultimap
    );
    observe!(
        set,
        FrozenOrderedSetMultimap,
        MutableOrderedSetMultimap,
        FrozenHashSetMultimap,
        MutableHashSetMultimap
    );
}

#[test]
fn construction_matches_the_model_for_every_short_entry_list() {
    // Every list of up to four entries over two keys and two values.
    let pairs = [(0, 0), (0, 1), (1, 0), (1, 1)];
    let mut lists: Vec<Entries> = vec![Vec::new()];
    let mut frontier = lists.clone();
    for _ in 0..4 {
        let mut next = Vec::new();
        for list in &frontier {
            for pair in pairs {
                let mut longer = list.clone();
                longer.push(pair);
                next.push(longer);
            }
        }
        lists.extend(next.iter().cloned());
        frontier = next;
    }
    assert_eq!(lists.len(), 1 + 4 + 16 + 64 + 256);
    for entries in &lists {
        for_each_multimap!(check_construction(entries));
    }
}

fn entries_strategy() -> impl Strategy<Value = Entries> {
    proptest::collection::vec((-5_i8..5, -4_i8..4), 0..48)
}

/// Freezing and thawing keep the fibers, and incremental insertion agrees
/// with bulk construction.
macro_rules! check_transitions {
    ($entries:expr; $($mutable:ident => $frozen:ident),* $(,)?) => {$({
        let entries: &[(i8, i8)] = $entries;
        let model = <$mutable<i8, i8> as Multimap>::model(entries);
        let mutable = <$mutable<i8, i8> as Multimap>::build(entries);
        let frozen = <$frozen<i8, i8> as Multimap>::build(entries);

        let refrozen = mutable.clone().freeze();
        check_state(&refrozen, &model, "freeze");
        assert_eq!(refrozen, frozen);
        let thawed = frozen.clone().thaw();
        check_state(&thawed, &model, "thaw");
        assert_eq!(thawed, mutable);
        assert_eq!(thawed.freeze(), frozen);

        let mut incremental = <$mutable<i8, i8>>::default();
        for &entry in entries {
            incremental.extend(core::iter::once(entry));
        }
        check_state(&incremental, &model, "incremental");
        assert_eq!(incremental, mutable);
    })*};
}

proptest! {
    #[test]
    fn construction_matches_the_model(entries in entries_strategy()) {
        for_each_multimap!(check_construction(&entries));
    }

    #[test]
    fn freeze_and_thaw_keep_every_fiber(entries in entries_strategy()) {
        check_transitions!(
            &entries;
            MutableOrderedMultimap => FrozenOrderedMultimap,
            MutableHashMultimap => FrozenHashMultimap,
            MutableOrderedSetMultimap => FrozenOrderedSetMultimap,
            MutableHashSetMultimap => FrozenHashSetMultimap,
        );
    }
}

#[test]
fn empty_multimaps_hold_nothing() {
    for_each_multimap!(check_construction(&[]));
    assert_eq!(
        FrozenOrderedMultimap::<i8, i8>::default(),
        FrozenOrderedMultimap::from_iter([])
    );
    assert_eq!(
        FrozenOrderedSetMultimap::<i8, i8>::default(),
        FrozenOrderedSetMultimap::from_iter([])
    );
    let hashed: FrozenHashMultimap<i8, i8> = FrozenHashMultimap::default();
    assert!(hashed.is_empty() && hashed.iter().next().is_none());
    let hashed: FrozenHashSetMultimap<i8, i8> = FrozenHashSetMultimap::default();
    assert_eq!(hashed.total_values_len(), 0);
}

#[test]
fn lookup_takes_a_borrowed_form_of_the_key() {
    let entries = || {
        [("pear", 2), ("fig", 9), ("pear", 1)]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
    };
    let ordered: FrozenOrderedMultimap<String, u8> = entries().collect();
    let hashed: FrozenHashMultimap<String, u8> = entries().collect();
    let ordered_set: FrozenOrderedSetMultimap<String, u8> = entries().collect();
    let hashed_set: FrozenHashSetMultimap<String, u8> = entries().collect();
    assert_eq!(ordered.get_values("pear"), [2, 1]);
    assert_eq!(hashed.get_values("pear"), [2, 1]);
    assert_eq!(ordered_set.get_values("pear"), [1, 2]);
    assert_eq!(hashed_set.get_values("pear"), [1, 2]);
    assert!(ordered.get_values("plum").is_empty() && !hashed.contains_key("plum"));
    assert!(ordered_set.contains_entry("fig", &9) && hashed_set.contains_entry("fig", &9));
    assert!(!ordered_set.contains_entry("fig", &2) && !hashed_set.contains_entry("plum", &9));
    assert_eq!(ordered.keys(), ["fig", "pear"]);
    assert_eq!(format!("{ordered:?}"), r#"{"fig": [9], "pear": [2, 1]}"#);
    assert_eq!(
        format!("{ordered_set:?}"),
        r#"{"fig": [9], "pear": [1, 2]}"#
    );
    assert_eq!(
        hashed
            .iter()
            .fold(0_usize, |acc, (_, vals)| acc + vals.len()),
        3
    );
    let expected_hashed = |first: (&String, &[u8])| -> Vec<(String, Vec<u8>)> {
        let mut expected = vec![
            (String::from("fig"), vec![9_u8]),
            (String::from("pear"), vec![2_u8, 1_u8]),
        ];
        let first_owned = (first.0.clone(), first.1.to_vec());
        let pos = expected
            .iter()
            .position(|entry| entry == &first_owned)
            .expect("first yielded pair must match independent fixture");
        expected.remove(pos);
        expected.sort();
        expected
    };
    let mut hashed_iter = hashed.iter();
    let first_pair = hashed_iter.next().expect("nonempty hashed multimap");
    let expected_rem = expected_hashed(first_pair);
    let mut cloned_rem: Vec<(String, Vec<u8>)> = hashed_iter
        .clone()
        .map(|(k, v)| (k.clone(), v.to_vec()))
        .collect();
    cloned_rem.sort();
    let mut orig_rem: Vec<(String, Vec<u8>)> =
        hashed_iter.map(|(k, v)| (k.clone(), v.to_vec())).collect();
    orig_rem.sort();
    assert_eq!(cloned_rem, expected_rem);
    assert_eq!(orig_rem, expected_rem);
    let mut ord_iter = ordered.iter();
    assert_eq!(
        ord_iter.next().map(|(k, v)| (k.as_str(), v)),
        Some(("fig", &[9][..]))
    );
    let ord_rem: Vec<(&str, &[u8])> = ord_iter.clone().map(|(k, v)| (k.as_str(), v)).collect();
    assert_eq!(ord_rem, vec![("pear", &[2, 1][..])]);
    assert_eq!(
        ord_iter.next_back().map(|(k, v)| (k.as_str(), v)),
        Some(("pear", &[2, 1][..]))
    );
    assert_eq!(ord_iter.next(), None);
    let mut_ordered_set_dbg = ordered_set.clone().thaw();
    assert_eq!(
        format!("{mut_ordered_set_dbg:?}"),
        r#"{"fig": [9], "pear": [1, 2]}"#
    );
    let mut_hashed_set_dbg = hashed_set.clone().thaw();
    assert!(format!("{mut_hashed_set_dbg:?}").contains("pear"));

    let mut mutable = ordered_set.thaw();
    assert_eq!(mutable.remove_value("pear", &2), Some(2));
    assert_eq!(mutable.remove_key("pear"), Some(vec![1]));
    assert_eq!(mutable.remove_key("pear"), None);
    let mut mutable = hashed.thaw();
    let mut mut_iter = mutable.iter();
    let mut_first = mut_iter.next().expect("nonempty mutable hashed multimap");
    let expected_mut_rem = expected_hashed(mut_first);
    let mut mut_cloned: Vec<(String, Vec<u8>)> = mut_iter
        .clone()
        .map(|(k, v)| (k.clone(), v.to_vec()))
        .collect();
    mut_cloned.sort();
    let mut mut_orig: Vec<(String, Vec<u8>)> =
        mut_iter.map(|(k, v)| (k.clone(), v.to_vec())).collect();
    mut_orig.sort();
    assert_eq!(mut_cloned, expected_mut_rem);
    assert_eq!(mut_orig, expected_mut_rem);
    assert_eq!(mutable.pop_value("pear"), Some(1));
    assert_eq!(mutable.remove_value("pear", &2), Some(2));
    assert!(!mutable.contains_key("pear"));
}

// ---------------------------------------------------------------------------
// Mutation: a key is present if and only if its fiber is nonempty
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Step {
    Insert(i8, i8),
    RemoveValue(i8, i8),
    /// Remove the last value of the fiber.
    RemoveLast(i8),
    RemoveKey(i8),
    FreezeThaw,
    Clear,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    let key = -3_i8..3;
    let value = -2_i8..3;
    prop_oneof![
        8 => (key.clone(), value.clone()).prop_map(|(key, value)| Step::Insert(key, value)),
        5 => (key.clone(), value).prop_map(|(key, value)| Step::RemoveValue(key, value)),
        3 => key.clone().prop_map(Step::RemoveLast),
        2 => key.prop_map(Step::RemoveKey),
        1 => Just(Step::FreezeThaw),
        1 => Just(Step::Clear),
    ]
}

/// Remove the value at `index` of the fiber of `key`, and the key with its
/// last value.
fn model_take(model: &mut Fibers, key: i8, index: Option<usize>) -> Option<i8> {
    let value = model.get_mut(&key)?.remove(index?);
    if model[&key].is_empty() {
        model.remove(&key);
    }
    Some(value)
}

fn position(model: &Fibers, key: i8, value: i8) -> Option<usize> {
    model.get(&key)?.iter().position(|held| *held == value)
}

fn last(model: &Fibers, key: i8) -> Option<usize> {
    model.get(&key).map(|fiber| fiber.len() - 1)
}

macro_rules! mutation_matches_the_model {
    ($($check:ident => $map:ident, |$model:ident, $subject:ident, $key:ident, $value:ident|
        insert: $insert:block, remove_last: $remove_last:block;)*) => {
        $(
            fn $check(steps: Vec<Step>) -> Result<(), TestCaseError> {
                let mut $subject = <$map<i8, i8>>::default();
                let mut $model = Fibers::new();
                for step in steps {
                    match step {
                        Step::Insert($key, $value) => $insert,
                        Step::RemoveValue($key, $value) => {
                            let at = position(&$model, $key, $value);
                            let expected = model_take(&mut $model, $key, at);
                            prop_assert_eq!($subject.remove_value(&$key, &$value), expected);
                        }
                        Step::RemoveLast($key) => $remove_last,
                        Step::RemoveKey($key) => {
                            let expected = $model.remove(&$key);
                            prop_assert_eq!($subject.remove_key(&$key), expected);
                        }
                        Step::FreezeThaw => {
                            let frozen = $subject.clone().freeze();
                            check_state(&frozen, &$model, "frozen");
                            prop_assert_eq!(&frozen.thaw(), &$subject);
                        }
                        Step::Clear => {
                            $model.clear();
                            $subject.clear();
                        }
                    }
                    check_state(&$subject, &$model, "after a step");
                }
                // A rebuilt map equals the mutated one: no state leaks.
                let rebuilt: $map<i8, i8> = $model
                    .iter()
                    .flat_map(|(key, fiber)| fiber.iter().map(move |value| (*key, *value)))
                    .collect();
                prop_assert_eq!(rebuilt, $subject);
                Ok(())
            }
        )*
    };
}

fn steps_strategy() -> impl Strategy<Value = Vec<Step>> {
    proptest::collection::vec(step_strategy(), 0..60)
}

proptest! {
    #[test]
    fn mutable_ordered_multimap_mutation_matches_the_model(steps in steps_strategy()) {
        check_ordered_sequence_mutation(steps)?;
    }

    #[test]
    fn mutable_hash_multimap_mutation_matches_the_model(steps in steps_strategy()) {
        check_hash_sequence_mutation(steps)?;
    }

    #[test]
    fn mutable_ordered_set_multimap_mutation_matches_the_model(steps in steps_strategy()) {
        check_ordered_set_mutation(steps)?;
    }

    #[test]
    fn mutable_hash_set_multimap_mutation_matches_the_model(steps in steps_strategy()) {
        check_hash_set_mutation(steps)?;
    }
}

mutation_matches_the_model! {
    check_ordered_sequence_mutation => MutableOrderedMultimap,
        |model, map, key, value|
        insert: {
            model.entry(key).or_default().push(value);
            map.insert(key, value);
        },
        remove_last: {
            let at = last(&model, key);
            let expected = model_take(&mut model, key, at);
            prop_assert_eq!(map.pop_value(&key), expected);
        };
    check_hash_sequence_mutation => MutableHashMultimap,
        |model, map, key, value|
        insert: {
            model.entry(key).or_default().push(value);
            map.insert(key, value);
        },
        remove_last: {
            let at = last(&model, key);
            let expected = model_take(&mut model, key, at);
            prop_assert_eq!(map.pop_value(&key), expected);
        };
    check_ordered_set_mutation => MutableOrderedSetMultimap,
        |model, map, key, value|
        insert: {
            let fiber = model.entry(key).or_default();
            let fresh = !fiber.contains(&value);
            if fresh {
                fiber.push(value);
                fiber.sort_unstable();
            }
            prop_assert_eq!(map.insert(key, value), fresh);
            prop_assert!(map.contains_entry(&key, &value));
        },
        remove_last: {
            // A set fiber is ascending: its last value is its greatest.
            let at = last(&model, key);
            let greatest = model_take(&mut model, key, at);
            let removed = greatest.and_then(|value| map.remove_value(&key, &value));
            prop_assert_eq!(removed, greatest);
        };
    check_hash_set_mutation => MutableHashSetMultimap,
        |model, map, key, value|
        insert: {
            let fiber = model.entry(key).or_default();
            let fresh = !fiber.contains(&value);
            if fresh {
                fiber.push(value);
                fiber.sort_unstable();
            }
            prop_assert_eq!(map.insert(key, value), fresh);
            prop_assert!(map.contains_entry(&key, &value));
        },
        remove_last: {
            let at = last(&model, key);
            let greatest = model_take(&mut model, key, at);
            let removed = greatest.and_then(|value| map.remove_value(&key, &value));
            prop_assert_eq!(removed, greatest);
        };
}

#[test]
fn removing_the_last_value_of_a_key_removes_the_key() {
    macro_rules! check {
        ($($map:ident),*) => {$(
            let mut map = <$map<&str, i8>>::default();
            map.extend([("k", 1), ("k", 2), ("j", 3)]);
            assert_eq!(map.remove_value("k", &1), Some(1));
            assert!(map.contains_key("k"));
            assert_eq!(map.remove_value("k", &9), None, "an absent value");
            assert_eq!(map.remove_value("k", &2), Some(2));
            assert!(!map.contains_key("k"), "{}", stringify!($map));
            assert!(map.get_values("k").is_empty());
            assert_eq!((map.distinct_keys_len(), map.total_values_len()), (1, 1));
            assert_eq!(map.remove_value("k", &2), None, "an absent key");
            assert_eq!(map.iter().count(), 1, "no empty fiber is yielded");
            let frozen = map.clone().freeze();
            assert_eq!((frozen.distinct_keys_len(), frozen.total_values_len()), (1, 1));
            assert_eq!(map.remove_key("j"), Some(vec![3]));
            assert!(map.is_empty() && map.freeze().is_empty());
        )*};
    }
    check!(
        MutableOrderedMultimap,
        MutableHashMultimap,
        MutableOrderedSetMultimap,
        MutableHashSetMultimap
    );
}

// ---------------------------------------------------------------------------
// Representatives
// ---------------------------------------------------------------------------

/// Equivalence, order and hash see only `key`; `tag` tells two equivalent
/// representatives apart.
#[derive(Clone, Copy, Debug)]
struct Tagged {
    key: u8,
    tag: char,
}

const fn tagged(key: u8, tag: char) -> Tagged {
    Tagged { key, tag }
}

impl PartialEq for Tagged {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for Tagged {}
impl PartialOrd for Tagged {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Tagged {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}
impl Hash for Tagged {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

/// The key tag and value tags of the only fiber.
fn only_fiber<'a>(
    mut fibers: impl Iterator<Item = (&'a Tagged, &'a [Tagged])>,
) -> (char, Vec<char>) {
    let (key, fiber) = fibers.next().expect("one fiber");
    assert!(fibers.next().is_none(), "one fiber");
    (key.tag, fiber.iter().map(|value| value.tag).collect())
}

#[test]
fn the_first_key_representative_is_kept_and_set_fibers_keep_the_first_value() {
    let entries = [
        (tagged(1, 'a'), tagged(5, 'x')),
        (tagged(1, 'b'), tagged(4, 'w')),
        (tagged(1, 'c'), tagged(5, 'y')),
    ];
    macro_rules! check {
        ($expected:expr; $($map:ident),*) => {$(
            let built: $map<Tagged, Tagged> = entries.into_iter().collect();
            assert_eq!(only_fiber(built.iter()), ('a', $expected), stringify!($map));
        )*};
    }
    check!(vec!['x', 'w', 'y'];
        FrozenOrderedMultimap, MutableOrderedMultimap, FrozenHashMultimap, MutableHashMultimap);
    check!(vec!['w', 'x'];
        FrozenOrderedSetMultimap, MutableOrderedSetMultimap, FrozenHashSetMultimap,
        MutableHashSetMultimap);

    // Incremental insertion keeps the stored key, and a set keeps the
    // stored value and reports the refusal.
    let mut ordered = MutableOrderedSetMultimap::new();
    let mut hashed = MutableHashSetMultimap::new();
    for (key, value) in entries {
        let fresh = value.tag != 'y';
        assert_eq!(ordered.insert(key, value), fresh);
        assert_eq!(hashed.insert(key, value), fresh);
    }
    assert_eq!(only_fiber(ordered.iter()), ('a', vec!['w', 'x']));
    assert_eq!(only_fiber(hashed.iter()), ('a', vec!['w', 'x']));
    assert_eq!(
        only_fiber(ordered.freeze().thaw().iter()),
        ('a', vec!['w', 'x'])
    );
    assert_eq!(
        only_fiber(hashed.freeze().thaw().iter()),
        ('a', vec!['w', 'x'])
    );
}

// ---------------------------------------------------------------------------
// Relational composition
// ---------------------------------------------------------------------------

/// Independent oracle: the nested-loop join of two pair lists.
fn join(left: &[(i8, i8)], right: &[(i8, i8)]) -> Entries {
    let mut out = BTreeSet::new();
    for &(a, b) in left {
        for &(middle, c) in right {
            if b == middle {
                out.insert((a, c));
            }
        }
    }
    out.into_iter().collect()
}

type OrderedRelation = FrozenOrderedSetMultimap<i8, i8>;
type HashedRelation = FrozenHashSetMultimap<i8, i8>;

/// `compose(left, right)` equals the join, in canonical form.
fn check_composition<L, R, Out>(
    left: &[(i8, i8)],
    right: &[(i8, i8)],
    compose: impl Fn(&L, &R) -> Out,
) where
    L: Multimap,
    R: Multimap,
    Out: Multimap,
{
    let context = format!("{}∘{} left={left:?} right={right:?}", L::NAME, R::NAME);
    let (left_relation, right_relation) = (L::build(left), R::build(right));
    let (left_before, right_before) = (left_relation.clone(), right_relation.clone());
    let composed = compose(&left_relation, &right_relation);
    assert_eq!(left_relation, left_before, "operand unchanged: {context}");
    assert_eq!(right_relation, right_before, "operand unchanged: {context}");

    let expected = join(left, right);
    check_state(&composed, &set_model(&expected), &context);
    // Canonical: equal to the relation built directly from the joined pairs.
    assert_eq!(composed, Out::build(&expected), "{context}");
    assert_eq!(composed.values_len(), expected.len(), "{context}");
}

fn check_composition_in_every_profile(left: &[(i8, i8)], right: &[(i8, i8)]) {
    check_composition(left, right, |l: &OrderedRelation, r: &OrderedRelation| {
        l.compose(r)
    });
    check_composition(left, right, |l: &OrderedRelation, r: &HashedRelation| {
        l.compose(r)
    });
    check_composition(left, right, |l: &HashedRelation, r: &OrderedRelation| {
        l.compose(r)
    });
    check_composition(left, right, |l: &HashedRelation, r: &HashedRelation| {
        l.compose(r)
    });
}

#[test]
fn composition_matches_the_join_on_named_shapes() {
    // Diamond: two paths from 1 to 9 give one pair.
    let diamond_left = [(1, 10), (1, 20)];
    let diamond_right = [(10, 9), (20, 9)];
    assert_eq!(join(&diamond_left, &diamond_right), [(1, 9)]);
    check_composition_in_every_profile(&diamond_left, &diamond_right);

    // Empty operands.
    check_composition_in_every_profile(&[], &[]);
    check_composition_in_every_profile(&[], &[(1, 2)]);
    check_composition_in_every_profile(&[(1, 2)], &[]);

    // Unmatched: 2 reaches only a middle value with no fiber; 30 is never
    // reached. Key 2 is absent, not present with an empty fiber.
    let unmatched_left = [(1, 10), (2, 20)];
    let unmatched_right = [(10, 5), (30, 6)];
    assert_eq!(join(&unmatched_left, &unmatched_right), [(1, 5)]);
    check_composition_in_every_profile(&unmatched_left, &unmatched_right);
    let composed =
        OrderedRelation::build(&unmatched_left).compose(&HashedRelation::build(&unmatched_right));
    assert!(!composed.contains_key(&2) && composed.get_values(&2).is_empty());
    assert_eq!(composed.distinct_keys_len(), 1);

    // No middle value matches at all.
    check_composition_in_every_profile(&[(1, 10), (2, 11)], &[(12, 1), (13, 2)]);

    // Fan-out and fan-in with overlapping images, given out of order.
    check_composition_in_every_profile(
        &[(3, 2), (1, 2), (1, 1), (3, 3), (2, 3)],
        &[(3, 7), (1, 9), (2, 8), (2, 7), (1, 8), (3, 7)],
    );
}

#[test]
fn composition_matches_the_join_for_every_pair_of_small_relations() {
    // Every relation over a two-element domain: 16 subsets of four pairs.
    let pairs = [(0, 0), (0, 1), (1, 0), (1, 1)];
    let relations: Vec<Entries> = (0_u8..16)
        .map(|mask| {
            pairs
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, pair)| *pair)
                .collect()
        })
        .collect();
    for left in &relations {
        for right in &relations {
            check_composition_in_every_profile(left, right);
        }
    }
}

fn relation_strategy() -> impl Strategy<Value = Entries> {
    proptest::collection::vec((-4_i8..4, -4_i8..4), 0..24)
}

proptest! {
    #[test]
    fn composition_matches_the_join(
        left in relation_strategy(),
        right in relation_strategy(),
    ) {
        check_composition_in_every_profile(&left, &right);
    }

    #[test]
    fn composition_is_associative_and_has_identities(
        first in relation_strategy(),
        second in relation_strategy(),
        third in relation_strategy(),
    ) {
        let (r, s, t) = (
            OrderedRelation::build(&first),
            HashedRelation::build(&second),
            OrderedRelation::build(&third),
        );
        prop_assert_eq!(r.compose(&s).compose(&t), r.compose(&s.compose(&t)));
        let (r, s, t) = (
            HashedRelation::build(&first),
            OrderedRelation::build(&second),
            HashedRelation::build(&third),
        );
        prop_assert_eq!(r.compose(&s).compose(&t), r.compose(&s.compose(&t)));

        let identity: Entries = (-4..4).map(|value| (value, value)).collect();
        let ordered = OrderedRelation::build(&first);
        let hashed = HashedRelation::build(&first);
        prop_assert_eq!(&ordered.compose(&HashedRelation::build(&identity)), &ordered);
        prop_assert_eq!(&OrderedRelation::build(&identity).compose(&ordered), &ordered);
        prop_assert_eq!(&hashed.compose(&OrderedRelation::build(&identity)), &hashed);
        prop_assert_eq!(&HashedRelation::build(&identity).compose(&hashed), &hashed);
    }
}

#[test]
fn composition_keeps_the_left_key_and_the_first_reached_value() {
    let left: FrozenOrderedSetMultimap<Tagged, u8> = [(tagged(1, 'L'), 5), (tagged(1, 'M'), 6)]
        .into_iter()
        .collect();
    // Both middle values reach a value equivalent to 9, with different tags.
    let right: FrozenHashSetMultimap<u8, Tagged> = [
        (6, tagged(9, 'q')),
        (5, tagged(9, 'p')),
        (5, tagged(8, 'o')),
    ]
    .into_iter()
    .collect();
    // Middle values are visited in ascending order: 5 before 6.
    assert_eq!(
        only_fiber(left.compose(&right).iter()),
        ('L', vec!['o', 'p'])
    );

    let hashed_left: FrozenHashSetMultimap<Tagged, u8> = [(tagged(1, 'L'), 5), (tagged(1, 'M'), 6)]
        .into_iter()
        .collect();
    let ordered_right: FrozenOrderedSetMultimap<u8, Tagged> = right
        .iter()
        .flat_map(|(key, fiber)| fiber.iter().map(move |value| (*key, *value)))
        .collect();
    assert_eq!(
        only_fiber(hashed_left.compose(&ordered_right).iter()),
        ('L', vec!['o', 'p'])
    );
}

#[test]
fn composition_clones_owned_values_and_keeps_the_left_hasher() {
    type Fixed = BuildHasherDefault<DefaultHasher>;
    let left: FrozenHashSetMultimap<String, String, Fixed> =
        FrozenHashSetMultimap::from_iter_with_hasher(
            [("a", "m"), ("a", "n"), ("b", "n")]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.to_owned())),
            Fixed::default(),
        );
    let right: FrozenOrderedSetMultimap<String, Vec<u8>> =
        [("m", vec![2]), ("n", vec![1]), ("n", vec![2])]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
    let composed: FrozenHashSetMultimap<String, Vec<u8>, Fixed> = left.compose(&right);
    assert_eq!(composed.get_values("a"), [vec![1], vec![2]]);
    assert_eq!(composed.get_values("b"), [vec![1], vec![2]]);
    assert_eq!(composed.total_values_len(), 4);
    let _: &Fixed = composed.hasher();
    // The operands are still whole.
    assert_eq!((left.total_values_len(), right.total_values_len()), (3, 3));
}

/// A caller-defined right operand that breaks the fiber rule: unsorted,
/// with a duplicate.
struct Unruly;

impl MultimapSliceRef<i8> for Unruly {
    type Value = i8;
    fn get_values(&self, key: &i8) -> &[i8] {
        match key {
            1 => &[9, 3, 9, 4],
            2 => &[4, 1],
            _ => &[],
        }
    }
}

#[test]
fn composition_with_any_fiber_source_yields_ascending_distinct_fibers() {
    let left = OrderedRelation::build(&[(0, 1), (0, 2), (5, 2), (6, 3)]);
    let composed = left.compose(&Unruly);
    assert_eq!(composed.get_values(&0), [1, 3, 4, 9]);
    assert_eq!(composed.get_values(&5), [1, 4]);
    assert!(!composed.contains_key(&6));
    assert_eq!(
        (composed.distinct_keys_len(), composed.total_values_len()),
        (2, 6)
    );

    let hashed = HashedRelation::build(&[(0, 1), (0, 2), (6, 3)]).compose(&Unruly);
    assert_eq!(hashed.get_values(&0), [1, 3, 4, 9]);
    assert_eq!(hashed.distinct_keys_len(), 1);

    // A relation is its own fiber source through the public trait.
    let as_source: &dyn MultimapSliceRef<i8, Value = i8> = &left;
    assert_eq!(as_source.get_values(&0), [1, 2]);
    assert_eq!(as_source.get_values(&7), [0_i8; 0]);
}

// ---------------------------------------------------------------------------
// Panics in key and value callbacks, and in drops, during removal
// ---------------------------------------------------------------------------

/// The switch shared by every [`Volatile`] key and value of one test.
#[derive(Debug, Default)]
struct Fuse {
    /// Comparison, hash and equality calls made so far.
    calls: Cell<usize>,
    /// The call number that panics, once.
    trip_at: Cell<Option<usize>>,
    /// The id whose next `Drop` panics, once.
    drop_of: Cell<Option<u8>>,
}

impl Fuse {
    /// Make the callback `after` calls from now panic.
    fn arm(&self, after: usize) {
        self.trip_at.set(Some(self.calls.get() + after));
    }

    fn disarm(&self) {
        self.trip_at.set(None);
        self.drop_of.set(None);
    }

    fn call(&self) {
        let call = self.calls.get();
        self.calls.set(call + 1);
        if self.trip_at.get() == Some(call) {
            self.trip_at.set(None);
            panic!("injected callback panic");
        }
    }
}

/// A key or value whose comparison, hash, equality or `Drop` panics on
/// demand.
#[derive(Clone, Debug)]
struct Volatile {
    id: u8,
    fuse: Rc<Fuse>,
}

impl Drop for Volatile {
    fn drop(&mut self) {
        if self.fuse.drop_of.get() == Some(self.id) && !std::thread::panicking() {
            self.fuse.drop_of.set(None);
            panic!("injected drop panic");
        }
    }
}

impl PartialEq for Volatile {
    fn eq(&self, other: &Self) -> bool {
        self.fuse.call();
        self.id == other.id
    }
}
impl Eq for Volatile {}
impl PartialOrd for Volatile {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Volatile {
    fn cmp(&self, other: &Self) -> Ordering {
        self.fuse.call();
        self.id.cmp(&other.id)
    }
}
impl Hash for Volatile {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.fuse.call();
        self.id.hash(state);
    }
}

fn volatile(fuse: &Rc<Fuse>, id: u8) -> Volatile {
    Volatile {
        id,
        fuse: Rc::clone(fuse),
    }
}

fn ids(fiber: &[Volatile]) -> Vec<u8> {
    fiber.iter().map(|value| value.id).collect()
}

/// A fixed hasher: the same table layout, and so the same callbacks, in
/// every build of a test map.
type FixedState = BuildHasherDefault<DefaultHasher>;
/// Key id to the value ids of its fiber. No fiber is empty.
type VolatileModel = BTreeMap<u8, Vec<u8>>;

/// Number of keys in a [`Volatile`] test map. Key ids are below the value
/// ids.
const VOLATILE_KEYS: u8 = 24;
const FIRST_VALUE: u8 = 100;
const SECOND_VALUE: u8 = 101;
/// Keys the removal tests target: a singleton and a two-value fiber at each
/// end of the key order.
const VOLATILE_TARGETS: [u8; 4] = [0, 1, VOLATILE_KEYS - 2, VOLATILE_KEYS - 1];

/// The fiber of key `id`: one value for an even id, two for an odd id. The
/// values ascend, so a sequence fiber and a set fiber hold them alike.
fn fiber_of(id: u8) -> Vec<u8> {
    if id.is_multiple_of(2) {
        vec![FIRST_VALUE]
    } else {
        vec![FIRST_VALUE, SECOND_VALUE]
    }
}

fn volatile_model() -> VolatileModel {
    (0..VOLATILE_KEYS).map(|id| (id, fiber_of(id))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Removal {
    /// `remove_value` of the first value of the fiber.
    FirstValue,
    /// `pop_value`, or `remove_value` of the greatest value of a set fiber.
    LastValue,
    /// `remove_key`.
    Key,
}

const REMOVALS: [Removal; 3] = [Removal::FirstValue, Removal::LastValue, Removal::Key];

impl Removal {
    /// The value ids this removal returns from `fiber`, and the fiber left.
    fn split(self, mut fiber: Vec<u8>) -> (Vec<u8>, Vec<u8>) {
        match self {
            Self::FirstValue => (vec![fiber.remove(0)], fiber),
            Self::LastValue => (fiber.pop().into_iter().collect(), fiber),
            Self::Key => (fiber, Vec::new()),
        }
    }

    /// `true` when the removal takes the key out of the map.
    fn detaches(self, fiber_len: usize) -> bool {
        self == Self::Key || fiber_len == 1
    }

    /// Key searches the removal makes: a value removal finds the fiber, then
    /// searches again to detach the key of a singleton fiber.
    fn searches(self, fiber_len: usize) -> usize {
        if self != Self::Key && fiber_len == 1 {
            2
        } else {
            1
        }
    }
}

macro_rules! volatile_multimap_checks {
    ($($module:ident => $map:ty, last: $last:expr;)*) => {$(
        mod $module {
            use super::*;

            type Map = $map;

            fn build(fuse: &Rc<Fuse>) -> Map {
                let mut map = Map::default();
                for id in 0..VOLATILE_KEYS {
                    map.extend(
                        fiber_of(id)
                            .into_iter()
                            .map(|value| (volatile(fuse, id), volatile(fuse, value))),
                    );
                }
                map
            }

            /// The removed value ids; empty when nothing was removed.
            fn apply(map: &mut Map, removal: Removal, key: &Volatile) -> Vec<u8> {
                let fiber = fiber_of(key.id);
                let value = |id: u8| volatile(&key.fuse, id);
                match removal {
                    Removal::FirstValue => map
                        .remove_value(key, &value(fiber[0]))
                        .map(|removed| vec![removed.id]),
                    Removal::LastValue => {
                        let take: fn(&mut Map, &Volatile, &Volatile) -> Option<Volatile> = $last;
                        take(map, key, &value(fiber[fiber.len() - 1]))
                            .map(|removed| vec![removed.id])
                    }
                    Removal::Key => map.remove_key(key).map(|removed| ids(&removed)),
                }
                .unwrap_or_default()
            }

            /// Every observation of `map`, and of its frozen form, agrees
            /// with `model`.
            fn check(map: &Map, model: &VolatileModel, fuse: &Rc<Fuse>, context: &str) {
                let total: usize = model.values().map(Vec::len).sum();
                let pairs: Vec<(u8, Vec<u8>)> = model
                    .iter()
                    .map(|(id, fiber)| (*id, fiber.clone()))
                    .collect();
                assert_eq!(
                    (map.distinct_keys_len(), map.total_values_len(), map.is_empty()),
                    (model.len(), total, model.is_empty()),
                    "{context}"
                );
                let mut seen: Vec<(u8, Vec<u8>)> =
                    map.iter().map(|(key, fiber)| (key.id, ids(fiber))).collect();
                seen.sort_unstable();
                assert_eq!(seen, pairs, "{context}: no empty fiber and no stale key");

                // The compressed rows of the frozen form: one nonempty
                // fiber per key, and a total that is their sum.
                let frozen = map.clone().freeze();
                assert_eq!(
                    (frozen.distinct_keys_len(), frozen.total_values_len(), frozen.is_empty()),
                    (model.len(), total, model.is_empty()),
                    "{context}: frozen"
                );
                let mut rows: Vec<(u8, Vec<u8>)> =
                    frozen.iter().map(|(key, fiber)| (key.id, ids(fiber))).collect();
                rows.sort_unstable();
                assert_eq!(rows, pairs, "{context}: frozen rows");

                for id in 0..VOLATILE_KEYS {
                    let probe = volatile(fuse, id);
                    let expected = model.get(&id).cloned().unwrap_or_default();
                    assert_eq!(ids(map.get_values(&probe)), expected, "{context}: key {id}");
                    assert_eq!(map.contains_key(&probe), !expected.is_empty(), "{context}: key {id}");
                    assert_eq!(
                        ids(frozen.get_values(&probe)),
                        expected,
                        "{context}: frozen key {id}"
                    );
                }
            }

            /// Panic at every comparison, hash and equality call of a
            /// removal, one call per attempt. A removal that unwinds changes
            /// nothing; the attempt that completes removes its values.
            pub(super) fn callback_panics_leave_the_map_unchanged() {
                let fuse = Rc::new(Fuse::default());
                let full = volatile_model();
                for target in VOLATILE_TARGETS {
                    let probe = volatile(&fuse, target);
                    let intact = build(&fuse);
                    let before = fuse.calls.get();
                    assert!(intact.contains_key(&probe));
                    let lookup = fuse.calls.get() - before;
                    assert!(lookup > 0, "a lookup calls the key");

                    for removal in REMOVALS {
                        let context = format!("{removal:?} at key {target}");
                        let (taken, left) = removal.split(fiber_of(target));
                        let mut after = full.clone();
                        if left.is_empty() {
                            after.remove(&target);
                        } else {
                            after.insert(target, left);
                        }

                        let mut unwound = 0;
                        loop {
                            let mut map = build(&fuse);
                            fuse.arm(unwound);
                            let outcome =
                                catch_unwind(AssertUnwindSafe(|| apply(&mut map, removal, &probe)));
                            fuse.disarm();
                            match outcome {
                                Err(_) => {
                                    let at = format!("{context}, panic at call {unwound}");
                                    check(&map, &full, &fuse, &at);
                                    unwound += 1;
                                }
                                Ok(removed) => {
                                    assert_eq!(removed, taken, "{context}");
                                    check(&map, &after, &fuse, &context);
                                    break;
                                }
                            }
                        }
                        // The sweep reached the search that detaches the
                        // key of a singleton fiber.
                        let searches = removal.searches(fiber_of(target).len());
                        assert!(
                            unwound >= searches * lookup,
                            "{context}: {unwound} panics, {lookup} calls per lookup"
                        );
                    }
                }
            }

            /// A detached key whose `Drop` panics is gone, and the total
            /// matches.
            pub(super) fn a_panicking_key_drop_leaves_the_map_valid() {
                let fuse = Rc::new(Fuse::default());
                let full = volatile_model();
                for target in VOLATILE_TARGETS {
                    let probe = volatile(&fuse, target);
                    let mut without = full.clone();
                    without.remove(&target);
                    for removal in REMOVALS {
                        if !removal.detaches(fiber_of(target).len()) {
                            continue;
                        }
                        let context = format!("{removal:?} at key {target}, panicking key drop");
                        let mut map = build(&fuse);
                        fuse.drop_of.set(Some(target));
                        let outcome =
                            catch_unwind(AssertUnwindSafe(|| apply(&mut map, removal, &probe)));
                        assert_eq!(fuse.drop_of.get(), None, "{context}: the key was dropped");
                        assert!(outcome.is_err(), "{context}");
                        check(&map, &without, &fuse, &context);
                    }
                }
            }

            /// `clear` leaves an empty map that still works when a key or a
            /// value `Drop` panics.
            pub(super) fn a_panicking_drop_in_clear_leaves_an_empty_map() {
                let fuse = Rc::new(Fuse::default());
                for doomed in [0, VOLATILE_KEYS - 1, FIRST_VALUE, SECOND_VALUE] {
                    let context = format!("clear, panicking drop of id {doomed}");
                    let mut map = build(&fuse);
                    fuse.drop_of.set(Some(doomed));
                    let outcome = catch_unwind(AssertUnwindSafe(|| map.clear()));
                    assert_eq!(fuse.drop_of.get(), None, "{context}: the item was dropped");
                    assert!(outcome.is_err(), "{context}");
                    check(&map, &VolatileModel::new(), &fuse, &context);

                    map.extend([(volatile(&fuse, 3), volatile(&fuse, FIRST_VALUE))]);
                    let one = VolatileModel::from([(3, vec![FIRST_VALUE])]);
                    check(&map, &one, &fuse, &context);
                }
            }
        }
    )*};
}

volatile_multimap_checks! {
    volatile_ordered_sequence => MutableOrderedMultimap<Volatile, Volatile>,
        last: |map, key, _| map.pop_value(key);
    volatile_hash_sequence => MutableHashMultimap<Volatile, Volatile, FixedState>,
        last: |map, key, _| map.pop_value(key);
    volatile_ordered_set => MutableOrderedSetMultimap<Volatile, Volatile>,
        last: |map, key, greatest| map.remove_value(key, greatest);
    volatile_hash_set => MutableHashSetMultimap<Volatile, Volatile, FixedState>,
        last: |map, key, greatest| map.remove_value(key, greatest);
}

#[test]
fn ordered_multimap_removal_survives_a_panicking_callback() {
    volatile_ordered_sequence::callback_panics_leave_the_map_unchanged();
    volatile_ordered_set::callback_panics_leave_the_map_unchanged();
}

#[test]
fn hash_multimap_removal_survives_a_panicking_callback() {
    volatile_hash_sequence::callback_panics_leave_the_map_unchanged();
    volatile_hash_set::callback_panics_leave_the_map_unchanged();
}

#[test]
fn ordered_multimap_removal_survives_a_panicking_key_drop() {
    volatile_ordered_sequence::a_panicking_key_drop_leaves_the_map_valid();
    volatile_ordered_set::a_panicking_key_drop_leaves_the_map_valid();
}

#[test]
fn hash_multimap_removal_survives_a_panicking_key_drop() {
    volatile_hash_sequence::a_panicking_key_drop_leaves_the_map_valid();
    volatile_hash_set::a_panicking_key_drop_leaves_the_map_valid();
}

#[test]
fn multimap_clear_survives_a_panicking_drop() {
    volatile_ordered_sequence::a_panicking_drop_in_clear_leaves_an_empty_map();
    volatile_hash_sequence::a_panicking_drop_in_clear_leaves_an_empty_map();
    volatile_ordered_set::a_panicking_drop_in_clear_leaves_an_empty_map();
    volatile_hash_set::a_panicking_drop_in_clear_leaves_an_empty_map();
}

#[derive(Debug)]
struct MoveOnlyRep {
    key: u8,
    tag: u16,
}

impl PartialEq for MoveOnlyRep {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for MoveOnlyRep {}
impl PartialOrd for MoveOnlyRep {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for MoveOnlyRep {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}
impl Hash for MoveOnlyRep {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

fn move_only_cycle_entries() -> impl Iterator<Item = (MoveOnlyRep, MoveOnlyRep)> {
    const RAW: &[(u8, u16, u8, u16)] = &[
        (0, 100, 3, 1),
        (1, 101, 2, 2),
        (2, 102, 5, 3),
        (3, 103, 1, 4),
        (4, 104, 7, 5),
        (5, 105, 4, 6),
        (6, 106, 8, 7),
        (0, 200, 1, 8),
        (1, 201, 2, 9),
        (2, 202, 5, 10),
        (0, 300, 3, 11),
        (3, 203, 9, 12),
        (5, 205, 4, 13),
        (5, 305, 2, 14),
        (6, 206, 8, 15),
        (6, 306, 8, 16),
    ];
    RAW.iter().map(|&(k, kt, v, vt)| {
        (
            MoveOnlyRep { key: k, tag: kt },
            MoveOnlyRep { key: v, tag: vt },
        )
    })
}

fn collect_rep_fiber(slice: &[MoveOnlyRep]) -> Vec<(u8, u16)> {
    slice.iter().map(|v| (v.key, v.tag)).collect()
}

#[test]
fn hash_multimap_bulk_builder_preserves_move_only_reps_cycles_and_fiber_boundaries() {
    let probe = |k: u8| MoveOnlyRep { key: k, tag: 999 };

    let seq =
        FrozenHashMultimap::from_iter_with_hasher(move_only_cycle_entries(), FixedState::default());
    assert_eq!((seq.distinct_keys_len(), seq.total_values_len()), (7, 16));
    for (k, _) in &seq {
        assert_eq!(k.tag, 100 + u16::from(k.key));
    }
    let expected_seq: &[(u8, &[(u8, u16)])] = &[
        (0, &[(3, 1), (1, 8), (3, 11)]),
        (1, &[(2, 2), (2, 9)]),
        (2, &[(5, 3), (5, 10)]),
        (3, &[(1, 4), (9, 12)]),
        (4, &[(7, 5)]),
        (5, &[(4, 6), (4, 13), (2, 14)]),
        (6, &[(8, 7), (8, 15), (8, 16)]),
    ];
    for &(k, want) in expected_seq {
        assert_eq!(collect_rep_fiber(seq.get_values(&probe(k))), want);
    }

    let deduped = FrozenHashSetMultimap::from_iter_with_hasher(
        move_only_cycle_entries(),
        FixedState::default(),
    );
    assert_eq!(
        (deduped.distinct_keys_len(), deduped.total_values_len()),
        (7, 10)
    );
    for (k, _) in &deduped {
        assert_eq!(k.tag, 100 + u16::from(k.key));
    }
    let expected_deduped: &[(u8, &[(u8, u16)])] = &[
        (0, &[(1, 8), (3, 1)]),
        (1, &[(2, 2)]),
        (2, &[(5, 3)]),
        (3, &[(1, 4), (9, 12)]),
        (4, &[(7, 5)]),
        (5, &[(2, 14), (4, 6)]),
        (6, &[(8, 7)]),
    ];
    for &(k, want) in expected_deduped {
        assert_eq!(collect_rep_fiber(deduped.get_values(&probe(k))), want);
    }

    let mut thawed = seq.thaw();
    for &(k, want) in &[
        (4, &[(7, 5)][..]),
        (1, &[(2, 2), (2, 9)]),
        (0, &[(3, 1), (1, 8), (3, 11)]),
    ] {
        assert_eq!(
            collect_rep_fiber(&thawed.remove_key(&probe(k)).unwrap()),
            want
        );
    }
    assert_eq!(thawed.distinct_keys_len(), 4);

    let left = FrozenHashSetMultimap::from_iter_with_hasher(
        [(1_u32, 10_u32), (2, 20), (3, 30), (4, 10), (4, 20)],
        FixedState::default(),
    );
    let right = FrozenHashSetMultimap::from_iter_with_hasher(
        [(10_u32, 100_u32), (20, 200), (20, 201), (30, 300)],
        FixedState::default(),
    );
    let mut joined_mut = left.compose(&right).thaw();
    assert_eq!(joined_mut.get_values(&1), &[100]);
    assert_eq!(joined_mut.get_values(&2), &[200, 201]);
    assert_eq!(joined_mut.get_values(&3), &[300]);
    assert_eq!(joined_mut.get_values(&4), &[100, 200, 201]);
    assert_eq!(joined_mut.remove_key(&1), Some(vec![100]));
    assert_eq!(joined_mut.remove_key(&2), Some(vec![200, 201]));
    assert_eq!(joined_mut.distinct_keys_len(), 2);
}

#[test]
fn ordered_multimap_streaming_thaw_and_small_fiber_parity() {
    use core::hash::{Hash, Hasher};

    fn hash_of<T: Hash>(value: &T) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut h);
        h.finish()
    }

    // Empty thaw and fold.
    let empty: FrozenOrderedMultimap<u32, u32> = FrozenOrderedMultimap::default();
    assert_eq!(empty.iter().fold(0_usize, |acc, (_, f)| acc + f.len()), 0);
    assert!(empty.thaw().is_empty());

    // Streaming thaw across lengths 1, 2, 3, and 4 + remove_key on inline and heap fibers.
    let frozen: FrozenOrderedMultimap<u32, u32> = [
        (1, 10),
        (2, 20),
        (2, 21),
        (3, 30),
        (3, 31),
        (3, 32),
        (4, 40),
        (4, 41),
        (4, 42),
        (4, 43),
    ]
    .into_iter()
    .collect();
    let folded: usize = frozen.iter().fold(0, |acc, (_, fiber)| acc + fiber.len());
    assert_eq!(folded, 10);

    let mut thawed = frozen.clone().thaw();
    assert_eq!(thawed.remove_key(&1), Some(vec![10]));
    assert_eq!(thawed.remove_key(&2), Some(vec![20, 21]));
    assert_eq!(thawed.remove_key(&3), Some(vec![30, 31, 32]));
    assert_eq!(thawed.total_values_len(), 4);

    // PartialEq and Hash parity between Many shrunk to len 1/2 and inline One/Two.
    let mut shrunk = MutableOrderedMultimap::new();
    shrunk.insert(7_u32, 1_u32);
    shrunk.insert(7, 2);
    shrunk.insert(7, 3);
    assert_eq!(shrunk.remove_value(&7, &2), Some(2));
    assert_eq!(shrunk.remove_value(&7, &3), Some(3));
    let mut inline = MutableOrderedMultimap::new();
    inline.insert(7_u32, 1_u32);
    assert_eq!(shrunk, inline);
    assert_eq!(hash_of(&shrunk), hash_of(&inline));
    assert_eq!(shrunk.freeze(), inline.freeze());

    // Set multimap normalize + insert_sorted across 1, 2, and 3+ values.
    let mut set_mm: MutableOrderedSetMultimap<u32, u32> = [
        (1, 5),
        (1, 5),
        (2, 9),
        (2, 3),
        (3, 7),
        (3, 2),
        (3, 7),
        (3, 5),
    ]
    .into_iter()
    .collect();
    assert_eq!(set_mm.get_values(&1), &[5]);
    assert_eq!(set_mm.get_values(&2), &[3, 9]);
    assert_eq!(set_mm.get_values(&3), &[2, 5, 7]);
    assert!(!set_mm.insert(1, 5));
    assert!(set_mm.insert(1, 2));
    assert_eq!(set_mm.get_values(&1), &[2, 5]);
    assert!(set_mm.insert(1, 4));
    assert_eq!(set_mm.get_values(&1), &[2, 4, 5]);
    let refrozen = set_mm.freeze();
    assert_eq!(refrozen.get_values(&1), &[2, 4, 5]);
    assert_eq!(refrozen.thaw().remove_key(&2), Some(vec![3, 9]));
}
