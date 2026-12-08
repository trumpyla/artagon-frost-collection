use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;

use frost_core::__private::rejected;
use frost_core::Rejected;
use frost_core::bimap::{BimapEngine, BimapError};

use super::{BimapThaw, OrderedBimapSide};

type InsertError<L, R> = Rejected<(L, R), BimapError>;

/// Mutable bimap with ordered endpoint indexes.
///
/// Lookups use binary search. Insert and remove shift entries in the index
/// vectors. The endpoint values themselves are stored once.
#[derive(Debug)]
pub struct MutableOrderedBimap<L, R> {
    pairs: Vec<(L, R)>,
    left: Vec<usize>,
    right: Vec<usize>,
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
            pairs: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
        }
    }

    /// Number of endpoint pairs.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    /// Whether there are no pairs.
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Borrow the right endpoint for a left key.
    pub fn get_by_left<Q: Ord + ?Sized>(&self, left: &Q) -> Option<&R>
    where
        L: Borrow<Q>,
    {
        self.left_rank(left)
            .ok()
            .map(|rank| &self.pairs[self.left[rank]].1)
    }

    /// Borrow the left endpoint for a right key.
    pub fn get_by_right<Q: Ord + ?Sized>(&self, right: &Q) -> Option<&L>
    where
        R: Borrow<Q>,
    {
        self.right_rank(right)
            .ok()
            .map(|rank| &self.pairs[self.right[rank]].0)
    }

    /// Remove a pair by its left endpoint and return both values.
    pub fn remove_left<Q: Ord + ?Sized>(&mut self, left: &Q) -> Option<(L, R)>
    where
        L: Borrow<Q>,
    {
        let pair = self.left[self.left_rank(left).ok()?];
        Some(self.remove_pair(pair))
    }

    /// Remove a pair by its right endpoint and return both values.
    pub fn remove_right<Q: Ord + ?Sized>(&mut self, right: &Q) -> Option<(L, R)>
    where
        R: Borrow<Q>,
    {
        let pair = self.right[self.right_rank(right).ok()?];
        Some(self.remove_pair(pair))
    }

    /// Freeze both indexes without comparing or cloning endpoints.
    /// The frozen side views borrow the moved endpoints in current pair order.
    pub fn freeze(self) -> BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>> {
        let (left, right) = self.pairs.into_iter().unzip();
        frost_core::bimap::__private::from_sides(
            OrderedBimapSide::from_parts(left, boxed_ranks(self.left)),
            OrderedBimapSide::from_parts(right, boxed_ranks(self.right)),
        )
    }

    fn from_sides(left: OrderedBimapSide<L>, right: OrderedBimapSide<R>) -> Self {
        let (left_keys, left) = left.into_parts();
        let (right_keys, right) = right.into_parts();
        Self {
            pairs: left_keys.into_iter().zip(right_keys).collect(),
            left,
            right,
        }
    }

    fn left_rank<Q: Ord + ?Sized>(&self, left: &Q) -> Result<usize, usize>
    where
        L: Borrow<Q>,
    {
        self.left
            .binary_search_by(|&pair| self.pairs[pair].0.borrow().cmp(left))
    }

    fn right_rank<Q: Ord + ?Sized>(&self, right: &Q) -> Result<usize, usize>
    where
        R: Borrow<Q>,
    {
        self.right
            .binary_search_by(|&pair| self.pairs[pair].1.borrow().cmp(right))
    }

    fn remove_pair(&mut self, pair: usize) -> (L, R) {
        let last = self.len() - 1;
        remove_rank(&mut self.left, pair, last);
        remove_rank(&mut self.right, pair, last);
        self.pairs.swap_remove(pair)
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
            left_rank.ok().map(|rank| (self.left[rank], pair)),
            right_rank.ok().map(|rank| (self.right[rank], pair)),
        ) {
            return Err(rejected((left, right), error));
        }
        if self.pairs.try_reserve(1).is_err() {
            return Err(rejected((left, right), BimapError::Capacity));
        }
        if self.left.try_reserve(1).is_err() {
            return Err(rejected((left, right), BimapError::LeftCapacity));
        }
        if self.right.try_reserve(1).is_err() {
            return Err(rejected((left, right), BimapError::RightCapacity));
        }
        self.left
            .insert(left_rank.expect_err("left endpoint is vacant"), pair);
        self.right
            .insert(right_rank.expect_err("right endpoint is vacant"), pair);
        self.pairs.push((left, right));
        Ok(())
    }
}

impl<L, R> BimapThaw for BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>> {
    type Mutable = MutableOrderedBimap<L, R>;

    /// Restore the mutable ordered bimap without comparing or cloning keys.
    fn thaw(self) -> MutableOrderedBimap<L, R> {
        let (left, right) = frost_core::bimap::__private::into_sides(self);
        MutableOrderedBimap::from_sides(left, right)
    }
}

impl<L, R> From<BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>>>
    for MutableOrderedBimap<L, R>
{
    fn from(frozen: BimapEngine<OrderedBimapSide<L>, OrderedBimapSide<R>>) -> Self {
        frozen.thaw()
    }
}

fn remove_rank(ids: &mut Vec<usize>, pair: usize, last: usize) {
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

fn boxed_ranks(ids: Vec<usize>) -> Box<[usize]> {
    if ids.iter().copied().eq(0..ids.len()) {
        Box::new([])
    } else {
        ids.into_boxed_slice()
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
    /// Each endpoint is stored once. The indexes grow using cached hashes.
    #[derive(Debug)]
    pub struct MutableHashBimap<L, R, SL = RandomState, SR = RandomState> {
        pairs: Vec<(L, R)>,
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
                pairs: Vec::new(),
                left: Vec::new(),
                right: Vec::new(),
                left_hasher: Arc::new(left_hasher),
                right_hasher: Arc::new(right_hasher),
            }
        }

        /// Number of endpoint pairs.
        pub fn len(&self) -> usize {
            self.pairs.len()
        }

        /// Whether there are no pairs.
        pub fn is_empty(&self) -> bool {
            self.pairs.is_empty()
        }

        /// Freeze both indexes without hashing or cloning endpoints.
        /// The frozen side views borrow the moved endpoints in current pair order.
        pub fn freeze(self) -> BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>> {
            let (left, right) = self.pairs.into_iter().unzip();
            frost_core::bimap::__private::from_sides(
                HashedBimapSide::from_parts(left, self.left, self.left_hasher),
                HashedBimapSide::from_parts(right, self.right, self.right_hasher),
            )
        }
    }

    impl<L, R, SL, SR> BimapThaw for BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>> {
        type Mutable = MutableHashBimap<L, R, SL, SR>;

        /// Restore the mutable hash bimap without hashing or cloning keys.
        fn thaw(self) -> MutableHashBimap<L, R, SL, SR> {
            let (left, right) = frost_core::bimap::__private::into_sides(self);
            let (left_keys, left, left_hasher) = left.into_parts();
            let (right_keys, right, right_hasher) = right.into_parts();
            MutableHashBimap {
                pairs: left_keys.into_iter().zip(right_keys).collect(),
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
        fn from(frozen: BimapEngine<HashedBimapSide<L, SL>, HashedBimapSide<R, SR>>) -> Self {
            frozen.thaw()
        }
    }

    impl<L, R, SL: BuildHasher, SR: BuildHasher> MutableHashBimap<L, R, SL, SR> {
        /// Borrow the right endpoint for a left key.
        pub fn get_by_left<Q: Eq + Hash + ?Sized>(&self, left: &Q) -> Option<&R>
        where
            L: Borrow<Q>,
        {
            self.find_left(left).map(|pair| &self.pairs[pair].1)
        }

        /// Borrow the left endpoint for a right key.
        pub fn get_by_right<Q: Eq + Hash + ?Sized>(&self, right: &Q) -> Option<&L>
        where
            R: Borrow<Q>,
        {
            self.find_right(right).map(|pair| &self.pairs[pair].0)
        }

        fn find_left<Q: Eq + Hash + ?Sized>(&self, left: &Q) -> Option<usize>
        where
            L: Borrow<Q>,
        {
            find(&self.left, self.left_hasher.hash_one(left), |pair| {
                self.pairs[pair].0.borrow() == left
            })
        }

        fn find_right<Q: Eq + Hash + ?Sized>(&self, right: &Q) -> Option<usize>
        where
            R: Borrow<Q>,
        {
            find(&self.right, self.right_hasher.hash_one(right), |pair| {
                self.pairs[pair].1.borrow() == right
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
                find(&self.left, left_hash, |id| self.pairs[id].0 == left).map(|id| (id, pair)),
                find(&self.right, right_hash, |id| self.pairs[id].1 == right).map(|id| (id, pair)),
            ) {
                return Err(rejected((left, right), error));
            }
            if self.pairs.try_reserve(1).is_err() {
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
            self.pairs.push((left, right));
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
                self.left_hasher.hash_one(&self.pairs[pair].0),
                pair,
            );
            let right = locate(
                &self.right,
                self.right_hasher.hash_one(&self.pairs[pair].1),
                pair,
            );
            if pair != last {
                let moved_left = locate(
                    &self.left,
                    self.left_hasher.hash_one(&self.pairs[last].0),
                    last,
                );
                let moved_right = locate(
                    &self.right,
                    self.right_hasher.hash_one(&self.pairs[last].1),
                    last,
                );
                self.left[moved_left].pair = pair;
                self.right[moved_right].pair = pair;
            }
            erase(&mut self.left, left);
            erase(&mut self.right, right);
            self.pairs.swap_remove(pair)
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

    fn put(slots: &mut [Slot], slot: Slot) {
        let index = probe(slots, slot.hash, |_| false);
        slots[index] = slot;
    }

    fn locate(slots: &[Slot], hash: u64, pair: usize) -> usize {
        probe(slots, hash, |id| id == pair)
    }

    fn erase(slots: &mut [Slot], index: usize) {
        let mask = slots.len() - 1;
        slots[index] = Slot::EMPTY;
        let mut cursor = (index + 1) & mask;
        // Reinsert the rest of the cluster so a lookup may stop at emptiness.
        while slots[cursor].pair != Slot::EMPTY.pair {
            let slot = core::mem::replace(&mut slots[cursor], Slot::EMPTY);
            put(slots, slot);
            cursor = (cursor + 1) & mask;
        }
    }
}

#[cfg(feature = "std")]
pub use hash::MutableHashBimap;
