use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSet, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    EncodedSetSide, RefValueBimapSide, SidePlanError, SortedBimapSide,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};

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
    // Pair numbers in ascending key order; empty when pair order is already
    // ascending key order.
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
        // An empty index means pair order is already ascending key order.
        if self.sorted_ids.is_empty() {
            rank
        } else {
            self.sorted_ids[rank]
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

impl<K: Borrow<Q>, Q: Ord + ?Sized> sealed::BorrowedBimapSide<Q> for OrderedBimapSide<K> {}
impl<K: Borrow<Q>, Q: Ord + ?Sized> BorrowedBimapSide<Q> for OrderedBimapSide<K> {
    fn pair_of(&self, query: &Q) -> Option<usize> {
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

    fn plan_from_keys<I>(
        (): &(),
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self::Plan, SidePlanError> {
        plan(items, key)
    }

    fn commit(sorted_ids: Self::Plan, items: Vec<K>) -> Self {
        Self::from_parts(items, sorted_ids)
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

/// Pair numbers of `items` in ascending key order, or an empty plan when the
/// keys already ascend. Reports the duplicate whose later position is least.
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
        return Err(SidePlanError::Duplicate { first, second });
    }
    Ok(ids.into_boxed_slice())
}
