//! Composable bimap side backed by [`MphfIndex`](crate::MphfIndex) and
//! stored-key verification (`Mphf` bimap side profile).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::hash::Hash;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSet, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    EncodedSetSide, RefValueBimapSide, SidePlanError,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};

use crate::index::MphfIndex;
use crate::policy::{MphfError, MphfPolicy};

/// Minimal perfect hash side of a frozen bimap (`Mphf` bimap side profile).
///
/// Each key is stored once in pair order so [`RefValueBimapSide::key_at`] lends
/// `&K` directly. A compact [`MphfIndex`] plus a `slot -> pair` mapping serves
/// borrowed `pair_of` lookups with stored-key equivalence verification (`0`
/// false positives). Build it through
/// [`BimapEngine::try_from_pairs`](frost_core::bimap::BimapEngine::try_from_pairs)
/// or [`BimapEngine::try_from_pairs_with`](frost_core::bimap::BimapEngine::try_from_pairs_with).
#[derive(Clone, Debug)]
pub struct MphfBimapSide<K> {
    items: Box<[K]>,
    index: MphfIndex,
    slot_to_pair: Box<[u32]>,
    policy: MphfPolicy,
}

impl<K> MphfBimapSide<K> {
    /// Borrows the underlying [`MphfIndex`].
    #[inline]
    #[must_use]
    pub fn index(&self) -> &MphfIndex {
        &self.index
    }

    /// Retained bytes of the MPHF index alone (excluding stored keys and the
    /// pair-order map).
    #[inline]
    #[must_use]
    pub fn index_retained_bytes(&self) -> usize {
        self.index.index_retained_bytes()
    }

    /// Retained index bits per key (`0.0` when empty).
    #[inline]
    #[must_use]
    pub fn index_bits_per_key(&self) -> f64 {
        self.index.index_bits_per_key()
    }

    /// Policy retained by this side for subsequent union builds.
    #[inline]
    #[must_use]
    pub const fn policy(&self) -> MphfPolicy {
        self.policy
    }
}

/// Planned minimal perfect hash index for an [`MphfBimapSide`].
#[derive(Debug)]
pub struct MphfPlan {
    index: MphfIndex,
    slot_to_pair: Box<[u32]>,
    policy: MphfPolicy,
}

impl<K> sealed::SnapshotBimapSide for MphfBimapSide<K> {}
impl<K> SnapshotBimapSide for MphfBimapSide<K> {}
impl<K> sealed::SnapshotValue for MphfBimapSide<K> {}
impl<K> SnapshotValue for MphfBimapSide<K> {}

impl<K> sealed::BimapSideInspect for MphfBimapSide<K> {}
impl<K> BimapSideInspect for MphfBimapSide<K> {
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

impl<K> sealed::RefValueBimapSide for MphfBimapSide<K> {}
impl<K> RefValueBimapSide for MphfBimapSide<K> {
    #[inline]
    fn key_at(&self, pair: usize) -> &K {
        &self.items[pair]
    }
}

impl<K> sealed::EncodedSetSide for MphfBimapSide<K> {}
impl<K> EncodedSetSide for MphfBimapSide<K> {
    type Set<'a>
        = BimapSet<'a, Self>
    where
        Self: 'a;

    #[inline]
    fn key_set(&self) -> BimapSet<'_, Self> {
        frost_core::bimap::__private::key_set(self)
    }
}

impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized> sealed::BorrowedBimapSide<Q> for MphfBimapSide<K> {}
impl<K: Borrow<Q>, Q: Eq + Hash + ?Sized> BorrowedBimapSide<Q> for MphfBimapSide<K> {
    #[inline]
    fn pair_of(&self, query: &Q) -> Option<usize> {
        let slot = self.index.lookup(query)?;
        let pair = usize::try_from(self.slot_to_pair[slot]).expect("pair index fits usize");
        (self.items[pair].borrow() == query).then_some(pair)
    }
}

impl<K: Eq + Hash> sealed::BimapSideBuild<K> for MphfBimapSide<K> {}
impl<K: Eq + Hash> BimapSideBuild<K> for MphfBimapSide<K> {
    type Config = MphfPolicy;
    type Plan = MphfPlan;

    fn plan_from_keys<I>(
        config: &Self::Config,
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self::Plan, SidePlanError> {
        plan(*config, items, key)
    }

    fn commit(plan: Self::Plan, items: Vec<K>) -> Self {
        Self {
            items: items.into_boxed_slice(),
            index: plan.index,
            slot_to_pair: plan.slot_to_pair,
            policy: plan.policy,
        }
    }
}

impl<K: Eq + Hash> sealed::BimapSideBuildUnion<K> for MphfBimapSide<K> {}
impl<K: Eq + Hash> BimapSideBuildUnion<K> for MphfBimapSide<K> {
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self::Plan, SidePlanError> {
        plan(self.policy, items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = K> {
        self.items.into_vec().into_iter()
    }
}

fn plan<I, K: Eq + Hash>(
    policy: MphfPolicy,
    items: &[I],
    key: impl Fn(&I) -> &K,
) -> Result<MphfPlan, SidePlanError> {
    let n = items.len();
    let (index, input_to_slot) =
        MphfIndex::try_build_with_slots(items, &key, policy).map_err(|err| match err {
            MphfError::DuplicateKey { first, second } => SidePlanError::Duplicate { first, second },
            MphfError::RetryExhausted { .. } | MphfError::CapacityExceeded => {
                SidePlanError::Capacity
            }
        })?;

    let mut slot_to_pair = Vec::new();
    slot_to_pair
        .try_reserve_exact(n)
        .map_err(|_| SidePlanError::Capacity)?;
    slot_to_pair.resize(n, 0_u32);

    for (pair, &slot_u32) in input_to_slot.iter().enumerate() {
        let slot = usize::try_from(slot_u32).expect("slot fits usize");
        slot_to_pair[slot] = u32::try_from(pair).map_err(|_| SidePlanError::Capacity)?;
    }

    Ok(MphfPlan {
        index,
        slot_to_pair: slot_to_pair.into_boxed_slice(),
        policy,
    })
}
