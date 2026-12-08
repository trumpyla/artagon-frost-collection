//! Prefix-trie key column for a frozen bimap.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::marker::PhantomData;
use core::mem::size_of;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    DecodedValueBimapSide, EncodedSetSide, SidePlanError, SortedBimapSide,
};
use frost_core::{SnapshotBimapSide, SnapshotValue};

use crate::Shared;
use crate::key::{PrefixBytes, PrefixKey, key_from_bytes};
use crate::set::{FrozenPrefixSet, shared_trie_bytes};
use crate::trie::Trie;

/// A frozen bimap side for the [`Prefix`](crate::Prefix) profile.
///
/// The side stores its keys in a prefix trie, so it lends no key: it rebuilds
/// keys by value ([`DecodedValueBimapSide`]). Pair numbers are input
/// positions. Lookups find a key's rank in the trie and map it to its pair;
/// the rank and pair permutations take no space when the input keys already
/// ascend. [`keys_set`](Self::keys_set) returns the keys as a
/// [`FrozenPrefixSet`] that shares the trie.
pub struct PrefixBimapSide<K> {
    trie: Shared<Trie>,
    rank_to_pair: Box<[u32]>,
    pair_to_rank: Box<[u32]>,
    key: PhantomData<fn() -> K>,
}

impl<K> PrefixBimapSide<K> {
    #[inline]
    fn rank_of_pair(&self, pair: usize) -> usize {
        if self.pair_to_rank.is_empty() {
            pair
        } else {
            self.pair_to_rank[pair] as usize
        }
    }

    #[inline]
    fn pair_of_rank(&self, rank: usize) -> usize {
        if self.rank_to_pair.is_empty() {
            rank
        } else {
            self.rank_to_pair[rank] as usize
        }
    }
}

impl<K: PrefixKey> PrefixBimapSide<K> {
    /// The keys as a frozen set that shares this side's trie, without
    /// copying keys or allocating.
    #[inline]
    pub fn keys_set(&self) -> FrozenPrefixSet<K> {
        FrozenPrefixSet::from_trie(Shared::clone(&self.trie))
    }

    /// Bytes retained by this side: the handle, the shared trie, and the two
    /// permutations.
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + shared_trie_bytes(&self.trie)
            + size_of::<u32>() * (self.rank_to_pair.len() + self.pair_to_rank.len())
    }

    fn key_of_rank(&self, rank: usize) -> K {
        let mut buf = Vec::with_capacity(self.trie.max_key_len());
        self.trie.key_into(rank, &mut buf);
        key_from_bytes(&buf)
    }
}

impl<K> Clone for PrefixBimapSide<K> {
    fn clone(&self) -> Self {
        Self {
            trie: Shared::clone(&self.trie),
            rank_to_pair: self.rank_to_pair.clone(),
            pair_to_rank: self.pair_to_rank.clone(),
            key: PhantomData,
        }
    }
}

impl<K> fmt::Debug for PrefixBimapSide<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrefixBimapSide")
            .field("len", &self.trie.len())
            .field("sorted_input", &self.rank_to_pair.is_empty())
            .finish_non_exhaustive()
    }
}

impl<K> sealed::SnapshotValue for PrefixBimapSide<K> {}
impl<K> SnapshotValue for PrefixBimapSide<K> {}
impl<K> sealed::SnapshotBimapSide for PrefixBimapSide<K> {}
impl<K> SnapshotBimapSide for PrefixBimapSide<K> {}

impl<K: PrefixKey> sealed::BimapSideInspect for PrefixBimapSide<K> {}
impl<K: PrefixKey> BimapSideInspect for PrefixBimapSide<K> {
    type Key = K;
    type KeyView<'a>
        = K
    where
        Self: 'a;

    fn key_view_at(&self, pair: usize) -> K {
        self.decoded_key_at(pair)
    }

    #[inline]
    fn side_len(&self) -> usize {
        self.trie.len()
    }
}

impl<K: PrefixKey> SortedBimapSide for PrefixBimapSide<K> {
    #[inline]
    fn sorted_pair(&self, rank: usize) -> usize {
        self.pair_of_rank(rank)
    }
}

impl<K: PrefixKey, Q: ?Sized + PrefixBytes> sealed::BorrowedBimapSide<Q> for PrefixBimapSide<K> where
    K: Borrow<Q>
{
}
impl<K: PrefixKey, Q: ?Sized + PrefixBytes> BorrowedBimapSide<Q> for PrefixBimapSide<K>
where
    K: Borrow<Q>,
{
    #[inline]
    fn pair_of(&self, query: &Q) -> Option<usize> {
        self.trie
            .rank_of(query.prefix_bytes())
            .map(|rank| self.pair_of_rank(rank))
    }
}

impl<K: PrefixKey> sealed::DecodedValueBimapSide for PrefixBimapSide<K> {}
impl<K: PrefixKey> DecodedValueBimapSide for PrefixBimapSide<K> {
    fn decoded_key_at(&self, pair: usize) -> K {
        self.key_of_rank(self.rank_of_pair(pair))
    }
}

impl<K: PrefixKey> sealed::EncodedSetSide for PrefixBimapSide<K> {}
impl<K: PrefixKey> EncodedSetSide for PrefixBimapSide<K> {
    type Set<'a>
        = FrozenPrefixSet<K>
    where
        Self: 'a;

    fn key_set(&self) -> FrozenPrefixSet<K> {
        self.keys_set()
    }
}

fn reserved<T>(len: usize) -> Result<Vec<T>, SidePlanError> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(len)
        .map_err(|_| SidePlanError::Capacity)?;
    Ok(result)
}

impl<K: PrefixKey> sealed::BimapSideBuild<K> for PrefixBimapSide<K> {}
impl<K: PrefixKey> BimapSideBuild<K> for PrefixBimapSide<K> {
    type Config = ();
    // The trie and both permutations are complete while the keys are borrowed.
    type Plan = Self;

    fn plan_from_keys<I>(
        _config: &(),
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self, SidePlanError> {
        let len = u32::try_from(items.len()).map_err(|_| SidePlanError::Capacity)?;
        let bytes = |pair: usize| key(&items[pair]).prefix_bytes();
        let ascending = (1..items.len()).all(|pair| bytes(pair - 1) < bytes(pair));

        let mut rank_to_pair: Vec<u32> = Vec::new();
        if !ascending {
            rank_to_pair = reserved(items.len())?;
            rank_to_pair.extend(0..len);
            rank_to_pair.sort_unstable_by(|&a, &b| {
                bytes(a as usize).cmp(bytes(b as usize)).then(a.cmp(&b))
            });
            if let Some(pair) = rank_to_pair
                .windows(2)
                .filter(|pair| bytes(pair[0] as usize) == bytes(pair[1] as usize))
                .min_by_key(|pair| pair[1])
            {
                return Err(SidePlanError::Duplicate {
                    first: pair[0] as usize,
                    second: pair[1] as usize,
                });
            }
        }

        let pair_at = |rank: usize| {
            if rank_to_pair.is_empty() {
                rank
            } else {
                rank_to_pair[rank] as usize
            }
        };
        let trie = Trie::build(items.len(), |rank| bytes(pair_at(rank)))
            .map_err(|_| SidePlanError::Capacity)?;

        let mut pair_to_rank: Vec<u32> = Vec::new();
        if !rank_to_pair.is_empty() {
            pair_to_rank = reserved(items.len())?;
            pair_to_rank.resize(items.len(), 0);
            for (rank, &pair) in (0..len).zip(&rank_to_pair) {
                pair_to_rank[pair as usize] = rank;
            }
        }
        Ok(Self {
            trie: Shared::new(trie),
            rank_to_pair: rank_to_pair.into_boxed_slice(),
            pair_to_rank: pair_to_rank.into_boxed_slice(),
            key: PhantomData,
        })
    }

    fn commit(plan: Self, _items: Vec<K>) -> Self {
        plan
    }
}

impl<K: PrefixKey> sealed::BimapSideBuildUnion<K> for PrefixBimapSide<K> {}
impl<K: PrefixKey> BimapSideBuildUnion<K> for PrefixBimapSide<K> {
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self, SidePlanError> {
        Self::plan_from_keys(&(), items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = K> {
        (0..self.trie.len()).map(move |pair| self.decoded_key_at(pair))
    }
}
