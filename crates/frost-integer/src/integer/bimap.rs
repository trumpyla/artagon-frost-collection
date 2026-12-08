//! Ranked, integer-coded key column for a frozen bimap.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;

use frost_core::__private::sealed;
use frost_core::bimap::{
    BimapSideBuild, BimapSideBuildUnion, BimapSideInspect, BorrowedBimapSide,
    DecodedValueBimapSide, EncodedSetSide, SidePlanCause, SidePlanError, SortedBimapSide,
};
use frost_core::profile::BimapSideProfile;
use frost_core::{SnapshotBimapSide, SnapshotValue};

use super::{Encoded, FrozenIntSet, IntKey, IntRankedKeys, IntRankedPolicy, IntSetError};

/// A frozen bimap side for the [`Encoded`] profile.
///
/// Pair IDs refer to input positions. Lookups use the integer rank index,
/// and values are decoded from words in pair order. The rank permutation
/// takes no space when the input already ascends.
///
/// [`IntRankedPolicy::max_total_bytes`] bounds the shared key storage and rank
/// directory. The word for each pair and the optional rank-to-pair permutation
/// occupy additional storage outside that budget.
#[derive(Clone, Debug)]
pub struct EncodedBimapSide<K: IntKey> {
    keys: IntRankedKeys<K>,
    rank_to_pair: Box<[usize]>,
    pair_to_word: Box<[K::Word]>,
    policy: IntRankedPolicy,
}

impl<K: IntKey> EncodedBimapSide<K> {
    /// Projects a frozen set sharing the side's key storage, without allocation.
    pub fn keys_set(&self) -> FrozenIntSet<K> {
        self.keys.keys_set()
    }
}

impl<K: IntKey> sealed::BimapSideProfile<K> for Encoded {}
impl<K: IntKey> BimapSideProfile<K> for Encoded {
    type Side = EncodedBimapSide<K>;
}

impl<K: IntKey> sealed::SnapshotValue for EncodedBimapSide<K> {}
impl<K: IntKey> SnapshotValue for EncodedBimapSide<K> {}
impl<K: IntKey> sealed::SnapshotBimapSide for EncodedBimapSide<K> {}
impl<K: IntKey> SnapshotBimapSide for EncodedBimapSide<K> {}

impl<K: IntKey> sealed::BimapSideInspect for EncodedBimapSide<K> {}
impl<K: IntKey> BimapSideInspect for EncodedBimapSide<K> {
    type Key = K;
    type KeyView<'a>
        = K
    where
        Self: 'a;

    fn key_view_at(&self, pair: usize) -> K {
        self.decoded_key_at(pair)
    }

    fn side_len(&self) -> usize {
        self.pair_to_word.len()
    }
}

impl<K: IntKey> SortedBimapSide for EncodedBimapSide<K> {
    fn sorted_pair(&self, rank: usize) -> usize {
        if self.rank_to_pair.is_empty() {
            rank
        } else {
            self.rank_to_pair[rank]
        }
    }
}

impl<K: IntKey> sealed::BorrowedBimapSide<K> for EncodedBimapSide<K> {}
impl<K: IntKey> BorrowedBimapSide<K> for EncodedBimapSide<K> {
    fn pair_of(&self, query: &K) -> Option<usize> {
        self.keys.rank(query).map(|rank| self.sorted_pair(rank))
    }
}

impl<K: IntKey> sealed::DecodedValueBimapSide for EncodedBimapSide<K> {}
impl<K: IntKey> DecodedValueBimapSide for EncodedBimapSide<K> {
    fn decoded_key_at(&self, pair: usize) -> K {
        K::decode(&self.pair_to_word[pair]).expect("validated bimap word")
    }
}

impl<K: IntKey> sealed::EncodedSetSide for EncodedBimapSide<K> {}
impl<K: IntKey> EncodedSetSide for EncodedBimapSide<K> {
    type Set<'a>
        = FrozenIntSet<K>
    where
        Self: 'a;

    fn key_set(&self) -> FrozenIntSet<K> {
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

impl<K: IntKey> sealed::BimapSideBuild<K> for EncodedBimapSide<K> {}
impl<K: IntKey> BimapSideBuild<K> for EncodedBimapSide<K> {
    type Config = IntRankedPolicy;
    // All allocations and codec checks finish while both columns are borrowed.
    type Plan = Self;

    fn plan_from_keys<I>(
        policy: &IntRankedPolicy,
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self, SidePlanError> {
        let mut words = reserved(items.len())?;
        for (index, item) in items.iter().enumerate() {
            let original = key(item);
            let word = original.encode();
            let decoded = K::decode(&word).ok_or(SidePlanError::Invalid {
                index,
                cause: SidePlanCause::Domain,
            })?;
            if &decoded != original || !decoded.cmp(original).is_eq() || decoded.encode() != word {
                return Err(SidePlanError::Invalid {
                    index,
                    cause: SidePlanCause::Codec,
                });
            }
            words.push(word);
        }

        let mut ids = Vec::new();
        if !words.windows(2).all(|pair| pair[0] < pair[1]) {
            ids = reserved(words.len())?;
            ids.extend(0..words.len());
            ids.sort_unstable_by_key(|&id| (words[id], id));
            if let Some(pair) = ids
                .windows(2)
                .filter(|pair| words[pair[0]] == words[pair[1]])
                .min_by_key(|pair| pair[1])
            {
                return Err(SidePlanError::Duplicate {
                    first: pair[0],
                    second: pair[1],
                });
            }
        }

        // Pass unique keys in code order: every ranked validation position
        // (including the secondary codec/order check) maps to an input pair.
        let pair_at = |rank: usize| if ids.is_empty() { rank } else { ids[rank] };
        let mut sorted = reserved(words.len())?;
        for rank in 0..words.len() {
            let index = pair_at(rank);
            sorted.push(K::decode(&words[index]).ok_or(SidePlanError::Invalid {
                index,
                cause: SidePlanCause::Domain,
            })?);
        }
        let keys = IntRankedKeys::try_from_keys(sorted, *policy).map_err(|rejection| {
            match rejection.error {
                IntSetError::InvalidCode { index } => SidePlanError::Invalid {
                    index: pair_at(index),
                    cause: SidePlanCause::Domain,
                },
                IntSetError::CodecRoundTrip { index }
                | IntSetError::NonCanonicalCode { index }
                | IntSetError::NonMonotonicEncoding { index } => SidePlanError::Invalid {
                    index: pair_at(index),
                    cause: SidePlanCause::Codec,
                },
                _ => SidePlanError::Capacity,
            }
        })?;
        Ok(Self {
            keys,
            rank_to_pair: ids.into_boxed_slice(),
            pair_to_word: words.into_boxed_slice(),
            policy: *policy,
        })
    }

    fn commit(plan: Self, _items: Vec<K>) -> Self {
        plan
    }
}

impl<K: IntKey> sealed::BimapSideBuildUnion<K> for EncodedBimapSide<K> {}
impl<K: IntKey> BimapSideBuildUnion<K> for EncodedBimapSide<K> {
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self, SidePlanError> {
        Self::plan_from_keys(&self.policy, items, Borrow::borrow)
    }

    fn into_keys(self) -> impl Iterator<Item = K> {
        self.pair_to_word
            .into_vec()
            .into_iter()
            .map(|word| K::decode(&word).expect("validated bimap word"))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use core::hash::{BuildHasher, BuildHasherDefault};
    use frost_core::bimap::{BimapEngine, BimapError};
    use frost_domain::{Domain, WordCodec};
    use frost_stored::family::bimap::{HashedBimapSide, OrderedBimapSide};
    use frost_test_support::assert_bimap_pair_conformance;
    use std::collections::hash_map::DefaultHasher;

    type Enc = <Encoded as BimapSideProfile<u32>>::Side;
    type Stored = OrderedBimapSide<u32>;
    type Hashed = HashedBimapSide<u32, BuildHasherDefault<DefaultHasher>>;

    #[test]
    fn ranked_layouts_preserve_pairs_and_share_key_sets() {
        fn snapshot<T: SnapshotValue + SnapshotBimapSide>(_: &T) {}
        for policy in [
            IntRankedPolicy::sorted(),
            IntRankedPolicy::dense(),
            IntRankedPolicy::chunked(),
        ] {
            for input in [&[9_u32, 1, 7][..], &[1, 7, 9], &[]] {
                let side = Enc::plan_from_keys(&policy, input, |k| k).unwrap();
                snapshot(&side);
                let set = side.key_set();
                assert!(side.keys.shares_storage_with(&set));
                assert_eq!(side.side_len(), input.len());
                assert_eq!(side.rank_to_pair.is_empty(), input.is_sorted());
                for (pair, &k) in input.iter().enumerate() {
                    let view: u32 = side.key_view_at(pair);
                    assert_eq!(view, k);
                    assert_eq!(side.pair_of(&k), Some(pair));
                }
                assert_eq!(side.pair_of(&10), None);
                for (rank, key) in set.iter().enumerate() {
                    assert_eq!(side.key_view_at(side.sorted_pair(rank)), key);
                }
                assert!(side.into_keys().eq(input.iter().copied()));
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct Bad(u32);
    impl Domain for Bad {}
    impl WordCodec for Bad {
        type Word = u32;
        fn encode(&self) -> u32 {
            self.0
        }
        fn decode(word: &u32) -> Option<Self> {
            match *word {
                8 => Some(Self(7)),
                9 => None,
                word => Some(Self(word)),
            }
        }
    }

    #[test]
    fn planning_preserves_input_and_distinguishes_failures() {
        type Map = BimapEngine<EncodedBimapSide<Bad>, Enc>;
        let no_space = IntRankedPolicy::sorted().with_total_budget(0);
        for (left, error) in [
            (
                [0, 0, 8],
                BimapError::LeftInvalid {
                    index: 2,
                    cause: SidePlanCause::Codec,
                },
            ),
            (
                [0, 0, 9],
                BimapError::LeftInvalid {
                    index: 2,
                    cause: SidePlanCause::Domain,
                },
            ),
            (
                [2, 1, 2],
                BimapError::LeftConflict {
                    first: 0,
                    second: 2,
                },
            ),
            ([2, 1, 0], BimapError::LeftCapacity),
        ] {
            let pairs: Vec<_> = left.into_iter().map(Bad).zip(10..).collect();
            let ptr = pairs.as_ptr();
            let rejected =
                Map::try_from_pairs_with(&no_space, &IntRankedPolicy::auto(), pairs).unwrap_err();
            assert_eq!(rejected.error, error);
            assert_eq!(rejected.input.as_ptr(), ptr);
            assert!(rejected.input.iter().map(|pair| pair.0.0).eq(left));
        }
        let duplicate = Enc::plan_from_keys(&no_space, &[99, 8, 99, 8], |k| k).unwrap_err();
        assert_eq!(
            duplicate,
            SidePlanError::Duplicate {
                first: 0,
                second: 2
            }
        );
    }

    #[test]
    fn union_keeps_left_policy_and_moves_stored_keys() {
        #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
        struct MoveOnly(u32);

        type Map = BimapEngine<Enc, OrderedBimapSide<MoveOnly>>;
        let policy = IntRankedPolicy::sorted().with_total_budget(4);
        let a = Map::try_from_pairs_with(&policy, &(), vec![(4, MoveOnly(10))]).unwrap();
        let b = Map::try_from_pairs(vec![(5, MoveOnly(11)), (4, MoveOnly(10))]).unwrap();
        let rejected = a.try_union_owned(b).unwrap_err();
        assert_eq!(rejected.error, BimapError::LeftCapacity);
        let (a, b) = rejected.input;
        assert_eq!(a.get_by_left(&4), Some(&MoveOnly(10)));
        let union = b.try_union_owned(a).unwrap();
        assert_eq!(union.len(), 2);
        assert_eq!(union.decode_by_right(&MoveOnly(11)), Some(5));
    }

    #[test]
    fn encoded_mixed_pair_conformance() {
        macro_rules! check {
            ($left:ty, $right:ty, $forward:expr, $back:expr) => {{
                type M = BimapEngine<$left, $right>;
                assert_bimap_pair_conformance!(
                    [(9_u32, 40_u32), (2, 80), (6, 30)],
                    |pairs| M::try_from_pairs(pairs).unwrap(),
                    $forward,
                    $back
                );
            }};
        }
        check!(Enc, Enc, |m: &M, l| m.decode_by_left(&l), |m: &M, r| m
            .decode_by_right(&r));
        check!(
            Enc,
            Stored,
            |m: &M, l| m.get_by_left(&l).copied(),
            |m: &M, r| m.decode_by_right(&r)
        );
        check!(Stored, Enc, |m: &M, l| m.decode_by_left(&l), |m: &M, r| m
            .get_by_right(&r)
            .copied());
        check!(
            Enc,
            Hashed,
            |m: &M, l| m.get_by_left(&l).copied(),
            |m: &M, r| m.decode_by_right(&r)
        );
        check!(Hashed, Enc, |m: &M, l| m.decode_by_left(&l), |m: &M, r| m
            .get_by_right(&r)
            .copied());
    }

    #[test]
    fn sorted_views_and_hash_ignore_pair_ids() {
        type M = BimapEngine<Enc, Enc>;
        let a = M::try_from_pairs(vec![(3, 8), (1, 5)]).unwrap();
        let b = M::try_from_pairs(vec![(1, 5), (3, 8)]).unwrap();
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        assert!(a.sorted_pair_views().eq([(1, 5), (3, 8)]));
        assert_eq!(a.cmp(&b), core::cmp::Ordering::Equal);
        assert_eq!(hasher.hash_one(&a), hasher.hash_one(&b));
    }
}
