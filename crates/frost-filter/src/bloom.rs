//! Immutable blocked Bloom filters with symmetric, distinct bit probes.
#![forbid(unsafe_code)]

use alloc::{boxed::Box, vec::Vec};
use core::{alloc::Layout, borrow::Borrow, fmt, hash::Hash, marker::PhantomData, mem::size_of};

use frost_core::{
    __private::{rejected, sealed},
    Rejected, SnapshotValue,
    read::MayContain,
};

use crate::{
    FilterError, FilterPolicy,
    hash::{hash_key_64, mix64},
};

const BLOCK_BITS: u32 = 512;
const WORD_BITS: usize = u64::BITS as usize;
const BLOCK_STREAM: u64 = 0x424c_4f4f_4d42_4c4b;
const PROBE_STREAM: u64 = 0x424c_4f4f_4d42_4954;
const STREAM_STEP: u64 = 0x9e37_79b9_7f4a_7c15;
const DIGEST_SPACE: f64 = 18_446_744_073_709_551_616.0;

#[repr(align(64))]
#[derive(Clone, Copy)]
struct Block([u64; 8]);

impl Block {
    const EMPTY: Self = Self([0; 8]);

    fn contains(&self, bit: usize) -> bool {
        self.0[bit / WORD_BITS] & (1 << (bit % WORD_BITS)) != 0
    }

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
    seed: u64,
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
        if keys.is_empty() {
            return Ok(Self {
                blocks: Box::default(),
                seed,
                exact_len: 0,
                probes: 0,
                bound: 0.0,
                key: PhantomData,
            });
        }

        let (digests, exact_len) = distinct_digests(keys, seed)?;
        let collision = collision_allowance(digests.len());
        let build = |bits| build_layout(&digests, exact_len, bits, collision);
        let (blocks, probes, bound) = match budget {
            Budget::Bits(bits) => build(bits)?,
            Budget::TargetFpr(target) => {
                if target <= collision {
                    return Err(FilterError::TargetFprUnattainable);
                }

                let mut bits = 1_u32;
                loop {
                    let (blocks, probes, bound) = build(bits)?;
                    if bound <= target {
                        break (blocks, probes, bound);
                    }
                    if probes == BLOCK_BITS {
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
            blocks,
            seed,
            exact_len,
            probes,
            bound,
            key: PhantomData,
        })
    }
}

impl<K: Borrow<Q>, Q: Hash + ?Sized> MayContain<Q> for FrozenBlockedBloom<K> {
    fn may_contain(&self, query: &Q) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let digest = hash_key_64(self.seed, query);
        let block = &self.blocks[block_index(digest, self.blocks.len())];
        probe_bits(digest, self.probes).all(|bit| block.contains(bit))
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

fn distinct_digests<K: Eq + Hash>(keys: &[K], seed: u64) -> Result<(Vec<u64>, usize), FilterError> {
    let mut rows = Vec::new();
    rows.try_reserve_exact(keys.len())
        .map_err(|_| FilterError::CapacityExceeded)?;
    rows.extend(
        keys.iter()
            .enumerate()
            .map(|(index, key)| (hash_key_64(seed, key), index)),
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

fn build_layout(
    digests: &[u64],
    exact_len: usize,
    bits: u32,
    collision: f64,
) -> Result<(Box<[Block]>, u32, f64), FilterError> {
    let count = layout_blocks(exact_len, bits)?;
    let probes = probes_for(bits);
    let mut blocks = Vec::new();
    blocks
        .try_reserve_exact(count)
        .map_err(|_| FilterError::CapacityExceeded)?;
    blocks.resize(count, Block::EMPTY);
    for &digest in digests {
        let block = &mut blocks[block_index(digest, count)];
        for bit in probe_bits(digest, probes) {
            block.insert(bit);
        }
    }
    let bound = modeled_bound(&blocks, probes, collision);
    Ok((blocks.into_boxed_slice(), probes, bound))
}

fn block_index(digest: u64, count: usize) -> usize {
    usize::try_from(draw_below(&mut (digest ^ BLOCK_STREAM), count as u64))
        .expect("sample is below the block count")
}

fn probe_bits(digest: u64, probes: u32) -> impl Iterator<Item = usize> {
    let mut state = digest ^ PROBE_STREAM;
    let mut selected = Block::EMPTY;

    // Floyd's sampling algorithm selects a uniform subset without replacement.
    // The set of previously selected bits always lies below the current end.
    (BLOCK_BITS - probes..BLOCK_BITS).map(move |end| {
        let candidate = usize::try_from(draw_below(&mut state, u64::from(end) + 1))
            .expect("sample fits in a block");
        let bit = if selected.contains(candidate) {
            end as usize
        } else {
            candidate
        };
        selected.insert(bit);
        bit
    })
}

#[allow(clippy::cast_possible_truncation)] // Extract the low and high words.
fn draw_below(state: &mut u64, limit: u64) -> u64 {
    loop {
        let random = mix64(*state);
        *state = state.wrapping_add(STREAM_STEP);
        let product = u128::from(random) * u128::from(limit);
        let low = product as u64;
        // Reject the small incomplete interval to avoid modulo bias.
        if low >= limit || low >= limit.wrapping_neg() % limit {
            return (product >> 64) as u64;
        }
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
    }

    #[test]
    fn probe_sequence_is_distinct_and_stays_in_its_block() {
        for digest in [0, 1, 2, u64::MAX / 2, u64::MAX] {
            for count in [1, 7, 8, 511, BLOCK_BITS] {
                let mut seen = Block::EMPTY;
                for bit in probe_bits(digest, count) {
                    assert!(bit < BLOCK_BITS as usize);
                    assert!(!seen.contains(bit));
                    seen.insert(bit);
                }
                assert_eq!(seen.occupied(), count);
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
}
