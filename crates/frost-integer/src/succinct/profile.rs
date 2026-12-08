//! The `EliasFano` profile marker: monotone succinct keys in the frozen set,
//! map and bimap families.

use frost_core::__private::sealed;
use frost_core::profile::{
    BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile, SetProfile,
};
use frost_domain::{MachineWord, WordCodec};

use super::{EliasFanoBimapSide, FrozenEliasFanoMap, FrozenEliasFanoSet};

/// Frozen-only profile for keys stored in Elias-Fano form.
///
/// For every key `K: WordCodec<Word: MachineWord> + Copy`:
///
/// - the set is [`FrozenEliasFanoSet<K>`];
/// - the map to `V` is [`FrozenEliasFanoMap<K, V>`];
/// - the bimap side is [`EliasFanoBimapSide<K>`].
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::{EliasFano, FrozenEliasFanoMap, FrozenEliasFanoSet};
/// use frost_stored::profile::{FrozenBimap, FrozenMap, FrozenSet};
///
/// let set: FrozenSet<u64, EliasFano> = [3_u64, 1].into_iter().collect();
/// let _: &FrozenEliasFanoSet<u64> = &set;
/// let map: FrozenMap<u64, char, EliasFano> = [(3_u64, 'c'), (1, 'a')].into_iter().collect();
/// let _: &FrozenEliasFanoMap<u64, char> = &map;
/// let ids = FrozenBimap::<u64, u32, EliasFano, EliasFano>::try_from_pairs(vec![(9_u64, 4_u32)]);
/// assert_eq!(ids.unwrap().decode_by_left(&9), Some(4));
/// ```
///
/// # Frozen only
///
/// The profile has no mutable collection, no bag and no multimap. Each
/// mutable family alias fails to compile with `E0277`. The frozen alias of
/// the same family compiles where the profile provides it.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::FrozenSet;
/// let _: Option<FrozenSet<u64, EliasFano>> = None;
/// ```
///
/// ```compile_fail,E0277
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::MutableSet;
/// let _: Option<MutableSet<u64, EliasFano>> = None;
/// ```
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::FrozenMap;
/// let _: Option<FrozenMap<u64, u32, EliasFano>> = None;
/// ```
///
/// ```compile_fail,E0277
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::MutableMap;
/// let _: Option<MutableMap<u64, u32, EliasFano>> = None;
/// ```
///
/// ```compile_fail,E0277
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::MutableBag;
/// let _: Option<MutableBag<u64, EliasFano>> = None;
/// ```
///
/// ```compile_fail,E0277
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::MutableMultimap;
/// let _: Option<MutableMultimap<u64, u32, EliasFano>> = None;
/// ```
///
/// ```compile_fail,E0277
/// # extern crate frost_integer as frost;
/// use frost::succinct::EliasFano;
/// use frost_stored::profile::MutableSetMultimap;
/// let _: Option<MutableSetMultimap<u64, u32, EliasFano>> = None;
/// ```
///
/// The mutable aliases of the default profile compile, so each failure above
/// comes from `EliasFano`:
///
/// ```
/// use frost_stored::profile::{
///     MutableBag, MutableMap, MutableMultimap, MutableSet, MutableSetMultimap,
/// };
/// let _: Option<MutableSet<u64>> = None;
/// let _: Option<MutableMap<u64, u32>> = None;
/// let _: Option<MutableBag<u64>> = None;
/// let _: Option<MutableMultimap<u64, u32>> = None;
/// let _: Option<MutableSetMultimap<u64, u32>> = None;
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EliasFano;

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::SetProfile<K> for EliasFano {}
impl<K: WordCodec<Word: MachineWord> + Copy> SetProfile<K> for EliasFano {
    type Frozen = FrozenEliasFanoSet<K>;
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::MapProfile<K> for EliasFano {}
impl<K: WordCodec<Word: MachineWord> + Copy> MapProfile<K> for EliasFano {
    type Frozen<V> = FrozenEliasFanoMap<K, V>;
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::BimapSideProfile<K> for EliasFano {}
impl<K: WordCodec<Word: MachineWord> + Copy> BimapSideProfile<K> for EliasFano {
    type Side = EliasFanoBimapSide<K>;
}

impl<K: WordCodec<Word: MachineWord> + Copy> FrozenSetEngine for FrozenEliasFanoSet<K> {
    type Key = K;
    type Profile = EliasFano;
}

impl<K: WordCodec<Word: MachineWord> + Copy, V> FrozenMapEngine for FrozenEliasFanoMap<K, V> {
    type Key = K;
    type Value = V;
    type Profile = EliasFano;
}
