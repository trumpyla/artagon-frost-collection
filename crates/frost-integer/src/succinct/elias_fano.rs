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

use super::rank_select::{CapacityExceeded, FrozenRankSelectBitSet, Values, select_in_word};
use crate::{Rejected, SnapshotValue};

const WORD_BITS: usize = 64;
/// Maximum number of 64-bit `high_bits` words scanned linearly before falling
/// back to the `O(1)` `select0`/`select1` directory.
const MAX_SCAN_WORDS: usize = 8;
/// Select sample quantum for Elias-Fano `high_bits` (`Q = 256` bits).
const EF_SELECT_QUANTUM: usize = 256;
/// Maximum word span (`16` words = `1,024` bits) scanned directly from a
/// `Q = 256` sample before falling back to `512`-bit superblock binary search.
const EF_DIRECT_SCAN_WORDS: usize = 16;
const EF_SUPERBLOCK_WORDS: usize = 8;
const EF_SUPERBLOCK_BITS: usize = WORD_BITS * EF_SUPERBLOCK_WORDS;

/// Private `Q = 256`-sampled `high_bits` select index tailored to Elias-Fano.
///
/// Typical Elias-Fano `256`-bit quanta span `4..12` words (`<= 16` words), so
/// `select1` and `select0` jump directly from `samples[q]` and scan `<= 16`
/// words in L1 cache without any superblock binary search. Pathological
/// clustered quanta spanning `> 16` words binary-search `rank_superblocks`
/// over the tight bracket `[samples[q]/512 ..= (samples[q+1]-1)/512]` with
/// zero sparse-table blowup.
struct EfHighBits {
    universe_len: u32,
    ones: u32,
    words: Box<[u64]>,
    rank_superblocks: Box<[u32]>,
    select1_samples: Box<[u32]>,
    select0_samples: Box<[u32]>,
}

impl PartialEq for EfHighBits {
    fn eq(&self, other: &Self) -> bool {
        self.universe_len == other.universe_len && self.words == other.words
    }
}

impl Eq for EfHighBits {}

impl Hash for EfHighBits {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.universe_len.hash(state);
        self.words.hash(state);
    }
}

impl EfHighBits {
    fn empty() -> Self {
        Self {
            universe_len: 0,
            ones: 0,
            words: Box::default(),
            rank_superblocks: Box::default(),
            select1_samples: Box::default(),
            select0_samples: Box::default(),
        }
    }

    /// Builds the `Q = 256` select index over `words` (`universe <= u32::MAX`,
    /// bits `>= universe` already zeroed).
    fn from_words(universe: usize, words: Vec<u64>) -> Self {
        if universe == 0 {
            return Self::empty();
        }
        let universe_u32 = u32::try_from(universe).expect("checked universe <= u32::MAX");
        let mut rank_superblocks = Vec::with_capacity(words.len().div_ceil(EF_SUPERBLOCK_WORDS));
        let mut ones = 0_usize;
        for sb in words.chunks(EF_SUPERBLOCK_WORDS) {
            rank_superblocks.push(u32::try_from(ones).expect("ones <= u32::MAX"));
            ones += sb.iter().map(|w| w.count_ones() as usize).sum::<usize>();
        }
        let select1_samples = build_ef_samples(&words, universe, true, ones);
        let select0_samples = build_ef_samples(&words, universe, false, universe - ones);
        Self {
            universe_len: universe_u32,
            ones: u32::try_from(ones).expect("ones <= u32::MAX"),
            words: words.into_boxed_slice(),
            rank_superblocks: rank_superblocks.into_boxed_slice(),
            select1_samples,
            select0_samples,
        }
    }

    #[inline]
    const fn universe_len(&self) -> usize {
        self.universe_len as usize
    }

    #[inline]
    fn as_words(&self) -> &[u64] {
        &self.words
    }

    #[inline]
    fn values(&self) -> Values<'_> {
        Values::from_words(&self.words, self.ones as usize)
    }

    #[inline]
    fn heap_bytes(&self) -> usize {
        size_of_val::<[u64]>(&self.words)
            + (self.rank_superblocks.len()
                + self.select1_samples.len()
                + self.select0_samples.len())
                * size_of::<u32>()
    }

    #[inline]
    fn select1(&self, index: usize) -> Option<usize> {
        if index >= self.ones as usize {
            return None;
        }
        let q = index / EF_SELECT_QUANTUM;
        let rem = index % EF_SELECT_QUANTUM;
        let start = self.select1_samples[q] as usize;
        if rem == 0 {
            return Some(start);
        }
        let end_bound = self.select1_samples[q + 1] as usize;
        if (end_bound >> 6) - (start >> 6) <= EF_DIRECT_SCAN_WORDS {
            let mut w_idx = start >> 6;
            let mut word = self.words[w_idx] & (u64::MAX << (start & 63));
            let mut left = rem;
            loop {
                let matching = word.count_ones() as usize;
                if left < matching {
                    return Some(w_idx * WORD_BITS + select_in_word(word, left));
                }
                left -= matching;
                w_idx += 1;
                word = self.words[w_idx];
            }
        }
        Some(self.select_wide_quantum(true, index, rem, start, end_bound))
    }

    #[inline]
    fn select0(&self, index: usize) -> Option<usize> {
        let zeros = (self.universe_len - self.ones) as usize;
        if index >= zeros {
            return None;
        }
        let q = index / EF_SELECT_QUANTUM;
        let rem = index % EF_SELECT_QUANTUM;
        let start = self.select0_samples[q] as usize;
        if rem == 0 {
            return Some(start);
        }
        let end_bound = self.select0_samples[q + 1] as usize;
        if (end_bound >> 6) - (start >> 6) <= EF_DIRECT_SCAN_WORDS {
            let mut w_idx = start >> 6;
            let mut word = (!self.words[w_idx]) & (u64::MAX << (start & 63));
            let mut left = rem;
            loop {
                let matching = word.count_ones() as usize;
                if left < matching {
                    return Some(w_idx * WORD_BITS + select_in_word(word, left));
                }
                left -= matching;
                w_idx += 1;
                word = !self.words[w_idx];
            }
        }
        Some(self.select_wide_quantum(false, index, rem, start, end_bound))
    }

    #[cold]
    fn select_wide_quantum(
        &self,
        ones: bool,
        index: usize,
        within: usize,
        start: usize,
        end_bound: usize,
    ) -> usize {
        let first_sb = start / EF_SUPERBLOCK_BITS;
        let mut low = first_sb;
        let mut low_before = None;
        let mut high = ((end_bound - 1) / EF_SUPERBLOCK_BITS).min(self.rank_superblocks.len() - 1);
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            let ones_before = self.rank_superblocks[mid] as usize;
            let before = if ones {
                ones_before
            } else {
                mid * EF_SUPERBLOCK_BITS - ones_before
            };
            if before <= index {
                low = mid;
                low_before = Some(before);
            } else {
                high = mid - 1;
            }
        }
        let (mut remaining, first_word, first_mask) = match low_before {
            Some(before) => (index - before, low * EF_SUPERBLOCK_WORDS, u64::MAX),
            None => (within, start / WORD_BITS, u64::MAX << (start % WORD_BITS)),
        };
        let end_word = ((low + 1) * EF_SUPERBLOCK_WORDS).min(self.words.len());
        for word_index in first_word..end_word {
            let mut word = if ones {
                self.words[word_index]
            } else {
                !self.words[word_index]
            };
            if word_index == first_word {
                word &= first_mask;
            }
            let matching = word.count_ones() as usize;
            if remaining < matching {
                return word_index * WORD_BITS + select_in_word(word, remaining);
            }
            remaining -= matching;
        }
        unreachable!("wide quantum superblock search locates every sampled bit")
    }
}

fn build_ef_samples(words: &[u64], universe: usize, ones: bool, count: usize) -> Box<[u32]> {
    if count == 0 {
        return Box::default();
    }
    let num_samples = count.div_ceil(EF_SELECT_QUANTUM);
    let mut samples = Vec::with_capacity(num_samples + 1);
    let tail = universe % WORD_BITS;
    let mut seen = 0_usize;
    let mut next_target = 0_usize;
    for (word_index, &stored) in words.iter().enumerate() {
        let mut word = if ones { stored } else { !stored };
        if !ones && tail != 0 && word_index + 1 == words.len() {
            word &= (1_u64 << tail) - 1;
        }
        let w_count = word.count_ones() as usize;
        while seen + w_count > next_target {
            let pos = word_index * WORD_BITS + select_in_word(word, next_target - seen);
            samples.push(u32::try_from(pos).expect("pos <= u32::MAX"));
            next_target += EF_SELECT_QUANTUM;
        }
        seen += w_count;
    }
    debug_assert_eq!(samples.len(), num_samples);
    samples.push(u32::try_from(universe).expect("universe <= u32::MAX"));
    samples.into_boxed_slice()
}

struct BucketCursor {
    rank: usize,
    found: bool,
    bucket_start: usize,
    bucket_end: usize,
    pos_start: usize,
    pos_end: usize,
}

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
    high_bits: EfHighBits,
}

impl Storage {
    fn empty() -> Self {
        Self {
            len: 0,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::empty(),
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
        let high_bits = EfHighBits::from_words(universe, high);
        Ok(Self {
            len,
            base: first,
            span,
            low_width,
            low_bits: low_bits.into_boxed_slice(),
            high_bits,
        })
    }

    #[inline]
    fn read_low(&self, index: usize) -> u128 {
        let width = self.low_width as usize;
        if width == 0 {
            return 0;
        }
        if width <= WORD_BITS {
            let (word_index, shift) = low_position(index, width);
            let lo = self.low_bits[word_index] >> shift;
            let combined = if shift + width > WORD_BITS {
                lo | (self.low_bits[word_index + 1] << (WORD_BITS - shift))
            } else {
                lo
            };
            return u128::from(combined & mask64(width));
        }
        self.read_low_wide(index, width)
    }

    #[cold]
    fn read_low_wide(&self, index: usize, width: usize) -> u128 {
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
    #[inline]
    fn word_at(&self, index: usize, high_pos: usize) -> u128 {
        let high = (high_pos - index) as u128;
        self.base + ((high << self.low_width) | self.read_low(index))
    }

    /// The word of key `index`, or `None` when `index >= len`.
    #[inline]
    pub(super) fn select(&self, index: usize) -> Option<u128> {
        let high_pos = self.high_bits.select1(index)?;
        Some(self.word_at(index, high_pos))
    }

    /// Finds the `bucket`-th `0` bit (the first `0` bit at or after `pos_start`)
    /// by scanning at most [`MAX_SCAN_WORDS`] words of `!high_bits`, masking
    /// padding bits above `universe_len`, and falling back to `select0(bucket)`.
    #[inline]
    fn next_zero_from(&self, bucket: usize, pos_start: usize) -> usize {
        self.next_zero_from_probed(bucket, pos_start).0
    }

    #[inline]
    fn next_zero_from_probed(&self, bucket: usize, pos_start: usize) -> (usize, usize, bool) {
        let words = self.high_bits.as_words();
        let universe = self.high_bits.universe_len();
        let w0 = pos_start / WORD_BITS;
        let limit = (w0 + MAX_SCAN_WORDS).min(words.len());
        let tail = universe % WORD_BITS;
        let last_word_idx = words.len().saturating_sub(1);
        let mut visited = 0_usize;
        for (step, &word) in words[w0..limit].iter().enumerate() {
            visited += 1;
            let w = w0 + step;
            let mut zeros = !word;
            if step == 0 {
                zeros &= u64::MAX << (pos_start % WORD_BITS);
            }
            if w == last_word_idx && tail != 0 {
                zeros &= (1_u64 << tail) - 1;
            }
            if zeros != 0 {
                return (
                    w * WORD_BITS + (zeros.trailing_zeros() as usize),
                    visited,
                    false,
                );
            }
        }
        let pos = self
            .high_bits
            .select0(bucket)
            .expect("every high value within the span has an end bit");
        (pos, visited, true)
    }

    /// Finds the `rank`-th `1` bit (the first `1` bit at or after `start_pos`)
    /// within [`MAX_SCAN_WORDS`] words, falling back to `select1(rank)`.
    #[inline]
    fn next_one_from(&self, rank: usize, start_pos: usize) -> usize {
        self.next_one_from_probed(rank, start_pos).0
    }

    #[inline]
    fn next_one_from_probed(&self, rank: usize, start_pos: usize) -> (usize, usize, bool) {
        let words = self.high_bits.as_words();
        let w0 = start_pos / WORD_BITS;
        let mut visited = 0_usize;
        if w0 < words.len() {
            let limit = (w0 + MAX_SCAN_WORDS).min(words.len());
            for (step, &word) in words[w0..limit].iter().enumerate() {
                visited += 1;
                let mut ones = word;
                if step == 0 {
                    ones &= u64::MAX << (start_pos % WORD_BITS);
                }
                if ones != 0 {
                    return (
                        (w0 + step) * WORD_BITS + (ones.trailing_zeros() as usize),
                        visited,
                        false,
                    );
                }
            }
        }
        let pos = self
            .high_bits
            .select1(rank)
            .expect("rank below len has a set high bit");
        (pos, visited, true)
    }

    /// Finds the `target_rank`-th `1` bit (the last `1` bit strictly before
    /// `before_pos`) within [`MAX_SCAN_WORDS`] words, falling back to `select1`.
    #[inline]
    fn prev_one_before(&self, target_rank: usize, before_pos: usize) -> usize {
        self.prev_one_before_probed(target_rank, before_pos).0
    }

    #[inline]
    fn prev_one_before_probed(
        &self,
        target_rank: usize,
        before_pos: usize,
    ) -> (usize, usize, bool) {
        debug_assert!(before_pos >= 1);
        let words = self.high_bits.as_words();
        let last_bit = before_pos - 1;
        let w0 = last_bit / WORD_BITS;
        let low_w = w0.saturating_sub(MAX_SCAN_WORDS - 1);
        let mut w = w0;
        let mut visited = 0_usize;
        loop {
            visited += 1;
            let mut ones = words[w];
            if w == w0 {
                ones &= mask64((last_bit % WORD_BITS) + 1);
            }
            if ones != 0 {
                return (
                    w * WORD_BITS + (WORD_BITS - 1 - (ones.leading_zeros() as usize)),
                    visited,
                    false,
                );
            }
            if w == low_w {
                break;
            }
            w -= 1;
        }
        let pos = self
            .high_bits
            .select1(target_rank)
            .expect("target_rank below len has a set high bit");
        (pos, visited, true)
    }

    #[inline]
    fn locate_in_span(&self, offset: u128) -> BucketCursor {
        let bucket = usize::try_from(offset >> self.low_width)
            .expect("a high part within the span fits the bit sequence");
        let pos_start = if bucket == 0 {
            0
        } else {
            self.high_bits
                .select0(bucket - 1)
                .expect("every high value within the span has an end bit")
                + 1
        };
        let pos_end = self.next_zero_from(bucket, pos_start);
        let bucket_start = pos_start - bucket;
        let bucket_end = pos_end - bucket;

        if bucket_start == bucket_end {
            return BucketCursor {
                rank: bucket_start,
                found: false,
                bucket_start,
                bucket_end,
                pos_start,
                pos_end,
            };
        }
        if self.low_width == 0 {
            return BucketCursor {
                rank: bucket_start,
                found: true,
                bucket_start,
                bucket_end,
                pos_start,
                pos_end,
            };
        }
        let low = offset & ((1_u128 << self.low_width) - 1);
        if bucket_end - bucket_start == 1 {
            let only = self.read_low(bucket_start);
            let (rank, found) = if only < low {
                (bucket_end, false)
            } else {
                (bucket_start, only == low)
            };
            return BucketCursor {
                rank,
                found,
                bucket_start,
                bucket_end,
                pos_start,
                pos_end,
            };
        }

        let mut start = bucket_start;
        let mut end = bucket_end;
        let mut candidate_eq = false;
        while start < end {
            let mid = start + (end - start) / 2;
            let mid_low = self.read_low(mid);
            if mid_low < low {
                start = mid + 1;
            } else {
                end = mid;
                candidate_eq = mid_low == low;
            }
        }
        BucketCursor {
            rank: start,
            found: candidate_eq,
            bucket_start,
            bucket_end,
            pos_start,
            pos_end,
        }
    }

    /// The number of stored words less than `word`, and whether `word` is
    /// stored.
    #[inline]
    pub(super) fn locate(&self, word: u128) -> (usize, bool) {
        if self.len == 0 || word < self.base {
            return (0, false);
        }
        let offset = word - self.base;
        if offset > self.span {
            return (self.len, false);
        }
        let cur = self.locate_in_span(offset);
        (cur.rank, cur.found)
    }

    /// The least stored word `>= word`, or `None`.
    #[inline]
    pub(super) fn next_geq(&self, word: u128) -> Option<u128> {
        if self.len == 0 {
            return None;
        }
        if word <= self.base {
            return Some(self.base);
        }
        let offset = word - self.base;
        if offset > self.span {
            return None;
        }
        if offset == self.span {
            return Some(word);
        }
        let cur = self.locate_in_span(offset);
        if cur.found {
            return Some(word);
        }
        let high_pos = if cur.rank < cur.bucket_end {
            cur.pos_start + (cur.rank - cur.bucket_start)
        } else {
            self.next_one_from(cur.rank, cur.pos_end + 1)
        };
        Some(self.word_at(cur.rank, high_pos))
    }

    /// The greatest stored word `<= word`, or `None`.
    #[inline]
    pub(super) fn prev_leq(&self, word: u128) -> Option<u128> {
        if self.len == 0 || word < self.base {
            return None;
        }
        if word == self.base {
            return Some(self.base);
        }
        let offset = word - self.base;
        if offset >= self.span {
            return Some(self.base + self.span);
        }
        let cur = self.locate_in_span(offset);
        if cur.found {
            return Some(word);
        }
        let target = cur.rank - 1;
        let high_pos = if target >= cur.bucket_start {
            cur.pos_start + (target - cur.bucket_start)
        } else {
            self.prev_one_before(target, cur.pos_start)
        };
        Some(self.word_at(target, high_pos))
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

#[inline]
fn write_low(low_bits: &mut [u64], index: usize, width: usize, value: u128) {
    if width == 0 {
        return;
    }
    if width <= WORD_BITS {
        let (word_index, shift) = low_position(index, width);
        let v = low64(value) & mask64(width);
        low_bits[word_index] |= v << shift;
        if shift + width > WORD_BITS {
            low_bits[word_index + 1] |= v >> (WORD_BITS - shift);
        }
        return;
    }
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
    #[inline]
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.storage.locate(word_of(key)).1
    }

    /// Number of keys strictly less than `key`. `key` need not be a member.
    #[inline]
    #[must_use]
    pub fn rank(&self, key: &K) -> usize {
        self.storage.locate(word_of(key)).0
    }

    /// Zero-based position of `key` in ascending order, or `None` when `key`
    /// is not a member.
    #[inline]
    #[must_use]
    pub fn position(&self, key: &K) -> Option<usize> {
        let (rank, found) = self.storage.locate(word_of(key));
        found.then_some(rank)
    }

    /// The key at zero-based `index` in ascending order, or `None` when
    /// `index >= len()`.
    #[inline]
    #[must_use]
    pub fn select(&self, index: usize) -> Option<K> {
        self.storage.select(index).map(key_of)
    }

    /// The least key greater than or equal to `key`, or `None`.
    #[inline]
    #[must_use]
    pub fn next_geq(&self, key: &K) -> Option<K> {
        self.storage.next_geq(word_of(key)).map(key_of)
    }

    /// The greatest key less than or equal to `key`, or `None`.
    #[inline]
    #[must_use]
    pub fn prev_leq(&self, key: &K) -> Option<K> {
        self.storage.prev_leq(word_of(key)).map(key_of)
    }

    /// The least key, or `None` when the set is empty.
    #[inline]
    #[must_use]
    pub fn first(&self) -> Option<K> {
        self.storage.first().map(key_of)
    }

    /// The greatest key, or `None` when the set is empty.
    #[inline]
    #[must_use]
    pub fn last(&self) -> Option<K> {
        self.storage.last().map(key_of)
    }

    /// The keys in ascending order.
    #[inline]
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

    #[inline]
    fn next(&mut self) -> Option<K> {
        let high_pos = self.positions.next()?;
        let word = self.storage.word_at(self.index, high_pos);
        self.index += 1;
        Some(key_of(word))
    }

    #[inline]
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
        for width in 0_usize..=127 {
            let mask = if width == 0 { 0 } else { (1_u128 << width) - 1 };
            let mut values: Vec<u128> = if width == 1 {
                // Alternate 0 and 1 across all 65 entries (spanning word 0..1 at indices 63/64).
                (0..65_u128).map(|i| i & 1).collect()
            } else {
                (0..65_u128)
                    .map(|i| (i.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835) ^ i) & mask)
                    .collect()
            };
            if width > 0 {
                values[0] = 0;
                values[1] = 1;
                values[2] = mask;
            }
            if width == 1 {
                assert_eq!(values[63], 1);
                assert_eq!(values[64], 0);
            }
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
                high_bits: EfHighBits::empty(),
            };
            for (index, &value) in values.iter().enumerate() {
                assert_eq!(
                    storage.read_low(index),
                    value,
                    "width {width}, index {index}"
                );
            }
            if width == 1 {
                assert_eq!(storage.read_low(63), 1);
                assert_eq!(storage.read_low(64), 0);
            }
        }
    }

    #[test]
    fn ef_high_bits_wide_quantum_superblock_fallback_and_sample_boundaries() {
        // Construct a universe of 16,389 bits (257 words > 64 words, non-multiple of 64)
        // where BOTH a 256-one quantum AND a 256-zero quantum span > 80 words (> 16 words),
        // deterministically exercising `select_wide_quantum` (`low == first_sb` and `low > first_sb`)
        // as well as direct `<= 16`-word scans and exact `rem == 0` sample boundaries.
        let universe = 16_389_usize;
        let mut words = alloc::vec![0_u64; universe.div_ceil(WORD_BITS)];
        let mut expected_ones = Vec::new();
        // 100 ones in words 0..2, then 80 words of zeros (5,120 zeros), then 200 ones
        // spaced across words 82..180 (so quantum 0 of `1`s spans > 100 words!).
        for pos in (0..200).step_by(2) {
            words[pos / WORD_BITS] |= 1_u64 << (pos % WORD_BITS);
            expected_ones.push(pos);
        }
        for i in 0..200 {
            let pos = 82 * WORD_BITS + i * 25;
            words[pos / WORD_BITS] |= 1_u64 << (pos % WORD_BITS);
            expected_ones.push(pos);
        }
        // Now fill words 185..255 entirely with `1`s except 10 scattered `0`s so that
        // a 256-zero quantum spans across the 70 all-one words (> 64 words) into word 256!
        let mut expected_zeros = Vec::new();
        for pos in 0..universe {
            if (185 * WORD_BITS..255 * WORD_BITS).contains(&pos) && pos % 700 != 0 {
                words[pos / WORD_BITS] |= 1_u64 << (pos % WORD_BITS);
            }
        }
        expected_ones.clear();
        for pos in 0..universe {
            if (words[pos / WORD_BITS] >> (pos % WORD_BITS)) & 1 == 1 {
                expected_ones.push(pos);
            } else {
                expected_zeros.push(pos);
            }
        }

        let hb = EfHighBits::from_words(universe, words);
        assert_eq!(hb.universe_len(), universe);
        for (idx, &pos) in expected_ones.iter().enumerate() {
            assert_eq!(hb.select1(idx), Some(pos), "select1({idx})");
        }
        assert_eq!(hb.select1(expected_ones.len()), None);

        for (idx, &pos) in expected_zeros.iter().enumerate() {
            assert_eq!(hb.select0(idx), Some(pos), "select0({idx})");
        }
        assert_eq!(hb.select0(expected_zeros.len()), None);
    }

    #[test]
    #[allow(clippy::similar_names)]
    fn ef_high_bits_scan_cap_enforces_eight_word_limit_and_select_fallback() {
        // Test exact 8-word direct hit vs 9-word fallback boundary for ALL THREE
        // bounded scans (`next_zero_from`, `next_one_from`, `prev_one_before`).
        assert_eq!(MAX_SCAN_WORDS, 8);

        // 1. Forward-zero (`next_zero_from`):
        // - 8th word (index 7, bit 7*64 + 3 = 451) has the 0th zero bit -> visited = 8, fallback = false.
        let mut words_z8 = alloc::vec![u64::MAX; 12];
        words_z8[7] &= !(1_u64 << 3);
        let st_z8 = Storage {
            len: 0,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::from_words(12 * WORD_BITS, words_z8),
        };
        assert_eq!(
            st_z8.next_zero_from_probed(0, 0),
            (7 * WORD_BITS + 3, 8, false)
        );

        // - 9th word (index 8, bit 8*64 + 5 = 517) has the 0th zero bit -> visited = 8, fallback = true.
        let mut words_z9 = alloc::vec![u64::MAX; 12];
        words_z9[8] &= !(1_u64 << 5);
        let st_z9 = Storage {
            len: 0,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::from_words(12 * WORD_BITS, words_z9),
        };
        assert_eq!(
            st_z9.next_zero_from_probed(0, 0),
            (8 * WORD_BITS + 5, 8, true)
        );

        // 2. Forward-one (`next_one_from`):
        // - 8th word (index 7, bit 7*64 + 11) has rank-0 one -> visited = 8, fallback = false.
        let mut words_o8 = alloc::vec![0_u64; 12];
        words_o8[7] = 1_u64 << 11;
        let st_o8 = Storage {
            len: 1,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::from_words(12 * WORD_BITS, words_o8),
        };
        assert_eq!(
            st_o8.next_one_from_probed(0, 0),
            (7 * WORD_BITS + 11, 8, false)
        );

        // - 9th word (index 8, bit 8*64 + 17) has rank-0 one -> visited = 8, fallback = true.
        let mut words_o9 = alloc::vec![0_u64; 12];
        words_o9[8] = 1_u64 << 17;
        let st_o9 = Storage {
            len: 1,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::from_words(12 * WORD_BITS, words_o9),
        };
        assert_eq!(
            st_o9.next_one_from_probed(0, 0),
            (8 * WORD_BITS + 17, 8, true)
        );

        // 3. Backward-one (`prev_one_before`):
        // Scanning back from `before_pos = 10 * 64` starts at word 9 (`w0 = 9`),
        // visits words 9..=2 (8 words), and falls back to `select1` for word 1.
        let mut words_p8 = alloc::vec![0_u64; 12];
        words_p8[2] = 1_u64 << 9;
        let st_p8 = Storage {
            len: 1,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::from_words(12 * WORD_BITS, words_p8),
        };
        assert_eq!(
            st_p8.prev_one_before_probed(0, 10 * WORD_BITS),
            (2 * WORD_BITS + 9, 8, false)
        );

        let mut words_p9 = alloc::vec![0_u64; 12];
        words_p9[1] = 1_u64 << 42;
        let st_p9 = Storage {
            len: 1,
            base: 0,
            span: 0,
            low_width: 0,
            low_bits: Box::default(),
            high_bits: EfHighBits::from_words(12 * WORD_BITS, words_p9),
        };
        assert_eq!(
            st_p9.prev_one_before_probed(0, 10 * WORD_BITS),
            (WORD_BITS + 42, 8, true)
        );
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
