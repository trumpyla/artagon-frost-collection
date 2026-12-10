//! The `EliasFano` profile: law `[EF-SELECT]` against `BTreeSet` and
//! `BTreeMap`, constructor rules, size limits, shared key storage, the bimap
//! side and, with `int-set`, the bridge to `FrozenIntSet`.
#![forbid(unsafe_code)]

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::hash::{Hash, Hasher};

use frost_core::bimap::{
    BimapEngine, BimapError, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect,
    BorrowedBimapSide, DecodedValueBimapSide, EncodedSetSide, SidePlanCause, SidePlanError,
    SortedBimapSide,
};
use frost_core::profile::{
    BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile, SetProfile,
};
use frost_integer::domain::{Domain, MachineWord, WordCodec};
use frost_integer::read::{
    BatchContains, BatchValueRef, Len, LookupValue, RankSelect, SetContains, ValueElements,
    ValueRef,
};
use frost_integer::succinct::{
    EliasFano, EliasFanoBimapSide, EliasFanoError, FrozenEliasFanoMap, FrozenEliasFanoSet,
};
use frost_integer::{SnapshotBimapSide, SnapshotValue};
use frost_stored::family::bimap::OrderedBimapSide;
use frost_test_support::assert_bimap_pair_conformance;
use frost_test_support::exotic_workloads::{
    EF_CALIBRATED_LEN, EF_WORST_CASE_SPAN, EliasFanoCorpus, elias_fano_seam_8k_span_32767,
    elias_fano_u64_extremes, monotone_gap16, monotone_gap256,
};
use frost_test_support::trackers::DropTracker;

/// Deterministic `splitmix64` stream.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u32(&mut self) -> u32 {
        u32::try_from(self.next() >> 32).expect("the high half fits")
    }
}

/// Law `[EF-SELECT]`: a set built from `keys` in input order answers every
/// query as `BTreeSet` does. `queries` are extra keys; every stored key is
/// also a query.
fn check_set<K>(keys: &[K], queries: &[K])
where
    K: WordCodec<Word: MachineWord> + Copy + Debug,
{
    let oracle: BTreeSet<K> = keys.iter().copied().collect();
    let sorted: Vec<K> = oracle.iter().copied().collect();
    let set: FrozenEliasFanoSet<K> = keys.iter().copied().collect();

    assert_eq!(set.len(), sorted.len());
    assert_eq!(set.is_empty(), sorted.is_empty());
    assert!(set.iter().eq(sorted.iter().copied()));
    assert_eq!(set.iter().len(), sorted.len());
    assert_eq!(set.first(), sorted.first().copied());
    assert_eq!(set.last(), sorted.last().copied());
    for (index, &key) in sorted.iter().enumerate() {
        assert_eq!(set.select(index), Some(key), "select({index})");
        assert_eq!(set.position(&key), Some(index));
    }
    assert_eq!(set.select(sorted.len()), None);
    assert_eq!(set.select(usize::MAX), None);

    for query in queries.iter().chain(&sorted) {
        let less = sorted.partition_point(|key| key < query);
        assert_eq!(less, oracle.range(..query).take(less + 1).count());
        assert_eq!(set.rank(query), less, "rank({query:?})");
        assert_eq!(
            set.contains(query),
            oracle.contains(query),
            "contains({query:?})"
        );
        assert_eq!(
            set.position(query),
            oracle.contains(query).then_some(less),
            "position({query:?})"
        );
        assert_eq!(
            set.next_geq(query),
            oracle.range(query..).next().copied(),
            "next_geq({query:?})"
        );
        assert_eq!(
            set.prev_leq(query),
            oracle.range(..=query).next_back().copied(),
            "prev_leq({query:?})"
        );
    }

    // The sorted constructor and the trait give the same answers.
    let from_sorted = FrozenEliasFanoSet::try_from_sorted_unique(sorted.clone()).unwrap();
    assert_eq!(from_sorted, set);
    assert_eq!(hash_of(&from_sorted), hash_of(&set));
    check_rank_select_trait(&set, &sorted, queries);
}

fn check_rank_select_trait<S, K>(set: &S, sorted: &[K], queries: &[K])
where
    S: RankSelect<K> + SetContains<K> + Len,
    K: Ord + Copy + Debug,
{
    assert_eq!(Len::len(set), sorted.len());
    for (index, key) in sorted.iter().enumerate() {
        assert_eq!(set.select(set.rank(key)), Some(*key));
        assert_eq!(RankSelect::rank(set, key), index);
        assert!(SetContains::contains(set, key));
    }
    assert_eq!(RankSelect::select(set, sorted.len()), None);
    for query in queries {
        let less = sorted.partition_point(|key| key < query);
        assert_eq!(RankSelect::rank(set, query), less);
        assert_eq!(RankSelect::next_geq(set, query), sorted.get(less).copied());
        let at_most = sorted.partition_point(|key| key <= query);
        assert_eq!(
            RankSelect::prev_leq(set, query),
            at_most.checked_sub(1).map(|index| sorted[index])
        );
    }
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The keys next to each key of `keys`, and both ends of `u64`.
fn u64_queries(keys: &[u64]) -> Vec<u64> {
    let mut queries = vec![0, 1, u64::MAX - 1, u64::MAX];
    for &key in keys {
        queries.extend(key.checked_sub(1));
        queries.extend(key.checked_add(1));
    }
    queries
}

fn check_u64(keys: &[u64]) {
    check_set(keys, &u64_queries(keys));
}

#[test]
fn ef_select_matches_btreeset_at_the_boundaries() {
    check_u64(&[]);
    check_u64(&[0]);
    check_u64(&[u64::MAX]);
    check_u64(&[1 << 40]);
    check_u64(&[0, u64::MAX]);
    check_u64(&[u64::MAX - 1, u64::MAX]);
    check_u64(&[0, 1]);
    check_u64(&elias_fano_u64_extremes());
    // Unsorted input with repeats.
    check_u64(&[9, 3, 9, u64::MAX, 3, 0, 1 << 63, 0]);
    // A dense run: no low bits.
    let dense: Vec<u64> = (1_000..2_500).collect();
    check_u64(&dense);
    assert_eq!(
        dense
            .iter()
            .copied()
            .collect::<FrozenEliasFanoSet<u64>>()
            .low_bits(),
        0
    );
}

#[test]
fn ef_select_matches_btreeset_on_random_and_clustered_keys() {
    let mut rng = Rng(0xEF5E_1EC7);
    let random: Vec<u64> = (0..3_000).map(|_| rng.next()).collect();
    check_u64(&random);

    // Clusters with long empty ranges between them.
    let mut clustered = Vec::new();
    for cluster in 0..40_u64 {
        let origin = cluster * (1 << 34) + rng.next() % 1_000;
        clustered.extend((0..50).map(|_| origin + rng.next() % 300));
    }
    check_u64(&clustered);

    let small: Vec<u64> = (0..2_000).map(|_| rng.next() % 5_000).collect();
    check_u64(&small);
}

#[test]
fn ef_select_matches_btreeset_on_the_calibrated_corpora() {
    for corpus in [
        monotone_gap16(),
        monotone_gap256(),
        elias_fano_seam_8k_span_32767(),
    ] {
        let mut queries = u64_queries(&corpus.keys);
        queries.extend(&corpus.absent_queries);
        check_set(&corpus.keys, &queries);
        let set = FrozenEliasFanoSet::try_from_sorted_unique(corpus.keys.clone()).unwrap();
        for absent in &corpus.absent_queries {
            assert!(!set.contains(absent));
        }
    }
}

/// A key with its own codec; `u128` words are outside the integer profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct TraceId(u128);

impl Domain for TraceId {}

impl WordCodec for TraceId {
    type Word = u128;

    fn encode(&self) -> u128 {
        self.0
    }

    fn decode(word: &u128) -> Option<Self> {
        Some(Self(*word))
    }
}

#[test]
fn ef_select_holds_for_every_machine_word_width() {
    let mut rng = Rng(0x0BAD_5EED);
    let wide = |rng: &mut Rng| (u128::from(rng.next()) << 64) | u128::from(rng.next());

    let mut u32_keys: Vec<u32> = (0..1_500).map(|_| rng.next_u32()).collect();
    u32_keys.extend([0, u32::MAX]);
    check_set(&u32_keys, &[0, 1, 7, u32::MAX - 1, u32::MAX]);

    // Signed keys keep their order through the codec.
    let mut i64_keys: Vec<i64> = (0..1_500).map(|_| rng.next().cast_signed()).collect();
    i64_keys.extend([i64::MIN, -1, 0, 1, i64::MAX]);
    check_set(&i64_keys, &[i64::MIN, i64::MIN + 1, -2, 2, i64::MAX - 1]);

    // The full `u128` range: the span does not fit `u64` and has no `+ 1`.
    check_set(
        &[0_u128, u128::MAX],
        &[0, 1, u128::MAX / 2, u128::MAX - 1, u128::MAX],
    );
    check_set(&[u128::MAX], &[0, u128::MAX - 1]);
    let mut u128_keys: Vec<u128> = (0..1_500).map(|_| wide(&mut rng)).collect();
    u128_keys.extend([0, u128::MAX]);
    let queries: Vec<u128> = (0..500).map(|_| wide(&mut rng)).collect();
    check_set(&u128_keys, &queries);
    // Two keys at the ends of `u128` store 126 low bits each.
    let ends: FrozenEliasFanoSet<u128> = [0, u128::MAX].into_iter().collect();
    assert_eq!(ends.low_bits(), 126);

    let traces: Vec<TraceId> = u128_keys.iter().map(|&word| TraceId(word)).collect();
    let trace_queries: Vec<TraceId> = queries.iter().map(|&word| TraceId(word)).collect();
    check_set(&traces, &trace_queries);
}

#[test]
fn ef_cursor_scan_k8_fallbacks_and_all_integer_widths() {
    // 1. Exercise every signed and unsigned 8..=128-bit WordCodec integer type.
    let u8_keys: Vec<u8> = (0..=255_u8).step_by(3).collect();
    let u8_q: Vec<u8> = (0..=255_u8).collect();
    check_set(&u8_keys, &u8_q);

    let i8_keys: Vec<i8> = (-128..=127_i8).step_by(5).collect();
    let i8_q: Vec<i8> = (-128..=127_i8).collect();
    check_set(&i8_keys, &i8_q);

    let u16_keys: Vec<u16> = [0_u16, 1, 255, 256, 4095, 32_768, 65_534, u16::MAX].to_vec();
    check_set(&u16_keys, &[0, 2, 254, 257, 4096, 50_000, u16::MAX]);

    let i16_keys: Vec<i16> = [i16::MIN, -4096, -1, 0, 1, 4096, i16::MAX].to_vec();
    check_set(&i16_keys, &[i16::MIN, -5000, -2, 0, 2, 5000, i16::MAX]);

    let i32_keys: Vec<i32> = [i32::MIN, -1_000_000, -1, 0, 1, 1_000_000, i32::MAX].to_vec();
    check_set(
        &i32_keys,
        &[i32::MIN, i32::MIN + 1, -2, 0, 2, i32::MAX - 1, i32::MAX],
    );

    let u64_keys: Vec<u64> = [0_u64, 1, (1 << 32) - 1, 1 << 32, u64::MAX - 1, u64::MAX].to_vec();
    check_set(&u64_keys, &[0, 2, 1 << 31, (1 << 32) + 1, u64::MAX]);

    let i128_keys: Vec<i128> =
        [i128::MIN, i128::MIN / 2, -1, 0, 1, i128::MAX / 2, i128::MAX].to_vec();
    check_set(
        &i128_keys,
        &[i128::MIN, i128::MIN + 1, -2, 0, 2, i128::MAX - 1, i128::MAX],
    );

    let usize_keys: Vec<usize> = [0_usize, 1, 63, 64, 511, 512, 65_535, usize::MAX].to_vec();
    check_set(
        &usize_keys,
        &[0, 2, 62, 65, 513, usize::MAX - 1, usize::MAX],
    );

    let isize_keys: Vec<isize> = [isize::MIN, -513, -1, 0, 1, 513, isize::MAX].to_vec();
    check_set(
        &isize_keys,
        &[
            isize::MIN,
            isize::MIN + 1,
            -2,
            0,
            2,
            isize::MAX - 1,
            isize::MAX,
        ],
    );

    // 2. Force K=8 (> 512-bit) fallback seams in `next_zero_from`, `next_one_from`, and
    // `prev_one_before`: 640 keys in bucket 0 (`0..640`) plus one far key `1 << 30`
    // (`low_width = 20`, so bucket 0 holds 640 consecutive `1` bits > 512 bits, followed
    // by 1,023 consecutive empty buckets = 1,023 `0` bits > 512 bits).
    let mut heavy_cluster: Vec<u64> = (0..640_u64).collect();
    heavy_cluster.push(1_u64 << 30);
    let mut heavy_queries = vec![
        0_u64,
        1,
        319,
        639,
        640,
        1_048_575,
        1_048_576,
        (1 << 29),
        (1 << 30) - 1,
        1 << 30,
        (1 << 30) + 1,
    ];
    for b in [1_u64, 2, 7, 8, 9, 16, 500, 1022, 1023] {
        heavy_queries.push(b << 20);
        heavy_queries.push((b << 20) + 17);
    }
    check_set(&heavy_cluster, &heavy_queries);
}

fn assert_bits_per_key(corpus: &EliasFanoCorpus, hundredths: usize) -> usize {
    let set = FrozenEliasFanoSet::try_from_sorted_unique(corpus.keys.clone()).unwrap();
    assert_eq!(set.len(), EF_CALIBRATED_LEN);
    assert_eq!(set.low_bits(), corpus.suggested_low_bits);
    let bits = set.heap_bytes() * 8;
    assert!(
        bits * 100 <= hundredths * set.len(),
        "{bits} bits for {} keys is more than {hundredths}/100 bits per key",
        set.len()
    );
    bits
}

#[test]
fn calibrated_corpora_stay_within_their_bits_per_key_limits() {
    // `monotone_gap16`: l = 4, at most 6.8 bits per key.
    let gap16 = monotone_gap16();
    assert_eq!(gap16.suggested_low_bits, 4);
    assert_bits_per_key(&gap16, 680);

    // `monotone_gap256`: l = 8, at most 10.8 bits per key.
    let gap256 = monotone_gap256();
    assert_eq!(gap256.suggested_low_bits, 8);
    assert_bits_per_key(&gap256, 1_080);

    // The seam: n = 8,192 and span = 32,767 give l = 1 and 3.0 raw high bits
    // per key. The limit is 3.85 + l bits per key.
    let seam = elias_fano_seam_8k_span_32767();
    assert_eq!((seam.keys.len(), seam.span), (8_192, EF_WORST_CASE_SPAN));
    assert_eq!(seam.suggested_low_bits, 1);
    let bits = assert_bits_per_key(&seam, 385 + 100);
    // The size is not trivially small: the low and high bits alone are 4 bits
    // per key.
    assert!(bits >= 4 * seam.keys.len());

    // Clustered 8,192-key corpus with multi-billion-bit empty jumps between
    // tight 64-key bursts: verify index overhead stays within 3.85 + l bits/key
    // with zero sparse-table blowup.
    let mut clustered_keys = Vec::with_capacity(EF_CALIBRATED_LEN);
    for cluster in 0..128_u64 {
        let origin = cluster * (1_u64 << 32);
        for offset in 0..64_u64 {
            clustered_keys.push(origin + offset * 3);
        }
    }
    let clustered_set = FrozenEliasFanoSet::try_from_sorted_unique(clustered_keys).unwrap();
    let clustered_cap = 385 + (clustered_set.low_bits() as usize) * 100;
    assert!(
        clustered_set.heap_bytes() * 8 * 100 <= clustered_cap * clustered_set.len(),
        "clustered {} bits exceeds {clustered_cap}/100 bpk",
        clustered_set.heap_bytes() * 8
    );
}

#[test]
fn try_from_sorted_unique_rejects_unsorted_and_duplicate_keys_intact() {
    for (keys, index) in [
        (vec![1_u64, 2, 2, 9], 2),
        (vec![5, 4], 1),
        (vec![0, 7, 3, 3], 2),
        (vec![u64::MAX, 0], 1),
    ] {
        let ptr = keys.as_ptr();
        let expected = keys.clone();
        let rejection = FrozenEliasFanoSet::try_from_sorted_unique(keys).unwrap_err();
        assert_eq!(rejection.error, EliasFanoError::NotSortedUnique { index });
        assert_eq!(rejection.input.as_ptr(), ptr);
        assert_eq!(rejection.input, expected);
    }

    // Map payloads are not `Clone`; a rejection drops none of them.
    let tracker = DropTracker::default();
    for (keys, index) in [(vec![3_u64, 1, 2], 1), (vec![1, 2, 2], 2)] {
        let entries: Vec<_> = keys
            .iter()
            .map(|&key| (key, tracker.track(key * 10)))
            .collect();
        let ptr = entries.as_ptr();
        let live = tracker.live();
        let dropped = tracker.dropped();
        let rejection = FrozenEliasFanoMap::try_from_sorted_unique(entries).unwrap_err();
        assert_eq!(rejection.error, EliasFanoError::NotSortedUnique { index });
        tracker.assert_counts(live, dropped);
        let (entries, _) = rejection.into_parts();
        assert_eq!(entries.as_ptr(), ptr);
        assert!(entries.iter().map(|entry| entry.0).eq(keys.iter().copied()));
        assert!(
            entries
                .iter()
                .all(|(key, value)| *value.value() == key * 10)
        );
        drop(entries);
        tracker.assert_counts(live - keys.len(), dropped + keys.len());
    }

    // Accepted entries move into the map; none is dropped or copied.
    let entries: Vec<_> = [1_u64, 4, 9]
        .iter()
        .map(|&key| (key, tracker.track(key)))
        .collect();
    let (live, dropped) = (tracker.live(), tracker.dropped());
    let map = FrozenEliasFanoMap::try_from_sorted_unique(entries).unwrap();
    tracker.assert_counts(live, dropped);
    assert_eq!(map.get(&4).map(|value| *value.value()), Some(4));
    drop(map);
    tracker.assert_counts(live - 3, dropped + 3);
}

/// A codec that does not round-trip `8` and does not decode `9`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Bad(u32);

impl Domain for Bad {}

impl WordCodec for Bad {
    type Word = u32;

    fn encode(&self) -> u32 {
        self.0
    }

    fn decode(word: &u32) -> Option<Self> {
        match *word {
            8 => Some(Self(7)),
            9 => None,
            word => Some(Self(word)),
        }
    }
}

#[test]
fn constructors_reject_keys_that_do_not_round_trip() {
    let keys = vec![Bad(1), Bad(8)];
    let rejection = FrozenEliasFanoSet::try_from_sorted_unique(keys).unwrap_err();
    assert_eq!(rejection.error, EliasFanoError::CodecRoundTrip { index: 1 });
    assert_eq!(rejection.input, [Bad(1), Bad(8)]);
    assert_eq!(
        FrozenEliasFanoSet::try_from_iter([Bad(3), Bad(2), Bad(9)]).unwrap_err(),
        EliasFanoError::InvalidCode { index: 2 }
    );
    assert_eq!(
        FrozenEliasFanoMap::try_from_iter([(Bad(8), 'x')]).unwrap_err(),
        EliasFanoError::CodecRoundTrip { index: 0 }
    );
    assert_eq!(
        EliasFanoError::NotSortedUnique { index: 4 }.to_string(),
        "the key at input position 4 is not greater than the key before it"
    );
    // A query for a key that does not round-trip is a miss, not a panic.
    let set: FrozenEliasFanoSet<Bad> = [Bad(1), Bad(7), Bad(20)].into_iter().collect();
    assert!(!set.contains(&Bad(8)));
    assert_eq!(set.rank(&Bad(9)), 2);
}

#[test]
fn from_iter_sorts_and_removes_duplicates() {
    // [SET-REP]: the set depends on the members only, not on order or count.
    let shuffled = [7_u64, 1, 7, u64::MAX, 3, 1, 0, 3, 3];
    let set: FrozenEliasFanoSet<u64> = shuffled.into_iter().collect();
    let sorted = FrozenEliasFanoSet::try_from_sorted_unique(vec![0, 1, 3, 7, u64::MAX]).unwrap();
    assert_eq!(set, sorted);
    assert_eq!(hash_of(&set), hash_of(&sorted));
    assert_eq!(set.cmp(&sorted), std::cmp::Ordering::Equal);
    assert_eq!(FrozenEliasFanoSet::try_from_iter(shuffled).unwrap(), sorted);
    assert_eq!(
        format!("{set:?}"),
        format!("{:?}", BTreeSet::from(shuffled))
    );
    assert!(set < [0_u64, 2].into_iter().collect());
    assert_ne!(set, [0_u64, 1, 3, 7].into_iter().collect());
    assert_eq!(
        FrozenEliasFanoSet::<u64>::new(),
        FrozenEliasFanoSet::default()
    );
    assert!(ValueElements::values(&set).eq([0, 1, 3, 7, u64::MAX]));
    assert!((&set).into_iter().eq(set.iter()));

    // A map keeps the last value of a repeated key, as `BTreeMap` does.
    let entries = [
        (5_u32, 'a'),
        (1, 'b'),
        (5, 'c'),
        (9, 'd'),
        (1, 'e'),
        (5, 'f'),
    ];
    let map: FrozenEliasFanoMap<u32, char> = entries.into_iter().collect();
    let oracle = BTreeMap::from(entries);
    assert!(
        map.iter()
            .eq(oracle.iter().map(|(&key, value)| (key, value)))
    );
    assert_eq!(format!("{map:?}"), format!("{oracle:?}"));
    assert_eq!(map.values(), ['e', 'f', 'd']);
}

#[test]
fn map_lookups_match_btreemap_and_share_the_key_set() {
    let mut rng = Rng(0x004D_4150);
    let entries: Vec<(u64, u32)> = (0..2_000)
        .map(|_| (rng.next() % 50_000, rng.next_u32()))
        .collect();
    let oracle: BTreeMap<u64, u32> = entries.iter().copied().collect();
    let map: FrozenEliasFanoMap<u64, u32> = entries.iter().copied().collect();

    assert_eq!(map.len(), oracle.len());
    assert_eq!(Len::len(&map), oracle.len());
    assert!(!map.is_empty());
    for query in 0..50_010 {
        let expected = oracle.get(&query);
        assert_eq!(map.get(&query), expected);
        assert_eq!(map.contains_key(&query), expected.is_some());
        assert_eq!(ValueRef::get_ref(&map, &query), expected);
        assert_eq!(LookupValue::get_value(&map, &query), expected.copied());
    }
    for (index, (&key, value)) in oracle.iter().enumerate() {
        assert_eq!(map.get_index(index), Some((key, value)));
        assert_eq!(RankSelect::rank(&map, &key), index);
        assert_eq!(RankSelect::select(&map, index), Some(key));
    }
    assert_eq!(map.get_index(oracle.len()), None);
    assert_eq!(RankSelect::next_geq(&map, &50_001), None);
    assert_eq!(
        RankSelect::prev_leq(&map, &u64::MAX),
        oracle.keys().next_back().copied()
    );

    let queries = [0_u64, 17, 49_999, 50_000];
    let mut out = [None; 4];
    map.get_batch(&queries, &mut out);
    assert!(
        out.iter()
            .zip(&queries)
            .all(|(found, key)| *found == oracle.get(key))
    );

    // `keys_set` is the map's own key storage, and the map stores nothing
    // beside it but the values: no rank index.
    let keys = map.keys_set();
    assert!(map.shares_storage_with(&keys));
    assert!(keys.shares_storage_with(map.keys()));
    assert!(keys.iter().eq(oracle.keys().copied()));
    assert_eq!(
        map.heap_bytes(),
        keys.heap_bytes() + map.len() * size_of::<u32>()
    );
    let mut present = [false; 4];
    keys.contains_batch(&queries, &mut present);
    assert!(
        present
            .iter()
            .zip(&queries)
            .all(|(found, key)| *found == oracle.contains_key(key))
    );
    assert_eq!(
        keys.count_present(&queries),
        present.iter().filter(|found| **found).count()
    );

    // An equal set built separately does not share storage.
    let rebuilt: FrozenEliasFanoSet<u64> = oracle.keys().copied().collect();
    assert_eq!(rebuilt, keys);
    assert!(!map.shares_storage_with(&rebuilt));

    let clone = map.clone();
    assert_eq!(clone, map);
    assert_eq!(hash_of(&clone), hash_of(&map));
    assert!(clone.shares_storage_with(&keys));
    let empty = FrozenEliasFanoMap::<u64, u32>::default();
    assert_eq!((empty.len(), empty.get(&0)), (0, None));
    assert_ne!(empty, map);
}

#[test]
fn the_profile_projects_to_the_engines_and_they_are_snapshot_values() {
    fn snapshot<T: SnapshotValue>() {}
    fn side<T: SnapshotValue + SnapshotBimapSide>() {}
    fn set_engine<E: FrozenSetEngine<Key = u64, Profile = EliasFano>>(_: &E) {}
    fn map_engine<E: FrozenMapEngine<Key = u64, Value = char, Profile = EliasFano>>(_: &E) {}

    let set: <EliasFano as SetProfile<u64>>::Frozen = [2_u64, 1].into_iter().collect();
    let _: &FrozenEliasFanoSet<u64> = &set;
    set_engine(&set);
    let map: <EliasFano as MapProfile<u64>>::Frozen<char> = [(2_u64, 'b')].into_iter().collect();
    let _: &FrozenEliasFanoMap<u64, char> = &map;
    map_engine(&map);
    let _: Option<&<EliasFano as BimapSideProfile<TraceId>>::Side> =
        None::<&EliasFanoBimapSide<TraceId>>;

    snapshot::<FrozenEliasFanoSet<u64>>();
    snapshot::<FrozenEliasFanoSet<TraceId>>();
    snapshot::<FrozenEliasFanoMap<u64, Vec<String>>>();
    snapshot::<BimapEngine<EliasFanoBimapSide<u64>, EliasFanoBimapSide<TraceId>>>();
    side::<EliasFanoBimapSide<u32>>();
    assert_eq!(format!("{EliasFano:?}"), "EliasFano");
}

type Ef = EliasFanoBimapSide<u32>;
type Stored = OrderedBimapSide<u32>;

#[test]
fn bimap_side_keeps_pairs_ranks_and_a_shared_key_set() {
    for input in [&[9_u32, 1, 7, u32::MAX, 0][..], &[1, 7, 9], &[5], &[]] {
        let side = Ef::plan_from_keys(&(), input, |key| key).unwrap();
        assert_eq!(side.side_len(), input.len());
        let set = side.key_set();
        assert!(set.shares_storage_with(&side.keys_set()));
        assert!(set.iter().eq(BTreeSet::from_iter(input.iter().copied())));
        for (pair, &key) in input.iter().enumerate() {
            let view: u32 = side.key_view_at(pair);
            assert_eq!(view, key);
            assert_eq!(side.decoded_key_at(pair), key);
            assert_eq!(side.pair_of(&key), Some(pair));
        }
        assert_eq!(side.pair_of(&10), None);
        for (rank, key) in set.iter().enumerate() {
            assert_eq!(side.key_view_at(side.sorted_pair(rank)), key);
        }
        // Pairs already in key order need no permutation.
        let permutation_bytes = side.heap_bytes() - set.heap_bytes();
        let expected = if input.is_sorted() {
            0
        } else {
            2 * 4 * input.len()
        };
        assert_eq!(permutation_bytes, expected);
        let committed = Ef::commit(side, input.to_vec());
        assert!(committed.into_keys().eq(input.iter().copied()));
    }
    let side = Ef::plan_from_keys(&(), &[4_u32, 2], |key| key).unwrap();
    let union = side.plan_union(&[2_u32, 4, 8]).unwrap();
    assert!(union.into_keys().eq([2, 4, 8]));
    assert!(format!("{side:?}").starts_with("EliasFanoBimapSide { len: 2"));
}

#[test]
fn bimap_planning_returns_the_input_and_names_the_failure() {
    type Map = BimapEngine<EliasFanoBimapSide<Bad>, Ef>;
    for (left, error) in [
        (
            [0, 0, 8],
            BimapError::LeftInvalid {
                index: 2,
                cause: SidePlanCause::Codec,
            },
        ),
        (
            [0, 0, 9],
            BimapError::LeftInvalid {
                index: 2,
                cause: SidePlanCause::Domain,
            },
        ),
        (
            [2, 1, 2],
            BimapError::LeftConflict {
                first: 0,
                second: 2,
            },
        ),
    ] {
        let pairs: Vec<_> = left.into_iter().map(Bad).zip(10..).collect();
        let ptr = pairs.as_ptr();
        let rejection = Map::try_from_pairs(pairs).unwrap_err();
        assert_eq!(rejection.error, error);
        assert_eq!(rejection.input.as_ptr(), ptr);
        assert!(rejection.input.iter().map(|pair| pair.0.0).eq(left));
    }
    assert_eq!(
        Ef::plan_from_keys(&(), &[99, 8, 99, 8], |key| key).unwrap_err(),
        SidePlanError::Duplicate {
            first: 0,
            second: 2
        }
    );
    let right = Map::try_from_pairs(vec![(Bad(1), 5), (Bad(2), 5)]).unwrap_err();
    assert_eq!(
        right.error,
        BimapError::RightConflict {
            first: 0,
            second: 1
        }
    );
}

#[test]
fn bimap_engine_pair_conformance_with_elias_fano_sides() {
    macro_rules! check {
        ($left:ty, $right:ty, $forward:expr, $back:expr) => {{
            type M = BimapEngine<$left, $right>;
            assert_bimap_pair_conformance!(
                [(9_u32, 40_u32), (2, 80), (6, 30)],
                |pairs| M::try_from_pairs(pairs).unwrap(),
                $forward,
                $back
            );
        }};
    }
    check!(Ef, Ef, |m: &M, l| m.decode_by_left(&l), |m: &M, r| m
        .decode_by_right(&r));
    check!(
        Ef,
        Stored,
        |m: &M, l| m.get_by_left(&l).copied(),
        |m: &M, r| m.decode_by_right(&r)
    );
    check!(Stored, Ef, |m: &M, l| m.decode_by_left(&l), |m: &M, r| m
        .get_by_right(&r)
        .copied());
}

#[test]
fn bimap_engine_views_hash_order_and_union_ignore_pair_numbers() {
    type M = BimapEngine<Ef, Ef>;
    let a = M::try_from_pairs(vec![(3, 8), (1, 5), (u32::MAX, 0)]).unwrap();
    let b = M::try_from_pairs(vec![(u32::MAX, 0), (1, 5), (3, 8)]).unwrap();
    assert!(a.sorted_pair_views().eq([(1, 5), (3, 8), (u32::MAX, 0)]));
    assert_eq!(a, b);
    assert_eq!(a.cmp(&b), std::cmp::Ordering::Equal);
    assert_eq!(hash_of(&a), hash_of(&b));
    assert_eq!(a.decode_by_left(&u32::MAX), Some(0));
    assert_eq!(a.decode_by_right(&0), Some(u32::MAX));
    assert_eq!(a.decode_by_left(&2), None);
    assert!(a.left_set().iter().eq([1, 3, u32::MAX]));
    assert!(a.right_set().iter().eq([0, 5, 8]));

    let more = M::try_from_pairs(vec![(7, 70), (3, 8)]).unwrap();
    let union = a.try_union_owned(more).unwrap();
    assert_eq!(union.len(), 4);
    assert_eq!(union.decode_by_right(&70), Some(7));
    assert!(
        union
            .sorted_pair_views()
            .eq([(1, 5), (3, 8), (7, 70), (u32::MAX, 0)])
    );

    // A union that maps one left key to two right keys returns both inputs.
    let clash = M::try_from_pairs(vec![(7, 71)]).unwrap();
    let rejection = union.try_union_owned(clash).unwrap_err();
    let (union, clash) = rejection.input;
    assert_eq!((union.len(), clash.len()), (4, 1));

    // The engine of the profile's sides is the same type.
    let _: &BimapEngine<
        <EliasFano as BimapSideProfile<u32>>::Side,
        <EliasFano as BimapSideProfile<u32>>::Side,
    > = &union;
}

#[cfg(feature = "int-set")]
mod int_set_bridge {
    use super::*;
    use frost_integer::integer::{EncodedBimapSide, FrozenIntSet, IntSetPolicy};

    #[test]
    fn keys_round_trip_between_elias_fano_and_int_sets() {
        let mut rng = Rng(0x0B21_D6E5);
        let mut keys: Vec<u64> = (0..4_000).map(|_| rng.next() >> 20).collect();
        keys.extend([0, u64::MAX]);
        for policy in [
            IntSetPolicy::sorted(),
            IntSetPolicy::roaring(),
            IntSetPolicy::chunked(),
        ] {
            let int_set = FrozenIntSet::try_from_iter(keys.iter().copied(), policy).unwrap();
            let succinct = FrozenEliasFanoSet::try_from_int_set(&int_set).unwrap();
            assert!(succinct.iter().eq(int_set.iter()));
            assert_eq!(succinct, keys.iter().copied().collect());
            let back = succinct.try_to_int_set(policy).unwrap();
            assert_eq!(back, int_set);
            assert_eq!(back.representation(), int_set.representation());
        }
        let empty = FrozenIntSet::<u32>::new();
        assert!(
            FrozenEliasFanoSet::try_from_int_set(&empty)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn elias_fano_and_encoded_sides_pair_in_one_bimap() {
        type Enc = EncodedBimapSide<u32>;
        macro_rules! check {
            ($left:ty, $right:ty) => {{
                type M = BimapEngine<$left, $right>;
                assert_bimap_pair_conformance!(
                    [(9_u32, 40_u32), (2, 80), (6, 30)],
                    |pairs| M::try_from_pairs(pairs).unwrap(),
                    |m: &M, l| m.decode_by_left(&l),
                    |m: &M, r| m.decode_by_right(&r)
                );
            }};
        }
        check!(Ef, Enc);
        check!(Enc, Ef);
    }
}
