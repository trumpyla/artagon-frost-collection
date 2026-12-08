//! Option A frozen-only profile marker [`Mphf`] and fallible freeze plans.

use alloc::vec::Vec;
use core::hash::Hash;

use frost_core::__private::sealed;
use frost_core::Rejected;
use frost_core::plan::TryFreezePlan;
use frost_core::profile::{
    BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile, SetProfile,
};

use crate::bimap::MphfBimapSide;
use crate::map::FrozenMphfMap;
use crate::policy::{MphfError, MphfPolicy};
use crate::set::FrozenMphfSet;

/// Frozen-only Option A profile marker for runtime-constructed minimal perfect
/// hash collections.
///
/// `Mphf` selects [`FrozenMphfSet<K>`], [`FrozenMphfMap<K, V>`], and
/// [`MphfBimapSide<K>`] for any key type `K: Eq + Hash`. Because a minimal
/// perfect hash table is built once over a fixed key set, `Mphf` deliberately
/// omits `Mutable*Profile` implementations so mutable aliases fail to compile
/// with `E0277`.
///
/// # Positive profile projections
///
/// ```
/// use frost_core::profile::{BimapSideProfile, MapProfile, SetProfile};
/// use frost_mphf::{FrozenMphfMap, FrozenMphfSet, Mphf, MphfBimapSide};
///
/// fn assert_set<P: SetProfile<u64, Frozen = FrozenMphfSet<u64>>>() {}
/// fn assert_map<P: MapProfile<String>>()
/// where
///     P::Frozen<u32>: Into<FrozenMphfMap<String, u32>>,
/// {}
/// fn assert_bimap_side<P: BimapSideProfile<String, Side = MphfBimapSide<String>>>() {}
///
/// assert_set::<Mphf>();
/// assert_map::<Mphf>();
/// assert_bimap_side::<Mphf>();
/// ```
///
/// # Frozen-only compile-time firewalls (`E0277`)
///
/// ```compile_fail,E0277
/// use frost_core::profile::MutableSetProfile;
/// use frost_mphf::Mphf;
///
/// fn need_mutable_set<P: MutableSetProfile<String>>() {}
/// need_mutable_set::<Mphf>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::profile::MutableMapProfile;
/// use frost_mphf::Mphf;
///
/// fn need_mutable_map<P: MutableMapProfile<String>>() {}
/// need_mutable_map::<Mphf>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::profile::BagProfile;
/// use frost_mphf::Mphf;
///
/// fn need_bag<P: BagProfile<String>>() {}
/// need_bag::<Mphf>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::profile::MultimapProfile;
/// use frost_mphf::Mphf;
///
/// fn need_multimap<P: MultimapProfile<String>>() {}
/// need_multimap::<Mphf>();
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mphf;

impl<K: Eq + Hash> sealed::SetProfile<K> for Mphf {}
impl<K: Eq + Hash> SetProfile<K> for Mphf {
    type Frozen = FrozenMphfSet<K>;
}

impl<K: Eq + Hash> sealed::MapProfile<K> for Mphf {}
impl<K: Eq + Hash> MapProfile<K> for Mphf {
    type Frozen<V> = FrozenMphfMap<K, V>;
}

impl<K: Eq + Hash> sealed::BimapSideProfile<K> for Mphf {}
impl<K: Eq + Hash> BimapSideProfile<K> for Mphf {
    type Side = MphfBimapSide<K>;
}

impl<K: Eq + Hash> FrozenSetEngine for FrozenMphfSet<K> {
    type Key = K;
    type Profile = Mphf;
}

impl<K: Eq + Hash, V> FrozenMapEngine for FrozenMphfMap<K, V> {
    type Key = K;
    type Value = V;
    type Profile = Mphf;
}

impl<K: Eq + Hash> TryFreezePlan<Vec<K>> for MphfPolicy {
    type Output = FrozenMphfSet<K>;
    type Error = Rejected<Vec<K>, MphfError>;

    fn try_freeze(self, source: Vec<K>) -> Result<Self::Output, Self::Error> {
        FrozenMphfSet::try_from_unique_with_policy(source, self)
    }
}
