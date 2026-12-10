//! Semantic and comparison-work regressions for sorted set search kernels.

#![forbid(unsafe_code)]
// The package under test, under the name its users import.
extern crate frost_stored as frost;

use core::cmp::Ordering;
use frost::family::FrozenOrderedSet;
use std::cell::Cell;
use std::collections::BTreeSet;

struct Measured<'a> {
    key: i64,
    representative: &'static str,
    comparisons: &'a Cell<usize>,
}

impl PartialEq for Measured<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for Measured<'_> {}
impl PartialOrd for Measured<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Measured<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.comparisons.set(self.comparisons.get() + 1);
        self.key.cmp(&other.key)
    }
}

fn measured<'a>(
    keys: impl IntoIterator<Item = i64>,
    representative: &'static str,
    comparisons: &'a Cell<usize>,
) -> FrozenOrderedSet<Measured<'a>> {
    keys.into_iter()
        .map(|key| Measured {
            key,
            representative,
            comparisons,
        })
        .collect()
}

#[test]
fn skewed_operations_skip_large_gaps_and_preserve_left_representatives() {
    let comparisons = Cell::new(0);
    let large = measured((0..65_536).map(|key| key * 2), "large", &comparisons);
    let small = measured([65_001, 65_536, 131_070], "small", &comparisons);

    for (left, right, label) in [(&large, &small, "large"), (&small, &large, "small")] {
        comparisons.set(0);
        assert_eq!(left.intersection_len(right), 2);
        assert!(comparisons.get() < 160, "{} comparisons", comparisons.get());

        comparisons.set(0);
        let result = left.intersection(right).collect::<Vec<_>>();
        assert_eq!(
            result.iter().map(|item| item.key).collect::<Vec<_>>(),
            [65_536, 131_070]
        );
        assert!(result.iter().all(|item| item.representative == label));
        for item in result {
            let stored = left
                .as_slice()
                .iter()
                .find(|stored| stored.key == item.key)
                .unwrap();
            assert!(core::ptr::eq(item, stored));
        }
        assert!(comparisons.get() < 160, "{} comparisons", comparisons.get());

        comparisons.set(0);
        assert!(!left.is_disjoint(right));
        assert!(comparisons.get() < 100, "{} comparisons", comparisons.get());
    }

    comparisons.set(0);
    assert_eq!(
        small
            .difference(&large)
            .map(|item| item.key)
            .collect::<Vec<_>>(),
        [65_001]
    );
    assert!(comparisons.get() < 160, "{} comparisons", comparisons.get());

    let subset = measured([65_536, 131_070], "subset", &comparisons);
    comparisons.set(0);
    assert!(subset.is_subset(&large));
    assert!(comparisons.get() < 120, "{} comparisons", comparisons.get());
    comparisons.set(0);
    assert!(!small.is_subset(&large));
    assert!(comparisons.get() < 100, "{} comparisons", comparisons.get());
}

#[test]
fn lazy_construction_does_no_comparisons_and_separated_ranges_stop_immediately() {
    let comparisons = Cell::new(0);
    let low = measured(0..4096, "low", &comparisons);
    let high = measured(8192..12_288, "high", &comparisons);

    for (left, right) in [(&low, &high), (&high, &low)] {
        comparisons.set(0);
        let mut intersection = left.intersection(right);
        let mut difference = left.difference(right);
        assert_eq!(comparisons.get(), 0);

        assert!(intersection.next().is_none());
        assert!(comparisons.get() <= 2);
        assert_eq!(intersection.size_hint(), (0, Some(0)));
        assert_eq!(intersection.clone().count(), 0);
        assert!(intersection.next().is_none());

        comparisons.set(0);
        assert_eq!(
            difference.next().map(|item| item.key),
            left.first().map(|item| item.key)
        );
        assert!(comparisons.get() <= 2);
        assert_eq!(difference.clone().count(), left.len() - 1);
    }
}

#[test]
fn same_storage_queries_and_lazy_operations_need_no_key_comparisons() {
    let comparisons = Cell::new(0);
    let set = measured(0..4096, "self", &comparisons);
    comparisons.set(0);

    assert_eq!(set.intersection_len(&set), set.len());
    assert_eq!(set.union_len(&set), set.len());
    assert_eq!(set.difference_len(&set), 0);
    assert_eq!(set.symmetric_difference_len(&set), 0);
    assert!(set.is_subset(&set));
    assert!(!set.is_disjoint(&set));
    assert!(set.difference(&set).next().is_none());

    let mut intersection = set.intersection(&set);
    for expected in set.as_slice() {
        assert!(core::ptr::eq(intersection.next().unwrap(), expected));
        assert_eq!(
            intersection.clone().count(),
            set.len() - usize::try_from(expected.key).unwrap() - 1
        );
    }
    assert!(intersection.next().is_none());
    assert_eq!(comparisons.get(), 0);
}

fn check_remaining<'a>(mut cursor: impl Iterator<Item = &'a i64> + Clone) {
    loop {
        let remaining = cursor.clone().copied().collect::<Vec<_>>();
        let (lower, upper) = cursor.size_hint();
        assert!(lower <= remaining.len());
        assert!(upper.is_none_or(|upper| remaining.len() <= upper));
        assert_eq!(cursor.clone().count(), remaining.len());
        let folded = cursor.clone().fold(Vec::new(), |mut values, item| {
            values.push(*item);
            values
        });
        assert_eq!(folded, remaining);
        match cursor.next() {
            Some(item) => assert_eq!(Some(item), remaining.first()),
            None => break,
        }
    }
    assert_eq!(cursor.next(), None);
    assert_eq!(cursor.clone().count(), 0);
}

#[test]
fn skewed_searches_match_standard_sets_and_survive_partial_consumption() {
    let large: FrozenOrderedSet<_> = (0..4096_i64).map(|key| key * 2).collect();
    let large_std: BTreeSet<_> = large.iter().copied().collect();
    for offset in [-1, 0, 1, 37] {
        let small: FrozenOrderedSet<_> = (0..24_i64).map(|key| key * 353 + offset).collect();
        let small_std: BTreeSet<_> = small.iter().copied().collect();
        let common = small_std
            .intersection(&large_std)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(
            small.intersection(&large).copied().collect::<Vec<_>>(),
            common
        );
        assert_eq!(
            large.intersection(&small).copied().collect::<Vec<_>>(),
            common
        );
        assert_eq!(small.intersection_len(&large), common.len());
        assert_eq!(large.intersection_len(&small), common.len());
        assert_eq!(small.is_subset(&large), small_std.is_subset(&large_std));
        assert_eq!(small.is_disjoint(&large), common.is_empty());
        assert_eq!(large.is_disjoint(&small), common.is_empty());
        assert_eq!(
            small.difference(&large).copied().collect::<Vec<_>>(),
            small_std
                .difference(&large_std)
                .copied()
                .collect::<Vec<_>>()
        );
        check_remaining(small.intersection(&large));
        check_remaining(large.intersection(&small));
        check_remaining(small.difference(&large));
    }
}

/// Force the public `next` path even when the iterator specializes `count`.
fn count_next(mut cursor: impl Iterator) -> usize {
    let mut count = 0;
    while cursor.next().is_some() {
        count += 1;
    }
    count
}

#[test]
fn all_skewed_scalar_and_iterator_entrypoints_stay_below_linear_comparison_work() {
    let comparisons = Cell::new(0);
    let large_len = 65_536_i64;
    let small_len = 64_i64;
    let large = measured((0..large_len).map(|key| key * 2), "large", &comparisons);
    let small = measured(
        (0..small_len).map(|key| key * (large_len / small_len) * 2 + key % 2),
        "small",
        &comparisons,
    );
    // This public behavior budget permits different seeking implementations;
    // it rejects a scan of the entire large operand for every entry point.
    let budget = 64 * (2 * (65_536_usize.ilog2() as usize + 1) + 4);
    assert!(budget < large.len() / 4);
    for (name, expected, run) in [
        (
            "intersection_len",
            32,
            &(|| small.intersection_len(&large)) as &dyn Fn() -> usize,
        ),
        ("intersection_len reverse", 32, &|| {
            large.intersection_len(&small)
        }),
        ("difference_len", 32, &|| small.difference_len(&large)),
        ("difference_len reverse", 65_504, &|| {
            large.difference_len(&small)
        }),
        ("union_len", 65_568, &|| large.union_len(&small)),
        ("symmetric_difference_len", 65_536, &|| {
            small.symmetric_difference_len(&large)
        }),
        ("intersection next", 32, &|| {
            count_next(small.intersection(&large))
        }),
        ("intersection next reverse", 32, &|| {
            count_next(large.intersection(&small))
        }),
        ("intersection count", 32, &|| {
            small.intersection(&large).count()
        }),
        ("difference next", 32, &|| {
            count_next(small.difference(&large))
        }),
        ("difference count", 32, &|| small.difference(&large).count()),
        ("is_subset", 0, &|| usize::from(small.is_subset(&large))),
        ("is_disjoint", 0, &|| usize::from(small.is_disjoint(&large))),
        ("is_disjoint reverse", 0, &|| {
            usize::from(large.is_disjoint(&small))
        }),
    ] {
        comparisons.set(0);
        assert_eq!(run(), expected, "{name}");
        assert!(
            comparisons.get() <= budget,
            "{name}: {} comparisons exceed {budget}",
            comparisons.get()
        );
    }
}

#[test]
fn skewed_predicates_skip_gaps_when_the_answer_requires_the_whole_small_operand() {
    let comparisons = Cell::new(0);
    let large = measured((0..65_536).map(|key| key * 2), "large", &comparisons);
    let present = measured((0..64).map(|key| key * 2048), "present", &comparisons);
    let absent = measured((0..64).map(|key| key * 2048 + 1), "absent", &comparisons);
    let late_miss = measured(
        (0..64).map(|key| key * 2048 + i64::from(key == 63)),
        "late miss",
        &comparisons,
    );
    let budget = 64 * (2 * (65_536_usize.ilog2() as usize + 1) + 4);
    for (name, expected, run) in [
        (
            "subset all present",
            true,
            &(|| present.is_subset(&large)) as &dyn Fn() -> bool,
        ),
        ("subset late missing member", false, &|| {
            late_miss.is_subset(&large)
        }),
        ("disjoint all absent", true, &|| absent.is_disjoint(&large)),
        ("disjoint all absent reverse", true, &|| {
            large.is_disjoint(&absent)
        }),
    ] {
        comparisons.set(0);
        assert_eq!(run(), expected, "{name}");
        assert!(
            comparisons.get() <= budget,
            "{name}: {} comparisons exceed {budget}",
            comparisons.get()
        );
    }
}

#[test]
fn branchless_ordered_search_matches_binary_search_and_copy_key_comparison_bounds() {
    use frost::family::{FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap};
    use frost_test_support::trackers::CopyMeasuredKey;

    // Empty and singleton public lookup/rank checks.
    let empty_map: FrozenOrderedMap<u64, u64> = FrozenOrderedMap::default();
    assert_eq!(empty_map.get(&1), None);
    assert_eq!(empty_map.rank(&1), Err(0));
    let single_map: FrozenOrderedMap<u64, u64> = [(10_u64, 1_u64)].into_iter().collect();
    assert_eq!(single_map.rank(&5), Err(0));
    assert_eq!(single_map.rank(&10), Ok(0));
    assert_eq!(single_map.rank(&15), Err(1));

    // Exhaustively prove <= 16 comparisons and 0 PartialEq::eq calls at N = 4,096
    // using a `!needs_drop`, `size_of == 8` CopyMeasuredKey<u64>.
    let map: FrozenOrderedMap<CopyMeasuredKey<u64>, u64> = (0..4_096_u64)
        .map(|i| (CopyMeasuredKey::new(i * 2), i))
        .collect();
    let bag = FrozenOrderedBag::try_from_counts(
        (0..4_096_u64)
            .map(|i| (CopyMeasuredKey::new(i * 2), i + 1))
            .collect(),
    )
    .unwrap();
    let mm: FrozenOrderedMultimap<CopyMeasuredKey<u64>, u64> = (0..4_096_u64)
        .map(|i| (CopyMeasuredKey::new(i * 2), i))
        .collect();

    for probe in 0..=8_192_u64 {
        let key = CopyMeasuredKey::new(probe);
        CopyMeasuredKey::<u64>::reset_all();
        let got = map.get(&key).copied();
        let cmps = CopyMeasuredKey::<u64>::comparisons();
        let eqs = CopyMeasuredKey::<u64>::eq_calls();
        let want = (probe % 2 == 0 && probe < 8_192).then_some(probe / 2);
        assert_eq!(got, want, "map.get mismatch at {probe}");
        assert!(cmps <= 16, "map.get at N=4096 used {cmps} > 16 cmps");
        assert_eq!(eqs, 0, "map.get must use Ord::cmp only");

        CopyMeasuredKey::<u64>::reset_all();
        let cnt = bag.count(&key);
        let bag_cmps = CopyMeasuredKey::<u64>::comparisons();
        assert_eq!(cnt, want.map_or(0, |v| v + 1));
        assert!(bag_cmps <= 16, "bag.count at N=4096 used {bag_cmps} > 16");
        assert_eq!(CopyMeasuredKey::<u64>::eq_calls(), 0);

        CopyMeasuredKey::<u64>::reset_all();
        let fiber = mm.get_values(&key);
        let mm_cmps = CopyMeasuredKey::<u64>::comparisons();
        assert_eq!(fiber.first().copied(), want);
        assert!(mm_cmps <= 16, "mm.get_values at N=4096 used {mm_cmps} > 16");
        assert_eq!(CopyMeasuredKey::<u64>::eq_calls(), 0);
    }

    // Balanced and non-power-of-two checkpoints crossing SKEW_THRESHOLD up to 50,000,
    // verifying Ok(index) and Err(insertion_index) against slice::binary_search across both halves.
    for n in [1_000_usize, 4_095, 4_096, 4_097, 5_000, 10_000, 50_000] {
        let keys: Vec<u64> = (0..n).map(|i| (i as u64) * 3 + 1).collect();
        let m: FrozenOrderedMap<u64, usize> =
            keys.iter().enumerate().map(|(i, &k)| (k, i)).collect();
        let probe_indices = [
            0,
            1,
            n / 4,
            n / 3,
            n / 2 - 1,
            n / 2,
            n / 2 + 1,
            (3 * n) / 4,
            n - 2,
            n - 1,
        ];
        for idx in probe_indices {
            let k = keys[idx];
            for probe in [k - 1, k, k + 1] {
                let expected_rank = keys.binary_search(&probe);
                assert_eq!(m.rank(&probe), expected_rank, "n={n}, probe={probe}");
                assert_eq!(
                    m.get(&probe).copied(),
                    expected_rank.ok(),
                    "n={n}, probe={probe}"
                );
            }
        }
        assert_eq!(m.rank(&0), Err(0));
        assert_eq!(m.rank(&(keys[n - 1] + 5)), Err(n));
    }

    let str_map: FrozenOrderedMap<String, usize> = (0..5_000_usize)
        .map(|i| (format!("key-{i:06}"), i))
        .collect();
    assert_eq!(str_map.get("key-000000"), Some(&0));
    assert_eq!(str_map.get("key-002500"), Some(&2500));
    assert_eq!(str_map.get("key-004999"), Some(&4999));
    assert_eq!(str_map.get("key-002500a"), None);
}
