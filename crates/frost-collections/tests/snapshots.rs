//! Cross-crate snapshot publication tests exercising `frost-stored` families
//! and `frost-adapters` frozen collections inside `SnapshotStore`.
#![forbid(unsafe_code)]
#![cfg(feature = "arc-swap-1")]

use frost::concurrent::{SnapshotStore, SnapshotValue};
use frost::family::FrozenVec;

#[test]
fn newly_frozen_mutable_profiles_preserve_older_published_versions() {
    use frost::adaptive::{
        AdaptiveHash, AdaptiveHashMap, AdaptiveOrdered, AdaptiveOrderedMap, HashRepr, InlineVec,
    };

    let inline: InlineVec<u8, 2> = [1, 2].into_iter().collect();
    let sequences = SnapshotStore::new(inline.freeze());
    let old_sequence = sequences.load();
    let spilled: InlineVec<u8, 2> = [3, 4, 5].into_iter().collect();
    sequences.publish(spilled.freeze());
    assert!(old_sequence.is_inline());
    assert_eq!(old_sequence.as_slice(), &[1, 2]);
    assert!(!sequences.load().is_inline());
    assert_eq!(sequences.load().as_slice(), &[3, 4, 5]);

    let mut small = AdaptiveHashMap::with_policy(AdaptiveHash::linear_up_to(2));
    small.insert(String::from("first"), 1);
    let hashes = SnapshotStore::new(small.freeze());
    let old_hash = hashes.load();
    let mut larger = (*old_hash).clone().thaw_with(AdaptiveHash::linear_up_to(2));
    larger.insert(String::from("second"), 2);
    larger.insert(String::from("third"), 3);
    hashes.publish(larger.freeze());
    assert_eq!(old_hash.representation(), HashRepr::Linear);
    assert_eq!(old_hash.get("second"), None);
    assert_eq!(hashes.load().representation(), HashRepr::Table);
    assert_eq!(hashes.load().get("third"), Some(&3));

    let mut sorted = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(2));
    sorted.insert("b", 2);
    sorted.insert("a", 1);
    let ordered = SnapshotStore::new(sorted.freeze());
    let old_ordered = ordered.load();
    let mut tree =
        AdaptiveOrderedMap::from_frozen((*old_ordered).clone(), AdaptiveOrdered::sorted_up_to(0));
    tree.insert("c", 3);
    ordered.publish(tree.freeze());
    assert_eq!(old_ordered.len(), 2);
    assert_eq!(old_ordered.get("c"), None);
    assert_eq!(
        ordered.load().keys().copied().collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
}

#[test]
fn built_in_frozen_collections_are_valid_snapshot_payloads() {
    use frost::profile::{BimapSideProfile, Hashed, Stored};

    fn accepts<T: SnapshotValue>() {}
    accepts::<frost::Frozen<Vec<usize>>>();
    accepts::<FrozenVec<usize>>();
    accepts::<frost::family::FrozenOrderedMap<usize, usize>>();
    accepts::<frost::family::FrozenOrderedSet<usize>>();
    accepts::<frost::family::FrozenHashMap<usize, usize>>();
    accepts::<frost::family::FrozenHashSet<usize>>();
    accepts::<frost::adaptive::InlineFrozenVec<usize, 4>>();
    accepts::<frost::adaptive::AdaptiveFrozenHashMap<usize, usize>>();
    accepts::<<Stored as BimapSideProfile<u8>>::Side>();
    accepts::<<Hashed as BimapSideProfile<u8>>::Side>();
    #[cfg(feature = "int-set")]
    accepts::<<frost::profile::Encoded as BimapSideProfile<u32>>::Side>();
}

fn assert_published<F, R>(build: impl Fn(u8) -> F, read: impl Fn(&F) -> R, expected: &(R, R))
where
    F: SnapshotValue,
    R: PartialEq + core::fmt::Debug,
{
    let store = SnapshotStore::new(build(1));
    let original = store.load();
    let displaced = store.publish(build(2));
    assert!(std::sync::Arc::ptr_eq(&displaced, &original));
    assert_eq!(read(&displaced), expected.0);
    assert_eq!(store.peek(read), expected.1);
}

#[test]
fn stored_and_hashed_families_publish_and_read() {
    use frost::family::{
        FrozenHashBag, FrozenHashMultimap, FrozenHashSetMultimap, FrozenOrderedBag,
        FrozenOrderedMultimap, FrozenOrderedSetMultimap,
    };
    use frost::profile::{FrozenBimap, FrozenMap, FrozenSet, Hashed, Stored};

    assert_published(
        |key| [key].into_iter().collect::<FrozenSet<u8, Stored>>(),
        |set| set.contains(&1),
        &(true, false),
    );
    assert_published(
        |key| [key].into_iter().collect::<FrozenSet<u8, Hashed>>(),
        |set| set.contains(&1),
        &(true, false),
    );
    assert_published(
        |value| {
            [(0, value)]
                .into_iter()
                .collect::<FrozenMap<u8, u8, Stored>>()
        },
        |map| map.get(&0).copied(),
        &(Some(1), Some(2)),
    );
    assert_published(
        |value| {
            [(0, value)]
                .into_iter()
                .collect::<FrozenMap<u8, u8, Hashed>>()
        },
        |map| map.get(&0).copied(),
        &(Some(1), Some(2)),
    );
    assert_published(
        |value| [value].into_iter().collect::<FrozenVec<_>>(),
        |sequence| sequence[0],
        &(1, 2),
    );
    assert_published(
        |value| (0..value).map(|_| 4_u8).collect::<FrozenOrderedBag<_>>(),
        |bag| bag.count(&4),
        &(1, 2),
    );
    assert_published(
        |value| (0..value).map(|_| 4_u8).collect::<FrozenHashBag<_>>(),
        |bag| bag.count(&4),
        &(1, 2),
    );

    macro_rules! publish_multimap {
        ($family:ident, $first:expr, $second:expr) => {
            assert_published(
                |value| {
                    [(0, value), (0, value), (0, 0)]
                        .into_iter()
                        .collect::<$family<u8, u8>>()
                },
                |map| map.get_values(&0).to_vec(),
                &($first, $second),
            )
        };
    }
    publish_multimap!(FrozenOrderedMultimap, vec![1, 1, 0], vec![2, 2, 0]);
    publish_multimap!(FrozenHashMultimap, vec![1, 1, 0], vec![2, 2, 0]);
    publish_multimap!(FrozenOrderedSetMultimap, vec![0, 1], vec![0, 2]);
    publish_multimap!(FrozenHashSetMultimap, vec![0, 1], vec![0, 2]);

    macro_rules! publish_bimap {
        ($left:ty, $right:ty) => {
            assert_published(
                |value| {
                    FrozenBimap::<u8, u8, $left, $right>::try_from_pairs(vec![(0, value)]).unwrap()
                },
                |map| map.get_by_left(&0).copied(),
                &(Some(1), Some(2)),
            )
        };
    }
    publish_bimap!(Stored, Stored);
    publish_bimap!(Stored, Hashed);
    publish_bimap!(Hashed, Stored);
    publish_bimap!(Hashed, Hashed);
}

#[test]
fn equal_foreign_arc_rejects_move_only_snapshot_without_dropping_it() {
    use frost_test_support::trackers::DropTracker;
    use std::sync::Arc;

    let tracker = DropTracker::default();
    let value = |n| core::iter::once(tracker.track(n)).collect::<FrozenVec<_>>();
    let store = SnapshotStore::new(value(7));
    let current = store.load();
    let expected = Arc::new(value(7));
    assert_eq!(*expected, *current);
    assert!(!Arc::ptr_eq(&expected, &current));

    let candidate = value(8);
    let address = candidate.as_slice().as_ptr();
    let (input, observed) = store.publish_if_current(&expected, candidate).unwrap_err();
    assert!(Arc::ptr_eq(&observed, &current));
    assert!(Arc::ptr_eq(&store.load(), &current));
    assert_eq!(input.as_slice().as_ptr(), address);
    assert_eq!(input[0].value(), &8);
    tracker.assert_counts(3, 0);

    let displaced = store.publish_if_current(&observed, input).unwrap();
    assert!(Arc::ptr_eq(&displaced, &current));
    assert_eq!(store.peek(|version| *version[0].value()), 8);
    tracker.assert_counts(3, 0);
    drop((current, expected, observed, displaced, store));
    tracker.assert_all_dropped(3);
}

#[test]
fn competing_publish_forces_update_to_retry_and_return_the_displaced_arc() {
    use std::sync::{Arc, mpsc};

    let value = |n| [n].into_iter().collect::<FrozenVec<_>>();
    let store = SnapshotStore::new(value(1));
    let initial = store.load();
    std::thread::scope(|scope| {
        let (start, ready) = mpsc::channel();
        let (published, version) = mpsc::channel();
        let writer_store = &store;
        let writer = scope.spawn(move || {
            ready.recv().unwrap();
            let previous = writer_store.publish(value(10));
            published.send(writer_store.load()).unwrap();
            previous
        });

        let mut start = Some(start);
        let mut concurrent = None;
        let mut seen = Vec::new();
        let displaced = store.update(|current| {
            seen.push(current[0]);
            if let Some(start) = start.take() {
                start.send(()).unwrap();
                concurrent = Some(version.recv().unwrap());
            }
            value(current[0] + 1)
        });
        drop(start);
        assert_eq!(seen, [1, 10]);
        assert!(Arc::ptr_eq(&writer.join().unwrap(), &initial));
        assert!(Arc::ptr_eq(&displaced, &concurrent.unwrap()));
        assert_eq!(store.peek(|version| version[0]), 11);
    });
}

#[test]
fn read_guards_keep_both_versions_alive_after_store_drop() {
    use frost_test_support::trackers::DropTracker;

    let tracker = DropTracker::default();
    let version = |n| core::iter::once(tracker.track(n)).collect::<FrozenVec<_>>();
    let store = SnapshotStore::new(version(1));
    let old = store.load_guard();
    drop(store.publish(version(2)));
    let new = store.load_guard();
    drop(store);

    assert_eq!(old[0].value(), &1);
    assert_eq!(new[0].value(), &2);
    tracker.assert_counts(2, 0);
    drop(old);
    tracker.assert_counts(1, 1);
    drop(new);
    tracker.assert_all_dropped(2);
}

#[test]
fn recursive_domain_wrappers_and_frozen_lattice_sets_publish() {
    use frost::domain::{Interval, ProductRegion, Region, Scoped};
    use frost::region::{DownSet, UpSet};

    assert_published(
        Interval::singleton,
        |interval| interval.contains(&1),
        &(true, false),
    );
    assert_published(
        |point| ProductRegion::new(Interval::singleton(point), Interval::singleton(4)),
        |region| region.contains(&(1, 4)),
        &(true, false),
    );
    assert_published(
        |point| Scoped::new(42_u8, Interval::singleton(point)),
        |scope| (*scope.scope(), scope.contains(&1)),
        &((42, true), (42, false)),
    );

    // DownSet and UpSet expose mutation. Seal the owning sequence before publishing them.
    assert_published(
        |point| {
            [core::iter::once(point == 1).collect::<DownSet<bool>>()]
                .into_iter()
                .collect::<frost::Frozen<Vec<_>>>()
        },
        |regions| regions[0].contains(&true),
        &(true, false),
    );
    assert_published(
        |point| {
            [core::iter::once(point == 1).collect::<UpSet<bool>>()]
                .into_iter()
                .collect::<frost::Frozen<Vec<_>>>()
        },
        |regions| regions[0].contains(&false),
        &(false, true),
    );
}

#[cfg(feature = "interval")]
#[test]
fn interval_engines_and_scoped_region_fibers_publish() {
    use frost::domain::{CyclicDomain, bounded_domain};
    use frost::interval::{FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree, Interval};
    use frost::profile::{FrozenMap, FrozenSet, Intervals};
    use frost::region::{CyclicInterval, CyclicSet, ProductSet, Region, Scoped, Universe};

    bounded_domain!(Slot(u8) in 0..=5);
    impl CyclicDomain for Slot {}

    let interval = |point| Interval::singleton(point);
    assert_published(
        |point| {
            [interval(point)]
                .into_iter()
                .collect::<FrozenSet<u8, Intervals>>()
        },
        |set| set.contains(&1),
        &(true, false),
    );
    assert_published(
        |value| -> FrozenMap<u8, u8, Intervals> {
            FrozenIntervalMap::from_entries([(interval(0), value)])
        },
        |map| map.get(&0).copied(),
        &(Some(1), Some(2)),
    );
    assert_published(
        |value| FrozenIntervalTree::try_from_entries(vec![(interval(0), value)]).unwrap(),
        |tree| tree.stab(&0).next().map(|hit| *hit.value),
        &(Some(1), Some(2)),
    );
    assert_published(
        |start| {
            CyclicSet::from(CyclicInterval::closed(
                Slot::new(start + 3).unwrap(),
                Slot::new(0).unwrap(),
            ))
        },
        |set| set.contains(&Slot::new(4).unwrap()),
        &(true, false),
    );

    let universe = |point| {
        Universe::new(
            [interval(point)]
                .into_iter()
                .collect::<FrozenIntervalSet<_>>(),
        )
    };
    assert_published(
        universe,
        |region| region.as_set().contains(&1),
        &(true, false),
    );
    assert_published(
        |point| {
            let scope = universe(point);
            scope.try_scope(scope.as_set().clone()).unwrap()
        },
        |scoped| scoped.contains(&1),
        &(true, false),
    );
    assert_published(
        |point| {
            let product =
                ProductSet::try_from_disjoint(vec![(interval(7), interval(point))]).unwrap();
            Scoped::new(42u8, product)
        },
        |product| product.contains(&(7, 1)),
        &(true, false),
    );
}

#[cfg(feature = "int-set")]
#[test]
fn encoded_families_publish_and_read() {
    use frost::integer::{
        FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap,
        IntRankedKeys, IntRankedPolicy, IntSetPolicy,
    };
    use frost::profile::{
        Encoded, FrozenBag, FrozenMap, FrozenMultimap, FrozenSet, FrozenSetMultimap,
    };

    assert_published(
        |key| -> FrozenSet<u32, Encoded> {
            FrozenIntSet::try_from_iter([u32::from(key)], IntSetPolicy::auto()).unwrap()
        },
        |set| set.contains(&1),
        &(true, false),
    );
    assert_published(
        |value| -> FrozenMap<u32, u8, Encoded> {
            FrozenIntMap::try_from_entries(vec![(0, value)]).unwrap()
        },
        |map| map.get(&0).copied(),
        &(Some(1), Some(2)),
    );
    assert_published(
        |count| -> FrozenBag<u32, Encoded> {
            FrozenIntBag::try_from_counts(vec![(0, u64::from(count))]).unwrap()
        },
        |bag| bag.count(&0),
        &(1, 2),
    );
    assert_published(
        |value| -> FrozenMultimap<u32, u8, Encoded> {
            FrozenIntMultimap::try_from_entries(vec![(0, value), (0, value)]).unwrap()
        },
        |map| map.get_values(&0).to_vec(),
        &(vec![1, 1], vec![2, 2]),
    );
    assert_published(
        |value| -> FrozenSetMultimap<u32, u8, Encoded> {
            FrozenIntSetMultimap::try_from_entries(vec![(0, value), (0, value)]).unwrap()
        },
        |map| map.get_values(&0).to_vec(),
        &(vec![1], vec![2]),
    );
    assert_published(
        |key| IntRankedKeys::try_from_keys(vec![u32::from(key)], IntRankedPolicy::auto()).unwrap(),
        |keys| keys.rank(&1),
        &(Some(0), None),
    );
}

#[cfg(feature = "int-set")]
#[test]
fn encoded_and_mixed_bimaps_publish_and_read() {
    use frost::profile::{Encoded, FrozenBimap, Hashed, Stored};

    macro_rules! publish {
        ($left:ty, $right:ty, $read:expr) => {
            assert_published(
                |value| {
                    FrozenBimap::<u32, u32, $left, $right>::try_from_pairs(vec![(
                        0,
                        u32::from(value),
                    )])
                    .unwrap()
                },
                $read,
                &(Some(1), Some(2)),
            )
        };
    }

    publish!(Encoded, Stored, |map| map.get_by_left(&0).copied());
    publish!(Encoded, Hashed, |map| map.get_by_left(&0).copied());
    publish!(Stored, Encoded, |map| map.decode_by_left(&0));
    publish!(Hashed, Encoded, |map| map.decode_by_left(&0));
    publish!(Encoded, Encoded, |map| map.decode_by_left(&0));
}

#[cfg(feature = "int-set")]
fn assert_projections_survive<F: SnapshotValue, const N: usize>(
    build: impl Fn(u32) -> F,
    project: impl Fn(&F) -> [frost::integer::FrozenIntSet<u32>; N],
    first_keys: [u32; N],
) {
    use std::sync::Arc;

    let store = SnapshotStore::new(build(1));
    let first = store.load();
    let outer = Arc::downgrade(&first);
    let retained = project(&first);
    for (held, second_view) in retained.iter().zip(project(&first)) {
        assert!(held.shares_storage_with(&second_view));
    }

    let check = || {
        for (set, key) in retained.iter().zip(first_keys) {
            assert!(set.iter().eq([key]));
        }
    };
    check();

    let displaced = store.publish(build(2));
    assert!(Arc::ptr_eq(&displaced, &first));
    drop((displaced, first));
    assert!(outer.upgrade().is_none());
    check();

    let second = store.load();
    let replaced = store.update(|_| build(3));
    assert!(Arc::ptr_eq(&replaced, &second));
    drop((replaced, second));
    for (set, key) in store.peek(project).iter().zip(first_keys) {
        assert!(set.iter().eq([key + 2]));
    }
    check();

    drop(store);
    check();
}

#[cfg(feature = "int-set")]
#[test]
fn encoded_inner_storage_projections_outlive_updates_and_the_store() {
    use frost::integer::{FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSetMultimap};
    use frost::profile::{Encoded, FrozenBimap};

    assert_projections_survive(
        |key| FrozenIntMap::try_from_entries(vec![(key, "value")]).unwrap(),
        |map| {
            let projection = map.keys_set();
            assert!(map.shares_storage_with(&projection));
            [projection]
        },
        [1],
    );
    assert_projections_survive(
        |key| FrozenIntBag::try_from_counts(vec![(key, 3)]).unwrap(),
        |bag| {
            let support = bag.support();
            assert!(bag.shares_storage_with(&support));
            [support]
        },
        [1],
    );
    assert_projections_survive(
        |key| FrozenIntMultimap::try_from_entries(vec![(key, 7), (key, 8)]).unwrap(),
        |map| {
            let projection = map.keys_set();
            assert!(map.shares_storage_with(&projection));
            [projection]
        },
        [1],
    );
    assert_projections_survive(
        |key| FrozenIntSetMultimap::try_from_entries(vec![(key, 7), (key, 7)]).unwrap(),
        |map| {
            let projection = map.keys_set();
            assert!(map.shares_storage_with(&projection));
            [projection]
        },
        [1],
    );
    assert_projections_survive(
        |key| {
            FrozenBimap::<u32, u32, Encoded, Encoded>::try_from_pairs(vec![(key, key + 10)])
                .unwrap()
        },
        |map| [map.left_set(), map.right_set()],
        [1, 11],
    );
}

#[cfg(any(
    feature = "arrayvec-0_7",
    feature = "smallvec-1",
    feature = "imbl-7",
    feature = "fixedbitset-0_5",
    feature = "roaring-0_12"
))]
#[test]
fn frozen_sequence_and_bitset_adapters_publish_and_read() {
    use frost::SealExt;

    #[cfg(feature = "arrayvec-0_7")]
    assert_published(
        |value| {
            let inner: frost::backend::arrayvec::ArrayVec<u8, 4> = [value].into_iter().collect();
            frost::adapters::ArrayVecAdapter::new(inner).seal()
        },
        |sequence| sequence[0],
        &(1, 2),
    );

    #[cfg(feature = "smallvec-1")]
    assert_published(
        |value| {
            let inner: frost::backend::smallvec::SmallVec<[u8; 4]> = [value].into_iter().collect();
            frost::adapters::SmallVecAdapter::new(inner).seal()
        },
        |sequence| sequence[0],
        &(1, 2),
    );

    #[cfg(feature = "imbl-7")]
    assert_published(
        |value| {
            let inner: frost::backend::imbl::Vector<_> = [value].into_iter().collect();
            frost::adapters::ImblVector::new(inner).seal()
        },
        |sequence| frost::read::ValueRef::get_ref(sequence, &0).copied(),
        &(Some(1), Some(2)),
    );

    #[cfg(feature = "fixedbitset-0_5")]
    {
        use frost::adapters::{FixedBitSetAdapter, FixedBitSetOps};
        assert_published(
            |value| {
                let mut inner = frost::backend::fixedbitset::FixedBitSet::with_capacity(8);
                inner.insert(usize::from(value));
                FixedBitSetAdapter::new(inner).seal()
            },
            |set| set.ones().next(),
            &(Some(1), Some(2)),
        );
    }

    #[cfg(feature = "roaring-0_12")]
    assert_published(
        |value| {
            let inner: frost::backend::roaring::RoaringBitmap =
                [u32::from(value)].into_iter().collect();
            frost::adapters::RoaringBitmapAdapter::new(inner).seal()
        },
        |set| frost::read::ValueElements::values(set).next(),
        &(Some(1), Some(2)),
    );
}

#[cfg(any(
    feature = "indexmap-2",
    feature = "hashbrown-0_17",
    feature = "slotmap-1",
    feature = "phf-0_14",
    feature = "fst-0_4"
))]
#[test]
fn frozen_map_adapters_publish_and_read() {
    use frost::SealExt;

    #[cfg(feature = "indexmap-2")]
    assert_published(
        |value| {
            let inner: frost::backend::indexmap::IndexMap<_, _> =
                [(0_u8, value)].into_iter().collect();
            frost::adapters::IndexMapAdapter::new(inner).seal()
        },
        |map| frost::read::LookupRef::get(map, &0).copied(),
        &(Some(1), Some(2)),
    );

    #[cfg(feature = "hashbrown-0_17")]
    assert_published(
        |value| {
            let inner: frost::backend::hashbrown::HashMap<_, _, std::hash::RandomState> =
                [(0_u8, value)].into_iter().collect();
            frost::adapters::HashbrownMap::new(inner).seal()
        },
        |map| frost::read::LookupRef::get(map, &0).copied(),
        &(Some(1), Some(2)),
    );

    #[cfg(feature = "slotmap-1")]
    {
        use frost::adapters::{SlotMapAdapter, SlotMapFrozenExt};
        assert_published(
            |value| {
                let mut inner = frost::backend::slotmap::SlotMap::new();
                inner.insert(value);
                SlotMapAdapter::new(inner).seal()
            },
            |map| map.iter().next().map(|(_, value)| *value),
            &(Some(1), Some(2)),
        );
    }

    #[cfg(feature = "phf-0_14")]
    {
        use frost::adapters::PhfMap;
        use frost::backend::phf;
        assert_published(
            |value| {
                let native = if value == 1 {
                    phf::phf_map! { "key" => 1 }
                } else {
                    phf::phf_map! { "key" => 2 }
                };
                PhfMap::new(native).seal()
            },
            |map| frost::read::LookupRef::get(map, "key").copied(),
            &(Some(1), Some(2)),
        );
    }

    #[cfg(feature = "fst-0_4")]
    {
        use frost::adapters::FstMap;
        use frost::read::LookupValue;
        assert_published(
            |value| {
                let native =
                    frost::backend::fst::Map::from_iter([("key", u64::from(value))]).unwrap();
                FstMap::new(native).seal()
            },
            |map| map.get_value("key"),
            &(Some(1), Some(2)),
        );
    }
}

#[cfg(any(
    feature = "prefix",
    feature = "mphf",
    feature = "succinct",
    feature = "lpm"
))]
fn publish_while_guarded<F: SnapshotValue + Send + Sync>(
    first: F,
    second: F,
    observe: impl Fn(&F) -> usize,
) {
    let store = SnapshotStore::new(first);
    let old = store.load_guard();
    std::thread::scope(|scope| {
        let store = &store;
        let writer = scope.spawn(move || drop(store.publish(second)));
        assert_eq!(observe(&old), 1);
        writer.join().unwrap();
    });
    let new = store.load_guard();
    drop(store);
    assert_eq!(observe(&old), 1);
    assert_eq!(observe(&new), 2);
}

#[cfg(feature = "prefix")]
#[test]
fn publish_prefix_snapshots() {
    use frost::prefix::{FrozenPrefixMap, FrozenPrefixSet};
    use frost::read::ValueRef;
    let set = |n| {
        (0..n)
            .map(|i| format!("k{i}"))
            .collect::<FrozenPrefixSet<String>>()
    };
    let map = |n| {
        [(String::from("k"), n)]
            .into_iter()
            .collect::<FrozenPrefixMap<String, usize>>()
    };
    publish_while_guarded(set(1), set(2), |s| s.prefix_count("k"));
    publish_while_guarded(map(1), map(2), |m| *m.get_ref("k").unwrap());
}

#[cfg(feature = "mphf")]
#[test]
fn publish_mphf_snapshots() {
    use frost::mphf::{FrozenMphfMap, FrozenMphfSet};
    use frost::profile::{FrozenBimap, Mphf, Stored};
    use frost::read::ValueRef;
    let set = |n| FrozenMphfSet::try_from_unique((0..n).collect::<Vec<u32>>()).unwrap();
    let map = |n| FrozenMphfMap::try_from_unique_entries(vec![(0u32, n)]).unwrap();
    let bimap = |n| FrozenBimap::<u32, usize, Mphf, Stored>::try_from_pairs(vec![(0, n)]).unwrap();
    publish_while_guarded(set(1), set(2), FrozenMphfSet::len);
    publish_while_guarded(map(1), map(2), |m| *m.get_ref(&0).unwrap());
    publish_while_guarded(bimap(1), bimap(2), |m| *m.get_by_left(&0).unwrap());
}

#[cfg(feature = "succinct")]
#[test]
fn publish_succinct_snapshots() {
    use frost::read::ValueRef;
    use frost::succinct::{FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet};
    let set = |n| FrozenEliasFanoSet::try_from_iter([n]).unwrap();
    let map = |n| FrozenEliasFanoMap::try_from_iter([(0u32, n)]).unwrap();
    let bits = |n| FrozenRankSelectBitSet::try_from_ones(8, [n]).unwrap();
    publish_while_guarded(set(1u32), set(2), |s| s.select(0).unwrap() as usize);
    publish_while_guarded(map(1), map(2), |m| *m.get_ref(&0).unwrap());
    publish_while_guarded(bits(1), bits(2), |s| s.select1(0).unwrap());

    #[cfg(feature = "prefix")]
    {
        use frost::profile::{EliasFano, FrozenBimap, Prefix};
        let bimap = |n| {
            FrozenBimap::<String, u32, Prefix, EliasFano>::try_from_pairs(vec![(
                String::from("k"),
                n,
            )])
            .unwrap()
        };
        publish_while_guarded(bimap(1), bimap(2), |m| {
            m.decode_by_left("k").unwrap() as usize
        });
    }
}

#[cfg(feature = "lpm")]
#[test]
fn publish_lpm_snapshots() {
    use frost::lpm::{FrozenLpmMap, FrozenLpmSet, Ipv4Net};
    use std::net::Ipv4Addr;
    let net = Ipv4Net::new(Ipv4Addr::UNSPECIFIED, 0).unwrap();
    let local = Ipv4Net::new(Ipv4Addr::LOCALHOST, 32).unwrap();
    let set = |prefixes| FrozenLpmSet::try_from_prefixes(prefixes).unwrap();
    let map = |n| FrozenLpmMap::try_from_entries(vec![(net, n)]).unwrap();
    publish_while_guarded(set(vec![net]), set(vec![net, local]), |s| {
        s.all_matches(&Ipv4Addr::LOCALHOST).count()
    });
    publish_while_guarded(map(1), map(2), |m| {
        *m.longest_match(&Ipv4Addr::LOCALHOST).unwrap().1
    });
}

#[cfg(feature = "mphf")]
#[test]
fn static_function_publication_keeps_displaced_values() {
    use frost::mphf::FrozenStaticFunc;
    assert_published(
        |v| FrozenStaticFunc::try_from_entries(vec![(String::from("port"), v)]).unwrap(),
        |f| *f.eval_unchecked_member("port"),
        &(1, 2),
    );
}

#[cfg(feature = "filter")]
#[test]
fn filters_and_verified_exact_snapshots_publish() {
    use frost::filter::{
        BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
        FrozenXor16, Prefiltered,
    };
    use frost::profile::{FrozenMap, FrozenSet};
    use frost::read::{MayContain, SetContains, ValueRef};

    fn publish_filter<F: SnapshotValue + MayContain<u8>>(build: impl Fn(Vec<u8>) -> F) {
        assert_published(
            |count| build((1..=count).collect()),
            |f| (f.may_contain(&1), f.exact_len()),
            &((true, 1), (true, 2)),
        );
    }

    publish_filter(|keys| FrozenBinaryFuse8::try_from_keys(keys).unwrap());
    publish_filter(|keys| FrozenBinaryFuse16::try_from_keys(keys).unwrap());
    publish_filter(|keys| FrozenXor8::try_from_keys(keys).unwrap());
    publish_filter(|keys| FrozenXor16::try_from_keys(keys).unwrap());
    publish_filter(|keys| {
        FrozenBlockedBloom::try_from_keys(keys, BlockedBloomConfig::bits_per_key(10).unwrap())
            .unwrap()
    });

    assert_published(
        |v| {
            Prefiltered::try_build_set(
                [v].into_iter().collect::<FrozenSet<u8>>(),
                FrozenBinaryFuse8::try_from_keys,
            )
            .unwrap()
        },
        |set| set.contains(&1),
        &(true, false),
    );
    assert_published(
        |v| {
            Prefiltered::try_build_map(
                [(String::from("port"), v)]
                    .into_iter()
                    .collect::<FrozenMap<String, u8>>(),
                FrozenXor8::try_from_keys,
            )
            .unwrap()
        },
        |map| map.get_ref("port").copied(),
        &(Some(1), Some(2)),
    );
}
