//! The `Encoded` profile marker: integer-coded keys in frozen collection families.

use frost_core::__private::sealed;
use frost_core::profile::{
    BagProfile, FrozenMapEngine, FrozenSetEngine, MapProfile, MultimapProfile, SetProfile,
};

use super::{
    FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap, IntKey,
};

/// Frozen-only profile for keys with an order-preserving integer code.
///
/// Maps project to [`FrozenIntMap`], bags to [`FrozenIntBag`], and multimaps
/// to [`FrozenIntMultimap`] or [`FrozenIntSetMultimap`]. The bimap side is
/// [`EncodedBimapSide`](super::EncodedBimapSide).
///
/// `<Encoded as SetProfile<K>>::Frozen` is [`FrozenIntSet<K>`] for every
/// [`IntKey`]. There is no mutable encoded set: build one with
/// [`FrozenIntSet::try_from_iter`] and an [`IntSetPolicy`](super::IntSetPolicy),
/// or collect into it.
///
/// ```
/// # extern crate frost_integer as frost;
/// # use frost_core::profile::SetProfile;
/// use frost::integer::{Encoded, FrozenIntSet};
/// let s: <Encoded as SetProfile<u32>>::Frozen = [3_u32, 1].into_iter().collect();
/// let _: &FrozenIntSet<u32> = &s;
/// assert!(s.contains(&3));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Encoded;

// Seal and public impl carry the identical bound `K: IntKey`.
impl<K: IntKey> sealed::SetProfile<K> for Encoded {}
impl<K: IntKey> SetProfile<K> for Encoded {
    type Frozen = FrozenIntSet<K>;
}

impl<K: IntKey> FrozenSetEngine for FrozenIntSet<K> {
    type Key = K;
    type Profile = Encoded;
}

impl<K: IntKey> sealed::MapProfile<K> for Encoded {}
impl<K: IntKey> MapProfile<K> for Encoded {
    type Frozen<V> = FrozenIntMap<K, V>;
}

impl<K: IntKey, V> FrozenMapEngine for FrozenIntMap<K, V> {
    type Key = K;
    type Value = V;
    type Profile = Encoded;
}

impl<K: IntKey> sealed::BagProfile<K> for Encoded {}
impl<K: IntKey> BagProfile<K> for Encoded {
    type Frozen = FrozenIntBag<K>;
}

impl<K: IntKey> sealed::MultimapProfile<K> for Encoded {}
impl<K: IntKey> MultimapProfile<K> for Encoded {
    type Frozen<V> = FrozenIntMultimap<K, V>;
    type FrozenSet<V> = FrozenIntSetMultimap<K, V>;
}
