//! Zero-allocation borrowed interval queries (`DomainQuery`, `DomainEndpoint`,
//! `QueryRange`) and core-only borrowed ordered collection ranges
//! (`OrderedEndpoint`, `OrderedRange`, `ByBounds`, `ByEndpointBounds`).

use crate::cut::Cut;
use crate::interval::Interval;
use crate::traits::{Density, DensityFor, IntervalKey, LowerEnd, UpperEnd};
use core::borrow::Borrow;
use core::cmp::Ordering;
use core::marker::PhantomData;
use core::ops::{
    Bound, Range, RangeBounds, RangeFrom, RangeFull, RangeInclusive, RangeTo, RangeToInclusive,
};

// --------------------------------------------------- borrowed domain queries

/// Borrowed zero-allocation interval query contract for domain `Self`
/// (`[RANGE-BORROW]`).
///
/// All five methods are **required** (omitting any fails with `E0046`),
/// ensuring implementors cannot accidentally inherit a wrong `false` default
/// for extrema or cover detection.
pub trait DomainQuery<Q: ?Sized + Ord>: IntervalKey {
    /// Compares a stored encoded word against a borrowed query `query`.
    fn cmp_word(word: &Self::Word, query: &Q) -> Ordering;

    /// Returns `true` iff no value of `Self` lies strictly below `query` —
    /// i.e., `query` is the declared least value (`LowerBounded`) or a minimal
    /// value on a `Discrete` `NoLeast` carrier (`pred(query).is_none()`), so
    /// `(Bound::Unbounded, Bound::Excluded(query))` normalizes to empty matching
    /// [`Cut::canonicalize`].
    fn is_min_query(query: &Q) -> bool;

    /// Returns `true` iff no value of `Self` lies strictly above `query` —
    /// i.e., `query` is the declared greatest value (`UpperBounded`) or a
    /// maximal value on a zero-side-bit `NoGreatest` carrier
    /// (`succ(query).is_none()`), so `(Bound::Excluded(query), Bound::Unbounded)`
    /// normalizes to empty matching [`Cut::canonicalize`].
    fn is_max_query(query: &Q) -> bool;

    /// Returns `true` iff `word` is the immediate upper cover of `query`
    /// (`succ(query) == decode(word)`).
    fn is_cover_word(word: &Self::Word, query: &Q) -> bool;

    /// Returns `true` iff `hi` is the immediate upper cover of `lo`
    /// (`succ(lo) == hi`), allowing `(Excluded(lo), Excluded(hi))` to normalize
    /// to empty without heap allocation.
    fn is_cover_query(lo: &Q, hi: &Q) -> bool;
}

/// Endpoint adapter mapping a range bound type `E` (such as `V`, `&V`, `&str`,
/// or `&[u8]`) to its borrowed [`DomainQuery`] type for domain `Self`.
///
/// Blanket implementations exist strictly for `V` and `&'a V` (disjoint by
/// occurs check; never for arbitrary `&'a Q`, which would trigger `E0283` on
/// `&a..&b`). Explicit forwarding impls cover `&'a str` on `String` and
/// `&'a [u8]` on `Vec<u8>`.
pub trait DomainEndpoint<E>: IntervalKey {
    /// Underlying borrowed query type.
    type Query: ?Sized + Ord;

    /// Borrows the query from `endpoint`.
    fn as_query(endpoint: &E) -> &Self::Query;

    /// Compares a stored word against `endpoint`.
    fn cmp_word(word: &Self::Word, endpoint: &E) -> Ordering;

    /// Returns `true` iff `endpoint` is the declared least value of `Self`.
    fn is_min_endpoint(endpoint: &E) -> bool;

    /// Returns `true` iff `endpoint` is the declared greatest value of `Self`.
    fn is_max_endpoint(endpoint: &E) -> bool;

    /// Returns `true` iff `word` is the immediate upper cover of `endpoint`.
    fn is_cover_word(word: &Self::Word, endpoint: &E) -> bool;

    /// Returns `true` iff `hi` is the immediate upper cover of `lo`.
    fn is_cover_endpoint(lo: &E, hi: &E) -> bool;
}

impl<V: DomainQuery<V>> DomainEndpoint<V> for V {
    type Query = V;
    #[inline]
    fn as_query(endpoint: &V) -> &V {
        endpoint
    }
    #[inline]
    fn cmp_word(word: &Self::Word, endpoint: &V) -> Ordering {
        <V as DomainQuery<V>>::cmp_word(word, endpoint)
    }
    #[inline]
    fn is_min_endpoint(endpoint: &V) -> bool {
        <V as DomainQuery<V>>::is_min_query(endpoint)
            || <V::Lower as LowerEnd<V>>::is_least(endpoint)
            || <V::Density as DensityFor<V>>::is_minimal(endpoint)
    }
    #[inline]
    fn is_max_endpoint(endpoint: &V) -> bool {
        <V as DomainQuery<V>>::is_max_query(endpoint)
            || <V::Upper as UpperEnd<V>>::is_greatest(endpoint)
            || (!<V::Density as Density>::USES_SIDE_BITS
                && <V::Density as DensityFor<V>>::upper_cover(endpoint).is_none())
    }
    #[inline]
    fn is_cover_word(word: &Self::Word, endpoint: &V) -> bool {
        <V as DomainQuery<V>>::is_cover_word(word, endpoint)
    }
    #[inline]
    fn is_cover_endpoint(lo: &V, hi: &V) -> bool {
        <V as DomainQuery<V>>::is_cover_query(lo, hi)
    }
}

impl<'e, V: DomainQuery<V>> DomainEndpoint<&'e V> for V {
    type Query = V;
    #[inline]
    fn as_query<'a>(endpoint: &'a &'e V) -> &'a V {
        endpoint
    }
    #[inline]
    fn cmp_word(word: &Self::Word, endpoint: &&'e V) -> Ordering {
        <V as DomainQuery<V>>::cmp_word(word, endpoint)
    }
    #[inline]
    fn is_min_endpoint(endpoint: &&'e V) -> bool {
        <V as DomainQuery<V>>::is_min_query(endpoint)
            || <V::Lower as LowerEnd<V>>::is_least(endpoint)
            || <V::Density as DensityFor<V>>::is_minimal(endpoint)
    }
    #[inline]
    fn is_max_endpoint(endpoint: &&'e V) -> bool {
        <V as DomainQuery<V>>::is_max_query(endpoint)
            || <V::Upper as UpperEnd<V>>::is_greatest(endpoint)
            || (!<V::Density as Density>::USES_SIDE_BITS
                && <V::Density as DensityFor<V>>::upper_cover(endpoint).is_none())
    }
    #[inline]
    fn is_cover_word(word: &Self::Word, endpoint: &&'e V) -> bool {
        <V as DomainQuery<V>>::is_cover_word(word, endpoint)
    }
    #[inline]
    fn is_cover_endpoint(lo: &&'e V, hi: &&'e V) -> bool {
        <V as DomainQuery<V>>::is_cover_query(lo, hi)
    }
}

#[cfg(feature = "alloc")]
impl<'e> DomainEndpoint<&'e str> for alloc::string::String {
    type Query = str;
    #[inline]
    fn as_query<'a>(endpoint: &'a &'e str) -> &'a str {
        endpoint
    }
    #[inline]
    fn cmp_word(word: &Self::Word, endpoint: &&'e str) -> Ordering {
        <Self as DomainQuery<str>>::cmp_word(word, endpoint)
    }
    #[inline]
    fn is_min_endpoint(endpoint: &&'e str) -> bool {
        <Self as DomainQuery<str>>::is_min_query(endpoint)
    }
    #[inline]
    fn is_max_endpoint(endpoint: &&'e str) -> bool {
        <Self as DomainQuery<str>>::is_max_query(endpoint)
    }
    #[inline]
    fn is_cover_word(word: &Self::Word, endpoint: &&'e str) -> bool {
        <Self as DomainQuery<str>>::is_cover_word(word, endpoint)
    }
    #[inline]
    fn is_cover_endpoint(lo: &&'e str, hi: &&'e str) -> bool {
        <Self as DomainQuery<str>>::is_cover_query(lo, hi)
    }
}

#[cfg(feature = "alloc")]
impl<'e> DomainEndpoint<&'e [u8]> for alloc::vec::Vec<u8> {
    type Query = [u8];
    #[inline]
    fn as_query<'a>(endpoint: &'a &'e [u8]) -> &'a [u8] {
        endpoint
    }
    #[inline]
    fn cmp_word(word: &Self::Word, endpoint: &&'e [u8]) -> Ordering {
        <Self as DomainQuery<[u8]>>::cmp_word(word, endpoint)
    }
    #[inline]
    fn is_min_endpoint(endpoint: &&'e [u8]) -> bool {
        <Self as DomainQuery<[u8]>>::is_min_query(endpoint)
    }
    #[inline]
    fn is_max_endpoint(endpoint: &&'e [u8]) -> bool {
        <Self as DomainQuery<[u8]>>::is_max_query(endpoint)
    }
    #[inline]
    fn is_cover_word(word: &Self::Word, endpoint: &&'e [u8]) -> bool {
        <Self as DomainQuery<[u8]>>::is_cover_word(word, endpoint)
    }
    #[inline]
    fn is_cover_endpoint(lo: &&'e [u8], hi: &&'e [u8]) -> bool {
        <Self as DomainQuery<[u8]>>::is_cover_query(lo, hi)
    }
}

// --------------------------------------------------- explicit range wrappers

/// Explicit query-type wrapper around any [`RangeBounds<Q>`], decoupling the
/// borrowed query type `Q` (and its lifetime) from the stored key type `K`.
#[derive(Clone, Copy, Debug)]
pub struct ByBounds<'a, Q: ?Sized, R> {
    range: R,
    _query: PhantomData<&'a Q>,
}

impl<Q: ?Sized, R> ByBounds<'_, Q, R> {
    /// Borrows the wrapped range.
    #[inline]
    pub const fn inner(&self) -> &R {
        &self.range
    }

    /// Unwraps the underlying range.
    #[inline]
    pub fn into_inner(self) -> R {
        self.range
    }
}

/// Wraps a [`RangeBounds<Q>`] with explicit borrowed query type `Q`.
#[inline]
pub const fn by_bounds<'a, Q: ?Sized, R: RangeBounds<Q>>(range: R) -> ByBounds<'a, Q, R> {
    ByBounds {
        range,
        _query: PhantomData,
    }
}

/// Zero-turbofish wrapper around any [`RangeBounds<E>`] whose endpoint type
/// `E` implements [`OrderedEndpoint`] or [`DomainEndpoint`].
#[derive(Clone, Copy, Debug)]
pub struct ByEndpointBounds<'a, E, R> {
    range: R,
    _endpoint: PhantomData<&'a E>,
}

impl<E, R> ByEndpointBounds<'_, E, R> {
    /// Borrows the wrapped range.
    #[inline]
    pub const fn inner(&self) -> &R {
        &self.range
    }

    /// Unwraps the underlying range.
    #[inline]
    pub fn into_inner(self) -> R {
        self.range
    }
}

/// Zero-turbofish endpoint range wrapper (for example `by_endpoint_bounds("a".."z")`).
#[inline]
pub const fn by_endpoint_bounds<'a, E, R: RangeBounds<E>>(range: R) -> ByEndpointBounds<'a, E, R> {
    ByEndpointBounds {
        range,
        _endpoint: PhantomData,
    }
}

// --------------------------------------------------------------- QueryRange

/// Borrowed zero-allocation interval query range over an [`IntervalKey`]
/// domain `V` (`[RANGE-BORROW]`).
pub trait QueryRange<V: IntervalKey> {
    /// Returns `true` iff this query range denotes the empty subset of `V`,
    /// without allocating.
    fn is_empty_query(&self) -> bool;

    /// Returns `true` iff `word` belongs to this query range.
    fn contains_word(&self, word: &V::Word) -> bool;

    /// Returns `true` iff this query range intersects `interval`, routing all
    /// endpoint word lookups through [`crate::WordCodec::with_word`] with zero
    /// heap allocation.
    fn intersects_interval(&self, interval: &Interval<V>) -> bool;
}

#[inline]
fn query_bounds_empty<V: DomainQuery<Q>, Q: ?Sized + Ord>(
    start: Bound<&Q>,
    end: Bound<&Q>,
) -> bool {
    if let Bound::Excluded(lo) = start
        && V::is_max_query(lo)
    {
        return true;
    }
    if let Bound::Excluded(hi) = end
        && V::is_min_query(hi)
    {
        return true;
    }
    match (start, end) {
        (Bound::Included(a), Bound::Included(b)) => a > b,
        (Bound::Included(a), Bound::Excluded(b)) | (Bound::Excluded(a), Bound::Included(b)) => {
            a >= b
        }
        (Bound::Excluded(a), Bound::Excluded(b)) => {
            a >= b || (!<V::Density as Density>::USES_SIDE_BITS && V::is_cover_query(a, b))
        }
        _ => false,
    }
}

#[inline]
fn query_bounds_contains_word<V: DomainQuery<Q>, Q: ?Sized + Ord>(
    start: Bound<&Q>,
    end: Bound<&Q>,
    word: &V::Word,
) -> bool {
    let lo_ok = match start {
        Bound::Unbounded => true,
        Bound::Included(a) => V::cmp_word(word, a).is_ge(),
        Bound::Excluded(a) => V::cmp_word(word, a).is_gt(),
    };
    if !lo_ok {
        return false;
    }
    match end {
        Bound::Unbounded => true,
        Bound::Included(b) => V::cmp_word(word, b).is_le(),
        Bound::Excluded(b) => V::cmp_word(word, b).is_lt(),
    }
}

#[inline]
fn query_bounds_intersects_interval<V: DomainQuery<Q>, Q: ?Sized + Ord>(
    start: Bound<&Q>,
    end: Bound<&Q>,
    interval: &Interval<V>,
) -> bool {
    if interval.is_empty() || query_bounds_empty::<V, Q>(start, end) {
        return false;
    }
    // Check interval.lo < query_end
    let lo_before_end = match (interval.lo(), end) {
        (Cut::Bottom, _) | (_, Bound::Unbounded) => true,
        (Cut::Top, _) => false,
        (Cut::Below(a), Bound::Included(b)) => a.with_word(|w| V::cmp_word(w, b).is_le()),
        (Cut::Below(a), Bound::Excluded(b))
        | (Cut::Above(a), Bound::Included(b) | Bound::Excluded(b)) => {
            a.with_word(|w| V::cmp_word(w, b).is_lt())
        }
    };
    if !lo_before_end {
        return false;
    }
    // Check query_start < interval.hi
    match (start, interval.hi()) {
        (Bound::Unbounded, _) | (_, Cut::Top) => true,
        (_, Cut::Bottom) => false,
        (Bound::Included(a), Cut::Below(b)) => b.with_word(|w| V::cmp_word(w, a).is_gt()),
        (Bound::Excluded(a), Cut::Below(b)) => b.with_word(|w| {
            V::cmp_word(w, a).is_gt()
                && (<V::Density as Density>::USES_SIDE_BITS || !V::is_cover_word(w, a))
        }),
        (Bound::Included(a), Cut::Above(b)) => b.with_word(|w| V::cmp_word(w, a).is_ge()),
        (Bound::Excluded(a), Cut::Above(b)) => b.with_word(|w| V::cmp_word(w, a).is_gt()),
    }
}

#[inline]
fn endpoint_bounds_empty<V: DomainEndpoint<E>, E>(start: Bound<&E>, end: Bound<&E>) -> bool {
    if let Bound::Excluded(lo) = start
        && V::is_max_endpoint(lo)
    {
        return true;
    }
    if let Bound::Excluded(hi) = end
        && V::is_min_endpoint(hi)
    {
        return true;
    }
    match (start, end) {
        (Bound::Included(a), Bound::Included(b)) => V::as_query(a) > V::as_query(b),
        (Bound::Included(a), Bound::Excluded(b)) | (Bound::Excluded(a), Bound::Included(b)) => {
            V::as_query(a) >= V::as_query(b)
        }
        (Bound::Excluded(a), Bound::Excluded(b)) => {
            V::as_query(a) >= V::as_query(b)
                || (!<V::Density as Density>::USES_SIDE_BITS && V::is_cover_endpoint(a, b))
        }
        _ => false,
    }
}

#[inline]
fn endpoint_bounds_contains_word<V: DomainEndpoint<E>, E>(
    start: Bound<&E>,
    end: Bound<&E>,
    word: &V::Word,
) -> bool {
    let lo_ok = match start {
        Bound::Unbounded => true,
        Bound::Included(a) => V::cmp_word(word, a).is_ge(),
        Bound::Excluded(a) => V::cmp_word(word, a).is_gt(),
    };
    if !lo_ok {
        return false;
    }
    match end {
        Bound::Unbounded => true,
        Bound::Included(b) => V::cmp_word(word, b).is_le(),
        Bound::Excluded(b) => V::cmp_word(word, b).is_lt(),
    }
}

#[inline]
fn endpoint_bounds_intersects_interval<V: DomainEndpoint<E>, E>(
    start: Bound<&E>,
    end: Bound<&E>,
    interval: &Interval<V>,
) -> bool {
    if interval.is_empty() || endpoint_bounds_empty::<V, E>(start, end) {
        return false;
    }
    let lo_before_end = match (interval.lo(), end) {
        (Cut::Bottom, _) | (_, Bound::Unbounded) => true,
        (Cut::Top, _) => false,
        (Cut::Below(a), Bound::Included(b)) => a.with_word(|w| V::cmp_word(w, b).is_le()),
        (Cut::Below(a), Bound::Excluded(b))
        | (Cut::Above(a), Bound::Included(b) | Bound::Excluded(b)) => {
            a.with_word(|w| V::cmp_word(w, b).is_lt())
        }
    };
    if !lo_before_end {
        return false;
    }
    match (start, interval.hi()) {
        (Bound::Unbounded, _) | (_, Cut::Top) => true,
        (_, Cut::Bottom) => false,
        (Bound::Included(a), Cut::Below(b)) => b.with_word(|w| V::cmp_word(w, a).is_gt()),
        (Bound::Excluded(a), Cut::Below(b)) => b.with_word(|w| {
            V::cmp_word(w, a).is_gt()
                && (<V::Density as Density>::USES_SIDE_BITS || !V::is_cover_word(w, a))
        }),
        (Bound::Included(a), Cut::Above(b)) => b.with_word(|w| V::cmp_word(w, a).is_ge()),
        (Bound::Excluded(a), Cut::Above(b)) => b.with_word(|w| V::cmp_word(w, a).is_gt()),
    }
}

impl<V: IntervalKey> QueryRange<V> for RangeFull {
    #[inline]
    fn is_empty_query(&self) -> bool {
        false
    }
    #[inline]
    fn contains_word(&self, _word: &V::Word) -> bool {
        true
    }
    #[inline]
    fn intersects_interval(&self, interval: &Interval<V>) -> bool {
        !interval.is_empty()
    }
}

impl<V: IntervalKey> QueryRange<V> for Interval<V> {
    #[inline]
    fn is_empty_query(&self) -> bool {
        self.is_empty()
    }
    #[inline]
    fn contains_word(&self, word: &V::Word) -> bool {
        let lo_ok = match self.lo() {
            Cut::Bottom => true,
            Cut::Below(a) => a.with_word(|w| w <= word),
            Cut::Above(a) => a.with_word(|w| w < word),
            Cut::Top => false,
        };
        if !lo_ok {
            return false;
        }
        match self.hi() {
            Cut::Bottom => false,
            Cut::Below(b) => b.with_word(|w| word < w),
            Cut::Above(b) => b.with_word(|w| word <= w),
            Cut::Top => true,
        }
    }
    #[inline]
    fn intersects_interval(&self, interval: &Interval<V>) -> bool {
        self.intersects(interval)
    }
}

impl<V: IntervalKey> QueryRange<V> for &Interval<V> {
    #[inline]
    fn is_empty_query(&self) -> bool {
        Interval::is_empty(self)
    }
    #[inline]
    fn contains_word(&self, word: &V::Word) -> bool {
        <Interval<V> as QueryRange<V>>::contains_word(self, word)
    }
    #[inline]
    fn intersects_interval(&self, interval: &Interval<V>) -> bool {
        Interval::intersects(self, interval)
    }
}

macro_rules! impl_query_range_std {
    ($($r:ty),* $(,)?) => {$(
        impl<V: DomainEndpoint<E>, E> QueryRange<V> for $r {
            #[inline]
            fn is_empty_query(&self) -> bool {
                endpoint_bounds_empty::<V, E>(self.start_bound(), self.end_bound())
            }
            #[inline]
            fn contains_word(&self, word: &V::Word) -> bool {
                endpoint_bounds_contains_word::<V, E>(self.start_bound(), self.end_bound(), word)
            }
            #[inline]
            fn intersects_interval(&self, interval: &Interval<V>) -> bool {
                endpoint_bounds_intersects_interval::<V, E>(
                    self.start_bound(),
                    self.end_bound(),
                    interval,
                )
            }
        }
    )*};
}

impl_query_range_std!(
    Range<E>,
    RangeInclusive<E>,
    RangeFrom<E>,
    RangeTo<E>,
    RangeToInclusive<E>,
    (Bound<E>, Bound<E>),
);

impl<V: DomainQuery<Q>, Q: ?Sized + Ord, R: RangeBounds<Q>> QueryRange<V> for ByBounds<'_, Q, R> {
    #[inline]
    fn is_empty_query(&self) -> bool {
        query_bounds_empty::<V, Q>(self.range.start_bound(), self.range.end_bound())
    }
    #[inline]
    fn contains_word(&self, word: &V::Word) -> bool {
        query_bounds_contains_word::<V, Q>(self.range.start_bound(), self.range.end_bound(), word)
    }
    #[inline]
    fn intersects_interval(&self, interval: &Interval<V>) -> bool {
        query_bounds_intersects_interval::<V, Q>(
            self.range.start_bound(),
            self.range.end_bound(),
            interval,
        )
    }
}

impl<V: DomainEndpoint<E>, E, R: RangeBounds<E>> QueryRange<V> for ByEndpointBounds<'_, E, R> {
    #[inline]
    fn is_empty_query(&self) -> bool {
        endpoint_bounds_empty::<V, E>(self.range.start_bound(), self.range.end_bound())
    }
    #[inline]
    fn contains_word(&self, word: &V::Word) -> bool {
        endpoint_bounds_contains_word::<V, E>(
            self.range.start_bound(),
            self.range.end_bound(),
            word,
        )
    }
    #[inline]
    fn intersects_interval(&self, interval: &Interval<V>) -> bool {
        endpoint_bounds_intersects_interval::<V, E>(
            self.range.start_bound(),
            self.range.end_bound(),
            interval,
        )
    }
}

// -------------------------------------------------- core-only OrderedRange

/// Endpoint adapter mapping a borrowed range endpoint `E` against a stored
/// ordered key type `Self` (`[ORD-RANGE-PARITY]`).
///
/// Available unconditionally in `#![no_std]` (`core` only); `alloc`, atomic
/// `Arc` (`target_has_atomic = "ptr"`), and `std` path/OS/C-string impls are
/// feature- and target-gated additively.
pub trait OrderedEndpoint<E>: Ord {
    /// Borrowed query type compared with `Self`.
    type Query: ?Sized + Ord;

    /// Borrows the query from `endpoint`.
    fn as_query(endpoint: &E) -> &Self::Query;

    /// Compares `self` against `endpoint`.
    fn cmp_endpoint(&self, endpoint: &E) -> Ordering;
}

impl<K: Ord> OrderedEndpoint<K> for K {
    type Query = K;
    #[inline]
    fn as_query(endpoint: &K) -> &K {
        endpoint
    }
    #[inline]
    fn cmp_endpoint(&self, endpoint: &K) -> Ordering {
        self.cmp(endpoint)
    }
}

impl<'e, K: Ord> OrderedEndpoint<&'e K> for K {
    type Query = K;
    #[inline]
    fn as_query<'a>(endpoint: &'a &'e K) -> &'a K {
        endpoint
    }
    #[inline]
    fn cmp_endpoint(&self, endpoint: &&'e K) -> Ordering {
        self.cmp(endpoint)
    }
}

#[cfg(feature = "alloc")]
mod alloc_endpoints {
    use super::OrderedEndpoint;
    use alloc::borrow::Cow;
    use alloc::boxed::Box;
    use alloc::rc::Rc;
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::cmp::Ordering;

    macro_rules! impl_borrowed_slice_endpoint {
        ($key:ty, $q:ty) => {
            impl<'e> OrderedEndpoint<&'e $q> for $key {
                type Query = $q;
                #[inline]
                fn as_query<'a>(endpoint: &'a &'e $q) -> &'a $q {
                    endpoint
                }
                #[inline]
                fn cmp_endpoint(&self, endpoint: &&'e $q) -> Ordering {
                    let s: &$q = self.as_ref();
                    s.cmp(endpoint)
                }
            }
        };
    }

    impl_borrowed_slice_endpoint!(String, str);
    impl_borrowed_slice_endpoint!(Box<str>, str);
    impl_borrowed_slice_endpoint!(Rc<str>, str);
    impl_borrowed_slice_endpoint!(Cow<'_, str>, str);

    impl_borrowed_slice_endpoint!(Vec<u8>, [u8]);
    impl_borrowed_slice_endpoint!(Box<[u8]>, [u8]);
    impl_borrowed_slice_endpoint!(Rc<[u8]>, [u8]);
    impl_borrowed_slice_endpoint!(Cow<'_, [u8]>, [u8]);

    impl<'e, T: Ord> OrderedEndpoint<&'e T> for Box<T> {
        type Query = T;
        #[inline]
        fn as_query<'a>(endpoint: &'a &'e T) -> &'a T {
            endpoint
        }
        #[inline]
        fn cmp_endpoint(&self, endpoint: &&'e T) -> Ordering {
            (**self).cmp(endpoint)
        }
    }

    impl<'e, T: Ord> OrderedEndpoint<&'e T> for Rc<T> {
        type Query = T;
        #[inline]
        fn as_query<'a>(endpoint: &'a &'e T) -> &'a T {
            endpoint
        }
        #[inline]
        fn cmp_endpoint(&self, endpoint: &&'e T) -> Ordering {
            (**self).cmp(endpoint)
        }
    }

    impl<'e, T: Ord + Clone> OrderedEndpoint<&'e T> for Cow<'_, T> {
        type Query = T;
        #[inline]
        fn as_query<'a>(endpoint: &'a &'e T) -> &'a T {
            endpoint
        }
        #[inline]
        fn cmp_endpoint(&self, endpoint: &&'e T) -> Ordering {
            (**self).cmp(endpoint)
        }
    }

    #[cfg(target_has_atomic = "ptr")]
    mod arc_endpoints {
        use super::OrderedEndpoint;
        use alloc::sync::Arc;
        use core::cmp::Ordering;

        impl<'e> OrderedEndpoint<&'e str> for Arc<str> {
            type Query = str;
            #[inline]
            fn as_query<'a>(endpoint: &'a &'e str) -> &'a str {
                endpoint
            }
            #[inline]
            fn cmp_endpoint(&self, endpoint: &&'e str) -> Ordering {
                self.as_ref().cmp(endpoint)
            }
        }

        impl<'e> OrderedEndpoint<&'e [u8]> for Arc<[u8]> {
            type Query = [u8];
            #[inline]
            fn as_query<'a>(endpoint: &'a &'e [u8]) -> &'a [u8] {
                endpoint
            }
            #[inline]
            fn cmp_endpoint(&self, endpoint: &&'e [u8]) -> Ordering {
                self.as_ref().cmp(endpoint)
            }
        }

        impl<'e, T: Ord> OrderedEndpoint<&'e T> for Arc<T> {
            type Query = T;
            #[inline]
            fn as_query<'a>(endpoint: &'a &'e T) -> &'a T {
                endpoint
            }
            #[inline]
            fn cmp_endpoint(&self, endpoint: &&'e T) -> Ordering {
                (**self).cmp(endpoint)
            }
        }
    }
}

#[cfg(feature = "std")]
mod std_endpoints {
    use super::OrderedEndpoint;
    use alloc::borrow::Cow;
    use alloc::boxed::Box;
    use alloc::rc::Rc;
    use core::cmp::Ordering;
    use std::ffi::{CStr, CString, OsStr, OsString};
    use std::path::{Path, PathBuf};

    macro_rules! impl_std_endpoint {
        ($key:ty, $q:ty) => {
            impl<'e> OrderedEndpoint<&'e $q> for $key {
                type Query = $q;
                #[inline]
                fn as_query<'a>(endpoint: &'a &'e $q) -> &'a $q {
                    endpoint
                }
                #[inline]
                fn cmp_endpoint(&self, endpoint: &&'e $q) -> Ordering {
                    let s: &$q = self.as_ref();
                    s.cmp(endpoint)
                }
            }
        };
    }

    impl_std_endpoint!(PathBuf, Path);
    impl_std_endpoint!(Box<Path>, Path);
    impl_std_endpoint!(Rc<Path>, Path);
    impl_std_endpoint!(Cow<'_, Path>, Path);

    impl_std_endpoint!(OsString, OsStr);
    impl_std_endpoint!(Box<OsStr>, OsStr);
    impl_std_endpoint!(Rc<OsStr>, OsStr);
    impl_std_endpoint!(Cow<'_, OsStr>, OsStr);

    impl_std_endpoint!(CString, CStr);
    impl_std_endpoint!(Box<CStr>, CStr);
    impl_std_endpoint!(Rc<CStr>, CStr);
    impl_std_endpoint!(Cow<'_, CStr>, CStr);

    #[cfg(target_has_atomic = "ptr")]
    mod arc_std_endpoints {
        use super::OrderedEndpoint;
        use alloc::sync::Arc;
        use core::cmp::Ordering;
        use std::ffi::{CStr, OsStr};
        use std::path::Path;

        impl<'e> OrderedEndpoint<&'e Path> for Arc<Path> {
            type Query = Path;
            #[inline]
            fn as_query<'a>(endpoint: &'a &'e Path) -> &'a Path {
                endpoint
            }
            #[inline]
            fn cmp_endpoint(&self, endpoint: &&'e Path) -> Ordering {
                self.as_ref().cmp(endpoint)
            }
        }

        impl<'e> OrderedEndpoint<&'e OsStr> for Arc<OsStr> {
            type Query = OsStr;
            #[inline]
            fn as_query<'a>(endpoint: &'a &'e OsStr) -> &'a OsStr {
                endpoint
            }
            #[inline]
            fn cmp_endpoint(&self, endpoint: &&'e OsStr) -> Ordering {
                self.as_ref().cmp(endpoint)
            }
        }

        impl<'e> OrderedEndpoint<&'e CStr> for Arc<CStr> {
            type Query = CStr;
            #[inline]
            fn as_query<'a>(endpoint: &'a &'e CStr) -> &'a CStr {
                endpoint
            }
            #[inline]
            fn cmp_endpoint(&self, endpoint: &&'e CStr) -> Ordering {
                self.as_ref().cmp(endpoint)
            }
        }
    }
}

/// Borrowed range predicate over ordered collection keys `K`
/// (`[ORD-RANGE-PARITY]`).
///
/// Decouples query lifetimes from stored key lifetimes (allowing `&'static str`
/// collections to be queried with short-lived `&str` prefixes via [`by_bounds`])
/// and detects inverted or `(Excluded(x), Excluded(x))` bounds to preserve
/// `BTreeMap` panic parity.
pub trait OrderedRange<K: ?Sized> {
    /// Returns `true` iff `key` satisfies the lower bound.
    fn satisfies_start(&self, key: &K) -> bool;

    /// Returns `true` iff `key` satisfies the upper bound.
    fn satisfies_end(&self, key: &K) -> bool;

    /// Returns `true` iff the bounds are invalid (`start > end` or
    /// `(Excluded(x), Excluded(x))`).
    fn is_invalid_bounds(&self) -> bool;

    /// Returns `true` iff `key` satisfies both bounds.
    #[inline]
    fn contains_key(&self, key: &K) -> bool {
        self.satisfies_start(key) && self.satisfies_end(key)
    }
}

#[inline]
fn ordered_bounds_invalid<Q: ?Sized + Ord>(start: Bound<&Q>, end: Bound<&Q>) -> bool {
    match (start, end) {
        (Bound::Included(a) | Bound::Excluded(a), Bound::Included(b))
        | (Bound::Included(a), Bound::Excluded(b)) => a > b,
        (Bound::Excluded(a), Bound::Excluded(b)) => a >= b,
        _ => false,
    }
}

impl<K: ?Sized> OrderedRange<K> for RangeFull {
    #[inline]
    fn satisfies_start(&self, _key: &K) -> bool {
        true
    }
    #[inline]
    fn satisfies_end(&self, _key: &K) -> bool {
        true
    }
    #[inline]
    fn is_invalid_bounds(&self) -> bool {
        false
    }
}

macro_rules! impl_ordered_range_std {
    ($($r:ty),* $(,)?) => {$(
        impl<K: OrderedEndpoint<E>, E> OrderedRange<K> for $r {
            #[inline]
            fn satisfies_start(&self, key: &K) -> bool {
                match self.start_bound() {
                    Bound::Unbounded => true,
                    Bound::Included(a) => key.cmp_endpoint(a).is_ge(),
                    Bound::Excluded(a) => key.cmp_endpoint(a).is_gt(),
                }
            }
            #[inline]
            fn satisfies_end(&self, key: &K) -> bool {
                match self.end_bound() {
                    Bound::Unbounded => true,
                    Bound::Included(b) => key.cmp_endpoint(b).is_le(),
                    Bound::Excluded(b) => key.cmp_endpoint(b).is_lt(),
                }
            }
            #[inline]
            fn is_invalid_bounds(&self) -> bool {
                let start = match self.start_bound() {
                    Bound::Included(a) => Bound::Included(K::as_query(a)),
                    Bound::Excluded(a) => Bound::Excluded(K::as_query(a)),
                    Bound::Unbounded => Bound::Unbounded,
                };
                let end = match self.end_bound() {
                    Bound::Included(b) => Bound::Included(K::as_query(b)),
                    Bound::Excluded(b) => Bound::Excluded(K::as_query(b)),
                    Bound::Unbounded => Bound::Unbounded,
                };
                ordered_bounds_invalid(start, end)
            }
        }
    )*};
}

impl_ordered_range_std!(
    Range<E>,
    RangeInclusive<E>,
    RangeFrom<E>,
    RangeTo<E>,
    RangeToInclusive<E>,
    (Bound<E>, Bound<E>),
);

impl<K: ?Sized + Borrow<Q>, Q: ?Sized + Ord, R: RangeBounds<Q>> OrderedRange<K>
    for ByBounds<'_, Q, R>
{
    #[inline]
    fn satisfies_start(&self, key: &K) -> bool {
        match self.range.start_bound() {
            Bound::Unbounded => true,
            Bound::Included(a) => key.borrow() >= a,
            Bound::Excluded(a) => key.borrow() > a,
        }
    }
    #[inline]
    fn satisfies_end(&self, key: &K) -> bool {
        match self.range.end_bound() {
            Bound::Unbounded => true,
            Bound::Included(b) => key.borrow() <= b,
            Bound::Excluded(b) => key.borrow() < b,
        }
    }
    #[inline]
    fn is_invalid_bounds(&self) -> bool {
        ordered_bounds_invalid(self.range.start_bound(), self.range.end_bound())
    }
}

impl<K: OrderedEndpoint<E>, E, R: RangeBounds<E>> OrderedRange<K> for ByEndpointBounds<'_, E, R> {
    #[inline]
    fn satisfies_start(&self, key: &K) -> bool {
        match self.range.start_bound() {
            Bound::Unbounded => true,
            Bound::Included(a) => key.cmp_endpoint(a).is_ge(),
            Bound::Excluded(a) => key.cmp_endpoint(a).is_gt(),
        }
    }
    #[inline]
    fn satisfies_end(&self, key: &K) -> bool {
        match self.range.end_bound() {
            Bound::Unbounded => true,
            Bound::Included(b) => key.cmp_endpoint(b).is_le(),
            Bound::Excluded(b) => key.cmp_endpoint(b).is_lt(),
        }
    }
    #[inline]
    fn is_invalid_bounds(&self) -> bool {
        let start = match self.range.start_bound() {
            Bound::Included(a) => Bound::Included(K::as_query(a)),
            Bound::Excluded(a) => Bound::Excluded(K::as_query(a)),
            Bound::Unbounded => Bound::Unbounded,
        };
        let end = match self.range.end_bound() {
            Bound::Included(b) => Bound::Included(K::as_query(b)),
            Bound::Excluded(b) => Bound::Excluded(K::as_query(b)),
            Bound::Unbounded => Bound::Unbounded,
        };
        ordered_bounds_invalid(start, end)
    }
}
