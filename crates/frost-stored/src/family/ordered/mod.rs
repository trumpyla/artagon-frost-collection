//! Ordered families: [`MutableOrderedMap`] ⇄ [`FrozenOrderedMap`], and
//! [`FrozenOrderedSet`]. Mutable iterators wrap the tree; frozen ones
//! (`Sorted*`) wrap the sorted slice.
//!
//! Range methods take a borrowed range argument ([`OrderedRange`],
//! [`OrderedBounds`]): `..`, a standard range of keys or borrowed endpoints,
//! [`by_bounds`], or [`by_endpoint_bounds`]. Each of these forms works in
//! every ordered family. The frozen families need only the [`OrderedRange`]
//! predicates; the mutable families keep the standard tree and need the
//! bounds of [`OrderedBounds`], which is the trait to implement for a range
//! type of your own.
//!
//! A seek costs at most `2 * ceil(log2(n + 1)) + 4` key comparisons in a
//! frozen family and at most `22 * ceil(log6(n + 1)) + 4` in a mutable
//! family (ADR-0019,
//! `docs/design/adr/0019-mutable-ordered-btree-seek-ceiling.md`).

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
