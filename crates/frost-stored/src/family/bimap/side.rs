//! Local side protocols until the shared bimap engine is wired in.

use alloc::vec::Vec;
use frost_core::__private::sealed;

use super::BimapConflict;

#[derive(Debug)]
pub enum SidePlanError {
    Duplicate(usize, usize),
    Capacity,
}

pub trait BimapSideInspect: sealed::BimapSideInspect {
    type Key;

    fn len(&self) -> usize;
    fn key(&self, pair: usize) -> &Self::Key;
    fn traversal_id(&self, index: usize) -> usize;
}

pub trait BorrowedBimapSide<Q: ?Sized>: sealed::BorrowedBimapSide<Q> {
    fn find(&self, query: &Q) -> Option<usize>;
}

pub trait BimapSideBuild<K>: sealed::BimapSideBuild<K> + Sized {
    type Config;
    type Plan;

    fn plan_from_keys(config: &Self::Config, items: &[K]) -> Result<Self::Plan, SidePlanError>;
    fn commit(plan: Self::Plan, items: Vec<K>) -> Self;
}

pub trait BimapSideBuildUnion<K>: BimapSideBuild<K> + sealed::BimapSideBuildUnion<K> {
    fn plan_union(&self, items: &[&K]) -> Result<Self::Plan, SidePlanError>;
    fn into_keys(self) -> Vec<K>;
}

pub(super) fn both_plans<L, R>(
    left: Result<L, SidePlanError>,
    right: Result<R, SidePlanError>,
) -> Result<(L, R), BimapConflict> {
    match (left, right) {
        (Ok(left), Ok(right)) => Ok((left, right)),
        (Err(SidePlanError::Capacity), _) | (_, Err(SidePlanError::Capacity)) => {
            Err(BimapConflict::CapacityExceeded)
        }
        (left, right) => {
            let duplicate = |error| match error {
                Some(SidePlanError::Duplicate(first, second)) => Some((first, second)),
                _ => None,
            };
            Err(
                BimapConflict::from_witnesses(duplicate(left.err()), duplicate(right.err()))
                    .expect("at least one side reported a duplicate"),
            )
        }
    }
}
