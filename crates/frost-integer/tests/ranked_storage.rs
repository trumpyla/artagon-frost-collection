//! Ranked integer storage (T31): the three rank layouts, the 64-slot batch
//! kernel, exact pricing and budgets, the five-stage staging ledger,
//! `Rejected` recovery with zero early drops, and the zero-copy key-set
//! handoff.
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

// The package under test, under the name its users import.
extern crate frost_integer as frost;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use frost::domain::{Domain, WordCodec};
use frost::integer::{
    FrozenIntSet, IntRankRepr, IntRankedKeys, IntRankedLayout, IntRankedPolicy, IntSetError,
    IntSetPolicy, IntSetRepr,
};
use frost_test_support::trackers::{DropTracked, DropTracker};
use proptest::prelude::*;

const MISS: usize = IntRankedKeys::<u32>::MISS;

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

/// Rank oracle: position among the sorted unique keys.
fn oracle<K: Ord + Copy>(keys: &[K]) -> BTreeMap<K, usize> {
    let mut unique: Vec<K> = keys.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique
        .into_iter()
        .enumerate()
        .map(|(r, k)| (k, r))
        .collect()
}

/// Check scalar, batch and each-visitor ranks against the oracle.
fn assert_ranks<K>(keys: &IntRankedKeys<K>, expected: &BTreeMap<K, usize>, probes: &[K])
where
    K: frost::integer::IntKey + Ord + std::fmt::Debug,
{
    assert_eq!(keys.len(), expected.len());
    assert_eq!(
        keys.iter().collect::<Vec<_>>(),
        expected.keys().copied().collect::<Vec<_>>()
    );
    for (key, &rank) in expected {
        assert_eq!(keys.rank(key), Some(rank), "rank of {key:?}");
    }
    let want: Vec<usize> = probes
        .iter()
        .map(|probe| expected.get(probe).copied().unwrap_or(MISS))
        .collect();
    for probe in probes {
        assert_eq!(
            keys.rank(probe),
            expected.get(probe).copied(),
            "probe {probe:?}"
        );
    }
    let mut out = vec![0xDEAD; probes.len()];
    keys.rank_batch(probes, &mut out);
    assert_eq!(out, want);
    let mut visited = Vec::new();
    keys.rank_each(probes, |index, slot| visited.push((index, slot)));
    assert_eq!(
        visited,
        want.iter().copied().enumerate().collect::<Vec<_>>()
    );
}

fn build<K>(input: &[K], policy: IntRankedPolicy) -> IntRankedKeys<K>
where
    K: frost::integer::IntKey + std::fmt::Debug,
{
    IntRankedKeys::try_from_keys(input.to_vec(), policy).expect("keys fit the policy")
}

#[test]
fn every_forced_layout_ranks_like_the_oracle_across_boundaries() {
    // Dense windows of several superblocks, array/bitmap/full chunks, and
    // keys at both ends of the u32 and u64 domains.
    let mut u32_keys: Vec<u32> = (0..2_000).map(|i| i * 3).collect();
    u32_keys.extend(0x0001_0000..0x0001_0000 + 5_000); // bitmap chunk
    u32_keys.extend(0x0003_0000..0x0004_0000); // full chunk
    u32_keys.extend([0, 511, 512, 513]);
    let mut probes: Vec<u32> = u32_keys.iter().copied().step_by(7).collect();
    probes.extend([
        1,
        2,
        4,
        510,
        514,
        0x0002_0000,
        u32::MAX,
        0x0001_0000 + 5_000,
    ]);
    let expected = oracle(&u32_keys);
    for (policy, rank, repr) in FORCED {
        let keys = build(&u32_keys, policy);
        assert_eq!(keys.rank_repr(), rank);
        assert_eq!(keys.representation(), repr);
        assert_ranks(&keys, &expected, &probes);
    }

    // The top of the u32 domain, in a small dense window.
    let top = [u32::MAX - 600, u32::MAX - 64, u32::MAX - 1, u32::MAX];
    let probes = [u32::MAX - 2, u32::MAX, u32::MAX - 600, 0];
    let expected = oracle(&top);
    for (policy, rank, _) in FORCED {
        let keys = build(&top, policy);
        assert_eq!(keys.rank_repr(), rank);
        assert_ranks(&keys, &expected, &probes);
    }

    let u64_keys = [
        0,
        1,
        63,
        64,
        65,
        1 << 40,
        u64::MAX - 64,
        u64::MAX - 1,
        u64::MAX,
    ];
    let probes = [2, 62, 66, (1 << 40) + 1, u64::MAX - 2, u64::MAX];
    let expected = oracle(&u64_keys);
    for (policy, rank, _) in [FORCED[0], FORCED[2]] {
        let keys = build(&u64_keys, policy);
        assert_eq!(keys.rank_repr(), rank);
        assert_ranks(&keys, &expected, &probes);
    }
    // The dense window over the whole u64 domain is over budget.
    let error = IntRankedKeys::try_from_keys(u64_keys.to_vec(), IntRankedPolicy::dense())
        .unwrap_err()
        .error;
    assert!(matches!(error, IntSetError::DenseBudgetExceeded { .. }));
}

#[test]
fn trailing_u64_max_singleton_ranks_and_runs_in_every_layout() {
    let input = [u64::MAX - 70, u64::MAX];
    for (policy, _, _) in FORCED {
        let keys = build(&input, policy);
        assert_eq!(keys.rank(&u64::MAX), Some(1));
        assert_eq!(keys.rank(&(u64::MAX - 1)), None);
        let set = keys.keys_set();
        assert_eq!(set.iter().last(), Some(u64::MAX));
        let runs: Vec<_> = frost::__private::word_runs(&set).collect();
        assert_eq!(runs, [(u64::MAX - 70, u64::MAX - 70), (u64::MAX, u64::MAX)]);
    }
    for policy in [
        IntSetPolicy::dense(),
        IntSetPolicy::chunked(),
        IntSetPolicy::roaring(),
    ] {
        let set = FrozenIntSet::try_from_iter([u64::MAX], policy).unwrap();
        let runs: Vec<_> = frost::__private::word_runs(&set).collect();
        assert_eq!(runs, [(u64::MAX, u64::MAX)]);
    }
}

#[test]
fn batch_kernel_handles_empty_partial_full_and_multi_block_batches() {
    let input: Vec<u32> = (0..300).map(|i| i * 2).collect();
    let expected = oracle(&input);
    for (policy, _, _) in FORCED {
        let keys = build(&input, policy);
        for len in [0, 1, 63, 64, 65, 128, 129, 200] {
            // Alternate hits and misses, and repeat a query.
            let probes: Vec<u32> = (0..len)
                .map(|i| {
                    if i % 3 == 2 {
                        7
                    } else {
                        u32::try_from(i).unwrap()
                    }
                })
                .collect();
            assert_ranks(&keys, &expected, &probes);
        }
    }
    let empty = IntRankedKeys::<u64>::new();
    let mut out = [5_usize; 3];
    empty.rank_batch(&[0, 1, u64::MAX], &mut out);
    assert_eq!(out, [MISS; 3]);
    assert!(empty.is_empty());
}

#[test]
fn batch_length_mismatch_panics_before_writing() {
    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
        static CAUGHT: RefCell<Option<(String, u32, String)>> = const { RefCell::new(None) };
    }
    let keys = build(&[1_u32, 2, 3], IntRankedPolicy::auto());
    let mut out = [42_usize; 2];
    // Record the panic location on this thread only; panics on other test
    // threads go to the previous hook unchanged.
    let previous = Arc::new(std::panic::take_hook());
    let chained = Arc::clone(&previous);
    std::panic::set_hook(Box::new(move |info| {
        if ARMED.with(Cell::get) {
            ARMED.with(|armed| armed.set(false));
            let location = info.location().expect("a panic has a location");
            let message = info
                .payload()
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_default();
            CAUGHT.with(|caught| {
                *caught.borrow_mut() = Some((location.file().to_owned(), location.line(), message));
            });
        } else {
            (chained.as_ref())(info);
        }
    }));
    ARMED.with(|armed| armed.set(true));
    let caller_line = line!() + 2;
    let result = catch_unwind(AssertUnwindSafe(|| {
        keys.rank_batch(&[1, 2, 3], &mut out);
    }));
    ARMED.with(|armed| armed.set(false));
    drop(std::panic::take_hook());
    let previous = Arc::try_unwrap(previous).unwrap_or_else(|_| unreachable!("hook removed"));
    std::panic::set_hook(previous);
    assert!(result.is_err());
    assert_eq!(out, [42, 42], "no slot is written before the length check");
    // `#[track_caller]` on `rank_batch` and `check_batch_len` reports the
    // caller's line, not a line inside the library.
    let (file, line, message) = CAUGHT.with(RefCell::take).expect("the hook saw the panic");
    assert!(file.ends_with("ranked_storage.rs"), "{file}");
    assert_eq!(line, caller_line);
    assert!(message.contains("IntRankedKeys::rank_batch"), "{message}");
    assert!(
        message.contains("queries.len() is 3 but out.len() is 2"),
        "{message}"
    );
}

#[test]
fn rank_bytes_match_the_priced_directory_and_the_set_holds_none() {
    let mut input: Vec<u32> = (0..10_000).collect();
    input.extend(0x0005_0000..0x0005_0000 + 4_097); // bitmap chunk
    input.extend(0x0007_0000..0x0007_1000); // array chunk at the limit
    for (policy, rank, _) in FORCED {
        let prices = IntRankedKeys::price_keys(&input, policy).unwrap();
        assert_eq!(prices.selected(), rank);
        let keys = build(&input, policy);
        let price = prices.price(rank);
        assert!(price.is_eligible());
        assert_eq!(price.rank_bytes(), keys.rank_bytes() as u128, "{rank:?}");
        let set = keys.keys_set();
        assert!(keys.shares_storage_with(&set));
        assert_eq!(set.payload_bytes(), keys.payload_bytes());
        if let Some(contiguous) = set.contiguous_payload_bytes() {
            assert_eq!(price.storage_bytes(), contiguous as u128, "{rank:?}");
        }
    }
    let prices = IntRankedKeys::price_keys(&input, IntRankedPolicy::auto()).unwrap();
    let distinct = 10_000 + 4_097 + 4_096;
    assert_eq!(prices.distinct_keys(), distinct);
    assert_eq!(
        prices.price(IntRankRepr::SortedZeroCost).storage_bytes(),
        u128::from(distinct) * 4
    );
    assert_eq!(prices.price(IntRankRepr::SortedZeroCost).rank_bytes(), 0);
    // Chunks: 0 (10,000 members, bitmap), 5 (4,097, bitmap), 7 (4,096, array).
    assert_eq!(prices.bitmap_or_full_members(), 10_000 + 4_097);
    assert_eq!(
        prices.price(IntRankRepr::ChunkedDirectory).rank_bytes(),
        3 * 8 + 2 * 260
    );
    // Dense window: codes 0..=0x0007_0FFF, 8 words per superblock, u32 counts.
    let words = (0x0007_0FFF_u128 / 64) + 1;
    let dense = prices.price(IntRankRepr::DenseSuperblocks);
    assert_eq!(dense.storage_bytes(), words * 8);
    assert_eq!(dense.rank_bytes(), words.div_ceil(8) * 4);
}

#[test]
fn chunked_price_counts_two_bytes_per_array_member() {
    let small: Vec<u32> = (0..100).map(|i| i * 3).collect();
    let large: Vec<u32> = (0..140).map(|i| i * 3).collect();
    let small = IntRankedKeys::price_keys(&small, IntRankedPolicy::chunked()).unwrap();
    let large = IntRankedKeys::price_keys(&large, IntRankedPolicy::chunked()).unwrap();
    let delta = large.price(IntRankRepr::ChunkedDirectory).storage_bytes()
        - small.price(IntRankRepr::ChunkedDirectory).storage_bytes();
    assert_eq!(delta, 40 * 2);
    assert_eq!(
        large.price(IntRankRepr::ChunkedDirectory).rank_bytes(),
        small.price(IntRankRepr::ChunkedDirectory).rank_bytes()
    );
}

#[test]
fn forced_layouts_respect_total_budget_at_cap_minus_one_cap_and_cap_plus_one() {
    let input: Vec<u32> = (0..5_000).map(|i| i * 5).collect();
    for (policy, rank, _) in FORCED {
        let total = IntRankedKeys::price_keys(&input, policy)
            .unwrap()
            .price(rank)
            .total_bytes();
        let cap = usize::try_from(total).unwrap();
        for (budget, fits) in [(cap - 1, false), (cap, true), (cap + 1, true)] {
            let result =
                IntRankedKeys::try_from_keys(input.clone(), policy.with_total_budget(budget));
            match result {
                Ok(keys) => {
                    assert!(fits, "{rank:?} at {budget}");
                    assert_eq!(keys.rank_repr(), rank);
                }
                Err(rejected) => {
                    assert!(!fits, "{rank:?} at {budget}");
                    assert_eq!(
                        rejected.error,
                        IntSetError::BudgetExceeded {
                            required_bytes: total,
                            max_bytes: budget,
                        }
                    );
                    assert_eq!(rejected.input, input);
                }
            }
        }
    }
}

#[test]
fn forced_dense_respects_its_payload_budget_boundary() {
    let input: Vec<u32> = (0..1_000).collect(); // 16 words, 128 bytes
    let ok = IntRankedKeys::try_from_keys(
        input.clone(),
        IntRankedPolicy::dense().with_dense_budget(128),
    );
    assert_eq!(ok.unwrap().rank_repr(), IntRankRepr::DenseSuperblocks);
    let error =
        IntRankedKeys::try_from_keys(input, IntRankedPolicy::dense().with_dense_budget(127))
            .unwrap_err()
            .error;
    assert_eq!(
        error,
        IntSetError::DenseBudgetExceeded {
            required_bytes: 128,
            max_bytes: 127,
        }
    );
    // cap + 1 keeps the same layout and the same priced bytes.
    let roomy = IntRankedKeys::try_from_keys(
        (0..1_000).collect(),
        IntRankedPolicy::dense().with_dense_budget(129),
    )
    .unwrap();
    assert_eq!(roomy.rank_repr(), IntRankRepr::DenseSuperblocks);
    assert_eq!(roomy.payload_bytes(), 128);
    // A budget above `isize::MAX` is clamped, not trusted: the price is the
    // same as under an exact budget.
    let unbounded = IntRankedPolicy::dense()
        .with_dense_budget(usize::MAX)
        .with_total_budget(usize::MAX);
    let exact = IntRankedPolicy::dense().with_dense_budget(128);
    let input: Vec<u32> = (0..1_000).collect();
    assert_eq!(
        IntRankedKeys::price_keys(&input, unbounded).unwrap(),
        IntRankedKeys::price_keys(&input, exact).unwrap()
    );
}

#[test]
fn auto_follows_the_eligibility_first_precedence() {
    // Contiguous codes: dense is no larger than sorted.
    let contiguous: Vec<u32> = (0..4_096).collect();
    assert_eq!(
        build(&contiguous, IntRankedPolicy::auto()).rank_repr(),
        IntRankRepr::DenseSuperblocks
    );

    // Few scattered codes: sorted wins.
    let scattered = [1_u32, 1 << 20, 1 << 28, u32::MAX];
    assert_eq!(
        build(&scattered, IntRankedPolicy::auto()).rank_repr(),
        IntRankRepr::SortedZeroCost
    );

    // A full chunk with dense disabled: chunked is a quarter of sorted and
    // every member sits in a full container.
    let full: Vec<u32> = (0x0001_0000..0x0002_0000).collect();
    let policy = IntRankedPolicy::auto().with_dense_budget(0);
    let prices = IntRankedKeys::price_keys(&full, policy).unwrap();
    assert!(!prices.price(IntRankRepr::DenseSuperblocks).is_eligible());
    assert_eq!(prices.selected(), IntRankRepr::ChunkedDirectory);
    assert_eq!(
        build(&full, policy).rank_repr(),
        IntRankRepr::ChunkedDirectory
    );

    // Sorted ineligible: chunked is taken whenever it fits.
    let sparse: Vec<u32> = (0..64).map(|i| i << 16).collect();
    let chunked_total = IntRankedKeys::price_keys(&sparse, IntRankedPolicy::chunked())
        .unwrap()
        .price(IntRankRepr::ChunkedDirectory)
        .total_bytes();
    let sorted_total = 64 * 4;
    assert!(chunked_total > sorted_total);
    let budget = usize::try_from(chunked_total).unwrap();
    let policy = IntRankedPolicy::auto()
        .with_dense_budget(0)
        .with_total_budget(budget);
    // Sorted fits this budget too, so sorted is chosen (rule 3).
    assert_eq!(
        build(&sparse, policy).rank_repr(),
        IntRankRepr::SortedZeroCost
    );

    // Nothing eligible: typed rejection with the input intact.
    let error =
        IntRankedKeys::try_from_keys(sparse.clone(), IntRankedPolicy::auto().with_total_budget(1))
            .unwrap_err();
    assert!(matches!(
        error.error,
        IntSetError::BudgetExceeded { max_bytes: 1, .. }
    ));
    assert_eq!(error.input, sparse);

    // An empty key set is sorted and stores nothing.
    let empty = build::<u32>(&[], IntRankedPolicy::auto());
    assert_eq!(empty.rank_repr(), IntRankRepr::SortedZeroCost);
    assert_eq!(empty.rank_bytes(), 0);
    assert_eq!(IntRankedPolicy::default().layout(), IntRankedLayout::Auto);
}

#[test]
fn chunked_is_chosen_when_sorted_alone_is_over_budget() {
    // 70,000 members: one full chunk plus a bitmap chunk. Dense is disabled.
    let input: Vec<u32> = (0..70_000).collect();
    let prices = IntRankedKeys::price_keys(&input, IntRankedPolicy::chunked()).unwrap();
    let chunked = prices.price(IntRankRepr::ChunkedDirectory).total_bytes();
    let sorted = prices.price(IntRankRepr::SortedZeroCost).total_bytes();
    assert!(chunked < sorted);
    let policy = IntRankedPolicy::auto()
        .with_dense_budget(0)
        .with_total_budget(usize::try_from(sorted - 1).unwrap());
    assert_eq!(
        build(&input, policy).rank_repr(),
        IntRankRepr::ChunkedDirectory
    );
}

// ---------------------------------------------------------------------------
// Codec failures, ownership, and duplicate planning.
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

fn tracked<K>(tracker: &DropTracker, keys: &[K]) -> Vec<(K, DropTracked<usize>)>
where
    K: Copy,
{
    keys.iter()
        .enumerate()
        .map(|(index, &key)| (key, tracker.track(index)))
        .collect()
}

/// A tracked entry: a key and its input index.
type Entry<K> = (K, DropTracked<usize>);

/// The result of freezing tracked entries.
type EntriesResult<K> = Result<
    (IntRankedKeys<K>, Box<[DropTracked<usize>]>),
    frost::Rejected<Vec<Entry<K>>, IntSetError>,
>;

fn assert_rejected_intact<K>(
    tracker: &DropTracker,
    keys: &[K],
    result: EntriesResult<K>,
    expected: &IntSetError,
    pointer: *const (K, DropTracked<usize>),
) where
    K: frost::integer::IntKey + std::fmt::Debug,
{
    let rejected = result.expect_err("the input is rejected");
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
fn codec_rejections_return_the_input_with_zero_drops() {
    for policy in [
        IntRankedPolicy::auto(),
        IntRankedPolicy::sorted(),
        IntRankedPolicy::chunked(),
    ] {
        let tracker = DropTracker::default();
        let keys = [EvenOnly(4), EvenOnly(2), EvenOnly(7), EvenOnly(9)];
        let entries = tracked(&tracker, &keys);
        let pointer = entries.as_ptr();
        let result = IntRankedKeys::try_from_entries(entries, policy);
        assert_rejected_intact(
            &tracker,
            &keys,
            result,
            &IntSetError::InvalidCode { index: 2 },
            pointer,
        );

        let tracker = DropTracker::default();
        let keys = [Lossy(2), Lossy(5), Lossy(4)];
        let entries = tracked(&tracker, &keys);
        let pointer = entries.as_ptr();
        let result = IntRankedKeys::try_from_entries(entries, policy);
        assert_rejected_intact(
            &tracker,
            &keys,
            result,
            &IntSetError::CodecRoundTrip { index: 1 },
            pointer,
        );

        let tracker = DropTracker::default();
        let keys = [Reversed(1), Reversed(1), Reversed(3)];
        let entries = tracked(&tracker, &keys);
        let pointer = entries.as_ptr();
        let result = IntRankedKeys::try_from_entries(entries, policy);
        assert_rejected_intact(
            &tracker,
            &keys,
            result,
            &IntSetError::NonMonotonicEncoding { index: 1 },
            pointer,
        );
    }
}

#[test]
fn budget_rejection_returns_non_clone_entries_with_zero_drops() {
    let tracker = DropTracker::default();
    let keys: Vec<u32> = (0..500).map(|i| i * 1_000).collect();
    let entries = tracked(&tracker, &keys);
    let pointer = entries.as_ptr();
    let result =
        IntRankedKeys::try_from_entries(entries, IntRankedPolicy::auto().with_total_budget(10));
    // The diagnostic reports the cheapest candidate under the same policy.
    let prices = IntRankedKeys::price_keys(&keys, IntRankedPolicy::auto()).unwrap();
    let required = [
        IntRankRepr::SortedZeroCost,
        IntRankRepr::DenseSuperblocks,
        IntRankRepr::ChunkedDirectory,
    ]
    .map(|layout| prices.price(layout).total_bytes())
    .into_iter()
    .min()
    .unwrap();
    assert_rejected_intact(
        &tracker,
        &keys,
        result,
        &IntSetError::BudgetExceeded {
            required_bytes: required,
            max_bytes: 10,
        },
        pointer,
    );
}

#[test]
fn last_duplicate_wins_and_losers_drop_only_at_commit() {
    for (policy, _, _) in FORCED {
        let tracker = DropTracker::default();
        let keys = [30_u32, 10, 20, 10, 30, 30];
        let entries = tracked(&tracker, &keys);
        let (ranked, values) = IntRankedKeys::try_from_entries(entries, policy).unwrap();
        // Three losers (10 at 1, 30 at 0 and 4) were dropped; three winners live.
        tracker.assert_counts(3, 3);
        assert_eq!(ranked.iter().collect::<Vec<_>>(), [10, 20, 30]);
        let winners: Vec<usize> = values.iter().map(|value| *value.value()).collect();
        assert_eq!(winners, [3, 2, 5]);
        assert_eq!(*values[ranked.rank(&30).unwrap()].value(), 5);
        drop(values);
        tracker.assert_all_dropped(6);
    }
}

#[test]
fn grouped_entries_keep_every_value_in_input_order() {
    for (policy, _, _) in FORCED {
        let tracker = DropTracker::default();
        let keys = [5_u32, 1, 5, 3, 1, 5];
        let entries = tracked(&tracker, &keys);
        let (ranked, offsets, values) = IntRankedKeys::try_group_entries(entries, policy).unwrap();
        tracker.assert_counts(6, 0);
        assert_eq!(ranked.iter().collect::<Vec<_>>(), [1, 3, 5]);
        assert_eq!(&*offsets, &[0, 2, 3, 6]);
        let order: Vec<usize> = values.iter().map(|value| *value.value()).collect();
        assert_eq!(order, [1, 4, 3, 0, 2, 5]);
        let fiber = |key: u32| {
            let rank = ranked.rank(&key).unwrap();
            values[offsets[rank]..offsets[rank + 1]]
                .iter()
                .map(|value| *value.value())
                .collect::<Vec<_>>()
        };
        assert_eq!(fiber(5), [0, 2, 5]);
        // Postconditions: one offset per key plus one, starting at zero and
        // ending at the input length; every fiber is nonempty.
        assert_eq!(offsets.len(), ranked.len() + 1);
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[offsets.len() - 1], values.len());
        assert_eq!(values.len(), keys.len());
        assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]));
        drop(values);
        tracker.assert_all_dropped(6);
    }
    // Repeated identical values stay distinct entries in encounter order.
    let (ranked, offsets, values) = IntRankedKeys::try_group_entries(
        vec![(9_u32, 'a'), (9, 'a'), (2, 'b'), (9, 'c'), (9, 'a')],
        IntRankedPolicy::auto(),
    )
    .unwrap();
    assert_eq!(ranked.iter().collect::<Vec<_>>(), [2, 9]);
    assert_eq!(&*offsets, &[0, 1, 5]);
    assert_eq!(&*values, &['b', 'a', 'a', 'c', 'a']);
    let (empty, offsets, values) = IntRankedKeys::<u64>::try_group_entries(
        Vec::<(u64, String)>::new(),
        IntRankedPolicy::auto(),
    )
    .unwrap();
    assert!(empty.is_empty());
    assert_eq!(&*offsets, &[0]);
    assert!(values.is_empty());
}

#[test]
fn codec_panic_during_planning_drops_each_entry_once() {
    // A user codec panic during planning leaves the input untouched.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct Panics(u32);
    impl Domain for Panics {}
    impl WordCodec for Panics {
        type Word = u32;
        fn encode(&self) -> u32 {
            assert!(self.0 != 13, "codec panic");
            self.0
        }
        fn decode(word: &u32) -> Option<Self> {
            Some(Self(*word))
        }
    }
    let tracker = DropTracker::default();
    let keys = [Panics(1), Panics(13)];
    let entries = tracked(&tracker, &keys);
    let result = catch_unwind(AssertUnwindSafe(move || {
        IntRankedKeys::try_from_entries(entries, IntRankedPolicy::auto())
    }));
    assert!(result.is_err());
    tracker.assert_all_dropped(2);
}

// ---------------------------------------------------------------------------
// Ledger and handoff.
// ---------------------------------------------------------------------------

#[test]
fn ledger_reports_five_stages_with_overlapping_buffers() {
    let entries: Vec<(u64, [u64; 4])> = (0..1_000).map(|i| (i % 400, [i; 4])).collect();
    let prices = IntRankedKeys::price_entries(&entries, IntRankedPolicy::sorted()).unwrap();
    let ledger = prices.ledger();
    let n = 1_000_u128;
    let unique = 400_u128;
    let input = n * 40;
    let pairs = n * 16;
    let words = unique * 8;
    let winners = unique * 8;
    assert_eq!(prices.distinct_keys(), 400);
    assert_eq!(prices.payload_bytes(), unique * 32);
    assert_eq!(ledger.stage(1), Some(input + pairs));
    assert_eq!(ledger.stage(2), Some(input + pairs + words + winners));
    assert_eq!(ledger.stage(3), Some(input + words + winners));
    let stage4 = ledger.stage(4).unwrap();
    assert!(stage4 > input + words + winners);
    let stage5 = ledger.stage(5).unwrap();
    // Slot map, Option slots and outputs are live together in stage 5.
    assert!(stage5 >= input + winners + words + n * 8 + unique * 40 + unique * 32);
    assert_eq!(
        ledger.peak(),
        [1, 2, 3, 4, 5]
            .map(|s| ledger.stage(s).unwrap())
            .into_iter()
            .max()
            .unwrap()
    );
    assert_eq!(ledger.stage(0), None);
    assert_eq!(ledger.stage(6), None);
    // Phase peaks nest: stage 2 holds every stage-1 buffer, and stage 3 is
    // stage 2 without the pairs.
    let stage = |s| ledger.stage(s).unwrap();
    assert!(stage(1) <= stage(2));
    assert_eq!(stage(2) - stage(3), pairs);
    assert!((1..=5).all(|s| stage(s) <= ledger.peak()));

    // Fibers keep all `n` entries.
    let tracker = DropTracker::default();
    let small = tracked(&tracker, &[3_u64, 1, 3]);
    let (keys, offsets, values) =
        IntRankedKeys::try_group_entries(small, IntRankedPolicy::sorted()).unwrap();
    assert_eq!((keys.len(), offsets.len(), values.len()), (2, 3, 3));

    // Unit keys: the ledger has no accumulator bytes, so a key-only plan
    // and the same plan through `price_keys` agree.
    let keys: Vec<u64> = entries.iter().map(|entry| entry.0).collect();
    let key_ledger = IntRankedKeys::price_keys(&keys, IntRankedPolicy::sorted())
        .unwrap()
        .ledger();
    assert_eq!(key_ledger.stage(1), Some(n * 8 + pairs));
    assert_eq!(key_ledger.stage(3), Some(n * 8 + words + winners));
}

#[test]
fn key_set_projection_shares_storage_and_keeps_set_behavior() {
    let input: Vec<u32> = (0..3_000).map(|i| i * 7).collect();
    for (policy, _, repr) in FORCED {
        let keys = build(&input, policy);
        let first = keys.keys_set();
        let second = keys.keys_set();
        assert!(first.shares_storage_with(&second));
        assert!(keys.shares_storage_with(&first));
        assert_eq!(first.representation(), repr);
        assert_eq!(first.iter().collect::<Vec<_>>(), input);
        assert_eq!(first.limits(), keys.limits());
        let clone = keys.clone();
        assert!(clone.shares_storage_with(&first));
        // Set algebra on the projection does not disturb the ranks.
        let other: FrozenIntSet<u32> = [7, 8].into_iter().collect();
        assert_eq!(first.intersection(&other).iter().collect::<Vec<_>>(), [7]);
        assert_eq!(keys.rank(&7), Some(1));
    }
    let unrelated =
        FrozenIntSet::try_from_iter(input.iter().copied(), IntSetPolicy::sorted()).unwrap();
    assert!(!build(&input, IntRankedPolicy::sorted()).shares_storage_with(&unrelated));
}

#[test]
fn ranked_keys_debug_and_policy_accessors() {
    let keys = build(&[1_u32, 2], IntRankedPolicy::sorted());
    let debug = format!("{keys:?}");
    assert!(debug.contains("SortedZeroCost"), "{debug}");
    let policy = IntRankedPolicy::chunked()
        .with_dense_budget(9)
        .with_total_budget(77);
    assert_eq!(policy.layout(), IntRankedLayout::Chunked);
    assert_eq!(policy.max_dense_bytes(), 9);
    assert_eq!(policy.max_total_bytes(), 77);
    assert_eq!(policy.limits().max_dense_bytes(), 9);
    let message = IntSetError::BudgetExceeded {
        required_bytes: 5,
        max_bytes: 4,
    }
    .to_string();
    assert!(message.contains("5 bytes"), "{message}");
    let message = IntSetError::StagingOverflow {
        stage: 2,
        required_bytes: 9,
    }
    .to_string();
    assert!(message.contains("stage 2"), "{message}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn forced_layouts_and_auto_agree_with_the_oracle(
        input in prop::collection::vec(
            prop_oneof![0_u32..600, 0x0001_0000_u32..0x0001_2000, any::<u32>()],
            0..400,
        ),
        probes in prop::collection::vec(any::<u32>(), 0..80),
    ) {
        let expected = oracle(&input);
        let mut all_probes = probes.clone();
        all_probes.extend(input.iter().copied().take(80));
        let mut reference = None;
        for policy in [
            IntRankedPolicy::auto(),
            IntRankedPolicy::sorted(),
            IntRankedPolicy::dense(),
            IntRankedPolicy::chunked(),
        ] {
            let keys = match IntRankedKeys::try_from_keys(input.clone(), policy) {
                Ok(keys) => keys,
                // A wide dense window exceeds the default 8 MiB dense budget.
                Err(rejected) => {
                    prop_assert_eq!(policy.layout(), IntRankedLayout::Dense);
                    prop_assert_eq!(rejected.input, input.clone());
                    continue;
                }
            };
            assert_ranks(&keys, &expected, &all_probes);
            let mut ranks = vec![0; all_probes.len()];
            keys.rank_batch(&all_probes, &mut ranks);
            match &reference {
                None => reference = Some(ranks),
                Some(reference) => prop_assert_eq!(reference, &ranks),
            }
        }
    }

    #[test]
    fn entries_match_a_last_wins_map(
        input in prop::collection::vec((0_u64..2_000, any::<u16>()), 0..300),
    ) {
        let mut oracle = BTreeMap::new();
        for &(key, value) in &input {
            oracle.insert(key, value);
        }
        for (policy, _, _) in FORCED {
            let (keys, values) = IntRankedKeys::try_from_entries(input.clone(), policy).unwrap();
            prop_assert_eq!(keys.len(), oracle.len());
            for (key, value) in &oracle {
                prop_assert_eq!(values[keys.rank(key).unwrap()], *value);
            }
        }
    }
}
