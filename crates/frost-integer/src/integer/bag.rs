//! Frozen encoded integer bag: ranked support keys beside a biased count
//! column.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;

use frost_core::bag::BagCountOverflow;

use super::{
    FrozenIntSet, IntKey, IntRankRepr, IntRankedKeys, IntRankedPolicy, IntSetError, IntSetIter,
    IntSetLimits, IntSetRepr,
};
use crate::read::{BatchContains, SetContains, check_batch_len};
use crate::{Rejected, SnapshotValue};
use frost_core::__private::{rejected, sealed};

/// Why a [`FrozenIntBag`] could not be built from its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntBagBuildError {
    /// A multiplicity, or the total over all keys, would exceed `u64::MAX`.
    Count(BagCountOverflow),
    /// The support keys were rejected: a codec-law violation, a budget excess
    /// or a staging overflow.
    Keys(IntSetError),
}

impl fmt::Display for IntBagBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Count(error) => error.fmt(f),
            Self::Keys(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for IntBagBuildError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Count(error) => Some(error),
            Self::Keys(error) => Some(error),
        }
    }
}

impl From<BagCountOverflow> for IntBagBuildError {
    fn from(error: BagCountOverflow) -> Self {
        Self::Count(error)
    }
}

impl From<IntSetError> for IntBagBuildError {
    fn from(error: IntSetError) -> Self {
        Self::Keys(error)
    }
}

/// Width of the count column of a [`FrozenIntBag`].
///
/// A bag stores `count - 1` for each key in the narrowest width that holds
/// its greatest count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IntBagCountRepr {
    /// Every count is one: no count bytes. Also the empty bag.
    AllOne,
    /// One byte per key: the greatest count is at most `256`.
    U8,
    /// Two bytes per key: the greatest count is at most `65_536`.
    U16,
    /// Four bytes per key: the greatest count is at most `u32::MAX + 1`.
    U32,
    /// Eight bytes per key: the greatest count is at most `u64::MAX`.
    U64,
}

/// Biased counts in rank order: slot `r` holds `count - 1` of the key with
/// rank `r`.
///
/// Invariant: the variant is the narrowest one that holds the greatest count,
/// so two bags with equal counts have equal columns.
#[derive(Clone, PartialEq, Eq, Hash)]
enum CountColumn {
    AllOne,
    U8(Box<[u8]>),
    U16(Box<[u16]>),
    U32(Box<[u32]>),
    U64(Box<[u64]>),
}

impl CountColumn {
    /// Pack counts, each at least one, into the narrowest column.
    fn from_counts(mut counts: Vec<u64>) -> Self {
        fn narrow<T: TryFrom<u64>>(counts: &[u64]) -> Box<[T]> {
            counts
                .iter()
                .map(|&count| {
                    T::try_from(count - 1).unwrap_or_else(|_| {
                        unreachable!("the column width holds the greatest count")
                    })
                })
                .collect()
        }

        debug_assert!(counts.iter().all(|&count| count != 0));
        let greatest_biased = counts.iter().copied().max().unwrap_or(1) - 1;
        if greatest_biased == 0 {
            Self::AllOne
        } else if u8::try_from(greatest_biased).is_ok() {
            Self::U8(narrow(&counts))
        } else if u16::try_from(greatest_biased).is_ok() {
            Self::U16(narrow(&counts))
        } else if u32::try_from(greatest_biased).is_ok() {
            Self::U32(narrow(&counts))
        } else {
            for count in &mut counts {
                *count -= 1;
            }
            Self::U64(counts.into_boxed_slice())
        }
    }

    /// Count of the key with rank `rank`.
    #[inline]
    fn get(&self, rank: usize) -> u64 {
        match self {
            Self::AllOne => 1,
            Self::U8(biased) => u64::from(biased[rank]) + 1,
            Self::U16(biased) => u64::from(biased[rank]) + 1,
            Self::U32(biased) => u64::from(biased[rank]) + 1,
            // A stored value is at most `u64::MAX - 1`.
            Self::U64(biased) => biased[rank] + 1,
        }
    }

    fn repr(&self) -> IntBagCountRepr {
        match self {
            Self::AllOne => IntBagCountRepr::AllOne,
            Self::U8(_) => IntBagCountRepr::U8,
            Self::U16(_) => IntBagCountRepr::U16,
            Self::U32(_) => IntBagCountRepr::U32,
            Self::U64(_) => IntBagCountRepr::U64,
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Self::AllOne => 0,
            Self::U8(biased) => size_of_val(&**biased),
            Self::U16(biased) => size_of_val(&**biased),
            Self::U32(biased) => size_of_val(&**biased),
            Self::U64(biased) => size_of_val(&**biased),
        }
    }
}

/// The five pointwise multiplicity operations.
#[derive(Clone, Copy)]
enum Op {
    Sum,
    MaxUnion,
    Intersection,
    Difference,
    AbsoluteDifference,
}

impl Op {
    /// Result multiplicity for a left multiplicity `a` and a right
    /// multiplicity `b`, where zero means absent.
    #[inline]
    fn apply(self, a: u64, b: u64) -> Result<u64, BagCountOverflow> {
        match self {
            Self::Sum => a.checked_add(b).ok_or(BagCountOverflow),
            Self::MaxUnion => Ok(a.max(b)),
            Self::Intersection => Ok(a.min(b)),
            Self::Difference => Ok(a.saturating_sub(b)),
            Self::AbsoluteDifference => Ok(a.abs_diff(b)),
        }
    }

    /// Whether the result takes the smaller limits of the two operands.
    /// `Difference` keeps the left operand's limits, as the set difference
    /// does.
    const fn shares_limits(self) -> bool {
        !matches!(self, Self::Difference)
    }
}

/// Checked sum of every input count, and whether a count is zero.
///
/// Each multiplicity is at most the total. This one pass therefore finds
/// every per-key and aggregate overflow before an entry moves.
fn scan_counts<K>(input: &[(K, u64)]) -> Result<(u64, bool), BagCountOverflow> {
    let mut total = 0_u64;
    let mut has_zero = false;
    for (_, count) in input {
        total = total.checked_add(*count).ok_or(BagCountOverflow)?;
        has_zero |= *count == 0;
    }
    Ok((total, has_zero))
}

/// Ranked support keys and one summed count per rank.
type Grouped<K> = (IntRankedKeys<K>, Vec<u64>);

/// The unchanged input with the reason its keys were refused.
type RefusedKeys<K> = Rejected<Vec<(K, u64)>, IntSetError>;

/// Group `input` by key and sum the counts of each key.
///
/// This function is the one place that turns input entries into ranked keys
/// and counts. A single-pass merging constructor on [`IntRankedKeys`] can
/// replace its body without a change to the callers.
///
/// The caller has checked the total, so no sum overflows. `has_zero` says
/// whether an input count is zero.
fn group_counts<K: IntKey>(
    input: Vec<(K, u64)>,
    has_zero: bool,
    policy: IntRankedPolicy,
) -> Result<Grouped<K>, RefusedKeys<K>> {
    fn sums(offsets: &[usize], counts: &[u64]) -> Vec<u64> {
        offsets
            .windows(2)
            .map(|fiber| counts[fiber[0]..fiber[1]].iter().sum())
            .collect()
    }

    if !has_zero {
        // Every key has a positive sum: the grouped keys are the support.
        let (keys, offsets, counts) = IntRankedKeys::try_group_entries(input, policy)?;
        return Ok((keys, sums(&offsets, &counts)));
    }
    // A zero-count entry is not in the support, but its key is still
    // validated: check every input key first, with the input indices and
    // without a budget, then group the positive entries under `policy`.
    if let Err(error) = IntRankedKeys::price_entries(&input, IntRankedPolicy::sorted()) {
        return Err(rejected(input, error));
    }
    let positive: Vec<(K, u64)> = input
        .iter()
        .filter(|(_, count)| *count != 0)
        .copied()
        .collect();
    match IntRankedKeys::try_group_entries(positive, policy) {
        Ok((keys, offsets, counts)) => Ok((keys, sums(&offsets, &counts))),
        // Only a budget or a staging limit can refuse keys that passed the
        // validation above. The caller receives its own input.
        Err(rejection) => Err(rejected(input, rejection.error)),
    }
}

/// Frozen bag (multiset) of encoded integer keys.
///
/// The support (the keys with a nonzero count) is one [`IntRankedKeys`]. The
/// counts are one column in rank order that stores `count - 1` in the
/// narrowest of four widths, or nothing when every count is one (see
/// [`IntBagCountRepr`]). The total is a `u64`.
///
/// Construction sums the counts of a repeated key and omits a key whose
/// count is zero. A multiplicity or a total above `u64::MAX` is refused with
/// [`BagCountOverflow`] in every build profile; no count wraps or saturates.
/// A consuming constructor returns its input unchanged on any error. A
/// borrowed operation leaves both operands unchanged.
///
/// Equality, ordering and hashing are over the ascending `(key, count)`
/// sequence. They do not depend on the rank layout or the storage
/// representation.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::integer::{FrozenIntBag, IntBagCountRepr};
/// let a = FrozenIntBag::try_from_counts(vec![(7_u32, 2), (3, 1), (7, 1), (9, 0)]).unwrap();
/// let b = FrozenIntBag::try_from_counts(vec![(7_u32, 1), (1, 4)]).unwrap();
/// assert_eq!((a.count(&7), a.count(&9), a.total_count()), (3, 0, 4));
/// assert_eq!(a.count_repr(), IntBagCountRepr::U8);
/// assert_eq!(a.sum(&b).unwrap().count(&7), 4);
/// assert_eq!(a.difference(&b).unwrap().iter().collect::<Vec<_>>(), [(3, 1), (7, 2)]);
/// ```
pub struct FrozenIntBag<K: IntKey> {
    // Invariants: `counts` has one slot per key of `keys` (none for
    // `AllOne`); every count is at least one; `total` is their exact sum.
    keys: IntRankedKeys<K>,
    counts: CountColumn,
    total: u64,
}

impl<K: IntKey> FrozenIntBag<K> {
    /// Empty bag. Allocates no count storage.
    pub fn new() -> Self {
        Self {
            keys: IntRankedKeys::new(),
            counts: CountColumn::AllOne,
            total: 0,
        }
    }

    /// Build from `(key, count)` pairs under [`IntRankedPolicy::auto`].
    ///
    /// # Errors
    /// As [`try_from_counts_with_policy`](Self::try_from_counts_with_policy).
    pub fn try_from_counts(
        input: Vec<(K, u64)>,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, IntBagBuildError>> {
        Self::try_from_counts_with_policy(input, IntRankedPolicy::auto())
    }

    /// Build from `(key, count)` pairs under an explicit rank layout and
    /// budgets: the counts of a repeated key are summed, and a key whose
    /// count is zero is omitted.
    ///
    /// The budgets apply to the support, without the zero-count keys.
    ///
    /// # Errors
    /// [`IntBagBuildError::Count`] if a multiplicity or the total would
    /// exceed `u64::MAX`; this check runs first. [`IntBagBuildError::Keys`]
    /// for a codec-law violation of any input key (also the key of a
    /// zero-count entry), a budget excess or a staging overflow. The error
    /// holds the original vector: same allocation, same order, every entry,
    /// with its zero-count entries.
    pub fn try_from_counts_with_policy(
        input: Vec<(K, u64)>,
        policy: IntRankedPolicy,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, IntBagBuildError>> {
        let (total, has_zero) = match scan_counts(&input) {
            Ok(scan) => scan,
            Err(error) => return Err(rejected(input, IntBagBuildError::Count(error))),
        };
        match group_counts(input, has_zero, policy) {
            Ok((keys, counts)) => {
                debug_assert_eq!(keys.len(), counts.len());
                Ok(Self {
                    keys,
                    counts: CountColumn::from_counts(counts),
                    total,
                })
            }
            Err(rejection) => {
                let (input, error) = rejection.into_parts();
                Err(rejected(input, IntBagBuildError::Keys(error)))
            }
        }
    }

    /// Sum of every multiplicity.
    pub fn total_count(&self) -> u64 {
        self.total
    }

    /// Number of distinct keys.
    pub fn distinct_len(&self) -> usize {
        self.keys.len()
    }

    /// `true` when no key is present.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Multiplicity of `key`; zero when absent.
    #[inline]
    pub fn count(&self, key: &K) -> u64 {
        self.keys.rank(key).map_or(0, |rank| self.counts.get(rank))
    }

    /// `true` if `key` has a nonzero multiplicity.
    #[inline]
    pub fn contains(&self, key: &K) -> bool {
        self.keys.rank(key).is_some()
    }

    /// Visit the multiplicity of every query in caller order:
    /// `visit(index, count)`, with zero for an absent key.
    ///
    /// The rank layout is selected once per batch. The call allocates nothing.
    pub fn count_each(&self, keys: &[K], mut visit: impl FnMut(usize, u64)) {
        let counts = &self.counts;
        self.keys.rank_each(keys, |index, slot| {
            let count = if slot == IntRankedKeys::<K>::MISS {
                0
            } else {
                counts.get(slot)
            };
            visit(index, count);
        });
    }

    /// Write the multiplicity of every query to the matching slot of `out`.
    ///
    /// # Panics
    /// When `keys.len() != out.len()`, before any lookup or write.
    #[track_caller]
    pub fn count_batch(&self, keys: &[K], out: &mut [u64]) {
        check_batch_len("FrozenIntBag::count_batch", keys.len(), out.len());
        self.count_each(keys, |index, count| out[index] = count);
    }

    /// Ascending `(key, multiplicity)` pairs. Keys are reconstructed by value.
    pub fn iter(&self) -> IntBagIter<'_, K> {
        IntBagIter {
            keys: self.keys.iter(),
            counts: &self.counts,
            rank: 0,
            len: self.keys.len(),
        }
    }

    /// Ascending distinct keys, by value.
    pub fn keys(&self) -> IntSetIter<'_, K> {
        self.keys.iter()
    }

    /// The support as a set, sharing this bag's key storage.
    ///
    /// O(1): one reference-count increment. No key is copied, and the set
    /// holds no rank bytes.
    pub fn keys_set(&self) -> FrozenIntSet<K> {
        self.keys.keys_set()
    }

    /// The support: the keys with a nonzero multiplicity. Same as
    /// [`keys_set`](Self::keys_set).
    pub fn support(&self) -> FrozenIntSet<K> {
        self.keys.keys_set()
    }

    /// `true` if `set` holds the same key storage allocation as this bag.
    pub fn shares_storage_with(&self, set: &FrozenIntSet<K>) -> bool {
        self.keys.shares_storage_with(set)
    }

    /// The ranked support keys: rank lookups, prices and layout inspection.
    pub fn ranked_keys(&self) -> &IntRankedKeys<K> {
        &self.keys
    }

    /// Width of the count column.
    pub fn count_repr(&self) -> IntBagCountRepr {
        self.counts.repr()
    }

    /// Payload bytes of the count column: the distinct key count times the
    /// column width, and zero for [`IntBagCountRepr::AllOne`].
    pub fn count_bytes(&self) -> usize {
        self.counts.bytes()
    }

    /// Rank layout in use.
    pub fn rank_repr(&self) -> IntRankRepr {
        self.keys.rank_repr()
    }

    /// Key storage representation.
    pub fn representation(&self) -> IntSetRepr {
        self.keys.representation()
    }

    /// Representation limits passed on to [`keys_set`](Self::keys_set) and to
    /// the results of the binary operations.
    pub fn limits(&self) -> IntSetLimits {
        self.keys.limits()
    }

    /// Pointwise sum: each key has the sum of its two multiplicities.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if a multiplicity or the total would exceed
    /// `u64::MAX`. Both operands are unchanged.
    ///
    /// # Panics
    /// As [`max_union`](Self::max_union).
    pub fn sum(&self, other: &Self) -> Result<Self, BagCountOverflow> {
        self.combine(other, Op::Sum)
    }

    /// Pointwise maximum: each key has the greater of its two multiplicities.
    ///
    /// The result uses an automatic rank layout under the smaller dense
    /// budget of the two operands.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the total would exceed `u64::MAX`. Both
    /// operands are unchanged.
    ///
    /// # Panics
    /// If the keys of the two operands disagree on the codec laws (for
    /// example a codec whose order differs between calls), or if staging the
    /// result keys would exceed `isize::MAX` bytes. A lawful codec does not
    /// cause the first; the operands themselves already passed the second.
    pub fn max_union(&self, other: &Self) -> Result<Self, BagCountOverflow> {
        self.combine(other, Op::MaxUnion)
    }

    /// Pointwise minimum: each key has the lesser of its two multiplicities,
    /// and a key absent from either operand is absent.
    ///
    /// # Errors
    /// Never fails: no multiplicity or total exceeds the left operand's. The
    /// `Result` keeps the five operations uniform.
    ///
    /// # Panics
    /// As [`max_union`](Self::max_union).
    pub fn intersection(&self, other: &Self) -> Result<Self, BagCountOverflow> {
        self.combine(other, Op::Intersection)
    }

    /// Pointwise truncated subtraction: each key has its left multiplicity
    /// less its right one, and is absent at zero or below. The result keeps
    /// the left operand's limits.
    ///
    /// # Errors
    /// Never fails: no multiplicity or total exceeds the left operand's. The
    /// `Result` keeps the five operations uniform.
    ///
    /// # Panics
    /// As [`max_union`](Self::max_union).
    pub fn difference(&self, other: &Self) -> Result<Self, BagCountOverflow> {
        self.combine(other, Op::Difference)
    }

    /// Pointwise absolute difference: each key has the distance between its
    /// two multiplicities.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the total would exceed `u64::MAX`. Both
    /// operands are unchanged.
    ///
    /// # Panics
    /// As [`max_union`](Self::max_union).
    pub fn absolute_difference(&self, other: &Self) -> Result<Self, BagCountOverflow> {
        self.combine(other, Op::AbsoluteDifference)
    }

    /// Merge the two ascending `(key, count)` sequences under `op`, then rank
    /// the surviving keys.
    fn combine(&self, other: &Self, op: Op) -> Result<Self, BagCountOverflow> {
        let mut keys: Vec<K> = Vec::new();
        let mut counts: Vec<u64> = Vec::new();
        let mut total = 0_u64;
        let mut push = |key: K, count: u64| -> Result<(), BagCountOverflow> {
            if count != 0 {
                total = total.checked_add(count).ok_or(BagCountOverflow)?;
                keys.push(key);
                counts.push(count);
            }
            Ok(())
        };

        let mut left = self.iter().peekable();
        let mut right = other.iter().peekable();
        loop {
            match (left.peek().copied(), right.peek().copied()) {
                (Some((left_key, a)), Some((right_key, b))) => match left_key.cmp(&right_key) {
                    Ordering::Less => {
                        push(left_key, op.apply(a, 0)?)?;
                        left.next();
                    }
                    Ordering::Greater => {
                        push(right_key, op.apply(0, b)?)?;
                        right.next();
                    }
                    Ordering::Equal => {
                        push(left_key, op.apply(a, b)?)?;
                        left.next();
                        right.next();
                    }
                },
                (Some((left_key, a)), None) => {
                    push(left_key, op.apply(a, 0)?)?;
                    left.next();
                }
                (None, Some((right_key, b))) => {
                    push(right_key, op.apply(0, b)?)?;
                    right.next();
                }
                (None, None) => break,
            }
        }

        let limits = if op.shares_limits() {
            self.keys.limits().common(other.keys.limits())
        } else {
            self.keys.limits()
        };
        let policy = IntRankedPolicy::auto().with_dense_budget(limits.max_dense_bytes());
        let ranked = IntRankedKeys::try_from_keys(keys, policy).unwrap_or_else(|rejection| {
            panic!("integer bag operation failed: {}", rejection.error)
        });
        assert_eq!(
            ranked.len(),
            counts.len(),
            "integer bag operation failed: the merged keys are not strictly ascending"
        );
        Ok(Self {
            keys: ranked,
            counts: CountColumn::from_counts(counts),
            total,
        })
    }
}

impl<K: IntKey> Default for FrozenIntBag<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: IntKey> Clone for FrozenIntBag<K> {
    /// Shares the key storage and copies the count column.
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            counts: self.counts.clone(),
            total: self.total,
        }
    }
}

impl<K: IntKey> PartialEq for FrozenIntBag<K> {
    fn eq(&self, other: &Self) -> bool {
        // The column is canonical for its counts, so column equality is
        // count equality.
        self.total == other.total
            && self.counts == other.counts
            && self.keys.keys_set() == other.keys.keys_set()
    }
}
impl<K: IntKey> Eq for FrozenIntBag<K> {}

impl<K: IntKey> PartialOrd for FrozenIntBag<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<K: IntKey> Ord for FrozenIntBag<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.iter().cmp(other.iter())
    }
}

impl<K: IntKey> Hash for FrozenIntBag<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.keys.keys_set().hash(state);
        self.counts.hash(state);
    }
}

impl<K: IntKey + fmt::Debug> fmt::Debug for FrozenIntBag<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a, K: IntKey> IntoIterator for &'a FrozenIntBag<K> {
    type Item = (K, u64);
    type IntoIter = IntBagIter<'a, K>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K: IntKey> SetContains<K> for FrozenIntBag<K> {
    fn contains(&self, key: &K) -> bool {
        self.contains(key)
    }
}

impl<K: IntKey> BatchContains<K> for FrozenIntBag<K> {
    /// Resolves the batch through the rank kernel: one layout dispatch.
    #[track_caller]
    fn contains_batch(&self, queries: &[K], out: &mut [bool]) {
        check_batch_len("contains_batch", queries.len(), out.len());
        self.keys.rank_each(queries, |index, slot| {
            out[index] = slot != IntRankedKeys::<K>::MISS;
        });
    }
}

impl<K: IntKey> sealed::SnapshotValue for FrozenIntBag<K> {}
impl<K: IntKey> SnapshotValue for FrozenIntBag<K> {}

/// Ascending `(key, multiplicity)` pairs of a [`FrozenIntBag`].
pub struct IntBagIter<'a, K: IntKey> {
    keys: IntSetIter<'a, K>,
    counts: &'a CountColumn,
    rank: usize,
    len: usize,
}

impl<K: IntKey> Clone for IntBagIter<'_, K> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            counts: self.counts,
            rank: self.rank,
            len: self.len,
        }
    }
}

impl<K: IntKey> Iterator for IntBagIter<'_, K> {
    type Item = (K, u64);
    fn next(&mut self) -> Option<Self::Item> {
        if self.rank == self.len {
            return None;
        }
        let key = self.keys.next()?;
        let count = self.counts.get(self.rank);
        self.rank += 1;
        Some((key, count))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.len - self.rank;
        (remaining, Some(remaining))
    }
}
impl<K: IntKey> ExactSizeIterator for IntBagIter<'_, K> {}
impl<K: IntKey> FusedIterator for IntBagIter<'_, K> {}

impl<K: IntKey> fmt::Debug for IntBagIter<'_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntBagIter")
            .field("remaining", &(self.len - self.rank))
            .finish_non_exhaustive()
    }
}
