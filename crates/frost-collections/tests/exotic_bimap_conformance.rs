//! Ordered pairs of frozen bimap profiles, using a stored map as the logical oracle.
#![forbid(unsafe_code)]

use frost::bimap::BimapError;
use frost::profile::{EliasFano, Encoded, FrozenBimap, Hashed, Mphf, Prefix, Stored};
use frost_test_support::trackers::{DropTracked, DropTracker};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::borrow::Borrow;
use std::hash::{DefaultHasher, Hash, Hasher};

#[global_allocator]
static ALLOC: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn digest(value: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

fn word(n: u8) -> String {
    format!("key-{n:02}")
}
fn number(n: u8) -> u32 {
    n.into()
}
fn owned<K: Clone>(view: impl Borrow<K>) -> K {
    view.borrow().clone()
}

macro_rules! check_hash {
    (sorted, $map:expr, $oracle:expr) => {
        assert_eq!(digest(&$map), digest(&$oracle));
    };
    (unordered, $map:expr, $oracle:expr) => {};
}

macro_rules! lookup {
    (borrowed, $expr:expr) => {
        $expr.cloned()
    };
    (decoded, $expr:expr) => {
        $expr
    };
}

macro_rules! check_pair {
    (($lp:ty,$lk:ty,$l:ident,$lv:ident,$back:ident,$ls:ident),
     ($rp:ty,$rk:ty,$r:ident,$rv:ident,$forward:ident,$rs:ident)) => {{
        type Map = FrozenBimap<$lk, $rk, $lp, $rp>;
        let pairs = vec![($l(2), $r(9)), ($l(1), $r(7))];
        let oracle = FrozenBimap::<$lk, $rk>::try_from_pairs(pairs.clone()).unwrap();
        let map = Map::try_from_pairs(pairs.iter().rev().cloned().collect()).unwrap();
        assert_eq!(map, oracle);
        check_hash!($ls, map, oracle);
        let mut views: Vec<_> = map
            .pair_views()
            .map(|(l, r)| (owned::<$lk>(l), owned::<$rk>(r)))
            .collect();
        views.sort();
        assert_eq!(views, vec![($l(1), $r(7)), ($l(2), $r(9))]);
        for (l, r) in &pairs {
            assert_eq!(lookup!($rv, map.$forward(l)).as_ref(), Some(r));
            assert_eq!(lookup!($lv, map.$back(r)).as_ref(), Some(l));
            assert!(map.left_set().contains(l));
            assert!(map.right_set().contains(r));
        }
        assert!(map.$forward(&$l(3)).is_none());
        assert!(map.$back(&$r(8)).is_none());
        let region = Region::new(ALLOC);
        let inverse = std::hint::black_box(map).inverse();
        let stats = region.change();
        assert_eq!(
            (
                stats.allocations,
                stats.reallocations,
                stats.bytes_allocated
            ),
            (0, 0, 0)
        );
        assert_eq!(inverse, oracle.inverse());
        let extension = Map::try_from_pairs(vec![($l(2), $r(9)), ($l(3), $r(8))]).unwrap();
        let merged = inverse.inverse().try_union_owned(extension).unwrap();
        assert_eq!(merged.pair_views().count(), 3);
        assert_eq!(lookup!($rv, merged.$forward(&$l(3))), Some($r(8)));
        for (second, expected) in [
            (
                (1, 8),
                BimapError::LeftConflict {
                    first: 0,
                    second: 1,
                },
            ),
            (
                (2, 7),
                BimapError::RightConflict {
                    first: 0,
                    second: 1,
                },
            ),
            (
                (1, 7),
                BimapError::BothConflict {
                    left: (0, 1),
                    right: (0, 1),
                },
            ),
        ] {
            let input = vec![($l(1), $r(7)), ($l(second.0), $r(second.1))];
            let original = input.as_ptr();
            let rejection = Map::try_from_pairs(input).unwrap_err();
            assert_eq!(rejection.error, expected);
            assert_eq!(rejection.input.as_ptr(), original);
            assert_eq!(rejection.input[1], ($l(second.0), $r(second.1)));
        }
    }};
}

// A row supplies the left-side lookup direction. Columns supply the right direction.
macro_rules! row {
    ($left:tt) => {{
        check_pair!($left, (Stored, u32, number, borrowed, get_by_left, sorted));
        check_pair!(
            $left,
            (Hashed, u32, number, borrowed, get_by_left, unordered)
        );
        check_pair!(
            $left,
            (Encoded, u32, number, decoded, decode_by_left, sorted)
        );
        check_pair!(
            $left,
            (Prefix, String, word, decoded, decode_by_left, sorted)
        );
        check_pair!($left, (Mphf, u32, number, borrowed, get_by_left, unordered));
        check_pair!(
            $left,
            (EliasFano, u32, number, decoded, decode_by_left, sorted)
        );
    }};
}

#[test]
fn all_six_by_six_frozen_bimap_profiles() {
    row!((Stored, u32, number, borrowed, get_by_right, sorted));
    row!((Hashed, u32, number, borrowed, get_by_right, unordered));
    row!((Encoded, u32, number, decoded, decode_by_right, sorted));
    row!((Prefix, String, word, decoded, decode_by_right, sorted));
    row!((Mphf, u32, number, borrowed, get_by_right, unordered));
    row!((EliasFano, u32, number, decoded, decode_by_right, sorted));
    move_only_rejections();
}

fn move_only_rejections() {
    type Map = FrozenBimap<DropTracked<u32>, String, Mphf, Prefix>;
    for (key, value, expected) in [
        (
            1,
            8,
            BimapError::LeftConflict {
                first: 0,
                second: 1,
            },
        ),
        (
            2,
            7,
            BimapError::RightConflict {
                first: 0,
                second: 1,
            },
        ),
        (
            1,
            7,
            BimapError::BothConflict {
                left: (0, 1),
                right: (0, 1),
            },
        ),
    ] {
        let tracker = DropTracker::default();
        let input = vec![
            (tracker.track(1), word(7)),
            (tracker.track(key), word(value)),
        ];
        let original = input.as_ptr();
        let rejected = Map::try_from_pairs(input).unwrap_err();
        assert_eq!(rejected.error, expected);
        assert_eq!(rejected.input.as_ptr(), original);
        tracker.assert_counts(2, 0);
        drop(rejected);
        tracker.assert_all_dropped(2);
    }

    // `!Clone` conflict recovery through `try_union_owned` (`E5-AUD-5`):
    // both input bimaps return intact with zero dropped keys.
    for (rhs_key, rhs_val, expected_conflict) in [(1, 9, "left"), (3, 7, "right"), (1, 8, "both")] {
        let tracker = DropTracker::default();
        let lhs = Map::try_from_pairs(vec![
            (tracker.track(1), word(7)),
            (tracker.track(2), word(8)),
        ])
        .unwrap();
        let rhs = Map::try_from_pairs(vec![(tracker.track(rhs_key), word(rhs_val))]).unwrap();
        let rejected = lhs.try_union_owned(rhs).unwrap_err();
        match expected_conflict {
            "left" => assert!(matches!(rejected.error, BimapError::LeftConflict { .. })),
            "right" => assert!(matches!(rejected.error, BimapError::RightConflict { .. })),
            "both" => assert!(matches!(rejected.error, BimapError::BothConflict { .. })),
            _ => unreachable!(),
        }
        assert_eq!(rejected.input.0.pair_views().count(), 2);
        assert_eq!(rejected.input.1.pair_views().count(), 1);
        tracker.assert_counts(3, 0);
        drop(rejected);
        tracker.assert_all_dropped(3);
    }
}
