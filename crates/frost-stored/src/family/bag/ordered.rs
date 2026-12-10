//! Ordered bags: [`MutableOrderedBag`] ⇄ [`FrozenOrderedBag`].

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, btree_map};
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::cmp::Ordering;
use core::fmt;

use super::{BagCountOverflow, Op, add_total, checked_total_and_zeros};
use crate::iter::wrap_iter;
use crate::read::{BatchContains, SetContains};
use crate::{Compact, FreezeWith, Rejected, SnapshotValue};
use frost_core::__private::{rejected, sealed};

fn slice_count<K>(entry: &(K, u64)) -> (&K, u64) {
    (&entry.0, entry.1)
}

fn tree_count<'a, K>((key, count): (&'a K, &'a u64)) -> (&'a K, u64) {
    (key, *count)
}

type SliceCount<'a, K> = fn(&'a (K, u64)) -> (&'a K, u64);
type SliceCounts<'a, K> = core::iter::Map<core::slice::Iter<'a, (K, u64)>, SliceCount<'a, K>>;
type TreeCount<'a, K> = fn((&'a K, &'a u64)) -> (&'a K, u64);
type TreeCounts<'a, K> = core::iter::Map<btree_map::Iter<'a, K, u64>, TreeCount<'a, K>>;

wrap_iter! {
    /// Ascending `(key, multiplicity)` pairs of a [`FrozenOrderedBag`].
    pub struct OrderedBagIter<'a, K>(SliceCounts<'a, K>) -> (&'a K, u64); double, exact, clone
}
wrap_iter! {
    /// Ascending `(key, multiplicity)` pairs of a [`MutableOrderedBag`].
    pub struct MutableOrderedBagIter<'a, K>(TreeCounts<'a, K>) -> (&'a K, u64); double, exact, clone
}
wrap_iter! {
    /// Ascending owning `(key, multiplicity)` pairs of a [`FrozenOrderedBag`].
    pub struct OrderedBagIntoIter<K>(alloc::vec::IntoIter<(K, u64)>) -> (K, u64); double, exact
}

/// Merge two ascending count sequences under `op`.
///
/// Returns the ascending nonzero result and its total. A key present in both
/// inputs is cloned from the left one.
fn combine<'a, K, L, R>(left: L, right: R, op: Op) -> Result<(Vec<(K, u64)>, u64), BagCountOverflow>
where
    K: Ord + Clone + 'a,
    L: Iterator<Item = (&'a K, u64)>,
    R: Iterator<Item = (&'a K, u64)>,
{
    fn push<K: Clone>(
        out: &mut Vec<(K, u64)>,
        total: &mut u64,
        key: &K,
        count: u64,
    ) -> Result<(), BagCountOverflow> {
        if count != 0 {
            *total = add_total(*total, count)?;
            out.push((key.clone(), count));
        }
        Ok(())
    }

    let left_len = left.size_hint().0;
    let right_len = right.size_hint().0;
    let cap = match op {
        Op::Intersection => left_len.min(right_len),
        Op::Difference => left_len,
        Op::Sum | Op::MaxUnion | Op::AbsoluteDifference => left_len.saturating_add(right_len),
    };
    let mut left = left.peekable();
    let mut right = right.peekable();
    let mut out = Vec::with_capacity(cap);
    let mut total = 0_u64;
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (Some((left_key, a)), Some((right_key, b))) => match left_key.cmp(right_key) {
                Ordering::Less => {
                    push(&mut out, &mut total, left_key, op.apply(a, 0)?)?;
                    left.next();
                }
                Ordering::Greater => {
                    if op.keeps_right_only() {
                        push(&mut out, &mut total, right_key, op.apply(0, b)?)?;
                    }
                    right.next();
                }
                Ordering::Equal => {
                    push(&mut out, &mut total, left_key, op.apply(a, b)?)?;
                    left.next();
                    right.next();
                }
            },
            (Some((left_key, a)), None) => {
                push(&mut out, &mut total, left_key, op.apply(a, 0)?)?;
                left.next();
            }
            (None, Some((right_key, b))) => {
                if !op.keeps_right_only() {
                    break;
                }
                push(&mut out, &mut total, right_key, op.apply(0, b)?)?;
                right.next();
            }
            (None, None) => break,
        }
    }
    Ok((out, total))
}

/// Sort `input` by key, sum the counts of equivalent keys onto the first
/// representative, and drop zero sums in one in-place compaction pass. The
/// caller has checked the total.
fn reduce_sorted<K: Ord>(mut input: Vec<(K, u64)>) -> Vec<(K, u64)> {
    if input.is_empty() {
        return input;
    }
    input.sort_by(|a, b| a.0.cmp(&b.0)); // stable: input order kept among equals
    let len = input.len();
    let mut write = 0_usize;
    let mut read = 0_usize;
    while read < len {
        let mut sum = input[read].1;
        let mut next = read + 1;
        while next < len && input[read].0.cmp(&input[next].0) == Ordering::Equal {
            // Cannot overflow: the caller checked the sum of every count.
            sum += input[next].1;
            next += 1;
        }
        if sum != 0 {
            if write != read {
                input.swap(write, read);
            }
            input[write].1 = sum;
            write += 1;
        }
        read = next;
    }
    input.truncate(write);
    input
}

macro_rules! ordered_bag_ops {
    ($bag:ident, $wrap:expr) => {
        impl<K: Ord + Clone> $bag<K> {
            /// Pointwise sum: each key has the sum of its two multiplicities.
            ///
            /// # Errors
            /// [`BagCountOverflow`] if a multiplicity or the total would
            /// exceed `u64::MAX`. Both operands are unchanged.
            pub fn sum(&self, other: &Self) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::Sum)
            }

            /// Pointwise maximum: each key has the greater of its two
            /// multiplicities.
            ///
            /// # Errors
            /// [`BagCountOverflow`] if the total would exceed `u64::MAX`.
            /// Both operands are unchanged.
            pub fn max_union(&self, other: &Self) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::MaxUnion)
            }

            /// Pointwise minimum: each key has the lesser of its two
            /// multiplicities, and a key absent from either operand is
            /// absent.
            ///
            /// # Errors
            /// Never fails: no multiplicity or total exceeds the left
            /// operand's. The `Result` keeps the five operations uniform.
            pub fn intersection(&self, other: &Self) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::Intersection)
            }

            /// Pointwise truncated subtraction: each key has its left
            /// multiplicity less its right one, and is absent at zero or
            /// below.
            ///
            /// # Errors
            /// Never fails: no multiplicity or total exceeds the left
            /// operand's. The `Result` keeps the five operations uniform.
            pub fn difference(&self, other: &Self) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::Difference)
            }

            /// Pointwise absolute difference: each key has the distance
            /// between its two multiplicities.
            ///
            /// # Errors
            /// [`BagCountOverflow`] if the total would exceed `u64::MAX`.
            /// Both operands are unchanged.
            pub fn absolute_difference(&self, other: &Self) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::AbsoluteDifference)
            }

            fn combine_with(&self, other: &Self, op: Op) -> Result<Self, BagCountOverflow> {
                let (counts, total) = combine(self.iter(), other.iter(), op)?;
                Ok($wrap(counts, total))
            }
        }
    };
}

// ===========================================================================
// FrozenOrderedBag
// ===========================================================================

/// Frozen ordered bag: strictly ascending keys, each with a multiplicity of
/// at least one, and the `u64` total.
///
/// The [module contract](super) applies. Lookup is `K: Borrow<Q> + Ord` by
/// binary search and allocates nothing. Equality, ordering and hashing are
/// over the ascending `(key, multiplicity)` sequence.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenOrderedBag;
/// let a = FrozenOrderedBag::try_from_counts(vec![("x", 2), ("y", 1), ("x", 1), ("z", 0)]).unwrap();
/// let b = FrozenOrderedBag::try_from_counts(vec![("x", 1), ("w", 4)]).unwrap();
/// assert_eq!((a.count("x"), a.count("z"), a.total_count()), (3, 0, 4));
/// assert_eq!(a.sum(&b).unwrap().count("x"), 4);
/// assert_eq!(a.difference(&b).unwrap().as_slice(), [("x", 2), ("y", 1)]);
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrozenOrderedBag<K> {
    // Invariants: strictly ascending by `K: Ord`; every count is nonzero;
    // `total` is the exact sum of the counts.
    counts: Box<[(K, u64)]>,
    total: u64,
}

impl<K> Default for FrozenOrderedBag<K> {
    fn default() -> Self {
        Self {
            counts: Box::new([]),
            total: 0,
        }
    }
}

impl<K> FrozenOrderedBag<K> {
    fn from_parts(counts: Vec<(K, u64)>, total: u64) -> Self {
        Self {
            counts: counts.into_boxed_slice(),
            total,
        }
    }

    /// Sum of every multiplicity.
    pub fn total_count(&self) -> u64 {
        self.total
    }
    /// Number of distinct keys.
    pub fn distinct_len(&self) -> usize {
        self.counts.len()
    }
    /// `true` when no key is present.
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }
    /// Ascending `(key, multiplicity)` pairs.
    pub fn iter(&self) -> OrderedBagIter<'_, K> {
        let project: SliceCount<'_, K> = slice_count;
        OrderedBagIter(self.counts.iter().map(project))
    }
    /// Ascending `(key, multiplicity)` pairs as a slice.
    pub fn as_slice(&self) -> &[(K, u64)] {
        &self.counts
    }
    /// Ascending `(key, multiplicity)` vector; O(1).
    #[must_use]
    pub fn into_sorted_vec(self) -> Vec<(K, u64)> {
        self.counts.into_vec()
    }
}

impl<K: Ord> FrozenOrderedBag<K> {
    /// Build from `(key, count)` pairs: the counts of equivalent keys are
    /// summed onto the first representative, and zero sums are omitted.
    /// O(n log n).
    ///
    /// # Errors
    /// [`BagCountOverflow`] if a multiplicity or the total would exceed
    /// `u64::MAX`. The check runs before any entry moves, so the error holds
    /// the input unchanged, in its original order, with its zero-count
    /// entries; nothing is dropped.
    pub fn try_from_counts(
        input: Vec<(K, u64)>,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, BagCountOverflow>> {
        match checked_total_and_zeros(&input) {
            Ok((total, _)) => Ok(Self::from_parts(reduce_sorted(input), total)),
            Err(error) => Err(rejected(input, error)),
        }
    }

    /// Multiplicity of `key`; zero when absent. O(log n).
    #[inline]
    pub fn count<Q>(&self, key: &Q) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let Some((k, c)) = crate::family::ordered_search::candidate_ref(&self.counts, |(k, _)| {
            k.borrow().cmp(key)
        }) else {
            return 0;
        };
        core::hint::select_unpredictable(k.borrow().cmp(key) == Ordering::Equal, *c, 0)
    }

    /// `true` if `key` has a nonzero multiplicity.
    #[inline]
    pub fn contains<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let Some((k, _)) = crate::family::ordered_search::candidate_ref(&self.counts, |(k, _)| {
            k.borrow().cmp(key)
        }) else {
            return false;
        };
        k.borrow().cmp(key) == Ordering::Equal
    }

    /// Stored key representative and its multiplicity.
    #[inline]
    pub fn get<Q>(&self, key: &Q) -> Option<(&K, u64)>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let pair = crate::family::ordered_search::candidate_ref(&self.counts, |(k, _)| {
            k.borrow().cmp(key)
        })?;
        core::hint::select_unpredictable(
            pair.0.borrow().cmp(key) == Ordering::Equal,
            Some(slice_count(pair)),
            None,
        )
    }

    /// Back to the paired mutable family. O(n) bulk build.
    #[must_use]
    pub fn thaw(self) -> MutableOrderedBag<K> {
        MutableOrderedBag {
            counts: self.counts.into_vec().into_iter().collect(),
            total: self.total,
        }
    }
}

ordered_bag_ops!(FrozenOrderedBag, FrozenOrderedBag::from_parts);

/// Each occurrence of a key adds one to its multiplicity; the first
/// representative is kept.
///
/// # Panics
/// If the iterator yields more than `u64::MAX` keys.
impl<K: Ord> FromIterator<K> for FrozenOrderedBag<K> {
    fn from_iter<I: IntoIterator<Item = K>>(iter: I) -> Self {
        iter.into_iter().collect::<MutableOrderedBag<K>>().freeze()
    }
}

impl<K: fmt::Debug> fmt::Debug for FrozenOrderedBag<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a, K> IntoIterator for &'a FrozenOrderedBag<K> {
    type Item = (&'a K, u64);
    type IntoIter = OrderedBagIter<'a, K>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K> IntoIterator for FrozenOrderedBag<K> {
    type Item = (K, u64);
    type IntoIter = OrderedBagIntoIter<K>;
    fn into_iter(self) -> Self::IntoIter {
        OrderedBagIntoIter(self.counts.into_vec().into_iter())
    }
}

/// Membership in the support: `true` for a key with a nonzero multiplicity.
impl<K, Q> SetContains<Q> for FrozenOrderedBag<K>
where
    K: Ord + Borrow<Q>,
    Q: Ord + ?Sized,
{
    fn contains(&self, query: &Q) -> bool {
        Self::contains(self, query)
    }
}

/// The provided batch methods: one length check, then one lookup per query,
/// in caller order.
impl<K, Q> BatchContains<Q> for FrozenOrderedBag<K>
where
    K: Ord + Borrow<Q>,
    Q: Ord + ?Sized,
{
}

impl<K> sealed::SnapshotValue for FrozenOrderedBag<K> {}
impl<K> SnapshotValue for FrozenOrderedBag<K> {}

// ===========================================================================
// MutableOrderedBag
// ===========================================================================

/// Mutable ordered bag with a private tree representation and a `u64` total.
///
/// The [module contract](super) applies. `freeze` creates its sole frozen
/// partner, [`FrozenOrderedBag`].
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableOrderedBag;
/// let mut bag = MutableOrderedBag::new();
/// assert_eq!(bag.try_add("x", 3).unwrap(), 3);
/// assert_eq!(bag.try_insert("x").unwrap(), 4);
/// assert_eq!(bag.remove("x", 4), 4);
/// assert!(bag.is_empty());                      // a zero multiplicity is absent
/// assert!(bag.try_add("y", u64::MAX).is_ok());
/// assert!(bag.try_insert("z").is_err());        // the total would overflow
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MutableOrderedBag<K> {
    // Invariants: every count is nonzero; `total` is the exact sum.
    counts: BTreeMap<K, u64>,
    total: u64,
}

impl<K> Default for MutableOrderedBag<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K> MutableOrderedBag<K> {
    /// Empty; does not allocate.
    pub const fn new() -> Self {
        Self {
            counts: BTreeMap::new(),
            total: 0,
        }
    }

    fn from_parts(counts: Vec<(K, u64)>, total: u64) -> Self
    where
        K: Ord,
    {
        Self {
            counts: counts.into_iter().collect(),
            total,
        }
    }

    /// Sum of every multiplicity.
    pub fn total_count(&self) -> u64 {
        self.total
    }
    /// Number of distinct keys.
    pub fn distinct_len(&self) -> usize {
        self.counts.len()
    }
    /// `true` when no key is present.
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }
    /// Remove every key.
    ///
    /// The bag is empty before a key is dropped: if a key's `Drop` panics,
    /// the bag stays empty with a zero total.
    pub fn clear(&mut self) {
        let detached = core::mem::take(&mut self.counts);
        self.total = 0;
        drop(detached);
    }
    /// Ascending `(key, multiplicity)` pairs.
    pub fn iter(&self) -> MutableOrderedBagIter<'_, K> {
        let project: TreeCount<'_, K> = tree_count;
        MutableOrderedBagIter(self.counts.iter().map(project))
    }

    /// Freeze into [`FrozenOrderedBag`]: O(n) flatten, no comparisons.
    #[must_use]
    pub fn freeze(self) -> FrozenOrderedBag<K> {
        FrozenOrderedBag {
            counts: self.counts.into_iter().collect(),
            total: self.total,
        }
    }
}

impl<K: Ord> MutableOrderedBag<K> {
    /// Build from `(key, count)` pairs, as
    /// [`FrozenOrderedBag::try_from_counts`].
    ///
    /// # Errors
    /// [`BagCountOverflow`] with the input unchanged, in its original order;
    /// nothing is dropped.
    pub fn try_from_counts(
        input: Vec<(K, u64)>,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, BagCountOverflow>> {
        FrozenOrderedBag::try_from_counts(input).map(FrozenOrderedBag::thaw)
    }

    /// Add `count` occurrences of `key` and return its new multiplicity. An
    /// existing key keeps its stored representative. Adding zero changes
    /// nothing.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the multiplicity or the total would exceed
    /// `u64::MAX`. The error holds `key`; the bag is unchanged.
    pub fn try_add(&mut self, key: K, count: u64) -> Result<u64, Rejected<K, BagCountOverflow>> {
        // A multiplicity is at most the total, so this one check covers both.
        let Ok(total) = add_total(self.total, count) else {
            return Err(rejected(key, BagCountOverflow));
        };
        if count == 0 {
            return Ok(self.count(&key));
        }
        let slot = self.counts.entry(key).or_insert(0);
        *slot += count;
        self.total = total;
        Ok(*slot)
    }

    /// Add one occurrence of `key` and return its new multiplicity.
    ///
    /// # Errors
    /// As [`try_add`](Self::try_add).
    pub fn try_insert(&mut self, key: K) -> Result<u64, Rejected<K, BagCountOverflow>> {
        self.try_add(key, 1)
    }

    /// Remove up to `count` occurrences of `key` and return the number
    /// removed. A key whose multiplicity reaches zero is removed.
    ///
    /// A panic in a key comparison leaves the bag unchanged. A panic in the
    /// `Drop` of a removed key leaves the bag without that key and with the
    /// matching total.
    pub fn remove<Q>(&mut self, key: &Q, count: u64) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let Some(slot) = self.counts.get_mut(key) else {
            return 0;
        };
        if count < *slot {
            *slot -= count;
            self.total -= count;
            return count;
        }
        // The multiplicity reaches zero. The slot keeps its count until the
        // whole entry is detached, so a comparison that panics in this second
        // search cannot leave a zero count or a stale total.
        self.remove_all(key)
    }

    /// Remove every occurrence of `key` and return its former multiplicity.
    ///
    /// The panic contract of [`remove`](Self::remove) applies.
    pub fn remove_all<Q>(&mut self, key: &Q) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let Some((detached, removed)) = self.counts.remove_entry(key) else {
            return 0;
        };
        self.total -= removed;
        // The key's `Drop` runs last, after the total is exact again.
        drop(detached);
        removed
    }

    /// Multiplicity of `key`; zero when absent.
    pub fn count<Q>(&self, key: &Q) -> u64
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.counts.get(key).copied().unwrap_or(0)
    }

    /// `true` if `key` has a nonzero multiplicity.
    pub fn contains<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.counts.contains_key(key)
    }

    /// Stored key representative and its multiplicity.
    pub fn get<Q>(&self, key: &Q) -> Option<(&K, u64)>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.counts.get_key_value(key).map(tree_count)
    }
}

ordered_bag_ops!(MutableOrderedBag, MutableOrderedBag::from_parts);

/// Each occurrence of a key adds one to its multiplicity; the first
/// representative is kept.
///
/// # Panics
/// If the iterator yields more than `u64::MAX` keys.
impl<K: Ord> FromIterator<K> for MutableOrderedBag<K> {
    fn from_iter<I: IntoIterator<Item = K>>(iter: I) -> Self {
        let mut bag = Self::new();
        bag.extend(iter);
        bag
    }
}

/// Each occurrence of a key adds one to its multiplicity.
///
/// # Panics
/// If the total would exceed `u64::MAX`.
impl<K: Ord> Extend<K> for MutableOrderedBag<K> {
    fn extend<I: IntoIterator<Item = K>>(&mut self, iter: I) {
        for key in iter {
            assert!(self.try_insert(key).is_ok(), "bag count exceeds u64::MAX");
        }
    }
}

impl<K: fmt::Debug> fmt::Debug for MutableOrderedBag<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a, K> IntoIterator for &'a MutableOrderedBag<K> {
    type Item = (&'a K, u64);
    type IntoIter = MutableOrderedBagIter<'a, K>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Membership in the support: `true` for a key with a nonzero multiplicity.
impl<K, Q> SetContains<Q> for MutableOrderedBag<K>
where
    K: Ord + Borrow<Q>,
    Q: Ord + ?Sized,
{
    fn contains(&self, query: &Q) -> bool {
        Self::contains(self, query)
    }
}

/// The provided batch methods: one length check, then one lookup per query,
/// in caller order.
impl<K, Q> BatchContains<Q> for MutableOrderedBag<K>
where
    K: Ord + Borrow<Q>,
    Q: Ord + ?Sized,
{
}

impl<K> FreezeWith<Compact> for MutableOrderedBag<K> {
    type Output = FrozenOrderedBag<K>;
    fn freeze_with(self, _: Compact) -> Self::Output {
        self.freeze()
    }
}
