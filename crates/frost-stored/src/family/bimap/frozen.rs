use alloc::vec::Vec;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{Len, SetContains};
use frost_core::{Rejected, SnapshotBimapSide, SnapshotValue};

use super::BimapConflict;
use super::ordered::OrderedBimapSide;
use super::side::{
    BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide, both_plans,
};

/// Immutable partial bijection over two independently selected endpoint indexes.
///
/// Each index owns one key per pair. Building from pairs preserves input order.
#[derive(Clone, Debug)]
pub struct FrozenBimap<L, R> {
    left: L,
    right: R,
}

type PairRejection<L, R> = Rejected<Vec<(L, R)>, BimapConflict>;
type UnionRejection<B> = Rejected<(B, B), BimapConflict>;
type UnionPlan<L, R> = (Vec<bool>, L, R);

impl<L, R> FrozenBimap<L, R> {
    pub(super) const fn from_sides(left: L, right: R) -> Self {
        Self { left, right }
    }

    pub(super) fn into_sides(self) -> (L, R) {
        (self.left, self.right)
    }

    /// Validate both sides using their default index configurations.
    ///
    /// # Errors
    ///
    /// Returns the original pairs and their input indices if either side has
    /// duplicate keys, or returns the original pairs if an index cannot grow.
    pub fn try_from_pairs<A, B>(pairs: Vec<(A, B)>) -> Result<Self, PairRejection<A, B>>
    where
        L: BimapSideBuild<A, Config: Default>,
        R: BimapSideBuild<B, Config: Default>,
    {
        Self::try_from_pairs_with(pairs, L::Config::default(), R::Config::default())
    }

    /// Validate both sides using explicit index configurations.
    ///
    /// # Errors
    ///
    /// Returns the original pairs in their original allocation on conflict or
    /// index capacity failure. An exact duplicate conflicts on both sides.
    pub fn try_from_pairs_with<A, B>(
        mut pairs: Vec<(A, B)>,
        left_config: impl Into<L::Config>,
        right_config: impl Into<R::Config>,
    ) -> Result<Self, PairRejection<A, B>>
    where
        L: BimapSideBuild<A>,
        R: BimapSideBuild<B>,
    {
        let mut left = Vec::new();
        let mut right = Vec::new();
        if left.try_reserve_exact(pairs.len()).is_err()
            || right.try_reserve_exact(pairs.len()).is_err()
        {
            return Err(rejected(pairs, BimapConflict::CapacityExceeded));
        }
        for (first, second) in pairs.drain(..) {
            left.push(first);
            right.push(second);
        }

        match both_plans(
            L::plan_from_keys(&left_config.into(), &left),
            R::plan_from_keys(&right_config.into(), &right),
        ) {
            Ok((left_plan, right_plan)) => Ok(Self {
                left: L::commit(left_plan, left),
                right: R::commit(right_plan, right),
            }),
            Err(error) => {
                pairs.extend(left.into_iter().zip(right));
                Err(rejected(pairs, error))
            }
        }
    }

    /// Swap the two directions in constant time and without allocation.
    #[must_use]
    pub fn inverse(self) -> FrozenBimap<R, L> {
        FrozenBimap {
            left: self.right,
            right: self.left,
        }
    }
}

impl<L: BimapSideInspect, R: BimapSideInspect> FrozenBimap<L, R> {
    /// Number of endpoint pairs.
    pub fn len(&self) -> usize {
        self.left.len()
    }

    /// Whether there are no pairs.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Borrow the right endpoint for a left key.
    pub fn get_right<Q: ?Sized>(&self, left: &Q) -> Option<&R::Key>
    where
        L: BorrowedBimapSide<Q>,
    {
        self.left.find(left).map(|pair| self.right.key(pair))
    }

    /// Borrow the left endpoint for a right key.
    pub fn get_left<Q: ?Sized>(&self, right: &Q) -> Option<&L::Key>
    where
        R: BorrowedBimapSide<Q>,
    {
        self.right.find(right).map(|pair| self.left.key(pair))
    }

    /// Traverse endpoint pairs in storage order. Inversion preserves this order.
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = (&L::Key, &R::Key)> + ExactSizeIterator + FusedIterator + '_
    {
        (0..self.len()).map(|pair| (self.left.key(pair), self.right.key(pair)))
    }

    /// Borrow the set of left endpoints without copying or allocating.
    pub const fn left_set(&self) -> BimapSet<'_, L> {
        BimapSet { side: &self.left }
    }

    /// Borrow the set of right endpoints without copying or allocating.
    pub const fn right_set(&self) -> BimapSet<'_, R> {
        BimapSet { side: &self.right }
    }
}

impl<L, R> FrozenBimap<L, R>
where
    L: BimapSideInspect
        + BimapSideBuildUnion<<L as BimapSideInspect>::Key>
        + BorrowedBimapSide<<L as BimapSideInspect>::Key>,
    R: BimapSideInspect
        + BimapSideBuildUnion<<R as BimapSideInspect>::Key>
        + BorrowedBimapSide<<R as BimapSideInspect>::Key>,
{
    /// Move two compatible maps into their union, retaining the left
    /// operand's representatives on equivalent pairs.
    ///
    /// # Errors
    ///
    /// Returns both inputs intact when they conflict or an index cannot grow.
    /// Witnesses index the inputs as if their pair sequences were concatenated.
    pub fn try_union_owned(self, other: Self) -> Result<Self, UnionRejection<Self>> {
        let (keep, left_plan, right_plan) = match self.union_plan(&other) {
            Ok(plan) => plan,
            Err(error) => return Err(rejected((self, other), error)),
        };
        // Reserve before consuming either side. After planning, only moves and
        // the destruction of redundant right-operand representatives remain.
        let additional = keep.iter().filter(|&&keep| keep).count();
        let total = self.len() + additional;
        let mut left = Vec::new();
        let mut right = Vec::new();
        if left.try_reserve_exact(total).is_err() || right.try_reserve_exact(total).is_err() {
            return Err(rejected((self, other), BimapConflict::CapacityExceeded));
        }
        left.extend(self.left.into_keys());
        right.extend(self.right.into_keys());
        left.extend(
            other
                .left
                .into_keys()
                .into_iter()
                .zip(&keep)
                .filter_map(|(key, &keep)| keep.then_some(key)),
        );
        right.extend(
            other
                .right
                .into_keys()
                .into_iter()
                .zip(&keep)
                .filter_map(|(key, &keep)| keep.then_some(key)),
        );
        Ok(Self {
            left: L::commit(left_plan, left),
            right: R::commit(right_plan, right),
        })
    }

    /// Clone the representatives selected by a compatible union.
    ///
    /// # Errors
    ///
    /// Returns a conflict with concatenated input indices, or a capacity
    /// error. Validation happens before any endpoint is cloned.
    pub fn try_union(&self, other: &Self) -> Result<Self, BimapConflict>
    where
        L::Key: Clone,
        R::Key: Clone,
    {
        let (keep, left_plan, right_plan) = self.union_plan(other)?;
        let (left, right) = self
            .iter()
            .chain(
                other
                    .iter()
                    .zip(keep)
                    .filter_map(|(pair, keep)| keep.then_some(pair)),
            )
            .map(|(left, right)| (left.clone(), right.clone()))
            .unzip();
        Ok(Self {
            left: L::commit(left_plan, left),
            right: R::commit(right_plan, right),
        })
    }

    fn union_plan(&self, other: &Self) -> Result<UnionPlan<L::Plan, R::Plan>, BimapConflict> {
        let capacity = self
            .len()
            .checked_add(other.len())
            .ok_or(BimapConflict::CapacityExceeded)?;
        let mut keep = Vec::new();
        keep.try_reserve_exact(other.len())
            .map_err(|_| BimapConflict::CapacityExceeded)?;
        let mut left_conflict = None;
        let mut right_conflict = None;
        for (pair, (left, right)) in other.iter().enumerate() {
            let left = self.left.find(left);
            let right = self.right.find(right);
            if left != right {
                if let Some(first) = left {
                    left_conflict.get_or_insert((first, self.len() + pair));
                }
                if let Some(first) = right {
                    right_conflict.get_or_insert((first, self.len() + pair));
                }
                if left_conflict.is_some() && right_conflict.is_some() {
                    break;
                }
            }
            keep.push(left.is_none() && right.is_none());
        }
        if let Some(error) = BimapConflict::from_witnesses(left_conflict, right_conflict) {
            return Err(error);
        }

        let mut left = Vec::new();
        let mut right = Vec::new();
        left.try_reserve_exact(capacity)
            .map_err(|_| BimapConflict::CapacityExceeded)?;
        right
            .try_reserve_exact(capacity)
            .map_err(|_| BimapConflict::CapacityExceeded)?;
        for (first, second) in self.iter().chain(
            other
                .iter()
                .zip(&keep)
                .filter_map(|(pair, &keep)| keep.then_some(pair)),
        ) {
            left.push(first);
            right.push(second);
        }
        let (left, right) = both_plans(self.left.plan_union(&left), self.right.plan_union(&right))?;
        Ok((keep, left, right))
    }
}

impl<L, R, A, B> PartialEq<FrozenBimap<A, B>> for FrozenBimap<L, R>
where
    L: BimapSideInspect,
    R: BimapSideInspect,
    A: BimapSideInspect<Key = L::Key> + BorrowedBimapSide<L::Key>,
    B: BimapSideInspect<Key = R::Key> + BorrowedBimapSide<R::Key>,
{
    fn eq(&self, other: &FrozenBimap<A, B>) -> bool {
        self.len() == other.len()
            && self.iter().all(|(left, right)| {
                other
                    .left
                    .find(left)
                    .is_some_and(|pair| other.right.find(right) == Some(pair))
            })
    }
}

impl<L, R> Eq for FrozenBimap<L, R>
where
    L: BimapSideInspect + BorrowedBimapSide<<L as BimapSideInspect>::Key>,
    R: BimapSideInspect + BorrowedBimapSide<<R as BimapSideInspect>::Key>,
{
}

impl<K, R> Hash for FrozenBimap<OrderedBimapSide<K>, R>
where
    K: Ord + Hash,
    R: BimapSideInspect + BorrowedBimapSide<<R as BimapSideInspect>::Key>,
    R::Key: Hash,
{
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.len().hash(state);
        for rank in 0..self.len() {
            let pair = self.left.traversal_id(rank);
            self.left.key(pair).hash(state);
            self.right.key(pair).hash(state);
        }
    }
}

impl<L: SnapshotBimapSide, R: SnapshotBimapSide> sealed::SnapshotValue for FrozenBimap<L, R> {}
impl<L: SnapshotBimapSide, R: SnapshotBimapSide> SnapshotValue for FrozenBimap<L, R> {}

impl<L: BimapSideInspect, R: BimapSideInspect> Len for FrozenBimap<L, R> {
    fn len(&self) -> usize {
        self.len()
    }
}

/// Borrowed endpoint set. Ordered endpoints traverse in ascending order.
#[derive(Debug)]
pub struct BimapSet<'a, S> {
    side: &'a S,
}

impl<S: BimapSideInspect> BimapSet<'_, S> {
    /// Number of endpoints.
    pub fn len(&self) -> usize {
        self.side.len()
    }

    /// Whether there are no endpoints.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Test membership using the underlying endpoint index.
    pub fn contains<Q: ?Sized>(&self, query: &Q) -> bool
    where
        S: BorrowedBimapSide<Q>,
    {
        self.side.find(query).is_some()
    }

    /// Traverse endpoints in the side's native order.
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = &S::Key> + ExactSizeIterator + FusedIterator + '_ {
        (0..self.len()).map(|index| self.side.key(self.side.traversal_id(index)))
    }
}

impl<S: BimapSideInspect> Len for BimapSet<'_, S> {
    fn len(&self) -> usize {
        self.len()
    }
}

impl<Q: ?Sized, S: BimapSideInspect + BorrowedBimapSide<Q>> SetContains<Q> for BimapSet<'_, S> {
    fn contains(&self, query: &Q) -> bool {
        self.contains(query)
    }
}
