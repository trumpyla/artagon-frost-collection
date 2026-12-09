//! Stable adapter identities and read capabilities under isolated and combined features.

#[cfg(any(feature = "fst-0_4", feature = "phf-0_14"))]
use {
    core::any::{Any, TypeId, type_name, type_name_of_val},
    frost_adapters::{
        Adapter, Frozen, SealExt,
        read::{BatchContains, Len, SetContains, ValueRef},
    },
};

#[cfg(any(feature = "fst-0_4", feature = "phf-0_14"))]
fn check_identity<Expected: 'static>(actual: &impl Any) {
    assert_eq!(actual.type_id(), TypeId::of::<Expected>());
    assert_eq!(type_name_of_val(actual), type_name::<Expected>());
}

// An unexpected capability makes the inferred marker ambiguous. This checks
// the actual frozen type even when another adapter is active in the same build.
#[cfg(any(feature = "fst-0_4", feature = "phf-0_14"))]
macro_rules! assert_lacks {
    ($ty:ty, $bound:path) => {{
        trait Probe<Marker> {
            fn check() {}
        }
        impl<T> Probe<()> for T {}
        impl<T: $bound> Probe<u8> for T {}
        let _ = <$ty as Probe<_>>::check;
    }};
}

#[cfg(feature = "fst-0_4")]
#[test]
fn fst_frozen_identity_and_binary_reads() {
    use frost_adapters::backend::fst::{Map, Set, Streamer};
    use frost_adapters::{FstFrozenExt, FstMap, FstSet, read::LookupValue};

    let entries = [(&b""[..], 0), (b"a", 7), (b"a\xff", u64::MAX)];
    let map = FstMap::new(Map::from_iter(entries).unwrap()).seal();
    let set = FstSet::new(Set::from_iter(entries.map(|(key, _)| key)).unwrap()).seal();
    check_identity::<Frozen<Adapter<Map<Vec<u8>>>>>(&map);
    check_identity::<Frozen<Adapter<Set<Vec<u8>>>>>(&set);
    assert_lacks!(Frozen<FstMap<Vec<u8>>>, ValueRef<[u8]>);
    assert_lacks!(Frozen<FstSet<Vec<u8>>>, BatchContains<[u8]>);
    assert_eq!(map.len(), entries.len());
    assert_eq!(set.len(), entries.len());
    let mut stream = map.stream();
    for (key, value) in entries {
        assert_eq!(stream.next(), Some((key, value)));
        assert_eq!(map.get_value(key), Some(value));
        assert!(set.contains(key));
    }
    assert_eq!(stream.next(), None);
    assert_eq!(map.get_value(b"aa"), None);
    assert!(!set.contains(b"aa"));
}

#[cfg(feature = "phf-0_14")]
#[test]
fn phf_frozen_identity_and_borrowed_reads() {
    use frost_adapters::backend::phf;
    use frost_adapters::{
        PhfMap, PhfOrderedMap, PhfOrderedSet, PhfSet,
        read::{Elements, Entries, LookupRef},
    };

    let map = PhfMap::new(phf::phf_map! { "z" => 0_u64, "a" => u64::MAX }).seal();
    let ordered =
        PhfOrderedMap::new(phf::phf_ordered_map! { "z" => 0_u64, "a" => u64::MAX }).seal();
    let set = PhfSet::new(phf::phf_set! { "z", "a" }).seal();
    let ordered_set = PhfOrderedSet::new(phf::phf_ordered_set! { "z", "a" }).seal();
    check_identity::<Frozen<Adapter<phf::Map<&str, u64>>>>(&map);
    check_identity::<Frozen<Adapter<phf::OrderedMap<&str, u64>>>>(&ordered);
    check_identity::<Frozen<Adapter<phf::Set<&str>>>>(&set);
    check_identity::<Frozen<Adapter<phf::OrderedSet<&str>>>>(&ordered_set);
    assert_lacks!(Frozen<PhfMap<&str, u64>>, ValueRef<str>);
    assert_lacks!(Frozen<PhfOrderedMap<&str, u64>>, ValueRef<str>);
    assert_lacks!(Frozen<PhfSet<&str>>, BatchContains<str>);
    assert_lacks!(Frozen<PhfOrderedSet<&str>>, BatchContains<str>);

    assert_eq!(
        [map.len(), ordered.len(), set.len(), ordered_set.len()],
        [2; 4]
    );
    for (key, value) in [("a", Some(u64::MAX)), ("", None), ("z", Some(0))] {
        assert_eq!(map.get(key).copied(), value);
        assert_eq!(ordered.get(key).copied(), value);
        assert_eq!(set.contains(key), value.is_some());
        assert_eq!(ordered_set.contains(key), value.is_some());
    }
    assert!(
        ordered
            .entries()
            .map(|(k, v)| (*k, *v))
            .eq([("z", 0), ("a", u64::MAX)])
    );
    assert!(ordered_set.elements().copied().eq(["z", "a"]));
}

#[cfg(all(feature = "fst-0_4", feature = "phf-0_14"))]
#[test]
fn fst_and_phf_agree_on_exact_keys_in_one_build() {
    use frost_adapters::backend::{fst, phf};
    use frost_adapters::{
        FstMap, PhfMap,
        read::{LookupRef, LookupValue},
    };

    let fst = FstMap::new(fst::Map::from_iter([("", 0), ("a", 9), ("abc", 42)]).unwrap()).seal();
    let phf = PhfMap::new(phf::phf_map! { "abc" => 42_u64, "" => 0_u64, "a" => 9_u64 }).seal();
    for (key, expected) in [
        ("ab", None),
        ("abc", Some(42)),
        ("", Some(0)),
        ("a", Some(9)),
        ("abcd", None),
    ] {
        assert_eq!(fst.get_value(key), expected);
        assert_eq!(phf.get(key).copied(), expected);
    }
}
