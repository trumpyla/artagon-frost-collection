//! Stored bimap conformance for each independently selected endpoint index.

use core::cmp::Ordering;
use core::hash::{Hash, Hasher};
use std::collections::BTreeSet;
use std::hash::{BuildHasher, RandomState};

use frost_stored::SnapshotValue;
use frost_stored::family::bimap::{
    BimapConflict as Conflict, FrozenBimap, MutableOrderedBimap, OrderedBimapSide as Ordered,
};
use frost_test_support::assert_bimap_pair_conformance;
use frost_test_support::trackers::{Counter, DropTracker, MeasuredKey, Operation, PanicProbe};
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Clone, Debug)]
struct Representative(u16, &'static str);

impl PartialEq for Representative {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for Representative {}

impl PartialOrd for Representative {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Representative {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl Hash for Representative {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

fn assert_snapshot<T: SnapshotValue>(_: &T) {}

macro_rules! check_pair {
    ($left:ident, $right:ident) => {{
        type Map<L, R> = FrozenBimap<$left<L>, $right<R>>;
        assert_bimap_pair_conformance!(
            [(3_u16, 11_u32), (1, 13), (2, 12)],
            |pairs| Map::try_from_pairs(pairs).unwrap(),
            |map: &Map<u16, u32>, left| map.get_right(&left).copied(),
            |map: &Map<u16, u32>, right| map.get_left(&right).copied(),
        );
        assert_bimap_pair_conformance!(
            [],
            |pairs| Map::try_from_pairs(pairs).unwrap(),
            |map: &Map<u16, u32>, left| map.get_right(&left).copied(),
            |map: &Map<u16, u32>, right| map.get_left(&right).copied(),
        );
        let map = Map::try_from_pairs(vec![(1, 11), (2, 12)]).unwrap();
        assert_snapshot(&map);

        let tracker = DropTracker::default();
        let tracked = |pairs: &[(u16, u16)]| {
            pairs
                .iter()
                .map(|&(left, right)| (tracker.track(left), tracker.track(right)))
                .collect::<Vec<_>>()
        };
        for (conflicting, expected) in [
            (
                [(1, 11), (1, 12), (2, 13)],
                Conflict::LeftConflict {
                    first: 0,
                    second: 1,
                },
            ),
            (
                [(1, 11), (2, 11), (3, 13)],
                Conflict::RightConflict {
                    first: 0,
                    second: 1,
                },
            ),
            (
                [(1, 11), (1, 11), (3, 13)],
                Conflict::BothConflict {
                    left: (0, 1),
                    right: (0, 1),
                },
            ),
            (
                [(1, 11), (2, 12), (2, 11)],
                Conflict::BothConflict {
                    left: (1, 2),
                    right: (0, 2),
                },
            ),
        ] {
            let before = tracker.dropped();
            let pairs = tracked(&conflicting);
            let original_allocation = pairs.as_ptr();
            let error = Map::try_from_pairs(pairs).unwrap_err();
            assert_eq!(error.error, expected);
            tracker.assert_counts(6, before);
            assert_eq!(error.input.as_ptr(), original_allocation);
            let recovered = error
                .input
                .iter()
                .map(|(left, right)| (*left.value(), *right.value()))
                .collect::<Vec<_>>();
            assert_eq!(recovered, conflicting);
            drop(error);
            tracker.assert_counts(0, before + 6);
        }

        for (incoming, expected) in [
            (
                (1, 14),
                Conflict::LeftConflict {
                    first: 0,
                    second: 2,
                },
            ),
            (
                (4, 11),
                Conflict::RightConflict {
                    first: 0,
                    second: 2,
                },
            ),
            (
                (1, 12),
                Conflict::BothConflict {
                    left: (0, 2),
                    right: (1, 2),
                },
            ),
        ] {
            let before = tracker.dropped();
            let left = Map::try_from_pairs(tracked(&[(1, 11), (2, 12)])).unwrap();
            let right = Map::try_from_pairs(tracked(&[incoming])).unwrap();
            let (original_left, original_right) = (
                left.iter().next().unwrap().0,
                right.iter().next().unwrap().0,
            );
            let original_left = core::ptr::from_ref(original_left);
            let original_right = core::ptr::from_ref(original_right);
            let error = left.try_union_owned(right).unwrap_err();
            assert_eq!(error.error, expected);
            tracker.assert_counts(6, before);
            let (left, right) = error.into_input();
            assert_eq!((left.len(), right.len()), (2, 1));
            assert_eq!(
                core::ptr::from_ref(left.iter().next().unwrap().0),
                original_left
            );
            assert_eq!(
                core::ptr::from_ref(right.iter().next().unwrap().0),
                original_right
            );
            drop((left, right));
            tracker.assert_counts(0, before + 6);
        }

        let before = tracker.dropped();
        let first = Map::try_from_pairs(vec![(
            tracker.track(Representative(1, "left")),
            tracker.track(Representative(11, "left")),
        )])
        .unwrap();
        let second = Map::try_from_pairs(vec![
            (
                tracker.track(Representative(1, "right")),
                tracker.track(Representative(11, "right")),
            ),
            (
                tracker.track(Representative(2, "new")),
                tracker.track(Representative(12, "new")),
            ),
        ])
        .unwrap();
        let union = first.try_union_owned(second).unwrap();
        tracker.assert_counts(4, before + 2);
        assert_eq!(
            union
                .iter()
                .map(|(left, right)| (left.value().1, right.value().1))
                .collect::<Vec<_>>(),
            [("left", "left"), ("new", "new")],
        );
        let left_ptr = core::ptr::from_ref(union.iter().next().unwrap().0);
        let inverse = union.inverse();
        assert_eq!(
            core::ptr::from_ref(inverse.iter().next().unwrap().1),
            left_ptr
        );
        tracker.assert_counts(4, before + 2);
        drop(inverse);
        tracker.assert_counts(0, before + 6);

        let left = Map::try_from_pairs(vec![(
            Representative(1, "left"),
            Representative(11, "left"),
        )])
        .unwrap();
        let right = Map::try_from_pairs(vec![(
            Representative(1, "right"),
            Representative(11, "right"),
        )])
        .unwrap();
        let union = left.try_union(&right).unwrap();
        assert_eq!(union.iter().next().unwrap().0.1, "left");
        assert_eq!(union.iter().next().unwrap().1.1, "left");
        let conflict = Map::try_from_pairs(vec![(
            Representative(1, "right"),
            Representative(12, "right"),
        )])
        .unwrap();
        assert_eq!(
            left.try_union(&conflict).unwrap_err(),
            Conflict::LeftConflict {
                first: 0,
                second: 1
            }
        );
    }};
}

#[test]
fn ordered_ordered_conformance() {
    check_pair!(Ordered, Ordered);
}

#[test]
fn ordered_lookup_has_a_logarithmic_comparison_bound() {
    let work = Counter::default();
    let map = FrozenBimap::<Ordered<_>, Ordered<_>>::try_from_pairs(
        (0..4096)
            .rev()
            .map(|left| (MeasuredKey::new(left, &work), left + 1))
            .collect(),
    )
    .unwrap();
    work.reset();
    assert_eq!(map.get_right(&MeasuredKey::new(2531, &work)), Some(&2532));
    assert!((1..=16).contains(&work.get()));
    work.reset();
    assert_eq!(map.get_right(&MeasuredKey::new(4096, &work)), None);
    assert!((1..=16).contains(&work.get()));
}

#[test]
fn ordered_projection_and_hash_are_independent_of_pair_ids() {
    let a = FrozenBimap::<Ordered<_>, Ordered<_>>::try_from_pairs(vec![(3, 11), (1, 13), (2, 12)])
        .unwrap();
    let b = FrozenBimap::<Ordered<_>, Ordered<_>>::try_from_pairs(vec![(1, 13), (2, 12), (3, 11)])
        .unwrap();
    assert_eq!(a.left_set().iter().copied().collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(
        a.right_set().iter().rev().copied().collect::<Vec<_>>(),
        [13, 12, 11]
    );
    let hasher = RandomState::new();
    assert_eq!(hasher.hash_one(&a), hasher.hash_one(&b));
    assert_eq!(a.iter().rev().collect::<BTreeSet<_>>(), b.iter().collect());
}

#[test]
fn mutable_ordered_rejects_before_writing_and_repairs_both_indexes() {
    let mut map = MutableOrderedBimap::new();
    assert!(map.is_empty());
    for (left, right) in [("c", "a"), ("a", "b"), ("b", "c")] {
        map.try_insert(left.to_owned(), right.to_owned()).unwrap();
    }
    let error = map.try_insert("c".to_owned(), "b".to_owned()).unwrap_err();
    assert_eq!(
        error.error,
        Conflict::BothConflict {
            left: (0, 3),
            right: (1, 3)
        }
    );
    assert_eq!(error.input, ("c".to_owned(), "b".to_owned()));
    assert_eq!(map.remove_left("c"), Some(("c".to_owned(), "a".to_owned())));
    assert_eq!(map.get_right("b").map(String::as_str), Some("c"));
    assert_eq!(map.get_left("c").map(String::as_str), Some("b"));
    assert_eq!(
        map.remove_right("b"),
        Some(("a".to_owned(), "b".to_owned()))
    );
    let frozen = map.freeze();
    assert_eq!(frozen.get_right("b").map(String::as_str), Some("c"));
    assert_eq!(frozen.get_left("b"), None);
    let probe = PanicProbe::default();
    let mut checked = MutableOrderedBimap::new();
    checked.try_insert(1, probe.wrap(2)).unwrap();
    probe.arm(Operation::Compare, 1);
    assert!(catch_unwind(AssertUnwindSafe(|| checked.try_insert(3, probe.wrap(4)))).is_err());
    assert_eq!(checked.len(), 1);
    assert_eq!(checked.get_right(&1).map(|key| *key.value()), Some(2));
    assert_eq!(checked.get_left(&probe.wrap(2)), Some(&1));

    let mut thawed = frozen.thaw();
    thawed.try_insert("a".to_owned(), "b".to_owned()).unwrap();
    assert_eq!(thawed.get_left("b").map(String::as_str), Some("a"));
}

#[cfg(feature = "std")]
mod hash_sides {
    use super::*;
    use frost_stored::family::bimap::{HashedBimapSide as Hashed, MutableHashBimap};

    #[test]
    fn ordered_hashed_conformance() {
        check_pair!(Ordered, Hashed);
    }

    #[test]
    fn hashed_ordered_conformance() {
        check_pair!(Hashed, Ordered);
    }

    #[test]
    fn hashed_hashed_conformance() {
        check_pair!(Hashed, Hashed);
    }

    #[derive(Debug)]
    struct Constant(u64);

    impl BuildHasher for Constant {
        type Hasher = Self;
        fn build_hasher(&self) -> Self {
            Self(self.0)
        }
    }

    impl Hasher for Constant {
        fn write(&mut self, _: &[u8]) {}
        fn finish(&self) -> u64 {
            self.0
        }
    }

    #[test]
    fn configured_hashers_support_collisions_removal_and_heterogeneous_equality() {
        let pairs = [(String::from("delta"), 4), (String::from("alpha"), 3)];
        let hashed = FrozenBimap::<Hashed<_, Constant>, Hashed<_, Constant>>::try_from_pairs_with(
            pairs.to_vec(),
            Constant(7),
            Constant(2),
        )
        .unwrap();
        let ordered =
            FrozenBimap::<Ordered<_>, Ordered<_>>::try_from_pairs(pairs.to_vec()).unwrap();
        assert_eq!(hashed, ordered);
        assert_eq!(ordered, hashed);
        assert_eq!(hashed.get_right("delta"), Some(&4));
        assert_eq!(
            hashed.clone().get_left(&3).map(String::as_str),
            Some("alpha")
        );
        assert_eq!(hashed.try_union(&hashed).unwrap(), hashed);
        assert_eq!(hashed.get_right("absent"), None);
        assert_eq!(hashed.inverse().get_left("alpha"), Some(&3));

        let mut map = MutableHashBimap::with_hashers(Constant(u64::MAX), Constant(3));
        assert!(map.is_empty());
        for key in 0..32 {
            map.try_insert(key, 100 - key).unwrap();
        }
        let error = map.try_insert(0, 99).unwrap_err();
        assert_eq!(
            error.error,
            Conflict::BothConflict {
                left: (0, 32),
                right: (1, 32)
            }
        );
        assert_eq!(map.remove_left(&0), Some((0, 100)));
        assert_eq!(map.remove_right(&97), Some((3, 97)));
        map.try_insert(33, 67).unwrap();
        for key in (1..32).filter(|&key| key != 3).chain([33]) {
            assert_eq!(map.get_right(&key), Some(&(100 - key)));
            assert_eq!(map.get_left(&(100 - key)), Some(&key));
        }
        let frozen = map.freeze();
        assert_eq!(frozen.len(), 31);
        assert_eq!(frozen.get_left(&97), None);
        assert_eq!(frozen.get_right(&33), Some(&67));
        let mut thawed = frozen.thaw();
        thawed.try_insert(34, 66).unwrap();
        assert_eq!(thawed.get_right(&34), Some(&66));
    }
}
