//! Crate-owned iterator adapters shared across Frost packages.
//!
//! Family types never expose a backend's iterator type in their signatures, so
//! the representation can change without a breaking release.

/// Keys of a crate-owned entry iterator `I` (`(&K, V)` items).
///
/// Generic over crate-owned iterators only, so it never exposes a backend
/// type; returned by `keys()` on maps whose entry iterator is not a
/// dedicated newtype.
#[derive(Clone)]
pub struct Keys<I>(I);

impl<I> Keys<I> {
    /// Wrap a crate-owned entry iterator to yield only its keys.
    #[inline]
    pub const fn new(inner: I) -> Self {
        Self(inner)
    }
}

/// Values of a crate-owned entry iterator `I` (`(K, V)` items, `V` may be
/// `&V` or `&mut V`).
#[derive(Clone)]
pub struct Values<I>(I);

impl<I> Values<I> {
    /// Wrap a crate-owned entry iterator to yield only its values.
    #[inline]
    pub const fn new(inner: I) -> Self {
        Self(inner)
    }
}

impl<'a, K: 'a, V, I: Iterator<Item = (&'a K, V)>> Iterator for Keys<I> {
    type Item = &'a K;
    #[inline]
    fn next(&mut self) -> Option<&'a K> {
        self.0.next().map(|(k, _)| k)
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
    #[inline]
    fn fold<B, F: FnMut(B, &'a K) -> B>(self, init: B, mut f: F) -> B {
        self.0.fold(init, |acc, (k, _)| f(acc, k))
    }
    #[inline]
    fn count(self) -> usize {
        self.0.count()
    }
    #[inline]
    fn last(self) -> Option<&'a K> {
        self.0.last().map(|(k, _)| k)
    }
    #[inline]
    fn nth(&mut self, n: usize) -> Option<&'a K> {
        self.0.nth(n).map(|(k, _)| k)
    }
}
impl<'a, K: 'a, V, I: DoubleEndedIterator<Item = (&'a K, V)>> DoubleEndedIterator for Keys<I> {
    #[inline]
    fn next_back(&mut self) -> Option<&'a K> {
        self.0.next_back().map(|(k, _)| k)
    }
}
impl<'a, K: 'a, V, I: ExactSizeIterator<Item = (&'a K, V)>> ExactSizeIterator for Keys<I> {}
impl<'a, K: 'a, V, I: core::iter::FusedIterator<Item = (&'a K, V)>> core::iter::FusedIterator
    for Keys<I>
{
}

impl<A, V, I: Iterator<Item = (A, V)>> Iterator for Values<I> {
    type Item = V;
    #[inline]
    fn next(&mut self) -> Option<V> {
        self.0.next().map(|(_, v)| v)
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
    #[inline]
    fn fold<B, F: FnMut(B, V) -> B>(self, init: B, mut f: F) -> B {
        self.0.fold(init, |acc, (_, v)| f(acc, v))
    }
    #[inline]
    fn count(self) -> usize {
        self.0.count()
    }
    #[inline]
    fn last(self) -> Option<V> {
        self.0.last().map(|(_, v)| v)
    }
    #[inline]
    fn nth(&mut self, n: usize) -> Option<V> {
        self.0.nth(n).map(|(_, v)| v)
    }
}
impl<A, V, I: DoubleEndedIterator<Item = (A, V)>> DoubleEndedIterator for Values<I> {
    #[inline]
    fn next_back(&mut self) -> Option<V> {
        self.0.next_back().map(|(_, v)| v)
    }
}
impl<A, V, I: ExactSizeIterator<Item = (A, V)>> ExactSizeIterator for Values<I> {}
impl<A, V, I: core::iter::FusedIterator<Item = (A, V)>> core::iter::FusedIterator for Values<I> {}

impl<I> core::fmt::Debug for Keys<I> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Keys").finish_non_exhaustive()
    }
}
impl<I> core::fmt::Debug for Values<I> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Values").finish_non_exhaustive()
    }
}
