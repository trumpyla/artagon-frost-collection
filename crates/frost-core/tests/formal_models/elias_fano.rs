//! Finite formal model for `[EF-SELECT]`: two-level aligned-superblock
//! `FrozenRankSelectBitSet` (`<= 9`-probe `rank*`, `<= 20`-probe `select*`,
//! `universe_len <= u32::MAX` cap, clamped OOB `rank*`) and `base`-shifted
//! `{0, u64::MAX}` `EliasFano` (`select`, strict-less `rank`, `next_geq`,
//! `prev_leq`, `contains`) against `BTreeSet<u64>`.

use core::cell::Cell;
use std::collections::BTreeSet;

use frost_core::read::{RankSelect, SetContains};
use frost_test_support::exotic_workloads::{
    BITSET_UNIVERSE_1M, dense_long_one_runs_bitset, elias_fano_seam_8k_span_32767,
    elias_fano_u64_extremes, sparse_long_zero_runs_bitset,
};

const SELECT_QUANTUM: usize = 1_024;
const SUPERBLOCK_BITS: u32 = 512;
const DENSE_MAX_SUPERBLOCKS: u32 = 1_024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SuccinctError {
    CapacityExceeded,
    NotStrictlyIncreasing,
}

#[derive(Clone, Copy, Debug)]
enum SelectBlock {
    /// Block spans `<= 1,024` aligned 512-bit superblocks; stores exact starting bit `pos_0`
    /// and inclusive `last_sb` so dense `select` uses `<= 20` array probes.
    Dense { pos_0: u32, last_sb: u32 },
    /// Block spans `> 1,024` superblocks; stores start index into `select_sparse` (`2` probes total).
    Sparse { sparse_offset: u32 },
}

struct SelectDirectory {
    total_matches: u32,
    blocks: Vec<SelectBlock>,
    sparse: Vec<u32>,
}

/// Reference two-level dense/sparse bitset model counting every array probe.
struct RankSelectBitSetModel {
    universe_len: u32,
    words: Vec<u64>,
    rank_superblocks: Vec<u32>,
    ones: SelectDirectory,
    zeros: SelectDirectory,
    last_probes: Cell<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EfBehavior {
    Reference,
    InclusiveRank,
    UnclampedOobAndTail,
    WrappingU64Span,
    StrictLessPrev,
}

impl EfBehavior {
    const fn strict_less_rank(self) -> bool {
        !matches!(self, Self::InclusiveRank)
    }

    const fn clamp_oob_rank_and_mask_tail(self) -> bool {
        !matches!(self, Self::UnclampedOobAndTail)
    }

    const fn u128_checked_span(self) -> bool {
        !matches!(self, Self::WrappingU64Span)
    }

    const fn inclusive_prev_leq(self) -> bool {
        !matches!(self, Self::StrictLessPrev)
    }
}

const REFERENCE_EF: EfBehavior = EfBehavior::Reference;

impl RankSelectBitSetModel {
    fn try_from_words(
        universe_len: u64,
        mut words: Vec<u64>,
        behavior: EfBehavior,
    ) -> Result<Self, SuccinctError> {
        let Ok(u_len) = u32::try_from(universe_len) else {
            return Err(SuccinctError::CapacityExceeded);
        };
        let expected_words = usize::try_from(u_len).expect("u32 fits usize").div_ceil(64);
        words.resize(expected_words, 0);
        if behavior.clamp_oob_rank_and_mask_tail() {
            let rem = u_len % 64;
            if rem != 0
                && let Some(last) = words.last_mut()
            {
                *last &= (1_u64 << rem) - 1;
            }
        }

        let sb_count = expected_words.div_ceil(8);
        let mut rank_superblocks = Vec::with_capacity(sb_count);
        let mut acc = 0_u32;
        for sb in 0..sb_count {
            rank_superblocks.push(acc);
            let end = ((sb + 1) * 8).min(words.len());
            for &w in &words[sb * 8..end] {
                acc += w.count_ones();
            }
        }

        let ones = build_select_dir(u_len, &words, true);
        let zeros = build_select_dir(u_len, &words, false);
        Ok(Self {
            universe_len: u_len,
            words,
            rank_superblocks,
            ones,
            zeros,
            last_probes: Cell::new(0),
        })
    }

    fn rank1(&self, pos: u64, behavior: EfBehavior) -> u32 {
        self.last_probes.set(0);
        if self.universe_len == 0 {
            return 0;
        }
        let clamped = if behavior.clamp_oob_rank_and_mask_tail() {
            pos.min(u64::from(self.universe_len))
        } else {
            pos
        };
        if clamped >= u64::from(self.universe_len) && behavior.clamp_oob_rank_and_mask_tail() {
            return self.ones.total_matches;
        }
        let bit_pos = usize::try_from(clamped).expect("fits usize");
        let word_idx = bit_pos / 64;
        let sb_idx = word_idx / 8;
        if sb_idx >= self.rank_superblocks.len() {
            return self.ones.total_matches + 1;
        }
        let mut count = self.read_superblock(sb_idx);
        let sb_word_start = sb_idx * 8;
        for w_idx in sb_word_start..word_idx.min(self.words.len()) {
            count += self.read_word(w_idx).count_ones();
        }
        let bit_in_word = bit_pos % 64;
        if bit_in_word > 0 && word_idx < self.words.len() {
            let mask = (1_u64 << bit_in_word) - 1;
            count += (self.read_word(word_idx) & mask).count_ones();
        }
        count
    }

    fn rank0(&self, pos: u64, behavior: EfBehavior) -> u32 {
        let clamped = if behavior.clamp_oob_rank_and_mask_tail() {
            pos.min(u64::from(self.universe_len))
        } else {
            pos
        };
        let r1 = self.rank1(pos, behavior);
        u32::try_from(clamped)
            .unwrap_or(u32::MAX)
            .saturating_sub(r1)
    }

    fn select1(&self, k: usize) -> Option<u32> {
        self.select_bit(k, true)
    }

    fn select0(&self, k: usize) -> Option<u32> {
        self.select_bit(k, false)
    }

    fn select_bit(&self, k: usize, target_one: bool) -> Option<u32> {
        self.last_probes.set(0);
        let dir = if target_one { &self.ones } else { &self.zeros };
        let k_u32 = u32::try_from(k).ok()?;
        if k_u32 >= dir.total_matches {
            return None;
        }
        let block_idx = k / SELECT_QUANTUM;
        let in_block = k % SELECT_QUANTUM;
        // Probe 1: read `select_blocks[block_idx]`.
        self.last_probes.set(self.last_probes.get() + 1);
        match dir.blocks[block_idx] {
            SelectBlock::Sparse { sparse_offset } => {
                // Probe 2: read `select_sparse[sparse_offset + in_block]`.
                self.last_probes.set(self.last_probes.get() + 1);
                Some(dir.sparse[usize::try_from(sparse_offset).expect("usize") + in_block])
            }
            SelectBlock::Dense { pos_0, last_sb } => {
                if in_block == 0 {
                    return Some(pos_0);
                }
                let first_sb = pos_0 / SUPERBLOCK_BITS;
                let mut lo = first_sb + 1;
                let mut hi = last_sb;
                let mut chosen_sb = first_sb;
                let mut chosen_rank = 0_u32;
                while lo <= hi {
                    let mid = lo + (hi - lo) / 2;
                    let mid_idx = usize::try_from(mid).expect("usize");
                    let r1 = self.read_superblock(mid_idx);
                    let r = if target_one {
                        r1
                    } else {
                        mid * SUPERBLOCK_BITS - r1
                    };
                    if r <= k_u32 {
                        chosen_sb = mid;
                        chosen_rank = r;
                        lo = mid + 1;
                    } else {
                        hi = mid - 1;
                    }
                }
                self.scan_superblock_for_match(chosen_sb, chosen_rank, pos_0, k_u32, target_one)
            }
        }
    }

    fn scan_superblock_for_match(
        &self,
        chosen_sb: u32,
        chosen_rank: u32,
        pos_0: u32,
        k_u32: u32,
        target_one: bool,
    ) -> Option<u32> {
        let first_sb = pos_0 / SUPERBLOCK_BITS;
        let mut rem = if chosen_sb == first_sb {
            u32::try_from(usize::try_from(k_u32).expect("usize") % SELECT_QUANTUM).expect("u32")
        } else {
            k_u32 - chosen_rank
        };
        let start_bit = if chosen_sb == first_sb {
            pos_0
        } else {
            chosen_sb * SUPERBLOCK_BITS
        };
        let start_word = usize::try_from(start_bit / 64).expect("usize");
        let sb_end_word =
            (usize::try_from(chosen_sb).expect("usize") * 8 + 8).min(self.words.len());
        for w_idx in start_word..sb_end_word {
            let raw = self.read_word(w_idx);
            let mut active = if target_one { raw } else { !raw };
            if w_idx == start_word {
                let skip = start_bit % 64;
                if skip > 0 {
                    active &= !0_u64 << skip;
                }
            }
            let ones = active.count_ones();
            if rem < ones {
                for _ in 0..rem {
                    active &= active - 1;
                }
                let bit = active.trailing_zeros();
                return Some(u32::try_from(w_idx * 64).expect("u32") + bit);
            }
            rem -= ones;
        }
        None
    }

    fn read_superblock(&self, idx: usize) -> u32 {
        self.last_probes.set(self.last_probes.get() + 1);
        self.rank_superblocks[idx]
    }

    fn read_word(&self, idx: usize) -> u64 {
        self.last_probes.set(self.last_probes.get() + 1);
        self.words[idx]
    }
}

fn build_select_dir(universe_len: u32, words: &[u64], target_one: bool) -> SelectDirectory {
    let mut positions = Vec::new();
    for pos in 0..universe_len {
        let w_idx = usize::try_from(pos / 64).expect("usize");
        let is_one = (words[w_idx] >> (pos % 64)) & 1 == 1;
        if is_one == target_one {
            positions.push(pos);
        }
    }
    let total_matches = u32::try_from(positions.len()).expect("fits u32");
    let mut blocks = Vec::new();
    let mut sparse = Vec::new();
    for chunk in positions.chunks(SELECT_QUANTUM) {
        let pos_0 = chunk[0];
        let pos_last = *chunk.last().expect("non-empty chunk");
        let first_sb = pos_0 / SUPERBLOCK_BITS;
        let last_sb = pos_last / SUPERBLOCK_BITS;
        if last_sb - first_sb < DENSE_MAX_SUPERBLOCKS {
            blocks.push(SelectBlock::Dense { pos_0, last_sb });
        } else {
            let sparse_offset = u32::try_from(sparse.len()).expect("fits u32");
            sparse.extend_from_slice(chunk);
            blocks.push(SelectBlock::Sparse { sparse_offset });
        }
    }
    SelectDirectory {
        total_matches,
        blocks,
        sparse,
    }
}

/// Base-shifted `{0, u64::MAX}`-safe Elias-Fano reference model backed by [`RankSelectBitSetModel`].
struct EliasFanoSetModel {
    len: usize,
    base: u64,
    universe_len: u32,
    low_bits_width: u32,
    low_values: Vec<u64>,
    high_bits: Option<RankSelectBitSetModel>,
    behavior: EfBehavior,
}

impl EliasFanoSetModel {
    fn try_from_sorted_unique(keys: &[u64], behavior: EfBehavior) -> Result<Self, SuccinctError> {
        if keys.windows(2).any(|w| w[0] >= w[1]) {
            return Err(SuccinctError::NotStrictlyIncreasing);
        }
        if keys.is_empty() {
            return Ok(Self {
                len: 0,
                base: 0,
                universe_len: 0,
                low_bits_width: 0,
                low_values: Vec::new(),
                high_bits: None,
                behavior,
            });
        }
        let base = keys[0];
        let max_key = keys[keys.len() - 1];
        let universe_u64 = if behavior.u128_checked_span() {
            let u_128 = u128::from(max_key) - u128::from(base) + 1;
            let Ok(u_32) = u32::try_from(u_128) else {
                return Err(SuccinctError::CapacityExceeded);
            };
            u64::from(u_32)
        } else {
            // Wrong definition: wraps `(u64::MAX - 0) + 1` to `0` in `u64`!
            max_key.wrapping_sub(base).wrapping_add(1)
        };
        let Ok(u_32) = u32::try_from(universe_u64) else {
            return Err(SuccinctError::CapacityExceeded);
        };

        let n_u64 = u64::try_from(keys.len()).expect("fits u64");
        let span = max_key - base;
        let ratio = span / n_u64;
        let l = if ratio <= 1 { 0 } else { ratio.ilog2() };
        let low_mask = if l == 0 { 0 } else { (1_u64 << l) - 1 };

        let max_high = usize::try_from(span >> l).expect("fits usize");
        let high_universe = keys.len() + max_high + 1;
        let mut high_words = vec![0_u64; high_universe.div_ceil(64)];
        let mut low_values = Vec::with_capacity(keys.len());

        for (i, &k) in keys.iter().enumerate() {
            let shifted = k - base;
            low_values.push(shifted & low_mask);
            let high = usize::try_from(shifted >> l).expect("high fits usize");
            let bit_pos = i + high;
            high_words[bit_pos / 64] |= 1_u64 << (bit_pos % 64);
        }

        let high_bits = RankSelectBitSetModel::try_from_words(
            u64::try_from(high_universe).expect("fits u64"),
            high_words,
            behavior,
        )?;

        Ok(Self {
            len: keys.len(),
            base,
            universe_len: u_32,
            low_bits_width: l,
            low_values,
            high_bits: Some(high_bits),
            behavior,
        })
    }

    fn bucket_range(&self, high_bucket: usize) -> (usize, usize) {
        let Some(hb) = &self.high_bits else {
            return (0, 0);
        };
        let start = if high_bucket == 0 {
            0
        } else {
            hb.select0(high_bucket - 1).map_or(self.len, |p| {
                usize::try_from(p).expect("usize") + 1 - high_bucket
            })
        };
        let end = hb.select0(high_bucket).map_or(self.len, |p| {
            usize::try_from(p).expect("usize") - high_bucket
        });
        (start, end)
    }
}

impl SetContains<u64> for EliasFanoSetModel {
    fn contains(&self, query: &u64) -> bool {
        self.next_geq(query) == Some(*query)
    }
}

impl RankSelect<u64> for EliasFanoSetModel {
    fn rank(&self, key: &u64) -> usize {
        if self.len == 0 || *key < self.base {
            return 0;
        }
        let max_offset = u64::from(self.universe_len.saturating_sub(1));
        let shifted = key - self.base;
        if shifted > max_offset {
            return self.len;
        }
        let high = usize::try_from(shifted >> self.low_bits_width).expect("fits usize");
        let low_mask = if self.low_bits_width == 0 {
            0
        } else {
            (1_u64 << self.low_bits_width) - 1
        };
        let target_low = shifted & low_mask;
        let (start, end) = self.bucket_range(high);
        let in_bucket = if self.behavior.strict_less_rank() {
            self.low_values[start..end].partition_point(|&lv| lv < target_low)
        } else {
            self.low_values[start..end].partition_point(|&lv| lv <= target_low)
        };
        start + in_bucket
    }

    fn select(&self, index: usize) -> Option<u64> {
        if index >= self.len {
            return None;
        }
        let hb = self.high_bits.as_ref()?;
        let pos = u64::from(hb.select1(index)?);
        let high = pos - u64::try_from(index).expect("fits u64");
        let low = self.low_values[index];
        Some(self.base + ((high << self.low_bits_width) | low))
    }

    fn next_geq(&self, key: &u64) -> Option<u64> {
        let idx = if self.behavior.strict_less_rank() {
            self.rank(key)
        } else {
            key.checked_sub(1).map_or(0, |prev| self.rank(&prev))
        };
        self.select(idx)
    }

    fn prev_leq(&self, key: &u64) -> Option<u64> {
        if self.len == 0 || *key < self.base {
            return None;
        }
        if self.behavior.inclusive_prev_leq() && self.contains(key) {
            return Some(*key);
        }
        let strictly_less = self.rank(key);
        strictly_less
            .checked_sub(1)
            .and_then(|idx| self.select(idx))
    }
}

fn check_bitset_probes_and_clamping(behavior: EfBehavior) -> bool {
    // 1. Padding bits above `universe_len = 10` in the trailing word MUST be ignored,
    //    and OOB `rank1`/`rank0` at `pos >= universe_len` MUST clamp.
    let Ok(small) =
        RankSelectBitSetModel::try_from_words(10, vec![0xFFFF_FFFF_FFFF_FFFF], behavior)
    else {
        return false;
    };
    if small.ones.total_matches != 10
        || small.rank1(10, behavior) != 10
        || small.rank1(999, behavior) != 10
        || small.rank0(999, behavior) != 0
        || small.select1(10).is_some()
        || small.select0(0).is_some()
    {
        return false;
    }

    // 2. Probe bounds (`<= 9` rank, `<= 20` select) across dense (`L = 1,024` superblocks)
    //    and sparse (`> 1,024` superblocks) 1M-bit fixtures!
    for fixture in [
        sparse_long_zero_runs_bitset(BITSET_UNIVERSE_1M),
        dense_long_one_runs_bitset(BITSET_UNIVERSE_1M),
    ] {
        let rs = RankSelectBitSetModel::try_from_words(
            u64::try_from(fixture.universe_len).expect("u64"),
            fixture.words.clone(),
            behavior,
        )
        .expect("1M fits u32");
        for &pos in &fixture.rank_probe_positions {
            let _ = rs.rank1(u64::try_from(pos).expect("u64"), behavior);
            if rs.last_probes.get() > 9 {
                return false;
            }
        }
        for k in [
            0,
            1,
            511,
            1_023,
            1_024,
            1_536,
            fixture.ones_count.saturating_sub(1),
        ] {
            if k < fixture.ones_count {
                let selected = rs.select1(k);
                if selected != Some(fixture.set_bits[k]) || rs.last_probes.get() > 20 {
                    return false;
                }
            }
        }
        for k in [0, 1, 1_023, 1_024, fixture.zeros_count.saturating_sub(1)] {
            if k < fixture.zeros_count {
                let Some(pos0) = rs.select0(k) else {
                    return false;
                };
                if rs.last_probes.get() > 20 || rs.rank0(u64::from(pos0), behavior) as usize != k {
                    return false;
                }
            }
        }
    }
    true
}

fn check_ef_finite_and_extremes(behavior: EfBehavior) -> bool {
    // Boundary checks on `universe_len <= u32::MAX`:
    if RankSelectBitSetModel::try_from_words(u64::from(u32::MAX) + 1, vec![], behavior).err()
        != Some(SuccinctError::CapacityExceeded)
    {
        return false;
    }
    // `{0, u64::MAX}` (`elias_fano_u64_extremes`) has `universe_len = 2^64 > u32::MAX` -> `CapacityExceeded`!
    if EliasFanoSetModel::try_from_sorted_unique(&elias_fano_u64_extremes(), behavior).err()
        != Some(SuccinctError::CapacityExceeded)
    {
        return false;
    }
    // Exact `u32::MAX` universe (`span = u32::MAX - 1`) succeeds; `span = u32::MAX` (`universe_len = u32::MAX + 1`) fails!
    if EliasFanoSetModel::try_from_sorted_unique(&[100, 100 + u64::from(u32::MAX) - 1], behavior)
        .is_err()
        || EliasFanoSetModel::try_from_sorted_unique(&[100, 100 + u64::from(u32::MAX)], behavior)
            .err()
            != Some(SuccinctError::CapacityExceeded)
    {
        return false;
    }

    // Exhaustive over all 64 subsets of `{0, 1, 3, 4, 7, 12}` plus high-endpoint `u64::MAX` shifted sets!
    let base_domain = [0_u64, 1, 3, 4, 7, 12];
    for mask in 0_u32..(1 << base_domain.len()) {
        let keys: Vec<u64> = base_domain
            .iter()
            .enumerate()
            .filter_map(|(i, &k)| (mask & (1 << i) != 0).then_some(k))
            .collect();
        if !matches_btree_oracle(&keys, &(0_u64..=15).collect::<Vec<_>>(), behavior) {
            return false;
        }
    }

    let high_keys = [u64::MAX - 19, u64::MAX - 7, u64::MAX - 1, u64::MAX];
    let high_probes: Vec<u64> = [0, 1, u64::MAX - 25]
        .into_iter()
        .chain((u64::MAX - 20)..=u64::MAX)
        .collect();
    if !matches_btree_oracle(&high_keys, &high_probes, behavior)
        || !matches_btree_oracle(&[u64::MAX], &[0, u64::MAX - 1, u64::MAX], behavior)
    {
        return false;
    }

    // Worst-case seam `n = 8,192, span = 32,767` (`l = 1`):
    let seam = elias_fano_seam_8k_span_32767();
    let ef = EliasFanoSetModel::try_from_sorted_unique(&seam.keys, behavior).expect("seam fits");
    for (idx, &k) in seam.keys.iter().enumerate().step_by(97) {
        if ef.select(idx) != Some(k) || ef.rank(&k) != idx || !ef.contains(&k) {
            return false;
        }
    }
    for &miss in seam.absent_queries.iter().take(64) {
        if ef.contains(&miss) {
            return false;
        }
    }
    true
}

fn matches_btree_oracle(keys: &[u64], probes: &[u64], behavior: EfBehavior) -> bool {
    let oracle: BTreeSet<u64> = keys.iter().copied().collect();
    let Ok(ef) = EliasFanoSetModel::try_from_sorted_unique(keys, behavior) else {
        return false;
    };
    for i in 0..=keys.len() + 1 {
        if ef.select(i) != keys.get(i).copied() {
            return false;
        }
    }
    for &q in probes {
        let exp_rank = oracle.range(..q).count();
        let exp_next = oracle.range(q..).next().copied();
        let exp_prev = oracle.range(..=q).next_back().copied();
        if ef.contains(&q) != oracle.contains(&q)
            || ef.rank(&q) != exp_rank
            || ef.next_geq(&q) != exp_next
            || ef.prev_leq(&q) != exp_prev
        {
            return false;
        }
    }
    true
}

fn ef_select_law(behavior: EfBehavior) -> bool {
    check_bitset_probes_and_clamping(behavior) && check_ef_finite_and_extremes(behavior)
}

#[test]
fn rank_select_and_elias_fano_match_ordered_set_within_probe_and_u32_caps() {
    assert!(ef_select_law(REFERENCE_EF));
    assert_eq!(
        EliasFanoSetModel::try_from_sorted_unique(&[5, 5], REFERENCE_EF).err(),
        Some(SuccinctError::NotStrictlyIncreasing)
    );

    // Mutant 1: inclusive `<=` rank instead of strict-less `<` rank.
    assert!(!ef_select_law(EfBehavior::InclusiveRank));
    // Mutant 2: unclamped OOB `rank1`/`rank0` and unmasked trailing word bits `>= universe_len`.
    assert!(!ef_select_law(EfBehavior::UnclampedOobAndTail));
    // Mutant 3: `u64` wrapping `(max - base) + 1` overflow accepting `{0, u64::MAX}` instead of `CapacityExceeded`.
    assert!(!ef_select_law(EfBehavior::WrappingU64Span));
    // Mutant 4: strict `<` `prev_leq` omitting equality on stored keys.
    assert!(!ef_select_law(EfBehavior::StrictLessPrev));
}
