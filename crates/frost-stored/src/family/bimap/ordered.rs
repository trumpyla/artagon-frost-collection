use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::cmp::Ordering;
use core::hint::select_unpredictable;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSet, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    EncodedSetSide, RefValueBimapSide, SidePlanError, SortedBimapSide,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};

use crate::family::ordered_search;

#[derive(Clone, Debug)]
pub(super) enum SortedIds {
    /// Pair order is already strictly ascending key order (`rank -> rank`).
    Identity,
    /// Compact 4-byte pair numbers for bimaps with `len <= u32::MAX as usize`.
    U32(Box<[u32]>),
    /// 64-bit fallback for lengths exceeding `u32::MAX`.
    #[cfg(target_pointer_width = "64")]
    Usize(Box<[usize]>),
}

/// Planned ordered index of an [`OrderedBimapSide`].
#[derive(Clone, Debug)]
pub struct OrderedPlan(pub(super) SortedIds);

/// Ordered side of a frozen bimap: the `Stored` bimap side profile.
///
/// Each key is stored once, in pair order. A borrowed lookup is a binary
/// search over pair numbers in ascending key order. The side has no public
/// constructor; build it through
/// [`FrozenBimap`](crate::profile::FrozenBimap) or
/// [`MutableOrderedBimap::freeze`](super::MutableOrderedBimap::freeze).
#[derive(Clone, Debug)]
pub struct OrderedBimapSide<K> {
    items: Box<[K]>,
    sorted_ids: SortedIds,
}

impl<K> OrderedBimapSide<K> {
    #[inline]
    pub(super) fn from_parts(items: Vec<K>, sorted_ids: SortedIds) -> Self {
        Self {
            items: items.into_boxed_slice(),
            sorted_ids,
        }
    }

    #[inline]
    pub(super) fn into_parts(self) -> (Vec<K>, SortedIds) {
        (self.items.into_vec(), self.sorted_ids)
    }
}

impl<K> sealed::SnapshotBimapSide for OrderedBimapSide<K> {}
impl<K> SnapshotBimapSide for OrderedBimapSide<K> {}
impl<K> sealed::SnapshotValue for OrderedBimapSide<K> {}
impl<K> SnapshotValue for OrderedBimapSide<K> {}

impl<K> sealed::BimapSideInspect for OrderedBimapSide<K> {}
impl<K> BimapSideInspect for OrderedBimapSide<K> {
    type Key = K;
    type KeyView<'a>
        = &'a K
    where
        Self: 'a;

    #[inline]
    fn key_view_at(&self, pair: usize) -> &K {
        self.key_at(pair)
    }

    #[inline]
    fn side_len(&self) -> usize {
        self.items.len()
    }
}

impl<K> sealed::RefValueBimapSide for OrderedBimapSide<K> {}
impl<K> RefValueBimapSide for OrderedBimapSide<K> {
    #[inline]
    fn key_at(&self, pair: usize) -> &K {
        &self.items[pair]
    }

    /// The native order of an ordered side is its ascending key order.
    #[inline]
    fn pair_in_order(&self, index: usize) -> usize {
        self.sorted_pair(index)
    }
}

impl<K> SortedBimapSide for OrderedBimapSide<K> {
    #[inline]
    fn sorted_pair(&self, rank: usize) -> usize {
        match &self.sorted_ids {
            SortedIds::Identity => rank,
            SortedIds::U32(ids) => ids[rank] as usize,
            #[cfg(target_pointer_width = "64")]
            SortedIds::Usize(ids) => ids[rank],
        }
    }
}

impl<K> sealed::EncodedSetSide for OrderedBimapSide<K> {}
impl<K> EncodedSetSide for OrderedBimapSide<K> {
    type Set<'a>
        = BimapSet<'a, Self>
    where
        Self: 'a;

    #[inline]
    fn key_set(&self) -> BimapSet<'_, Self> {
        frost_core::bimap::__private::key_set(self)
    }
}

impl<K> OrderedBimapSide<K> {
    #[inline(never)]
    fn pair_of_other<Q: Ord + ?Sized>(&self, query: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
    {
        match &self.sorted_ids {
            SortedIds::Identity => {
                let (item, idx) = ordered_search::candidate_ref_and_index(&self.items, |item| {
                    item.borrow().cmp(query)
                })?;
                let found = item.borrow().cmp(query) == Ordering::Equal;
                select_unpredictable(found, Some(idx), None)
            }
            #[cfg(target_pointer_width = "64")]
            SortedIds::Usize(ids) => ids
                .binary_search_by(|&id| self.items[id].borrow().cmp(query))
                .ok()
                .map(|rank| ids[rank]),
            SortedIds::U32(ids) => ids
                .binary_search_by(|&id| self.items[id as usize].borrow().cmp(query))
                .ok()
                .map(|rank| ids[rank] as usize),
        }
    }
}

impl<K: Borrow<Q>, Q: Ord + ?Sized> sealed::BorrowedBimapSide<Q> for OrderedBimapSide<K> {}
impl<K: Borrow<Q>, Q: Ord + ?Sized> BorrowedBimapSide<Q> for OrderedBimapSide<K> {
    fn pair_of(&self, query: &Q) -> Option<usize> {
        if let SortedIds::U32(ids) = &self.sorted_ids {
            let mut pair = 0_u32;
            let ok = ids
                .binary_search_by(|&id| {
                    pair = id;
                    self.items[id as usize].borrow().cmp(query)
                })
                .is_ok();
            return select_unpredictable(ok, Some(pair as usize), None);
        }
        self.pair_of_other(query)
    }
}

impl<K: Ord> sealed::BimapSideBuild<K> for OrderedBimapSide<K> {}
impl<K: Ord> BimapSideBuild<K> for OrderedBimapSide<K> {
    type Config = ();
    type Plan = OrderedPlan;

    fn plan_from_keys<I>(
        (): &(),
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self::Plan, SidePlanError> {
        plan(items, key)
    }

    fn commit(plan: Self::Plan, items: Vec<K>) -> Self {
        Self::from_parts(items, plan.0)
    }
}

impl<K: Ord> sealed::BimapSideBuildUnion<K> for OrderedBimapSide<K> {}
impl<K: Ord> BimapSideBuildUnion<K> for OrderedBimapSide<K> {
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self::Plan, SidePlanError> {
        plan(items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = K> {
        self.items.into_vec().into_iter()
    }
}

trait IdIndex: Copy {
    fn to_usize(self) -> usize;
}

impl IdIndex for u32 {
    #[inline]
    fn to_usize(self) -> usize {
        self as usize
    }
}

#[cfg(target_pointer_width = "64")]
impl IdIndex for usize {
    #[inline]
    fn to_usize(self) -> usize {
        self
    }
}

/// Pair numbers of `items` in ascending key order, or [`SortedIds::Identity`]
/// when keys already strictly ascend. Reports the duplicate whose later
/// position is least.
fn plan<T, K: Ord>(items: &[T], key: impl Fn(&T) -> &K) -> Result<OrderedPlan, SidePlanError> {
    plan_with_u32_limit(items, key, u32::MAX as usize)
}

pub(super) fn plan_with_u32_limit<T, K: Ord>(
    items: &[T],
    key: impl Fn(&T) -> &K,
    u32_limit: usize,
) -> Result<OrderedPlan, SidePlanError> {
    if items
        .windows(2)
        .all(|pair| key(&pair[0]).cmp(key(&pair[1])).is_lt())
    {
        return Ok(OrderedPlan(SortedIds::Identity));
    }
    #[cfg(target_pointer_width = "64")]
    if items.len() > u32_limit {
        return plan_usize(items, key);
    }
    #[cfg(not(target_pointer_width = "64"))]
    let _ = u32_limit;
    plan_u32(items, key)
}

fn plan_u32<T, K: Ord>(items: &[T], key: impl Fn(&T) -> &K) -> Result<OrderedPlan, SidePlanError> {
    let mut ids = Vec::new();
    ids.try_reserve_exact(items.len())
        .map_err(|_| SidePlanError::Capacity)?;
    let len_u32 = u32::try_from(items.len()).expect("len within u32 limit");
    ids.extend(0..len_u32);
    ids.sort_unstable_by(|&a, &b| key(&items[a as usize]).cmp(key(&items[b as usize])));
    if ids.windows(2).any(|pair| {
        key(&items[pair[0] as usize])
            .cmp(key(&items[pair[1] as usize]))
            .is_eq()
    }) {
        return Err(duplicate_witness(&ids, items, key));
    }
    Ok(OrderedPlan(SortedIds::U32(ids.into_boxed_slice())))
}

#[cfg(target_pointer_width = "64")]
fn plan_usize<T, K: Ord>(
    items: &[T],
    key: impl Fn(&T) -> &K,
) -> Result<OrderedPlan, SidePlanError> {
    let mut ids = Vec::new();
    ids.try_reserve_exact(items.len())
        .map_err(|_| SidePlanError::Capacity)?;
    ids.extend(0..items.len());
    ids.sort_unstable_by(|&a, &b| key(&items[a]).cmp(key(&items[b])));
    if ids
        .windows(2)
        .any(|pair| key(&items[pair[0]]).cmp(key(&items[pair[1]])).is_eq())
    {
        return Err(duplicate_witness(&ids, items, key));
    }
    Ok(OrderedPlan(SortedIds::Usize(ids.into_boxed_slice())))
}

/// Cold witness extraction over tie-breaker-free sorted indices: finds the
/// smallest `(first, second)` pair across all equal-key runs (minimizing
/// `second`, which uniquely identifies the earliest conflict).
#[cold]
fn duplicate_witness<T, K: Ord, I: IdIndex>(
    ids: &[I],
    items: &[T],
    key: impl Fn(&T) -> &K,
) -> SidePlanError {
    let mut best: Option<(usize, usize)> = None;
    for run in ids.chunk_by(|&a, &b| {
        key(&items[a.to_usize()])
            .cmp(key(&items[b.to_usize()]))
            .is_eq()
    }) {
        if run.len() < 2 {
            continue;
        }
        let mut first = usize::MAX;
        let mut second = usize::MAX;
        for &raw in run {
            let idx = raw.to_usize();
            if idx < first {
                second = first;
                first = idx;
            } else if idx < second {
                second = idx;
            }
        }
        if best.is_none_or(|(_, best_second)| second < best_second) {
            best = Some((first, second));
        }
    }
    let (first, second) = best.expect("duplicate witness runs only after detecting a duplicate");
    SidePlanError::Duplicate { first, second }
}
