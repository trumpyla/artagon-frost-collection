//! Select a collection engine by profile and publish a complete version.
//!
//! Run with `cargo run -p frost-collections --example profiles --features
//! std,int-set,interval,arc-swap-1`.

#![forbid(unsafe_code)]

#[cfg(all(
    feature = "std",
    feature = "int-set",
    feature = "interval",
    feature = "arc-swap-1"
))]
fn main() {
    use frost::concurrent::SnapshotStore;
    use frost::integer::FrozenIntMap;
    use frost::interval::{FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree, Interval};
    use frost::profile::{
        Encoded, FrozenBag, FrozenBimap, FrozenMap, FrozenMultimap, FrozenSet, FrozenSetMultimap,
        Hashed, Intervals, Stored,
    };

    // The same set family can use ordered storage or a hash table.
    let ordered: FrozenSet<u32, Stored> = [3, 1, 3].into_iter().collect();
    let hashed: FrozenSet<u32, Hashed> = [3, 1, 3].into_iter().collect();
    assert!(ordered.iter().copied().eq([1, 3]));
    assert!(hashed.contains(&1) && hashed.contains(&3));

    // A bag keeps counts. Sequence fibers keep insertion order and duplicates.
    let searches: FrozenBag<&str, Hashed> = ["green", "blue", "green"].into_iter().collect();
    let history: FrozenMultimap<u32, &str, Stored> = [(1, "green"), (1, "blue"), (1, "green")]
        .into_iter()
        .collect();
    let tags: FrozenSetMultimap<u32, &str, Hashed> = [(1, "green"), (1, "blue"), (1, "green")]
        .into_iter()
        .collect();
    assert_eq!(searches.count("green"), 2);
    assert_eq!(history.get_values(&1), ["green", "blue", "green"]);
    assert_eq!(tags.get_values(&1), ["blue", "green"]);

    // Bimap sides choose their profiles independently.
    let names =
        FrozenBimap::<u32, &str, Encoded, Stored>::try_from_pairs(vec![(1, "green"), (3, "blue")])
            .unwrap();
    assert_eq!(names.get_by_left(&3), Some(&"blue"));
    assert_eq!(names.decode_by_right("green"), Some(1));

    let scores: FrozenMap<u32, u16, Encoded> =
        FrozenIntMap::try_from_entries(vec![(1, 10), (3, 30)]).unwrap();
    let store = SnapshotStore::new(scores);
    let first = store.load();
    let original_keys = first.keys_set();
    store.publish(FrozenIntMap::try_from_entries(vec![(1, 11), (4, 40)]).unwrap());
    assert_eq!(first.get(&1), Some(&10));
    assert_eq!(store.peek(|version| version.get(&1).copied()), Some(11));
    assert!(original_keys.iter().eq([1, 3]));

    // Disjoint intervals are a set or map profile. A tree keeps overlaps.
    let open: FrozenSet<u32, Intervals> = FrozenIntervalSet::of(1..5);
    let shifts: FrozenMap<u32, &str, Intervals> =
        FrozenIntervalMap::from_entries([(1..3, "morning"), (3..5, "afternoon")]);
    assert!(open.contains(&3));
    assert_eq!(shifts.get(&3), Some(&"afternoon"));
    let bookings = FrozenIntervalTree::try_from_entries(vec![
        (Interval::closed_open(1_u32, 4), "first"),
        (Interval::closed_open(2_u32, 5), "second"),
    ])
    .unwrap();
    assert_eq!(bookings.stab(&3).count(), 2);
}

#[cfg(not(all(
    feature = "std",
    feature = "int-set",
    feature = "interval",
    feature = "arc-swap-1"
)))]
fn main() {}

#[cfg(all(
    test,
    feature = "std",
    feature = "int-set",
    feature = "interval",
    feature = "arc-swap-1"
))]
mod tests {
    #[test]
    fn profiles_example_runs() {
        super::main();
    }
}
