//! Public bimap laws across the nine Stored, Hashed and Encoded combinations.

use core::borrow::Borrow;
use core::hash::{BuildHasher, Hash, Hasher};
use frost::bimap::BimapError;
use frost::integer::IntRankedPolicy;
use frost::profile::{Encoded, FrozenBimap, Hashed, Stored};
use frost_test_support::assert_bimap_pair_conformance;
use frost_test_support::trackers::{DropTracked, DropTracker};
use std::hash::{DefaultHasher, RandomState};

#[derive(Clone, Default)]
struct CustomS(RandomState);

impl BuildHasher for CustomS {
    type Hasher = <RandomState as BuildHasher>::Hasher;

    fn build_hasher(&self) -> Self::Hasher {
        self.0.build_hasher()
    }
}

type H = Hashed<CustomS>;
const PAIRS: [(u32, u32); 3] = [(3, 50), (1, 90), (6, 10)];

fn digest<T: Hash>(value: &T) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

fn logical_digest(pairs: impl Iterator<Item = (impl Borrow<u32>, impl Borrow<u32>)>) -> u64 {
    let mut sorted: Vec<_> = pairs.map(|(l, r)| (*l.borrow(), *r.borrow())).collect();
    sorted.sort_unstable();
    digest(&sorted)
}

macro_rules! directional_lookup {
    (decoded, $call:expr) => {
        $call
    };
    (borrowed, $call:expr) => {
        $call.copied()
    };
}

macro_rules! check_pair {
    ($left:ty, $right:ty, $forward:ident $get_right:ident, $back:ident $get_left:ident) => {{
        type Map = FrozenBimap<u32, u32, $left, $right>;
        assert_bimap_pair_conformance!(
            PAIRS,
            |pairs| Map::try_from_pairs(pairs).unwrap(),
            |map: &Map, l| directional_lookup!($forward, map.$get_right(&l)),
            |map: &Map, r| directional_lookup!($back, map.$get_left(&r)),
        );
        let ordered = FrozenBimap::<u32, u32>::try_from_pairs(PAIRS.to_vec()).unwrap();
        let forward = Map::try_from_pairs(PAIRS.to_vec()).unwrap();
        let reversed = Map::try_from_pairs(PAIRS.into_iter().rev().collect()).unwrap();
        assert_eq!(ordered, forward);
        assert_eq!(reversed, ordered);
        assert_eq!(logical_digest(forward.pair_views()), digest(&ordered));
        assert_eq!(logical_digest(reversed.pair_views()), digest(&ordered));
        assert!(forward.$get_right(&404).is_none());
        assert!(forward.$get_left(&404).is_none());
        let crossed = Map::try_from_pairs(vec![(3, 90), (1, 50), (6, 10)]).unwrap();
        assert_ne!(ordered, crossed);
        let conflict = forward.try_union_owned(crossed).unwrap_err();
        assert!(matches!(conflict.error, BimapError::BothConflict { .. }));
        let (forward, _) = conflict.input;
        for (pairs, expected) in [
            (
                [(1, 10), (1, 20)],
                BimapError::LeftConflict {
                    first: 0,
                    second: 1,
                },
            ),
            (
                [(1, 10), (2, 10)],
                BimapError::RightConflict {
                    first: 0,
                    second: 1,
                },
            ),
            (
                [(1, 10), (1, 10)],
                BimapError::BothConflict {
                    left: (0, 1),
                    right: (0, 1),
                },
            ),
        ] {
            let input = pairs.to_vec();
            let allocation = input.as_ptr();
            let rejected = Map::try_from_pairs(input).unwrap_err();
            assert_eq!(rejected.error, expected);
            assert_eq!(rejected.input.as_ptr(), allocation);
            assert_eq!(rejected.input, pairs);
        }
        (forward, reversed)
    }};
}

#[test]
fn all_nine_side_pairs_obey_logical_equality_and_directional_lookup() {
    // A sorted left side also exposes native Hash in canonical left-key order.
    macro_rules! sorted {
        ($($args:tt)*) => {{
            let (a, b) = check_pair!($($args)*);
            assert_eq!(digest(&a), digest(&b));
            assert_eq!(digest(&a), logical_digest(a.pair_views()));
        }};
    }
    sorted!(Stored, Stored, borrowed get_by_left, borrowed get_by_right);
    sorted!(Stored, H, borrowed get_by_left, borrowed get_by_right);
    sorted!(Stored, Encoded, decoded decode_by_left, borrowed get_by_right);
    check_pair!(H, Stored, borrowed get_by_left, borrowed get_by_right);
    check_pair!(H, H, borrowed get_by_left, borrowed get_by_right);
    check_pair!(H, Encoded, decoded decode_by_left, borrowed get_by_right);
    sorted!(Encoded, Stored, borrowed get_by_left, decoded decode_by_right);
    sorted!(Encoded, H, borrowed get_by_left, decoded decode_by_right);
    sorted!(Encoded, Encoded, decoded decode_by_left, decoded decode_by_right);
}

#[test]
fn mixed_move_only_sides_preserve_inputs_on_rejection() {
    macro_rules! mixed {
        ($profile:ty) => {{
            type Right = FrozenBimap<u32, DropTracked<u32>, Encoded, $profile>;
            type Left = FrozenBimap<DropTracked<u32>, u32, $profile, Encoded>;
            let tracker = DropTracker::default();
            let input = vec![(1, tracker.track(10)), (1, tracker.track(20))];
            let original = input.as_ptr();
            let rejected = Right::try_from_pairs(input).unwrap_err();
            assert_eq!(
                rejected.error,
                BimapError::LeftConflict {
                    first: 0,
                    second: 1
                }
            );
            assert_eq!(rejected.input.as_ptr(), original);
            tracker.assert_counts(2, 0);
            let mut pairs = rejected.input;
            pairs[1].0 = 2;
            let policy = IntRankedPolicy::sorted().with_total_budget(0);
            let rejected =
                Right::try_from_pairs_with(&policy, &Default::default(), pairs).unwrap_err();
            assert_eq!(rejected.error, BimapError::LeftCapacity);
            assert_eq!(rejected.input.as_ptr(), original);
            tracker.assert_counts(2, 0);
            let swapped: Vec<_> = rejected.input.into_iter().map(|(k, v)| (v, k)).collect();
            let original = swapped.as_ptr();
            let rejected =
                Left::try_from_pairs_with(&Default::default(), &policy, swapped).unwrap_err();
            assert_eq!(rejected.error, BimapError::RightCapacity);
            assert_eq!(rejected.input.as_ptr(), original);
            tracker.assert_counts(2, 0);
            let first = Left::try_from_pairs(rejected.input).unwrap();
            let second = Left::try_from_pairs(vec![(tracker.track(30), 3)]).unwrap();
            let both = first.try_union_owned(second).unwrap().inverse();
            assert_eq!(both.get_by_left(&1).unwrap().value(), &10);
            assert_eq!(both.get_by_left(&2).unwrap().value(), &20);
            assert_eq!(both.get_by_left(&3).unwrap().value(), &30);
            tracker.assert_counts(3, 0);
            drop(both);
            tracker.assert_all_dropped(3);
        }};
    }
    mixed!(Stored);
    mixed!(H);
}
