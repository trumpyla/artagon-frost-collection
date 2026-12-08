use core::fmt;
use core::hash::{Hash, Hasher};

use crate::__private::sealed;
use crate::read::{
    BatchContains, BatchMultimapSliceRef, BatchValueRef, Cardinality, ContiguousSlice, DequeRead,
    ElementType, Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef, LookupValue, MapTypes,
    MultimapSliceRef, OrderedElements, OrderedEntries, PriorityRead, RangeElements, RangeEntries,
    SetContains, SetGet, TwoSlices, ValueElements, ValueRef,
};

/// Backends Frost has audited for use inside [`Frozen<B>`].
///
/// A backend is eligible when no operation reachable through `&B` changes its
/// structure (membership, order, length) and when its `Clone` does not share
/// structure with a mutable alias. `Eligible` uses a workspace-convention seal
/// (`frost_core::__private::sealed::Eligible`): downstream crates depending on
/// the supported `frost-collections` facade cannot add backends to `Frozen<B>`;
/// they define their own frozen type and implement the open
/// [`read`](mod@crate::read) traits for it. No `unsafe` code relies on this
/// convention seal for soundness.
///
/// Eligibility gates *constructors* that do not start from an owned mutable
/// backend (`Default` and `FromIterator`) as well as publication via
/// [`SnapshotValue`]. Every other construction path is a curated
/// [`FreezeWith`](crate::FreezeWith) implementation.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an audited `Eligible` backend for `Frozen<B>`",
    note = "live concurrent collections and unaudited foreign types cannot be sealed in `Frozen<B>`"
)]
pub trait Eligible: sealed::Eligible {}

/// A collection whose structure remains frozen while shared across threads.
///
/// This workspace-convention sealed marker covers [`Frozen<B>`] for every
/// [`Eligible`] backend and Frost's frozen collection families across Tier 2
/// engine crates. With the `domain` feature it also covers the built-in scope
/// identity tags (`()`, the integer types and, with `alloc`, `String`), so a
/// `Scoped` collection can name its scope. For supported `frost-collections`
/// facade dependents, it
/// prevents publishing a live concurrent collection or an ordinary mutable
/// backend in `SnapshotStore`. Freezing is structural: stored values may still
/// use interior mutability. No `unsafe` code relies on this convention seal for
/// soundness.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be published in `SnapshotStore`",
    note = "freeze mutable collections first; live concurrent and unnormalized collections do not implement `SnapshotValue`"
)]
pub trait SnapshotValue: sealed::SnapshotValue {}

/// Marker for a frozen bimap side safe to publish inside a
/// [`BimapEngine`](crate::bimap::BimapEngine) snapshot.
/// `BimapEngine<LS, RS>` is a [`SnapshotValue`] when both sides implement it.
///
/// Governed by the same workspace-convention seal as [`SnapshotValue`] (for
/// supported `frost-collections` facade dependents; no `unsafe` code relies on
/// this convention seal).
pub trait SnapshotBimapSide: sealed::SnapshotBimapSide {}

impl<B: Eligible> sealed::SnapshotValue for Frozen<B> {}
impl<B: Eligible> SnapshotValue for Frozen<B> {}

/// Exact-backend frozen wrapper: backend `B` behind a read-only API.
///
/// * **Semantics are the backend's own.** `Frozen<BTreeMap<K, V>>` iterates,
///   compares and deduplicates exactly as `BTreeMap` does, including
///   unspecified behaviour such as which duplicate key `BTreeMap::from_iter`
///   keeps. Family types (`family::FrozenOrderedMap` and friends, available
///   with `alloc`) are where Frost's own contracts apply.
/// * **No `Deref<Target = B>`, no `as_backend()`.** A shared reference to some
///   backends exposes mutation. Contiguous sequences instead implement
///   [`ContiguousSlice`] and deref to `[T]`.
/// * **Leaving is explicit.** [`into_inner`](Self::into_inner) consumes the
///   wrapper and returns the mutable backend.
/// * No `#[repr(transparent)]`: layout is not part of the API.
///
/// Compile-time guarantees (each block must fail to compile):
///
/// ```compile_fail,E0599
/// # extern crate frost_core as frost;
/// // `Default`/`FromIterator` exist only for audited (`Eligible`) backends.
/// #[derive(Default)]
/// struct Mine;
/// let _ = frost::Frozen::<Mine>::default();
/// ```
#[cfg_attr(
    feature = "std",
    doc = r"
```compile_fail,E0614
# extern crate frost_core as frost;
use frost::prelude::*;
use std::collections::HashMap;
let f = HashMap::from([(1, 2)]).seal();
let _: &HashMap<i32, i32> = &*f; // no Deref to the backend
```

```compile_fail,E0599
# extern crate frost_core as frost;
use frost::prelude::*;
use std::collections::HashMap;
let mut f = HashMap::from([(1, 2)]).seal();
let _ = f.get_mut(&1); // no `&mut V`
```
"
)]
#[cfg_attr(
    feature = "alloc",
    doc = r"
```compile_fail,E0277
# extern crate frost_core as frost;
use frost::write::Push;
fn push_any<C: Push<Item = i32>>(c: &mut C) { c.push(1) }
let mut f = frost::SealExt::seal(vec![1]);
push_any(&mut f); // mutation traits are not forwarded
```
"
)]
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Frozen<B> {
    inner: B,
}

impl<B> Frozen<B> {
    /// Crate-internal constructor used by audited freeze plans only.
    #[inline]
    pub(crate) const fn new_unchecked(inner: B) -> Self {
        Self { inner }
    }

    /// Crate-internal shared access for backend modules and workspace adapters.
    #[inline]
    pub(crate) const fn backend(&self) -> &B {
        &self.inner
    }

    /// Consume the frozen wrapper and return the backend, mutable again.
    /// No allocation or rebuilding. Only `B` itself moves; for an inline
    /// backend such as an array, that move includes the inline elements.
    #[inline]
    #[must_use]
    pub fn into_inner(self) -> B {
        self.inner
    }

    /// Number of elements or entries.
    #[inline]
    pub fn len(&self) -> usize
    where
        B: Len,
    {
        self.inner.len()
    }

    /// `true` when empty.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        B: Len,
    {
        self.inner.is_empty()
    }

    /// Heap priority element.
    #[inline]
    pub fn peek(&self) -> Option<&B::Item>
    where
        B: PriorityRead,
    {
        self.inner.peek()
    }
}

impl<B: Eligible + ContiguousSlice> core::ops::Deref for Frozen<B> {
    type Target = [B::Item];

    #[inline]
    fn deref(&self) -> &[B::Item] {
        self.inner.as_slice()
    }
}

impl<B: Eligible + ContiguousSlice> AsRef<[B::Item]> for Frozen<B> {
    #[inline]
    fn as_ref(&self) -> &[B::Item] {
        self.inner.as_slice()
    }
}

impl<B: fmt::Debug> fmt::Debug for Frozen<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Frozen").field(&self.inner).finish()
    }
}

// `Hash` is forwarded explicitly so it exists exactly when `B: Hash`.
impl<B: Hash> Hash for Frozen<B> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.inner.hash(state);
    }
}

impl<B: Eligible + Default> Default for Frozen<B> {
    fn default() -> Self {
        Self::new_unchecked(B::default())
    }
}

/// Builds the backend with **its own** `FromIterator` semantics.
impl<B, A> FromIterator<A> for Frozen<B>
where
    B: Eligible + FromIterator<A>,
{
    fn from_iter<I: IntoIterator<Item = A>>(iter: I) -> Self {
        Self::new_unchecked(B::from_iter(iter))
    }
}

impl<B: IntoIterator> IntoIterator for Frozen<B> {
    type Item = B::Item;
    type IntoIter = B::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_iter()
    }
}

#[allow(
    clippy::into_iter_without_iter,
    reason = "`iter()` is inherent per backend or via extension trait; a generic one would collide"
)]
impl<'a, B> IntoIterator for &'a Frozen<B>
where
    &'a B: IntoIterator,
{
    type Item = <&'a B as IntoIterator>::Item;
    type IntoIter = <&'a B as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&self.inner).into_iter()
    }
}

// ---------------------------------------------------------------------------
// Read capabilities forward unconditionally: a `Frozen<B>` only exists for
// audited `B`, and every read trait is read-only by construction. Mutation
// traits (`crate::write`) are never forwarded.
// ---------------------------------------------------------------------------

impl<B: Len> Len for Frozen<B> {
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl<B: Cardinality> Cardinality for Frozen<B> {
    fn cardinality(&self) -> u64 {
        self.inner.cardinality()
    }
}

impl<B: ElementType> ElementType for Frozen<B> {
    type Item = B::Item;
}

impl<B: Elements> Elements for Frozen<B> {
    type Iter<'a>
        = B::Iter<'a>
    where
        Self: 'a;
    fn elements(&self) -> Self::Iter<'_> {
        self.inner.elements()
    }
}

impl<B: ValueElements> ValueElements for Frozen<B> {
    type Values<'a>
        = B::Values<'a>
    where
        Self: 'a;

    fn values(&self) -> Self::Values<'_> {
        self.inner.values()
    }
}

impl<B: ValueRef<Q>, Q: ?Sized> ValueRef<Q> for Frozen<B> {
    type Value = B::Value;

    fn get_ref(&self, query: &Q) -> Option<&Self::Value> {
        self.inner.get_ref(query)
    }
}

impl<B: LookupValue<Q>, Q: ?Sized> LookupValue<Q> for Frozen<B> {
    type Value = B::Value;

    fn get_value(&self, query: &Q) -> Option<Self::Value> {
        self.inner.get_value(query)
    }
}

impl<B: MapTypes> MapTypes for Frozen<B> {
    type Key = B::Key;
    type Value = B::Value;
}

impl<B: LookupRef<Q>, Q: ?Sized> LookupRef<Q> for Frozen<B> {
    fn get_key_value(&self, query: &Q) -> Option<(&B::Key, &B::Value)> {
        self.inner.get_key_value(query)
    }
    fn get(&self, query: &Q) -> Option<&B::Value> {
        self.inner.get(query)
    }
}

impl<B: Entries> Entries for Frozen<B> {
    type Iter<'a>
        = B::Iter<'a>
    where
        Self: 'a;
    fn entries(&self) -> Self::Iter<'_> {
        self.inner.entries()
    }
}

impl<B: OrderedEntries> OrderedEntries for Frozen<B> {
    fn first_key_value(&self) -> Option<(&B::Key, &B::Value)> {
        self.inner.first_key_value()
    }
    fn last_key_value(&self) -> Option<(&B::Key, &B::Value)> {
        self.inner.last_key_value()
    }
}

impl<B: RangeEntries<Q>, Q: ?Sized> RangeEntries<Q> for Frozen<B> {
    type Range<'a>
        = B::Range<'a>
    where
        Self: 'a;
    fn range_entries<R: core::ops::RangeBounds<Q>>(&self, range: R) -> Self::Range<'_> {
        self.inner.range_entries(range)
    }
}

impl<B: SetContains<Q>, Q: ?Sized> SetContains<Q> for Frozen<B> {
    fn contains(&self, query: &Q) -> bool {
        self.inner.contains(query)
    }
}

// Batch reads forward every method, so a backend's own batch dispatch (and
// its pre-write length check) is kept.
impl<B: BatchContains<Q>, Q: ?Sized> BatchContains<Q> for Frozen<B> {
    #[track_caller]
    fn contains_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        self.inner.contains_ref_batch(queries, out);
    }
    fn count_ref_present(&self, queries: &[&Q]) -> usize {
        self.inner.count_ref_present(queries)
    }
    #[track_caller]
    fn contains_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        self.inner.contains_batch(queries, out);
    }
    fn count_present(&self, queries: &[Q]) -> usize
    where
        Q: Sized,
    {
        self.inner.count_present(queries)
    }
}

impl<B: BatchValueRef<Q>, Q: ?Sized> BatchValueRef<Q> for Frozen<B> {
    #[track_caller]
    fn get_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [Option<&'a Self::Value>]) {
        self.inner.get_ref_batch(queries, out);
    }
    #[track_caller]
    fn get_batch<'a>(&'a self, queries: &[Q], out: &mut [Option<&'a Self::Value>])
    where
        Q: Sized,
    {
        self.inner.get_batch(queries, out);
    }
}

impl<B: MultimapSliceRef<Q>, Q: ?Sized> MultimapSliceRef<Q> for Frozen<B> {
    type Value = B::Value;

    fn get_values(&self, query: &Q) -> &[Self::Value] {
        self.inner.get_values(query)
    }
}

impl<B: BatchMultimapSliceRef<Q>, Q: ?Sized> BatchMultimapSliceRef<Q> for Frozen<B> {
    #[track_caller]
    fn get_values_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [&'a [Self::Value]]) {
        self.inner.get_values_ref_batch(queries, out);
    }
    #[track_caller]
    fn get_values_batch<'a>(&'a self, queries: &[Q], out: &mut [&'a [Self::Value]])
    where
        Q: Sized,
    {
        self.inner.get_values_batch(queries, out);
    }
}

impl<B: SetGet<Q>, Q: ?Sized> SetGet<Q> for Frozen<B> {
    fn get(&self, query: &Q) -> Option<&B::Item> {
        self.inner.get(query)
    }
}

impl<B: OrderedElements> OrderedElements for Frozen<B> {
    fn first_element(&self) -> Option<&B::Item> {
        self.inner.first_element()
    }
    fn last_element(&self) -> Option<&B::Item> {
        self.inner.last_element()
    }
}

impl<B: RangeElements<Q>, Q: ?Sized> RangeElements<Q> for Frozen<B> {
    type Range<'a>
        = B::Range<'a>
    where
        Self: 'a;
    fn range_elements<R: core::ops::RangeBounds<Q>>(&self, range: R) -> Self::Range<'_> {
        self.inner.range_elements(range)
    }
}

impl<B: DequeRead> DequeRead for Frozen<B> {
    fn front(&self) -> Option<&B::Item> {
        self.inner.front()
    }
    fn back(&self) -> Option<&B::Item> {
        self.inner.back()
    }
}

impl<B: TwoSlices> TwoSlices for Frozen<B> {
    fn as_slices(&self) -> (&[B::Item], &[B::Item]) {
        self.inner.as_slices()
    }
}

impl<B: PriorityRead> PriorityRead for Frozen<B> {
    fn peek(&self) -> Option<&B::Item> {
        self.inner.peek()
    }
}

impl<B: IndexedEntries> IndexedEntries for Frozen<B> {
    fn get_index(&self, index: usize) -> Option<(&B::Key, &B::Value)> {
        self.inner.get_index(index)
    }
}

impl<B: IndexOf<Q>, Q: ?Sized> IndexOf<Q> for Frozen<B> {
    fn get_index_of(&self, query: &Q) -> Option<usize> {
        self.inner.get_index_of(query)
    }
}
