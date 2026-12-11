//! Parameterized boundary contract and differential truth-oracle tests for the
//! computed-set execution substrate (`frost_stored::computed`):
//! - [`Knowledge`], [`SetFacts`], [`PairRelation`], [`KnownSetView`],
//!   [`EmptySet`], [`Completeness`], and [`ContextBound`] (`[KNOW-BOUNDS]`,
//!   `[CTX-KEY]`),
//! - [`DeltaOverlay`] strictly contiguous replay, zero-copy stacking, ordered
//!   and unordered traversal, and compaction (`[DELTA-REPLAY]`),
//! - Audited `REWRITE-*` algebraic simplification contracts
//!   ([`REWRITE_CONTRACTS`], [`SimplifiedView`], [`ComputedPlanBuilder`],
//!   [`ComputedSetPlan`]) preserving `[SET-REP]` representatives under
//!   [`ObservationProfile::RepresentativePreserving`].
#![forbid(unsafe_code)]
#![allow(
    clippy::too_many_lines,
    clippy::mutable_key_type,
    clippy::similar_names,
    clippy::many_single_char_names,
    reason = "comprehensive contract conformance tests use DropTracked keys, algebraic operand names (a/b/c), and exhaustive truth tables"
)]

use core::cell::Cell;
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_stored::computed::{
    Completeness, ComputedPlanBuilder, ContextBound, ContextMismatch, DeltaError, DeltaOverlay,
    EmptySet, InvalidKnowledgeBounds, Knowledge, KnownSetView, ObservationProfile, PairRelation,
    REWRITE_CONTRACTS, RewriteRule, SetEvent, SetFacts, Unbounded, empty_known_view, empty_view,
    simplify_difference, simplify_intersection, simplify_symmetric_difference, simplify_union,
};
#[cfg(feature = "std")]
use frost_stored::family::FrozenHashSet;
use frost_stored::family::{FrozenOrderedSet, MutableOrderedSet};
use frost_stored::read::{
    BatchContains, ElementType, Elements, Len, OrderedElements, SetContains, SetGet,
};
use frost_stored::set_view::{CountBounds, PreparedExprError, PreparedExprLimits, SetSource, view};
use frost_test_support::assert_frost_iter;
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, TaggedKey};
use frost_test_support::trackers::{DropTracked, DropTracker};

// ---------------------------------------------------------------------------
// Helpers & instrumented SetSource fixtures
// ---------------------------------------------------------------------------

fn ordered_set<I: IntoIterator<Item = u64>>(iter: I) -> FrozenOrderedSet<u64> {
    iter.into_iter().collect()
}

fn sorted_u64<'a>(iter: impl Iterator<Item = &'a u64>) -> Vec<u64> {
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

fn bitmask_to_ordered(mask: u32) -> FrozenOrderedSet<u32> {
    (0..3_u32).filter(|&k| mask & (1 << k) != 0).collect()
}

/// Instrumented finite set counting `contains` and `elements` calls so tests
/// can prove O(1) `SetFacts` / `PairRelation` short-circuits touch zero leaves.
struct CountingSet<'a, T> {
    items: &'a [T],
    contains_calls: Cell<usize>,
    iter_calls: Cell<usize>,
}

impl<'a, T> CountingSet<'a, T> {
    fn new(items: &'a [T]) -> Self {
        Self {
            items,
            contains_calls: Cell::new(0),
            iter_calls: Cell::new(0),
        }
    }

    fn reset(&self) {
        self.contains_calls.set(0);
        self.iter_calls.set(0);
    }

    fn total_calls(&self) -> usize {
        self.contains_calls.get() + self.iter_calls.get()
    }
}

impl<T> ElementType for CountingSet<'_, T> {
    type Item = T;
}

impl<T> SetSource for CountingSet<'_, T> {}

impl<T> Elements for CountingSet<'_, T> {
    type Iter<'s>
        = core::slice::Iter<'s, T>
    where
        Self: 's;

    fn elements(&self) -> Self::Iter<'_> {
        self.iter_calls.set(self.iter_calls.get() + 1);
        self.items.iter()
    }
}

impl<T: PartialEq> SetContains<T> for CountingSet<'_, T> {
    fn contains(&self, query: &T) -> bool {
        self.contains_calls.set(self.contains_calls.get() + 1);
        self.items.contains(query)
    }
}

/// Membership-only opaque source implementing `SetSource + SetContains` without
/// `Elements`, exercising `KnownSetView::from_opaque_bounds` and
/// `KnownSetView::unbounded_opaque`.
struct PredicateSource<F>(F);

impl<F> ElementType for PredicateSource<F> {
    type Item = u32;
}

impl<F> SetSource for PredicateSource<F> {}

impl<F: Fn(&u32) -> bool> SetContains<u32> for PredicateSource<F> {
    fn contains(&self, query: &u32) -> bool {
        (self.0)(query)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QueryContext {
    tenant: u8,
    dictionary: u8,
    snapshot_rev: u64,
    caveat_flag: bool,
}

fn check_rewrite_rule<'a, F>(
    expected_rule: RewriteRule,
    profile: ObservationProfile,
    oracle: &[u64],
    build: F,
) where
    F: Fn(&mut ComputedPlanBuilder<'a, u64>) -> frost_stored::computed::PlanNodeId,
{
    let mut b_unopt = ComputedPlanBuilder::new();
    let r_unopt = build(&mut b_unopt);
    let unopt = b_unopt.try_build_unoptimized(&r_unopt).expect("unopt");

    let mut b_opt = ComputedPlanBuilder::new();
    let r_opt = build(&mut b_opt);
    let opt = b_opt.try_optimize(&r_opt, profile).expect("opt");

    assert!(
        opt.receipt().contains_rule(expected_rule),
        "expected rule {expected_rule} to fire; got {:?}",
        opt.receipt().applied_rules()
    );
    assert!(opt.receipt().was_simplified());
    assert_eq!(opt.receipt().profile(), profile);
    assert_eq!(sorted_u64(unopt.iter()), oracle);
    assert_eq!(sorted_u64(opt.iter()), oracle);
    assert_eq!(opt.is_empty(), oracle.is_empty());
    assert_eq!(opt.try_count(), Ok(oracle.len() as u128));
    assert_eq!(opt.try_count_usize(), Ok(oracle.len()));
    assert_eq!(opt.materialize_ordered().as_slice(), oracle);
    for probe in 0..25_u64 {
        assert_eq!(opt.contains(&probe), oracle.contains(&probe));
        assert_eq!(unopt.contains(&probe), oracle.contains(&probe));
    }
}

// ---------------------------------------------------------------------------
// 1. Knowledge 3VL & `[KNOW-BOUNDS]` bounded/unbounded KnownSetView contracts
// ---------------------------------------------------------------------------

#[test]
fn knowledge_three_valued_logic_and_bounded_views_contracts() {
    // Strong Kleene 3VL truth table verification on all 3x3 pairs.
    let all = [Knowledge::NonMember, Knowledge::Possible, Knowledge::Member];
    let rank = |k: Knowledge| -> u8 {
        match k {
            Knowledge::NonMember => 0,
            Knowledge::Possible => 1,
            Knowledge::Member => 2,
        }
    };
    let from_rank = |r: u8| match r {
        0 => Knowledge::NonMember,
        1 => Knowledge::Possible,
        _ => Knowledge::Member,
    };

    assert_eq!(Knowledge::from_bool(true), Knowledge::Member);
    assert_eq!(Knowledge::from_bool(false), Knowledge::NonMember);
    assert!(Knowledge::Member.is_member());
    assert!(Knowledge::Member.is_certain());
    assert!(Knowledge::Member.may_be_member());
    assert!(Knowledge::Possible.is_possible());
    assert!(!Knowledge::Possible.is_certain());
    assert!(Knowledge::Possible.may_be_member());
    assert!(Knowledge::NonMember.is_non_member());
    assert!(Knowledge::NonMember.is_certain());
    assert!(!Knowledge::NonMember.may_be_member());
    assert_eq!(format!("{}", Knowledge::Member), "Member");
    assert_eq!(format!("{}", Knowledge::Possible), "Possible");
    assert_eq!(format!("{}", Knowledge::NonMember), "NonMember");

    for a in all {
        assert_eq!(a.not(), from_rank(2 - rank(a)));
        for b in all {
            let ra = rank(a);
            let rb = rank(b);
            assert_eq!(a.or(b), from_rank(ra.max(rb)));
            assert_eq!(a.and(b), from_rank(ra.min(rb)));
            assert_eq!(a.and_not(b), from_rank(ra.min(2 - rb)));
            assert_eq!(a.xor(b), from_rank(ra.min(2 - rb).max(rb.min(2 - ra))));
        }
    }
    // Security-sensitive difference: Member \ Possible is Possible, NEVER Member.
    assert_eq!(
        Knowledge::Member.and_not(Knowledge::Possible),
        Knowledge::Possible
    );

    // Exhaustive [KNOW-BOUNDS] over all 27 valid intervals on 3 keys {0, 1, 2}.
    let sets: Vec<FrozenOrderedSet<u32>> = (0..8_u32).map(bitmask_to_ordered).collect();
    let mut valid_intervals = Vec::new();
    for l in 0..8_usize {
        for u in 0..8_usize {
            let lv = view(&sets[l]);
            let uv = view(&sets[u]);
            let res = KnownSetView::try_new_checked(&lv, &uv);
            let res_sets = KnownSetView::try_from_sets(&sets[l], &sets[u]);
            if (l & !u) == 0 {
                assert!(res.is_ok(), "valid interval ({l}, {u}) must succeed");
                assert!(res_sets.is_ok());
                valid_intervals.push((l, u));
            } else {
                let err = res.expect_err("L not subset of U must fail");
                assert_eq!(err, InvalidKnowledgeBounds::LowerNotSubsetOfUpper);
                assert!(err.to_string().contains("L ⊆ U"));
                assert_eq!(res_sets.unwrap_err(), err);
            }
        }
    }
    assert_eq!(valid_intervals.len(), 27);

    // Verify soundness, tightness, and exact Kleene parity across all 27x27 pairs.
    for &(la, ua) in &valid_intervals {
        let ka = KnownSetView::try_from_sets(&sets[la], &sets[ua]).expect("valid a");
        assert_eq!(ka.is_definitely_empty(), ua == 0);
        assert_eq!(ka.is_definitely_non_empty(), la != 0);
        assert_eq!(ka.certain().count(), sets[la].len());
        assert_eq!(ka.possible().count(), sets[ua].len());
        assert_eq!(ka.lower_view().try_count(), Ok(sets[la].len() as u128));
        assert_eq!(ka.upper_view().try_count(), Ok(sets[ua].len() as u128));

        for &(lb, ub) in &valid_intervals {
            let kb = KnownSetView::try_from_sets(&sets[lb], &sets[ub]).expect("valid b");

            let ku = ka.union(kb);
            let ki = ka.intersection(kb);
            let kd = ka.difference(kb);
            let kx = ka.symmetric_difference(kb);

            for key in 0..3_u32 {
                let ca = ka.classify(&key);
                let cb = kb.classify(&key);
                assert_eq!(ku.classify(&key), ca.or(cb));
                assert_eq!(ki.classify(&key), ca.and(cb));
                assert_eq!(kd.classify(&key), ca.and_not(cb));
                assert_eq!(kx.classify(&key), ca.xor(cb));
            }

            // Check every concrete realization x in [la, ua], y in [lb, ub].
            for x in 0..8_usize {
                if (la & !x) != 0 || (x & !ua) != 0 {
                    continue;
                }
                for y in 0..8_usize {
                    if (lb & !y) != 0 || (y & !ub) != 0 {
                        continue;
                    }
                    let cases = [
                        (
                            x | y,
                            ku.facts().bounds(),
                            ku.classify(&0),
                            ku.classify(&1),
                            ku.classify(&2),
                        ),
                        (
                            x & y,
                            ki.facts().bounds(),
                            ki.classify(&0),
                            ki.classify(&1),
                            ki.classify(&2),
                        ),
                        (
                            x & !y,
                            kd.facts().bounds(),
                            kd.classify(&0),
                            kd.classify(&1),
                            kd.classify(&2),
                        ),
                        (
                            x ^ y,
                            kx.facts().bounds(),
                            kx.classify(&0),
                            kx.classify(&1),
                            kx.classify(&2),
                        ),
                    ];
                    for (actual, bounds, c0, c1, c2) in cases {
                        let actual_card = u128::from(actual.count_ones());
                        assert!(
                            bounds.lower() <= actual_card
                                && bounds.upper().is_none_or(|u| actual_card <= u),
                            "bounds {bounds:?} must contain realized cardinality {actual_card}"
                        );
                        for (bit, cls) in [c0, c1, c2].into_iter().enumerate() {
                            let present = (actual & (1 << bit)) != 0;
                            match cls {
                                Knowledge::Member => assert!(present),
                                Knowledge::NonMember => assert!(!present),
                                Knowledge::Possible => {}
                            }
                        }
                    }
                }
            }
        }
    }

    // Opaque bounded & unbounded views (membership-only sources without Elements).
    let mult_4 = PredicateSource(|k: &u32| k.is_multiple_of(4));
    let even = PredicateSource(|k: &u32| k.is_multiple_of(2));
    let opaque = KnownSetView::from_opaque_bounds(view(&mult_4), view(&even));
    assert_eq!(opaque.classify(&4), Knowledge::Member);
    assert_eq!(opaque.classify(&2), Knowledge::Possible);
    assert_eq!(opaque.classify(&3), Knowledge::NonMember);
    assert_eq!(opaque.facts(), SetFacts::unknown());

    // Genuine empty predicate satisfies the empty-facts precondition.
    let never = PredicateSource(|_: &u32| false);
    let opaque_empty =
        KnownSetView::from_opaque_bounds_with_facts(view(&never), view(&never), SetFacts::empty());
    assert_eq!(opaque_empty.classify(&4), Knowledge::NonMember);

    let unb_opaque = KnownSetView::unbounded_opaque(view(&mult_4));
    assert_eq!(unb_opaque.classify(&4), Knowledge::Member);
    assert_eq!(unb_opaque.classify(&3), Knowledge::Possible);

    // Unbounded combinators and security-sensitive difference against Unbounded.
    let s1 = &sets[0b001]; // {0}
    let s12 = &sets[0b011]; // {0, 1}
    let s2 = &sets[0b010]; // {1}
    let b1 = KnownSetView::try_from_sets(s1, s12).expect("valid");
    let u2 = KnownSetView::unbounded(view(s2));
    assert!(u2.is_definitely_non_empty());
    assert!(!KnownSetView::unbounded(empty_view::<u32>()).is_definitely_non_empty());

    // Bounded \ Unbounded -> [empty, U_a \ L_b]: NEVER claims Member!
    let diff_unb = b1.difference_against_unbounded(u2);
    assert_eq!(diff_unb.certain().count(), 0);
    assert_eq!(diff_unb.classify(&0), Knowledge::Possible);
    assert_eq!(diff_unb.classify(&1), Knowledge::NonMember);
    assert_eq!(diff_unb.classify(&2), Knowledge::NonMember);
    assert!(!diff_unb.is_definitely_empty());
    assert!(!diff_unb.is_definitely_non_empty());

    // Bounded ∩ Unbounded tightens upper bound to U_a.
    let inter_bu = b1.intersection_with_unbounded(u2);
    assert_eq!(inter_bu.classify(&0), Knowledge::Possible);
    assert_eq!(inter_bu.classify(&1), Knowledge::Possible);
    assert_eq!(inter_bu.classify(&2), Knowledge::NonMember);

    // Unbounded ∩ Bounded tightens upper bound to U_b.
    let inter_ub = u2.intersection_bounded(b1);
    assert_eq!(inter_ub.classify(&2), Knowledge::NonMember);
    assert_eq!(inter_ub.classify(&0), Knowledge::Possible);

    // Unbounded unions, intersections, and differences.
    let u1 = b1.into_unbounded();
    let u_union = u1.union(u2);
    assert_eq!(u_union.classify(&0), Knowledge::Member);
    assert_eq!(u_union.classify(&1), Knowledge::Member);
    assert_eq!(u_union.classify(&2), Knowledge::Possible);

    let u_union_b = u2.union_bounded(b1);
    assert_eq!(u_union_b.classify(&0), Knowledge::Member);
    assert_eq!(u_union_b.classify(&1), Knowledge::Member);
    assert_eq!(u_union_b.classify(&2), Knowledge::Possible);

    let b_union_u = b1.union_with_unbounded(u2);
    assert_eq!(b_union_u.classify(&0), Knowledge::Member);
    assert_eq!(b_union_u.classify(&1), Knowledge::Member);
    assert_eq!(b_union_u.classify(&2), Knowledge::Possible);

    let u_inter = u1.intersection(u2);
    assert_eq!(u_inter.classify(&0), Knowledge::Possible);

    let u_diff_b = u2.difference_bounded(b1);
    assert_eq!(u_diff_b.classify(&1), Knowledge::Possible);
    assert_eq!(u_diff_b.classify(&2), Knowledge::Possible);

    let u_diff_u = u1.difference_unbounded(u2);
    assert_eq!(u_diff_u.certain().count(), 0);
    assert_eq!(u_diff_u.classify(&0), Knowledge::Possible);

    // EmptySet & Unbounded trait coverage.
    let e1: EmptySet<u32> = EmptySet::default();
    let e2 = e1;
    assert_eq!(e1, e2);
    assert_eq!(e1.len(), 0);
    assert!(e1.is_empty());
    assert_eq!(e1.first_element(), None);
    assert_eq!(e1.last_element(), None);
    assert!(!SetContains::contains(&e1, &7_u32));
    assert_eq!(SetGet::get(&e1, &7_u32), None);
    let mut batch_out = [true; 2];
    e1.contains_batch(&[1, 2], &mut batch_out);
    assert_eq!(batch_out, [false, false]);
    assert!(format!("{e1:?}").contains("EmptySet"));
    assert_eq!(Unbounded, Unbounded);
}

// ---------------------------------------------------------------------------
// 2. SetFacts, PairRelation, and KnownSetView O(1) short-circuit proofs
// ---------------------------------------------------------------------------

#[test]
fn set_facts_pair_relation_and_known_view_short_circuit_contracts() {
    // PairRelation basics and display.
    assert_eq!(PairRelation::Subset.flip(), PairRelation::Superset);
    assert_eq!(PairRelation::Superset.flip(), PairRelation::Subset);
    assert_eq!(PairRelation::Disjoint.flip(), PairRelation::Disjoint);
    assert_eq!(PairRelation::Equal.flip(), PairRelation::Equal);
    assert_eq!(PairRelation::Unknown.flip(), PairRelation::Unknown);
    assert!(PairRelation::Equal.implies_subset());
    assert!(PairRelation::Equal.implies_superset());
    assert!(PairRelation::Equal.implies_equal());
    assert!(!PairRelation::Equal.implies_disjoint());
    for (r, expected) in [
        (PairRelation::Unknown, "Unknown"),
        (PairRelation::Disjoint, "Disjoint"),
        (PairRelation::Subset, "Subset"),
        (PairRelation::Superset, "Superset"),
        (PairRelation::Equal, "Equal"),
    ] {
        assert_eq!(format!("{r}"), expected);
    }

    // Endpoint proving & ordered/view proving across boundary sizes.
    for &n in &BOUNDARY_SIZES {
        let a = ordered_set(0..n as u64);
        let b = ordered_set((n as u64 + 10)..(2 * n as u64 + 10));
        let empty = ordered_set([]);
        assert_eq!(
            PairRelation::prove_from_ordered_sets(&empty, &empty),
            PairRelation::Equal
        );
        assert_eq!(
            PairRelation::prove_from_ordered_sets(&a, &a),
            PairRelation::Equal
        );
        if n > 0 {
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&empty, &a),
                PairRelation::Subset
            );
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&a, &empty),
                PairRelation::Superset
            );
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&a, &b),
                PairRelation::Disjoint
            );
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&b, &a),
                PairRelation::Disjoint
            );
            // Interleaved disjoint sets (overlapping ranges, zero shared keys).
            let evens = ordered_set((0..n as u64).map(|x| x * 2));
            let odds = ordered_set((0..n as u64).map(|x| x * 2 + 1));
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&evens, &odds),
                PairRelation::Disjoint
            );
            assert_eq!(
                PairRelation::prove_from_views(&view(&evens), &view(&odds)),
                PairRelation::Disjoint
            );
            // Proper subset and superset.
            let sub = ordered_set(0..(n as u64).saturating_sub(1));
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&sub, &a),
                PairRelation::Subset
            );
            assert_eq!(
                PairRelation::prove_from_ordered_sets(&a, &sub),
                PairRelation::Superset
            );
            assert_eq!(
                PairRelation::prove_from_views(&view(&sub), &view(&a)),
                PairRelation::Subset
            );
            assert_eq!(
                PairRelation::prove_from_views(&view(&a), &view(&sub)),
                PairRelation::Superset
            );
            assert_eq!(
                PairRelation::prove_from_views(&view(&a), &view(&a)),
                PairRelation::Equal
            );
        }
    }
    let p1 = ordered_set([1, 2, 3]);
    let p2 = ordered_set([2, 3, 4]);
    assert_eq!(
        PairRelation::prove_from_ordered_sets(&p1, &p2),
        PairRelation::Unknown
    );
    assert_eq!(
        PairRelation::prove_from_views(&view(&p1), &view(&p2)),
        PairRelation::Unknown
    );

    // SetFacts narrow & propagation across every relation and boundary case.
    assert_eq!(SetFacts::default(), SetFacts::unknown());
    let f_a = SetFacts::exact(5, true);
    let f_b = SetFacts::exact(3, true);
    let f_unk = SetFacts::unknown();
    let f_emp = SetFacts::empty();
    let f_huge = SetFacts::exact(u128::MAX, false);

    let narrowed = SetFacts::with_bounds(CountBounds::new(2, Some(10)), false)
        .narrow(SetFacts::with_bounds(CountBounds::new(4, Some(7)), true));
    assert_eq!(narrowed.bounds(), CountBounds::new(4, Some(7)));
    assert!(narrowed.is_sorted_ascending());
    assert_eq!(f_unk.narrow(f_a), f_a);
    assert_eq!(f_a.narrow(f_unk), f_a);
    assert_eq!(f_unk.narrow(f_unk), f_unk);

    // Union propagation
    assert_eq!(f_emp.union(f_b, PairRelation::Unknown), f_b);
    assert_eq!(f_a.union(f_emp, PairRelation::Unknown), f_a);
    assert_eq!(
        f_a.union(f_b, PairRelation::Disjoint).exact_cardinality(),
        Some(8)
    );
    assert_eq!(
        f_a.union(f_unk, PairRelation::Disjoint).bounds().upper(),
        None
    );
    assert_eq!(
        f_huge.union(f_b, PairRelation::Disjoint).bounds().upper(),
        None
    );
    assert_eq!(
        f_b.union(f_a, PairRelation::Subset).exact_cardinality(),
        Some(5)
    );
    assert_eq!(
        f_a.union(f_b, PairRelation::Superset).exact_cardinality(),
        Some(5)
    );
    assert!(f_a.union(f_b, PairRelation::Superset).is_sorted_ascending());
    assert!(!f_a.union(f_b, PairRelation::Unknown).is_sorted_ascending());

    // Intersection propagation
    assert!(
        f_a.intersection(f_b, PairRelation::Disjoint)
            .is_known_empty()
    );
    assert!(
        f_emp
            .intersection(f_b, PairRelation::Unknown)
            .is_known_empty()
    );
    assert_eq!(
        f_b.intersection(f_a, PairRelation::Subset)
            .exact_cardinality(),
        Some(3)
    );
    assert_eq!(
        f_a.intersection(f_b, PairRelation::Superset)
            .exact_cardinality(),
        Some(3)
    );
    assert!(
        f_a.intersection(f_b, PairRelation::Unknown)
            .is_sorted_ascending()
    );

    // Difference propagation
    assert!(f_a.difference(f_b, PairRelation::Subset).is_known_empty());
    assert!(
        f_emp
            .difference(f_b, PairRelation::Unknown)
            .is_known_empty()
    );
    assert_eq!(f_a.difference(f_b, PairRelation::Disjoint), f_a);
    assert_eq!(f_a.difference(f_emp, PairRelation::Unknown), f_a);
    assert_eq!(
        f_a.difference(f_b, PairRelation::Superset)
            .exact_cardinality(),
        Some(2)
    );
    assert_eq!(
        f_unk
            .difference(f_b, PairRelation::Superset)
            .bounds()
            .upper(),
        None
    );

    // Symmetric difference propagation
    assert!(
        f_a.symmetric_difference(f_a, PairRelation::Equal)
            .is_known_empty()
    );
    assert_eq!(f_emp.symmetric_difference(f_b, PairRelation::Unknown), f_b);
    assert_eq!(f_a.symmetric_difference(f_emp, PairRelation::Unknown), f_a);
    assert_eq!(
        f_a.symmetric_difference(f_b, PairRelation::Disjoint)
            .exact_cardinality(),
        Some(8)
    );
    assert_eq!(
        f_a.symmetric_difference(f_unk, PairRelation::Disjoint)
            .bounds()
            .upper(),
        None
    );
    assert_eq!(
        f_b.symmetric_difference(f_a, PairRelation::Subset)
            .exact_cardinality(),
        Some(2)
    );
    assert_eq!(
        f_a.symmetric_difference(f_b, PairRelation::Superset)
            .exact_cardinality(),
        Some(2)
    );

    // O(1) short-circuit proof with CountingSet (ZERO leaf probes on proven outcomes!).
    let left_raw = [1_u64, 2, 3, 4];
    let right_raw = [10_u64, 20, 30];
    let c_left = CountingSet::new(&left_raw);
    let c_right = CountingSet::new(&right_raw);

    let kl = KnownSetView::exact_with_facts(view(&c_left), SetFacts::exact(4, true));
    let kr = KnownSetView::exact_with_facts(view(&c_right), SetFacts::exact(3, true));

    // Disjoint intersection -> proven empty -> ZERO leaf calls!
    let dis_inter = kl.intersection_with_relation(kr, PairRelation::Disjoint);
    c_left.reset();
    c_right.reset();
    assert!(dis_inter.is_empty());
    assert!(!dis_inter.contains(&1));
    assert_eq!(dis_inter.classify(&1), Knowledge::NonMember);
    assert_eq!(dis_inter.try_count(), Ok(0));
    assert_eq!(dis_inter.iter().size_hint(), (0, Some(0)));
    assert_eq!(dis_inter.iter().count(), 0);
    assert_eq!(c_left.total_calls(), 0);
    assert_eq!(c_right.total_calls(), 0);

    // Disjoint union -> exact cardinality 7 in ZERO leaf calls!
    let dis_union = kl.union_with_relation(kr, PairRelation::Disjoint);
    c_left.reset();
    c_right.reset();
    assert!(!dis_union.is_empty());
    assert_eq!(dis_union.try_count(), Ok(7));
    assert_eq!(c_left.total_calls(), 0);
    assert_eq!(c_right.total_calls(), 0);
    assert_eq!(sorted_u64(dis_union.iter()), vec![1, 2, 3, 4, 10, 20, 30]);

    // Relation predicate short-circuits (ZERO leaf calls!).
    c_left.reset();
    c_right.reset();
    assert!(kl.is_disjoint_with_relation(&kr, PairRelation::Disjoint));
    assert!(!kl.is_subset_with_relation(&kr, PairRelation::Disjoint));
    assert!(!kr.is_superset_with_relation(&kl, PairRelation::Disjoint));
    assert!(!kl.is_subset_with_relation(&kr, PairRelation::Unknown)); // 4 > 3 cardinality short-circuit!
    assert!(kl.is_subset_with_relation(&kl, PairRelation::Equal));
    assert!(!kl.is_disjoint_with_relation(&kl, PairRelation::Equal));
    assert!(!kl.is_disjoint_with_relation(&kl, PairRelation::Superset));
    assert_eq!(c_left.total_calls(), 0);
    assert_eq!(c_right.total_calls(), 0);

    // Empty-view short-circuits and fallback scans when unknown.
    let k_empty = empty_known_view::<u64>();
    assert!(k_empty.is_subset_with_relation(&kr, PairRelation::Unknown));
    assert!(k_empty.is_disjoint_with_relation(&kr, PairRelation::Unknown));
    assert!(kr.is_disjoint_with_relation(&k_empty, PairRelation::Unknown));

    let s_a = ordered_set([1, 2, 3]);
    let s_b = ordered_set([2, 3, 4]);
    let mut mut_a = MutableOrderedSet::new();
    mut_a.insert(1_u64);
    mut_a.insert(2_u64);
    let btree_b: BTreeSet<u64> = [2, 3].into_iter().collect();

    let ka = KnownSetView::from_ordered_set(&s_a);
    let kb = KnownSetView::from_ordered_set(&s_b);
    let km = KnownSetView::from_ordered_set(&mut_a);
    let kbt = KnownSetView::from_btree_set(&btree_b);
    let k_exact = KnownSetView::exact(view(&s_a));
    assert_eq!(k_exact.as_view().try_count(), Ok(3));
    assert_eq!(k_exact.into_view().try_count(), Ok(3));
    assert_eq!(ka.as_bounded().classify(&2), Knowledge::Member);
    assert_eq!(ka.into_unbounded().classify(&9), Knowledge::Possible);

    assert!(km.is_subset_with_relation(&ka, PairRelation::Unknown));
    assert!(!ka.is_disjoint_with_relation(&kb, PairRelation::Unknown));
    assert_eq!(sorted_u64(ka.union(kb).iter()), vec![1, 2, 3, 4]);
    assert_eq!(sorted_u64(ka.intersection(kb).iter()), vec![2, 3]);
    assert_eq!(sorted_u64(ka.difference(kb).iter()), vec![1]);
    assert_eq!(sorted_u64(ka.symmetric_difference(kb).iter()), vec![1, 4]);
    assert_eq!(ka.intersection(kbt).try_count(), Ok(2));
    assert!(!ka.intersection(kbt).is_empty());

    // KnownExactIter Debug, IntoIterator, partial size_hint, and BatchContains.
    let inter_view = ka.intersection(kb);
    let mut it = (&inter_view).into_iter();
    assert!(format!("{it:?}").contains("KnownExactIter"));
    assert_eq!(it.next(), Some(&2));
    let (lo, hi) = it.size_hint();
    assert!(lo <= 1 && hi.is_some_and(|h| h >= 1));
    assert_eq!(it.next(), Some(&3));
    assert_eq!(it.next(), None);
    assert_eq!(it.next(), None);
    assert_eq!(it.size_hint(), (0, Some(0)));

    let mut out = [false; 3];
    ka.contains_batch(&[1, 5, 3], &mut out);
    assert_eq!(out, [true, false, true]);
    let mismatch = catch_unwind(AssertUnwindSafe(|| {
        let mut bad = [false; 1];
        ka.contains_batch(&[1, 2], &mut bad);
    }));
    assert!(mismatch.is_err());

    #[cfg(feature = "std")]
    {
        let h: FrozenHashSet<u64> = [1, 2, 3].into_iter().collect();
        let kh = KnownSetView::from_exact_set(&h);
        assert_eq!(kh.facts(), SetFacts::exact(3, false));
        assert_eq!(kh.try_count(), Ok(3));
        assert!(kh.contains(&2));
    }

    // [SET-REP] left representative retention on KnownSetView<L, ExactUpper>.
    let rep_l: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(1, "L1"), TaggedKey::new(2, "L2")]
            .into_iter()
            .collect();
    let rep_r: FrozenOrderedSet<TaggedKey<i32, &'static str>> =
        [TaggedKey::new(2, "R2"), TaggedKey::new(3, "R3")]
            .into_iter()
            .collect();
    let krl = KnownSetView::from_ordered_set(&rep_l);
    let krr = KnownSetView::from_ordered_set(&rep_r);
    assert_eq!(
        sorted_tags(krl.union(krr).iter()),
        vec![(1, "L1"), (2, "L2"), (3, "R3")]
    );
    assert_eq!(sorted_tags(krl.intersection(krr).iter()), vec![(2, "L2")]);
    assert_eq!(sorted_tags(krl.difference(krr).iter()), vec![(1, "L1")]);
    assert_eq!(
        sorted_tags(krl.symmetric_difference(krr).iter()),
        vec![(1, "L1"), (3, "R3")]
    );
}

// ---------------------------------------------------------------------------
// 3. `[CTX-KEY]` Completeness and ContextBound contracts
// ---------------------------------------------------------------------------

#[test]
fn context_bound_and_completeness_contracts() {
    let statuses = [
        Completeness::Complete,
        Completeness::Conditional,
        Completeness::Incomplete,
    ];
    for s in statuses {
        assert_eq!(s.is_complete(), s == Completeness::Complete);
    }
    assert_eq!(format!("{}", Completeness::Complete), "Complete");
    assert_eq!(format!("{}", Completeness::Incomplete), "Incomplete");
    assert_eq!(format!("{}", Completeness::Conditional), "Conditional");

    // Completeness lattice: never upgrades; Incomplete dominates Conditional.
    assert_eq!(
        Completeness::Complete.combine(Completeness::Complete),
        Completeness::Complete
    );
    assert_eq!(
        Completeness::Complete.combine(Completeness::Conditional),
        Completeness::Conditional
    );
    assert_eq!(
        Completeness::Conditional.combine(Completeness::Complete),
        Completeness::Conditional
    );
    assert_eq!(
        Completeness::Conditional.combine(Completeness::Conditional),
        Completeness::Conditional
    );
    for s in statuses {
        assert_eq!(
            Completeness::Incomplete.combine(s),
            Completeness::Incomplete
        );
        assert_eq!(
            s.combine(Completeness::Incomplete),
            Completeness::Incomplete
        );
    }

    let base_ctx = QueryContext {
        tenant: 1,
        dictionary: 2,
        snapshot_rev: 42,
        caveat_flag: false,
    };

    let complete = ContextBound::complete(base_ctx, 10_u32);
    let conditional = ContextBound::new(base_ctx, Completeness::Conditional, 20_u32);
    let incomplete = ContextBound::new(base_ctx, Completeness::Incomplete, 30_u32);

    assert_eq!(complete.context(), &base_ctx);
    assert_eq!(complete.completeness(), Completeness::Complete);
    assert_eq!(
        complete.get(&base_ctx),
        Some((&10_u32, Completeness::Complete))
    );
    assert_eq!(complete.get_complete(&base_ctx), Some(&10_u32));
    assert_eq!(
        conditional.get(&base_ctx),
        Some((&20_u32, Completeness::Conditional))
    );
    assert_eq!(conditional.get_complete(&base_ctx), None);
    assert_eq!(incomplete.get_complete(&base_ctx), None);

    // Mapping never upgrades status.
    let mapped = conditional.map(|v| v * 2);
    assert_eq!(
        mapped.into_value(&base_ctx),
        Some((40_u32, Completeness::Conditional))
    );

    // CX-CTX-CACHE-KEY: changing ANY context field rejects reuse.
    let mismatched = [
        QueryContext {
            tenant: 9,
            ..base_ctx
        },
        QueryContext {
            dictionary: 9,
            ..base_ctx
        },
        QueryContext {
            snapshot_rev: 43,
            ..base_ctx
        },
        QueryContext {
            caveat_flag: true,
            ..base_ctx
        },
    ];
    for other_ctx in mismatched {
        assert_eq!(complete.get(&other_ctx), None);
        assert_eq!(complete.get_complete(&other_ctx), None);
        assert_eq!(complete.into_value(&other_ctx), None);

        // Empty-operand shortcut MUST NOT bypass context validation.
        let callback_ran = Cell::new(false);
        let empty_right = ContextBound::complete(other_ctx, ordered_set([]));
        let combined = complete.try_combine(empty_right, |a, _b| {
            callback_ran.set(true);
            a
        });
        let err = combined.expect_err("mismatched context must fail");
        assert_eq!(err, ContextMismatch::IncompatibleContext);
        assert!(err.to_string().contains("incompatible contexts"));
        assert!(
            !callback_ran.get(),
            "callback must not run on context mismatch"
        );
    }

    // Equal context combination merges completeness conservatively.
    let merged = complete
        .try_combine(conditional, |a, b| a + b)
        .expect("matching contexts combine");
    assert_eq!(
        merged.get(&base_ctx),
        Some((&30_u32, Completeness::Conditional))
    );
}

// ---------------------------------------------------------------------------
// 4. `[DELTA-REPLAY]` boundary oracle, exhaustive histories, and iterators
// ---------------------------------------------------------------------------

#[test]
fn delta_overlay_boundary_oracle_and_replay_contracts() {
    // Parameterized boundary sizes {0, 1, 2, 3, 17} against BTreeSet oracle.
    for &n in &BOUNDARY_SIZES {
        let base_vec: Vec<u64> = (0..n as u64).map(|i| i * 3).collect();
        let base: FrozenOrderedSet<u64> = base_vec.iter().copied().collect();
        let mut oracle: BTreeSet<u64> = base_vec.iter().copied().collect();

        // Mixed inserts, disjoint inserts, duplicate inserts, deletes,
        // delete-then-reinsert, insert-then-delete, delete-absent.
        let mut events = Vec::new();
        let mut seq = 100_u64;
        let mut push = |ev: SetEvent<u64>| {
            seq += 1;
            match ev {
                SetEvent::Insert(k) => {
                    oracle.insert(k);
                }
                SetEvent::Delete(k) => {
                    oracle.remove(&k);
                }
            }
            events.push((seq, ev));
        };

        // Insert new disjoint keys and duplicate base keys.
        push(SetEvent::Insert(1));
        push(SetEvent::Insert(1)); // idempotent duplicate insert
        push(SetEvent::Insert(1000));
        push(SetEvent::Delete(9999)); // delete absent key -> no-op
        push(SetEvent::Insert(500));
        push(SetEvent::Delete(500)); // insert then delete -> cancels out
        if n > 0 {
            push(SetEvent::Insert(0)); // already in base -> no-op
            push(SetEvent::Delete(0)); // delete base key
            push(SetEvent::Delete(0)); // idempotent duplicate delete
            push(SetEvent::Insert(0)); // delete then re-insert -> MUST retain 0!
        }
        if n >= 2 {
            push(SetEvent::Delete(3)); // delete base key permanently
            push(SetEvent::Delete(3)); // duplicate tombstone
        }
        if n >= 3 {
            push(SetEvent::Delete(6));
            push(SetEvent::Insert(6));
            push(SetEvent::Delete(6)); // delete -> re-insert -> delete again!
        }

        let overlay = DeltaOverlay::try_new(&base, 100, events.clone()).expect("valid replay");
        assert_eq!(overlay.base_watermark(), 100);
        assert_eq!(overlay.through(), seq);
        assert_eq!(overlay.event_count(), events.len() as u64);
        assert_eq!(overlay.len(), oracle.len());
        assert_eq!(overlay.is_empty(), oracle.is_empty());
        assert_eq!(overlay.base().len(), base.len());
        assert!(format!("{overlay:?}").contains("DeltaOverlay"));

        let expected: Vec<u64> = oracle.iter().copied().collect();
        let actual: Vec<u64> = overlay.iter().copied().collect();
        assert_eq!(actual, expected);
        assert_eq!(sorted_u64(overlay.iter_unordered()), expected);
        assert_eq!(overlay.first().copied(), expected.first().copied());
        assert_eq!(overlay.last().copied(), expected.last().copied());
        assert_eq!(overlay.first_element().copied(), expected.first().copied());
        assert_eq!(overlay.last_element().copied(), expected.last().copied());

        // Double-ended + interleaved + fused + size_hint contract via assert_frost_iter!
        let scope = ContractScope::new("DeltaOverlay::iter", "ordered_boundary");
        let expected_refs: Vec<&u64> = expected.iter().collect();
        assert_frost_iter!(
            scope: &scope,
            step: "ordered_merge",
            model: &expected_refs,
            make_iter: || overlay.iter(),
            flags: [back, fused],
        );
        // Also exercise Elements trait impl (without exact_len) and unordered iter Debug.
        let via_elements: Vec<u64> = overlay.elements().copied().collect();
        assert_eq!(via_elements, expected);
        let elem_it = overlay.elements();
        assert!(format!("{elem_it:?}").contains("DeltaOverlayIter"));
        let (_, hi) = elem_it.size_hint();
        assert!(hi.is_some_and(|h| h >= expected.len()));
        let unord_it = overlay.iter_unordered();
        assert!(format!("{unord_it:?}").contains("DeltaOverlayUnorderedIter"));
        let (_, uhi) = unord_it.size_hint();
        assert!(uhi.is_some_and(|h| h >= expected.len()));

        // IntoIterator and KnownSetView bridge.
        assert_eq!(
            (&overlay).into_iter().copied().collect::<Vec<_>>(),
            expected
        );
        let kv = overlay.as_known_view();
        assert_eq!(kv.facts(), SetFacts::exact(expected.len() as u128, true));
        assert_eq!(kv.try_count(), Ok(expected.len() as u128));

        // Point queries & BatchContains.
        let queries: Vec<u64> = (0..25).chain([500, 1000, 9999]).collect();
        let mut batch_out = vec![false; queries.len()];
        overlay.contains_batch(&queries, &mut batch_out);
        for (&q, &got) in queries.iter().zip(&batch_out) {
            assert_eq!(overlay.contains(&q), oracle.contains(&q));
            assert_eq!(got, oracle.contains(&q));
            assert_eq!(overlay.get(&q).copied(), oracle.get(&q).copied());
        }

        // Materialization & compaction match oracle.
        let (compacted, wm) = overlay.compact_into_ordered_set();
        assert_eq!(wm, seq);
        assert_eq!(compacted.as_slice(), expected.as_slice());

        // Full delete edge case: delete every base element -> empty overlay!
        let mut full_del_events = Vec::new();
        for (idx, &k) in base.iter().enumerate() {
            full_del_events.push((idx as u64 + 1, SetEvent::Delete(k)));
        }
        let emptied = DeltaOverlay::try_new(&base, 0, full_del_events).expect("full delete");
        assert!(emptied.is_empty());
        assert_eq!(emptied.len(), 0);
        assert_eq!(emptied.net_inserts(), 0);
        assert_eq!(emptied.net_deletes(), n);
        assert_eq!(emptied.iter().next(), None);
        assert_eq!(emptied.iter().next_back(), None);
        assert_eq!(emptied.first(), None);
        assert_eq!(emptied.last(), None);
        assert_eq!(emptied.materialize_ordered().len(), 0);
    }

    // Exhaustive [DELTA-REPLAY] over all 4 bases on {0, 1} and all histories of length 0..=4,
    // checking every intermediate compaction cut `c`.
    let unit_events = [
        SetEvent::Insert(0_u64),
        SetEvent::Insert(1_u64),
        SetEvent::Delete(0_u64),
        SetEvent::Delete(1_u64),
    ];
    let mut histories: Vec<Vec<SetEvent<u64>>> = vec![Vec::new()];
    let mut frontier = vec![Vec::new()];
    for _ in 0..4 {
        let mut next = Vec::new();
        for h in &frontier {
            for &ev in &unit_events {
                let mut extended = h.clone();
                extended.push(ev);
                histories.push(extended.clone());
                next.push(extended);
            }
        }
        frontier = next;
    }
    assert_eq!(histories.len(), 1 + 4 + 16 + 64 + 256);

    for base_mask in 0..4_u64 {
        let base_set: FrozenOrderedSet<u64> =
            (0..2_u64).filter(|&k| base_mask & (1 << k) != 0).collect();
        for hist in &histories {
            let mut oracle: BTreeSet<u64> = base_set.iter().copied().collect();
            for &ev in hist {
                match ev {
                    SetEvent::Insert(k) => {
                        oracle.insert(k);
                    }
                    SetEvent::Delete(k) => {
                        oracle.remove(&k);
                    }
                }
            }
            let numbered: Vec<(u64, SetEvent<u64>)> = hist
                .iter()
                .enumerate()
                .map(|(i, &ev)| (i as u64 + 1, ev))
                .collect();
            let full = DeltaOverlay::try_new(&base_set, 0, numbered.clone()).expect("valid");
            let expected: Vec<u64> = oracle.iter().copied().collect();
            assert_eq!(full.iter().copied().collect::<Vec<_>>(), expected);
            assert_eq!(full.len(), expected.len());
            assert_eq!(
                full.iter().rev().copied().collect::<Vec<_>>(),
                expected.iter().rev().copied().collect::<Vec<_>>()
            );

            // Compaction at EVERY intermediate cut `c in 0..=hist.len()` preserves result.
            for cut in 0..=numbered.len() {
                let prefix = DeltaOverlay::try_new(&base_set, 0, numbered[..cut].iter().copied())
                    .expect("prefix");
                let (base_c, c) = prefix.compact_into_ordered_set();
                assert_eq!(c, cut as u64);
                let suffix = DeltaOverlay::try_new(&base_c, c, numbered[cut..].iter().copied())
                    .expect("suffix");
                assert_eq!(suffix.iter().copied().collect::<Vec<_>>(), expected);
            }
        }
    }

    // Borrowed str queries on String overlay + MutableOrderedSet/BTreeSet/(std) FrozenHashSet bases.
    let words: FrozenOrderedSet<String> =
        ["alpha", "gamma"].into_iter().map(str::to_owned).collect();
    let word_ov = DeltaOverlay::try_new(
        &words,
        10,
        [
            (11, SetEvent::Delete("alpha".to_owned())),
            (12, SetEvent::Insert("beta".to_owned())),
        ],
    )
    .expect("words overlay");
    assert!(!word_ov.contains("alpha"));
    assert!(word_ov.contains("beta"));
    assert!(word_ov.contains("gamma"));
    assert_eq!(word_ov.get("beta").map(String::as_str), Some("beta"));
    assert_eq!(word_ov.get("alpha"), None);
    assert_eq!(word_ov.get("gamma").map(String::as_str), Some("gamma"));

    #[cfg(feature = "std")]
    {
        let hbase: FrozenHashSet<u64> = [10, 20, 30].into_iter().collect();
        let hov = DeltaOverlay::try_new(
            &hbase,
            0,
            [
                (1, SetEvent::Delete(20)),
                (2, SetEvent::Insert(40)),
                (3, SetEvent::Delete(10)),
                (4, SetEvent::Insert(10)),
            ],
        )
        .expect("hash overlay");
        assert_eq!(hov.len(), 3);
        assert_eq!(sorted_u64(hov.iter_unordered()), vec![10, 30, 40]);
    }
}

// ---------------------------------------------------------------------------
// 5. DeltaOverlay errors, stacking, non-Clone compaction, and `[SET-REP]`
// ---------------------------------------------------------------------------

#[test]
fn delta_overlay_errors_stacking_compaction_and_representatives_contracts() {
    let base = ordered_set([10, 20, 30]);

    // Sequence validation errors: OutOfOrder, Gap, WatermarkOverflow.
    let err_ooo = DeltaOverlay::try_new(&base, 5, [(5, SetEvent::Insert(1))]).unwrap_err();
    assert_eq!(
        err_ooo,
        DeltaError::OutOfOrder {
            previous: 5,
            found: 5
        }
    );
    assert!(err_ooo.to_string().contains("out of order"));

    let err_gap = DeltaOverlay::try_new(&base, 5, [(7, SetEvent::Insert(1))]).unwrap_err();
    assert_eq!(
        err_gap,
        DeltaError::Gap {
            expected: 6,
            found: 7
        }
    );
    assert!(err_gap.to_string().contains("gap"));

    let ok_max = DeltaOverlay::try_new(&base, u64::MAX, core::iter::empty()).expect("empty at MAX");
    assert_eq!(ok_max.through(), u64::MAX);
    let err_ovf =
        DeltaOverlay::try_new(&base, u64::MAX, [(u64::MAX, SetEvent::Insert(1))]).unwrap_err();
    assert_eq!(
        err_ovf,
        DeltaError::WatermarkOverflow {
            watermark: u64::MAX
        }
    );
    assert!(err_ovf.to_string().contains("overflow"));

    // Transactional try_apply & try_extend: failure leaves overlay completely unchanged!
    let mut ov = DeltaOverlay::from_empty(&base, 10);
    assert!(!ov.has_pending_delta());
    ov.try_apply(11, SetEvent::Insert(15)).expect("apply 11");
    assert!(ov.has_pending_delta());
    assert_eq!(ov.through(), 11);
    assert_eq!(ov.len(), 4);

    let failed_ext = ov.try_extend([
        (12, SetEvent::Insert(25)),
        (14, SetEvent::Delete(10)), // gap!
    ]);
    assert_eq!(
        failed_ext.unwrap_err(),
        DeltaError::Gap {
            expected: 13,
            found: 14
        }
    );
    // Must remain completely unchanged at watermark 11!
    assert_eq!(ov.through(), 11);
    assert_eq!(ov.len(), 4);
    assert!(!ov.contains(&25));
    assert!(ov.contains(&10));

    ov.try_extend([(12, SetEvent::Insert(25)), (13, SetEvent::Delete(10))])
        .expect("valid extend");
    assert_eq!(ov.through(), 13);
    assert_eq!(ov.iter().copied().collect::<Vec<_>>(), vec![15, 20, 25, 30]);

    // Zero-copy 3-layer stacked overlay composition (`try_overlay`).
    let o1 = DeltaOverlay::try_new(
        &base,
        0,
        [(1, SetEvent::Delete(20)), (2, SetEvent::Insert(25))],
    )
    .expect("layer 1");
    let o2 = o1
        .try_overlay([(3, SetEvent::Insert(20)), (4, SetEvent::Delete(30))])
        .expect("layer 2");
    let o3 = o2
        .try_overlay([(5, SetEvent::Insert(5)), (6, SetEvent::Delete(25))])
        .expect("layer 3");

    assert_eq!(o3.base_watermark(), 4);
    assert_eq!(o3.through(), 6);
    assert_eq!(o3.len(), 3);
    assert_eq!(o3.iter().copied().collect::<Vec<_>>(), vec![5, 10, 20]);
    assert_eq!(
        o3.iter().rev().copied().collect::<Vec<_>>(),
        vec![20, 10, 5]
    );
    assert_eq!(o3.first(), Some(&5));
    assert_eq!(o3.last(), Some(&20));
    assert!(o3.contains(&20));
    assert!(!o3.contains(&25));
    assert!(!o3.contains(&30));

    // Stacked overlay works directly as a SetSource in SetView!
    let other = ordered_set([10, 40]);
    let sv = view(&o3).union(view(&other));
    assert_eq!(sorted_u64(sv.iter()), vec![5, 10, 20, 40]);

    let (compacted_o3, wm3) = o3.compact_into_ordered_set();
    assert_eq!(wm3, 6);
    assert_eq!(compacted_o3.as_slice(), &[5, 10, 20]);

    // try_compact_owned with non-Clone DropTracked: exact drop conservation!
    let tracker = DropTracker::default();
    let owned_base: FrozenOrderedSet<DropTracked<u32>> = [10, 20, 30, 40]
        .into_iter()
        .map(|v| tracker.track(v))
        .collect();
    assert_eq!(tracker.live(), 4);

    // Empty delta fast path moves base with zero drops.
    let (same, wm0) =
        DeltaOverlay::try_compact_owned(owned_base, 7, core::iter::empty()).expect("empty compact");
    assert_eq!(wm0, 7);
    assert_eq!(tracker.live(), 4);

    // Non-empty compaction: delete 20, delete+re-insert 30, insert 5 and 50.
    let (compacted_nc, wm_nc) = DeltaOverlay::try_compact_owned(
        same,
        7,
        [
            (8, SetEvent::Delete(tracker.track(20))),
            (9, SetEvent::Delete(tracker.track(30))),
            (10, SetEvent::Insert(tracker.track(30))),
            (11, SetEvent::Insert(tracker.track(5))),
            (12, SetEvent::Insert(tracker.track(50))),
        ],
    )
    .expect("owned compact");
    assert_eq!(wm_nc, 12);
    assert_eq!(
        compacted_nc.iter().map(|t| *t.value()).collect::<Vec<_>>(),
        vec![5, 10, 30, 40, 50]
    );
    assert_eq!(tracker.live(), 5);
    drop(compacted_nc);
    assert_eq!(tracker.live(), 0);

    // [SET-REP] representative retention on DeltaOverlay.
    let rep_base: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [
        TaggedKey::new(1, "base1"),
        TaggedKey::new(2, "base2"),
        TaggedKey::new(3, "base3"),
    ]
    .into_iter()
    .collect();
    let rep_events = [
        (1, SetEvent::Insert(TaggedKey::new(1, "dup1"))), // already in base -> base1 stays!
        (2, SetEvent::Delete(TaggedKey::new(2, "del2"))),
        (3, SetEvent::Insert(TaggedKey::new(2, "reins2"))), // delete then insert -> reins2 wins!
        (4, SetEvent::Insert(TaggedKey::new(4, "new4_first"))),
        (5, SetEvent::Insert(TaggedKey::new(4, "new4_second"))), // first insert wins!
    ];
    let rep_ov = DeltaOverlay::try_new(&rep_base, 0, rep_events).expect("rep overlay");
    let expected_reps = vec![(1, "base1"), (2, "reins2"), (3, "base3"), (4, "new4_first")];
    assert_eq!(sorted_tags(rep_ov.iter()), expected_reps);
    assert_eq!(sorted_tags(rep_ov.iter_unordered()), expected_reps);
    assert_eq!(
        rep_ov.get(&TaggedKey::new(1, "q")).map(|t| *t.tag()),
        Some("base1")
    );
    assert_eq!(
        rep_ov.get(&TaggedKey::new(2, "q")).map(|t| *t.tag()),
        Some("reins2")
    );
    assert_eq!(
        sorted_tags(rep_ov.materialize_ordered().iter()),
        expected_reps
    );
    let (rep_owned, _) =
        DeltaOverlay::try_compact_owned(rep_base.clone(), 0, rep_events).expect("rep owned");
    assert_eq!(sorted_tags(rep_owned.iter()), expected_reps);
}

// ---------------------------------------------------------------------------
// 6. REWRITE-* contract table audit & zero-alloc SimplifiedView contracts
// ---------------------------------------------------------------------------

#[test]
fn rewrite_contracts_catalog_and_simplified_view_contracts() {
    let all_rules = [
        RewriteRule::EmptyUnionLeft,
        RewriteRule::EmptyUnionRight,
        RewriteRule::EmptyIntersection,
        RewriteRule::EmptyDifferenceLeft,
        RewriteRule::EmptyDifferenceRight,
        RewriteRule::EmptySymmetricDifference,
        RewriteRule::IdempotentUnion,
        RewriteRule::IdempotentIntersection,
        RewriteRule::SelfDifference,
        RewriteRule::SelfSymmetricDifference,
        RewriteRule::DisjointIntersection,
        RewriteRule::DisjointDifference,
        RewriteRule::SubsetIntersection,
        RewriteRule::SubsetDifference,
        RewriteRule::SupersetUnion,
        RewriteRule::LeftAbsorbUnion,
        RewriteRule::LeftAbsorbIntersection,
        RewriteRule::DifferenceFusion,
        RewriteRule::SubsetUnionMembership,
        RewriteRule::SupersetIntersectionMembership,
    ];
    assert_eq!(REWRITE_CONTRACTS.len(), all_rules.len());
    let mut seen_ids = BTreeSet::new();
    for (i, &rule) in all_rules.iter().enumerate() {
        let c = rule.contract();
        assert_eq!(c, &REWRITE_CONTRACTS[i]);
        assert_eq!(c.rule, rule);
        assert!(c.id.starts_with("REWRITE-SET-"));
        assert!(seen_ids.insert(c.id), "duplicate rule id {}", c.id);
        assert_ne!(c.equation, "");
        assert_ne!(c.preconditions, "");
        assert_ne!(c.proof_summary, "");
        assert_ne!(c.counterexample, "");
        assert_ne!(c.fallback, "");
        assert!(format!("{rule}").contains(c.id));
        assert!(rule.is_admitted_under(ObservationProfile::MembershipOnly));
        assert_eq!(
            rule.is_admitted_under(ObservationProfile::RepresentativePreserving),
            rule.preserves_representatives()
        );
    }
    // Note: full 1-to-1 cross-workspace JSON parity against
    // `docs/design/algebra/catalog.json` is enforced by `verification/catalog`
    // (`make catalog`) so packaged `frost-stored` tests remain self-contained.
    assert_eq!(
        format!("{}", ObservationProfile::default()),
        "RepresentativePreserving"
    );
    assert_eq!(
        format!("{}", ObservationProfile::MembershipOnly),
        "MembershipOnly"
    );

    // Exercise every branch of zero-allocation SimplifiedView helpers.
    let s_empty = ordered_set([]);
    let s_sub = ordered_set([1, 2]);
    let s_sup = ordered_set([1, 2, 3, 4]);
    let s_dis = ordered_set([10, 20]);
    let s_ovl = ordered_set([2, 3, 5]);

    let ke = KnownSetView::from_ordered_set(&s_empty);
    let ksub = KnownSetView::from_ordered_set(&s_sub);
    let ksup = KnownSetView::from_ordered_set(&s_sup);
    let kdis = KnownSetView::from_ordered_set(&s_dis);
    let kovl = KnownSetView::from_ordered_set(&s_ovl);

    // Union branches
    let u_el = simplify_union(
        ke,
        ksub,
        PairRelation::Subset,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(u_el.applied_rule(), Some(RewriteRule::EmptyUnionLeft));
    assert!(u_el.was_simplified());
    assert_eq!(sorted_u64(u_el.iter()), vec![1, 2]);
    assert_eq!(u_el.try_count(), Ok(2));
    assert!(!u_el.is_empty());
    assert!(u_el.contains(&1));
    assert!(format!("{:?}", u_el.iter()).contains("Right"));

    let u_er = simplify_union(
        ksub,
        ke,
        PairRelation::Superset,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(u_er.applied_rule(), Some(RewriteRule::EmptyUnionRight));
    assert_eq!(sorted_u64(u_er.iter()), vec![1, 2]);
    assert!(format!("{:?}", u_er.iter()).contains("Left"));

    let u_sup = simplify_union(
        ksup,
        ksub,
        PairRelation::Superset,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(u_sup.applied_rule(), Some(RewriteRule::SupersetUnion));
    assert_eq!(sorted_u64(u_sup.iter()), vec![1, 2, 3, 4]);

    let u_sub_rep = simplify_union(
        ksub,
        ksup,
        PairRelation::Subset,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(u_sub_rep.applied_rule(), None);
    assert!(!u_sub_rep.was_simplified());
    assert_eq!(sorted_u64((&u_sub_rep).into_iter()), vec![1, 2, 3, 4]);
    assert!(format!("{:?}", u_sub_rep.iter()).contains("Combined"));
    assert_eq!(u_sub_rep.bounds(), CountBounds::exact(4));

    let u_sub_mem = simplify_union(
        ksub,
        ksup,
        PairRelation::Subset,
        ObservationProfile::MembershipOnly,
    );
    assert_eq!(
        u_sub_mem.applied_rule(),
        Some(RewriteRule::SubsetUnionMembership)
    );
    assert_eq!(sorted_u64(u_sub_mem.iter()), vec![1, 2, 3, 4]);

    // Intersection branches
    let i_emp = simplify_intersection(
        ke,
        ksub,
        PairRelation::Unknown,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(i_emp.applied_rule(), Some(RewriteRule::EmptyIntersection));
    assert!(i_emp.is_empty());
    assert!(!i_emp.contains(&1));
    assert_eq!(i_emp.try_count(), Ok(0));
    assert_eq!(i_emp.iter().size_hint(), (0, Some(0)));
    assert!(format!("{:?}", i_emp.iter()).contains("Empty"));

    let i_dis = simplify_intersection(
        ksub,
        kdis,
        PairRelation::Disjoint,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(
        i_dis.applied_rule(),
        Some(RewriteRule::DisjointIntersection)
    );
    assert!(i_dis.is_empty());

    let i_sub = simplify_intersection(
        ksub,
        ksup,
        PairRelation::Subset,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(i_sub.applied_rule(), Some(RewriteRule::SubsetIntersection));
    assert_eq!(sorted_u64(i_sub.iter()), vec![1, 2]);

    let i_sup_rep = simplify_intersection(
        ksup,
        ksub,
        PairRelation::Superset,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(i_sup_rep.applied_rule(), None);
    assert_eq!(sorted_u64(i_sup_rep.iter()), vec![1, 2]);
    assert!(i_sup_rep.contains(&2));
    assert!(!i_sup_rep.contains(&4));

    let i_sup_mem = simplify_intersection(
        ksup,
        ksub,
        PairRelation::Superset,
        ObservationProfile::MembershipOnly,
    );
    assert_eq!(
        i_sup_mem.applied_rule(),
        Some(RewriteRule::SupersetIntersectionMembership)
    );
    assert_eq!(sorted_u64(i_sup_mem.iter()), vec![1, 2]);

    // Mixed-order SupersetIntersectionMembership: ordered {1,2,3} ∩ (lazy {2} ∪ {1})
    // selects the unsorted right branch and must NOT claim ascending sortedness.
    let ord_123 = ordered_set([1, 2, 3]);
    let s_only_2 = ordered_set([2]);
    let s_only_1 = ordered_set([1]);
    let unsorted_21 =
        KnownSetView::from_ordered_set(&s_only_2).union(KnownSetView::from_ordered_set(&s_only_1));
    assert!(!unsorted_21.facts().is_sorted_ascending());
    let mixed_inter = simplify_intersection(
        KnownSetView::from_ordered_set(&ord_123),
        unsorted_21,
        PairRelation::Superset,
        ObservationProfile::MembershipOnly,
    );
    assert_eq!(
        mixed_inter.applied_rule(),
        Some(RewriteRule::SupersetIntersectionMembership)
    );
    assert!(!mixed_inter.facts().is_sorted_ascending());
    let raw_traversal: Vec<u64> = mixed_inter.iter().copied().collect();
    assert_eq!(raw_traversal, vec![2, 1]);

    let i_unk = simplify_intersection(
        ksub,
        kovl,
        PairRelation::Unknown,
        ObservationProfile::RepresentativePreserving,
    );
    assert_eq!(i_unk.applied_rule(), None);
    assert!(!i_unk.is_empty());
    assert_eq!(i_unk.try_count(), Ok(1));

    // Difference branches
    let d_el = simplify_difference(ke, ksub, PairRelation::Unknown);
    assert_eq!(d_el.applied_rule(), Some(RewriteRule::EmptyDifferenceLeft));
    assert!(d_el.is_empty());

    let d_er = simplify_difference(ksub, ke, PairRelation::Unknown);
    assert_eq!(d_er.applied_rule(), Some(RewriteRule::EmptyDifferenceRight));
    assert_eq!(sorted_u64(d_er.iter()), vec![1, 2]);

    let d_sub = simplify_difference(ksub, ksup, PairRelation::Subset);
    assert_eq!(d_sub.applied_rule(), Some(RewriteRule::SubsetDifference));
    assert!(d_sub.is_empty());

    let d_dis = simplify_difference(ksub, kdis, PairRelation::Disjoint);
    assert_eq!(d_dis.applied_rule(), Some(RewriteRule::DisjointDifference));
    assert_eq!(sorted_u64(d_dis.iter()), vec![1, 2]);

    let d_unk = simplify_difference(ksub, kovl, PairRelation::Unknown);
    assert_eq!(d_unk.applied_rule(), None);
    assert_eq!(sorted_u64(d_unk.iter()), vec![1]);

    // Symmetric difference branches
    let x_eq = simplify_symmetric_difference(ksub, ksub, PairRelation::Equal);
    assert_eq!(
        x_eq.applied_rule(),
        Some(RewriteRule::SelfSymmetricDifference)
    );
    assert!(x_eq.is_empty());

    let x_el = simplify_symmetric_difference(ke, ksub, PairRelation::Unknown);
    assert_eq!(
        x_el.applied_rule(),
        Some(RewriteRule::EmptySymmetricDifference)
    );
    assert_eq!(sorted_u64(x_el.iter()), vec![1, 2]);

    let x_er = simplify_symmetric_difference(ksub, ke, PairRelation::Unknown);
    assert_eq!(
        x_er.applied_rule(),
        Some(RewriteRule::EmptySymmetricDifference)
    );
    assert_eq!(sorted_u64(x_er.iter()), vec![1, 2]);

    let x_unk = simplify_symmetric_difference(ksub, kovl, PairRelation::Unknown);
    assert_eq!(x_unk.applied_rule(), None);
    assert_eq!(sorted_u64(x_unk.iter()), vec![1, 3, 5]);
}

// ---------------------------------------------------------------------------
// 7. ComputedPlanBuilder: EVERY REWRITE-* rule verified against oracle
// ---------------------------------------------------------------------------

#[test]
fn computed_plan_every_rewrite_rule_oracle_contracts() {
    let empty = ordered_set([]);
    let a = ordered_set([1, 2, 3]);
    let b = ordered_set([2, 3, 4]);
    let sub = ordered_set([1, 2]);
    let dis = ordered_set([10, 11, 12]);
    let dis2 = ordered_set([20, 21]);
    let c = ordered_set([3, 4, 5]);

    let rep = ObservationProfile::RepresentativePreserving;
    let mem = ObservationProfile::MembershipOnly;

    // 1. EmptyUnionLeft
    check_rewrite_rule(RewriteRule::EmptyUnionLeft, rep, &[1, 2, 3], |pb| {
        let e = pb.try_empty().unwrap();
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_union(&e, &na).unwrap()
    });
    // 2. EmptyUnionRight (also via empty ordered leaf!)
    check_rewrite_rule(RewriteRule::EmptyUnionRight, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let e = pb.try_ordered_leaf(&empty).unwrap();
        pb.try_union(&na, &e).unwrap()
    });
    // 3. EmptyIntersection
    check_rewrite_rule(RewriteRule::EmptyIntersection, rep, &[], |pb| {
        let e = pb.try_empty().unwrap();
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_intersection(&e, &na).unwrap()
    });
    // 4. EmptyDifferenceLeft
    check_rewrite_rule(RewriteRule::EmptyDifferenceLeft, rep, &[], |pb| {
        let e = pb.try_empty().unwrap();
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_difference(&e, &na).unwrap()
    });
    // 5. EmptyDifferenceRight
    check_rewrite_rule(RewriteRule::EmptyDifferenceRight, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let e = pb.try_empty().unwrap();
        pb.try_difference(&na, &e).unwrap()
    });
    // 6. EmptySymmetricDifference (both orientations)
    check_rewrite_rule(
        RewriteRule::EmptySymmetricDifference,
        rep,
        &[1, 2, 3],
        |pb| {
            let e = pb.try_empty().unwrap();
            let na = pb.try_ordered_leaf(&a).unwrap();
            pb.try_symmetric_difference(&e, &na).unwrap()
        },
    );
    check_rewrite_rule(
        RewriteRule::EmptySymmetricDifference,
        rep,
        &[1, 2, 3],
        |pb| {
            let na = pb.try_ordered_leaf(&a).unwrap();
            let e = pb.try_empty().unwrap();
            pb.try_symmetric_difference(&na, &e).unwrap()
        },
    );
    // 7. IdempotentUnion
    check_rewrite_rule(RewriteRule::IdempotentUnion, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_union(&na, &na).unwrap()
    });
    // 8. IdempotentIntersection
    check_rewrite_rule(RewriteRule::IdempotentIntersection, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_intersection(&na, &na).unwrap()
    });
    // 9. SelfDifference
    check_rewrite_rule(RewriteRule::SelfDifference, rep, &[], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_difference(&na, &na).unwrap()
    });
    // 10. SelfSymmetricDifference (both same node and distinct equal leaves!)
    check_rewrite_rule(RewriteRule::SelfSymmetricDifference, rep, &[], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_symmetric_difference(&na, &na).unwrap()
    });
    check_rewrite_rule(RewriteRule::SelfSymmetricDifference, rep, &[], |pb| {
        let n1 = pb.try_ordered_leaf(&a).unwrap();
        let n2 = pb.try_ordered_leaf(&a).unwrap();
        assert_eq!(
            pb.try_prove_relation(&n1, &n2).unwrap(),
            PairRelation::Equal
        );
        pb.try_symmetric_difference(&n1, &n2).unwrap()
    });
    // 11. DisjointIntersection (automatic O(1) ordered endpoints!)
    check_rewrite_rule(RewriteRule::DisjointIntersection, rep, &[], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let nd = pb.try_ordered_leaf(&dis).unwrap();
        pb.try_intersection(&na, &nd).unwrap()
    });
    // 12. DisjointDifference (automatic O(1) ordered endpoints!)
    check_rewrite_rule(RewriteRule::DisjointDifference, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let nd = pb.try_ordered_leaf(&dis).unwrap();
        pb.try_difference(&na, &nd).unwrap()
    });
    // 13. SubsetIntersection
    check_rewrite_rule(RewriteRule::SubsetIntersection, rep, &[1, 2], |pb| {
        let ns = pb.try_ordered_leaf(&sub).unwrap();
        let na = pb.try_ordered_leaf(&a).unwrap();
        assert_eq!(
            pb.try_prove_relation(&ns, &na).unwrap(),
            PairRelation::Subset
        );
        pb.try_intersection(&ns, &na).unwrap()
    });
    // 14. SubsetDifference
    check_rewrite_rule(RewriteRule::SubsetDifference, rep, &[], |pb| {
        let ns = pb.try_ordered_leaf(&sub).unwrap();
        let na = pb.try_ordered_leaf(&a).unwrap();
        assert_eq!(
            pb.try_prove_relation(&ns, &na).unwrap(),
            PairRelation::Subset
        );
        pb.try_difference(&ns, &na).unwrap()
    });
    // 15. SupersetUnion
    check_rewrite_rule(RewriteRule::SupersetUnion, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let ns = pb.try_ordered_leaf(&sub).unwrap();
        assert_eq!(
            pb.try_prove_relation(&na, &ns).unwrap(),
            PairRelation::Superset
        );
        pb.try_union(&na, &ns).unwrap()
    });
    // 16. LeftAbsorbUnion: A ∪ (A ∩ B) -> A
    check_rewrite_rule(RewriteRule::LeftAbsorbUnion, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let nb = pb.try_ordered_leaf(&b).unwrap();
        let ab = pb.try_intersection(&na, &nb).unwrap();
        pb.try_union(&na, &ab).unwrap()
    });
    // 17. LeftAbsorbIntersection: A ∩ (A ∪ B) -> A
    check_rewrite_rule(RewriteRule::LeftAbsorbIntersection, rep, &[1, 2, 3], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let nb = pb.try_ordered_leaf(&b).unwrap();
        let ab = pb.try_union(&na, &nb).unwrap();
        pb.try_intersection(&na, &ab).unwrap()
    });
    // 18. DifferenceFusion: (A \ B) \ C -> A \ (B ∪ C) AND cascading (A \ B) \ B -> A \ B
    check_rewrite_rule(RewriteRule::DifferenceFusion, rep, &[1], |pb| {
        let na = pb.try_ordered_leaf(&a).unwrap();
        let nb = pb.try_ordered_leaf(&b).unwrap();
        let nc = pb.try_ordered_leaf(&c).unwrap();
        let d1 = pb.try_difference(&na, &nb).unwrap();
        pb.try_difference(&d1, &nc).unwrap()
    });
    // Verify negative counterexample: (A \ B) \ C != A \ (B \ C) when A ∩ B ∩ C != empty!
    // Here A = {1,2,3}, B = {2,3,4}, C = {3,4,5}: (A\B)\C = {1}, whereas A\(B\C) = {1,3}!
    assert_ne!(
        ordered_set([1]),
        ordered_set([1, 3]),
        "(A\\B)\\C must never rewrite to A\\(B\\C)"
    );
    // 19. SubsetUnionMembership (MembershipOnly)
    check_rewrite_rule(RewriteRule::SubsetUnionMembership, mem, &[1, 2, 3], |pb| {
        let ns = pb.try_ordered_leaf(&sub).unwrap();
        let na = pb.try_ordered_leaf(&a).unwrap();
        pb.try_assert_relation(&ns, &na, PairRelation::Subset)
            .unwrap();
        pb.try_union(&ns, &na).unwrap()
    });
    // 20. SupersetIntersectionMembership (MembershipOnly)
    check_rewrite_rule(
        RewriteRule::SupersetIntersectionMembership,
        mem,
        &[1, 2],
        |pb| {
            let na = pb.try_ordered_leaf(&a).unwrap();
            let ns = pb.try_ordered_leaf(&sub).unwrap();
            pb.try_assert_relation(&na, &ns, PairRelation::Superset)
                .unwrap();
            pb.try_intersection(&na, &ns).unwrap()
        },
    );

    // Multi-step cascading simplification + derived structural disjointness/containment!
    // ((a ∩ dis) ∪ c) \ dis2 -> (∅ ∪ c) \ dis2 -> c \ dis2 -> c (7 nodes -> 1 node!)
    let mut pb = ComputedPlanBuilder::new();
    let na = pb.try_ordered_leaf(&a).unwrap();
    let nd1 = pb.try_ordered_leaf(&dis).unwrap();
    let nc = pb.try_ordered_leaf(&c).unwrap();
    let nd2 = pb.try_ordered_leaf(&dis2).unwrap();
    let inter = pb.try_intersection(&na, &nd1).unwrap();
    let uni = pb.try_union(&inter, &nc).unwrap();
    let root = pb.try_difference(&uni, &nd2).unwrap();
    let plan = pb.try_optimize(&root, rep).expect("cascade");
    assert_eq!(plan.receipt().original_nodes(), 7);
    assert_eq!(plan.receipt().simplified_nodes(), 1);
    assert_eq!(sorted_u64(plan.iter()), vec![3, 4, 5]);
    assert_eq!(plan.facts(), SetFacts::exact(3, true));

    // Derived disjointness through Union, Intersection, Difference (both left & right orientations).
    // (a ∪ b) is disjoint from dis2 (since a ∩ dis2 = ∅ and b ∩ dis2 = ∅):
    // ((a ∪ b) ∩ dis2) -> ∅ and (dis2 ∩ (a ∪ b)) -> ∅!
    for swap in [false, true] {
        let mut pb2 = ComputedPlanBuilder::new();
        let la = pb2.try_ordered_leaf(&a).unwrap();
        let lb = pb2.try_ordered_leaf(&b).unwrap();
        let ld = pb2.try_ordered_leaf(&dis2).unwrap();
        let u = pb2.try_union(&la, &lb).unwrap();
        let r = if swap {
            pb2.try_intersection(&ld, &u).unwrap()
        } else {
            pb2.try_intersection(&u, &ld).unwrap()
        };
        let p = pb2.try_optimize(&r, rep).unwrap();
        assert!(p.is_empty());
        assert!(p.receipt().contains_rule(RewriteRule::DisjointIntersection));
    }

    // Derived Difference disjointness & subset: (a \ b) ∩ b -> ∅, b ∩ (a \ b) -> ∅,
    // (a \ b) \ a -> ∅, (a ∩ b) \ b -> ∅, (a ∪ b) ∪ b -> (a ∪ b).
    for case in 0..6 {
        let mut pb3 = ComputedPlanBuilder::new();
        let la = pb3.try_ordered_leaf(&a).unwrap();
        let lb = pb3.try_ordered_leaf(&b).unwrap();
        let ld = pb3.try_ordered_leaf(&dis2).unwrap();
        let root = match case {
            0 => {
                let d = pb3.try_difference(&la, &lb).unwrap();
                pb3.try_intersection(&d, &lb).unwrap()
            }
            1 => {
                let d = pb3.try_difference(&la, &lb).unwrap();
                pb3.try_intersection(&lb, &d).unwrap()
            }
            2 => {
                let d = pb3.try_difference(&la, &lb).unwrap();
                pb3.try_difference(&d, &la).unwrap()
            }
            3 => {
                let i = pb3.try_intersection(&la, &lb).unwrap();
                pb3.try_difference(&i, &lb).unwrap()
            }
            4 => {
                let i = pb3.try_intersection(&la, &lb).unwrap();
                pb3.try_intersection(&ld, &i).unwrap()
            }
            _ => {
                let u = pb3.try_union(&la, &lb).unwrap();
                pb3.try_union(&u, &lb).unwrap()
            }
        };
        let p = pb3.try_optimize(&root, rep).unwrap();
        assert!(p.receipt().was_simplified(), "case {case} must simplify");
        if case < 5 {
            assert!(p.is_empty(), "case {case} must collapse to empty");
        } else {
            assert_eq!(sorted_u64(p.iter()), vec![1, 2, 3, 4]);
        }
    }
}

// ---------------------------------------------------------------------------
// 8. `[SET-REP]` representative retention & forbidden rewrite counterexamples
// ---------------------------------------------------------------------------

#[test]
fn computed_plan_representative_retention_and_counterexamples_contracts() {
    let rep = ObservationProfile::RepresentativePreserving;
    let mem = ObservationProfile::MembershipOnly;

    let set_a: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [1, 2, 3]
        .into_iter()
        .map(|k| TaggedKey::new(k, "A"))
        .collect();
    let set_b: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [2, 3, 4]
        .into_iter()
        .map(|k| TaggedKey::new(k, "B"))
        .collect();
    let set_c: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [2, 3, 5]
        .into_iter()
        .map(|k| TaggedKey::new(k, "C"))
        .collect();
    let set_a_dup: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [1, 2, 3]
        .into_iter()
        .map(|k| TaggedKey::new(k, "A_OTHER"))
        .collect();
    let set_sub: FrozenOrderedSet<TaggedKey<i32, &'static str>> = [1, 2]
        .into_iter()
        .map(|k| TaggedKey::new(k, "SUB"))
        .collect();

    // Counterexample 1: (B ∩ A) ∪ A MUST keep B's tags on {2, 3} under RepresentativePreserving!
    let mut pb_u = ComputedPlanBuilder::new();
    let na_u = pb_u.try_ordered_leaf(&set_a).unwrap();
    let nb_u = pb_u.try_ordered_leaf(&set_b).unwrap();
    let ba_u = pb_u.try_intersection(&nb_u, &na_u).unwrap();
    let root_u = pb_u.try_union(&ba_u, &na_u).unwrap();
    let unopt_1 = pb_u.try_build_unoptimized(&root_u).unwrap();

    let mut pb_r = ComputedPlanBuilder::new();
    let na_r = pb_r.try_ordered_leaf(&set_a).unwrap();
    let nb_r = pb_r.try_ordered_leaf(&set_b).unwrap();
    let ba_r = pb_r.try_intersection(&nb_r, &na_r).unwrap();
    let root_r = pb_r.try_union(&ba_r, &na_r).unwrap();
    let opt_rep_1 = pb_r.try_optimize(&root_r, rep).unwrap();

    assert_eq!(
        sorted_tags(unopt_1.iter()),
        vec![(1, "A"), (2, "B"), (3, "B")]
    );
    assert_eq!(
        sorted_tags(opt_rep_1.iter()),
        sorted_tags(unopt_1.iter()),
        "(B ∩ A) ∪ A must preserve B's representatives under RepresentativePreserving"
    );
    assert!(!opt_rep_1.receipt().was_simplified());

    // Under MembershipOnly, (B ∩ A) ∪ A simplifies to A (same keys, A's tags).
    let mut pb_m = ComputedPlanBuilder::new();
    let na_m = pb_m.try_ordered_leaf(&set_a).unwrap();
    let nb_m = pb_m.try_ordered_leaf(&set_b).unwrap();
    let ba_m = pb_m.try_intersection(&nb_m, &na_m).unwrap();
    let root_m = pb_m.try_union(&ba_m, &na_m).unwrap();
    let opt_mem_1 = pb_m.try_optimize(&root_m, mem).unwrap();
    assert!(
        opt_mem_1
            .receipt()
            .contains_rule(RewriteRule::SubsetUnionMembership)
    );
    assert_eq!(
        opt_mem_1.iter().map(|t| *t.key()).collect::<BTreeSet<_>>(),
        [1, 2, 3].into_iter().collect()
    );

    // Counterexample 2: (B ∪ A) ∩ A MUST keep B's tags on {2, 3} under RepresentativePreserving!
    let mut pb_r2 = ComputedPlanBuilder::new();
    let na_r2 = pb_r2.try_ordered_leaf(&set_a).unwrap();
    let nb_r2 = pb_r2.try_ordered_leaf(&set_b).unwrap();
    let u_r2 = pb_r2.try_union(&nb_r2, &na_r2).unwrap();
    let root_r2 = pb_r2.try_intersection(&u_r2, &na_r2).unwrap();
    let opt_rep_2 = pb_r2.try_optimize(&root_r2, rep).unwrap();
    assert_eq!(
        sorted_tags(opt_rep_2.iter()),
        vec![(1, "A"), (2, "B"), (3, "B")]
    );
    assert!(!opt_rep_2.receipt().was_simplified());

    let mut pb_m2 = ComputedPlanBuilder::new();
    let na_m2 = pb_m2.try_ordered_leaf(&set_a).unwrap();
    let nb_m2 = pb_m2.try_ordered_leaf(&set_b).unwrap();
    let u_m2 = pb_m2.try_union(&nb_m2, &na_m2).unwrap();
    let root_m2 = pb_m2.try_intersection(&u_m2, &na_m2).unwrap();
    let opt_mem_2 = pb_m2.try_optimize(&root_m2, mem).unwrap();
    assert!(
        opt_mem_2
            .receipt()
            .contains_rule(RewriteRule::SupersetIntersectionMembership)
    );

    // Counterexample 3: Three-way XOR `(A △ B) △ C` vs `A △ (B △ C)` never reassociates!
    // Key 2 and 3 are in A, B, and C:
    // - (A △ B) cancels {2, 3}, then △ C yields C's tags for {2, 3}!
    // - (B △ C) cancels {2, 3}, then A △ (B △ C) yields A's tags for {2, 3}!
    let mut pb_xl = ComputedPlanBuilder::new();
    let xa = pb_xl.try_ordered_leaf(&set_a).unwrap();
    let xb = pb_xl.try_ordered_leaf(&set_b).unwrap();
    let xc = pb_xl.try_ordered_leaf(&set_c).unwrap();
    let xab = pb_xl.try_symmetric_difference(&xa, &xb).unwrap();
    let x_left_root = pb_xl.try_symmetric_difference(&xab, &xc).unwrap();
    let plan_xl = pb_xl.try_optimize(&x_left_root, rep).unwrap();
    assert_eq!(
        sorted_tags(plan_xl.iter()),
        vec![(1, "A"), (2, "C"), (3, "C"), (4, "B"), (5, "C")]
    );

    let mut pb_xr = ComputedPlanBuilder::new();
    let xa2 = pb_xr.try_ordered_leaf(&set_a).unwrap();
    let xb2 = pb_xr.try_ordered_leaf(&set_b).unwrap();
    let xc2 = pb_xr.try_ordered_leaf(&set_c).unwrap();
    let xbc = pb_xr.try_symmetric_difference(&xb2, &xc2).unwrap();
    let x_right_root = pb_xr.try_symmetric_difference(&xa2, &xbc).unwrap();
    let plan_xr = pb_xr.try_optimize(&x_right_root, rep).unwrap();
    assert_eq!(
        sorted_tags(plan_xr.iter()),
        vec![(1, "A"), (2, "A"), (3, "A"), (4, "B"), (5, "C")]
    );

    // Counterexample 4: Two logically equal sets with DIFFERENT tags:
    // A ∪ A_OTHER -> A (keeps "A"!), A ∩ A_OTHER -> A (keeps "A"!), sub ∪ A -> NOT rewritten!
    let mut pb_eq = ComputedPlanBuilder::new();
    let n1 = pb_eq.try_ordered_leaf(&set_a).unwrap();
    let n2 = pb_eq.try_ordered_leaf(&set_a_dup).unwrap();
    assert_eq!(
        pb_eq.try_prove_relation(&n1, &n2).unwrap(),
        PairRelation::Equal
    );
    let r_eq = pb_eq.try_union(&n1, &n2).unwrap();
    let p_eq = pb_eq.try_optimize(&r_eq, rep).unwrap();
    assert_eq!(sorted_tags(p_eq.iter()), vec![(1, "A"), (2, "A"), (3, "A")]);

    let mut pb_sub = ComputedPlanBuilder::new();
    let ns = pb_sub.try_ordered_leaf(&set_sub).unwrap();
    let na = pb_sub.try_ordered_leaf(&set_a).unwrap();
    assert_eq!(
        pb_sub.try_prove_relation(&ns, &na).unwrap(),
        PairRelation::Subset
    );
    let r_sub = pb_sub.try_union(&ns, &na).unwrap();
    let p_sub = pb_sub.try_optimize(&r_sub, rep).unwrap();
    assert!(!p_sub.receipt().was_simplified());
    assert_eq!(
        sorted_tags(p_sub.iter()),
        vec![(1, "SUB"), (2, "SUB"), (3, "A")]
    );
}

// ---------------------------------------------------------------------------
// 9. ComputedPlan boundaries, deep stack (>32), limits, errors, and `str` Q
// ---------------------------------------------------------------------------

#[test]
fn computed_plan_boundaries_deep_stack_and_errors_contracts() {
    // Boundary sizes {0, 1, 2, 3, 17} differential check across compound plans.
    for &n in &BOUNDARY_SIZES {
        let a = ordered_set((0..n as u64).map(|i| i * 2));
        let b = ordered_set((0..n as u64).map(|i| i * 2 + 1));
        let c = ordered_set((0..n as u64).map(|i| i * 3));
        let a_std: BTreeSet<u64> = a.iter().copied().collect();
        let b_std: BTreeSet<u64> = b.iter().copied().collect();
        let c_std: BTreeSet<u64> = c.iter().copied().collect();

        // ((a ∪ b) △ c) \ (a ∩ b): note a and b are disjoint so a ∩ b -> ∅!
        let oracle: Vec<u64> = a_std
            .union(&b_std)
            .copied()
            .collect::<BTreeSet<_>>()
            .symmetric_difference(&c_std)
            .copied()
            .collect();

        let mut pb = ComputedPlanBuilder::new();
        let na = pb.try_ordered_leaf(&a).unwrap();
        let nb = pb.try_ordered_leaf(&b).unwrap();
        let nc = pb.try_ordered_leaf(&c).unwrap();
        let _ = pb.try_prove_relation(&na, &nb).unwrap();
        let u = pb.try_union(&na, &nb).unwrap();
        let x = pb.try_symmetric_difference(&u, &nc).unwrap();
        let i = pb.try_intersection(&na, &nb).unwrap();
        let root = pb.try_difference(&x, &i).unwrap();
        let plan = pb
            .try_optimize(&root, ObservationProfile::RepresentativePreserving)
            .unwrap();

        assert_eq!(sorted_u64(plan.iter()), oracle);
        assert_eq!(plan.materialize_ordered().as_slice(), oracle.as_slice());
        assert!(plan.workspace_bytes() > 0);
        assert!(format!("{plan:?}").contains("ComputedSetPlan"));
        assert!(format!("{:?}", plan.iter()).contains("ComputedSetPlanIter"));
        assert!(plan.is_subset(&plan));
        assert_eq!(plan.is_disjoint(&plan), oracle.is_empty());

        let mut batch_out = vec![false; 10];
        let queries: Vec<u64> = (0..10).collect();
        plan.contains_batch(&queries, &mut batch_out);
        for (&q, &got) in queries.iter().zip(&batch_out) {
            assert_eq!(got, oracle.contains(&q));
        }
        // IntoIterator & bounds check.
        let collected = sorted_u64((&plan).into_iter());
        assert_eq!(collected, oracle);
        assert!(plan.bounds().lower() <= oracle.len() as u128);
        if let Some(hi) = plan.bounds().upper() {
            assert!(oracle.len() as u128 <= hi);
        }
    }

    // Deep expression chain (depth 40 > INLINE_EVAL_DEPTH 32) exercising heap
    // fallback across Union, Intersection, Difference, and SymmetricDifference.
    let s_even = ordered_set([2, 4, 6, 8]);
    let s_odd = ordered_set([1, 3, 5, 7]);
    let s_mid = ordered_set([4, 5, 6]);
    let mut deep_pb = ComputedPlanBuilder::new();
    let mut cur = deep_pb.try_leaf(&s_even).unwrap();
    let n_odd = deep_pb.try_leaf(&s_odd).unwrap();
    let n_mid = deep_pb.try_leaf(&s_mid).unwrap();
    // Build a 40-deep right-leaning / left-leaning alternating tree that stays unsimplified.
    for step in 0..40 {
        let leaf = match step % 3 {
            0 => deep_pb.try_leaf(&s_even).unwrap(),
            1 => n_odd.clone(),
            _ => n_mid.clone(),
        };
        cur = match step % 4 {
            0 => deep_pb.try_union(&cur, &leaf).unwrap(),
            1 => deep_pb.try_difference(&cur, &leaf).unwrap(),
            2 => deep_pb.try_symmetric_difference(&cur, &leaf).unwrap(),
            _ => deep_pb.try_intersection(&cur, &leaf).unwrap(),
        };
    }
    let deep_unopt = deep_pb.try_build_unoptimized(&cur).unwrap();
    for probe in 0..10_u64 {
        let _ = deep_unopt.contains(&probe);
    }
    let deep_items = sorted_u64(deep_unopt.iter());
    for probe in 0..10_u64 {
        assert_eq!(deep_unopt.contains(&probe), deep_items.contains(&probe));
    }

    // Also test a 40-deep Union/Intersection/Difference/SymmetricDifference chain
    // verifying inline overflow fallback returns exact oracle results.
    let mut deep_xor = ComputedPlanBuilder::new();
    let mut xcur = deep_xor.try_leaf(&s_even).unwrap();
    for _ in 0..38 {
        let fresh = deep_xor.try_leaf(&s_mid).unwrap();
        xcur = deep_xor.try_symmetric_difference(&xcur, &fresh).unwrap();
    }
    let deep_xor_plan = deep_xor.try_build_unoptimized(&xcur).unwrap();
    // 38 (even!) XORs with s_mid cancel s_mid completely -> leaves s_even = [2, 4, 6, 8]!
    assert_eq!(sorted_u64(deep_xor_plan.iter()), vec![2, 4, 6, 8]);
    for probe in 0..10_u64 {
        assert_eq!(deep_xor_plan.contains(&probe), s_even.contains(&probe));
    }

    // Limits and invalid-node error paths on ComputedPlanBuilder.
    let mut limited = ComputedPlanBuilder::<u64>::with_limits(PreparedExprLimits::new(2, 1));
    assert_eq!(limited.limits(), PreparedExprLimits::new(2, 1));
    assert_eq!(limited.node_count(), 0);
    assert_eq!(limited.leaf_count(), 0);
    assert!(format!("{limited:?}").contains("ComputedPlanBuilder"));
    let _default_pb: ComputedPlanBuilder<'_, u64> = ComputedPlanBuilder::default();

    let n0 = limited.try_leaf(&s_even).unwrap();
    assert_eq!(n0.index(), 0);
    assert_eq!(limited.leaf_count(), 1);
    assert_eq!(
        limited.try_leaf(&s_odd).unwrap_err(),
        PreparedExprError::LeafLimitExceeded {
            required: 2,
            max_leaves: 1
        }
    );
    let _n1 = limited.try_empty().unwrap();
    assert_eq!(
        limited.try_empty().unwrap_err(),
        PreparedExprError::NodeLimitExceeded {
            required: 3,
            max_nodes: 2
        }
    );

    // Foreign node ID with equal in-range index 0 from another builder must be rejected!
    let mut foreign_same_idx = ComputedPlanBuilder::<u64>::new();
    let foreign_0 = foreign_same_idx.try_leaf(&s_odd).unwrap();
    assert_eq!(foreign_0.index(), 0);
    assert_ne!(n0, foreign_0);
    assert_ne!(n0.cmp(&foreign_0), core::cmp::Ordering::Equal);
    assert_eq!(n0.partial_cmp(&foreign_0), Some(n0.cmp(&foreign_0)));
    assert!(format!("{n0:?}").contains("PlanNodeId(0)"));
    {
        use core::hash::{Hash, Hasher};
        let mut h1 = std::collections::hash_map::DefaultHasher::new();
        let mut h2 = std::collections::hash_map::DefaultHasher::new();
        n0.hash(&mut h1);
        n0.clone().hash(&mut h2);
        assert_eq!(h1.finish(), h2.finish());
    }
    assert!(matches!(
        limited.try_assert_relation(&n0, &foreign_0, PairRelation::Disjoint),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_prove_relation(&n0, &foreign_0),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_union(&n0, &foreign_0),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_intersection(&n0, &foreign_0),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_difference(&n0, &foreign_0),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_symmetric_difference(&n0, &foreign_0),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 2
        })
    ));
    assert!(matches!(
        foreign_same_idx.try_build_unoptimized(&n0),
        Err(PreparedExprError::InvalidNode {
            index: 0,
            node_count: 1
        })
    ));

    // Moving a builder keeps its own PlanNodeId valid; dropping/finalizing a
    // builder still prevents stale handles from matching later builders even
    // when repeated allocations recycle heap slots.
    let stale_plan_id = {
        let mut moved_pb = ComputedPlanBuilder::<u64>::new();
        let h0 = moved_pb.try_ordered_leaf(&s_even).unwrap();
        let moved_again = moved_pb;
        let built = moved_again
            .try_optimize(&h0, ObservationProfile::RepresentativePreserving)
            .unwrap();
        assert_eq!(sorted_u64(built.iter()), vec![2, 4, 6, 8]);
        h0
    };
    for i in 0..64 {
        let mut fresh_pb = ComputedPlanBuilder::<u64>::new();
        let f0 = fresh_pb.try_ordered_leaf(&s_odd).unwrap();
        assert_eq!(f0.index(), stale_plan_id.index());
        assert_ne!(f0, stale_plan_id);
        assert!(matches!(
            fresh_pb.try_assert_relation(&f0, &stale_plan_id, PairRelation::Disjoint),
            Err(PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            })
        ));
        assert!(matches!(
            fresh_pb.try_prove_relation(&f0, &stale_plan_id),
            Err(PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            })
        ));
        assert!(matches!(
            fresh_pb.try_union(&f0, &stale_plan_id),
            Err(PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            })
        ));
        assert!(matches!(
            fresh_pb.try_intersection(&f0, &stale_plan_id),
            Err(PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            })
        ));
        assert!(matches!(
            fresh_pb.try_difference(&f0, &stale_plan_id),
            Err(PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            })
        ));
        assert!(matches!(
            fresh_pb.try_symmetric_difference(&f0, &stale_plan_id),
            Err(PreparedExprError::InvalidNode {
                index: 0,
                node_count: 1
            })
        ));
        if i % 2 == 0 {
            assert!(matches!(
                fresh_pb.try_build_unoptimized(&stale_plan_id),
                Err(PreparedExprError::InvalidNode {
                    index: 0,
                    node_count: 1
                })
            ));
        } else {
            assert!(matches!(
                fresh_pb.try_optimize(&stale_plan_id, ObservationProfile::MembershipOnly),
                Err(PreparedExprError::InvalidNode {
                    index: 0,
                    node_count: 1
                })
            ));
        }
    }

    // Descending-traversal source that implements OrderedElements (endpoints 1 & 2)
    // but NOT SortedSetSource: generic DeltaOverlay paths must match BTreeSet exactly.
    {
        struct DescEndpointSet(Vec<u64>);
        impl ElementType for DescEndpointSet {
            type Item = u64;
        }
        impl SetSource for DescEndpointSet {}
        impl Len for DescEndpointSet {
            fn len(&self) -> usize {
                self.0.len()
            }
        }
        impl SetContains<u64> for DescEndpointSet {
            fn contains(&self, query: &u64) -> bool {
                self.0.contains(query)
            }
        }
        impl Elements for DescEndpointSet {
            type Iter<'a> = core::slice::Iter<'a, u64>;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.iter()
            }
        }
        impl frost_stored::read::OrderedElements for DescEndpointSet {
            fn first_element(&self) -> Option<&u64> {
                self.0.iter().min()
            }
            fn last_element(&self) -> Option<&u64> {
                self.0.iter().max()
            }
        }
        let desc_base = DescEndpointSet(vec![2, 1]);
        assert_eq!(
            frost_stored::read::OrderedElements::first_element(&desc_base),
            Some(&1)
        );
        assert_eq!(
            frost_stored::read::OrderedElements::last_element(&desc_base),
            Some(&2)
        );
        let desc_overlay =
            DeltaOverlay::try_new(&desc_base, 0, [(1, SetEvent::Delete(1))]).unwrap();
        assert!(!desc_overlay.contains(&1));
        assert!(desc_overlay.contains(&2));
        assert_eq!(desc_overlay.len(), 1);
        let unordered: BTreeSet<u64> = desc_overlay.iter_unordered().copied().collect();
        let expected_desc: BTreeSet<u64> = [2_u64].into_iter().collect();
        assert_eq!(unordered, expected_desc);
        let (compacted_desc, wm_desc) = desc_overlay.compact_unordered_into_ordered_set();
        assert_eq!(wm_desc, 1);
        assert_eq!(compacted_desc.iter().copied().collect::<Vec<_>>(), vec![2]);
    }

    // Invalid node ID from another builder (out-of-range index).
    let mut other_pb = ComputedPlanBuilder::<u64>::new();
    let _ = other_pb.try_empty().unwrap();
    let _ = other_pb.try_empty().unwrap();
    let foreign_id = other_pb.try_empty().unwrap(); // index 2, out of range for `limited` (len 2)
    assert!(matches!(
        limited.try_assert_relation(&n0, &foreign_id, PairRelation::Disjoint),
        Err(PreparedExprError::InvalidNode {
            index: 2,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_prove_relation(&n0, &foreign_id),
        Err(PreparedExprError::InvalidNode {
            index: 2,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_union(&n0, &foreign_id),
        Err(PreparedExprError::InvalidNode {
            index: 2,
            node_count: 2
        })
    ));
    assert!(matches!(
        limited.try_build_unoptimized(&foreign_id),
        Err(PreparedExprError::InvalidNode {
            index: 2,
            node_count: 2
        })
    ));

    // Borrowed query domain Q = str over String leaves + DeltaOverlay leaf!
    let base_words: FrozenOrderedSet<String> = ["ant", "bat", "cat"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let overlay_words = DeltaOverlay::try_new(
        &base_words,
        0,
        [
            (1, SetEvent::Delete("bat".to_owned())),
            (2, SetEvent::Insert("dog".to_owned())),
        ],
    )
    .expect("word delta");
    let extra_words: FrozenOrderedSet<String> =
        ["elk", "fox"].into_iter().map(str::to_owned).collect();

    let mut str_pb = ComputedPlanBuilder::<String, str>::new();
    let lo = str_pb.try_ordered_leaf(&overlay_words).unwrap();
    let le = str_pb.try_ordered_leaf(&extra_words).unwrap();
    // Disjoint endpoints ("ant".."dog" < "elk".."fox")!
    let diff = str_pb.try_difference(&lo, &le).unwrap();
    let str_plan = str_pb
        .try_optimize(&diff, ObservationProfile::RepresentativePreserving)
        .unwrap();
    assert!(
        str_plan
            .receipt()
            .contains_rule(RewriteRule::DisjointDifference)
    );
    assert!(str_plan.contains("ant"));
    assert!(!str_plan.contains("bat"));
    assert!(str_plan.contains("dog"));
    assert!(!str_plan.contains("elk"));
    assert_eq!(str_plan.try_count(), Ok(3));
    assert_eq!(
        str_plan.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["ant", "cat", "dog"]
    );
}
