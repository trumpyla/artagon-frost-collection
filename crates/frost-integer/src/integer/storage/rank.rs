//! Sibling rank directories over shared integer storage, and the word-only
//! batch rank kernel.
//!
//! A [`RankIndex`] is built from one [`Storage`] and is only valid with that
//! storage. The rank of a member is the number of members with a smaller
//! code, so ranks are dense slots `0..cardinality` in ascending code order.
//! Membership is checked before a rank is returned: a nonmember has no rank.
//!
//! | Layout | Storage | Rank bytes | Query |
//! | --- | --- | --- | --- |
//! | `SortedZeroCost` | sorted codes | 0 | binary search; the index is the rank |
//! | `DenseSuperblocks` | dense window | one count per 512 bits | prefix count plus local popcounts |
//! | `ChunkedDirectory` | chunked containers | `u64` per chunk, `[u16; 128]` per bitmap | chunk base plus in-container rank |
//!
//! The batch kernel resolves at most [`RANK_BATCH`] codes into a fixed
//! `[usize; RANK_BATCH]` stack block and writes [`RANK_MISS`] for a
//! nonmember. It never allocates.

// Container low parts, word indices, and superblock offsets are bounded by
// the 2^16-code chunk span; dense indices were checked against the window.
#![allow(clippy::cast_possible_truncation)]

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::size_of;

use super::super::chunked::{Chunked, Container};
use super::super::dense::Dense;
use super::super::policy::IntRankRepr;
use super::ranked_math::{
    BITMAP_PREFIXES, RANK_BATCH, RANK_MISS, SUPERBLOCK_WORDS, dense_local_rank, superblock_of,
};
use super::{Repr, Storage, Word};

/// Exclusive member counts at the start of every 512-bit dense superblock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SuperblockCounts {
    /// `u32` counts, used whenever the distinct count fits `u32`.
    Narrow(Box<[u32]>),
    /// Target-width counts for more than `u32::MAX` members.
    Wide(Box<[usize]>),
}

impl SuperblockCounts {
    fn get(&self, superblock: usize) -> u64 {
        match self {
            Self::Narrow(counts) => u64::from(counts[superblock]),
            Self::Wide(counts) => counts[superblock] as u64,
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Self::Narrow(counts) => size_of::<u32>() * counts.len(),
            Self::Wide(counts) => size_of::<usize>() * counts.len(),
        }
    }
}

/// Base ranks of chunked containers and prefix counts of bitmap containers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChunkDirectory {
    /// Members before each chunk. `u64` so a 32-bit target cannot wrap.
    base_ranks: Box<[u64]>,
    /// Chunk positions of the bitmap containers, ascending.
    bitmap_chunks: Box<[u32]>,
    /// Exclusive 512-bit prefixes of each bitmap container, in the same order.
    bitmap_prefixes: Box<[[u16; BITMAP_PREFIXES]]>,
}

impl ChunkDirectory {
    fn bytes(&self) -> usize {
        size_of::<u64>() * self.base_ranks.len()
            + size_of::<u32>() * self.bitmap_chunks.len()
            + size_of::<[u16; BITMAP_PREFIXES]>() * self.bitmap_prefixes.len()
    }
}

/// Rank directory paired with one shared storage allocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RankIndex {
    /// Sorted storage needs no directory.
    SortedZeroCost,
    /// Dense storage: superblock prefix counts.
    DenseSuperblocks(SuperblockCounts),
    /// Chunked storage: chunk base ranks and bitmap prefixes.
    ChunkedDirectory(ChunkDirectory),
}

impl RankIndex {
    /// Build the directory for `storage`. Returns `None` for Roaring storage,
    /// which is not a ranked layout, or for a chunk count beyond `u32` slots.
    ///
    /// Allocations: dense, one count array of `ceil(words / 8)` entries;
    /// chunked, `chunks` base ranks plus one slot and one prefix array per
    /// bitmap container. Each is allocated once at its exact length.
    pub(crate) fn build<W: Word>(storage: &Storage<W>) -> Option<Self> {
        match &storage.repr {
            Repr::Sorted(_) => Some(Self::SortedZeroCost),
            Repr::Dense(dense) => Some(Self::DenseSuperblocks(dense_counts(
                &dense.words,
                storage.cardinality,
            ))),
            Repr::Chunked(chunked) => chunk_directory(chunked).map(Self::ChunkedDirectory),
            Repr::Roaring(_) => None,
        }
    }

    /// Observed layout.
    pub(crate) fn repr(&self) -> IntRankRepr {
        match self {
            Self::SortedZeroCost => IntRankRepr::SortedZeroCost,
            Self::DenseSuperblocks(_) => IntRankRepr::DenseSuperblocks,
            Self::ChunkedDirectory(_) => IntRankRepr::ChunkedDirectory,
        }
    }

    /// Heap bytes of the directory (zero for sorted storage).
    pub(crate) fn bytes(&self) -> usize {
        match self {
            Self::SortedZeroCost => 0,
            Self::DenseSuperblocks(counts) => counts.bytes(),
            Self::ChunkedDirectory(directory) => directory.bytes(),
        }
    }

    /// Rank of `word` in `storage`, or `None` for a nonmember.
    ///
    /// `storage` must be the storage this directory was built from.
    pub(crate) fn rank<W: Word>(&self, storage: &Storage<W>, word: W) -> Option<usize> {
        match (self, &storage.repr) {
            (Self::SortedZeroCost, Repr::Sorted(words)) => words.binary_search(&word).ok(),
            (Self::DenseSuperblocks(counts), Repr::Dense(dense)) => dense_rank(counts, dense, word),
            (Self::ChunkedDirectory(directory), Repr::Chunked(chunked)) => {
                chunked_rank(directory, chunked, word)
            }
            _ => unreachable!("a rank directory is used only with its own storage"),
        }
    }

    /// Resolve up to [`RANK_BATCH`] codes into `out`, in query order.
    ///
    /// Slot `i` receives the rank of `queries[i]`, or [`RANK_MISS`]. Slots at
    /// and after `queries.len()` are left unchanged. The layout is matched
    /// once per block; the loop body is the layout's scalar kernel.
    ///
    /// # Panics
    /// Panics if `queries.len() > RANK_BATCH`, before writing any slot.
    pub(crate) fn rank_block<W: Word>(
        &self,
        storage: &Storage<W>,
        queries: &[W],
        out: &mut [usize; RANK_BATCH],
    ) {
        assert!(
            queries.len() <= RANK_BATCH,
            "rank block holds at most {RANK_BATCH} queries"
        );
        let slots = &mut out[..queries.len()];
        match (self, &storage.repr) {
            (Self::SortedZeroCost, Repr::Sorted(words)) => {
                for (slot, &query) in slots.iter_mut().zip(queries) {
                    *slot = words.binary_search(&query).unwrap_or(RANK_MISS);
                }
            }
            (Self::DenseSuperblocks(counts), Repr::Dense(dense)) => {
                for (slot, &query) in slots.iter_mut().zip(queries) {
                    *slot = dense_rank(counts, dense, query).unwrap_or(RANK_MISS);
                }
            }
            (Self::ChunkedDirectory(directory), Repr::Chunked(chunked)) => {
                for (slot, &query) in slots.iter_mut().zip(queries) {
                    *slot = chunked_rank(directory, chunked, query).unwrap_or(RANK_MISS);
                }
            }
            _ => unreachable!("a rank directory is used only with its own storage"),
        }
    }
}

/// Exclusive prefix counts of `words` at every superblock start.
fn dense_counts(words: &[u64], cardinality: u64) -> SuperblockCounts {
    let blocks = words.chunks(SUPERBLOCK_WORDS);
    if u32::try_from(cardinality).is_ok() {
        let mut counts = Vec::with_capacity(blocks.len());
        let mut running = 0_u32;
        for block in blocks {
            counts.push(running);
            running += block.iter().map(|word| word.count_ones()).sum::<u32>();
        }
        SuperblockCounts::Narrow(counts.into_boxed_slice())
    } else {
        let mut counts = Vec::with_capacity(blocks.len());
        let mut running = 0_usize;
        for block in blocks {
            counts.push(running);
            running += block
                .iter()
                .map(|word| word.count_ones() as usize)
                .sum::<usize>();
        }
        SuperblockCounts::Wide(counts.into_boxed_slice())
    }
}

fn dense_rank<W: Word>(counts: &SuperblockCounts, dense: &Dense<W>, word: W) -> Option<usize> {
    let offset = word.to_u64().checked_sub(dense.base)?;
    let index = usize::try_from(offset >> 6).ok()?;
    let target = *dense.words.get(index)?;
    let bit = (offset & 63) as u32;
    if target & (1_u64 << bit) == 0 {
        return None;
    }
    let (superblock, first) = superblock_of(index);
    let before: u64 = dense.words[first..index]
        .iter()
        .map(|word| u64::from(word.count_ones()))
        .sum();
    let rank = dense_local_rank(counts.get(superblock), before, target, bit);
    // The rank is below the cardinality, which fits the address space.
    Some(rank as usize)
}

/// Build the chunk directory, or `None` beyond `u32` chunk slots.
fn chunk_directory<W: Word>(chunked: &Chunked<W>) -> Option<ChunkDirectory> {
    let containers = chunked.containers();
    let bitmaps = containers
        .iter()
        .filter(|container| matches!(***container, Container::Bitmap(..)))
        .count();
    let mut base_ranks = Vec::with_capacity(containers.len());
    let mut bitmap_chunks = Vec::with_capacity(bitmaps);
    let mut bitmap_prefixes = Vec::with_capacity(bitmaps);
    let mut running = 0_u64;
    for (position, container) in containers.iter().enumerate() {
        base_ranks.push(running);
        match &**container {
            Container::Array(lows) => running += lows.len() as u64,
            Container::Full => running += 1 << 16,
            Container::Bitmap(words, count) => {
                bitmap_chunks.push(u32::try_from(position).ok()?);
                let mut prefixes = [0_u16; BITMAP_PREFIXES];
                let mut local = 0_u32;
                for (prefix, block) in prefixes.iter_mut().zip(words.chunks(SUPERBLOCK_WORDS)) {
                    // A bitmap container is never full, so every exclusive
                    // prefix is below 2^16.
                    *prefix = local as u16;
                    local += block.iter().map(|word| word.count_ones()).sum::<u32>();
                }
                debug_assert_eq!(local, *count);
                bitmap_prefixes.push(prefixes);
                running += u64::from(*count);
            }
        }
    }
    Some(ChunkDirectory {
        base_ranks: base_ranks.into_boxed_slice(),
        bitmap_chunks: bitmap_chunks.into_boxed_slice(),
        bitmap_prefixes: bitmap_prefixes.into_boxed_slice(),
    })
}

fn chunked_rank<W: Word>(
    directory: &ChunkDirectory,
    chunked: &Chunked<W>,
    word: W,
) -> Option<usize> {
    let code = word.to_u64();
    let position = chunked.keys().binary_search(&(code >> 16)).ok()?;
    let low = (code & u64::from(u16::MAX)) as u16;
    let local = match &*chunked.containers()[position] {
        Container::Array(lows) => lows.binary_search(&low).ok()? as u64,
        Container::Full => u64::from(low),
        Container::Bitmap(words, _) => {
            let index = usize::from(low >> 6);
            let bit = u32::from(low & 63);
            if words[index] & (1_u64 << bit) == 0 {
                return None;
            }
            let slot = directory
                .bitmap_chunks
                .binary_search(&(position as u32))
                .expect("every bitmap container has a prefix slot");
            let (superblock, first) = superblock_of(index);
            let before: u64 = words[first..index]
                .iter()
                .map(|word| u64::from(word.count_ones()))
                .sum();
            let prefix = u64::from(directory.bitmap_prefixes[slot][superblock]);
            dense_local_rank(prefix, before, words[index], bit)
        }
    };
    // Construction capped the cardinality at `isize::MAX`.
    Some((directory.base_ranks[position] + local) as usize)
}
