use alloc::boxed::Box;
use alloc::vec::Vec;

use super::Shared as Arc;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;
use core::marker::PhantomData;

use super::dense::dense_bytes;
use super::storage::{
    Duplicates, Operation, RANK_BATCH, RANK_MISS, RankIndex, RankedCommit, StagingShape, Storage,
    StorageRuns, Word, Words, plan_ranked,
};
use super::{
    IntKey, IntRankRepr, IntRankedPolicy, IntRankedPrices, IntSetError, IntSetLimits, IntSetPolicy,
    IntSetRepr, IntSetStatistics, IntWord,
};
use crate::read::{
    Cardinality, ElementType, Elements, SetContains, ValueElements, check_batch_len,
};
use crate::{Rejected, SnapshotValue};
use frost_core::__private::{rejected, sealed};
use frost_core::plan::TryFreezePlan;
use frost_domain::IntWord as _;

/// Smallest input for which a temporary bitmap replaces a comparison sort.
const BITMAP_SORT_MIN: usize = 64;

/// Whether sorting through a bitmap is linear and bounded: the bitmap over the
/// observed span is no larger than the staged codes themselves, so temporary
/// staging at most doubles. This is a staging choice, not a representation;
/// the planner still selects the stored layout from the sorted codes.
fn bitmap_sort_pays<W: Word>(words: &[W], low: W, high: W) -> bool {
    words.len() >= BITMAP_SORT_MIN
        && dense_bytes(low.to_u64(), high.to_u64()) <= size_of_val(words) as u128
}

/// Sort and deduplicate codes within `[low, high]` by setting and reading bits.
fn bitmap_sort<W: Word>(words: &mut Vec<W>, low: W, high: W) {
    let base = low.to_u64() & !63;
    let blocks = usize::try_from(dense_bytes(low.to_u64(), high.to_u64()) / 8)
        .expect("the bitmap is no larger than the staged codes");
    let mut bits = alloc::vec![0_u64; blocks];
    for &word in words.iter() {
        let offset = word.to_u64() - base;
        bits[usize::try_from(offset >> 6).expect("offset within the bitmap")] |= 1 << (offset & 63);
    }
    words.clear();
    let mut block_base = base;
    for mut block in bits {
        while block != 0 {
            let code = block_base + u64::from(block.trailing_zeros());
            block &= block - 1;
            words.push(W::try_from_u64(code).expect("a staged code of this width"));
        }
        block_base = block_base.wrapping_add(64);
    }
}

/// A structurally frozen set of losslessly encoded integer-domain values.
///
/// Storage is private and selected when constructed. Each instance has sorted,
/// dense-window, width-specific Roaring, or shared chunked storage. Feature unification never
/// adds representations to an already available profile. The `int-set` feature
/// enables the complete profile with `alloc`. The optional `std` feature enables
/// supported runtime CPU dispatch in the Roaring dependency.
///
/// Cloning shares the immutable storage in O(1). An algebra result equal to an
/// operand shares that operand's allocation when its representation satisfies
/// the result policy. Chunked storage additionally shares untouched 2^16-code
/// containers between versions. Reference counts are atomic where the target
/// supports pointer-width atomics and non-atomic otherwise.
///
/// Iteration reconstructs `K` by value. There is no borrowed `&K`, mutable view,
/// implicit numeric-range fill, or complement over all possible word patterns.
/// Use `valid_universe.difference(&set)` for a domain-relative complement.
///
/// Counts are `u64`; this type implements [`Cardinality`], not [`crate::read::Len`].
/// [`try_len`](Self::try_len) makes conversion to a target's `usize` explicit.
/// The complete `u64` universe has 2^64 members and cannot be represented by
/// this cardinality contract. A sparse set can still span that entire universe;
/// [`IntSetStatistics::span`] uses `u128` to describe it without overflow.
/// The phantom key preserves its lifetimes and auto-trait restrictions even
/// though only unsigned codes are physically stored.
#[must_use]
pub struct FrozenIntSet<K: IntKey> {
    storage: Arc<Storage<K::Word>>,
    limits: IntSetLimits,
    key: PhantomData<K>,
}

impl<K: IntKey> FrozenIntSet<K> {
    /// Empty sorted set with a shared storage header and no member buffer.
    pub fn new() -> Self {
        Self::from_storage(Storage::empty(), IntSetLimits::default())
    }

    fn from_storage(storage: Storage<K::Word>, limits: IntSetLimits) -> Self {
        Self::from_shared(Arc::new(storage), limits)
    }

    /// Wrap existing shared storage. This is the zero-copy handoff from a
    /// ranked family to its key set: it clones no word storage and adds no
    /// rank bytes to the set.
    pub(crate) fn from_shared(storage: Arc<Storage<K::Word>>, limits: IntSetLimits) -> Self {
        Self {
            storage,
            limits,
            key: PhantomData,
        }
    }

    pub(crate) fn shared_storage(&self) -> &Arc<Storage<K::Word>> {
        &self.storage
    }

    pub(crate) fn decode_word(word: K::Word) -> K {
        decode::<K>(word)
    }

    /// Encode keys, validate their observed codec laws, normalize, and plan storage.
    ///
    /// Duplicates collapse according to the canonical integer code. This profile
    /// reconstructs full keys under the [`IntKey`] laws; it cannot retain metadata
    /// that a codec discards. Normalization needs O(n) staging storage. Input that
    /// arrives strictly ascending or strictly descending is not sorted by
    /// comparison; other input whose span fits a bitmap no larger than the staged
    /// codes is normalized in linear time with that much additional temporary
    /// storage; the rest is sorted once in O(n log n) time. Checked validation adds linear codec work. Policy limits
    /// cover the documented candidate costs, not staging storage or the allocator.
    ///
    /// # Errors
    /// Returns a codec-law violation observed in the input, a rejected explicit
    /// representation, or an unrepresentable cardinality. Consumed input is not
    /// returned; use [`crate::TryFreezeWith`] on an owned source to recover it on failure.
    /// User codec/ordering panics and allocator failures are not returned as errors.
    pub fn try_from_iter<I: IntoIterator<Item = K>>(
        input: I,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        let iter = input.into_iter();
        let (low, high) = iter.size_hint();
        let mut words = Vec::new();
        if Some(low) == high && low <= 1_048_576 {
            let _ = words.try_reserve_exact(low);
        }
        for (index, key) in iter.enumerate() {
            let word = key.encode();
            let decoded = K::decode(&word).ok_or(IntSetError::InvalidCode { index })?;
            if decoded != key || decoded.cmp(&key) != Ordering::Equal {
                return Err(IntSetError::CodecRoundTrip { index });
            }
            if decoded.encode() != word {
                return Err(IntSetError::NonCanonicalCode { index });
            }
            words.push(word);
        }
        Self::normalize(words, policy)
    }

    /// Import encoded members with checked decoding and canonicality validation.
    ///
    /// This accepts logical words, not an unchecked serialized backend. Gaps in
    /// a restricted key domain are rejected. Duplicates and input order normalize
    /// exactly as in [`try_from_iter`](Self::try_from_iter).
    ///
    /// # Errors
    /// Returns an invalid/noncanonical code, observed order violation, or rejected
    /// storage policy. The consumed source is not returned. Allocation failures
    /// and panics in user code follow ordinary Rust behavior.
    pub fn try_from_encoded<I: IntoIterator<Item = K::Word>>(
        input: I,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        let iter = input.into_iter();
        let (low, high) = iter.size_hint();
        let mut words = Vec::new();
        if Some(low) == high && low <= 1_048_576 {
            let _ = words.try_reserve_exact(low);
        }
        for (index, word) in iter.enumerate() {
            let key = K::decode(&word).ok_or(IntSetError::InvalidCode { index })?;
            if key.encode() != word {
                return Err(IntSetError::NonCanonicalCode { index });
            }
            words.push(word);
        }
        Self::normalize(words, policy)
    }

    /// Sort, deduplicate, and check that decoded order follows code order.
    ///
    /// The staged codes are classified by scans that stop at the first
    /// counterexample. Strictly ascending codes are already sorted and unique.
    /// Strictly descending codes are reversed. Other codes whose span is no
    /// larger than the staged codes are normalized through a temporary bitmap
    /// in linear time; the rest are sorted by comparison. Every path then runs
    /// the same validation pass over the sorted codes.
    fn normalize(mut words: Vec<K::Word>, policy: IntSetPolicy) -> Result<Self, IntSetError> {
        if !words.windows(2).all(|pair| pair[0] < pair[1]) {
            if words.windows(2).all(|pair| pair[0] > pair[1]) {
                words.reverse();
            } else {
                let (low, high) = words
                    .iter()
                    .fold((words[0], words[0]), |(low, high), &word| {
                        (low.min(word), high.max(word))
                    });
                if bitmap_sort_pays(&words, low, high) {
                    bitmap_sort(&mut words, low, high);
                } else {
                    words.sort_unstable();
                    words.dedup();
                }
            }
        }
        let mut previous = None;
        for (index, &word) in words.iter().enumerate() {
            let key = K::decode(&word).ok_or(IntSetError::InvalidCode { index })?;
            if key.encode() != word {
                return Err(IntSetError::NonCanonicalCode { index });
            }
            if previous.is_some_and(|prior: K| prior.cmp(&key) != Ordering::Less) {
                return Err(IntSetError::NonMonotonicEncoding { index });
            }
            previous = Some(key);
        }
        Storage::from_sorted(words, policy)
            .map(|storage| Self::from_storage(storage, policy.limits()))
    }

    /// Rebuild the same logical codes under an explicit policy, without decoding.
    ///
    /// This uses representation-aware conversion and retains the supplied limits
    /// for subsequent algebra. It may allocate or enumerate codes and is not a
    /// cheap view conversion. Storage may be shared when the existing
    /// representation already satisfies the policy. A forced backend applies
    /// to this operation only; its limits persist in later algebra.
    ///
    /// # Errors
    /// Returns the selected representation's budget or partition rejection. This
    /// set remains unchanged, including when rebuilding fails.
    pub fn with_policy(&self, policy: IntSetPolicy) -> Result<Self, IntSetError> {
        self.storage
            .replan_shared(policy)
            .map(|storage| Self::from_shared(storage, policy.limits()))
    }

    /// Representation limits retained by this set and composed by default algebra.
    pub const fn limits(&self) -> IntSetLimits {
        self.limits
    }

    /// Automatic result policy carrying this set's retained representation limits.
    ///
    /// This does not recover the backend requested during construction. Default
    /// union, intersection, and symmetric difference take the smaller limits;
    /// difference keeps the left operand's limits.
    pub const fn policy(&self) -> IntSetPolicy {
        self.limits.automatic()
    }

    /// Estimated payload bytes of the selected representation, for diagnostics.
    ///
    /// Sorted and dense payloads are exact. Roaring uses container statistics
    /// to estimate its buffer and index storage; chunked storage counts container
    /// payloads and index entries. This is not a resident-memory measurement.
    /// This estimate excludes storage headers, reference counts, allocator
    /// overhead, temporary allocations, and memory retained by other versions.
    pub fn payload_bytes(&self) -> u64 {
        self.storage.payload_bytes()
    }

    /// Whether both sets use the same immutable storage allocation.
    ///
    /// Equal sets with different result limits may share storage if that
    /// representation satisfies both sets' limits.
    pub fn shares_storage_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storage, &other.storage)
    }

    /// Number of 2^16-code containers physically shared with `other`.
    ///
    /// Only chunked storage shares containers; every other pair reports zero.
    pub fn shared_chunks(&self, other: &Self) -> u64 {
        self.storage.shared_chunks(&other.storage)
    }

    /// Number of chunk containers, or zero for other representations.
    pub fn chunk_count(&self) -> u64 {
        self.storage.chunk_count()
    }

    /// Exact member-buffer payload bytes for sorted and dense storage.
    ///
    /// Returns `None` for Roaring or chunked noncontiguous storage. This excludes the set
    /// wrapper, allocator headers, temporary allocations, and process overhead.
    pub fn contiguous_payload_bytes(&self) -> Option<usize> {
        self.storage.contiguous_payload_bytes()
    }

    /// Actual representation, for diagnostics.
    pub fn representation(&self) -> IntSetRepr {
        self.storage.representation()
    }

    /// Number of distinct members, cached independently of iteration.
    pub fn cardinality(&self) -> u64 {
        self.storage.cardinality()
    }

    /// Cardinality if it fits this target's address-sized integer.
    pub fn try_len(&self) -> Option<usize> {
        usize::try_from(self.cardinality()).ok()
    }

    /// Whether the set has no members.
    pub fn is_empty(&self) -> bool {
        self.cardinality() == 0
    }

    /// Membership lookup, encoding the query once.
    pub fn contains(&self, key: &K) -> bool {
        self.storage.contains(key.encode())
    }

    /// Inclusive logical bounds, reconstructed from cached encoded bounds.
    ///
    /// # Panics
    /// Panics if a previously valid code no longer decodes because the codec
    /// violates its stability law, or if user decoding itself panics.
    pub fn bounds(&self) -> Option<(K, K)> {
        self.storage
            .bounds()
            .map(|(first, last)| (decode::<K>(first), decode::<K>(last)))
    }

    /// Ascending logical members, reconstructed by value as requested.
    ///
    /// Decoding is checked; a law-breaking decoder can panic during traversal.
    pub fn iter(&self) -> IntSetIter<'_, K> {
        IntSetIter {
            words: self.storage.iter(),
            key: PhantomData,
        }
    }

    /// Ascending canonical codes, without reconstructing keys or exposing a backend.
    pub fn encoded_values(&self) -> EncodedValues<'_, K::Word> {
        EncodedValues {
            words: self.storage.iter(),
        }
    }

    pub(crate) fn word_runs(&self) -> StorageRuns<'_, K::Word> {
        self.storage.runs()
    }

    /// Scan encoded members to explain their distribution, without decoding keys.
    pub fn statistics(&self) -> IntSetStatistics {
        let encoded_bounds = self
            .storage
            .bounds()
            .map(|(low, high)| (low.to_u64(), high.to_u64()));
        let mut statistics = IntSetStatistics {
            cardinality: self.cardinality(),
            encoded_bounds,
            span: encoded_bounds.map_or(0, |(low, high)| u128::from(high) - u128::from(low) + 1),
            runs: 0,
            high32_partitions: 0,
        };
        let mut previous: Option<u64> = None;
        for word in self.encoded_values() {
            let word = word.to_u64();
            if previous.and_then(|previous| previous.checked_add(1)) != Some(word) {
                statistics.runs += 1;
            }
            if previous.is_none_or(|previous| previous >> 32 != word >> 32) {
                statistics.high32_partitions += 1;
            }
            previous = Some(word);
        }
        statistics
    }

    /// Number of common members, using encoded backend kernels without decoding.
    ///
    /// Dense/Roaring pairs may allocate temporary compressed storage when a
    /// bounded byte conversion replaces many membership probes. Chunked/Dense
    /// pairs count directly against the overlapping dense words.
    pub fn intersection_len(&self, other: &Self) -> u64 {
        if Arc::ptr_eq(&self.storage, &other.storage) {
            self.cardinality()
        } else {
            self.storage.intersection_len(&other.storage)
        }
    }

    /// Cardinality of the union, without allocating a result.
    ///
    /// May allocate temporary conversion storage as in [`intersection_len`](Self::intersection_len).
    ///
    /// # Panics
    /// Panics if the mathematical cardinality exceeds `u64::MAX`.
    pub fn union_len(&self, other: &Self) -> u64 {
        self.cardinality()
            .checked_add(other.cardinality() - self.intersection_len(other))
            .expect("integer set union cardinality exceeds u64")
    }

    /// Cardinality of members present only in this set.
    ///
    /// May allocate temporary conversion storage as in [`intersection_len`](Self::intersection_len).
    pub fn difference_len(&self, other: &Self) -> u64 {
        self.cardinality() - self.intersection_len(other)
    }

    /// Cardinality of members present in exactly one operand.
    ///
    /// May allocate temporary conversion storage as in [`intersection_len`](Self::intersection_len).
    ///
    /// # Panics
    /// Panics if the mathematical cardinality exceeds `u64::MAX`.
    pub fn symmetric_difference_len(&self, other: &Self) -> u64 {
        let common = self.intersection_len(other);
        (self.cardinality() - common)
            .checked_add(other.cardinality() - common)
            .expect("integer set symmetric difference cardinality exceeds u64")
    }

    /// Whether every member is present in `other`.
    pub fn is_subset(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storage, &other.storage) || self.storage.is_subset(&other.storage)
    }
    /// Whether every member of `other` is present in this set.
    pub fn is_superset(&self, other: &Self) -> bool {
        other.is_subset(self)
    }
    /// Whether the sets have no common member.
    pub fn is_disjoint(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.storage, &other.storage) {
            self.is_empty()
        } else {
            self.storage.is_disjoint(&other.storage)
        }
    }

    /// Materialize the encoded intersection without decoding logical keys.
    ///
    /// Uses the smaller dense-byte and Roaring-partition limit from the two
    /// operands. Result storage preserves or promotes compact representations.
    /// Use [`intersection_with_policy`](Self::intersection_with_policy) to choose
    /// explicit limits or a forced result representation.
    pub fn intersection(&self, other: &Self) -> Self {
        self.binary_default(
            other,
            Operation::Intersection,
            self.limits.common(other.limits),
        )
    }

    /// Materialize the encoded union without synthesizing new domain codes.
    ///
    /// Uses the smaller dense-byte and Roaring-partition limit from the operands.
    /// Dense windows beyond that budget can promote to Roaring; sorted storage
    /// remains a fallback when compressed candidates are ineligible.
    ///
    /// # Panics
    /// Panics if the mathematical cardinality exceeds `u64::MAX`.
    pub fn union(&self, other: &Self) -> Self {
        self.binary_default(other, Operation::Union, self.limits.common(other.limits))
    }

    /// Materialize this set minus `other`, keeping this set's representation limits.
    pub fn difference(&self, other: &Self) -> Self {
        self.binary_default(other, Operation::Difference, self.limits)
    }

    /// Materialize members present in exactly one operand.
    ///
    /// Uses the smaller dense-byte and Roaring-partition limit from the operands.
    ///
    /// # Panics
    /// Panics if the mathematical cardinality exceeds `u64::MAX`.
    pub fn symmetric_difference(&self, other: &Self) -> Self {
        self.binary_default(
            other,
            Operation::SymmetricDifference,
            self.limits.common(other.limits),
        )
    }

    /// Materialize an intersection with explicit result representation and limits.
    ///
    /// The supplied policy replaces inherited limits for the returned set.
    /// Neither input changes. Codec values remain encoded throughout the operation.
    ///
    /// # Errors
    /// Returns a rejected forced representation or unrepresentable cardinality.
    /// Allocation failures are not converted into returned errors.
    pub fn intersection_with_policy(
        &self,
        other: &Self,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        self.binary_checked(other, Operation::Intersection, policy)
    }

    /// Materialize a union with explicit result representation and limits.
    ///
    /// # Errors
    /// Returns a rejected forced representation or cardinality exceeding u64.
    /// Allocation failures are not converted into returned errors.
    pub fn union_with_policy(
        &self,
        other: &Self,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        self.binary_checked(other, Operation::Union, policy)
    }

    /// Materialize a difference with explicit result representation and limits.
    ///
    /// # Errors
    /// Returns a rejected forced representation or unrepresentable cardinality.
    /// Allocation failures are not converted into returned errors.
    pub fn difference_with_policy(
        &self,
        other: &Self,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        self.binary_checked(other, Operation::Difference, policy)
    }

    /// Materialize a symmetric difference with explicit result policy.
    ///
    /// # Errors
    /// Returns a rejected forced representation or cardinality exceeding u64.
    /// Allocation failures are not converted into returned errors.
    pub fn symmetric_difference_with_policy(
        &self,
        other: &Self,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        self.binary_checked(other, Operation::SymmetricDifference, policy)
    }

    fn binary_default(&self, other: &Self, operation: Operation, limits: IntSetLimits) -> Self {
        self.binary_checked(other, operation, limits.automatic())
            .unwrap_or_else(|error| panic!("integer set operation failed: {error}"))
    }

    fn binary_checked(
        &self,
        other: &Self,
        operation: Operation,
        policy: IntSetPolicy,
    ) -> Result<Self, IntSetError> {
        if matches!(operation, Operation::Union | Operation::SymmetricDifference)
            && self
                .cardinality()
                .checked_add(other.cardinality())
                .is_none()
        {
            let common = self.intersection_len(other);
            let count = match operation {
                Operation::Union => self.cardinality().checked_add(other.cardinality() - common),
                Operation::SymmetricDifference => {
                    (self.cardinality() - common).checked_add(other.cardinality() - common)
                }
                Operation::Intersection | Operation::Difference => unreachable!(),
            };
            count.ok_or(IntSetError::CardinalityOverflow)?;
        }
        self.storage
            .binary(&other.storage, operation, policy)
            .map(|storage| Self::from_shared(storage, policy.limits()))
    }
}

fn decode<K: IntKey>(word: K::Word) -> K {
    K::decode(&word).expect("WordCodec::decode rejected a previously validated code")
}

impl<K: IntKey> Default for FrozenIntSet<K> {
    fn default() -> Self {
        Self::new()
    }
}
impl<K: IntKey> Clone for FrozenIntSet<K> {
    /// O(1): increments the immutable storage's reference count.
    fn clone(&self) -> Self {
        Self::from_shared(Arc::clone(&self.storage), self.limits)
    }
}

/// Automatic, checked construction. Panics on an observed codec-law violation.
impl<K: IntKey> FromIterator<K> for FrozenIntSet<K> {
    fn from_iter<I: IntoIterator<Item = K>>(input: I) -> Self {
        Self::try_from_iter(input, IntSetPolicy::auto())
            .unwrap_or_else(|error| panic!("integer set construction failed: {error}"))
    }
}

impl<K: IntKey> PartialEq for FrozenIntSet<K> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storage, &other.storage) || self.storage.equals(&other.storage)
    }
}
impl<K: IntKey> Eq for FrozenIntSet<K> {}
impl<K: IntKey> PartialOrd for FrozenIntSet<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<K: IntKey> Ord for FrozenIntSet<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        if Arc::ptr_eq(&self.storage, &other.storage) {
            Ordering::Equal
        } else {
            self.storage.compare(&other.storage)
        }
    }
}
impl<K: IntKey> Hash for FrozenIntSet<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.storage.hash_into(state);
    }
}
impl<K: IntKey + fmt::Debug> fmt::Debug for FrozenIntSet<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// Borrowing iterator yielding reconstructed logical values in ascending order.
///
/// Cardinality can exceed `usize`; no `ExactSizeIterator` promise is made.
pub struct IntSetIter<'a, K: IntKey> {
    words: Words<'a, K::Word>,
    key: PhantomData<K>,
}
impl<K: IntKey> Clone for IntSetIter<'_, K> {
    fn clone(&self) -> Self {
        Self {
            words: self.words.clone(),
            key: PhantomData,
        }
    }
}
impl<K: IntKey> Iterator for IntSetIter<'_, K> {
    type Item = K;
    fn next(&mut self) -> Option<K> {
        self.words.next().map(decode::<K>)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.words.size_hint()
    }
    /// The remaining count is cached; no key is decoded.
    fn count(self) -> usize {
        self.words.count()
    }
    /// Select the representation once for the whole traversal. `for_each`,
    /// `sum`, and other adapters built on `fold` take this path; `for` loops
    /// and `collect` still call `next`.
    fn fold<B, F: FnMut(B, K) -> B>(self, init: B, mut f: F) -> B {
        self.words
            .fold(init, |accumulator, word| f(accumulator, decode::<K>(word)))
    }
}
impl<K: IntKey> FusedIterator for IntSetIter<'_, K> {}
impl<K: IntKey> fmt::Debug for IntSetIter<'_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntSetIter")
            .field("size_hint", &self.size_hint())
            .finish_non_exhaustive()
    }
}

/// Borrowing iterator over canonical unsigned codes, independent of the backend.
pub struct EncodedValues<'a, W: IntWord> {
    words: Words<'a, W>,
}
impl<W: IntWord> Clone for EncodedValues<'_, W> {
    fn clone(&self) -> Self {
        Self {
            words: self.words.clone(),
        }
    }
}
impl<W: IntWord> Iterator for EncodedValues<'_, W> {
    type Item = W;
    fn next(&mut self) -> Option<W> {
        self.words.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.words.size_hint()
    }
    /// The remaining count is cached; no member is visited.
    fn count(self) -> usize {
        self.words.count()
    }
    /// Select the representation once for the whole traversal.
    fn fold<B, F: FnMut(B, W) -> B>(self, init: B, f: F) -> B {
        self.words.fold(init, f)
    }
}
impl<W: IntWord> FusedIterator for EncodedValues<'_, W> {}
impl<W: IntWord> fmt::Debug for EncodedValues<'_, W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncodedValues")
            .field("size_hint", &self.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'a, K: IntKey> IntoIterator for &'a FrozenIntSet<K> {
    type Item = K;
    type IntoIter = IntSetIter<'a, K>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<K: IntKey> ElementType for FrozenIntSet<K> {
    type Item = K;
}
impl<K: IntKey> Cardinality for FrozenIntSet<K> {
    fn cardinality(&self) -> u64 {
        self.cardinality()
    }
}
impl<K: IntKey> SetContains<K> for FrozenIntSet<K> {
    fn contains(&self, key: &K) -> bool {
        self.contains(key)
    }
}
impl<K: IntKey> ValueElements for FrozenIntSet<K> {
    type Values<'a>
        = IntSetIter<'a, K>
    where
        Self: 'a;
    fn values(&self) -> Self::Values<'_> {
        self.iter()
    }
}

impl<K: IntKey> sealed::SnapshotValue for FrozenIntSet<K> {}
impl<K: IntKey> SnapshotValue for FrozenIntSet<K> {}

impl<S, K> TryFreezePlan<S> for IntSetPolicy
where
    S: Elements<Item = K>,
    K: IntKey,
{
    type Output = FrozenIntSet<K>;
    type Error = Rejected<S, IntSetError>;

    fn try_freeze(self, source: S) -> Result<Self::Output, Self::Error> {
        match FrozenIntSet::try_from_iter(source.elements().copied(), self) {
            Ok(set) => Ok(set),
            Err(error) => Err(rejected(source, error)),
        }
    }
}

/// Frozen integer keys with a sibling rank directory.
///
/// This is the shared key column of the ranked `Encoded` families. It holds
/// one shared storage allocation (sorted, dense, or chunked; never Roaring),
/// a [`IntRankRepr`] directory built from that storage, the retained set
/// limits, and a key phantom. The rank of a key is its position among the
/// keys in ascending code order, so ranks are the slots `0..len()` of a
/// value column stored beside the keys.
///
/// [`keys_set`](Self::keys_set) projects a [`FrozenIntSet`] that shares the
/// storage allocation: it copies no words and the set holds no rank bytes.
/// Scalar and batch rank lookups allocate nothing.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::integer::{IntRankedKeys, IntRankedPolicy};
/// let entries = vec![(30_u32, "c"), (10, "a"), (20, "b"), (10, "z")];
/// let (keys, values) = IntRankedKeys::try_from_entries(entries, IntRankedPolicy::auto()).unwrap();
/// assert_eq!(keys.rank(&10), Some(0));
/// assert_eq!(values[keys.rank(&10).unwrap()], "z");
/// assert_eq!(keys.rank(&15), None);
/// let mut ranks = [0; 3];
/// keys.rank_batch(&[30, 15, 20], &mut ranks);
/// assert_eq!(ranks, [2, IntRankedKeys::<u32>::MISS, 1]);
/// assert!(keys.shares_storage_with(&keys.keys_set()));
/// ```
#[must_use]
pub struct IntRankedKeys<K: IntKey> {
    storage: Arc<Storage<K::Word>>,
    rank: RankIndex,
    limits: IntSetLimits,
    key: PhantomData<K>,
}

impl<K: IntKey> Clone for IntRankedKeys<K> {
    /// Shares the storage; copies the rank directory.
    fn clone(&self) -> Self {
        Self {
            storage: Arc::clone(&self.storage),
            rank: self.rank.clone(),
            limits: self.limits,
            key: PhantomData,
        }
    }
}

impl<K: IntKey> Default for IntRankedKeys<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: IntKey> fmt::Debug for IntRankedKeys<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntRankedKeys")
            .field("len", &self.storage.cardinality())
            .field("representation", &self.storage.representation())
            .field("rank", &self.rank.repr())
            .finish_non_exhaustive()
    }
}

impl<K: IntKey> IntRankedKeys<K> {
    /// Rank slot written by [`rank_batch`](Self::rank_batch) for a nonmember.
    pub const MISS: usize = RANK_MISS;

    /// Empty sorted keys with no member buffer and no rank bytes.
    pub fn new() -> Self {
        Self {
            storage: Arc::new(Storage::empty()),
            rank: RankIndex::SortedZeroCost,
            limits: IntRankedPolicy::auto().limits(),
            key: PhantomData,
        }
    }

    fn from_commit<V>(
        commit: RankedCommit<K::Word, V>,
        policy: IntRankedPolicy,
    ) -> (Self, Box<[V]>, Box<[usize]>) {
        let keys = Self {
            storage: commit.storage,
            rank: commit.rank,
            limits: policy.limits(),
            key: PhantomData,
        };
        (keys, commit.values, commit.offsets)
    }

    /// Freeze keys; duplicates collapse.
    ///
    /// # Errors
    /// Returns the unchanged input with a codec-law violation, a rejected
    /// layout budget, or a staging overflow. Nothing is moved or dropped
    /// before every check passes.
    pub fn try_from_keys(
        keys: Vec<K>,
        policy: IntRankedPolicy,
    ) -> Result<Self, Rejected<Vec<K>, IntSetError>> {
        match plan_ranked(
            &keys,
            |key| *key,
            StagingShape::of::<K, ()>(),
            Duplicates::Last,
            policy,
        ) {
            Ok(plan) => Ok(Self::from_commit(plan.commit(keys, |_| ()), policy).0),
            Err(error) => Err(rejected(keys, error)),
        }
    }

    /// Freeze `(key, value)` entries. For a repeated key the last entry wins;
    /// the earlier entries are dropped after every check passes. Values are
    /// returned in rank order: `values[keys.rank(&k)?]` is the value of `k`.
    ///
    /// # Errors
    /// Returns the unchanged input, in its original order and allocation,
    /// with a codec-law violation (with the input index), a rejected layout
    /// budget, or a staging overflow. No value is dropped or moved early.
    #[allow(clippy::type_complexity)]
    pub fn try_from_entries<V>(
        entries: Vec<(K, V)>,
        policy: IntRankedPolicy,
    ) -> Result<(Self, Box<[V]>), Rejected<Vec<(K, V)>, IntSetError>> {
        match plan_ranked(
            &entries,
            |entry| entry.0,
            StagingShape::of::<(K, V), V>(),
            Duplicates::Last,
            policy,
        ) {
            Ok(plan) => {
                let (keys, values, _) =
                    Self::from_commit(plan.commit(entries, |(_, value)| value), policy);
                Ok((keys, values))
            }
            Err(error) => Err(rejected(entries, error)),
        }
    }

    /// Freeze `(key, value)` entries and keep every value, grouped by key.
    ///
    /// Returns the keys, fiber offsets, and the values. The values of the key
    /// with rank `r` are `values[offsets[r]..offsets[r + 1]]`. Postconditions:
    ///
    /// - `offsets.len() == keys.len() + 1`, `offsets[0] == 0`, and the last
    ///   offset is `values.len()`, which is the input length.
    /// - Empty input gives `offsets == [0]` and no values.
    /// - Each fiber is nonempty and keeps its values in input encounter
    ///   order, duplicates included.
    ///
    /// # Errors
    /// As [`try_from_entries`](Self::try_from_entries).
    #[allow(clippy::type_complexity)]
    pub fn try_group_entries<V>(
        entries: Vec<(K, V)>,
        policy: IntRankedPolicy,
    ) -> Result<(Self, Box<[usize]>, Box<[V]>), Rejected<Vec<(K, V)>, IntSetError>> {
        match plan_ranked(
            &entries,
            |entry| entry.0,
            StagingShape::of::<(K, V), V>(),
            Duplicates::All,
            policy,
        ) {
            Ok(plan) => {
                let (keys, values, offsets) =
                    Self::from_commit(plan.commit(entries, |(_, value)| value), policy);
                Ok((keys, offsets, values))
            }
            Err(error) => Err(rejected(entries, error)),
        }
    }

    /// Freeze `(key, value)` entries, merge the values of each repeated key,
    /// and omit the keys whose merged value `keep` rejects (for example a
    /// zero count). This is the seam for count columns such as encoded bags.
    ///
    /// Every key is validated first. Then, for each distinct key in
    /// ascending code order:
    ///
    /// 1. A key with one entry uses that entry's value. A key with several
    ///    entries folds them in input order: `merge(&first, &second)`, then
    ///    `merge(&total, &next)`. `merge` borrows the input values and returns
    ///    a new total, so a failure moves and drops no input entry.
    /// 2. `keep(&value)` decides whether the key is stored. It may also fail,
    ///    for example to check a running total across all kept keys.
    ///
    /// Omitted keys are not priced or stored. Values are returned in rank
    /// order: `values[keys.rank(&k)?]` is the merged value of `k`. Only after
    /// every check has passed are the input entries consumed: kept single
    /// values are moved, and the other entries are dropped.
    ///
    /// # Errors
    /// Returns every input entry, in its original order and allocation, with
    /// zero drops:
    /// - [`RankedMergeError::Keys`] for a codec-law violation, a rejected
    ///   layout budget, or a staging overflow (as
    ///   [`try_from_entries`](Self::try_from_entries));
    /// - [`RankedMergeError::Value`] for the first `merge` or `keep` failure
    ///   in ascending key order. `index` is the input index of the entry being
    ///   merged in, or for `keep`, of the key's last entry.
    ///
    /// Totals that `merge` produced before a failure are dropped; they are new
    /// values, not input entries. A panic in a user callback propagates, and
    /// unwinding drops the input once.
    #[allow(clippy::type_complexity)]
    pub(crate) fn try_merge_entries<V, E>(
        entries: Vec<(K, V)>,
        policy: IntRankedPolicy,
        mut merge: impl FnMut(&V, &V) -> Result<V, E>,
        mut keep: impl FnMut(&V) -> Result<bool, E>,
    ) -> Result<(Self, Box<[V]>), Rejected<Vec<(K, V)>, RankedMergeError<E>>> {
        let planned = StagingShape::of::<(K, V), V>().plan_selected(
            &entries,
            |entry: &(K, V)| entry.0,
            Duplicates::Last,
            policy,
            |fiber: &[(K::Word, usize)]| {
                let mut indices = fiber.iter().map(|&(_, index)| index);
                let first = indices.next().expect("a planned key has an entry");
                let mut last = first;
                let mut total: Option<V> = None;
                for index in indices {
                    let left = total.as_ref().unwrap_or(&entries[first].1);
                    let sum = merge(left, &entries[index].1)
                        .map_err(|error| RankedMergeError::Value { index, error })?;
                    total = Some(sum);
                    last = index;
                }
                let value = total.as_ref().unwrap_or(&entries[first].1);
                let kept =
                    keep(value).map_err(|error| RankedMergeError::Value { index: last, error })?;
                Ok(kept.then_some(total))
            },
        );
        match planned {
            Ok((plan, totals)) => {
                let (keys, mut values, _) =
                    Self::from_commit(plan.commit(entries, |(_, value)| value), policy);
                for (value, total) in values.iter_mut().zip(totals) {
                    if let Some(total) = total {
                        *value = total;
                    }
                }
                Ok((keys, values))
            }
            Err(error) => Err(rejected(entries, error)),
        }
    }

    /// Price every layout for `keys` and report the layout that
    /// [`try_from_keys`](Self::try_from_keys) would commit.
    ///
    /// This runs the validation and staging stages 1 to 3 (it allocates the
    /// order pairs and unique codes) but builds no storage.
    ///
    /// # Errors
    /// As [`try_from_keys`](Self::try_from_keys), without an input to return.
    pub fn price_keys(keys: &[K], policy: IntRankedPolicy) -> Result<IntRankedPrices, IntSetError> {
        plan_ranked(
            keys,
            |key| *key,
            StagingShape::of::<K, ()>(),
            Duplicates::Last,
            policy,
        )
        .map(|plan| plan.prices())
    }

    /// Price every layout for map entries (the last duplicate wins), with
    /// the value payload in the ledger and the `auto()` comparison.
    ///
    /// # Errors
    /// As [`try_from_entries`](Self::try_from_entries), without an input to return.
    pub fn price_entries<V>(
        entries: &[(K, V)],
        policy: IntRankedPolicy,
    ) -> Result<IntRankedPrices, IntSetError> {
        plan_ranked(
            entries,
            |entry| entry.0,
            StagingShape::of::<(K, V), V>(),
            Duplicates::Last,
            policy,
        )
        .map(|plan| plan.prices())
    }

    /// Number of keys.
    ///
    /// # Panics
    /// Never in practice: construction checked every staging buffer against
    /// `isize::MAX`, so the key count fits `usize`.
    pub fn len(&self) -> usize {
        // Construction checked every staging buffer against `isize::MAX`.
        usize::try_from(self.storage.cardinality()).expect("ranked key count fits usize")
    }

    /// Whether there are no keys.
    pub fn is_empty(&self) -> bool {
        self.storage.cardinality() == 0
    }

    /// Rank of `key`, or `None` if it is not a key. Allocates nothing.
    pub fn rank(&self, key: &K) -> Option<usize> {
        self.rank.rank(&self.storage, key.encode())
    }

    /// Visit the rank of every query in order, through fixed 64-slot stack
    /// blocks: `visit(query_index, slot)`, with [`MISS`](Self::MISS) for a
    /// nonmember. Repeated queries are visited each time. Allocates nothing.
    pub fn rank_each(&self, keys: &[K], mut visit: impl FnMut(usize, usize)) {
        let mut codes = [<K::Word as Word>::from_u64(0); RANK_BATCH];
        let mut slots = [RANK_MISS; RANK_BATCH];
        for (block, queries) in keys.chunks(RANK_BATCH).enumerate() {
            for (code, key) in codes.iter_mut().zip(queries) {
                *code = key.encode();
            }
            self.rank
                .rank_block(&self.storage, &codes[..queries.len()], &mut slots);
            for (offset, &slot) in slots[..queries.len()].iter().enumerate() {
                visit(block * RANK_BATCH + offset, slot);
            }
        }
    }

    /// Write the rank of `keys[i]` to `out[i]`, or [`MISS`](Self::MISS).
    ///
    /// # Panics
    /// Panics if the lengths differ, before reading a query or writing a slot.
    #[track_caller]
    pub fn rank_batch(&self, keys: &[K], out: &mut [usize]) {
        check_batch_len("IntRankedKeys::rank_batch", keys.len(), out.len());
        self.rank_each(keys, |index, slot| out[index] = slot);
    }

    /// Keys in ascending order (rank order), reconstructed by value.
    pub fn iter(&self) -> IntSetIter<'_, K> {
        IntSetIter {
            words: self.storage.iter(),
            key: PhantomData,
        }
    }

    /// Key set sharing this storage allocation: no word copy, no rank bytes.
    pub fn keys_set(&self) -> FrozenIntSet<K> {
        FrozenIntSet::from_shared(Arc::clone(&self.storage), self.limits)
    }

    /// Whether `set` uses this storage allocation.
    pub fn shares_storage_with(&self, set: &FrozenIntSet<K>) -> bool {
        Arc::ptr_eq(&self.storage, &set.storage)
    }

    /// Rank layout.
    pub fn rank_repr(&self) -> IntRankRepr {
        self.rank.repr()
    }

    /// Heap bytes of the rank directory (zero for sorted storage).
    pub fn rank_bytes(&self) -> usize {
        self.rank.bytes()
    }

    /// Storage representation of the keys.
    pub fn representation(&self) -> IntSetRepr {
        self.storage.representation()
    }

    /// Estimated storage payload bytes, as [`FrozenIntSet::payload_bytes`].
    pub fn payload_bytes(&self) -> u64 {
        self.storage.payload_bytes()
    }

    /// Set limits retained by projected key sets.
    pub const fn limits(&self) -> IntSetLimits {
        self.limits
    }
}

impl<'a, K: IntKey> IntoIterator for &'a IntRankedKeys<K> {
    type Item = K;
    type IntoIter = IntSetIter<'a, K>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K: IntKey> sealed::SnapshotValue for IntRankedKeys<K> {}
impl<K: IntKey> SnapshotValue for IntRankedKeys<K> {}

/// Failure of [`IntRankedKeys::try_merge_entries`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RankedMergeError<E> {
    /// A key failed validation, a layout budget, or a staging limit.
    Keys(IntSetError),
    /// `merge` or `keep` failed for the entry at input `index`.
    Value {
        /// Input index of the entry being merged in, or for `keep`, of the
        /// key's last entry.
        index: usize,
        /// The callback's error.
        error: E,
    },
}

impl<E> From<IntSetError> for RankedMergeError<E> {
    fn from(error: IntSetError) -> Self {
        Self::Keys(error)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use frost_test_support::trackers::{DropTracked, DropTracker};

    use super::{IntRankedKeys, RankedMergeError};
    use crate::integer::{IntRankRepr, IntRankedPolicy, IntSetError};

    type Counted = (u32, DropTracked<u64>);

    /// Rejects odd codes on decode, and orders codes from 10 downward
    /// against key order above 8 (a non-monotone codec).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct Odd(u32);
    impl frost_domain::Domain for Odd {}
    impl frost_domain::WordCodec for Odd {
        type Word = u32;
        fn encode(&self) -> u32 {
            if self.0 >= 8 { 18 - self.0 } else { self.0 }
        }
        fn decode(word: &u32) -> Option<Self> {
            match *word {
                code if code % 2 == 1 => None,
                code if code >= 8 => Some(Self(18 - code)),
                code => Some(Self(code)),
            }
        }
    }

    fn counted(tracker: &DropTracker, entries: &[(u32, u64)]) -> Vec<Counted> {
        entries
            .iter()
            .map(|&(key, count)| (key, tracker.track(count)))
            .collect()
    }

    fn snapshot(entries: &[Counted]) -> Vec<(u32, u64)> {
        entries
            .iter()
            .map(|(key, count)| (*key, *count.value()))
            .collect()
    }

    /// The bag seam: checked count sums, zero-count omission, a fallible
    /// running total, and input recovery with zero drops on every failure.
    // One registered case covers the crate-internal seam end to end.
    #[allow(clippy::too_many_lines)]
    #[test]
    fn ranked_merge_seam_merges_omits_and_recovers_input() {
        let sums = DropTracker::default();
        let merge = |left: &DropTracked<u64>, right: &DropTracked<u64>| {
            left.value()
                .checked_add(*right.value())
                .map(|sum| sums.track(sum))
                .ok_or("count overflow")
        };

        // Mixed zero and nonzero duplicates; omitted keys are never stored.
        for policy in [
            IntRankedPolicy::auto(),
            IntRankedPolicy::sorted(),
            IntRankedPolicy::dense(),
            IntRankedPolicy::chunked(),
        ] {
            let tracker = DropTracker::default();
            let entries = counted(
                &tracker,
                &[
                    (7, 2),
                    (3, 0),
                    (7, 0),
                    (9, 0),
                    (3, 4),
                    (7, 5),
                    (12, 1),
                    (9, 0),
                ],
            );
            let (keys, values) =
                IntRankedKeys::try_merge_entries(entries, policy, merge, |count| {
                    Ok::<_, &str>(*count.value() != 0)
                })
                .unwrap();
            assert_eq!(keys.iter().collect::<Vec<_>>(), [3, 7, 12]);
            let counts: Vec<u64> = values.iter().map(|count| *count.value()).collect();
            assert_eq!(counts, [4, 7, 1]);
            assert_eq!(values[keys.rank(&7).unwrap()].value(), &7);
            assert_eq!(keys.rank(&9), None);
            assert_eq!(keys.len(), 3);
            // Only the single entry of key 12 moved into the output; every other
            // input entry was dropped after the checks.
            tracker.assert_counts(1, 7);
            drop(values);
            tracker.assert_all_dropped(8);
        }
        assert_eq!(
            sums.live(),
            0,
            "merged totals are dropped with their outputs"
        );

        // Merge overflow: the input comes back intact, in order, unmoved.
        let tracker = DropTracker::default();
        let raw = [(5, 1), (2, u64::MAX), (5, 2), (2, 1)];
        let entries = counted(&tracker, &raw);
        let pointer = entries.as_ptr();
        let rejected =
            IntRankedKeys::try_merge_entries(entries, IntRankedPolicy::auto(), merge, |_| Ok(true))
                .unwrap_err();
        assert_eq!(
            rejected.error,
            RankedMergeError::Value {
                index: 3,
                error: "count overflow",
            }
        );
        tracker.assert_counts(4, 0);
        let input = rejected.into_input();
        assert_eq!(input.as_ptr(), pointer);
        assert_eq!(snapshot(&input), raw);
        drop(input);
        tracker.assert_all_dropped(4);
        assert_eq!(sums.live(), 0, "a partial total is dropped on failure");

        // A fallible running total across kept keys (the bag's final total).
        let tracker = DropTracker::default();
        let raw = [(1, u64::MAX - 1), (2, 1), (3, 1)];
        let entries = counted(&tracker, &raw);
        let mut total = 0_u64;
        let rejected =
            IntRankedKeys::try_merge_entries(entries, IntRankedPolicy::auto(), merge, |count| {
                total = total.checked_add(*count.value()).ok_or("total overflow")?;
                Ok(*count.value() != 0)
            })
            .unwrap_err();
        assert_eq!(
            rejected.error,
            RankedMergeError::Value {
                index: 2,
                error: "total overflow",
            }
        );
        tracker.assert_counts(3, 0);
        assert_eq!(snapshot(&rejected.into_input()), raw);

        // Budget and codec failures keep the input and report the key error.
        let tracker = DropTracker::default();
        let raw: Vec<(u32, u64)> = (0..64).map(|key| (key * 1_000, 1)).collect();
        let entries = counted(&tracker, &raw);
        let rejected = IntRankedKeys::try_merge_entries(
            entries,
            IntRankedPolicy::sorted().with_total_budget(255),
            merge,
            |_| Ok(true),
        )
        .unwrap_err();
        assert_eq!(
            rejected.error,
            RankedMergeError::Keys(IntSetError::BudgetExceeded {
                required_bytes: 256,
                max_bytes: 255,
            })
        );
        tracker.assert_counts(64, 0);
        assert_eq!(snapshot(&rejected.into_input()), raw);
        tracker.assert_all_dropped(64);

        // The budget is checked against kept keys only: 64 zero counts
        // plus one kept key fit a 4-byte sorted budget.
        let tracker = DropTracker::default();
        let mut raw: Vec<(u32, u64)> = (0..64).map(|key| (key * 1_000, 0)).collect();
        raw.push((5, 3));
        let entries = counted(&tracker, &raw);
        let (keys, values) = IntRankedKeys::try_merge_entries(
            entries,
            IntRankedPolicy::sorted().with_total_budget(4),
            merge,
            |count| Ok::<_, &str>(*count.value() != 0),
        )
        .unwrap();
        assert_eq!(keys.iter().collect::<Vec<_>>(), [5]);
        assert_eq!(keys.rank_repr(), IntRankRepr::SortedZeroCost);
        assert_eq!(values.len(), 1);
        tracker.assert_counts(1, 64);
        drop(values);

        // All counts zero: an empty result, and no key is stored.
        let tracker = DropTracker::default();
        let entries = counted(&tracker, &[(4, 0), (4, 0), (8, 0)]);
        let (keys, values) =
            IntRankedKeys::try_merge_entries(entries, IntRankedPolicy::auto(), merge, |count| {
                Ok::<_, &str>(*count.value() != 0)
            })
            .unwrap();
        assert!(keys.is_empty());
        assert!(values.is_empty());
        assert_eq!(keys.rank_bytes(), 0);
        tracker.assert_all_dropped(3);
        assert_eq!(sums.live(), 0);

        // Codec failures are found before any merge runs, including order
        // failures that only the sorted unique codes reveal.
        for (raw, expected) in [
            (
                [(Odd(2), 1_u64), (Odd(2), 1), (Odd(3), 1)],
                IntSetError::InvalidCode { index: 2 },
            ),
            (
                [(Odd(10), 1), (Odd(10), 1), (Odd(8), 1)],
                IntSetError::NonMonotonicEncoding { index: 1 },
            ),
        ] {
            let tracker = DropTracker::default();
            let entries: Vec<(Odd, DropTracked<u64>)> = raw
                .iter()
                .map(|&(key, count)| (key, tracker.track(count)))
                .collect();
            let mut merges = 0;
            let rejected = IntRankedKeys::try_merge_entries(
                entries,
                IntRankedPolicy::auto(),
                |left: &DropTracked<u64>, _: &DropTracked<u64>| {
                    merges += 1;
                    Ok::<_, &str>(sums.track(*left.value()))
                },
                |_| Ok(true),
            )
            .unwrap_err();
            assert_eq!(rejected.error, RankedMergeError::Keys(expected));
            assert_eq!(merges, 0, "no merge runs before every key is valid");
            tracker.assert_counts(3, 0);
            let keys: Vec<Odd> = rejected.into_input().iter().map(|entry| entry.0).collect();
            assert_eq!(keys, raw.map(|entry| entry.0));
            tracker.assert_all_dropped(3);
        }

        // The merge callback sees entries in input order within each key.
        let mut seen = vec![];
        let entries = vec![(1_u32, 10_u64), (2, 20), (1, 11), (1, 12)];
        let (_, values) = IntRankedKeys::try_merge_entries(
            entries,
            IntRankedPolicy::auto(),
            |left: &u64, right: &u64| {
                seen.push((*left, *right));
                Ok::<_, ()>(left * 100 + right)
            },
            |_| Ok(true),
        )
        .unwrap();
        assert_eq!(seen, [(10, 11), (1011, 12)]);
        assert_eq!(&*values, &[101_112, 20]);

        // A panic in the n-th merge unwinds through the plan: every input
        // entry and every total made before the panic drops exactly once
        // (a second drop of a tracked value would panic in its destructor).
        {
            extern crate std;
            use std::panic::{AssertUnwindSafe, catch_unwind};

            let raw = [(1, 1), (2, 4), (1, 2), (3, 7), (1, 3), (2, 5), (3, 8)];
            // Four merges in ascending key order; the two totals of key 1 chain.
            for panic_at in 1..=4 {
                for policy in [IntRankedPolicy::auto(), IntRankedPolicy::chunked()] {
                    let tracker = DropTracker::default();
                    let totals = DropTracker::default();
                    let entries = counted(&tracker, &raw);
                    let mut merges = 0;
                    let unwound = catch_unwind(AssertUnwindSafe(|| {
                        IntRankedKeys::try_merge_entries(
                            entries,
                            policy,
                            |left: &DropTracked<u64>, right: &DropTracked<u64>| {
                                merges += 1;
                                assert!(merges != panic_at, "merge {panic_at} panics");
                                Ok::<_, &str>(totals.track(left.value() + right.value()))
                            },
                            |_| Ok(true),
                        )
                    }));
                    assert!(unwound.is_err(), "merge {panic_at} did not panic");
                    tracker.assert_all_dropped(raw.len());
                    totals.assert_all_dropped(panic_at - 1);
                }
            }
        }
    }
}
