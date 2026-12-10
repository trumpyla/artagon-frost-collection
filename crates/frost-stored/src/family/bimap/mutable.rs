use alloc::vec::Vec;
use core::borrow::Borrow;

use frost_core::__private::rejected;
use frost_core::Rejected;
use frost_core::bimap::{BimapEngine, BimapError};

use super::ordered::SortedIds;
use super::{BimapThaw, OrderedBimapSide};

type InsertError<L, R> = Rejected<(L, R), BimapError>;

/// Monotonic mutable rank index: once an `Identity` side transitions to a
/// materialized index (`U32` or 64-bit `Usize`), it never reverts to `Identity`.
#[derive(Debug)]
enum MutableIds {
    Identity,
    U32(Vec<u32>),
    #[cfg(target_pointer_width = "64")]
    Usize(Vec<usize>),
}

impl MutableIds {
    #[inline]
    fn get(&self, rank: usize) -> usize {
        match self {
            Self::Identity => rank,
            Self::U32(ids) => ids[rank] as usize,
            #[cfg(target_pointer_width = "64")]
            Self::Usize(ids) => ids[rank],
        }
    }

    #[inline]
    fn rank_of<K: Borrow<Q>, Q: Ord + ?Sized>(
        &self,
        keys: &[K],
        query: &Q,
    ) -> Result<usize, usize> {
        match self {
            Self::Identity => keys.binary_search_by(|k| k.borrow().cmp(query)),
            Self::U32(ids) => ids.binary_search_by(|&pair| keys[pair as usize].borrow().cmp(query)),
            #[cfg(target_pointer_width = "64")]
            Self::Usize(ids) => ids.binary_search_by(|&pair| keys[pair].borrow().cmp(query)),
        }
    }

    fn try_prepare_insert(&mut self, len: usize, insert_rank: usize) -> Result<(), ()> {
        self.try_prepare_insert_with_limit(len, insert_rank, u32::MAX as usize)
    }

    fn try_prepare_insert_with_limit(
        &mut self,
        len: usize,
        insert_rank: usize,
        u32_limit: usize,
    ) -> Result<(), ()> {
        match self {
            Self::Identity => {
                if insert_rank == len {
                    return Ok(());
                }
                let needed = len.checked_add(1).ok_or(())?;
                #[cfg(target_pointer_width = "64")]
                if needed > u32_limit {
                    let mut ids = Vec::new();
                    ids.try_reserve(needed).map_err(|_| ())?;
                    ids.extend(0..len);
                    *self = Self::Usize(ids);
                    return Ok(());
                }
                #[cfg(not(target_pointer_width = "64"))]
                let _ = u32_limit;
                let mut ids = Vec::new();
                ids.try_reserve(needed).map_err(|_| ())?;
                let len_u32 = u32::try_from(len).expect("len fits u32");
                ids.extend(0..len_u32);
                *self = Self::U32(ids);
                Ok(())
            }
            Self::U32(ids) => {
                #[cfg(target_pointer_width = "64")]
                if len >= u32_limit {
                    let needed = len.checked_add(1).ok_or(())?;
                    let mut wide = Vec::new();
                    wide.try_reserve(needed).map_err(|_| ())?;
                    wide.extend(ids.iter().map(|&id| id as usize));
                    *self = Self::Usize(wide);
                    return Ok(());
                }
                ids.try_reserve(1).map_err(|_| ())
            }
            #[cfg(target_pointer_width = "64")]
            Self::Usize(ids) => ids.try_reserve(1).map_err(|_| ()),
        }
    }

    fn commit_insert(&mut self, insert_rank: usize, pair: usize) {
        match self {
            Self::Identity => {
                debug_assert_eq!(insert_rank, pair);
            }
            Self::U32(ids) => {
                ids.insert(insert_rank, u32::try_from(pair).expect("pair fits u32"));
            }
            #[cfg(target_pointer_width = "64")]
            Self::Usize(ids) => {
                ids.insert(insert_rank, pair);
            }
        }
    }

    fn remove_pair_id(&mut self, pair: usize, last: usize) {
        self.remove_pair_id_with_limit(pair, last, u32::MAX as usize);
    }

    fn remove_pair_id_with_limit(&mut self, pair: usize, last: usize, u32_limit: usize) {
        match self {
            Self::Identity => {
                // Removing the last or second-to-last slot preserves strict
                // ascending key order in `0..last` after `swap_remove(pair)`.
                if pair + 1 >= last {
                    return;
                }
                #[cfg(target_pointer_width = "64")]
                if last > u32_limit {
                    let mut ids = Vec::with_capacity(last);
                    ids.extend(0..pair);
                    ids.extend((pair + 1)..last);
                    ids.push(pair);
                    *self = Self::Usize(ids);
                    return;
                }
                #[cfg(not(target_pointer_width = "64"))]
                let _ = u32_limit;
                let p = u32::try_from(pair).expect("pair fits u32");
                let l = u32::try_from(last).expect("last fits u32");
                let mut ids = Vec::with_capacity(last);
                ids.extend(0..p);
                ids.extend((p + 1)..l);
                ids.push(p);
                *self = Self::U32(ids);
            }
            Self::U32(ids) => {
                let p = u32::try_from(pair).expect("pair fits u32");
                let l = u32::try_from(last).expect("last fits u32");
                let rank = ids.iter().position(|&id| id == p).expect("pair is indexed");
                ids.remove(rank);
                if pair != last {
                    let moved = ids
                        .iter_mut()
                        .find(|id| **id == l)
                        .expect("last pair is indexed");
                    *moved = p;
                }
            }
            #[cfg(target_pointer_width = "64")]
            Self::Usize(ids) => {
                let rank = ids
                    .iter()
                    .position(|&id| id == pair)
                    .expect("pair is indexed");
                ids.remove(rank);
                if pair != last {
                    let moved = ids
                        .iter_mut()
                        .find(|id| **id == last)
                        .expect("last pair is indexed");
                    *moved = pair;
                }
            }
        }
    }

    #[inline]
    fn into_sorted_ids(self) -> SortedIds {
        match self {
            Self::Identity => SortedIds::Identity,
            Self::U32(ids) => SortedIds::U32(ids.into_boxed_slice()),
            #[cfg(target_pointer_width = "64")]
            Self::Usize(ids) => SortedIds::Usize(ids.into_boxed_slice()),
        }
    }

    #[inline]
    fn from_sorted_ids(ids: SortedIds) -> Self {
        match ids {
            SortedIds::Identity => Self::Identity,
            SortedIds::U32(ids) => Self::U32(ids.into_vec()),
            #[cfg(target_pointer_width = "64")]
            SortedIds::Usize(ids) => Self::Usize(ids.into_vec()),
        }
    }
}

/// Mutable bimap with ordered endpoint indexes.
///
/// Lookups use binary search. Insert and remove shift entries in the index
/// vectors. Endpoints are stored in parallel struct-of-arrays buffers so `freeze` and `thaw`
/// move ownership in `O(1)` without copying keys.
#[derive(Debug)]
pub struct MutableOrderedBimap<L, R> {
    left_keys: Vec<L>,
    right_keys: Vec<R>,
    left: MutableIds,
    right: MutableIds,
}

impl<L, R> Default for MutableOrderedBimap<L, R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<L, R> MutableOrderedBimap<L, R> {
    /// Create an empty map.
    pub const fn new() -> Self {
        Self {
            left_keys: Vec::new(),
            right_keys: Vec::new(),
            left: MutableIds::Identity,
            right: MutableIds::Identity,
        }
    }

    /// Number of endpoint pairs.
    #[inline]
    pub fn len(&self) -> usize {
        self.left_keys.len()
    }

    /// Whether there are no pairs.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.left_keys.is_empty()
    }

    /// Borrow the right endpoint for a left key.
    #[inline]
    pub fn get_by_left<Q: Ord + ?Sized>(&self, left: &Q) -> Option<&R>
    where
        L: Borrow<Q>,
    {
        self.left_rank(left)
            .ok()
            .map(|rank| &self.right_keys[self.left.get(rank)])
    }

    /// Borrow the left endpoint for a right key.
    #[inline]
    pub fn get_by_right<Q: Ord + ?Sized>(&self, right: &Q) -> Option<&L>
    where
        R: Borrow<Q>,
    {
        self.right_rank(right)
            .ok()
            .map(|rank| &self.left_keys[self.right.get(rank)])
    }

    /// Remove a pair by its left endpoint and return both values.
    pub fn remove_left<Q: Ord + ?Sized>(&mut self, left: &Q) -> Option<(L, R)>
    where
        L: Borrow<Q>,
    {
        let pair = self.left.get(self.left_rank(left).ok()?);
        Some(self.remove_pair(pair))
    }

    /// Remove a pair by its right endpoint and return both values.
    pub fn remove_right<Q: Ord + ?Sized>(&mut self, right: &Q) -> Option<(L, R)>
    where
        R: Borrow<Q>,
    {
        let pair = self.right.get(self.right_rank(right).ok()?);
        Some(self.remove_pair(pair))
    }

    /// Freeze both indexes without comparing or cloning endpoints.
    /// The frozen side views borrow the moved endpoints in current pair order.
    #[inline]
    pub fn freeze(self) -> BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>> {
        frost_core::bimap::__private::from_sides(
            OrderedBimapSide::from_parts(self.left_keys, self.left.into_sorted_ids()),
            OrderedBimapSide::from_parts(self.right_keys, self.right.into_sorted_ids()),
        )
    }

    #[inline]
    fn from_sides(left: OrderedBimapSide<L>, right: OrderedBimapSide<R>) -> Self {
        let (left_keys, left) = left.into_parts();
        let (right_keys, right) = right.into_parts();
        Self {
            left_keys,
            right_keys,
            left: MutableIds::from_sorted_ids(left),
            right: MutableIds::from_sorted_ids(right),
        }
    }

    #[inline]
    fn left_rank<Q: Ord + ?Sized>(&self, left: &Q) -> Result<usize, usize>
    where
        L: Borrow<Q>,
    {
        self.left.rank_of(&self.left_keys, left)
    }

    #[inline]
    fn right_rank<Q: Ord + ?Sized>(&self, right: &Q) -> Result<usize, usize>
    where
        R: Borrow<Q>,
    {
        self.right.rank_of(&self.right_keys, right)
    }

    fn remove_pair(&mut self, pair: usize) -> (L, R) {
        let last = self.len() - 1;
        self.left.remove_pair_id(pair, last);
        self.right.remove_pair_id(pair, last);
        (
            self.left_keys.swap_remove(pair),
            self.right_keys.swap_remove(pair),
        )
    }
}

impl<L: Ord, R: Ord> MutableOrderedBimap<L, R> {
    /// Insert a pair if both endpoints are vacant.
    ///
    /// # Errors
    ///
    /// Returns the pair unchanged if either endpoint is occupied or capacity
    /// is exhausted. Witnesses identify the occupied and proposed pair slots.
    pub fn try_insert(&mut self, left: L, right: R) -> Result<(), InsertError<L, R>> {
        let left_rank = self.left_rank(&left);
        let right_rank = self.right_rank(&right);
        let pair = self.len();
        if let Some(error) = BimapError::from_witnesses(
            left_rank.ok().map(|rank| (self.left.get(rank), pair)),
            right_rank.ok().map(|rank| (self.right.get(rank), pair)),
        ) {
            return Err(rejected((left, right), error));
        }
        if self.left_keys.try_reserve(1).is_err() || self.right_keys.try_reserve(1).is_err() {
            return Err(rejected((left, right), BimapError::Capacity));
        }
        let left_ins = left_rank.expect_err("left endpoint is vacant");
        let right_ins = right_rank.expect_err("right endpoint is vacant");
        if self.left.try_prepare_insert(pair, left_ins).is_err() {
            return Err(rejected((left, right), BimapError::LeftCapacity));
        }
        if self.right.try_prepare_insert(pair, right_ins).is_err() {
            return Err(rejected((left, right), BimapError::RightCapacity));
        }
        self.left.commit_insert(left_ins, pair);
        self.right.commit_insert(right_ins, pair);
        self.left_keys.push(left);
        self.right_keys.push(right);
        Ok(())
    }
}

impl<L, R> BimapThaw for BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>> {
    type Mutable = MutableOrderedBimap<L, R>;

    /// Restore the mutable ordered bimap without comparing or cloning keys.
    #[inline]
    fn thaw(self) -> MutableOrderedBimap<L, R> {
        let (left, right) = frost_core::bimap::__private::into_sides(self);
        MutableOrderedBimap::from_sides(left, right)
    }
}

impl<L, R> From<BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>>>
    for MutableOrderedBimap<L, R>
{
    #[inline]
    fn from(frozen: BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>>) -> Self {
        frozen.thaw()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unit test exercising `Identity`, `U32`, and 64-bit `Usize` rank
    /// representations across `OrderedBimapSide`, `plan_with_u32_limit`, and
    /// `MutableOrderedBimap` on a small valid fixture.
    #[test]
    fn bimap_identity_u32_and_usize_rank_seams() {
        use super::super::ordered::plan_with_u32_limit;
        use frost_core::bimap::{BorrowedBimapSide, SortedBimapSide};

        // 1. Identity side: ordered pairs + remove tail/penultimate/middle.
        let mut id_map = MutableOrderedBimap::new();
        for i in 0..6_u32 {
            id_map.try_insert(i * 2, i * 10).unwrap();
        }
        assert!(matches!(id_map.left, MutableIds::Identity));
        assert!(matches!(id_map.right, MutableIds::Identity));
        assert_eq!(id_map.remove_left(&10), Some((10, 50)));
        assert!(matches!(id_map.left, MutableIds::Identity));
        assert_eq!(id_map.remove_left(&6), Some((6, 30)));
        assert!(matches!(id_map.left, MutableIds::Identity));
        assert_eq!(id_map.remove_left(&2), Some((2, 10)));
        assert!(matches!(id_map.left, MutableIds::U32(_)));
        let frozen_id = id_map.freeze();
        assert_eq!(frozen_id.get_by_left(&8), Some(&40));
        assert_eq!(frozen_id.get_by_left(&2), None);
        let thawed_id = frozen_id.thaw();
        assert_eq!(thawed_id.get_by_right(&40), Some(&8));

        // 2. Identity frozen side thawed directly + ascending & out-of-order inserts.
        let asc = BimapEngine::<OrderedBimapSide<u32>, OrderedBimapSide<u32>>::try_from_pairs(
            alloc::vec![(1, 10), (2, 20), (3, 30)],
        )
        .unwrap();
        assert_eq!(asc.get_by_left(&2), Some(&20));
        assert_eq!(asc.get_by_left(&9), None);
        let mut asc_mut = asc.thaw();
        assert!(matches!(asc_mut.left, MutableIds::Identity));
        asc_mut.try_insert(4, 40).unwrap();
        assert!(matches!(asc_mut.left, MutableIds::Identity));
        asc_mut.try_insert(0, 50).unwrap();
        assert!(matches!(asc_mut.left, MutableIds::U32(_)));
        assert!(matches!(asc_mut.right, MutableIds::Identity));
        assert_eq!(asc_mut.get_by_left(&0), Some(&50));
        assert_eq!(asc_mut.get_by_right(&50), Some(&0));

        // 3. 64-bit Usize seam on a small fixture via `u32_limit = 2`.
        #[cfg(target_pointer_width = "64")]
        {
            let items = [40_u32, 10, 30, 20];
            let plan_wide = plan_with_u32_limit(&items, |x| x, 2).unwrap();
            assert!(matches!(plan_wide.0, SortedIds::Usize(_)));
            let side = OrderedBimapSide::from_parts(items.to_vec(), plan_wide.0);
            assert_eq!(side.sorted_pair(0), 1);
            assert_eq!(side.sorted_pair(3), 0);
            assert_eq!(side.pair_of(&30), Some(2));
            assert_eq!(side.pair_of(&99), None);

            let dup_items = [20_u32, 10, 20, 10, 20];
            let dup_err = plan_with_u32_limit(&dup_items, |x| x, 2).unwrap_err();
            assert_eq!(
                dup_err,
                frost_core::bimap::SidePlanError::Duplicate {
                    first: 0,
                    second: 2
                }
            );

            let (_, wide_sorted) = side.into_parts();
            let mut wide_mut = MutableIds::from_sorted_ids(wide_sorted);
            assert!(matches!(wide_mut, MutableIds::Usize(_)));
            assert_eq!(wide_mut.get(0), 1);
            assert_eq!(wide_mut.rank_of(&items, &30), Ok(2));
            wide_mut.try_prepare_insert_with_limit(4, 2, 2).unwrap();
            wide_mut.commit_insert(2, 4);
            wide_mut.remove_pair_id_with_limit(1, 4, 2);
            wide_mut.remove_pair_id_with_limit(3, 3, 2);
            let back = wide_mut.into_sorted_ids();
            assert!(matches!(back, SortedIds::Usize(_)));

            // Identity -> Usize on out-of-order insert and middle removal.
            let mut id_ins = MutableIds::Identity;
            id_ins.try_prepare_insert_with_limit(3, 1, 2).unwrap();
            assert!(matches!(id_ins, MutableIds::Usize(_)));

            let mut id_rem = MutableIds::Identity;
            id_rem.remove_pair_id_with_limit(0, 3, 2);
            assert!(matches!(id_rem, MutableIds::Usize(_)));

            // U32 -> Usize promotion on insert at limit.
            let mut u32_prom = MutableIds::U32(alloc::vec![1, 0]);
            u32_prom.try_prepare_insert_with_limit(2, 1, 2).unwrap();
            assert!(matches!(u32_prom, MutableIds::Usize(_)));
        }
    }
}

#[cfg(feature = "std")]
mod hash {
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use core::borrow::Borrow;
    use core::hash::{BuildHasher, Hash};
    use std::hash::RandomState;

    use frost_core::__private::rejected;
    use frost_core::bimap::{BimapEngine, BimapError, SidePlanError};

    use super::{BimapThaw, InsertError};
    use crate::family::bimap::hashed::{HashedBimapSide, Slot, empty_slots, probe};

    /// Mutable bimap with independently configured hash indexes.
    ///
    /// Endpoints are stored in parallel struct-of-arrays buffers so `freeze` and `thaw`
    /// move ownership in `O(1)` without hashing or copying keys.
    #[derive(Debug)]
    pub struct MutableHashBimap<L, R, SL = RandomState, SR = RandomState> {
        left_keys: Vec<L>,
        right_keys: Vec<R>,
        left: Vec<Slot>,
        right: Vec<Slot>,
        left_hasher: Arc<SL>,
        right_hasher: Arc<SR>,
    }

    impl<L, R> Default for MutableHashBimap<L, R> {
        fn default() -> Self {
            Self::new()
        }
    }

    impl<L, R> MutableHashBimap<L, R> {
        /// Create an empty map with independently randomized hashers.
        pub fn new() -> Self {
            Self::with_hashers(RandomState::new(), RandomState::new())
        }
    }

    impl<L, R, SL, SR> MutableHashBimap<L, R, SL, SR> {
        /// Create an empty map with the given hashers.
        pub fn with_hashers(left_hasher: SL, right_hasher: SR) -> Self {
            Self {
                left_keys: Vec::new(),
                right_keys: Vec::new(),
                left: Vec::new(),
                right: Vec::new(),
                left_hasher: Arc::new(left_hasher),
                right_hasher: Arc::new(right_hasher),
            }
        }

        /// Number of endpoint pairs.
        #[inline]
        pub fn len(&self) -> usize {
            self.left_keys.len()
        }

        /// Whether there are no pairs.
        #[inline]
        pub fn is_empty(&self) -> bool {
            self.left_keys.is_empty()
        }

        /// Freeze both indexes without hashing or cloning endpoints.
        /// The frozen side views borrow the moved endpoints in current pair order.
        #[inline]
        pub fn freeze(self) -> BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>> {
            frost_core::bimap::__private::from_sides(
                HashedBimapSide::from_parts(self.left_keys, self.left, self.left_hasher),
                HashedBimapSide::from_parts(self.right_keys, self.right, self.right_hasher),
            )
        }
    }

    impl<L, R, SL, SR> BimapThaw for BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>> {
        type Mutable = MutableHashBimap<L, R, SL, SR>;

        /// Restore the mutable hash bimap without hashing or cloning keys.
        #[inline]
        fn thaw(self) -> MutableHashBimap<L, R, SL, SR> {
            let (left, right) = frost_core::bimap::__private::into_sides(self);
            let (left_keys, left, left_hasher) = left.into_parts();
            let (right_keys, right, right_hasher) = right.into_parts();
            MutableHashBimap {
                left_keys,
                right_keys,
                left,
                right,
                left_hasher,
                right_hasher,
            }
        }
    }

    impl<L, R, SL, SR> From<BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>>>
        for MutableHashBimap<L, R, SL, SR>
    {
        #[inline]
        fn from(frozen: BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>>) -> Self {
            frozen.thaw()
        }
    }

    impl<L, R, SL: BuildHasher, SR: BuildHasher> MutableHashBimap<L, R, SL, SR> {
        /// Borrow the right endpoint for a left key.
        #[inline]
        pub fn get_by_left<Q: Eq + Hash + ?Sized>(&self, left: &Q) -> Option<&R>
        where
            L: Borrow<Q>,
        {
            self.find_left(left).map(|pair| &self.right_keys[pair])
        }

        /// Borrow the left endpoint for a right key.
        #[inline]
        pub fn get_by_right<Q: Eq + Hash + ?Sized>(&self, right: &Q) -> Option<&L>
        where
            R: Borrow<Q>,
        {
            self.find_right(right).map(|pair| &self.left_keys[pair])
        }

        #[inline]
        fn find_left<Q: Eq + Hash + ?Sized>(&self, left: &Q) -> Option<usize>
        where
            L: Borrow<Q>,
        {
            find(&self.left, self.left_hasher.hash_one(left), |pair| {
                self.left_keys[pair].borrow() == left
            })
        }

        #[inline]
        fn find_right<Q: Eq + Hash + ?Sized>(&self, right: &Q) -> Option<usize>
        where
            R: Borrow<Q>,
        {
            find(&self.right, self.right_hasher.hash_one(right), |pair| {
                self.right_keys[pair].borrow() == right
            })
        }
    }

    impl<L: Eq + Hash, R: Eq + Hash, SL: BuildHasher, SR: BuildHasher> MutableHashBimap<L, R, SL, SR> {
        /// Insert a pair if both endpoints are vacant.
        ///
        /// # Errors
        ///
        /// Returns the pair unchanged if either endpoint is occupied or capacity
        /// is exhausted. Witnesses identify the occupied and proposed pair slots.
        pub fn try_insert(&mut self, left: L, right: R) -> Result<(), InsertError<L, R>> {
            let left_hash = self.left_hasher.hash_one(&left);
            let right_hash = self.right_hasher.hash_one(&right);
            let pair = self.len();
            if let Some(error) = BimapError::from_witnesses(
                find(&self.left, left_hash, |id| self.left_keys[id] == left).map(|id| (id, pair)),
                find(&self.right, right_hash, |id| self.right_keys[id] == right)
                    .map(|id| (id, pair)),
            ) {
                return Err(rejected((left, right), error));
            }
            if self.left_keys.try_reserve(1).is_err() || self.right_keys.try_reserve(1).is_err() {
                return Err(rejected((left, right), BimapError::Capacity));
            }
            if prepare(&mut self.left, pair).is_err() {
                return Err(rejected((left, right), BimapError::LeftCapacity));
            }
            if prepare(&mut self.right, pair).is_err() {
                return Err(rejected((left, right), BimapError::RightCapacity));
            }
            put(
                &mut self.left,
                Slot {
                    hash: left_hash,
                    pair,
                },
            );
            put(
                &mut self.right,
                Slot {
                    hash: right_hash,
                    pair,
                },
            );
            self.left_keys.push(left);
            self.right_keys.push(right);
            Ok(())
        }

        /// Remove a pair by its left endpoint and return both values.
        pub fn remove_left<Q: Eq + Hash + ?Sized>(&mut self, left: &Q) -> Option<(L, R)>
        where
            L: Borrow<Q>,
        {
            let pair = self.find_left(left)?;
            Some(self.remove_pair(pair))
        }

        /// Remove a pair by its right endpoint and return both values.
        pub fn remove_right<Q: Eq + Hash + ?Sized>(&mut self, right: &Q) -> Option<(L, R)>
        where
            R: Borrow<Q>,
        {
            let pair = self.find_right(right)?;
            Some(self.remove_pair(pair))
        }

        fn remove_pair(&mut self, pair: usize) -> (L, R) {
            let last = self.len() - 1;
            let left = locate(
                &self.left,
                self.left_hasher.hash_one(&self.left_keys[pair]),
                pair,
            );
            let right = locate(
                &self.right,
                self.right_hasher.hash_one(&self.right_keys[pair]),
                pair,
            );
            if pair != last {
                let moved_left = locate(
                    &self.left,
                    self.left_hasher.hash_one(&self.left_keys[last]),
                    last,
                );
                let moved_right = locate(
                    &self.right,
                    self.right_hasher.hash_one(&self.right_keys[last]),
                    last,
                );
                self.left[moved_left].pair = pair;
                self.right[moved_right].pair = pair;
            }
            erase(&mut self.left, left);
            erase(&mut self.right, right);
            (
                self.left_keys.swap_remove(pair),
                self.right_keys.swap_remove(pair),
            )
        }
    }

    fn find(slots: &[Slot], hash: u64, matches: impl Fn(usize) -> bool) -> Option<usize> {
        if slots.is_empty() {
            return None;
        }
        let slot = slots[probe(slots, hash, matches)];
        (slot.pair != Slot::EMPTY.pair).then_some(slot.pair)
    }

    fn prepare(slots: &mut Vec<Slot>, len: usize) -> Result<(), SidePlanError> {
        if len >= slots.len() / 2 {
            let mut grown = empty_slots(len + 1)?;
            for &slot in slots.iter().filter(|slot| slot.pair != Slot::EMPTY.pair) {
                put(&mut grown, slot);
            }
            *slots = grown;
        }
        Ok(())
    }

    fn put(slots: &mut [Slot], entry: Slot) {
        let index = probe(slots, entry.hash, |_| false);
        slots[index] = entry;
    }

    fn locate(slots: &[Slot], hash: u64, pair: usize) -> usize {
        probe(slots, hash, |candidate| candidate == pair)
    }

    fn erase(slots: &mut [Slot], mut hole: usize) {
        let mask = slots.len() - 1;
        let mut cursor = (hole + 1) & mask;
        loop {
            let entry = slots[cursor];
            if entry.pair == Slot::EMPTY.pair {
                slots[hole] = Slot::EMPTY;
                return;
            }
            let target =
                usize::try_from(entry.hash & mask as u64).expect("masked hash fits in usize");
            if cursor.wrapping_sub(target) & mask >= cursor.wrapping_sub(hole) & mask {
                slots[hole] = entry;
                hole = cursor;
            }
            cursor = (cursor + 1) & mask;
        }
    }
}

#[cfg(feature = "std")]
pub use hash::MutableHashBimap;
