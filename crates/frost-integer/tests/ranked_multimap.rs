//! Encoded integer multimaps (T32): parity with grouping oracles in every
//! rank layout, the CSR shape, sequence and set fiber semantics, `Rejected`
//! recovery with zero early drops, relational composition against a
//! nested-loop join, and the zero-copy key-set handoff.
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

// The package under test, under the name its users import.
extern crate frost_integer as frost;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost::domain::{Domain, WordCodec};
use frost::integer::{
    FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap, IntKey, IntRankRepr, IntRankedKeys,
    IntRankedPolicy, IntSetError, IntSetPolicy, IntSetRepr,
};
use frost::read::{BatchMultimapSliceRef, MultimapSliceRef};
use frost::{Rejected, SnapshotValue};
use frost_stored::family::{FrozenOrderedMultimap, FrozenOrderedSetMultimap};
use frost_test_support::trackers::{DropTracked, DropTracker};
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

const POLICIES: [IntRankedPolicy; 4] = [
    IntRankedPolicy::auto(),
    IntRankedPolicy::sorted(),
    IntRankedPolicy::dense(),
    IntRankedPolicy::chunked(),
];

type Groups<K, V> = BTreeMap<K, Vec<V>>;

/// Sequence oracle: the values of a key in input order, duplicates kept.
fn sequence_oracle<K: Ord + Copy, V: Clone>(entries: &[(K, V)]) -> Groups<K, V> {
    let mut groups = Groups::new();
    for (key, value) in entries {
        groups.entry(*key).or_default().push(value.clone());
    }
    groups
}

/// Set oracle: the distinct values of a key in ascending order.
fn set_oracle<K: Ord + Copy, V: Ord + Clone>(entries: &[(K, V)]) -> Groups<K, V> {
    let mut groups: BTreeMap<K, BTreeSet<V>> = BTreeMap::new();
    for (key, value) in entries {
        groups.entry(*key).or_default().insert(value.clone());
    }
    groups
        .into_iter()
        .map(|(key, values)| (key, values.into_iter().collect()))
        .collect()
}

/// Nested-loop relational join: `a` relates to `c` when some `b` has
/// `(a, b)` on the left and `(b, c)` on the right.
fn join_oracle<A, B, C>(left: &[(A, B)], right: &[(B, C)]) -> Groups<A, C>
where
    A: Ord + Copy,
    B: PartialEq,
    C: Ord + Clone,
{
    let mut pairs = Vec::new();
    for (a, b) in left {
        for (middle, c) in right {
            if b == middle {
                pairs.push((*a, c.clone()));
            }
        }
    }
    set_oracle(&pairs)
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn sequence<K, V>(entries: &[(K, V)], policy: IntRankedPolicy) -> FrozenIntMultimap<K, V>
where
    K: IntKey + Debug,
    V: Clone + Debug,
{
    FrozenIntMultimap::try_from_entries_with_policy(entries.to_vec(), policy)
        .expect("entries fit the policy")
}

fn set<K, V>(entries: &[(K, V)], policy: IntRankedPolicy) -> FrozenIntSetMultimap<K, V>
where
    K: IntKey + Debug,
    V: Ord + Clone + Debug,
{
    FrozenIntSetMultimap::try_from_entries_with_policy(entries.to_vec(), policy)
        .expect("entries fit the policy")
}

/// Check the CSR shape and every read path of a multimap of either type
/// against its oracle.
macro_rules! assert_matches {
    ($map:expr, $expected:expr, $probes:expr) => {{
        let map = &$map;
        let expected = &$expected;
        let probes: &[_] = $probes;
        let total: usize = expected.values().map(Vec::len).sum();
        assert_eq!(map.distinct_keys_len(), expected.len());
        assert_eq!(map.total_values_len(), total);
        assert_eq!(map.is_empty(), expected.is_empty());

        // CSR shape: one offset more than keys, strictly ascending from
        // zero to the value count, so no stored fiber is empty.
        let offsets = map.offsets();
        assert_eq!(offsets.len(), expected.len() + 1);
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[offsets.len() - 1], total);
        assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(map.values().len(), total);
        assert!(map.values().iter().eq(expected.values().flatten()));

        assert_eq!(map.iter().len(), expected.len());
        assert!(
            map.iter().eq(expected
                .iter()
                .map(|(key, values)| (*key, values.as_slice())))
        );
        assert!(map.into_iter().eq(map.iter()));
        assert!(map.keys().eq(expected.keys().copied()));
        assert!(map.keys_set().iter().eq(expected.keys().copied()));
        for (rank, (key, values)) in expected.iter().enumerate() {
            assert_eq!(map.get_values(key), values.as_slice(), "values of {key:?}");
            assert_eq!(MultimapSliceRef::get_values(map, key), values.as_slice());
            assert!(map.contains_key(key));
            assert_eq!(map.ranked_keys().rank(key), Some(rank));
        }

        let want: Vec<&[_]> = probes
            .iter()
            .map(|probe| expected.get(probe).map_or(&[][..], Vec::as_slice))
            .collect();
        for (probe, values) in probes.iter().zip(&want) {
            assert_eq!(map.get_values(probe), *values, "probe {probe:?}");
            assert_eq!(map.contains_key(probe), !values.is_empty());
        }
        let mut out = vec![&[][..]; probes.len()];
        map.get_values_batch(probes, &mut out);
        assert_eq!(out, want);
        let mut out = vec![&[][..]; probes.len()];
        BatchMultimapSliceRef::get_values_batch(map, probes, &mut out);
        assert_eq!(out, want);
        let borrowed: Vec<_> = probes.iter().collect();
        let mut out = vec![&[][..]; probes.len()];
        map.get_values_ref_batch(&borrowed, &mut out);
        assert_eq!(out, want);
        let mut visited = Vec::new();
        map.get_values_each(probes, |index, values| visited.push((index, values)));
        assert_eq!(
            visited,
            want.iter().copied().enumerate().collect::<Vec<_>>()
        );
    }};
}

/// Members, their neighbours and both ends of the `u32` domain.
fn probes_for<V>(entries: &[(u32, V)]) -> Vec<u32> {
    let mut probes = vec![0, 1, u32::MAX];
    for (key, _) in entries.iter().step_by(3) {
        probes.extend([*key, key.wrapping_add(1), key.wrapping_sub(1)]);
    }
    probes
}

#[test]
fn every_forced_layout_matches_the_grouping_oracles() {
    // Dense superblock edges, array, bitmap and full chunks; fibers of one
    // and of many values, unordered and with repeats.
    let mut entries: Vec<(u32, u16)> = (0..2_000_u16).map(|i| (u32::from(i) * 3, i % 7)).collect();
    entries.extend((0x0001_0000..0x0001_0000 + 5_000).map(|key| (key, 2)));
    entries.extend((0x0003_0000..0x0004_0000).map(|key| (key, 3)));
    entries.extend((0..40_u16).map(|i| (513, 40 - i % 9)));
    entries.extend([(0, 9), (0, 0), (0, 9), (511, 5), (512, 6), (3, 1), (3, 1)]);
    let probes = probes_for(&entries);
    assert!(probes.len() > 128, "several rank blocks");
    let (as_sequence, as_set) = (sequence_oracle(&entries), set_oracle(&entries));
    assert_eq!(as_sequence[&0], [0, 9, 0, 9]);
    assert_eq!(as_set[&0], [0, 9]);
    for (policy, rank, repr) in FORCED {
        let multimap = sequence(&entries, policy);
        assert_eq!(multimap.rank_repr(), rank);
        assert_eq!(multimap.representation(), repr);
        assert_eq!(multimap.limits(), policy.limits());
        assert_matches!(multimap, as_sequence, &probes);

        let relation = set(&entries, policy);
        assert_eq!(relation.rank_repr(), rank);
        assert_eq!(relation.representation(), repr);
        assert_matches!(relation, as_set, &probes);
    }
    assert_matches!(
        FrozenIntMultimap::try_from_entries(entries.clone()).unwrap(),
        as_sequence,
        &probes
    );
    assert_matches!(
        FrozenIntSetMultimap::try_from_entries(entries).unwrap(),
        as_set,
        &probes
    );
}

#[test]
fn sequence_fibers_keep_order_and_duplicates_and_set_fibers_do_not() {
    let entries = [(7_u32, 2), (7, 1), (7, 2)];
    for policy in POLICIES {
        let multimap = sequence(&entries, policy);
        assert_eq!(multimap.get_values(&7), &[2, 1, 2]);
        assert_eq!(
            (multimap.distinct_keys_len(), multimap.total_values_len()),
            (1, 3)
        );
        assert_eq!(format!("{multimap:?}"), "{7: [2, 1, 2]}");

        let relation = set(&entries, policy);
        assert_eq!(relation.get_values(&7), &[1, 2]);
        assert_eq!(
            (relation.distinct_keys_len(), relation.total_values_len()),
            (1, 2)
        );
        assert_eq!(format!("{relation:?}"), "{7: [1, 2]}");
        assert!(relation.contains_entry(&7, &1) && relation.contains_entry(&7, &2));
        assert!(!relation.contains_entry(&7, &3) && !relation.contains_entry(&8, &1));

        // An absent key gives the empty slice in both.
        assert_eq!(multimap.get_values(&8), &[] as &[i32]);
        assert_eq!(relation.get_values(&6), &[] as &[i32]);
    }
}

#[test]
fn csr_shape_for_empty_singleton_and_domain_edges() {
    let empty = FrozenIntMultimap::<u32, String>::new();
    assert_eq!(empty.offsets(), &[0]);
    assert_matches!(empty, Groups::new(), &[0, 7, u32::MAX]);
    assert_eq!(empty, FrozenIntMultimap::default());
    assert_eq!(
        empty,
        FrozenIntMultimap::try_from_entries(Vec::new()).unwrap()
    );
    assert_eq!(empty.keys_set(), FrozenIntSet::new());
    assert_eq!(format!("{empty:?}"), "{}");

    let empty_set = FrozenIntSetMultimap::<u32, String>::new();
    assert_eq!(empty_set.offsets(), &[0]);
    assert_matches!(empty_set, Groups::new(), &[0, 7, u32::MAX]);
    assert_eq!(empty_set, FrozenIntSetMultimap::default());
    assert_eq!(
        empty_set,
        FrozenIntSetMultimap::try_from_entries(Vec::new()).unwrap()
    );
    assert!(!empty_set.contains_entry(&0, &String::new()));

    for (policy, rank, _) in FORCED {
        let single = [(u32::MAX, "top")];
        let multimap = sequence(&single, policy);
        assert_eq!(multimap.rank_repr(), rank);
        assert_eq!(multimap.offsets(), &[0, 1]);
        assert_matches!(
            multimap,
            sequence_oracle(&single),
            &[0, u32::MAX - 1, u32::MAX]
        );
        let relation = set(&single, policy);
        assert_eq!(relation.offsets(), &[0, 1]);
        assert_matches!(relation, set_oracle(&single), &[0, u32::MAX - 1, u32::MAX]);
    }

    // Signed keys keep their numeric order through the codec.
    let signed = [
        (5_i64, 'e'),
        (i64::MIN, 'b'),
        (-1, 'c'),
        (i64::MIN, 'a'),
        (i64::MAX, 'z'),
    ];
    for (policy, _, _) in [FORCED[0], FORCED[2]] {
        let probes = [i64::MIN, -2, -1, 0, 5, i64::MAX];
        assert_matches!(sequence(&signed, policy), sequence_oracle(&signed), &probes);
        assert_matches!(set(&signed, policy), set_oracle(&signed), &probes);
    }
    let rejected = FrozenIntMultimap::try_from_entries_with_policy(signed.to_vec(), FORCED[1].0)
        .expect_err("the dense window is too wide");
    assert!(matches!(
        rejected.error,
        IntSetError::DenseBudgetExceeded { .. }
    ));
    assert_eq!(rejected.into_input(), signed);
}

#[test]
fn batch_lookups_cover_empty_partial_full_and_multi_block_batches() {
    let entries: Vec<(u32, u16)> = (0..600_u16).map(|i| (u32::from(i % 300) * 2, i)).collect();
    let (as_sequence, as_set) = (sequence_oracle(&entries), set_oracle(&entries));
    for (policy, _, _) in FORCED {
        let multimap = sequence(&entries, policy);
        let relation = set(&entries, policy);
        for len in [0_u32, 1, 63, 64, 65, 128, 129, 200] {
            // Alternate hits and misses, and repeat a query.
            let probes: Vec<u32> = (0..len).map(|i| if i % 3 == 2 { 8 } else { i }).collect();
            assert_matches!(multimap, as_sequence, &probes);
            assert_matches!(relation, as_set, &probes);
        }
    }
}

#[test]
fn batch_length_mismatch_panics_before_writing() {
    let multimap = sequence(&[(1_u32, 'a'), (2, 'b')], IntRankedPolicy::auto());
    let relation = set(&[(1_u32, 'a'), (2, 'b')], IntRankedPolicy::auto());
    let sentinel: &[char] = &['z'];
    let mut out = [sentinel; 2];
    let result = catch_unwind(AssertUnwindSafe(|| {
        multimap.get_values_batch(&[1, 2, 3], &mut out);
    }));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);
    let result = catch_unwind(AssertUnwindSafe(|| {
        BatchMultimapSliceRef::get_values_batch(&multimap, &[1, 2, 3], &mut out);
    }));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);
    let result = catch_unwind(AssertUnwindSafe(|| {
        relation.get_values_batch(&[1], &mut out);
    }));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);

    // The check also runs on an empty multimap.
    let empty = FrozenIntSetMultimap::<u32, char>::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        BatchMultimapSliceRef::get_values_batch(&empty, &[1], &mut out);
    }));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);
}

#[test]
fn keys_set_shares_storage_and_holds_no_rank_bytes() {
    let entries: Vec<(u32, u32)> = (0..6_000).map(|i| ((i % 3_000) * 7, i)).collect();
    let keys: Vec<u32> = (0..3_000).map(|i| i * 7).collect();
    for (policy, _, repr) in FORCED {
        let multimap = sequence(&entries, policy);
        let first = multimap.keys_set();
        let second = multimap.keys_set();
        assert!(first.shares_storage_with(&second));
        assert!(multimap.shares_storage_with(&first));
        assert!(multimap.ranked_keys().shares_storage_with(&first));
        assert_eq!(first.representation(), repr);
        assert_eq!(first.limits(), multimap.limits());
        assert_eq!(first.iter().collect::<Vec<_>>(), keys);
        assert_eq!(
            first.payload_bytes(),
            multimap.ranked_keys().payload_bytes()
        );
        let clone = multimap.clone();
        assert!(clone.shares_storage_with(&first));
        assert_eq!(clone, multimap);

        let relation = set(&entries, policy);
        let projected = relation.keys_set();
        assert!(relation.shares_storage_with(&projected));
        assert!(!relation.shares_storage_with(&first), "separate builds");
        assert_eq!(projected, first);
        assert!(relation.clone().shares_storage_with(&projected));
    }
    let unrelated =
        FrozenIntSet::try_from_iter(keys.iter().copied(), IntSetPolicy::sorted()).unwrap();
    assert!(!sequence(&entries, IntRankedPolicy::sorted()).shares_storage_with(&unrelated));
}

#[test]
fn equality_and_hash_do_not_depend_on_the_layout() {
    let entries: Vec<(u32, u16)> = (0..900_u16)
        .map(|i| (u32::from(i % 300) * 5, i % 4))
        .collect();
    let sequences: Vec<_> = FORCED
        .iter()
        .map(|(policy, _, _)| sequence(&entries, *policy))
        .collect();
    let relations: Vec<_> = FORCED
        .iter()
        .map(|(policy, _, _)| set(&entries, *policy))
        .collect();
    for index in 0..FORCED.len() {
        assert_eq!(sequences[index], sequences[0]);
        assert_eq!(hash_of(&sequences[index]), hash_of(&sequences[0]));
        assert_eq!(relations[index], relations[0]);
        assert_eq!(hash_of(&relations[index]), hash_of(&relations[0]));
    }

    // Equality is over the `(key, fiber)` sequence: the same values under
    // other keys, or in another fiber order, differ.
    let base = sequence(
        &[(1_u32, 'a'), (1, 'b'), (2, 'c')],
        IntRankedPolicy::sorted(),
    );
    for other in [
        vec![(1_u32, 'a'), (2, 'b'), (2, 'c')],
        vec![(1, 'b'), (1, 'a'), (2, 'c')],
        vec![(1, 'a'), (1, 'b'), (3, 'c')],
        vec![(1, 'a'), (1, 'b')],
        vec![],
    ] {
        assert_ne!(
            base,
            sequence(&other, IntRankedPolicy::chunked()),
            "{other:?}"
        );
    }
    assert_eq!(
        base,
        sequence(
            &[(2_u32, 'c'), (1, 'a'), (1, 'b')],
            IntRankedPolicy::chunked()
        )
    );
    // A set multimap ignores the input order and the repeats of a fiber.
    assert_eq!(
        set(
            &[(1_u32, 'b'), (2, 'c'), (1, 'a'), (1, 'b')],
            IntRankedPolicy::sorted()
        ),
        set(
            &[(2_u32, 'c'), (1, 'a'), (1, 'b')],
            IntRankedPolicy::chunked()
        )
    );
}

// ---------------------------------------------------------------------------
// Codec failures, ownership and fiber normalization.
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

/// A tracked entry: a key and its input index. The value is not `Clone`.
type Entry<K> = (K, DropTracked<usize>);

fn tracked<K: Copy>(tracker: &DropTracker, keys: &[K]) -> Vec<Entry<K>> {
    keys.iter()
        .enumerate()
        .map(|(index, &key)| (key, tracker.track(index)))
        .collect()
}

/// Build both multimap types from tracked entries and require each rejection
/// to return the original allocation with every entry live.
fn assert_rejected_intact<K>(keys: &[K], policy: IntRankedPolicy, expected: &IntSetError)
where
    K: IntKey + Debug,
{
    fn check<K: IntKey + Debug, T: Debug>(
        keys: &[K],
        expected: &IntSetError,
        build: impl FnOnce(Vec<Entry<K>>) -> Result<T, Rejected<Vec<Entry<K>>, IntSetError>>,
    ) {
        let tracker = DropTracker::default();
        let entries = tracked(&tracker, keys);
        let pointer = entries.as_ptr();
        let rejected = build(entries).expect_err("the input is rejected");
        assert_eq!(&rejected.error, expected);
        tracker.assert_counts(keys.len(), 0);
        let input = rejected.into_input();
        assert_eq!(
            input.as_ptr(),
            pointer,
            "the original allocation is returned"
        );
        assert_eq!(input.len(), keys.len());
        for (index, (key, value)) in input.iter().enumerate() {
            assert_eq!(key, &keys[index]);
            assert_eq!(*value.value(), index);
        }
        drop(input);
        tracker.assert_all_dropped(keys.len());
    }

    check(keys, expected, |entries| {
        FrozenIntMultimap::try_from_entries_with_policy(entries, policy)
    });
    check(keys, expected, |entries| {
        FrozenIntSetMultimap::try_from_entries_with_policy(entries, policy)
    });
}

#[test]
fn codec_rejections_return_non_clone_entries_with_zero_drops() {
    for policy in POLICIES {
        assert_rejected_intact(
            &[EvenOnly(4), EvenOnly(2), EvenOnly(7), EvenOnly(9)],
            policy,
            &IntSetError::InvalidCode { index: 2 },
        );
        assert_rejected_intact(
            &[Lossy(2), Lossy(5), Lossy(4)],
            policy,
            &IntSetError::CodecRoundTrip { index: 1 },
        );
        assert_rejected_intact(
            &[Reversed(1), Reversed(1), Reversed(3)],
            policy,
            &IntSetError::NonMonotonicEncoding { index: 1 },
        );
    }
}

#[test]
fn budget_rejection_returns_non_clone_entries_with_zero_drops() {
    let keys: Vec<u32> = (0..1_000).map(|i| (i % 500) * 1_000).collect();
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
    assert_rejected_intact(
        &keys,
        IntRankedPolicy::auto().with_total_budget(10),
        &IntSetError::BudgetExceeded {
            required_bytes: cheapest,
            max_bytes: 10,
        },
    );
}

#[test]
fn sequence_multimap_keeps_every_non_clone_value() {
    for (policy, _, _) in FORCED {
        let tracker = DropTracker::default();
        let keys = [5_u32, 1, 5, 3, 1, 5];
        let multimap =
            FrozenIntMultimap::try_from_entries_with_policy(tracked(&tracker, &keys), policy)
                .expect("the entries are valid");
        tracker.assert_counts(6, 0);
        assert_eq!(multimap.offsets(), &[0, 2, 3, 6]);
        let order: Vec<usize> = multimap
            .values()
            .iter()
            .map(|value| *value.value())
            .collect();
        assert_eq!(order, [1, 4, 3, 0, 2, 5]);
        drop(multimap);
        tracker.assert_all_dropped(6);
    }
}

/// Ordered by `rank` alone, so equal values stay distinguishable by `tag`.
#[derive(Debug)]
struct Tagged {
    rank: u8,
    tag: DropTracked<usize>,
}
impl PartialEq for Tagged {
    fn eq(&self, other: &Self) -> bool {
        self.rank == other.rank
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
        self.rank.cmp(&other.rank)
    }
}

fn tagged(tracker: &DropTracker, entries: &[(u32, u8)]) -> Vec<(u32, Tagged)> {
    entries
        .iter()
        .enumerate()
        .map(|(index, &(key, rank))| {
            let tag = tracker.track(index);
            (key, Tagged { rank, tag })
        })
        .collect()
}

#[test]
fn set_fibers_keep_the_first_of_equal_values_and_drop_the_rest_at_commit() {
    for (policy, _, _) in FORCED {
        let tracker = DropTracker::default();
        let entries = [
            (5_u32, 2),
            (9, 7),
            (5, 1),
            (5, 2),
            (5, 1),
            (9, 7),
            (5, 3),
            (2, 4),
        ];
        let relation =
            FrozenIntSetMultimap::try_from_entries_with_policy(tagged(&tracker, &entries), policy)
                .expect("the entries are valid");
        // Three repeats (inputs 3, 4 and 5) were dropped; five values live.
        tracker.assert_counts(5, 3);
        assert_eq!(relation.offsets(), &[0, 1, 4, 5]);
        let kept = |key: u32| -> Vec<(u8, usize)> {
            relation
                .get_values(&key)
                .iter()
                .map(|value| (value.rank, *value.tag.value()))
                .collect()
        };
        assert_eq!(kept(2), [(4, 7)]);
        assert_eq!(kept(5), [(1, 2), (2, 0), (3, 6)]);
        assert_eq!(kept(9), [(7, 1)]);
        drop(relation);
        tracker.assert_all_dropped(8);

        // Without a repeat, every value is kept and only sorted.
        let tracker = DropTracker::default();
        let entries = [(5_u32, 3), (9, 7), (5, 1), (5, 2)];
        let relation =
            FrozenIntSetMultimap::try_from_entries_with_policy(tagged(&tracker, &entries), policy)
                .expect("the entries are valid");
        tracker.assert_counts(4, 0);
        let ranks: Vec<u8> = relation.values().iter().map(|value| value.rank).collect();
        assert_eq!(ranks, [1, 2, 3, 7]);
        drop(relation);
        tracker.assert_all_dropped(4);
    }
}

#[test]
fn value_comparison_panic_drops_each_value_once() {
    /// Panics when the marked value is compared.
    #[derive(Debug, PartialEq, Eq)]
    struct Fragile(DropTracked<u8>);
    impl PartialOrd for Fragile {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for Fragile {
        fn cmp(&self, other: &Self) -> Ordering {
            let (left, right) = (*self.0.value(), *other.0.value());
            assert!(left != 13 && right != 13, "the value refuses comparison");
            left.cmp(&right)
        }
    }

    let tracker = DropTracker::default();
    let entries: Vec<(u32, Fragile)> = [(1_u32, 4_u8), (2, 9), (2, 13), (2, 9), (1, 4)]
        .into_iter()
        .map(|(key, value)| (key, Fragile(tracker.track(value))))
        .collect();
    let result = catch_unwind(AssertUnwindSafe(|| {
        FrozenIntSetMultimap::try_from_entries(entries).map(|relation| relation.total_values_len())
    }));
    assert!(result.is_err());
    tracker.assert_all_dropped(5);
}

// ---------------------------------------------------------------------------
// Relational composition.
// ---------------------------------------------------------------------------

/// Compose `left` with `right` in every pair of layouts, and with right
/// operands of other kinds, and compare each result with the join oracle.
fn assert_compose(left: &[(u32, u16)], right: &[(u16, char)]) {
    let expected = join_oracle(left, right);
    let mut probes: Vec<u32> = left.iter().map(|entry| entry.0).collect();
    probes.extend([0, 1, u32::MAX]);
    for (left_policy, _, _) in FORCED {
        let r = set(left, left_policy);
        for (right_policy, _, _) in FORCED {
            let composed = r.compose(&set(right, right_policy));
            assert_matches!(composed, expected, &probes);
            // Each fiber is strictly ascending.
            for (_, values) in &composed {
                assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
            }
            assert_eq!(composed.limits(), r.limits());
            assert_eq!(
                composed,
                FrozenIntSetMultimap::try_from_entries(
                    expected
                        .iter()
                        .flat_map(|(key, values)| values.iter().map(|value| (*key, *value)))
                        .collect()
                )
                .unwrap()
            );
            // A sequence fiber on the right is read as its set of values.
            assert_eq!(r.compose(&sequence(right, right_policy)), composed);
        }
        // Right operands of the ordinary ordered family.
        let stored_set: FrozenOrderedSetMultimap<u16, char> = right.iter().copied().collect();
        assert_matches!(r.compose(&stored_set), expected, &probes);
        let stored_sequence: FrozenOrderedMultimap<u16, char> = right.iter().copied().collect();
        assert_matches!(r.compose(&stored_sequence), expected, &probes);
        // Through a trait object.
        let dynamic: &dyn MultimapSliceRef<u16, Value = char> = &stored_set;
        assert_matches!(r.compose(dynamic), expected, &probes);
    }
}

#[test]
fn compose_matches_the_relational_join() {
    // Diamond: 1 reaches 'x' through 10 and through 20; one 'x' results.
    assert_compose(
        &[(1, 10), (1, 20), (2, 30)],
        &[(10, 'x'), (20, 'x'), (20, 'y')],
    );
    // Unmatched keys: 2 relates only to 30, which relates to nothing; 4
    // relates to one matched and one unmatched middle value.
    assert_compose(
        &[(1, 10), (2, 30), (3, 10), (4, 10), (4, 99), (5, 40)],
        &[(10, 'b'), (10, 'a'), (40, 'c'), (50, 'z')],
    );
    // No middle value matches: the result is empty.
    assert_compose(&[(1, 10), (2, 20)], &[(30, 'a'), (40, 'b')]);
    // Empty operands on either side, and on both.
    assert_compose(&[], &[(10, 'x')]);
    assert_compose(&[(1, 10)], &[]);
    assert_compose(&[], &[]);
    // Wide fan-out and fan-in across chunk kinds.
    let left: Vec<(u32, u16)> = (0..400_u16)
        .flat_map(|i| {
            [
                (u32::from(i) * 200, i % 50),
                (u32::from(i) * 200, (i + 7) % 50),
            ]
        })
        .collect();
    let right: Vec<(u16, char)> = (0..45_u16)
        .flat_map(|i| {
            let first = char::from(b'a' + u8::try_from(i % 6).unwrap());
            let second = char::from(b'a' + u8::try_from(i % 4).unwrap());
            [(i, first), (i, second)]
        })
        .collect();
    assert_compose(&left, &right);
}

#[test]
fn compose_changes_the_value_type_and_chains() {
    // A relation into owned strings, then onward into integers.
    let r = set(
        &[(1_u32, 10_u16), (1, 20), (2, 20), (3, 30)],
        IntRankedPolicy::auto(),
    );
    let s = set(
        &[
            (10_u16, String::from("x")),
            (20, String::from("x")),
            (20, String::from("y")),
        ],
        IntRankedPolicy::auto(),
    );
    let rs: FrozenIntSetMultimap<u32, String> = r.compose(&s);
    assert_eq!(rs.get_values(&1), ["x", "y"]);
    assert_eq!(rs.get_values(&2), ["x", "y"]);
    assert!(!rs.contains_key(&3));
    assert_eq!(rs.offsets(), &[0, 2, 4]);

    let t: FrozenOrderedSetMultimap<String, i64> = [
        (String::from("y"), -4),
        (String::from("x"), 9),
        (String::from("q"), 1),
    ]
    .into_iter()
    .collect();
    let rst = rs.compose(&t);
    assert_eq!(rst.get_values(&1), &[-4, 9]);
    // Composition is associative: (r ; s) ; t equals r ; (s ; t).
    let st = s.compose(&t);
    assert_eq!(r.compose(&st), rst);
    // The operands are unchanged.
    assert_eq!(r.total_values_len(), 4);
    assert_eq!(s.total_values_len(), 3);
}

#[test]
fn snapshot_value_and_thread_safety_markers() {
    fn snapshot<T: SnapshotValue>() {}
    fn send_sync<T: Send + Sync>() {}
    snapshot::<FrozenIntMultimap<u32, String>>();
    snapshot::<FrozenIntSetMultimap<i64, DropTracked<usize>>>();
    send_sync::<FrozenIntMultimap<u64, Vec<u8>>>();
    send_sync::<FrozenIntSetMultimap<u64, String>>();

    let relation = set(
        &[(3_u32, String::from("c")), (3, String::from("a"))],
        FORCED[2].0,
    );
    let moved = std::thread::spawn(move || relation.get_values(&3).to_vec())
        .join()
        .expect("the reader thread finishes");
    assert_eq!(moved, ["a", "c"]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn forced_layouts_and_auto_match_the_oracles(
        entries in prop::collection::vec(
            (
                prop_oneof![0_u32..60, 0x0001_0000_u32..0x0001_0040, any::<u32>()],
                0_u8..6,
            ),
            0..300,
        ),
        probes in prop::collection::vec(any::<u32>(), 0..80),
    ) {
        let (as_sequence, as_set) = (sequence_oracle(&entries), set_oracle(&entries));
        let mut all_probes = probes.clone();
        all_probes.extend(entries.iter().map(|entry| entry.0).take(80));
        let mut reference: Option<(FrozenIntMultimap<u32, u8>, FrozenIntSetMultimap<u32, u8>)> = None;
        for policy in POLICIES {
            let multimap = match FrozenIntMultimap::try_from_entries_with_policy(entries.clone(), policy) {
                Ok(multimap) => multimap,
                // A wide dense window exceeds the default 8 MiB dense budget.
                Err(rejected) => {
                    prop_assert_eq!(policy, IntRankedPolicy::dense());
                    prop_assert_eq!(rejected.into_input(), entries.clone());
                    continue;
                }
            };
            let relation = set(&entries, policy);
            assert_matches!(multimap, as_sequence, &all_probes);
            assert_matches!(relation, as_set, &all_probes);
            for (key, values) in &as_set {
                for value in 0_u8..6 {
                    prop_assert_eq!(relation.contains_entry(key, &value), values.contains(&value));
                }
            }
            prop_assert!(multimap.shares_storage_with(&multimap.keys_set()));
            match &reference {
                None => reference = Some((multimap, relation)),
                Some((first_sequence, first_set)) => {
                    prop_assert_eq!(first_sequence, &multimap);
                    prop_assert_eq!(hash_of(first_sequence), hash_of(&multimap));
                    prop_assert_eq!(first_set, &relation);
                    prop_assert_eq!(hash_of(first_set), hash_of(&relation));
                }
            }
        }
    }

    #[test]
    fn compose_matches_the_nested_loop_join(
        left in prop::collection::vec((0_u32..40, 0_u16..12), 0..80),
        right in prop::collection::vec((0_u16..16, prop::sample::select(vec!['a', 'b', 'c', 'd'])), 0..40),
    ) {
        assert_compose(&left, &right);
    }
}
