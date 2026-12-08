//! `BIMAP-CLOSED`, `BIMAP-IDENTITY`, and `BIMAP-PARTIAL` from
//! `docs/design/algebra/bimaps.md`, over every relation on three-by-three keys.

use super::common::Key3;
use exhaust::Exhaust;
use std::collections::{BTreeMap, BTreeSet};

const N: u32 = 3;

fn pairs(r: u32) -> impl Iterator<Item = (u32, u32)> {
    (0..N * N)
        .filter(move |i| r & (1 << i) != 0)
        .map(|i| (i / N, i % N))
}

fn relation(pairs: impl IntoIterator<Item = (u32, u32)>) -> u32 {
    pairs.into_iter().map(|(a, b)| 1 << (a * N + b)).sum()
}

/// Both projections unique, or only the left one.
fn valid_with(r: u32, check_right: bool) -> bool {
    let all: Vec<_> = pairs(r).collect();
    let unique = |side: fn(&(u32, u32)) -> u32| {
        let mut seen: Vec<u32> = all.iter().map(side).collect();
        seen.sort_unstable();
        seen.windows(2).all(|w| w[0] != w[1])
    };
    unique(|p| p.0) && (!check_right || unique(|p| p.1))
}

fn valid(r: u32) -> bool {
    valid_with(r, true)
}

fn inverse(r: u32) -> u32 {
    relation(pairs(r).map(|(a, b)| (b, a)))
}

fn compose(r: u32, s: u32) -> u32 {
    relation(
        pairs(r).flat_map(|(a, b)| pairs(s).filter(move |p| p.0 == b).map(move |(_, c)| (a, c))),
    )
}

fn checked_union(r: Option<u32>, s: Option<u32>) -> Option<u32> {
    r.zip(s).map(|(r, s)| r | s).filter(|&u| valid(u))
}

/// Every partial bijection, enumerated by `exhaust` as a partial function
/// whose values are distinct, independently of `valid`.
fn bimaps() -> Vec<u32> {
    BTreeMap::<Key3, Key3>::exhaust()
        .filter(|map| map.values().collect::<BTreeSet<_>>().len() == map.len())
        .map(|map| relation(map.into_iter().map(|(a, b)| (a.index(), b.index()))))
        .collect()
}

/// `valid` admits exactly the relations `exhaust` enumerates as partial bijections.
#[test]
fn validity_agrees_with_an_independent_enumeration() {
    let by_validity: BTreeSet<u32> = (0..1 << (N * N)).filter(|&r| valid(r)).collect();
    let enumerated: BTreeSet<u32> = bimaps().into_iter().collect();
    assert_eq!(BTreeMap::<Key3, Key3>::exhaust().count(), 64);
    assert_eq!(enumerated.len(), 34);
    assert_eq!(by_validity, enumerated);
}

/// Closure, inverses, and local identities over all 34 partial bijections.
#[test]
fn partial_bijections_are_closed_under_the_listed_operations() {
    let all = bimaps();
    assert_eq!(all.len(), 34);
    for &r in &all {
        assert_eq!(inverse(inverse(r)), r);
        let domain = relation(pairs(r).map(|(a, _)| (a, a)));
        let range = relation(pairs(r).map(|(_, b)| (b, b)));
        assert_eq!(compose(r, inverse(r)), domain);
        assert_eq!(compose(inverse(r), r), range);
        for keys in 0..1 << N {
            assert!(valid(relation(
                pairs(r).filter(|(a, _)| keys & (1 << a) != 0)
            )));
            assert!(valid(relation(
                pairs(r).filter(|(_, b)| keys & (1 << b) != 0)
            )));
        }
        for &s in &all {
            assert!(valid(r & s) && valid(r & !s) && valid(compose(r, s)));
            assert_eq!(inverse(compose(r, s)), compose(inverse(s), inverse(r)));
            for &t in &all {
                assert_eq!(compose(compose(r, s), t), compose(r, compose(s, t)));
            }
        }
    }
}

/// `BIMAP-PARTIAL`: checked union succeeds in either grouping exactly when the
/// three-way union is a partial bijection.
#[test]
fn checked_union_succeeds_exactly_when_the_whole_union_is_valid() {
    let all = bimaps();
    for &r in &all {
        for &s in &all {
            for &t in &all {
                let expected = Some(r | s | t).filter(|&u| valid(u));
                assert_eq!(
                    checked_union(checked_union(Some(r), Some(s)), Some(t)),
                    expected
                );
                assert_eq!(
                    checked_union(Some(r), checked_union(Some(s), Some(t))),
                    expected
                );
            }
        }
    }
}

/// Wrong definitions fail: left-only validity admits too many relations, and
/// a union that never reports a conflict accepts an invalid result.
#[test]
fn wrong_bimap_definitions_are_rejected() {
    assert_ne!(
        (0..1 << (N * N)).filter(|&r| valid_with(r, false)).count(),
        34
    );
    let never_conflicts = |r: u32, s: u32| r | s;
    let (r, s) = (relation([(0, 0)]), relation([(0, 1)]));
    assert!(!valid(never_conflicts(r, s)));
    assert_eq!(checked_union(Some(r), Some(s)), None);
}

/// Union is not closed, checked XOR is not associative even for definedness,
/// and pair difference is not difference by left key.
#[test]
fn bimap_counterexamples_are_real() {
    let left_conflict = relation([(0, 0), (0, 1)]);
    let right_conflict = relation([(0, 0), (1, 0)]);
    assert!(!valid(left_conflict) && !valid(right_conflict));

    let checked_xor =
        |r: Option<u32>, s: Option<u32>| r.zip(s).map(|(r, s)| r ^ s).filter(|&x| valid(x));
    let (r, s) = (Some(relation([(0, 0)])), Some(relation([(0, 1)])));
    assert_eq!(checked_xor(checked_xor(r, s), s), None);
    assert_eq!(checked_xor(r, checked_xor(s, s)), r);

    let (r, s) = (relation([(0, 0)]), relation([(0, 1)]));
    let by_left_key = relation(pairs(r).filter(|(a, _)| pairs(s).all(|(x, _)| x != *a)));
    assert_eq!((r & !s, by_left_key), (r, 0));
}

type Compatibility = fn(u32, u32) -> bool;

fn partial_identity(r: u32) -> bool {
    pairs(r).all(|(a, b)| a == b)
}

/// The chapter's relation: the union of the two is a partial bijection.
fn compatible(r: u32, s: u32) -> bool {
    valid(r | s)
}

/// The inverse-semigroup relation: both mixed products are partial identities.
fn algebraically_compatible(r: u32, s: u32) -> bool {
    partial_identity(compose(inverse(r), s)) && partial_identity(compose(r, inverse(s)))
}

/// Both mixed products are empty.
fn orthogonal(r: u32, s: u32) -> bool {
    compose(inverse(r), s) == 0 && compose(r, inverse(s)) == 0
}

/// Whether two definitions of compatibility agree on every pair.
fn compatibility_agrees(first: Compatibility, second: Compatibility) -> bool {
    let all = bimaps();
    all.iter()
        .all(|&r| all.iter().all(|&s| first(r, s) == second(r, s)))
}

/// `BIMAP-COMPAT`: the chapter's `compatible` is the inverse-semigroup
/// compatibility relation, and orthogonal means disjoint domains and ranges.
#[test]
fn compatibility_is_the_inverse_semigroup_relation() {
    assert!(compatibility_agrees(compatible, algebraically_compatible));
    let all = bimaps();
    let mut compatible_pairs = 0;
    for &r in &all {
        for &s in &all {
            compatible_pairs += usize::from(compatible(r, s));
            let disjoint_ends = pairs(r).all(|(a, b)| pairs(s).all(|(x, y)| a != x && b != y));
            assert_eq!(orthogonal(r, s), disjoint_ends);
            if orthogonal(r, s) {
                assert!(compatible(r, s));
                assert_eq!((r | s).count_ones(), r.count_ones() + s.count_ones());
            }
        }
    }
    assert!(0 < compatible_pairs && compatible_pairs < all.len() * all.len());
}

/// Wrong definitions fail: validity that checks the left side only, and
/// compatibility that tests one mixed product.
#[test]
fn wrong_compatibility_definitions_are_rejected() {
    let left_only: Compatibility = |r, s| valid_with(r | s, false);
    let one_product: Compatibility = |r, s| partial_identity(compose(inverse(r), s));
    assert!(!compatibility_agrees(left_only, algebraically_compatible));
    assert!(!compatibility_agrees(compatible, one_product));
}

/// `BIMAP-COMPAT`: a three-way union is a partial bijection exactly when the
/// operands are pairwise compatible, and composition distributes over a
/// compatible union on either side.
#[test]
fn pairwise_compatibility_decides_the_three_way_union() {
    let all = bimaps();
    for &r in &all {
        for &s in &all {
            for &t in &all {
                assert_eq!(
                    valid(r | s | t),
                    compatible(r, s) && compatible(r, t) && compatible(s, t)
                );
                if compatible(r, s) {
                    let union = r | s;
                    assert_eq!(compose(union, t), compose(r, t) | compose(s, t));
                    assert_eq!(compose(t, union), compose(t, r) | compose(t, s));
                    assert!(valid(compose(union, t)) && valid(compose(t, union)));
                }
            }
        }
    }
}

/// Compatibility is not transitive: `{(0,0)}` and `{(0,1)}` are each
/// compatible with the empty bijection and not with each other.
#[test]
fn compatibility_is_not_transitive() {
    let (r, s, t) = (relation([(0, 0)]), 0, relation([(0, 1)]));
    assert!(compatible(r, s) && compatible(s, t));
    assert!(!compatible(r, t));
}

use core::borrow::Borrow;
use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapEngine, BimapError, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect,
    BorrowedBimapSide, SidePlanCause, SidePlanError,
};

type SideLimit = Option<(u32, SidePlanCause)>;

#[derive(Clone, Debug)]
struct ModelSide {
    keys: Vec<u32>,
    limit: SideLimit,
}

impl sealed::BimapSideInspect for ModelSide {}
impl BimapSideInspect for ModelSide {
    type Key = u32;
    type KeyView<'a> = &'a u32;

    fn key_view_at(&self, pair: usize) -> &u32 {
        &self.keys[pair]
    }

    fn side_len(&self) -> usize {
        self.keys.len()
    }
}

impl sealed::BorrowedBimapSide<u32> for ModelSide {}
impl BorrowedBimapSide<u32> for ModelSide {
    fn pair_of(&self, query: &u32) -> Option<usize> {
        self.keys.iter().position(|key| key == query)
    }
}

impl sealed::BimapSideBuild<u32> for ModelSide {}
impl BimapSideBuild<u32> for ModelSide {
    type Config = SideLimit;
    type Plan = SideLimit;

    fn plan_from_keys<I>(
        limit: &Self::Config,
        items: &[I],
        key: impl Fn(&I) -> &u32,
    ) -> Result<Self::Plan, SidePlanError> {
        let mut first_positions = BTreeMap::new();
        for (second, item) in items.iter().enumerate() {
            let value = *key(item);
            if let Some((max, cause)) = *limit
                && value > max
            {
                return Err(SidePlanError::Invalid {
                    index: second,
                    cause,
                });
            }
            if let Some(first) = first_positions.insert(value, second) {
                return Err(SidePlanError::Duplicate { first, second });
            }
        }
        Ok(*limit)
    }

    fn commit(limit: Self::Plan, keys: Vec<u32>) -> Self {
        Self { keys, limit }
    }
}

impl sealed::BimapSideBuildUnion<u32> for ModelSide {}
impl BimapSideBuildUnion<u32> for ModelSide {
    fn plan_union<V: Borrow<u32>>(&self, items: &[V]) -> Result<Self::Plan, SidePlanError> {
        Self::plan_from_keys(&self.limit, items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = u32> {
        self.keys.into_iter()
    }
}

type ModelBimap = BimapEngine<ModelSide, ModelSide>;

fn observed_relation(bimap: &ModelBimap) -> u32 {
    relation(bimap.pair_views().map(|(&l, &r)| (l, r)))
}

#[test]
fn core_bimap_inverse_equality_and_owned_union_refine_relations() {
    for r in 0..1 << (N * N) {
        let built = ModelBimap::try_from_pairs(pairs(r).collect());
        assert_eq!(built.is_ok(), valid(r));
    }
    let all = bimaps();
    for &r in &all {
        let a = ModelBimap::try_from_pairs(pairs(r).collect()).unwrap();
        let mut reversed: Vec<_> = pairs(r).collect();
        reversed.reverse();
        let reordered = ModelBimap::try_from_pairs(reversed).unwrap();
        assert_eq!(a, reordered);
        let inv = a.clone().inverse();
        assert_eq!(observed_relation(&inv), inverse(r));
        assert_eq!(inv.inverse(), a);
        for &s in &all {
            let b = ModelBimap::try_from_pairs(pairs(s).collect()).unwrap();
            assert_eq!(a == b, r == s);
            let expected = checked_union(Some(r), Some(s));
            match a.clone().try_union_owned(b.clone()) {
                Ok(union) => assert_eq!(Some(observed_relation(&union)), expected),
                Err(rejection) => {
                    assert_eq!(expected, None);
                    assert_eq!(rejection.into_input(), (a.clone(), b));
                }
            }
        }
    }
}

#[test]
fn core_bimap_conflicts_report_first_witnesses_and_left_precedence() {
    let input = vec![(0, 0), (1, 0), (0, 2)];
    let rejection = ModelBimap::try_from_pairs(input.clone()).unwrap_err();
    assert_eq!(
        rejection.into_parts(),
        (
            input,
            BimapError::BothConflict {
                left: (0, 2),
                right: (0, 1)
            }
        )
    );

    let input = vec![(0, 1), (2, 3)];
    let left = Some((0, SidePlanCause::Domain));
    let right = Some((1, SidePlanCause::Codec));
    let wanted = BimapError::LeftInvalid {
        index: 1,
        cause: SidePlanCause::Domain,
    };
    let check = |observed| observed == wanted;
    // Wrong-definition control: plan the right side before the left side,
    // which reverses left-before-right error precedence when both sides fail.
    let plan_right_first = |l: &SideLimit, r: &SideLimit, pairs: &[(u32, u32)]| -> BimapError {
        if let Err(SidePlanError::Invalid { index, cause }) =
            ModelSide::plan_from_keys(r, pairs, |pair| &pair.1)
        {
            return BimapError::RightInvalid { index, cause };
        }
        match ModelSide::plan_from_keys(l, pairs, |pair| &pair.0) {
            Err(SidePlanError::Invalid { index, cause }) => {
                BimapError::LeftInvalid { index, cause }
            }
            _ => unreachable!("both sides reject the second pair"),
        }
    };
    let rejected = ModelBimap::try_from_pairs_with(&left, &right, input.clone()).unwrap_err();
    assert!(check(rejected.error));
    assert!(!check(plan_right_first(&left, &right, &input)));
    assert_eq!(rejected.into_input(), input);

    let left = ModelBimap::try_from_pairs_with(&left, &right, vec![(0, 1)]).unwrap();
    let right = ModelBimap::try_from_pairs(vec![(0, 1), (2, 3)]).unwrap();
    let rejected = left.clone().try_union_owned(right.clone()).unwrap_err();
    assert_eq!(
        rejected.error,
        BimapError::LeftInvalid {
            index: 2,
            cause: SidePlanCause::Domain
        }
    );
    assert_eq!(rejected.into_input(), (left, right));
}
