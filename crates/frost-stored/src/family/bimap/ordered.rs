use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;

use frost_core::__private::sealed;
use frost_core::{SnapshotBimapSide, SnapshotValue};

use super::side::{
    BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide, SidePlanError,
};

/// Frozen ordered bimap endpoints. Borrowed lookup uses binary search.
#[derive(Clone, Debug)]
pub struct OrderedBimapSide<K> {
    items: Box<[K]>,
    // Empty when pair IDs already follow key order.
    sorted_ids: Box<[usize]>,
}

impl<K> OrderedBimapSide<K> {
    pub(super) fn from_parts(items: Vec<K>, sorted_ids: Box<[usize]>) -> Self {
        Self {
            items: items.into_boxed_slice(),
            sorted_ids,
        }
    }

    pub(super) fn into_parts(self) -> (Vec<K>, Vec<usize>) {
        let ids = if self.sorted_ids.is_empty() {
            (0..self.items.len()).collect()
        } else {
            self.sorted_ids.into_vec()
        };
        (self.items.into_vec(), ids)
    }
}

impl<K> sealed::SnapshotBimapSide for OrderedBimapSide<K> {}
impl<K> SnapshotBimapSide for OrderedBimapSide<K> {}
impl<K> sealed::SnapshotValue for OrderedBimapSide<K> {}
impl<K> SnapshotValue for OrderedBimapSide<K> {}

impl<K> sealed::BimapSideInspect for OrderedBimapSide<K> {}

impl<K> BimapSideInspect for OrderedBimapSide<K> {
    type Key = K;

    fn len(&self) -> usize {
        self.items.len()
    }

    fn key(&self, pair: usize) -> &K {
        &self.items[pair]
    }

    fn traversal_id(&self, index: usize) -> usize {
        if self.sorted_ids.is_empty() {
            index
        } else {
            self.sorted_ids[index]
        }
    }
}

impl<K: Borrow<Q>, Q: Ord + ?Sized> sealed::BorrowedBimapSide<Q> for OrderedBimapSide<K> {}

impl<K: Borrow<Q>, Q: Ord + ?Sized> BorrowedBimapSide<Q> for OrderedBimapSide<K> {
    fn find(&self, query: &Q) -> Option<usize> {
        if self.sorted_ids.is_empty() {
            self.items
                .binary_search_by(|item| item.borrow().cmp(query))
                .ok()
        } else {
            self.sorted_ids
                .binary_search_by(|&id| self.items[id].borrow().cmp(query))
                .ok()
                .map(|rank| self.sorted_ids[rank])
        }
    }
}

impl<K: Ord> sealed::BimapSideBuild<K> for OrderedBimapSide<K> {}

impl<K: Ord> BimapSideBuild<K> for OrderedBimapSide<K> {
    type Config = ();
    type Plan = Box<[usize]>;

    fn plan_from_keys((): &(), items: &[K]) -> Result<Self::Plan, SidePlanError> {
        plan(items, |key| key)
    }

    fn commit(sorted_ids: Self::Plan, items: Vec<K>) -> Self {
        Self::from_parts(items, sorted_ids)
    }
}

impl<K: Ord> sealed::BimapSideBuildUnion<K> for OrderedBimapSide<K> {}

impl<K: Ord> BimapSideBuildUnion<K> for OrderedBimapSide<K> {
    fn plan_union(&self, items: &[&K]) -> Result<Self::Plan, SidePlanError> {
        plan(items, |&key| key)
    }

    fn into_keys(self) -> Vec<K> {
        self.items.into_vec()
    }
}

fn plan<T, K: Ord>(items: &[T], key: impl Fn(&T) -> &K) -> Result<Box<[usize]>, SidePlanError> {
    if items.windows(2).all(|pair| key(&pair[0]) < key(&pair[1])) {
        return Ok(Box::new([]));
    }
    let mut ids = Vec::new();
    ids.try_reserve_exact(items.len())
        .map_err(|_| SidePlanError::Capacity)?;
    ids.extend(0..items.len());
    ids.sort_unstable_by(|&a, &b| key(&items[a]).cmp(key(&items[b])).then(a.cmp(&b)));
    if let Some((first, second)) = ids
        .windows(2)
        .filter(|pair| key(&items[pair[0]]).cmp(key(&items[pair[1]])).is_eq())
        .map(|pair| (pair[0], pair[1]))
        .min_by_key(|&(_, second)| second)
    {
        return Err(SidePlanError::Duplicate(first, second));
    }
    Ok(ids.into_boxed_slice())
}
