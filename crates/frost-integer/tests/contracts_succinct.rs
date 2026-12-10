//! Parameterized P0 contract conformance suite for `frost-integer::succinct`
//! (`FrozenRankSelectBitSet`, `RankSelectLayout`, `ProbeCounts`,
//! `FrozenEliasFanoSet`, `FrozenEliasFanoMap`, `EliasFanoBimapSide`, and the
//! optional `int-set` bridge).
#![cfg(feature = "succinct")]
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::bimap::{BimapEngine, BimapError};
use frost_core::read::{
    BatchContains, Cardinality, Len, RankSelect, SetContains, ValueElements, ValueRef,
};
use frost_domain::{Domain, WordCodec};
use frost_integer::succinct::{
    EliasFanoBimapSide, EliasFanoError, FrozenEliasFanoMap, FrozenEliasFanoSet,
    FrozenRankSelectBitSet, ProbeCounts, RankSelectLayout,
};
use frost_test_support::contracts::exotic::RANK_SELECT_BOUNDARY_LENS;
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope};
use frost_test_support::trackers::DropTracked;
use frost_test_support::{
    assert_bimap_pair_conformance, assert_frost_batch, assert_frost_iter, assert_frost_queries,
    assert_frost_read, assert_frost_rejected, assert_frost_value, assert_rank_select,
};

type EfBimap = BimapEngine<EliasFanoBimapSide<u32>, EliasFanoBimapSide<i32>>;

#[test]
#[allow(clippy::too_many_lines)]
fn rank_select_bitset_boundary_iter_value_batch_and_layout_contracts() {
    let scope = ContractScope::new("FrozenRankSelectBitSet", "succinct");

    // Exhaustive `assert_rank_select!` across all 8 word/superblock boundary lengths
    // (`0, 1, 63, 64, 65, 511, 512, 513`) with multiple bit distributions!
    let mut fixtures: Vec<(&'static str, Vec<bool>)> = Vec::new();
    for &u in &RANK_SELECT_BOUNDARY_LENS {
        let all_zero = vec![false; u];
        let all_one = vec![true; u];
        let alternating: Vec<bool> = (0..u).map(|i| i % 2 == 0).collect();
        let edges_only: Vec<bool> = (0..u)
            .map(|i| i == 0 || i + 1 == u || i == 63 || i == 64 || i == 511 || i == 512)
            .collect();
        fixtures.push(("all_zero", all_zero));
        fixtures.push(("all_one", all_one));
        fixtures.push(("alternating", alternating));
        fixtures.push(("edges_only", edges_only));
    }

    assert_rank_select!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |bits: &[bool]| {
            let ones = bits.iter().enumerate().filter_map(|(i, &b)| b.then_some(i));
            FrozenRankSelectBitSet::try_from_ones(bits.len(), ones).expect("try_from_ones")
        },
        universe_len: FrozenRankSelectBitSet::universe_len,
        ones_count: |bs: &FrozenRankSelectBitSet| {
            let c = bs.cardinality();
            assert_eq!(c, usize::try_from(<FrozenRankSelectBitSet as Cardinality>::cardinality(bs)).unwrap());
            assert_eq!(bs.count_zeros(), bs.universe_len() - c);
            c
        },
        rank1: |bs: &FrozenRankSelectBitSet, pos: usize| {
            let mut p = ProbeCounts::default();
            let got = bs.rank1_counted(pos, &mut p);
            assert!(p.total() <= 9, "rank1 probes exceeded 9: {p:?}");
            assert_eq!(got, bs.rank1(pos));
            got
        },
        rank0: |bs: &FrozenRankSelectBitSet, pos: usize| {
            let mut p = ProbeCounts::default();
            let got = bs.rank0_counted(pos, &mut p);
            assert!(p.total() <= 9, "rank0 probes exceeded 9: {p:?}");
            assert_eq!(got, bs.rank0(pos));
            got
        },
        select1: |bs: &FrozenRankSelectBitSet, k: usize| {
            let mut p = ProbeCounts::default();
            let got = bs.select1_counted(k, &mut p);
            assert!(p.total() <= 20, "select1 probes exceeded 20: {p:?}");
            assert_eq!(got, bs.select1(k));
            got
        },
        select0: |bs: &FrozenRankSelectBitSet, k: usize| {
            let mut p = ProbeCounts::default();
            let got = bs.select0_counted(k, &mut p);
            assert!(p.total() <= 20, "select0 probes exceeded 20: {p:?}");
            assert_eq!(got, bs.select0(k));
            got
        },
    );

    // Value laws, iterator (`exact`, `fused`), `as_words`, `heap_bytes`, `RankSelectLayout`,
    // `CapacityExceeded`, and `BatchContains` (`B`).
    let empty = FrozenRankSelectBitSet::default();
    assert_eq!(empty, FrozenRankSelectBitSet::new());
    assert_eq!(empty.universe_len(), 0);
    assert_eq!(empty.cardinality(), 0);
    assert_eq!(empty.as_words(), &[0_u64; 0]);

    let bs_a = FrozenRankSelectBitSet::try_from_ones(130, [0_usize, 63, 64, 129, 999]).unwrap();
    let bs_b = FrozenRankSelectBitSet::try_from_words(
        130,
        vec![(1_u64 << 0) | (1_u64 << 63), 1_u64 << 0, 1_u64 << 1],
    )
    .unwrap();
    let bs_diff = FrozenRankSelectBitSet::try_from_ones(130, [1_usize, 64]).unwrap();
    assert!(bs_a.heap_bytes() > 0);
    assert_eq!(bs_a.as_words().len(), 3);

    assert_frost_value!(
        scope: scope.clone(),
        a: &bs_a,
        equal: &bs_b,
        different: &bs_diff,
        flags: [eq, hash],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &bs_a,
        observe: |b: &FrozenRankSelectBitSet| b.values().collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenRankSelectBitSet)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty),
        nonempty: &bs_a,
        check_debug: |_is_empty, compact, _pretty| {
            assert_ne!(compact, "");
        },
        flags: [debug],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        step: "rank_select_values",
        model: &[0_usize, 63, 64, 129],
        make_iter: || bs_a.values(),
        flags: [exact, fused],
    );
    assert_eq!(
        <FrozenRankSelectBitSet as ValueElements>::values(&bs_a).collect::<Vec<_>>(),
        vec![0, 63, 64, 129]
    );

    let qs = vec![0_usize, 1, 63, 64, 129, 130, 500];
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope,
        method: "contains_batch",
        receiver: &bs_a,
        queries: &qs,
        scalar: |b: &FrozenRankSelectBitSet, q: &usize| {
            let i = b.contains(*q);
            let t = <FrozenRankSelectBitSet as SetContains<usize>>::contains(b, q);
            assert_eq!(i, t);
            i
        },
        batch: |b: &FrozenRankSelectBitSet, qs: &[usize], out: &mut [bool]| {
            <FrozenRankSelectBitSet as BatchContains<usize>>::contains_batch(b, qs, out);
        },
        trait_batch: |b: &FrozenRankSelectBitSet, qs: &[usize], out: &mut [bool]| {
            <FrozenRankSelectBitSet as BatchContains<usize>>::contains_batch(b, qs, out);
        },
        oracle: |_idx, q: &usize| matches!(*q, 0 | 63 | 64 | 129),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // RankSelectLayout + CapacityExceeded error contract.
    assert_eq!(RankSelectLayout::for_universe(0).unwrap().max_bits(), 0);
    let layout = RankSelectLayout::for_universe(1 << 20).expect("1 MiB universe");
    assert!(layout.max_bits() * 4 <= 5 * (1 << 20));
    let over = RankSelectLayout::for_universe(FrozenRankSelectBitSet::MAX_UNIVERSE_LEN + 1)
        .expect_err("over u32::MAX");
    assert_eq!(
        over.universe_len,
        FrozenRankSelectBitSet::MAX_UNIVERSE_LEN + 1
    );
    assert_ne!(over.to_string(), "");
}

/// Broken codec wrapper to test `EliasFanoError::InvalidCode` and `CodecRoundTrip`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct FaultyKey(u32);

impl Domain for FaultyKey {}
impl WordCodec for FaultyKey {
    type Word = u32;
    fn encode(&self) -> u32 {
        match self.0 {
            999 => 999,
            888 => 777,
            x => x,
        }
    }
    fn decode(word: &u32) -> Option<Self> {
        match *word {
            999 => None,
            x => Some(Self(x)),
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn elias_fano_set_map_bimap_and_error_contracts() {
    let set_scope = ContractScope::new("FrozenEliasFanoSet", "succinct");

    // Read contract (`R`) across 0/1/2/3/17 + u128 full-span extremes `{0, u128::MAX}`!
    let fixtures: Vec<(&str, Vec<u128>)> = vec![
        ("empty", vec![]),
        ("singleton_zero", vec![0]),
        ("singleton_max", vec![u128::MAX]),
        ("pair_full_u128_span", vec![u128::MAX, 0]),
        ("triple_dups", vec![10, 5, 10, 100]),
        (
            "n17_spaced",
            (0_u128..17).map(|i| i * 1_000_003 + 7).collect(),
        ),
    ];
    assert_frost_read!(
        scope: set_scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u128>| xs.iter().copied().collect::<FrozenEliasFanoSet<u128>>(),
        oracle: |xs: &Vec<u128>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: FrozenEliasFanoSet::len,
        trait_len: <FrozenEliasFanoSet<u128> as Len>::len,
        is_empty: FrozenEliasFanoSet::is_empty,
        trait_is_empty: <FrozenEliasFanoSet<u128> as Len>::is_empty,
        observe: |s: &FrozenEliasFanoSet<u128>| {
            let a: Vec<u128> = s.iter().collect();
            let b: Vec<u128> = s.into_iter().collect();
            let c: Vec<u128> = <FrozenEliasFanoSet<u128> as ValueElements>::values(s).collect();
            assert_eq!(a, b);
            assert_eq!(a, c);
            a
        },
        normalize: |v| v,
    );

    // Narrow & signed extremes (`u8`, `i8`, `i64`, `u64`).
    let i8_set: FrozenEliasFanoSet<i8> = [i8::MAX, i8::MIN, -1, 0, 1].into_iter().collect();
    assert_eq!(i8_set.first(), Some(i8::MIN));
    assert_eq!(i8_set.last(), Some(i8::MAX));
    assert_eq!(i8_set.iter().collect::<Vec<_>>(), vec![-128, -1, 0, 1, 127]);
    let i64_set: FrozenEliasFanoSet<i64> = [i64::MAX, i64::MIN, 0].into_iter().collect();
    assert_eq!(
        i64_set.iter().collect::<Vec<_>>(),
        vec![i64::MIN, 0, i64::MAX]
    );

    // Value laws (`Eq`, `Hash`, `Ord`, `Clone`, `Debug`) + iterator (`exact`, `fused`, `Iter::clone`, `Iter::fmt`).
    let empty: FrozenEliasFanoSet<u64> = FrozenEliasFanoSet::default();
    let sample: Vec<u64> = vec![1, 5, 10, 100, 10_000];
    let ef_a = FrozenEliasFanoSet::try_from_sorted_unique(sample.clone()).expect("sorted");
    let mut rev = sample.clone();
    rev.reverse();
    let ef_b: FrozenEliasFanoSet<u64> = rev.into_iter().collect();
    let ef_less: FrozenEliasFanoSet<u64> = [1_u64, 4, 10].into_iter().collect();
    let ef_more: FrozenEliasFanoSet<u64> = [1_u64, 6, 10].into_iter().collect();

    assert_frost_value!(
        scope: set_scope.clone(),
        a: &ef_a,
        equal: &ef_b,
        different: &ef_less,
        ascending: &[empty.clone(), ef_less.clone(), ef_a.clone(), ef_more],
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: set_scope.clone(),
        original: &ef_a,
        observe: |s: &FrozenEliasFanoSet<u64>| s.iter().collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenEliasFanoSet<u64>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: set_scope.clone(),
        empty: Some(&empty),
        nonempty: &ef_a,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );
    assert_frost_iter!(
        scope: set_scope.clone(),
        step: "elias_fano_iter",
        model: &sample,
        make_iter: || ef_a.iter(),
        flags: [exact, fused],
    );
    assert_eq!(ef_a.iter().clone().collect::<Vec<_>>(), sample);
    assert!(format!("{:?}", ef_a.iter()).contains("Iter"));

    // RankSelect queries (`rank`, `select`, `next_geq`, `prev_leq`, `position`) with UFCS parity (`X`).
    let q_fixtures: Vec<(&str, Vec<u64>)> = BOUNDARY_SIZES
        .iter()
        .map(|&n| {
            let label = match n {
                0 => "n0",
                1 => "n1",
                2 => "n2",
                3 => "n3",
                _ => "n17",
            };
            (label, (0..n as u64).map(|i| i * 50 + 10).collect())
        })
        .collect();
    assert_frost_queries!(
        scope: set_scope.clone(),
        step: "rank_select_next_prev",
        fixtures: &q_fixtures,
        build: |ks: &Vec<u64>| FrozenEliasFanoSet::try_from_sorted_unique(ks.clone()).unwrap(),
        queries: |ks: &Vec<u64>| {
            let mut qs = vec![0_u64, 9, 10, 11, 59, 60, 61, 100_000];
            qs.extend(ks.iter().copied());
            qs
        },
        query: |s: &FrozenEliasFanoSet<u64>, q: &u64| {
            (
                s.contains(q),
                s.rank(q),
                s.position(q),
                s.next_geq(q),
                s.prev_leq(q),
            )
        },
        trait_query: |s: &FrozenEliasFanoSet<u64>, q: &u64| {
            let rank = <FrozenEliasFanoSet<u64> as RankSelect<u64>>::rank(s, q);
            let contains = <FrozenEliasFanoSet<u64> as SetContains<u64>>::contains(s, q);
            let pos = contains.then_some(rank);
            let nge = <FrozenEliasFanoSet<u64> as RankSelect<u64>>::next_geq(s, q);
            let ple = <FrozenEliasFanoSet<u64> as RankSelect<u64>>::prev_leq(s, q);
            (contains, rank, pos, nge, ple)
        },
        model: |ks: &Vec<u64>, q: &u64| {
            let rank = ks.partition_point(|x| x < q);
            let contains = ks.binary_search(q).is_ok();
            let pos = contains.then_some(rank);
            let nge = ks.get(rank).copied();
            let ple = (rank + usize::from(contains))
                .checked_sub(1)
                .and_then(|i| ks.get(i).copied());
            (contains, rank, pos, nge, ple)
        },
        relation: |_q, obs, exp| {
            if obs == exp { Ok(()) } else { Err(format!("got {obs:?}, want {exp:?}")) }
        },
    );

    // BatchContains (`B`) on `FrozenEliasFanoSet`.
    let batch_qs = vec![0_u64, 1, 5, 6, 10, 10_000, 99_999];
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: set_scope.clone(),
        method: "contains_batch",
        receiver: &ef_a,
        queries: &batch_qs,
        scalar: |s: &FrozenEliasFanoSet<u64>, q: &u64| s.contains(q),
        batch: |s: &FrozenEliasFanoSet<u64>, qs: &[u64], out: &mut [bool]| {
            <FrozenEliasFanoSet<u64> as BatchContains<u64>>::contains_batch(s, qs, out);
        },
        trait_batch: |s: &FrozenEliasFanoSet<u64>, qs: &[u64], out: &mut [bool]| {
            <FrozenEliasFanoSet<u64> as BatchContains<u64>>::contains_batch(s, qs, out);
        },
        oracle: |_idx, q: &u64| sample.binary_search(q).is_ok(),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // Rejection recovery + `EliasFanoError` all 4 variants Display & source().
    assert_frost_rejected!(
        scope: set_scope,
        step: "ef_set_unsorted",
        fresh: |_tracker| {
            let ks = vec![10_u64, 20, 15];
            (ks.clone(), ks)
        },
        try_build: FrozenEliasFanoSet::<u64>::try_from_sorted_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &EliasFanoError| {
            assert_eq!(*err, EliasFanoError::NotSortedUnique { index: 2 });
            assert_ne!(err.to_string(), "");
            assert!(err.source().is_none());
        },
        identities: |v: &Vec<u64>| v.clone(),
        retry: |mut recovered: Vec<u64>, _tracker| {
            recovered.sort_unstable();
            let built = FrozenEliasFanoSet::try_from_sorted_unique(recovered).expect("retry");
            assert_eq!(built.len(), 3);
        },
    );

    assert_eq!(
        FrozenEliasFanoSet::try_from_iter([FaultyKey(1), FaultyKey(999)]),
        Err(EliasFanoError::InvalidCode { index: 1 })
    );
    assert_eq!(
        FrozenEliasFanoSet::try_from_iter([FaultyKey(1), FaultyKey(888)]),
        Err(EliasFanoError::CodecRoundTrip { index: 1 })
    );
    let cap = RankSelectLayout::for_universe(FrozenRankSelectBitSet::MAX_UNIVERSE_LEN + 1)
        .expect_err("over u32::MAX");
    let ef_cap: EliasFanoError = cap.into();
    assert!(ef_cap.source().is_some());
    for err in [
        EliasFanoError::InvalidCode { index: 0 },
        EliasFanoError::CodecRoundTrip { index: 1 },
        EliasFanoError::NotSortedUnique { index: 2 },
        ef_cap,
    ] {
        assert_ne!(err.to_string(), "");
    }

    // FrozenEliasFanoMap (`R`, `I`, `V`, `O` with `!Clone` DropTracked values).
    let map_scope = ContractScope::new("FrozenEliasFanoMap", "succinct");
    let map_fixtures: Vec<(&str, Vec<(u32, i32)>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![(5, 50)]),
        ("dups_last_wins", vec![(10, 1), (2, 2), (10, 99)]),
        (
            "n17",
            (0_u32..17).map(|i| (i * 11, i.cast_signed())).collect(),
        ),
    ];
    assert_frost_read!(
        scope: map_scope.clone(),
        fixtures: &map_fixtures,
        build: |xs: &Vec<(u32, i32)>| FrozenEliasFanoMap::try_from_iter(xs.iter().copied()).expect("ef map"),
        oracle: |xs: &Vec<(u32, i32)>| {
            let mut m = BTreeMap::new();
            for &(k, v) in xs {
                m.insert(k, v);
            }
            m.into_iter().collect()
        },
        len: FrozenEliasFanoMap::len,
        trait_len: <FrozenEliasFanoMap<u32, i32> as Len>::len,
        is_empty: FrozenEliasFanoMap::is_empty,
        trait_is_empty: <FrozenEliasFanoMap<u32, i32> as Len>::is_empty,
        observe: |m: &FrozenEliasFanoMap<u32, i32>| m.iter().map(|(k, &v)| (k, v)).collect(),
        normalize: |v| v,
    );

    let ef_map_empty: FrozenEliasFanoMap<u32, i32> = FrozenEliasFanoMap::default();
    let ef_map_a =
        FrozenEliasFanoMap::try_from_sorted_unique(vec![(1, 10), (5, 50), (9, 90)]).unwrap();
    let ef_map_b = FrozenEliasFanoMap::try_from_iter([(9, 90), (1, 10), (5, 50)]).unwrap();
    let ef_map_diff = FrozenEliasFanoMap::try_from_iter([(1, 10), (5, 51), (9, 90)]).unwrap();
    assert!(ef_map_a.shares_storage_with(&ef_map_a.keys_set()));
    assert_eq!(ef_map_a.keys().len(), 3);
    assert_eq!(ef_map_a.values(), &[10, 50, 90]);
    assert_eq!(ef_map_a.get_index(1), Some((5, &50)));
    assert_eq!(ef_map_a.get_index(3), None);
    assert!(ef_map_a.contains_key(&5) && !ef_map_a.contains_key(&6));
    assert_eq!(
        ef_map_a.get(&5),
        <FrozenEliasFanoMap<u32, i32> as ValueRef<u32>>::get_ref(&ef_map_a, &5)
    );
    assert!(ef_map_a.heap_bytes() > 0);

    assert_frost_value!(
        scope: map_scope.clone(),
        a: &ef_map_a,
        equal: &ef_map_b,
        different: &ef_map_diff,
        flags: [eq],
    );
    assert_frost_value!(
        scope: map_scope.clone(),
        original: &ef_map_a,
        observe: |m: &FrozenEliasFanoMap<u32, i32>| m.iter().map(|(k, &v)| (k, v)).collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenEliasFanoMap<u32, i32>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: map_scope.clone(),
        empty: Some(&ef_map_empty),
        nonempty: &ef_map_a,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );
    assert_frost_iter!(
        scope: map_scope.clone(),
        step: "ef_map_iter",
        model: &[(1_u32, 10_i32), (5, 50), (9, 90)],
        make_iter: || ef_map_a.iter().map(|(k, &v)| (k, v)),
        flags: [exact],
    );
    assert_frost_rejected!(
        scope: map_scope,
        step: "ef_map_unsorted_recovery",
        fresh: |tracker| {
            let entries = vec![
                (10_u32, tracker.track(1_u32)),
                (5_u32, tracker.track(2_u32)),
            ];
            (entries, vec![(10_u32, 1_u32), (5, 2)])
        },
        try_build: FrozenEliasFanoMap::<u32, DropTracked<u32>>::try_from_sorted_unique,
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &EliasFanoError| {
            assert_eq!(*err, EliasFanoError::NotSortedUnique { index: 1 });
        },
        identities: |v: &Vec<(u32, DropTracked<u32>)>| v.iter().map(|(k, v)| (*k, *v.value())).collect(),
        retry: |mut recovered: Vec<(u32, DropTracked<u32>)>, _tracker| {
            recovered.sort_by_key(|(k, _)| *k);
            let built = FrozenEliasFanoMap::try_from_sorted_unique(recovered).expect("retry");
            assert_eq!(built.len(), 2);
            drop(built);
        },
    );

    // EliasFanoBimapSide (`J` + union + conflict).
    let pairs = vec![(1_u32, -10_i32), (10, 0), (100, 10), (1_000, i32::MAX)];
    assert_bimap_pair_conformance!(
        pairs,
        |ps: Vec<(u32, i32)>| EfBimap::try_from_pairs(ps).expect("ef bimap"),
        |bm: &EfBimap, l: u32| bm.decode_by_left(&l),
        |bm: &EfBimap, r: i32| bm.decode_by_right(&r),
    );
    let bm1 = EfBimap::try_from_pairs(vec![(1_u32, 10_i32), (2, 20)]).unwrap();
    let bm2 = EfBimap::try_from_pairs(vec![(2_u32, 20_i32), (3, 30)]).unwrap();
    let merged = bm1.try_union(&bm2).expect("ef bimap union");
    assert_eq!(merged.len(), 3);
    assert_eq!(merged.decode_by_left(&3), Some(30));
    let (ls, _rs) = frost_core::bimap::__private::into_sides(merged);
    assert_eq!(ls.keys_set().len(), 3);
    assert!(ls.heap_bytes() > 0);
    let conflict = EfBimap::try_from_pairs(vec![(1_u32, 10_i32), (2, 10)]).expect_err("dup");
    assert!(matches!(
        conflict.error,
        BimapError::RightConflict {
            first: 0,
            second: 1
        }
    ));
}

#[cfg(feature = "int-set")]
#[test]
fn succinct_int_set_bridge_contracts() {
    use frost_integer::integer::{FrozenIntSet, IntSetPolicy};

    let int_set =
        FrozenIntSet::try_from_iter([0_u64, 5, 42, 10_000, u64::MAX], IntSetPolicy::auto())
            .expect("int set");
    let ef = FrozenEliasFanoSet::try_from_int_set(&int_set).expect("to elias fano");
    assert_eq!(
        ef.iter().collect::<Vec<_>>(),
        int_set.iter().collect::<Vec<_>>()
    );
    let round_trip = ef
        .try_to_int_set(IntSetPolicy::sorted())
        .expect("back to int set");
    assert_eq!(round_trip, int_set);
}
