//! The `Prefix` profile.

use frost_core::__private::sealed;
use frost_core::profile::{
    BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile, SetProfile,
};

use crate::{FrozenPrefixMap, FrozenPrefixSet, PrefixBimapSide, PrefixKey};

/// Selects frozen prefix tries for byte-string and UTF-8 keys implementing
/// [`PrefixKey`].
///
/// `Prefix` is frozen-only. It projects sets to [`FrozenPrefixSet`], maps
/// to [`FrozenPrefixMap`], and bimap sides to [`PrefixBimapSide`]:
///
/// ```
/// use frost_core::profile::{BimapSideProfile, MapProfile, SetProfile};
/// use frost_trie::{FrozenPrefixMap, FrozenPrefixSet, Prefix};
///
/// let set: <Prefix as SetProfile<String>>::Frozen = FrozenPrefixSet::new();
/// let map: <Prefix as MapProfile<Vec<u8>>>::Frozen<u32> = FrozenPrefixMap::new();
/// fn side<P: BimapSideProfile<Box<str>>>() {}
/// side::<Prefix>();
/// assert!(set.is_empty() && map.is_empty());
/// ```
///
/// It has no mutable set or map, bag, or multimap:
///
/// ```compile_fail,E0277
/// use frost_trie::Prefix;
/// fn mutable_set<P: frost_core::profile::MutableSetProfile<String>>() {}
/// mutable_set::<Prefix>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_trie::Prefix;
/// fn mutable_map<P: frost_core::profile::MutableMapProfile<String>>() {}
/// mutable_map::<Prefix>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_trie::Prefix;
/// fn bag<P: frost_core::profile::BagProfile<String>>() {}
/// bag::<Prefix>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_trie::Prefix;
/// fn multimap<P: frost_core::profile::MultimapProfile<String>>() {}
/// multimap::<Prefix>();
/// ```
///
/// Keys must implement [`PrefixKey`]:
///
/// ```compile_fail,E0277
/// use frost_trie::Prefix;
/// fn set<P: frost_core::profile::SetProfile<u64>>() {}
/// set::<Prefix>();
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Prefix;

impl<K: PrefixKey> sealed::SetProfile<K> for Prefix {}
impl<K: PrefixKey> SetProfile<K> for Prefix {
    type Frozen = FrozenPrefixSet<K>;
}

impl<K: PrefixKey> sealed::MapProfile<K> for Prefix {}
impl<K: PrefixKey> MapProfile<K> for Prefix {
    type Frozen<V> = FrozenPrefixMap<K, V>;
}

impl<K: PrefixKey> sealed::BimapSideProfile<K> for Prefix {}
impl<K: PrefixKey> BimapSideProfile<K> for Prefix {
    type Side = PrefixBimapSide<K>;
}

impl<K: PrefixKey> FrozenSetEngine for FrozenPrefixSet<K> {
    type Key = K;
    type Profile = Prefix;
}

impl<K: PrefixKey, V> FrozenMapEngine for FrozenPrefixMap<K, V> {
    type Key = K;
    type Value = V;
    type Profile = Prefix;
}
