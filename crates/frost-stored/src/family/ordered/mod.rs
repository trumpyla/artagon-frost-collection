//! Ordered families: [`MutableOrderedMap`] ⇄ [`FrozenOrderedMap`], and
//! [`FrozenOrderedSet`]. Mutable iterators wrap the tree; frozen ones
//! (`Sorted*`) wrap the sorted slice.
//!
//! Range methods take a borrowed range argument ([`OrderedRange`],
//! [`OrderedBounds`]): `..`, a standard range of keys or borrowed endpoints,
//! [`by_bounds`], or [`by_endpoint_bounds`].

mod frozen;
mod mutable;
mod range;

pub use crate::family::sets::{
    MutableOrderedSet, OrderedSetIntoIter, OrderedSetIter, OrderedSetRange,
};
pub use frost_core::__private::set_ops::{
    SetDifference, SetIntersection, SetSymmetricDifference, SetUnion,
};
pub use frozen::{
    FrozenOrderedMap, FrozenOrderedSet, NotSortedUnique, SortedIntoIter, SortedIter,
    SortedSetIntoIter,
};
pub use mutable::{
    Entry, IntoIter, Iter, IterMut, Keys, MutableOrderedMap, OccupiedEntry, Range, RangeMut,
    VacantEntry, Values, ValuesMut,
};
pub(crate) use range::range_indices;
pub use range::{
    ByBounds, ByEndpointBounds, OrderedBounds, OrderedEndpoint, OrderedRange, by_bounds,
    by_endpoint_bounds,
};
