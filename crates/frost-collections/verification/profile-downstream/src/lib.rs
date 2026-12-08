//! Isolated `#![no_std]` downstream consumer depending solely on the
//! `frost-collections` facade (`frost`).
//!
//! Verifies Option A profile honesty (`Mutable*<_, Encoded>` `E0277`),
//! facade-enforced profile seals (`E0277` / `E0119`), facade privacy (`E0433`
//! and `E0603` bimap side protocols), feature gating (`Hashed` under
//! `alloc`-only, `Stored` aliases absent in `int-set`-only and `interval`-only
//! builds without facade `alloc`), capability mismatches (`FrozenList<_, Hashed>`),
//! and split-workspace RFC 2451 orphan controls (`E0117` / `E0210`), each
//! paired with compiling positive sibling controls.
//!
//! # Positive Siblings & Compile-Fail Doctests
//!
//! Positive control: public `frost::profile::Stored` and `frost::bimap::BimapEngine`
//! resolve cleanly under `alloc`:
//! ```
//! # #[cfg(feature = "alloc")]
//! # {
//! use frost::profile::{FrozenMap, FrozenSet, Stored};
//! let set: FrozenSet<u32, Stored> = [3_u32, 1, 2].into_iter().collect();
//! assert!(set.contains(&2));
//! let map: FrozenMap<u32, &str> = [(1, "a"), (2, "b")].into_iter().collect();
//! assert_eq!(map.get(&1), Some(&"a"));
//! # }
//! ```
//!
//! Negative check: `frost::__private` is unreachable from the facade (`E0433`):
//! ```compile_fail,E0433
//! let _ = frost::__private::frozen_new;
//! ```
//!
//! Negative check: `frost::profile::__private` is unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = frost::profile::__private::sealed::SetProfile;
//! ```
//!
//! Negative check: `frost::profile::sealed` is unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = frost::profile::sealed::SetProfile;
//! ```
//!
//! Negative check: downstream custom marker cannot forge `SetProfile` (`E0277`):
//! ```compile_fail,E0277
//! use frost::profile::SetProfile;
//! struct LocalKey;
//! struct LocalProfileMarker;
//! impl SetProfile<LocalKey> for LocalProfileMarker {
//!     type Frozen = ();
//! }
//! ```
//!
//! Negative check: `MutableSet<u32, Encoded>` fails with `E0277` naming fallible freeze plans:
//! ```compile_fail,E0277
//! # #[cfg(all(feature = "alloc", feature = "int-set"))]
//! # {
//! use frost::profile::{Encoded, MutableSet};
//! let _: Option<MutableSet<u32, Encoded>> = None;
//! # }
//! # #[cfg(not(all(feature = "alloc", feature = "int-set")))]
//! # {
//! #   use frost::profile::SetProfile;
//! #   struct LocalKey;
//! #   struct LocalProfileMarker;
//! #   impl SetProfile<LocalKey> for LocalProfileMarker {
//! #       type Frozen = ();
//! #   }
//! # }
//! ```
//!
//! Negative check: `MutableMap<u32, String, Encoded>` fails with `E0277`:
//! ```compile_fail,E0277
//! # #[cfg(all(feature = "alloc", feature = "int-set"))]
//! # {
//! use frost::profile::{Encoded, MutableMap};
//! let _: Option<MutableMap<u32, String, Encoded>> = None;
//! # }
//! # #[cfg(not(all(feature = "alloc", feature = "int-set")))]
//! # {
//! #   use frost::profile::SetProfile;
//! #   struct LocalKey;
//! #   struct LocalProfileMarker;
//! #   impl SetProfile<LocalKey> for LocalProfileMarker {
//! #       type Frozen = ();
//! #   }
//! # }
//! ```
//!
//! Negative check: `FrozenList<u8, Hashed>` fails with `E0277` naming `Inline`:
//! ```compile_fail,E0277
//! # #[cfg(feature = "std")]
//! # {
//! use frost::profile::{FrozenList, Hashed};
//! let _: Option<FrozenList<u8, Hashed>> = None;
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   use frost::profile::SetProfile;
//! #   struct LocalKey;
//! #   struct LocalProfileMarker;
//! #   impl SetProfile<LocalKey> for LocalProfileMarker {
//! #       type Frozen = ();
//! #   }
//! # }
//! ```
//!
//! Negative check: `Hashed` is unavailable under `alloc`-only (`E0432`):
//! ```compile_fail,E0432
//! # #[cfg(all(feature = "alloc", not(feature = "std")))]
//! # {
//! use frost::profile::Hashed;
//! # }
//! # #[cfg(not(all(feature = "alloc", not(feature = "std"))))]
//! # {
//! #   use frost::__private;
//! # }
//! ```
//!
//! Negative check: bimap internal side protocol stays private (`E0603`):
//! ```compile_fail,E0603
//! # #[cfg(feature = "alloc")]
//! # {
//! use frost::family::BimapSideBuild;
//! # }
//! # #[cfg(not(feature = "alloc"))]
//! # {
//! #   mod m { struct Hidden; }
//! #   let _ = m::Hidden;
//! # }
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![forbid(unexpected_cfgs)]

#[cfg(any(feature = "alloc", feature = "int-set", feature = "interval"))]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

/// Local key type with no `IntKey` implementation, used in forgery and orphan probes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalKey(pub u64);

/// Local marker type proving downstream crates cannot forge sealed profile traits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalProfileMarker;

/// Local hasher stand-in used to test `Hashed<LocalHasher>` forgery rejection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalHasher;

/// Integer key with a non-Send marker, used to test encoded key ownership.
#[cfg(feature = "int-set")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct NonSendCopy(pub u32, pub core::marker::PhantomData<*const ()>);

#[cfg(feature = "int-set")]
impl frost::domain::Domain for NonSendCopy {}

#[cfg(feature = "int-set")]
impl frost::domain::WordCodec for NonSendCopy {
    type Word = u32;
    fn encode(&self) -> u32 {
        self.0
    }
    fn decode(word: &u32) -> Option<Self> {
        Some(Self(*word, core::marker::PhantomData))
    }
}

/// Local integer-coded key implementing `WordCodec<Word = u64> + Copy` (so
/// `Encoded: SetProfile<LocalIntKey>` holds, isolating `MutableSetProfile` seal
/// enforcement from the `SetProfile` supertrait).
#[cfg(feature = "int-set")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalIntKey(pub u64);

#[cfg(feature = "int-set")]
frost::domain::newtype_codec!(LocalIntKey(u64));

/// Unbounded holder verifying `Stored`-defaulted aliases need no key bounds.
#[cfg(feature = "alloc")]
pub struct UnboundedSetHolder<K>(pub frost::profile::FrozenSet<K>);

/// Unbounded holder covering all seven `Stored`-defaulted frozen family aliases.
#[cfg(feature = "alloc")]
pub struct UnboundedStoredFamilyHolder<K, V, T> {
    pub set: frost::profile::FrozenSet<K>,
    pub map: frost::profile::FrozenMap<K, V>,
    pub bag: frost::profile::FrozenBag<K>,
    pub multimap: frost::profile::FrozenMultimap<K, V>,
    pub set_multimap: frost::profile::FrozenSetMultimap<K, V>,
    pub bimap: frost::profile::FrozenBimap<K, V>,
    pub list: frost::profile::FrozenList<T>,
}

/// Unbounded holder verifying `Hashed<S>` needs no key or hasher bounds.
#[cfg(feature = "std")]
pub struct UnboundedHashHolder<K, S>(pub frost::profile::FrozenSet<K, frost::profile::Hashed<S>>);

#[cfg(test)]
mod tests {
    #[test]
    fn core_facade_public_siblings_compile() {
        use frost::bimap::SidePlanError;
        use frost::plan::Retain;
        let _plan = Retain;
        let _err = SidePlanError::Capacity;
        assert_eq!(_err, SidePlanError::Capacity);
    }

    #[cfg(feature = "alloc")]
    #[test]
    fn alloc_profile_siblings_and_covariance_compile() {
        use alloc::string::ToString;
        use alloc::vec;
        use core::any::TypeId;
        use frost::family::{FrozenOrderedMap, FrozenOrderedSet, FrozenVec};
        use frost::prelude::*;
        use frost::profile::{AdaptiveOrderedProfile, Inline, Stored};

        // Public sibling controls paired with E0433/E0603 privacy probes.
        let set: FrozenSet<u32> = [3_u32, 1, 2, 1].into_iter().collect();
        assert_eq!(
            TypeId::of::<FrozenSet<u32>>(),
            TypeId::of::<FrozenOrderedSet<u32>>()
        );
        assert_eq!(
            TypeId::of::<FrozenSet<u32, Stored>>(),
            TypeId::of::<FrozenOrderedSet<u32>>()
        );
        assert!(set.contains(&2));
        let held = super::UnboundedSetHolder(set);
        assert_eq!(held.0.len(), 3);

        let mut map = MutableMap::<alloc::string::String, u32>::new();
        map.insert("alpha".to_string(), 7);
        let frozen_map: FrozenMap<alloc::string::String, u32> = map.freeze();
        assert_eq!(
            TypeId::of::<FrozenMap<alloc::string::String, u32>>(),
            TypeId::of::<FrozenOrderedMap<alloc::string::String, u32>>()
        );
        assert_eq!(
            TypeId::of::<FrozenMap<alloc::string::String, u32, AdaptiveOrderedProfile>>(),
            TypeId::of::<FrozenOrderedMap<alloc::string::String, u32>>()
        );
        assert_eq!(frozen_map.get("alpha"), Some(&7));

        let list: FrozenList<u8> = FrozenVec::from(vec![1_u8, 2]);
        assert_eq!(&*list, &[1, 2]);
        let inline: FrozenList<u8, Inline<4>> = vec![9_u8].freeze_with(Inline::<4>);
        assert_eq!(inline.as_slice(), &[9]);

        // Public bimap sibling control (paired with E0603 side-protocol privacy probes).
        let bimap: frost::profile::FrozenBimap<u32, &str> =
            <frost::profile::FrozenBimap<u32, &str>>::try_from_pairs(vec![(1_u32, "one")]).unwrap();
        assert_eq!(bimap.get_by_left(&1), Some(&"one"));

        // Covariance across concrete `Stored` profiles.
        fn shorten_set<'a>(s: FrozenSet<&'static str>) -> FrozenSet<&'a str> {
            s
        }
        fn shorten_map<'a>(
            m: FrozenMap<&'static str, &'static str>,
        ) -> FrozenMap<&'a str, &'a str> {
            m
        }
        let local = "absent".to_string();
        let short_set = shorten_set(["present"].into_iter().collect());
        assert!(short_set.contains("present"));
        assert!(!short_set.contains(local.as_str()));
        let short_map = shorten_map([("k", "v")].into_iter().collect());
        assert_eq!(short_map.get("k"), Some(&"v"));
        assert_eq!(short_map.get(local.as_str()), None);

        // CR-DEP-1 inference, `Into` / `freeze_with`, thaw partners, and all 7 Stored aliases.
        let via_into: FrozenSet<u32> = alloc::collections::BTreeSet::from([3_u32, 1, 2]).into();
        let thawed_set: MutableSet<u32> = held.0.thaw();
        let via_freeze_with: FrozenSet<u32> = thawed_set.freeze_with(Compact);
        assert_eq!(via_into, via_freeze_with);

        let map_via_into: FrozenMap<alloc::string::String, u32> =
            alloc::collections::BTreeMap::from([("alpha".to_string(), 7_u32)]).into();
        let thawed_map: MutableMap<alloc::string::String, u32> = frozen_map.thaw();
        let map_via_freeze_with: FrozenMap<alloc::string::String, u32> =
            thawed_map.freeze_with(Compact);
        assert_eq!(map_via_into, map_via_freeze_with);

        let all_families = super::UnboundedStoredFamilyHolder {
            set: via_freeze_with,
            map: [(1_u32, "a")].into_iter().collect(),
            bag: [1_u32, 1, 2].into_iter().collect(),
            multimap: [(1_u32, "b"), (1, "a")].into_iter().collect(),
            set_multimap: [(1_u32, "b"), (1, "a"), (1, "b")].into_iter().collect(),
            bimap: <frost::profile::FrozenBimap<u32, &str>>::try_from_pairs(vec![(1_u32, "a")])
                .unwrap(),
            list,
        };
        assert_eq!(all_families.bag.count(&1), 2);
        assert_eq!(all_families.multimap.get_values(&1), &["b", "a"]);
        assert_eq!(all_families.set_multimap.get_values(&1), &["a", "b"]);
        assert_eq!(all_families.bimap.get_by_right("a"), Some(&1));
        assert_eq!(&*all_families.list, &[1, 2]);

        #[cfg(feature = "jiff-0_2")]
        {
            use frost::backend::jiff::Timestamp;
            assert_eq!(
                TypeId::of::<FrozenSet<Timestamp>>(),
                TypeId::of::<FrozenOrderedSet<Timestamp>>()
            );
            let ts_set: FrozenSet<Timestamp> = [Timestamp::UNIX_EPOCH].into_iter().collect();
            assert!(ts_set.contains(&Timestamp::UNIX_EPOCH));
        }

        #[cfg(feature = "time-0_3")]
        {
            use frost::backend::time::OffsetDateTime;
            assert_eq!(
                TypeId::of::<FrozenSet<OffsetDateTime>>(),
                TypeId::of::<FrozenOrderedSet<OffsetDateTime>>()
            );
            let dt_set: FrozenSet<OffsetDateTime> =
                [OffsetDateTime::UNIX_EPOCH].into_iter().collect();
            assert!(dt_set.contains(&OffsetDateTime::UNIX_EPOCH));
        }

        #[cfg(feature = "serde-1")]
        {
            fn assert_serializable<S: frost::backend::serde::Serialize>(_: &S) {}
            assert_serializable(&all_families.set);
            assert_serializable(&map_via_freeze_with);
        }

        #[cfg(feature = "int-set")]
        assert_eq!(
            TypeId::of::<FrozenSet<u32, frost::profile::Encoded>>(),
            TypeId::of::<frost::integer::FrozenIntSet<u32>>()
        );

        #[cfg(feature = "interval")]
        assert_eq!(
            TypeId::of::<FrozenSet<u32, frost::profile::Intervals>>(),
            TypeId::of::<frost::interval::FrozenIntervalSet<u32>>()
        );
    }

    #[cfg(feature = "std")]
    #[test]
    fn std_hashed_and_concurrent_public_siblings_compile() {
        use core::any::TypeId;
        use frost::family::{FrozenHashMap, FrozenHashSet};
        use frost::prelude::*;
        use frost::profile::{AdaptiveHashProfile, Hashed};
        use std::hash::RandomState;

        assert_eq!(
            TypeId::of::<FrozenSet<u32, Hashed>>(),
            TypeId::of::<FrozenHashSet<u32>>()
        );
        assert_eq!(
            TypeId::of::<FrozenMap<u32, u8, Hashed>>(),
            TypeId::of::<FrozenHashMap<u32, u8>>()
        );
        assert_eq!(
            TypeId::of::<FrozenMap<u32, u8, AdaptiveHashProfile>>(),
            TypeId::of::<frost::adaptive::AdaptiveFrozenHashMap<u32, u8>>()
        );
        let hs: FrozenSet<u32, Hashed> = [10_u32, 20].into_iter().collect();
        let held: super::UnboundedHashHolder<u32, RandomState> = super::UnboundedHashHolder(hs);
        assert!(held.0.contains(&10));

        // Covariance across concrete `Hashed` profiles.
        fn shorten_hashed<'a>(s: FrozenSet<&'static str, Hashed>) -> FrozenSet<&'a str, Hashed> {
            s
        }
        let local = std::string::String::from("nope");
        let hs_str = shorten_hashed(["yes"].into_iter().collect());
        assert!(hs_str.contains("yes"));
        assert!(!hs_str.contains(local.as_str()));

        // Public concurrent module sibling control (paired with concurrent E0433 probes).
        fn _assert_concurrent_trait_visible<T: frost::concurrent::ConcurrentLookup<u32>>() {}
    }

    #[cfg(feature = "int-set")]
    #[test]
    fn isolated_int_set_works_with_or_without_facade_alloc() {
        use frost::integer::FrozenIntSet;
        use frost::profile::{Encoded, SetProfile};

        let concrete: FrozenIntSet<u32> = [5_u32, 1, 3].into_iter().collect();
        assert!(concrete.contains(&3));
        assert!(!concrete.contains(&2));

        // Explicit profile trait projection works even when facade `alloc` is disabled.
        let projected: <Encoded as SetProfile<u32>>::Frozen = [7_u32, 2].into_iter().collect();
        assert!(projected.contains(&7));

        // Positive sibling for `e0277_forge_encoded_mutable_set_profile`:
        // `Encoded` DOES implement `SetProfile<LocalIntKey>`.
        let local_encoded: <Encoded as SetProfile<super::LocalIntKey>>::Frozen =
            [super::LocalIntKey(4), super::LocalIntKey(1)]
                .into_iter()
                .collect();
        assert!(local_encoded.contains(&super::LocalIntKey(4)));
    }

    #[cfg(feature = "int-set")]
    #[test]
    fn encoded_family_projections_work_without_facade_alloc() {
        use alloc::vec;
        use frost::profile::{BagProfile, BimapSideProfile, Encoded, MapProfile, MultimapProfile};

        type Map<V> = <Encoded as MapProfile<u32>>::Frozen<V>;
        type Bag = <Encoded as BagProfile<u32>>::Frozen;
        type Multi<V> = <Encoded as MultimapProfile<u32>>::Frozen<V>;
        type SetMulti<V> = <Encoded as MultimapProfile<u32>>::FrozenSet<V>;
        type Side = <Encoded as BimapSideProfile<u32>>::Side;
        type Bimap = frost::bimap::BimapEngine<Side, Side>;

        let map: Map<u8> = frost::integer::FrozenIntMap::try_from_entries(vec![(1, 7)]).unwrap();
        assert_eq!(map.get(&1), Some(&7));
        let bag: Bag = frost::integer::FrozenIntBag::try_from_counts(vec![(1, 3)]).unwrap();
        assert_eq!(bag.count(&1), 3);
        let multi: Multi<u8> =
            frost::integer::FrozenIntMultimap::try_from_entries(vec![(1, 7), (1, 8)]).unwrap();
        assert_eq!(multi.get_values(&1), &[7, 8]);
        let set_multi: SetMulti<u8> =
            frost::integer::FrozenIntSetMultimap::try_from_entries(vec![(1, 8), (1, 7), (1, 7)])
                .unwrap();
        assert_eq!(set_multi.get_values(&1), &[7, 8]);
        let bimap = Bimap::try_from_pairs(vec![(1, 2)]).unwrap();
        assert_eq!(bimap.decode_by_left(&1), Some(2));

        fn snapshot<T: frost::SnapshotValue>() {}
        fn send<T: Send>() {}
        snapshot::<<Encoded as MapProfile<super::NonSendCopy>>::Frozen<u8>>();
        snapshot::<<Encoded as BagProfile<super::NonSendCopy>>::Frozen>();
        snapshot::<<Encoded as MultimapProfile<super::NonSendCopy>>::Frozen<u8>>();
        snapshot::<<Encoded as MultimapProfile<super::NonSendCopy>>::FrozenSet<u8>>();
        snapshot::<
            frost::bimap::BimapEngine<
                <Encoded as BimapSideProfile<super::NonSendCopy>>::Side,
                <Encoded as BimapSideProfile<u32>>::Side,
            >,
        >();
        fn int_key<T: frost::integer::IntKey>() {}
        int_key::<super::NonSendCopy>();
        send::<Map<u8>>();
        send::<Bag>();
        send::<Bimap>();
        send::<Multi<u8>>();
        send::<SetMulti<u8>>();
    }

    #[cfg(feature = "interval")]
    #[test]
    fn isolated_interval_works_with_or_without_facade_alloc() {
        use alloc::vec;
        use frost::interval::{FrozenIntervalMap, FrozenIntervalSet, Interval};

        let set: FrozenIntervalSet<u32> = FrozenIntervalSet::of(10..=20);
        assert!(set.contains(&15));
        assert!(!set.contains(&21));

        let map: FrozenIntervalMap<u32, &str> = FrozenIntervalMap::try_from_disjoint(vec![
            (Interval::closed(1, 3), "lo"),
            (Interval::closed(10, 12), "hi"),
        ])
        .unwrap();
        assert_eq!(map.get(&2), Some(&"lo"));
        assert_eq!(map.get(&5), None);

        // Public overlap-tree usage, prelude re-exports, and snapshot admission work with interval alone.
        use frost::prelude::*;
        let mut mutable_tree = IntervalTree::<u32, &str>::new();
        mutable_tree
            .try_insert(Interval::closed(1_u32, 3), "lo")
            .unwrap();
        mutable_tree
            .try_insert(Interval::closed(2, 4), "hi")
            .unwrap();
        let tree: FrozenIntervalTree<u32, &str> = mutable_tree.freeze().unwrap();
        assert_eq!(tree.stab(&2).count(), 2);
        fn require_snapshot<T: frost::SnapshotValue>(_: &T) {}
        require_snapshot(&tree);

        // Explicit `Intervals` profile projections work even without facade `alloc`.
        let projected_set: <frost::profile::Intervals as frost::profile::SetProfile<u32>>::Frozen =
            FrozenIntervalSet::of(1..=4);
        assert!(projected_set.contains(&3));
        let projected_map: <frost::profile::Intervals as frost::profile::MapProfile<u32>>::Frozen<
            &str,
        > = map;
        assert_eq!(projected_map.get(&11), Some(&"hi"));

        #[cfg(feature = "alloc")]
        {
            use alloc::string::String;
            use frost::profile::{Intervals, MutableMap, MutableSet};
            let mut mset = MutableSet::<u32, Intervals>::empty();
            mset.insert(4);
            assert!(mset.contains(&4));
            let mut mmap = MutableMap::<u32, String, Intervals>::empty();
            mmap.insert(1..=3, String::from("ok"));
            assert_eq!(mmap.get(&2).map(String::as_str), Some("ok"));
        }
    }
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0277_mutable_interval_tree_snapshot"
))]
pub fn __probe_e0277_mutable_interval_tree_snapshot() {
    fn require_snapshot<T: frost::SnapshotValue>() {}
    require_snapshot::<frost::interval::IntervalTree<u32, ()>>(); //^ TARGET(e0277_mutable_interval_tree_snapshot)
}

// ===========================================================================
#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_encoded_map_not_send"
))]
pub fn __probe_e0277_encoded_map_not_send() {
    fn require_send<T: Send>() {}
    type Subject = <frost::profile::Encoded as frost::profile::MapProfile<NonSendCopy>>::Frozen<u8>;
    require_send::<Subject>(); //^ TARGET(e0277_encoded_map_not_send)
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_encoded_multimap_not_send"
))]
pub fn __probe_e0277_encoded_multimap_not_send() {
    fn require_send<T: Send>() {}
    type Subject =
        <frost::profile::Encoded as frost::profile::MultimapProfile<NonSendCopy>>::Frozen<u8>;
    require_send::<Subject>(); //^ TARGET(e0277_encoded_multimap_not_send)
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_encoded_set_multimap_not_send"
))]
pub fn __probe_e0277_encoded_set_multimap_not_send() {
    fn require_send<T: Send>() {}
    type Subject =
        <frost::profile::Encoded as frost::profile::MultimapProfile<NonSendCopy>>::FrozenSet<u8>;
    require_send::<Subject>(); //^ TARGET(e0277_encoded_set_multimap_not_send)
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_encoded_bag_not_send"
))]
pub fn __probe_e0277_encoded_bag_not_send() {
    fn require_send<T: Send>() {}
    type Subject = <frost::profile::Encoded as frost::profile::BagProfile<NonSendCopy>>::Frozen;
    require_send::<Subject>(); //^ TARGET(e0277_encoded_bag_not_send)
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_encoded_bimap_not_send"
))]
pub fn __probe_e0277_encoded_bimap_not_send() {
    fn require_send<T: Send>() {}
    type Side = <frost::profile::Encoded as frost::profile::BimapSideProfile<NonSendCopy>>::Side;
    type Other = <frost::profile::Encoded as frost::profile::BimapSideProfile<u32>>::Side;
    type Subject = frost::bimap::BimapEngine<Side, Other>;
    require_send::<Subject>(); //^ TARGET(e0277_encoded_bimap_not_send)
}

// Structured Compile-Fail Probes (graded by scripts/check-compile-fail.sh)
// ===========================================================================

// --- 1. Frozen-only `Encoded` mutable rejection (all 5 families, E0277) ----

#[cfg(all(
    feature = "alloc",
    feature = "int-set",
    frost_compile_fail_probe = "e0277_mutable_set_encoded"
))]
pub fn __probe_e0277_mutable_set_encoded() {
    let _: Option<frost::profile::MutableSet<u32, frost::profile::Encoded>> = None; //^ TARGET(e0277_mutable_set_encoded)
}

#[cfg(all(
    feature = "alloc",
    feature = "int-set",
    frost_compile_fail_probe = "e0277_mutable_map_encoded"
))]
pub fn __probe_e0277_mutable_map_encoded() {
    use alloc::string::String;
    use frost::profile::{Encoded, MutableMap};
    let _: Option<MutableMap<u32, String, Encoded>> = None; //^ TARGET(e0277_mutable_map_encoded)
}

#[cfg(all(
    feature = "alloc",
    feature = "int-set",
    frost_compile_fail_probe = "e0277_mutable_bag_encoded"
))]
pub fn __probe_e0277_mutable_bag_encoded() {
    use frost::profile::{Encoded, MutableBag};
    let _: Option<MutableBag<u32, Encoded>> = None; //^ TARGET(e0277_mutable_bag_encoded)
}

#[cfg(all(
    feature = "alloc",
    feature = "int-set",
    frost_compile_fail_probe = "e0277_mutable_multimap_encoded"
))]
pub fn __probe_e0277_mutable_multimap_encoded() {
    use alloc::string::String;
    use frost::profile::{Encoded, MutableMultimap};
    let _: Option<MutableMultimap<u32, String, Encoded>> = None; //^ TARGET(e0277_mutable_multimap_encoded)
}

#[cfg(all(
    feature = "alloc",
    feature = "int-set",
    frost_compile_fail_probe = "e0277_mutable_set_multimap_encoded"
))]
pub fn __probe_e0277_mutable_set_multimap_encoded() {
    use alloc::string::String;
    use frost::profile::{Encoded, MutableSetMultimap};
    let _: Option<MutableSetMultimap<u32, String, Encoded>> = None; //^ TARGET(e0277_mutable_set_multimap_encoded)
}

// --- 2. Facade-only profile seal & upstream marker forgery probes ----------

#[cfg(all(
    feature = "std",
    frost_compile_fail_probe = "e0119_forge_hashed_set_profile"
))]
mod __probe_e0119_forge_hashed_set_profile {
    use super::{LocalHasher, LocalKey};
    impl frost::profile::SetProfile<LocalKey> for frost::profile::Hashed<LocalHasher> {
        //^ TARGET(e0119_forge_hashed_set_profile)
        type Frozen = ();
    }
}

#[cfg(all(
    feature = "alloc",
    frost_compile_fail_probe = "e0119_forge_stored_set_profile"
))]
mod __probe_e0119_forge_stored_set_profile {
    use super::LocalKey;
    impl frost::profile::SetProfile<LocalKey> for frost::profile::Stored {
        //^ TARGET(e0119_forge_stored_set_profile)
        type Frozen = ();
    }
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_forge_encoded_set_profile"
))]
mod __probe_e0277_forge_encoded_set_profile {
    use super::LocalKey;
    impl frost::profile::SetProfile<LocalKey> for frost::profile::Encoded {
        //^ TARGET(e0277_forge_encoded_set_profile)
        type Frozen = ();
    }
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0277_forge_encoded_mutable_set_profile"
))]
mod __probe_e0277_forge_encoded_mutable_set_profile {
    use super::LocalIntKey;
    impl frost::profile::MutableSetProfile<LocalIntKey> for frost::profile::Encoded {
        //^ TARGET(e0277_forge_encoded_mutable_set_profile)
        type Mutable = ();
    }
}

#[cfg(frost_compile_fail_probe = "e0277_forge_local_marker_set_profile")]
mod __probe_e0277_forge_local_marker_set_profile {
    use super::{LocalKey, LocalProfileMarker};
    impl frost::profile::SetProfile<LocalKey> for LocalProfileMarker {
        //^ TARGET(e0277_forge_local_marker_set_profile)
        type Frozen = ();
    }
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0277_forge_intervals_set_profile"
))]
mod __probe_e0277_forge_intervals_set_profile {
    use super::LocalKey;
    impl frost::profile::SetProfile<LocalKey> for frost::profile::Intervals {
        //^ TARGET(e0277_forge_intervals_set_profile)
        type Frozen = ();
    }
}

// --- 3. Facade privacy probes (`E0433`) ------------------------------------

#[cfg(frost_compile_fail_probe = "e0433_root_private")]
pub fn __probe_e0433_root_private() {
    let _ = frost::__private::frozen_new; //^ TARGET(e0433_root_private)
}

#[cfg(frost_compile_fail_probe = "e0433_profile_private")]
pub fn __probe_e0433_profile_private() {
    let _ = frost::profile::__private::sealed::SetProfile; //^ TARGET(e0433_profile_private)
}

#[cfg(frost_compile_fail_probe = "e0433_profile_sealed")]
pub fn __probe_e0433_profile_sealed() {
    let _ = frost::profile::sealed::SetProfile; //^ TARGET(e0433_profile_sealed)
}

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0433_family_private"))]
pub fn __probe_e0433_family_private() {
    let _ = frost::family::__private::sealed::SetProfile; //^ TARGET(e0433_family_private)
}

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0433_family_sealed"))]
pub fn __probe_e0433_family_sealed() {
    let _ = frost::family::sealed::SetProfile; //^ TARGET(e0433_family_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_bimap_private")]
pub fn __probe_e0433_bimap_private() {
    let _ = frost::bimap::__private::sealed::BimapSideBuild; //^ TARGET(e0433_bimap_private)
}

#[cfg(frost_compile_fail_probe = "e0433_bimap_sealed")]
pub fn __probe_e0433_bimap_sealed() {
    let _ = frost::bimap::sealed::BimapSideBuild; //^ TARGET(e0433_bimap_sealed)
}

#[cfg(all(feature = "std", frost_compile_fail_probe = "e0433_concurrent_private"))]
pub fn __probe_e0433_concurrent_private() {
    let _ = frost::concurrent::__private::sealed::SnapshotValue; //^ TARGET(e0433_concurrent_private)
}

#[cfg(all(feature = "std", frost_compile_fail_probe = "e0433_concurrent_sealed"))]
pub fn __probe_e0433_concurrent_sealed() {
    let _ = frost::concurrent::sealed::SnapshotValue; //^ TARGET(e0433_concurrent_sealed)
}

#[cfg(all(
    feature = "int-set",
    frost_compile_fail_probe = "e0433_integer_private"
))]
pub fn __probe_e0433_integer_private() {
    let _ = frost::integer::__private::sealed::SetProfile; //^ TARGET(e0433_integer_private)
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0433_interval_private"
))]
pub fn __probe_e0433_interval_private() {
    let _ = frost::interval::__private::sealed::SetProfile; //^ TARGET(e0433_interval_private)
}

// --- 4. Bimap internal side-protocol privacy probes (`E0603`) --------------

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0603_bimap_side_build"))]
pub fn __probe_e0603_bimap_side_build<S: frost::family::BimapSideBuild<u32>>() {} //^ TARGET(e0603_bimap_side_build)

#[cfg(all(
    feature = "alloc",
    frost_compile_fail_probe = "e0603_borrowed_bimap_side"
))]
pub fn __probe_e0603_borrowed_bimap_side<S: frost::family::BorrowedBimapSide<u32>>() {} //^ TARGET(e0603_borrowed_bimap_side)

// --- 5. Feature gating & capability mismatches -----------------------------

#[cfg(all(
    feature = "alloc",
    not(feature = "std"),
    frost_compile_fail_probe = "e0432_hashed_alloc_only"
))]
pub fn __probe_e0432_hashed_alloc_only() {
    use frost::profile::Hashed; //^ TARGET(e0432_hashed_alloc_only)
    let _ = core::any::type_name::<Hashed>();
}

#[cfg(all(
    not(feature = "alloc"),
    any(feature = "int-set", feature = "interval"),
    frost_compile_fail_probe = "e0432_stored_alias_without_alloc"
))]
pub fn __probe_e0432_stored_alias_without_alloc() {
    use frost::profile::FrozenSet; //^ TARGET(e0432_stored_alias_without_alloc)
    let _ = core::any::type_name::<FrozenSet<u32>>();
}

#[cfg(all(feature = "std", frost_compile_fail_probe = "e0277_hashed_frozen_list"))]
pub fn __probe_e0277_hashed_frozen_list() {
    let _: Option<frost::profile::FrozenList<u8, frost::profile::Hashed>> = None; //^ TARGET(e0277_hashed_frozen_list)
}

#[cfg(all(
    feature = "alloc",
    feature = "interval",
    frost_compile_fail_probe = "e0277_intervals_bag"
))]
pub fn __probe_e0277_intervals_bag() {
    let _: Option<frost::profile::FrozenBag<u32, frost::profile::Intervals>> = None; //^ TARGET(e0277_intervals_bag)
}

#[cfg(all(
    feature = "alloc",
    feature = "interval",
    frost_compile_fail_probe = "e0277_intervals_multimap"
))]
pub fn __probe_e0277_intervals_multimap() {
    use alloc::string::String;
    let _: Option<frost::profile::FrozenMultimap<u32, String, frost::profile::Intervals>> = None; //^ TARGET(e0277_intervals_multimap)
}

#[cfg(all(
    feature = "alloc",
    feature = "interval",
    frost_compile_fail_probe = "e0277_intervals_set_multimap"
))]
pub fn __probe_e0277_intervals_set_multimap() {
    use alloc::string::String;
    let _: Option<frost::profile::FrozenSetMultimap<u32, String, frost::profile::Intervals>> = None; //^ TARGET(e0277_intervals_set_multimap)
}

#[cfg(all(
    feature = "alloc",
    feature = "interval",
    frost_compile_fail_probe = "e0277_intervals_bimap"
))]
pub fn __probe_e0277_intervals_bimap() {
    use frost::profile::{FrozenBimap, Intervals, Stored};
    let _: Option<FrozenBimap<u32, u32, Intervals, Stored>> = None; //^ TARGET(e0277_intervals_bimap)
}

// --- 6. Split-workspace RFC 2451 orphan negative controls (`E0117`/`E0210`) -

#[cfg(all(
    feature = "alloc",
    frost_compile_fail_probe = "e0117_orphan_foreign_profile"
))]
mod __probe_e0117_orphan_foreign_profile {
    impl frost::read::Len for frost::profile::Stored {
        //^ TARGET(e0117_orphan_foreign_profile)
        fn len(&self) -> usize {
            0
        }
    }
}

#[cfg(frost_compile_fail_probe = "e0210_orphan_uncovered_param")]
mod __probe_e0210_orphan_uncovered_param {
    use super::LocalKey;
    impl<P> frost::profile::SetProfile<LocalKey> for P {
        //^ TARGET(e0210_orphan_uncovered_param)
        type Frozen = ();
    }
}
