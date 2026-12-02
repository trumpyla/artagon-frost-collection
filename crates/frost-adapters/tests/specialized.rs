//! Tests that also run with one backend feature enabled and no defaults.
#![forbid(unsafe_code)]

extern crate frost_adapters as frost;

use frost::prelude::*;

#[test]
fn core_arrays_need_neither_alloc_nor_std() {
    let frozen = [String::from("a"), String::from("b")].seal();
    assert_eq!(frozen.get(1).map(String::as_str), Some("b"));
    assert_eq!(frozen.elements().count(), 2);
    let mut array = frozen.into_inner();
    array.swap(0, 1);
    assert_eq!(array[0], "b");
}

#[cfg(feature = "arrayvec-0_7")]
#[test]
fn arrayvec_failure_returns_ownership_and_keeps_content() {
    use frost::ArrayVecAdapter;
    use frost::backend::arrayvec::ArrayVec;
    use frost::write::TryPush;
    let mut values = ArrayVecAdapter::new(ArrayVec::<String, 2>::new());
    TryPush::try_push(&mut values, String::from("a")).unwrap();
    TryPush::try_push(&mut values, String::from("b")).unwrap();
    let rejected = TryPush::try_push(&mut values, String::from("c")).unwrap_err();
    assert_eq!(rejected.value, "c");
    assert_eq!(values.inner().as_slice(), ["a", "b"]);
    let frozen = values.try_freeze_with(ExactLen::<2>).unwrap();
    assert_eq!(frozen.as_array(), &["a", "b"]);

    let mut short = ArrayVecAdapter::new(ArrayVec::<u32, 2>::new());
    short.inner_mut().push(7);
    let rejected = short.try_freeze_with(ExactLen::<2>).unwrap_err();
    assert_eq!((rejected.error.expected, rejected.error.actual), (2, 1));
    assert_eq!(rejected.input.inner().as_slice(), &[7]);
    let mut zero = ArrayVecAdapter::new(ArrayVec::<u8, 0>::new());
    assert_eq!(TryPush::try_push(&mut zero, 9).unwrap_err().value, 9);
    assert!(zero.seal().is_empty());
}

#[cfg(feature = "smallvec-1")]
#[test]
fn smallvec_freeze_preserves_spill_state_and_compact_values() {
    use frost::backend::smallvec::SmallVec;
    use frost::write::TryPush;
    use frost::{Shrink, SmallVecAdapter, SmallVecFrozenExt};
    for length in [0, 2, 4, 5, 32] {
        let mut values = SmallVecAdapter::new(SmallVec::<[String; 4]>::new());
        for index in 0..length {
            TryPush::try_push(&mut values, index.to_string()).unwrap();
        }
        let spilled = values.inner().spilled();
        let frozen = values.seal();
        assert_eq!(frozen.spilled(), spilled);
        assert_eq!(frozen.len(), length);
        let shrunk = frozen.into_inner().freeze_with(Shrink);
        assert_eq!(shrunk.len(), length);
        assert_eq!(
            &*shrunk,
            &(0..length).map(|i| i.to_string()).collect::<Vec<_>>()[..]
        );
    }

    // Spilled SmallVec truncated back within inline capacity returns inline on Shrink.
    let mut oversized = SmallVecAdapter::new(SmallVec::<[String; 4]>::with_capacity(64));
    for index in 0..8 {
        TryPush::try_push(&mut oversized, index.to_string()).unwrap();
    }
    assert!(oversized.inner().spilled());
    assert!(oversized.inner().capacity() >= 64);
    oversized.inner_mut().truncate(2);
    assert!(oversized.inner().spilled());
    let shrunk_inline = oversized.freeze_with(Shrink);
    assert!(!shrunk_inline.spilled());
    assert_eq!(shrunk_inline.len(), 2);
    assert_eq!(&*shrunk_inline, &["0", "1"]);
    assert_eq!(shrunk_inline.into_inner().into_inner().capacity(), 4);

    // Still-spilled SmallVec with excess heap capacity shrinks its allocation on Shrink.
    let mut spilled_excess = SmallVecAdapter::new(SmallVec::<[String; 4]>::with_capacity(64));
    for index in 0..6 {
        TryPush::try_push(&mut spilled_excess, index.to_string()).unwrap();
    }
    let before_cap = spilled_excess.inner().capacity();
    assert!(before_cap >= 64);
    let shrunk_heap = spilled_excess.freeze_with(Shrink);
    assert!(shrunk_heap.spilled());
    assert_eq!(shrunk_heap.len(), 6);
    let after_cap = shrunk_heap.into_inner().into_inner().capacity();
    assert!(
        after_cap < before_cap,
        "expected SmallVec Shrink to reduce heap capacity from {before_cap}, got {after_cap}"
    );
    assert_eq!(after_cap, 6);
}

#[cfg(feature = "phf-0_14")]
#[test]
fn static_maps_and_sets_preserve_their_query_and_order_contracts() {
    use frost::backend::phf;
    use frost::{PhfMap, PhfOrderedMap, PhfOrderedSet, PhfSet};
    let map = PhfMap::new(phf::phf_map! { "ready" => 1_u32, "done" => 2_u32 }).seal();
    assert_eq!(LookupRef::get(&map, "done"), Some(&2));
    assert_eq!(
        LookupRef::get_key_value(&map, "ready"),
        Some((&"ready", &1))
    );
    assert_eq!(map.entries().count(), 2);
    assert_eq!(LookupRef::get(&map, "missing"), None);

    let map = PhfOrderedMap::new(phf::phf_ordered_map! { "z" => 1_u32, "a" => 2_u32 }).seal();
    assert_eq!(
        map.entries().map(|(k, _)| *k).collect::<Vec<_>>(),
        ["z", "a"]
    );
    assert_eq!(IndexedEntries::get_index(&map, 0), Some((&"z", &1)));
    assert_eq!(IndexOf::get_index_of(&map, "a"), Some(1));
    assert_eq!(IndexedEntries::get_index(&map, 2), None);

    let set = PhfSet::new(phf::phf_set! { "a", "b" }).seal();
    assert_eq!(SetGet::get(&set, "a"), Some(&"a"));
    assert!(SetContains::contains(&set, "b"));
    assert!(!SetContains::contains(&set, "c"));
    assert_eq!(set.elements().count(), 2);
    let ordered = PhfOrderedSet::new(phf::phf_ordered_set! { "z", "a" }).seal();
    assert_eq!(ordered.elements().copied().collect::<Vec<_>>(), ["z", "a"]);
}

#[cfg(feature = "fst-0_4")]
#[test]
fn fst_lookup_decodes_values_and_streams_lend_keys() {
    use frost::backend::fst::{Map, Set, Streamer};
    use frost::{FstFrozenExt, FstMap, FstSet};
    let map =
        FstMap::new(Map::from_iter([(b"a".as_slice(), 7), (b"ab".as_slice(), u64::MAX)]).unwrap())
            .seal();
    assert_eq!(LookupValue::get_value(&map, "a"), Some(7));
    assert_eq!(LookupValue::get_value(&map, "ab"), Some(u64::MAX));
    assert_eq!(LookupValue::get_value(&map, "z"), None);
    assert_eq!(map.len(), 2);
    let mut stream = map.stream();
    assert_eq!(stream.next(), Some((b"a".as_slice(), 7)));
    assert_eq!(stream.next(), Some((b"ab".as_slice(), u64::MAX)));
    assert_eq!(stream.next(), None);

    let set = FstSet::new(Set::from_iter(["a", "ab"]).unwrap()).seal();
    assert!(SetContains::contains(&set, "ab"));
    assert!(!SetContains::contains(&set, "b"));
    assert_eq!(set.stream().into_strs().unwrap(), ["a", "ab"]);
    assert!(Map::from_iter([("z", 1), ("a", 2)]).is_err());
    assert!(Set::from_iter(["z", "a"]).is_err());
}

#[cfg(all(feature = "std", feature = "hashbrown-0_17"))]
#[test]
fn hashbrown_sets_compact_with_the_supplied_hasher() {
    use frost::backend::hashbrown::{HashMap, HashSet};
    use frost::{HashbrownMap, HashbrownSet, Shrink};
    use std::collections::hash_map::RandomState;

    let mut values = HashSet::with_capacity_and_hasher(1024, RandomState::new());
    let before_set_cap = values.capacity();
    assert!(before_set_cap >= 1024);
    values.insert(String::from("member"));
    let frozen = HashbrownSet::new(values).freeze_with(Shrink);
    assert_eq!(
        SetGet::get(&frozen, "member").map(String::as_str),
        Some("member")
    );
    assert!(SetContains::contains(&frozen, "member"));
    let after_set_cap = frozen.into_inner().into_inner().capacity();
    assert!(
        after_set_cap < before_set_cap,
        "expected HashbrownSet Shrink to reduce capacity from {before_set_cap}, got {after_set_cap}"
    );

    let mut map = HashMap::with_capacity_and_hasher(1024, RandomState::new());
    let before_map_cap = map.capacity();
    assert!(before_map_cap >= 1024);
    map.insert(String::from("k"), 42_u32);
    let frozen_map = HashbrownMap::new(map).freeze_with(Shrink);
    assert_eq!(LookupRef::get(&frozen_map, "k"), Some(&42));
    let after_map_cap = frozen_map.into_inner().into_inner().capacity();
    assert!(
        after_map_cap < before_map_cap,
        "expected HashbrownMap Shrink to reduce capacity from {before_map_cap}, got {after_map_cap}"
    );
}

#[cfg(all(feature = "std", feature = "indexmap-2"))]
#[test]
fn indexset_compact_retains_positions() {
    use frost::backend::indexmap::{IndexMap, IndexSet};
    use frost::{IndexMapAdapter, IndexSetAdapter, IndexSetFrozenExt, Shrink};
    use std::collections::hash_map::RandomState;

    let mut values = IndexSet::with_capacity_and_hasher(1024, RandomState::new());
    let before_set_cap = values.capacity();
    assert!(before_set_cap >= 1024);
    for item in ["z", "a", "z"] {
        values.insert(item);
    }
    let frozen = IndexSetAdapter::new(values).freeze_with(Shrink);
    assert_eq!(frozen.get_index(0), Some(&"z"));
    assert_eq!(SetGet::get(&frozen, "a"), Some(&"a"));
    assert_eq!(frozen.elements().copied().collect::<Vec<_>>(), ["z", "a"]);
    let after_set_cap = frozen.into_inner().into_inner().capacity();
    assert!(
        after_set_cap < before_set_cap,
        "expected IndexSetAdapter Shrink to reduce capacity from {before_set_cap}, got {after_set_cap}"
    );

    let mut map = IndexMap::with_capacity_and_hasher(1024, RandomState::new());
    let before_map_cap = map.capacity();
    assert!(before_map_cap >= 1024);
    map.insert("z", 1_u32);
    map.insert("a", 2_u32);
    let frozen_map = IndexMapAdapter::new(map).freeze_with(Shrink);
    assert_eq!(IndexedEntries::get_index(&frozen_map, 0), Some((&"z", &1)));
    assert_eq!(LookupRef::get(&frozen_map, "a"), Some(&2));
    let after_map_cap = frozen_map.into_inner().into_inner().capacity();
    assert!(
        after_map_cap < before_map_cap,
        "expected IndexMapAdapter Shrink to reduce capacity from {before_map_cap}, got {after_map_cap}"
    );
}
