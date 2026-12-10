//! Parameterized P0 contract conformance suite for `frost-integer` (`int-set`):
//! `FrozenIntSet` (all 4 backends + extremes + chunked container transitions),
//! `IntRankedKeys` & `IntRankedPolicy` (`[PLAN-PURE]`/`[PLAN-COMMIT]`/crossovers/
//! lossless recovery), `FrozenIntMap`, `FrozenIntBag`, `FrozenIntMultimap`,
//! `FrozenIntSetMultimap`, and `EncodedBimapSide`.
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::bimap::{BimapEngine, BimapError};
use frost_core::read::{
    BatchMultimapSliceRef, BatchValueRef, Cardinality, Len, MultimapSliceRef, SetContains,
    ValueElements, ValueRef,
};
use frost_integer::integer::{
    EncodedBimapSide, FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet,
    FrozenIntSetMultimap, IntBagBuildError, IntBagCountRepr, IntRankRepr, IntRankedKeys,
    IntRankedLayout, IntRankedPolicy, IntSetError, IntSetPolicy, IntSetRepr,
};
use frost_test_support::contracts::policy::{ObservedLayout, PolicyDecision};
use frost_test_support::contracts::{ContractScope, canonical_permutations};
use frost_test_support::trackers::{DropTracked, Operation, PanicSentinel};
use frost_test_support::{
    assert_backend_differential_parity, assert_bimap_pair_conformance, assert_frost_algebra,
    assert_frost_batch, assert_frost_iter, assert_frost_read, assert_frost_set_laws,
    assert_frost_value, assert_policy_crossovers, assert_policy_plan_matches_build,
    assert_policy_rejected_recovery,
};

const ALL_SET_POLICIES: [(&str, IntSetPolicy, IntSetRepr); 4] = [
    ("sorted", IntSetPolicy::sorted(), IntSetRepr::Sorted),
    ("dense", IntSetPolicy::dense(), IntSetRepr::Dense),
    ("roaring", IntSetPolicy::roaring(), IntSetRepr::Roaring),
    ("chunked", IntSetPolicy::chunked(), IntSetRepr::Chunked),
];

type IntBimap = BimapEngine<EncodedBimapSide<u32>, EncodedBimapSide<i32>>;
type UnwindSlot = Option<Vec<(u32, PanicSentinel<DropTracked<u32>>)>>;

#[derive(Clone, Debug)]
struct PlanCase {
    name: &'static str,
    keys: Vec<u32>,
    policy: IntRankedPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum StrategyTag {
    Sorted,
    Dense,
    Chunked,
}

#[derive(Clone, Copy, Debug)]
enum PolicyAxis {
    AutoContiguous,
    AutoTwoChunk,
    ForceSorted,
    ForceDense,
    ForceChunked,
    TightReject,
}

#[test]
#[allow(clippy::too_many_lines)]
fn int_set_read_iter_value_set_laws_and_extremes() {
    let scope = ContractScope::new("FrozenIntSet", "int-set");

    // Read contract (`R`) across 0/1/2/3/17 + u64 extremes.
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton_zero", vec![0]),
        ("singleton_max", vec![u64::MAX]),
        ("pair_extremes", vec![u64::MAX, u64::MIN]),
        ("triple_dups", vec![10, 5, 10, 20]),
        ("n17", (0_u64..17).map(|i| i * 7 + 3).collect()),
    ];
    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| FrozenIntSet::try_from_iter(xs.iter().copied(), IntSetPolicy::auto()).expect("set"),
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: |s: &FrozenIntSet<u64>| usize::try_from(s.cardinality()).expect("small"),
        trait_len: |s: &FrozenIntSet<u64>| usize::try_from(<FrozenIntSet<u64> as Cardinality>::cardinality(s)).expect("small"),
        is_empty: FrozenIntSet::is_empty,
        trait_is_empty: |s: &FrozenIntSet<u64>| <FrozenIntSet<u64> as Cardinality>::cardinality(s) == 0,
        observe: |s: &FrozenIntSet<u64>| {
            let a: Vec<u64> = s.iter().collect();
            let b: Vec<u64> = s.into_iter().collect();
            let c: Vec<u64> = <FrozenIntSet<u64> as ValueElements>::values(s).collect();
            assert_eq!(a, b);
            assert_eq!(a, c);
            a
        },
        normalize: |v| v,
    );

    // Signed and narrow integer extremes (`u8`, `i8`, `i64`, `u64`).
    let u8_ext: FrozenIntSet<u8> = [u8::MIN, 1, 127, 128, u8::MAX].into_iter().collect();
    assert_eq!(u8_ext.bounds(), Some((u8::MIN, u8::MAX)));
    assert_eq!(u8_ext.iter().collect::<Vec<_>>(), vec![0, 1, 127, 128, 255]);

    let i8_ext: FrozenIntSet<i8> = [i8::MAX, 0, i8::MIN, -1, 1].into_iter().collect();
    assert_eq!(i8_ext.bounds(), Some((i8::MIN, i8::MAX)));
    assert_eq!(i8_ext.iter().collect::<Vec<_>>(), vec![-128, -1, 0, 1, 127]);

    let i64_ext: FrozenIntSet<i64> = [i64::MAX, i64::MIN, -1, 0, 1].into_iter().collect();
    assert_eq!(i64_ext.bounds(), Some((i64::MIN, i64::MAX)));
    assert_eq!(
        i64_ext.iter().collect::<Vec<_>>(),
        vec![i64::MIN, -1, 0, 1, i64::MAX]
    );

    // Value laws (`Eq`, `Hash`, `Ord`, `Clone`, `Debug`) across DIFFERENT backends!
    let empty = FrozenIntSet::<u64>::new();
    let sample = vec![2_u64, 5, 9, 17, 64, 128];
    let s_sorted =
        FrozenIntSet::try_from_iter(sample.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let s_dense =
        FrozenIntSet::try_from_iter(sample.iter().copied(), IntSetPolicy::dense()).unwrap();
    let s_roaring =
        FrozenIntSet::try_from_iter(sample.iter().copied(), IntSetPolicy::roaring()).unwrap();
    let s_chunked =
        FrozenIntSet::try_from_iter(sample.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let s_less = FrozenIntSet::try_from_iter([2_u64, 5, 8], IntSetPolicy::sorted()).unwrap();
    let s_more = FrozenIntSet::try_from_iter([2_u64, 5, 10], IntSetPolicy::dense()).unwrap();

    for other in [&s_dense, &s_roaring, &s_chunked] {
        assert_frost_value!(
            scope: scope.clone(),
            a: &s_sorted,
            equal: other,
            different: &s_less,
            ascending: &[empty.clone(), s_less.clone(), s_sorted.clone(), s_more.clone()],
            flags: [eq, hash, ord],
        );
    }
    assert_frost_value!(
        scope: scope.clone(),
        original: &s_chunked,
        observe: |s: &FrozenIntSet<u64>| s.iter().collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenIntSet<u64>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty),
        nonempty: &s_sorted,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );

    // Iterator contracts (`IntSetIter`, `EncodedValues`, `__private::WordRuns`) across all 4 backends.
    for (name, policy, expected_repr) in ALL_SET_POLICIES {
        let set = FrozenIntSet::try_from_iter(sample.iter().copied(), policy).unwrap();
        assert_eq!(set.representation(), expected_repr);
        assert_frost_iter!(
            scope: ContractScope::new("FrozenIntSet", name),
            step: "int_set_iter",
            model: &sample,
            make_iter: || set.iter(),
            flags: [fused],
        );
        assert_frost_iter!(
            scope: ContractScope::new("EncodedValues", name),
            step: "encoded_values",
            model: &sample,
            make_iter: || set.encoded_values(),
            flags: [fused],
        );
        assert_eq!(set.iter().clone().count(), sample.len());
        assert_eq!(set.encoded_values().clone().count(), sample.len());
        assert_eq!(set.clone(), set);
        assert_eq!((&set).into_iter().count(), sample.len());
        assert!(format!("{:?}", set.iter()).contains("IntSetIter"));
        assert!(format!("{:?}", set.encoded_values()).contains("EncodedValues"));
        let runs = frost_integer::__private::word_runs(&set);
        assert!(format!("{runs:?}").contains("WordRuns"));
        assert_eq!(runs.clone().count(), runs.count());
        let stats = set.statistics();
        assert_eq!(stats.cardinality, sample.len() as u64);
        assert_eq!(set.try_len(), Some(sample.len()));
        assert!(set.payload_bytes() > 0);
        let _ = set.contiguous_payload_bytes();
        let converted = set
            .with_policy(IntSetPolicy::sorted())
            .expect("with_policy");
        assert_eq!(converted, set);
    }
    let from_enc = FrozenIntSet::<u32>::try_from_encoded([10_u32, 20, 30], IntSetPolicy::auto())
        .expect("try_from_encoded");
    assert_eq!(from_enc.iter().collect::<Vec<_>>(), vec![10, 20, 30]);
    let def_rk = IntRankedKeys::<u32>::default();
    assert!(def_rk.is_empty());
    assert_eq!(def_rk.clone().len(), 0);
    assert!(format!("{def_rk:?}").contains("IntRankedKeys"));
    let rk = IntRankedKeys::try_from_keys(vec![10_u32, 20, 30], IntRankedPolicy::dense()).unwrap();
    let mut ranks = [0_usize; 4];
    rk.rank_batch(&[10, 15, 20, 30], &mut ranks);
    assert_eq!(ranks, [0, IntRankedKeys::<u32>::MISS, 1, 2]);
    assert!(rk.shares_storage_with(&rk.keys_set()));

    // Complete Boolean set algebra (`assert_frost_set_laws!`) across ALL FOUR backends.
    for (name, policy, _) in ALL_SET_POLICIES {
        assert_frost_set_laws!(
            scope: ContractScope::new("FrozenIntSet", name),
            universe: &[0, 1, 2, 3],
            build: |xs: &[u64]| FrozenIntSet::try_from_iter(xs.iter().copied(), policy).expect("build"),
            project: |s: &FrozenIntSet<u64>| s.iter().collect(),
            union: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| l.union(r),
            intersection: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| l.intersection(r),
            difference: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| l.difference(r),
            symmetric_difference: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| l.symmetric_difference(r),
            union_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.union_len(r)).unwrap(),
            intersection_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.intersection_len(r)).unwrap(),
            difference_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.difference_len(r)).unwrap(),
            symmetric_difference_count: |l: &FrozenIntSet<u64>, r: &FrozenIntSet<u64>| usize::try_from(l.symmetric_difference_len(r)).unwrap(),
            is_subset: FrozenIntSet::is_subset,
            is_superset: FrozenIntSet::is_superset,
            is_disjoint: FrozenIntSet::is_disjoint,
        );
    }

    // Differential backend parity (`assert_backend_differential_parity!`): Sorted vs Dense/Roaring/Chunked.
    let parity_cases = vec![
        ("sparse_wide", vec![0_u64, 7, 15, 31, 63, 64, 127]),
        ("empty", vec![]),
        ("singleton", vec![42_u64]),
    ];
    for (name, ext_policy) in [
        ("dense", IntSetPolicy::dense()),
        ("roaring", IntSetPolicy::roaring()),
        ("chunked", IntSetPolicy::chunked()),
    ] {
        assert_backend_differential_parity!(
            scope: ContractScope::new("FrozenIntSetParity", name),
            cases: &parity_cases,
            materialize: |xs: &Vec<u64>| xs.clone(),
            build_native: |xs: Vec<u64>| FrozenIntSet::try_from_iter(xs, IntSetPolicy::sorted()).unwrap(),
            build_external: |xs: Vec<u64>| FrozenIntSet::try_from_iter(xs, ext_policy).unwrap(),
            make_model: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<u64>>(),
            operations: |_| vec![0_u64, 1, 7, 15, 42, 63, 64, 127, 128],
            observe_inherent: |set: &FrozenIntSet<u64>, q: &u64| set.contains(q),
            observe_ufcs: |set: &FrozenIntSet<u64>, q: &u64| <FrozenIntSet<u64> as SetContains<u64>>::contains(set, q),
            compare_relation: |q, model: &BTreeSet<u64>, native: &FrozenIntSet<u64>, obs_i: &bool, _obs_t: &bool| {
                let want = model.contains(q);
                if *obs_i == want && native.contains(q) == want {
                    Ok(())
                } else {
                    Err(format!("parity mismatch at {q}: got {obs_i}, expected {want}"))
                }
            },
        );
    }
}

#[test]
fn int_set_chunked_container_matrix_and_policy_errors() {
    // High-yield coverage target (`chunked.rs` & `storage.rs`):
    // Exercise empty, sparse (Array), dense (Bitmap > 4096), and full (65_536 elements)
    // 16-bit chunks across high-word transition (chunk 0 vs chunk 1), in BOTH operand orders!
    let sparse_c0: Vec<u32> = (0_u32..50).map(|i| i * 3).collect();
    let dense_c0: Vec<u32> = (0_u32..6_000).map(|i| i * 2).collect();
    let full_c0: Vec<u32> = (0_u32..=65_535).collect();
    let sparse_c1: Vec<u32> = (0_u32..40).map(|i| 65_536 + i * 5).collect();
    let dense_c1: Vec<u32> = (0_u32..5_500).map(|i| 65_536 + i * 2 + 1).collect();
    let full_c1: Vec<u32> = (65_536_u32..=131_071).collect();

    let mut mix_a = sparse_c0.clone();
    mix_a.extend(&dense_c1);
    let mut mix_b = dense_c0.clone();
    mix_b.extend(&full_c1);
    let mut mix_c = full_c0.clone();
    mix_c.extend(&sparse_c1);

    let fixtures: Vec<Vec<u32>> = vec![vec![], sparse_c0, dense_c0, full_c0, mix_a, mix_b, mix_c];
    let sets: Vec<(FrozenIntSet<u32>, BTreeSet<u32>)> = fixtures
        .into_iter()
        .map(|vals| {
            let set = FrozenIntSet::try_from_iter(vals.iter().copied(), IntSetPolicy::chunked())
                .expect("chunked");
            assert_eq!(set.representation(), IntSetRepr::Chunked);
            let oracle: BTreeSet<u32> = vals.into_iter().collect();
            (set, oracle)
        })
        .collect();

    for (i, (lhs, l_or)) in sets.iter().enumerate() {
        for (j, (rhs, r_or)) in sets.iter().enumerate() {
            // Check counts and predicates for every pair (7x7 = 49 combinations across Empty/Array/Bitmap/Full).
            let u_len = l_or.union(r_or).count() as u64;
            let i_len = l_or.intersection(r_or).count() as u64;
            let d_len = l_or.difference(r_or).count() as u64;
            let sd_len = l_or.symmetric_difference(r_or).count() as u64;

            assert_eq!(lhs.union_len(rhs), u_len, "union_len ({i},{j})");
            assert_eq!(lhs.intersection_len(rhs), i_len, "inter_len ({i},{j})");
            assert_eq!(lhs.difference_len(rhs), d_len, "diff_len ({i},{j})");
            assert_eq!(
                lhs.symmetric_difference_len(rhs),
                sd_len,
                "symdiff_len ({i},{j})"
            );
            assert_eq!(lhs.is_subset(rhs), l_or.is_subset(r_or), "subset ({i},{j})");
            assert_eq!(
                lhs.is_disjoint(rhs),
                l_or.is_disjoint(r_or),
                "disjoint ({i},{j})"
            );

            // Materialize all four operations on representative cross-container combinations.
            if i == j || (i + j) % 2 == 0 {
                let u = lhs
                    .union_with_policy(rhs, IntSetPolicy::chunked())
                    .expect("u");
                let inter = lhs
                    .intersection_with_policy(rhs, IntSetPolicy::chunked())
                    .expect("i");
                let diff = lhs
                    .difference_with_policy(rhs, IntSetPolicy::chunked())
                    .expect("d");
                let sym = lhs
                    .symmetric_difference_with_policy(rhs, IntSetPolicy::chunked())
                    .expect("sd");
                assert_eq!(u.cardinality(), u_len);
                assert_eq!(inter.cardinality(), i_len);
                assert_eq!(diff.cardinality(), d_len);
                assert_eq!(sym.cardinality(), sd_len);
                // Spot check boundaries & chunk seam (0, 1, 65535, 65536, 131071).
                for probe in [0_u32, 1, 3, 65_535, 65_536, 65_537, 131_071] {
                    assert_eq!(
                        u.contains(&probe),
                        l_or.contains(&probe) || r_or.contains(&probe)
                    );
                    assert_eq!(
                        inter.contains(&probe),
                        l_or.contains(&probe) && r_or.contains(&probe)
                    );
                    assert_eq!(
                        diff.contains(&probe),
                        l_or.contains(&probe) && !r_or.contains(&probe)
                    );
                    assert_eq!(
                        sym.contains(&probe),
                        l_or.contains(&probe) ^ r_or.contains(&probe)
                    );
                }
                assert!(u.shared_chunks(lhs) <= u.chunk_count());
            }
        }
    }

    // Exercise explicit policy rejections (`DenseBudgetExceeded`, `RoaringPartitionLimit`).
    let wide = [0_u64, 1_u64 << 40, 2_u64 << 40];
    let dense_err = FrozenIntSet::try_from_iter(wide, IntSetPolicy::dense().with_dense_budget(64))
        .expect_err("dense budget exceeded");
    assert!(matches!(dense_err, IntSetError::DenseBudgetExceeded { .. }));

    let roar_err = FrozenIntSet::try_from_iter(
        wide,
        IntSetPolicy::roaring().with_roaring_partition_limit(1),
    )
    .expect_err("roaring partition limit");
    assert!(matches!(
        roar_err,
        IntSetError::RoaringPartitionLimit { .. }
    ));
}

#[test]
#[allow(clippy::too_many_lines)]
fn int_ranked_policy_plan_crossovers_and_rejected_recovery() {
    let scope = ContractScope::new("IntRankedPolicy", "int-set");

    let to_tag = |r: IntRankRepr| match r {
        IntRankRepr::SortedZeroCost => StrategyTag::Sorted,
        IntRankRepr::DenseSuperblocks => StrategyTag::Dense,
        IntRankRepr::ChunkedDirectory => StrategyTag::Chunked,
        _ => unreachable!(),
    };

    let make_decision = |prices: frost_integer::integer::IntRankedPrices| {
        let reprs = [
            IntRankRepr::SortedZeroCost,
            IntRankRepr::DenseSuperblocks,
            IntRankRepr::ChunkedDirectory,
        ];
        let mut eligible = Vec::new();
        let mut rejected = Vec::new();
        for r in reprs {
            if prices.price(r).is_eligible() {
                eligible.push(r);
            } else {
                rejected.push((r, "budget_exceeded".to_owned()));
            }
        }
        let sel = prices.selected();
        let sel_price = prices.price(sel);
        assert!(
            prices.ledger().peak() >= sel_price.total_bytes(),
            "staging peak must be at least the selected layout bytes"
        );
        let sel_backend = match sel {
            IntRankRepr::SortedZeroCost => IntSetRepr::Sorted,
            IntRankRepr::DenseSuperblocks => IntSetRepr::Dense,
            IntRankRepr::ChunkedDirectory => IntSetRepr::Chunked,
            _ => unreachable!(),
        };
        let retained = match sel {
            IntRankRepr::SortedZeroCost | IntRankRepr::DenseSuperblocks => {
                u64::try_from(sel_price.total_bytes()).unwrap_or(u64::MAX)
            }
            // Chunked total_bytes includes crate-private Arc<Container> struct overhead;
            // verify positivity here and compare public layout/eligibility independently.
            IntRankRepr::ChunkedDirectory => {
                assert!(sel_price.total_bytes() > 0 || prices.distinct_keys() == 0);
                0
            }
            _ => unreachable!(),
        };
        PolicyDecision {
            selected_backend: sel_backend,
            selected_strategy: to_tag(sel),
            eligible_candidates: eligible
                .into_iter()
                .map(|r| match r {
                    IntRankRepr::SortedZeroCost => IntSetRepr::Sorted,
                    IntRankRepr::DenseSuperblocks => IntSetRepr::Dense,
                    IntRankRepr::ChunkedDirectory => IntSetRepr::Chunked,
                    _ => unreachable!(),
                })
                .collect(),
            rejected_candidates: rejected
                .into_iter()
                .map(|(r, reason)| {
                    (
                        match r {
                            IntRankRepr::SortedZeroCost => IntSetRepr::Sorted,
                            IntRankRepr::DenseSuperblocks => IntSetRepr::Dense,
                            IntRankRepr::ChunkedDirectory => IntSetRepr::Chunked,
                            _ => unreachable!(),
                        },
                        reason,
                    )
                })
                .collect(),
            estimated_retained_bytes: retained,
            estimated_staging_bytes: 0,
            fallback_reason: None,
        }
    };

    // Independent spec oracle for u32 dense retained bytes (storage + 512-bit superblocks).
    let dense_retained_u32 = |low: u32, high: u32| -> u64 {
        let base = u64::from(low) & !63;
        let words = (u64::from(high) - base) / 64 + 1;
        let superblocks = words.div_ceil(8);
        words * 8 + superblocks * 4
    };
    let all_three_eligible = vec![IntSetRepr::Sorted, IntSetRepr::Dense, IntSetRepr::Chunked];
    let dense_rejected_only = vec![(IntSetRepr::Dense, "budget_exceeded".to_owned())];
    let sorted_and_chunked = vec![IntSetRepr::Sorted, IntSetRepr::Chunked];

    let dense_keys: Vec<u32> = (0_u32..512).collect();
    let sparse_keys: Vec<u32> = (0_u32..17).map(|i| i * 100_000).collect();
    let two_chunk_bitmap_keys: Vec<u32> = (0_u32..4_097)
        .chain((0_u32..4_097).map(|i| (10_000_u32 << 16) + i))
        .collect();
    let cases: Vec<(&str, PlanCase)> = vec![
        (
            "auto_sparse_sorted",
            PlanCase {
                name: "auto_sparse_sorted",
                keys: sparse_keys.clone(),
                policy: IntRankedPolicy::auto(),
            },
        ),
        (
            "auto_dense_window",
            PlanCase {
                name: "auto_dense_window",
                keys: dense_keys.clone(),
                policy: IntRankedPolicy::auto(),
            },
        ),
        (
            "auto_two_chunk_bitmap",
            PlanCase {
                name: "auto_two_chunk_bitmap",
                keys: two_chunk_bitmap_keys.clone(),
                policy: IntRankedPolicy::auto(),
            },
        ),
        (
            "forced_chunked",
            PlanCase {
                name: "forced_chunked",
                keys: dense_keys.clone(),
                policy: IntRankedPolicy::chunked(),
            },
        ),
    ];

    assert_policy_plan_matches_build!(
        scope: scope.clone(),
        cases: &cases,
        fresh: |c: &PlanCase| c.keys.clone(),
        permutations: |c: &PlanCase| canonical_permutations(&c.keys),
        plan_ref: |c: &PlanCase, input: &Vec<u32>| {
            let prices = IntRankedKeys::price_keys(input, c.policy).expect("price_keys");
            make_decision(prices)
        },
        explain_ref: |c: &PlanCase, input: &Vec<u32>| {
            let prices = IntRankedKeys::price_keys(input, c.policy).expect("price_keys");
            format!("{prices:?}")
        },
        build_owned: |c: &PlanCase, input: Vec<u32>| {
            IntRankedKeys::try_from_keys(input, c.policy).expect("try_from_keys")
        },
        observe_layout: |built: &IntRankedKeys<u32>| ObservedLayout {
            backend: built.representation(),
            strategy: to_tag(built.rank_repr()),
            observed_bytes: (built.rank_repr() != IntRankRepr::ChunkedDirectory)
                .then_some(built.payload_bytes() + built.rank_bytes() as u64),
            fallback_reason: None,
        },
        observe_queries: |c: &PlanCase, built: &IntRankedKeys<u32>| {
            let mut sorted = c.keys.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(built.len(), sorted.len());
            for (rank, k) in sorted.iter().enumerate() {
                assert_eq!(built.rank(k), Some(rank));
            }
        },
        // Hand-derived independent oracle (zero calls to `IntRankedKeys::price_keys`).
        expected: |c: &PlanCase| match c.name {
            "auto_sparse_sorted" => PolicyDecision {
                selected_backend: IntSetRepr::Sorted,
                selected_strategy: StrategyTag::Sorted,
                eligible_candidates: all_three_eligible.clone(),
                rejected_candidates: vec![],
                estimated_retained_bytes: 17 * 4,
                estimated_staging_bytes: 0,
                fallback_reason: None,
            },
            "auto_dense_window" => PolicyDecision {
                selected_backend: IntSetRepr::Dense,
                selected_strategy: StrategyTag::Dense,
                eligible_candidates: all_three_eligible.clone(),
                rejected_candidates: vec![],
                estimated_retained_bytes: dense_retained_u32(0, 511),
                estimated_staging_bytes: 0,
                fallback_reason: None,
            },
            "auto_two_chunk_bitmap" => PolicyDecision {
                selected_backend: IntSetRepr::Chunked,
                selected_strategy: StrategyTag::Chunked,
                eligible_candidates: sorted_and_chunked.clone(),
                rejected_candidates: dense_rejected_only.clone(),
                estimated_retained_bytes: 0,
                estimated_staging_bytes: 0,
                fallback_reason: None,
            },
            "forced_chunked" => PolicyDecision {
                selected_backend: IntSetRepr::Chunked,
                selected_strategy: StrategyTag::Chunked,
                eligible_candidates: all_three_eligible.clone(),
                rejected_candidates: vec![],
                estimated_retained_bytes: 0,
                estimated_staging_bytes: 0,
                fallback_reason: None,
            },
            other => panic!("unexpected plan case {other}"),
        },
    );

    // Policy crossovers (`assert_policy_crossovers!`): sweep real Auto crossovers:
    // - `n = 2 -> 3` on `AutoContiguous` (`Sorted` -> `Dense` when `dense 12B <= sorted 12B`)
    // - `n = 4096 -> 4097` per chunk on `AutoTwoChunk` (`Sorted` -> `Chunked` when chunks
    //   transition from array to bitmap containers while `Dense` exceeds the 8 MiB dense cap)
    // All 3 winners (`Sorted`, `Dense`, `Chunked`) are satisfied strictly by `Auto` axes!
    let axes = [
        PolicyAxis::AutoContiguous,
        PolicyAxis::AutoTwoChunk,
        PolicyAxis::ForceSorted,
        PolicyAxis::ForceDense,
        PolicyAxis::ForceChunked,
        PolicyAxis::TightReject,
    ];
    let winners = [
        StrategyTag::Sorted,
        StrategyTag::Dense,
        StrategyTag::Chunked,
    ];
    assert_policy_crossovers!(
        scope: scope.clone(),
        thresholds: &[2, 4_096],
        axes: &axes,
        required_winners: &winners,
        auto_axis: |axis: &PolicyAxis| {
            matches!(axis, PolicyAxis::AutoContiguous | PolicyAxis::AutoTwoChunk)
        },
        make_case: |n: usize, axis: &PolicyAxis| {
            let keys: Vec<u32> = match axis {
                PolicyAxis::AutoTwoChunk => {
                    let lo = (0..n).map(|i| u32::try_from(i).expect("small"));
                    let hi = (0..n).map(|i| (10_000_u32 << 16) + u32::try_from(i).expect("small"));
                    lo.chain(hi).collect()
                }
                _ => (0..n).map(|i| u32::try_from(i).expect("small")).collect(),
            };
            let policy = match axis {
                PolicyAxis::AutoContiguous | PolicyAxis::AutoTwoChunk => IntRankedPolicy::auto(),
                PolicyAxis::ForceSorted => IntRankedPolicy::sorted(),
                PolicyAxis::ForceDense => IntRankedPolicy::dense(),
                PolicyAxis::ForceChunked => IntRankedPolicy::chunked(),
                PolicyAxis::TightReject => IntRankedPolicy::sorted().with_total_budget(0),
            };
            (keys, policy)
        },
        estimate_model: |n: usize, axis: &PolicyAxis| {
            let sorted_bytes = match axis {
                PolicyAxis::AutoTwoChunk => (n as u64) * 2 * 4,
                _ => (n as u64) * 4,
            };
            let dense_bytes = if n == 0 {
                0
            } else {
                dense_retained_u32(0, u32::try_from(n - 1).expect("small"))
            };
            (sorted_bytes, dense_bytes)
        },
        // Independent hand-derived crossover oracle (ZERO calls to `price_keys`!).
        predict: |n: usize, axis: &PolicyAxis, &(sorted_bytes, dense_bytes): &(u64, u64)| {
            match axis {
                PolicyAxis::TightReject => {
                    if n > 0 {
                        Err("budget_exceeded".to_owned())
                    } else {
                        Ok(PolicyDecision {
                            selected_backend: IntSetRepr::Sorted,
                            selected_strategy: StrategyTag::Sorted,
                            eligible_candidates: all_three_eligible.clone(),
                            rejected_candidates: vec![],
                            estimated_retained_bytes: 0,
                            estimated_staging_bytes: 0,
                            fallback_reason: None,
                        })
                    }
                }
                PolicyAxis::AutoContiguous => {
                    if n <= 2 {
                        Ok(PolicyDecision {
                            selected_backend: IntSetRepr::Sorted,
                            selected_strategy: StrategyTag::Sorted,
                            eligible_candidates: all_three_eligible.clone(),
                            rejected_candidates: vec![],
                            estimated_retained_bytes: sorted_bytes,
                            estimated_staging_bytes: 0,
                            fallback_reason: None,
                        })
                    } else {
                        Ok(PolicyDecision {
                            selected_backend: IntSetRepr::Dense,
                            selected_strategy: StrategyTag::Dense,
                            eligible_candidates: all_three_eligible.clone(),
                            rejected_candidates: vec![],
                            estimated_retained_bytes: dense_bytes,
                            estimated_staging_bytes: 0,
                            fallback_reason: None,
                        })
                    }
                }
                PolicyAxis::AutoTwoChunk => {
                    if n == 0 {
                        Ok(PolicyDecision {
                            selected_backend: IntSetRepr::Sorted,
                            selected_strategy: StrategyTag::Sorted,
                            eligible_candidates: all_three_eligible.clone(),
                            rejected_candidates: vec![],
                            estimated_retained_bytes: 0,
                            estimated_staging_bytes: 0,
                            fallback_reason: None,
                        })
                    } else if n <= 4_096 {
                        Ok(PolicyDecision {
                            selected_backend: IntSetRepr::Sorted,
                            selected_strategy: StrategyTag::Sorted,
                            eligible_candidates: sorted_and_chunked.clone(),
                            rejected_candidates: dense_rejected_only.clone(),
                            estimated_retained_bytes: sorted_bytes,
                            estimated_staging_bytes: 0,
                            fallback_reason: None,
                        })
                    } else {
                        Ok(PolicyDecision {
                            selected_backend: IntSetRepr::Chunked,
                            selected_strategy: StrategyTag::Chunked,
                            eligible_candidates: sorted_and_chunked.clone(),
                            rejected_candidates: dense_rejected_only.clone(),
                            estimated_retained_bytes: 0,
                            estimated_staging_bytes: 0,
                            fallback_reason: None,
                        })
                    }
                }
                PolicyAxis::ForceSorted => Ok(PolicyDecision {
                    selected_backend: IntSetRepr::Sorted,
                    selected_strategy: StrategyTag::Sorted,
                    eligible_candidates: all_three_eligible.clone(),
                    rejected_candidates: vec![],
                    estimated_retained_bytes: sorted_bytes,
                    estimated_staging_bytes: 0,
                    fallback_reason: None,
                }),
                PolicyAxis::ForceDense => Ok(PolicyDecision {
                    selected_backend: IntSetRepr::Dense,
                    selected_strategy: StrategyTag::Dense,
                    eligible_candidates: all_three_eligible.clone(),
                    rejected_candidates: vec![],
                    estimated_retained_bytes: dense_bytes,
                    estimated_staging_bytes: 0,
                    fallback_reason: None,
                }),
                PolicyAxis::ForceChunked => Ok(PolicyDecision {
                    selected_backend: IntSetRepr::Chunked,
                    selected_strategy: StrategyTag::Chunked,
                    eligible_candidates: all_three_eligible.clone(),
                    rejected_candidates: vec![],
                    estimated_retained_bytes: 0,
                    estimated_staging_bytes: 0,
                    fallback_reason: None,
                }),
            }
        },
        plan_ref: |(keys, policy): &(Vec<u32>, IntRankedPolicy)| {
            IntRankedKeys::price_keys(keys, *policy)
                .map(make_decision)
                .map_err(|_| "budget_exceeded".to_owned())
        },
        build_owned: |(keys, policy): (Vec<u32>, IntRankedPolicy)| {
            IntRankedKeys::try_from_keys(keys, policy).map_err(|_| "budget_exceeded".to_owned())
        },
        observe_layout: |built: &IntRankedKeys<u32>| ObservedLayout {
            backend: built.representation(),
            strategy: to_tag(built.rank_repr()),
            observed_bytes: (built.rank_repr() != IntRankRepr::ChunkedDirectory)
                .then_some(built.payload_bytes() + built.rank_bytes() as u64),
            fallback_reason: None,
        },
    );

    // Lossless `!Clone` policy rejection recovery + single-arm unwind safety (`assert_policy_rejected_recovery!`).
    let rej_cases: Vec<(&str, IntRankedPolicy)> = vec![
        (
            "total_budget_zero",
            IntRankedPolicy::sorted().with_total_budget(0),
        ),
        (
            "dense_budget_tiny",
            IntRankedPolicy::dense().with_dense_budget(4),
        ),
    ];
    assert_policy_rejected_recovery!(
        scope: scope,
        cases: &rej_cases,
        tracked_input: |_policy: &IntRankedPolicy, tracker| {
            let entries = vec![
                (1_u32, tracker.track(100_u32)),
                (500_000_u32, tracker.track(200_u32)),
                (2_u32, tracker.track(300_u32)),
            ];
            (entries, vec![(1_u32, 100_u32), (500_000, 200), (2, 300)])
        },
        fail_owned: |policy: &IntRankedPolicy, input: Vec<(u32, DropTracked<u32>)>| {
            FrozenIntMap::try_from_entries_with_policy(input, *policy)
        },
        split_rejected: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        project_ids: |v: &Vec<(u32, DropTracked<u32>)>| {
            v.iter().map(|(k, val)| (*k, *val.value())).collect()
        },
        expected_error: |policy: &IntRankedPolicy, err: &IntSetError| {
            if policy.layout() == IntRankedLayout::Dense {
                assert!(matches!(err, IntSetError::DenseBudgetExceeded { .. }));
            } else {
                assert!(matches!(err, IntSetError::BudgetExceeded { .. }));
            }
        },
        retry_owned: |_policy: &IntRankedPolicy, recovered: Vec<(u32, DropTracked<u32>)>, _tracker| {
            let built = FrozenIntMap::try_from_entries(recovered)?;
            assert_eq!(built.len(), 3);
            assert_eq!(built.get(&500_000).map(|v| *v.value()), Some(200));
            Ok::<_, frost_core::Rejected<_, IntSetError>>(built)
        },
        unwind_operation: Operation::Compare,
        unwind_triggers: &[1, 2],
        unwind_fresh: |probe, tracker| {
            // Multiple values on the SAME key force `FrozenIntSetMultimap` to sort/dedup `V: Ord`,
            // invoking `Operation::Compare` on `PanicSentinel<DropTracked<u32>>`!
            let entries = vec![
                (7_u32, probe.wrap(tracker.track(30_u32))),
                (7_u32, probe.wrap(tracker.track(10_u32))),
                (7_u32, probe.wrap(tracker.track(20_u32))),
                (7_u32, probe.wrap(tracker.track(40_u32))),
            ];
            Some(entries)
        },
        unwind_act: |slot: &mut UnwindSlot| {
            let input = slot.take().expect("fresh unwind input");
            let built = FrozenIntSetMultimap::try_from_entries_with_policy(
                input,
                IntRankedPolicy::auto(),
            )
            .expect("multimap build");
            assert_eq!(built.total_values_len(), 4);
        },
        unwind_check_after: |slot: &UnwindSlot, tracker| {
            assert!(slot.is_none());
            // All 4 tracked owners were dropped cleanly during unwind!
            assert_eq!(tracker.live(), 0);
        },
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn int_map_bag_multimap_and_bimap_contracts() {
    // 1. FrozenIntMap (`R`, `I`, `V`, `B`, `O`) across Sorted/Dense/Chunked.
    let map_scope = ContractScope::new("FrozenIntMap", "int-set");
    let map_fixtures: Vec<(&str, Vec<(u32, i32)>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![(1, -5)]),
        ("dup_last_wins", vec![(3, 1), (1, 2), (3, 99)]),
        (
            "n17",
            (0_u32..17).map(|i| (i * 5, i.cast_signed())).collect(),
        ),
    ];
    assert_frost_read!(
        scope: map_scope.clone(),
        fixtures: &map_fixtures,
        build: |xs: &Vec<(u32, i32)>| FrozenIntMap::try_from_entries(xs.clone()).expect("map"),
        oracle: |xs: &Vec<(u32, i32)>| {
            let mut m = BTreeMap::new();
            for &(k, v) in xs {
                m.insert(k, v);
            }
            m.into_iter().collect()
        },
        len: FrozenIntMap::len,
        trait_len: <FrozenIntMap<u32, i32> as Len>::len,
        is_empty: FrozenIntMap::is_empty,
        trait_is_empty: <FrozenIntMap<u32, i32> as Len>::is_empty,
        observe: |m: &FrozenIntMap<u32, i32>| m.iter().map(|(k, &v)| (k, v)).collect(),
        normalize: |v| v,
    );

    let m_empty: FrozenIntMap<u32, i32> = FrozenIntMap::default();
    let m_sorted = FrozenIntMap::try_from_entries_with_policy(
        vec![(1, 10), (2, 20), (3, 30)],
        IntRankedPolicy::sorted(),
    )
    .unwrap();
    let m_dense = FrozenIntMap::try_from_entries_with_policy(
        vec![(3, 30), (1, 10), (2, 20)],
        IntRankedPolicy::dense(),
    )
    .unwrap();
    let m_diff = FrozenIntMap::try_from_entries(vec![(1, 10), (2, 21), (3, 30)]).unwrap();
    assert!(m_sorted.shares_storage_with(&m_sorted.keys_set()));
    assert_eq!(m_sorted.rank_repr(), IntRankRepr::SortedZeroCost);
    assert_eq!(m_dense.representation(), IntSetRepr::Dense);
    assert_eq!(
        m_sorted.values().copied().collect::<Vec<_>>(),
        vec![10, 20, 30]
    );
    assert_eq!(m_sorted.keys().collect::<Vec<_>>(), vec![1, 2, 3]);
    let mut map_iter = m_sorted.iter();
    assert_eq!(map_iter.next(), Some((1, &10)));
    assert_eq!(
        map_iter.clone().collect::<Vec<_>>(),
        vec![(2, &20), (3, &30)]
    );
    assert_eq!(map_iter.collect::<Vec<_>>(), vec![(2, &20), (3, &30)]);
    assert!(m_sorted.contains_key(&2) && !m_sorted.contains_key(&9));
    assert_eq!(m_sorted.ranked_keys().len(), 3);
    assert_eq!(m_sorted.limits(), IntRankedPolicy::sorted().limits());
    let mut visited_map = Vec::new();
    m_sorted.get_each(&[1, 9, 3], |idx, val| visited_map.push((idx, val.copied())));
    assert_eq!(visited_map, vec![(0, Some(10)), (1, None), (2, Some(30))]);

    assert_frost_value!(
        scope: map_scope.clone(),
        a: &m_sorted,
        equal: &m_dense,
        different: &m_diff,
        flags: [eq],
    );
    assert_frost_value!(
        scope: map_scope.clone(),
        original: &m_sorted,
        observe: |m: &FrozenIntMap<u32, i32>| m.iter().map(|(k, &v)| (k, v)).collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut FrozenIntMap<u32, i32>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: map_scope.clone(),
        empty: Some(&m_empty),
        nonempty: &m_sorted,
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
        step: "int_map_iter",
        model: &[(1_u32, 10_i32), (2, 20), (3, 30)],
        make_iter: || m_sorted.iter().map(|(k, &v)| (k, v)),
        flags: [exact, fused],
    );

    let map_qs = vec![0_u32, 1, 2, 2, 3, 9];
    let s0 = -1_i32;
    let s1 = -2_i32;
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: map_scope,
        method: "get_batch",
        receiver: &&m_dense,
        queries: &map_qs,
        scalar: |m: &&FrozenIntMap<u32, i32>, q: &u32| {
            let i = m.get(q).copied();
            let t = <FrozenIntMap<u32, i32> as ValueRef<u32>>::get_ref(*m, q).copied();
            assert_eq!(i, t);
            i
        },
        batch: |m: &&FrozenIntMap<u32, i32>, qs: &[u32], out: &mut [Option<&i32>]| {
            m.get_batch(qs, out);
        },
        trait_batch: |m: &&FrozenIntMap<u32, i32>, qs: &[u32], out: &mut [Option<&i32>]| {
            <FrozenIntMap<u32, i32> as BatchValueRef<u32>>::get_batch(*m, qs, out);
        },
        oracle: |_idx, q: &u32| match *q {
            1 => Some(10),
            2 => Some(20),
            3 => Some(30),
            _ => None,
        },
        fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
        snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
        project_out: |slot| slot.copied(),
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // 2. FrozenIntBag (`R`, `I`, `V`, `A`, `B`, `O` overflow + width boundaries).
    let bag_scope = ContractScope::new("FrozenIntBag", "int-set");
    let bag_empty: FrozenIntBag<u32> = FrozenIntBag::default();
    assert!(bag_empty.is_empty() && bag_empty.distinct_len() == 0 && bag_empty.total_count() == 0);
    let bag_u8 =
        FrozenIntBag::try_from_counts(vec![(1_u32, 2_u64), (2, 0), (1, 3), (3, 1)]).unwrap();
    let bag_u16 = FrozenIntBag::try_from_counts(vec![(1_u32, 300_u64), (2, 5)]).unwrap();
    let bag_u32 = FrozenIntBag::try_from_counts(vec![(1_u32, 70_000_u64), (2, 5)]).unwrap();
    let bag_u64 = FrozenIntBag::try_from_counts(vec![(1_u32, u64::from(u32::MAX) + 2)]).unwrap();
    assert_eq!(bag_u8.count_repr(), IntBagCountRepr::U8);
    assert_eq!(bag_u16.count_repr(), IntBagCountRepr::U16);
    assert_eq!(bag_u32.count_repr(), IntBagCountRepr::U32);
    assert_eq!(bag_u64.count_repr(), IntBagCountRepr::U64);
    assert!(bag_u8.count_bytes() > 0 && bag_u8.shares_storage_with(&bag_u8.support()));
    assert_eq!(bag_u8.support(), bag_u8.keys_set());
    assert_eq!(bag_u8.rank_repr(), IntRankRepr::SortedZeroCost);
    assert_eq!(bag_u8.representation(), IntSetRepr::Sorted);
    assert_eq!(bag_u8.limits(), IntRankedPolicy::auto().limits());
    assert_eq!(bag_u8.ranked_keys().len(), 2);
    assert!(bag_u8.contains(&1) && !bag_u8.contains(&2));
    assert_eq!(bag_u8.keys().collect::<Vec<_>>(), vec![1, 3]);
    let mut visited_bag = Vec::new();
    bag_u8.count_each(&[1, 2, 3], |idx, c| visited_bag.push((idx, c)));
    assert_eq!(visited_bag, vec![(0, 5), (1, 0), (2, 1)]);
    assert_eq!(bag_u8.max_union(&bag_u16).unwrap().count(&1), 300);
    assert_eq!(bag_u16.difference(&bag_u8).unwrap().count(&1), 295);
    assert_ne!(format!("{bag_u8:?}"), "");
    assert_eq!(bag_u8.clone(), bag_u8);
    assert_eq!(bag_u8.iter().clone().count(), 2);
    assert!(format!("{:?}", bag_u8.iter()).contains("IntBagIter"));

    let bag_cases = vec![
        ("disjoint", vec![(1_u32, 2_u64)], vec![(2_u32, 3_u64)]),
        (
            "overlap",
            vec![(1_u32, 2_u64), (2, 5)],
            vec![(2_u32, 3_u64), (3, 1)],
        ),
        ("empty_right", vec![(1_u32, 4_u64)], vec![]),
    ];
    assert_frost_algebra!(
        scope: bag_scope.clone(),
        op: "bag_sum",
        cases: &bag_cases,
        commutative: true,
        build_left: |xs: &Vec<(u32, u64)>| FrozenIntBag::try_from_counts(xs.clone()).unwrap(),
        build_right: |xs: &Vec<(u32, u64)>| FrozenIntBag::try_from_counts(xs.clone()).unwrap(),
        apply: |l: &FrozenIntBag<u32>, r: &FrozenIntBag<u32>| l.sum(r).expect("sum"),
        project: |b: &FrozenIntBag<u32>| b.iter().collect::<Vec<_>>(),
        model_op: |l: &Vec<(u32, u64)>, r: &Vec<(u32, u64)>| {
            let mut m = BTreeMap::new();
            for &(k, c) in l.iter().chain(r.iter()) {
                *m.entry(k).or_insert(0_u64) += c;
            }
            m.into_iter().filter(|&(_, c)| c > 0).collect()
        },
    );
    assert_frost_algebra!(
        scope: bag_scope.clone(),
        op: "bag_intersection",
        cases: &bag_cases,
        commutative: true,
        build_left: |xs: &Vec<(u32, u64)>| FrozenIntBag::try_from_counts(xs.clone()).unwrap(),
        build_right: |xs: &Vec<(u32, u64)>| FrozenIntBag::try_from_counts(xs.clone()).unwrap(),
        apply: |l: &FrozenIntBag<u32>, r: &FrozenIntBag<u32>| l.intersection(r).expect("inter"),
        project: |b: &FrozenIntBag<u32>| b.iter().collect::<Vec<_>>(),
        model_op: |l: &Vec<(u32, u64)>, r: &Vec<(u32, u64)>| {
            let lm: BTreeMap<u32, u64> = l.iter().copied().collect();
            let rm: BTreeMap<u32, u64> = r.iter().copied().collect();
            lm.into_iter()
                .filter_map(|(k, lc)| rm.get(&k).map(|&rc| (k, lc.min(rc))))
                .collect()
        },
    );

    // Copy-key bag overflow rejection returns the full input unchanged and repairs cleanly.
    {
        use std::error::Error as _;
        let input = vec![(1_u32, u64::MAX), (1, 1)];
        let rej = FrozenIntBag::<u32>::try_from_counts(input.clone()).expect_err("count overflow");
        let (mut recovered, err) = rej.into_parts();
        assert_eq!(recovered, input);
        assert!(matches!(err, IntBagBuildError::Count(_)));
        assert_ne!(err.to_string(), "");
        assert!(err.source().is_some());
        let key_err: IntBagBuildError = IntSetError::CardinalityOverflow.into();
        assert_ne!(key_err.to_string(), "");
        assert!(key_err.source().is_some());
        recovered[1].1 = 0;
        let built = FrozenIntBag::try_from_counts(recovered).expect("retry");
        assert_eq!(built.count(&1), u64::MAX);
    }

    let bag_qs = vec![0_u32, 1, 2, 3, 1];
    assert_frost_batch!(
        scope: bag_scope,
        method: "count_batch",
        receiver: &bag_u8,
        queries: &bag_qs,
        scalar: |b: &FrozenIntBag<u32>, q: &u32| b.count(q),
        batch: |b: &FrozenIntBag<u32>, qs: &[u32], out: &mut [u64]| b.count_batch(qs, out),
        trait_batch: |b: &FrozenIntBag<u32>, qs: &[u32], out: &mut [u64]| b.count_batch(qs, out),
        oracle: |_idx, q: &u32| match *q {
            1 => 5,
            3 => 1,
            _ => 0,
        },
        fresh_slots: |len, pass| vec![if pass == 0 { 111 } else { 222 }; len],
        snapshot_slot: |slot: &u64| *slot,
        project_out: |slot: &u64| *slot,
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // 3. FrozenIntMultimap & FrozenIntSetMultimap (`R`, `I`, `B`, `compose`, `contains_entry`).
    let mm_scope = ContractScope::new("FrozenIntMultimap", "int-set");
    let mm = FrozenIntMultimap::try_from_entries(vec![(2_u32, 20_i32), (1, 10), (2, 20), (2, 15)])
        .expect("mm");
    let smm =
        FrozenIntSetMultimap::try_from_entries(vec![(2_u32, 20_i32), (1, 10), (2, 20), (2, 15)])
            .expect("smm");
    assert_eq!(mm.distinct_keys_len(), 2);
    assert_eq!(mm.total_values_len(), 4);
    assert_eq!(mm.get_values(&2), &[20, 20, 15]);
    assert_eq!(mm.get_values(&99), &[0_i32; 0]);
    assert_eq!(smm.total_values_len(), 3);
    assert_eq!(smm.get_values(&2), &[15, 20]);
    assert!(smm.contains_entry(&2, &15) && !smm.contains_entry(&2, &99));
    assert_eq!(smm.offsets(), &[0, 1, 3]);
    assert_eq!(smm.values(), &[10, 15, 20]);
    assert_eq!(mm.iter().clone().count(), 2);
    assert!(format!("{:?}", mm.iter()).contains("IntFibers"));
    assert!(mm.contains_key(&2) && !mm.contains_key(&99));
    assert_eq!(mm.keys().collect::<Vec<_>>(), vec![1, 2]);
    assert!(mm.shares_storage_with(&mm.keys_set()));
    assert_eq!(mm.ranked_keys().len(), 2);
    assert_eq!(mm.rank_repr(), IntRankRepr::SortedZeroCost);
    assert_eq!(mm.representation(), IntSetRepr::Sorted);
    assert_eq!(mm.limits(), IntRankedPolicy::auto().limits());
    assert_ne!(format!("{mm:?}"), "");
    assert_ne!(format!("{smm:?}"), "");
    assert_eq!(mm.clone(), mm);
    assert_eq!(smm.clone(), smm);
    let mut visited_mm = Vec::new();
    mm.get_values_each(&[1, 99, 2], |idx, s| visited_mm.push((idx, s.to_vec())));
    assert_eq!(
        visited_mm,
        vec![(0, vec![10]), (1, vec![]), (2, vec![20, 20, 15])]
    );

    let next_rel =
        FrozenIntSetMultimap::try_from_entries(vec![(10_i32, 100_u16), (15, 150), (20, 200)])
            .expect("next_rel");
    let composed = smm.compose(&next_rel);
    assert_eq!(composed.get_values(&1), &[100]);
    assert_eq!(composed.get_values(&2), &[150, 200]);

    let mm_qs = vec![1_u32, 99, 2, 1];
    let empty_slice: &[i32] = &[];
    let sentinel_slice: &[i32] = &[999];
    assert_frost_batch!(
        scope: mm_scope,
        method: "get_values_batch",
        receiver: &&mm,
        queries: &mm_qs,
        scalar: |m: &&FrozenIntMultimap<u32, i32>, q: &u32| {
            let i = m.get_values(q);
            let t = <FrozenIntMultimap<u32, i32> as MultimapSliceRef<u32>>::get_values(*m, q);
            assert_eq!(i, t);
            i.to_vec()
        },
        batch: |m: &&FrozenIntMultimap<u32, i32>, qs: &[u32], out: &mut [&[i32]]| {
            m.get_values_batch(qs, out);
        },
        trait_batch: |m: &&FrozenIntMultimap<u32, i32>, qs: &[u32], out: &mut [&[i32]]| {
            <FrozenIntMultimap<u32, i32> as BatchMultimapSliceRef<u32>>::get_values_batch(*m, qs, out);
        },
        oracle: |_idx, q: &u32| match *q {
            1 => vec![10],
            2 => vec![20, 20, 15],
            _ => vec![],
        },
        fresh_slots: |len, pass| vec![if pass == 0 { empty_slice } else { sentinel_slice }; len],
        snapshot_slot: |slot: &&[i32]| (slot.as_ptr() as usize, slot.len()),
        project_out: |slot: &&[i32]| slot.to_vec(),
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // 4. EncodedBimapSide (`J` + union + conflict rejection).
    let pairs = vec![(1_u32, -10_i32), (2, 0), (3, 10), (4, i32::MAX)];
    assert_bimap_pair_conformance!(
        pairs,
        |ps: Vec<(u32, i32)>| IntBimap::try_from_pairs(ps).expect("int bimap"),
        |bm: &IntBimap, l: u32| bm.decode_by_left(&l),
        |bm: &IntBimap, r: i32| bm.decode_by_right(&r),
    );

    let bm_a = IntBimap::try_from_pairs(vec![(1_u32, -1_i32), (2, -2)]).unwrap();
    let bm_b = IntBimap::try_from_pairs(vec![(2_u32, -2_i32), (3, -3)]).unwrap();
    let bm_u = bm_a.try_union(&bm_b).expect("union");
    assert_eq!(bm_u.len(), 3);
    assert_eq!(bm_u.decode_by_left(&3), Some(-3));
    let bm_conflict = IntBimap::try_from_pairs(vec![(1_u32, 10_i32), (1, 20)]).expect_err("dup");
    assert!(matches!(
        bm_conflict.error,
        BimapError::LeftConflict {
            first: 0,
            second: 1
        }
    ));
}
