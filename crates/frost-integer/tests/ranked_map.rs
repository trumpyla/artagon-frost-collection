//! Encoded integer map (T31): parity with a last-wins `BTreeMap` oracle in
//! every rank layout, scalar and batch lookups, `Rejected` recovery with zero
//! early drops, the zero-copy key-set handoff, and layout-independent
//! equality, order and hash.
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

// The package under test, under the name its users import.
extern crate frost_integer as frost;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost::domain::{Domain, WordCodec};
use frost::integer::{
    FrozenIntMap, FrozenIntSet, IntKey, IntRankRepr, IntRankedKeys, IntRankedPolicy, IntSetError,
    IntSetPolicy, IntSetRepr,
};
use frost::read::{BatchValueRef, Len, ValueRef};
use frost::{Rejected, SnapshotValue};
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

/// Last-wins oracle.
fn oracle<K: Ord + Copy, V: Clone>(entries: &[(K, V)]) -> BTreeMap<K, V> {
    entries.iter().cloned().collect()
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn build<K, V>(entries: &[(K, V)], policy: IntRankedPolicy) -> FrozenIntMap<K, V>
where
    K: IntKey + Debug,
    V: Clone + Debug,
{
    FrozenIntMap::try_from_entries_with_policy(entries.to_vec(), policy)
        .expect("entries fit the policy")
}

/// Check every read path of `map` against the oracle.
fn assert_matches<K, V>(map: &FrozenIntMap<K, V>, expected: &BTreeMap<K, V>, probes: &[K])
where
    K: IntKey + Debug,
    V: Debug + PartialEq,
{
    assert_eq!(map.len(), expected.len());
    assert_eq!(Len::len(map), expected.len());
    assert_eq!(map.is_empty(), expected.is_empty());
    assert_eq!(map.iter().len(), expected.len());
    assert!(
        map.iter()
            .eq(expected.iter().map(|(key, value)| (*key, value)))
    );
    assert!(map.into_iter().eq(map.iter()));
    assert!(map.keys().eq(expected.keys().copied()));
    assert!(map.values().eq(expected.values()));
    assert_eq!(map.ranked_keys().len(), expected.len());
    for (rank, (key, value)) in expected.iter().enumerate() {
        assert_eq!(map.get(key), Some(value), "value of {key:?}");
        assert_eq!(map.get_ref(key), Some(value));
        assert!(map.contains_key(key));
        assert_eq!(map.ranked_keys().rank(key), Some(rank));
    }

    let want: Vec<Option<&V>> = probes.iter().map(|probe| expected.get(probe)).collect();
    for (probe, value) in probes.iter().zip(&want) {
        assert_eq!(map.get(probe), *value, "probe {probe:?}");
        assert_eq!(map.contains_key(probe), value.is_some());
    }
    let mut out = vec![None; probes.len()];
    map.get_batch(probes, &mut out);
    assert_eq!(out, want);
    let mut out = vec![None; probes.len()];
    BatchValueRef::get_batch(map, probes, &mut out);
    assert_eq!(out, want);
    let borrowed: Vec<&K> = probes.iter().collect();
    let mut out = vec![None; probes.len()];
    map.get_ref_batch(&borrowed, &mut out);
    assert_eq!(out, want);
    let mut visited = Vec::new();
    map.get_each(probes, |index, value| visited.push((index, value)));
    assert_eq!(
        visited,
        want.iter().copied().enumerate().collect::<Vec<_>>()
    );
}

/// Members, their neighbours and both ends of the `u32` domain.
fn probes_for(entries: &[(u32, u16)]) -> Vec<u32> {
    let mut probes = vec![0, 1, u32::MAX];
    for &(key, _) in entries.iter().step_by(3) {
        probes.extend([key, key.wrapping_add(1), key.wrapping_sub(1)]);
    }
    probes
}

#[test]
fn every_forced_layout_matches_the_last_wins_oracle() {
    // Dense superblock edges, an array chunk, a bitmap chunk, a full chunk,
    // and duplicate keys whose last value must win.
    let mut entries: Vec<(u32, u16)> = (0..2_000).map(|i| (i * 3, 1)).collect();
    entries.extend((0x0001_0000..0x0001_0000 + 5_000).map(|key| (key, 2)));
    entries.extend((0x0003_0000..0x0004_0000).map(|key| (key, 3)));
    entries.extend([(0, 4), (511, 5), (512, 6), (513, 7), (0, 8), (513, 9)]);
    let expected = oracle(&entries);
    assert_eq!(expected[&0], 8);
    let probes = probes_for(&entries);
    assert!(probes.len() > 128, "several rank blocks");
    for (policy, rank, repr) in FORCED {
        let map = build(&entries, policy);
        assert_eq!(map.rank_repr(), rank);
        assert_eq!(map.representation(), repr);
        assert_eq!(map.limits(), policy.limits());
        assert_matches(&map, &expected, &probes);
    }
    let auto = FrozenIntMap::try_from_entries(entries).unwrap();
    assert_matches(&auto, &expected, &probes);
}

#[test]
fn empty_singleton_and_domain_edges() {
    let empty = FrozenIntMap::<u32, String>::new();
    assert_matches(&empty, &BTreeMap::new(), &[0, 7, u32::MAX]);
    assert_eq!(empty, FrozenIntMap::default());
    assert_eq!(
        empty,
        FrozenIntMap::try_from_entries(Vec::new()).expect("an empty input is valid")
    );
    assert_eq!(empty.keys_set(), FrozenIntSet::new());
    assert_eq!(format!("{empty:?}"), "{}");

    for (policy, rank, _) in FORCED {
        let single = build(&[(u32::MAX, "top")], policy);
        assert_eq!(single.rank_repr(), rank);
        assert_matches(
            &single,
            &oracle(&[(u32::MAX, "top")]),
            &[0, u32::MAX - 1, u32::MAX],
        );
    }

    // Signed keys keep their numeric order through the codec.
    let signed = [
        (5_i64, 'e'),
        (i64::MIN, 'a'),
        (-1, 'c'),
        (i64::MAX, 'z'),
        (0, 'd'),
    ];
    for (policy, _, _) in [FORCED[0], FORCED[2]] {
        let map = build(&signed, policy);
        assert_matches(&map, &oracle(&signed), &[i64::MIN, -2, -1, 0, 1, i64::MAX]);
        assert_eq!(
            map.keys().collect::<Vec<_>>(),
            [i64::MIN, -1, 0, 5, i64::MAX]
        );
    }
    // The dense window over the whole i64 domain is over budget.
    let rejected = FrozenIntMap::try_from_entries_with_policy(signed.to_vec(), FORCED[1].0)
        .expect_err("the dense window is too wide");
    assert!(matches!(
        rejected.error,
        IntSetError::DenseBudgetExceeded { .. }
    ));
    assert_eq!(rejected.into_input(), signed);
}

#[test]
fn batch_lookups_cover_empty_partial_full_and_multi_block_batches() {
    let entries: Vec<(u32, u16)> = (0..300_u16).map(|i| (u32::from(i) * 2, i)).collect();
    let expected = oracle(&entries);
    for (policy, _, _) in FORCED {
        let map = build(&entries, policy);
        for len in [0_u32, 1, 63, 64, 65, 128, 129, 200] {
            // Alternate hits and misses, and repeat a query.
            let probes: Vec<u32> = (0..len).map(|i| if i % 3 == 2 { 8 } else { i }).collect();
            assert_matches(&map, &expected, &probes);
        }
    }
}

#[test]
fn batch_length_mismatch_panics_before_writing() {
    let map = build(&[(1_u32, 'a'), (2, 'b'), (3, 'c')], IntRankedPolicy::auto());
    let sentinel = Some(&'z');
    let mut out = [sentinel; 2];
    let result = catch_unwind(AssertUnwindSafe(|| map.get_batch(&[1, 2, 3], &mut out)));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);
    let result = catch_unwind(AssertUnwindSafe(|| {
        BatchValueRef::get_batch(&map, &[1, 2, 3], &mut out);
    }));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);

    // The check also runs on an empty map.
    let empty = FrozenIntMap::<u32, char>::new();
    let result = catch_unwind(AssertUnwindSafe(|| empty.get_batch(&[1], &mut out)));
    assert!(result.is_err());
    assert_eq!(out, [sentinel; 2]);
}

#[test]
fn keys_set_shares_storage_and_holds_no_rank_bytes() {
    let entries: Vec<(u32, u32)> = (0..3_000).map(|i| (i * 7, i)).collect();
    let keys: Vec<u32> = entries.iter().map(|entry| entry.0).collect();
    for (policy, _, repr) in FORCED {
        let map = build(&entries, policy);
        let first = map.keys_set();
        let second = map.keys_set();
        assert!(first.shares_storage_with(&second));
        assert!(map.shares_storage_with(&first));
        assert!(map.ranked_keys().shares_storage_with(&first));
        assert_eq!(first.representation(), repr);
        assert_eq!(first.limits(), map.limits());
        assert_eq!(first.iter().collect::<Vec<_>>(), keys);
        // The set has the payload of the keys and nothing for the ranks.
        assert_eq!(first.payload_bytes(), map.ranked_keys().payload_bytes());
        // A clone of the map shares the same key storage.
        let clone = map.clone();
        assert!(clone.shares_storage_with(&first));
        assert_eq!(clone, map);
        // Set algebra on the projection does not disturb the map.
        let other: FrozenIntSet<u32> = [7, 8].into_iter().collect();
        assert_eq!(first.intersection(&other).iter().collect::<Vec<_>>(), [7]);
        assert_eq!(map.get(&7), Some(&1));
    }
    let unrelated =
        FrozenIntSet::try_from_iter(keys.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let map = build(&entries, IntRankedPolicy::sorted());
    assert!(!map.shares_storage_with(&unrelated));
    assert_eq!(map.keys_set(), unrelated);
}

#[test]
fn equality_order_and_hash_do_not_depend_on_the_layout() {
    let entries: Vec<(u32, u16)> = (0..500_u16).map(|i| (u32::from(i) * 5, i)).collect();
    let maps: Vec<FrozenIntMap<u32, u16>> = FORCED
        .iter()
        .map(|(policy, _, _)| build(&entries, *policy))
        .collect();
    for map in &maps {
        assert_eq!(map, &maps[0]);
        assert_eq!(map.cmp(&maps[0]), Ordering::Equal);
        assert_eq!(map.partial_cmp(&maps[0]), Some(Ordering::Equal));
        assert_eq!(hash_of(map), hash_of(&maps[0]));
        assert_eq!(format!("{map:?}"), format!("{:?}", maps[0]));
    }
    assert_eq!(
        format!(
            "{:?}",
            build(&[(2_u32, 'b'), (1, 'a')], IntRankedPolicy::auto())
        ),
        "{1: 'a', 2: 'b'}"
    );

    // Order and equality follow the ascending `(key, value)` sequence.
    let variants: [Vec<(u32, u16)>; 6] = [
        vec![],
        vec![(1, 1)],
        vec![(1, 1), (2, 0)],
        vec![(1, 2)],
        vec![(2, 0)],
        vec![(1, 1), (3, 0)],
    ];
    for left in &variants {
        for right in &variants {
            let expected = oracle(left).cmp(&oracle(right));
            for (left_policy, _, _) in FORCED {
                for (right_policy, _, _) in FORCED {
                    let a = build(left, left_policy);
                    let b = build(right, right_policy);
                    assert_eq!(a.cmp(&b), expected, "{left:?} against {right:?}");
                    assert_eq!(a.partial_cmp(&b), Some(expected));
                    assert_eq!(a == b, expected == Ordering::Equal);
                    if expected == Ordering::Equal {
                        assert_eq!(hash_of(&a), hash_of(&b));
                    }
                }
            }
        }
    }

    // A partially ordered value type compares through `partial_cmp`.
    let nan = build(&[(1_u32, f64::NAN)], IntRankedPolicy::auto());
    assert_eq!(nan.partial_cmp(&nan), None);
    assert_ne!(nan, nan.clone());
}

// ---------------------------------------------------------------------------
// Codec failures, ownership and duplicate planning.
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

/// Build from tracked entries and require the rejection to return the
/// original allocation with every entry live.
fn assert_rejected_intact<K>(keys: &[K], policy: IntRankedPolicy, expected: &IntSetError)
where
    K: IntKey + Debug,
{
    let tracker = DropTracker::default();
    let entries = tracked(&tracker, keys);
    let pointer = entries.as_ptr();
    let rejected: Rejected<Vec<Entry<K>>, IntSetError> =
        FrozenIntMap::try_from_entries_with_policy(entries, policy)
            .expect_err("the input is rejected");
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

#[test]
fn codec_rejections_return_non_clone_entries_with_zero_drops() {
    for policy in [
        IntRankedPolicy::auto(),
        IntRankedPolicy::sorted(),
        IntRankedPolicy::dense(),
        IntRankedPolicy::chunked(),
    ] {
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
    assert_rejected_intact(
        &keys,
        IntRankedPolicy::auto().with_total_budget(10),
        &IntSetError::BudgetExceeded {
            required_bytes: cheapest,
            max_bytes: 10,
        },
    );
    // A forced layout reports its own price.
    assert_rejected_intact(
        &keys,
        IntRankedPolicy::sorted().with_total_budget(10),
        &IntSetError::BudgetExceeded {
            required_bytes: prices.price(IntRankRepr::SortedZeroCost).total_bytes(),
            max_bytes: 10,
        },
    );
}

#[test]
fn last_duplicate_wins_and_losers_drop_only_at_commit() {
    for (policy, _, _) in FORCED {
        let tracker = DropTracker::default();
        let keys = [30_u32, 10, 20, 10, 30, 30];
        let map = FrozenIntMap::try_from_entries_with_policy(tracked(&tracker, &keys), policy)
            .expect("the entries are valid");
        // Three losers (10 at 1, 30 at 0 and 4) were dropped; three winners live.
        tracker.assert_counts(3, 3);
        assert_eq!(map.keys().collect::<Vec<_>>(), [10, 20, 30]);
        let winners: Vec<usize> = map.values().map(|value| *value.value()).collect();
        assert_eq!(winners, [3, 2, 5]);
        assert_eq!(map.get(&30).map(|value| *value.value()), Some(5));
        drop(map);
        tracker.assert_all_dropped(6);
    }
}

#[test]
fn codec_panic_during_planning_drops_each_entry_once() {
    /// Panics when it encodes the marked key.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct Fragile(u32);
    impl Domain for Fragile {}
    impl WordCodec for Fragile {
        type Word = u32;
        fn encode(&self) -> u32 {
            assert_ne!(self.0, 13, "the codec refuses 13");
            self.0
        }
        fn decode(word: &u32) -> Option<Self> {
            Some(Self(*word))
        }
    }

    let tracker = DropTracker::default();
    let entries = tracked(&tracker, &[Fragile(1), Fragile(13), Fragile(2)]);
    let result = catch_unwind(AssertUnwindSafe(|| {
        FrozenIntMap::try_from_entries(entries).map(|map| map.len())
    }));
    assert!(result.is_err());
    tracker.assert_all_dropped(3);
}

#[test]
fn snapshot_value_and_thread_safety_markers() {
    fn snapshot<T: SnapshotValue>() {}
    fn send_sync<T: Send + Sync>() {}
    snapshot::<FrozenIntMap<u32, String>>();
    snapshot::<FrozenIntMap<i64, DropTracked<usize>>>();
    send_sync::<FrozenIntMap<u64, Vec<u8>>>();

    // A map moves to another thread and reads the same values there.
    let map = build(
        &[(3_u32, String::from("c")), (1, String::from("a"))],
        FORCED[2].0,
    );
    let moved = std::thread::spawn(move || map.get(&3).cloned())
        .join()
        .expect("the reader thread finishes");
    assert_eq!(moved.as_deref(), Some("c"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn forced_layouts_and_auto_match_the_oracle(
        entries in prop::collection::vec(
            (
                prop_oneof![0_u32..600, 0x0001_0000_u32..0x0001_2000, any::<u32>()],
                any::<u16>(),
            ),
            0..400,
        ),
        probes in prop::collection::vec(any::<u32>(), 0..80),
    ) {
        let expected = oracle(&entries);
        let mut all_probes = probes.clone();
        all_probes.extend(entries.iter().map(|entry| entry.0).take(80));
        let mut reference: Option<FrozenIntMap<u32, u16>> = None;
        for policy in [
            IntRankedPolicy::auto(),
            IntRankedPolicy::sorted(),
            IntRankedPolicy::dense(),
            IntRankedPolicy::chunked(),
        ] {
            let map = match FrozenIntMap::try_from_entries_with_policy(entries.clone(), policy) {
                Ok(map) => map,
                // A wide dense window exceeds the default 8 MiB dense budget.
                Err(rejected) => {
                    prop_assert_eq!(policy, IntRankedPolicy::dense());
                    prop_assert_eq!(rejected.into_input(), entries.clone());
                    continue;
                }
            };
            assert_matches(&map, &expected, &all_probes);
            match &reference {
                None => reference = Some(map),
                Some(reference) => {
                    prop_assert_eq!(reference, &map);
                    prop_assert_eq!(hash_of(reference), hash_of(&map));
                    prop_assert_eq!(reference.cmp(&map), Ordering::Equal);
                }
            }
        }
    }

    #[test]
    fn wide_u64_keys_match_the_oracle(
        entries in prop::collection::vec((any::<u64>(), any::<u8>()), 0..200),
        probes in prop::collection::vec(any::<u64>(), 0..40),
    ) {
        let expected = oracle(&entries);
        let mut all_probes = probes.clone();
        all_probes.extend(entries.iter().map(|entry| entry.0));
        for policy in [
            IntRankedPolicy::auto(),
            IntRankedPolicy::sorted(),
            IntRankedPolicy::chunked(),
        ] {
            let map = FrozenIntMap::try_from_entries_with_policy(entries.clone(), policy)
                .expect("sorted and chunked layouts have no dense budget");
            assert_matches(&map, &expected, &all_probes);
            prop_assert!(map.shares_storage_with(&map.keys_set()));
        }
    }

    #[test]
    fn order_matches_the_oracle_order(
        left in prop::collection::vec((0_u32..12, 0_u8..3), 0..8),
        right in prop::collection::vec((0_u32..12, 0_u8..3), 0..8),
    ) {
        let expected = oracle(&left).cmp(&oracle(&right));
        let a = build(&left, IntRankedPolicy::sorted());
        let b = build(&right, IntRankedPolicy::chunked());
        prop_assert_eq!(a.cmp(&b), expected);
        prop_assert_eq!(a == b, expected == Ordering::Equal);
        prop_assert_eq!(b.cmp(&a), expected.reverse());
    }
}
