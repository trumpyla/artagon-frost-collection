//! Parameterized boundary contract, `[MAP-LIFT]`, `[MAP-REP]`, `!Clone`
//! zero-drop recovery, and `BTreeMap` truth-oracle tests for [`MapView`],
//! [`MapSource`], [`Aligned`], and stored map algebra on [`FrozenOrderedMap`]
//! and (`std`) [`FrozenHashMap`] (`ADR-0022`, `ADR-0027`, `frost-6am.6`).
#![forbid(unsafe_code)]
#![allow(
    clippy::too_many_lines,
    clippy::mutable_key_type,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "contract conformance tests use compact matrix names, small bounded integer conversions, and DropTracked keys with atomic drop counters"
)]

use core::cell::Cell;
use core::cmp::Ordering;
#[cfg(feature = "std")]
use core::hash::BuildHasher;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_stored::adaptive::AdaptiveOrderedMap;
use frost_stored::family::{FrozenOrderedMap, MutableOrderedMap};
use frost_stored::map_algebra::{Aligned, map_view};
use frost_stored::{Frozen, SealExt};
use frost_test_support::contracts::{BOUNDARY_SIZES, TaggedKey};
use frost_test_support::trackers::{DropTracked, DropTracker};

#[cfg(feature = "std")]
use frost_stored::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
#[cfg(feature = "std")]
use frost_stored::family::{FrozenHashMap, MutableHashMap};
#[cfg(feature = "std")]
use frost_test_support::contracts::{ConstantBuildHasher, DeterministicBuildHasher};
#[cfg(feature = "std")]
use std::collections::HashMap;

/// Custom `BuildHasher` that implements neither `Clone` nor `Default` to prove
/// `FrozenHashMap::into_union_with` and `into_try_union_with*` preserve `S`
/// without cloning or recreating it.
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

/// Non-`Clone` `Ord`-only value type for testing non-`Clone` borrowed `align_with`.
#[derive(Debug, PartialEq, Eq)]
struct NoCloneVal(u64);

/// `Ord`-only key without `Clone`, `Hash`, `Default`, or `Debug`.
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

type TaggedU64 = TaggedKey<u64, u32>;

fn key_tags_ord<V>(map: &FrozenOrderedMap<TaggedU64, V>) -> Vec<(u64, u32)> {
    map.iter().map(|(k, _)| (*k.key(), *k.tag())).collect()
}

#[cfg(feature = "std")]
fn key_tags_hash<V, S>(map: &FrozenHashMap<TaggedU64, V, S>) -> Vec<(u64, u32)> {
    let mut tags: Vec<_> = map.iter().map(|(k, _)| (*k.key(), *k.tag())).collect();
    tags.sort_unstable();
    tags
}

fn make_boundary_entries(n: usize, step: u64, offset: u64, val_base: u64) -> Vec<(u64, u64)> {
    (0..n as u64)
        .map(|i| (i * step + offset, val_base + i * 3))
        .collect()
}

fn to_btree_ordered<K: Ord + Clone, V: Clone>(map: &FrozenOrderedMap<K, V>) -> BTreeMap<K, V> {
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[cfg(feature = "std")]
fn to_btree_hash<K: Ord + Clone, V: Clone, S>(map: &FrozenHashMap<K, V, S>) -> BTreeMap<K, V> {
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn oracle_union_with(
    a: &BTreeMap<u64, u64>,
    b: &BTreeMap<u64, u64>,
    mut f: impl FnMut(&u64, &u64, &u64) -> Option<u64>,
) -> BTreeMap<u64, u64> {
    let mut out = BTreeMap::new();
    for (k, lv) in a {
        match b.get(k) {
            Some(rv) => {
                if let Some(v) = f(k, lv, rv) {
                    out.insert(*k, v);
                }
            }
            None => {
                out.insert(*k, *lv);
            }
        }
    }
    for (k, rv) in b {
        if !a.contains_key(k) {
            out.insert(*k, *rv);
        }
    }
    out
}

fn oracle_align_with<W>(
    a: &BTreeMap<u64, u64>,
    b: &BTreeMap<u64, i64>,
    mut f: impl FnMut(&u64, Aligned<&u64, &i64>) -> Option<W>,
) -> BTreeMap<u64, W> {
    let mut out = BTreeMap::new();
    for (k, lv) in a {
        let aligned = match b.get(k) {
            Some(ru) => Aligned::Both(lv, ru),
            None => Aligned::Left(lv),
        };
        if let Some(w) = f(k, aligned) {
            out.insert(*k, w);
        }
    }
    for (k, ru) in b {
        if !a.contains_key(k)
            && let Some(w) = f(k, Aligned::Right(ru))
        {
            out.insert(*k, w);
        }
    }
    out
}

// ===========================================================================
// 1. Boundary & BTreeMap truth-oracle parity for `FrozenOrderedMap`
// ===========================================================================

#[test]
fn ordered_map_algebra_matches_btree_oracle_across_boundaries() {
    for &nl in &BOUNDARY_SIZES {
        for &nr in &BOUNDARY_SIZES {
            let left_vec = make_boundary_entries(nl, 2, 0, 10);
            let right_vec = make_boundary_entries(nr, 3, 0, 100);
            let right_i64_vec: Vec<(u64, i64)> =
                right_vec.iter().map(|&(k, v)| (k, -(v as i64))).collect();

            let a_oracle: BTreeMap<u64, u64> = left_vec.iter().copied().collect();
            let b_oracle: BTreeMap<u64, u64> = right_vec.iter().copied().collect();
            let b_i64_oracle: BTreeMap<u64, i64> = right_i64_vec.iter().copied().collect();

            let a: FrozenOrderedMap<u64, u64> = left_vec.iter().copied().collect();
            let b: FrozenOrderedMap<u64, u64> = right_vec.iter().copied().collect();
            let b_i64: FrozenOrderedMap<u64, i64> = right_i64_vec.iter().copied().collect();

            // `merge_left` & `merge_right`
            assert_eq!(
                to_btree_ordered(&a.merge_left(&b)),
                oracle_union_with(&a_oracle, &b_oracle, |_, &lv, _| Some(lv)),
                "merge_left mismatch for ({nl}, {nr})"
            );
            assert_eq!(
                to_btree_ordered(&a.merge_right(&b)),
                oracle_union_with(&a_oracle, &b_oracle, |_, _, &rv| Some(rv)),
                "merge_right mismatch for ({nl}, {nr})"
            );

            // `union_with` (total collision resolver, ascending callback order)
            let mut visited_collisions = Vec::new();
            let u = a.union_with(&b, |&k, &lv, &rv| {
                visited_collisions.push(k);
                lv.wrapping_add(rv)
            });
            assert!(visited_collisions.windows(2).all(|w| w[0] < w[1]));
            let expected_collisions: Vec<u64> = a_oracle
                .keys()
                .filter(|k| b_oracle.contains_key(*k))
                .copied()
                .collect();
            assert_eq!(visited_collisions, expected_collisions);
            assert_eq!(
                to_btree_ordered(&u),
                oracle_union_with(&a_oracle, &b_oracle, |_, &lv, &rv| Some(
                    lv.wrapping_add(rv)
                ))
            );

            // `union_with_partial` (deletes collisions when `k % 6 == 0`)
            let up = a.union_with_partial(&b, |&k, &lv, &rv| {
                (k % 6 != 0).then_some(lv.wrapping_mul(2).wrapping_add(rv))
            });
            assert_eq!(
                to_btree_ordered(&up),
                oracle_union_with(&a_oracle, &b_oracle, |&k, &lv, &rv| {
                    (k % 6 != 0).then_some(lv.wrapping_mul(2).wrapping_add(rv))
                })
            );

            // `try_union_with` & `try_union_with_partial` success paths
            let tu = a
                .try_union_with(&b, |_, &lv, &rv| Ok::<u64, u64>(lv + rv))
                .expect("try_union_with ok");
            assert_eq!(tu, u);
            let tup = a
                .try_union_with_partial(&b, |&k, &lv, &rv| {
                    Ok::<Option<u64>, u64>((k % 6 != 0).then_some(lv * 2 + rv))
                })
                .expect("try_union_with_partial ok");
            assert_eq!(tup, up);

            // `align_with` & `try_align_with` (heterogeneous `u64` / `i64` -> `i64`, ascending union order)
            let mut visited_union = Vec::new();
            let aligned = a.align_with(&b_i64, |&k, slot| {
                visited_union.push(k);
                match slot {
                    Aligned::Left(&l) => Some(l as i64),
                    Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                    Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                }
            });
            assert!(visited_union.windows(2).all(|w| w[0] < w[1]));
            let expected_union: Vec<u64> = a_oracle
                .keys()
                .chain(b_i64_oracle.keys())
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            assert_eq!(visited_union, expected_union);
            let expected_aligned =
                oracle_align_with(&a_oracle, &b_i64_oracle, |_, slot| match slot {
                    Aligned::Left(&l) => Some(l as i64),
                    Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                    Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                });
            assert_eq!(to_btree_ordered(&aligned), expected_aligned);

            let try_aligned = a
                .try_align_with(&b_i64, |_, slot| {
                    Ok::<Option<i64>, ()>(match slot {
                        Aligned::Left(&l) => Some(l as i64),
                        Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                        Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                    })
                })
                .expect("try_align_with ok");
            assert_eq!(try_aligned, aligned);

            // Joins and key restrictions
            let ij = a.inner_join(&b_i64);
            let exp_ij: BTreeMap<u64, (u64, i64)> = a_oracle
                .iter()
                .filter_map(|(&k, &lv)| b_i64_oracle.get(&k).map(|&ru| (k, (lv, ru))))
                .collect();
            assert_eq!(to_btree_ordered(&ij), exp_ij);

            let lj = a.left_join(&b_i64);
            let exp_lj: BTreeMap<u64, (u64, Option<i64>)> = a_oracle
                .iter()
                .map(|(&k, &lv)| (k, (lv, b_i64_oracle.get(&k).copied())))
                .collect();
            assert_eq!(to_btree_ordered(&lj), exp_lj);

            let fj = a.full_join(&b_i64);
            let exp_fj = oracle_align_with(&a_oracle, &b_i64_oracle, |_, slot| Some(slot.copied()));
            assert_eq!(to_btree_ordered(&fj), exp_fj);

            let ik = a.intersection_by_key(&b_i64);
            let exp_ik: BTreeMap<u64, u64> = a_oracle
                .iter()
                .filter(|(k, _)| b_i64_oracle.contains_key(*k))
                .map(|(&k, &v)| (k, v))
                .collect();
            assert_eq!(to_btree_ordered(&ik), exp_ik);

            let dk = a.difference_by_key(&b_i64);
            let exp_dk: BTreeMap<u64, u64> = a_oracle
                .iter()
                .filter(|(k, _)| !b_i64_oracle.contains_key(*k))
                .map(|(&k, &v)| (k, v))
                .collect();
            assert_eq!(to_btree_ordered(&dk), exp_dk);

            // Consuming variants match borrowed results identically.
            assert_eq!(
                a.clone().into_union_with(b.clone(), |_, &lv, &rv| lv + rv),
                u
            );
            assert_eq!(
                a.clone()
                    .into_try_union_with(b.clone(), |_, &lv, &rv| Ok::<u64, ()>(lv + rv))
                    .expect("into_try_union_with ok"),
                u
            );
            assert_eq!(
                a.clone()
                    .into_try_union_with_partial(b.clone(), |&k, &lv, &rv| {
                        Ok::<Option<u64>, ()>((k % 6 != 0).then_some(lv * 2 + rv))
                    })
                    .expect("into_try_union_with_partial ok"),
                up
            );
            assert_eq!(
                a.clone()
                    .into_align_with(b_i64.clone(), |_, slot| match slot {
                        Aligned::Left(&l) => Some(l as i64),
                        Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                        Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                    }),
                aligned
            );
            assert_eq!(a.clone().into_inner_join(b_i64.clone()), ij);
            assert_eq!(a.clone().into_left_join(b_i64.clone()), lj);
            assert_eq!(a.clone().into_full_join(b_i64.clone()), fj);
        }
    }
}

// ===========================================================================
// 2. Boundary & BTreeMap truth-oracle parity for `FrozenHashMap` (`std`)
// ===========================================================================

#[cfg(feature = "std")]
#[test]
fn hash_map_algebra_matches_btree_oracle_across_boundaries_and_hashers() {
    for &nl in &BOUNDARY_SIZES {
        for &nr in &BOUNDARY_SIZES {
            let left_vec = make_boundary_entries(nl, 2, 0, 10);
            let right_vec = make_boundary_entries(nr, 3, 0, 100);
            let right_i64_vec: Vec<(u64, i64)> =
                right_vec.iter().map(|&(k, v)| (k, -(v as i64))).collect();

            let a_oracle: BTreeMap<u64, u64> = left_vec.iter().copied().collect();
            let b_oracle: BTreeMap<u64, u64> = right_vec.iter().copied().collect();
            let b_i64_oracle: BTreeMap<u64, i64> = right_i64_vec.iter().copied().collect();

            // Deliberately use distinct hashers (`DeterministicBuildHasher` vs `ConstantBuildHasher`!).
            let a = FrozenHashMap::from_iter_with_hasher(
                left_vec.iter().copied(),
                DeterministicBuildHasher::new(0x1111),
            );
            let b = FrozenHashMap::from_iter_with_hasher(
                right_vec.iter().copied(),
                ConstantBuildHasher::default(),
            );
            let b_i64 = FrozenHashMap::from_iter_with_hasher(
                right_i64_vec.iter().copied(),
                ConstantBuildHasher::default(),
            );

            assert_eq!(
                to_btree_hash(&a.merge_left(&b)),
                oracle_union_with(&a_oracle, &b_oracle, |_, &lv, _| Some(lv))
            );
            assert_eq!(
                to_btree_hash(&a.merge_right(&b)),
                oracle_union_with(&a_oracle, &b_oracle, |_, _, &rv| Some(rv))
            );

            let collision_calls = Cell::new(0_usize);
            let u = a.union_with(&b, |_, &lv, &rv| {
                collision_calls.set(collision_calls.get() + 1);
                lv + rv
            });
            let expected_collisions = a_oracle
                .keys()
                .filter(|k| b_oracle.contains_key(*k))
                .count();
            assert_eq!(collision_calls.get(), expected_collisions);
            assert_eq!(
                to_btree_hash(&u),
                oracle_union_with(&a_oracle, &b_oracle, |_, &lv, &rv| Some(lv + rv))
            );

            let up = a.union_with_partial(&b, |&k, &lv, &rv| (k % 6 != 0).then_some(lv * 2 + rv));
            assert_eq!(
                to_btree_hash(&up),
                oracle_union_with(&a_oracle, &b_oracle, |&k, &lv, &rv| {
                    (k % 6 != 0).then_some(lv * 2 + rv)
                })
            );

            assert_eq!(
                a.try_union_with(&b, |_, &lv, &rv| Ok::<u64, ()>(lv + rv))
                    .expect("hash try_union_with ok"),
                u
            );
            assert_eq!(
                a.try_union_with_partial(&b, |&k, &lv, &rv| {
                    Ok::<Option<u64>, ()>((k % 6 != 0).then_some(lv * 2 + rv))
                })
                .expect("hash try_union_with_partial ok"),
                up
            );

            let union_calls = Cell::new(0_usize);
            let aligned = a.align_with(&b_i64, |_, slot| {
                union_calls.set(union_calls.get() + 1);
                match slot {
                    Aligned::Left(&l) => Some(l as i64),
                    Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                    Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                }
            });
            let union_size = a_oracle
                .keys()
                .chain(b_i64_oracle.keys())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            assert_eq!(union_calls.get(), union_size);
            let expected_aligned =
                oracle_align_with(&a_oracle, &b_i64_oracle, |_, slot| match slot {
                    Aligned::Left(&l) => Some(l as i64),
                    Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                    Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                });
            assert_eq!(to_btree_hash(&aligned), expected_aligned);
            assert_eq!(
                a.try_align_with(&b_i64, |_, slot| {
                    Ok::<Option<i64>, ()>(match slot {
                        Aligned::Left(&l) => Some(l as i64),
                        Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                        Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                    })
                })
                .expect("hash try_align_with ok"),
                aligned
            );

            // Joins & key restrictions
            let ij = a.inner_join(&b_i64);
            let lj = a.left_join(&b_i64);
            let fj = a.full_join(&b_i64);
            let ik = a.intersection_by_key(&b_i64);
            let dk = a.difference_by_key(&b_i64);

            assert_eq!(
                to_btree_hash(&ij),
                a_oracle
                    .iter()
                    .filter_map(|(&k, &lv)| b_i64_oracle.get(&k).map(|&ru| (k, (lv, ru))))
                    .collect()
            );
            assert_eq!(
                to_btree_hash(&lj),
                a_oracle
                    .iter()
                    .map(|(&k, &lv)| (k, (lv, b_i64_oracle.get(&k).copied())))
                    .collect()
            );
            assert_eq!(
                to_btree_hash(&fj),
                oracle_align_with(&a_oracle, &b_i64_oracle, |_, slot| Some(slot.copied()))
            );
            assert_eq!(
                to_btree_hash(&ik),
                a_oracle
                    .iter()
                    .filter(|(k, _)| b_i64_oracle.contains_key(*k))
                    .map(|(&k, &v)| (k, v))
                    .collect()
            );
            assert_eq!(
                to_btree_hash(&dk),
                a_oracle
                    .iter()
                    .filter(|(k, _)| !b_i64_oracle.contains_key(*k))
                    .map(|(&k, &v)| (k, v))
                    .collect()
            );

            // Consuming variants match borrowed results identically.
            assert_eq!(
                a.clone().into_union_with(b.clone(), |_, &lv, &rv| lv + rv),
                u
            );
            assert_eq!(
                a.clone()
                    .into_try_union_with(b.clone(), |_, &lv, &rv| Ok::<u64, ()>(lv + rv))
                    .expect("hash into_try_union_with ok"),
                u
            );
            assert_eq!(
                a.clone()
                    .into_try_union_with_partial(b.clone(), |&k, &lv, &rv| {
                        Ok::<Option<u64>, ()>((k % 6 != 0).then_some(lv * 2 + rv))
                    })
                    .expect("hash into_try_union_with_partial ok"),
                up
            );
            assert_eq!(
                a.clone()
                    .into_align_with(b_i64.clone(), |_, slot| match slot {
                        Aligned::Left(&l) => Some(l as i64),
                        Aligned::Right(&r) => (r % 2 == 0).then_some(r),
                        Aligned::Both(&l, &r) => ((l as i64 + r) != 0).then_some(l as i64 + r),
                    }),
                aligned
            );
            assert_eq!(a.clone().into_inner_join(b_i64.clone()), ij);
            assert_eq!(a.clone().into_left_join(b_i64.clone()), lj);
            assert_eq!(a.clone().into_full_join(b_i64.clone()), fj);
        }
    }
}

// ===========================================================================
// 3. `[MAP-LIFT]` laws, counterexamples, present-`None`, and error short-circuiting
// ===========================================================================

#[test]
fn map_lift_laws_counterexamples_option_payloads_and_error_short_circuit() {
    let empty: FrozenOrderedMap<u64, u64> = FrozenOrderedMap::default();
    let a: FrozenOrderedMap<u64, u64> = [(1, 10), (2, 20)].into_iter().collect();
    let b: FrozenOrderedMap<u64, u64> = [(2, 3), (3, 30)].into_iter().collect();
    let c: FrozenOrderedMap<u64, u64> = [(1, 5), (2, 2), (4, 40)].into_iter().collect();

    // Empty is two-sided identity for total `union_with`.
    assert_eq!(a.union_with(&empty, |_, &x, &y| x + y), a);
    assert_eq!(empty.union_with(&a, |_, &x, &y| x + y), a);
    // Associative total resolver `+` lifts associatively.
    assert_eq!(
        a.union_with(&b, |_, &x, &y| x + y)
            .union_with(&c, |_, &x, &y| x + y),
        a.union_with(&b.union_with(&c, |_, &x, &y| x + y), |_, &x, &y| x + y)
    );
    // `merge_left` and `merge_right` are associative & idempotent.
    assert_eq!(a.merge_left(&a), a);
    assert_eq!(a.merge_right(&a), a);
    assert_eq!(
        a.merge_left(&b).merge_left(&c),
        a.merge_left(&b.merge_left(&c))
    );
    assert_eq!(
        a.merge_right(&b).merge_right(&c),
        a.merge_right(&b.merge_right(&c))
    );

    // Deleting resolver counterexample (`maps.md` §2): `(A ⊕ A) ⊕ B != A ⊕ (A ⊕ B)`.
    let m0: FrozenOrderedMap<u64, u64> = [(1, 0)].into_iter().collect();
    let m1: FrozenOrderedMap<u64, u64> = [(1, 1)].into_iter().collect();
    let del_eq = |_: &u64, &v: &u64, &w: &u64| (v != w).then_some(v);
    assert_eq!(
        m0.union_with_partial(&m0, del_eq)
            .union_with_partial(&m1, del_eq),
        m1
    );
    assert!(
        m0.union_with_partial(&m0.union_with_partial(&m1, del_eq), del_eq)
            .is_empty()
    );

    // Non-associative subtraction resolver: `(10 - 3) - 2 = 5 != 10 - (3 - 2) = 9`.
    let ten: FrozenOrderedMap<u64, u64> = [(1, 10)].into_iter().collect();
    let three: FrozenOrderedMap<u64, u64> = [(1, 3)].into_iter().collect();
    let two: FrozenOrderedMap<u64, u64> = [(1, 2)].into_iter().collect();
    assert_eq!(
        ten.union_with(&three, |_, &x, &y| x - y)
            .union_with(&two, |_, &x, &y| x - y)
            .get(&1),
        Some(&5)
    );
    assert_eq!(
        ten.union_with(&three.union_with(&two, |_, &x, &y| x - y), |_, &x, &y| x
            - y)
            .get(&1),
        Some(&9)
    );

    // Present `Some(None)` is distinct from absent `None`.
    let opt_l: FrozenOrderedMap<u64, Option<u64>> =
        [(1, None), (2, Some(20))].into_iter().collect();
    let opt_r: FrozenOrderedMap<u64, Option<u64>> =
        [(2, None), (3, Some(30))].into_iter().collect();
    let opt_aligned: FrozenOrderedMap<u64, Option<u64>> =
        opt_l.align_with(&opt_r, |_, slot| match slot {
            Aligned::Left(&v) => Some(v),    // key 1 -> Some(None) (present!)
            Aligned::Both(_, &w) => Some(w), // key 2 -> Some(None) (present!)
            Aligned::Right(_) => None,       // key 3 -> omitted!
        });
    assert_eq!(opt_aligned.get(&1), Some(&None));
    assert_eq!(opt_aligned.get(&2), Some(&None));
    assert_eq!(opt_aligned.get(&3), None);

    // Borrowed `try_union_with` and `try_align_with` short-circuit on first error
    // across `Left`, `Right`, `Both`, trailing left, and trailing right!
    let l_ord: FrozenOrderedMap<u64, NoCloneVal> = [
        (1, NoCloneVal(1)),
        (3, NoCloneVal(3)),
        (6, NoCloneVal(6)),
        (7, NoCloneVal(7)),
    ]
    .into_iter()
    .collect();
    let r_ord: FrozenOrderedMap<u64, NoCloneVal> =
        [(2, NoCloneVal(2)), (3, NoCloneVal(30)), (5, NoCloneVal(5))]
            .into_iter()
            .collect();

    for fail_key in [1_u64, 2, 3, 5, 6, 7] {
        let mut seen = Vec::new();
        let res = l_ord.try_align_with(&r_ord, |&k, _| -> Result<Option<u64>, u64> {
            seen.push(k);
            if k == fail_key { Err(k) } else { Ok(Some(k)) }
        });
        assert_eq!(res, Err(fail_key));
        assert_eq!(seen.last().copied(), Some(fail_key));
    }
    // Also test trailing right-only error (`r` extends past `l`).
    let l_short: FrozenOrderedMap<u64, u64> = [(1, 1)].into_iter().collect();
    let r_long: FrozenOrderedMap<u64, u64> = [(1, 10), (4, 40), (9, 90)].into_iter().collect();
    let err_tail_r = l_short.try_align_with(&r_long, |&k, _| -> Result<Option<u64>, u64> {
        if k == 9 { Err(9) } else { Ok(Some(k)) }
    });
    assert_eq!(err_tail_r, Err(9));

    // Borrowed `try_union_with` short-circuit on collision.
    let calls = Cell::new(0_usize);
    let u_err = a.try_union_with(&c, |&k, _, _| -> Result<u64, u64> {
        calls.set(calls.get() + 1);
        if k == 1 { Err(1) } else { Ok(0) }
    });
    assert_eq!(u_err, Err(1));
    assert_eq!(calls.get(), 1);

    // Borrowed `FrozenHashMap` error short-circuiting on `Left`, `Both`, and `Right`.
    #[cfg(feature = "std")]
    {
        let hl: FrozenHashMap<u64, u64> = [(1, 10), (2, 20)].into_iter().collect();
        let hr: FrozenHashMap<u64, u64> = [(2, 200), (3, 300)].into_iter().collect();
        assert_eq!(
            hl.try_union_with(&hr, |&k, _, _| Err::<u64, u64>(k)),
            Err(2)
        );
        for target in [1_u64, 2, 3] {
            let err =
                hl.try_align_with(&hr, |&k, _| if k == target { Err(k) } else { Ok(Some(k)) });
            assert_eq!(err, Err(target));
        }
    }
}

// ===========================================================================
// 4. `[MAP-REP]` left-key representative retention across all operations
// ===========================================================================

#[test]
fn map_rep_retains_left_key_representative_on_overlap_and_right_on_right_only() {
    let k_l = |id: u64| TaggedU64::new(id, 1);
    let k_r = |id: u64| TaggedU64::new(id, 2);

    let left_ord: FrozenOrderedMap<TaggedU64, u64> =
        [(k_l(1), 10), (k_l(2), 20)].into_iter().collect();
    let right_ord: FrozenOrderedMap<TaggedU64, u64> =
        [(k_r(2), 200), (k_r(3), 300)].into_iter().collect();

    // Even `merge_right` takes right value (200) while keeping LEFT key tag (1)!
    let mr = left_ord.merge_right(&right_ord);
    assert_eq!(key_tags_ord(&mr), vec![(1, 1), (2, 1), (3, 2)]);
    assert_eq!(mr.get(&k_l(2)), Some(&200));

    assert_eq!(
        key_tags_ord(&left_ord.merge_left(&right_ord)),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.union_with(&right_ord, |k, &lv, &rv| {
            assert_eq!(*k.tag(), 1);
            lv + rv
        })),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.union_with_partial(&right_ord, |k, &lv, &rv| {
            assert_eq!(*k.tag(), 1);
            Some(lv + rv)
        })),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.align_with(&right_ord, |k, slot| {
            match slot {
                Aligned::Left(_) | Aligned::Both(_, _) => assert_eq!(*k.tag(), 1),
                Aligned::Right(_) => assert_eq!(*k.tag(), 2),
            }
            Some(1_u8)
        })),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(key_tags_ord(&left_ord.inner_join(&right_ord)), vec![(2, 1)]);
    assert_eq!(
        key_tags_ord(&left_ord.left_join(&right_ord)),
        vec![(1, 1), (2, 1)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.full_join(&right_ord)),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.intersection_by_key(&right_ord)),
        vec![(2, 1)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.difference_by_key(&right_ord)),
        vec![(1, 1)]
    );

    // Consuming ordered operations also preserve `[MAP-REP]`.
    assert_eq!(
        key_tags_ord(
            &left_ord
                .clone()
                .into_union_with(right_ord.clone(), |_, &a, &b| a + b)
        ),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(
        key_tags_ord(
            &left_ord
                .clone()
                .into_align_with(right_ord.clone(), |_, _| Some(1_u8))
        ),
        vec![(1, 1), (2, 1), (3, 2)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.clone().into_inner_join(right_ord.clone())),
        vec![(2, 1)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.clone().into_left_join(right_ord.clone())),
        vec![(1, 1), (2, 1)]
    );
    assert_eq!(
        key_tags_ord(&left_ord.clone().into_full_join(right_ord.clone())),
        vec![(1, 1), (2, 1), (3, 2)]
    );

    // Hash map `[MAP-REP]` check under `std`.
    #[cfg(feature = "std")]
    {
        let left_h: FrozenHashMap<TaggedU64, u64> =
            [(k_l(1), 10), (k_l(2), 20)].into_iter().collect();
        let right_h: FrozenHashMap<TaggedU64, u64> =
            [(k_r(2), 200), (k_r(3), 300)].into_iter().collect();

        let mr_h = left_h.merge_right(&right_h);
        assert_eq!(key_tags_hash(&mr_h), vec![(1, 1), (2, 1), (3, 2)]);
        assert_eq!(mr_h.get(&k_l(2)), Some(&200));
        assert_eq!(
            key_tags_hash(&left_h.merge_left(&right_h)),
            vec![(1, 1), (2, 1), (3, 2)]
        );
        assert_eq!(
            key_tags_hash(&left_h.union_with(&right_h, |k, &lv, &rv| {
                assert_eq!(*k.tag(), 1);
                lv + rv
            })),
            vec![(1, 1), (2, 1), (3, 2)]
        );
        assert_eq!(
            key_tags_hash(&left_h.align_with(&right_h, |k, slot| {
                match slot {
                    Aligned::Left(_) | Aligned::Both(_, _) => assert_eq!(*k.tag(), 1),
                    Aligned::Right(_) => assert_eq!(*k.tag(), 2),
                }
                Some(1_u8)
            })),
            vec![(1, 1), (2, 1), (3, 2)]
        );
        assert_eq!(key_tags_hash(&left_h.inner_join(&right_h)), vec![(2, 1)]);
        assert_eq!(
            key_tags_hash(&left_h.left_join(&right_h)),
            vec![(1, 1), (2, 1)]
        );
        assert_eq!(
            key_tags_hash(&left_h.full_join(&right_h)),
            vec![(1, 1), (2, 1), (3, 2)]
        );
        assert_eq!(
            key_tags_hash(&left_h.intersection_by_key(&right_h)),
            vec![(2, 1)]
        );
        assert_eq!(
            key_tags_hash(&left_h.difference_by_key(&right_h)),
            vec![(1, 1)]
        );
        assert_eq!(
            key_tags_hash(
                &left_h
                    .clone()
                    .into_union_with(right_h.clone(), |_, &a, &b| a + b)
            ),
            vec![(1, 1), (2, 1), (3, 2)]
        );
        assert_eq!(
            key_tags_hash(
                &left_h
                    .clone()
                    .into_align_with(right_h.clone(), |_, _| Some(1_u8))
            ),
            vec![(1, 1), (2, 1), (3, 2)]
        );
        assert_eq!(
            key_tags_hash(&left_h.clone().into_inner_join(right_h.clone())),
            vec![(2, 1)]
        );
        assert_eq!(
            key_tags_hash(&left_h.clone().into_left_join(right_h.clone())),
            vec![(1, 1), (2, 1)]
        );
        assert_eq!(
            key_tags_hash(&left_h.clone().into_full_join(right_h.clone())),
            vec![(1, 1), (2, 1), (3, 2)]
        );
    }
}

// ===========================================================================
// 5. `!Clone` zero-drop recovery & unwind conservation (`FrozenOrderedMap`)
// ===========================================================================

#[test]
fn ordered_consuming_fallible_zero_drop_recovery_and_unwind() {
    type TrackedMap = FrozenOrderedMap<DropTracked<u64>, DropTracked<u64>>;

    let build_pair = |tracker: &DropTracker| -> (TrackedMap, TrackedMap) {
        // Left: {1, 2, 4, 6, 8}; Right: {2, 3, 4, 5, 9}
        let l: TrackedMap = [1, 2, 4, 6, 8]
            .into_iter()
            .map(|k| (tracker.track(k), tracker.track(k * 10)))
            .collect();
        let r: TrackedMap = [2, 3, 4, 5, 9]
            .into_iter()
            .map(|k| (tracker.track(k), tracker.track(k * 100)))
            .collect();
        (l, r)
    };

    // 5a. `into_try_union_with` failing on collision 2 and collision 4 => ZERO input drops!
    for fail_k in [2_u64, 4] {
        let tracker = DropTracker::default();
        let (l, r) = build_pair(&tracker);
        assert_eq!(tracker.snapshot(), (20, 0)); // 5*2 + 5*2 = 20 tracked objects
        let err = l
            .into_try_union_with(r, |k, lv, rv| {
                if *k.value() == fail_k {
                    Err(fail_k)
                } else {
                    Ok(tracker.track(*lv.value() + *rv.value()))
                }
            })
            .expect_err("must reject at fail_k");
        // Newly created staged collision output (if any) dropped; ALL 20 input objects remain live!
        let (rec_l, rec_r) = err.into_input();
        assert_eq!(tracker.live(), 20);
        let lk: Vec<u64> = rec_l.keys().map(|k| *k.value()).collect();
        let rk: Vec<u64> = rec_r.keys().map(|k| *k.value()).collect();
        assert_eq!(lk, vec![1, 2, 4, 6, 8]);
        assert_eq!(rk, vec![2, 3, 4, 5, 9]);
        drop(rec_l);
        drop(rec_r);
        assert_eq!(tracker.live(), 0);
    }

    // 5b. `into_try_union_with_partial` success with deletion + zero-clone moves!
    {
        let tracker = DropTracker::default();
        let (l, r) = build_pair(&tracker);
        let merged = l
            .into_try_union_with_partial(r, |k, lv, rv| -> Result<Option<DropTracked<u64>>, ()> {
                if *k.value() == 2 {
                    Ok(None) // delete colliding key 2
                } else {
                    Ok(Some(tracker.track(*lv.value() + *rv.value())))
                }
            })
            .expect("partial union succeeds");
        let keys: Vec<u64> = merged.keys().map(|k| *k.value()).collect();
        assert_eq!(keys, vec![1, 3, 4, 5, 6, 8, 9]); // 7 entries => 14 live tracked items
        assert_eq!(tracker.live(), 14);
        drop(merged);
        assert_eq!(tracker.live(), 0);
    }

    // 5c. `into_try_align_with` failing on EVERY key position (Left, Both, Right, tail Left, tail Right) => ZERO input drops!
    for fail_k in [1_u64, 2, 3, 4, 5, 6, 8, 9] {
        let input_tracker = DropTracker::default();
        let out_tracker = DropTracker::default();
        let (l, r) = build_pair(&input_tracker);
        let err = l
            .into_try_align_with(r, |k, _| {
                if *k.value() == fail_k {
                    Err(fail_k)
                } else {
                    Ok(Some(out_tracker.track(*k.value())))
                }
            })
            .expect_err("must fail at fail_k");
        // ZERO input items dropped on failure! All staged outputs cleaned up!
        input_tracker.assert_counts(20, 0);
        assert_eq!(out_tracker.live(), 0);
        let (rec_l, rec_r) = err.into_input();
        assert_eq!(rec_l.len(), 5);
        assert_eq!(rec_r.len(), 5);
        drop(rec_l);
        drop(rec_r);
        input_tracker.assert_all_dropped(20);
    }

    // Also test trailing right-only tail failure when `l` ends before `r` has 2+ trailing keys.
    {
        let input_tracker = DropTracker::default();
        let l: TrackedMap = [(input_tracker.track(1), input_tracker.track(10))]
            .into_iter()
            .collect();
        let r: TrackedMap = [
            (input_tracker.track(2), input_tracker.track(20)),
            (input_tracker.track(3), input_tracker.track(30)),
        ]
        .into_iter()
        .collect();
        let err = l
            .into_try_align_with(r, |k, _| {
                if *k.value() == 3 {
                    Err(3_u64)
                } else {
                    Ok(Some(*k.value()))
                }
            })
            .expect_err("fail on right tail");
        input_tracker.assert_counts(6, 0);
        drop(err);
        input_tracker.assert_all_dropped(6);
    }

    // 5d. `!Clone` consuming `into_inner_join`, `into_left_join`, `into_full_join` drop conservation.
    {
        let tracker = DropTracker::default();
        let (l, r) = build_pair(&tracker);
        let ij = l.into_inner_join(r);
        assert_eq!(ij.len(), 2); // keys 2, 4 => 2 * 3 = 6 tracked objects live
        assert_eq!(tracker.live(), 6);
        drop(ij);
        tracker.assert_all_dropped(20);
    }
    {
        let tracker = DropTracker::default();
        let (l, r) = build_pair(&tracker);
        let lj = l.into_left_join(r);
        assert_eq!(lj.len(), 5); // 5 left keys + 5 left vals + 2 right vals = 12 live
        assert_eq!(tracker.live(), 12);
        drop(lj);
        tracker.assert_all_dropped(20);
    }
    {
        let tracker = DropTracker::default();
        let (l, r) = build_pair(&tracker);
        let fj = l.into_full_join(r);
        assert_eq!(fj.len(), 8); // 8 union keys + 5 left vals + 5 right vals = 18 live (2 duplicate right keys dropped)
        assert_eq!(tracker.live(), 18);
        drop(fj);
        tracker.assert_all_dropped(20);
    }

    // 5e. Panic unwind conservation (no double-drop, no leak).
    {
        let tracker = DropTracker::default();
        let (l, r) = build_pair(&tracker);
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _ = l.into_union_with(r, |k, lv, rv| {
                assert!(*k.value() != 4, "intentional resolver panic");
                tracker.track(*lv.value() + *rv.value())
            });
        }));
        assert!(panicked.is_err());
        assert_eq!(tracker.live(), 0);
    }
}

// ===========================================================================
// 6. `!Clone` zero-drop recovery & unwind conservation (`FrozenHashMap`, `std`)
// ===========================================================================

#[cfg(feature = "std")]
#[test]
fn hash_consuming_fallible_zero_drop_recovery_and_unwind() {
    type UniqueHashMap = FrozenHashMap<DropTracked<u64>, DropTracked<u64>, UniqueHasher>;
    type DetHashMap = FrozenHashMap<DropTracked<u64>, DropTracked<u64>, DeterministicBuildHasher>;

    // 6a. `into_try_union_with` with non-`Clone` `UniqueHasher` recovers with ZERO drops!
    for fail_k in [2_u64, 4] {
        let input_tracker = DropTracker::default();
        let out_tracker = DropTracker::default();
        let l: UniqueHashMap = FrozenHashMap::from_iter_with_hasher(
            [1, 2, 4, 6]
                .into_iter()
                .map(|k| (input_tracker.track(k), input_tracker.track(k * 10))),
            UniqueHasher::new(0xAAAA),
        );
        let r: UniqueHashMap = FrozenHashMap::from_iter_with_hasher(
            [2, 3, 4, 5]
                .into_iter()
                .map(|k| (input_tracker.track(k), input_tracker.track(k * 100))),
            UniqueHasher::new(0xBBBB),
        );
        let err = l
            .into_try_union_with(r, |k, lv, rv| {
                if *k.value() == fail_k {
                    Err(fail_k)
                } else {
                    Ok(out_tracker.track(*lv.value() + *rv.value()))
                }
            })
            .expect_err("hash into_try_union_with must reject");
        input_tracker.assert_counts(16, 0);
        assert_eq!(out_tracker.live(), 0);
        let (rec_l, rec_r) = err.into_input();
        assert_eq!(rec_l.hasher().seed(), 0xAAAA);
        assert_eq!(rec_r.hasher().seed(), 0xBBBB);
        assert_eq!(rec_l.len(), 4);
        assert_eq!(rec_r.len(), 4);
        drop(rec_l);
        drop(rec_r);
        input_tracker.assert_all_dropped(16);
    }

    // 6b. `into_try_union_with_partial` with non-`Clone` `UniqueHasher` deletes collision cleanly!
    {
        let tracker = DropTracker::default();
        let l: UniqueHashMap = FrozenHashMap::from_iter_with_hasher(
            [1, 2, 4]
                .into_iter()
                .map(|k| (tracker.track(k), tracker.track(k * 10))),
            UniqueHasher::new(42),
        );
        let r: UniqueHashMap = FrozenHashMap::from_iter_with_hasher(
            [2, 3, 4]
                .into_iter()
                .map(|k| (tracker.track(k), tracker.track(k * 100))),
            UniqueHasher::new(99),
        );
        let merged = l
            .into_try_union_with_partial(r, |k, lv, rv| -> Result<Option<DropTracked<u64>>, ()> {
                if *k.value() == 2 {
                    Ok(None) // deleted collision must NOT reappear from `other`!
                } else {
                    Ok(Some(tracker.track(*lv.value() + *rv.value())))
                }
            })
            .expect("partial hash union succeeds");
        assert_eq!(merged.hasher().seed(), 42);
        let mut keys: Vec<u64> = merged.keys().map(|k| *k.value()).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec![1, 3, 4]);
        assert_eq!(tracker.live(), 6);
        drop(merged);
        assert_eq!(tracker.live(), 0);
    }

    // 6c. `into_try_align_with` failing on EVERY key class (Right-only Step A, Left-only Step B, Both Step B) => ZERO drops!
    for fail_k in [1_u64, 2, 3, 4, 5] {
        let input_tracker = DropTracker::default();
        let out_tracker = DropTracker::default();
        let l: DetHashMap = FrozenHashMap::from_iter_with_hasher(
            [1, 2, 4]
                .into_iter()
                .map(|k| (input_tracker.track(k), input_tracker.track(k * 10))),
            DeterministicBuildHasher::new(7),
        );
        let r: DetHashMap = FrozenHashMap::from_iter_with_hasher(
            [2, 3, 4, 5]
                .into_iter()
                .map(|k| (input_tracker.track(k), input_tracker.track(k * 100))),
            DeterministicBuildHasher::new(9),
        );
        let err = l
            .into_try_align_with(r, |k, _| {
                if *k.value() == fail_k {
                    Err(fail_k)
                } else {
                    Ok(Some(out_tracker.track(*k.value())))
                }
            })
            .expect_err("hash into_try_align_with must fail");
        input_tracker.assert_counts(14, 0);
        assert_eq!(out_tracker.live(), 0);
        let (rec_l, rec_r) = err.into_input();
        assert_eq!(rec_l.len(), 3);
        assert_eq!(rec_r.len(), 4);
        drop(rec_l);
        drop(rec_r);
        input_tracker.assert_all_dropped(14);
    }

    // 6d. `!Clone` consuming hash joins + unwind conservation.
    {
        let tracker = DropTracker::default();
        let mk = |ks: &[u64]| -> DetHashMap {
            FrozenHashMap::from_iter_with_hasher(
                ks.iter()
                    .map(|&k| (tracker.track(k), tracker.track(k * 10))),
                DeterministicBuildHasher::new(13),
            )
        };
        let ij = mk(&[1, 2, 3]).into_inner_join(mk(&[2, 3, 4]));
        assert_eq!(ij.len(), 2);
        assert_eq!(tracker.live(), 6);
        drop(ij);
        tracker.assert_all_dropped(12);
    }
    {
        let tracker = DropTracker::default();
        let mk = |ks: &[u64]| -> DetHashMap {
            FrozenHashMap::from_iter_with_hasher(
                ks.iter()
                    .map(|&k| (tracker.track(k), tracker.track(k * 10))),
                DeterministicBuildHasher::new(13),
            )
        };
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _ = mk(&[1, 2, 3]).into_union_with(mk(&[2, 3, 4]), |k, _, _| {
                assert!(*k.value() != 2, "intentional hash resolver panic");
                tracker.track(999)
            });
        }));
        assert!(panicked.is_err());
        assert_eq!(tracker.live(), 0);
    }
}

// ===========================================================================
// 7. Heterogeneous `MapView` across all stored & stdlib `MapSource` types
// ===========================================================================

#[test]
fn map_view_heterogeneous_stored_and_stdlib_sources() {
    let frozen_ord: FrozenOrderedMap<u64, &str> =
        [(1, "a"), (2, "b"), (3, "c")].into_iter().collect();
    let mut_ord: MutableOrderedMap<u64, i32> = [(2, 20), (3, 30), (4, 40)].into_iter().collect();
    let mut adapt_ord: AdaptiveOrderedMap<u64, i32> = AdaptiveOrderedMap::new();
    adapt_ord.insert(1, -1);
    adapt_ord.insert(3, -3);
    let btree: BTreeMap<u64, u8> = [(2, 2), (4, 4)].into_iter().collect();
    let frozen_btree: Frozen<BTreeMap<u64, u8>> = btree.clone().seal();

    // `FrozenOrderedMap::view()` & `map_view()` across `MutableOrderedMap`
    let ij: Vec<_> = frozen_ord
        .view()
        .inner_join(map_view(&mut_ord))
        .map(|(&k, &v, &w)| (k, v, w))
        .collect();
    assert_eq!(ij, vec![(2, "b", 20), (3, "c", 30)]);

    let lj: Vec<_> = frozen_ord
        .view()
        .left_join(map_view(&adapt_ord))
        .map(|(&k, &v, w)| (k, v, w.copied()))
        .collect();
    assert_eq!(
        lj,
        vec![(1, "a", Some(-1)), (2, "b", None), (3, "c", Some(-3))]
    );

    let fj: Vec<_> = frozen_ord
        .view()
        .full_join(map_view(&frozen_btree))
        .map(|(&k, slot)| (k, slot.copied()))
        .collect();
    assert_eq!(
        fj,
        vec![
            (1, Aligned::Left("a")),
            (2, Aligned::Both("b", 2)),
            (3, Aligned::Left("c")),
            (4, Aligned::Right(4)),
        ]
    );

    let ik: Vec<_> = frozen_ord
        .view()
        .intersection_by_key(map_view(&btree))
        .map(|(&k, &v)| (k, v))
        .collect();
    assert_eq!(ik, vec![(2, "b")]);

    let dk: Vec<_> = frozen_ord
        .view()
        .difference_by_key(map_view(&btree))
        .map(|(&k, &v)| (k, v))
        .collect();
    assert_eq!(dk, vec![(1, "a"), (3, "c")]);

    #[cfg(feature = "std")]
    {
        let frozen_hash: FrozenHashMap<u64, i32> = [(2, 200), (5, 500)].into_iter().collect();
        let mut_hash: MutableHashMap<u64, i32> = [(1, 100), (5, 500)].into_iter().collect();
        let mut adapt_hash: AdaptiveHashMap<u64, i32> = AdaptiveHashMap::new();
        adapt_hash.insert(2, 22);
        adapt_hash.insert(6, 66);
        let adapt_frozen: AdaptiveFrozenHashMap<u64, i32> = adapt_hash.clone().freeze();
        let std_hash: HashMap<u64, i32> = [(3, 33)].into_iter().collect();
        let frozen_std_hash = std_hash.clone().seal();

        // Cross-family `FrozenOrderedMap` x `FrozenHashMap`
        let mut cross: Vec<_> = frozen_ord
            .view()
            .full_join(frozen_hash.view())
            .map(|(&k, slot)| (k, slot.copied()))
            .collect();
        cross.sort_by_key(|&(k, _)| k);
        assert_eq!(
            cross,
            vec![
                (1, Aligned::Left("a")),
                (2, Aligned::Both("b", 200)),
                (3, Aligned::Left("c")),
                (5, Aligned::Right(500)),
            ]
        );

        assert_eq!(
            map_view(&mut_hash).inner_join(frozen_hash.view()).count(),
            1
        );
        assert_eq!(
            map_view(&adapt_hash)
                .inner_join(map_view(&adapt_frozen))
                .count(),
            2
        );
        assert_eq!(
            frozen_ord
                .view()
                .inner_join(map_view(&frozen_std_hash))
                .map(|(&k, &v, &w)| (k, v, w))
                .collect::<Vec<_>>(),
            vec![(3, "c", 33)]
        );
    }

    // Exhaustive `Ord`-only key check (no `Clone`, `Hash`, `Default`, `Debug`).
    let ord_l: FrozenOrderedMap<OrdOnly, NoCloneVal> =
        [(OrdOnly(1), NoCloneVal(10)), (OrdOnly(2), NoCloneVal(20))]
            .into_iter()
            .collect();
    let ord_r: FrozenOrderedMap<OrdOnly, NoCloneVal> =
        [(OrdOnly(2), NoCloneVal(200)), (OrdOnly(3), NoCloneVal(300))]
            .into_iter()
            .collect();
    let ord_merged = ord_l.into_union_with(ord_r, |_, a, b| NoCloneVal(a.0 + b.0));
    assert_eq!(ord_merged.len(), 3);
    assert_eq!(ord_merged.get(&OrdOnly(2)), Some(&NoCloneVal(220)));
}
