//! Read capabilities and snapshot admission for the `frost-domain` regions
//! [`Interval`], [`Scoped`] and [`ProductRegion`].
//!
//! `frost-domain` is a Tier 0 leaf and cannot name this crate's traits, so
//! the implementations of [`SetContains`], [`BatchContains`] and
//! [`SnapshotValue`] for its types are here, behind the `domain` feature.
//!
//! # Membership
//!
//! | Type | Query | Answer |
//! |---|---|---|
//! | `Interval<V>` | `V` | `Interval::contains` |
//! | `Interval<String>` (`alloc`) | `str` | `Interval::contains_query` |
//! | `Interval<Vec<u8>>` (`alloc`) | `[u8]` | `Interval::contains_query` |
//! | `Scoped<C, S>` | any `Q` with `C: SetContains<Q>` | membership in `C` |
//! | `ProductRegion<A, B>` | `(A::Value, B::Value)` | `Region::contains` |
//!
//! No membership query allocates. Batch methods check the two slice lengths
//! before they read a query or write a slot; `Scoped` forwards each batch
//! method to its collection, so that collection's own batch dispatch runs.
//!
//! # Scopes (`[CTX-KEY]`)
//!
//! Membership has one scoped operand: the query carries no scope, so there is
//! no second scope to compare, and `Scoped` answers for its own collection
//! only. An operation with two scoped operands stays the scope-checked
//! `Scoped::try_*` family of `frost-domain`, which compares the scopes before
//! any empty or identity shortcut.
//!
//! # `Region` and `BooleanRegion`
//!
//! Both traits and the three types belong to `frost-domain`, so the orphan
//! rule (`E0117`) rejects an implementation of either trait in this crate.
//! `frost-domain` implements `Region` for `Interval<V>` and
//! `ProductRegion<A, B>` itself. `Scoped<C, S>` has no `Region`
//! implementation: `Region::intersection` cannot report a scope mismatch.
//!
//! # Snapshots
//!
//! An interval is an immutable pair of cuts. `Scoped` and `ProductRegion` are
//! snapshot values exactly when their components are, so a mutable or live
//! component is rejected at every depth. For `Scoped<C, S>` both the
//! collection `C` and the scope `S` must be snapshot values. The built-in
//! identity tags (`()`, the integer types and, with `alloc`, `String`) are
//! immutable values and are snapshot values. A user-defined scope is rejected
//! even when it is `Clone + Eq`, because it may hold a live, shared
//! collection:
//!
//! ```compile_fail,E0277
//! use frost_core::SnapshotValue;
//! use frost_domain::{Interval, ScopeId, Scoped};
//!
//! #[derive(Clone, PartialEq, Eq)]
//! struct LiveScope(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);
//! impl ScopeId for LiveScope {}
//!
//! fn snapshot<T: SnapshotValue>() {}
//! snapshot::<Scoped<Interval<u8>, LiveScope>>();
//! ```

#[cfg(feature = "alloc")]
use alloc::{string::String, vec::Vec};

use frost_domain::{Interval, OrderedDomain, ProductRegion, Region, ScopeId, Scoped};

use crate::__private::sealed;
use crate::frozen::SnapshotValue;
use crate::read::{BatchContains, SetContains};

// ---------------------------------------------------------------------------
// Interval<V>
// ---------------------------------------------------------------------------

/// Every ordered domain, including continuum and order-only carriers.
impl<V: OrderedDomain> SetContains<V> for Interval<V> {
    #[inline]
    fn contains(&self, query: &V) -> bool {
        Self::contains(self, query)
    }
}

impl<V: OrderedDomain> BatchContains<V> for Interval<V> {}

/// Borrowed membership: compares the stored bounds with `query` in place.
#[cfg(feature = "alloc")]
impl SetContains<str> for Interval<String> {
    #[inline]
    fn contains(&self, query: &str) -> bool {
        self.contains_query(query)
    }
}

#[cfg(feature = "alloc")]
impl BatchContains<str> for Interval<String> {}

/// Borrowed membership: compares the stored bounds with `query` in place.
#[cfg(feature = "alloc")]
impl SetContains<[u8]> for Interval<Vec<u8>> {
    #[inline]
    fn contains(&self, query: &[u8]) -> bool {
        self.contains_query(query)
    }
}

#[cfg(feature = "alloc")]
impl BatchContains<[u8]> for Interval<Vec<u8>> {}

impl<V> sealed::SnapshotValue for Interval<V> {}
impl<V> SnapshotValue for Interval<V> {}

// ---------------------------------------------------------------------------
// Scoped<C, S>
// ---------------------------------------------------------------------------

/// Membership in the scoped collection. The query has no scope to compare.
impl<C, S, Q> SetContains<Q> for Scoped<C, S>
where
    C: SetContains<Q>,
    S: ScopeId,
    Q: ?Sized,
{
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        self.inner().contains(query)
    }
}

// Every method forwards, so the collection's own batch dispatch (and its
// pre-write length check) is kept.
impl<C, S, Q> BatchContains<Q> for Scoped<C, S>
where
    C: BatchContains<Q>,
    S: ScopeId,
    Q: ?Sized,
{
    #[track_caller]
    fn contains_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        self.inner().contains_ref_batch(queries, out);
    }
    fn count_ref_present(&self, queries: &[&Q]) -> usize {
        self.inner().count_ref_present(queries)
    }
    #[track_caller]
    fn contains_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        self.inner().contains_batch(queries, out);
    }
    fn count_present(&self, queries: &[Q]) -> usize
    where
        Q: Sized,
    {
        self.inner().count_present(queries)
    }
}

impl<C: SnapshotValue, S: ScopeId + SnapshotValue> sealed::SnapshotValue for Scoped<C, S> {}
impl<C: SnapshotValue, S: ScopeId + SnapshotValue> SnapshotValue for Scoped<C, S> {}

/// Built-in identity scope tags: immutable values with no shared state.
macro_rules! snapshot_scope_tags {
    ($($tag:ty),* $(,)?) => {$(
        impl sealed::SnapshotValue for $tag {}
        impl SnapshotValue for $tag {}
    )*};
}

snapshot_scope_tags!(
    (),
    u8,
    u16,
    u32,
    u64,
    u128,
    usize,
    i8,
    i16,
    i32,
    i64,
    i128,
    isize
);

#[cfg(feature = "alloc")]
snapshot_scope_tags!(String);

// ---------------------------------------------------------------------------
// ProductRegion<A, B>
// ---------------------------------------------------------------------------

/// A pair is a member when each side holds its component. The empty product
/// holds no pair.
impl<A: Region, B: Region> SetContains<(A::Value, B::Value)> for ProductRegion<A, B> {
    #[inline]
    fn contains(&self, query: &(A::Value, B::Value)) -> bool {
        Region::contains(self, query)
    }
}

impl<A: Region, B: Region> BatchContains<(A::Value, B::Value)> for ProductRegion<A, B> {}

impl<A: SnapshotValue, B: SnapshotValue> sealed::SnapshotValue for ProductRegion<A, B> {}
impl<A: SnapshotValue, B: SnapshotValue> SnapshotValue for ProductRegion<A, B> {}
