//! Parameterized boundary contract and differential truth-oracle tests for
//! borrowed [`SetView`], [`SetSource`], [`PreparedSetExpr`], and consuming set
//! algebra (`into_union`, `into_intersection`, `into_difference`,
//! `into_symmetric_difference`).
#![forbid(unsafe_code)]
#![allow(
    clippy::too_many_lines,
    clippy::mutable_key_type,
    reason = "comprehensive contract conformance tests use DropTracked and PanicProbe keys with interior counters"
)]

use core::cmp::Ordering;
#[cfg(feature = "std")]
use core::hash::{BuildHasher, Hash, Hasher};
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_stored::family::{FrozenOrderedSet, MutableOrderedSet};
use frost_stored::read::SetContains;
use frost_stored::set_view::{
    CountBounds, PreparedExprError, PreparedExprLimits, PreparedSetExpr, PreparedSetExprBuilder,
    view,
};
use frost_stored::{Frozen, SealExt};
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, TaggedKey};
use frost_test_support::trackers::{
    DropTracked, DropTracker, Operation, PanicProbe, PanicSentinel,
};
use frost_test_support::{assert_frost_iter, assert_frost_rep, assert_frost_set_laws};

#[cfg(feature = "std")]
use frost_stored::family::{FrozenHashSet, MutableHashSet};
#[cfg(feature = "std")]
use frost_test_support::contracts::{ConstantBuildHasher, DeterministicBuildHasher};
#[cfg(feature = "std")]
use std::collections::HashSet;

// ---------------------------------------------------------------------------
// Helpers & custom non-Clone / non-Default / Ord-only / Hash-only fixtures
// ---------------------------------------------------------------------------

/// `Ord`-only element: intentionally implements neither `Clone`, `Default`,
/// `Debug`, nor `Hash`.
struct OrdOnly(u32);

impl PartialEq for OrdOnly {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for OrdOnly {}

impl PartialOrd for OrdOnly {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrdOnly {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

/// `Eq + Hash`-only element: intentionally implements neither `Ord`, `Clone`,
/// `Default`, nor `Debug`.
#[cfg(feature = "std")]
struct HashOnly(u32);

#[cfg(feature = "std")]
impl PartialEq for HashOnly {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

#[cfg(feature = "std")]
impl Eq for HashOnly {}

#[cfg(feature = "std")]
impl Hash for HashOnly {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

/// Custom `BuildHasher` that intentionally implements neither `Clone` nor
/// `Default`, carrying an observable identity tag.
#[cfg(feature = "std")]
struct UniqueHasher {
    seed: u64,
}

#[cfg(feature = "std")]
impl UniqueHasher {
    fn new(seed: u64) -> Self {
        Self { seed }
    }

    fn seed(&self) -> u64 {
        self.seed
    }
}

#[cfg(feature = "std")]
impl BuildHasher for UniqueHasher {
    type Hasher = frost_test_support::contracts::DeterministicHasher;

    fn build_hasher(&self) -> Self::Hasher {
        frost_test_support::contracts::DeterministicHasher::new(self.seed)
    }
}

fn sorted_vec<'a>(iter: impl Iterator<Item = &'a u64>) -> Vec<u64> {
    let mut out: Vec<u64> = iter.copied().collect();
    out.sort_unstable();
    out
}

fn sorted_tags<'a>(
    iter: impl Iterator<Item = &'a TaggedKey<i32, &'static str>>,
) -> Vec<(i32, &'static str)> {
    let mut out: Vec<(i32, &'static str)> = iter.map(|t| (*t.key(), *t.tag())).collect();
    out.sort_unstable_by_key(|&(k, _)| k);
    out
}

fn assert_bounds_sound(label: &str, bounds: CountBounds, actual: usize) {
    let actual_u128 = u128::try_from(actual).expect("usize fits u128");
    assert!(
        bounds.lower() <= actual_u128,
        "{label}: lower bound {} exceeded actual {actual_u128}",
        bounds.lower()
    );
    if let Some(upper) = bounds.upper() {
        assert!(
            actual_u128 <= upper,
            "{label}: actual {actual_u128} exceeded upper bound {upper}"
        );
    }
}

fn check_partial_hints<'a, T: 'a>(mut iter: impl Iterator<Item = &'a T>, expected_len: usize) {
    let mut remaining = expected_len;
    loop {
        let (lo, hi) = iter.size_hint();
        assert!(
            lo <= remaining,
            "size_hint lower {lo} > remaining {remaining}"
        );
        if let Some(upper) = hi {
            assert!(
                remaining <= upper,
                "size_hint upper {upper} < remaining {remaining}"
            );
        }
        if iter.next().is_some() {
            remaining -= 1;
        } else {
            assert_eq!(remaining, 0, "iterator stopped early");
            assert_eq!(
                iter.size_hint(),
                (0, Some(0)),
                "exhausted hint must be (0, Some(0))"
            );
            assert!(iter.next().is_none(), "iterator must be fused");
            assert_eq!(
                iter.size_hint(),
                (0, Some(0)),
                "post-fused hint must stay (0, Some(0))"
            );
            break;
        }
    }
}

// ============================================================================
// 1. Borrowed `SetView`: Boolean laws, mixed backends, nested trees, bounds
// ============================================================================

#[test]
fn set_view_laws_and_mixed_backend_differential_parity() {
    // FrozenOrderedSet via SetView
    assert_frost_set_laws!(
        scope: ContractScope::new("set_view_frozen_ordered", "alloc"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<FrozenOrderedSet<u64>>(),
        project: |s: &FrozenOrderedSet<u64>| s.as_slice().to_vec(),
        union: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).union(view(b)).iter().copied().collect()
        },
        intersection: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).intersection(view(b)).iter().copied().collect()
        },
        difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).difference(view(b)).iter().copied().collect()
        },
        symmetric_difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).symmetric_difference(view(b)).iter().copied().collect()
        },
        union_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).union(view(b)).try_count_usize().unwrap()
        },
        intersection_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).intersection(view(b)).try_count_usize().unwrap()
        },
        difference_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).difference(view(b)).try_count_usize().unwrap()
        },
        symmetric_difference_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).symmetric_difference(view(b)).try_count_usize().unwrap()
        },
        is_subset: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).is_subset(&view(b))
        },
        is_superset: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).is_superset(&view(b))
        },
        is_disjoint: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            view(a).is_disjoint(&view(b))
        },
    );

    // MutableOrderedSet + Frozen<BTreeSet<u64>> via SetView
    assert_frost_set_laws!(
        scope: ContractScope::new("set_view_mutable_ordered", "alloc"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<MutableOrderedSet<u64>>(),
        project: |s: &MutableOrderedSet<u64>| s.iter().copied().collect(),
        union: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).union(view(b)).iter().copied().collect()
        },
        intersection: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).intersection(view(b)).iter().copied().collect()
        },
        difference: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).difference(view(b)).iter().copied().collect()
        },
        symmetric_difference: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).symmetric_difference(view(b)).iter().copied().collect()
        },
        union_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).union(view(b)).try_count_usize().unwrap()
        },
        intersection_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).intersection(view(b)).try_count_usize().unwrap()
        },
        difference_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).difference(view(b)).try_count_usize().unwrap()
        },
        symmetric_difference_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).symmetric_difference(view(b)).try_count_usize().unwrap()
        },
        is_subset: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).is_subset(&view(b))
        },
        is_superset: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).is_superset(&view(b))
        },
        is_disjoint: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).is_disjoint(&view(b))
        },
    );

    // Cross-backend nested expressions across FrozenOrderedSet, MutableOrderedSet,
    // BTreeSet, Frozen<BTreeSet>, and (std) FrozenHashSet / MutableHashSet / HashSet.
    for &n in &BOUNDARY_SIZES {
        let a_raw: Vec<u64> = (0..n).map(|i| (i * 2) as u64).collect();
        let b_raw: Vec<u64> = (0..n).map(|i| (i * 3) as u64).collect();
        let c_raw: Vec<u64> = (0..n).map(|i| (i * 2 + 1) as u64).collect();
        let d_raw: Vec<u64> = (0..n).map(|i| (i + 1) as u64).collect();

        let oa: BTreeSet<u64> = a_raw.iter().copied().collect();
        let ob: BTreeSet<u64> = b_raw.iter().copied().collect();
        let oc: BTreeSet<u64> = c_raw.iter().copied().collect();
        let od: BTreeSet<u64> = d_raw.iter().copied().collect();

        let fa: FrozenOrderedSet<u64> = a_raw.iter().copied().collect();
        let mb: MutableOrderedSet<u64> = b_raw.iter().copied().collect();
        let fc: Frozen<BTreeSet<u64>> = oc.clone().seal();

        // ((fa ∪ mb) △ fc) ∩ od
        let expr = view(&fa)
            .union(view(&mb))
            .symmetric_difference(view(&fc))
            .intersection(view(&od));

        let expected: BTreeSet<u64> = oa
            .union(&ob)
            .copied()
            .collect::<BTreeSet<_>>()
            .symmetric_difference(&oc)
            .copied()
            .collect::<BTreeSet<_>>()
            .intersection(&od)
            .copied()
            .collect();

        let expected_vec: Vec<u64> = expected.iter().copied().collect();
        assert_eq!(sorted_vec(expr.iter()), expected_vec, "nested n={n}");
        assert_eq!(expr.try_count_usize().unwrap(), expected_vec.len());
        assert_eq!(expr.is_empty(), expected_vec.is_empty());
        assert_bounds_sound("nested_expr", expr.bounds(), expected_vec.len());
        check_partial_hints(expr.iter(), expected_vec.len());

        // Check contains parity on every hit and miss in 0..=(3*n + 4)
        for q in 0..=((n * 3 + 4) as u64) {
            assert_eq!(
                expr.contains(&q),
                expected.contains(&q),
                "contains({q}) n={n}"
            );
        }

        // Verify independent repeated iter() calls produce identical results.
        assert_eq!(sorted_vec(expr.iter()), sorted_vec(expr.iter()));
    }

    #[cfg(feature = "std")]
    {
        // Collision-heavy FrozenHashSet + MutableHashSet + std HashSet + Frozen<HashSet>
        assert_frost_set_laws!(
            scope: ContractScope::new("set_view_hash_collision", "std"),
            universe: &[0, 1, 2, 3],
            build: |xs: &[u64]| {
                FrozenHashSet::from_iter_with_hasher(
                    xs.iter().copied(),
                    ConstantBuildHasher::new(42),
                )
            },
            project: |s: &FrozenHashSet<u64, ConstantBuildHasher>| sorted_vec(s.iter()),
            union: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                    b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    view(a).union(view(b)).iter().copied(),
                    ConstantBuildHasher::new(42),
                )
            },
            intersection: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                           b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    view(a).intersection(view(b)).iter().copied(),
                    ConstantBuildHasher::new(42),
                )
            },
            difference: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                         b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    view(a).difference(view(b)).iter().copied(),
                    ConstantBuildHasher::new(42),
                )
            },
            symmetric_difference: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                                   b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                FrozenHashSet::from_iter_with_hasher(
                    view(a).symmetric_difference(view(b)).iter().copied(),
                    ConstantBuildHasher::new(42),
                )
            },
            union_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                          b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).union(view(b)).try_count_usize().unwrap()
            },
            intersection_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                                 b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).intersection(view(b)).try_count_usize().unwrap()
            },
            difference_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                               b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).difference(view(b)).try_count_usize().unwrap()
            },
            symmetric_difference_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                                         b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).symmetric_difference(view(b)).try_count_usize().unwrap()
            },
            is_subset: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                        b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).is_subset(&view(b))
            },
            is_superset: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                          b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).is_superset(&view(b))
            },
            is_disjoint: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                          b: &FrozenHashSet<u64, ConstantBuildHasher>| {
                view(a).is_disjoint(&view(b))
            },
        );

        // Cross-family ordered + hash + mutable hash + Frozen<HashSet>
        let fo: FrozenOrderedSet<u64> = [1, 2, 3, 4].into_iter().collect();
        let fh =
            FrozenHashSet::from_iter_with_hasher([3, 4, 5, 6], DeterministicBuildHasher::new(1));
        let mut mh = MutableHashSet::with_hasher(ConstantBuildHasher::new(9));
        mh.extend([2, 4, 6, 8]);
        let mut raw_h = HashSet::with_hasher(DeterministicBuildHasher::new(77));
        raw_h.extend([1, 5, 8]);
        let frozen_raw_h: Frozen<HashSet<u64, DeterministicBuildHasher>> = raw_h.seal();

        let mixed = view(&fo)
            .union(view(&fh))
            .difference(view(&mh))
            .symmetric_difference(view(&frozen_raw_h));
        // (({1,2,3,4} ∪ {3,4,5,6}) \ {2,4,6,8}) = {1,3,5}; {1,3,5} △ {1,5,8} = {3,8}
        assert_eq!(sorted_vec(mixed.iter()), vec![3, 8]);
        assert!(mixed.contains(&3));
        assert!(mixed.contains(&8));
        assert!(!mixed.contains(&1));
        assert!(!mixed.contains(&5));
    }
}

// ============================================================================
// 2. `[SET-REP]` Representative Retention & Provenance Counterexamples
// ============================================================================

#[test]
fn set_view_and_prepared_representative_retention_provenance() {
    type PairTagged = (Vec<(i32, &'static str)>, Vec<(i32, &'static str)>);

    let cases: Vec<(&str, PairTagged)> = vec![
        (
            "lr_overlap",
            (
                vec![(1, "L1"), (2, "L2"), (3, "L3")],
                vec![(2, "R2"), (3, "R3"), (4, "R4")],
            ),
        ),
        (
            "rl_swapped",
            (
                vec![(2, "R2"), (3, "R3"), (4, "R4")],
                vec![(1, "L1"), (2, "L2"), (3, "L3")],
            ),
        ),
        ("disjoint", (vec![(1, "L1")], vec![(2, "R2")])),
        ("empty_left", (vec![], vec![(7, "R7")])),
        ("empty_right", (vec![(7, "L7")], vec![])),
    ];

    let build_pair = |(l, r): &PairTagged| {
        let a: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
            l.iter().map(|&(k, t)| TaggedKey::new(k, t)).collect();
        let b: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
            r.iter().map(|&(k, t)| TaggedKey::new(k, t)).collect();
        (a, b)
    };

    // Union retains left representative via SetView.
    assert_frost_rep!(
        scope: ContractScope::new("set_view_union_rep", "alloc"),
        step: "union_left_rep",
        cases: &cases,
        unique_classes: true,
        build: |pair: &PairTagged| {
            let (a, b) = build_pair(pair);
            sorted_tags(view(&a).union(view(&b)).iter())
        },
        project_tags: |v: &Vec<(i32, &'static str)>| v.clone(),
        expected_tags: |(l, r): &PairTagged| {
            let mut m = std::collections::BTreeMap::new();
            for &(k, t) in l {
                m.entry(k).or_insert(t);
            }
            for &(k, t) in r {
                m.entry(k).or_insert(t);
            }
            m.into_iter().collect()
        },
        probe: |v: &Vec<(i32, &'static str)>, k: &i32| {
            v.iter().find(|&&(ck, _)| ck == *k).map(|&(_, t)| t)
        },
    );

    // Intersection retains left representative via SetView.
    assert_frost_rep!(
        scope: ContractScope::new("set_view_inter_rep", "alloc"),
        step: "intersection_left_rep",
        cases: &cases,
        unique_classes: true,
        build: |pair: &PairTagged| {
            let (a, b) = build_pair(pair);
            sorted_tags(view(&a).intersection(view(&b)).iter())
        },
        project_tags: |v: &Vec<(i32, &'static str)>| v.clone(),
        expected_tags: |(l, r): &PairTagged| {
            let r_keys: BTreeSet<i32> = r.iter().map(|&(k, _)| k).collect();
            let mut m = std::collections::BTreeMap::new();
            for &(k, t) in l {
                if r_keys.contains(&k) {
                    m.entry(k).or_insert(t);
                }
            }
            m.into_iter().collect()
        },
        probe: |v: &Vec<(i32, &'static str)>, k: &i32| {
            v.iter().find(|&&(ck, _)| ck == *k).map(|&(_, t)| t)
        },
    );

    // Provenance counterexamples from set-algebra.md section 3 and algebra/sets.md:
    let a: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(7, "A"), TaggedKey::new(1, "A1")]
            .into_iter()
            .collect();
    let b: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(7, "B"), TaggedKey::new(2, "B2")]
            .into_iter()
            .collect();
    let c: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(7, "C"), TaggedKey::new(3, "C3")]
            .into_iter()
            .collect();

    // 1. (A \ B) ∪ C: A's 7 is rejected by B, so C's 7 MUST survive.
    let v_diff_union = view(&a).difference(view(&b)).union(view(&c));
    let p_diff_union = v_diff_union
        .try_prepare::<TaggedKey<i32, &'static str>>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(
        sorted_tags(v_diff_union.iter()),
        vec![(1, "A1"), (3, "C3"), (7, "C")]
    );
    assert_eq!(
        sorted_tags(p_diff_union.iter()),
        vec![(1, "A1"), (3, "C3"), (7, "C")]
    );

    // 2. XOR grouping: (A △ B) △ C yields C's 7, while A △ (B △ C) yields A's 7!
    let v_xor_left = view(&a)
        .symmetric_difference(view(&b))
        .symmetric_difference(view(&c));
    let v_xor_right = view(&a).symmetric_difference(view(&b).symmetric_difference(view(&c)));
    let p_xor_left = v_xor_left
        .try_prepare::<TaggedKey<i32, &'static str>>(PreparedExprLimits::default())
        .unwrap();
    let p_xor_right = v_xor_right
        .try_prepare::<TaggedKey<i32, &'static str>>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(
        sorted_tags(v_xor_left.iter()),
        vec![(1, "A1"), (2, "B2"), (3, "C3"), (7, "C")]
    );
    assert_eq!(
        sorted_tags(p_xor_left.iter()),
        vec![(1, "A1"), (2, "B2"), (3, "C3"), (7, "C")]
    );
    assert_eq!(
        sorted_tags(v_xor_right.iter()),
        vec![(1, "A1"), (2, "B2"), (3, "C3"), (7, "A")]
    );
    assert_eq!(
        sorted_tags(p_xor_right.iter()),
        vec![(1, "A1"), (2, "B2"), (3, "C3"), (7, "A")]
    );

    // 3. Nonlocal XOR cancellation counterexample: (A △ B) △ A yields A's 7 (not B's!).
    let v_xor_aba = view(&a)
        .symmetric_difference(view(&b))
        .symmetric_difference(view(&a));
    let p_xor_aba = v_xor_aba
        .try_prepare::<TaggedKey<i32, &'static str>>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(sorted_tags(v_xor_aba.iter()), vec![(2, "B2"), (7, "A")]);
    assert_eq!(sorted_tags(p_xor_aba.iter()), vec![(2, "B2"), (7, "A")]);

    // 4. Mirror absorption counterexample: (B ∩ A) ∪ A yields B's 7 (different from A).
    let v_mirror = view(&b).intersection(view(&a)).union(view(&a));
    let p_mirror = v_mirror
        .try_prepare::<TaggedKey<i32, &'static str>>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(sorted_tags(v_mirror.iter()), vec![(1, "A1"), (7, "B")]);
    assert_eq!(sorted_tags(p_mirror.iter()), vec![(1, "A1"), (7, "B")]);
}

// ============================================================================
// 3. Non-Clone, 0-drop views, Ord-only / Hash-only, non-'static borrows
// ============================================================================

#[test]
fn set_view_non_clone_zero_drop_nonstatic_and_minimal_key_bounds() {
    // Ord-only, !Clone, !Default, !Debug, !Hash
    let o1: FrozenOrderedSet<OrdOnly> = [OrdOnly(1), OrdOnly(3), OrdOnly(5)].into_iter().collect();
    let o2: MutableOrderedSet<OrdOnly> = [OrdOnly(3), OrdOnly(4)].into_iter().collect();
    let ov = view(&o1).union(view(&o2));
    assert!(ov.contains(&OrdOnly(4)));
    assert!(!ov.contains(&OrdOnly(9)));
    let vals: Vec<u32> = ov.iter().map(|x| x.0).collect();
    assert_eq!(vals, vec![1, 3, 5, 4]);

    // !Clone DropTracked: 0 drops during view construction, queries, iteration, and PreparedSetExpr
    let tracker = DropTracker::default();
    {
        let s1: FrozenOrderedSet<DropTracked<u32>> =
            [1, 2, 3].into_iter().map(|v| tracker.track(v)).collect();
        let s2: MutableOrderedSet<DropTracked<u32>> =
            [2, 3, 4].into_iter().map(|v| tracker.track(v)).collect();
        assert_eq!(tracker.dropped(), 0);
        {
            let v = view(&s1).symmetric_difference(view(&s2));
            let prep = v
                .try_prepare::<DropTracked<u32>>(PreparedExprLimits::default())
                .unwrap();
            let got_v: Vec<u32> = v.iter().map(|t| *t.value()).collect();
            let got_p: Vec<u32> = prep.iter().map(|t| *t.value()).collect();
            assert_eq!(got_v, vec![1, 4]);
            assert_eq!(got_p, vec![1, 4]);
            assert_eq!(tracker.dropped(), 0, "borrowed views must cause zero drops");
        }
        assert_eq!(
            tracker.dropped(),
            0,
            "dropping borrowed views must drop zero elements"
        );
    }
    assert_eq!(tracker.dropped(), 6);
    assert_eq!(tracker.live(), 0);

    // Non-'static local borrowed &str members
    let owned_strings = [
        String::from("read"),
        String::from("write"),
        String::from("exec"),
    ];
    let left_refs: FrozenOrderedSet<&str> = [owned_strings[0].as_str(), owned_strings[1].as_str()]
        .into_iter()
        .collect();
    let right_refs: MutableOrderedSet<&str> =
        [owned_strings[1].as_str(), owned_strings[2].as_str()]
            .into_iter()
            .collect();
    let ref_view = view(&left_refs).intersection(view(&right_refs));
    assert!(ref_view.contains(&"write"));
    assert!(!ref_view.contains(&"read"));
    assert_eq!(ref_view.iter().copied().collect::<Vec<_>>(), vec!["write"]);

    // Borrowed `&str` query against `String` members (ordered + custom non-Default hash)
    let str_ord: FrozenOrderedSet<String> =
        ["read", "write"].into_iter().map(String::from).collect();
    let str_mut: MutableOrderedSet<String> =
        ["write", "admin"].into_iter().map(String::from).collect();
    let str_view = view(&str_ord).union(view(&str_mut));
    assert!(str_view.contains("admin"));
    assert!(!str_view.contains("delete"));
    let str_prep: PreparedSetExpr<'_, String, str> = str_view
        .try_prepare::<str>(PreparedExprLimits::default())
        .unwrap();
    assert!(str_prep.contains("read"));
    assert!(str_prep.contains("admin"));
    assert!(!str_prep.contains("delete"));

    #[cfg(feature = "std")]
    {
        // Hash-only, !Ord, !Clone, !Default, !Debug, custom !Clone !Default hasher
        let h1 = FrozenHashSet::from_iter_with_hasher(
            [HashOnly(10), HashOnly(20)],
            UniqueHasher::new(11),
        );
        let h2 = FrozenHashSet::from_iter_with_hasher(
            [HashOnly(20), HashOnly(30)],
            UniqueHasher::new(22),
        );
        let hv = view(&h1).symmetric_difference(view(&h2));
        assert!(hv.contains(&HashOnly(10)));
        assert!(hv.contains(&HashOnly(30)));
        assert!(!hv.contains(&HashOnly(20)));
        let mut hvals: Vec<u32> = hv.iter().map(|x| x.0).collect();
        hvals.sort_unstable();
        assert_eq!(hvals, vec![10, 30]);

        // Cross-family String lookup with `&str` across Ordered + custom-hasher HashSet
        let hstr = FrozenHashSet::from_iter_with_hasher(
            [String::from("write"), String::from("audit")],
            UniqueHasher::new(99),
        );
        let cross = view(&str_ord).difference(view(&hstr));
        assert!(cross.contains("read"));
        assert!(!cross.contains("write"));
        let cross_prep = cross
            .try_prepare::<str>(PreparedExprLimits::default())
            .unwrap();
        assert!(cross_prep.contains("read"));
        assert!(!cross_prep.contains("write"));
        assert_eq!(
            cross_prep.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["read"]
        );
    }
}

// ============================================================================
// 4. `PreparedSetExpr`: laws, n-ary folds, caps, deep iterative stack, bounds
// ============================================================================

#[test]
fn prepared_set_expr_laws_limits_deep_trees_and_errors() {
    assert_frost_set_laws!(
        scope: ContractScope::new("prepared_set_expr", "alloc"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<FrozenOrderedSet<u64>>(),
        project: |s: &FrozenOrderedSet<u64>| s.as_slice().to_vec(),
        union: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).union(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.iter().copied().collect()
        },
        intersection: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).intersection(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.iter().copied().collect()
        },
        difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).difference(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.iter().copied().collect()
        },
        symmetric_difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).symmetric_difference(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.iter().copied().collect()
        },
        union_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).union(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.try_count_usize().unwrap()
        },
        intersection_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).intersection(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.try_count_usize().unwrap()
        },
        difference_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).difference(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.try_count_usize().unwrap()
        },
        symmetric_difference_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let expr = view(a).symmetric_difference(view(b)).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            expr.try_count_usize().unwrap()
        },
        is_subset: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let ea = view(a).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            let eb = view(b).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            ea.is_subset(&eb)
        },
        is_superset: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let ea = view(a).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            let eb = view(b).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            ea.is_superset(&eb)
        },
        is_disjoint: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            let ea = view(a).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            let eb = view(b).try_prepare::<u64>(PreparedExprLimits::default()).unwrap();
            ea.is_disjoint(&eb)
        },
    );

    // Heterogeneous leaves in a single PreparedSetExpr + n-ary folds + partial hints
    let s0: FrozenOrderedSet<u64> = [1, 2, 3, 4].into_iter().collect();
    let s1: MutableOrderedSet<u64> = [3, 4, 5, 6].into_iter().collect();
    let s2: BTreeSet<u64> = [4, 5, 6, 7].into_iter().collect();

    let mut builder: PreparedSetExprBuilder<'_, u64> = PreparedSetExprBuilder::new();
    let n0 = builder.try_leaf(&s0).unwrap();
    let n1 = builder.try_leaf(&s1).unwrap();
    let n2 = builder.try_leaf(&s2).unwrap();
    let all_u = builder
        .try_union_all(&[n0.clone(), n1.clone(), n2.clone()])
        .unwrap();
    let all_i = builder.try_intersection_all(&[n0, n1, n2]).unwrap();
    let root = builder.try_difference(&all_u, &all_i).unwrap();
    let expr = builder.try_build(&root).unwrap();

    // Union={1..=7}, Intersection={4}, Difference={1,2,3,5,6,7}
    assert_eq!(sorted_vec(expr.iter()), vec![1, 2, 3, 5, 6, 7]);
    assert_eq!(expr.try_count(), Ok(6));
    assert!(!expr.is_empty());
    assert_bounds_sound("prepared_heterogeneous", expr.bounds(), 6);
    check_partial_hints(expr.iter(), 6);

    // Indeterminate bounds (lower=0, upper>0) when intersection is empty vs non-empty
    let disj_a: FrozenOrderedSet<u64> = [1, 3, 5].into_iter().collect();
    let disj_b: FrozenOrderedSet<u64> = [2, 4, 6].into_iter().collect();
    let empty_inter = view(&disj_a)
        .intersection(view(&disj_b))
        .try_prepare::<u64>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(empty_inter.bounds(), CountBounds::new(0, Some(3)));
    assert!(empty_inter.is_empty());
    assert_eq!(empty_inter.try_count(), Ok(0));
    check_partial_hints(empty_inter.iter(), 0);

    // Non-empty with lower=0, upper>0
    let overlap_b: FrozenOrderedSet<u64> = [2, 3, 6].into_iter().collect();
    let nonempty_inter = view(&disj_a)
        .intersection(view(&overlap_b))
        .try_prepare::<u64>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(nonempty_inter.bounds(), CountBounds::new(0, Some(3)));
    assert!(!nonempty_inter.is_empty());
    assert_eq!(nonempty_inter.try_count(), Ok(1));

    // O(1) lower > 0 fast path on is_empty()
    let non_empty_union = view(&disj_a)
        .union(view(&disj_b))
        .try_prepare::<u64>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(non_empty_union.bounds().lower(), 3);
    assert!(!non_empty_union.is_empty());

    // Exact leaf count shortcut
    let single_leaf = view(&disj_a)
        .try_prepare::<u64>(PreparedExprLimits::default())
        .unwrap();
    assert_eq!(single_leaf.bounds().exact_count(), Some(3));
    assert_eq!(single_leaf.try_count(), Ok(3));

    // Deep nested chain (depth 96 > inline stack 32) exercising heap fallback on all 4 ops
    let mut deep: PreparedSetExprBuilder<'_, u64> =
        PreparedSetExprBuilder::with_limits(PreparedExprLimits::new(256, 8));
    let da = deep.try_leaf(&s0).unwrap();
    let db = deep.try_leaf(&s1).unwrap();
    let emp = deep.try_empty().unwrap();
    let mut cur = da.clone();
    for step in 0..96_usize {
        cur = match step % 4 {
            0 => deep.try_union(&cur, &emp).unwrap(),
            1 => deep.try_intersection(&cur, &da).unwrap(),
            2 => deep.try_difference(&cur, &emp).unwrap(),
            _ => deep.try_symmetric_difference(&cur, &emp).unwrap(),
        };
    }
    let deep_root = deep.try_symmetric_difference(&cur, &db).unwrap();
    let deep_expr = deep.try_build(&deep_root).unwrap();
    // {1,2,3,4} △ {3,4,5,6} = {1,2,5,6}
    assert_eq!(sorted_vec(deep_expr.iter()), vec![1, 2, 5, 6]);
    for k in 0..=8_u64 {
        let want = matches!(k, 1 | 2 | 5 | 6);
        assert_eq!(deep_expr.contains(&k), want);
        assert_eq!(
            <PreparedSetExpr<'_, u64> as SetContains<u64>>::contains(&deep_expr, &k),
            want
        );
    }

    // Cap enforcement leaves builder state unchanged
    let mut capped: PreparedSetExprBuilder<'_, u64> =
        PreparedSetExprBuilder::with_limits(PreparedExprLimits::new(3, 2));
    let c0 = capped.try_leaf(&s0).unwrap();
    let c1 = capped.try_leaf(&s1).unwrap();
    assert!(matches!(
        capped.try_union_all(&[c0.clone(), c1.clone(), c0.clone()]),
        Err(PreparedExprError::NodeLimitExceeded { .. })
    ));
    assert_eq!(
        capped.node_count(),
        2,
        "failed try_union_all must not partially mutate"
    );
    assert!(matches!(
        capped.try_intersection_all(&[c0.clone(), c1.clone(), c0.clone()]),
        Err(PreparedExprError::NodeLimitExceeded { .. })
    ));
    assert!(matches!(
        capped.try_symmetric_difference_all(&[c0.clone(), c1, c0]),
        Err(PreparedExprError::NodeLimitExceeded { .. })
    ));
    assert_eq!(capped.node_count(), 2);
}

// ============================================================================
// 5. Consuming Ordered Set Algebra: laws, zero-copy, drop counts, iterators, unwind
// ============================================================================

#[test]
fn consuming_ordered_set_algebra_laws_zero_copy_drops_and_unwind() {
    // 5a. FrozenOrderedSet consuming Boolean laws
    assert_frost_set_laws!(
        scope: ContractScope::new("frozen_ordered_consuming", "alloc"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<FrozenOrderedSet<u64>>(),
        project: |s: &FrozenOrderedSet<u64>| s.as_slice().to_vec(),
        union: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| a.clone().into_union(b.clone()),
        intersection: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_intersection(b.clone())
        },
        difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_difference(b.clone())
        },
        symmetric_difference: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_symmetric_difference(b.clone())
        },
        union_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_union_iter(b.clone()).count()
        },
        intersection_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_intersection_iter(b.clone()).count()
        },
        difference_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_difference_iter(b.clone()).count()
        },
        symmetric_difference_count: |a: &FrozenOrderedSet<u64>, b: &FrozenOrderedSet<u64>| {
            a.clone().into_symmetric_difference_iter(b.clone()).count()
        },
        is_subset: FrozenOrderedSet::is_subset,
        is_superset: FrozenOrderedSet::is_superset,
        is_disjoint: FrozenOrderedSet::is_disjoint,
    );

    // 5b. MutableOrderedSet consuming Boolean laws (covers all size-skew branches!)
    assert_frost_set_laws!(
        scope: ContractScope::new("mutable_ordered_consuming", "alloc"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<MutableOrderedSet<u64>>(),
        project: |s: &MutableOrderedSet<u64>| s.iter().copied().collect(),
        union: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| a.clone().into_union(b.clone()),
        intersection: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_intersection(b.clone())
        },
        difference: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_difference(b.clone())
        },
        symmetric_difference: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_symmetric_difference(b.clone())
        },
        union_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_union(b.clone()).len()
        },
        intersection_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_intersection(b.clone()).len()
        },
        difference_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_difference(b.clone()).len()
        },
        symmetric_difference_count: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            a.clone().into_symmetric_difference(b.clone()).len()
        },
        is_subset: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).is_subset(&view(b))
        },
        is_superset: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).is_superset(&view(b))
        },
        is_disjoint: |a: &MutableOrderedSet<u64>, b: &MutableOrderedSet<u64>| {
            view(a).is_disjoint(&view(b))
        },
    );

    // 5c. Zero-copy pointer identity fast paths on FrozenOrderedSet
    let right: FrozenOrderedSet<u64> = [10, 20, 30].into_iter().collect();
    let right_ptr = right.as_slice().as_ptr();
    let u_empty_l = FrozenOrderedSet::default().into_union(right);
    assert_eq!(
        u_empty_l.as_slice().as_ptr(),
        right_ptr,
        "empty.into_union(R) must be zero-copy"
    );

    let left: FrozenOrderedSet<u64> = [1, 2, 3].into_iter().collect();
    let left_ptr = left.as_slice().as_ptr();
    let u_empty_r = left.into_union(FrozenOrderedSet::default());
    assert_eq!(
        u_empty_r.as_slice().as_ptr(),
        left_ptr,
        "L.into_union(empty) must be zero-copy"
    );

    // Disjoint-range fast paths in BOTH orientations (`a_last < b_first` and `b_last < a_first`)
    let lo_a: FrozenOrderedSet<u64> = [1, 2, 3].into_iter().collect();
    let hi_b: FrozenOrderedSet<u64> = [10, 20, 30].into_iter().collect();
    assert_eq!(
        lo_a.clone().into_union(hi_b.clone()).as_slice(),
        &[1, 2, 3, 10, 20, 30]
    );
    assert_eq!(hi_b.into_union(lo_a).as_slice(), &[1, 2, 3, 10, 20, 30]);

    let left_diff: FrozenOrderedSet<u64> = [1, 2, 3].into_iter().collect();
    let left_diff_ptr = left_diff.as_slice().as_ptr();
    let disj_hi: FrozenOrderedSet<u64> = [100, 200].into_iter().collect();
    let d_disj = left_diff.into_difference(disj_hi);
    assert_eq!(
        d_disj.as_slice().as_ptr(),
        left_diff_ptr,
        "L.into_difference(disjoint_range) must be zero-copy"
    );

    let sub: FrozenOrderedSet<u64> = [2, 4, 6].into_iter().collect();
    let sub_ptr = sub.as_slice().as_ptr();
    let sup: FrozenOrderedSet<u64> = (0..100_u64).collect();
    let i_sub = sub.into_intersection(sup);
    assert_eq!(
        i_sub.as_slice().as_ptr(),
        sub_ptr,
        "subset.into_intersection(superset) must keep backing buffer in place"
    );

    let xor_r: FrozenOrderedSet<u64> = [5, 6].into_iter().collect();
    let xor_r_ptr = xor_r.as_slice().as_ptr();
    assert_eq!(
        FrozenOrderedSet::default()
            .into_symmetric_difference(xor_r)
            .as_slice()
            .as_ptr(),
        xor_r_ptr
    );

    // 5d. Representative retention (`[SET-REP]`) on skewed MutableOrderedSet::into_union
    // and into_intersection (exercises both `replace` and `take` fast paths!)
    let small_left: MutableOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(2, "L2"), TaggedKey::new(4, "L4")]
            .into_iter()
            .collect();
    let large_right: MutableOrderedSet<TaggedKey<i32, &'static str>> =
        (0..20_i32).map(|k| TaggedKey::new(k, "R")).collect();
    let mut_u = small_left.clone().into_union(large_right.clone());
    assert_eq!(mut_u.get(&TaggedKey::new(2, "")).unwrap().tag(), &"L2");
    assert_eq!(mut_u.get(&TaggedKey::new(4, "")).unwrap().tag(), &"L4");
    assert_eq!(mut_u.get(&TaggedKey::new(0, "")).unwrap().tag(), &"R");

    // Large left intersected with small right (exercises `other.len() * 4 < self.len()` `take` path!)
    let large_left: MutableOrderedSet<TaggedKey<i32, &'static str>> =
        (0..20_i32).map(|k| TaggedKey::new(k, "L")).collect();
    let small_right: MutableOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(2, "R2"), TaggedKey::new(17, "R17")]
            .into_iter()
            .collect();
    let mut_i = large_left.into_intersection(small_right);
    assert_eq!(sorted_tags(mut_i.iter()), vec![(2, "L"), (17, "L")]);

    // Representative retention on FrozenOrderedSet consuming ops
    let fl: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [
        TaggedKey::new(1, "L1"),
        TaggedKey::new(2, "L2"),
        TaggedKey::new(3, "L3"),
    ]
    .into_iter()
    .collect();
    let fr: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [
        TaggedKey::new(2, "R2"),
        TaggedKey::new(3, "R3"),
        TaggedKey::new(4, "R4"),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        sorted_tags(fl.clone().into_union(fr.clone()).iter()),
        vec![(1, "L1"), (2, "L2"), (3, "L3"), (4, "R4")]
    );
    assert_eq!(
        sorted_tags(fl.clone().into_intersection(fr.clone()).iter()),
        vec![(2, "L2"), (3, "L3")]
    );
    assert_eq!(
        sorted_tags(fl.clone().into_difference(fr.clone()).iter()),
        vec![(1, "L1")]
    );
    assert_eq!(
        sorted_tags(fl.into_symmetric_difference(fr).iter()),
        vec![(1, "L1"), (4, "R4")]
    );

    // 5e. Non-Clone DropTracked exact intermediate & final drop counts
    for op in [
        "union",
        "intersection",
        "difference",
        "symmetric_difference",
    ] {
        let tracker = DropTracker::default();
        let l: FrozenOrderedSet<DropTracked<u32>> =
            [1, 2, 3, 4].into_iter().map(|v| tracker.track(v)).collect();
        let r: FrozenOrderedSet<DropTracked<u32>> =
            [3, 4, 5, 6].into_iter().map(|v| tracker.track(v)).collect();
        // |L|=4, |R|=4, |L∩R|=2
        let res = match op {
            "union" => {
                let out = l.into_union(r);
                assert_eq!(
                    tracker.dropped(),
                    2,
                    "into_union drops only 2 right duplicates"
                );
                assert_eq!(tracker.live(), 6);
                out
            }
            "intersection" => {
                let out = l.into_intersection(r);
                assert_eq!(
                    tracker.dropped(),
                    6,
                    "into_intersection drops 2 left + 4 right"
                );
                assert_eq!(tracker.live(), 2);
                out
            }
            "difference" => {
                let out = l.into_difference(r);
                assert_eq!(
                    tracker.dropped(),
                    6,
                    "into_difference drops 2 left + 4 right"
                );
                assert_eq!(tracker.live(), 2);
                out
            }
            _ => {
                let out = l.into_symmetric_difference(r);
                assert_eq!(
                    tracker.dropped(),
                    4,
                    "into_sym_diff drops both copies of 2 overlaps"
                );
                assert_eq!(tracker.live(), 4);
                out
            }
        };
        drop(res);
        assert_eq!(tracker.dropped(), 8, "all 8 elements dropped for {op}");
        assert_eq!(tracker.live(), 0);
    }

    // 5f. Consuming iterator contracts: partial drop (`owned_drop`), fused, size_hint, Debug
    let scope = ContractScope::new("consuming_ordered_iter", "alloc");
    let left_model: FrozenOrderedSet<u32> = [1, 2, 4, 6, 8].into_iter().collect();
    let right_model: FrozenOrderedSet<u32> = [2, 3, 6, 9].into_iter().collect();

    assert!(
        format!(
            "{:?}",
            left_model.clone().into_union_iter(right_model.clone())
        )
        .contains("IntoSetUnion")
    );
    assert!(
        format!(
            "{:?}",
            left_model
                .clone()
                .into_intersection_iter(right_model.clone())
        )
        .contains("IntoSetIntersection")
    );
    assert!(
        format!(
            "{:?}",
            left_model.clone().into_difference_iter(right_model.clone())
        )
        .contains("IntoSetDifference")
    );
    assert!(
        format!(
            "{:?}",
            left_model
                .clone()
                .into_symmetric_difference_iter(right_model.clone())
        )
        .contains("IntoSetSymmetricDifference")
    );

    assert_frost_iter!(
        scope: scope.clone(),
        step: "into_union_iter",
        model: &[1_u32, 2, 3, 4, 6, 8, 9],
        make_iter: || left_model.clone().into_union_iter(right_model.clone()),
        flags: [fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        step: "into_intersection_iter",
        model: &[2_u32, 6],
        make_iter: || left_model.clone().into_intersection_iter(right_model.clone()),
        flags: [fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        step: "into_difference_iter",
        model: &[1_u32, 4, 8],
        make_iter: || left_model.clone().into_difference_iter(right_model.clone()),
        flags: [fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        step: "into_symmetric_difference_iter",
        model: &[1_u32, 3, 4, 8, 9],
        make_iter: || left_model.clone().into_symmetric_difference_iter(right_model.clone()),
        flags: [fused],
    );

    // Partial-drop verification across consuming iterators with !Clone DropTracked
    assert_frost_iter!(
        scope: scope.clone(),
        sizes: &[0, 1, 2, 3, 7],
        make_owned_iter: |n, tracker| {
            let split = n / 2;
            let l: FrozenOrderedSet<DropTracked<usize>> =
                (0..split).map(|i| tracker.track(i * 2)).collect();
            let r: FrozenOrderedSet<DropTracked<usize>> =
                (split..n).map(|i| tracker.track(i * 2 + 1)).collect();
            l.into_union_iter(r)
        },
        flags: [owned_drop],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        sizes: &[0, 1, 2, 3, 7],
        make_owned_iter: |n, tracker| {
            let l: FrozenOrderedSet<DropTracked<usize>> =
                (0..n).map(|i| tracker.track(i)).collect();
            let r: FrozenOrderedSet<DropTracked<usize>> = FrozenOrderedSet::default();
            l.into_difference_iter(r)
        },
        flags: [owned_drop],
    );
    assert_frost_iter!(
        scope: scope,
        sizes: &[0, 1, 2, 3, 7],
        make_owned_iter: |n, tracker| {
            let split = n / 2;
            let l: FrozenOrderedSet<DropTracked<usize>> =
                (0..split).map(|i| tracker.track(i * 2)).collect();
            let r: FrozenOrderedSet<DropTracked<usize>> =
                (split..n).map(|i| tracker.track(i * 2 + 1)).collect();
            l.into_symmetric_difference_iter(r)
        },
        flags: [owned_drop],
    );

    // Explicit binary partial-drop sweep with heavy overlap at every stop point 0..=8
    for stop in 0..=8_usize {
        for op in 0..4_u8 {
            let tracker = DropTracker::default();
            let l: FrozenOrderedSet<DropTracked<u32>> = [1, 2, 3, 4, 5]
                .into_iter()
                .map(|v| tracker.track(v))
                .collect();
            let r: FrozenOrderedSet<DropTracked<u32>> = [3, 4, 5, 6, 7]
                .into_iter()
                .map(|v| tracker.track(v))
                .collect();
            let taken: Vec<DropTracked<u32>> = match op {
                0 => l.into_union_iter(r).take(stop).collect(),
                1 => l.into_intersection_iter(r).take(stop).collect(),
                2 => l.into_difference_iter(r).take(stop).collect(),
                _ => l.into_symmetric_difference_iter(r).take(stop).collect(),
            };
            assert_eq!(tracker.live(), taken.len());
            drop(taken);
            tracker.assert_all_dropped(10);
        }
    }

    // 5g. Unwind safety under panicking Ord::cmp during consuming operations
    for op in 0..4_u8 {
        let tracker = DropTracker::default();
        let probe = PanicProbe::default();
        let l: FrozenOrderedSet<PanicSentinel<DropTracked<u32>>> = (0..8_u32)
            .map(|v| probe.wrap(tracker.track(v * 2)))
            .collect();
        let r: FrozenOrderedSet<PanicSentinel<DropTracked<u32>>> = (0..8_u32)
            .map(|v| probe.wrap(tracker.track(v * 2 + 1)))
            .collect();
        probe.arm(Operation::Compare, 3);
        let caught = catch_unwind(AssertUnwindSafe(move || match op {
            0 => l.into_union(r),
            1 => l.into_intersection(r),
            2 => l.into_difference(r),
            _ => l.into_symmetric_difference(r),
        }));
        probe.disarm_all();
        assert!(caught.is_err(), "expected armed Compare panic for op {op}");
        tracker.assert_all_dropped(16);
    }
}

// ============================================================================
// 6. Consuming Hash Set Algebra (`std`): laws, hasher preservation, drops, unwind
// ============================================================================

#[cfg(feature = "std")]
#[test]
fn consuming_hash_set_algebra_laws_hasher_preservation_and_drops() {
    // FrozenHashSet consuming laws under ConstantBuildHasher (100% bucket collisions)
    assert_frost_set_laws!(
        scope: ContractScope::new("frozen_hash_consuming", "std"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| {
            FrozenHashSet::from_iter_with_hasher(xs.iter().copied(), ConstantBuildHasher::new(7))
        },
        project: |s: &FrozenHashSet<u64, ConstantBuildHasher>| sorted_vec(s.iter()),
        union: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                b: &FrozenHashSet<u64, ConstantBuildHasher>| a.clone().into_union(b.clone()),
        intersection: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                       b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_intersection(b.clone())
        },
        difference: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                     b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_difference(b.clone())
        },
        symmetric_difference: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                               b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_symmetric_difference(b.clone())
        },
        union_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                      b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_union(b.clone()).len()
        },
        intersection_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                             b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_intersection(b.clone()).len()
        },
        difference_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                           b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_difference(b.clone()).len()
        },
        symmetric_difference_count: |a: &FrozenHashSet<u64, ConstantBuildHasher>,
                                     b: &FrozenHashSet<u64, ConstantBuildHasher>| {
            a.clone().into_symmetric_difference(b.clone()).len()
        },
        is_subset: FrozenHashSet::is_subset,
        is_superset: FrozenHashSet::is_superset,
        is_disjoint: FrozenHashSet::is_disjoint,
    );

    // MutableHashSet consuming laws under DeterministicBuildHasher
    assert_frost_set_laws!(
        scope: ContractScope::new("mutable_hash_consuming", "std"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| {
            let mut m = MutableHashSet::with_hasher(DeterministicBuildHasher::new(13));
            m.extend(xs.iter().copied());
            m
        },
        project: |s: &MutableHashSet<u64, DeterministicBuildHasher>| sorted_vec(s.iter()),
        union: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                b: &MutableHashSet<u64, DeterministicBuildHasher>| a.clone().into_union(b.clone()),
        intersection: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                       b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_intersection(b.clone())
        },
        difference: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                     b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_difference(b.clone())
        },
        symmetric_difference: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                               b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_symmetric_difference(b.clone())
        },
        union_count: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                      b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_union(b.clone()).len()
        },
        intersection_count: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                             b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_intersection(b.clone()).len()
        },
        difference_count: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                           b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_difference(b.clone()).len()
        },
        symmetric_difference_count: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                                     b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            a.clone().into_symmetric_difference(b.clone()).len()
        },
        is_subset: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                    b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            view(a).is_subset(&view(b))
        },
        is_superset: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                      b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            view(a).is_superset(&view(b))
        },
        is_disjoint: |a: &MutableHashSet<u64, DeterministicBuildHasher>,
                      b: &MutableHashSet<u64, DeterministicBuildHasher>| {
            view(a).is_disjoint(&view(b))
        },
    );

    // Cross-hasher preservation (!Clone !Default UniqueHasher vs ConstantBuildHasher)
    // + [SET-REP] representative retention + !Clone DropTracked exact drop counts
    for frozen_mode in [true, false] {
        for op in 0..4_u8 {
            let tracker = DropTracker::default();
            let mut ml = MutableHashSet::with_hasher(UniqueHasher::new(101));
            for v in [1_u32, 2, 3, 4] {
                ml.insert(tracker.track(v));
            }
            let mut mr = MutableHashSet::with_hasher(ConstantBuildHasher::new(999));
            for v in [3_u32, 4, 5, 6] {
                mr.insert(tracker.track(v));
            }

            if frozen_mode {
                let fl = ml.freeze();
                let fr = mr.freeze();
                let out = match op {
                    0 => {
                        let o = fl.into_union(fr);
                        assert_eq!(tracker.dropped(), 2);
                        o
                    }
                    1 => {
                        let o = fl.into_intersection(fr);
                        assert_eq!(tracker.dropped(), 6);
                        o
                    }
                    2 => {
                        let o = fl.into_difference(fr);
                        assert_eq!(tracker.dropped(), 6);
                        o
                    }
                    _ => {
                        let o = fl.into_symmetric_difference(fr);
                        assert_eq!(tracker.dropped(), 4);
                        o
                    }
                };
                assert_eq!(out.hasher().seed(), 101, "left hasher must be preserved");
                drop(out);
            } else {
                let out = match op {
                    0 => {
                        let o = ml.into_union(mr);
                        assert_eq!(tracker.dropped(), 2);
                        o
                    }
                    1 => {
                        let o = ml.into_intersection(mr);
                        assert_eq!(tracker.dropped(), 6);
                        o
                    }
                    2 => {
                        let o = ml.into_difference(mr);
                        assert_eq!(tracker.dropped(), 6);
                        o
                    }
                    _ => {
                        let o = ml.into_symmetric_difference(mr);
                        assert_eq!(tracker.dropped(), 4);
                        o
                    }
                };
                assert_eq!(out.hasher().seed(), 101, "left hasher must be preserved");
                drop(out);
            }
            assert_eq!(tracker.dropped(), 8);
            assert_eq!(tracker.live(), 0);
        }
    }

    // Representative retention on cross-hasher FrozenHashSet
    let lh = FrozenHashSet::from_iter_with_hasher(
        [TaggedKey::new(1, "L1"), TaggedKey::new(2, "L2")],
        UniqueHasher::new(1),
    );
    let rh = FrozenHashSet::from_iter_with_hasher(
        [TaggedKey::new(2, "R2"), TaggedKey::new(3, "R3")],
        ConstantBuildHasher::new(5),
    );
    let u = lh.into_union(rh);
    assert_eq!(u.hasher().seed(), 1);
    assert_eq!(sorted_tags(u.iter()), vec![(1, "L1"), (2, "L2"), (3, "R3")]);

    // Empty-left with non-Default hasher still preserves left's hasher!
    let empty_left: FrozenHashSet<u64, UniqueHasher> =
        FrozenHashSet::from_iter_with_hasher(core::iter::empty(), UniqueHasher::new(777));
    let populated_right =
        FrozenHashSet::from_iter_with_hasher([10_u64, 20], ConstantBuildHasher::new(3));
    let sym = empty_left.into_symmetric_difference(populated_right);
    assert_eq!(sym.hasher().seed(), 777);
    assert_eq!(sorted_vec(sym.iter()), vec![10, 20]);

    // Empty-right intersection clears while preserving non-Default hasher
    let populated_left = FrozenHashSet::from_iter_with_hasher([10_u64, 20], UniqueHasher::new(888));
    let empty_right: FrozenHashSet<u64, ConstantBuildHasher> =
        FrozenHashSet::from_iter_with_hasher(core::iter::empty(), ConstantBuildHasher::new(3));
    let empty_i = populated_left.into_intersection(empty_right);
    assert_eq!(empty_i.hasher().seed(), 888);
    assert!(empty_i.is_empty());

    // Unwind safety under panicking Hash during consuming hash-set op
    let tracker = DropTracker::default();
    let probe = PanicProbe::default();
    let mut ul = MutableHashSet::with_hasher(DeterministicBuildHasher::new(5));
    let mut ur = MutableHashSet::with_hasher(DeterministicBuildHasher::new(6));
    for v in 0..6_u32 {
        ul.insert(probe.wrap(tracker.track(v)));
        ur.insert(probe.wrap(tracker.track(v + 3)));
    }
    let fl = ul.freeze();
    let fr = ur.freeze();
    probe.arm(Operation::Hash, 2);
    let caught = catch_unwind(AssertUnwindSafe(move || fl.into_union(fr)));
    probe.disarm_all();
    assert!(caught.is_err());
    tracker.assert_all_dropped(12);
}
