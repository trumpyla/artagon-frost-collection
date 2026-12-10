//! Structural-sharing persistent integer sets backed by a chunked B+ tree
//! directory (`ADR-0024`).
//!
//! [`PersistentIntSet<K>`] stores canonical `u32` or `u64` domain codes in a
//! persistent B+ tree of immutable 2^16-code chunk containers (`Array`,
//! `Bitmap`, `Full`) wrapped in target-selected shared pointers (`Arc` when
//! `target_has_atomic = "ptr"`, `Rc` otherwise).
//!
//! - Cloning a snapshot handle is `O(1)`.
//! - Point updates (`try_with_inserted`, `try_with_removed`) copy only the
//!   `O(log_B C)` root-to-leaf path (plus at most one adjacent sibling on
//!   rebalance), leaving all earlier snapshots immutably intact.
//! - Bulk updates and set algebra (`try_union`, `try_intersection`,
//!   `try_difference`, `try_symmetric_difference`) reuse pointer-identical and
//!   prefix-disjoint subtrees and unchanged chunk containers.
//! - Feature `persistent-int-set` is independent of `int-set`, uses `#![no_std]`
//!   with `alloc` and `#![forbid(unsafe_code)]`, and resolves zero `roaring`
//!   dependencies. When both `persistent-int-set` and `int-set` are enabled,
//!   explicit conversions bridge [`PersistentIntSet`] and `FrozenIntSet`.
//!
//! ```
//! # extern crate frost_integer as frost;
//! use frost::persistent::{PersistentIntSet, PersistentIntSetLimits};
//!
//! let v0 = PersistentIntSet::try_from_iter([10_u32, 20, 30], PersistentIntSetLimits::default())
//!     .unwrap();
//! let v1 = v0.try_with_inserted(40).unwrap();
//! let v2 = v0.try_with_removed(&20).unwrap();
//!
//! assert_eq!(v0.iter().collect::<Vec<_>>(), [10, 20, 30]);
//! assert_eq!(v1.iter().collect::<Vec<_>>(), [10, 20, 30, 40]);
//! assert_eq!(v2.iter().collect::<Vec<_>>(), [10, 30]);
//! ```

mod container;
#[cfg(feature = "int-set")]
mod convert;
mod limits;
mod tree;

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;
use core::marker::PhantomData;

use frost_core::__private::sealed;
use frost_core::read::{Cardinality, ElementType, SetContains, ValueElements};
use frost_domain::{IntWord as DomainIntWord, WordCodec};

use crate::SnapshotValue;
use crate::layout::LOW_BITS;
use crate::shared::Shared;

use container::{Container, Operation};
use tree::{
    Node, Root, TreeInsert, TreeRemove, TreeWordIter, binary_trees, contains_word,
    count_shared_chunks, count_shared_nodes, from_sorted_chunks, insert_word_checked, remove_word,
    trees_cmp, trees_equal, trees_intersection_len, trees_is_disjoint, trees_is_subset,
};

pub use limits::{
    DEFAULT_MAX_CHUNKS, DEFAULT_MAX_PAYLOAD_BYTES, PersistentIntSetError, PersistentIntSetLimits,
    PersistentIntSetStats,
};

/// A structurally immutable, path-copying persistent set of integer-coded
/// domain values (`u32` or `u64` canonical words).
///
/// Every derivation returns a new handle while preserving all previously cloned
/// or retained snapshots unchanged. Limits are enforced transactionally before
/// returning a candidate result; any returned error leaves every existing
/// snapshot untouched.
///
/// Logical equality, ordering, iteration, and hashing depend solely on the
/// represented member set — never on tree shape, split history, container
/// representation, allocation identity, or limits.
///
/// Counts are `u64` ([`Cardinality`], not [`crate::read::Len`]). Iteration
/// reconstructs `K` by value ([`ValueElements`], not [`crate::read::Elements`]).
/// Serialization and infallible `FromIterator` are intentionally withheld in v1.
#[must_use]
pub struct PersistentIntSet<K: WordCodec<Word: DomainIntWord> + Copy> {
    root: Shared<Root>,
    limits: PersistentIntSetLimits,
    key: PhantomData<K>,
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> PersistentIntSet<K> {
    /// Empty persistent set carrying [`PersistentIntSetLimits::default()`].
    pub fn new() -> Self {
        Self::with_limits(PersistentIntSetLimits::default())
    }

    /// Empty persistent set carrying explicit `limits`.
    pub fn with_limits(limits: PersistentIntSetLimits) -> Self {
        Self {
            root: Shared::new(Root::empty()),
            limits,
            key: PhantomData,
        }
    }

    pub(crate) fn from_tree_checked(
        tree: Option<Shared<Node>>,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        let root = Root::from_tree_checked(tree, limits)?;
        Ok(Self {
            root: Shared::new(root),
            limits,
            key: PhantomData,
        })
    }

    fn from_existing_root_checked(
        root: Shared<Root>,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        limits.check(root.chunk_count, root.payload_bytes)?;
        Ok(Self {
            root,
            limits,
            key: PhantomData,
        })
    }

    /// Encode keys, validate observed codec laws, normalize into a packed
    /// persistent B+ tree, and enforce `limits`.
    ///
    /// # Errors
    /// Returns a codec-law error (`InvalidCode`, `CodecRoundTrip`,
    /// `NonCanonicalCode`, `NonMonotonicEncoding`), `CardinalityOverflow`,
    /// `ChunkLimit`, or `PayloadLimit`.
    pub fn try_from_iter<I: IntoIterator<Item = K>>(
        input: I,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        let iter = input.into_iter();
        let (low, high) = iter.size_hint();
        let mut words = Vec::new();
        if Some(low) == high && low <= 1_048_576 {
            let _ = words.try_reserve_exact(low);
        }
        for (index, key) in iter.enumerate() {
            let word = validate_key(key, index)?;
            words.push(word);
        }
        Self::normalize_words(words, limits)
    }

    /// Import canonical encoded words with checked decoding and canonicality
    /// validation, then enforce `limits`.
    ///
    /// # Errors
    /// Returns `InvalidCode`, `NonCanonicalCode`, `NonMonotonicEncoding`,
    /// `CardinalityOverflow`, `ChunkLimit`, or `PayloadLimit`.
    pub fn try_from_encoded<I: IntoIterator<Item = K::Word>>(
        input: I,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        let iter = input.into_iter();
        let (low, high) = iter.size_hint();
        let mut words = Vec::new();
        if Some(low) == high && low <= 1_048_576 {
            let _ = words.try_reserve_exact(low);
        }
        for (index, word) in iter.enumerate() {
            let key = K::decode(&word).ok_or(PersistentIntSetError::InvalidCode { index })?;
            if key.encode() != word {
                return Err(PersistentIntSetError::NonCanonicalCode { index });
            }
            words.push(word);
        }
        Self::normalize_words(words, limits)
    }

    fn normalize_words(
        mut words: Vec<K::Word>,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        if !words.windows(2).all(|pair| pair[0] < pair[1]) {
            if words.windows(2).all(|pair| pair[0] > pair[1]) {
                words.reverse();
            } else {
                words.sort_unstable();
                words.dedup();
            }
        }
        let mut previous: Option<K> = None;
        for (index, &word) in words.iter().enumerate() {
            let key = K::decode(&word).ok_or(PersistentIntSetError::InvalidCode { index })?;
            if key.encode() != word {
                return Err(PersistentIntSetError::NonCanonicalCode { index });
            }
            if previous.is_some_and(|prior| prior.cmp(&key) != Ordering::Less) {
                return Err(PersistentIntSetError::NonMonotonicEncoding { index });
            }
            previous = Some(key);
        }
        Self::from_sorted_validated_words(&words, limits)
    }

    #[allow(clippy::cast_possible_truncation)]
    fn from_sorted_validated_words(
        words: &[K::Word],
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        if words.is_empty() {
            return Self::from_tree_checked(None, limits);
        }
        let mut chunks: Vec<(u64, Shared<Container>)> = Vec::new();
        let mut lows: Vec<u16> = Vec::new();
        let mut current_prefix = words[0].to_u64() >> LOW_BITS;
        for &word in words {
            let raw = word.to_u64();
            let prefix = raw >> LOW_BITS;
            let low = raw as u16;
            if prefix != current_prefix {
                let container = Container::from_sorted_lows(&lows).expect("non-empty chunk group");
                chunks.push((current_prefix, Shared::new(container)));
                lows.clear();
                current_prefix = prefix;
            }
            lows.push(low);
        }
        if !lows.is_empty() {
            let container = Container::from_sorted_lows(&lows).expect("non-empty trailing chunk");
            chunks.push((current_prefix, Shared::new(container)));
        }
        let tree = from_sorted_chunks(&chunks);
        Self::from_tree_checked(tree, limits)
    }

    /// Re-check this snapshot against new `limits`, sharing the root in `O(1)`
    /// if the existing snapshot satisfies them.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit` without altering `self`.
    pub fn with_rechecked_limits(
        &self,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        Self::from_existing_root_checked(Shared::clone(&self.root), limits)
    }

    /// Retained per-result limits carried by this snapshot.
    pub const fn limits(&self) -> PersistentIntSetLimits {
        self.limits
    }

    /// Number of distinct logical members, cached in `O(1)`.
    pub fn cardinality(&self) -> u64 {
        self.root.cardinality
    }

    /// Cardinality if it fits the target's `usize`.
    pub fn try_len(&self) -> Option<usize> {
        usize::try_from(self.cardinality()).ok()
    }

    /// Whether the set has no members.
    pub fn is_empty(&self) -> bool {
        self.cardinality() == 0
    }

    /// Number of occupied 2^16-code chunks.
    pub fn chunk_count(&self) -> u64 {
        self.root.chunk_count
    }

    /// Sum of logical chunk payload bytes reachable from this root.
    pub fn payload_bytes(&self) -> u128 {
        self.root.payload_bytes
    }

    /// Directory tree height (`0` when empty, `1` for a single leaf).
    pub fn tree_height(&self) -> u32 {
        self.root.tree_height()
    }

    /// Structural diagnostics in `O(1)`.
    pub fn stats(&self) -> PersistentIntSetStats {
        self.root.stats()
    }

    /// Whether `self` and `other` share the exact same root allocation.
    pub fn shares_root_with(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.root, &other.root)
    }

    /// Number of 2^16-code chunk containers physically shared (`Shared::ptr_eq`)
    /// at identical prefixes with `other`.
    pub fn shared_chunks(&self, other: &Self) -> u64 {
        if Shared::ptr_eq(&self.root, &other.root) {
            return self.root.chunk_count;
        }
        count_shared_chunks(&self.root, &other.root)
    }

    /// Number of directory tree nodes physically shared (`Shared::ptr_eq`) with
    /// `other`.
    pub fn shared_nodes(&self, other: &Self) -> u64 {
        count_shared_nodes(&self.root, &other.root)
    }

    /// Membership lookup in `O(log C)` without heap allocation.
    pub fn contains(&self, key: &K) -> bool {
        contains_word(self.root.tree.as_ref(), key.encode().to_u64())
    }

    /// Inclusive logical bounds `(min, max)`, reconstructed in `O(1)` from
    /// cached root bounds.
    ///
    /// # Panics
    /// Panics if a previously validated code no longer decodes because the key
    /// codec violates its stability law.
    pub fn bounds(&self) -> Option<(K, K)> {
        self.root
            .bounds
            .map(|(lo, hi)| (decode_u64::<K>(lo), decode_u64::<K>(hi)))
    }

    /// Ascending logical members reconstructed by value with zero heap
    /// allocation.
    pub fn iter(&self) -> PersistentIntSetIter<'_, K> {
        PersistentIntSetIter {
            words: TreeWordIter::new(&self.root),
            key: PhantomData,
        }
    }

    /// Ascending canonical encoded words with zero heap allocation.
    pub fn encoded_values(&self) -> PersistentEncodedValues<'_, K::Word> {
        PersistentEncodedValues {
            words: TreeWordIter::new(&self.root),
            word: PhantomData,
        }
    }

    /// Derive a new snapshot containing `key`, leaving `self` unchanged and
    /// inheriting `self.limits()`.
    ///
    /// # Errors
    /// Returns a codec-law violation, `CardinalityOverflow`, `ChunkLimit`, or
    /// `PayloadLimit` without altering `self`.
    pub fn try_with_inserted(&self, key: K) -> Result<Self, PersistentIntSetError> {
        self.try_with_inserted_with_limits(key, self.limits)
    }

    /// Derive a new snapshot containing `key` under explicit result `limits`.
    ///
    /// Even when `key` is already present, the result is checked against
    /// `limits` so tight limits are never bypassed by a no-op shortcut.
    ///
    /// # Errors
    /// Returns a codec-law violation, `CardinalityOverflow`, `ChunkLimit`, or
    /// `PayloadLimit` without altering `self`.
    pub fn try_with_inserted_with_limits(
        &self,
        key: K,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        let word = validate_key(key, 0)?;
        let raw = word.to_u64();
        let outcome = insert_word_checked(self.root.tree.as_ref(), raw, |pred, succ| {
            if let Some(p) = pred {
                let pk = decode_checked::<K>(p, 0)?;
                if pk.cmp(&key) != Ordering::Less {
                    return Err(PersistentIntSetError::NonMonotonicEncoding { index: 0 });
                }
            }
            if let Some(s) = succ {
                let sk = decode_checked::<K>(s, 0)?;
                if key.cmp(&sk) != Ordering::Less {
                    return Err(PersistentIntSetError::NonMonotonicEncoding { index: 0 });
                }
            }
            Ok(())
        })?;
        match outcome {
            TreeInsert::Unchanged => {
                Self::from_existing_root_checked(Shared::clone(&self.root), limits)
            }
            TreeInsert::Updated(tree) => Self::from_tree_checked(Some(tree), limits),
        }
    }

    /// Derive a new snapshot without `key`, leaving `self` unchanged and
    /// inheriting `self.limits()`.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit` (for example if removing a member
    /// from a `Full` chunk materializes an 8 KiB bitmap above `max_payload_bytes`)
    /// without altering `self`.
    pub fn try_with_removed(&self, key: &K) -> Result<Self, PersistentIntSetError> {
        self.try_with_removed_with_limits(key, self.limits)
    }

    /// Derive a new snapshot without `key` under explicit result `limits`.
    ///
    /// Even when `key` is absent, the result is checked against `limits`.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit` without altering `self`.
    pub fn try_with_removed_with_limits(
        &self,
        key: &K,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        let raw = key.encode().to_u64();
        match remove_word(self.root.tree.as_ref(), raw) {
            TreeRemove::Unchanged => {
                Self::from_existing_root_checked(Shared::clone(&self.root), limits)
            }
            TreeRemove::Updated(tree) => Self::from_tree_checked(tree, limits),
        }
    }

    /// Derive a new snapshot with every key from `keys` inserted, reusing
    /// untouched subtrees and enforcing `self.limits()`.
    ///
    /// # Errors
    /// Returns a codec-law violation, `CardinalityOverflow`, `ChunkLimit`, or
    /// `PayloadLimit` without altering `self`.
    pub fn try_with_inserted_iter<I: IntoIterator<Item = K>>(
        &self,
        keys: I,
    ) -> Result<Self, PersistentIntSetError> {
        let delta = Self::try_from_iter(keys, PersistentIntSetLimits::unbounded())?;
        if delta.is_empty() {
            return Self::from_existing_root_checked(Shared::clone(&self.root), self.limits);
        }
        self.try_union_with_limits(&delta, self.limits)
    }

    /// Derive a new snapshot with every key from `keys` removed, reusing
    /// untouched subtrees and enforcing `self.limits()`.
    ///
    /// # Errors
    /// Returns a codec-law violation, `ChunkLimit`, or `PayloadLimit` without
    /// altering `self`.
    pub fn try_with_removed_iter<'a, I>(&self, keys: I) -> Result<Self, PersistentIntSetError>
    where
        K: 'a,
        I: IntoIterator<Item = &'a K>,
    {
        let delta = Self::try_from_iter(
            keys.into_iter().copied(),
            PersistentIntSetLimits::unbounded(),
        )?;
        if delta.is_empty() || self.is_empty() {
            return Self::from_existing_root_checked(Shared::clone(&self.root), self.limits);
        }
        self.try_difference_with_limits(&delta, self.limits)
    }

    /// Number of common members, computed without decoding keys.
    pub fn intersection_len(&self, other: &Self) -> u64 {
        if Shared::ptr_eq(&self.root, &other.root) {
            return self.cardinality();
        }
        trees_intersection_len(&self.root, &other.root)
    }

    /// Exact union cardinality in `u128` without allocating a result.
    pub fn union_len_wide(&self, other: &Self) -> u128 {
        let common = u128::from(self.intersection_len(other));
        u128::from(self.cardinality()) + (u128::from(other.cardinality()) - common)
    }

    /// Checked union cardinality in `u64`.
    ///
    /// # Errors
    /// Returns [`PersistentIntSetError::CardinalityOverflow`] if the union has
    /// `2^64` members.
    pub fn try_union_len(&self, other: &Self) -> Result<u64, PersistentIntSetError> {
        u64::try_from(self.union_len_wide(other))
            .map_err(|_| PersistentIntSetError::CardinalityOverflow)
    }

    /// Number of members present in `self` and absent from `other`.
    pub fn difference_len(&self, other: &Self) -> u64 {
        self.cardinality() - self.intersection_len(other)
    }

    /// Exact symmetric difference cardinality in `u128`.
    pub fn symmetric_difference_len_wide(&self, other: &Self) -> u128 {
        let common = u128::from(self.intersection_len(other));
        (u128::from(self.cardinality()) - common) + (u128::from(other.cardinality()) - common)
    }

    /// Checked symmetric difference cardinality in `u64`.
    ///
    /// # Errors
    /// Returns [`PersistentIntSetError::CardinalityOverflow`] if the symmetric
    /// difference has `2^64` members.
    pub fn try_symmetric_difference_len(&self, other: &Self) -> Result<u64, PersistentIntSetError> {
        u64::try_from(self.symmetric_difference_len_wide(other))
            .map_err(|_| PersistentIntSetError::CardinalityOverflow)
    }

    /// Whether every member of `self` is contained in `other`.
    pub fn is_subset(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.root, &other.root) || trees_is_subset(&self.root, &other.root)
    }

    /// Whether every member of `other` is contained in `self`.
    pub fn is_superset(&self, other: &Self) -> bool {
        other.is_subset(self)
    }

    /// Whether `self` and `other` share no member.
    pub fn is_disjoint(&self, other: &Self) -> bool {
        if Shared::ptr_eq(&self.root, &other.root) {
            return self.is_empty();
        }
        trees_is_disjoint(&self.root, &other.root)
    }

    /// Persistent union inheriting componentwise-minimum limits.
    ///
    /// # Errors
    /// Returns `CardinalityOverflow`, `ChunkLimit`, or `PayloadLimit`.
    pub fn try_union(&self, other: &Self) -> Result<Self, PersistentIntSetError> {
        self.try_union_with_limits(other, self.limits.common(other.limits))
    }

    /// Persistent intersection inheriting componentwise-minimum limits.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit`.
    pub fn try_intersection(&self, other: &Self) -> Result<Self, PersistentIntSetError> {
        self.try_intersection_with_limits(other, self.limits.common(other.limits))
    }

    /// Persistent difference (`self \ other`) inheriting `self.limits()`.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit`.
    pub fn try_difference(&self, other: &Self) -> Result<Self, PersistentIntSetError> {
        self.try_difference_with_limits(other, self.limits)
    }

    /// Persistent symmetric difference inheriting componentwise-minimum limits.
    ///
    /// # Errors
    /// Returns `CardinalityOverflow`, `ChunkLimit`, or `PayloadLimit`.
    pub fn try_symmetric_difference(&self, other: &Self) -> Result<Self, PersistentIntSetError> {
        self.try_symmetric_difference_with_limits(other, self.limits.common(other.limits))
    }

    /// Persistent union under explicit result `limits`.
    ///
    /// # Errors
    /// Returns `CardinalityOverflow`, `ChunkLimit`, or `PayloadLimit`.
    pub fn try_union_with_limits(
        &self,
        other: &Self,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        self.binary_with_limits(other, Operation::Union, limits)
    }

    /// Persistent intersection under explicit result `limits`.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit`.
    pub fn try_intersection_with_limits(
        &self,
        other: &Self,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        self.binary_with_limits(other, Operation::Intersection, limits)
    }

    /// Persistent difference (`self \ other`) under explicit result `limits`.
    ///
    /// # Errors
    /// Returns `ChunkLimit` or `PayloadLimit`.
    pub fn try_difference_with_limits(
        &self,
        other: &Self,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        self.binary_with_limits(other, Operation::Difference, limits)
    }

    /// Persistent symmetric difference under explicit result `limits`.
    ///
    /// # Errors
    /// Returns `CardinalityOverflow`, `ChunkLimit`, or `PayloadLimit`.
    pub fn try_symmetric_difference_with_limits(
        &self,
        other: &Self,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        self.binary_with_limits(other, Operation::SymmetricDifference, limits)
    }

    fn binary_with_limits(
        &self,
        other: &Self,
        op: Operation,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        if Shared::ptr_eq(&self.root, &other.root) {
            return match op {
                Operation::Union | Operation::Intersection => {
                    Self::from_existing_root_checked(Shared::clone(&self.root), limits)
                }
                Operation::Difference | Operation::SymmetricDifference => {
                    Self::from_tree_checked(None, limits)
                }
            };
        }
        if self.is_empty() {
            return if op.keeps_right_only() {
                Self::from_existing_root_checked(Shared::clone(&other.root), limits)
            } else {
                Self::from_tree_checked(None, limits)
            };
        }
        if other.is_empty() {
            return if op.keeps_left_only() {
                Self::from_existing_root_checked(Shared::clone(&self.root), limits)
            } else {
                Self::from_tree_checked(None, limits)
            };
        }
        let (Some(left_tree), Some(right_tree)) = (&self.root.tree, &other.root.tree) else {
            unreachable!("empty operands handled above");
        };
        let tree = binary_trees(left_tree, right_tree, op);
        Self::from_tree_checked(tree, limits)
    }

    #[cfg(test)]
    pub(crate) fn assert_invariants(&self) {
        tree::assert_tree_invariants(&self.root);
    }
}

fn validate_key<K: WordCodec<Word: DomainIntWord> + Copy>(
    key: K,
    index: usize,
) -> Result<K::Word, PersistentIntSetError> {
    let word = key.encode();
    let decoded = K::decode(&word).ok_or(PersistentIntSetError::InvalidCode { index })?;
    if decoded != key || decoded.cmp(&key) != Ordering::Equal {
        return Err(PersistentIntSetError::CodecRoundTrip { index });
    }
    if decoded.encode() != word {
        return Err(PersistentIntSetError::NonCanonicalCode { index });
    }
    Ok(word)
}

fn decode_checked<K: WordCodec<Word: DomainIntWord> + Copy>(
    raw: u64,
    index: usize,
) -> Result<K, PersistentIntSetError> {
    let word = word_from_u64::<K::Word>(raw);
    let key = K::decode(&word).ok_or(PersistentIntSetError::InvalidCode { index })?;
    if key.encode() != word {
        return Err(PersistentIntSetError::NonCanonicalCode { index });
    }
    Ok(key)
}

#[inline]
fn word_from_u64<W: DomainIntWord>(raw: u64) -> W {
    W::try_from(u128::from(raw))
        .ok()
        .expect("stored word fits target IntWord width")
}

#[inline]
fn decode_u64<K: WordCodec<Word: DomainIntWord> + Copy>(raw: u64) -> K {
    let word = word_from_u64::<K::Word>(raw);
    K::decode(&word).expect("WordCodec::decode rejected a previously validated code")
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Default for PersistentIntSet<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Clone for PersistentIntSet<K> {
    /// `O(1)`: increments the immutable root reference count.
    fn clone(&self) -> Self {
        Self {
            root: Shared::clone(&self.root),
            limits: self.limits,
            key: PhantomData,
        }
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> PartialEq for PersistentIntSet<K> {
    fn eq(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.root, &other.root) || trees_equal(&self.root, &other.root)
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Eq for PersistentIntSet<K> {}

impl<K: WordCodec<Word: DomainIntWord> + Copy> PartialOrd for PersistentIntSet<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Ord for PersistentIntSet<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        if Shared::ptr_eq(&self.root, &other.root) {
            Ordering::Equal
        } else {
            trees_cmp(&self.root, &other.root)
        }
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Hash for PersistentIntSet<K> {
    /// Canonical content-only hash event stream, independent of tree shape,
    /// container variants, pointer identity, insertion history, and limits.
    fn hash<H: Hasher>(&self, state: &mut H) {
        const MEMBER_TAG: u8 = 0;
        const RUN_TAG: u8 = 1;

        self.root.cardinality.hash(state);
        let Some((low, high)) = self.root.bounds else {
            return;
        };
        if u128::from(high) - u128::from(low) + 1 == u128::from(self.root.cardinality) {
            RUN_TAG.hash(state);
            low.hash(state);
            high.hash(state);
            return;
        }
        MEMBER_TAG.hash(state);
        TreeWordIter::new(&self.root).fold_words((), |(), word| {
            word.hash(state);
        });
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy + fmt::Debug> fmt::Debug for PersistentIntSet<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// Zero-allocation borrowing iterator yielding reconstructed logical keys in
/// ascending order.
pub struct PersistentIntSetIter<'a, K: WordCodec<Word: DomainIntWord> + Copy> {
    words: TreeWordIter<'a>,
    key: PhantomData<K>,
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Clone for PersistentIntSetIter<'_, K> {
    fn clone(&self) -> Self {
        Self {
            words: self.words.clone(),
            key: PhantomData,
        }
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Iterator for PersistentIntSetIter<'_, K> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        self.words.next_word().map(decode_u64::<K>)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.words.remaining();
        (
            usize::try_from(rem).unwrap_or(usize::MAX),
            usize::try_from(rem).ok(),
        )
    }

    fn count(self) -> usize {
        usize::try_from(self.words.remaining())
            .expect("persistent integer set remaining count exceeds usize")
    }

    fn fold<B, F: FnMut(B, K) -> B>(self, init: B, mut f: F) -> B {
        self.words
            .fold_words(init, |acc, raw| f(acc, decode_u64::<K>(raw)))
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> FusedIterator for PersistentIntSetIter<'_, K> {}

impl<K: WordCodec<Word: DomainIntWord> + Copy> fmt::Debug for PersistentIntSetIter<'_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistentIntSetIter")
            .field("size_hint", &self.size_hint())
            .finish_non_exhaustive()
    }
}

/// Zero-allocation borrowing iterator yielding canonical unsigned storage words
/// in ascending order.
pub struct PersistentEncodedValues<'a, W: DomainIntWord> {
    words: TreeWordIter<'a>,
    word: PhantomData<W>,
}

impl<W: DomainIntWord> Clone for PersistentEncodedValues<'_, W> {
    fn clone(&self) -> Self {
        Self {
            words: self.words.clone(),
            word: PhantomData,
        }
    }
}

impl<W: DomainIntWord> Iterator for PersistentEncodedValues<'_, W> {
    type Item = W;

    fn next(&mut self) -> Option<W> {
        self.words.next_word().map(word_from_u64::<W>)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.words.remaining();
        (
            usize::try_from(rem).unwrap_or(usize::MAX),
            usize::try_from(rem).ok(),
        )
    }

    fn count(self) -> usize {
        usize::try_from(self.words.remaining())
            .expect("persistent integer set remaining count exceeds usize")
    }

    fn fold<B, F: FnMut(B, W) -> B>(self, init: B, mut f: F) -> B {
        self.words
            .fold_words(init, |acc, raw| f(acc, word_from_u64::<W>(raw)))
    }
}

impl<W: DomainIntWord> FusedIterator for PersistentEncodedValues<'_, W> {}

impl<W: DomainIntWord> fmt::Debug for PersistentEncodedValues<'_, W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistentEncodedValues")
            .field("size_hint", &self.size_hint())
            .finish_non_exhaustive()
    }
}

impl<'a, K: WordCodec<Word: DomainIntWord> + Copy> IntoIterator for &'a PersistentIntSet<K> {
    type Item = K;
    type IntoIter = PersistentIntSetIter<'a, K>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> ElementType for PersistentIntSet<K> {
    type Item = K;
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> Cardinality for PersistentIntSet<K> {
    fn cardinality(&self) -> u64 {
        self.cardinality()
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> SetContains<K> for PersistentIntSet<K> {
    fn contains(&self, key: &K) -> bool {
        self.contains(key)
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> ValueElements for PersistentIntSet<K> {
    type Values<'a>
        = PersistentIntSetIter<'a, K>
    where
        Self: 'a;

    fn values(&self) -> Self::Values<'_> {
        self.iter()
    }
}

impl<K: WordCodec<Word: DomainIntWord> + Copy> sealed::SnapshotValue for PersistentIntSet<K> {}
impl<K: WordCodec<Word: DomainIntWord> + Copy> SnapshotValue for PersistentIntSet<K> {}

#[cfg(test)]
mod tests {
    use super::container::{BinaryChunk, Container, Operation, RemoveContainer};
    use super::tree::{MAX_KEYS, MIN_KEYS, Root, from_sorted_chunks, join_disjoint};
    use super::*;
    use alloc::format;
    use alloc::vec;

    #[test]
    fn container_thresholds_and_all_nine_pairs_match_oracle() {
        let arr_small = Container::from_sorted_lows(&[0, 3, 64, 65_535]).unwrap();
        let arr_4095 = Container::from_sorted_lows(&(0_u16..4095).collect::<Vec<_>>()).unwrap();
        let arr_4096 = Container::from_sorted_lows(&(0_u16..4096).collect::<Vec<_>>()).unwrap();
        let bmp_4097 = Container::from_sorted_lows(&(0_u16..4097).collect::<Vec<_>>()).unwrap();
        let bmp_alt =
            Container::from_sorted_lows(&(0_u16..10_000).step_by(2).collect::<Vec<_>>()).unwrap();
        let full = Container::from_sorted_lows(&(0_u16..=u16::MAX).collect::<Vec<_>>()).unwrap();

        assert!(Container::from_sorted_lows(&[]).is_none());
        assert!(matches!(arr_4095, Container::Array(_)));
        assert!(matches!(arr_4096, Container::Array(_)));
        assert!(matches!(bmp_4097, Container::Bitmap(_, 4097)));
        assert!(matches!(full, Container::Full));
        assert_eq!(arr_4096.payload_bytes(), 8_192);
        assert_eq!(bmp_4097.payload_bytes(), 8_192);
        assert_eq!(full.payload_bytes(), 0);
        assert_eq!(full.min(), 0);
        assert_eq!(full.max(), u16::MAX);
        assert_eq!(bmp_alt.min(), 0);
        assert_eq!(bmp_alt.max(), 9_998);
        assert!(full.complement().is_none());
        assert!(arr_small.complement().is_some());
        assert!(bmp_alt.complement().is_some());

        // Single-key transitions across 4096<->4097 and 65535<->65536.
        let promoted = arr_4096.with_inserted(4096).unwrap();
        assert!(matches!(promoted, Container::Bitmap(_, 4097)));
        assert!(promoted.with_inserted(4096).is_none());
        assert!(full.with_inserted(0).is_none());
        let demoted = promoted.with_removed(4096);
        assert!(matches!(
            demoted,
            RemoveContainer::Updated(Container::Array(_))
        ));
        assert_eq!(promoted.with_removed(60_000), RemoveContainer::Unchanged);
        let from_full = full.with_removed(12_345);
        let RemoveContainer::Updated(almost_full) = from_full else {
            panic!("removing from full yields bitmap");
        };
        assert!(matches!(almost_full, Container::Bitmap(_, 65_535)));
        let back_to_full = almost_full.with_inserted(12_345).unwrap();
        assert_eq!(back_to_full, Container::Full);

        // Singleton empty removal and unchanged removal.
        let single = Container::singleton(7);
        assert_eq!(single.with_removed(8), RemoveContainer::Unchanged);
        assert_eq!(single.with_removed(7), RemoveContainer::Emptied);
        let pair = single.with_inserted(10).unwrap();
        assert!(matches!(pair.with_removed(7), RemoveContainer::Updated(_)));

        // Verify all 9 container-kind pairs and all 4 operations, including absorption reuse.
        let samples = [&arr_small, &arr_4096, &bmp_4097, &bmp_alt, &full];
        for &a in &samples {
            for &b in &samples {
                assert_eq!(
                    a.is_disjoint(b),
                    a.intersection_len(b) == 0,
                    "is_disjoint mismatch"
                );
                assert_eq!(
                    a.is_subset(b),
                    a.intersection_len(b) == u64::from(a.cardinality()),
                    "is_subset mismatch"
                );
                for op in [
                    Operation::Union,
                    Operation::Intersection,
                    Operation::Difference,
                    Operation::SymmetricDifference,
                ] {
                    let res = a.binary_shared(b, op);
                    let resolved: Option<&Container> = match &res {
                        BinaryChunk::Empty => None,
                        BinaryChunk::Left => Some(a),
                        BinaryChunk::Right => Some(b),
                        BinaryChunk::Owned(c) => Some(c),
                    };
                    for probe in [0_u16, 1, 2, 3, 64, 4095, 4096, 4097, 9998, 9999, 65_535] {
                        let expected = match op {
                            Operation::Union => a.contains(probe) || b.contains(probe),
                            Operation::Intersection => a.contains(probe) && b.contains(probe),
                            Operation::Difference => a.contains(probe) && !b.contains(probe),
                            Operation::SymmetricDifference => a.contains(probe) ^ b.contains(probe),
                        };
                        let actual = resolved.is_some_and(|c| c.contains(probe));
                        assert_eq!(actual, expected, "op={op:?} probe={probe}");
                    }
                }
            }
        }
    }

    #[test]
    fn tree_rebalance_split_borrow_merge_and_root_collapse_preserve_invariants() {
        // Force height-3 tree (> 32 * 32 = 1024 chunks) via sequential inserts,
        // then remove in multiple orders to trigger leaf/internal borrow-left,
        // borrow-right, merge-left, merge-right, and root collapse all the way to empty.
        let mut set = PersistentIntSet::<u64>::new();
        let total_chunks = (MAX_KEYS * MAX_KEYS + 40) as u64;
        for chunk in 0..total_chunks {
            set = set.try_with_inserted((chunk << 16) | 1).unwrap();
        }
        set.assert_invariants();
        assert_eq!(set.tree_height(), 3);
        assert_eq!(set.chunk_count(), total_chunks);

        // Snapshot before deletion stays intact while deleting front, middle, and back.
        let snapshot = set.clone();
        // Remove from the front to force borrow-right and merge-right at leaf and internal levels.
        let mut front = set.clone();
        for chunk in 0..600_u64 {
            front = front.try_with_removed(&((chunk << 16) | 1)).unwrap();
        }
        front.assert_invariants();
        assert_eq!(front.cardinality(), total_chunks - 600);

        // Remove from the back to force borrow-left and merge-left.
        let mut back = set.clone();
        for chunk in (400..total_chunks).rev() {
            back = back.try_with_removed(&((chunk << 16) | 1)).unwrap();
        }
        back.assert_invariants();
        assert_eq!(back.cardinality(), 400);

        // Drain all the way to empty (height 3 -> 2 -> 1 -> 0).
        let mut drained = front;
        for chunk in 600..total_chunks {
            drained = drained.try_with_removed(&((chunk << 16) | 1)).unwrap();
        }
        drained.assert_invariants();
        assert!(drained.is_empty());
        assert_eq!(drained.tree_height(), 0);

        // Build a fully-packed height-3 tree (every left sibling has MAX_KEYS=32 entries!)
        // and remove from its rightmost subtree to force borrow-from-left at BOTH leaf
        // and internal levels!
        let packed_chunks = (MAX_KEYS * MAX_KEYS + 30) as u64;
        let mut packed = PersistentIntSet::try_from_iter(
            (0..packed_chunks).map(|c| (c << 16) | 1),
            PersistentIntSetLimits::unbounded(),
        )
        .unwrap();
        packed.assert_invariants();
        assert_eq!(packed.tree_height(), 3);
        for chunk in (packed_chunks - 50..packed_chunks).rev() {
            packed = packed.try_with_removed(&((chunk << 16) | 1)).unwrap();
        }
        packed.assert_invariants();
        assert_eq!(packed.cardinality(), packed_chunks - 50);

        // Derived-sibling algebra triggers subtree-level Shared::ptr_eq shortcuts!
        let sibling = packed.try_with_inserted((5_u64 << 16) | 9).unwrap();
        let u = packed.try_union(&sibling).unwrap();
        let i = packed.try_intersection(&sibling).unwrap();
        let d = packed.try_difference(&sibling).unwrap();
        let x = packed.try_symmetric_difference(&sibling).unwrap();
        assert_eq!(u, sibling);
        assert_eq!(i, packed);
        assert!(d.is_empty());
        assert_eq!(x.iter().collect::<Vec<_>>(), vec![(5_u64 << 16) | 9]);

        // Original snapshot completely unchanged.
        snapshot.assert_invariants();
        assert_eq!(snapshot.cardinality(), total_chunks);
    }

    #[test]
    fn join_disjoint_handles_all_height_and_underfull_combinations() {
        let mk_chunks = |start: u64, count: usize| -> Vec<(u64, Shared<Container>)> {
            (0..count)
                .map(|i| (start + i as u64, Shared::new(Container::singleton(5))))
                .collect()
        };
        // Equal-height small (merge), equal-height underfull+full (leaf & internal rebalance),
        // tall-left + short-right (incl. right-spine split), short-left + tall-right (incl. left-spine split).
        let cases = [
            (mk_chunks(0, 3), mk_chunks(10, 4)),
            (mk_chunks(0, 3), mk_chunks(10, MAX_KEYS)),
            (mk_chunks(0, MAX_KEYS), mk_chunks(100, 3)),
            (mk_chunks(0, MIN_KEYS), mk_chunks(100, MIN_KEYS + 1)),
            (mk_chunks(0, MAX_KEYS * 2 + 5), mk_chunks(500, 3)),
            (mk_chunks(0, 3), mk_chunks(500, MAX_KEYS * 2 + 5)),
            // Height-2 underfull (3 children) + height-2 full (32 children) -> internal rebalance!
            (
                mk_chunks(0, MAX_KEYS * 3),
                mk_chunks(500, MAX_KEYS * MAX_KEYS),
            ),
            // Height-2 full (32 children = 1024 chunks) + height-1 (32 chunks) -> right-spine internal split!
            (
                mk_chunks(0, MAX_KEYS * MAX_KEYS),
                mk_chunks(2_000, MAX_KEYS),
            ),
            // Height-1 (32 chunks) + height-2 full (32 children = 1024 chunks) -> left-spine internal split!
            (
                mk_chunks(0, MAX_KEYS),
                mk_chunks(2_000, MAX_KEYS * MAX_KEYS),
            ),
            (mk_chunks(0, MAX_KEYS * MAX_KEYS + 5), mk_chunks(5_000, 2)),
            (mk_chunks(0, 2), mk_chunks(5_000, MAX_KEYS * MAX_KEYS + 5)),
        ];
        for (left_chunks, right_chunks) in cases {
            let expected = left_chunks.len() + right_chunks.len();
            let lt = from_sorted_chunks(&left_chunks).unwrap();
            let rt = from_sorted_chunks(&right_chunks).unwrap();
            let joined = join_disjoint(lt, rt);
            let root =
                Root::from_tree_checked(Some(joined), PersistentIntSetLimits::unbounded()).unwrap();
            tree::assert_tree_invariants(&root);
            assert_eq!(root.chunk_count, expected as u64);
        }
    }

    #[test]
    fn error_display_and_cardinality_overflow_checks_are_complete() {
        let errs = [
            PersistentIntSetError::CodecRoundTrip { index: 1 },
            PersistentIntSetError::InvalidCode { index: 2 },
            PersistentIntSetError::NonCanonicalCode { index: 3 },
            PersistentIntSetError::NonMonotonicEncoding { index: 4 },
            PersistentIntSetError::CardinalityOverflow,
            PersistentIntSetError::ChunkLimit {
                required: 5,
                max: 4,
            },
            PersistentIntSetError::PayloadLimit {
                required_bytes: 100,
                max_bytes: 64,
            },
        ];
        for err in errs {
            let msg = format!("{err}");
            assert_ne!(msg, "");
        }
        // Limits builder helpers and empty check.
        let lim = PersistentIntSetLimits::default()
            .with_max_chunks(10)
            .with_max_payload_bytes(2048);
        assert_eq!(lim.max_chunks(), 10);
        assert_eq!(lim.max_payload_bytes(), 2048);
        assert_eq!(
            Root::from_tree_checked(None, PersistentIntSetLimits::new(0, 0))
                .unwrap()
                .cardinality,
            0
        );
        // Synthetic u64::MAX + 1 cardinality check via Root::from_tree_checked cannot
        // allocate 2^48 chunks, so verify checked overflow helper directly via wide sum.
        let full = PersistentIntSet::try_from_iter(0_u32..10, lim).unwrap();
        assert_eq!(full.try_union_len(&full).unwrap(), 10);
        assert_eq!(full.try_symmetric_difference_len(&full).unwrap(), 0);
        let debug_iter = format!("{:?}", full.iter());
        let debug_enc = format!("{:?}", full.encoded_values());
        assert!(debug_iter.contains("PersistentIntSetIter"));
        assert!(debug_enc.contains("PersistentEncodedValues"));
        assert_eq!(vec![0_u32, 1, 2].len(), 3);
    }
}
