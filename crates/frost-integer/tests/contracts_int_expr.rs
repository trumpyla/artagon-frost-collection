//! Parameterized boundary contract and `BTreeSet` truth-oracle differential
//! tests for [`IntSetExpr`], [`IntSetCardinalityBounds`], and
//! [`IntSetExprIter`] (`frost-6am.5`, `ADR-0023`).
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::ops::Bound;

use frost_core::read::{ElementType, SetContains, ValueElements};
use frost_domain::{Domain, WordCodec};
use frost_integer::integer::{
    FrozenIntSet, IntKey, IntSetCardinalityBounds, IntSetError, IntSetExpr, IntSetPolicy,
    IntSetRepr,
};
use frost_test_support::contracts::ContractScope;
use frost_test_support::{assert_frost_iter, assert_frost_read};
use proptest::prelude::*;

const ALL_POLICIES: [(&str, IntSetPolicy, IntSetRepr); 4] = [
    ("sorted", IntSetPolicy::sorted(), IntSetRepr::Sorted),
    ("dense", IntSetPolicy::dense(), IntSetRepr::Dense),
    ("roaring", IntSetPolicy::roaring(), IntSetRepr::Roaring),
    ("chunked", IntSetPolicy::chunked(), IntSetRepr::Chunked),
];

fn build_set<K: IntKey>(values: &[K], policy: IntSetPolicy) -> Option<FrozenIntSet<K>> {
    match FrozenIntSet::try_from_iter(values.iter().copied(), policy) {
        Ok(set) => Some(set),
        Err(IntSetError::DenseBudgetExceeded { .. }) => None,
        Err(other) => panic!("unexpected construction error: {other}"),
    }
}

/// Assert every terminal of `expr` agrees with the `BTreeSet` truth oracle and
/// satisfies sound `cardinality_bounds` and `size_hint` invariants.
fn assert_expr_matches_oracle<K: IntKey + std::fmt::Debug>(
    expr: &IntSetExpr<'_, K>,
    oracle: &BTreeSet<K>,
    extra_probes: &[K],
    label: &str,
) {
    let expected: Vec<K> = oracle.iter().copied().collect();
    let expected_count = expected.len() as u128;

    let bounds: IntSetCardinalityBounds = expr.cardinality_bounds();
    assert!(
        bounds.lower() <= expected_count && expected_count <= bounds.upper(),
        "{label}: bounds {bounds:?} do not enclose exact {expected_count}"
    );
    if let Some(exact) = bounds.exact() {
        assert_eq!(exact, expected_count, "{label}: exact bound mismatch");
    }
    if bounds.is_empty() {
        assert!(expected.is_empty(), "{label}: bounds proved empty wrongly");
    }
    if bounds.is_non_empty() {
        assert!(
            !expected.is_empty(),
            "{label}: bounds proved non-empty wrongly"
        );
    }

    assert_eq!(expr.is_empty(), expected.is_empty(), "{label}: is_empty");
    assert_eq!(expr.first(), expected.first().copied(), "{label}: first");
    assert_eq!(expr.count_wide(), expected_count, "{label}: count_wide");
    assert_eq!(
        expr.try_cardinality(),
        Ok(u64::try_from(expected.len()).expect("test cardinality fits u64")),
        "{label}: try_cardinality"
    );

    // Verify membership on every member and every absent probe via inherent and trait APIs.
    for key in oracle.iter().chain(extra_probes.iter()) {
        let want = oracle.contains(key);
        assert_eq!(expr.contains(key), want, "{label}: contains({key:?})");
        assert_eq!(
            <IntSetExpr<'_, K> as SetContains<K>>::contains(expr, key),
            want,
            "{label}: SetContains::contains({key:?})"
        );
    }

    // Verify full iteration + per-step remaining size_hint + fusion.
    let mut iter = expr.iter();
    let mut observed = Vec::with_capacity(expected.len());
    loop {
        let remaining = expected.len() - observed.len();
        let (lo, hi) = iter.size_hint();
        assert!(
            lo <= remaining && hi.is_none_or(|h| remaining <= h),
            "{label}: size_hint ({lo}, {hi:?}) invalid for remaining {remaining}"
        );
        if let Some(item) = iter.next() {
            observed.push(item);
        } else {
            break;
        }
    }
    assert_eq!(iter.size_hint(), (0, Some(0)), "{label}: exhausted hint");
    assert_eq!(iter.next(), None, "{label}: fused after exhaustion");
    assert_eq!(observed, expected, "{label}: iter");

    // Verify IntoIterator and ValueElements parity.
    let via_into: Vec<K> = expr.into_iter().collect();
    let via_trait: Vec<K> = <IntSetExpr<'_, K> as ValueElements>::values(expr).collect();
    assert_eq!(via_into, expected, "{label}: IntoIterator");
    assert_eq!(via_trait, expected, "{label}: ValueElements");

    // Verify materialize matches oracle.
    let mat = expr
        .materialize(IntSetPolicy::auto())
        .expect("auto materialize must succeed");
    assert_eq!(
        mat.iter().collect::<Vec<_>>(),
        expected,
        "{label}: materialize(auto)"
    );
}

#[test]
fn int_expr_empty_singleton_disjoint_and_full_overlap_oracle() {
    // Empty and Default constructors.
    let empty_u32 = IntSetExpr::<u32>::empty();
    let default_u32 = IntSetExpr::<u32>::default();
    assert!(format!("{empty_u32:?}").contains("IntSetExpr"));
    assert_expr_matches_oracle(&empty_u32, &BTreeSet::new(), &[0, 1, u32::MAX], "empty");
    assert_expr_matches_oracle(&default_u32, &BTreeSet::new(), &[0, 42], "default");

    // Named shapes: empty, singleton, disjoint, partial overlap, full overlap, clustered.
    let datasets: [(&str, Vec<u32>, Vec<u32>); 6] = [
        ("empty_empty", vec![], vec![]),
        ("empty_single", vec![], vec![7]),
        ("single_same", vec![42], vec![42]),
        ("disjoint", vec![0, 1, 2, 10], vec![100, 101, 200]),
        ("partial", vec![0, 2, 4, 6, 8, 10], vec![4, 5, 6, 7, 10, 12]),
        (
            "clustered_cross_word",
            (0_u32..140).filter(|x| x % 2 == 0).collect(),
            (60_u32..200).filter(|x| x % 3 == 0).collect(),
        ),
    ];

    for (name, lhs_vals, rhs_vals) in &datasets {
        let lhs_oracle: BTreeSet<u32> = lhs_vals.iter().copied().collect();
        let rhs_oracle: BTreeSet<u32> = rhs_vals.iter().copied().collect();
        let probes = [0_u32, 1, 3, 5, 11, 63, 64, 139, 201, u32::MAX];

        let and_oracle: BTreeSet<u32> = lhs_oracle.intersection(&rhs_oracle).copied().collect();
        let or_oracle: BTreeSet<u32> = lhs_oracle.union(&rhs_oracle).copied().collect();
        let diff_oracle: BTreeSet<u32> = lhs_oracle.difference(&rhs_oracle).copied().collect();
        let xor_oracle: BTreeSet<u32> = lhs_oracle
            .symmetric_difference(&rhs_oracle)
            .copied()
            .collect();
        let comp_oracle: BTreeSet<u32> = rhs_oracle.difference(&lhs_oracle).copied().collect();

        for &(lp_name, l_pol, _) in &ALL_POLICIES {
            let Some(l_set) = build_set(lhs_vals, l_pol) else {
                continue;
            };
            assert_expr_matches_oracle(
                &l_set.view(),
                &lhs_oracle,
                &probes,
                &format!("{name}.{lp_name}.leaf"),
            );
            for &(rp_name, r_pol, _) in &ALL_POLICIES {
                let Some(r_set) = build_set(rhs_vals, r_pol) else {
                    continue;
                };
                let tag = format!("{name}.{lp_name}_{rp_name}");
                assert_expr_matches_oracle(
                    &l_set.view().and(&r_set),
                    &and_oracle,
                    &probes,
                    &format!("{tag}.and"),
                );
                assert_expr_matches_oracle(
                    &l_set.view().or(&r_set),
                    &or_oracle,
                    &probes,
                    &format!("{tag}.or"),
                );
                assert_expr_matches_oracle(
                    &l_set.view().and_not(&r_set),
                    &diff_oracle,
                    &probes,
                    &format!("{tag}.and_not"),
                );
                assert_expr_matches_oracle(
                    &l_set.view().xor(&r_set),
                    &xor_oracle,
                    &probes,
                    &format!("{tag}.xor"),
                );
                assert_expr_matches_oracle(
                    &l_set.view().complement_in(&r_set),
                    &comp_oracle,
                    &probes,
                    &format!("{tag}.complement_in"),
                );
            }
        }
    }
}

struct NestedRewriteFixtures {
    sets: [FrozenIntSet<u32>; 5],
    oracles: [BTreeSet<u32>; 4],
    probes: [u32; 14],
}

impl NestedRewriteFixtures {
    fn new() -> Self {
        let sets: [FrozenIntSet<u32>; 5] = [
            [1, 2, 3, 4, 5, 6].into_iter().collect(),
            [2, 4, 6, 8].into_iter().collect(),
            [3, 4, 5, 9].into_iter().collect(),
            [5, 6, 7, 10].into_iter().collect(),
            [100, 101].into_iter().collect(),
        ];
        let oracles: [BTreeSet<u32>; 4] = [
            sets[0].iter().collect(),
            sets[1].iter().collect(),
            sets[2].iter().collect(),
            sets[3].iter().collect(),
        ];
        Self {
            sets,
            oracles,
            probes: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 100, 101, 200],
        }
    }
}

fn check_nested_range_and_mixed_rewrites(fx: &NestedRewriteFixtures) {
    let [set_a, set_b, set_c, set_d, _] = &fx.sets;
    let [sa, sb, sc, sd] = &fx.oracles;
    let probes = &fx.probes;

    // Leaf + Arena symmetry and LeafRange + Arena combinations.
    let a_clone = set_a.clone();
    let small_and = set_b.view().and(set_c);
    let and_abc: BTreeSet<u32> = sa
        .intersection(sb)
        .copied()
        .collect::<BTreeSet<_>>()
        .intersection(sc)
        .copied()
        .collect();
    assert_expr_matches_oracle(
        &set_a.view().and(small_and.clone()),
        &and_abc,
        probes,
        "leaf.and(arena)",
    );
    assert_expr_matches_oracle(
        &small_and.and(set_a).and(&a_clone),
        &and_abc,
        probes,
        "arena.and(leaf).and(dup)",
    );

    // Compound nested mixed expression: ((A | B) & (C | D)) \ (B ^ D).
    let mixed = set_a
        .view()
        .or(set_b)
        .and(set_c.view().or(set_d))
        .and_not(set_b.view().xor(set_d));
    let mixed_oracle: BTreeSet<u32> = (1_u32..=10)
        .filter(|x| (sa.contains(x) || sb.contains(x)) && (sc.contains(x) || sd.contains(x)))
        .filter(|x| !(sb.contains(x) ^ sd.contains(x)))
        .collect();
    assert_expr_matches_oracle(&mixed, &mixed_oracle, probes, "nested mixed");

    // REWRITE-INT-RANGE-INTERSECT on both LeafRange and Arena Range.
    let r_leaf = set_a.view().within_range(2..=5).within_range(3..=6);
    let r_leaf_oracle: BTreeSet<u32> = sa
        .iter()
        .copied()
        .filter(|&x| (3..=5).contains(&x))
        .collect();
    assert_expr_matches_oracle(&r_leaf, &r_leaf_oracle, probes, "nested LeafRange");

    let r_arena = set_a
        .view()
        .or(set_b)
        .within_range(2..=7)
        .within_range(3..=5)
        .within_range(..);
    let r_arena_oracle: BTreeSet<u32> = sa
        .union(sb)
        .copied()
        .filter(|&x| (3..=5).contains(&x))
        .collect();
    assert_expr_matches_oracle(&r_arena, &r_arena_oracle, probes, "nested Arena Range");

    // Empty range normalizations.
    assert!(
        set_a
            .view()
            .within_range((Bound::Included(10), Bound::Excluded(5)))
            .is_empty()
    );
    assert!(
        set_a
            .view()
            .within_range((Bound::Excluded(u32::MAX), Bound::Unbounded))
            .is_empty()
    );
    assert!(
        set_a
            .view()
            .within_range((Bound::Unbounded, Bound::Excluded(0)))
            .is_empty()
    );
    assert!(set_a.view().within_range(50..=60).is_empty());
    // LeafRange combined into an Arena.
    let lr_and_b = set_a.view().within_range(2..=5).and(set_b);
    let lr_oracle: BTreeSet<u32> = sa
        .intersection(sb)
        .copied()
        .filter(|&x| (2..=5).contains(&x))
        .collect();
    assert_expr_matches_oracle(&lr_and_b, &lr_oracle, probes, "LeafRange & b");
}

fn check_diff_and_union_rewrites(fx: &NestedRewriteFixtures) {
    let [set_a, set_b, set_c, set_d, set_e] = &fx.sets;
    let [sa, sb, sc, sd] = &fx.oracles;
    let probes = &fx.probes;
    let a_clone = set_a.clone();

    // REWRITE-INT-DIFF-CHAIN: (A - B) - C = A - (B | C), NOT A - (B - C)!
    let diff_chain_oracle: BTreeSet<u32> = sa
        .iter()
        .copied()
        .filter(|x| !sb.contains(x) && !sc.contains(x) && !sd.contains(x))
        .collect();
    assert_expr_matches_oracle(
        &set_a.view().and_not(set_b).and_not(set_c).and_not(set_d),
        &diff_chain_oracle,
        probes,
        "((a - b) - c) - d",
    );
    // Duplicate subtraction and subtracting self from a diff chain.
    assert_expr_matches_oracle(
        &set_a.view().and_not(set_b).and_not(set_b).and_not(set_e),
        &sa.difference(sb).copied().collect(),
        probes,
        "(a - b) - b - disjoint",
    );
    assert_expr_matches_oracle(
        &set_a.view().and_not(set_b).and_not(&a_clone),
        &BTreeSet::new(),
        probes,
        "(a - b) - a == empty",
    );
    // Subtracting a compound arena from a diff chain.
    let left_diff = set_a.view().and_not(set_b);
    let right_union = set_c.view().or(set_d);
    assert_expr_matches_oracle(
        &left_diff.and_not(right_union),
        &diff_chain_oracle,
        probes,
        "(a - b) - (c | d)",
    );

    // Flattening All/Any with duplicate elimination and arena absorption (both sizes).
    let left_or = set_a.view().or(set_b).or(set_c);
    let right_or = set_c.view().or(set_d);
    let union_abcd: BTreeSet<u32> = sa
        .union(sb)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(sc)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(sd)
        .copied()
        .collect();
    assert_expr_matches_oracle(
        &left_or.clone().or(right_or.clone()),
        &union_abcd,
        probes,
        "(a|b|c) | (c|d)",
    );
    assert_expr_matches_oracle(
        &right_or.or(left_or),
        &union_abcd,
        probes,
        "(c|d) | (a|b|c)",
    );
}

#[test]
fn int_expr_nested_trees_and_rewrite_identities() {
    let fx = NestedRewriteFixtures::new();
    let [set_a, set_b, set_c, _, _] = &fx.sets;
    let [sa, sb, sc, _] = &fx.oracles;
    let probes = &fx.probes;
    let a_clone = set_a.clone();

    // REWRITE-INT-SELF across direct references and clones sharing storage.
    assert_expr_matches_oracle(&set_a.view().and(&a_clone), sa, probes, "a & a_clone");
    assert_expr_matches_oracle(&set_a.view().or(&a_clone), sa, probes, "a | a_clone");
    assert_expr_matches_oracle(
        &set_a.view().and_not(&a_clone),
        &BTreeSet::new(),
        probes,
        "a - a_clone",
    );
    assert_expr_matches_oracle(
        &set_a.view().xor(&a_clone),
        &BTreeSet::new(),
        probes,
        "a ^ a_clone",
    );

    // REWRITE-INT-PARITY-FLATTEN-CANCEL: pair-only cancellation (A ^ A ^ A = A, A ^ B ^ A = B).
    assert_expr_matches_oracle(
        &set_a.view().xor(set_b).xor(&a_clone),
        sb,
        probes,
        "a ^ b ^ a",
    );
    assert_expr_matches_oracle(
        &set_a.view().xor(set_b).xor(set_c).xor(set_b).xor(set_a),
        sc,
        probes,
        "a ^ b ^ c ^ b ^ a",
    );
    assert_expr_matches_oracle(
        &set_a.view().xor(&a_clone).xor(set_a),
        sa,
        probes,
        "a ^ a ^ a == a",
    );
    // Merge two compound Parity arenas with pair cancellation.
    let p1 = set_a.view().xor(set_b);
    let p2 = set_b.view().xor(set_c);
    let xor_ac: BTreeSet<u32> = sa.symmetric_difference(sc).copied().collect();
    assert_expr_matches_oracle(&p1.xor(p2), &xor_ac, probes, "(a^b) ^ (b^c)");

    check_diff_and_union_rewrites(&fx);
    check_nested_range_and_mixed_rewrites(&fx);
}

#[test]
fn int_expr_window_offset_limit_and_range_slicing() {
    let a: FrozenIntSet<u32> = (0_u32..200).filter(|x| x % 2 == 0).collect();
    let b: FrozenIntSet<u32> = (40_u32..240).filter(|x| x % 3 == 0).collect();
    let c: FrozenIntSet<u32> = (80_u32..160).filter(|x| x % 5 == 0).collect();
    let expr = a.view().or(&b).and_not(&c);
    let oracle: Vec<u32> = (0_u32..240)
        .filter(|&x| {
            let in_a = x < 200 && x % 2 == 0;
            let in_b = (40..240).contains(&x) && x % 3 == 0;
            let in_c = (80..160).contains(&x) && x % 5 == 0;
            (in_a || in_b) && !in_c
        })
        .collect();

    // Window (offset, limit) checks including zero limit, out-of-range offset, exact boundaries.
    for offset in [
        0_u64,
        1,
        7,
        50,
        oracle.len() as u64 - 1,
        oracle.len() as u64,
        999,
    ] {
        for limit in [0_usize, 1, 2, 13, oracle.len(), usize::MAX] {
            let want: Vec<u32> = oracle
                .iter()
                .copied()
                .skip(usize::try_from(offset).unwrap_or(usize::MAX))
                .take(limit)
                .collect();
            let mut it = expr.iter_window(offset, limit);
            assert!(format!("{it:?}").contains("IntSetExprIter"));
            let mut got = Vec::new();
            loop {
                let rem = want.len() - got.len();
                let (lo, hi) = it.size_hint();
                assert!(
                    lo <= rem && hi.is_none_or(|h| rem <= h),
                    "window({offset},{limit}) size_hint ({lo},{hi:?}) for rem={rem}"
                );
                if let Some(v) = it.next() {
                    got.push(v);
                } else {
                    break;
                }
            }
            assert_eq!(got, want, "window({offset},{limit})");
            assert_eq!(it.size_hint(), (0, Some(0)));
            assert_eq!(it.next(), None);
        }
    }

    // Range slicing with all Bound kinds + iter_range_window.
    assert_eq!(
        expr.iter_range(50..=110).collect::<Vec<_>>(),
        oracle
            .iter()
            .copied()
            .filter(|&x| (50..=110).contains(&x))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        expr.iter_range((Bound::Excluded(50), Bound::Excluded(110)))
            .collect::<Vec<_>>(),
        oracle
            .iter()
            .copied()
            .filter(|&x| x > 50 && x < 110)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        expr.iter_range((Bound::Included(100), Bound::Excluded(50)))
            .collect::<Vec<_>>(),
        Vec::<u32>::new()
    );
    assert_eq!(
        expr.iter_range_window(50..=150, 3, 7).collect::<Vec<_>>(),
        oracle
            .iter()
            .copied()
            .filter(|&x| (50..=150).contains(&x))
            .skip(3)
            .take(7)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        expr.iter_range_window((Bound::Included(150), Bound::Excluded(50)), 0, 10)
            .collect::<Vec<_>>(),
        Vec::<u32>::new()
    );

    // Iterator::nth skipping encoded words + size_hint accuracy + partial drop.
    let mut it = expr.iter();
    let zero_step = 0_usize;
    assert_eq!(it.nth(zero_step), oracle.first().copied());
    assert_eq!(it.nth(4), oracle.get(5).copied());
    let (lo, hi) = it.size_hint();
    let rem = oracle.len() - 6;
    assert!(lo <= rem && hi.is_none_or(|h| rem <= h));
    assert_eq!(it.nth(rem + 10), None);
    assert_eq!(it.size_hint(), (0, Some(0)));
    assert_eq!(it.next(), None);
}

fn check_windowed_64bit_fusion() {
    // 4. 2^16 Windowed 64-bit word-parallel execution across Dense, Chunked (Array+Bitmap+Full),
    //    and Sorted, including multi-chunk high u64 prefixes and repeated leaves in one expression!
    let mut chunked_vals: Vec<u64> = vec![0, 5, 63, 64, 65_535]; // Chunk 0: Array
    chunked_vals.extend((0_u64..4_200).map(|i| 65_536 + i * 2)); // Chunk 1: Bitmap
    chunked_vals.extend(131_072_u64..(131_072 + 65_536)); // Chunk 2: Full
    chunked_vals.extend([u64::MAX - 70_000, u64::MAX - 1, u64::MAX]); // Top chunks
    let ch =
        FrozenIntSet::try_from_iter(chunked_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();

    let dense_vals: Vec<u64> = (65_500_u64..140_000).filter(|x| x % 3 == 0).collect();
    let dn =
        FrozenIntSet::try_from_iter(dense_vals.iter().copied(), IntSetPolicy::dense()).unwrap();

    let sorted_vals: Vec<u64> = [0_u64, 5, 65_536, 65_538, 131_072, 131_073, u64::MAX]
        .into_iter()
        .collect();
    let sr =
        FrozenIntSet::try_from_iter(sorted_vals.iter().copied(), IntSetPolicy::sorted()).unwrap();

    let ch_set: BTreeSet<u64> = chunked_vals.into_iter().collect();
    let dn_set: BTreeSet<u64> = dense_vals.into_iter().collect();
    let sr_set: BTreeSet<u64> = sorted_vals.into_iter().collect();

    // Complex multi-way expression hitting All, Any, Difference, Parity, Range, and repeated leaves.
    let win_expr = ch
        .view()
        .and(&dn)
        .or(sr.view().and(&ch))
        .and_not(dn.view().xor(&sr))
        .within_range(5..=u64::MAX);
    let win_oracle: BTreeSet<u64> = ch_set
        .union(&dn_set)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(&sr_set)
        .copied()
        .filter(|&x| {
            let in_ch = ch_set.contains(&x);
            let in_dn = dn_set.contains(&x);
            let in_sr = sr_set.contains(&x);
            let left = in_ch && (in_dn || in_sr);
            let right = in_dn ^ in_sr;
            left && !right && x >= 5
        })
        .collect();
    assert_expr_matches_oracle(
        &win_expr,
        &win_oracle,
        &[0, 4, 65_537, 131_074, u64::MAX - 1],
        "windowed_64bit_fusion",
    );

    // Full-chunk OR short-circuit (acc == u64::MAX) in windowed evaluator.
    let full_or = ch.view().or(&dn).or(&sr);
    let full_or_oracle: BTreeSet<u64> = ch_set
        .union(&dn_set)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(&sr_set)
        .copied()
        .collect();
    assert_eq!(full_or.count_wide(), full_or_oracle.len() as u128);
    assert_eq!(
        full_or
            .materialize(IntSetPolicy::chunked())
            .unwrap()
            .cardinality(),
        full_or_oracle.len() as u64
    );
}

#[test]
fn int_expr_all_execution_drivers_and_windowed_fusion() {
    // 1. Skewed flat All -> ProbeAll driver (small <= 256 vs large across all backends).
    let small_vals: Vec<u32> = (0_u32..40).map(|i| i * 37).collect();
    let large_vals: Vec<u32> = (0_u32..4_096).filter(|x| x % 2 == 0).collect();
    let mid_vals: Vec<u32> = (0_u32..4_096).filter(|x| x % 3 == 0).collect();
    let oracle_skew: BTreeSet<u32> = small_vals
        .iter()
        .copied()
        .filter(|x| x % 2 == 0 && x % 3 == 0)
        .collect();
    for &(_, pol, _) in &ALL_POLICIES {
        let s = build_set(&small_vals, pol).unwrap();
        let l = build_set(&large_vals, pol).unwrap();
        let m = build_set(&mid_vals, pol).unwrap();
        let e = s.view().and(&l).and(&m);
        assert_expr_matches_oracle(&e, &oracle_skew, &[1, 37, 74, 5_000], "probe_all");
    }

    // 2. Comparable-size flat All -> LeapfrogAll driver (> 256 elements, similar cardinalities).
    let lf_a: Vec<u64> = (0_u64..1_200)
        .map(|i| i * 5)
        .chain([u64::MAX - 10, u64::MAX])
        .collect();
    let lf_b: Vec<u64> = (0_u64..1_200)
        .map(|i| i * 7)
        .chain([u64::MAX - 5, u64::MAX])
        .collect();
    let lf_c: Vec<u64> = (0_u64..1_200)
        .map(|i| i * 3)
        .chain([u64::MAX - 10, u64::MAX])
        .collect();
    let lf_oracle: BTreeSet<u64> = lf_a
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .intersection(&lf_b.iter().copied().collect())
        .copied()
        .collect::<BTreeSet<_>>()
        .intersection(&lf_c.iter().copied().collect())
        .copied()
        .collect();
    for pol in [
        IntSetPolicy::sorted(),
        IntSetPolicy::roaring(),
        IntSetPolicy::chunked(),
    ] {
        let sa = FrozenIntSet::try_from_iter(lf_a.iter().copied(), pol).unwrap();
        let sb = FrozenIntSet::try_from_iter(lf_b.iter().copied(), pol).unwrap();
        let sc = FrozenIntSet::try_from_iter(lf_c.iter().copied(), pol).unwrap();
        let expr = sa.view().and(&sb).and(&sc);
        assert_expr_matches_oracle(&expr, &lf_oracle, &[1, 105, u64::MAX - 1], "leapfrog_all");
        // Leapfrog with upper bound cutting off early.
        let clipped_oracle: BTreeSet<u64> =
            lf_oracle.iter().copied().filter(|&x| x <= 500).collect();
        assert_expr_matches_oracle(
            &expr.within_range(..=500),
            &clipped_oracle,
            &[501, u64::MAX],
            "leapfrog_clipped",
        );
    }

    // 3. CoverHeap driver (> 8 leaves in Any and Parity, with overlapping elements).
    let leaf_sets: Vec<FrozenIntSet<u32>> = (0_u32..12)
        .map(|k| {
            let vals: Vec<u32> = (0_u32..30).map(|i| i * 3 + (k % 5)).collect();
            FrozenIntSet::try_from_iter(vals, IntSetPolicy::roaring()).unwrap()
        })
        .collect();
    let mut any_expr = IntSetExpr::<u32>::empty();
    let mut xor_expr = IntSetExpr::<u32>::empty();
    let mut any_oracle = BTreeSet::new();
    let mut xor_oracle = BTreeSet::new();
    for set in &leaf_sets {
        any_expr = any_expr.or(set);
        xor_expr = xor_expr.xor(set);
        for v in set {
            any_oracle.insert(v);
            if !xor_oracle.remove(&v) {
                xor_oracle.insert(v);
            }
        }
    }
    assert_expr_matches_oracle(&any_expr, &any_oracle, &[0, 1, 99, 1000], "cover_heap_any");
    assert_expr_matches_oracle(&xor_expr, &xor_oracle, &[0, 1, 99, 1000], "cover_heap_xor");

    check_windowed_64bit_fusion();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EventId(u32);

impl Domain for EventId {}

impl WordCodec for EventId {
    type Word = u32;

    fn encode(&self) -> u32 {
        self.0
    }

    fn decode(word: &u32) -> Option<Self> {
        Some(Self(*word))
    }
}

#[test]
fn int_expr_signed_restricted_codecs_and_wide_extremes() {
    // Signed i64 boundaries (MIN, -1, 0, 1, MAX).
    let a: FrozenIntSet<i64> = [i64::MIN, -100, -1, 0, 1, i64::MAX].into_iter().collect();
    let b: FrozenIntSet<i64> = [i64::MIN, -1, 0, 42, i64::MAX].into_iter().collect();
    let expr = a.view().xor(&b);
    let oracle: BTreeSet<i64> = [-100, 1, 42].into_iter().collect();
    assert_expr_matches_oracle(&expr, &oracle, &[i64::MIN, -1, 0, i64::MAX], "i64_extremes");
    assert_eq!(
        a.view().within_range(-100..=1).iter().collect::<Vec<_>>(),
        vec![-100, -1, 0, 1]
    );

    // Restricted codec `char` straddling the UTF-16 surrogate gap (0xD800..=0xDFFF).
    let chars_a: FrozenIntSet<char> = ['\0', 'a', '\u{D7FF}', '\u{E000}', char::MAX]
        .into_iter()
        .collect();
    let chars_b: FrozenIntSet<char> = ['a', '\u{E000}'].into_iter().collect();
    let comp = chars_b.view().complement_in(&chars_a);
    assert_eq!(
        comp.iter().collect::<Vec<_>>(),
        vec!['\0', '\u{D7FF}', char::MAX]
    );
    let ranged_chars = chars_a.view().within_range('\u{D7FF}'..='\u{E000}');
    assert_eq!(
        ranged_chars.iter().collect::<Vec<_>>(),
        vec!['\u{D7FF}', '\u{E000}']
    );

    // NonZeroU32 restricted codec (0 is an invalid code).
    let nz_a: FrozenIntSet<NonZeroU32> = [1, 5, 10, u32::MAX]
        .into_iter()
        .map(|v| NonZeroU32::new(v).unwrap())
        .collect();
    let nz_b: FrozenIntSet<NonZeroU32> = [5, u32::MAX]
        .into_iter()
        .map(|v| NonZeroU32::new(v).unwrap())
        .collect();
    assert_eq!(
        nz_a.view().and_not(&nz_b).iter().collect::<Vec<_>>(),
        vec![NonZeroU32::new(1).unwrap(), NonZeroU32::new(10).unwrap()]
    );

    // Custom WordCodec newtype.
    let e1: FrozenIntSet<EventId> = [EventId(1), EventId(2), EventId(9)].into_iter().collect();
    let e2: FrozenIntSet<EventId> = [EventId(2), EventId(9), EventId(12)].into_iter().collect();
    assert_eq!(
        e1.view().and(&e2).iter().collect::<Vec<_>>(),
        vec![EventId(2), EventId(9)]
    );
}

#[test]
fn int_expr_deep_plans_stack_safety_and_spill_scratch() {
    // Alternating nested operators create depth > 64 (exceeding INLINE_EVAL_DEPTH = 32
    // and INLINE_BLOCK_DEPTH = 32), exercising both EvalScratch::spill and BlockScratch::spill!
    let even: FrozenIntSet<u32> =
        FrozenIntSet::try_from_iter((0_u32..128).filter(|x| x % 2 == 0), IntSetPolicy::dense())
            .unwrap();
    let mult3: FrozenIntSet<u32> =
        FrozenIntSet::try_from_iter((0_u32..128).filter(|x| x % 3 == 0), IntSetPolicy::dense())
            .unwrap();
    let low: FrozenIntSet<u32> =
        FrozenIntSet::try_from_iter(0_u32..128, IntSetPolicy::chunked()).unwrap();
    let single: FrozenIntSet<u32> =
        FrozenIntSet::try_from_iter([0_u32, 6, 12, 18, 24], IntSetPolicy::sorted()).unwrap();

    let mut expr = even.view();
    let mut oracle: BTreeSet<u32> = even.iter().collect();
    let s_m3: BTreeSet<u32> = mult3.iter().collect();
    let s_low: BTreeSet<u32> = low.iter().collect();
    let s_single: BTreeSet<u32> = single.iter().collect();

    // 80 alternating layers: depth >= 80 without flattening collapsing them.
    for step in 0..80 {
        match step % 4 {
            0 => {
                expr = expr.or(&mult3);
                oracle = oracle.union(&s_m3).copied().collect();
            }
            1 => {
                expr = expr.and(&low);
                oracle = oracle.intersection(&s_low).copied().collect();
            }
            2 => {
                expr = expr.and_not(&single);
                oracle = oracle.difference(&s_single).copied().collect();
            }
            _ => {
                expr = expr.xor(&single);
                oracle = oracle.symmetric_difference(&s_single).copied().collect();
            }
        }
    }
    assert_expr_matches_oracle(&expr, &oracle, &[1, 6, 7, 127, 128], "deep_depth_80");

    // 2,000-node flat and alternating chains must construct, evaluate, and drop iteratively.
    let mut chain = even.view();
    for step in 0..2_000 {
        chain = if step % 2 == 0 {
            chain.or(&mult3)
        } else {
            chain.and(&low)
        };
    }
    let expected_chain: BTreeSet<u32> = (0_u32..128).filter(|x| x % 2 == 0 || x % 3 == 0).collect();
    assert_eq!(chain.count_wide(), expected_chain.len() as u128);
    assert!(chain.contains(&6));
    assert!(!chain.contains(&5));
    drop(chain);
}

#[test]
fn int_expr_materialize_policy_enforcement_and_sharing() {
    let sparse_u64: FrozenIntSet<u64> = FrozenIntSet::try_from_iter(
        [0_u64, 1_u64 << 32, 2_u64 << 32, 3_u64 << 32],
        IntSetPolicy::sorted(),
    )
    .unwrap();
    let extra_u64: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([1_u64, 4_u64 << 32], IntSetPolicy::sorted()).unwrap();

    // Identity materialization with matching explicit policy shares Arc in O(1),
    // while Auto replans a forced representation cleanly.
    let shared_mat = sparse_u64
        .view()
        .materialize(IntSetPolicy::sorted())
        .unwrap();
    assert!(shared_mat.shares_storage_with(&sparse_u64));
    let auto_mat = sparse_u64.view().materialize(IntSetPolicy::auto()).unwrap();
    assert_eq!(auto_mat, sparse_u64);

    // Identity shortcut MUST still check forced policy errors.
    let err_dense = sparse_u64
        .view()
        .materialize(IntSetPolicy::dense().with_dense_budget(64))
        .unwrap_err();
    assert!(matches!(err_dense, IntSetError::DenseBudgetExceeded { .. }));

    let err_roaring = sparse_u64
        .view()
        .materialize(IntSetPolicy::roaring().with_roaring_partition_limit(2))
        .unwrap_err();
    assert!(matches!(
        err_roaring,
        IntSetError::RoaringPartitionLimit { .. }
    ));

    // Compound expression policy checks.
    let combined = sparse_u64.view().or(&extra_u64);
    assert!(matches!(
        combined
            .materialize(IntSetPolicy::dense().with_dense_budget(64))
            .unwrap_err(),
        IntSetError::DenseBudgetExceeded { .. }
    ));
    assert!(matches!(
        combined
            .materialize(IntSetPolicy::roaring().with_roaring_partition_limit(2))
            .unwrap_err(),
        IntSetError::RoaringPartitionLimit { .. }
    ));

    // Empty expression still honors forced representation policy.
    for &(_, pol, repr) in &ALL_POLICIES {
        let empty_mat = IntSetExpr::<u32>::empty().materialize(pol).unwrap();
        assert!(empty_mat.is_empty());
        assert_eq!(empty_mat.representation(), repr);
    }
}

#[test]
fn int_expr_thread_safety_and_concurrent_readers() {
    #[cfg(target_has_atomic = "ptr")]
    {
        fn assert_send_sync<T: Send + Sync>() {}
        fn assert_send<T: Send>() {}
        assert_send_sync::<IntSetExpr<'static, u64>>();
        assert_send_sync::<IntSetCardinalityBounds>();
        assert_send::<frost_integer::integer::IntSetExprIter<'static, 'static, u64>>();
    }

    let a: FrozenIntSet<u64> = (0_u64..1_000).filter(|x| x % 2 == 0).collect();
    let b: FrozenIntSet<u64> = (200_u64..1_200).filter(|x| x % 3 == 0).collect();
    let c: FrozenIntSet<u64> = (400_u64..800).filter(|x| x % 5 == 0).collect();
    let expr = a.view().or(&b).and_not(&c);
    let expected: Vec<u64> = expr.iter().collect();

    std::thread::scope(|scope| {
        for tid in 0..4_u64 {
            let expr_ref = &expr;
            let expected_ref = &expected;
            scope.spawn(move || {
                assert_eq!(expr_ref.count_wide(), expected_ref.len() as u128);
                assert_eq!(expr_ref.first(), expected_ref.first().copied());
                assert!(!expr_ref.is_empty());
                assert_eq!(expr_ref.iter().collect::<Vec<_>>(), *expected_ref);
                let win = expr_ref.iter_window(tid * 10, 25).collect::<Vec<_>>();
                let want_win: Vec<u64> = expected_ref
                    .iter()
                    .copied()
                    .skip(usize::try_from(tid * 10).unwrap())
                    .take(25)
                    .collect();
                assert_eq!(win, want_win);
                for &v in expected_ref.iter().take(20) {
                    assert!(expr_ref.contains(&v));
                }
            });
        }
    });
}

fn assert_elem_type<T: ElementType<Item = u64>>() {}

#[test]
fn int_expr_parameterized_read_and_iter_contracts() {
    let scope = ContractScope::new("IntSetExpr", "int-set");
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton_zero", vec![0]),
        ("singleton_max", vec![u64::MAX]),
        ("pair_extremes", vec![0, u64::MAX]),
        ("n17", (0_u64..17).map(|i| i * 11 + 3).collect()),
    ];
    let sets: Vec<(&str, FrozenIntSet<u64>)> = fixtures
        .iter()
        .map(|(name, xs)| {
            (
                *name,
                FrozenIntSet::try_from_iter(xs.iter().copied(), IntSetPolicy::auto()).unwrap(),
            )
        })
        .collect();
    let idx_fixtures: Vec<(&str, usize)> =
        sets.iter().enumerate().map(|(i, (n, _))| (*n, i)).collect();

    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &idx_fixtures,
        build: |idx: &usize| sets[*idx].1.view(),
        oracle: |idx: &usize| sets[*idx].1.iter().collect(),
        len: |e: &IntSetExpr<'_, u64>| usize::try_from(e.count_wide()).expect("small"),
        trait_len: |e: &IntSetExpr<'_, u64>| usize::try_from(e.try_cardinality().unwrap()).expect("small"),
        is_empty: IntSetExpr::is_empty,
        trait_is_empty: |e: &IntSetExpr<'_, u64>| e.count_wide() == 0,
        observe: |e: &IntSetExpr<'_, u64>| {
            let a: Vec<u64> = e.iter().collect();
            let b: Vec<u64> = <IntSetExpr<'_, u64> as ValueElements>::values(e).collect();
            assert_eq!(a, b);
            a
        },
        normalize: |v| v,
    );

    for (name, set) in &sets {
        let model: Vec<u64> = set.iter().collect();
        let expr = set.view();
        assert_frost_iter!(
            scope: scope.clone(),
            step: *name,
            model: &model,
            make_iter: || expr.iter(),
            flags: [fused],
        );
    }

    // Ensure ElementType::Item matches K.
    assert_elem_type::<IntSetExpr<'_, u64>>();
}

fn check_gap_ranges_and_leapfrog() {
    // 1. Gap ranges inside envelopes for SingleLeaf, ProbeAll, LeapfrogAll, CoverLinear, CoverHeap.
    let g1: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([0_u64, 5_000], IntSetPolicy::sorted()).unwrap();
    let g2: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([0_u64, 5_000], IntSetPolicy::roaring()).unwrap();
    assert_eq!(
        g1.view().iter_range(100..=200).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert_eq!(
        g1.view().and(&g2).iter_range(100..=200).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert_eq!(
        g1.view().or(&g2).iter_range(100..=200).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert_eq!(
        g1.view()
            .and_not(&g2)
            .iter_range(100..=200)
            .collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    // Excluded u64::MAX and Excluded 0 on iter_range and iter_range_window.
    assert_eq!(
        g1.view()
            .iter_range((Bound::Excluded(u64::MAX), Bound::Unbounded))
            .collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert_eq!(
        g1.view()
            .iter_range_window((Bound::Unbounded, Bound::Excluded(0)), 0, 5)
            .collect::<Vec<_>>(),
        Vec::<u64>::new()
    );

    // LeapfrogAll with gap range where seek_ge finds element > hi and where driver starts in gap.
    let lf_x: FrozenIntSet<u64> = FrozenIntSet::try_from_iter(
        (0_u64..400).map(|i| i * 2).chain([10_000]),
        IntSetPolicy::roaring(),
    )
    .unwrap();
    let lf_y: FrozenIntSet<u64> = FrozenIntSet::try_from_iter(
        (0_u64..400).map(|i| i * 2 + 1).chain([10_000]),
        IntSetPolicy::roaring(),
    )
    .unwrap();
    let lf_expr = lf_x.view().and(&lf_y);
    // Bounds are [0, 401] (neither proven empty nor proven non-empty), hits first_word_plan in is_empty!
    assert!(!lf_expr.is_empty());
    assert_eq!(lf_expr.first(), Some(10_000));
    assert_eq!(
        lf_expr.iter_range(500..=9_999).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert_eq!(
        lf_expr.iter_range(0..=9_999).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert!(lf_expr.clone().within_range(0..=9_999).is_empty());
    // Roaring multi-way materialize via WordDriver (not windowed).
    let lf_z: FrozenIntSet<u64> = FrozenIntSet::try_from_iter(
        (0_u64..400).map(|i| i * 3).chain([10_000]),
        IntSetPolicy::roaring(),
    )
    .unwrap();
    assert_eq!(
        lf_x.view()
            .and(&lf_y)
            .and(&lf_z)
            .materialize(IntSetPolicy::auto())
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        vec![10_000]
    );

    // CoverHeap (> 8 leaves) with gap range so heap initializes empty.
    let gap_leaves: Vec<FrozenIntSet<u32>> = (0_u32..10)
        .map(|k| FrozenIntSet::try_from_iter([k, 10_000 + k], IntSetPolicy::roaring()).unwrap())
        .collect();
    let mut big_or = IntSetExpr::<u32>::empty();
    for s in &gap_leaves {
        big_or = big_or.or(s);
    }
    assert_eq!(
        big_or.iter_range(500..=600).collect::<Vec<_>>(),
        Vec::<u32>::new()
    );
}

fn check_window_gap_and_repeat_cache() {
    // 2. Windowed 64-bit execution with Dense spanning a >65,536 zero-word gap,
    //    partial-window DenseSlice, and repeated Sorted + Chunked::Array leaves in one block.
    let dense_gapped: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([10_u64, 15, 131_100, 131_105], IntSetPolicy::dense()).unwrap();
    let arr_chunked: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([10_u64, 15, 20, 65_540, 131_100], IntSetPolicy::chunked())
            .unwrap();
    let sorted_small: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([10_u64, 20, 131_105, 200_000], IntSetPolicy::sorted())
            .unwrap();
    // Repeated leaves in both branches of a nested expression hit WindowLeaf block cache (`last_blk == target_blk`).
    let repeat_win = arr_chunked
        .view()
        .and(&sorted_small)
        .or(dense_gapped.view().and_not(&arr_chunked))
        .xor(sorted_small.view().and(&dense_gapped));
    let sa: BTreeSet<u64> = arr_chunked.iter().collect();
    let sd: BTreeSet<u64> = dense_gapped.iter().collect();
    let ss: BTreeSet<u64> = sorted_small.iter().collect();
    let repeat_oracle: BTreeSet<u64> = sa
        .union(&sd)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(&ss)
        .copied()
        .filter(|x| {
            let lhs = (sa.contains(x) && ss.contains(x)) || (sd.contains(x) && !sa.contains(x));
            let rhs = ss.contains(x) && sd.contains(x);
            lhs ^ rhs
        })
        .collect();
    assert_expr_matches_oracle(
        &repeat_win,
        &repeat_oracle,
        &[0, 10, 15, 20, 65_540, 131_100, 131_105, 200_000],
        "window_gap_and_repeat_cache",
    );

    // Nested Arena Range pushed on top of a Range node (`REWRITE-INT-RANGE-INTERSECT` empty outcome).
    let range_empty = arr_chunked
        .view()
        .or(&sorted_small)
        .within_range(10..=100)
        .within_range(200..=300);
    assert!(range_empty.is_empty());

    // Disjoint difference on compound arena (`(A | B) - disjoint`).
    let disjoint: FrozenIntSet<u64> = [999_999_u64].into_iter().collect();
    let unchanged = arr_chunked.view().or(&sorted_small).and_not(&disjoint);
    assert_eq!(unchanged.count_wide(), sa.union(&ss).count() as u128);

    // Arena + Leaf where Leaf is equal to Arena's single-node root after Parity unwrap.
    let p_unwrap = arr_chunked.view().xor(&sorted_small).xor(&sorted_small);
    assert_eq!(
        p_unwrap.iter().collect::<Vec<_>>(),
        arr_chunked.iter().collect::<Vec<_>>()
    );
    assert_eq!(
        p_unwrap.iter_range(30..=50).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
    assert_eq!(
        p_unwrap.clone().and(&arr_chunked).count_wide(),
        u128::from(arr_chunked.cardinality())
    );
    assert_eq!(
        p_unwrap.clone().or(&arr_chunked).count_wide(),
        u128::from(arr_chunked.cardinality())
    );
    assert!(p_unwrap.clone().and_not(&arr_chunked).is_empty());
    assert!(p_unwrap.xor(&arr_chunked).is_empty());

    // Skewed ProbeAll with gap range so driver initializes empty (`next.is_none()`).
    let tiny_gap: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter([0_u64, 5_000], IntSetPolicy::sorted()).unwrap();
    let big_gap: FrozenIntSet<u64> =
        FrozenIntSet::try_from_iter((0_u64..1_000).map(|i| i * 5), IntSetPolicy::sorted()).unwrap();
    assert_eq!(
        tiny_gap
            .view()
            .and(&big_gap)
            .iter_range(100..=200)
            .collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
}

fn check_u32_and_u64_symmetry() {
    // u32 LeapfrogAll + u64 CoverHeap + u32 multi-way windowed Dense/Chunked/Sorted parity.
    let lf32_a: FrozenIntSet<u32> =
        FrozenIntSet::try_from_iter((0_u32..400).map(|i| i * 3), IntSetPolicy::sorted()).unwrap();
    let lf32_b: FrozenIntSet<u32> =
        FrozenIntSet::try_from_iter((0_u32..400).map(|i| i * 5), IntSetPolicy::roaring()).unwrap();
    let lf32_e = lf32_a.view().and(&lf32_b);
    let lf32_want: BTreeSet<u32> = (0_u32..400)
        .map(|i| i * 3)
        .filter(|x| x % 5 == 0 && *x < 400 * 5)
        .collect();
    assert_expr_matches_oracle(&lf32_e, &lf32_want, &[1, 15, 2_000], "u32_leapfrog");
    assert_eq!(
        lf32_e.iter_range(100..=104).collect::<Vec<_>>(),
        Vec::<u32>::new()
    );

    let heap64_leaves: Vec<FrozenIntSet<u64>> = (0_u64..10)
        .map(|k| {
            FrozenIntSet::try_from_iter(
                (0_u64..15).map(|i| i * 4 + (k % 3)),
                IntSetPolicy::roaring(),
            )
            .unwrap()
        })
        .collect();
    let mut heap64_or = IntSetExpr::<u64>::empty();
    let mut heap64_oracle = BTreeSet::new();
    for s in &heap64_leaves {
        heap64_or = heap64_or.or(s);
        heap64_oracle.extend(s.iter());
    }
    assert_expr_matches_oracle(&heap64_or, &heap64_oracle, &[0, 3, 100], "u64_cover_heap");
    assert_eq!(
        heap64_or.iter_range(1_000..=2_000).collect::<Vec<_>>(),
        Vec::<u64>::new()
    );

    // u32 multi-way windowed execution (Dense + Chunked Array/Bitmap/Full + Sorted).
    let mut ch32_vals: Vec<u32> = vec![0, 5, 65_535];
    ch32_vals.extend((0_u32..4_200).map(|i| 65_536 + i * 2));
    ch32_vals.extend(131_072_u32..(131_072 + 65_536));
    let ch32 =
        FrozenIntSet::try_from_iter(ch32_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let dn32_vals: Vec<u32> = (65_500_u32..140_000).filter(|x| x % 3 == 0).collect();
    let dn32 =
        FrozenIntSet::try_from_iter(dn32_vals.iter().copied(), IntSetPolicy::dense()).unwrap();
    let sr32_vals: Vec<u32> = vec![5, 65_536, 131_072, 131_075];
    let sr32 =
        FrozenIntSet::try_from_iter(sr32_vals.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let win32 = ch32
        .view()
        .and(&dn32)
        .or(sr32.view().and(&ch32))
        .and_not(dn32.view().xor(&sr32))
        .within_range(5..=200_000);
    let ch32_s: BTreeSet<u32> = ch32_vals.into_iter().collect();
    let dn32_s: BTreeSet<u32> = dn32_vals.into_iter().collect();
    let sr32_s: BTreeSet<u32> = sr32_vals.into_iter().collect();
    let win32_oracle: BTreeSet<u32> = ch32_s
        .union(&dn32_s)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(&sr32_s)
        .copied()
        .filter(|x| {
            let l = ch32_s.contains(x) && (dn32_s.contains(x) || sr32_s.contains(x));
            let r = dn32_s.contains(x) ^ sr32_s.contains(x);
            l && !r && (5..=200_000).contains(x)
        })
        .collect();
    assert_expr_matches_oracle(
        &win32,
        &win32_oracle,
        &[0, 5, 65_537, 131_072],
        "u32_windowed",
    );
}

#[test]
fn int_expr_gap_ranges_window_cache_and_edge_branches() {
    check_gap_ranges_and_leapfrog();
    check_window_gap_and_repeat_cache();
    check_u32_and_u64_symmetry();
}

#[derive(Clone, Debug)]
enum AstOp {
    Leaf(usize),
    And(Box<AstOp>, Box<AstOp>),
    Or(Box<AstOp>, Box<AstOp>),
    AndNot(Box<AstOp>, Box<AstOp>),
    Xor(Box<AstOp>, Box<AstOp>),
    CompIn(Box<AstOp>, usize),
    Range(Box<AstOp>, u32, u32),
}

fn ast_strategy(num_leaves: usize) -> impl Strategy<Value = AstOp> {
    let leaf = (0..num_leaves).prop_map(AstOp::Leaf);
    leaf.prop_recursive(4, 24, 2, move |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| AstOp::And(Box::new(a), Box::new(b))),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| AstOp::Or(Box::new(a), Box::new(b))),
            (inner.clone(), inner.clone())
                .prop_map(|(a, b)| AstOp::AndNot(Box::new(a), Box::new(b))),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| AstOp::Xor(Box::new(a), Box::new(b))),
            (inner.clone(), 0..num_leaves).prop_map(|(a, u)| AstOp::CompIn(Box::new(a), u)),
            (inner, 0_u32..160, 0_u32..160).prop_map(|(a, lo, hi)| AstOp::Range(
                Box::new(a),
                lo,
                hi
            )),
        ]
    })
}

fn eval_ast<'a>(
    ast: &AstOp,
    sets: &'a [FrozenIntSet<u32>],
    oracles: &[BTreeSet<u32>],
) -> (IntSetExpr<'a, u32>, BTreeSet<u32>) {
    match ast {
        AstOp::Leaf(i) => (sets[*i].view(), oracles[*i].clone()),
        AstOp::And(l, r) => {
            let (el, ol) = eval_ast(l, sets, oracles);
            let (er, or) = eval_ast(r, sets, oracles);
            (el.and(er), ol.intersection(&or).copied().collect())
        }
        AstOp::Or(l, r) => {
            let (el, ol) = eval_ast(l, sets, oracles);
            let (er, or) = eval_ast(r, sets, oracles);
            (el.or(er), ol.union(&or).copied().collect())
        }
        AstOp::AndNot(l, r) => {
            let (el, ol) = eval_ast(l, sets, oracles);
            let (er, or) = eval_ast(r, sets, oracles);
            (el.and_not(er), ol.difference(&or).copied().collect())
        }
        AstOp::Xor(l, r) => {
            let (el, ol) = eval_ast(l, sets, oracles);
            let (er, or) = eval_ast(r, sets, oracles);
            (el.xor(er), ol.symmetric_difference(&or).copied().collect())
        }
        AstOp::CompIn(inner, u) => {
            let (ei, oi) = eval_ast(inner, sets, oracles);
            (
                ei.complement_in(&sets[*u]),
                oracles[*u].difference(&oi).copied().collect(),
            )
        }
        AstOp::Range(inner, lo, hi) => {
            let (ei, oi) = eval_ast(inner, sets, oracles);
            let o = if lo <= hi {
                oi.into_iter().filter(|x| x >= lo && x <= hi).collect()
            } else {
                BTreeSet::new()
            };
            (ei.within_range(*lo..=*hi), o)
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn int_expr_proptest_arbitrary_trees_match_btreeset_across_backends(
        leaf_data in prop::collection::vec(
            (0_usize..4, prop::collection::vec(0_u32..160, 0..32)),
            4..=4
        ),
        ast in ast_strategy(4),
        win_offset in 0_u64..16,
        win_limit in 0_usize..16,
    ) {
        let mut sets = Vec::with_capacity(4);
        let mut oracles = Vec::with_capacity(4);
        for (pol_idx, vals) in leaf_data {
            let (_, pol, _) = ALL_POLICIES[pol_idx];
            sets.push(FrozenIntSet::try_from_iter(vals.iter().copied(), pol).unwrap());
            oracles.push(vals.into_iter().collect());
        }
        let (expr, oracle) = eval_ast(&ast, &sets, &oracles);
        let probes: Vec<u32> = (0_u32..160).step_by(7).collect();
        assert_expr_matches_oracle(&expr, &oracle, &probes, "proptest");
        let win_got: Vec<u32> = expr.iter_window(win_offset, win_limit).collect();
        let win_want: Vec<u32> = oracle
            .iter()
            .copied()
            .skip(usize::try_from(win_offset).unwrap())
            .take(win_limit)
            .collect();
        prop_assert_eq!(win_got, win_want);
    }
}
