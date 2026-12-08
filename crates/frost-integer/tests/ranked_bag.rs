//! Encoded integer bag (T32): parity with a summing `BTreeMap` oracle in
//! every rank layout, the biased count column at each width boundary, checked
//! `u64` counts, input recovery on every rejection, the five pointwise
//! operations, and the zero-copy support handoff.
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

// The package under test, under the name its users import.
extern crate frost_integer as frost;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost::domain::{Domain, WordCodec};
use frost::integer::{
    BagCountOverflow, FrozenIntBag, FrozenIntSet, IntBagBuildError, IntBagCountRepr, IntKey,
    IntRankRepr, IntRankedKeys, IntRankedPolicy, IntSetError, IntSetPolicy, IntSetRepr,
};
use frost::read::{BatchContains, SetContains};
use frost::{Rejected, SnapshotValue};
use proptest::prelude::*;

const FORCED: [(IntRankedPolicy, IntRankRepr, IntSetRepr); 3] = [
    (
        IntRankedPolicy::sorted(),
        IntRankRepr::SortedZeroCost,
        IntSetRepr::Sorted,
    ),
    (
        IntRankedPolicy::dense(),
        IntRankRepr::DenseSuperblocks,
        IntSetRepr::Dense,
    ),
    (
        IntRankedPolicy::chunked(),
        IntRankRepr::ChunkedDirectory,
        IntSetRepr::Chunked,
    ),
];

/// The greatest count of the four-byte column: `u32::MAX + 1`.
const U32_TOP: u64 = 1 << 32;

type Counts<K> = BTreeMap<K, u64>;

/// Summing oracle: the counts of a repeated key are added, and a key whose
/// sum is zero is absent. The test inputs do not overflow.
fn oracle<K: Ord + Copy>(input: &[(K, u64)]) -> Counts<K> {
    let mut counts = Counts::new();
    for &(key, count) in input {
        *counts.entry(key).or_insert(0) += count;
    }
    counts.retain(|_, count| *count != 0);
    counts
}

/// Pointwise oracle for a binary operation; `None` on a `u64` overflow of a
/// count or of the total.
fn oracle_op<K: Ord + Copy>(
    left: &Counts<K>,
    right: &Counts<K>,
    apply: impl Fn(u128, u128) -> u128,
) -> Option<Counts<K>> {
    let mut result = Counts::new();
    let mut total = 0_u128;
    for key in left.keys().chain(right.keys()) {
        let a = u128::from(left.get(key).copied().unwrap_or(0));
        let b = u128::from(right.get(key).copied().unwrap_or(0));
        let count = apply(a, b);
        if count != 0 && result.insert(*key, u64::try_from(count).ok()?).is_none() {
            total += count;
        }
    }
    u64::try_from(total).ok().map(|_| result)
}

/// The column width that the greatest count requires, from the contract.
fn expected_repr<K>(counts: &Counts<K>) -> (IntBagCountRepr, usize) {
    match counts.values().copied().max().unwrap_or(1) {
        1 => (IntBagCountRepr::AllOne, 0),
        2..=256 => (IntBagCountRepr::U8, 1),
        257..=65_536 => (IntBagCountRepr::U16, 2),
        65_537..=U32_TOP => (IntBagCountRepr::U32, 4),
        _ => (IntBagCountRepr::U64, 8),
    }
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn build<K: IntKey + Debug>(input: &[(K, u64)], policy: IntRankedPolicy) -> FrozenIntBag<K> {
    FrozenIntBag::try_from_counts_with_policy(input.to_vec(), policy)
        .expect("the counts fit the policy")
}

fn from_oracle<K: IntKey + Debug>(counts: &Counts<K>, policy: IntRankedPolicy) -> FrozenIntBag<K> {
    let input: Vec<(K, u64)> = counts.iter().map(|(key, count)| (*key, *count)).collect();
    build(&input, policy)
}

/// Check every read path of `bag` against the oracle.
fn assert_matches<K: IntKey + Debug>(bag: &FrozenIntBag<K>, expected: &Counts<K>, probes: &[K]) {
    assert_eq!(bag.distinct_len(), expected.len());
    assert_eq!(bag.is_empty(), expected.is_empty());
    assert_eq!(bag.total_count(), expected.values().sum::<u64>());
    assert_eq!(bag.iter().len(), expected.len());
    assert!(
        bag.iter()
            .eq(expected.iter().map(|(key, count)| (*key, *count)))
    );
    assert!(bag.into_iter().eq(bag.iter()));
    assert!(bag.keys().eq(expected.keys().copied()));
    assert!(bag.keys_set().iter().eq(expected.keys().copied()));
    let (repr, width) = expected_repr(expected);
    assert_eq!(bag.count_repr(), repr);
    assert_eq!(bag.count_bytes(), expected.len() * width);
    for (key, count) in expected {
        assert_eq!(bag.count(key), *count, "count of {key:?}");
        assert!(bag.contains(key));
        assert!(SetContains::contains(bag, key));
    }

    let want: Vec<u64> = probes
        .iter()
        .map(|probe| expected.get(probe).copied().unwrap_or(0))
        .collect();
    let present: Vec<bool> = want.iter().map(|count| *count != 0).collect();
    for (probe, count) in probes.iter().zip(&want) {
        assert_eq!(bag.count(probe), *count, "probe {probe:?}");
        assert_eq!(bag.contains(probe), *count != 0);
    }
    let mut out = vec![u64::MAX; probes.len()];
    bag.count_batch(probes, &mut out);
    assert_eq!(out, want);
    let mut visited = Vec::new();
    bag.count_each(probes, |index, count| visited.push((index, count)));
    assert_eq!(
        visited,
        want.iter().copied().enumerate().collect::<Vec<_>>()
    );
    let mut flags = vec![false; probes.len()];
    bag.contains_batch(probes, &mut flags);
    assert_eq!(flags, present);
    let borrowed: Vec<&K> = probes.iter().collect();
    let mut flags = vec![false; probes.len()];
    bag.contains_ref_batch(&borrowed, &mut flags);
    assert_eq!(flags, present);
    assert_eq!(
        bag.count_present(probes),
        present.iter().filter(|flag| **flag).count()
    );
}

/// Members, their neighbours and both ends of the `u32` domain.
fn probes_for(input: &[(u32, u64)]) -> Vec<u32> {
    let mut probes = vec![0, 1, u32::MAX];
    for &(key, _) in input.iter().step_by(3) {
        probes.extend([key, key.wrapping_add(1), key.wrapping_sub(1)]);
    }
    probes
}

#[test]
fn every_forced_layout_matches_the_summing_oracle() {
    // Dense superblock edges, array, bitmap and full chunks, repeated keys
    // whose counts add, and zero-count entries that leave the support.
    let mut input: Vec<(u32, u64)> = (0..2_000).map(|i| (i * 3, u64::from(i % 5))).collect();
    input.extend((0x0001_0000..0x0001_0000 + 5_000).map(|key| (key, 2)));
    input.extend((0x0003_0000..0x0004_0000).map(|key| (key, 1)));
    input.extend([(3, 7), (511, 0), (512, 300), (3, 1), (6, 0), (9, 70_000)]);
    let expected = oracle(&input);
    assert_eq!(expected[&3], 9);
    assert!(!expected.contains_key(&0), "a zero sum is absent");
    let probes = probes_for(&input);
    assert!(probes.len() > 128, "several rank blocks");
    for (policy, rank, repr) in FORCED {
        let bag = build(&input, policy);
        assert_eq!(bag.rank_repr(), rank);
        assert_eq!(bag.representation(), repr);
        assert_eq!(bag.limits(), policy.limits());
        assert_eq!(bag.count_repr(), IntBagCountRepr::U32);
        assert_matches(&bag, &expected, &probes);
    }
    let auto = FrozenIntBag::try_from_counts(input).unwrap();
    assert_matches(&auto, &expected, &probes);
}

#[test]
fn count_column_takes_the_narrowest_width_at_each_boundary() {
    let cases = [
        (1, IntBagCountRepr::AllOne, 0),
        (2, IntBagCountRepr::U8, 1),
        (256, IntBagCountRepr::U8, 1),
        (257, IntBagCountRepr::U16, 2),
        (65_536, IntBagCountRepr::U16, 2),
        (65_537, IntBagCountRepr::U32, 4),
        (U32_TOP, IntBagCountRepr::U32, 4),
        (U32_TOP + 1, IntBagCountRepr::U64, 8),
        (u64::MAX - 2, IntBagCountRepr::U64, 8),
    ];
    for (greatest, repr, width) in cases {
        for (policy, _, _) in FORCED {
            let input = [(10_u32, 1), (20, greatest), (30, 1)];
            let bag = build(&input, policy);
            assert_eq!(bag.count_repr(), repr, "greatest count {greatest}");
            assert_eq!(bag.count_bytes(), 3 * width);
            assert_eq!(
                (bag.count(&10), bag.count(&20), bag.count(&30)),
                (1, greatest, 1)
            );
            assert_eq!(bag.total_count(), greatest + 2);
            assert_matches(&bag, &oracle(&input), &[0, 10, 15, 20, 30, 31]);

            // The same count reached by summing a repeated key packs the same way.
            if greatest > 1 {
                let split = [(20_u32, greatest - 1), (10, 1), (20, 1), (30, 1)];
                let summed = build(&split, policy);
                assert_eq!(summed.count_repr(), repr);
                assert_eq!(summed, bag);
                assert_eq!(hash_of(&summed), hash_of(&bag));
            }
        }
    }

    // The top of the count domain: one key holds `u64::MAX`.
    for (policy, _, _) in FORCED {
        for input in [vec![(7_u32, u64::MAX)], vec![(7, u64::MAX - 1), (7, 1)]] {
            let bag = build(&input, policy);
            assert_eq!(bag.count_repr(), IntBagCountRepr::U64);
            assert_eq!(bag.count_bytes(), 8);
            assert_eq!(bag.count(&7), u64::MAX);
            assert_eq!(bag.total_count(), u64::MAX);
            assert_eq!(bag.iter().collect::<Vec<_>>(), [(7, u64::MAX)]);
        }
    }
}

#[test]
fn empty_bag_and_zero_count_entries() {
    let empty = FrozenIntBag::<u32>::new();
    assert_matches(&empty, &Counts::new(), &[0, 7, u32::MAX]);
    assert_eq!(empty, FrozenIntBag::default());
    assert_eq!(empty.count_repr(), IntBagCountRepr::AllOne);
    assert_eq!(empty.keys_set(), FrozenIntSet::new());
    assert_eq!(format!("{empty:?}"), "{}");

    for policy in [
        IntRankedPolicy::auto(),
        IntRankedPolicy::sorted(),
        IntRankedPolicy::chunked(),
    ] {
        // Only zero counts: the bag is empty.
        let zeros = build(&[(5_u32, 0), (9, 0), (5, 0)], policy);
        assert_eq!(zeros, empty);
        assert_eq!(zeros.total_count(), 0);
        assert_eq!(build::<u32>(&[], policy), empty);

        // Zero-count entries leave the support; a later positive count of
        // the same key still counts.
        let input = [(5_u32, 0), (3, 2), (5, 0), (9, 0), (3, 1), (8, 0), (8, 4)];
        let bag = build(&input, policy);
        assert_matches(&bag, &oracle(&input), &[3, 5, 8, 9]);
        assert_eq!(bag.iter().collect::<Vec<_>>(), [(3, 3), (8, 4)]);
        assert!(!bag.keys_set().contains(&5));
        assert_eq!(bag, build(&[(8_u32, 4), (3, 3)], policy));
    }
}

#[test]
fn budgets_apply_to_the_support_without_zero_count_keys() {
    let mut input: Vec<(u32, u64)> = (0..200).map(|i| (i * 1_000, 0)).collect();
    input.extend([(77, 2), (1_000_077, 1)]);
    let support = [77_u32, 1_000_077];
    let all_keys: Vec<u32> = input.iter().map(|entry| entry.0).collect();
    let budget = IntRankedKeys::price_keys(&support, IntRankedPolicy::sorted())
        .unwrap()
        .price(IntRankRepr::SortedZeroCost)
        .total_bytes();
    let policy = IntRankedPolicy::sorted().with_total_budget(usize::try_from(budget).unwrap());
    assert!(matches!(
        IntRankedKeys::price_keys(&all_keys, policy),
        Err(IntSetError::BudgetExceeded { .. })
    ));
    let bag = build(&input, policy);
    assert_eq!(bag.iter().collect::<Vec<_>>(), [(77, 2), (1_000_077, 1)]);
}

// ---------------------------------------------------------------------------
// Rejections: count overflow, codec failures and budgets.
// ---------------------------------------------------------------------------

/// Rejects odd codes on decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EvenOnly(u32);
impl Domain for EvenOnly {}
impl WordCodec for EvenOnly {
    type Word = u32;
    fn encode(&self) -> u32 {
        self.0
    }
    fn decode(word: &u32) -> Option<Self> {
        word.is_multiple_of(2).then_some(Self(*word))
    }
}

/// Loses the low bit, so distinct keys collide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Lossy(u32);
impl Domain for Lossy {}
impl WordCodec for Lossy {
    type Word = u32;
    fn encode(&self) -> u32 {
        self.0 / 2
    }
    fn decode(word: &u32) -> Option<Self> {
        Some(Self(word * 2))
    }
}

/// Codes descend while keys ascend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Reversed(u32);
impl Domain for Reversed {}
impl WordCodec for Reversed {
    type Word = u32;
    fn encode(&self) -> u32 {
        u32::MAX - self.0
    }
    fn decode(word: &u32) -> Option<Self> {
        Some(Self(u32::MAX - word))
    }
}

/// Build from `input` and require the rejection to return the original
/// allocation with every entry, in order, zero counts included.
fn assert_rejected_intact<K>(
    input: &[(K, u64)],
    policy: IntRankedPolicy,
    expected: IntBagBuildError,
) where
    K: IntKey + Debug,
{
    let owned = input.to_vec();
    let pointer = owned.as_ptr();
    let rejected: Rejected<Vec<(K, u64)>, IntBagBuildError> =
        FrozenIntBag::try_from_counts_with_policy(owned, policy)
            .expect_err("the input is rejected");
    assert_eq!(rejected.error, expected);
    let returned = rejected.into_input();
    assert_eq!(
        returned.as_ptr(),
        pointer,
        "the original allocation is returned"
    );
    assert_eq!(returned, input);
}

const POLICIES: [IntRankedPolicy; 4] = [
    IntRankedPolicy::auto(),
    IntRankedPolicy::sorted(),
    IntRankedPolicy::dense(),
    IntRankedPolicy::chunked(),
];

#[test]
fn count_overflow_returns_the_input_unchanged() {
    let overflow = IntBagBuildError::Count(BagCountOverflow);
    for policy in POLICIES {
        // The aggregate over two keys.
        assert_rejected_intact(&[(1_u32, u64::MAX), (2, 1)], policy, overflow);
        // One key, by summing its repeated entries.
        assert_rejected_intact(&[(1_u32, u64::MAX), (1, 1)], policy, overflow);
        // Zero-count entries come back with the rest.
        assert_rejected_intact(
            &[(4_u32, 0), (1, u64::MAX - 1), (9, 0), (2, 1), (3, 1)],
            policy,
            overflow,
        );
        // The count check runs before the key checks.
        assert_rejected_intact(
            &[(EvenOnly(7), u64::MAX), (EvenOnly(2), 1)],
            policy,
            overflow,
        );
        // One below the limit is accepted.
        let full = build(&[(1_u32, u64::MAX - 1), (2, 1)], policy);
        assert_eq!(full.total_count(), u64::MAX);
    }
}

#[test]
fn codec_rejections_return_the_input_unchanged() {
    for policy in POLICIES {
        assert_rejected_intact(
            &[
                (EvenOnly(4), 1),
                (EvenOnly(2), 2),
                (EvenOnly(7), 3),
                (EvenOnly(9), 4),
            ],
            policy,
            IntBagBuildError::Keys(IntSetError::InvalidCode { index: 2 }),
        );
        assert_rejected_intact(
            &[(Lossy(2), 1), (Lossy(5), 1), (Lossy(4), 1)],
            policy,
            IntBagBuildError::Keys(IntSetError::CodecRoundTrip { index: 1 }),
        );
        assert_rejected_intact(
            &[(Reversed(1), 1), (Reversed(1), 1), (Reversed(3), 1)],
            policy,
            IntBagBuildError::Keys(IntSetError::NonMonotonicEncoding { index: 1 }),
        );

        // The key of a zero-count entry is validated too, at its input index.
        assert_rejected_intact(
            &[(EvenOnly(4), 1), (EvenOnly(7), 0), (EvenOnly(2), 3)],
            policy,
            IntBagBuildError::Keys(IntSetError::InvalidCode { index: 1 }),
        );
        assert_rejected_intact(
            &[(EvenOnly(4), 0), (EvenOnly(2), 3), (EvenOnly(9), 5)],
            policy,
            IntBagBuildError::Keys(IntSetError::InvalidCode { index: 2 }),
        );
        assert_rejected_intact(
            &[(Lossy(2), 0), (Lossy(5), 0)],
            policy,
            IntBagBuildError::Keys(IntSetError::CodecRoundTrip { index: 1 }),
        );
        assert_rejected_intact(
            &[(Reversed(1), 0), (Reversed(1), 2), (Reversed(3), 0)],
            policy,
            IntBagBuildError::Keys(IntSetError::NonMonotonicEncoding { index: 1 }),
        );
    }
}

#[test]
fn budget_rejections_return_the_input_unchanged() {
    let keys: Vec<u32> = (0..500).map(|i| i * 1_000).collect();
    let prices = IntRankedKeys::price_keys(&keys, IntRankedPolicy::auto()).unwrap();
    let cheapest = [
        IntRankRepr::SortedZeroCost,
        IntRankRepr::DenseSuperblocks,
        IntRankRepr::ChunkedDirectory,
    ]
    .map(|layout| prices.price(layout).total_bytes())
    .into_iter()
    .min()
    .unwrap();
    let expected = IntBagBuildError::Keys(IntSetError::BudgetExceeded {
        required_bytes: cheapest,
        max_bytes: 10,
    });
    let policy = IntRankedPolicy::auto().with_total_budget(10);

    let positive: Vec<(u32, u64)> = keys.iter().map(|&key| (key, 2)).collect();
    assert_rejected_intact(&positive, policy, expected);

    // With zero-count entries the support is the same, so the price is the
    // same, and the caller still receives its own vector.
    let mut with_zeros = positive.clone();
    with_zeros.insert(0, (123_456_789, 0));
    with_zeros.push((7, 0));
    assert_rejected_intact(&with_zeros, policy, expected);
}

#[test]
fn build_error_reports_its_cause() {
    let count = IntBagBuildError::from(BagCountOverflow);
    assert_eq!(count, IntBagBuildError::Count(BagCountOverflow));
    assert_eq!(count.to_string(), BagCountOverflow.to_string());
    let source = count.source().expect("the count error has a source");
    assert!(source.is::<BagCountOverflow>());

    let cause = IntSetError::InvalidCode { index: 3 };
    let keys = IntBagBuildError::from(cause);
    assert_eq!(keys, IntBagBuildError::Keys(cause));
    assert_eq!(keys.to_string(), cause.to_string());
    let source = keys.source().expect("the key error has a source");
    assert!(source.is::<IntSetError>());
    assert_ne!(count, keys);
    assert!(format!("{keys:?}").contains("InvalidCode"));
}

// ---------------------------------------------------------------------------
// The five pointwise operations.
// ---------------------------------------------------------------------------

type BagOp<K> = fn(&FrozenIntBag<K>, &FrozenIntBag<K>) -> Result<FrozenIntBag<K>, BagCountOverflow>;
type CountOp = fn(u128, u128) -> u128;

/// Each operation with its pointwise oracle.
fn operations<K: IntKey>() -> [(&'static str, BagOp<K>, CountOp); 5] {
    [
        ("sum", FrozenIntBag::sum, |a, b| a + b),
        ("max_union", FrozenIntBag::max_union, u128::max),
        ("intersection", FrozenIntBag::intersection, u128::min),
        ("difference", FrozenIntBag::difference, u128::saturating_sub),
        (
            "absolute_difference",
            FrozenIntBag::absolute_difference,
            u128::abs_diff,
        ),
    ]
}

/// Run the five operations on every pair of layouts and compare each result
/// with the oracle. Both operands must be unchanged afterwards.
fn assert_operations(left: &[(u32, u64)], right: &[(u32, u64)], probes: &[u32]) {
    let (left_counts, right_counts) = (oracle(left), oracle(right));
    for (left_policy, _, _) in FORCED {
        for (right_policy, _, _) in FORCED {
            let a = build(left, left_policy);
            let b = build(right, right_policy);
            for (name, operation, apply) in operations::<u32>() {
                let result = operation(&a, &b);
                match oracle_op(&left_counts, &right_counts, apply) {
                    Some(expected) => {
                        let bag = result.unwrap_or_else(|_| panic!("{name} fits u64"));
                        assert_matches(&bag, &expected, probes);
                        let direct = from_oracle(&expected, IntRankedPolicy::sorted());
                        assert_eq!(bag, direct, "{name}");
                        assert_eq!(hash_of(&bag), hash_of(&direct));
                    }
                    None => assert_eq!(result, Err(BagCountOverflow), "{name}"),
                }
            }
            assert_matches(&a, &left_counts, probes);
            assert_matches(&b, &right_counts, probes);
        }
    }
}

#[test]
fn operations_match_the_pointwise_oracle() {
    let probes: Vec<u32> = (0..40).chain([65_535, 65_536, 70_000, u32::MAX]).collect();
    let left = [
        (1_u32, 3),
        (2, 1),
        (5, 300),
        (9, 70_000),
        (65_536, 2),
        (30, 1),
    ];
    let right = [
        (2_u32, 1),
        (5, 2),
        (7, 4),
        (9, 70_001),
        (65_536, 2),
        (31, 1),
    ];
    assert_operations(&left, &right, &probes);
    assert_operations(&right, &left, &probes);
    assert_operations(&left, &left, &probes);
    // An empty operand on either side, and on both.
    assert_operations(&left, &[], &probes);
    assert_operations(&[], &right, &probes);
    assert_operations(&[], &[], &probes);
    // Disjoint supports, and one support inside the other.
    assert_operations(&[(1, 1), (3, 1)], &[(2, 1), (4, 1)], &probes);
    assert_operations(&[(1, 2), (2, 2), (3, 2)], &[(2, 5)], &probes);
    // Counts that widen or narrow the result column.
    assert_operations(&[(1, 255)], &[(1, 1)], &probes);
    assert_operations(&[(1, 256), (2, 65_536)], &[(1, 1), (2, 1)], &probes);
    assert_operations(&[(1, U32_TOP)], &[(1, 1)], &probes);
    assert_operations(&[(1, U32_TOP + 1), (2, 1)], &[(1, U32_TOP)], &probes);
}

#[test]
fn operations_refuse_count_overflow_and_leave_the_operands_unchanged() {
    let probes = [1_u32, 2, 3];
    // One key overflows: `u64::MAX + 1`.
    assert_operations(&[(1, u64::MAX)], &[(1, 1)], &probes);
    // The total overflows while each count fits.
    assert_operations(&[(1, u64::MAX)], &[(2, 1)], &probes);
    assert_operations(&[(1, u64::MAX - 1), (3, 1)], &[(2, 1)], &probes);
    // The greatest results that still fit.
    assert_operations(&[(1, u64::MAX - 1)], &[(1, 1)], &probes);
    assert_operations(&[(1, u64::MAX - 1)], &[(2, 1)], &probes);
    assert_operations(&[(1, u64::MAX)], &[(1, u64::MAX)], &probes);

    let top = build(&[(1_u32, u64::MAX)], IntRankedPolicy::auto());
    let same_key = build(&[(1_u32, 1)], IntRankedPolicy::auto());
    let other_key = build(&[(2_u32, 1)], IntRankedPolicy::auto());
    assert_eq!(top.sum(&same_key), Err(BagCountOverflow));
    assert_eq!(top.sum(&other_key), Err(BagCountOverflow));
    assert_eq!(top.max_union(&other_key), Err(BagCountOverflow));
    assert_eq!(top.absolute_difference(&other_key), Err(BagCountOverflow));
    // The operations that cannot grow a count never fail.
    assert_eq!(top.max_union(&same_key).unwrap(), top);
    assert_eq!(top.intersection(&same_key).unwrap(), same_key);
    assert_eq!(top.intersection(&other_key).unwrap(), FrozenIntBag::new());
    assert_eq!(top.difference(&other_key).unwrap(), top);
    assert_eq!(
        top.absolute_difference(&same_key).unwrap().count(&1),
        u64::MAX - 1
    );
    assert_eq!(top.count(&1), u64::MAX);
    assert_eq!(other_key.iter().collect::<Vec<_>>(), [(2, 1)]);
}

#[test]
fn operation_results_inherit_the_operand_limits() {
    let narrow = FrozenIntBag::try_from_counts_with_policy(
        vec![(1_u32, 1), (2, 2)],
        IntRankedPolicy::auto().with_dense_budget(1_024),
    )
    .unwrap();
    let wide = FrozenIntBag::try_from_counts_with_policy(
        vec![(2_u32, 1), (3, 5)],
        IntRankedPolicy::auto().with_dense_budget(4_096),
    )
    .unwrap();
    assert_eq!(narrow.limits().max_dense_bytes(), 1_024);
    for (name, operation, _) in operations::<u32>() {
        let forward = operation(&narrow, &wide)
            .unwrap()
            .limits()
            .max_dense_bytes();
        let backward = operation(&wide, &narrow)
            .unwrap()
            .limits()
            .max_dense_bytes();
        assert_eq!(forward, 1_024, "{name}");
        // The difference keeps the left operand's limits; the other
        // operations take the smaller limits.
        let expected = if name == "difference" { 4_096 } else { 1_024 };
        assert_eq!(backward, expected, "{name}");
    }
}

#[test]
fn keys_set_and_support_share_storage_and_hold_no_rank_bytes() {
    let input: Vec<(u32, u64)> = (0..3_000).map(|i| (i * 7, u64::from(i % 4) + 1)).collect();
    let keys: Vec<u32> = input.iter().map(|entry| entry.0).collect();
    for (policy, _, repr) in FORCED {
        let bag = build(&input, policy);
        let first = bag.keys_set();
        let second = bag.support();
        assert!(first.shares_storage_with(&second));
        assert!(bag.shares_storage_with(&first));
        assert!(bag.ranked_keys().shares_storage_with(&second));
        assert_eq!(first.representation(), repr);
        assert_eq!(first.limits(), bag.limits());
        assert_eq!(first.iter().collect::<Vec<_>>(), keys);
        assert_eq!(first.payload_bytes(), bag.ranked_keys().payload_bytes());
        let clone = bag.clone();
        assert!(clone.shares_storage_with(&first));
        assert_eq!(clone, bag);
    }
    let unrelated =
        FrozenIntSet::try_from_iter(keys.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let bag = build(&input, IntRankedPolicy::sorted());
    assert!(!bag.shares_storage_with(&unrelated));
    assert_eq!(bag.support(), unrelated);
}

#[test]
fn equality_order_and_hash_do_not_depend_on_the_layout() {
    let input: Vec<(u32, u64)> = (0..500).map(|i| (i * 5, u64::from(i % 300) + 1)).collect();
    let bags: Vec<FrozenIntBag<u32>> = FORCED
        .iter()
        .map(|(policy, _, _)| build(&input, *policy))
        .collect();
    for bag in &bags {
        assert_eq!(bag, &bags[0]);
        assert_eq!(bag.cmp(&bags[0]), Ordering::Equal);
        assert_eq!(bag.partial_cmp(&bags[0]), Some(Ordering::Equal));
        assert_eq!(hash_of(bag), hash_of(&bags[0]));
    }
    assert_eq!(
        format!(
            "{:?}",
            build(&[(2_u32, 9), (1, 1)], IntRankedPolicy::auto())
        ),
        "{1: 1, 2: 9}"
    );

    let variants: [Vec<(u32, u64)>; 7] = [
        vec![],
        vec![(1, 1)],
        vec![(1, 1), (2, 1)],
        vec![(1, 2)],
        vec![(2, 1)],
        vec![(1, 1), (3, 1)],
        vec![(1, 1), (2, 300)],
    ];
    for left in &variants {
        for right in &variants {
            let expected = oracle(left).cmp(&oracle(right));
            let a = build(left, IntRankedPolicy::sorted());
            let b = build(right, IntRankedPolicy::chunked());
            assert_eq!(a.cmp(&b), expected, "{left:?} against {right:?}");
            assert_eq!(a.partial_cmp(&b), Some(expected));
            assert_eq!(a == b, expected == Ordering::Equal);
        }
    }
}

#[test]
fn batch_length_mismatch_panics_before_writing() {
    let bag = build(&[(1_u32, 4), (2, 1)], IntRankedPolicy::auto());
    let mut counts = [42_u64; 2];
    let result = catch_unwind(AssertUnwindSafe(|| {
        bag.count_batch(&[1, 2, 3], &mut counts);
    }));
    assert!(result.is_err());
    assert_eq!(counts, [42, 42]);
    let mut flags = [true; 2];
    let result = catch_unwind(AssertUnwindSafe(|| {
        bag.contains_batch(&[7, 8, 9], &mut flags);
    }));
    assert!(result.is_err());
    assert_eq!(flags, [true, true]);

    // The check also runs on an empty bag.
    let empty = FrozenIntBag::<u32>::new();
    let result = catch_unwind(AssertUnwindSafe(|| empty.count_batch(&[1], &mut counts)));
    assert!(result.is_err());
    assert_eq!(counts, [42, 42]);
}

#[test]
fn snapshot_value_and_thread_safety_markers() {
    fn snapshot<T: SnapshotValue>() {}
    fn send_sync<T: Send + Sync>() {}
    snapshot::<FrozenIntBag<u32>>();
    snapshot::<FrozenIntBag<i64>>();
    send_sync::<FrozenIntBag<u64>>();

    let bag = build(&[(-3_i64, 2), (i64::MAX, 1), (-3, 1)], FORCED[2].0);
    let moved = std::thread::spawn(move || (bag.count(&-3), bag.total_count()))
        .join()
        .expect("the reader thread finishes");
    assert_eq!(moved, (3, 4));
}

fn counts_strategy() -> impl Strategy<Value = Vec<(u32, u64)>> {
    prop::collection::vec(
        (
            prop_oneof![0_u32..300, 0x0001_0000_u32..0x0001_0200],
            prop_oneof![
                4 => 0_u64..4,
                1 => prop::sample::select(vec![255_u64, 256, 257, 65_535, 65_536, 65_537]),
                1 => 0_u64..(1 << 34),
            ],
        ),
        0..200,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn forced_layouts_and_auto_match_the_oracle(
        input in counts_strategy(),
        probes in prop::collection::vec(0_u32..0x0001_0400, 0..80),
    ) {
        let expected = oracle(&input);
        let mut all_probes = probes.clone();
        all_probes.extend(input.iter().map(|entry| entry.0).take(80));
        let reference = build(&input, IntRankedPolicy::auto());
        assert_matches(&reference, &expected, &all_probes);
        for (policy, rank, _) in FORCED {
            let bag = build(&input, policy);
            if !expected.is_empty() {
                prop_assert_eq!(bag.rank_repr(), rank);
            }
            assert_matches(&bag, &expected, &all_probes);
            prop_assert_eq!(&bag, &reference);
            prop_assert_eq!(hash_of(&bag), hash_of(&reference));
            prop_assert!(bag.shares_storage_with(&bag.support()));
        }
    }

    #[test]
    fn operations_match_the_oracle_and_the_bag_laws(
        left in counts_strategy(),
        right in counts_strategy(),
    ) {
        let (left_counts, right_counts) = (oracle(&left), oracle(&right));
        let a = build(&left, IntRankedPolicy::sorted());
        let b = build(&right, IntRankedPolicy::chunked());
        let probes: Vec<u32> = left_counts.keys().chain(right_counts.keys()).copied().collect();
        for (name, operation, apply) in operations::<u32>() {
            let expected = oracle_op(&left_counts, &right_counts, apply).expect("small counts");
            let bag = operation(&a, &b).expect("small counts");
            assert_matches(&bag, &expected, &probes);
            if name != "difference" {
                prop_assert_eq!(&operation(&b, &a).expect("small counts"), &bag, "{} commutes", name);
            }
        }

        let sum = a.sum(&b).unwrap();
        let max = a.max_union(&b).unwrap();
        let min = a.intersection(&b).unwrap();
        let both = a.total_count() + b.total_count();
        prop_assert_eq!(sum.total_count(), both);
        prop_assert_eq!(min.total_count() + max.total_count(), both);
        prop_assert_eq!(
            a.absolute_difference(&b).unwrap(),
            a.difference(&b).unwrap().sum(&b.difference(&a).unwrap()).unwrap()
        );
        prop_assert_eq!(min.sum(&a.difference(&b).unwrap()).unwrap(), a.clone());
        prop_assert_eq!(a.difference(&a).unwrap(), FrozenIntBag::new());
        prop_assert_eq!(a.intersection(&a).unwrap(), a.clone());
        prop_assert_eq!(a.max_union(&a).unwrap(), a.clone());

        // The support of a result is the matching set operation on the supports.
        let (left_keys, right_keys) = (a.support(), b.support());
        prop_assert_eq!(sum.support(), left_keys.union(&right_keys));
        prop_assert_eq!(max.support(), left_keys.union(&right_keys));
        prop_assert_eq!(min.support(), left_keys.intersection(&right_keys));
    }

    #[test]
    fn order_matches_the_oracle_order(
        left in prop::collection::vec((0_u32..10, 0_u64..3), 0..8),
        right in prop::collection::vec((0_u32..10, 0_u64..3), 0..8),
    ) {
        let expected = oracle(&left).cmp(&oracle(&right));
        let a = build(&left, IntRankedPolicy::sorted());
        let b = build(&right, IntRankedPolicy::chunked());
        prop_assert_eq!(a.cmp(&b), expected);
        prop_assert_eq!(a == b, expected == Ordering::Equal);
        prop_assert_eq!(b.cmp(&a), expected.reverse());
    }
}
