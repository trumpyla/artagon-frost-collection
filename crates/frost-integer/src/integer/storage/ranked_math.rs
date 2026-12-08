//! Straight-line checked arithmetic for ranked integer storage.
//!
//! This file uses `core` only. The crate compiles it as a private module, and
//! the isolated Kani harness in `verification/kani` includes the same file by
//! path, so the proofs and the native checks run the production arithmetic.
//!
//! Every byte count is a `u128` and every product or sum is checked. A count
//! that exceeds the caller's allocation limit returns `None`; nothing here
//! narrows to `usize` or panics.

// `const fn` cannot call `From`, so widening casts use `as`.
#![allow(clippy::cast_lossless)]

/// Rank slot written for a query that is not a member.
pub(crate) const RANK_MISS: usize = usize::MAX;

/// Queries resolved per fixed stack block of the batch rank kernel.
pub(crate) const RANK_BATCH: usize = 64;

/// 64-bit words in one 512-bit dense superblock.
pub(crate) const SUPERBLOCK_WORDS: usize = 8;

/// Codes in one 2^16-code chunk.
pub(crate) const CHUNK_SPAN: u128 = 1 << 16;

/// Largest array container, in members.
pub(crate) const ARRAY_MAX: u128 = 4096;

/// Payload bytes of one bitmap container (1,024 words).
pub(crate) const BITMAP_BYTES: u128 = 8192;

/// Exclusive 512-bit prefixes per bitmap container.
pub(crate) const BITMAP_PREFIXES: usize = 128;

/// Rank bytes per bitmap container: `[u16; 128]` prefixes and one `u32` slot.
pub(crate) const BITMAP_RANK_BYTES: u128 = 2 * BITMAP_PREFIXES as u128 + 4;

/// Bytes of one chunk base rank (`u64`).
pub(crate) const CHUNK_BASE_RANK_BYTES: u128 = 8;

/// Bytes of one chunk high key (`u64`).
pub(crate) const CHUNK_KEY_BYTES: u128 = 8;

/// Largest chunk count the chunked rank directory can index with `u32` slots.
pub(crate) const MAX_RANKED_CHUNKS: u128 = u32::MAX as u128;

/// Bytes of `count` array elements of `size` bytes, if one allocation of
/// that size is legal under `max_alloc` (the target's `isize::MAX`).
#[must_use]
pub(crate) const fn array_bytes(count: u128, size: u128, max_alloc: u128) -> Option<u128> {
    match count.checked_mul(size) {
        Some(bytes) if bytes <= max_alloc => Some(bytes),
        _ => None,
    }
}

/// Checked sum of two byte counts under `max_alloc`.
#[must_use]
pub(crate) const fn add_bytes(left: u128, right: u128, max_alloc: u128) -> Option<u128> {
    match left.checked_add(right) {
        Some(bytes) if bytes <= max_alloc => Some(bytes),
        _ => None,
    }
}

/// A caller's byte budget clamped to the allocation limit.
///
/// A `usize` budget can exceed `isize::MAX`; no single allocation and no
/// staging stage can, so the effective cap is the smaller of the two. The
/// result never exceeds `max_alloc` and equals `budget` when it fits.
#[must_use]
pub(crate) const fn clamp_budget(budget: u128, max_alloc: u128) -> u128 {
    if budget < max_alloc {
        budget
    } else {
        max_alloc
    }
}

/// Checked total of the buffers that are live together in one staging
/// stage, or `None` if a partial sum exceeds `max_alloc`.
///
/// Each part is already a checked allocation size. Because every part is
/// counted, adding a buffer to a stage never lowers its total.
#[must_use]
pub(crate) const fn stage_sum(parts: &[u128], max_alloc: u128) -> Option<u128> {
    let mut total = 0_u128;
    let mut index = 0;
    while index < parts.len() {
        match add_bytes(total, parts[index], max_alloc) {
            Some(sum) => total = sum,
            None => return None,
        }
        index += 1;
    }
    Some(total)
}

/// Saturating total of `parts`, for the diagnostic of a rejected stage.
#[must_use]
pub(crate) const fn saturating_sum(parts: &[u128]) -> u128 {
    let mut total = 0_u128;
    let mut index = 0;
    while index < parts.len() {
        total = total.saturating_add(parts[index]);
        index += 1;
    }
    total
}

/// Logical sizes of the staging buffers of one ranked construction, one term
/// per buffer.
///
/// Each stage of the five-stage ledger is a fixed selection of these terms,
/// and [`stage_sum`] totals one selection. The construction plan and the
/// Kani harness both use these selections, so a buffer added to or removed
/// from a stage changes the proved composition too. A term that a stage
/// does not reach yet is zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LedgerTerms {
    /// The owned input.
    pub(crate) input: u128,
    /// One `(code, input index)` pair per entry.
    pub(crate) pairs: u128,
    /// The unique codes.
    pub(crate) words: u128,
    /// The per-key plan: winners, or entry order and fiber offsets.
    pub(crate) plan: u128,
    /// One selection accumulator per distinct key.
    pub(crate) accumulators: u128,
    /// The stored layout and its rank directory.
    pub(crate) layout: u128,
    /// The shared storage header and its two reference counts.
    pub(crate) header: u128,
    /// The input-to-slot map of the commit.
    pub(crate) slot_map: u128,
    /// One `Option` slot per output value.
    pub(crate) slots: u128,
    /// The output values.
    pub(crate) output: u128,
    /// The sorted layout takes over the unique-code buffer in stage 4.
    pub(crate) reuses_words: bool,
}

impl LedgerTerms {
    /// Stage 1: the input and the order pairs.
    #[must_use]
    pub(crate) const fn stage1(self) -> [u128; 2] {
        [self.input, self.pairs]
    }

    /// Stage 2: stage 1 plus the unique codes, the plan and the accumulators.
    #[must_use]
    pub(crate) const fn stage2(self) -> [u128; 5] {
        [
            self.input,
            self.pairs,
            self.words,
            self.plan,
            self.accumulators,
        ]
    }

    /// Stage 3: stage 2 without the pairs.
    #[must_use]
    pub(crate) const fn stage3(self) -> [u128; 4] {
        [self.input, self.words, self.plan, self.accumulators]
    }

    /// Stage 4: stage 3 plus the stored layout and the shared header. The
    /// code buffer is not counted twice when the sorted layout takes it over.
    #[must_use]
    pub(crate) const fn stage4(self) -> [u128; 6] {
        let words = if self.reuses_words { 0 } else { self.words };
        [
            self.input,
            words,
            self.plan,
            self.accumulators,
            self.layout,
            self.header,
        ]
    }

    /// Stage 5: the input being consumed, the plan, the accumulators, the
    /// stored layout, the header, the slot map, the slots and the outputs.
    #[must_use]
    pub(crate) const fn stage5(self) -> [u128; 8] {
        [
            self.input,
            self.plan,
            self.accumulators,
            self.layout,
            self.header,
            self.slot_map,
            self.slots,
            self.output,
        ]
    }
}

/// Superblocks covering `words` dense words.
#[must_use]
pub(crate) const fn superblock_count(words: u128) -> u128 {
    words.div_ceil(SUPERBLOCK_WORDS as u128)
}

/// Bytes of one dense superblock count: `u32` unless `distinct` keys need a
/// wider count, which only a 64-bit target can address.
#[must_use]
pub(crate) const fn dense_count_width(distinct: u128, usize_bytes: u128) -> u128 {
    if distinct <= u32::MAX as u128 {
        4
    } else {
        usize_bytes
    }
}

/// Rank bytes of a dense window of `words` 64-bit words with `distinct` members.
#[must_use]
pub(crate) const fn dense_rank_bytes(
    words: u128,
    distinct: u128,
    usize_bytes: u128,
    max_alloc: u128,
) -> Option<u128> {
    array_bytes(
        superblock_count(words),
        dense_count_width(distinct, usize_bytes),
        max_alloc,
    )
}

/// Dense window words that cover the inclusive codes `low..=high`, with the
/// window base aligned down to a multiple of 64.
#[must_use]
pub(crate) const fn dense_words(low: u64, high: u64) -> u128 {
    let base = low & !63;
    (high as u128 - base as u128) / 64 + 1
}

/// Container shape of one chunk, from its member count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChunkKind {
    /// At most [`ARRAY_MAX`] sorted low parts.
    Array,
    /// A 1,024-word bitmap.
    Bitmap,
    /// Every low part is present; no payload.
    Full,
}

/// Container shape that the chunked builder selects for `members` (1..=2^16).
#[must_use]
pub(crate) const fn chunk_kind(members: u128) -> ChunkKind {
    if members >= CHUNK_SPAN {
        ChunkKind::Full
    } else if members > ARRAY_MAX {
        ChunkKind::Bitmap
    } else {
        ChunkKind::Array
    }
}

/// One pass of chunk statistics over strictly ascending codes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChunkCensus {
    /// Number of nonempty chunks.
    pub(crate) chunks: u128,
    /// Members stored in array containers.
    pub(crate) array_members: u128,
    /// Number of bitmap containers.
    pub(crate) bitmaps: u128,
    /// Number of full containers.
    pub(crate) fulls: u128,
    /// Members stored in bitmap or full containers.
    pub(crate) bitmap_or_full_members: u128,
}

impl ChunkCensus {
    /// Record one closed chunk of `members` members (1..=2^16).
    pub(crate) fn close(&mut self, members: u128) {
        self.chunks += 1;
        match chunk_kind(members) {
            ChunkKind::Array => self.array_members += members,
            ChunkKind::Bitmap => {
                self.bitmaps += 1;
                self.bitmap_or_full_members += members;
            }
            ChunkKind::Full => {
                self.fulls += 1;
                self.bitmap_or_full_members += members;
            }
        }
    }
}

/// Target sizes that the chunked storage price depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChunkShape {
    /// `size_of::<Shared<Container>>()`: one directory pointer.
    pub(crate) pointer: u128,
    /// `size_of::<Container>()` plus two `usize` reference counts.
    pub(crate) node: u128,
}

/// Chunked storage bytes: the high-key box, the pointer directory, one
/// shared node per chunk, array lows (2 bytes each) and bitmap payloads.
#[must_use]
pub(crate) const fn chunked_storage_bytes(
    census: ChunkCensus,
    shape: ChunkShape,
    max_alloc: u128,
) -> Option<u128> {
    let Some(keys) = array_bytes(census.chunks, CHUNK_KEY_BYTES, max_alloc) else {
        return None;
    };
    let Some(pointers) = array_bytes(census.chunks, shape.pointer, max_alloc) else {
        return None;
    };
    let Some(nodes) = census.chunks.checked_mul(shape.node) else {
        return None;
    };
    let Some(lows) = array_bytes(census.array_members, 2, max_alloc) else {
        return None;
    };
    let Some(bitmaps) = census.bitmaps.checked_mul(BITMAP_BYTES) else {
        return None;
    };
    let Some(total) = add_bytes(keys, pointers, max_alloc) else {
        return None;
    };
    let Some(total) = add_bytes(total, nodes, max_alloc) else {
        return None;
    };
    let Some(total) = add_bytes(total, lows, max_alloc) else {
        return None;
    };
    add_bytes(total, bitmaps, max_alloc)
}

/// Chunked rank-directory bytes: one `u64` base rank per chunk, and per
/// bitmap container `[u16; 128]` prefixes plus one `u32` chunk slot.
///
/// `None` beyond `max_alloc`, and also beyond [`MAX_RANKED_CHUNKS`] chunks,
/// whose slots a `u32` cannot index.
#[must_use]
pub(crate) const fn chunked_rank_bytes(census: ChunkCensus, max_alloc: u128) -> Option<u128> {
    if census.chunks > MAX_RANKED_CHUNKS {
        return None;
    }
    chunked_directory_bytes(census, max_alloc)
}

/// Chunked rank-directory bytes without the `u32` slot guard: the size the
/// directory would have. With `max_alloc = u128::MAX` this is the wide size
/// that a rejected candidate reports.
#[must_use]
pub(crate) const fn chunked_directory_bytes(census: ChunkCensus, max_alloc: u128) -> Option<u128> {
    let Some(bases) = array_bytes(census.chunks, CHUNK_BASE_RANK_BYTES, max_alloc) else {
        return None;
    };
    let Some(bitmaps) = array_bytes(census.bitmaps, BITMAP_RANK_BYTES, max_alloc) else {
        return None;
    };
    add_bytes(bases, bitmaps, max_alloc)
}

/// Ranked layout candidates, in their deterministic tie order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Candidate {
    /// Sorted codes; the array index is the rank.
    Sorted,
    /// Dense window with 512-bit superblock prefix counts.
    Dense,
    /// Chunked containers with a base-rank directory.
    Chunked,
}

/// Prices that `auto()` compares. `None` marks an ineligible candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Prices {
    /// Distinct keys.
    pub(crate) distinct: u128,
    /// Hypothetical sorted total, also when sorted is ineligible.
    pub(crate) sorted_total: u128,
    /// Sorted total when eligible.
    pub(crate) sorted: Option<u128>,
    /// Dense total (storage plus rank) when eligible.
    pub(crate) dense: Option<u128>,
    /// Chunked total (storage plus rank) when eligible.
    pub(crate) chunked: Option<u128>,
    /// Payload bytes of the values stored beside the ranks.
    pub(crate) payload: u128,
    /// Members that the chunked layout stores in bitmap or full containers.
    pub(crate) bitmap_or_full_members: u128,
}

/// `factor * value`, saturating: a saturated price loses every comparison.
const fn times(factor: u128, value: u128) -> u128 {
    value.saturating_mul(factor)
}

/// Eligibility-first automatic choice (design 03 section 4.1, provisional
/// constants pending T33 calibration). Returns `None` when no candidate is
/// eligible.
///
/// 1. Dense, if eligible and its total is no greater than the hypothetical
///    sorted total, or if `distinct >= 32` and
///    `4 * dense <= 5 * sorted + payload`.
/// 2. Chunked, if eligible and sorted is ineligible, or if
///    `4 * chunked <= 3 * sorted` and `2 * bitmap_or_full_members >= distinct`.
/// 3. Sorted, if eligible.
/// 4. Otherwise the cheapest eligible candidate; ties follow [`Candidate`]
///    order (sorted, dense, chunked).
///
/// An empty key set always selects sorted, which then stores nothing.
#[must_use]
pub(crate) const fn choose_auto(prices: Prices) -> Option<Candidate> {
    if prices.distinct == 0 && prices.sorted.is_some() {
        return Some(Candidate::Sorted);
    }
    let sorted = prices.sorted_total;
    if let Some(dense) = prices.dense
        && (dense <= sorted
            || (prices.distinct >= 32
                && times(4, dense) <= times(5, sorted).saturating_add(prices.payload)))
    {
        return Some(Candidate::Dense);
    }
    if let Some(chunked) = prices.chunked
        && (prices.sorted.is_none()
            || (times(4, chunked) <= times(3, sorted)
                && times(2, prices.bitmap_or_full_members) >= prices.distinct))
    {
        return Some(Candidate::Chunked);
    }
    if prices.sorted.is_some() {
        return Some(Candidate::Sorted);
    }
    // Sorted is ineligible here, so step 2 already took an eligible chunked
    // layout; only dense can remain.
    match prices.dense {
        Some(_) => Some(Candidate::Dense),
        None => None,
    }
}

/// Least of the present totals, for the `BudgetExceeded` diagnostic. The
/// caller passes only the candidates that the total budget alone rejects,
/// so the result exceeds that budget and a budget of the result admits it.
#[must_use]
pub(crate) const fn least(a: u128, b: Option<u128>, c: Option<u128>) -> u128 {
    let mut least = a;
    if let Some(b) = b
        && b < least
    {
        least = b;
    }
    if let Some(c) = c
        && c < least
    {
        least = c;
    }
    least
}

/// Rank of bit `bit` (0..64) inside a dense window: `prefix` members before
/// the superblock, `before` members in earlier words of the superblock, and
/// the members of `word` below `bit`.
#[must_use]
pub(crate) const fn dense_local_rank(prefix: u64, before: u64, word: u64, bit: u32) -> u64 {
    let below = if bit == 0 {
        0
    } else {
        (word & (u64::MAX >> (64 - bit))).count_ones() as u64
    };
    prefix + before + below
}

/// Superblock index and the first word of that superblock for word `index`.
#[must_use]
pub(crate) const fn superblock_of(index: usize) -> (usize, usize) {
    let superblock = index / SUPERBLOCK_WORDS;
    (superblock, superblock * SUPERBLOCK_WORDS)
}
