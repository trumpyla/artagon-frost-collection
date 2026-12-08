//! Frozen prefix set.

use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;
use core::marker::PhantomData;
use core::mem::size_of;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{
    BatchContains, ElementType, Len, PrefixCount, PrefixLookup, SetContains, ValueElements,
};
use frost_core::{NotSortedUnique, Rejected, SnapshotValue};

use crate::Shared;
use crate::error::{PrefixBuildError, first_unsorted};
use crate::key::{PrefixBytes, PrefixKey, PrefixQuery, key_from_bytes, query_from_bytes};
use crate::trie::{CapacityExceeded, Cursor, Prefixes, Trie};

/// A frozen set of byte-string or UTF-8 keys stored in a compressed radix
/// trie, with allocation-free prefix queries.
///
/// The set stores edge labels, not keys: a key shared by many prefixes costs
/// its unshared bytes only. Keys are ordered by their bytes. Lookups,
/// [`contains`](Self::contains), [`longest_prefix`](Self::longest_prefix),
/// [`common_prefixes`](Self::common_prefixes) and
/// [`prefix_count`](Self::prefix_count) allocate nothing and take
/// `O(|query|)` steps, each scanning at most 256 children.
///
/// Methods that return keys by value rebuild them and allocate:
/// [`iter`](Self::iter) and [`keys_with_prefix`](Self::keys_with_prefix).
/// [`for_each_key_with_prefix`](Self::for_each_key_with_prefix) lends each
/// key from a caller buffer instead.
///
/// ```
/// use frost_trie::FrozenPrefixSet;
///
/// let set: FrozenPrefixSet<String> = ["café", "café/crème", "cafè"]
///     .into_iter()
///     .map(String::from)
///     .collect();
/// assert!(set.contains("café"));
/// assert!(!set.contains("caf"));
/// assert_eq!(set.prefix_count("caf"), 3);
/// assert_eq!(set.longest_prefix("café/crème brûlée"), Some("café/crème"));
/// let all: Vec<&str> = set.common_prefixes("café/crème").collect();
/// assert_eq!(all, ["café", "café/crème"]);
/// ```
pub struct FrozenPrefixSet<K> {
    pub(crate) trie: Shared<Trie>,
    key: PhantomData<fn() -> K>,
}

pub(crate) fn empty_trie() -> Trie {
    Trie::build(0, |_| &[]).expect("the empty trie fits")
}

pub(crate) fn capacity_panic(_: CapacityExceeded) -> ! {
    panic!("prefix trie capacity exceeded: more than u32::MAX nodes, label bytes, or keys")
}

impl<K: PrefixKey> FrozenPrefixSet<K> {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::from_trie(Shared::new(empty_trie()))
    }

    pub(crate) fn from_trie(trie: Shared<Trie>) -> Self {
        Self {
            trie,
            key: PhantomData,
        }
    }

    /// Builds the set from keys in strictly ascending byte order.
    ///
    /// # Errors
    /// Returns the keys unchanged, in their allocation and with no key
    /// dropped, when two neighbours are out of order or equal, or when the
    /// trie would exceed its `u32` capacity.
    pub fn try_from_sorted_unique(
        keys: Vec<K>,
    ) -> Result<Self, Rejected<Vec<K>, PrefixBuildError>> {
        if let Some(index) = first_unsorted(&keys, PrefixBytes::prefix_bytes) {
            let error = PrefixBuildError::NotSortedUnique(NotSortedUnique::new(index));
            return Err(rejected(keys, error));
        }
        match Trie::build(keys.len(), |i| keys[i].prefix_bytes()) {
            Ok(trie) => Ok(Self::from_trie(Shared::new(trie))),
            Err(CapacityExceeded) => Err(rejected(keys, PrefixBuildError::CapacityExceeded)),
        }
    }

    /// Number of keys.
    #[inline]
    pub fn len(&self) -> usize {
        self.trie.len()
    }

    /// `true` when the set holds no key.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `true` when a key with the bytes of `query` is a member.
    #[inline]
    pub fn contains<Q: ?Sized + PrefixBytes>(&self, query: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.trie.rank_of(query.prefix_bytes()).is_some()
    }

    /// Rank of `query` in ascending byte order, if it is a member.
    #[inline]
    pub fn rank_of<Q: ?Sized + PrefixBytes>(&self, query: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
    {
        self.trie.rank_of(query.prefix_bytes())
    }

    /// Longest member that is a prefix of `query`, as a slice of `query`.
    ///
    /// A member is a prefix of itself, and the empty key is a prefix of every
    /// query. For `str` the slice ends on a character boundary.
    #[inline]
    pub fn longest_prefix<'q>(&self, query: &'q K::Query) -> Option<&'q K::Query> {
        self.trie
            .prefixes(query.prefix_bytes())
            .last()
            .map(|(len, _)| query.prefix_slice(len))
    }

    /// Members that are prefixes of `query`, shortest first, as slices of
    /// `query`. Allocates nothing.
    #[inline]
    pub fn common_prefixes<'s, 'q>(
        &'s self,
        query: &'q K::Query,
    ) -> CommonPrefixes<'s, 'q, K::Query> {
        CommonPrefixes {
            inner: self.trie.prefixes(query.prefix_bytes()),
            query,
        }
    }

    /// Number of members that start with `prefix`. The empty prefix counts
    /// every member; `prefix` need not be a member.
    #[inline]
    pub fn prefix_count<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> usize
    where
        K: Borrow<Q>,
    {
        self.trie.prefix_range(prefix.prefix_bytes()).len()
    }

    /// Ranks of the members that start with `prefix`. Members are numbered in
    /// ascending byte order, so the range is contiguous.
    #[inline]
    pub fn prefix_range<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> core::ops::Range<usize>
    where
        K: Borrow<Q>,
    {
        self.trie.prefix_range(prefix.prefix_bytes())
    }

    /// Members that start with `prefix`, rebuilt in ascending byte order.
    ///
    /// The iterator owns one byte buffer and allocates each returned key.
    pub fn keys_with_prefix<Q: ?Sized + PrefixBytes>(&self, prefix: &Q) -> Keys<'_, K>
    where
        K: Borrow<Q>,
    {
        Keys::new(self.trie.cursor(prefix.prefix_bytes(), Vec::new()))
    }

    /// Calls `visit` with each member that starts with `prefix`, ascending,
    /// borrowed from `buf`.
    ///
    /// `buf` is cleared first and holds the last member afterwards. The call
    /// allocates nothing when `buf.capacity() >= self.max_key_len()`.
    pub fn for_each_key_with_prefix<Q: ?Sized + PrefixBytes>(
        &self,
        prefix: &Q,
        buf: &mut Vec<u8>,
        mut visit: impl FnMut(&K::Query),
    ) where
        K: Borrow<Q>,
    {
        let mut cursor = self
            .trie
            .cursor(prefix.prefix_bytes(), core::mem::take(buf));
        while let Some((bytes, _)) = cursor.advance() {
            visit(query_from_bytes::<K>(bytes));
        }
        *buf = cursor.into_buf();
    }

    /// The member of rank `rank` in ascending byte order.
    pub fn select(&self, rank: usize) -> Option<K> {
        (rank < self.len()).then(|| {
            let mut buf = Vec::with_capacity(self.trie.max_key_len());
            self.trie.key_into(rank, &mut buf);
            key_from_bytes(&buf)
        })
    }

    /// Every member, rebuilt in ascending byte order.
    pub fn iter(&self) -> Keys<'_, K> {
        Keys::new(self.trie.cursor(&[], Vec::new()))
    }

    /// Length in bytes of the longest member, the buffer capacity that makes
    /// [`for_each_key_with_prefix`](Self::for_each_key_with_prefix) allocation-free.
    #[inline]
    pub fn max_key_len(&self) -> usize {
        self.trie.max_key_len()
    }

    /// Bytes retained by this set: the handle, the shared trie header with
    /// its reference counts, and the trie arrays.
    ///
    /// Sets and maps that share a trie each report the whole trie.
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>() + shared_trie_bytes(&self.trie)
    }

    /// `true` when both sets use the same trie allocation.
    #[inline]
    pub fn shares_storage_with(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.trie, &other.trie)
    }
}

pub(crate) fn shared_trie_bytes(trie: &Shared<Trie>) -> usize {
    2 * size_of::<usize>() + size_of::<Trie>() + trie.heap_bytes()
}

/// Sorts `keys` by bytes and keeps the first of each run of equal keys.
pub(crate) fn sort_dedup_first<T>(items: &mut Vec<T>, bytes: impl Fn(&T) -> &[u8]) {
    items.sort_by(|a, b| bytes(a).cmp(bytes(b)));
    items.dedup_by(|later, earlier| bytes(later) == bytes(earlier));
}

impl<K: PrefixKey> Default for FrozenPrefixSet<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K> Clone for FrozenPrefixSet<K> {
    fn clone(&self) -> Self {
        Self {
            trie: Shared::clone(&self.trie),
            key: PhantomData,
        }
    }
}

impl<K: PrefixKey> FromIterator<K> for FrozenPrefixSet<K> {
    /// Collects keys in any order. Of equal keys the first is kept, as
    /// `BTreeSet` does; the trie stores bytes only.
    ///
    /// # Panics
    /// Panics when the trie would exceed its `u32` capacity.
    fn from_iter<I: IntoIterator<Item = K>>(iter: I) -> Self {
        let mut keys: Vec<K> = iter.into_iter().collect();
        sort_dedup_first(&mut keys, PrefixBytes::prefix_bytes);
        let trie = Trie::build(keys.len(), |i| keys[i].prefix_bytes())
            .unwrap_or_else(|e| capacity_panic(e));
        Self::from_trie(Shared::new(trie))
    }
}

impl<K> PartialEq for FrozenPrefixSet<K> {
    fn eq(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.trie, &other.trie) || self.trie == other.trie
    }
}

impl<K> Eq for FrozenPrefixSet<K> {}

impl<K> Hash for FrozenPrefixSet<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.trie.hash(state);
    }
}

impl<K: PrefixKey + fmt::Debug> fmt::Debug for FrozenPrefixSet<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<'a, K: PrefixKey> IntoIterator for &'a FrozenPrefixSet<K> {
    type Item = K;
    type IntoIter = Keys<'a, K>;

    fn into_iter(self) -> Keys<'a, K> {
        self.iter()
    }
}

impl<K> sealed::SnapshotValue for FrozenPrefixSet<K> {}
impl<K> SnapshotValue for FrozenPrefixSet<K> {}

impl<K: PrefixKey> Len for FrozenPrefixSet<K> {
    #[inline]
    fn len(&self) -> usize {
        self.trie.len()
    }
}

impl<K: PrefixKey, Q: ?Sized + PrefixBytes> SetContains<Q> for FrozenPrefixSet<K>
where
    K: Borrow<Q>,
{
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        self.trie.rank_of(query.prefix_bytes()).is_some()
    }
}

impl<K: PrefixKey, Q: ?Sized + PrefixBytes> BatchContains<Q> for FrozenPrefixSet<K> where
    K: Borrow<Q>
{
}

impl<K: PrefixKey, Q: ?Sized + PrefixBytes> PrefixCount<Q> for FrozenPrefixSet<K>
where
    K: Borrow<Q>,
{
    #[inline]
    fn prefix_count(&self, prefix: &Q) -> usize {
        self.trie.prefix_range(prefix.prefix_bytes()).len()
    }
}

impl<K: PrefixKey> PrefixLookup<K::Query> for FrozenPrefixSet<K> {
    #[inline]
    fn longest_prefix<'q>(&self, query: &'q K::Query) -> Option<&'q K::Query> {
        Self::longest_prefix(self, query)
    }

    fn common_prefixes<'q>(&self, query: &'q K::Query, visit: &mut dyn FnMut(&'q K::Query)) {
        for prefix in Self::common_prefixes(self, query) {
            visit(prefix);
        }
    }
}

impl<K: PrefixKey> ElementType for FrozenPrefixSet<K> {
    type Item = K;
}

impl<K: PrefixKey> ValueElements for FrozenPrefixSet<K> {
    type Values<'a>
        = Keys<'a, K>
    where
        Self: 'a;

    fn values(&self) -> Keys<'_, K> {
        self.iter()
    }
}

/// Stored prefixes of a query, shortest first, as slices of the query.
///
/// Returned by [`FrozenPrefixSet::common_prefixes`]; it allocates nothing.
pub struct CommonPrefixes<'s, 'q, Q: ?Sized> {
    inner: Prefixes<'s, 'q>,
    query: &'q Q,
}

impl<Q: ?Sized> fmt::Debug for CommonPrefixes<'_, '_, Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommonPrefixes").finish_non_exhaustive()
    }
}

impl<'q, Q: ?Sized + PrefixQuery> Iterator for CommonPrefixes<'_, 'q, Q> {
    type Item = &'q Q;

    #[inline]
    fn next(&mut self) -> Option<&'q Q> {
        self.inner
            .next()
            .map(|(len, _)| self.query.prefix_slice(len))
    }
}

impl<Q: ?Sized + PrefixQuery> FusedIterator for CommonPrefixes<'_, '_, Q> {}

/// Keys rebuilt in ascending byte order.
///
/// Returned by [`FrozenPrefixSet::iter`] and
/// [`FrozenPrefixSet::keys_with_prefix`]. Each item is a new key.
pub struct Keys<'a, K> {
    cursor: Cursor<'a>,
    key: PhantomData<fn() -> K>,
}

impl<'a, K> Keys<'a, K> {
    pub(crate) fn new(cursor: Cursor<'a>) -> Self {
        Self {
            cursor,
            key: PhantomData,
        }
    }
}

impl<K> fmt::Debug for Keys<'_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keys")
            .field("remaining", &self.cursor.remaining())
            .finish_non_exhaustive()
    }
}

impl<K: PrefixKey> Iterator for Keys<'_, K> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        self.cursor
            .advance()
            .map(|(bytes, _)| key_from_bytes(bytes))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.cursor.remaining();
        (remaining, Some(remaining))
    }
}

impl<K: PrefixKey> ExactSizeIterator for Keys<'_, K> {}
impl<K: PrefixKey> FusedIterator for Keys<'_, K> {}
