//! [`EliasFanoBimapSide`]: the `EliasFano` side of a
//! [`BimapEngine`](frost_core::bimap::BimapEngine).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    DecodedValueBimapSide, EncodedSetSide, SidePlanCause, SidePlanError, SortedBimapSide,
};
use frost_domain::{MachineWord, WordCodec};

use super::elias_fano::{
    EliasFanoError, FrozenEliasFanoSet, checked_word, storage_from_ascending_words,
};
use crate::{SnapshotBimapSide, SnapshotValue};

/// One side of a bimap whose keys are a [`FrozenEliasFanoSet`].
///
/// The side stores the key set and, when the pairs are not in ascending key
/// order, the two permutations between pair numbers and key ranks. It keeps
/// no second copy of the keys: the key of a pair is one `select` on the set.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFanoBimapSide;
/// use frost_core::bimap::BimapEngine;
///
/// type Ids = BimapEngine<EliasFanoBimapSide<u64>, EliasFanoBimapSide<u32>>;
/// let ids = Ids::try_from_pairs(vec![(900_u64, 2_u32), (100, 7), (500, 1)]).unwrap();
/// assert_eq!(ids.decode_by_left(&100), Some(7));
/// assert_eq!(ids.decode_by_right(&1), Some(500));
/// assert!(ids.left_set().contains(&900));
/// ```
#[derive(Clone)]
pub struct EliasFanoBimapSide<K> {
    keys: FrozenEliasFanoSet<K>,
    /// Pair number of each key rank. Empty when the pairs are in ascending
    /// key order.
    rank_to_pair: Box<[u32]>,
    /// Key rank of each pair. Empty when `rank_to_pair` is empty.
    pair_to_rank: Box<[u32]>,
}

impl<K> EliasFanoBimapSide<K> {
    /// The keys of this side as a set that shares the side's storage.
    #[must_use]
    pub fn keys_set(&self) -> FrozenEliasFanoSet<K> {
        self.keys.clone()
    }

    /// Bytes of heap storage: the key set and the two permutations.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.keys.heap_bytes()
            + (self.rank_to_pair.len() + self.pair_to_rank.len()) * size_of::<u32>()
    }

    fn rank_of(&self, pair: usize) -> usize {
        if self.pair_to_rank.is_empty() {
            pair
        } else {
            self.pair_to_rank[pair] as usize
        }
    }
}

impl<K> fmt::Debug for EliasFanoBimapSide<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EliasFanoBimapSide")
            .field("len", &self.keys.len())
            .field("pair_order_is_key_order", &self.rank_to_pair.is_empty())
            .finish_non_exhaustive()
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::SnapshotValue for EliasFanoBimapSide<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> SnapshotValue for EliasFanoBimapSide<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> sealed::SnapshotBimapSide for EliasFanoBimapSide<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> SnapshotBimapSide for EliasFanoBimapSide<K> {}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::BimapSideInspect for EliasFanoBimapSide<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> BimapSideInspect for EliasFanoBimapSide<K> {
    type Key = K;
    type KeyView<'a>
        = K
    where
        Self: 'a;

    fn key_view_at(&self, pair: usize) -> K {
        self.decoded_key_at(pair)
    }

    fn side_len(&self) -> usize {
        self.keys.len()
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> SortedBimapSide for EliasFanoBimapSide<K> {
    fn sorted_pair(&self, rank: usize) -> usize {
        if self.rank_to_pair.is_empty() {
            rank
        } else {
            self.rank_to_pair[rank] as usize
        }
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::BorrowedBimapSide<K>
    for EliasFanoBimapSide<K>
{
}
impl<K: WordCodec<Word: MachineWord> + Copy> BorrowedBimapSide<K> for EliasFanoBimapSide<K> {
    fn pair_of(&self, query: &K) -> Option<usize> {
        self.keys.position(query).map(|rank| self.sorted_pair(rank))
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::DecodedValueBimapSide
    for EliasFanoBimapSide<K>
{
}
impl<K: WordCodec<Word: MachineWord> + Copy> DecodedValueBimapSide for EliasFanoBimapSide<K> {
    fn decoded_key_at(&self, pair: usize) -> K {
        self.keys
            .select(self.rank_of(pair))
            .expect("the pair number is less than the side length")
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::EncodedSetSide for EliasFanoBimapSide<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> EncodedSetSide for EliasFanoBimapSide<K> {
    type Set<'a>
        = FrozenEliasFanoSet<K>
    where
        Self: 'a;

    fn key_set(&self) -> FrozenEliasFanoSet<K> {
        self.keys_set()
    }
}

fn reserved<T>(len: usize) -> Result<Vec<T>, SidePlanError> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(len)
        .map_err(|_| SidePlanError::Capacity)?;
    Ok(values)
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::BimapSideBuild<K> for EliasFanoBimapSide<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> BimapSideBuild<K> for EliasFanoBimapSide<K> {
    type Config = ();
    type Plan = Self;

    fn plan_from_keys<I>(
        (): &(),
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self, SidePlanError> {
        // A permutation entry is a `u32`.
        let len = u32::try_from(items.len()).map_err(|_| SidePlanError::Capacity)?;
        let mut words = reserved(items.len())?;
        let mut ascending = true;
        for (index, item) in items.iter().enumerate() {
            let word = checked_word(index, key(item)).map_err(|error| SidePlanError::Invalid {
                index,
                cause: match error {
                    EliasFanoError::InvalidCode { .. } => SidePlanCause::Domain,
                    _ => SidePlanCause::Codec,
                },
            })?;
            ascending &= words.last().is_none_or(|&previous| previous < word);
            words.push(word);
        }

        let (mut rank_to_pair, mut pair_to_rank) = (Vec::new(), Vec::new());
        if !ascending {
            rank_to_pair = reserved(items.len())?;
            rank_to_pair.extend(0..len);
            rank_to_pair.sort_unstable_by_key(|&pair| (words[pair as usize], pair));
            // Equal words are adjacent, the earlier pair first.
            if let Some(pair) = rank_to_pair
                .windows(2)
                .filter(|pair| words[pair[0] as usize] == words[pair[1] as usize])
                .min_by_key(|pair| pair[1])
            {
                return Err(SidePlanError::Duplicate {
                    first: pair[0] as usize,
                    second: pair[1] as usize,
                });
            }
            pair_to_rank = reserved(items.len())?;
            pair_to_rank.resize(items.len(), 0);
            let mut sorted = reserved(items.len())?;
            for (rank, &pair) in (0..len).zip(&rank_to_pair) {
                pair_to_rank[pair as usize] = rank;
                sorted.push(words[pair as usize]);
            }
            words = sorted;
        }

        let storage = storage_from_ascending_words(&words).map_err(|_| SidePlanError::Capacity)?;
        Ok(Self {
            keys: FrozenEliasFanoSet::from_storage(storage),
            rank_to_pair: rank_to_pair.into_boxed_slice(),
            pair_to_rank: pair_to_rank.into_boxed_slice(),
        })
    }

    fn commit(plan: Self, _items: Vec<K>) -> Self {
        plan
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::BimapSideBuildUnion<K>
    for EliasFanoBimapSide<K>
{
}
impl<K: WordCodec<Word: MachineWord> + Copy> BimapSideBuildUnion<K> for EliasFanoBimapSide<K> {
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self, SidePlanError> {
        Self::plan_from_keys(&(), items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = K> {
        (0..self.keys.len()).map(move |pair| self.decoded_key_at(pair))
    }
}
