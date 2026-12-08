//! Differential fuzz oracles for Frost's ordered-family, integer-set, and encoded ranked profiles.
//!
//! The library target exposes deterministic bounded decoders and typed oracle
//! entry points so `make fuzz-check` replays seed corpora, synthetic byte
//! sweeps, and direct typed edge cases under the pinned stable Rust 1.99.1
//! compiler, while `make fuzz-smoke` drives the binary targets under
//! `cargo-fuzz` / `libFuzzer` on the diagnostic nightly toolchain.

#![forbid(unsafe_code)]

pub mod succinct_elias_fano;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

use arbitrary::{Arbitrary, Result as ArbitraryResult, Unstructured};
use frost::TryFreezeWith;
use std::cell::Cell;
use std::rc::Rc;

use frost::BagCountOverflow;
use frost::bimap::{BimapEngine, BimapError};
use frost::domain::{Domain, WordCodec};
use frost::family::{
    FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet, MutableOrderedMap,
    MutableOrderedSet, OrderedBimapSide,
};
use frost::integer::{
    EncodedBimapSide, FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet,
    FrozenIntSetMultimap, IntBagBuildError, IntBagCountRepr, IntRankRepr, IntRankedKeys,
    IntRankedPolicy, IntSetError, IntSetPolicy, IntSetRepr,
};

/// Maximum number of elements decoded per operand to bound allocation during
/// fuzzing before collection construction begins.
pub const MAX_ITEMS: usize = 64;

/// A key whose logical equivalence and ordering depend only on `id`, while
/// `representative` remains observable to verify first-key and left-side
/// representative retention.
#[derive(Arbitrary, Clone, Copy, Debug)]
pub struct RepKey {
    pub id: i16,
    pub representative: u8,
}

impl PartialEq for RepKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RepKey {}

impl PartialOrd for RepKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RepKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id.cmp(&other.id)
    }
}

impl Hash for RepKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

#[derive(Clone, Debug)]
pub struct OrderedAlgebraCase {
    pub left: Vec<RepKey>,
    pub right: Vec<RepKey>,
    pub prefix_consumption: u8,
}

impl<'a> Arbitrary<'a> for OrderedAlgebraCase {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbitraryResult<Self> {
        if u.is_empty() {
            return Ok(Self {
                left: Vec::new(),
                right: Vec::new(),
                prefix_consumption: 0,
            });
        }
        let left_req = usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1);
        let right_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1)
        };
        let prefix_consumption = if u.is_empty() {
            0
        } else {
            u.arbitrary::<u8>()?
        };

        let available_keys = u.len() / 3;
        let (left_cap, right_cap) = balance_capacities(left_req, right_req, available_keys);

        let mut left = Vec::with_capacity(left_cap);
        for _ in 0..left_cap {
            if u.len() < 3 {
                break;
            }
            let lo = u.arbitrary::<u8>()?;
            let hi = u.arbitrary::<u8>()?;
            let rep = u.arbitrary::<u8>()?;
            left.push(RepKey {
                id: i16::from_le_bytes([lo, hi]),
                representative: rep,
            });
        }

        let mut right = Vec::with_capacity(right_cap);
        for _ in 0..right_cap {
            if u.len() < 3 {
                break;
            }
            let lo = u.arbitrary::<u8>()?;
            let hi = u.arbitrary::<u8>()?;
            let rep = u.arbitrary::<u8>()?;
            right.push(RepKey {
                id: i16::from_le_bytes([lo, hi]),
                representative: rep,
            });
        }

        Ok(Self {
            left,
            right,
            prefix_consumption,
        })
    }
}

fn balance_capacities(left_req: usize, right_req: usize, available: usize) -> (usize, usize) {
    let left_req = left_req.min(MAX_ITEMS);
    let right_req = right_req.min(MAX_ITEMS);
    if left_req + right_req <= available {
        return (left_req, right_req);
    }
    if available == 0 {
        return (0, 0);
    }
    if right_req == 0 {
        return (left_req.min(available), 0);
    }
    if left_req == 0 {
        return (0, right_req.min(available));
    }
    let half = available.div_ceil(2);
    let left_cap = left_req.min(half).min(MAX_ITEMS);
    let right_cap = right_req
        .min(available.saturating_sub(left_cap))
        .min(MAX_ITEMS);
    (left_cap, right_cap)
}

fn canonical_first_rep(items: &[RepKey]) -> BTreeMap<i16, u8> {
    let mut oracle = BTreeMap::new();
    for item in items.iter().take(MAX_ITEMS) {
        oracle.entry(item.id).or_insert(item.representative);
    }
    oracle
}

/// Decodes a bounded `OrderedAlgebraCase` from raw fuzz bytes.
pub fn decode_ordered_case(bytes: &[u8]) -> Option<OrderedAlgebraCase> {
    let mut unstructured = Unstructured::new(bytes);
    OrderedAlgebraCase::arbitrary(&mut unstructured).ok()
}

/// Differential oracle for `MutableOrderedSet`, `FrozenOrderedSet`, and
/// `MutableOrderedMap` / `FrozenOrderedMap`:
/// - First equivalent representative wins during construction.
/// - Last value wins during map construction without replacing the stored key.
/// - Left representative wins in `union` and `intersection`.
/// - Scalar counts (`union_len`, `intersection_len`, `difference_len`,
///   `symmetric_difference_len`), predicates (`is_subset`, `is_superset`,
///   `is_disjoint`) against an independent `BTreeSet` oracle, and
///   partial-iterator `count`/`fold` match the oracle.
pub fn check_ordered_set_algebra(bytes: &[u8]) {
    if let Some(case) = decode_ordered_case(bytes) {
        run_ordered_case(&case);
    }
}

pub fn run_ordered_case(case: &OrderedAlgebraCase) {
    let left_items: &[RepKey] = &case.left[..case.left.len().min(MAX_ITEMS)];
    let right_items: &[RepKey] = &case.right[..case.right.len().min(MAX_ITEMS)];

    let left_oracle = canonical_first_rep(left_items);
    let right_oracle = canonical_first_rep(right_items);
    let left_ids: BTreeSet<i16> = left_oracle.keys().copied().collect();
    let right_ids: BTreeSet<i16> = right_oracle.keys().copied().collect();

    let left_mutable: MutableOrderedSet<RepKey> = left_items.iter().copied().collect();
    let left_frozen: FrozenOrderedSet<RepKey> = left_items.iter().copied().collect();
    let right_frozen: FrozenOrderedSet<RepKey> = right_items.iter().copied().collect();

    let expected_left: Vec<(i16, u8)> = left_oracle.iter().map(|(&id, &rep)| (id, rep)).collect();
    assert_eq!(
        left_mutable
            .iter()
            .map(|k| (k.id, k.representative))
            .collect::<Vec<_>>(),
        expected_left
    );
    assert_eq!(
        left_frozen
            .iter()
            .map(|k| (k.id, k.representative))
            .collect::<Vec<_>>(),
        expected_left
    );

    // Map construction: first key representative + last value wins.
    let mut map_oracle: BTreeMap<i16, (u8, usize)> = BTreeMap::new();
    for (idx, item) in left_items.iter().copied().enumerate() {
        map_oracle
            .entry(item.id)
            .and_modify(|entry| entry.1 = idx)
            .or_insert((item.representative, idx));
    }
    let map_mutable: MutableOrderedMap<RepKey, usize> = left_items
        .iter()
        .copied()
        .enumerate()
        .map(|(idx, k)| (k, idx))
        .collect();
    let map_frozen: FrozenOrderedMap<RepKey, usize> = left_items
        .iter()
        .copied()
        .enumerate()
        .map(|(idx, k)| (k, idx))
        .collect();
    let expected_map: Vec<(i16, u8, usize)> = map_oracle
        .iter()
        .map(|(&id, &(rep, val))| (id, rep, val))
        .collect();
    assert_eq!(
        map_mutable
            .iter()
            .map(|(k, &v)| (k.id, k.representative, v))
            .collect::<Vec<_>>(),
        expected_map
    );
    assert_eq!(
        map_frozen
            .iter()
            .map(|(k, &v)| (k.id, k.representative, v))
            .collect::<Vec<_>>(),
        expected_map
    );

    // Set algebra with left-representative retention.
    let mut expected_union = left_oracle.clone();
    for (&id, &rep) in &right_oracle {
        expected_union.entry(id).or_insert(rep);
    }
    let expected_intersection: Vec<(i16, u8)> = left_oracle
        .iter()
        .filter(|(id, _)| right_oracle.contains_key(id))
        .map(|(&id, &rep)| (id, rep))
        .collect();
    let expected_difference: Vec<(i16, u8)> = left_oracle
        .iter()
        .filter(|(id, _)| !right_oracle.contains_key(id))
        .map(|(&id, &rep)| (id, rep))
        .collect();
    let mut expected_sym_diff = BTreeMap::new();
    for (&id, &rep) in &left_oracle {
        if !right_oracle.contains_key(&id) {
            expected_sym_diff.insert(id, rep);
        }
    }
    for (&id, &rep) in &right_oracle {
        if !left_oracle.contains_key(&id) {
            expected_sym_diff.insert(id, rep);
        }
    }

    let actual_union: Vec<(i16, u8)> = left_frozen
        .union(&right_frozen)
        .map(|k| (k.id, k.representative))
        .collect();
    let actual_intersection: Vec<(i16, u8)> = left_frozen
        .intersection(&right_frozen)
        .map(|k| (k.id, k.representative))
        .collect();
    let actual_difference: Vec<(i16, u8)> = left_frozen
        .difference(&right_frozen)
        .map(|k| (k.id, k.representative))
        .collect();
    let actual_sym_diff: Vec<(i16, u8)> = left_frozen
        .symmetric_difference(&right_frozen)
        .map(|k| (k.id, k.representative))
        .collect();

    assert_eq!(
        actual_union,
        expected_union
            .iter()
            .map(|(&id, &rep)| (id, rep))
            .collect::<Vec<_>>()
    );
    assert_eq!(actual_intersection, expected_intersection);
    assert_eq!(actual_difference, expected_difference);
    assert_eq!(
        actual_sym_diff,
        expected_sym_diff
            .iter()
            .map(|(&id, &rep)| (id, rep))
            .collect::<Vec<_>>()
    );

    assert_eq!(left_frozen.union_len(&right_frozen), expected_union.len());
    assert_eq!(
        left_frozen.intersection_len(&right_frozen),
        expected_intersection.len()
    );
    assert_eq!(
        left_frozen.difference_len(&right_frozen),
        expected_difference.len()
    );
    assert_eq!(
        left_frozen.symmetric_difference_len(&right_frozen),
        expected_sym_diff.len()
    );

    // Independent BTreeSet oracle for subset/superset/disjoint predicates.
    assert_eq!(
        left_frozen.is_subset(&right_frozen),
        left_ids.is_subset(&right_ids)
    );
    assert_eq!(
        left_frozen.is_superset(&right_frozen),
        left_ids.is_superset(&right_ids)
    );
    assert_eq!(
        left_frozen.is_disjoint(&right_frozen),
        left_ids.is_disjoint(&right_ids)
    );

    // Partial iterator consumption + remaining count and fold verification.
    let prefix = usize::from(case.prefix_consumption) % (actual_union.len() + 1);
    let mut union_iter = left_frozen.union(&right_frozen);
    for expected in actual_union.iter().take(prefix) {
        let item = union_iter.next().expect("prefix within union length");
        assert_eq!((item.id, item.representative), *expected);
    }
    let (lower, upper) = union_iter.size_hint();
    let remaining_expected = actual_union.len() - prefix;
    assert!(lower <= remaining_expected);
    assert!(upper.is_none_or(|up| remaining_expected <= up));
    assert_eq!(union_iter.count(), remaining_expected);

    let mut fold_iter = left_frozen.union(&right_frozen);
    for _ in 0..prefix {
        let _ = fold_iter.next();
    }
    let folded_tail: Vec<(i16, u8)> = fold_iter.fold(Vec::new(), |mut acc, k| {
        acc.push((k.id, k.representative));
        acc
    });
    assert_eq!(&folded_tail[..], &actual_union[prefix..]);
}

#[derive(Arbitrary, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicySelector {
    Auto,
    Sorted,
    Dense,
    Roaring,
    Chunked,
}

impl PolicySelector {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Sorted,
        Self::Dense,
        Self::Roaring,
        Self::Chunked,
    ];

    pub fn from_byte(byte: u8) -> Self {
        Self::ALL[usize::from(byte) % Self::ALL.len()]
    }

    pub const fn expected_forced_repr(self) -> Option<IntSetRepr> {
        match self {
            Self::Auto => None,
            Self::Sorted => Some(IntSetRepr::Sorted),
            Self::Dense => Some(IntSetRepr::Dense),
            Self::Roaring => Some(IntSetRepr::Roaring),
            Self::Chunked => Some(IntSetRepr::Chunked),
        }
    }

    pub fn to_policy(self, dense_budget: u16, roaring_partitions: u8) -> IntSetPolicy {
        let base = match self {
            Self::Auto => IntSetPolicy::auto(),
            Self::Sorted => IntSetPolicy::sorted(),
            Self::Dense => IntSetPolicy::dense(),
            Self::Roaring => IntSetPolicy::roaring(),
            Self::Chunked => IntSetPolicy::chunked(),
        };
        let bytes = usize::from(dense_budget).max(64);
        let partitions = usize::from(roaring_partitions).max(1);
        base.with_dense_budget(bytes)
            .with_roaring_partition_limit(partitions)
    }
}

#[derive(Clone, Debug)]
pub struct IntegerAlgebraCase {
    pub left: Vec<i16>,
    pub right: Vec<i16>,
    pub left_policy: PolicySelector,
    pub right_policy: PolicySelector,
    pub out_policy: PolicySelector,
    pub dense_budget: u16,
    pub roaring_partitions: u8,
}

impl<'a> Arbitrary<'a> for IntegerAlgebraCase {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbitraryResult<Self> {
        if u.is_empty() {
            return Ok(Self {
                left: Vec::new(),
                right: Vec::new(),
                left_policy: PolicySelector::Auto,
                right_policy: PolicySelector::Auto,
                out_policy: PolicySelector::Auto,
                dense_budget: 256,
                roaring_partitions: 4,
            });
        }
        let left_req = usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1);
        let right_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1)
        };
        let left_policy = PolicySelector::from_byte(if u.is_empty() {
            0
        } else {
            u.arbitrary::<u8>()?
        });
        let right_policy = PolicySelector::from_byte(if u.is_empty() {
            0
        } else {
            u.arbitrary::<u8>()?
        });
        let out_policy = PolicySelector::from_byte(if u.is_empty() {
            0
        } else {
            u.arbitrary::<u8>()?
        });
        let dense_budget = if u.len() >= 2 {
            u16::from_le_bytes([u.arbitrary::<u8>()?, u.arbitrary::<u8>()?])
        } else {
            256
        };
        let roaring_partitions = if u.is_empty() {
            4
        } else {
            u.arbitrary::<u8>()?
        };

        let available_items = u.len() / 2;
        let (left_cap, right_cap) = balance_capacities(left_req, right_req, available_items);

        let mut left = Vec::with_capacity(left_cap);
        for _ in 0..left_cap {
            if u.len() < 2 {
                break;
            }
            let lo = u.arbitrary::<u8>()?;
            let hi = u.arbitrary::<u8>()?;
            left.push(i16::from_le_bytes([lo, hi]));
        }

        let mut right = Vec::with_capacity(right_cap);
        for _ in 0..right_cap {
            if u.len() < 2 {
                break;
            }
            let lo = u.arbitrary::<u8>()?;
            let hi = u.arbitrary::<u8>()?;
            right.push(i16::from_le_bytes([lo, hi]));
        }

        Ok(Self {
            left,
            right,
            left_policy,
            right_policy,
            out_policy,
            dense_budget,
            roaring_partitions,
        })
    }
}

/// Decodes a bounded `IntegerAlgebraCase` from raw fuzz bytes.
pub fn decode_integer_case(bytes: &[u8]) -> Option<IntegerAlgebraCase> {
    let mut unstructured = Unstructured::new(bytes);
    IntegerAlgebraCase::arbitrary(&mut unstructured).ok()
}

/// Differential oracle for `FrozenIntSet<i32>` across all five `IntSetPolicy`
/// modes (`Auto` plus four explicit candidates: `Sorted`, `Dense`, `Roaring`,
/// `Chunked`), verifying:
/// - Materialized union, intersection, difference, and symmetric difference.
/// - Scalar cardinality kernels (`union_len`, `intersection_len`,
///   `difference_len`, `symmetric_difference_len`).
/// - Independent `BTreeSet` predicate equivalence (`is_subset`, `is_superset`,
///   `is_disjoint`) and iterator `fold` equivalence.
/// - Representation-independent equality and canonical `Hash` event streams.
pub fn check_integer_set_algebra(bytes: &[u8]) {
    if let Some(case) = decode_integer_case(bytes) {
        run_integer_case(&case);
    }
}

pub fn run_integer_case(case: &IntegerAlgebraCase) {
    let left_vec: Vec<i32> = case
        .left
        .iter()
        .take(MAX_ITEMS)
        .copied()
        .map(i32::from)
        .collect();
    let right_vec: Vec<i32> = case
        .right
        .iter()
        .take(MAX_ITEMS)
        .copied()
        .map(i32::from)
        .collect();

    let left_oracle: BTreeSet<i32> = left_vec.iter().copied().collect();
    let right_oracle: BTreeSet<i32> = right_vec.iter().copied().collect();

    let left_pol = case
        .left_policy
        .to_policy(case.dense_budget, case.roaring_partitions);
    let right_pol = case
        .right_policy
        .to_policy(case.dense_budget, case.roaring_partitions);
    let out_pol = case
        .out_policy
        .to_policy(case.dense_budget, case.roaring_partitions);

    let left = match left_vec.clone().try_freeze_with(left_pol) {
        Ok(set) => {
            assert_construction_repr(&set, case.left_policy);
            set
        }
        Err(rejected) => {
            assert_eq!(rejected.input, left_vec);
            rejected
                .input
                .try_freeze_with(IntSetPolicy::sorted())
                .expect("sorted policy always accepts valid i32 keys")
        }
    };
    let right = match right_vec.clone().try_freeze_with(right_pol) {
        Ok(set) => {
            assert_construction_repr(&set, case.right_policy);
            set
        }
        Err(rejected) => {
            assert_eq!(rejected.input, right_vec);
            rejected
                .input
                .try_freeze_with(IntSetPolicy::sorted())
                .expect("sorted policy always accepts valid i32 keys")
        }
    };

    verify_integer_algebra(&left, &right, &left_oracle, &right_oracle);

    if let Ok(forced_union) = left.union_with_policy(&right, out_pol) {
        assert_output_policy_repr(&forced_union, case.out_policy, &left, &right);
        let expected_union: Vec<i32> = left_oracle.union(&right_oracle).copied().collect();
        let sorted_reference = FrozenIntSet::try_from_iter(expected_union, IntSetPolicy::sorted())
            .expect("sorted reference succeeds");
        assert_eq!(forced_union, sorted_reference);
        assert_eq!(hash_events(&forced_union), hash_events(&sorted_reference));
    }
}

/// Strict oracle for inputs whose span and partition count are known to be
/// eligible under all five `IntSetPolicy` modes (`Auto`, `Sorted`, `Dense`,
/// `Roaring`, `Chunked`). Rejects any fallback to `Sorted` on construction or
/// `*_with_policy` output and verifies that forced policies produce their
/// exact requested `IntSetRepr`.
pub fn run_integer_case_strict(case: &IntegerAlgebraCase) {
    let left_vec: Vec<i32> = case
        .left
        .iter()
        .take(MAX_ITEMS)
        .copied()
        .map(i32::from)
        .collect();
    let right_vec: Vec<i32> = case
        .right
        .iter()
        .take(MAX_ITEMS)
        .copied()
        .map(i32::from)
        .collect();

    let left_oracle: BTreeSet<i32> = left_vec.iter().copied().collect();
    let right_oracle: BTreeSet<i32> = right_vec.iter().copied().collect();

    let left_pol = case
        .left_policy
        .to_policy(case.dense_budget, case.roaring_partitions);
    let right_pol = case
        .right_policy
        .to_policy(case.dense_budget, case.roaring_partitions);
    let out_pol = case
        .out_policy
        .to_policy(case.dense_budget, case.roaring_partitions);

    let left = left_vec
        .try_freeze_with(left_pol)
        .expect("strict eligible case must succeed under left_policy");
    let right = right_vec
        .try_freeze_with(right_pol)
        .expect("strict eligible case must succeed under right_policy");

    assert_construction_repr(&left, case.left_policy);
    assert_construction_repr(&right, case.right_policy);

    verify_integer_algebra(&left, &right, &left_oracle, &right_oracle);

    let expected_union: Vec<i32> = left_oracle.union(&right_oracle).copied().collect();
    let expected_intersection: Vec<i32> =
        left_oracle.intersection(&right_oracle).copied().collect();
    let expected_difference: Vec<i32> = left_oracle.difference(&right_oracle).copied().collect();
    let expected_sym_diff: Vec<i32> = left_oracle
        .symmetric_difference(&right_oracle)
        .copied()
        .collect();

    let forced_union = left
        .union_with_policy(&right, out_pol)
        .expect("strict eligible case must succeed under union_with_policy");
    let forced_intersection = left
        .intersection_with_policy(&right, out_pol)
        .expect("strict eligible case must succeed under intersection_with_policy");
    let forced_difference = left
        .difference_with_policy(&right, out_pol)
        .expect("strict eligible case must succeed under difference_with_policy");
    let forced_sym_diff = left
        .symmetric_difference_with_policy(&right, out_pol)
        .expect("strict eligible case must succeed under symmetric_difference_with_policy");

    assert_output_policy_repr(&forced_union, case.out_policy, &left, &right);
    assert_output_policy_repr(&forced_intersection, case.out_policy, &left, &right);
    assert_output_policy_repr(&forced_difference, case.out_policy, &left, &right);
    assert_output_policy_repr(&forced_sym_diff, case.out_policy, &left, &right);

    for (actual, expected) in [
        (&forced_union, expected_union),
        (&forced_intersection, expected_intersection),
        (&forced_difference, expected_difference),
        (&forced_sym_diff, expected_sym_diff),
    ] {
        let sorted_reference = FrozenIntSet::try_from_iter(expected, IntSetPolicy::sorted())
            .expect("sorted reference succeeds");
        assert_eq!(actual, &sorted_reference);
        assert_eq!(hash_events(actual), hash_events(&sorted_reference));
    }
}

fn assert_construction_repr(set: &FrozenIntSet<i32>, selector: PolicySelector) {
    if let Some(expected_repr) = selector.expected_forced_repr() {
        assert_eq!(set.representation(), expected_repr);
    } else if set.is_empty() {
        assert_eq!(set.representation(), IntSetRepr::Sorted);
    } else {
        assert_ne!(
            set.representation(),
            IntSetRepr::Chunked,
            "Auto construction never selects Chunked storage"
        );
    }
}

/// Checks the representation of an algebra result against its output policy.
///
/// A forced policy gives its own representation. Under `Auto`, an empty result
/// is `Sorted` unless it is an empty operand's storage: algebra reuses an
/// operand that equals the result and satisfies the output policy, whatever
/// representation that operand was built with.
fn assert_output_policy_repr(
    set: &FrozenIntSet<i32>,
    out_selector: PolicySelector,
    left: &FrozenIntSet<i32>,
    right: &FrozenIntSet<i32>,
) {
    if let Some(expected_repr) = out_selector.expected_forced_repr() {
        assert_eq!(set.representation(), expected_repr);
    } else if set.is_empty() {
        let reuses_empty_operand = [left, right]
            .into_iter()
            .any(|operand| operand.is_empty() && set.shares_storage_with(operand));
        if !reuses_empty_operand {
            assert_eq!(set.representation(), IntSetRepr::Sorted);
        }
    } else if left.representation() != IntSetRepr::Chunked
        && right.representation() != IntSetRepr::Chunked
    {
        assert_ne!(
            set.representation(),
            IntSetRepr::Chunked,
            "Auto output policy never promotes non-Chunked operands to Chunked"
        );
    }
}

fn verify_integer_algebra(
    left: &FrozenIntSet<i32>,
    right: &FrozenIntSet<i32>,
    left_oracle: &BTreeSet<i32>,
    right_oracle: &BTreeSet<i32>,
) {
    assert_eq!(
        left.iter().collect::<Vec<_>>(),
        left_oracle.iter().copied().collect::<Vec<_>>()
    );
    assert_eq!(
        right.iter().collect::<Vec<_>>(),
        right_oracle.iter().copied().collect::<Vec<_>>()
    );

    let expected_union: Vec<i32> = left_oracle.union(right_oracle).copied().collect();
    let expected_intersection: Vec<i32> = left_oracle.intersection(right_oracle).copied().collect();
    let expected_difference: Vec<i32> = left_oracle.difference(right_oracle).copied().collect();
    let expected_sym_diff: Vec<i32> = left_oracle
        .symmetric_difference(right_oracle)
        .copied()
        .collect();

    let union = left.union(right);
    let intersection = left.intersection(right);
    let difference = left.difference(right);
    let sym_diff = left.symmetric_difference(right);

    assert_eq!(union.iter().collect::<Vec<_>>(), expected_union);
    assert_eq!(
        union.iter().fold(Vec::new(), |mut acc, v| {
            acc.push(v);
            acc
        }),
        expected_union
    );
    assert_eq!(
        intersection.iter().collect::<Vec<_>>(),
        expected_intersection
    );
    assert_eq!(difference.iter().collect::<Vec<_>>(), expected_difference);
    assert_eq!(sym_diff.iter().collect::<Vec<_>>(), expected_sym_diff);

    assert_eq!(left.union_len(right) as usize, expected_union.len());
    assert_eq!(
        left.intersection_len(right) as usize,
        expected_intersection.len()
    );
    assert_eq!(
        left.difference_len(right) as usize,
        expected_difference.len()
    );
    assert_eq!(
        left.symmetric_difference_len(right) as usize,
        expected_sym_diff.len()
    );

    assert_eq!(left.is_subset(right), left_oracle.is_subset(right_oracle));
    assert_eq!(
        left.is_superset(right),
        left_oracle.is_superset(right_oracle)
    );
    assert_eq!(
        left.is_disjoint(right),
        left_oracle.is_disjoint(right_oracle)
    );
}

#[derive(Default)]
struct EventRecorder(Vec<(u8, u64)>);

impl Hasher for EventRecorder {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.push((0, bytes.len() as u64));
        for &byte in bytes {
            self.0.push((1, u64::from(byte)));
        }
    }

    fn write_u64(&mut self, i: u64) {
        self.0.push((8, i));
    }

    fn write_usize(&mut self, i: usize) {
        self.0.push((9, i as u64));
    }
}

fn hash_events<T: Hash>(value: &T) -> Vec<(u8, u64)> {
    let mut recorder = EventRecorder::default();
    value.hash(&mut recorder);
    recorder.0
}

/// Maximum items per ranked collection operand in `EncodedRankedCase`.
pub const MAX_RANKED_ITEMS: usize = 32;

/// Maximum explicit probe words decoded per `EncodedRankedCase` before
/// padding across the 64-slot `RANK_BATCH` stack-block seam.
pub const MAX_RANKED_PROBES: usize = 80;

/// Generous dense window cap used for unconstrained four-layout parity checks so
/// single-chunk and multi-superblock windows build `DenseSuperblocks` without
/// multi-megabyte allocations during coverage-guided fuzzing.
const PARITY_DENSE_BUDGET: usize = 16_384;

/// Canonical boundary words across `0..=u64::MAX`: bit, word, superblock,
/// container, 32-bit partition, and top-of-universe edges.
pub const BOUNDARY_WORDS: [u64; 16] = [
    0,
    1,
    63,
    64,
    65,
    511,
    512,
    513,
    4095,
    4096,
    65_535,
    65_536,
    u32::MAX as u64,
    (u32::MAX as u64) + 1,
    u64::MAX - 1,
    u64::MAX,
];

/// Layout selector for `IntRankedPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RankedPolicySelector {
    Auto,
    Sorted,
    Dense,
    Chunked,
}

impl RankedPolicySelector {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Sorted, Self::Dense, Self::Chunked];
    pub const FORCED: [Self; 3] = [Self::Sorted, Self::Dense, Self::Chunked];

    pub const fn from_byte(byte: u8) -> Self {
        match byte & 0x03 {
            0 => Self::Auto,
            1 => Self::Sorted,
            2 => Self::Dense,
            _ => Self::Chunked,
        }
    }

    pub const fn to_policy(self, dense_budget: usize, total_budget: usize) -> IntRankedPolicy {
        let base = match self {
            Self::Auto => IntRankedPolicy::auto(),
            Self::Sorted => IntRankedPolicy::sorted(),
            Self::Dense => IntRankedPolicy::dense(),
            Self::Chunked => IntRankedPolicy::chunked(),
        };
        base.with_dense_budget(dense_budget)
            .with_total_budget(total_budget)
    }

    pub const fn expected_rank_repr(self) -> Option<IntRankRepr> {
        match self {
            Self::Auto => None,
            Self::Sorted => Some(IntRankRepr::SortedZeroCost),
            Self::Dense => Some(IntRankRepr::DenseSuperblocks),
            Self::Chunked => Some(IntRankRepr::ChunkedDirectory),
        }
    }
}

/// Bounded structured fuzz input exercising `FrozenIntMap`, `FrozenIntBag`,
/// `FrozenIntMultimap`, `FrozenIntSetMultimap`, and `EncodedBimapSide`.
#[derive(Clone, Debug)]
pub struct EncodedRankedCase {
    pub map_entries: Vec<(u64, i16)>,
    pub bag_left: Vec<(u64, u64)>,
    pub bag_right: Vec<(u64, u64)>,
    pub seq_multimap_entries: Vec<(u64, i16)>,
    pub rel_left: Vec<(u64, u64)>,
    pub rel_right: Vec<(u64, u64)>,
    pub bimap_left: Vec<(u64, u64)>,
    pub bimap_right: Vec<(u64, u64)>,
    pub probes: Vec<u64>,
    pub primary_policy: RankedPolicySelector,
    pub secondary_policy: RankedPolicySelector,
    pub dense_budget: usize,
    pub total_budget: usize,
}

impl Default for EncodedRankedCase {
    fn default() -> Self {
        Self {
            map_entries: Vec::new(),
            bag_left: Vec::new(),
            bag_right: Vec::new(),
            seq_multimap_entries: Vec::new(),
            rel_left: Vec::new(),
            rel_right: Vec::new(),
            bimap_left: Vec::new(),
            bimap_right: Vec::new(),
            probes: Vec::new(),
            primary_policy: RankedPolicySelector::Auto,
            secondary_policy: RankedPolicySelector::Sorted,
            dense_budget: 4096,
            total_budget: usize::MAX,
        }
    }
}

fn read_opt_u8(u: &mut Unstructured<'_>) -> ArbitraryResult<u8> {
    if u.is_empty() {
        Ok(0)
    } else {
        u.arbitrary::<u8>()
    }
}

fn take_fixed<const N: usize>(u: &mut Unstructured<'_>) -> ArbitraryResult<Option<[u8; N]>> {
    if u.len() < N {
        return Ok(None);
    }
    let mut buf = [0_u8; N];
    for slot in &mut buf {
        *slot = u.arbitrary::<u8>()?;
    }
    Ok(Some(buf))
}

fn decode_ranked_word(key_cluster: u8, tag: u8, payload: u16) -> u64 {
    let mode = if key_cluster == 0 {
        tag & 0x07
    } else {
        key_cluster & 0x07
    };
    match mode {
        0 => u64::from(payload & 0x7F),
        1 => u64::from(payload & 0x07FF),
        2 => 65_400 + u64::from(payload % 301),
        3 => (u64::from(u32::MAX) - 128) + u64::from(payload & 0x01FF),
        4 => u64::MAX - u64::from(payload & 0x01FF),
        5 => (u64::from(payload) << 16) | u64::from(tag >> 3),
        6 => {
            (u64::from(payload) << 48)
                | (u64::from(payload.swap_bytes()) << 16)
                | u64::from(tag >> 3)
        }
        _ => BOUNDARY_WORDS[usize::from(payload) % BOUNDARY_WORDS.len()],
    }
}

fn decode_bag_count(tag: u8, payload: u16) -> u64 {
    match tag & 0x07 {
        0 => 0,
        1 => 1,
        2 => 2 + u64::from(payload % 256),
        3 => 65_530 + u64::from(payload % 16),
        4 => u64::from(u32::MAX) - 4 + u64::from(payload % 16),
        5 => (u64::MAX / 2) + u64::from(payload % 16),
        6 => u64::MAX - u64::from(payload % 8),
        _ => u64::from(payload),
    }
}

impl<'a> Arbitrary<'a> for EncodedRankedCase {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbitraryResult<Self> {
        if u.is_empty() {
            return Ok(Self::default());
        }
        let key_cluster = read_opt_u8(u)? & 0x07;
        let policy_byte = read_opt_u8(u)?;
        let primary_policy = RankedPolicySelector::from_byte(policy_byte & 0x03);
        let secondary_policy = RankedPolicySelector::from_byte((policy_byte >> 2) & 0x03);
        let budget_mode = (policy_byte >> 4) & 0x03;

        let raw_dense = u16::from_le_bytes([read_opt_u8(u)?, read_opt_u8(u)?]);
        let raw_total = u16::from_le_bytes([read_opt_u8(u)?, read_opt_u8(u)?]);
        let (dense_budget, total_budget) = match budget_mode {
            0 => (4096, usize::MAX),
            1 => (usize::from(raw_dense) % 4097, usize::MAX),
            2 => (usize::from(raw_dense) % 513, usize::from(raw_total)),
            _ => (usize::from(raw_dense) % 65, 64 + usize::from(raw_total) * 4),
        };

        let map_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let bag_l_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let bag_r_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let seq_mm_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let rel_l_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let rel_r_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let bm_l_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let bm_r_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_ITEMS + 1);
        let probes_req = usize::from(read_opt_u8(u)?) % (MAX_RANKED_PROBES + 1);

        let mut map_entries = Vec::with_capacity(map_req.min(u.len() / 5));
        for _ in 0..map_req {
            let Some([kt, klo, khi, vlo, vhi]) = take_fixed::<5>(u)? else {
                break;
            };
            let key = decode_ranked_word(key_cluster, kt, u16::from_le_bytes([klo, khi]));
            map_entries.push((key, i16::from_le_bytes([vlo, vhi])));
        }

        let mut bag_left = Vec::with_capacity(bag_l_req.min(u.len() / 6));
        for _ in 0..bag_l_req {
            let Some([kt, klo, khi, ct, clo, chi]) = take_fixed::<6>(u)? else {
                break;
            };
            let key = decode_ranked_word(key_cluster, kt, u16::from_le_bytes([klo, khi]));
            let count = decode_bag_count(ct, u16::from_le_bytes([clo, chi]));
            bag_left.push((key, count));
        }

        let mut bag_right = Vec::with_capacity(bag_r_req.min(u.len() / 6));
        for _ in 0..bag_r_req {
            let Some([kt, klo, khi, ct, clo, chi]) = take_fixed::<6>(u)? else {
                break;
            };
            let key = decode_ranked_word(key_cluster, kt, u16::from_le_bytes([klo, khi]));
            let count = decode_bag_count(ct, u16::from_le_bytes([clo, chi]));
            bag_right.push((key, count));
        }

        let mut seq_multimap_entries = Vec::with_capacity(seq_mm_req.min(u.len() / 5));
        for _ in 0..seq_mm_req {
            let Some([kt, klo, khi, vlo, vhi]) = take_fixed::<5>(u)? else {
                break;
            };
            let key = decode_ranked_word(key_cluster, kt, u16::from_le_bytes([klo, khi]));
            seq_multimap_entries.push((key, i16::from_le_bytes([vlo, vhi])));
        }

        let mut rel_left = Vec::with_capacity(rel_l_req.min(u.len() / 6));
        for _ in 0..rel_l_req {
            let Some([kt, klo, khi, vt, vlo, vhi]) = take_fixed::<6>(u)? else {
                break;
            };
            let key = decode_ranked_word(key_cluster, kt, u16::from_le_bytes([klo, khi]));
            let val = decode_ranked_word(key_cluster, vt, u16::from_le_bytes([vlo, vhi]));
            rel_left.push((key, val));
        }

        let mut rel_right = Vec::with_capacity(rel_r_req.min(u.len() / 6));
        for _ in 0..rel_r_req {
            let Some([kt, klo, khi, vt, vlo, vhi]) = take_fixed::<6>(u)? else {
                break;
            };
            let key = decode_ranked_word(key_cluster, kt, u16::from_le_bytes([klo, khi]));
            let val = decode_ranked_word(key_cluster, vt, u16::from_le_bytes([vlo, vhi]));
            rel_right.push((key, val));
        }

        let mut bimap_left = Vec::with_capacity(bm_l_req.min(u.len() / 6));
        for _ in 0..bm_l_req {
            let Some([lt, llo, lhi, rt, rlo, rhi]) = take_fixed::<6>(u)? else {
                break;
            };
            let l = decode_ranked_word(key_cluster, lt, u16::from_le_bytes([llo, lhi]));
            let r = decode_ranked_word(key_cluster, rt, u16::from_le_bytes([rlo, rhi]));
            bimap_left.push((l, r));
        }

        let mut bimap_right = Vec::with_capacity(bm_r_req.min(u.len() / 6));
        for _ in 0..bm_r_req {
            let Some([lt, llo, lhi, rt, rlo, rhi]) = take_fixed::<6>(u)? else {
                break;
            };
            let l = decode_ranked_word(key_cluster, lt, u16::from_le_bytes([llo, lhi]));
            let r = decode_ranked_word(key_cluster, rt, u16::from_le_bytes([rlo, rhi]));
            bimap_right.push((l, r));
        }

        let mut probes = Vec::with_capacity(probes_req.min(u.len() / 3));
        for _ in 0..probes_req {
            let Some([pt, plo, phi]) = take_fixed::<3>(u)? else {
                break;
            };
            probes.push(decode_ranked_word(
                key_cluster,
                pt,
                u16::from_le_bytes([plo, phi]),
            ));
        }

        Ok(Self {
            map_entries,
            bag_left,
            bag_right,
            seq_multimap_entries,
            rel_left,
            rel_right,
            bimap_left,
            bimap_right,
            probes,
            primary_policy,
            secondary_policy,
            dense_budget,
            total_budget,
        })
    }
}

/// Decodes a bounded `EncodedRankedCase` from raw fuzz bytes.
pub fn decode_encoded_ranked_case(bytes: &[u8]) -> Option<EncodedRankedCase> {
    let mut unstructured = Unstructured::new(bytes);
    EncodedRankedCase::arbitrary(&mut unstructured).ok()
}

/// Differential oracle for Frost's `Encoded` ranked collection families:
/// - `FrozenIntMap`: last-duplicate-wins parity vs `BTreeMap`, `get_batch` and
///   `rank_batch` across the 64-slot block boundary, zero-copy `keys_set()`,
///   four-policy `Eq`/`Ord`/`Hash` parity, and `!Clone` zero-drop rejection.
/// - `FrozenIntBag`: biased `CountColumn` width transitions (`AllOne` through
///   `U64`), zero-count omission, `IntBagBuildError::{Count, Keys}`, and all
///   five operations (`sum`, `max_union`, `intersection`, `difference`,
///   `absolute_difference`) against an exact `u128` oracle.
/// - `FrozenIntMultimap` & `FrozenIntSetMultimap`: CSR `offsets`/`values`
///   invariants, duplicate preservation vs first-representative sorted
///   deduplication, and `compose` relational join parity against `Encoded`
///   and `Stored` targets.
/// - `EncodedBimapSide`: `(Encoded, Encoded)` and `(Encoded, Ordered)` build,
///   conflict/budget zero-drop recovery, `inverse()`, cross-profile `Eq`/`Hash`
///   equivalence, and two-phase `try_union_owned`.
pub fn check_encoded_ranked_families(bytes: &[u8]) {
    if let Some(case) = decode_encoded_ranked_case(bytes) {
        run_encoded_ranked_case(&case);
    }
}

/// Move-only (`!Clone`) payload recording exact drop counts to verify zero
/// premature drops on rejected constructions and exact drop conservation on
/// duplicate collapse and collection teardown.
#[derive(Debug)]
struct DropTrackedVal {
    value: i16,
    drops: Rc<Cell<usize>>,
}

impl DropTrackedVal {
    fn new(value: i16, drops: &Rc<Cell<usize>>) -> Self {
        Self {
            value,
            drops: Rc::clone(drops),
        }
    }
}

impl PartialEq for DropTrackedVal {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}
impl Eq for DropTrackedVal {}

impl Drop for DropTrackedVal {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

/// Move-only (`!Clone`) ordered key/value whose ordering and equality compare
/// `id` only while `tag` tracks first-fiber or left-bimap representative
/// retention alongside exact drop accounting.
#[derive(Debug)]
struct DropTrackedOrdVal {
    id: u64,
    tag: u8,
    drops: Rc<Cell<usize>>,
}

impl DropTrackedOrdVal {
    fn new(id: u64, tag: u8, drops: &Rc<Cell<usize>>) -> Self {
        Self {
            id,
            tag,
            drops: Rc::clone(drops),
        }
    }
}

impl PartialEq for DropTrackedOrdVal {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for DropTrackedOrdVal {}

impl PartialOrd for DropTrackedOrdVal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for DropTrackedOrdVal {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id.cmp(&other.id)
    }
}

impl Hash for DropTrackedOrdVal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl Drop for DropTrackedOrdVal {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

/// Custom `u64` domain key with reserved sentinel codes that trigger
/// `InvalidCode` (`decode -> None`) and `CodecRoundTrip` (`decode != key`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FaultyWordKey(pub u64);

impl FaultyWordKey {
    pub const INVALID_SENTINEL: u64 = u64::MAX - 2;
    pub const ROUNDTRIP_SENTINEL: u64 = u64::MAX - 3;
}

impl Domain for FaultyWordKey {}

impl WordCodec for FaultyWordKey {
    type Word = u64;

    fn encode(&self) -> u64 {
        self.0
    }

    fn decode(word: &u64) -> Option<Self> {
        match *word {
            Self::INVALID_SENTINEL => None,
            Self::ROUNDTRIP_SENTINEL => Some(Self(Self::ROUNDTRIP_SENTINEL - 1)),
            other => Some(Self(other)),
        }
    }
}

/// Custom `u64` domain key whose `Ord` implementation inverts `10` and `20`
/// while `WordCodec` encodes the raw word, triggering `NonMonotonicEncoding`
/// whenever both `10` and `20` appear in the same input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonMonotonicWordKey(pub u64);

impl PartialOrd for NonMonotonicWordKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NonMonotonicWordKey {
    fn cmp(&self, other: &Self) -> Ordering {
        let remap = |v: u64| match v {
            10 => 20,
            20 => 10,
            x => x,
        };
        remap(self.0).cmp(&remap(other.0))
    }
}

impl Domain for NonMonotonicWordKey {}

impl WordCodec for NonMonotonicWordKey {
    type Word = u64;

    fn encode(&self) -> u64 {
        self.0
    }

    fn decode(word: &u64) -> Option<Self> {
        Some(Self(*word))
    }
}

fn dense_payload_bytes_for_sorted_keys(keys: &[u64]) -> u128 {
    let Some(&low) = keys.first() else {
        return 0;
    };
    let high = *keys.last().expect("non-empty sorted keys");
    let base = low & !63;
    ((u128::from(high) - u128::from(base)) / 64 + 1) * 8
}

fn build_probe_list(case: &EncodedRankedCase) -> Vec<u64> {
    let mut probes: Vec<u64> = Vec::with_capacity(96);
    probes.extend(case.probes.iter().take(MAX_RANKED_PROBES).copied());
    for &(k, _) in case
        .map_entries
        .iter()
        .chain(&case.seq_multimap_entries)
        .take(MAX_RANKED_ITEMS)
    {
        probes.push(k);
        probes.push(k.wrapping_sub(1));
        probes.push(k.wrapping_add(1));
    }
    for &(k, _) in case
        .bag_left
        .iter()
        .chain(&case.bag_right)
        .chain(&case.rel_left)
        .chain(&case.rel_right)
        .chain(&case.bimap_left)
        .chain(&case.bimap_right)
        .take(MAX_RANKED_ITEMS)
    {
        probes.push(k);
    }
    probes.extend_from_slice(&BOUNDARY_WORDS);
    while probes.len() < 77 {
        let idx = probes.len() % BOUNDARY_WORDS.len();
        probes.push(BOUNDARY_WORDS[idx].wrapping_add(probes.len() as u64));
    }
    probes.truncate(128);
    probes
}

fn assert_rank_repr_matches_selector(observed: IntRankRepr, selector: RankedPolicySelector) {
    if let Some(expected) = selector.expected_rank_repr() {
        assert_eq!(
            observed, expected,
            "forced ranked policy {selector:?} must produce {expected:?}"
        );
    }
}

fn verify_ranked_keys_against_sorted(
    ranked: &IntRankedKeys<u64>,
    expected_keys: &[u64],
    probes: &[u64],
) {
    assert_eq!(ranked.len(), expected_keys.len());
    assert_eq!(ranked.is_empty(), expected_keys.is_empty());
    let iter_keys: Vec<u64> = ranked.iter().collect();
    assert_eq!(iter_keys, expected_keys);

    let set = ranked.keys_set();
    assert!(ranked.shares_storage_with(&set));
    assert_eq!(set.cardinality(), expected_keys.len() as u64);
    let set_keys: Vec<u64> = set.iter().collect();
    assert_eq!(set_keys, expected_keys);

    let mut expected_batch = Vec::with_capacity(probes.len());
    for &probe in probes {
        let expected_rank = expected_keys.binary_search(&probe).ok();
        assert_eq!(ranked.rank(&probe), expected_rank);
        assert_eq!(set.contains(&probe), expected_rank.is_some());
        expected_batch.push(expected_rank.unwrap_or(IntRankedKeys::<u64>::MISS));
    }
    let mut actual_batch = vec![0_usize; probes.len()];
    ranked.rank_batch(probes, &mut actual_batch);
    assert_eq!(actual_batch, expected_batch);
}

pub fn run_encoded_ranked_case(case: &EncodedRankedCase) {
    let probes = build_probe_list(case);
    check_ranked_map_family(case, &probes);
    check_ranked_bag_family(case, &probes);
    check_ranked_multimap_families(case, &probes);
    check_encoded_bimap_family(case, &probes);
}

fn check_ranked_map_family(case: &EncodedRankedCase, probes: &[u64]) {
    let entries = &case.map_entries[..case.map_entries.len().min(MAX_RANKED_ITEMS)];
    let mut oracle: BTreeMap<u64, i16> = BTreeMap::new();
    for &(k, v) in entries {
        oracle.insert(k, v);
    }
    let sorted_keys: Vec<u64> = oracle.keys().copied().collect();
    let sorted_vals: Vec<i16> = oracle.values().copied().collect();

    // 1. Configured policies with move-only `!Clone` values: verify zero premature
    // drops and allocation identity on budget rejection, or exact drop count on commit.
    for selector in [case.primary_policy, case.secondary_policy] {
        let policy = selector.to_policy(case.dense_budget, case.total_budget);
        let drops = Rc::new(Cell::new(0_usize));
        let tracked: Vec<(u64, DropTrackedVal)> = entries
            .iter()
            .map(|&(k, v)| (k, DropTrackedVal::new(v, &drops)))
            .collect();
        let orig_ptr = tracked.as_ptr();
        match FrozenIntMap::try_from_entries_with_policy(tracked, policy) {
            Ok(map) => {
                assert_rank_repr_matches_selector(map.rank_repr(), selector);
                assert_eq!(
                    drops.get(),
                    entries.len() - oracle.len(),
                    "only losing duplicate values may drop during map construction"
                );
                assert_eq!(map.len(), oracle.len());
                for (&k, &v) in &oracle {
                    assert_eq!(map.get(&k).map(|x| x.value), Some(v));
                }
                drop(map);
                assert_eq!(drops.get(), entries.len());
            }
            Err(rejected) => {
                assert_eq!(
                    drops.get(),
                    0,
                    "rejected map construction must drop zero values"
                );
                if !entries.is_empty() {
                    assert_eq!(rejected.input.as_ptr(), orig_ptr);
                }
                let recovered: Vec<(u64, i16)> =
                    rejected.input.iter().map(|(k, v)| (*k, v.value)).collect();
                assert_eq!(recovered, entries);
                assert!(matches!(
                    rejected.error,
                    IntSetError::DenseBudgetExceeded { .. } | IntSetError::BudgetExceeded { .. }
                ));
                drop(rejected);
                assert_eq!(drops.get(), entries.len());
            }
        }
    }

    // 2. Exact price cap boundary check (`cap` succeeds, `cap - 1` rejects with 0 drops).
    let sorted_prices =
        IntRankedKeys::price_entries(entries, IntRankedPolicy::sorted()).expect("valid u64 keys");
    let exact_sorted_bytes = usize::try_from(
        sorted_prices
            .price(IntRankRepr::SortedZeroCost)
            .total_bytes(),
    )
    .expect("sorted bytes fit usize");
    let exact_ok = FrozenIntMap::try_from_entries_with_policy(
        entries.to_vec(),
        IntRankedPolicy::sorted().with_total_budget(exact_sorted_bytes),
    )
    .expect("exact sorted byte budget succeeds");
    assert_eq!(exact_ok.len(), oracle.len());
    if exact_sorted_bytes > 0 {
        let drops = Rc::new(Cell::new(0_usize));
        let tracked: Vec<(u64, DropTrackedVal)> = entries
            .iter()
            .map(|&(k, v)| (k, DropTrackedVal::new(v, &drops)))
            .collect();
        let orig_ptr = tracked.as_ptr();
        let rejected = FrozenIntMap::try_from_entries_with_policy(
            tracked,
            IntRankedPolicy::sorted().with_total_budget(exact_sorted_bytes - 1),
        )
        .expect_err("cap - 1 must reject");
        assert_eq!(drops.get(), 0);
        assert_eq!(rejected.input.as_ptr(), orig_ptr);
        assert!(matches!(rejected.error, IntSetError::BudgetExceeded { .. }));
    }

    // 3. Four-policy (`Auto`, `Sorted`, `Dense`, `Chunked`) parity.
    let dense_fits =
        dense_payload_bytes_for_sorted_keys(&sorted_keys) <= PARITY_DENSE_BUDGET as u128;
    let mut built_maps: Vec<FrozenIntMap<u64, i16>> = Vec::with_capacity(4);
    for selector in RankedPolicySelector::ALL {
        let policy = selector.to_policy(PARITY_DENSE_BUDGET, usize::MAX);
        match FrozenIntMap::try_from_entries_with_policy(entries.to_vec(), policy) {
            Ok(map) => {
                assert_rank_repr_matches_selector(map.rank_repr(), selector);
                verify_ranked_keys_against_sorted(map.ranked_keys(), &sorted_keys, probes);
                assert_eq!(map.len(), oracle.len());
                assert_eq!(map.is_empty(), oracle.is_empty());
                let ks = map.keys_set();
                assert!(map.shares_storage_with(&ks));
                assert_eq!(map.keys().collect::<Vec<_>>(), sorted_keys);
                assert_eq!(map.values().copied().collect::<Vec<_>>(), sorted_vals);
                assert_eq!(
                    map.iter().map(|(k, &v)| (k, v)).collect::<Vec<_>>(),
                    oracle.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>()
                );

                let mut expected_batch: Vec<Option<i16>> = Vec::with_capacity(probes.len());
                for &q in probes {
                    let expected = oracle.get(&q).copied();
                    assert_eq!(map.get(&q).copied(), expected);
                    assert_eq!(frost::read::ValueRef::get_ref(&map, &q).copied(), expected);
                    assert_eq!(map.contains_key(&q), expected.is_some());
                    expected_batch.push(expected);
                }
                let mut batch_out: Vec<Option<&i16>> = vec![None; probes.len()];
                map.get_batch(probes, &mut batch_out);
                assert_eq!(
                    batch_out.iter().map(|opt| opt.copied()).collect::<Vec<_>>(),
                    expected_batch
                );
                let mut trait_batch_out: Vec<Option<&i16>> = vec![None; probes.len()];
                frost::read::BatchValueRef::get_batch(&map, probes, &mut trait_batch_out);
                assert_eq!(trait_batch_out, batch_out);

                built_maps.push(map);
            }
            Err(rejected) => {
                assert_eq!(
                    selector,
                    RankedPolicySelector::Dense,
                    "Auto, Sorted, and Chunked must always succeed under unconstrained total budget"
                );
                assert!(!dense_fits);
                assert_eq!(rejected.input, entries);
            }
        }
    }
    if dense_fits {
        assert_eq!(built_maps.len(), 4);
    } else {
        assert_eq!(built_maps.len(), 3);
    }
    let reference_hash = hash_events(&built_maps[0]);
    for other in &built_maps[1..] {
        assert_eq!(&built_maps[0], other);
        assert_eq!(built_maps[0].cmp(other), Ordering::Equal);
        assert_eq!(hash_events(other), reference_hash);
    }

    // Cross-map `Ord` check against `seq_multimap_entries` interpreted as a second map.
    let alt_entries =
        &case.seq_multimap_entries[..case.seq_multimap_entries.len().min(MAX_RANKED_ITEMS)];
    let mut alt_oracle: BTreeMap<u64, i16> = BTreeMap::new();
    for &(k, v) in alt_entries {
        alt_oracle.insert(k, v);
    }
    let alt_map = FrozenIntMap::try_from_entries(alt_entries.to_vec()).expect("auto map succeeds");
    assert_eq!(
        built_maps[0].cmp(&alt_map),
        oracle.iter().cmp(alt_oracle.iter())
    );
}

fn oracle_bag_from_counts(
    raw: &[(u64, u64)],
) -> Result<(BTreeMap<u64, u64>, u64), BagCountOverflow> {
    let mut total: u128 = 0;
    for &(_, count) in raw {
        total += u128::from(count);
        if total > u128::from(u64::MAX) {
            return Err(BagCountOverflow);
        }
    }
    let mut map: BTreeMap<u64, u64> = BTreeMap::new();
    for &(key, count) in raw {
        if count != 0 {
            *map.entry(key).or_insert(0) += count;
        }
    }
    let final_total = u64::try_from(total).expect("checked <= u64::MAX");
    Ok((map, final_total))
}

fn expected_bag_count_repr(oracle: &BTreeMap<u64, u64>) -> (IntBagCountRepr, usize) {
    let max_count = oracle.values().copied().max().unwrap_or(1);
    let n = oracle.len();
    if max_count <= 1 {
        (IntBagCountRepr::AllOne, 0)
    } else if max_count <= 256 {
        (IntBagCountRepr::U8, n)
    } else if max_count <= 65_536 {
        (IntBagCountRepr::U16, n * 2)
    } else if max_count <= u64::from(u32::MAX) + 1 {
        (IntBagCountRepr::U32, n * 4)
    } else {
        (IntBagCountRepr::U64, n * 8)
    }
}

fn verify_bag_against_oracle(
    bag: &FrozenIntBag<u64>,
    oracle: &BTreeMap<u64, u64>,
    expected_total: u64,
    probes: &[u64],
) {
    let sorted_keys: Vec<u64> = oracle.keys().copied().collect();
    verify_ranked_keys_against_sorted(bag.ranked_keys(), &sorted_keys, probes);
    assert_eq!(bag.distinct_len(), oracle.len());
    assert_eq!(bag.total_count(), expected_total);
    assert_eq!(bag.is_empty(), oracle.is_empty());

    let (expected_repr, expected_bytes) = expected_bag_count_repr(oracle);
    assert_eq!(bag.count_repr(), expected_repr);
    assert_eq!(bag.count_bytes(), expected_bytes);

    let support = bag.support();
    let keys_set = bag.keys_set();
    assert!(bag.shares_storage_with(&support));
    assert!(bag.shares_storage_with(&keys_set));
    assert_eq!(support, keys_set);
    assert_eq!(bag.keys().collect::<Vec<_>>(), sorted_keys);
    assert_eq!(
        bag.iter().collect::<Vec<_>>(),
        oracle.iter().map(|(&k, &c)| (k, c)).collect::<Vec<_>>()
    );

    let mut expected_counts = Vec::with_capacity(probes.len());
    let mut expected_contains = Vec::with_capacity(probes.len());
    for &q in probes {
        let c = oracle.get(&q).copied().unwrap_or(0);
        assert_eq!(bag.count(&q), c);
        assert_eq!(bag.contains(&q), c != 0);
        assert_eq!(frost::read::SetContains::contains(bag, &q), c != 0);
        expected_counts.push(c);
        expected_contains.push(c != 0);
    }
    let mut batch_counts = vec![0_u64; probes.len()];
    bag.count_batch(probes, &mut batch_counts);
    assert_eq!(batch_counts, expected_counts);

    let mut batch_contains = vec![false; probes.len()];
    frost::read::BatchContains::contains_batch(bag, probes, &mut batch_contains);
    assert_eq!(batch_contains, expected_contains);
}

fn combine_bag_oracle_u128(
    left: &BTreeMap<u64, u64>,
    right: &BTreeMap<u64, u64>,
    op: impl Fn(u128, u128) -> u128,
) -> Result<(BTreeMap<u64, u64>, u64), BagCountOverflow> {
    let mut all_keys: BTreeSet<u64> = left.keys().copied().collect();
    all_keys.extend(right.keys().copied());
    let mut out = BTreeMap::new();
    let mut total: u128 = 0;
    for key in all_keys {
        let a = u128::from(left.get(&key).copied().unwrap_or(0));
        let b = u128::from(right.get(&key).copied().unwrap_or(0));
        let c = op(a, b);
        if c > u128::from(u64::MAX) {
            return Err(BagCountOverflow);
        }
        if c != 0 {
            total += c;
            if total > u128::from(u64::MAX) {
                return Err(BagCountOverflow);
            }
            out.insert(key, u64::try_from(c).expect("checked <= u64::MAX"));
        }
    }
    Ok((out, u64::try_from(total).expect("checked <= u64::MAX")))
}

fn check_ranked_bag_family(case: &EncodedRankedCase, probes: &[u64]) {
    let raw_left = &case.bag_left[..case.bag_left.len().min(MAX_RANKED_ITEMS)];
    let raw_right = &case.bag_right[..case.bag_right.len().min(MAX_RANKED_ITEMS)];

    let left_expected = oracle_bag_from_counts(raw_left);
    let right_expected = oracle_bag_from_counts(raw_right);

    // 1. Configured budget & overflow checks preserving full input (including 0-count rows).
    for (raw, expected, selector) in [
        (raw_left, &left_expected, case.primary_policy),
        (raw_right, &right_expected, case.secondary_policy),
    ] {
        let policy = selector.to_policy(case.dense_budget, case.total_budget);
        match (
            FrozenIntBag::try_from_counts_with_policy(raw.to_vec(), policy),
            expected,
        ) {
            (Ok(bag), Ok((oracle, total))) => {
                assert_rank_repr_matches_selector(bag.rank_repr(), selector);
                verify_bag_against_oracle(&bag, oracle, *total, probes);
            }
            (Err(rejected), Err(BagCountOverflow)) => {
                assert_eq!(rejected.input, raw);
                assert_eq!(rejected.error, IntBagBuildError::Count(BagCountOverflow));
            }
            (Err(rejected), Ok(_)) => {
                assert_eq!(rejected.input, raw);
                assert!(matches!(
                    rejected.error,
                    IntBagBuildError::Keys(
                        IntSetError::DenseBudgetExceeded { .. }
                            | IntSetError::BudgetExceeded { .. }
                    )
                ));
            }
            (Ok(_), Err(BagCountOverflow)) => {
                panic!("FrozenIntBag accepted an input whose u128 count sum overflowed u64::MAX");
            }
        }
    }

    // 2. Four-layout parity on `bag_left` whenever counts do not overflow `u64::MAX`.
    let left_bag_for_ops = if let Ok((ref left_oracle, left_total)) = left_expected {
        let sorted_keys: Vec<u64> = left_oracle.keys().copied().collect();
        let dense_fits =
            dense_payload_bytes_for_sorted_keys(&sorted_keys) <= PARITY_DENSE_BUDGET as u128;
        let mut built: Vec<FrozenIntBag<u64>> = Vec::with_capacity(4);
        for selector in RankedPolicySelector::ALL {
            let policy = selector.to_policy(PARITY_DENSE_BUDGET, usize::MAX);
            match FrozenIntBag::try_from_counts_with_policy(raw_left.to_vec(), policy) {
                Ok(bag) => {
                    assert_rank_repr_matches_selector(bag.rank_repr(), selector);
                    verify_bag_against_oracle(&bag, left_oracle, left_total, probes);
                    built.push(bag);
                }
                Err(rejected) => {
                    assert_eq!(selector, RankedPolicySelector::Dense);
                    assert!(!dense_fits);
                    assert_eq!(rejected.input, raw_left);
                }
            }
        }
        let ref_hash = hash_events(&built[0]);
        for other in &built[1..] {
            assert_eq!(&built[0], other);
            assert_eq!(built[0].cmp(other), Ordering::Equal);
            assert_eq!(hash_events(other), ref_hash);
        }
        // Pick a forced non-trivial layout from `built` based on primary_policy for binary ops.
        let chosen_idx =
            usize::from(case.primary_policy != RankedPolicySelector::Auto).min(built.len() - 1);
        Some(built.swap_remove(chosen_idx))
    } else {
        None
    };

    let right_bag_for_ops = if let Ok((ref right_oracle, right_total)) = right_expected {
        let right_pol = match case.secondary_policy {
            RankedPolicySelector::Dense => {
                IntRankedPolicy::chunked().with_dense_budget(PARITY_DENSE_BUDGET)
            }
            other => other.to_policy(PARITY_DENSE_BUDGET, usize::MAX),
        };
        let bag = FrozenIntBag::try_from_counts_with_policy(raw_right.to_vec(), right_pol)
            .expect("unconstrained non-dense bag build succeeds");
        verify_bag_against_oracle(&bag, right_oracle, right_total, probes);
        Some(bag)
    } else {
        None
    };

    // 3. All 5 pointwise operations checked against the exact `u128` oracle.
    if let (Some(left_bag), Some(right_bag), Ok((left_oracle, _)), Ok((right_oracle, _))) = (
        left_bag_for_ops,
        right_bag_for_ops,
        &left_expected,
        &right_expected,
    ) {
        assert_eq!(
            left_bag.cmp(&right_bag),
            left_oracle.iter().cmp(right_oracle.iter())
        );
        let left_snapshot: Vec<(u64, u64)> = left_bag.iter().collect();
        let right_snapshot: Vec<(u64, u64)> = right_bag.iter().collect();

        let check_op =
            |actual: Result<FrozenIntBag<u64>, BagCountOverflow>,
             expected: Result<(BTreeMap<u64, u64>, u64), BagCountOverflow>| {
                match (actual, expected) {
                    (Ok(out_bag), Ok((oracle, total))) => {
                        verify_bag_against_oracle(&out_bag, &oracle, total, probes);
                    }
                    (Err(BagCountOverflow), Err(BagCountOverflow)) => {}
                    (res, exp) => {
                        panic!("bag operation mismatch: actual={res:?}, expected={exp:?}");
                    }
                }
                assert_eq!(left_bag.iter().collect::<Vec<_>>(), left_snapshot);
                assert_eq!(right_bag.iter().collect::<Vec<_>>(), right_snapshot);
            };

        check_op(
            left_bag.sum(&right_bag),
            combine_bag_oracle_u128(left_oracle, right_oracle, |a, b| a + b),
        );
        check_op(
            left_bag.max_union(&right_bag),
            combine_bag_oracle_u128(left_oracle, right_oracle, Ord::max),
        );
        check_op(
            left_bag.intersection(&right_bag),
            combine_bag_oracle_u128(left_oracle, right_oracle, Ord::min),
        );
        check_op(
            left_bag.difference(&right_bag),
            combine_bag_oracle_u128(left_oracle, right_oracle, u128::saturating_sub),
        );
        check_op(
            left_bag.absolute_difference(&right_bag),
            combine_bag_oracle_u128(left_oracle, right_oracle, u128::abs_diff),
        );
    }
}

fn assert_csr_offsets_valid<V>(offsets: &[usize], values: &[V], distinct_keys: usize) {
    assert_eq!(offsets.len(), distinct_keys + 1);
    assert_eq!(offsets[0], 0);
    assert_eq!(*offsets.last().expect("offsets non-empty"), values.len());
    for window in offsets.windows(2) {
        assert!(
            window[0] < window[1],
            "every stored CSR fiber must be non-empty ({window:?})"
        );
    }
}

fn check_ranked_multimap_families(case: &EncodedRankedCase, probes: &[u64]) {
    // 1. Sequence `FrozenIntMultimap<u64, i16>`: input-order & duplicate preservation.
    let seq_entries =
        &case.seq_multimap_entries[..case.seq_multimap_entries.len().min(MAX_RANKED_ITEMS)];
    let mut seq_oracle: BTreeMap<u64, Vec<i16>> = BTreeMap::new();
    for &(k, v) in seq_entries {
        seq_oracle.entry(k).or_default().push(v);
    }
    let seq_keys: Vec<u64> = seq_oracle.keys().copied().collect();

    // Move-only `!Clone` budget & drop conservation check on `FrozenIntMultimap`.
    {
        let policy = case
            .primary_policy
            .to_policy(case.dense_budget, case.total_budget);
        let drops = Rc::new(Cell::new(0_usize));
        let tracked: Vec<(u64, DropTrackedVal)> = seq_entries
            .iter()
            .map(|&(k, v)| (k, DropTrackedVal::new(v, &drops)))
            .collect();
        let orig_ptr = tracked.as_ptr();
        match FrozenIntMultimap::try_from_entries_with_policy(tracked, policy) {
            Ok(mm) => {
                assert_rank_repr_matches_selector(mm.rank_repr(), case.primary_policy);
                assert_eq!(drops.get(), 0, "sequence multimap keeps every input value");
                assert_eq!(mm.total_values_len(), seq_entries.len());
                drop(mm);
                assert_eq!(drops.get(), seq_entries.len());
            }
            Err(rejected) => {
                assert_eq!(drops.get(), 0);
                if !seq_entries.is_empty() {
                    assert_eq!(rejected.input.as_ptr(), orig_ptr);
                }
                let recovered: Vec<(u64, i16)> =
                    rejected.input.iter().map(|(k, v)| (*k, v.value)).collect();
                assert_eq!(recovered, seq_entries);
            }
        }
    }

    // Four-layout parity on `FrozenIntMultimap`.
    let seq_dense_fits =
        dense_payload_bytes_for_sorted_keys(&seq_keys) <= PARITY_DENSE_BUDGET as u128;
    let mut built_seq: Vec<FrozenIntMultimap<u64, i16>> = Vec::with_capacity(4);
    for selector in RankedPolicySelector::ALL {
        let policy = selector.to_policy(PARITY_DENSE_BUDGET, usize::MAX);
        match FrozenIntMultimap::try_from_entries_with_policy(seq_entries.to_vec(), policy) {
            Ok(mm) => {
                assert_rank_repr_matches_selector(mm.rank_repr(), selector);
                verify_ranked_keys_against_sorted(mm.ranked_keys(), &seq_keys, probes);
                assert_eq!(mm.distinct_keys_len(), seq_oracle.len());
                assert_eq!(mm.total_values_len(), seq_entries.len());
                assert_eq!(mm.is_empty(), seq_oracle.is_empty());
                assert_csr_offsets_valid(mm.offsets(), mm.values(), seq_oracle.len());
                let ks = mm.keys_set();
                assert!(mm.shares_storage_with(&ks));

                for (rank, (&k, expected_fiber)) in seq_oracle.iter().enumerate() {
                    let start = mm.offsets()[rank];
                    let end = mm.offsets()[rank + 1];
                    assert_eq!(&mm.values()[start..end], expected_fiber.as_slice());
                    assert_eq!(mm.get_values(&k), expected_fiber.as_slice());
                }

                let mut batch_out: Vec<&[i16]> = vec![&[]; probes.len()];
                mm.get_values_batch(probes, &mut batch_out);
                for (idx, &q) in probes.iter().enumerate() {
                    let exp = seq_oracle.get(&q).map_or(&[][..], Vec::as_slice);
                    assert_eq!(mm.get_values(&q), exp);
                    assert_eq!(frost::read::MultimapSliceRef::get_values(&mm, &q), exp);
                    assert_eq!(mm.contains_key(&q), !exp.is_empty());
                    assert_eq!(batch_out[idx], exp);
                }
                let mut trait_batch: Vec<&[i16]> = vec![&[]; probes.len()];
                frost::read::BatchMultimapSliceRef::get_values_batch(&mm, probes, &mut trait_batch);
                assert_eq!(trait_batch, batch_out);

                built_seq.push(mm);
            }
            Err(rejected) => {
                assert_eq!(selector, RankedPolicySelector::Dense);
                assert!(!seq_dense_fits);
                assert_eq!(rejected.input, seq_entries);
            }
        }
    }
    let seq_hash = hash_events(&built_seq[0]);
    for other in &built_seq[1..] {
        assert_eq!(&built_seq[0], other);
        assert_eq!(hash_events(other), seq_hash);
    }

    // First-representative sorted deduplication & `!Clone` drop conservation on `FrozenIntSetMultimap`.
    {
        let mut first_rep_oracle: BTreeMap<u64, BTreeMap<u64, u8>> = BTreeMap::new();
        for (idx, &(k, v)) in seq_entries.iter().enumerate() {
            let vid = v.unsigned_abs().into();
            let tag = u8::try_from(idx % 251).expect("fits u8");
            first_rep_oracle
                .entry(k)
                .or_default()
                .entry(vid)
                .or_insert(tag);
        }
        let policy = case
            .secondary_policy
            .to_policy(case.dense_budget, case.total_budget);
        let drops = Rc::new(Cell::new(0_usize));
        let tracked: Vec<(u64, DropTrackedOrdVal)> = seq_entries
            .iter()
            .enumerate()
            .map(|(idx, &(k, v))| {
                let vid = v.unsigned_abs().into();
                let tag = u8::try_from(idx % 251).expect("fits u8");
                (k, DropTrackedOrdVal::new(vid, tag, &drops))
            })
            .collect();
        let orig_ptr = tracked.as_ptr();
        let expected_kept: usize = first_rep_oracle.values().map(BTreeMap::len).sum();
        match FrozenIntSetMultimap::try_from_entries_with_policy(tracked, policy) {
            Ok(smm) => {
                assert_rank_repr_matches_selector(smm.rank_repr(), case.secondary_policy);
                assert_eq!(drops.get(), seq_entries.len() - expected_kept);
                assert_eq!(smm.total_values_len(), expected_kept);
                for (&k, exp_map) in &first_rep_oracle {
                    let fiber = smm.get_values(&k);
                    assert_eq!(
                        fiber.iter().map(|x| (x.id, x.tag)).collect::<Vec<_>>(),
                        exp_map
                            .iter()
                            .map(|(&id, &tag)| (id, tag))
                            .collect::<Vec<_>>()
                    );
                }
                drop(smm);
                assert_eq!(drops.get(), seq_entries.len());
            }
            Err(rejected) => {
                assert_eq!(drops.get(), 0);
                if !seq_entries.is_empty() {
                    assert_eq!(rejected.input.as_ptr(), orig_ptr);
                }
            }
        }
    }

    // 2. `FrozenIntSetMultimap<u64, u64>` four-layout parity and relational `compose`.
    let rel_left = &case.rel_left[..case.rel_left.len().min(MAX_RANKED_ITEMS)];
    let rel_right = &case.rel_right[..case.rel_right.len().min(MAX_RANKED_ITEMS)];

    let mut left_rel_oracle: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for &(a, b) in rel_left {
        left_rel_oracle.entry(a).or_default().insert(b);
    }
    let mut right_rel_oracle: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for &(b, c) in rel_right {
        right_rel_oracle.entry(b).or_default().insert(c);
    }

    let left_rel_keys: Vec<u64> = left_rel_oracle.keys().copied().collect();
    let left_dense_fits =
        dense_payload_bytes_for_sorted_keys(&left_rel_keys) <= PARITY_DENSE_BUDGET as u128;
    let expected_left_total: usize = left_rel_oracle.values().map(BTreeSet::len).sum();

    let mut built_left_rel: Vec<FrozenIntSetMultimap<u64, u64>> = Vec::with_capacity(4);
    for selector in RankedPolicySelector::ALL {
        let policy = selector.to_policy(PARITY_DENSE_BUDGET, usize::MAX);
        match FrozenIntSetMultimap::try_from_entries_with_policy(rel_left.to_vec(), policy) {
            Ok(smm) => {
                assert_rank_repr_matches_selector(smm.rank_repr(), selector);
                verify_ranked_keys_against_sorted(smm.ranked_keys(), &left_rel_keys, probes);
                assert_eq!(smm.distinct_keys_len(), left_rel_oracle.len());
                assert_eq!(smm.total_values_len(), expected_left_total);
                assert_csr_offsets_valid(smm.offsets(), smm.values(), left_rel_oracle.len());
                for (&k, set) in &left_rel_oracle {
                    let fiber = smm.get_values(&k);
                    assert!(fiber.windows(2).all(|w| w[0] < w[1]));
                    assert_eq!(fiber, set.iter().copied().collect::<Vec<_>>().as_slice());
                    for &v in set {
                        assert!(smm.contains_entry(&k, &v));
                    }
                    let absent_val = set.last().copied().unwrap_or(0).wrapping_add(1);
                    if !set.contains(&absent_val) {
                        assert!(!smm.contains_entry(&k, &absent_val));
                    }
                }
                let mut batch_out: Vec<&[u64]> = vec![&[]; probes.len()];
                smm.get_values_batch(probes, &mut batch_out);
                for (idx, &q) in probes.iter().enumerate() {
                    assert_eq!(batch_out[idx], smm.get_values(&q));
                    if !left_rel_oracle.contains_key(&q) {
                        assert!(!smm.contains_entry(&q, &0));
                    }
                }
                built_left_rel.push(smm);
            }
            Err(rejected) => {
                assert_eq!(selector, RankedPolicySelector::Dense);
                assert!(!left_dense_fits);
                assert_eq!(rejected.input, rel_left);
            }
        }
    }
    let rel_hash = hash_events(&built_left_rel[0]);
    for other in &built_left_rel[1..] {
        assert_eq!(&built_left_rel[0], other);
        assert_eq!(hash_events(other), rel_hash);
    }

    // Independent relational join oracle for `left_rel.compose(&right)`.
    let mut compose_oracle: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (&a, middles) in &left_rel_oracle {
        let mut image = BTreeSet::new();
        for b in middles {
            if let Some(targets) = right_rel_oracle.get(b) {
                image.extend(targets.iter().copied());
            }
        }
        if !image.is_empty() {
            compose_oracle.insert(a, image.into_iter().collect());
        }
    }
    let compose_keys: Vec<u64> = compose_oracle.keys().copied().collect();
    let compose_total: usize = compose_oracle.values().map(Vec::len).sum();

    let right_pol = match case.secondary_policy {
        RankedPolicySelector::Dense => {
            IntRankedPolicy::chunked().with_dense_budget(PARITY_DENSE_BUDGET)
        }
        other => other.to_policy(PARITY_DENSE_BUDGET, usize::MAX),
    };
    let right_set_mm =
        FrozenIntSetMultimap::try_from_entries_with_policy(rel_right.to_vec(), right_pol)
            .expect("right set multimap builds");
    let right_seq_mm =
        FrozenIntMultimap::try_from_entries_with_policy(rel_right.to_vec(), right_pol)
            .expect("right sequence multimap builds");
    let right_stored_mm: FrozenOrderedMultimap<u64, u64> = rel_right.iter().copied().collect();

    for left_mm in &built_left_rel {
        let comp_set = left_mm.compose(&right_set_mm);
        let comp_seq = left_mm.compose(&right_seq_mm);
        let comp_stored = left_mm.compose(&right_stored_mm);

        assert_eq!(comp_set, comp_seq);
        assert_eq!(comp_set, comp_stored);
        assert_eq!(hash_events(&comp_set), hash_events(&comp_seq));
        assert_eq!(hash_events(&comp_set), hash_events(&comp_stored));

        verify_ranked_keys_against_sorted(comp_set.ranked_keys(), &compose_keys, probes);
        assert_eq!(comp_set.distinct_keys_len(), compose_oracle.len());
        assert_eq!(comp_set.total_values_len(), compose_total);
        assert_csr_offsets_valid(comp_set.offsets(), comp_set.values(), compose_oracle.len());
        for (&a, exp_fiber) in &compose_oracle {
            let actual = comp_set.get_values(&a);
            assert!(actual.windows(2).all(|w| w[0] < w[1]));
            assert_eq!(actual, exp_fiber.as_slice());
        }
        for &a in &left_rel_keys {
            if !compose_oracle.contains_key(&a) {
                assert!(
                    !comp_set.contains_key(&a) && comp_set.get_values(&a).is_empty(),
                    "keys with empty relational image must be omitted from compose output"
                );
            }
        }
    }
}

fn first_duplicate_witness<T: Ord>(keys: &[T]) -> Option<(usize, usize)> {
    let mut seen: BTreeMap<&T, usize> = BTreeMap::new();
    for (index, key) in keys.iter().enumerate() {
        if let Some(&first) = seen.get(key) {
            return Some((first, index));
        }
        seen.insert(key, index);
    }
    None
}

fn normalize_bijection(raw: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut used_left = BTreeSet::new();
    let mut used_right = BTreeSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for &(l, r) in raw {
        if !used_left.contains(&l) && !used_right.contains(&r) {
            used_left.insert(l);
            used_right.insert(r);
            out.push((l, r));
        }
    }
    out
}

fn check_encoded_bimap_family(case: &EncodedRankedCase, probes: &[u64]) {
    type EncEnc = BimapEngine<EncodedBimapSide<u64>, EncodedBimapSide<u64>>;
    type EncOrdU64 = BimapEngine<EncodedBimapSide<u64>, OrderedBimapSide<u64>>;
    type OrdOrdU64 = BimapEngine<OrderedBimapSide<u64>, OrderedBimapSide<u64>>;
    type EncOrdTracked = BimapEngine<EncodedBimapSide<u64>, OrderedBimapSide<DropTrackedOrdVal>>;

    let raw_left = &case.bimap_left[..case.bimap_left.len().min(MAX_RANKED_ITEMS)];
    let raw_right = &case.bimap_right[..case.bimap_right.len().min(MAX_RANKED_ITEMS)];

    // 1. Raw input construction on `(Encoded, Ordered)` with `!Clone` values:
    // verify exact conflict witnesses and budget rejection with zero drops.
    {
        let left_keys: Vec<u64> = raw_left.iter().map(|&(l, _)| l).collect();
        let right_keys: Vec<u64> = raw_left.iter().map(|&(_, r)| r).collect();
        let left_dup = first_duplicate_witness(&left_keys);
        let right_dup = first_duplicate_witness(&right_keys);

        let left_policy = case
            .primary_policy
            .to_policy(case.dense_budget, case.total_budget);
        let drops = Rc::new(Cell::new(0_usize));
        let tracked: Vec<(u64, DropTrackedOrdVal)> = raw_left
            .iter()
            .enumerate()
            .map(|(i, &(l, r))| {
                let tag = u8::try_from(i % 251).expect("fits u8");
                (l, DropTrackedOrdVal::new(r, tag, &drops))
            })
            .collect();
        let orig_ptr = tracked.as_ptr();

        match EncOrdTracked::try_from_pairs_with(&left_policy, &(), tracked) {
            Ok(bimap) => {
                assert!(left_dup.is_none() && right_dup.is_none());
                assert_eq!(drops.get(), 0);
                assert_eq!(bimap.len(), raw_left.len());
                for &(l, r) in raw_left {
                    assert_eq!(bimap.get_by_left(&l).map(|v| v.id), Some(r));
                    let query_r = DropTrackedOrdVal::new(r, 0, &Rc::new(Cell::new(0)));
                    assert_eq!(bimap.decode_by_right(&query_r), Some(l));
                }
                drop(bimap);
                assert_eq!(drops.get(), raw_left.len());
            }
            Err(rejected) => {
                assert_eq!(
                    drops.get(),
                    0,
                    "bimap construction rejection must drop zero keys"
                );
                if !raw_left.is_empty() {
                    assert_eq!(rejected.input.as_ptr(), orig_ptr);
                }
                let recovered: Vec<(u64, u64)> =
                    rejected.input.iter().map(|(l, r)| (*l, r.id)).collect();
                assert_eq!(recovered, raw_left);
                match (left_dup, right_dup) {
                    (Some(l), Some(r)) => {
                        assert_eq!(
                            rejected.error,
                            BimapError::BothConflict { left: l, right: r }
                        );
                    }
                    (Some((first, second)), None) => {
                        assert_eq!(rejected.error, BimapError::LeftConflict { first, second });
                    }
                    (None, Some((first, second))) => {
                        assert!(
                            rejected.error == BimapError::RightConflict { first, second }
                                || rejected.error == BimapError::LeftCapacity
                        );
                    }
                    (None, None) => {
                        assert_eq!(rejected.error, BimapError::LeftCapacity);
                    }
                }
                drop(rejected);
                assert_eq!(drops.get(), raw_left.len());
            }
        }
    }

    // 2. Normalized bijection parity across `(Encoded, Encoded)`, `(Encoded, Ordered)`,
    // `(Ordered, Ordered)`, all four ranked policies, reversed insertion order, and `inverse()`.
    let bij_left = normalize_bijection(raw_left);
    let mut bij_left_rev = bij_left.clone();
    bij_left_rev.reverse();

    let fwd_oracle: BTreeMap<u64, u64> = bij_left.iter().copied().collect();
    let rev_oracle: BTreeMap<u64, u64> = bij_left.iter().map(|&(l, r)| (r, l)).collect();
    let sorted_left_keys: Vec<u64> = fwd_oracle.keys().copied().collect();
    let sorted_right_keys: Vec<u64> = rev_oracle.keys().copied().collect();

    let left_dense_fits =
        dense_payload_bytes_for_sorted_keys(&sorted_left_keys) <= PARITY_DENSE_BUDGET as u128;
    let right_dense_fits =
        dense_payload_bytes_for_sorted_keys(&sorted_right_keys) <= PARITY_DENSE_BUDGET as u128;

    let ord_ord = OrdOrdU64::try_from_pairs(bij_left.clone()).expect("bijection builds");
    let enc_ord = EncOrdU64::try_from_pairs_with(
        &IntRankedPolicy::auto().with_dense_budget(PARITY_DENSE_BUDGET),
        &(),
        bij_left.clone(),
    )
    .expect("bijection builds");
    assert_eq!(enc_ord, ord_ord);
    assert_eq!(hash_events(&enc_ord), hash_events(&ord_ord));

    let mut built_enc_enc: Vec<EncEnc> = Vec::with_capacity(4);
    for selector in RankedPolicySelector::ALL {
        let policy = selector.to_policy(PARITY_DENSE_BUDGET, usize::MAX);
        match EncEnc::try_from_pairs_with(&policy, &policy, bij_left.clone()) {
            Ok(bimap) => {
                assert_eq!(bimap.len(), bij_left.len());
                assert_eq!(bimap.is_empty(), bij_left.is_empty());
                assert_eq!(bimap.pair_views().collect::<Vec<_>>(), bij_left);
                assert_eq!(
                    bimap.sorted_pair_views().collect::<Vec<_>>(),
                    fwd_oracle.iter().map(|(&l, &r)| (l, r)).collect::<Vec<_>>()
                );

                let l_set = bimap.left_set();
                let r_set = bimap.right_set();
                assert!(l_set.shares_storage_with(&bimap.left_set()));
                assert!(r_set.shares_storage_with(&bimap.right_set()));
                assert_eq!(l_set.iter().collect::<Vec<_>>(), sorted_left_keys);
                assert_eq!(r_set.iter().collect::<Vec<_>>(), sorted_right_keys);

                for &q in probes {
                    let exp_r = fwd_oracle.get(&q).copied();
                    let exp_l = rev_oracle.get(&q).copied();
                    assert_eq!(bimap.contains_left(&q), exp_r.is_some());
                    assert_eq!(bimap.contains_right(&q), exp_l.is_some());
                    assert_eq!(bimap.decode_by_left(&q), exp_r);
                    assert_eq!(bimap.decode_by_right(&q), exp_l);
                    assert_eq!(enc_ord.get_by_left(&q).copied(), exp_r);
                    assert_eq!(enc_ord.decode_by_right(&q), exp_l);
                }

                let rev_built = EncEnc::try_from_pairs_with(&policy, &policy, bij_left_rev.clone())
                    .expect("reversed bijection has identical span");
                assert_eq!(bimap, rev_built);
                assert_eq!(hash_events(&bimap), hash_events(&rev_built));
                assert_eq!(bimap, ord_ord);
                assert_eq!(bimap, enc_ord);
                assert_eq!(hash_events(&bimap), hash_events(&ord_ord));

                let inv = bimap.clone().inverse();
                assert!(inv.left_set().shares_storage_with(&r_set));
                assert!(inv.right_set().shares_storage_with(&l_set));
                for &(l, r) in &bij_left {
                    assert_eq!(inv.decode_by_left(&r), Some(l));
                    assert_eq!(inv.decode_by_right(&l), Some(r));
                }
                assert_eq!(inv.inverse(), bimap);

                built_enc_enc.push(bimap);
            }
            Err(rejected) => {
                assert_eq!(selector, RankedPolicySelector::Dense);
                assert!(!left_dense_fits || !right_dense_fits);
                assert_eq!(rejected.input, bij_left);
            }
        }
    }
    assert!(built_enc_enc.len() >= 3);

    // 3. Two-phase `try_union_owned` with `!Clone` `DropTrackedOrdVal` right side:
    // verify left-representative retention on equal overlap pairs, and zero-drop
    // recovery returning both input bimaps intact on conflict or tight left budget.
    let bij_right = normalize_bijection(raw_right);
    let union_left_policy = match case.secondary_policy {
        RankedPolicySelector::Dense if !left_dense_fits => {
            IntRankedPolicy::sorted().with_total_budget(case.total_budget)
        }
        other => other.to_policy(PARITY_DENSE_BUDGET, case.total_budget),
    };

    let drops = Rc::new(Cell::new(0_usize));
    let left_tracked_pairs: Vec<(u64, DropTrackedOrdVal)> = bij_left
        .iter()
        .map(|&(l, r)| (l, DropTrackedOrdVal::new(r, 1, &drops)))
        .collect();
    let Ok(left_bm) =
        EncOrdTracked::try_from_pairs_with(&union_left_policy, &(), left_tracked_pairs)
    else {
        assert_eq!(drops.get(), bij_left.len());
        return;
    };
    assert_eq!(drops.get(), 0);

    let right_tracked_pairs: Vec<(u64, DropTrackedOrdVal)> = bij_right
        .iter()
        .map(|&(l, r)| (l, DropTrackedOrdVal::new(r, 2, &drops)))
        .collect();
    let right_bm = EncOrdTracked::try_from_pairs_with(
        &IntRankedPolicy::auto().with_dense_budget(PARITY_DENSE_BUDGET),
        &(),
        right_tracked_pairs,
    )
    .expect("normalized bijection builds under unconstrained auto policy");
    assert_eq!(drops.get(), 0);

    let left_pos_by_l: BTreeMap<u64, (usize, u64)> = bij_left
        .iter()
        .enumerate()
        .map(|(idx, &(l, r))| (l, (idx, r)))
        .collect();
    let left_pos_by_r: BTreeMap<u64, (usize, u64)> = bij_left
        .iter()
        .enumerate()
        .map(|(idx, &(l, r))| (r, (idx, l)))
        .collect();

    let mut left_conflict: Option<(usize, usize)> = None;
    let mut right_conflict: Option<(usize, usize)> = None;
    let mut exact_overlaps = 0_usize;
    let mut union_oracle: BTreeMap<u64, (u64, u8)> =
        bij_left.iter().map(|&(l, r)| (l, (r, 1_u8))).collect();

    for (j, &(l, r)) in bij_right.iter().enumerate() {
        let l_hit = left_pos_by_l.get(&l).copied();
        let r_hit = left_pos_by_r.get(&r).copied();
        match (l_hit, r_hit) {
            (Some((li, lr)), Some((ri, rl))) if li == ri && lr == r && rl == l => {
                exact_overlaps += 1;
            }
            (None, None) => {
                union_oracle.insert(l, (r, 2_u8));
            }
            _ => {
                if let Some((first, _)) = l_hit {
                    left_conflict.get_or_insert((first, bij_left.len() + j));
                }
                if let Some((first, _)) = r_hit {
                    right_conflict.get_or_insert((first, bij_left.len() + j));
                }
                if left_conflict.is_some() && right_conflict.is_some() {
                    break;
                }
            }
        }
    }
    let expected_conflict = BimapError::from_witnesses(left_conflict, right_conflict);

    match left_bm.try_union_owned(right_bm) {
        Ok(united) => {
            assert_eq!(expected_conflict, None);
            assert_eq!(
                drops.get(),
                exact_overlaps,
                "only duplicate right-operand keys of equal pairs may drop on union commit"
            );
            assert_eq!(united.len(), union_oracle.len());
            let dummy_drops = Rc::new(Cell::new(0));
            for (&l, &(r, expected_tag)) in &union_oracle {
                let stored = united.get_by_left(&l).expect("union key present");
                assert_eq!((stored.id, stored.tag), (r, expected_tag));
                let probe_r = DropTrackedOrdVal::new(r, 0, &dummy_drops);
                assert_eq!(united.decode_by_right(&probe_r), Some(l));
            }
            drop(united);
            assert_eq!(drops.get(), bij_left.len() + bij_right.len());
        }
        Err(rejected) => {
            assert_eq!(
                drops.get(),
                0,
                "failed try_union_owned must drop zero keys and return both bimaps intact"
            );
            let (recovered_left, recovered_right) = rejected.input;
            assert_eq!(recovered_left.len(), bij_left.len());
            assert_eq!(recovered_right.len(), bij_right.len());
            for &(l, r) in &bij_left {
                let v = recovered_left.get_by_left(&l).expect("left bimap intact");
                assert_eq!((v.id, v.tag), (r, 1));
            }
            for &(l, r) in &bij_right {
                let v = recovered_right.get_by_left(&l).expect("right bimap intact");
                assert_eq!((v.id, v.tag), (r, 2));
            }
            if let Some(exp_err) = expected_conflict {
                assert_eq!(rejected.error, exp_err);
            } else {
                assert_eq!(rejected.error, BimapError::LeftCapacity);
            }
            drop(recovered_left);
            drop(recovered_right);
            assert_eq!(drops.get(), bij_left.len() + bij_right.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use frost::TryFreezeWith;
    use frost::integer::{FrozenIntSet, IntSetError, IntSetPolicy};

    use super::{
        BOUNDARY_WORDS, DropTrackedOrdVal, DropTrackedVal, EncodedRankedCase, FaultyWordKey,
        IntegerAlgebraCase, MAX_ITEMS, NonMonotonicWordKey, OrderedAlgebraCase, PolicySelector,
        RankedPolicySelector, RepKey, check_encoded_ranked_families, check_integer_set_algebra,
        check_ordered_set_algebra, decode_encoded_ranked_case, decode_integer_case,
        decode_ordered_case, run_encoded_ranked_case, run_integer_case_strict, run_ordered_case,
    };

    #[test]
    fn ordered_set_algebra_seed_corpus_and_edge_cases() {
        let seed_bytes =
            include_bytes!("../corpus/ordered_set_algebra/seed-duplicate-representatives");
        let seed_case = decode_ordered_case(seed_bytes).expect("seed decodes");
        assert!(
            !seed_case.left.is_empty() && !seed_case.right.is_empty(),
            "ordered seed corpus must decode to two non-empty operand vectors"
        );
        let left_unique: BTreeSet<i16> = seed_case.left.iter().map(|k| k.id).collect();
        let right_unique: BTreeSet<i16> = seed_case.right.iter().map(|k| k.id).collect();
        assert!(
            left_unique.len() < seed_case.left.len(),
            "ordered seed corpus must contain duplicate keys in left operand"
        );
        assert!(
            !left_unique.is_disjoint(&right_unique),
            "ordered seed corpus must contain overlapping keys across operands"
        );
        run_ordered_case(&seed_case);

        let direct_cases = [
            OrderedAlgebraCase {
                left: Vec::new(),
                right: Vec::new(),
                prefix_consumption: 0,
            },
            OrderedAlgebraCase {
                left: vec![
                    RepKey {
                        id: 10,
                        representative: 1,
                    },
                    RepKey {
                        id: 10,
                        representative: 2,
                    },
                    RepKey {
                        id: -5,
                        representative: 7,
                    },
                ],
                right: Vec::new(),
                prefix_consumption: 1,
            },
            OrderedAlgebraCase {
                left: Vec::new(),
                right: vec![
                    RepKey {
                        id: 3,
                        representative: 9,
                    },
                    RepKey {
                        id: 3,
                        representative: 10,
                    },
                ],
                prefix_consumption: 1,
            },
            OrderedAlgebraCase {
                left: vec![
                    RepKey {
                        id: 1,
                        representative: 10,
                    },
                    RepKey {
                        id: 2,
                        representative: 20,
                    },
                ],
                right: vec![
                    RepKey {
                        id: 3,
                        representative: 30,
                    },
                    RepKey {
                        id: 4,
                        representative: 40,
                    },
                ],
                prefix_consumption: 2,
            },
            OrderedAlgebraCase {
                left: vec![
                    RepKey {
                        id: 5,
                        representative: 11,
                    },
                    RepKey {
                        id: 5,
                        representative: 22,
                    },
                    RepKey {
                        id: 1,
                        representative: 33,
                    },
                    RepKey {
                        id: 9,
                        representative: 44,
                    },
                    RepKey {
                        id: 9,
                        representative: 55,
                    },
                ],
                right: vec![
                    RepKey {
                        id: 5,
                        representative: 99,
                    },
                    RepKey {
                        id: 5,
                        representative: 88,
                    },
                    RepKey {
                        id: 2,
                        representative: 77,
                    },
                    RepKey {
                        id: 9,
                        representative: 66,
                    },
                ],
                prefix_consumption: 3,
            },
        ];
        for case in &direct_cases {
            run_ordered_case(case);
        }

        let mut both_nonempty = 0_usize;
        let mut overlapping = 0_usize;
        for byte in 1_u8..=64 {
            let synthetic = [
                3,
                3,
                byte % 5,
                byte,
                0,
                1,
                byte,
                0,
                2,
                byte.wrapping_add(1),
                0,
                3,
                byte,
                0,
                9,
                byte.wrapping_add(2),
                0,
                8,
                byte.wrapping_sub(1),
                0,
                7,
            ];
            let decoded = decode_ordered_case(&synthetic).expect("synthetic decodes");
            assert!(decoded.left.len() <= MAX_ITEMS && decoded.right.len() <= MAX_ITEMS);
            if !decoded.left.is_empty() && !decoded.right.is_empty() {
                both_nonempty += 1;
            }
            let l_ids: BTreeSet<i16> = decoded.left.iter().map(|k| k.id).collect();
            let r_ids: BTreeSet<i16> = decoded.right.iter().map(|k| k.id).collect();
            if !l_ids.is_disjoint(&r_ids) {
                overlapping += 1;
            }
            check_ordered_set_algebra(&synthetic);
        }
        assert_eq!(both_nonempty, 64);
        assert_eq!(overlapping, 64);
    }

    #[test]
    fn integer_set_algebra_seed_corpus_and_policy_combinations() {
        let seed_bytes = include_bytes!("../corpus/integer_set_algebra/seed-representation-pairs");
        let seed_case = decode_integer_case(seed_bytes).expect("integer seed decodes");
        assert!(
            !seed_case.left.is_empty() && !seed_case.right.is_empty(),
            "integer seed corpus must decode to two non-empty operand vectors"
        );
        let left_unique: BTreeSet<i16> = seed_case.left.iter().copied().collect();
        let right_unique: BTreeSet<i16> = seed_case.right.iter().copied().collect();
        assert!(
            !left_unique.is_disjoint(&right_unique),
            "integer seed corpus must contain overlapping values across operands"
        );
        // Seed corpus uses ASCII '0','2' for dense_budget (0x3230 = 12848 bytes),
        // so all policies are strictly eligible.
        run_integer_case_strict(&seed_case);

        // Strictly exercise all 5 x 5 x 5 = 125 (left_policy, right_policy, out_policy)
        // combinations across overlapping dense/clustered/negative-positive inputs,
        // asserting that every construction and *_with_policy call succeeds without
        // fallback and matches its requested representation.
        let sample_left: Vec<i16> = vec![-128, -127, -1, 0, 1, 2, 3, 63, 64, 65, 512, 513];
        let sample_right: Vec<i16> = vec![-128, 0, 2, 4, 64, 66, 512, 1024];
        let mut productive_combinations = 0_usize;
        for &left_policy in &PolicySelector::ALL {
            for &right_policy in &PolicySelector::ALL {
                for &out_policy in &PolicySelector::ALL {
                    run_integer_case_strict(&IntegerAlgebraCase {
                        left: sample_left.clone(),
                        right: sample_right.clone(),
                        left_policy,
                        right_policy,
                        out_policy,
                        dense_budget: 512,
                        roaring_partitions: 8,
                    });
                    productive_combinations += 1;
                }
            }
        }
        assert_eq!(productive_combinations, 125);

        // Empty and disjoint edge cases under strict verification.
        run_integer_case_strict(&IntegerAlgebraCase {
            left: Vec::new(),
            right: sample_right.clone(),
            left_policy: PolicySelector::Dense,
            right_policy: PolicySelector::Roaring,
            out_policy: PolicySelector::Chunked,
            dense_budget: 256,
            roaring_partitions: 4,
        });
        run_integer_case_strict(&IntegerAlgebraCase {
            left: vec![1, 2, 3],
            right: vec![100, 101, 102],
            left_policy: PolicySelector::Sorted,
            right_policy: PolicySelector::Dense,
            out_policy: PolicySelector::Auto,
            dense_budget: 256,
            roaring_partitions: 4,
        });

        let mut both_nonempty = 0_usize;
        let mut overlapping = 0_usize;
        for mode in 0_u8..25 {
            let synthetic = [
                3,
                3,
                mode % 5,
                (mode / 5) % 5,
                (mode + 2) % 5,
                0,
                2,
                4,
                mode,
                0,
                mode.wrapping_add(1),
                0,
                mode.wrapping_add(2),
                0,
                mode.wrapping_add(1),
                0,
                mode.wrapping_add(3),
                0,
                mode.wrapping_add(4),
                0,
            ];
            let decoded = decode_integer_case(&synthetic).expect("synthetic decodes");
            if !decoded.left.is_empty() && !decoded.right.is_empty() {
                both_nonempty += 1;
            }
            let l_ids: BTreeSet<i16> = decoded.left.iter().copied().collect();
            let r_ids: BTreeSet<i16> = decoded.right.iter().copied().collect();
            if !l_ids.is_disjoint(&r_ids) {
                overlapping += 1;
            }
            run_integer_case_strict(&decoded);
            check_integer_set_algebra(&synthetic);
        }
        assert_eq!(both_nonempty, 25);
        assert_eq!(overlapping, 25);
    }

    /// Regression for the libFuzzer input `4444`: two empty operands forced to
    /// `Dense` and an `Auto` output. The result is an operand's storage, so it
    /// is `Dense`, not `Sorted`.
    #[test]
    fn integer_set_empty_operands_keep_their_representation_under_auto_output() {
        let seed_bytes = include_bytes!("../corpus/integer_set_algebra/seed-empty-dense-operands");
        let seed_case = decode_integer_case(seed_bytes).expect("integer seed decodes");
        assert!(seed_case.left.is_empty() && seed_case.right.is_empty());
        assert_eq!(seed_case.left_policy, PolicySelector::Dense);
        assert_eq!(seed_case.right_policy, PolicySelector::Dense);
        assert_eq!(seed_case.out_policy, PolicySelector::Auto);
        check_integer_set_algebra(seed_bytes);

        let empty = IntSetPolicy::dense()
            .with_dense_budget(256)
            .with_roaring_partition_limit(4);
        let left = Vec::<i32>::new()
            .try_freeze_with(empty)
            .expect("empty is eligible");
        let right = Vec::<i32>::new()
            .try_freeze_with(empty)
            .expect("empty is eligible");
        let union = left
            .union_with_policy(&right, IntSetPolicy::auto())
            .expect("an empty union is eligible");
        assert!(union.shares_storage_with(&right));

        // Every policy combination, with one or both operands empty.
        let sample: Vec<i16> = vec![-128, -1, 0, 1, 63, 64, 512];
        let operands = [
            (Vec::new(), Vec::new()),
            (Vec::new(), sample.clone()),
            (sample.clone(), Vec::new()),
        ];
        let mut combinations = 0_usize;
        for (left, right) in &operands {
            for &left_policy in &PolicySelector::ALL {
                for &right_policy in &PolicySelector::ALL {
                    for &out_policy in &PolicySelector::ALL {
                        run_integer_case_strict(&IntegerAlgebraCase {
                            left: left.clone(),
                            right: right.clone(),
                            left_policy,
                            right_policy,
                            out_policy,
                            dense_budget: 512,
                            roaring_partitions: 8,
                        });
                        combinations += 1;
                    }
                }
            }
        }
        assert_eq!(combinations, 375);
    }

    #[test]
    fn integer_set_ineligible_policy_limits_are_rejected_and_preserve_input() {
        let wide_input = vec![0_i32, 10_000];
        let tight_dense = IntSetPolicy::dense().with_dense_budget(64);
        let rejected = wide_input
            .clone()
            .try_freeze_with(tight_dense)
            .expect_err("10,000-code span exceeds 64-byte dense budget");
        assert_eq!(rejected.input, wide_input);
        assert!(matches!(
            rejected.error,
            IntSetError::DenseBudgetExceeded { .. }
        ));

        let left = FrozenIntSet::try_from_iter([0_i32, 1], IntSetPolicy::dense()).unwrap();
        let right =
            FrozenIntSet::try_from_iter([10_000_i32, 10_001], IntSetPolicy::dense()).unwrap();
        let err = left
            .union_with_policy(&right, tight_dense)
            .expect_err("union span exceeds 64-byte dense output budget");
        assert!(matches!(err, IntSetError::DenseBudgetExceeded { .. }));
    }

    #[test]
    fn encoded_ranked_families_seed_corpus_replays_all_regimes() {
        let extreme_bytes =
            include_bytes!("../corpus/encoded_ranked_families/seed-extreme-words-u64-max");
        let extreme_case = decode_encoded_ranked_case(extreme_bytes).expect("extreme seed decodes");
        assert!(
            extreme_case.map_entries.iter().any(|&(k, _)| k == u64::MAX)
                && extreme_case.map_entries.iter().any(|&(k, _)| k == 0)
                && extreme_case
                    .map_entries
                    .iter()
                    .any(|&(k, _)| k == u64::from(u32::MAX)),
            "extreme seed must cover 0, u32::MAX, and u64::MAX"
        );
        check_encoded_ranked_families(extreme_bytes);

        let dense_bytes =
            include_bytes!("../corpus/encoded_ranked_families/seed-three-layout-dense-window");
        let dense_case = decode_encoded_ranked_case(dense_bytes).expect("dense seed decodes");
        assert_eq!(dense_case.primary_policy, RankedPolicySelector::Dense);
        assert!(dense_case.map_entries.iter().any(|&(k, _)| k == u64::MAX));
        check_encoded_ranked_families(dense_bytes);

        let bag_bytes =
            include_bytes!("../corpus/encoded_ranked_families/seed-bag-count-width-transitions");
        let bag_case = decode_encoded_ranked_case(bag_bytes).expect("bag seed decodes");
        assert!(bag_case.bag_left.iter().any(|&(_, c)| c == 0));
        assert!(bag_case.bag_left.iter().any(|&(_, c)| c == 256));
        assert!(bag_case.bag_left.iter().any(|&(_, c)| c == 65_536));
        assert!(
            bag_case
                .bag_left
                .iter()
                .any(|&(_, c)| c == u64::from(u32::MAX) + 1)
        );
        check_encoded_ranked_families(bag_bytes);

        let mm_bytes =
            include_bytes!("../corpus/encoded_ranked_families/seed-multimap-diamond-compose");
        let mm_case = decode_encoded_ranked_case(mm_bytes).expect("multimap seed decodes");
        assert!(!mm_case.rel_left.is_empty() && !mm_case.rel_right.is_empty());
        check_encoded_ranked_families(mm_bytes);

        let bm_bytes =
            include_bytes!("../corpus/encoded_ranked_families/seed-bimap-conflicts-and-union");
        let bm_case = decode_encoded_ranked_case(bm_bytes).expect("bimap seed decodes");
        assert!(!bm_case.bimap_left.is_empty() && !bm_case.bimap_right.is_empty());
        check_encoded_ranked_families(bm_bytes);

        let budget_bytes =
            include_bytes!("../corpus/encoded_ranked_families/seed-tight-budgets-zero-drop");
        let budget_case = decode_encoded_ranked_case(budget_bytes).expect("budget seed decodes");
        assert!(budget_case.total_budget <= 16 && budget_case.dense_budget <= 8);
        check_encoded_ranked_families(budget_bytes);

        // Replay every seed file present in the corpus directory on disk.
        let corpus_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("corpus")
            .join("encoded_ranked_families");
        let mut replayed = 0_usize;
        for entry in std::fs::read_dir(&corpus_dir).expect("corpus directory exists") {
            let path = entry.expect("dir entry").path();
            if path.is_file() {
                let bytes = std::fs::read(&path).expect("seed file readable");
                assert!(
                    decode_encoded_ranked_case(&bytes).is_some(),
                    "seed {:?} must decode",
                    path
                );
                check_encoded_ranked_families(&bytes);
                replayed += 1;
            }
        }
        assert!(replayed >= 6, "expected at least 6 committed seed files");
    }

    #[test]
    fn encoded_ranked_three_layout_and_extreme_word_parity() {
        let word_sets: &[&[u64]] = &[
            &[],
            &[0],
            &[u64::MAX],
            &[0, 1, 63, 64, 65, 511, 512, 513, 2047],
            &[65_534, 65_535, 65_536, 65_537, 65_600],
            &[
                u64::from(u32::MAX) - 64,
                u64::from(u32::MAX) - 1,
                u64::from(u32::MAX),
                u64::from(u32::MAX) + 1,
                u64::from(u32::MAX) + 64,
            ],
            &[u64::MAX - 512, u64::MAX - 64, u64::MAX - 1, u64::MAX],
            &BOUNDARY_WORDS,
        ];

        for words in word_sets {
            let mut map_entries: Vec<(u64, i16)> = words
                .iter()
                .enumerate()
                .map(|(i, &w)| (w, i16::try_from(i).unwrap() * 7 - 11))
                .collect();
            if let Some(&(first_w, _)) = map_entries.first() {
                map_entries.push((first_w, 999));
            }
            let bag_left: Vec<(u64, u64)> = words
                .iter()
                .enumerate()
                .map(|(i, &w)| (w, (i as u64 % 4) + 1))
                .collect();
            let bag_right: Vec<(u64, u64)> = words
                .iter()
                .rev()
                .take(4)
                .enumerate()
                .map(|(i, &w)| (w, (i as u64 + 2) * 100))
                .collect();
            let rel_left: Vec<(u64, u64)> =
                words.windows(2).map(|pair| (pair[0], pair[1])).collect();
            let rel_right: Vec<(u64, u64)> =
                words.windows(2).map(|pair| (pair[1], pair[0])).collect();
            let bimap_left: Vec<(u64, u64)> = words
                .iter()
                .copied()
                .zip(words.iter().rev().copied())
                .collect();

            for &primary_policy in &RankedPolicySelector::ALL {
                run_encoded_ranked_case(&EncodedRankedCase {
                    map_entries: map_entries.clone(),
                    bag_left: bag_left.clone(),
                    bag_right: bag_right.clone(),
                    seq_multimap_entries: map_entries.clone(),
                    rel_left: rel_left.clone(),
                    rel_right: rel_right.clone(),
                    bimap_left: bimap_left.clone(),
                    bimap_right: rel_left.clone(),
                    probes: words.to_vec(),
                    primary_policy,
                    secondary_policy: RankedPolicySelector::Chunked,
                    dense_budget: 4096,
                    total_budget: usize::MAX,
                });
            }
        }

        // Bounded synthetic byte sweep across cluster, policy, and budget modes.
        for step in 0_u8..48 {
            let mut synthetic = Vec::with_capacity(96);
            synthetic.extend_from_slice(&[
                step % 8,
                step,
                64,
                2,
                128,
                1,
                4,
                3,
                3,
                4,
                3,
                3,
                3,
                2,
                8,
            ]);
            for k in 0_u8..84 {
                synthetic.push(step.wrapping_add(k.wrapping_mul(13)));
            }
            check_encoded_ranked_families(&synthetic);
        }
    }

    #[test]
    fn encoded_ranked_bag_width_transitions_and_overflow_matrix() {
        use frost::BagCountOverflow;
        use frost::integer::{FrozenIntBag, IntBagBuildError, IntBagCountRepr, IntRankedPolicy};

        let transitions = [
            (vec![(10_u64, 0), (20, 0)], IntBagCountRepr::AllOne, 0_usize),
            (vec![(10, 1), (20, 1), (30, 0)], IntBagCountRepr::AllOne, 0),
            (vec![(10, 1), (20, 256)], IntBagCountRepr::U8, 2),
            (vec![(10, 256), (10, 1)], IntBagCountRepr::U16, 2),
            (vec![(10, 1), (20, 65_536)], IntBagCountRepr::U16, 4),
            (vec![(10, 65_536), (10, 1)], IntBagCountRepr::U32, 4),
            (
                vec![(10, 1), (20, u64::from(u32::MAX) + 1)],
                IntBagCountRepr::U32,
                8,
            ),
            (
                vec![(10, u64::from(u32::MAX) + 1), (10, 1)],
                IntBagCountRepr::U64,
                8,
            ),
            (vec![(u64::MAX, u64::MAX)], IntBagCountRepr::U64, 8),
        ];

        for (counts, expected_repr, expected_bytes) in transitions {
            for selector in RankedPolicySelector::FORCED {
                let bag = FrozenIntBag::try_from_counts_with_policy(
                    counts.clone(),
                    selector.to_policy(1024, usize::MAX),
                )
                .expect("transition bag builds");
                assert_eq!(bag.count_repr(), expected_repr);
                assert_eq!(bag.count_bytes(), expected_bytes);
            }
        }

        // Aggregate construction overflow preserves input (including zero-count entries).
        let raw_overflow = vec![(0_u64, 0), (1, (u64::MAX / 2) + 2), (2, (u64::MAX / 2) + 2)];
        let rejected = FrozenIntBag::try_from_counts_with_policy(
            raw_overflow.clone(),
            IntRankedPolicy::auto(),
        )
        .expect_err("aggregate u64 overflow must reject");
        assert_eq!(rejected.input, raw_overflow);
        assert_eq!(rejected.error, IntBagBuildError::Count(BagCountOverflow));

        // Disjoint near-half-MAX operands overflow `sum`, `max_union`, and
        // `absolute_difference` on aggregate total while `intersection` and
        // `difference` succeed and both operands remain intact.
        let half_plus = (u64::MAX / 2) + 4;
        let left = FrozenIntBag::try_from_counts(vec![(1_u64, half_plus)]).unwrap();
        let right = FrozenIntBag::try_from_counts(vec![(2_u64, half_plus)]).unwrap();
        assert_eq!(left.sum(&right), Err(BagCountOverflow));
        assert_eq!(left.max_union(&right), Err(BagCountOverflow));
        assert_eq!(left.absolute_difference(&right), Err(BagCountOverflow));
        assert_eq!(left.intersection(&right).unwrap().total_count(), 0);
        assert_eq!(left.difference(&right).unwrap().count(&1), half_plus);
        assert_eq!(left.count(&1), half_plus);
        assert_eq!(right.count(&2), half_plus);
    }

    #[test]
    fn encoded_ranked_multimap_csr_and_diamond_compose_matrix() {
        use frost::family::FrozenOrderedMultimap;
        use frost::integer::{FrozenIntMultimap, FrozenIntSetMultimap};

        let empty_mm: FrozenIntMultimap<u64, i16> = FrozenIntMultimap::new();
        assert_eq!(empty_mm.offsets(), &[0]);
        assert!(empty_mm.values().is_empty());

        let left_edges = vec![
            (1_u64, 100_u64),
            (1, 200),
            (1, 100),
            (2, 300),
            (u64::MAX, 200),
        ];
        let right_edges = vec![
            (100_u64, 9_u64),
            (100, 7),
            (200, 9),
            (200, u64::MAX),
            (200, 9),
        ];

        for left_sel in RankedPolicySelector::FORCED {
            if left_sel == RankedPolicySelector::Dense {
                continue; // left spans 1..=u64::MAX; covered below on clustered keys
            }
            let left = FrozenIntSetMultimap::try_from_entries_with_policy(
                left_edges.clone(),
                left_sel.to_policy(1024, usize::MAX),
            )
            .unwrap();
            let right_set = FrozenIntSetMultimap::try_from_entries(right_edges.clone()).unwrap();
            let right_seq = FrozenIntMultimap::try_from_entries(right_edges.clone()).unwrap();
            let right_ord: FrozenOrderedMultimap<u64, u64> = right_edges.iter().copied().collect();

            let c1 = left.compose(&right_set);
            let c2 = left.compose(&right_seq);
            let c3 = left.compose(&right_ord);
            assert_eq!(c1, c2);
            assert_eq!(c1, c3);
            assert_eq!(c1.get_values(&1), &[7, 9, u64::MAX]);
            assert!(!c1.contains_key(&2));
            assert_eq!(c1.get_values(&u64::MAX), &[9, u64::MAX]);
        }

        // Dense-eligible diamond at top of `u64` universe (`u64::MAX - 10..=u64::MAX`).
        let hi = u64::MAX;
        let dense_left = FrozenIntSetMultimap::try_from_entries_with_policy(
            vec![(hi - 10, hi - 5), (hi - 10, hi - 4), (hi - 2, hi - 1)],
            RankedPolicySelector::Dense.to_policy(512, usize::MAX),
        )
        .unwrap();
        let dense_right = FrozenIntSetMultimap::try_from_entries_with_policy(
            vec![(hi - 5, hi), (hi - 4, hi), (hi - 4, hi - 3)],
            RankedPolicySelector::Dense.to_policy(512, usize::MAX),
        )
        .unwrap();
        let composed = dense_left.compose(&dense_right);
        assert_eq!(composed.get_values(&(hi - 10)), &[hi - 3, hi]);
        assert!(!composed.contains_key(&(hi - 2)));
    }

    #[test]
    fn encoded_ranked_bimap_and_budget_zero_drop_recovery() {
        use std::cell::Cell;
        use std::rc::Rc;

        use frost::bimap::{BimapEngine, BimapError, SidePlanCause};
        use frost::family::OrderedBimapSide;
        use frost::integer::{
            EncodedBimapSide, FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSetMultimap,
            IntBagBuildError, IntRankedPolicy,
        };

        type FaultyBimap =
            BimapEngine<EncodedBimapSide<FaultyWordKey>, OrderedBimapSide<DropTrackedOrdVal>>;
        type NonMonoBimap =
            BimapEngine<EncodedBimapSide<NonMonotonicWordKey>, OrderedBimapSide<DropTrackedOrdVal>>;

        // 1. Faulty codec (`InvalidCode`, `CodecRoundTrip`, `NonMonotonicEncoding`)
        // across Map, Bag (even with count 0!), Multimap, SetMultimap, and Bimap with 0 drops.
        let drops = Rc::new(Cell::new(0_usize));
        let bad_map_in = vec![
            (FaultyWordKey(1), DropTrackedVal::new(10, &drops)),
            (
                FaultyWordKey(FaultyWordKey::INVALID_SENTINEL),
                DropTrackedVal::new(20, &drops),
            ),
        ];
        let ptr = bad_map_in.as_ptr();
        let rej_map = FrozenIntMap::try_from_entries(bad_map_in).expect_err("invalid word");
        assert_eq!(drops.get(), 0);
        assert_eq!(rej_map.input.as_ptr(), ptr);
        assert_eq!(rej_map.error, IntSetError::InvalidCode { index: 1 });
        drop(rej_map);
        assert_eq!(drops.get(), 2);

        // Zero-count entry in `FrozenIntBag` still validates its key codec and preserves input!
        let bad_bag_in = vec![
            (FaultyWordKey(5), 3_u64),
            (FaultyWordKey(FaultyWordKey::ROUNDTRIP_SENTINEL), 0),
        ];
        let rej_bag =
            FrozenIntBag::try_from_counts(bad_bag_in.clone()).expect_err("roundtrip violation");
        assert_eq!(rej_bag.input, bad_bag_in);
        assert_eq!(
            rej_bag.error,
            IntBagBuildError::Keys(IntSetError::CodecRoundTrip { index: 1 })
        );

        // Non-monotonic codec in `FrozenIntMultimap`, `FrozenIntSetMultimap`, and `BimapEngine`.
        let drops_mm = Rc::new(Cell::new(0_usize));
        let non_mono_mm = vec![
            (NonMonotonicWordKey(20), DropTrackedVal::new(1, &drops_mm)),
            (NonMonotonicWordKey(10), DropTrackedVal::new(2, &drops_mm)),
        ];
        let mm_ptr = non_mono_mm.as_ptr();
        let rej_mm = FrozenIntMultimap::try_from_entries(non_mono_mm).expect_err("non-monotonic");
        assert_eq!(drops_mm.get(), 0);
        assert_eq!(rej_mm.input.as_ptr(), mm_ptr);
        assert_eq!(rej_mm.error, IntSetError::NonMonotonicEncoding { index: 1 });
        drop(rej_mm);

        let drops_smm = Rc::new(Cell::new(0_usize));
        let non_mono_smm = vec![
            (
                NonMonotonicWordKey(20),
                DropTrackedOrdVal::new(1, 1, &drops_smm),
            ),
            (
                NonMonotonicWordKey(10),
                DropTrackedOrdVal::new(2, 2, &drops_smm),
            ),
        ];
        let rej_smm =
            FrozenIntSetMultimap::try_from_entries(non_mono_smm).expect_err("non-monotonic");
        assert_eq!(drops_smm.get(), 0);
        assert_eq!(
            rej_smm.error,
            IntSetError::NonMonotonicEncoding { index: 1 }
        );
        drop(rej_smm);

        let drops_bm = Rc::new(Cell::new(0_usize));
        let faulty_bm_in = vec![
            (FaultyWordKey(1), DropTrackedOrdVal::new(10, 1, &drops_bm)),
            (
                FaultyWordKey(FaultyWordKey::INVALID_SENTINEL),
                DropTrackedOrdVal::new(20, 2, &drops_bm),
            ),
        ];
        let bm_ptr = faulty_bm_in.as_ptr();
        let rej_bm = FaultyBimap::try_from_pairs_with(&IntRankedPolicy::auto(), &(), faulty_bm_in)
            .expect_err("domain invalid");
        assert_eq!(drops_bm.get(), 0);
        assert_eq!(rej_bm.input.as_ptr(), bm_ptr);
        assert_eq!(
            rej_bm.error,
            BimapError::LeftInvalid {
                index: 1,
                cause: SidePlanCause::Domain,
            }
        );
        drop(rej_bm);

        let drops_nbm = Rc::new(Cell::new(0_usize));
        let non_mono_bm_in = vec![
            (
                NonMonotonicWordKey(20),
                DropTrackedOrdVal::new(10, 1, &drops_nbm),
            ),
            (
                NonMonotonicWordKey(10),
                DropTrackedOrdVal::new(20, 2, &drops_nbm),
            ),
        ];
        let rej_nbm =
            NonMonoBimap::try_from_pairs_with(&IntRankedPolicy::auto(), &(), non_mono_bm_in)
                .expect_err("codec non-monotonic");
        assert_eq!(drops_nbm.get(), 0);
        assert_eq!(
            rej_nbm.error,
            BimapError::LeftInvalid {
                index: 0,
                cause: SidePlanCause::Codec,
            }
        );
        drop(rej_nbm);
    }
}
