//! Profile projections and a pointwise heterogeneous join over a finite key domain.
#![cfg(all(feature = "alloc", feature = "interval"))]

use frost::SnapshotValue;
use frost::interval::{
    FrozenIntervalMap, FrozenIntervalSet, IntervalKey, IntervalMap, IntervalSet,
};
use frost::prelude::BatchContains;
use frost::profile::{
    FrozenMap, FrozenMapEngine, FrozenSet, FrozenSetEngine, Intervals, MutableMap, MutableSet,
};

// Interval maps lend the value at a point. Their entries enumerate whole runs.
trait PointLookup: FrozenMapEngine {
    fn at(&self, key: &Self::Key) -> Option<&Self::Value>;
}

impl<K: IntervalKey, T> PointLookup for FrozenIntervalMap<K, T> {
    fn at(&self, key: &K) -> Option<&T> {
        self.get(key)
    }
}

fn join<'a, E: PointLookup, V2>(
    left: &'a E,
    right: &'a FrozenMap<E::Key, V2, E::Profile>,
    keys: impl IntoIterator<Item = E::Key>,
) -> Vec<(E::Key, &'a E::Value, &'a V2)>
where
    FrozenMap<E::Key, V2, E::Profile>: PointLookup<Key = E::Key, Value = V2>,
{
    keys.into_iter()
        .filter_map(|key| {
            let left_value = left.at(&key)?;
            let right_value = right.at(&key)?;
            Some((key, left_value, right_value))
        })
        .collect()
}

#[test]
fn interval_gat_heterogeneous_map_join() {
    let left: FrozenMap<u8, &str, Intervals> =
        FrozenIntervalMap::from_entries([(0..4, "low"), (5..8, "high")]);
    let right: FrozenMap<u8, u16, Intervals> =
        FrozenIntervalMap::from_entries([(2..6, 11), (7..9, 22)]);

    assert_eq!(
        join(&left, &right, u8::MIN..=u8::MAX),
        [
            (2, &"low", &11),
            (3, &"low", &11),
            (5, &"high", &11),
            (7, &"high", &22)
        ]
    );
}

fn check_batch(collection: &impl BatchContains<u8>) {
    let queries = [5, 1, 4, 1, 0];
    let refs = queries.each_ref();
    let expected = [false, true, true, true, false];
    let mut out = [false; 5];
    collection.contains_batch(&queries, &mut out);
    assert_eq!(out, expected);
    out.fill(false);
    collection.contains_ref_batch(&refs, &mut out);
    assert_eq!(out, expected);
    assert_eq!(collection.count_present(&queries), 3);
    assert_eq!(collection.count_ref_present(&refs), 3);

    for borrowed in [false, true] {
        let mut sentinel = [true; 2];
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if borrowed {
                collection.contains_ref_batch(&refs, &mut sentinel);
            } else {
                collection.contains_batch(&queries, &mut sentinel);
            }
        }));
        assert!(result.is_err());
        assert_eq!(sentinel, [true; 2]);
    }
}

#[test]
fn interval_profile_batches_before_and_after_freeze() {
    fn snapshot<T: SnapshotValue>(_: &T) {}
    fn set_profile<E: FrozenSetEngine<Key = u8, Profile = Intervals>>(_: &E) {}

    let set: MutableSet<u8, Intervals> = IntervalSet::from_iter([1, 4]);
    let mut map: MutableMap<u8, String, Intervals> = IntervalMap::empty();
    map.insert(1..=1, String::from("one"));
    map.insert(4..=4, String::from("four"));
    check_batch(&set);
    check_batch(&map);

    let set: FrozenSet<u8, Intervals> = set.freeze();
    let map: FrozenMap<u8, String, Intervals> = map.freeze();
    snapshot(&set);
    snapshot(&map);
    set_profile(&set);
    let concrete: &FrozenIntervalSet<u8> = &set;
    check_batch(concrete);
    check_batch(&map);
}
