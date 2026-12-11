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
//! # Facade privacy matrix
//!
//! A probe names `__private` and `sealed` below the facade root and below
//! every public facade module. The table maps each activated package to the
//! facade paths that re-export it. `domain-downstream` owns the `domain` and
//! `region` rows.
//!
//! | Package | Facade paths probed here |
//! | --- | --- |
//! | `frost-collections` | `frost`, `frost::prelude`, `frost::backend` |
//! | `frost-core` | `frost::{read, write, plan, profile, bimap, iter}`, `frost::adapters::serde` |
//! | `frost-stored` | `frost::{family, mutable, adaptive, iter}` |
//! | `frost-buf` | `frost::adaptive` (its only consumer), no `frost::buf`, no `frost_buf` crate name |
//! | `frost-adapters` | `frost::adapters`, `frost::backend` |
//! | `frost-integer` | `frost::integer` |
//! | `frost-interval` | `frost::interval` and its `region`, `profile`, `overlap_tree`, `kernel`, `tree` modules |
//! | `frost-concurrent` | `frost::concurrent` |
//!
//! A path with no such module fails with `E0433`. A path that reaches a
//! private import or a crate-private module fails with `E0603`. The internal
//! package names are not linked into a facade-only crate, so
//! `frost_core::__private` also fails with `E0433`.
//!
//! # Snapshot admission
//!
//! With `arc-swap-1`, `SnapshotStore<F>` rejects with `E0277`: `RawIntervalMap`,
//! mutable collections, live concurrent maps, wrappers that hold one of those,
//! and a local type. A facade-only crate cannot implement `SnapshotValue`,
//! `SnapshotBimapSide` or `Eligible` for a local type. The sibling tests publish
//! the frozen form of each rejected type under the same features.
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
//! Negative check: `frost::sealed` is unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = frost::sealed::SnapshotValue;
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
//! Negative check: a downstream type cannot forge `SnapshotValue` (`E0277`):
//! ```compile_fail,E0277
//! struct LocalSnapshot;
//! impl frost::SnapshotValue for LocalSnapshot {}
//! ```
//!
//! Negative check: `SnapshotStore` rejects a mutable collection (`E0277`):
//! ```compile_fail,E0277
//! # #[cfg(feature = "arc-swap-1")]
//! # {
//! use frost::concurrent::SnapshotStore;
//! use frost::profile::MutableSet;
//! let _store = SnapshotStore::new(MutableSet::<u32>::new());
//! # }
//! # #[cfg(not(feature = "arc-swap-1"))]
//! # {
//! #   struct LocalSnapshot;
//! #   impl frost::SnapshotValue for LocalSnapshot {}
//! # }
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

/// Local value with no snapshot seal, used in snapshot forgery probes. It is a
/// valid element of a frozen collection, which is its publishing sibling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalSnapshot(pub u32);

/// Local wrapper that holds a mutable collection. `SnapshotStore` rejects it;
/// its publishing sibling is the frozen form of the field.
#[cfg(feature = "alloc")]
pub struct LocalMutableWrapper(pub frost::profile::MutableSet<u32>);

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

        // The public siblings of the facade privacy matrix and of the
        // `SnapshotStore` admission probes. Each one runs under the feature
        // set that schedules its negative probes.
        ungated_facade_module_public_siblings_compile();
        #[cfg(feature = "alloc")]
        alloc_facade_module_public_siblings_compile();
        #[cfg(feature = "arrayvec-0_7")]
        adapter_and_backend_public_siblings_compile();
        #[cfg(feature = "serde-1")]
        serde_adapter_public_sibling_compiles();
        #[cfg(feature = "interval")]
        interval_module_public_siblings_compile();
        #[cfg(feature = "arc-swap-1")]
        snapshot_store_publishes_the_frozen_siblings();
        #[cfg(all(feature = "arc-swap-1", feature = "interval"))]
        snapshot_store_publishes_the_frozen_interval_siblings();
        #[cfg(all(
            feature = "arc-swap-1",
            feature = "dashmap-6",
            feature = "scc-3",
            feature = "crossbeam-skiplist-0_1"
        ))]
        live_backends_serve_lookups_and_publish_frozen_copies();
    }

    /// Public siblings of the `__private` and `sealed` probes on the facade
    /// modules that exist in every feature set: root, `read`, `write`, `plan`,
    /// `iter`, `profile`, `bimap` and `prelude`.
    fn ungated_facade_module_public_siblings_compile() {
        fn _root<T: frost::SnapshotValue + frost::Eligible>() {}
        fn _read<T: frost::read::Len>() {}
        fn _write<T: frost::write::Push>() {}
        fn _profile<K, P: frost::profile::SetProfile<K>>() {}
        fn _prelude<T: frost::prelude::Len>() {}
        let _plan: frost::plan::Shrink = frost::plan::Shrink;
        let rejected: Option<frost::write::PushRejected<u8, ()>> = None;
        assert!(rejected.is_none());
        let keys: Option<frost::iter::Keys<core::slice::Iter<'_, (u8, u8)>>> = None;
        assert!(keys.is_none());
        let side_error: Option<frost::bimap::BimapError> = None;
        assert!(side_error.is_none());
        // A local value is a valid element; it is not a snapshot by itself.
        assert_eq!(super::LocalSnapshot(7), super::LocalSnapshot(7));
    }

    /// Public siblings of the `frost::{adaptive, mutable, family}` probes.
    /// `frost::adaptive` is the only facade path to `frost-buf` storage.
    #[cfg(feature = "alloc")]
    fn alloc_facade_module_public_siblings_compile() {
        use frost::adaptive::{InlineFrozenVec, InlineVec};
        use frost::mutable::MutableVec;

        let inline: InlineVec<u8, 2> = [1_u8, 2].into_iter().collect();
        let frozen: InlineFrozenVec<u8, 2> = inline.freeze();
        assert!(frozen.is_inline());
        assert_eq!(frozen.as_slice(), &[1, 2]);

        let mut list = MutableVec::<u8>::new();
        list.push(4);
        let sealed_list: frost::family::FrozenVec<u8> = list.freeze();
        assert_eq!(&*sealed_list, &[4]);

        let wrapper = super::LocalMutableWrapper([2_u32, 1].into_iter().collect());
        assert!(wrapper.0.contains(&1));
    }

    /// Public siblings of the `frost::{adapters, backend}` probes.
    #[cfg(feature = "arrayvec-0_7")]
    fn adapter_and_backend_public_siblings_compile() {
        use frost::adapters::{Adapter, ArrayVecAdapter};
        use frost::backend::arrayvec::ArrayVec;
        use frost::write::TryPush;

        let mut adapter: ArrayVecAdapter<u8, 2> = Adapter::from(ArrayVec::<u8, 2>::new());
        assert!(adapter.try_push(1).is_ok());
        assert!(adapter.try_push(2).is_ok());
        assert!(adapter.try_push(3).is_err());
        assert_eq!(adapter.into_inner().as_slice(), &[1, 2]);
    }

    /// Public sibling of the `frost::adapters::serde::sealed` probe.
    #[cfg(feature = "serde-1")]
    fn serde_adapter_public_sibling_compiles() {
        fn _strict<T: frost::adapters::serde::StrictEntries>() {}
        fn _canonical<'de, C: frost::adapters::serde::sorted_unique::Canonical<'de>>() {}
    }

    /// Public siblings of the `frost::interval` module probes: each module with
    /// a private `sealed` import or a crate-private sibling has a public name.
    #[cfg(feature = "interval")]
    fn interval_module_public_siblings_compile() {
        use frost::interval::overlap_tree::FrozenIntervalTree;
        use frost::interval::profile::Intervals;
        use frost::interval::region::Universe;

        fn snapshot<T: frost::SnapshotValue>() {}
        snapshot::<FrozenIntervalTree<u32, u8>>();
        snapshot::<Universe<u32>>();
        let _marker = Intervals;
    }

    /// Publishing siblings of the `SnapshotStore` rejection probes that need
    /// `arc-swap-1` alone: the frozen form of every rejected type publishes.
    #[cfg(feature = "arc-swap-1")]
    fn snapshot_store_publishes_the_frozen_siblings() {
        use frost::concurrent::{SnapshotStore, SnapshotValue};
        use frost::profile::{FrozenMap, FrozenSet, MutableMap, MutableSet};
        use frost::region::ProductRegion;

        fn admit<T: SnapshotValue>() {}

        // `MutableSet` and `MutableMap` are rejected; their frozen forms publish.
        let mut set = MutableSet::<u32>::new();
        set.insert(3);
        let sets = SnapshotStore::new(set.freeze());
        assert!(sets.load().contains(&3));
        let mut map = MutableMap::<u32, u8>::new();
        map.insert(1, 9);
        let maps = SnapshotStore::new(map.freeze());
        assert_eq!(maps.load().get(&1), Some(&9));

        // A tuple is rejected; each frozen component publishes on its own.
        let pair: (FrozenSet<u32>, FrozenMap<u32, u8>) = (
            [1_u32].into_iter().collect(),
            [(1_u32, 2_u8)].into_iter().collect(),
        );
        let left = SnapshotStore::new(pair.0);
        let right = SnapshotStore::new(pair.1);
        assert_eq!(left.load().len() + right.load().len(), 2);

        // A local wrapper is rejected; the frozen form of its field publishes.
        let wrapper = super::LocalMutableWrapper([5_u32].into_iter().collect());
        let unwrapped = SnapshotStore::new(wrapper.0.freeze());
        assert!(unwrapped.load().contains(&5));

        // A local value cannot be a snapshot; a frozen collection of it can.
        let local: FrozenSet<super::LocalSnapshot> =
            [super::LocalSnapshot(1)].into_iter().collect();
        let locals = SnapshotStore::new(local);
        assert!(locals.load().contains(&super::LocalSnapshot(1)));

        // `ProductRegion` is a snapshot exactly when both factors are.
        admit::<ProductRegion<FrozenSet<u32>, FrozenSet<u32>>>();
        let no_store: Option<SnapshotStore<ProductRegion<FrozenSet<u32>, FrozenSet<u32>>>> = None;
        assert!(no_store.is_none());

        // The seal traits are public as bounds.
        fn _bimap_side<S: frost::SnapshotBimapSide>() {}
        fn _eligible<B: frost::Eligible>() {}
        admit::<frost::Frozen<alloc::vec::Vec<u8>>>();
    }

    /// Publishing siblings of the interval `SnapshotStore` rejection probes.
    #[cfg(all(feature = "arc-swap-1", feature = "interval"))]
    fn snapshot_store_publishes_the_frozen_interval_siblings() {
        use alloc::vec;
        use frost::concurrent::{SnapshotStore, SnapshotValue};
        use frost::interval::{
            FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree, Interval, IntervalMap,
            IntervalSet, RawIntervalMap,
        };
        use frost::region::{ProductSet, Scoped};

        fn admit<T: SnapshotValue>() {}

        // `IntervalSet` and `IntervalMap` are rejected; their frozen forms publish.
        let mut set = IntervalSet::<u32>::empty();
        set.insert(4);
        let sets = SnapshotStore::new(set.freeze());
        assert!(sets.load().contains(&4));
        let mut map = IntervalMap::<u32, u8>::empty();
        map.insert(1..=3, 7);
        let maps = SnapshotStore::new(map.freeze());
        assert_eq!(maps.load().get(&2), Some(&7));

        // `RawIntervalMap` is rejected; its normalized form publishes.
        let raw = RawIntervalMap::<u32, u8>::from_entries_by(
            vec![
                (Interval::closed(1_u32, 2), 5_u8),
                (Interval::closed(3, 4), 5),
            ],
            |left, right| left == right,
        );
        let normalized: FrozenIntervalMap<u32, u8> = raw.normalize();
        let raws = SnapshotStore::new(normalized);
        assert_eq!(raws.load().get(&4), Some(&5));

        // `IntervalTree` is rejected; `FrozenIntervalTree` publishes.
        let tree =
            FrozenIntervalTree::try_from_entries(vec![(Interval::closed(1_u32, 3), 1_u8)]).unwrap();
        let trees = SnapshotStore::new(tree);
        assert_eq!(trees.load().stab(&2).count(), 1);

        // Recursive wrappers publish exactly when their content is frozen.
        admit::<Scoped<FrozenIntervalSet<u32>, u8>>();
        admit::<ProductSet<u32, FrozenIntervalSet<u32>>>();
        let scoped = SnapshotStore::new(Scoped::<FrozenIntervalSet<u32>, u8>::empty(1));
        assert_eq!(*scoped.load().scope(), 1);
    }

    /// Siblings of the live-backend `SnapshotStore` rejection probes: each live
    /// map works through the live lookup trait, and a frozen copy publishes.
    #[cfg(all(
        feature = "arc-swap-1",
        feature = "dashmap-6",
        feature = "scc-3",
        feature = "crossbeam-skiplist-0_1"
    ))]
    fn live_backends_serve_lookups_and_publish_frozen_copies() {
        use frost::backend::crossbeam_skiplist::SkipMap;
        use frost::backend::dashmap::DashMap;
        use frost::backend::scc;
        use frost::concurrent::{ConcurrentLookup, SnapshotStore};
        use frost::profile::FrozenMap;

        let dash = DashMap::<u32, u8>::new();
        dash.insert(1, 10);
        assert_eq!(ConcurrentLookup::get_cloned(&dash, &1), Some(10));
        let dash_copy: FrozenMap<u32, u8> = dash
            .iter()
            .map(|entry| (*entry.key(), *entry.value()))
            .collect();

        let cells = scc::HashMap::<u32, u8>::new();
        assert!(cells.insert_sync(2, 20).is_ok());
        assert_eq!(ConcurrentLookup::get_cloned(&cells, &2), Some(20));

        let skip = SkipMap::<u32, u8>::new();
        skip.insert(3, 30);
        assert_eq!(ConcurrentLookup::get_cloned(&skip, &3), Some(30));
        let skip_copy: FrozenMap<u32, u8> = skip
            .iter()
            .map(|entry| (*entry.key(), *entry.value()))
            .collect();

        let store = SnapshotStore::new(dash_copy);
        assert_eq!(store.load().get(&1), Some(&10));
        let displaced = store.publish(skip_copy);
        assert_eq!(displaced.get(&1), Some(&10));
        assert_eq!(store.load().get(&3), Some(&30));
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

#[cfg(frost_compile_fail_probe = "e0433_root_sealed")]
pub fn __probe_e0433_root_sealed() {
    let _ = frost::sealed::SnapshotValue; //^ TARGET(e0433_root_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_read_private")]
pub fn __probe_e0433_read_private() {
    let _ = frost::read::__private::set_ops::union::<u8>; //^ TARGET(e0433_read_private)
}

#[cfg(frost_compile_fail_probe = "e0433_read_sealed")]
pub fn __probe_e0433_read_sealed() {
    let _ = frost::read::sealed::Eligible; //^ TARGET(e0433_read_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_write_private")]
pub fn __probe_e0433_write_private() {
    let _ = frost::write::__private::rejected::<u8, ()>; //^ TARGET(e0433_write_private)
}

#[cfg(frost_compile_fail_probe = "e0433_write_sealed")]
pub fn __probe_e0433_write_sealed() {
    let _ = frost::write::sealed::Eligible; //^ TARGET(e0433_write_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_plan_private")]
pub fn __probe_e0433_plan_private() {
    let _ = frost::plan::__private::length_mismatch; //^ TARGET(e0433_plan_private)
}

#[cfg(frost_compile_fail_probe = "e0433_plan_sealed")]
pub fn __probe_e0433_plan_sealed() {
    let _ = frost::plan::sealed::Eligible; //^ TARGET(e0433_plan_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_iter_private")]
pub fn __probe_e0433_iter_private() {
    let _ = frost::iter::__private::set_ops::union::<u8>; //^ TARGET(e0433_iter_private)
}

#[cfg(frost_compile_fail_probe = "e0433_iter_sealed")]
pub fn __probe_e0433_iter_sealed() {
    let _ = frost::iter::sealed::Eligible; //^ TARGET(e0433_iter_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_prelude_private")]
pub fn __probe_e0433_prelude_private() {
    let _ = frost::prelude::__private::frozen_new; //^ TARGET(e0433_prelude_private)
}

#[cfg(frost_compile_fail_probe = "e0433_prelude_sealed")]
pub fn __probe_e0433_prelude_sealed() {
    let _ = frost::prelude::sealed::SnapshotValue; //^ TARGET(e0433_prelude_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_adapters_private")]
pub fn __probe_e0433_adapters_private() {
    let _ = frost::adapters::__private::frozen_backend; //^ TARGET(e0433_adapters_private)
}

#[cfg(frost_compile_fail_probe = "e0433_adapters_sealed")]
pub fn __probe_e0433_adapters_sealed() {
    let _ = frost::adapters::sealed::Eligible; //^ TARGET(e0433_adapters_sealed)
}

#[cfg(frost_compile_fail_probe = "e0433_backend_private")]
pub fn __probe_e0433_backend_private() {
    let _ = frost::backend::__private::frozen_new; //^ TARGET(e0433_backend_private)
}

#[cfg(frost_compile_fail_probe = "e0433_backend_sealed")]
pub fn __probe_e0433_backend_sealed() {
    let _ = frost::backend::sealed::Eligible; //^ TARGET(e0433_backend_sealed)
}

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0433_adaptive_private"))]
pub fn __probe_e0433_adaptive_private() {
    let _ = frost::adaptive::__private::frozen_new; //^ TARGET(e0433_adaptive_private)
}

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0433_adaptive_sealed"))]
pub fn __probe_e0433_adaptive_sealed() {
    let _ = frost::adaptive::sealed::SeqProfile; //^ TARGET(e0433_adaptive_sealed)
}

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0433_mutable_private"))]
pub fn __probe_e0433_mutable_private() {
    let _ = frost::mutable::__private::rejected::<u8, ()>; //^ TARGET(e0433_mutable_private)
}

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0433_mutable_sealed"))]
pub fn __probe_e0433_mutable_sealed() {
    let _ = frost::mutable::sealed::MutableSetProfile; //^ TARGET(e0433_mutable_sealed)
}

#[cfg(all(feature = "int-set", frost_compile_fail_probe = "e0433_integer_sealed"))]
pub fn __probe_e0433_integer_sealed() {
    let _ = frost::integer::sealed::SnapshotValue; //^ TARGET(e0433_integer_sealed)
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0433_interval_sealed"
))]
pub fn __probe_e0433_interval_sealed() {
    let _ = frost::interval::sealed::SnapshotValue; //^ TARGET(e0433_interval_sealed)
}

// `frost-buf` has no facade module, and a facade-only crate does not link the
// internal package names.

#[cfg(frost_compile_fail_probe = "e0433_buf_facade_path")]
pub fn __probe_e0433_buf_facade_path() {
    let _ = frost::buf::InlineBuf::<u8, 4>::new; //^ TARGET(e0433_buf_facade_path)
}

#[cfg(frost_compile_fail_probe = "e0433_buf_crate_unlinked")]
pub fn __probe_e0433_buf_crate_unlinked() {
    let _ = frost_buf::InlineBuf::<u8, 4>::new; //^ TARGET(e0433_buf_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_core_crate_unlinked")]
mod __probe_e0433_core_crate_unlinked {
    use super::LocalSnapshot;
    impl frost_core::__private::sealed::SnapshotValue for LocalSnapshot {} //^ TARGET(e0433_core_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_domain_crate_unlinked")]
pub fn __probe_e0433_domain_crate_unlinked() {
    let _ = core::any::type_name::<frost_domain::__private::True>(); //^ TARGET(e0433_domain_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_stored_crate_unlinked")]
pub fn __probe_e0433_stored_crate_unlinked() {
    let _ = core::any::type_name::<frost_stored::profile::Stored>(); //^ TARGET(e0433_stored_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_adapters_crate_unlinked")]
pub fn __probe_e0433_adapters_crate_unlinked() {
    let _ = core::any::type_name::<frost_adapters::Adapter<()>>(); //^ TARGET(e0433_adapters_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_integer_crate_unlinked")]
pub fn __probe_e0433_integer_crate_unlinked() {
    let _ = frost_integer::__private::frozen_new; //^ TARGET(e0433_integer_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_interval_crate_unlinked")]
pub fn __probe_e0433_interval_crate_unlinked() {
    let _ = core::any::type_name::<frost_interval::IntervalSet<u32>>(); //^ TARGET(e0433_interval_crate_unlinked)
}

#[cfg(frost_compile_fail_probe = "e0433_concurrent_crate_unlinked")]
pub fn __probe_e0433_concurrent_crate_unlinked() {
    let _ = core::any::type_name::<frost_concurrent::SnapshotStore<()>>(); //^ TARGET(e0433_concurrent_crate_unlinked)
}

// --- 4. Bimap internal side-protocol privacy probes (`E0603`) --------------

#[cfg(all(feature = "alloc", frost_compile_fail_probe = "e0603_bimap_side_build"))]
pub fn __probe_e0603_bimap_side_build<S: frost::family::BimapSideBuild<u32>>() {} //^ TARGET(e0603_bimap_side_build)

#[cfg(all(
    feature = "alloc",
    frost_compile_fail_probe = "e0603_borrowed_bimap_side"
))]
pub fn __probe_e0603_borrowed_bimap_side<S: frost::family::BorrowedBimapSide<u32>>() {} //^ TARGET(e0603_borrowed_bimap_side)

// --- 4b. Private `sealed` imports and crate-private modules (`E0603`) -------
//
// These facade modules are re-exported whole. Each holds a private import of
// the workspace seal module, or is a crate-private sibling of a public module.

#[cfg(all(
    feature = "serde-1",
    frost_compile_fail_probe = "e0603_adapters_serde_sealed"
))]
pub fn __probe_e0603_adapters_serde_sealed() {
    use frost::adapters::serde::sealed::StrictEntries as _; //^ TARGET(e0603_adapters_serde_sealed)
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0603_interval_region_sealed"
))]
pub fn __probe_e0603_interval_region_sealed() {
    use frost::interval::region::sealed::SnapshotValue as _; //^ TARGET(e0603_interval_region_sealed)
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0603_interval_profile_sealed"
))]
pub fn __probe_e0603_interval_profile_sealed() {
    use frost::interval::profile::sealed::SetProfile as _; //^ TARGET(e0603_interval_profile_sealed)
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0603_interval_overlap_tree_sealed"
))]
pub fn __probe_e0603_interval_overlap_tree_sealed() {
    use frost::interval::overlap_tree::sealed::SnapshotValue as _; //^ TARGET(e0603_interval_overlap_tree_sealed)
}

#[cfg(all(
    feature = "interval",
    frost_compile_fail_probe = "e0432_interval_kernel"
))]
pub fn __probe_e0432_interval_kernel() {
    use frost::interval::kernel as _; //^ TARGET(e0432_interval_kernel)
}

#[cfg(all(feature = "interval", frost_compile_fail_probe = "e0432_interval_tree"))]
pub fn __probe_e0432_interval_tree() {
    use frost::interval::tree as _; //^ TARGET(e0432_interval_tree)
}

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

// --- 7. `SnapshotStore` admission rejections (`E0277`) ----------------------
//
// Each probe names `SnapshotStore<F>` for one rejected `F`. The struct bound
// `F: SnapshotValue` fails on the marked line.

#[cfg(all(
    feature = "arc-swap-1",
    feature = "interval",
    frost_compile_fail_probe = "e0277_snapshot_store_raw_interval_map"
))]
pub fn __probe_e0277_snapshot_store_raw_interval_map() {
    use frost::concurrent::SnapshotStore;
    use frost::interval::RawIntervalMap;
    let _: Option<SnapshotStore<RawIntervalMap<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_raw_interval_map)
}

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_snapshot_store_mutable_set"
))]
pub fn __probe_e0277_snapshot_store_mutable_set() {
    use frost::concurrent::SnapshotStore;
    use frost::profile::MutableSet;
    let _: Option<SnapshotStore<MutableSet<u32>>> = None; //^ TARGET(e0277_snapshot_store_mutable_set)
}

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_snapshot_store_mutable_map"
))]
pub fn __probe_e0277_snapshot_store_mutable_map() {
    use frost::concurrent::SnapshotStore;
    use frost::profile::MutableMap;
    let _: Option<SnapshotStore<MutableMap<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_mutable_map)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "interval",
    frost_compile_fail_probe = "e0277_snapshot_store_interval_set"
))]
pub fn __probe_e0277_snapshot_store_interval_set() {
    use frost::concurrent::SnapshotStore;
    use frost::interval::IntervalSet;
    let _: Option<SnapshotStore<IntervalSet<u32>>> = None; //^ TARGET(e0277_snapshot_store_interval_set)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "interval",
    frost_compile_fail_probe = "e0277_snapshot_store_interval_map"
))]
pub fn __probe_e0277_snapshot_store_interval_map() {
    use frost::concurrent::SnapshotStore;
    use frost::interval::IntervalMap;
    let _: Option<SnapshotStore<IntervalMap<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_interval_map)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "interval",
    frost_compile_fail_probe = "e0277_snapshot_store_interval_tree"
))]
pub fn __probe_e0277_snapshot_store_interval_tree() {
    use frost::concurrent::SnapshotStore;
    use frost::interval::IntervalTree;
    let _: Option<SnapshotStore<IntervalTree<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_interval_tree)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "dashmap-6",
    frost_compile_fail_probe = "e0277_snapshot_store_dashmap"
))]
pub fn __probe_e0277_snapshot_store_dashmap() {
    use frost::backend::dashmap::DashMap;
    use frost::concurrent::SnapshotStore;
    let _: Option<SnapshotStore<DashMap<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_dashmap)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "scc-3",
    frost_compile_fail_probe = "e0277_snapshot_store_scc_hash_map"
))]
pub fn __probe_e0277_snapshot_store_scc_hash_map() {
    use frost::backend::scc::HashMap;
    use frost::concurrent::SnapshotStore;
    let _: Option<SnapshotStore<HashMap<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_scc_hash_map)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "crossbeam-skiplist-0_1",
    frost_compile_fail_probe = "e0277_snapshot_store_skip_map"
))]
pub fn __probe_e0277_snapshot_store_skip_map() {
    use frost::backend::crossbeam_skiplist::SkipMap;
    use frost::concurrent::SnapshotStore;
    let _: Option<SnapshotStore<SkipMap<u32, u8>>> = None; //^ TARGET(e0277_snapshot_store_skip_map)
}

// A live map sealed in `Frozen<B>` is not a snapshot: `DashMap` is not an
// audited `Eligible` backend.
#[cfg(all(
    feature = "arc-swap-1",
    feature = "dashmap-6",
    frost_compile_fail_probe = "e0277_snapshot_store_frozen_dashmap"
))]
pub fn __probe_e0277_snapshot_store_frozen_dashmap() {
    use frost::backend::dashmap::DashMap;
    use frost::concurrent::SnapshotStore;
    let _: Option<SnapshotStore<frost::Frozen<DashMap<u32, u8>>>> = None; //^ TARGET(e0277_snapshot_store_frozen_dashmap)
}

// Wrappers: a tuple, a local struct, and the three recursive library wrappers
// with one mutable component each.

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_snapshot_store_tuple_wrapped_mutable"
))]
pub fn __probe_e0277_snapshot_store_tuple_wrapped_mutable() {
    use frost::concurrent::SnapshotStore;
    use frost::profile::{FrozenSet, MutableSet};
    let _: Option<SnapshotStore<(FrozenSet<u32>, MutableSet<u32>)>> = None; //^ TARGET(e0277_snapshot_store_tuple_wrapped_mutable)
}

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_snapshot_store_local_wrapper"
))]
pub fn __probe_e0277_snapshot_store_local_wrapper() {
    use frost::concurrent::SnapshotStore;
    let _: Option<SnapshotStore<LocalMutableWrapper>> = None; //^ TARGET(e0277_snapshot_store_local_wrapper)
}

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_snapshot_store_product_region_mutable"
))]
pub fn __probe_e0277_snapshot_store_product_region_mutable() {
    use frost::concurrent::SnapshotStore;
    use frost::profile::{FrozenSet, MutableSet};
    use frost::region::ProductRegion;
    let _: Option<SnapshotStore<ProductRegion<FrozenSet<u32>, MutableSet<u32>>>> = None; //^ TARGET(e0277_snapshot_store_product_region_mutable)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "interval",
    frost_compile_fail_probe = "e0277_snapshot_store_scoped_mutable"
))]
pub fn __probe_e0277_snapshot_store_scoped_mutable() {
    use frost::concurrent::SnapshotStore;
    use frost::interval::IntervalSet;
    use frost::region::Scoped;
    let _: Option<SnapshotStore<Scoped<IntervalSet<u32>, u8>>> = None; //^ TARGET(e0277_snapshot_store_scoped_mutable)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "interval",
    frost_compile_fail_probe = "e0277_snapshot_store_product_set_mutable"
))]
pub fn __probe_e0277_snapshot_store_product_set_mutable() {
    use frost::concurrent::SnapshotStore;
    use frost::interval::IntervalSet;
    use frost::region::ProductSet;
    let _: Option<SnapshotStore<ProductSet<u32, IntervalSet<u32>>>> = None; //^ TARGET(e0277_snapshot_store_product_set_mutable)
}

// --- 8. Facade-only snapshot seal forgery (`E0277`) -------------------------

#[cfg(frost_compile_fail_probe = "e0277_forge_snapshot_value")]
mod __probe_e0277_forge_snapshot_value {
    use super::LocalSnapshot;
    impl frost::SnapshotValue for LocalSnapshot {} //^ TARGET(e0277_forge_snapshot_value)
}

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_forge_concurrent_snapshot_value"
))]
mod __probe_e0277_forge_concurrent_snapshot_value {
    use super::LocalSnapshot;
    impl frost::concurrent::SnapshotValue for LocalSnapshot {} //^ TARGET(e0277_forge_concurrent_snapshot_value)
}

#[cfg(frost_compile_fail_probe = "e0277_forge_snapshot_bimap_side")]
mod __probe_e0277_forge_snapshot_bimap_side {
    use super::LocalSnapshot;
    impl frost::SnapshotBimapSide for LocalSnapshot {} //^ TARGET(e0277_forge_snapshot_bimap_side)
}

#[cfg(frost_compile_fail_probe = "e0277_forge_eligible")]
mod __probe_e0277_forge_eligible {
    use super::LocalSnapshot;
    impl frost::Eligible for LocalSnapshot {} //^ TARGET(e0277_forge_eligible)
}

// --- 9. Wave W2 core-only views, alloc exports, and no_std hasher consumers -

/// Exercises core-only (`no_std`, zero `alloc`) `frost::seq` and
/// `frost::computed` exports from a facade-only downstream consumer.
///
/// ```
/// assert_eq!(frost_profile_downstream::probe_core_w2_views(), 12);
/// ```
#[inline(never)]
pub fn probe_core_w2_views() -> u32 {
    use frost::computed::{
        Completeness, ContextBound, EmptySet, Knowledge, PairRelation, SetFacts, empty_known_view,
    };
    use frost::seq::seq_view;

    let left = [1_u32, 2, 3];
    let right = [4_u32, 2];
    let mut sum = 0_u32;
    for &x in seq_view(&left).concat(seq_view(&right)).iter() {
        sum += x;
    }
    let ek = empty_known_view::<u32>();
    assert_eq!(ek.classify(&1), Knowledge::NonMember);
    assert_eq!(ek.facts(), SetFacts::empty());
    assert_eq!(
        PairRelation::prove_from_ordered_sets(&EmptySet::<u32>::default(), &EmptySet::<u32>::default()),
        PairRelation::Equal
    );
    let ctx = ContextBound::complete(1_u8, sum);
    assert_eq!(ctx.get(&1_u8), Some((&sum, Completeness::Complete)));
    sum
}

/// Exercises `frost::adapters::RapidBuildHasher` and `RapidQualityBuildHasher`
/// from a `#![no_std]` facade-only downstream consumer (compiled on both
/// `thumbv6m-none-eabi` and `thumbv7em-none-eabihf` in `make embedded`).
#[cfg(feature = "rapidhash-4")]
#[inline(never)]
pub fn probe_rapidhash_no_std(seed: u64, x: u64) -> u64 {
    use core::hash::BuildHasher;
    use frost::adapters::{RapidBuildHasher, RapidQualityBuildHasher};

    let fast = RapidBuildHasher::with_seed(seed);
    let qual = RapidQualityBuildHasher::with_seed(seed);
    fast.hash_one(x) ^ qual.hash_one(x)
}

/// Exercises `frost::adapters::FoldBuildHasher` and `FoldQualityBuildHasher`
/// from a `#![no_std]` facade-only downstream consumer (compiled on
/// `thumbv7em-none-eabihf` in `make embedded`).
#[cfg(feature = "foldhash-0_2")]
#[inline(never)]
pub fn probe_foldhash_no_std(seed: u64, x: u64) -> u64 {
    use core::hash::BuildHasher;
    use frost::adapters::{FoldBuildHasher, FoldQualityBuildHasher};

    let fast = FoldBuildHasher::with_seed(seed);
    let qual = FoldQualityBuildHasher::with_seed(seed);
    fast.hash_one(x) ^ qual.hash_one(x)
}

/// Exercises Wave W2 `alloc`-profile facade exports and negative `E0277`
/// firewalls on `SortedSetSource` (`DeltaOverlay::iter`) and withheld
/// `MapInsert`/`MapRemove` on `RpdsHashMap`/`RpdsOrdMap`.
///
/// Negative check: an `OrderedElements`-only custom source that does not
/// implement `SortedSetSource` cannot call `DeltaOverlay::iter` (`E0277`):
/// ```compile_fail,E0277
/// # #[cfg(feature = "alloc")]
/// # {
/// extern crate alloc;
/// use frost::computed::{DeltaOverlay, SetEvent};
/// use frost::read::{ElementType, Elements, Len, OrderedElements, SetContains};
/// use frost::set::SetSource;
/// struct DescSet([u32; 2]);
/// impl ElementType for DescSet { type Item = u32; }
/// impl SetSource for DescSet {}
/// impl Len for DescSet { fn len(&self) -> usize { 2 } }
/// impl SetContains<u32> for DescSet { fn contains(&self, q: &u32) -> bool { self.0.contains(q) } }
/// impl Elements for DescSet {
///     type Iter<'a> = core::slice::Iter<'a, u32>;
///     fn elements(&self) -> Self::Iter<'_> { self.0.iter() }
/// }
/// impl OrderedElements for DescSet {
///     fn first_element(&self) -> Option<&u32> { Some(&self.0[1]) }
///     fn last_element(&self) -> Option<&u32> { Some(&self.0[0]) }
/// }
/// let base = DescSet([2, 1]);
/// let overlay = DeltaOverlay::try_new(&base, 0, [(1, SetEvent::Delete(1))]).unwrap();
/// let _ = overlay.iter();
/// # }
/// # #[cfg(not(feature = "alloc"))]
/// # {
/// #     fn need_sorted<T: frost::set::SortedSetSource>() {}
/// #     need_sorted::<u32>();
/// # }
/// ```
///
/// Negative check: `RpdsHashMap` deliberately withholds `MapInsert` (`E0277`):
/// ```compile_fail,E0277
/// # #[cfg(feature = "rpds-1")]
/// # {
/// use frost::adapters::RpdsHashMap;
/// use frost::write::MapInsert;
/// fn need_insert<M: MapInsert>() {}
/// need_insert::<RpdsHashMap<u32, u32>>();
/// # }
/// # #[cfg(not(feature = "rpds-1"))]
/// # {
/// #     fn need_insert<M: frost::write::MapInsert>() {}
/// #     need_insert::<u32>();
/// # }
/// ```
///
/// Negative check: `RpdsOrdMap` deliberately withholds `MapRemove` (`E0277`):
/// ```compile_fail,E0277
/// # #[cfg(feature = "rpds-1")]
/// # {
/// use frost::adapters::RpdsOrdMap;
/// use frost::write::MapRemove;
/// fn need_remove<M: MapRemove<u32>>() {}
/// need_remove::<RpdsOrdMap<u32, u32>>();
/// # }
/// # #[cfg(not(feature = "rpds-1"))]
/// # {
/// #     fn need_remove<M: frost::write::MapRemove<u32>>() {}
/// #     need_remove::<u32>();
/// # }
/// ```
#[cfg(feature = "alloc")]
pub fn probe_alloc_w2_exports() -> usize {
    use frost::computed::{
        BoundedSymmetricDifference, BoundedUnboundedDifference, ComputedPlanBuilder,
        ComputedSetPlan, ComputedSetPlanIter, DeltaError, DeltaOverlay, DeltaOverlayIter,
        DeltaOverlayUnorderedIter, EmptySet, ObservationProfile, PlanNodeId, REWRITE_CONTRACTS,
        RewriteContract, RewriteReceipt, RewriteRule, SetEvent, SimplifiedView, SimplifiedViewIter,
        simplify_difference, simplify_intersection, simplify_symmetric_difference, simplify_union,
    };
    use frost::family::FrozenOrderedSet;
    use frost::seq::{SeqViewMaterializeExt, seq_view};
    use frost::set::{
        DEFAULT_MAX_LEAVES, DEFAULT_MAX_NODES, IntoSetDifference, IntoSetIntersection,
        IntoSetSymmetricDifference, IntoSetUnion, NodeId, PrepareNode, PreparedExprError,
        PreparedExprLimits, PreparedSetExpr, PreparedSetExprBuilder, PreparedSetExprIter,
        SortedSetSource,
    };

    type EmptyLeaf = frost::set::Leaf<'static, EmptySet<u32>>;
    fn assert_sorted<S: SortedSetSource>() {}
    fn assert_prepare<'a, P: PrepareNode<'a, u32>>() {}
    assert_sorted::<FrozenOrderedSet<u32>>();
    assert_prepare::<frost::set::Leaf<'_, FrozenOrderedSet<u32>>>();

    let s: FrozenOrderedSet<u32> = seq_view(&[2_u32, 1]).to_ordered_set();
    let limits = PreparedExprLimits::new(DEFAULT_MAX_NODES, DEFAULT_MAX_LEAVES);
    let mut pb = PreparedSetExprBuilder::<u32>::with_limits(limits);
    let leaf: NodeId = pb.try_leaf(&s).expect("leaf");
    let expr: PreparedSetExpr<'_, u32> = pb.try_build(&leaf).expect("build");
    let set_iter: PreparedSetExprIter<'_, '_, u32> = expr.iter();

    let overlay = DeltaOverlay::try_new(&s, 0, [(1, SetEvent::Insert(3))]).unwrap();
    let iter: DeltaOverlayUnorderedIter<'_, FrozenOrderedSet<u32>, u32> = overlay.iter_unordered();

    let _: Option<PreparedExprError> = None;
    let _: Option<IntoSetUnion<u32>> = None;
    let _: Option<IntoSetIntersection<u32>> = None;
    let _: Option<IntoSetDifference<u32>> = None;
    let _: Option<IntoSetSymmetricDifference<u32>> = None;
    let _: Option<ComputedPlanBuilder<'_, u32>> = None;
    let _: Option<ComputedSetPlan<'_, u32>> = None;
    let _: Option<ComputedSetPlanIter<'_, '_, u32>> = None;
    let _: Option<DeltaError> = None;
    let _: Option<DeltaOverlayIter<'_, FrozenOrderedSet<u32>, u32>> = None;
    let _: Option<ObservationProfile> = None;
    let _: Option<PlanNodeId> = None;
    let _: Option<RewriteContract> = None;
    let _: Option<RewriteReceipt> = None;
    let _: Option<RewriteRule> = None;
    let _: Option<SimplifiedView<EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<SimplifiedViewIter<'_, EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<BoundedSymmetricDifference<EmptyLeaf, EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _: Option<BoundedUnboundedDifference<EmptyLeaf, EmptyLeaf, EmptyLeaf>> = None;
    let _ = (
        REWRITE_CONTRACTS.len(),
        simplify_union::<EmptyLeaf, EmptyLeaf>,
        simplify_intersection::<EmptyLeaf, EmptyLeaf>,
        simplify_difference::<EmptyLeaf, EmptyLeaf>,
        simplify_symmetric_difference::<EmptyLeaf, EmptyLeaf>,
    );
    set_iter.count() + iter.count()
}
