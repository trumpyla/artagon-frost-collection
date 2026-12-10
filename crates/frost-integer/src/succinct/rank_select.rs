//! [`FrozenRankSelectBitSet`]: an immutable bit set with bounded-probe rank
//! and select.
//!
//! # Layout
//!
//! The bits live in 64-bit words. Three directories of `u32` values sit above
//! them:
//!
//! - `rank_superblocks[s]` is the number of `1` bits before the aligned
//!   512-bit superblock `s`.
//! - `select1_blocks[b]` is the exact position of `1` bit number `1024 * b`.
//!   A block is the 1,024 matching bits that start there.
//! - `select1_sparse` holds every position of a *sparse* block. A block is
//!   sparse when its bits touch more than 1,024 aligned superblocks. It is
//!   *dense* otherwise. A sparse block that starts in superblock `f` owns the
//!   1,024 entries of slot `f / 1024`. Two sparse blocks never start in the
//!   same slot, because the second one starts at least 1,024 superblocks
//!   after the first.
//!
//! `select0_blocks` and `select0_sparse` are the same directories for `0`
//! bits.
//!
//! # Probes
//!
//! A probe is one indexed read of one of the stored arrays. `rank` reads one
//! superblock count and at most eight words. `select` reads one block start.
//! When a sparse slot covers that start, it reads the slot owner, and then
//! either one sparse position or a dense search: at most ten superblock
//! counts and at most eight words. The totals are at most 9 and at most 20.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{BatchContains, Cardinality, ElementType, SetContains, ValueElements};

use crate::{Rejected, SnapshotValue};

const WORD_BITS: usize = 64;
const SUPERBLOCK_WORDS: usize = 8;
const SUPERBLOCK_BITS: usize = WORD_BITS * SUPERBLOCK_WORDS;
/// Matching bits per select block.
const SELECT_BLOCK: usize = 1024;
/// Greatest number of aligned superblocks that a dense block touches.
const DENSE_SUPERBLOCKS: usize = 1024;
/// `log2(SUPERBLOCK_BITS * DENSE_SUPERBLOCKS)`: bit position to sparse slot.
const SPARSE_SLOT_SHIFT: u32 = 19;
/// Sparse entry of a slot, or of a slot tail, that no block owns. No bit
/// position equals it, because a universe holds at most `u32::MAX` bits.
const UNOWNED: u32 = u32::MAX;

/// A bit universe is longer than a [`FrozenRankSelectBitSet`] can index.
///
/// Every directory entry is a `u32`, so a universe holds at most
/// [`FrozenRankSelectBitSet::MAX_UNIVERSE_LEN`] bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CapacityExceeded {
    /// The universe length that was requested, in bits.
    pub universe_len: u64,
}

impl fmt::Display for CapacityExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a rank/select bit set indexes at most {} bits, but {} were requested",
            FrozenRankSelectBitSet::MAX_UNIVERSE_LEN,
            self.universe_len
        )
    }
}

impl core::error::Error for CapacityExceeded {}

/// Array sizes of a [`FrozenRankSelectBitSet`] for one universe length.
///
/// The word and superblock counts are exact. The select counts are upper
/// limits over every bit pattern of that universe, so
/// [`max_bits`](Self::max_bits) limits the stored size before any bit is known.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::RankSelectLayout;
///
/// let layout = RankSelectLayout::for_universe(1 << 20).unwrap();
/// assert_eq!(layout.words, 16_384);
/// assert_eq!(layout.rank_superblocks, 2_048);
/// assert!(layout.max_bits() * 4 <= 5 * (1 << 20)); // at most 1.25 bits per bit
/// assert!(RankSelectLayout::for_universe(1 << 32).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct RankSelectLayout {
    /// Universe length in bits.
    pub universe_len: u32,
    /// Number of 64-bit words that hold the bits.
    pub words: u32,
    /// Number of aligned 512-bit superblocks, one rank entry each.
    pub rank_superblocks: u32,
    /// Greatest total number of select block entries for both bit values.
    pub max_select_blocks: u32,
    /// Greatest total number of sparse select entries for both bit values.
    pub max_select_sparse: u32,
}

impl RankSelectLayout {
    /// Sizes for a universe of `universe_len` bits.
    ///
    /// # Errors
    /// Returns [`CapacityExceeded`] when `universe_len` is greater than
    /// [`FrozenRankSelectBitSet::MAX_UNIVERSE_LEN`].
    pub const fn for_universe(universe_len: u64) -> Result<Self, CapacityExceeded> {
        if universe_len > FrozenRankSelectBitSet::MAX_UNIVERSE_LEN {
            return Err(CapacityExceeded { universe_len });
        }
        let words = universe_len.div_ceil(64);
        let superblocks = words.div_ceil(8);
        let select_blocks = if universe_len == 0 {
            0
        } else {
            universe_len.div_ceil(1024) + 1
        };
        // A sparse block in slot `s` ends at or after superblock
        // `1024 * (s + 1)`, so one bit value owns at most this many slots.
        let slots = superblocks.saturating_sub(1) / 1024;
        Ok(Self {
            universe_len: narrow(universe_len),
            words: narrow(words),
            rank_superblocks: narrow(superblocks),
            max_select_blocks: narrow(select_blocks),
            max_select_sparse: narrow(2 * slots * 1024),
        })
    }

    /// Greatest number of stored bits: the words and every directory.
    #[must_use]
    pub const fn max_bits(&self) -> u64 {
        64 * self.words as u64
            + 32 * (self.rank_superblocks as u64
                + self.max_select_blocks as u64
                + self.max_select_sparse as u64)
    }
}

/// Narrows a size that the universe cap keeps below `2^32`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "callers pass sizes derived from a universe of at most u32::MAX bits"
)]
const fn narrow(value: u64) -> u32 {
    debug_assert!(value <= u32::MAX as u64);
    value as u32
}

/// Converts a bit position or count to its stored `u32` form.
fn stored(value: usize) -> u32 {
    u32::try_from(value).expect("bounded by the u32::MAX universe cap")
}

const fn widen(value: u32) -> usize {
    value as usize
}

/// Number of array elements that one query read, for each stored array.
///
/// The `*_counted` queries of [`FrozenRankSelectBitSet`] add to these fields.
/// They run the same code as the plain queries, so the counts are the cost of
/// the plain queries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProbeCounts {
    /// Reads of a select block start.
    pub select_blocks: u32,
    /// Reads of a sparse select entry.
    pub select_sparse: u32,
    /// Reads of a superblock rank.
    pub rank_superblocks: u32,
    /// Reads of a 64-bit word of bits.
    pub words: u32,
}

impl ProbeCounts {
    /// Total number of array elements read.
    #[must_use]
    pub const fn total(&self) -> u32 {
        self.select_blocks + self.select_sparse + self.rank_superblocks + self.words
    }
}

#[derive(Clone, Copy)]
enum Array {
    SelectBlocks,
    SelectSparse,
    RankSuperblocks,
    Words,
}

/// Receives one call for each indexed read of a stored array.
trait Probe {
    fn read(&mut self, array: Array);
}

/// The probe of the plain queries: it records nothing.
struct Uncounted;

impl Probe for Uncounted {
    #[inline]
    fn read(&mut self, _: Array) {}
}

impl Probe for ProbeCounts {
    #[inline]
    fn read(&mut self, array: Array) {
        match array {
            Array::SelectBlocks => self.select_blocks += 1,
            Array::SelectSparse => self.select_sparse += 1,
            Array::RankSuperblocks => self.rank_superblocks += 1,
            Array::Words => self.words += 1,
        }
    }
}

/// An immutable bit set over the positions `0..universe_len()` that answers
/// rank and select with a fixed number of array reads.
///
/// [`universe_len`](Self::universe_len) is the number of addressable bits.
/// [`cardinality`](Self::cardinality) is the number of `1` bits. The two are
/// separate, and this type has no `len`.
///
/// - `rank1(pos)` is the number of `1` bits at positions less than `pos`. A
///   `pos` at or after the universe length gives the cardinality.
/// - `select1(k)` is the position of `1` bit number `k`, counted from zero, or
///   `None` when there are `k` or fewer `1` bits.
/// - `rank0` and `select0` do the same for `0` bits inside the universe.
///
/// `rank` reads at most 9 stored array elements and `select` at most 20, for
/// every bit pattern. The stored size is at most 1.25 bits for each universe
/// bit, to the rounding of [`RankSelectLayout::max_bits`].
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::succinct::FrozenRankSelectBitSet;
///
/// let bits = FrozenRankSelectBitSet::try_from_ones(100, [3_usize, 64, 99, 250]).unwrap();
/// assert_eq!(bits.universe_len(), 100);
/// assert_eq!(bits.cardinality(), 3); // 250 is outside the universe
/// assert_eq!(bits.rank1(64), 1);
/// assert_eq!(bits.rank1(1_000), 3);
/// assert_eq!(bits.select1(2), Some(99));
/// assert_eq!(bits.select1(3), None);
/// assert_eq!(bits.select0(3), Some(4));
/// assert_eq!(bits.values().collect::<Vec<_>>(), [3, 64, 99]);
/// ```
#[derive(Clone)]
pub struct FrozenRankSelectBitSet {
    universe_len: u32,
    ones: u32,
    words: Box<[u64]>,
    rank_superblocks: Box<[u32]>,
    select1_blocks: Box<[u32]>,
    select1_sparse: Box<[u32]>,
    select0_blocks: Box<[u32]>,
    select0_sparse: Box<[u32]>,
}

impl FrozenRankSelectBitSet {
    /// Greatest universe length in bits: `u32::MAX`.
    pub const MAX_UNIVERSE_LEN: u64 = 4_294_967_295;

    /// The bit set with an empty universe.
    #[must_use]
    pub fn new() -> Self {
        Self::build(0, Vec::new())
    }

    /// Builds a bit set from packed words.
    ///
    /// Bit `i` is bit `i % 64` of `words[i / 64]`. A missing word is zero.
    /// Bits at positions `universe_len` and after are not members.
    ///
    /// # Errors
    /// Returns `words` unchanged with [`CapacityExceeded`] when `universe_len`
    /// is greater than [`MAX_UNIVERSE_LEN`](Self::MAX_UNIVERSE_LEN).
    pub fn try_from_words(
        universe_len: usize,
        mut words: Vec<u64>,
    ) -> Result<Self, Rejected<Vec<u64>, CapacityExceeded>> {
        let universe = match checked_universe(universe_len) {
            Ok(universe) => universe,
            Err(error) => return Err(rejected(words, error)),
        };
        let word_len = universe_len.div_ceil(WORD_BITS);
        words.truncate(word_len);
        words.resize(word_len, 0);
        let tail = universe_len % WORD_BITS;
        if tail != 0
            && let Some(last) = words.last_mut()
        {
            *last &= (1_u64 << tail) - 1;
        }
        Ok(Self::build(universe, words))
    }

    /// Builds a bit set from the positions of its `1` bits.
    ///
    /// The positions may come in any order and may repeat. A position at or
    /// after `universe_len` is not a member.
    ///
    /// # Errors
    /// Returns `ones` unchanged, before it is iterated, with
    /// [`CapacityExceeded`] when `universe_len` is greater than
    /// [`MAX_UNIVERSE_LEN`](Self::MAX_UNIVERSE_LEN).
    pub fn try_from_ones<I>(
        universe_len: usize,
        ones: I,
    ) -> Result<Self, Rejected<I, CapacityExceeded>>
    where
        I: IntoIterator<Item = usize>,
    {
        let universe = match checked_universe(universe_len) {
            Ok(universe) => universe,
            Err(error) => return Err(rejected(ones, error)),
        };
        let mut words = alloc::vec![0_u64; universe_len.div_ceil(WORD_BITS)];
        for pos in ones {
            if pos < universe_len {
                words[pos / WORD_BITS] |= 1_u64 << (pos % WORD_BITS);
            }
        }
        Ok(Self::build(universe, words))
    }

    /// Builds the directories. `words` holds exactly the universe, and its
    /// bits at or after `universe_len` are zero.
    fn build(universe_len: u32, words: Vec<u64>) -> Self {
        let universe = widen(universe_len);
        debug_assert_eq!(words.len(), universe.div_ceil(WORD_BITS));
        let mut rank_superblocks = Vec::with_capacity(words.len().div_ceil(SUPERBLOCK_WORDS));
        let mut ones = 0_usize;
        for superblock in words.chunks(SUPERBLOCK_WORDS) {
            rank_superblocks.push(stored(ones));
            ones += superblock
                .iter()
                .map(|word| widen(word.count_ones()))
                .sum::<usize>();
        }
        let (select1_blocks, select1_sparse) = select_directory(&words, universe, true, ones);
        let (select0_blocks, select0_sparse) =
            select_directory(&words, universe, false, universe - ones);
        Self {
            universe_len,
            ones: stored(ones),
            words: words.into_boxed_slice(),
            rank_superblocks: rank_superblocks.into_boxed_slice(),
            select1_blocks,
            select1_sparse,
            select0_blocks,
            select0_sparse,
        }
    }

    /// Number of addressable bit positions.
    #[inline]
    #[must_use]
    pub fn universe_len(&self) -> usize {
        widen(self.universe_len)
    }

    /// Number of `1` bits.
    #[inline]
    #[must_use]
    pub fn cardinality(&self) -> usize {
        widen(self.ones)
    }

    /// Number of `0` bits inside the universe.
    #[inline]
    #[must_use]
    pub fn count_zeros(&self) -> usize {
        widen(self.universe_len - self.ones)
    }

    /// `true` if bit `pos` is inside the universe and is `1`.
    #[inline]
    #[must_use]
    pub fn contains(&self, pos: usize) -> bool {
        pos < self.universe_len()
            && (self.word(pos / WORD_BITS, &mut Uncounted) >> (pos % WORD_BITS)) & 1 == 1
    }

    /// Number of `1` bits at positions less than `pos`.
    ///
    /// A `pos` at or after [`universe_len`](Self::universe_len) gives
    /// [`cardinality`](Self::cardinality).
    #[inline]
    #[must_use]
    pub fn rank1(&self, pos: usize) -> usize {
        self.rank1_with(pos, &mut Uncounted)
    }

    /// Number of `0` bits at positions less than `pos`.
    ///
    /// A `pos` at or after [`universe_len`](Self::universe_len) gives
    /// [`count_zeros`](Self::count_zeros).
    #[inline]
    #[must_use]
    pub fn rank0(&self, pos: usize) -> usize {
        self.rank0_with(pos, &mut Uncounted)
    }

    /// Position of `1` bit number `index`, counted from zero, or `None` when
    /// `index >= cardinality()`.
    #[inline]
    #[must_use]
    pub fn select1(&self, index: usize) -> Option<usize> {
        self.select_with(true, index, &mut Uncounted)
    }

    /// Position of `0` bit number `index`, counted from zero, or `None` when
    /// `index >= count_zeros()`.
    #[inline]
    #[must_use]
    pub fn select0(&self, index: usize) -> Option<usize> {
        self.select_with(false, index, &mut Uncounted)
    }

    /// [`rank1`](Self::rank1), adding each array read to `probes`.
    pub fn rank1_counted(&self, pos: usize, probes: &mut ProbeCounts) -> usize {
        self.rank1_with(pos, probes)
    }

    /// [`rank0`](Self::rank0), adding each array read to `probes`.
    pub fn rank0_counted(&self, pos: usize, probes: &mut ProbeCounts) -> usize {
        self.rank0_with(pos, probes)
    }

    /// [`select1`](Self::select1), adding each array read to `probes`.
    pub fn select1_counted(&self, index: usize, probes: &mut ProbeCounts) -> Option<usize> {
        self.select_with(true, index, probes)
    }

    /// [`select0`](Self::select0), adding each array read to `probes`.
    pub fn select0_counted(&self, index: usize, probes: &mut ProbeCounts) -> Option<usize> {
        self.select_with(false, index, probes)
    }

    /// The positions of the `1` bits, ascending.
    #[inline]
    #[must_use]
    pub fn values(&self) -> Values<'_> {
        Values {
            words: &self.words,
            next_word: 0,
            current: 0,
            base: 0,
            remaining: self.cardinality(),
        }
    }

    /// The packed bits: bit `i` is bit `i % 64` of word `i / 64`. Bits at or
    /// after the universe length are zero.
    #[inline]
    #[must_use]
    pub fn as_words(&self) -> &[u64] {
        &self.words
    }

    /// Bytes of heap storage: the words and every directory.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        let directories = self.rank_superblocks.len()
            + self.select1_blocks.len()
            + self.select1_sparse.len()
            + self.select0_blocks.len()
            + self.select0_sparse.len();
        size_of_val::<[u64]>(&self.words) + directories * size_of::<u32>()
    }

    // ----- Counted array reads. Queries read the arrays only through these. -----

    #[inline]
    fn word<P: Probe>(&self, index: usize, probe: &mut P) -> u64 {
        probe.read(Array::Words);
        self.words[index]
    }

    #[inline]
    fn ones_before<P: Probe>(&self, superblock: usize, probe: &mut P) -> usize {
        probe.read(Array::RankSuperblocks);
        widen(self.rank_superblocks[superblock])
    }

    #[inline]
    fn block_start<P: Probe>(&self, ones: bool, block: usize, probe: &mut P) -> u32 {
        probe.read(Array::SelectBlocks);
        if ones {
            self.select1_blocks[block]
        } else {
            self.select0_blocks[block]
        }
    }

    #[inline]
    fn sparse_entry<P: Probe>(&self, ones: bool, index: usize, probe: &mut P) -> u32 {
        probe.read(Array::SelectSparse);
        if ones {
            self.select1_sparse[index]
        } else {
            self.select0_sparse[index]
        }
    }

    fn sparse_len(&self, ones: bool) -> usize {
        if ones {
            self.select1_sparse.len()
        } else {
            self.select0_sparse.len()
        }
    }

    // ----- Queries -----

    /// At most 9 probes: one superblock count and at most eight words.
    fn rank1_with<P: Probe>(&self, pos: usize, probe: &mut P) -> usize {
        if pos >= self.universe_len() {
            return self.cardinality();
        }
        let superblock = pos / SUPERBLOCK_BITS;
        let mut rank = self.ones_before(superblock, probe);
        let last_word = pos / WORD_BITS;
        for index in superblock * SUPERBLOCK_WORDS..last_word {
            rank += widen(self.word(index, probe).count_ones());
        }
        let tail = pos % WORD_BITS;
        if tail != 0 {
            let below = self.word(last_word, probe) & ((1_u64 << tail) - 1);
            rank += widen(below.count_ones());
        }
        rank
    }

    fn rank0_with<P: Probe>(&self, pos: usize, probe: &mut P) -> usize {
        pos.min(self.universe_len()) - self.rank1_with(pos, probe)
    }

    /// At most 20 probes: one block start, at most one sparse slot owner, and
    /// then one sparse position, or at most ten superblock counts and at most
    /// eight words.
    fn select_with<P: Probe>(&self, ones: bool, index: usize, probe: &mut P) -> Option<usize> {
        let count = if ones {
            self.cardinality()
        } else {
            self.count_zeros()
        };
        if index >= count {
            return None;
        }
        let within = index % SELECT_BLOCK;
        let start_entry = self.block_start(ones, index / SELECT_BLOCK, probe);
        let start = widen(start_entry);
        if within == 0 {
            return Some(start);
        }
        let slot = (start >> SPARSE_SLOT_SHIFT) * SELECT_BLOCK;
        if slot < self.sparse_len(ones) && self.sparse_entry(ones, slot, probe) == start_entry {
            return Some(widen(self.sparse_entry(ones, slot + within, probe)));
        }

        // Dense block: the answer is in one of at most 1,024 superblocks. Find
        // the last of them with at most `index` matching bits before it. The
        // first one qualifies without a read, because the block starts in it.
        // Because at most 512 matching bits fit in one superblock, bit `index`
        // lies at position `>= start + within` (overflow-safe `min_sb`). When
        // `[min_sb..=high]` has at most 512 superblocks, seeding `low = min_sb`
        // with one counted probe leaves at most 9 binary-search probes (`<= 10`
        // superblock probes total, preserving the 20-probe contract).
        let first = start / SUPERBLOCK_BITS;
        let mut high = (first + DENSE_SUPERBLOCKS - 1).min(self.rank_superblocks.len() - 1);
        let min_sb = first + (start % SUPERBLOCK_BITS + within) / SUPERBLOCK_BITS;
        let (mut low, mut low_before) = if min_sb > first && high - min_sb < 512 {
            let ones_before = self.ones_before(min_sb, probe);
            let before = if ones {
                ones_before
            } else {
                min_sb * SUPERBLOCK_BITS - ones_before
            };
            debug_assert!(before <= index);
            (min_sb, Some(before))
        } else {
            (first, None)
        };
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            let ones_before = self.ones_before(mid, probe);
            let before = if ones {
                ones_before
            } else {
                mid * SUPERBLOCK_BITS - ones_before
            };
            if before <= index {
                low = mid;
                low_before = Some(before);
            } else {
                high = mid - 1;
            }
        }

        // Scan the superblock. In the first superblock the scan starts at the
        // block start, which is matching bit number `index - within`.
        let (mut remaining, first_word, first_mask) = match low_before {
            Some(before) => (index - before, low * SUPERBLOCK_WORDS, u64::MAX),
            None => (within, start / WORD_BITS, u64::MAX << (start % WORD_BITS)),
        };
        let end_word = ((low + 1) * SUPERBLOCK_WORDS).min(self.words.len());
        for word_index in first_word..end_word {
            let mut word = self.word(word_index, probe);
            if !ones {
                word = !word;
            }
            if word_index == first_word {
                word &= first_mask;
            }
            let matching = widen(word.count_ones());
            if remaining < matching {
                return Some(word_index * WORD_BITS + select_in_word(word, remaining));
            }
            remaining -= matching;
        }
        unreachable!("the select directory locates every matching bit")
    }
}

fn checked_universe(universe_len: usize) -> Result<u32, CapacityExceeded> {
    u32::try_from(universe_len).map_err(|_| CapacityExceeded {
        universe_len: u64::try_from(universe_len).unwrap_or(u64::MAX),
    })
}

/// Position of set bit number `rank` of `word`, counted from zero.
///
/// `rank` must be less than `word.count_ones()`. Six unrolled branchless
/// population-count halving steps (`32 -> 16 -> 8 -> 4 -> 2 -> 1`).
#[inline]
pub(super) fn select_in_word(word: u64, mut rank: usize) -> usize {
    let mut pos = 0_usize;

    let c32 = widen((word & 0xffff_ffff).count_ones());
    if rank >= c32 {
        rank -= c32;
        pos += 32;
    }
    let w32 = word >> pos;

    let c16 = widen((w32 & 0xffff).count_ones());
    if rank >= c16 {
        rank -= c16;
        pos += 16;
    }
    let w16 = word >> pos;

    let c8 = widen((w16 & 0xff).count_ones());
    if rank >= c8 {
        rank -= c8;
        pos += 8;
    }
    let w8 = word >> pos;

    let c4 = widen((w8 & 0xf).count_ones());
    if rank >= c4 {
        rank -= c4;
        pos += 4;
    }
    let w4 = word >> pos;

    let c2 = widen((w4 & 0x3).count_ones());
    if rank >= c2 {
        rank -= c2;
        pos += 2;
    }
    let w2 = word >> pos;

    let c1 = usize::try_from(w2 & 0x1).unwrap_or(0);
    if rank >= c1 {
        pos += 1;
    }
    pos
}

#[inline]
fn polarity_word(words: &[u64], word_index: usize, universe: usize, ones: bool) -> u64 {
    let stored_word = words[word_index];
    if ones {
        stored_word
    } else {
        let mut word = !stored_word;
        let tail = universe % WORD_BITS;
        if tail != 0 && word_index + 1 == words.len() {
            word &= (1_u64 << tail) - 1;
        }
        word
    }
}

/// Block starts and sparse positions for one bit value.
///
/// Dense blocks (spanning `<= 1,024` superblocks) are indexed in a single
/// register popcount pass with zero temporary heap allocations; only blocks
/// exceeding `DENSE_SUPERBLOCKS` materialize their positions on a localized
/// second pass over `[block_first_word..=end_word]`.
fn select_directory(
    words: &[u64],
    universe: usize,
    ones: bool,
    count: usize,
) -> (Box<[u32]>, Box<[u32]>) {
    if count == 0 {
        return (Box::default(), Box::default());
    }
    let mut blocks = Vec::with_capacity(count.div_ceil(SELECT_BLOCK));
    let mut sparse = Vec::new();
    let mut in_block = 0_usize;
    let mut block_first_pos = 0_u32;
    let mut block_first_word = 0_usize;
    let mut last_pos = 0_usize;
    let mut last_word_idx = 0_usize;

    for word_index in 0..words.len() {
        let word = polarity_word(words, word_index, universe, ones);
        if word == 0 {
            continue;
        }
        let w_count = widen(word.count_ones());
        last_pos = word_index * WORD_BITS + (WORD_BITS - 1 - widen(word.leading_zeros()));
        last_word_idx = word_index;

        if in_block == 0 {
            block_first_pos = stored(word_index * WORD_BITS + widen(word.trailing_zeros()));
            block_first_word = word_index;
            blocks.push(block_first_pos);
        }

        if in_block + w_count < SELECT_BLOCK {
            in_block += w_count;
        } else {
            let need_rank = SELECT_BLOCK - 1 - in_block;
            let end_bit_in_word = select_in_word(word, need_rank);
            let block_last_pos = word_index * WORD_BITS + end_bit_in_word;
            let superblocks =
                block_last_pos / SUPERBLOCK_BITS - widen(block_first_pos) / SUPERBLOCK_BITS + 1;
            if superblocks > DENSE_SUPERBLOCKS {
                fill_sparse_slot(
                    words,
                    universe,
                    ones,
                    block_first_pos,
                    block_first_word,
                    word_index,
                    SELECT_BLOCK,
                    &mut sparse,
                );
            }
            let rem_word = if end_bit_in_word + 1 == WORD_BITS {
                0
            } else {
                word & (u64::MAX << (end_bit_in_word + 1))
            };
            if rem_word != 0 {
                block_first_pos = stored(word_index * WORD_BITS + widen(rem_word.trailing_zeros()));
                block_first_word = word_index;
                blocks.push(block_first_pos);
                in_block = widen(rem_word.count_ones());
            } else {
                in_block = 0;
            }
        }
    }

    if in_block > 0 {
        let superblocks = last_pos / SUPERBLOCK_BITS - widen(block_first_pos) / SUPERBLOCK_BITS + 1;
        if superblocks > DENSE_SUPERBLOCKS {
            fill_sparse_slot(
                words,
                universe,
                ones,
                block_first_pos,
                block_first_word,
                last_word_idx,
                in_block,
                &mut sparse,
            );
        }
    }

    (blocks.into_boxed_slice(), sparse.into_boxed_slice())
}

#[cold]
#[allow(clippy::too_many_arguments)]
fn fill_sparse_slot(
    words: &[u64],
    universe: usize,
    ones: bool,
    block_first_pos: u32,
    first_word: usize,
    end_word: usize,
    block_len: usize,
    sparse: &mut Vec<u32>,
) {
    let first = widen(block_first_pos);
    let slot = (first >> SPARSE_SLOT_SHIFT) * SELECT_BLOCK;
    if sparse.len() < slot + SELECT_BLOCK {
        sparse.resize(slot + SELECT_BLOCK, UNOWNED);
    }
    let dst = &mut sparse[slot..slot + block_len];
    let mut written = 0_usize;
    for word_index in first_word..=end_word {
        let mut word = polarity_word(words, word_index, universe, ones);
        if word_index == first_word {
            word &= u64::MAX << (first % WORD_BITS);
        }
        while word != 0 && written < block_len {
            dst[written] = stored(word_index * WORD_BITS + widen(word.trailing_zeros()));
            written += 1;
            word &= word - 1;
        }
        if written == block_len {
            break;
        }
    }
    debug_assert_eq!(written, block_len);
}

impl Default for FrozenRankSelectBitSet {
    fn default() -> Self {
        Self::new()
    }
}

/// Equal when the universe lengths and the member positions are equal. The
/// directories are a function of both.
impl PartialEq for FrozenRankSelectBitSet {
    fn eq(&self, other: &Self) -> bool {
        self.universe_len == other.universe_len && self.words == other.words
    }
}

impl Eq for FrozenRankSelectBitSet {}

impl Hash for FrozenRankSelectBitSet {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.universe_len.hash(state);
        self.words.hash(state);
    }
}

impl fmt::Debug for FrozenRankSelectBitSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrozenRankSelectBitSet")
            .field("universe_len", &self.universe_len)
            .field("cardinality", &self.ones)
            .finish_non_exhaustive()
    }
}

impl SetContains<usize> for FrozenRankSelectBitSet {
    #[inline]
    fn contains(&self, query: &usize) -> bool {
        Self::contains(self, *query)
    }
}

impl BatchContains<usize> for FrozenRankSelectBitSet {}

impl Cardinality for FrozenRankSelectBitSet {
    #[inline]
    fn cardinality(&self) -> u64 {
        u64::from(self.ones)
    }
}

impl ElementType for FrozenRankSelectBitSet {
    type Item = usize;
}

impl ValueElements for FrozenRankSelectBitSet {
    type Values<'a>
        = Values<'a>
    where
        Self: 'a;

    fn values(&self) -> Values<'_> {
        Self::values(self)
    }
}

impl sealed::SnapshotValue for FrozenRankSelectBitSet {}
impl SnapshotValue for FrozenRankSelectBitSet {}

/// Ascending positions of the `1` bits of a [`FrozenRankSelectBitSet`].
#[derive(Clone)]
pub struct Values<'a> {
    words: &'a [u64],
    next_word: usize,
    current: u64,
    base: usize,
    remaining: usize,
}

impl<'a> Values<'a> {
    #[inline]
    pub(super) const fn from_words(words: &'a [u64], remaining: usize) -> Self {
        Self {
            words,
            next_word: 0,
            current: 0,
            base: 0,
            remaining,
        }
    }
}

impl fmt::Debug for Values<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Values")
            .field("remaining", &self.remaining)
            .finish_non_exhaustive()
    }
}

impl Iterator for Values<'_> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        while self.current == 0 {
            let &word = self.words.get(self.next_word)?;
            self.current = word;
            self.base = self.next_word * WORD_BITS;
            self.next_word += 1;
        }
        let pos = self.base + widen(self.current.trailing_zeros());
        self.current &= self.current - 1;
        self.remaining -= 1;
        Some(pos)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for Values<'_> {}
impl FusedIterator for Values<'_> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_in_word_finds_every_set_bit() {
        for word in [
            1_u64,
            u64::MAX,
            0x8000_0000_0000_0001,
            0xDEAD_BEEF_0BAD_F00D,
        ] {
            let mut rest = word;
            for rank in 0..widen(word.count_ones()) {
                assert_eq!(select_in_word(word, rank), widen(rest.trailing_zeros()));
                rest &= rest - 1;
            }
        }
    }

    #[test]
    fn sparse_slots_are_owned_by_at_most_one_block() {
        // Two sparse blocks of `1` bits, 1,025 superblocks each.
        let universe = 2 * 1_025 * SUPERBLOCK_BITS;
        let mut ones = Vec::new();
        for block in 0..2 {
            let origin = block * 1_025 * SUPERBLOCK_BITS;
            ones.extend((0..1_023).map(|bit| origin + bit));
            ones.push(origin + 1_024 * SUPERBLOCK_BITS);
        }
        let bits = FrozenRankSelectBitSet::try_from_ones(universe, ones.iter().copied()).unwrap();
        assert_eq!(bits.select1_blocks.len(), 2);
        assert_eq!(bits.select1_sparse.len(), 2 * SELECT_BLOCK);
        assert_eq!(widen(bits.select1_sparse[0]), ones[0]);
        assert_eq!(widen(bits.select1_sparse[SELECT_BLOCK]), ones[SELECT_BLOCK]);
        assert!(bits.select0_sparse.is_empty());
    }
}
