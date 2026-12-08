//! Borrowed range arguments for the ordered families (`[ORD-RANGE-PARITY]`).
//!
//! [`OrderedRange`] is the predicate form: a sorted slice locates both ends of
//! a range with two binary searches. [`OrderedBounds`] adds the typed borrowed
//! bounds a tree needs for its own seek.
//!
//! | Family | `range` argument | Seek |
//! |---|---|---|
//! | `FrozenOrderedMap`, `FrozenOrderedSet` | [`OrderedRange`] | two binary searches |
//! | `MutableOrderedMap`, `MutableOrderedSet` | [`OrderedBounds`] | the standard tree's range seek |
//! | `AdaptiveOrderedMap` (both representations) | [`OrderedBounds`] | either of the two |
//!
//! Both traits are open. Every range form this library provides implements
//! both, so the same argument works before and after `freeze` or `thaw`. A
//! range type defined elsewhere is accepted by every ordered family only if
//! it implements [`OrderedBounds`]; a type with the [`OrderedRange`]
//! predicates alone is accepted by the frozen families only. The mutable
//! engines keep the standard tree (ADR-0019,
//! `docs/design/adr/0019-mutable-ordered-btree-seek-ceiling.md`), and that
//! tree seeks by bounds, not by predicates.

use core::borrow::Borrow;
use core::ops::{
    Bound, Range, RangeBounds, RangeFrom, RangeFull, RangeInclusive, RangeTo, RangeToInclusive,
};

pub use frost_domain::{
    ByBounds, ByEndpointBounds, OrderedEndpoint, OrderedRange, by_bounds, by_endpoint_bounds,
};

/// A range argument whose bounds can be borrowed as one query type.
///
/// Every range form that implements [`OrderedRange`] in `frost-domain` also
/// implements this trait: `..`, the five standard range types and
/// `(Bound<E>, Bound<E>)` over an endpoint `E` with `K: OrderedEndpoint<E>`,
/// [`ByBounds`] and [`ByEndpointBounds`]. Tree-backed families require
/// `K: Borrow<Self::Query>` to seek by these bounds; the sorted families need
/// only the [`OrderedRange`] predicates.
///
/// Implement this trait, not [`OrderedRange`] alone, for a range type that
/// must work in every ordered family: the frozen families accept it through
/// its [`OrderedRange`] supertrait, and the mutable and adaptive families
/// require it.
///
/// An implementation must return bounds that select exactly the keys its
/// [`OrderedRange`] predicates accept. If the two disagree, a frozen and a
/// mutable collection with the same keys yield different ranges; no memory
/// safety depends on the agreement.
///
/// ```
/// # extern crate frost_stored as frost;
/// use core::ops::Bound;
/// use frost::family::ordered::{OrderedBounds, OrderedRange};
/// use frost::family::{FrozenOrderedSet, MutableOrderedSet};
///
/// /// The keys in `low..=high`.
/// struct Span { low: u8, high: u8 }
///
/// impl OrderedRange<u8> for Span {
///     fn satisfies_start(&self, key: &u8) -> bool { *key >= self.low }
///     fn satisfies_end(&self, key: &u8) -> bool { *key <= self.high }
///     fn is_invalid_bounds(&self) -> bool { self.low > self.high }
/// }
///
/// impl OrderedBounds<u8> for Span {
///     type Query = u8;
///     fn start_query(&self) -> Bound<&u8> { Bound::Included(&self.low) }
///     fn end_query(&self) -> Bound<&u8> { Bound::Included(&self.high) }
/// }
///
/// let mutable: MutableOrderedSet<u8> = [1, 3, 5, 7].into_iter().collect();
/// assert_eq!(mutable.range(Span { low: 2, high: 5 }).count(), 2);
/// let frozen: FrozenOrderedSet<u8> = mutable.freeze();
/// assert_eq!(frozen.range(Span { low: 2, high: 5 }).count(), 2);
/// ```
pub trait OrderedBounds<K>: OrderedRange<K> {
    /// The borrowed type both bounds are compared as.
    type Query: ?Sized + Ord;

    /// The lower bound.
    fn start_query(&self) -> Bound<&Self::Query>;

    /// The upper bound.
    fn end_query(&self) -> Bound<&Self::Query>;
}

impl<K: Ord> OrderedBounds<K> for RangeFull {
    type Query = K;

    #[inline]
    fn start_query(&self) -> Bound<&K> {
        Bound::Unbounded
    }

    #[inline]
    fn end_query(&self) -> Bound<&K> {
        Bound::Unbounded
    }
}

#[inline]
fn endpoint_query<K: OrderedEndpoint<E>, E>(bound: Bound<&E>) -> Bound<&K::Query> {
    match bound {
        Bound::Included(endpoint) => Bound::Included(K::as_query(endpoint)),
        Bound::Excluded(endpoint) => Bound::Excluded(K::as_query(endpoint)),
        Bound::Unbounded => Bound::Unbounded,
    }
}

macro_rules! impl_ordered_bounds_std {
    ($($range:ty),* $(,)?) => {$(
        impl<K: OrderedEndpoint<E>, E> OrderedBounds<K> for $range {
            type Query = <K as OrderedEndpoint<E>>::Query;

            #[inline]
            fn start_query(&self) -> Bound<&Self::Query> {
                endpoint_query::<K, E>(self.start_bound())
            }

            #[inline]
            fn end_query(&self) -> Bound<&Self::Query> {
                endpoint_query::<K, E>(self.end_bound())
            }
        }
    )*};
}

impl_ordered_bounds_std!(
    Range<E>,
    RangeInclusive<E>,
    RangeFrom<E>,
    RangeTo<E>,
    RangeToInclusive<E>,
    (Bound<E>, Bound<E>),
);

impl<K: Borrow<Q>, Q: ?Sized + Ord, R: RangeBounds<Q>> OrderedBounds<K> for ByBounds<'_, Q, R> {
    type Query = Q;

    #[inline]
    fn start_query(&self) -> Bound<&Q> {
        self.inner().start_bound()
    }

    #[inline]
    fn end_query(&self) -> Bound<&Q> {
        self.inner().end_bound()
    }
}

impl<K: OrderedEndpoint<E>, E, R: RangeBounds<E>> OrderedBounds<K> for ByEndpointBounds<'_, E, R> {
    type Query = <K as OrderedEndpoint<E>>::Query;

    #[inline]
    fn start_query(&self) -> Bound<&Self::Query> {
        endpoint_query::<K, E>(self.inner().start_bound())
    }

    #[inline]
    fn end_query(&self) -> Bound<&Self::Query> {
        endpoint_query::<K, E>(self.inner().end_bound())
    }
}

/// `[start, end)` indices of `range` over a strictly ascending slice.
///
/// An empty slice never validates its bounds, as a new `BTreeMap` does not.
/// Each end costs one binary search: at most `ceil(log2(n + 1))` key
/// comparisons.
///
/// # Panics
/// If the slice is nonempty and the bounds are inverted, or equal with both
/// excluded: the bounds `BTreeMap::range` rejects.
pub(crate) fn range_indices<T, K, R>(
    items: &[T],
    key: impl Fn(&T) -> &K,
    range: &R,
) -> (usize, usize)
where
    K: ?Sized,
    R: OrderedRange<K> + ?Sized,
{
    if items.is_empty() {
        return (0, 0);
    }
    assert!(
        !range.is_invalid_bounds(),
        "range start is greater than range end, or both are equal and excluded"
    );
    let start = items.partition_point(|item| !range.satisfies_start(key(item)));
    // Valid bounds put every key that fails the start before the end, so the
    // end lies in the suffix.
    let end = start + items[start..].partition_point(|item| range.satisfies_end(key(item)));
    (start, end)
}
