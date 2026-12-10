//! Immutable blocked Bloom filters with symmetric, distinct bit probes.
#![forbid(unsafe_code)]

use alloc::{boxed::Box, vec::Vec};
use core::{alloc::Layout, borrow::Borrow, fmt, hash::Hash, marker::PhantomData, mem::size_of};

use frost_core::{
    __private::{rejected, sealed},
    Rejected, SnapshotValue,
    read::{MayContain, check_batch_len},
};

use crate::{
    FilterError, FilterPolicy,
    hash::{SipKey, hash_key_64_with_key, mix64},
};

const BLOCK_BITS: u32 = 512;
const WORD_BITS: usize = u64::BITS as usize;
const BLOCK_STREAM: u64 = 0x424c_4f4f_4d42_4c4b;
const PROBE_STREAM: u64 = 0x424c_4f4f_4d42_4954;
const STREAM_STEP: u64 = 0x9e37_79b9_7f4a_7c15;
const DIGEST_SPACE: f64 = 18_446_744_073_709_551_616.0;

/// Maximum probe count handled by the 2-register `u64` SWAR tracker (`8` prior
/// `u16` lanes before the 9th probe; covers `bits_per_key <= 13`, including
/// `10 b/k -> k = 7` and `12 b/k -> k = 8`).
const SWAR_MAX_PROBES: u32 = 9;
const SWAR_SENTINEL_ALL: u64 = 0x7fff_7fff_7fff_7fff;
const SWAR_LANE_MASK: u64 = 0xffff;
const SWAR_BROADCAST_ONE: u64 = 0x0001_0001_0001_0001;
const SWAR_HIGH_BITS: u64 = 0x8000_8000_8000_8000;

/// Compile-time 32-bit Lemire rejection thresholds `(-limit) % limit` for
/// `limit in 0..=512` (`513` entries so `limit == 512` indexes `512` in-bounds).
const FLOYD_THRESHOLDS_U32: [u32; 513] = {
    let mut table = [0_u32; 513];
    let mut limit = 1_usize;
    while limit <= 512 {
        #[allow(clippy::cast_possible_truncation)]
        let l = limit as u32;
        table[limit] = l.wrapping_neg() % l;
        limit += 1;
    }
    table
};

#[repr(align(64))]
#[derive(Clone, Copy)]
struct Block([u64; 8]);

impl Block {
    const EMPTY: Self = Self([0; 8]);

    #[inline]
    fn contains(&self, bit: usize) -> bool {
        self.0[bit / WORD_BITS] & (1 << (bit % WORD_BITS)) != 0
    }

    #[inline]
    fn insert(&mut self, bit: usize) {
        self.0[bit / WORD_BITS] |= 1 << (bit % WORD_BITS);
    }

    fn occupied(&self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }
}

/// Validated size or false-positive target for a [`FrozenBlockedBloom`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockedBloomConfig(Budget);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Budget {
    Bits(u32),
    TargetFpr(f64),
}

impl BlockedBloomConfig {
    /// Use a fixed number of bits per distinct build key, rounded up in blocks.
    ///
    /// # Errors
    ///
    /// Returns [`FilterError::InvalidBitsPerKey`] when `bits` is zero.
    pub const fn bits_per_key(bits: u32) -> Result<Self, FilterError> {
        if bits == 0 {
            return Err(FilterError::InvalidBitsPerKey);
        }
        Ok(Self(Budget::Bits(bits)))
    }

    /// Use the first budget in the doubling sequence 1, 2, 4, … whose completed
    /// layout meets the modeled false-positive bound.
    ///
    /// Doubling stops once the probe count saturates a 512-bit block
    /// (`bits = 1024`), where further doubling cannot lower the per-block
    /// probability; an unmet target then fails with
    /// [`FilterError::TargetFprUnattainable`].
    ///
    /// # Errors
    ///
    /// Returns [`FilterError::InvalidTargetFpr`] unless the target is strictly
    /// between zero and one. A valid target can still fail at build time.
    pub const fn target_fpr(probability: f64) -> Result<Self, FilterError> {
        if !(0.0 < probability && probability < 1.0) {
            return Err(FilterError::InvalidTargetFpr);
        }
        Ok(Self(Budget::TargetFpr(probability)))
    }
}

/// Frozen approximate membership filter with 64-byte aligned, 512-bit blocks.
///
/// All distinct build keys probe positive. Unequal keys with the same hash
/// share a filter outcome, and each still contributes to [`Self::exact_len`].
/// Probe a borrowed key directly with [`MayContain::may_contain`].
///
/// # Security
///
/// The false-positive bound models uniform independent digests and queries
/// independent of the filter seed. Use a secret per-deployment seed for
/// untrusted inputs. Confirm positives in an exact store before authorizing
/// any untrusted input.
///
/// # Examples
///
/// ```
/// use frost_core::read::MayContain;
/// use frost_filter::{BlockedBloomConfig, FrozenBlockedBloom};
///
/// let config = BlockedBloomConfig::bits_per_key(10)?;
/// let filter = FrozenBlockedBloom::try_from_keys(vec![String::from("alice")], config)?;
/// assert!(filter.may_contain("alice"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::SetContains;
/// use frost_filter::FrozenBlockedBloom;
/// fn needs_exact<T: SetContains<u64>>() {}
/// needs_exact::<FrozenBlockedBloom<u64>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::BatchContains;
/// use frost_filter::FrozenBlockedBloom;
/// fn needs_exact<T: BatchContains<u64>>() {}
/// needs_exact::<FrozenBlockedBloom<u64>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::SetGet;
/// use frost_filter::FrozenBlockedBloom;
/// fn needs_exact<T: SetGet<u64>>() {}
/// needs_exact::<FrozenBlockedBloom<u64>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::ValueRef;
/// use frost_filter::FrozenBlockedBloom;
/// fn needs_exact<T: ValueRef<u64>>() {}
/// needs_exact::<FrozenBlockedBloom<u64>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::profile::FrozenSetEngine;
/// use frost_filter::FrozenBlockedBloom;
/// fn needs_exact<T: FrozenSetEngine>() {}
/// needs_exact::<FrozenBlockedBloom<u64>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::profile::FrozenMapEngine;
/// use frost_filter::FrozenBlockedBloom;
/// fn needs_exact<T: FrozenMapEngine>() {}
/// needs_exact::<FrozenBlockedBloom<u64>>();
/// ```
pub struct FrozenBlockedBloom<K> {
    blocks: Box<[Block]>,
    sip_key: SipKey,
    block_threshold: u64,
    exact_len: usize,
    probes: u32,
    bound: f64,
    key: PhantomData<K>,
}

impl<K> fmt::Debug for FrozenBlockedBloom<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrozenBlockedBloom")
            .field("blocks", &self.blocks.len())
            .field("exact_len", &self.exact_len)
            .field("probes", &self.probes)
            .field("bound", &self.bound)
            .finish_non_exhaustive()
    }
}

impl<K> FrozenBlockedBloom<K> {
    /// Number of distinct build keys under `Eq`.
    #[must_use]
    pub const fn exact_len(&self) -> usize {
        self.exact_len
    }

    /// Modeled upper false-positive probability, including digest collisions.
    #[must_use]
    pub const fn false_positive_bound(&self) -> f64 {
        self.bound
    }

    /// Number of 512-bit blocks allocated for the filter.
    #[must_use]
    pub const fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Number of distinct bits probed in a selected block, or zero if empty.
    #[must_use]
    pub const fn probe_count(&self) -> u32 {
        self.probes
    }

    /// Bytes retained: the inline handle plus its block allocation.
    #[must_use]
    pub const fn retained_bytes(&self) -> usize {
        size_of::<Self>() + self.blocks.len() * size_of::<Block>()
    }

    /// Retained bits per distinct key, or zero for an empty filter.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // This ratio is a floating-point metric.
    pub fn bits_per_key(&self) -> f64 {
        if self.exact_len == 0 {
            return 0.0;
        }
        self.retained_bytes() as f64 * 8.0 / self.exact_len as f64
    }
}

impl<K: Eq + Hash> FrozenBlockedBloom<K> {
    /// Builds with the default policy and consumes the keys on success.
    ///
    /// Distinct keys are counted by `Eq` within each equal-digest group, so a
    /// degenerate or constant `Hash` implementation incurs `O(n^2)` equality
    /// comparisons regardless of the filter seed.
    ///
    /// # Errors
    ///
    /// Returns the original vector on capacity failure or an unattainable target.
    pub fn try_from_keys(
        keys: Vec<K>,
        config: BlockedBloomConfig,
    ) -> Result<Self, Rejected<Vec<K>, FilterError>> {
        Self::try_from_keys_with_policy(keys, config, FilterPolicy::default())
    }

    /// Builds with the policy's seed. Blocked Bloom construction uses one seed.
    ///
    /// Distinct keys are counted by `Eq` within each equal-digest group, so a
    /// degenerate or constant `Hash` implementation incurs `O(n^2)` equality
    /// comparisons regardless of the filter seed.
    ///
    /// # Errors
    ///
    /// Returns the original vector on capacity failure or an unattainable target.
    pub fn try_from_keys_with_policy(
        keys: Vec<K>,
        config: BlockedBloomConfig,
        policy: FilterPolicy,
    ) -> Result<Self, Rejected<Vec<K>, FilterError>> {
        Self::build(&keys, config.0, policy.seed()).map_err(|error| rejected(keys, error))
    }

    fn build(keys: &[K], budget: Budget, seed: u64) -> Result<Self, FilterError> {
        let sip_key = SipKey::new(seed);
        if keys.is_empty() {
            return Ok(Self {
                blocks: Box::default(),
                sip_key,
                block_threshold: 0,
                exact_len: 0,
                probes: 0,
                bound: 0.0,
                key: PhantomData,
            });
        }

        let (digests, exact_len) = distinct_digests(keys, &sip_key)?;
        let collision = collision_allowance(digests.len());
        let build = |bits| build_layout(&digests, exact_len, bits, collision);
        let layout = match budget {
            Budget::Bits(bits) => build(bits)?,
            Budget::TargetFpr(target) => {
                if target <= collision {
                    return Err(FilterError::TargetFprUnattainable);
                }

                let mut bits = 1_u32;
                loop {
                    let candidate = build(bits)?;
                    if candidate.bound <= target {
                        break candidate;
                    }
                    if candidate.probes == BLOCK_BITS {
                        return Err(FilterError::TargetFprUnattainable);
                    }
                    // This candidate drops before the next allocation.
                    bits = bits
                        .checked_mul(2)
                        .ok_or(FilterError::TargetFprUnattainable)?;
                }
            }
        };

        Ok(Self {
            blocks: layout.blocks,
            sip_key,
            block_threshold: layout.threshold,
            exact_len,
            probes: layout.probes,
            bound: layout.bound,
            key: PhantomData,
        })
    }
}

impl<K: Borrow<Q>, Q: Hash + ?Sized> MayContain<Q> for FrozenBlockedBloom<K> {
    #[inline]
    fn may_contain(&self, query: &Q) -> bool {
        let count = self.blocks.len();
        if count == 0 {
            return false;
        }
        let digest = hash_key_64_with_key(&self.sip_key, query);
        let block = &self.blocks[block_index_fast(digest, count, self.block_threshold)];
        block_contains_probes(block, digest, self.probes)
    }

    #[track_caller]
    fn may_contain_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        check_batch_len("may_contain_ref_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let blocks = &*self.blocks;
        let count = blocks.len();
        if count == 0 {
            out.fill(false);
            return;
        }
        let sip_key = &self.sip_key;
        let threshold = self.block_threshold;
        let probes = self.probes;

        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for (&[q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let d0 = hash_key_64_with_key(sip_key, q0);
            let d1 = hash_key_64_with_key(sip_key, q1);
            let d2 = hash_key_64_with_key(sip_key, q2);
            let d3 = hash_key_64_with_key(sip_key, q3);

            let b0 = block_index_fast(d0, count, threshold);
            let b1 = block_index_fast(d1, count, threshold);
            let b2 = block_index_fast(d2, count, threshold);
            let b3 = block_index_fast(d3, count, threshold);

            out_chunk[0] = block_contains_probes(&blocks[b0], d0, probes);
            out_chunk[1] = block_contains_probes(&blocks[b1], d1, probes);
            out_chunk[2] = block_contains_probes(&blocks[b2], d2, probes);
            out_chunk[3] = block_contains_probes(&blocks[b3], d3, probes);
        }
        for (slot, &q) in o_rem.iter_mut().zip(q_rem) {
            let d = hash_key_64_with_key(sip_key, q);
            let b = block_index_fast(d, count, threshold);
            *slot = block_contains_probes(&blocks[b], d, probes);
        }
    }

    #[track_caller]
    fn may_contain_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        check_batch_len("may_contain_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let blocks = &*self.blocks;
        let count = blocks.len();
        if count == 0 {
            out.fill(false);
            return;
        }
        let sip_key = &self.sip_key;
        let threshold = self.block_threshold;
        let probes = self.probes;

        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for ([q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let d0 = hash_key_64_with_key(sip_key, q0);
            let d1 = hash_key_64_with_key(sip_key, q1);
            let d2 = hash_key_64_with_key(sip_key, q2);
            let d3 = hash_key_64_with_key(sip_key, q3);

            let b0 = block_index_fast(d0, count, threshold);
            let b1 = block_index_fast(d1, count, threshold);
            let b2 = block_index_fast(d2, count, threshold);
            let b3 = block_index_fast(d3, count, threshold);

            out_chunk[0] = block_contains_probes(&blocks[b0], d0, probes);
            out_chunk[1] = block_contains_probes(&blocks[b1], d1, probes);
            out_chunk[2] = block_contains_probes(&blocks[b2], d2, probes);
            out_chunk[3] = block_contains_probes(&blocks[b3], d3, probes);
        }
        for (slot, q) in o_rem.iter_mut().zip(q_rem) {
            let d = hash_key_64_with_key(sip_key, q);
            let b = block_index_fast(d, count, threshold);
            *slot = block_contains_probes(&blocks[b], d, probes);
        }
    }

    fn false_positive_bound(&self) -> f64 {
        self.bound
    }

    fn exact_len(&self) -> usize {
        self.exact_len
    }
}

impl<K> sealed::SnapshotValue for FrozenBlockedBloom<K> {}
impl<K> SnapshotValue for FrozenBlockedBloom<K> {}

fn distinct_digests<K: Eq + Hash>(
    keys: &[K],
    sip_key: &SipKey,
) -> Result<(Vec<u64>, usize), FilterError> {
    let mut rows = Vec::new();
    rows.try_reserve_exact(keys.len())
        .map_err(|_| FilterError::CapacityExceeded)?;
    rows.extend(
        keys.iter()
            .enumerate()
            .map(|(index, key)| (hash_key_64_with_key(sip_key, key), index)),
    );
    rows.sort_unstable();

    let mut digests = Vec::new();
    digests
        .try_reserve_exact(rows.len())
        .map_err(|_| FilterError::CapacityExceeded)?;
    let mut count = 0;
    for group in rows.chunk_by(|left, right| left.0 == right.0) {
        // Equivalent keys have equal digests. Only compare within this group,
        // with every key still in the original vector.
        for (offset, &(_, index)) in group.iter().enumerate() {
            if !group[..offset]
                .iter()
                .any(|&(_, prev)| keys[prev] == keys[index])
            {
                count += 1;
            }
        }
        digests.push(group[0].0);
    }
    Ok((digests, count))
}

fn layout_blocks(exact_len: usize, bits: u32) -> Result<usize, FilterError> {
    // Widen the multiplication so rounding never rejects a layout that fits.
    let count =
        usize::try_from((exact_len as u128 * u128::from(bits)).div_ceil(u128::from(BLOCK_BITS)))
            .map_err(|_| FilterError::CapacityExceeded)?;
    Layout::array::<Block>(count).map_err(|_| FilterError::CapacityExceeded)?;
    Ok(count)
}

fn probes_for(bits: u32) -> u32 {
    let rounded = (u64::from(bits) * 693_147_181 + 500_000_000) / 1_000_000_000;
    u32::try_from(rounded.clamp(1, u64::from(BLOCK_BITS))).expect("probe count fits in a block")
}

const fn compute_block_threshold(count: usize) -> u64 {
    if count <= 1 {
        0
    } else {
        let limit = count as u64;
        limit.wrapping_neg() % limit
    }
}

struct BuiltLayout {
    blocks: Box<[Block]>,
    threshold: u64,
    probes: u32,
    bound: f64,
}

fn build_layout(
    digests: &[u64],
    exact_len: usize,
    bits: u32,
    collision: f64,
) -> Result<BuiltLayout, FilterError> {
    let count = layout_blocks(exact_len, bits)?;
    let threshold = compute_block_threshold(count);
    let probes = probes_for(bits);
    let mut blocks = Vec::new();
    blocks
        .try_reserve_exact(count)
        .map_err(|_| FilterError::CapacityExceeded)?;
    blocks.resize(count, Block::EMPTY);
    for &digest in digests {
        let block = &mut blocks[block_index_fast(digest, count, threshold)];
        insert_probes_into_block(block, digest, probes);
    }
    let bound = modeled_bound(&blocks, probes, collision);
    Ok(BuiltLayout {
        blocks: blocks.into_boxed_slice(),
        threshold,
        probes,
        bound,
    })
}

#[inline]
#[allow(clippy::cast_possible_truncation)] // Upper 64 bits are strictly below count.
fn block_index_fast(digest: u64, count: usize, threshold: u64) -> usize {
    if count <= 1 {
        return 0;
    }
    let limit = u128::from(count as u64);
    let mut state = digest ^ BLOCK_STREAM;
    loop {
        let random = mix64(state);
        state = state.wrapping_add(STREAM_STEP);
        let product = u128::from(random) * limit;
        if (product as u64) >= threshold {
            return (product >> 64) as usize;
        }
    }
}

/// Dual-32-bit unbiased Lemire stream drawing two 32-bit samples per `mix64`.
struct FloydRng {
    state: u64,
    spare: u32,
    has_spare: bool,
}

impl FloydRng {
    #[inline]
    const fn new(digest: u64) -> Self {
        Self {
            state: digest ^ PROBE_STREAM,
            spare: 0,
            has_spare: false,
        }
    }

    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn next_u32(&mut self) -> u32 {
        if self.has_spare {
            self.has_spare = false;
            self.spare
        } else {
            let rnd = mix64(self.state);
            self.state = self.state.wrapping_add(STREAM_STEP);
            self.spare = (rnd >> 32) as u32;
            self.has_spare = true;
            rnd as u32
        }
    }

    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn draw_below_u32(&mut self, limit: u32) -> usize {
        let threshold = FLOYD_THRESHOLDS_U32[limit as usize];
        loop {
            let r32 = self.next_u32();
            let product = u64::from(r32) * u64::from(limit);
            if (product as u32) >= threshold {
                return (product >> 32) as usize;
            }
        }
    }
}

/// Exact borrow-free 4-lane `u16` SWAR membership check for `cand < 512`.
///
/// Unused lanes hold `0x7fff` (`!= cand < 512`), so `(lane ^ cand)` always has
/// bit 15 clear (`0..=0x7fff`) and `wrapping_sub(0x0001_0001_0001_0001)` sets
/// bit 15 in the lowest matching lane without false borrows from lower lanes.
#[inline]
const fn swar_has_lane(seen: u64, cand: usize) -> bool {
    let d = seen ^ ((cand as u64) * SWAR_BROADCAST_ONE);
    (d.wrapping_sub(SWAR_BROADCAST_ONE) & !d & SWAR_HIGH_BITS) != 0
}

#[inline]
fn swar_set_lane(seen0: &mut u64, seen1: &mut u64, step: usize, bit: usize) {
    if step < 4 {
        let shift = step * 16;
        *seen0 = (*seen0 & !(SWAR_LANE_MASK << shift)) | ((bit as u64) << shift);
    } else if step < 8 {
        let shift = (step - 4) * 16;
        *seen1 = (*seen1 & !(SWAR_LANE_MASK << shift)) | ((bit as u64) << shift);
    }
}

#[inline]
fn block_contains_probes(block: &Block, digest: u64, probes: u32) -> bool {
    if probes <= SWAR_MAX_PROBES {
        let mut rng = FloydRng::new(digest);
        let start_end = BLOCK_BITS - probes;

        // Probe 0: empty seen set, ~50% of negative queries exit here.
        let bit0 = rng.draw_below_u32(start_end + 1);
        if !block.contains(bit0) {
            return false;
        }
        if probes == 1 {
            return true;
        }

        // Probe 1: scalar comparison against bit0, ~75% of negatives exit by here.
        let end1 = start_end + 1;
        let cand1 = rng.draw_below_u32(end1 + 1);
        let bit1 = if cand1 == bit0 { end1 as usize } else { cand1 };
        if !block.contains(bit1) {
            return false;
        }
        if probes == 2 {
            return true;
        }

        // Probes 2..probes: pure 2-register u64 SWAR tracker (0 stack spills).
        let mut seen0 = (SWAR_SENTINEL_ALL & !0xffff_ffff) | (bit0 as u64) | ((bit1 as u64) << 16);
        let mut seen1 = SWAR_SENTINEL_ALL;
        let mut step = 2_usize;
        let mut end = start_end + 2;
        while end < BLOCK_BITS {
            let cand = rng.draw_below_u32(end + 1);
            let dup = swar_has_lane(seen0, cand) || (step > 4 && swar_has_lane(seen1, cand));
            let bit = if dup { end as usize } else { cand };
            if !block.contains(bit) {
                return false;
            }
            swar_set_lane(&mut seen0, &mut seen1, step, bit);
            step += 1;
            end += 1;
        }
        true
    } else {
        block_contains_probes_fallback(block, digest, probes)
    }
}

#[cold]
fn block_contains_probes_fallback(block: &Block, digest: u64, probes: u32) -> bool {
    let mut rng = FloydRng::new(digest);
    let mut selected = Block::EMPTY;
    for end in (BLOCK_BITS - probes)..BLOCK_BITS {
        let candidate = rng.draw_below_u32(end + 1);
        let bit = if selected.contains(candidate) {
            end as usize
        } else {
            candidate
        };
        if !block.contains(bit) {
            return false;
        }
        selected.insert(bit);
    }
    true
}

#[inline]
fn insert_probes_into_block(block: &mut Block, digest: u64, probes: u32) {
    if probes <= SWAR_MAX_PROBES {
        let mut rng = FloydRng::new(digest);
        let start_end = BLOCK_BITS - probes;

        let bit0 = rng.draw_below_u32(start_end + 1);
        block.insert(bit0);
        if probes == 1 {
            return;
        }

        let end1 = start_end + 1;
        let cand1 = rng.draw_below_u32(end1 + 1);
        let bit1 = if cand1 == bit0 { end1 as usize } else { cand1 };
        block.insert(bit1);
        if probes == 2 {
            return;
        }

        let mut seen0 = (SWAR_SENTINEL_ALL & !0xffff_ffff) | (bit0 as u64) | ((bit1 as u64) << 16);
        let mut seen1 = SWAR_SENTINEL_ALL;
        let mut step = 2_usize;
        let mut end = start_end + 2;
        while end < BLOCK_BITS {
            let cand = rng.draw_below_u32(end + 1);
            let dup = swar_has_lane(seen0, cand) || (step > 4 && swar_has_lane(seen1, cand));
            let bit = if dup { end as usize } else { cand };
            block.insert(bit);
            swar_set_lane(&mut seen0, &mut seen1, step, bit);
            step += 1;
            end += 1;
        }
    } else {
        insert_probes_into_block_fallback(block, digest, probes);
    }
}

#[cold]
fn insert_probes_into_block_fallback(block: &mut Block, digest: u64, probes: u32) {
    let mut rng = FloydRng::new(digest);
    let mut selected = Block::EMPTY;
    for end in (BLOCK_BITS - probes)..BLOCK_BITS {
        let candidate = rng.draw_below_u32(end + 1);
        let bit = if selected.contains(candidate) {
            end as usize
        } else {
            candidate
        };
        selected.insert(bit);
        block.insert(bit);
    }
}

#[allow(clippy::cast_precision_loss)] // Exact up to 2^53 and rounded up above it.
fn collision_allowance(digests: usize) -> f64 {
    let count = digests as f64;
    if digests as u128 <= 1_u128 << 53 {
        count / DIGEST_SPACE
    } else {
        count.next_up() / DIGEST_SPACE
    }
}

#[allow(clippy::cast_precision_loss)] // Round the block count down in the divisor.
fn modeled_bound(blocks: &[Block], probes: u32, collision: f64) -> f64 {
    let mut sum = 0.0_f64;
    for block in blocks {
        let occupied = block.occupied();
        if occupied >= probes {
            let mut probability = 1.0_f64;
            for offset in 0..probes {
                let ratio = f64::from(occupied - offset) / f64::from(BLOCK_BITS - offset);
                probability = (probability * ratio.next_up()).next_up();
            }
            sum = (sum + probability).next_up();
        }
    }
    // The ratio above equals C(occupied, probes) / C(512, probes).
    let mean = (sum / (blocks.len() as f64).next_down()).next_up();
    (mean + collision).next_up().min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exact algebraic inverse of `SplitMix64` (`mix64(unmix64(y)) == y`),
    /// used to deterministically trigger Lemire rejection-retry loop backedges.
    const fn unmix64(mut y: u64) -> u64 {
        y ^= y >> 31;
        y ^= y >> 62;
        y = y.wrapping_mul(0x3196_42b2_d24d_8ec3);
        y ^= y >> 27;
        y ^= y >> 54;
        y = y.wrapping_mul(0x96de_1b17_3f11_9089);
        y ^= y >> 30;
        y ^= y >> 60;
        y.wrapping_sub(0x9e37_79b9_7f4a_7c15)
    }

    #[test]
    fn block_layout_is_cache_line_sized_and_aligned() {
        assert_eq!(size_of::<Block>(), 64);
        assert_eq!(core::mem::align_of::<Block>(), 64);
        assert_eq!(layout_blocks(1, 512), Ok(1));
        assert_eq!(layout_blocks(1, 513), Ok(2));
        assert_eq!(
            layout_blocks(usize::MAX, u32::MAX),
            Err(FilterError::CapacityExceeded)
        );
        assert_eq!(probes_for(u32::MAX), BLOCK_BITS);
        assert_eq!(FLOYD_THRESHOLDS_U32[512], 0);
        assert_eq!(FLOYD_THRESHOLDS_U32[506], 506_u32.wrapping_neg() % 506);
    }

    #[test]
    fn probe_sequence_is_distinct_and_stays_in_its_block() {
        for digest in [0, 1, 2, u64::MAX / 2, u64::MAX] {
            for count in [1, 2, 3, 5, 7, 8, 9, 10, 511, BLOCK_BITS] {
                let mut fast_block = Block::EMPTY;
                insert_probes_into_block(&mut fast_block, digest, count);
                assert_eq!(fast_block.occupied(), count);
                assert!(block_contains_probes(&fast_block, digest, count));

                // Verify SWAR (count <= 9) and fallback (count > 9) produce the
                // exact same subset of bits as the reference bitmap tracker.
                let mut ref_block = Block::EMPTY;
                insert_probes_into_block_fallback(&mut ref_block, digest, count);
                assert_eq!(fast_block.0, ref_block.0);
                assert!(block_contains_probes_fallback(&ref_block, digest, count));

                // Clearing any single chosen bit must make both query paths return false.
                for bit in 0..(BLOCK_BITS as usize) {
                    if fast_block.contains(bit) {
                        let mut missing_one = fast_block;
                        missing_one.0[bit / WORD_BITS] &= !(1_u64 << (bit % WORD_BITS));
                        assert!(!block_contains_probes(&missing_one, digest, count));
                        assert!(!block_contains_probes_fallback(&missing_one, digest, count));
                    }
                }
            }
        }
    }

    #[test]
    fn modeled_bound_averages_block_occupancy_and_accounts_for_collisions() {
        let mut blocks = [Block::EMPTY, Block::EMPTY];
        for bit in 0..10 {
            blocks[0].insert(bit);
        }
        // First block has 10 choose 2 occupied subsets. Second has none.
        let expected = 45.0 / (512.0 * 511.0);
        let collision = collision_allowance(2);
        let bound = modeled_bound(&blocks, 2, collision);
        assert!((expected + collision..=expected + collision + 1e-15).contains(&bound));

        let full = Block([u64::MAX; 8]);
        assert!((modeled_bound(&[full], 512, collision) - 1.0).abs() < f64::EPSILON);
    }

    #[allow(clippy::cast_possible_truncation)]
    fn assert_lemire_exact_threshold_boundaries() {
        // u64 threshold boundary: count = 5 -> threshold = (-5_u64) % 5 = 1.
        // Verify product_lo == threshold (1) is accepted (exact >= boundary),
        // and product_lo > threshold (4) is accepted.
        let thresh5 = compute_block_threshold(5);
        assert_eq!(thresh5, 1);
        let eq_r = 0xcccc_cccc_cccc_cccd_u64;
        assert_eq!((u128::from(eq_r) * 5_u128) as u64, thresh5);
        assert_eq!((u128::from(eq_r) * 5_u128) >> 64, 4);
        assert_eq!(
            block_index_fast(unmix64(eq_r) ^ BLOCK_STREAM, 5, thresh5),
            4
        );
        let direct_r = 0x3333_3333_3333_3334_u64;
        assert_eq!(((u128::from(direct_r) * 5_u128) as u64), 4);
        let direct_digest = unmix64(direct_r) ^ BLOCK_STREAM;
        assert_eq!(block_index_fast(direct_digest, 5, thresh5), 1);

        // u32 threshold boundary: limit = 3 -> threshold = (-3_u32) % 3 = 1.
        // low32 = 0 -> product_lo = 0 == threshold - 1 (rejected);
        // high32 = 0xaaaa_aaab -> product_lo = 1 == threshold (accepted -> upper word 2, consuming 1 word);
        // high32 = 0x5555_5556 -> product_lo = 2 > threshold (accepted -> upper word 1).
        let eq_word = 0xaaaa_aaab_u64 << 32;
        let eq_hi = eq_word >> 32;
        assert_eq!((eq_hi * 3) as u32, FLOYD_THRESHOLDS_U32[3]);
        assert_eq!((eq_hi * 3) >> 32, 2);
        let mut eq_rng = FloydRng::new(unmix64(eq_word) ^ PROBE_STREAM);
        assert_eq!(eq_rng.draw_below_u32(3), 2);
        assert!(!eq_rng.has_spare);
        assert_eq!(eq_rng.state, unmix64(eq_word).wrapping_add(STREAM_STEP));

        let boundary_word = 0x5555_5556_u64 << 32;
        let boundary_hi = boundary_word >> 32;
        assert_eq!((boundary_hi * 3) as u32, 2);
        let mut boundary_rng = FloydRng::new(unmix64(boundary_word) ^ PROBE_STREAM);
        assert_eq!(boundary_rng.draw_below_u32(3), 1);
        assert!(!boundary_rng.has_spare);
        assert_eq!(
            boundary_rng.state,
            unmix64(boundary_word).wrapping_add(STREAM_STEP)
        );
    }

    #[test]
    #[allow(clippy::cast_possible_truncation)]
    fn lemire_rejection_retry_seams_and_swar_collision_lanes_are_exact() {
        let zero_preimage = unmix64(0);
        assert_eq!(mix64(zero_preimage), 0);

        // 1. Force `block_index_fast` through its `product < threshold` retry backedge:
        // count = 3 -> threshold = (-3_u64) % 3 = 1 > 0, while first `mix64` outputs 0
        // (rejected because product_lo = 0 < 1). The accepted value MUST come from the
        // second stream word `mix64(zero_preimage + STREAM_STEP)`, NOT the rejected 0.
        let thresh3 = compute_block_threshold(3);
        assert_eq!(thresh3, 1);
        let blk_digest = zero_preimage ^ BLOCK_STREAM;
        let second_blk_word = mix64(zero_preimage.wrapping_add(STREAM_STEP));
        let second_blk_prod = u128::from(second_blk_word) * 3_u128;
        assert!(
            (second_blk_prod as u64) >= thresh3,
            "second stream word must satisfy threshold"
        );
        let expected_blk = (second_blk_prod >> 64) as usize;
        assert_ne!(
            expected_blk, 0,
            "accepted second-draw block index must distinguish rejection from naive 0"
        );
        assert_eq!(block_index_fast(blk_digest, 3, thresh3), expected_blk);
        assert_eq!(block_index_fast(blk_digest, 1, 0), 0);

        // 2. Force `FloydRng::draw_below_u32` through BOTH low-32 and high-32
        // rejection-retry iterations (`limit = 506` -> `threshold = (-506_u32) % 506 = 334 > 0`, first
        // `mix64` outputs `0`, so both halves are `0` and rejected).
        // Verify exact rejected-word consumption, exact accepted value from the second
        // `mix64` word, exact RNG state advancement, and exact next draw from `spare`.
        let thresh506 = FLOYD_THRESHOLDS_U32[506];
        assert_eq!(thresh506, 334);
        let probe_digest = zero_preimage ^ PROBE_STREAM;
        let second_probe_word = mix64(zero_preimage.wrapping_add(STREAM_STEP));
        let low32 = second_probe_word as u32;
        let high32 = (second_probe_word >> 32) as u32;
        let low_prod = u64::from(low32) * 506_u64;
        assert!((low_prod as u32) >= thresh506);
        let expected_first_draw = (low_prod >> 32) as usize;
        assert_ne!(
            expected_first_draw, 0,
            "accepted draw must prove rejected 0 words were skipped"
        );
        let mut rng = FloydRng::new(probe_digest);
        let drawn = rng.draw_below_u32(506);
        assert_eq!(drawn, expected_first_draw);
        assert_eq!(
            rng.state,
            zero_preimage.wrapping_add(STREAM_STEP.wrapping_mul(2))
        );
        assert!(rng.has_spare);
        assert_eq!(rng.spare, high32);
        // Next draw at limit = 512 (threshold = 0) MUST consume `spare` without advancing `state`.
        let next_draw = rng.draw_below_u32(512);
        assert_eq!(next_draw, ((u64::from(high32) * 512_u64) >> 32) as usize);
        assert!(!rng.has_spare);
        assert_eq!(
            rng.state,
            zero_preimage.wrapping_add(STREAM_STEP.wrapping_mul(2))
        );

        assert_lemire_exact_threshold_boundaries();

        // 3. Exhaustively verify `swar_has_lane` across all 8 lane positions and all 0..512 candidates.
        for lane in 0..8 {
            for target in [0_usize, 1, 63, 64, 255, 256, 510, 511] {
                let mut seen0 = SWAR_SENTINEL_ALL;
                let mut seen1 = SWAR_SENTINEL_ALL;
                swar_set_lane(&mut seen0, &mut seen1, lane, target);
                for cand in 0..512 {
                    if lane < 4 {
                        assert_eq!(swar_has_lane(seen0, cand), cand == target);
                        assert!(!swar_has_lane(seen1, cand));
                    } else {
                        assert!(!swar_has_lane(seen0, cand));
                        assert_eq!(swar_has_lane(seen1, cand), cand == target);
                    }
                }
            }
        }

        // 4. Per-bit uniformity across all 512 bit offsets (including bit 511 at limit = 512):
        // 16,384 digests * 8 distinct probes = 131,072 selections -> expected 256 per bit (sigma ~15.9).
        let mut hist = [0_u32; 512];
        for i in 0_u64..16_384 {
            let mut blk = Block::EMPTY;
            insert_probes_into_block(&mut blk, mix64(i), 8);
            for (word_idx, &word) in blk.0.iter().enumerate() {
                let mut w = word;
                while w != 0 {
                    let tz = w.trailing_zeros() as usize;
                    hist[word_idx * 64 + tz] += 1;
                    w &= w - 1;
                }
            }
        }
        let total_hits: u32 = hist.iter().sum();
        assert_eq!(total_hits, 16_384 * 8);
        for (bit, &hits) in hist.iter().enumerate() {
            assert!(
                (160..=352).contains(&hits),
                "bit {bit} hit count {hits} outside [160, 352] uniformity envelope"
            );
        }
    }
}
