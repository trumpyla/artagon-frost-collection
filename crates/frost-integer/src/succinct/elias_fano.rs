//! Elias-Fano storage for a strictly ascending sequence of key words, and
//! [`FrozenEliasFanoSet`].
//!
//! # Encoding
//!
//! For `n` words `w_0 < ... < w_(n-1)`, the storage keeps `base = w_0` and
//! the offsets `w_i - base`. All arithmetic is in `u128`, so the offsets of
//! `{0, u64::MAX}` and of `{0, u128::MAX}` do not wrap.
//!
//! With `span = w_(n-1) - w_0` and `l = floor(log2(span / n))` (zero when
//! `span / n <= 1`), each offset splits into its `l` low bits and a high
//! part. The low parts are packed `l` bits each. The high parts are a unary
//! bit sequence in a [`FrozenRankSelectBitSet`]: key `i` sets bit
//! `high_i + i`, and each high value ends with one `0` bit. `span >> l` is
//! less than `2n`, so the bit sequence has fewer than `3n + 1` bits.

use alloc::boxed::Box;
#[cfg(not(target_has_atomic = "ptr"))]
use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
use alloc::sync::Arc as Shared;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;
use core::marker::PhantomData;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{BatchContains, ElementType, Len, RankSelect, SetContains, ValueElements};
use frost_domain::{MachineWord, WordCodec};

use super::rank_select::{CapacityExceeded, FrozenRankSelectBitSet, Values};
use crate::{Rejected, SnapshotValue};

const WORD_BITS: usize = 64;

/// Why an `EliasFano` collection cannot be built from its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EliasFanoError {
    /// The key at `index` encodes to a word that does not decode.
    InvalidCode {
        /// Position of the key in the input.
        index: usize,
    },
    /// The key at `index` does not decode back to itself.
    CodecRoundTrip {
        /// Position of the key in the input.
        index: usize,
    },
    /// The key at `index` is not greater than the key before it.
    NotSortedUnique {
        /// First position `i >= 1` whose key is not greater than key `i - 1`.
        index: usize,
    },
    /// The keys need a longer bit sequence than the rank/select index holds.
    CapacityExceeded(CapacityExceeded),
}

impl fmt::Display for EliasFanoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCode { index } => {
                write!(f, "the key at input position {index} has an invalid code")
            }
            Self::CodecRoundTrip { index } => write!(
                f,
                "the key at input position {index} does not round-trip through its codec"
            ),
            Self::NotSortedUnique { index } => write!(
                f,
                "the key at input position {index} is not greater than the key before it"
            ),
            Self::CapacityExceeded(error) => write!(f, "too many keys: {error}"),
        }
    }
}

impl core::error::Error for EliasFanoError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::CapacityExceeded(error) => Some(error),
            _ => None,
        }
    }
}

impl From<CapacityExceeded> for EliasFanoError {
    fn from(error: CapacityExceeded) -> Self {
        Self::CapacityExceeded(error)
    }
}

/// The word of `key`, after checking that the codec round-trips it.
pub(super) fn checked_word<K>(index: usize, key: &K) -> Result<u128, EliasFanoError>
where
    K: WordCodec<Word: MachineWord>,
{
    let word = key.encode();
    let decoded = K::decode(&word).ok_or(EliasFanoError::InvalidCode { index })?;
    if decoded != *key || decoded.encode() != word {
        return Err(EliasFanoError::CodecRoundTrip { index });
    }
    Ok(word.to_u128())
}

fn word_of<K: WordCodec<Word: MachineWord>>(key: &K) -> u128 {
    key.encode().to_u128()
}

/// The key of a stored word. Construction checked that every stored word
/// decodes.
fn key_of<K: WordCodec<Word: MachineWord>>(word: u128) -> K {
    let Ok(word) = K::Word::try_from(word) else {
        unreachable!("a stored word fits the key's word type")
    };
    K::decode(&word).expect("a stored word decodes to its key")
}

/// Keeps the low 64 bits.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the caller wants exactly the low 64 bits"
)]
const fn low64(value: u128) -> u64 {
    value as u64
}

const fn mask64(bits: usize) -> u64 {
    u64::MAX >> (WORD_BITS - bits)
}

/// Word index and bit offset of low part `index`. The split avoids the
/// product `index * width`, which can overflow a 32-bit `usize`.
const fn low_position(index: usize, width: usize) -> (usize, usize) {
    let within = (index % WORD_BITS) * width;
    (
        (index / WORD_BITS) * width + within / WORD_BITS,
        within % WORD_BITS,
    )
}

/// Elias-Fano encoding of `len` strictly ascending words.
#[derive(PartialEq, Eq)]
pub(super) struct Storage {
    len: usize,
    /// The least word; zero when empty.
    base: u128,
    /// The greatest word minus `base`.
    span: u128,
    /// Number of low bits of each offset, `0..=127`.
    low_width: u32,
    low_bits: Box<[u64]>,
    high_bits: FrozenRankSelectBitSet,
}

impl Storage {
    fn empty() -> Self {
        Self {
            len: 0,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: FrozenRankSelectBitSet::new(),
        }
    }

    /// Encodes `len` strictly ascending `words` that start at `first` and end
    /// at `last`.
    pub(super) fn build(
        len: usize,
        first: u128,
        last: u128,
        words: impl Iterator<Item = u128>,
    ) -> Result<Self, CapacityExceeded> {
        if len == 0 {
            return Ok(Self::empty());
        }
        let count = len as u128;
        let span = last - first;
        let gap = span / count;
        let low_width = if gap <= 1 { 0 } else { gap.ilog2() };
        // `span >> low_width < 2 * count`, so this sum does not overflow.
        let needed = (span >> low_width) + count + 1;
        let universe = usize::try_from(needed)
            .ok()
            .filter(|&bits| bits as u128 <= u128::from(FrozenRankSelectBitSet::MAX_UNIVERSE_LEN))
            .ok_or(CapacityExceeded {
                universe_len: u64::try_from(needed).unwrap_or(u64::MAX),
            })?;

        let width = low_width as usize;
        let (low_words, low_tail) = low_position(len, width);
        let mut low_bits = alloc::vec![0_u64; low_words + usize::from(low_tail != 0)];
        let mut high = alloc::vec![0_u64; universe.div_ceil(WORD_BITS)];
        let low_mask = (1_u128 << low_width) - 1;
        let mut written = 0_usize;
        for (index, word) in words.enumerate() {
            let offset = word - first;
            let bucket = usize::try_from(offset >> low_width)
                .expect("the high part is below the checked bit sequence length");
            let pos = bucket + index;
            high[pos / WORD_BITS] |= 1_u64 << (pos % WORD_BITS);
            write_low(&mut low_bits, index, width, offset & low_mask);
            written += 1;
        }
        debug_assert_eq!(written, len);
        let high_bits = match FrozenRankSelectBitSet::try_from_words(universe, high) {
            Ok(bits) => bits,
            Err(rejection) => return Err(rejection.error),
        };
        Ok(Self {
            len,
            base: first,
            span,
            low_width,
            low_bits: low_bits.into_boxed_slice(),
            high_bits,
        })
    }

    fn read_low(&self, index: usize) -> u128 {
        let width = self.low_width as usize;
        let (mut word_index, mut shift) = low_position(index, width);
        let mut value = 0_u128;
        let mut read = 0_usize;
        while read < width {
            let take = (WORD_BITS - shift).min(width - read);
            let chunk = (self.low_bits[word_index] >> shift) & mask64(take);
            value |= u128::from(chunk) << read;
            read += take;
            word_index += 1;
            shift = 0;
        }
        value
    }

    /// The word of key `index`, given the position of its bit in `high_bits`.
    fn word_at(&self, index: usize, high_pos: usize) -> u128 {
        let high = (high_pos - index) as u128;
        self.base + ((high << self.low_width) | self.read_low(index))
    }

    /// The word of key `index`, or `None` when `index >= len`.
    pub(super) fn select(&self, index: usize) -> Option<u128> {
        let high_pos = self.high_bits.select1(index)?;
        Some(self.word_at(index, high_pos))
    }

    /// The number of stored words less than `word`, and whether `word` is
    /// stored.
    pub(super) fn locate(&self, word: u128) -> (usize, bool) {
        if self.len == 0 || word < self.base {
            return (0, false);
        }
        let offset = word - self.base;
        if offset > self.span {
            return (self.len, false);
        }
        let bucket = usize::try_from(offset >> self.low_width)
            .expect("a high part within the span fits the bit sequence");
        let low = offset & ((1_u128 << self.low_width) - 1);
        // `0` bit number `b` ends high value `b`. The `1` bits before it are
        // the keys whose high part is at most `b`.
        let zero_before = |b: usize| -> usize {
            self.high_bits
                .select0(b)
                .expect("every high value within the span has an end bit")
                - b
        };
        let mut start = if bucket == 0 {
            0
        } else {
            zero_before(bucket - 1)
        };
        let mut end = zero_before(bucket);
        let bucket_end = end;
        // The low parts ascend inside one high value.
        while start < end {
            let mid = start + (end - start) / 2;
            if self.read_low(mid) < low {
                start = mid + 1;
            } else {
                end = mid;
            }
        }
        (start, start < bucket_end && self.read_low(start) == low)
    }

    fn first(&self) -> Option<u128> {
        (self.len != 0).then_some(self.base)
    }

    fn last(&self) -> Option<u128> {
        (self.len != 0).then_some(self.base + self.span)
    }

    fn heap_bytes(&self) -> usize {
        size_of_val::<[u64]>(&self.low_bits) + self.high_bits.heap_bytes()
    }
}

impl Hash for Storage {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.len.hash(state);
        self.base.hash(state);
        self.low_bits.hash(state);
        self.high_bits.hash(state);
    }
}

fn write_low(low_bits: &mut [u64], index: usize, width: usize, value: u128) {
    let (mut word_index, mut shift) = low_position(index, width);
    let mut rest = value;
    let mut left = width;
    while left > 0 {
        let take = (WORD_BITS - shift).min(left);
        low_bits[word_index] |= (low64(rest) & mask64(take)) << shift;
        rest >>= take;
        left -= take;
        word_index += 1;
        shift = 0;
    }
}

/// Checks that `keys` ascend strictly and round-trip, then encodes them.
pub(super) fn storage_from_sorted<'a, K, I>(keys: I) -> Result<Storage, EliasFanoError>
where
    K: WordCodec<Word: MachineWord> + 'a,
    I: Iterator<Item = &'a K> + Clone,
{
    let mut len = 0_usize;
    let mut first = 0_u128;
    let mut last = 0_u128;
    for (index, key) in keys.clone().enumerate() {
        let word = checked_word(index, key)?;
        if index == 0 {
            first = word;
        } else if word <= last {
            return Err(EliasFanoError::NotSortedUnique { index });
        }
        last = word;
        len = index + 1;
    }
    Ok(Storage::build(len, first, last, keys.map(word_of))?)
}

/// Encodes words that already ascend strictly.
pub(super) fn storage_from_ascending_words(words: &[u128]) -> Result<Storage, CapacityExceeded> {
    match (words.first(), words.last()) {
        (Some(&first), Some(&last)) => {
            Storage::build(words.len(), first, last, words.iter().copied())
        }
        _ => Ok(Storage::empty()),
    }
}

/// A frozen set of keys in Elias-Fano form: about `2 + log2(span / n)` bits
/// for each key, with `contains`, `rank`, `select`, `next_geq` and
/// `prev_leq`.
///
/// The keys are any `K: WordCodec<Word: MachineWord> + Copy`. The set stores
/// the encoded words; a query encodes its key and a result decodes one word.
/// No query allocates.
///
/// - [`rank`](Self::rank) counts the keys strictly less than its argument.
/// - [`select`](Self::select), [`next_geq`](Self::next_geq) and
///   [`prev_leq`](Self::prev_leq) return `None` when no key qualifies.
///
/// The set is frozen: build it with [`try_from_sorted_unique`], with
/// [`try_from_iter`], or by collecting an iterator. A clone shares the
/// storage.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::FrozenEliasFanoSet;
///
/// let set: FrozenEliasFanoSet<u64> = [40_u64, 7, u64::MAX, 7, 0].into_iter().collect();
/// assert_eq!(set.len(), 4);
/// assert!(set.contains(&40));
/// assert_eq!(set.rank(&40), 2); // 0 and 7 are less
/// assert_eq!(set.select(3), Some(u64::MAX));
/// assert_eq!(set.select(4), None);
/// assert_eq!(set.next_geq(&8), Some(40));
/// assert_eq!(set.prev_leq(&39), Some(7));
/// ```
///
/// [`try_from_sorted_unique`]: Self::try_from_sorted_unique
/// [`try_from_iter`]: Self::try_from_iter
pub struct FrozenEliasFanoSet<K> {
    storage: Shared<Storage>,
    key: PhantomData<K>,
}

impl<K> FrozenEliasFanoSet<K> {
    pub(super) fn from_storage(storage: Storage) -> Self {
        Self {
            storage: Shared::new(storage),
            key: PhantomData,
        }
    }

    /// The empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::from_storage(Storage::empty())
    }

    /// Number of keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.storage.len
    }

    /// `true` when the set has no key.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.storage.len == 0
    }

    /// Number of low bits stored for each key: `floor(log2(span / len))`,
    /// where `span` is the greatest word minus the least word, and zero when
    /// `span / len <= 1`.
    #[must_use]
    pub fn low_bits(&self) -> u32 {
        self.storage.low_width
    }

    /// Bytes of heap storage: the shared header, the low bits, and the high
    /// bits with their rank/select directories.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        // The shared allocation holds two reference counts and the header.
        2 * size_of::<usize>() + size_of::<Storage>() + self.storage.heap_bytes()
    }

    /// `true` when `self` and `other` share one storage allocation.
    #[must_use]
    pub fn shares_storage_with(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.storage, &other.storage)
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> FrozenEliasFanoSet<K> {
    /// Builds a set from keys that already ascend strictly.
    ///
    /// # Errors
    /// Returns `keys` unchanged, in the same allocation, with:
    /// - [`EliasFanoError::NotSortedUnique`] for the first key that is not
    ///   greater than the key before it;
    /// - [`EliasFanoError::InvalidCode`] or
    ///   [`EliasFanoError::CodecRoundTrip`] for a key that its codec does not
    ///   round-trip;
    /// - [`EliasFanoError::CapacityExceeded`] when the keys need more than
    ///   `u32::MAX` high bits.
    pub fn try_from_sorted_unique(keys: Vec<K>) -> Result<Self, Rejected<Vec<K>, EliasFanoError>> {
        match storage_from_sorted(keys.iter()) {
            Ok(storage) => Ok(Self::from_storage(storage)),
            Err(error) => Err(rejected(keys, error)),
        }
    }

    /// Builds a set from keys in any order. Equal keys count once.
    ///
    /// # Errors
    /// Returns [`EliasFanoError::InvalidCode`] or
    /// [`EliasFanoError::CodecRoundTrip`] with the input position of a key
    /// that its codec does not round-trip, or
    /// [`EliasFanoError::CapacityExceeded`] when the keys need more than
    /// `u32::MAX` high bits.
    pub fn try_from_iter<I: IntoIterator<Item = K>>(keys: I) -> Result<Self, EliasFanoError> {
        let mut words = Vec::new();
        for (index, key) in keys.into_iter().enumerate() {
            words.push(checked_word(index, &key)?);
        }
        words.sort_unstable();
        words.dedup();
        Ok(Self::from_storage(storage_from_ascending_words(&words)?))
    }

    /// `true` if `key` is a member.
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.storage.locate(word_of(key)).1
    }

    /// Number of keys strictly less than `key`. `key` need not be a member.
    #[must_use]
    pub fn rank(&self, key: &K) -> usize {
        self.storage.locate(word_of(key)).0
    }

    /// Zero-based position of `key` in ascending order, or `None` when `key`
    /// is not a member.
    #[must_use]
    pub fn position(&self, key: &K) -> Option<usize> {
        let (rank, found) = self.storage.locate(word_of(key));
        found.then_some(rank)
    }

    /// The key at zero-based `index` in ascending order, or `None` when
    /// `index >= len()`.
    #[must_use]
    pub fn select(&self, index: usize) -> Option<K> {
        self.storage.select(index).map(key_of)
    }

    /// The least key greater than or equal to `key`, or `None`.
    #[must_use]
    pub fn next_geq(&self, key: &K) -> Option<K> {
        self.select(self.rank(key))
    }

    /// The greatest key less than or equal to `key`, or `None`.
    #[must_use]
    pub fn prev_leq(&self, key: &K) -> Option<K> {
        let (rank, found) = self.storage.locate(word_of(key));
        (rank + usize::from(found))
            .checked_sub(1)
            .and_then(|index| self.select(index))
    }

    /// The least key, or `None` when the set is empty.
    #[must_use]
    pub fn first(&self) -> Option<K> {
        self.storage.first().map(key_of)
    }

    /// The greatest key, or `None` when the set is empty.
    #[must_use]
    pub fn last(&self) -> Option<K> {
        self.storage.last().map(key_of)
    }

    /// The keys in ascending order.
    #[must_use]
    pub fn iter(&self) -> Iter<'_, K> {
        Iter {
            storage: &self.storage,
            positions: self.storage.high_bits.values(),
            index: 0,
            key: PhantomData,
        }
    }
}

impl<K> Clone for FrozenEliasFanoSet<K> {
    fn clone(&self) -> Self {
        Self {
            storage: Shared::clone(&self.storage),
            key: PhantomData,
        }
    }
}

impl<K> Default for FrozenEliasFanoSet<K> {
    fn default() -> Self {
        Self::new()
    }
}

/// Collects keys in any order; equal keys count once.
///
/// # Panics
/// Panics when [`FrozenEliasFanoSet::try_from_iter`] returns an error.
impl<K: WordCodec<Word: MachineWord> + Copy> FromIterator<K> for FrozenEliasFanoSet<K> {
    fn from_iter<I: IntoIterator<Item = K>>(keys: I) -> Self {
        match Self::try_from_iter(keys) {
            Ok(set) => set,
            Err(error) => panic!("cannot collect an Elias-Fano set: {error}"),
        }
    }
}

/// Equal when the key sets are equal. One key set has one encoding.
impl<K> PartialEq for FrozenEliasFanoSet<K> {
    fn eq(&self, other: &Self) -> bool {
        Shared::ptr_eq(&self.storage, &other.storage) || self.storage == other.storage
    }
}

impl<K> Eq for FrozenEliasFanoSet<K> {}

impl<K: WordCodec<Word: MachineWord> + Copy> PartialOrd for FrozenEliasFanoSet<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Lexicographic order of the ascending keys.
impl<K: WordCodec<Word: MachineWord> + Copy> Ord for FrozenEliasFanoSet<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.iter().cmp(other.iter())
    }
}

impl<K> Hash for FrozenEliasFanoSet<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.storage.hash(state);
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy + fmt::Debug> fmt::Debug for FrozenEliasFanoSet<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<K> Len for FrozenEliasFanoSet<K> {
    #[inline]
    fn len(&self) -> usize {
        self.storage.len
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> SetContains<K> for FrozenEliasFanoSet<K> {
    #[inline]
    fn contains(&self, query: &K) -> bool {
        Self::contains(self, query)
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> BatchContains<K> for FrozenEliasFanoSet<K> {}

impl<K: WordCodec<Word: MachineWord> + Copy> RankSelect<K> for FrozenEliasFanoSet<K> {
    #[inline]
    fn rank(&self, key: &K) -> usize {
        Self::rank(self, key)
    }

    #[inline]
    fn select(&self, index: usize) -> Option<K> {
        Self::select(self, index)
    }

    #[inline]
    fn next_geq(&self, key: &K) -> Option<K> {
        Self::next_geq(self, key)
    }

    #[inline]
    fn prev_leq(&self, key: &K) -> Option<K> {
        Self::prev_leq(self, key)
    }
}

impl<K> ElementType for FrozenEliasFanoSet<K> {
    type Item = K;
}

impl<K: WordCodec<Word: MachineWord> + Copy> ValueElements for FrozenEliasFanoSet<K> {
    type Values<'a>
        = Iter<'a, K>
    where
        Self: 'a;

    fn values(&self) -> Iter<'_, K> {
        self.iter()
    }
}

impl<'a, K: WordCodec<Word: MachineWord> + Copy> IntoIterator for &'a FrozenEliasFanoSet<K> {
    type Item = K;
    type IntoIter = Iter<'a, K>;

    fn into_iter(self) -> Iter<'a, K> {
        self.iter()
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> sealed::SnapshotValue for FrozenEliasFanoSet<K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> SnapshotValue for FrozenEliasFanoSet<K> {}

/// Ascending keys of a [`FrozenEliasFanoSet`].
pub struct Iter<'a, K> {
    storage: &'a Storage,
    positions: Values<'a>,
    index: usize,
    key: PhantomData<K>,
}

impl<K> Clone for Iter<'_, K> {
    fn clone(&self) -> Self {
        Self {
            storage: self.storage,
            positions: self.positions.clone(),
            index: self.index,
            key: PhantomData,
        }
    }
}

impl<K> fmt::Debug for Iter<'_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Iter")
            .field("remaining", &self.positions.len())
            .finish_non_exhaustive()
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> Iterator for Iter<'_, K> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        let high_pos = self.positions.next()?;
        let word = self.storage.word_at(self.index, high_pos);
        self.index += 1;
        Some(key_of(word))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.positions.size_hint()
    }
}

impl<K: WordCodec<Word: MachineWord> + Copy> ExactSizeIterator for Iter<'_, K> {}
impl<K: WordCodec<Word: MachineWord> + Copy> FusedIterator for Iter<'_, K> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_parts_round_trip_at_every_width() {
        for width in [1_usize, 7, 63, 64, 65, 100, 127] {
            let mask = (1_u128 << width) - 1;
            let values: Vec<u128> = (0..40_u128)
                .map(|i| (i.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835) + i) & mask)
                .collect();
            let (words, tail) = low_position(values.len(), width);
            let mut low_bits = alloc::vec![0_u64; words + usize::from(tail != 0)];
            for (index, &value) in values.iter().enumerate() {
                write_low(&mut low_bits, index, width, value);
            }
            let storage = Storage {
                len: values.len(),
                base: 0,
                span: 0,
                low_width: u32::try_from(width).unwrap(),
                low_bits: low_bits.into_boxed_slice(),
                high_bits: FrozenRankSelectBitSet::new(),
            };
            for (index, &value) in values.iter().enumerate() {
                assert_eq!(
                    storage.read_low(index),
                    value,
                    "width {width}, index {index}"
                );
            }
        }
    }

    #[test]
    fn a_key_count_above_the_high_bit_cap_is_rejected_before_allocation() {
        // 2^31 dense words need `2^31 + 2^31` high bits, one above the cap.
        let len = 1_usize << 31;
        let last = (len - 1) as u128;
        let error = Storage::build(len, 0, last, core::iter::empty()).err();
        assert_eq!(error.map(|error| error.universe_len), Some(1_u64 << 32));
    }
}
