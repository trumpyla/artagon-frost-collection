//! Normal stored map algebra and borrowed [`MapView`] benchmark suite
//! (`frost-6am.6`, `ADR-0022`, `ADR-0027`).
//!
//! Compares `FrozenOrderedMap<u64, u64>` (`union_with`, `align_with`,
//! `inner_join`, `left_join`, `full_join`, and lazy `map_view` joins) against
//! `std::collections::BTreeMap<u64, u64>`, and `FrozenHashMap<u64, u64>`
//! (`union_with`, `align_with`, `inner_join`, `left_join`, `full_join`) against
//! `std::collections::HashMap<u64, u64>` (sharing cloned `RandomState` per
//! pair) across sizes `N in {64, 4_096}` (quick smoke mode: `N = 64`).
//!
//! Timing scope:
//! - Materializing `union_with`, `align_with`, `inner_join`, `left_join`,
//!   `full_join`, and lazy `map_view` join traversal cases (`operation`):
//!   warm-cache operation timing only; operand construction and exact oracle
//!   checksum verification stay outside timing, while output allocation and
//!   destruction of materialized maps stay inside each measured iteration.
#![forbid(unsafe_code)]

extern crate frost_stored as frost;

use frost::family::{FrozenHashMap, FrozenOrderedMap};
use frost::map_algebra::{Aligned, map_view};
use frost_test_support::bench as support;
use std::collections::{BTreeMap, HashMap};
use std::hash::RandomState;
use std::hint::black_box;

const ALL_SIZES: [usize; 2] = [64, 4_096];
const QUICK_SIZES: [usize; 1] = [64];

const ORDERED_SUFFIXES: [&str; 14] = [
    "frost.union_with",
    "std.union_with",
    "frost.align_with",
    "std.align_with",
    "frost.inner_join",
    "std.inner_join",
    "frost.left_join",
    "std.left_join",
    "frost.full_join",
    "std.full_join",
    "frost.view_inner_join",
    "std.view_inner_join",
    "frost.view_full_join",
    "std.view_full_join",
];

const HASH_SUFFIXES: [&str; 10] = [
    "frost.union_with",
    "std.union_with",
    "frost.align_with",
    "std.align_with",
    "frost.inner_join",
    "std.inner_join",
    "frost.left_join",
    "std.left_join",
    "frost.full_join",
    "std.full_join",
];

fn ordered_size_selected(n: usize) -> bool {
    if support::listing() {
        return true;
    }
    ORDERED_SUFFIXES
        .iter()
        .any(|s| support::matches_filter(&format!("normal.ordered_map_algebra.n{n}.{s}")))
}

fn hash_size_selected(n: usize) -> bool {
    if support::listing() {
        return true;
    }
    HASH_SUFFIXES
        .iter()
        .any(|s| support::matches_filter(&format!("normal.hash_map_algebra.n{n}.{s}")))
}

#[inline]
fn checksum_kv<'a>(iter: impl Iterator<Item = (&'a u64, &'a u64)>) -> u64 {
    iter.fold(0_u64, |acc, (&k, &v)| {
        acc.wrapping_add(k.wrapping_mul(31) ^ v)
    })
}

#[inline]
fn checksum_pair<'a>(iter: impl Iterator<Item = (&'a u64, &'a (u64, u64))>) -> u64 {
    iter.fold(0_u64, |acc, (&k, &(v, w))| {
        acc.wrapping_add(k ^ v.wrapping_mul(3) ^ w.wrapping_mul(7))
    })
}

#[inline]
fn checksum_left_join<'a>(iter: impl Iterator<Item = (&'a u64, &'a (u64, Option<u64>))>) -> u64 {
    iter.fold(0_u64, |acc, (&k, &(v, w))| {
        let rw = w.map_or(0xA5A5_u64, |x| x.wrapping_mul(7));
        acc.wrapping_add(k ^ v.wrapping_mul(3) ^ rw)
    })
}

#[inline]
fn checksum_full_join<'a>(iter: impl Iterator<Item = (&'a u64, &'a Aligned<u64, u64>)>) -> u64 {
    iter.fold(0_u64, |acc, (&k, slot)| {
        let sv = match *slot {
            Aligned::Left(l) => l.wrapping_mul(3) ^ 1,
            Aligned::Right(r) => r.wrapping_mul(7) ^ 2,
            Aligned::Both(l, r) => l.wrapping_mul(3) ^ r.wrapping_mul(7) ^ 3,
        };
        acc.wrapping_add(k ^ sv)
    })
}

type EntryPairs = Vec<(u64, u64)>;

fn fixture_pairs(n: usize) -> (EntryPairs, EntryPairs) {
    let n_u64 = support::as_u64(n);
    // 50%-overlap deterministic key sets.
    let left: Vec<(u64, u64)> = (0..n_u64)
        .map(|i| (i * 2, i.wrapping_mul(17).wrapping_add(5)))
        .collect();
    let right: Vec<(u64, u64)> = (0..n_u64)
        .map(|i| (i * 2 + (n_u64 / 2) * 2, i.wrapping_mul(29).wrapping_add(11)))
        .collect();
    (left, right)
}

#[allow(
    clippy::too_many_lines,
    reason = "paired ordered map algebra and MapView cases share one deterministic fixture per size"
)]
fn bench_ordered(n: usize) {
    if !ordered_size_selected(n) {
        return;
    }
    let (left_vec, right_vec) = fixture_pairs(n);
    let left_std: BTreeMap<u64, u64> = left_vec.iter().copied().collect();
    let right_std: BTreeMap<u64, u64> = right_vec.iter().copied().collect();
    let left_frost: FrozenOrderedMap<u64, u64> = left_vec.iter().copied().collect();
    let right_frost: FrozenOrderedMap<u64, u64> = right_vec.iter().copied().collect();

    let expected_union = checksum_kv(
        left_frost
            .union_with(&right_frost, |_, &lv, &rv| lv.wrapping_add(rv))
            .iter(),
    );
    let expected_align = checksum_kv(
        left_frost
            .align_with(&right_frost, |&k, slot| match slot {
                Aligned::Left(&l) => Some(l.wrapping_add(1)),
                Aligned::Right(&r) => (k % 4 != 0).then_some(r.wrapping_add(2)),
                Aligned::Both(&l, &r) => Some(l.wrapping_add(r)),
            })
            .iter(),
    );
    let expected_inner = checksum_pair(left_frost.inner_join(&right_frost).iter());
    let expected_left = checksum_left_join(left_frost.left_join(&right_frost).iter());
    let expected_full = checksum_full_join(left_frost.full_join(&right_frost).iter());

    // 1. union_with
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.union_with"),
        expected_union,
        || {
            let out = black_box(&left_frost)
                .union_with(black_box(&right_frost), |_, &lv, &rv| lv.wrapping_add(rv));
            checksum_kv(out.iter())
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.union_with"),
        expected_union,
        || {
            let mut out = black_box(&left_std).clone();
            for (&k, &rv) in black_box(&right_std) {
                out.entry(k)
                    .and_modify(|lv| *lv = lv.wrapping_add(rv))
                    .or_insert(rv);
            }
            checksum_kv(out.iter())
        },
    );

    // 2. align_with
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.align_with"),
        expected_align,
        || {
            let out =
                black_box(&left_frost).align_with(black_box(&right_frost), |&k, slot| match slot {
                    Aligned::Left(&l) => Some(l.wrapping_add(1)),
                    Aligned::Right(&r) => (k % 4 != 0).then_some(r.wrapping_add(2)),
                    Aligned::Both(&l, &r) => Some(l.wrapping_add(r)),
                });
            checksum_kv(out.iter())
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.align_with"),
        expected_align,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut out = BTreeMap::new();
            for (&k, &lv) in l {
                let v = match r.get(&k) {
                    Some(&rv) => lv.wrapping_add(rv),
                    None => lv.wrapping_add(1),
                };
                out.insert(k, v);
            }
            for (&k, &rv) in r {
                if !l.contains_key(&k) && k % 4 != 0 {
                    out.insert(k, rv.wrapping_add(2));
                }
            }
            checksum_kv(out.iter())
        },
    );

    // 3. inner_join
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.inner_join"),
        expected_inner,
        || {
            let out = black_box(&left_frost).inner_join(black_box(&right_frost));
            checksum_pair(out.iter())
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.inner_join"),
        expected_inner,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let out: BTreeMap<u64, (u64, u64)> = l
                .iter()
                .filter_map(|(&k, &lv)| r.get(&k).map(|&rv| (k, (lv, rv))))
                .collect();
            checksum_pair(out.iter())
        },
    );

    // 4. left_join
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.left_join"),
        expected_left,
        || {
            let out = black_box(&left_frost).left_join(black_box(&right_frost));
            checksum_left_join(out.iter())
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.left_join"),
        expected_left,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let out: BTreeMap<u64, (u64, Option<u64>)> = l
                .iter()
                .map(|(&k, &lv)| (k, (lv, r.get(&k).copied())))
                .collect();
            checksum_left_join(out.iter())
        },
    );

    // 5. full_join
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.full_join"),
        expected_full,
        || {
            let out = black_box(&left_frost).full_join(black_box(&right_frost));
            checksum_full_join(out.iter())
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.full_join"),
        expected_full,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut out = BTreeMap::new();
            for (&k, &lv) in l {
                let slot = match r.get(&k) {
                    Some(&rv) => Aligned::Both(lv, rv),
                    None => Aligned::Left(lv),
                };
                out.insert(k, slot);
            }
            for (&k, &rv) in r {
                if !l.contains_key(&k) {
                    out.insert(k, Aligned::Right(rv));
                }
            }
            checksum_full_join(out.iter())
        },
    );

    // 6. Lazy borrowed MapView inner_join and full_join
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.view_inner_join"),
        expected_inner,
        || {
            map_view(black_box(&left_frost))
                .inner_join(map_view(black_box(&right_frost)))
                .fold(0_u64, |acc, (&k, &v, &w)| {
                    acc.wrapping_add(k ^ v.wrapping_mul(3) ^ w.wrapping_mul(7))
                })
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.view_inner_join"),
        expected_inner,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            l.iter()
                .filter_map(|(&k, &v)| r.get(&k).map(|&w| (k, v, w)))
                .fold(0_u64, |acc, (k, v, w)| {
                    acc.wrapping_add(k ^ v.wrapping_mul(3) ^ w.wrapping_mul(7))
                })
        },
    );

    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.frost.view_full_join"),
        expected_full,
        || {
            map_view(black_box(&left_frost))
                .full_join(map_view(black_box(&right_frost)))
                .fold(0_u64, |acc, (&k, slot)| {
                    let sv = match slot {
                        Aligned::Left(&l) => l.wrapping_mul(3) ^ 1,
                        Aligned::Right(&r) => r.wrapping_mul(7) ^ 2,
                        Aligned::Both(&l, &r) => l.wrapping_mul(3) ^ r.wrapping_mul(7) ^ 3,
                    };
                    acc.wrapping_add(k ^ sv)
                })
        },
    );
    support::measure(
        &format!("normal.ordered_map_algebra.n{n}.std.view_full_join"),
        expected_full,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut acc = 0_u64;
            for (&k, &lv) in l {
                let sv = match r.get(&k) {
                    Some(&rv) => lv.wrapping_mul(3) ^ rv.wrapping_mul(7) ^ 3,
                    None => lv.wrapping_mul(3) ^ 1,
                };
                acc = acc.wrapping_add(k ^ sv);
            }
            for (&k, &rv) in r {
                if !l.contains_key(&k) {
                    acc = acc.wrapping_add(k ^ (rv.wrapping_mul(7) ^ 2));
                }
            }
            acc
        },
    );
}

#[allow(
    clippy::too_many_lines,
    reason = "paired hash map algebra cases share one deterministic fixture and RandomState per size"
)]
fn bench_hash(n: usize) {
    if !hash_size_selected(n) {
        return;
    }
    let (left_vec, right_vec) = fixture_pairs(n);
    let state = RandomState::new();

    let mut left_std: HashMap<u64, u64, RandomState> =
        HashMap::with_capacity_and_hasher(left_vec.len(), state.clone());
    left_std.extend(left_vec.iter().copied());
    let mut right_std: HashMap<u64, u64, RandomState> =
        HashMap::with_capacity_and_hasher(right_vec.len(), state.clone());
    right_std.extend(right_vec.iter().copied());

    let left_frost = FrozenHashMap::from_iter_with_hasher(left_vec.iter().copied(), state.clone());
    let right_frost =
        FrozenHashMap::from_iter_with_hasher(right_vec.iter().copied(), state.clone());

    let expected_union = checksum_kv(
        left_frost
            .union_with(&right_frost, |_, &lv, &rv| lv.wrapping_add(rv))
            .iter(),
    );
    let expected_align = checksum_kv(
        left_frost
            .align_with(&right_frost, |&k, slot| match slot {
                Aligned::Left(&l) => Some(l.wrapping_add(1)),
                Aligned::Right(&r) => (k % 4 != 0).then_some(r.wrapping_add(2)),
                Aligned::Both(&l, &r) => Some(l.wrapping_add(r)),
            })
            .iter(),
    );
    let expected_inner = checksum_pair(left_frost.inner_join(&right_frost).iter());
    let expected_left = checksum_left_join(left_frost.left_join(&right_frost).iter());
    let expected_full = checksum_full_join(left_frost.full_join(&right_frost).iter());

    // 1. union_with
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.frost.union_with"),
        expected_union,
        || {
            let out = black_box(&left_frost)
                .union_with(black_box(&right_frost), |_, &lv, &rv| lv.wrapping_add(rv));
            checksum_kv(out.iter())
        },
    );
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.std.union_with"),
        expected_union,
        || {
            let mut out = black_box(&left_std).clone();
            for (&k, &rv) in black_box(&right_std) {
                out.entry(k)
                    .and_modify(|lv| *lv = lv.wrapping_add(rv))
                    .or_insert(rv);
            }
            checksum_kv(out.iter())
        },
    );

    // 2. align_with
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.frost.align_with"),
        expected_align,
        || {
            let out =
                black_box(&left_frost).align_with(black_box(&right_frost), |&k, slot| match slot {
                    Aligned::Left(&l) => Some(l.wrapping_add(1)),
                    Aligned::Right(&r) => (k % 4 != 0).then_some(r.wrapping_add(2)),
                    Aligned::Both(&l, &r) => Some(l.wrapping_add(r)),
                });
            checksum_kv(out.iter())
        },
    );
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.std.align_with"),
        expected_align,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut out =
                HashMap::with_capacity_and_hasher(l.len().max(r.len()), l.hasher().clone());
            for (&k, &lv) in l {
                let v = match r.get(&k) {
                    Some(&rv) => lv.wrapping_add(rv),
                    None => lv.wrapping_add(1),
                };
                out.insert(k, v);
            }
            for (&k, &rv) in r {
                if !l.contains_key(&k) && k % 4 != 0 {
                    out.insert(k, rv.wrapping_add(2));
                }
            }
            checksum_kv(out.iter())
        },
    );

    // 3. inner_join
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.frost.inner_join"),
        expected_inner,
        || {
            let out = black_box(&left_frost).inner_join(black_box(&right_frost));
            checksum_pair(out.iter())
        },
    );
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.std.inner_join"),
        expected_inner,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut out =
                HashMap::with_capacity_and_hasher(l.len().min(r.len()), l.hasher().clone());
            for (&k, &lv) in l {
                if let Some(&rv) = r.get(&k) {
                    out.insert(k, (lv, rv));
                }
            }
            checksum_pair(out.iter())
        },
    );

    // 4. left_join
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.frost.left_join"),
        expected_left,
        || {
            let out = black_box(&left_frost).left_join(black_box(&right_frost));
            checksum_left_join(out.iter())
        },
    );
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.std.left_join"),
        expected_left,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut out = HashMap::with_capacity_and_hasher(l.len(), l.hasher().clone());
            for (&k, &lv) in l {
                out.insert(k, (lv, r.get(&k).copied()));
            }
            checksum_left_join(out.iter())
        },
    );

    // 5. full_join
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.frost.full_join"),
        expected_full,
        || {
            let out = black_box(&left_frost).full_join(black_box(&right_frost));
            checksum_full_join(out.iter())
        },
    );
    support::measure(
        &format!("normal.hash_map_algebra.n{n}.std.full_join"),
        expected_full,
        || {
            let l = black_box(&left_std);
            let r = black_box(&right_std);
            let mut out =
                HashMap::with_capacity_and_hasher(l.len().max(r.len()), l.hasher().clone());
            for (&k, &lv) in l {
                let slot = match r.get(&k) {
                    Some(&rv) => Aligned::Both(lv, rv),
                    None => Aligned::Left(lv),
                };
                out.insert(k, slot);
            }
            for (&k, &rv) in r {
                if !l.contains_key(&k) {
                    out.insert(k, Aligned::Right(rv));
                }
            }
            checksum_full_join(out.iter())
        },
    );
}

fn main() {
    support::set_bench_crate("frost-stored");
    support::header();
    let sizes: &[usize] = if support::quick_mode() {
        &QUICK_SIZES
    } else {
        &ALL_SIZES
    };
    for &n in sizes {
        bench_ordered(n);
    }
    for &n in sizes {
        bench_hash(n);
    }
    support::finish();
}
