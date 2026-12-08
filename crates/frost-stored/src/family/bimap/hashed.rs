use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::hash::{BuildHasher, Hash};
use std::hash::RandomState;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSet, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    EncodedSetSide, RefValueBimapSide, SidePlanError,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};

/// Hash side of a frozen bimap: the `Hashed<S>` bimap side profile.
///
/// Each key is stored once, in pair order. An open-addressing index of pair
/// numbers and cached hashes serves borrowed lookups. The hasher is shared
/// through an [`Arc`], so a union keeps the hasher of its left operand. The
/// side has no public constructor; build it through
/// [`FrozenBimap`](crate::profile::FrozenBimap) or
/// [`MutableHashBimap::freeze`](super::MutableHashBimap::freeze).
#[derive(Debug)]
pub struct HashedBimapSide<K, S = RandomState> {
    items: Box<[K]>,
    slots: Box<[Slot]>,
    hasher: Arc<S>,
}

impl<K: Clone, S> Clone for HashedBimapSide<K, S> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            slots: self.slots.clone(),
            hasher: Arc::clone(&self.hasher),
        }
    }
}

impl<K, S> HashedBimapSide<K, S> {
    pub(super) fn from_parts(items: Vec<K>, slots: Vec<Slot>, hasher: Arc<S>) -> Self {
        Self {
            items: items.into_boxed_slice(),
            slots: slots.into_boxed_slice(),
            hasher,
        }
    }

    pub(super) fn into_parts(self) -> (Vec<K>, Vec<Slot>, Arc<S>) {
        (self.items.into_vec(), self.slots.into_vec(), self.hasher)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Slot {
    pub(super) hash: u64,
    pub(super) pair: usize,
}

impl Slot {
    pub(super) const EMPTY: Self = Self {
        hash: 0,
        pair: usize::MAX,
    };
}

/// Planned hash index of a [`HashedBimapSide`].
#[derive(Debug)]
pub struct HashPlan<S> {
    slots: Box<[Slot]>,
    hasher: Arc<S>,
}

impl<K, S> sealed::SnapshotBimapSide for HashedBimapSide<K, S> {}
impl<K, S> SnapshotBimapSide for HashedBimapSide<K, S> {}
impl<K, S> sealed::SnapshotValue for HashedBimapSide<K, S> {}
impl<K, S> SnapshotValue for HashedBimapSide<K, S> {}

impl<K, S> sealed::BimapSideInspect for HashedBimapSide<K, S> {}
impl<K, S> BimapSideInspect for HashedBimapSide<K, S> {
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

impl<K, S> sealed::RefValueBimapSide for HashedBimapSide<K, S> {}
impl<K, S> RefValueBimapSide for HashedBimapSide<K, S> {
    #[inline]
    fn key_at(&self, pair: usize) -> &K {
        &self.items[pair]
    }
}

impl<K, S> sealed::EncodedSetSide for HashedBimapSide<K, S> {}
impl<K, S> EncodedSetSide for HashedBimapSide<K, S> {
    type Set<'a>
        = BimapSet<'a, Self>
    where
        Self: 'a;

    #[inline]
    fn key_set(&self) -> BimapSet<'_, Self> {
        frost_core::bimap::__private::key_set(self)
    }
}

impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized, S: BuildHasher> sealed::BorrowedBimapSide<Q>
    for HashedBimapSide<K, S>
{
}
impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized, S: BuildHasher> BorrowedBimapSide<Q>
    for HashedBimapSide<K, S>
{
    fn pair_of(&self, query: &Q) -> Option<usize> {
        if self.slots.is_empty() {
            return None;
        }
        let hash = self.hasher.hash_one(query);
        let index = probe(&self.slots, hash, |pair| self.items[pair].borrow() == query);
        let pair = self.slots[index].pair;
        (pair != Slot::EMPTY.pair).then_some(pair)
    }
}

impl<K: Eq + Hash, S: BuildHasher> sealed::BimapSideBuild<K> for HashedBimapSide<K, S> {}
impl<K: Eq + Hash, S: BuildHasher> BimapSideBuild<K> for HashedBimapSide<K, S> {
    type Config = Arc<S>;
    type Plan = HashPlan<S>;

    fn plan_from_keys<I>(
        config: &Self::Config,
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self::Plan, SidePlanError> {
        plan(Arc::clone(config), items, key)
    }

    fn commit(plan: Self::Plan, items: Vec<K>) -> Self {
        Self {
            items: items.into_boxed_slice(),
            slots: plan.slots,
            hasher: plan.hasher,
        }
    }
}

impl<K: Eq + Hash, S: BuildHasher> sealed::BimapSideBuildUnion<K> for HashedBimapSide<K, S> {}
impl<K: Eq + Hash, S: BuildHasher> BimapSideBuildUnion<K> for HashedBimapSide<K, S> {
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self::Plan, SidePlanError> {
        plan(Arc::clone(&self.hasher), items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = K> {
        self.items.into_vec().into_iter()
    }
}

fn plan<T, K: Eq + Hash, S: BuildHasher>(
    hasher: Arc<S>,
    items: &[T],
    key: impl Fn(&T) -> &K,
) -> Result<HashPlan<S>, SidePlanError> {
    let mut slots = empty_slots(items.len())?;
    for (second, item) in items.iter().enumerate() {
        let value = key(item);
        let hash = hasher.hash_one(value);
        let index = probe(&slots, hash, |first| key(&items[first]) == value);
        let first = slots[index].pair;
        if first != Slot::EMPTY.pair {
            return Err(SidePlanError::Duplicate { first, second });
        }
        slots[index] = Slot { hash, pair: second };
    }
    Ok(HashPlan {
        slots: slots.into_boxed_slice(),
        hasher,
    })
}

pub(super) fn empty_slots(len: usize) -> Result<Vec<Slot>, SidePlanError> {
    let capacity = if len == 0 {
        0
    } else {
        len.checked_mul(2)
            .and_then(usize::checked_next_power_of_two)
            .ok_or(SidePlanError::Capacity)?
    };
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(capacity)
        .map_err(|_| SidePlanError::Capacity)?;
    slots.resize(capacity, Slot::EMPTY);
    Ok(slots)
}

pub(super) fn probe(slots: &[Slot], hash: u64, matches: impl Fn(usize) -> bool) -> usize {
    let mask = slots.len() - 1;
    // The mask is a lossless divisor of the table's power-of-two slot count.
    let mut index = usize::try_from(hash & mask as u64).expect("masked hash fits in usize");
    loop {
        let slot = slots[index];
        if slot.pair == Slot::EMPTY.pair || (slot.hash == hash && matches(slot.pair)) {
            return index;
        }
        index = (index + 1) & mask;
    }
}
