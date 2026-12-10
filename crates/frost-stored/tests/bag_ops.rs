//! Bag algebra: the five multiplicity operations against an exact
//! wide-integer oracle, overflow refusal, recovery of rejected input, and
//! removal under panicking key callbacks.

#![cfg(feature = "std")]
#![forbid(unsafe_code)]
// The package under test, under the name its users import.
extern crate frost_stored as frost;

use core::cell::Cell;
use core::cmp::Ordering;
use core::fmt::Debug;
use core::hash::{BuildHasherDefault, Hash, Hasher};
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use frost::family::{
    BagCountOverflow, FrozenHashBag, FrozenOrderedBag, MutableHashBag, MutableOrderedBag,
};
use proptest::prelude::*;

type Counts = Vec<(i8, u64)>;
type Model = BTreeMap<i8, u64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Sum,
    MaxUnion,
    Intersection,
    Difference,
    AbsoluteDifference,
}

const OPERATIONS: [Operation; 5] = [
    Operation::Sum,
    Operation::MaxUnion,
    Operation::Intersection,
    Operation::Difference,
    Operation::AbsoluteDifference,
];

/// Operations whose result does not depend on operand order.
const COMMUTATIVE: [Operation; 4] = [
    Operation::Sum,
    Operation::MaxUnion,
    Operation::Intersection,
    Operation::AbsoluteDifference,
];

// ---------------------------------------------------------------------------
// Oracle: exact arithmetic in `u128`, narrowed once at the end.
// ---------------------------------------------------------------------------

/// `None` when the total (and so possibly a multiplicity) exceeds
/// `u64::MAX`; otherwise the nonzero multiplicities.
fn narrow(wide: BTreeMap<i8, u128>) -> Option<Model> {
    let total: u128 = wide.values().sum();
    if total > u128::from(u64::MAX) {
        return None;
    }
    Some(
        wide.into_iter()
            .filter(|(_, count)| *count != 0)
            .map(|(key, count)| (key, u64::try_from(count).expect("at most the total")))
            .collect(),
    )
}

fn model_of(input: &[(i8, u64)]) -> Option<Model> {
    let mut wide: BTreeMap<i8, u128> = BTreeMap::new();
    for &(key, count) in input {
        *wide.entry(key).or_default() += u128::from(count);
    }
    narrow(wide)
}

fn model_op(left: &Model, right: &Model, operation: Operation) -> Option<Model> {
    let mut wide = BTreeMap::new();
    for key in left.keys().chain(right.keys()) {
        let a = u128::from(left.get(key).copied().unwrap_or(0));
        let b = u128::from(right.get(key).copied().unwrap_or(0));
        let count = match operation {
            Operation::Sum => a + b,
            Operation::MaxUnion => a.max(b),
            Operation::Intersection => a.min(b),
            Operation::Difference => a.saturating_sub(b),
            Operation::AbsoluteDifference => a.abs_diff(b),
        };
        wide.insert(*key, count);
    }
    narrow(wide)
}

fn wide_total(model: &Model) -> u128 {
    model.values().map(|count| u128::from(*count)).sum()
}

// ---------------------------------------------------------------------------
// The four bag types behind one test-side adapter.
// ---------------------------------------------------------------------------

trait Bag: Sized + Clone + PartialEq + Debug {
    const NAME: &'static str;
    fn build(input: Counts) -> Result<Self, (Counts, BagCountOverflow)>;
    /// Multiplicities by key. Panics on a zero or a repeated key.
    fn counts(&self) -> Model;
    fn total(&self) -> u64;
    fn distinct(&self) -> usize;
    fn count(&self, key: i8) -> u64;
    fn contains(&self, key: i8) -> bool;
    fn apply(&self, other: &Self, operation: Operation) -> Result<Self, BagCountOverflow>;
}

macro_rules! impl_bag {
    ($($bag:ident),*) => {$(
        impl Bag for $bag<i8> {
            const NAME: &'static str = stringify!($bag);
            fn build(input: Counts) -> Result<Self, (Counts, BagCountOverflow)> {
                <$bag<i8>>::try_from_counts(input)
                    .map_err(|rejected| (rejected.input, rejected.error))
            }
            fn counts(&self) -> Model {
                let mut model = Model::new();
                for (key, count) in self.iter() {
                    assert_ne!(count, 0, "{}: zero multiplicity stored", Self::NAME);
                    assert!(
                        model.insert(*key, count).is_none(),
                        "{}: key yielded twice",
                        Self::NAME
                    );
                }
                assert_eq!(self.iter().len(), model.len());
                model
            }
            fn total(&self) -> u64 {
                self.total_count()
            }
            fn distinct(&self) -> usize {
                self.distinct_len()
            }
            fn count(&self, key: i8) -> u64 {
                assert_eq!(
                    self.get(&key),
                    self.contains(&key).then(|| (&key, $bag::count(self, &key)))
                );
                $bag::count(self, &key)
            }
            fn contains(&self, key: i8) -> bool {
                $bag::contains(self, &key)
            }
            fn apply(&self, other: &Self, operation: Operation) -> Result<Self, BagCountOverflow> {
                match operation {
                    Operation::Sum => self.sum(other),
                    Operation::MaxUnion => self.max_union(other),
                    Operation::Intersection => self.intersection(other),
                    Operation::Difference => self.difference(other),
                    Operation::AbsoluteDifference => self.absolute_difference(other),
                }
            }
        }
    )*};
}

impl_bag!(
    FrozenOrderedBag,
    MutableOrderedBag,
    FrozenHashBag,
    MutableHashBag
);

/// Call `$check::<Bag>($args)` for each of the four bag types.
macro_rules! for_each_bag {
    ($check:ident($($arg:expr),*)) => {
        $check::<FrozenOrderedBag<i8>>($($arg),*);
        $check::<MutableOrderedBag<i8>>($($arg),*);
        $check::<FrozenHashBag<i8>>($($arg),*);
        $check::<MutableHashBag<i8>>($($arg),*);
    };
}

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

/// Every observation of `bag` agrees with `model`.
fn check_state<B: Bag>(bag: &B, model: &Model, context: &str) {
    assert_eq!(bag.counts(), *model, "{} counts: {context}", B::NAME);
    assert_eq!(
        u128::from(bag.total()),
        wide_total(model),
        "{} total: {context}",
        B::NAME
    );
    assert_eq!(
        bag.distinct(),
        model.len(),
        "{} distinct: {context}",
        B::NAME
    );
    for key in -9..=9 {
        let expected = model.get(&key).copied().unwrap_or(0);
        assert_eq!(
            bag.count(key),
            expected,
            "{} count({key}): {context}",
            B::NAME
        );
        assert_eq!(
            bag.contains(key),
            expected != 0,
            "{} contains({key}): {context}",
            B::NAME
        );
    }
}

/// Construction agrees with the oracle; a refusal returns the input intact.
fn check_build<B: Bag>(input: &[(i8, u64)]) -> Option<B> {
    let context = format!("input={input:?}");
    match (B::build(input.to_vec()), model_of(input)) {
        (Ok(bag), Some(model)) => {
            check_state(&bag, &model, &context);
            Some(bag)
        }
        (Err((returned, BagCountOverflow)), None) => {
            assert_eq!(returned, input, "{}: {context}", B::NAME);
            None
        }
        (built, model) => panic!("{}: built {built:?}, oracle {model:?}: {context}", B::NAME),
    }
}

fn counts_of<B: Bag>(result: Result<B, BagCountOverflow>) -> Option<Model> {
    result.ok().map(|bag| bag.counts())
}

/// The five operations agree with the oracle and obey the bag laws.
fn check_pair<B: Bag>(left_input: &[(i8, u64)], right_input: &[(i8, u64)]) {
    let (Some(left), Some(right)) = (check_build::<B>(left_input), check_build::<B>(right_input))
    else {
        return;
    };
    let (left_model, right_model) = (left.counts(), right.counts());

    for operation in OPERATIONS {
        let context = format!("{operation:?} left={left_model:?} right={right_model:?}");
        let expected = model_op(&left_model, &right_model, operation);
        let actual = left.apply(&right, operation);
        // A borrowed operation never changes an operand, on success or refusal.
        check_state(&left, &left_model, &context);
        check_state(&right, &right_model, &context);
        match (actual, expected) {
            (Ok(bag), Some(model)) => check_state(&bag, &model, &context),
            (Err(BagCountOverflow), None) => {}
            (actual, expected) => {
                panic!(
                    "{}: got {actual:?}, oracle {expected:?}: {context}",
                    B::NAME
                )
            }
        }
    }

    for operation in COMMUTATIVE {
        assert_eq!(
            counts_of(left.apply(&right, operation)),
            counts_of(right.apply(&left, operation)),
            "{} {operation:?} commutes",
            B::NAME
        );
    }

    // Intersection and difference never fail, and partition the left operand.
    let intersection = left
        .apply(&right, Operation::Intersection)
        .expect("no count grows");
    let difference = left
        .apply(&right, Operation::Difference)
        .expect("no count grows");
    let rejoined = difference
        .apply(&intersection, Operation::Sum)
        .expect("the parts total the left operand");
    assert_eq!(rejoined.counts(), left_model, "{} partition", B::NAME);
    for (key, count) in intersection.counts() {
        assert!(count <= left.count(key) && count <= right.count(key));
    }

    // |A max B| + |A min B| = |A| + |B|, in exact arithmetic.
    if let Ok(max_union) = left.apply(&right, Operation::MaxUnion) {
        assert_eq!(
            u128::from(max_union.total()) + u128::from(intersection.total()),
            u128::from(left.total()) + u128::from(right.total()),
            "{} inclusion-exclusion",
            B::NAME
        );
    }

    // |A - B| is the sum of the two one-sided differences.
    let reverse = right
        .apply(&left, Operation::Difference)
        .expect("no count grows");
    assert_eq!(
        counts_of(left.apply(&right, Operation::AbsoluteDifference)),
        counts_of(difference.apply(&reverse, Operation::Sum)),
        "{} absolute difference",
        B::NAME
    );

    // Idempotent and self-cancelling operations.
    assert_eq!(left.apply(&left, Operation::MaxUnion).as_ref(), Ok(&left));
    assert_eq!(
        left.apply(&left, Operation::Intersection).as_ref(),
        Ok(&left)
    );
    for operation in [Operation::Difference, Operation::AbsoluteDifference] {
        let empty = left.apply(&left, operation).expect("no count grows");
        assert_eq!((empty.distinct(), empty.total()), (0, 0));
    }
}

// ---------------------------------------------------------------------------
// Differential runs
// ---------------------------------------------------------------------------

#[test]
fn the_five_operations_match_the_oracle_on_every_pair_of_a_small_universe() {
    let levels = [0, 1, 2, u64::MAX - 1, u64::MAX];
    let mut inputs = Vec::new();
    for first in levels {
        for second in levels {
            inputs.push(vec![(0_i8, first), (1_i8, second)]);
        }
    }
    for left in &inputs {
        for right in &inputs {
            for_each_bag!(check_pair(left, right));
        }
    }
}

fn count_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![
        4 => 0_u64..5,
        1 => Just(u64::MAX / 2),
        1 => Just(u64::MAX / 2 + 1),
        2 => (u64::MAX - 4)..=u64::MAX,
        1 => any::<u64>(),
    ]
}

fn counts_strategy() -> impl Strategy<Value = Counts> {
    proptest::collection::vec((-4_i8..4, count_strategy()), 0..10)
}

proptest! {
    #[test]
    fn the_five_operations_match_the_oracle(
        left in counts_strategy(),
        right in counts_strategy(),
    ) {
        for_each_bag!(check_pair(&left, &right));
    }

    #[test]
    fn small_counts_never_overflow_and_match_the_oracle(
        left in proptest::collection::vec((-6_i8..6, 0_u64..4), 0..24),
        right in proptest::collection::vec((-6_i8..6, 0_u64..4), 0..24),
    ) {
        for_each_bag!(check_pair(&left, &right));
    }
}

// ---------------------------------------------------------------------------
// Named overflow scenarios
// ---------------------------------------------------------------------------

fn check_overflow_scenarios<B: Bag>() {
    let name = B::NAME;
    let build = |input: &[(i8, u64)]| B::build(input.to_vec()).expect("fits");

    // Construction: the aggregate overflows though each key fits.
    let aggregate = vec![(1, u64::MAX), (0, 0), (2, 1)];
    assert_eq!(
        B::build(aggregate.clone()).err(),
        Some((aggregate, BagCountOverflow)),
        "{name}"
    );
    // Construction: one key overflows across two entries.
    let per_key = vec![(1, u64::MAX), (3, 0), (1, 1)];
    assert_eq!(
        B::build(per_key.clone()).err(),
        Some((per_key, BagCountOverflow)),
        "{name}"
    );
    // Construction at the limit is accepted, and zero counts are omitted.
    let limit = build(&[(1, u64::MAX - 1), (0, 0), (2, 1)]);
    assert_eq!((limit.total(), limit.distinct()), (u64::MAX, 2), "{name}");
    assert!(!limit.contains(0), "{name}");

    let full = build(&[(1, u64::MAX)]);
    let one_same = build(&[(1, 1)]);
    let one_other = build(&[(2, 1)]);

    // `sum`: per-key and aggregate.
    assert_eq!(full.apply(&one_same, Operation::Sum), Err(BagCountOverflow));
    assert_eq!(
        full.apply(&one_other, Operation::Sum),
        Err(BagCountOverflow)
    );
    // `max_union` and `absolute_difference`: every key fits, the total does not.
    assert_eq!(
        full.apply(&one_other, Operation::MaxUnion),
        Err(BagCountOverflow)
    );
    assert_eq!(
        one_other.apply(&full, Operation::MaxUnion),
        Err(BagCountOverflow)
    );
    assert_eq!(
        full.apply(&one_other, Operation::AbsoluteDifference),
        Err(BagCountOverflow)
    );
    // The operands of a refused operation are unchanged.
    assert_eq!(full, build(&[(1, u64::MAX)]), "{name}");
    assert_eq!(one_other, build(&[(2, 1)]), "{name}");

    // The same operands under operations that cannot grow a count.
    assert_eq!(
        full.apply(&one_same, Operation::MaxUnion).as_ref(),
        Ok(&full)
    );
    assert_eq!(
        full.apply(&one_same, Operation::Intersection).as_ref(),
        Ok(&one_same)
    );
    assert_eq!(
        full.apply(&one_same, Operation::AbsoluteDifference),
        Ok(build(&[(1, u64::MAX - 1)]))
    );
    assert_eq!(
        full.apply(&one_other, Operation::Difference).as_ref(),
        Ok(&full)
    );

    // A total of exactly `u64::MAX` is accepted.
    let almost = build(&[(1, u64::MAX - 1)]);
    let at_limit = almost
        .apply(&one_other, Operation::MaxUnion)
        .expect("the total is u64::MAX");
    assert_eq!(
        (at_limit.total(), at_limit.distinct()),
        (u64::MAX, 2),
        "{name}"
    );
    assert_eq!(
        almost.apply(&one_same, Operation::Sum),
        Ok(build(&[(1, u64::MAX)]))
    );
}

#[test]
fn overflow_is_refused_per_key_and_in_aggregate() {
    use core::hash::{BuildHasher, Hasher};

    #[derive(Clone, Copy)]
    struct SeededState(u64);
    struct SeededHasher(u64);
    impl Hasher for SeededHasher {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 = self.0.wrapping_mul(131).wrapping_add(u64::from(b));
            }
        }
    }
    impl BuildHasher for SeededState {
        type Hasher = SeededHasher;
        fn build_hasher(&self) -> Self::Hasher {
            SeededHasher(self.0)
        }
    }

    for_each_bag!(check_overflow_scenarios());

    let mut_ord = MutableOrderedBag::try_from_counts(vec![(1_i8, 2_u64), (3, 1)]).unwrap();
    assert_eq!(format!("{mut_ord:?}"), "{1: 2, 3: 1}");
    assert_eq!((&mut_ord).into_iter().count(), 2);
    let frozen_ord = frost::FreezeWith::freeze_with(mut_ord.clone(), frost::Compact);
    assert_eq!(frozen_ord.count(&1), 2);

    let seed = SeededState(0x5EED_CAFE);
    let mut_hash =
        MutableHashBag::try_from_counts_with_hasher(vec![(1_i8, 2_u64), (3, 1)], seed).unwrap();
    assert!(format!("{mut_hash:?}").contains("1: 2"));
    assert_eq!((&mut_hash).into_iter().count(), 2);
    assert_eq!(mut_hash.hasher().hash_one(42_u64), seed.hash_one(42_u64));
    let frozen_hash = frost::FreezeWith::freeze_with(mut_hash.clone(), frost::Compact);
    assert_eq!(frozen_hash.hasher().hash_one(42_u64), seed.hash_one(42_u64));
    assert_eq!(frozen_hash.count(&3), 1);
}

#[test]
fn the_overflow_error_is_a_plain_error_value() {
    let error = BagCountOverflow;
    assert_eq!(error.to_string(), "bag count exceeds u64::MAX");
    let as_error: &dyn std::error::Error = &error;
    assert!(as_error.source().is_none());
    assert_eq!(format!("{error:?}"), "BagCountOverflow");
}

// ---------------------------------------------------------------------------
// Rejected input: not `Clone`, and no key is dropped
// ---------------------------------------------------------------------------

/// A key that is not `Clone` and counts its drops.
#[derive(Debug)]
struct Tracked {
    id: u8,
    drops: Rc<Cell<usize>>,
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

impl PartialEq for Tracked {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Tracked {}
impl PartialOrd for Tracked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Tracked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id.cmp(&other.id)
    }
}
impl Hash for Tracked {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

macro_rules! rejected_construction_returns_every_key {
    ($($check:ident => $bag:ident),* $(,)?) => {$(
        fn $check() {
            let drops = Rc::new(Cell::new(0));
            let key = |id| Tracked { id, drops: Rc::clone(&drops) };
            let ids = |input: &[(Tracked, u64)]| -> Vec<(u8, u64)> {
                input.iter().map(|(key, count)| (key.id, *count)).collect()
            };
            // Unsorted, with a repeated key and two zero counts.
            let input = vec![
                (key(7), u64::MAX),
                (key(3), 0),
                (key(7), 0),
                (key(1), 1),
            ];

            let rejected = <$bag<Tracked>>::try_from_counts(input)
                .expect_err("the total exceeds u64::MAX");
            assert_eq!(rejected.error, BagCountOverflow);
            assert_eq!(drops.get(), 0, "a refusal drops no key");
            assert_eq!(
                ids(&rejected.input),
                [(7, u64::MAX), (3, 0), (7, 0), (1, 1)],
                "original order, zero counts included"
            );

            // The caller repairs the returned input and builds from it.
            let mut input = rejected.input;
            input[0].1 -= 1;
            let bag = <$bag<Tracked>>::try_from_counts(input).expect("the total fits");
            assert_eq!(drops.get(), 2, "the repeated key and the zero-count key");
            assert_eq!((bag.total_count(), bag.distinct_len()), (u64::MAX, 2));
            assert_eq!(bag.count(&key(7)), u64::MAX - 1);
            assert_eq!(bag.count(&key(3)), 0);
            let probes = 2;
            drop(bag);
            assert_eq!(drops.get(), 2 + probes + 2);
        }
    )*};
}

rejected_construction_returns_every_key! {
    check_rejected_frozen_ordered_input => FrozenOrderedBag,
    check_rejected_mutable_ordered_input => MutableOrderedBag,
    check_rejected_frozen_hash_input => FrozenHashBag,
    check_rejected_mutable_hash_input => MutableHashBag,
}

#[test]
fn frozen_ordered_bag_returns_rejected_input_intact() {
    check_rejected_frozen_ordered_input();
}

#[test]
fn mutable_ordered_bag_returns_rejected_input_intact() {
    check_rejected_mutable_ordered_input();
}

#[test]
fn frozen_hash_bag_returns_rejected_input_intact() {
    check_rejected_frozen_hash_input();
}

#[test]
fn mutable_hash_bag_returns_rejected_input_intact() {
    check_rejected_mutable_hash_input();
}

macro_rules! rejected_add_returns_the_key {
    ($($check:ident => $bag:ident),* $(,)?) => {$(
        fn $check() {
            let drops = Rc::new(Cell::new(0));
            let key = |id| Tracked { id, drops: Rc::clone(&drops) };
            let mut bag = <$bag<Tracked>>::default();
            assert_eq!(bag.try_add(key(1), u64::MAX).ok(), Some(u64::MAX));

            // Aggregate: a new key would push the total past the limit.
            let rejected = bag.try_add(key(2), 1).expect_err("the total overflows");
            assert_eq!((rejected.input.id, rejected.error), (2, BagCountOverflow));
            // Per key: one more of the stored key.
            let again = bag.try_insert(key(1)).expect_err("the multiplicity overflows");
            assert_eq!(again.input.id, 1);
            assert_eq!(drops.get(), 0, "a refusal drops no key");
            assert_eq!((bag.total_count(), bag.distinct_len()), (u64::MAX, 1));
            drop((rejected, again));
            assert_eq!(drops.get(), 2);

            // Adding zero of an absent key stores nothing.
            assert_eq!(bag.try_add(key(9), 0).ok(), Some(0));
            assert_eq!(bag.distinct_len(), 1);
            assert_eq!(drops.get(), 3);
        }
    )*};
}

rejected_add_returns_the_key! {
    check_rejected_ordered_add => MutableOrderedBag,
    check_rejected_hash_add => MutableHashBag,
}

#[test]
fn mutable_ordered_bag_returns_a_rejected_key() {
    check_rejected_ordered_add();
}

#[test]
fn mutable_hash_bag_returns_a_rejected_key() {
    check_rejected_hash_add();
}

// ---------------------------------------------------------------------------
// Key representatives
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

macro_rules! representatives_are_kept {
    ($($check:ident => $bag:ident),* $(,)?) => {$(
        fn $check() {
            let held = |bag: &$bag<Tagged>, key: u8| {
                bag.get(&tagged(key, '?')).map(|(stored, count)| (stored.tag, count))
            };
            let build = |input: Vec<(Tagged, u64)>| {
                <$bag<Tagged>>::try_from_counts(input).expect("fits")
            };

            // Construction sums onto the first representative, even when the
            // first entry of a key has a zero count.
            let built = build(vec![
                (tagged(1, 'a'), 1),
                (tagged(2, 'c'), 0),
                (tagged(1, 'b'), 2),
                (tagged(2, 'd'), 4),
                (tagged(3, 'e'), 0),
            ]);
            assert_eq!(held(&built, 1), Some(('a', 3)));
            assert_eq!(held(&built, 2), Some(('c', 4)));
            assert_eq!(held(&built, 3), None);

            // An operation keeps the left representative of a shared key.
            let left = build(vec![(tagged(1, 'L'), 2), (tagged(2, 'L'), 1)]);
            let right = build(vec![(tagged(1, 'R'), 1), (tagged(3, 'R'), 5)]);
            let sum = left.sum(&right).expect("fits");
            assert_eq!(
                [held(&sum, 1), held(&sum, 2), held(&sum, 3)],
                [Some(('L', 3)), Some(('L', 1)), Some(('R', 5))]
            );
            let max_union = left.max_union(&right).expect("fits");
            assert_eq!(
                [held(&max_union, 1), held(&max_union, 2), held(&max_union, 3)],
                [Some(('L', 2)), Some(('L', 1)), Some(('R', 5))]
            );
            let intersection = left.intersection(&right).expect("fits");
            assert_eq!(
                [held(&intersection, 1), held(&intersection, 2), held(&intersection, 3)],
                [Some(('L', 1)), None, None]
            );
            // Smaller right operand still preserves the left representative.
            let small_right = build(vec![(tagged(2, 'r'), 3)]);
            let asym_inter = left.intersection(&small_right).expect("fits");
            assert_eq!(
                [held(&asym_inter, 1), held(&asym_inter, 2)],
                [None, Some(('L', 1))]
            );
            let difference = left.difference(&right).expect("fits");
            assert_eq!(
                [held(&difference, 1), held(&difference, 2), held(&difference, 3)],
                [Some(('L', 1)), Some(('L', 1)), None]
            );
            let absolute = left.absolute_difference(&right).expect("fits");
            assert_eq!(
                [held(&absolute, 1), held(&absolute, 2), held(&absolute, 3)],
                [Some(('L', 1)), Some(('L', 1)), Some(('R', 5))]
            );
        }
    )*};
}

representatives_are_kept! {
    check_frozen_ordered_representatives => FrozenOrderedBag,
    check_mutable_ordered_representatives => MutableOrderedBag,
    check_frozen_hash_representatives => FrozenHashBag,
    check_mutable_hash_representatives => MutableHashBag,
}

#[test]
fn frozen_ordered_bag_keeps_first_and_left_representatives() {
    check_frozen_ordered_representatives();
}

#[test]
fn mutable_ordered_bag_keeps_first_and_left_representatives() {
    check_mutable_ordered_representatives();
}

#[test]
fn frozen_hash_bag_keeps_first_and_left_representatives() {
    check_frozen_hash_representatives();
}

#[test]
fn mutable_hash_bag_keeps_first_and_left_representatives() {
    check_mutable_hash_representatives();
}

#[test]
fn a_mutable_bag_keeps_its_stored_representative_on_add() {
    let mut ordered = MutableOrderedBag::new();
    let mut hashed = MutableHashBag::new();
    for (key, count) in [(tagged(1, 'a'), 2), (tagged(1, 'b'), 3)] {
        assert!(ordered.try_add(key, count).is_ok());
        assert!(hashed.try_add(key, count).is_ok());
    }
    let probe = tagged(1, '?');
    assert_eq!(
        ordered.get(&probe).map(|(key, count)| (key.tag, count)),
        Some(('a', 5))
    );
    assert_eq!(
        hashed.get(&probe).map(|(key, count)| (key.tag, count)),
        Some(('a', 5))
    );
}

// ---------------------------------------------------------------------------
// Mutation against a model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Step {
    Add(i8, u64),
    Insert(i8),
    Remove(i8, u64),
    RemoveAll(i8),
    FreezeThaw,
    Clear,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    let key = -3_i8..3;
    prop_oneof![
        6 => (key.clone(), count_strategy()).prop_map(|(key, count)| Step::Add(key, count)),
        3 => key.clone().prop_map(Step::Insert),
        4 => (key.clone(), count_strategy()).prop_map(|(key, count)| Step::Remove(key, count)),
        2 => key.prop_map(Step::RemoveAll),
        1 => Just(Step::FreezeThaw),
        1 => Just(Step::Clear),
    ]
}

/// Add `count` of `key` to the model, or refuse as the bag must.
fn model_add(model: &mut Model, key: i8, count: u64) -> Option<u64> {
    if wide_total(model) + u128::from(count) > u128::from(u64::MAX) {
        return None;
    }
    if count == 0 {
        return Some(model.get(&key).copied().unwrap_or(0));
    }
    let slot = model.entry(key).or_insert(0);
    *slot += count;
    Some(*slot)
}

fn model_remove(model: &mut Model, key: i8, count: u64) -> u64 {
    let Some(slot) = model.get_mut(&key) else {
        return 0;
    };
    let removed = count.min(*slot);
    *slot -= removed;
    if *slot == 0 {
        model.remove(&key);
    }
    removed
}

macro_rules! mutation_matches_the_model {
    ($($check:ident => $bag:ident),* $(,)?) => {
        $(
            fn $check(steps: Vec<Step>) -> Result<(), TestCaseError> {
                let mut bag = <$bag<i8>>::default();
                let mut model = Model::new();
                for step in steps {
                    match step {
                        Step::Add(key, count) => {
                            let expected = model_add(&mut model, key, count);
                            let actual = bag.try_add(key, count);
                            if let Err(rejected) = &actual {
                                prop_assert_eq!(rejected.input, key);
                            }
                            prop_assert_eq!(actual.ok(), expected);
                        }
                        Step::Insert(key) => {
                            let expected = model_add(&mut model, key, 1);
                            prop_assert_eq!(bag.try_insert(key).ok(), expected);
                        }
                        Step::Remove(key, count) => {
                            let expected = model_remove(&mut model, key, count);
                            prop_assert_eq!(bag.remove(&key, count), expected);
                        }
                        Step::RemoveAll(key) => {
                            let expected = model.remove(&key).unwrap_or(0);
                            prop_assert_eq!(bag.remove_all(&key), expected);
                        }
                        Step::FreezeThaw => {
                            let frozen = bag.clone().freeze();
                            check_state(&frozen, &model, "frozen");
                            prop_assert_eq!(&frozen.thaw(), &bag);
                        }
                        Step::Clear => {
                            model.clear();
                            bag.clear();
                        }
                    }
                    check_state(&bag, &model, "after a step");
                    prop_assert_eq!(bag.is_empty(), model.is_empty());
                }
                Ok(())
            }
        )*
    };
}

mutation_matches_the_model! {
    check_ordered_mutation => MutableOrderedBag,
    check_hash_mutation => MutableHashBag,
}

fn steps_strategy() -> impl Strategy<Value = Vec<Step>> {
    proptest::collection::vec(step_strategy(), 0..40)
}

proptest! {
    #[test]
    fn mutable_ordered_bag_mutation_matches_the_model(steps in steps_strategy()) {
        check_ordered_mutation(steps)?;
    }

    #[test]
    fn mutable_hash_bag_mutation_matches_the_model(steps in steps_strategy()) {
        check_hash_mutation(steps)?;
    }
}

// ---------------------------------------------------------------------------
// Construction forms, traversal, and borrowed lookup
// ---------------------------------------------------------------------------

#[test]
fn occurrences_collect_into_multiplicities() {
    let words = ["b", "a", "b", "c", "b"];
    let expected = [("a", 1), ("b", 3), ("c", 1)];

    let frozen: FrozenOrderedBag<&str> = words.into_iter().collect();
    assert_eq!(frozen.as_slice(), expected);
    assert_eq!(frozen.iter().next_back(), Some((&"c", 1)));
    assert_eq!(frozen.total_count(), 5);
    assert_eq!(format!("{frozen:?}"), r#"{"a": 1, "b": 3, "c": 1}"#);

    let mutable: MutableOrderedBag<&str> = words.into_iter().collect();
    assert_eq!(
        mutable.iter().collect::<Vec<_>>(),
        [(&"a", 1), (&"b", 3), (&"c", 1)]
    );
    assert_eq!(mutable.clone().freeze(), frozen);
    assert_eq!(frozen.clone().thaw(), mutable);
    assert_eq!((&frozen).into_iter().len(), 3);
    assert_eq!(frozen.clone().into_iter().collect::<Vec<_>>(), expected);
    assert_eq!(frozen.into_sorted_vec(), expected);

    let hashed: FrozenHashBag<&str> = words.into_iter().collect();
    let mut seen: Vec<(&str, u64)> = hashed.iter().map(|(key, count)| (*key, count)).collect();
    seen.sort_unstable();
    assert_eq!(seen, expected);
    let thawed: MutableHashBag<&str> = words.into_iter().collect();
    assert_eq!(hashed.clone().thaw(), thawed);
    assert_eq!(thawed.freeze(), hashed);
    let mut owned: Vec<(&str, u64)> = hashed.into_iter().collect();
    owned.sort_unstable();
    assert_eq!(owned, expected);
}

#[test]
fn empty_bags_are_equal_and_report_nothing() {
    let frozen = FrozenOrderedBag::<i8>::default();
    let built = FrozenOrderedBag::try_from_counts(vec![(1_i8, 0), (2, 0)]).expect("fits");
    assert_eq!(frozen, built);
    assert!(built.is_empty());
    assert_eq!((built.total_count(), built.distinct_len()), (0, 0));
    assert_eq!(built.iter().next(), None);

    let hashed: FrozenHashBag<i8> = FrozenHashBag::default();
    let built: FrozenHashBag<i8> =
        FrozenHashBag::try_from_counts(vec![(1, 0), (2, 0)]).expect("fits");
    assert_eq!(hashed, built);
    assert!(built.is_empty());
    assert!(MutableOrderedBag::<i8>::new().is_empty());
    assert!(MutableHashBag::<i8>::new().is_empty());
}

#[test]
fn lookup_takes_a_borrowed_form_of_the_key() {
    let input = || vec![("pear".to_owned(), 2), ("fig".to_owned(), 1)];
    let ordered = FrozenOrderedBag::try_from_counts(input()).expect("fits");
    let hashed: FrozenHashBag<String> = FrozenHashBag::try_from_counts(input()).expect("fits");
    assert_eq!((ordered.count("pear"), ordered.count("plum")), (2, 0));
    assert_eq!((hashed.count("fig"), hashed.count("plum")), (1, 0));
    assert!(ordered.contains("fig") && hashed.contains("pear"));

    let mut mutable = ordered.thaw();
    assert_eq!(mutable.remove("pear", 5), 2);
    assert_eq!(mutable.remove_all("fig"), 1);
    assert!(mutable.is_empty());
    let mut mutable = hashed.thaw();
    assert_eq!(mutable.remove("fig", 1), 1);
    assert_eq!(mutable.remove_all("pear"), 2);
    assert!(mutable.is_empty());
}

#[test]
fn hash_bag_equality_ignores_insertion_order() {
    let forward: FrozenHashBag<i8> =
        FrozenHashBag::try_from_counts(vec![(1, 2), (2, 3), (3, 1)]).expect("fits");
    let backward: FrozenHashBag<i8> =
        FrozenHashBag::try_from_counts(vec![(3, 1), (2, 1), (1, 2), (2, 2)]).expect("fits");
    let other: FrozenHashBag<i8> =
        FrozenHashBag::try_from_counts(vec![(1, 2), (2, 3), (3, 2)]).expect("fits");
    assert_eq!(forward, backward);
    assert_ne!(forward, other);
}

// ---------------------------------------------------------------------------
// Panics in key callbacks and key drops during removal
// ---------------------------------------------------------------------------

/// The switch shared by every [`Volatile`] key of one test.
#[derive(Debug, Default)]
struct Fuse {
    /// Comparison, hash and equality calls made so far.
    calls: Cell<usize>,
    /// The call number that panics, once.
    trip_at: Cell<Option<usize>>,
    /// The key id whose next `Drop` panics, once.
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
            panic!("injected key callback panic");
        }
    }
}

/// A key whose comparison, hash, equality or `Drop` panics on demand.
#[derive(Clone, Debug)]
struct Volatile {
    id: u8,
    fuse: Rc<Fuse>,
}

impl Drop for Volatile {
    fn drop(&mut self) {
        if self.fuse.drop_of.get() == Some(self.id) && !std::thread::panicking() {
            self.fuse.drop_of.set(None);
            panic!("injected key drop panic");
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

/// A fixed hasher: the same table layout, and so the same callbacks, in
/// every build of a test bag.
type FixedState = BuildHasherDefault<DefaultHasher>;

/// Number of distinct keys in a [`Volatile`] test bag.
const VOLATILE_KEYS: u8 = 40;
/// Keys the removal tests target: multiplicities 1, 3 and 1, at the least
/// key, an inner key and the greatest key.
const VOLATILE_TARGETS: [u8; 3] = [0, 17, VOLATILE_KEYS - 1];

/// Multiplicity of key `id` in a [`Volatile`] test bag: 1, 2 or 3.
fn held(id: u8) -> u64 {
    u64::from(id % 3) + 1
}

fn volatile_model() -> BTreeMap<u8, u64> {
    (0..VOLATILE_KEYS).map(|id| (id, held(id))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Removal {
    /// `remove` with exactly the held multiplicity.
    LastOccurrences,
    /// `remove` with more than the held multiplicity.
    MoreThanHeld,
    /// `remove_all`.
    All,
    /// `remove` with one less than the held multiplicity: the key stays.
    AllButOne,
}

const REMOVALS: [Removal; 4] = [
    Removal::LastOccurrences,
    Removal::MoreThanHeld,
    Removal::All,
    Removal::AllButOne,
];

impl Removal {
    /// Occurrences this removal takes from a key with multiplicity `held`.
    fn taken(self, held: u64) -> u64 {
        match self {
            Self::AllButOne => held - 1,
            Self::LastOccurrences | Self::MoreThanHeld | Self::All => held,
        }
    }

    /// Key searches the removal makes: `remove` finds the slot, then
    /// searches again to detach the entry when the multiplicity reaches
    /// zero.
    fn searches(self) -> usize {
        match self {
            Self::LastOccurrences | Self::MoreThanHeld => 2,
            Self::All | Self::AllButOne => 1,
        }
    }
}

macro_rules! volatile_bag_checks {
    ($($module:ident => $bag:ty),* $(,)?) => {$(
        mod $module {
            use super::*;

            type Bag = $bag;

            fn key(fuse: &Rc<Fuse>, id: u8) -> Volatile {
                Volatile { id, fuse: Rc::clone(fuse) }
            }

            fn build(fuse: &Rc<Fuse>) -> Bag {
                let mut bag = Bag::default();
                for id in 0..VOLATILE_KEYS {
                    assert!(bag.try_add(key(fuse, id), held(id)).is_ok());
                }
                bag
            }

            fn apply(bag: &mut Bag, removal: Removal, probe: &Volatile) -> u64 {
                match removal {
                    Removal::LastOccurrences => bag.remove(probe, held(probe.id)),
                    Removal::MoreThanHeld => bag.remove(probe, u64::MAX),
                    Removal::All => bag.remove_all(probe),
                    Removal::AllButOne => bag.remove(probe, held(probe.id) - 1),
                }
            }

            /// Every observation of `bag`, and of its frozen form, agrees
            /// with `model`.
            fn check(bag: &Bag, model: &BTreeMap<u8, u64>, fuse: &Rc<Fuse>, context: &str) {
                let total: u64 = model.values().sum();
                let pairs: Vec<(u8, u64)> =
                    model.iter().map(|(id, count)| (*id, *count)).collect();
                assert_eq!(
                    (bag.distinct_len(), bag.total_count(), bag.is_empty()),
                    (model.len(), total, model.is_empty()),
                    "{context}"
                );
                let mut seen: Vec<(u8, u64)> =
                    bag.iter().map(|(key, count)| (key.id, count)).collect();
                seen.sort_unstable();
                assert_eq!(seen, pairs, "{context}: no zero count and no stale key");

                let frozen = bag.clone().freeze();
                assert_eq!(
                    (frozen.distinct_len(), frozen.total_count()),
                    (model.len(), total),
                    "{context}: frozen"
                );
                for id in 0..VOLATILE_KEYS {
                    let probe = key(fuse, id);
                    let expected = model.get(&id).copied().unwrap_or(0);
                    assert_eq!(
                        (bag.count(&probe), bag.contains(&probe)),
                        (expected, expected != 0),
                        "{context}: key {id}"
                    );
                    assert_eq!(frozen.count(&probe), expected, "{context}: frozen key {id}");
                }
            }

            /// Panic at every comparison, hash and equality call of a
            /// removal, one call per attempt. A removal that unwinds changes
            /// nothing; the attempt that completes removes exactly its count.
            pub(super) fn callback_panics_leave_the_bag_unchanged() {
                let fuse = Rc::new(Fuse::default());
                let full = volatile_model();
                for target in VOLATILE_TARGETS {
                    let probe = key(&fuse, target);
                    let intact = build(&fuse);
                    let before = fuse.calls.get();
                    assert!(intact.contains(&probe));
                    let lookup = fuse.calls.get() - before;
                    assert!(lookup > 0, "a lookup calls the key");

                    for removal in REMOVALS {
                        let context = format!("{removal:?} of key {target}");
                        let taken = removal.taken(held(target));
                        let mut after = full.clone();
                        if taken == held(target) {
                            after.remove(&target);
                        } else {
                            after.insert(target, held(target) - taken);
                        }

                        let mut unwound = 0;
                        loop {
                            let mut bag = build(&fuse);
                            fuse.arm(unwound);
                            let outcome =
                                catch_unwind(AssertUnwindSafe(|| apply(&mut bag, removal, &probe)));
                            fuse.disarm();
                            match outcome {
                                Err(_) => {
                                    let at = format!("{context}, panic at call {unwound}");
                                    check(&bag, &full, &fuse, &at);
                                    unwound += 1;
                                }
                                Ok(removed) => {
                                    assert_eq!(removed, taken, "{context}");
                                    check(&bag, &after, &fuse, &context);
                                    break;
                                }
                            }
                        }
                        // The sweep reached the second search of `remove`.
                        assert!(
                            unwound >= removal.searches() * lookup,
                            "{context}: {unwound} panics, {lookup} calls per lookup"
                        );
                    }
                }
            }

            /// A removed key whose `Drop` panics is gone, and the total
            /// matches. `clear` leaves an empty bag that still works.
            pub(super) fn a_panicking_key_drop_leaves_the_bag_valid() {
                let fuse = Rc::new(Fuse::default());
                let full = volatile_model();
                for target in VOLATILE_TARGETS {
                    let probe = key(&fuse, target);
                    let mut without = full.clone();
                    without.remove(&target);
                    for removal in [Removal::LastOccurrences, Removal::MoreThanHeld, Removal::All] {
                        let context = format!("{removal:?} of key {target}, panicking drop");
                        let mut bag = build(&fuse);
                        fuse.drop_of.set(Some(target));
                        let outcome =
                            catch_unwind(AssertUnwindSafe(|| apply(&mut bag, removal, &probe)));
                        assert_eq!(fuse.drop_of.get(), None, "{context}: the key was dropped");
                        assert!(outcome.is_err(), "{context}");
                        check(&bag, &without, &fuse, &context);
                    }

                    let context = format!("clear, panicking drop of key {target}");
                    let mut bag = build(&fuse);
                    fuse.drop_of.set(Some(target));
                    let outcome = catch_unwind(AssertUnwindSafe(|| bag.clear()));
                    assert_eq!(fuse.drop_of.get(), None, "{context}: the key was dropped");
                    assert!(outcome.is_err(), "{context}");
                    check(&bag, &BTreeMap::new(), &fuse, &context);
                    assert_eq!(bag.try_add(key(&fuse, target), 2).ok(), Some(2));
                    check(&bag, &BTreeMap::from([(target, 2)]), &fuse, &context);
                }
            }
        }
    )*};
}

volatile_bag_checks! {
    volatile_ordered => MutableOrderedBag<Volatile>,
    volatile_hash => MutableHashBag<Volatile, FixedState>,
}

#[test]
fn mutable_ordered_bag_removal_survives_a_panicking_comparison() {
    volatile_ordered::callback_panics_leave_the_bag_unchanged();
}

#[test]
fn mutable_hash_bag_removal_survives_a_panicking_hash_or_equality() {
    volatile_hash::callback_panics_leave_the_bag_unchanged();
}

#[test]
fn mutable_ordered_bag_removal_survives_a_panicking_key_drop() {
    volatile_ordered::a_panicking_key_drop_leaves_the_bag_valid();
}

#[test]
fn mutable_hash_bag_removal_survives_a_panicking_key_drop() {
    volatile_hash::a_panicking_key_drop_leaves_the_bag_valid();
}
