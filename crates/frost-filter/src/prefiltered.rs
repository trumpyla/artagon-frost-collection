//! Verified composition of an approximate filter with an exact snapshot.

use alloc::vec::Vec;
use core::{error::Error, fmt};
use frost_core::__private::{rejected, sealed};
use frost_core::read::{
    BatchContains, BatchValueRef, ElementType, Elements, Entries, Len, LookupRef, MapTypes,
    MayContain, SetContains, SetGet, ValueRef, check_batch_len,
};
use frost_core::{Rejected, SnapshotValue};

use crate::FilterError;

/// Reason an exact collection could not be paired with a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PrefilterError {
    /// Collecting build keys or constructing the filter failed.
    FilterBuild(FilterError),
    /// The filter reported a definite negative for a key in the exact collection.
    MissingExactKey,
}

impl fmt::Display for PrefilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FilterBuild(error) => write!(f, "could not build prefilter: {error}"),
            Self::MissingExactKey => f.write_str("prefilter excludes an exact key"),
        }
    }
}

impl Error for PrefilterError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::FilterBuild(error) => Some(error),
            Self::MissingExactKey => None,
        }
    }
}

/// An exact snapshot with a verified approximate membership filter.
///
/// Constructors check that the filter covers every stored key, including when a
/// caller supplies the builder. A negative skips the exact lookup. A positive
/// always needs confirmation in the exact collection.
///
/// The filter must retain its coverage while paired. For each accelerated query
/// type, filter probes and exact reads must use the same key equivalence: a
/// borrowed spelling of a stored key must probe like the stored key itself.
/// Use [`inner`](Self::inner) for query relations outside that contract.
/// Traversal comes directly from the collection; `SetGet::get` short-circuits
/// negatives through the filter before confirming stored representatives.
///
/// Both parts must be snapshots for the pair to be publishable.
///
/// ```
/// use frost_core::{Frozen, SnapshotValue};
/// use frost_filter::Prefiltered;
/// fn snapshot<T: SnapshotValue>() {}
/// snapshot::<Prefiltered<Frozen<[u8; 1]>, Frozen<[u8; 2]>>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::{Frozen, SnapshotValue};
/// use frost_filter::Prefiltered;
/// use std::collections::BTreeSet;
/// fn snapshot<T: SnapshotValue>() {}
/// snapshot::<Prefiltered<Frozen<[u8; 1]>, BTreeSet<u8>>>();
/// ```
///
/// Exact reads require a snapshot even when the wrapper appears only as a type.
///
/// ```compile_fail,E0277
/// use frost_core::read::{MayContain, SetContains};
/// use frost_filter::Prefiltered;
/// use std::collections::BTreeSet;
/// fn contains<F: MayContain<u8>>(p: &Prefiltered<F, BTreeSet<u8>>) {
///     SetContains::contains(p, &0);
/// }
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::{MayContain, ValueRef};
/// use frost_filter::Prefiltered;
/// fn value<F: MayContain<u8>, C: ValueRef<u8>>(p: &Prefiltered<F, C>) {
///     ValueRef::get_ref(p, &0);
/// }
/// ```
///
/// ```compile_fail,E0277
/// use core::ops::DerefMut;
/// use frost_filter::Prefiltered;
/// fn mutable<T: DerefMut>() {}
/// fn check<F, C>() { mutable::<Prefiltered<F, C>>(); }
/// ```
///
/// ```compile_fail,E0596
/// use frost_filter::Prefiltered;
/// fn mutate<F, C>(p: &mut Prefiltered<F, C>) -> &mut C { &mut *p.inner() }
/// ```
#[derive(Clone, Debug)]
pub struct Prefiltered<F, C> {
    filter: F,
    inner: C,
}

impl<F, C> Prefiltered<F, C> {
    /// Borrow the membership filter.
    #[inline]
    pub fn filter(&self) -> &F {
        &self.filter
    }

    /// Borrow the exact collection.
    #[inline]
    pub fn inner(&self) -> &C {
        &self.inner
    }

    /// Recover both original parts by consuming the pair.
    #[inline]
    pub fn into_inner(self) -> (F, C) {
        (self.filter, self.inner)
    }
}

impl<F, C: SnapshotValue> Prefiltered<F, C> {
    /// Verify that every set element probes positive.
    ///
    /// # Errors
    /// Returns both inputs with [`PrefilterError::MissingExactKey`] on the first negative probe.
    ///
    /// ```compile_fail,E0277
    /// use frost_core::read::MayContain;
    /// use frost_filter::Prefiltered;
    /// use std::collections::BTreeSet;
    /// fn pair<F: MayContain<u8>>(f: F, s: BTreeSet<u8>) {
    ///     let _ = Prefiltered::try_from_parts_checked(f, s);
    /// }
    /// ```
    pub fn try_from_parts_checked(
        filter: F,
        inner: C,
    ) -> Result<Self, Rejected<(F, C), PrefilterError>>
    where
        C: Elements,
        F: MayContain<C::Item>,
    {
        let covered = inner.elements().all(|key| filter.may_contain(key));
        Self::from_coverage(filter, inner, covered)
    }

    /// Verify that every map key probes positive.
    ///
    /// # Errors
    /// Returns both inputs with [`PrefilterError::MissingExactKey`] on the first negative probe.
    pub fn try_from_map_parts_checked(
        filter: F,
        inner: C,
    ) -> Result<Self, Rejected<(F, C), PrefilterError>>
    where
        C: Entries,
        F: MayContain<C::Key>,
    {
        let covered = inner.entries().all(|(key, _)| filter.may_contain(key));
        Self::from_coverage(filter, inner, covered)
    }

    fn from_coverage(
        filter: F,
        inner: C,
        covered: bool,
    ) -> Result<Self, Rejected<(F, C), PrefilterError>> {
        if covered {
            Ok(Self { filter, inner })
        } else {
            Err(rejected((filter, inner), PrefilterError::MissingExactKey))
        }
    }

    /// Build from cloned set elements and verify the returned filter.
    ///
    /// # Errors
    /// Returns the original collection with [`PrefilterError::FilterBuild`] if key reservation
    /// or the builder fails, or [`PrefilterError::MissingExactKey`] if verification fails.
    ///
    /// ```compile_fail,E0277
    /// use frost_core::{read::MayContain, Rejected};
    /// use frost_filter::{FilterError, Prefiltered};
    /// use std::collections::BTreeSet;
    /// fn build<F: MayContain<u8>>(s: BTreeSet<u8>,
    ///     b: impl FnOnce(Vec<u8>) -> Result<F, Rejected<Vec<u8>, FilterError>>) {
    ///     let _ = Prefiltered::try_build_set(s, b);
    /// }
    /// ```
    pub fn try_build_set(
        inner: C,
        build: impl FnOnce(Vec<C::Item>) -> Result<F, Rejected<Vec<C::Item>, FilterError>>,
    ) -> Result<Self, Rejected<C, PrefilterError>>
    where
        C: Elements,
        C::Item: Clone,
        F: MayContain<C::Item>,
    {
        let result = build_filter(inner.elements(), build);
        match result {
            Ok(filter) => Self::try_from_parts_checked(filter, inner).map_err(reject_inner),
            Err(error) => Err(rejected(inner, error)),
        }
    }

    /// Build from cloned map keys and verify the returned filter. Values stay in the map.
    ///
    /// # Errors
    /// Returns the original collection with [`PrefilterError::FilterBuild`] if key reservation
    /// or the builder fails, or [`PrefilterError::MissingExactKey`] if verification fails.
    ///
    /// ```compile_fail,E0277
    /// use frost_core::{read::MayContain, Rejected};
    /// use frost_filter::{FilterError, Prefiltered};
    /// use std::collections::BTreeMap;
    /// fn build<F: MayContain<u8>>(m: BTreeMap<u8, u32>,
    ///     b: impl FnOnce(Vec<u8>) -> Result<F, Rejected<Vec<u8>, FilterError>>) {
    ///     let _ = Prefiltered::try_build_map(m, b);
    /// }
    /// ```
    pub fn try_build_map(
        inner: C,
        build: impl FnOnce(Vec<C::Key>) -> Result<F, Rejected<Vec<C::Key>, FilterError>>,
    ) -> Result<Self, Rejected<C, PrefilterError>>
    where
        C: Entries,
        C::Key: Clone,
        F: MayContain<C::Key>,
    {
        let result = build_filter(inner.entries().map(|(key, _)| key), build);
        match result {
            Ok(filter) => Self::try_from_map_parts_checked(filter, inner).map_err(reject_inner),
            Err(error) => Err(rejected(inner, error)),
        }
    }
}

fn reject_inner<F, C>(failure: Rejected<(F, C), PrefilterError>) -> Rejected<C, PrefilterError> {
    let ((_, inner), error) = failure.into_parts();
    rejected(inner, error)
}

fn build_filter<'a, K: Clone + 'a, F>(
    keys: impl Iterator<Item = &'a K>,
    build: impl FnOnce(Vec<K>) -> Result<F, Rejected<Vec<K>, FilterError>>,
) -> Result<F, PrefilterError> {
    let mut owned = Vec::new();
    let capacity_error = |_| PrefilterError::FilterBuild(FilterError::CapacityExceeded);
    let (low, high) = keys.size_hint();
    if high == Some(low) {
        owned.try_reserve_exact(low).map_err(capacity_error)?;
    } else {
        owned.try_reserve(low).map_err(capacity_error)?;
    }
    for key in keys {
        if owned.len() == owned.capacity() {
            owned.try_reserve(1).map_err(capacity_error)?;
        }
        owned.push(key.clone());
    }
    build(owned).map_err(|failure| PrefilterError::FilterBuild(failure.error))
}

impl<F: SnapshotValue, C: SnapshotValue> sealed::SnapshotValue for Prefiltered<F, C> {}
impl<F: SnapshotValue, C: SnapshotValue> SnapshotValue for Prefiltered<F, C> {}

impl<F, C: Len + SnapshotValue> Len for Prefiltered<F, C> {
    #[inline]
    fn len(&self) -> usize {
        self.inner.len()
    }
    #[inline]
    fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

impl<F, C: ElementType + SnapshotValue> ElementType for Prefiltered<F, C> {
    type Item = C::Item;
}

impl<F, C: Elements + SnapshotValue> Elements for Prefiltered<F, C> {
    type Iter<'a>
        = C::Iter<'a>
    where
        Self: 'a;
    #[inline]
    fn elements(&self) -> Self::Iter<'_> {
        self.inner.elements()
    }
}

impl<F, C: MapTypes + SnapshotValue> MapTypes for Prefiltered<F, C> {
    type Key = C::Key;
    type Value = C::Value;
}

impl<F, C: Entries + SnapshotValue> Entries for Prefiltered<F, C> {
    type Iter<'a>
        = C::Iter<'a>
    where
        Self: 'a;
    #[inline]
    fn entries(&self) -> Self::Iter<'_> {
        self.inner.entries()
    }
}

const PREFILTER_BATCH_CHUNK: usize = 64;

impl<Q: ?Sized, F: MayContain<Q>, C: SnapshotValue + SetContains<Q>> SetContains<Q>
    for Prefiltered<F, C>
{
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        self.filter.may_contain(query) && self.inner.contains(query)
    }
}

impl<Q: ?Sized, F: MayContain<Q>, C: SnapshotValue + BatchContains<Q>> BatchContains<Q>
    for Prefiltered<F, C>
{
    #[track_caller]
    fn contains_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        check_batch_len("contains_ref_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let mut mask = [false; PREFILTER_BATCH_CHUNK];
        for (q_chunk, o_chunk) in queries
            .chunks(PREFILTER_BATCH_CHUNK)
            .zip(out.chunks_mut(PREFILTER_BATCH_CHUNK))
        {
            let slice = &mut mask[..q_chunk.len()];
            self.filter.may_contain_ref_batch(q_chunk, slice);
            for (slot, (&maybe, &q)) in o_chunk.iter_mut().zip(slice.iter().zip(q_chunk)) {
                *slot = maybe && self.inner.contains(q);
            }
        }
    }

    #[track_caller]
    fn contains_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        check_batch_len("contains_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let mut mask = [false; PREFILTER_BATCH_CHUNK];
        for (q_chunk, o_chunk) in queries
            .chunks(PREFILTER_BATCH_CHUNK)
            .zip(out.chunks_mut(PREFILTER_BATCH_CHUNK))
        {
            let slice = &mut mask[..q_chunk.len()];
            self.filter.may_contain_batch(q_chunk, slice);
            for (slot, (&maybe, q)) in o_chunk.iter_mut().zip(slice.iter().zip(q_chunk)) {
                *slot = maybe && self.inner.contains(q);
            }
        }
    }
}

impl<Q: ?Sized, F: MayContain<Q>, C: SnapshotValue + SetGet<Q>> SetGet<Q> for Prefiltered<F, C> {
    #[inline]
    fn get(&self, query: &Q) -> Option<&Self::Item> {
        if self.filter.may_contain(query) {
            self.inner.get(query)
        } else {
            None
        }
    }
}

impl<Q: ?Sized, F: MayContain<Q>, C: SnapshotValue + ValueRef<Q>> ValueRef<Q>
    for Prefiltered<F, C>
{
    type Value = C::Value;
    #[inline]
    fn get_ref(&self, query: &Q) -> Option<&Self::Value> {
        if self.filter.may_contain(query) {
            self.inner.get_ref(query)
        } else {
            None
        }
    }
}

impl<Q: ?Sized, F: MayContain<Q>, C: SnapshotValue + BatchValueRef<Q>> BatchValueRef<Q>
    for Prefiltered<F, C>
{
    #[track_caller]
    fn get_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [Option<&'a Self::Value>]) {
        check_batch_len("get_ref_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let mut mask = [false; PREFILTER_BATCH_CHUNK];
        for (q_chunk, o_chunk) in queries
            .chunks(PREFILTER_BATCH_CHUNK)
            .zip(out.chunks_mut(PREFILTER_BATCH_CHUNK))
        {
            let slice = &mut mask[..q_chunk.len()];
            self.filter.may_contain_ref_batch(q_chunk, slice);
            for (slot, (&maybe, &q)) in o_chunk.iter_mut().zip(slice.iter().zip(q_chunk)) {
                *slot = if maybe { self.inner.get_ref(q) } else { None };
            }
        }
    }

    #[track_caller]
    fn get_batch<'a>(&'a self, queries: &[Q], out: &mut [Option<&'a Self::Value>])
    where
        Q: Sized,
    {
        check_batch_len("get_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let mut mask = [false; PREFILTER_BATCH_CHUNK];
        for (q_chunk, o_chunk) in queries
            .chunks(PREFILTER_BATCH_CHUNK)
            .zip(out.chunks_mut(PREFILTER_BATCH_CHUNK))
        {
            let slice = &mut mask[..q_chunk.len()];
            self.filter.may_contain_batch(q_chunk, slice);
            for (slot, (&maybe, q)) in o_chunk.iter_mut().zip(slice.iter().zip(q_chunk)) {
                *slot = if maybe { self.inner.get_ref(q) } else { None };
            }
        }
    }
}

impl<Q: ?Sized, F: MayContain<Q>, C: SnapshotValue + LookupRef<Q>> LookupRef<Q>
    for Prefiltered<F, C>
{
    #[inline]
    fn get_key_value(&self, query: &Q) -> Option<(&Self::Key, &Self::Value)> {
        if self.filter.may_contain(query) {
            self.inner.get_key_value(query)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_errors_preserve_the_filter_build_cause() {
        let cause = FilterError::RetryExhausted { attempts: 3 };
        let error = PrefilterError::FilterBuild(cause);
        assert_eq!(
            error.source().unwrap().downcast_ref::<FilterError>(),
            Some(&cause)
        );
        assert_eq!(
            alloc::format!("{error}"),
            alloc::format!("could not build prefilter: {cause}")
        );
        assert!(PrefilterError::MissingExactKey.source().is_none());
    }
}
