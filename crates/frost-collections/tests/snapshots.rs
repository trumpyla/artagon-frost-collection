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
    fn accepts<T: SnapshotValue>() {}
    accepts::<frost::Frozen<Vec<usize>>>();
    accepts::<FrozenVec<usize>>();
    accepts::<frost::family::FrozenOrderedMap<usize, usize>>();
    accepts::<frost::family::FrozenOrderedSet<usize>>();
    accepts::<frost::family::FrozenHashMap<usize, usize>>();
    accepts::<frost::family::FrozenHashSet<usize>>();
    accepts::<frost::adaptive::InlineFrozenVec<usize, 4>>();
    accepts::<frost::adaptive::AdaptiveFrozenHashMap<usize, usize>>();
}
