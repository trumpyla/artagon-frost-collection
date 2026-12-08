//! Profile projections for collections of disjoint intervals.

use crate::{FrozenIntervalMap, FrozenIntervalSet, IntervalKey, IntervalMap, IntervalSet};
use frost_core::__private::sealed;
use frost_core::profile::{
    FrozenMapEngine, FrozenSetEngine, MapProfile, MutableMapProfile, MutableSetProfile, SetProfile,
};

/// Selects disjoint interval sets and maps for point keys implementing [`IntervalKey`].
/// The map value type needs no bound to name the engine.
///
/// Interval sets represent membership and interval maps associate one value with each point.
/// Use [`frost::interval::FrozenIntervalTree<V, T>`](crate::FrozenIntervalTree) for overlapping keys with multiple payloads.
///
/// ```compile_fail,E0277
/// use frost_interval::Intervals;
/// fn bag<P: frost_core::profile::BagProfile<u8>>() {}
/// bag::<Intervals>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_interval::Intervals;
/// fn multimap<P: frost_core::profile::MultimapProfile<u8>>() {}
/// multimap::<Intervals>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_interval::Intervals;
/// fn bimap_side<P: frost_core::profile::BimapSideProfile<u8>>() {}
/// bimap_side::<Intervals>();
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Intervals;

impl<K: IntervalKey> sealed::SetProfile<K> for Intervals {}
impl<K: IntervalKey> SetProfile<K> for Intervals {
    type Frozen = FrozenIntervalSet<K>;
}

impl<K: IntervalKey> sealed::MutableSetProfile<K> for Intervals {}
impl<K: IntervalKey> MutableSetProfile<K> for Intervals {
    type Mutable = IntervalSet<K>;
}

impl<K: IntervalKey> sealed::MapProfile<K> for Intervals {}
impl<K: IntervalKey> MapProfile<K> for Intervals {
    type Frozen<V> = FrozenIntervalMap<K, V>;
}

impl<K: IntervalKey> sealed::MutableMapProfile<K> for Intervals {}
impl<K: IntervalKey> MutableMapProfile<K> for Intervals {
    type Mutable<V> = IntervalMap<K, V>;
}

impl<K: IntervalKey> FrozenSetEngine for FrozenIntervalSet<K> {
    type Key = K;
    type Profile = Intervals;
}

impl<K: IntervalKey, T> FrozenMapEngine for FrozenIntervalMap<K, T> {
    type Key = K;
    type Value = T;
    type Profile = Intervals;
}

#[cfg(feature = "int-set")]
impl<K> frost_core::FreezeWith<Intervals> for &frost_integer::integer::FrozenIntSet<K>
where
    K: IntervalKey + frost_integer::integer::IntKey + crate::DiscreteDomain + crate::BoundedDomain,
{
    type Output = FrozenIntervalSet<K>;

    #[inline]
    fn freeze_with(self, _: Intervals) -> Self::Output {
        FrozenIntervalSet::from_int_set(self)
    }
}

#[cfg(feature = "int-set")]
impl<K> frost_core::FreezeWith<Intervals> for frost_integer::integer::FrozenIntSet<K>
where
    K: IntervalKey + frost_integer::integer::IntKey + crate::DiscreteDomain + crate::BoundedDomain,
{
    type Output = FrozenIntervalSet<K>;

    #[inline]
    fn freeze_with(self, _: Intervals) -> Self::Output {
        FrozenIntervalSet::from_int_set(&self)
    }
}
