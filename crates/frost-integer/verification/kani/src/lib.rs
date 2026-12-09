//! Optional bounded Kani proofs for `frost-integer` ranked storage: checked
//! candidate pricing, allocation-limit boundaries on 64-bit and 32-bit
//! targets, the eligibility-first `auto()` choice, and rank arithmetic.
//!
//! The arithmetic under proof is the production file
//! `src/integer/storage/ranked_math.rs`, included by path, not a copy:
//! allocation sizes, budget clamps, stage sums and the stage selections of
//! the five-stage ledger (`LedgerTerms`), dense and chunked prices, the
//! `auto()` choice, `least`, and the dense local rank.
//!
//! One harness is a model, not production code: `bitmap_run_end_no_wrap`
//! restates the run-end arithmetic (`lo + (run_len - 1)` inside one 64-bit
//! word) of the dense and chunked run visitors in `src/integer/dense.rs` and
//! `src/integer/chunked.rs`. Those modules cannot reach the private ranked
//! arithmetic module, so the harness proves the formula, not their copies.
//! The naive bit count in `dense_local_rank` is a reference model that the
//! production `dense_local_rank` is compared with.
//!
//! Normal host tests execute the same property helpers on concrete and
//! boundary inputs, and compare the helpers with prices that the production
//! crate reports through its public API. Those tests are native checks; they
//! are not a substitute for running `cargo kani`.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod succinct;

// The proofs use a subset of the production items.
#[cfg(any(kani, test))]
#[allow(dead_code)]
#[path = "../../../src/integer/storage/ranked_math.rs"]
mod ranked_math;

#[cfg(any(kani, test))]
mod checks {
    use super::ranked_math::{
        ARRAY_MAX, BITMAP_BYTES, BITMAP_RANK_BYTES, CHUNK_SPAN, Candidate, ChunkCensus, ChunkKind,
        ChunkShape, LedgerTerms, MAX_RANKED_CHUNKS, Prices, SUPERBLOCK_WORDS, add_bytes,
        array_bytes, choose_auto, chunk_kind, chunked_directory_bytes, chunked_rank_bytes,
        chunked_storage_bytes, clamp_budget, dense_local_rank, dense_rank_bytes, dense_words,
        least, saturating_sum, stage_sum, superblock_count, superblock_of,
    };

    /// `isize::MAX` of a 64-bit target.
    pub(super) const MAX64: u128 = i64::MAX as u128;
    /// `isize::MAX` of a 32-bit target.
    pub(super) const MAX32: u128 = i32::MAX as u128;

    /// `array_bytes` is the exact product at or below the limit, else `None`.
    pub(super) fn array_bytes_matches_wide_product(count: u64, size: u16, max_alloc: u128) {
        let wide = u128::from(count) * u128::from(size);
        match array_bytes(u128::from(count), u128::from(size), max_alloc) {
            Some(bytes) => {
                assert_eq!(bytes, wide);
                assert!(bytes <= max_alloc);
            }
            None => assert!(wide > max_alloc),
        }
    }

    /// The largest legal count, one less, and one more, for one element size.
    pub(super) fn array_cap_boundaries(size: u16, max_alloc: u128) {
        if size == 0 {
            return;
        }
        let size = u128::from(size);
        let cap = max_alloc / size;
        assert_eq!(array_bytes(cap, size, max_alloc), Some(cap * size));
        if cap > 0 {
            assert_eq!(
                array_bytes(cap - 1, size, max_alloc),
                Some((cap - 1) * size)
            );
        }
        assert_eq!(array_bytes(cap + 1, size, max_alloc), None);
    }

    /// `add_bytes` never wraps and never exceeds the limit.
    pub(super) fn add_bytes_is_checked(left: u128, right: u128, max_alloc: u128) {
        match add_bytes(left, right, max_alloc) {
            Some(sum) => {
                assert_eq!(Some(sum), left.checked_add(right));
                assert!(sum <= max_alloc);
            }
            None => assert!(left.checked_add(right).is_none_or(|sum| sum > max_alloc)),
        }
    }

    /// A clamped budget never exceeds the allocation limit, never exceeds the
    /// caller's budget, and equals the budget when it fits. On a 32-bit
    /// target a `usize::MAX` budget clamps to `isize::MAX`.
    pub(super) fn clamp_budget_bounds(budget: u128, max_alloc: u128) {
        let cap = clamp_budget(budget, max_alloc);
        assert!(cap <= max_alloc);
        assert!(cap <= budget);
        if budget <= max_alloc {
            assert_eq!(cap, budget);
        } else {
            assert_eq!(cap, max_alloc);
        }
    }

    /// One staging stage: the total is exact or `None` (never wrapped), the
    /// rejection diagnostic is the exact sum, and adding a live buffer (for
    /// example the merge accumulators) never lowers or un-rejects a stage.
    pub(super) fn stage_sum_is_exact_and_monotone(parts: [u64; 3], extra: u64, max_alloc: u128) {
        let parts = [
            u128::from(parts[0]),
            u128::from(parts[1]),
            u128::from(parts[2]),
        ];
        let wide = parts[0] + parts[1] + parts[2];
        let base = stage_sum(&parts, max_alloc);
        match base {
            Some(total) => {
                assert_eq!(total, wide);
                assert!(total <= max_alloc);
            }
            None => {
                assert!(wide > max_alloc);
                assert_eq!(saturating_sum(&parts), wide);
            }
        }
        let grown = [parts[0], parts[1], parts[2], u128::from(extra)];
        match (base, stage_sum(&grown, max_alloc)) {
            (Some(before), Some(after)) => assert!(after >= before),
            (None, after) => assert!(after.is_none()),
            (Some(_), None) => assert!(wide + u128::from(extra) > max_alloc),
        }
    }

    /// The production stage selections of the five-stage ledger. Stage 2
    /// holds every stage-1 buffer plus the unique codes, the per-key plan and
    /// the accumulators; stage 3 frees the pairs. If stage 2 fits, stages 1
    /// and 3 fit and the phase peak of the three is stage 2. Stage 4 adds the
    /// layout and the header to stage 3, without the codes when the sorted
    /// layout takes them over; stage 5 frees the codes and adds the slot map,
    /// the slots and the outputs.
    ///
    /// `parts` are the input, pairs, codes, plan, accumulators, layout,
    /// header, slot map, slots and outputs, in that order.
    pub(super) fn ledger_phases_nest(parts: [u64; 10], reuses_words: bool, max_alloc: u128) {
        let [
            input,
            pairs,
            words,
            plan,
            accumulators,
            layout,
            header,
            slot_map,
            slots,
            output,
        ] = [
            u128::from(parts[0]),
            u128::from(parts[1]),
            u128::from(parts[2]),
            u128::from(parts[3]),
            u128::from(parts[4]),
            u128::from(parts[5]),
            u128::from(parts[6]),
            u128::from(parts[7]),
            u128::from(parts[8]),
            u128::from(parts[9]),
        ];
        let terms = LedgerTerms {
            input,
            pairs,
            words,
            plan,
            accumulators,
            layout,
            header,
            slot_map,
            slots,
            output,
            reuses_words,
        };
        if let Some(stage2) = stage_sum(&terms.stage2(), max_alloc) {
            let stage1 = stage_sum(&terms.stage1(), max_alloc).expect("stage 1 nests in stage 2");
            let stage3 = stage_sum(&terms.stage3(), max_alloc).expect("stage 3 nests in stage 2");
            assert!(stage1 <= stage2);
            assert!(stage3 <= stage2);
            assert_eq!(stage1.max(stage2).max(stage3), stage2);
            assert_eq!(stage2 - stage3, pairs);
        }
        // The wide sums (each below `u128` overflow for `u64` parts).
        let held = if reuses_words { 0 } else { words };
        let stage3 = input + words + plan + accumulators;
        assert_eq!(saturating_sum(&terms.stage3()), stage3);
        let stage4 = saturating_sum(&terms.stage4());
        assert_eq!(stage4 + (words - held), stage3 + layout + header);
        let stage5 = saturating_sum(&terms.stage5());
        assert_eq!(stage5 + held, stage4 + slot_map + slots + output);
        // A stage that fits reports its exact sum.
        if let Some(fitted) = stage_sum(&terms.stage4(), max_alloc) {
            assert_eq!(fitted, stage4);
        }
        if let Some(fitted) = stage_sum(&terms.stage5(), max_alloc) {
            assert_eq!(fitted, stage5);
        }
    }

    /// Dense ranks use `u32` counts up to `u32::MAX` members, then `usize`.
    pub(super) fn dense_rank_width(distinct: u64, words: u32) {
        let blocks = u128::from(words).div_ceil(SUPERBLOCK_WORDS as u128);
        assert_eq!(superblock_count(u128::from(words)), blocks);
        let width = if distinct <= u64::from(u32::MAX) {
            4
        } else {
            8
        };
        assert_eq!(
            dense_rank_bytes(u128::from(words), u128::from(distinct), 8, MAX64),
            Some(blocks * width)
        );
        // On a 32-bit target the width is 4 either way.
        let narrow = dense_rank_bytes(u128::from(words), u128::from(distinct), 4, MAX32);
        assert_eq!(narrow, (blocks * 4 <= MAX32).then_some(blocks * 4));
    }

    /// The aligned window covers both ends and starts on a 64-code boundary.
    pub(super) fn dense_window_covers(low: u64, span: u64) {
        let high = low.saturating_add(span);
        let words = dense_words(low, high);
        let base = u128::from(low & !63);
        assert!(words >= 1);
        assert!(base + words * 64 > u128::from(high));
        assert!(base + (words - 1) * 64 <= u128::from(high));
    }

    /// The local rank counts exactly the members below `bit`.
    pub(super) fn dense_local_rank_counts_lower_bits(prefix: u32, before: u32, word: u64, bit: u8) {
        let bit = u32::from(bit % 64);
        let mut naive = 0_u64;
        let mut index = 0;
        while index < bit {
            naive += (word >> index) & 1;
            index += 1;
        }
        assert_eq!(
            dense_local_rank(u64::from(prefix), u64::from(before), word, bit),
            u64::from(prefix) + u64::from(before) + naive
        );
    }

    /// Superblocks are 8-word floors.
    pub(super) fn superblock_of_is_a_floor(index: u32) {
        let index = index as usize;
        let (superblock, first) = superblock_of(index);
        assert_eq!(first, superblock * SUPERBLOCK_WORDS);
        assert!(first <= index && index < first + SUPERBLOCK_WORDS);
    }

    /// A bitmap run inside one 64-bit word ends at or below `u64::MAX`, so
    /// `lo + (run_len - 1)` cannot overflow, including at `u64::MAX`.
    pub(super) fn bitmap_run_end_fits(block: u64, start: u8, run_len: u8) {
        let base = (block & (u64::MAX >> 6)) << 6;
        let start = u64::from(start % 64);
        let run_len = u64::from(run_len % 64) + 1;
        if start + run_len > 64 {
            return;
        }
        let lo = base + start;
        let hi = lo.checked_add(run_len - 1);
        assert!(hi.is_some());
        assert!(hi.unwrap() <= base + 63);
    }

    /// Container shapes switch at 4,097 and 65,536 members.
    pub(super) fn chunk_kind_thresholds(members: u32) {
        let members = u128::from(members % 65_536) + 1;
        let kind = chunk_kind(members);
        if members == CHUNK_SPAN {
            assert_eq!(kind, ChunkKind::Full);
        } else if members > ARRAY_MAX {
            assert_eq!(kind, ChunkKind::Bitmap);
        } else {
            assert_eq!(kind, ChunkKind::Array);
        }
    }

    /// The census accounts for every member and container exactly once.
    pub(super) fn census_accounts_every_member(a: u32, b: u32, c: u32) {
        let sizes = [
            u128::from(a % 65_536) + 1,
            u128::from(b % 65_536) + 1,
            u128::from(c % 65_536) + 1,
        ];
        let mut census = ChunkCensus::default();
        for size in sizes {
            census.close(size);
        }
        assert_eq!(census.chunks, 3);
        assert_eq!(
            census.array_members + census.bitmap_or_full_members,
            sizes[0] + sizes[1] + sizes[2]
        );
        let arrays = sizes.iter().filter(|&&size| size <= ARRAY_MAX).count() as u128;
        assert_eq!(arrays + census.bitmaps + census.fulls, 3);
    }

    /// Chunked prices equal the wide formulas, or report `None` beyond the
    /// limit. The rank directory is also `None` beyond `u32::MAX` chunks,
    /// whatever its size, and the unguarded directory size is always the
    /// wide formula.
    ///
    /// `census` is the chunks, array members, bitmaps, full chunks and
    /// bitmap-or-full members, in that order; `shape` is the pointer and the
    /// node size. A census that no key set produces is skipped: every chunk
    /// is an array (1 to 4,096 members), a bitmap (4,097 to 65,535) or full
    /// (65,536).
    pub(super) fn chunked_prices_are_exact(census: [u64; 5], shape: [u8; 2], max_alloc: u128) {
        let [
            chunks,
            array_members,
            bitmaps,
            fulls,
            bitmap_or_full_members,
        ] = [
            u128::from(census[0]),
            u128::from(census[1]),
            u128::from(census[2]),
            u128::from(census[3]),
            u128::from(census[4]),
        ];
        let Some(arrays) = chunks.checked_sub(bitmaps + fulls) else {
            return;
        };
        let full_members = fulls * CHUNK_SPAN;
        if array_members < arrays
            || array_members > arrays * ARRAY_MAX
            || bitmap_or_full_members < full_members + bitmaps * (ARRAY_MAX + 1)
            || bitmap_or_full_members > full_members + bitmaps * (CHUNK_SPAN - 1)
        {
            return;
        }
        let census = ChunkCensus {
            chunks,
            array_members,
            bitmaps,
            fulls,
            bitmap_or_full_members,
        };
        let [pointer, node] = [u128::from(shape[0]), u128::from(shape[1])];
        let shape = ChunkShape { pointer, node };
        let storage = chunks * 8
            + chunks * pointer
            + chunks * node
            + array_members * 2
            + bitmaps * BITMAP_BYTES;
        match chunked_storage_bytes(census, shape, max_alloc) {
            Some(bytes) => assert_eq!(bytes, storage),
            None => assert!(storage > max_alloc),
        }
        assert_eq!(
            chunked_storage_bytes(census, shape, u128::MAX),
            Some(storage)
        );
        let rank = chunks * 8 + bitmaps * BITMAP_RANK_BYTES;
        match chunked_rank_bytes(census, max_alloc) {
            Some(bytes) => {
                assert_eq!(bytes, rank);
                assert!(chunks <= MAX_RANKED_CHUNKS);
            }
            None => assert!(rank > max_alloc || chunks > MAX_RANKED_CHUNKS),
        }
        if chunks > u128::from(u32::MAX) {
            assert_eq!(chunked_rank_bytes(census, max_alloc), None);
        }
        assert_eq!(chunked_directory_bytes(census, u128::MAX), Some(rank));
    }

    /// `auto()` returns an eligible candidate, or `None` exactly when none is.
    pub(super) fn auto_choice_is_eligible(prices: Prices) {
        let choice = choose_auto(prices);
        match choice {
            None => assert!(
                prices.sorted.is_none() && prices.dense.is_none() && prices.chunked.is_none()
            ),
            Some(Candidate::Sorted) => assert!(prices.sorted.is_some()),
            Some(Candidate::Dense) => assert!(prices.dense.is_some()),
            Some(Candidate::Chunked) => assert!(prices.chunked.is_some()),
        }
        if prices.distinct == 0 && prices.sorted.is_some() {
            assert_eq!(choice, Some(Candidate::Sorted));
        }
        // Sorted ineligible, chunked eligible: dense or chunked, never None.
        if prices.sorted.is_none() && prices.chunked.is_some() {
            assert!(matches!(
                choice,
                Some(Candidate::Dense | Candidate::Chunked)
            ));
        }
        // With sorted eligible, chunked needs both ratio conditions.
        if let (Some(Candidate::Chunked), Some(_), Some(chunked)) =
            (choice, prices.sorted, prices.chunked)
        {
            assert!(chunked.saturating_mul(4) <= prices.sorted_total.saturating_mul(3));
            assert!(prices.bitmap_or_full_members.saturating_mul(2) >= prices.distinct);
        }
        // The dense rule in both directions, outside the empty-set shortcut:
        // dense is chosen exactly when it is eligible and either meets rule 1
        // (`dense <= sorted`, or at least 32 keys and
        // `4 * dense <= 5 * sorted + payload`), or is the only eligible
        // layout. The wide products are exact for totals below 2^120.
        if prices.distinct > 0 || prices.sorted.is_none() {
            let rule1 = prices.dense.is_some_and(|dense| {
                dense <= prices.sorted_total
                    || (prices.distinct >= 32
                        && dense * 4 <= prices.sorted_total * 5 + prices.payload)
            });
            let only =
                prices.dense.is_some() && prices.sorted.is_none() && prices.chunked.is_none();
            assert_eq!(choice == Some(Candidate::Dense), rule1 || only);
        }
        // Determinism: the same prices give the same choice.
        assert_eq!(choice, choose_auto(prices));
    }

    /// `least` is the minimum of its present arguments.
    pub(super) fn least_is_minimum(a: u64, b: Option<u64>, c: Option<u64>) {
        let value = least(u128::from(a), b.map(u128::from), c.map(u128::from));
        let expected = [Some(a), b, c].into_iter().flatten().min().unwrap();
        assert_eq!(value, u128::from(expected));
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;
    use super::ranked_math::Prices;

    #[kani::proof]
    fn array_bytes_64_bit() {
        checks::array_bytes_matches_wide_product(kani::any(), kani::any(), checks::MAX64);
    }

    #[kani::proof]
    fn array_bytes_32_bit() {
        checks::array_bytes_matches_wide_product(kani::any(), kani::any(), checks::MAX32);
    }

    // Concrete element sizes keep `max_alloc / size` constant-folded while
    // `array_bytes_{64,32}_bit` verify the full symbolic `(u64, u16)` product.
    #[kani::proof]
    #[kani::unwind(34)]
    fn array_cap_boundaries_both_widths() {
        const SIZES: [u16; 32] = [
            0,
            1,
            2,
            3,
            4,
            5,
            6,
            7,
            8,
            12,
            16,
            24,
            32,
            40,
            48,
            56,
            64,
            72,
            104,
            128,
            192,
            256,
            384,
            512,
            1_024,
            2_048,
            4_096,
            4_097,
            8_192,
            16_384,
            32_768,
            u16::MAX,
        ];
        let mut i = 0;
        while i < SIZES.len() {
            checks::array_cap_boundaries(SIZES[i], checks::MAX64);
            checks::array_cap_boundaries(SIZES[i], checks::MAX32);
            i += 1;
        }
    }

    #[kani::proof]
    // Checked byte arithmetic of one allocation, one staging stage, the
    // production stage selections of the five-stage ledger, and the budget
    // clamp, for 64-bit and 32-bit `isize::MAX`. The longest stage has
    // eight parts.
    #[kani::unwind(10)]
    fn add_bytes_checked() {
        checks::add_bytes_is_checked(kani::any(), kani::any(), checks::MAX64);
        for max in [checks::MAX64, checks::MAX32] {
            checks::clamp_budget_bounds(kani::any(), max);
            checks::stage_sum_is_exact_and_monotone(kani::any(), kani::any(), max);
            checks::ledger_phases_nest(kani::any(), kani::any(), max);
        }
    }

    #[kani::proof]
    fn dense_rank_width() {
        checks::dense_rank_width(kani::any(), kani::any());
    }

    #[kani::proof]
    fn dense_window_covers() {
        checks::dense_window_covers(kani::any(), kani::any());
    }

    #[kani::proof]
    #[kani::unwind(65)]
    fn dense_local_rank() {
        checks::dense_local_rank_counts_lower_bits(
            kani::any(),
            kani::any(),
            kani::any(),
            kani::any(),
        );
    }

    #[kani::proof]
    fn superblock_floor() {
        checks::superblock_of_is_a_floor(kani::any());
    }

    #[kani::proof]
    fn bitmap_run_end_no_wrap() {
        checks::bitmap_run_end_fits(kani::any(), kani::any(), kani::any());
    }

    #[kani::proof]
    fn chunk_kinds() {
        checks::chunk_kind_thresholds(kani::any());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn census_totals() {
        checks::census_accounts_every_member(kani::any(), kani::any(), kani::any());
    }

    #[kani::proof]
    // `u64` chunk counts reach past `u32::MAX` slots; one symbolic branch
    // covers the 64-bit and the 32-bit allocation limit.
    fn chunked_prices() {
        let max = if kani::any::<bool>() {
            checks::MAX64
        } else {
            checks::MAX32
        };
        checks::chunked_prices_are_exact(kani::any(), kani::any(), max);
    }

    #[kani::proof]
    fn auto_choice() {
        let any_price = || -> Option<u128> {
            if kani::any() {
                Some(u128::from(kani::any::<u64>()))
            } else {
                None
            }
        };
        checks::auto_choice_is_eligible(Prices {
            distinct: u128::from(kani::any::<u32>()),
            sorted_total: u128::from(kani::any::<u64>()),
            sorted: any_price(),
            dense: any_price(),
            chunked: any_price(),
            payload: u128::from(kani::any::<u64>()),
            bitmap_or_full_members: u128::from(kani::any::<u32>()),
        });
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn least_minimum() {
        checks::least_is_minimum(kani::any(), kani::any(), kani::any());
    }
}

#[cfg(test)]
mod tests {
    use super::checks;
    use super::ranked_math::{
        ChunkCensus, Prices, RANK_BATCH, RANK_MISS, choose_auto, chunked_directory_bytes,
        chunked_rank_bytes,
    };
    use frost_integer::integer::{IntRankRepr, IntRankedKeys, IntRankedPolicy};

    #[test]
    fn batch_constants_match_the_public_contract() {
        assert_eq!(RANK_MISS, usize::MAX);
        assert_eq!(IntRankedKeys::<u64>::MISS, RANK_MISS);
        assert_eq!(RANK_BATCH, 64);
    }

    #[test]
    fn arithmetic_helpers_hold_on_boundary_inputs() {
        for max in [checks::MAX64, checks::MAX32] {
            for size in [0_u16, 1, 2, 4, 8, 16, 40, 8192, u16::MAX] {
                checks::array_cap_boundaries(size, max);
                for count in [0, 1, u64::from(u32::MAX), u64::MAX / 2, u64::MAX] {
                    checks::array_bytes_matches_wide_product(count, size, max);
                }
            }
            checks::add_bytes_is_checked(max, 0, max);
            checks::add_bytes_is_checked(max, 1, max);
            checks::add_bytes_is_checked(u128::MAX, 1, max);
            // Budget clamp: `usize::MAX` budgets on both widths, and the
            // cap-1, cap and cap+1 neighbours of the limit.
            for budget in [
                0,
                1,
                max - 1,
                max,
                max + 1,
                u128::from(u32::MAX),
                u128::from(u64::MAX),
            ] {
                checks::clamp_budget_bounds(budget, max);
            }
            // Stage totals at, just below and just above the limit.
            let third = u64::try_from(max / 3).unwrap();
            let rest = u64::try_from(max - 2 * (max / 3)).unwrap();
            for (parts, extra) in [
                ([third, third, rest], 0),
                ([third, third, rest], 1),
                ([third, third, rest - 1], 1),
                ([third, third, rest + 1], 0),
                ([u64::MAX, u64::MAX, u64::MAX], u64::MAX),
                ([0, 0, 0], 0),
            ] {
                checks::stage_sum_is_exact_and_monotone(parts, extra, max);
            }
            for (input, pairs, words, plan, accumulators) in [
                (third, third, 0, 0, rest),
                (third, third, 0, 0, rest + 1),
                (1, 2, 3, 4, 5),
                (0, 0, 0, 0, 0),
                (u64::MAX, 1, 1, 1, 1),
            ] {
                for reuses_words in [false, true] {
                    checks::ledger_phases_nest(
                        [input, pairs, words, plan, accumulators, 6, 104, 7, 8, 9],
                        reuses_words,
                        max,
                    );
                }
            }
            checks::ledger_phases_nest([u64::MAX; 10], false, max);
            checks::ledger_phases_nest([third, 0, third, 0, 0, rest, 0, 0, 0, 0], true, max);
        }
        // A 32-bit target rejects a stage that a 64-bit target accepts.
        let parts = [u128::from(u32::MAX), 0, 0];
        assert_eq!(super::ranked_math::stage_sum(&parts, checks::MAX32), None);
        assert_eq!(
            super::ranked_math::stage_sum(&parts, checks::MAX64),
            Some(u128::from(u32::MAX))
        );
        assert_eq!(
            super::ranked_math::clamp_budget(u128::from(u32::MAX), checks::MAX32),
            checks::MAX32
        );
        for distinct in [0, 1, u64::from(u32::MAX), u64::from(u32::MAX) + 1, u64::MAX] {
            for words in [0, 1, 7, 8, 9, u32::MAX] {
                checks::dense_rank_width(distinct, words);
            }
        }
        for low in [0, 63, 64, u64::MAX - 64, u64::MAX] {
            for span in [0, 1, 63, 64, u64::MAX] {
                checks::dense_window_covers(low, span);
            }
        }
        for word in [0, 1, u64::MAX, 0x8000_0000_0000_0001, 0xAAAA_AAAA_AAAA_AAAA] {
            for bit in 0..64 {
                checks::dense_local_rank_counts_lower_bits(3, 5, word, bit);
            }
        }
        for index in [0, 1, 7, 8, 9, 1_023, u32::MAX] {
            checks::superblock_of_is_a_floor(index);
        }
        for block in [0, 1, u64::MAX >> 6, u64::MAX] {
            for start in [0, 1, 62, 63] {
                for run_len in [0, 1, 62, 63] {
                    checks::bitmap_run_end_fits(block, start, run_len);
                }
            }
        }
        for members in [0, 1, 4_095, 4_096, 4_097, 65_534, 65_535] {
            checks::chunk_kind_thresholds(members);
        }
        checks::census_accounts_every_member(0, 4_096, 65_535);
        checks::census_accounts_every_member(4_095, 9_999, 1);
        let slots = u64::from(u32::MAX);
        for max in [checks::MAX64, checks::MAX32] {
            for census in [
                [slots, slots, 65_535, 0, 65_535 * 4_097],
                [3, 100, 2, 0, 10_000],
                [4, 100, 1, 2, 2 * 65_536 + 5_000],
                // One chunk past the `u32` slots: the directory is refused
                // although its 32 GiB fit a 64-bit target.
                [slots + 1, slots + 1, 0, 0, 0],
                [slots + 1, slots, 0, 1, 65_536],
            ] {
                checks::chunked_prices_are_exact(census, [8, 40], max);
            }
        }
        let past_slots = ChunkCensus {
            chunks: u128::from(u32::MAX) + 1,
            array_members: u128::from(u32::MAX) + 1,
            ..ChunkCensus::default()
        };
        assert_eq!(chunked_rank_bytes(past_slots, checks::MAX64), None);
        assert_eq!(
            chunked_directory_bytes(past_slots, checks::MAX64),
            Some((u128::from(u32::MAX) + 1) * 8)
        );
        checks::least_is_minimum(5, Some(3), None);
        checks::least_is_minimum(5, None, Some(9));
        // Rule 1 boundaries: `dense <= sorted`, `distinct` 31 and 32, and
        // `4 * dense` at and one byte above `5 * sorted + payload` (550).
        for (distinct, dense, chosen) in [
            (1, 100, true),
            (1, 101, false),
            (31, 101, false),
            (32, 101, true),
            (32, 137, true),
            (32, 138, false),
            (31, 137, false),
        ] {
            let prices = Prices {
                distinct,
                sorted_total: 100,
                sorted: Some(100),
                dense: Some(dense),
                chunked: None,
                payload: 50,
                bitmap_or_full_members: 0,
            };
            checks::auto_choice_is_eligible(prices);
            assert_eq!(
                choose_auto(prices) == Some(super::ranked_math::Candidate::Dense),
                chosen,
                "{distinct} keys, dense {dense}"
            );
        }
        // Rule 2 boundaries: `4 * chunked == 3 * sorted` and one byte above,
        // and `2 * bitmap_or_full_members == distinct` and one member below.
        for (chunked, bitmap_or_full_members, chosen) in
            [(75, 50, true), (76, 50, false), (75, 49, false)]
        {
            let prices = Prices {
                distinct: 100,
                sorted_total: 100,
                sorted: Some(100),
                dense: None,
                chunked: Some(chunked),
                payload: 0,
                bitmap_or_full_members,
            };
            checks::auto_choice_is_eligible(prices);
            assert_eq!(
                choose_auto(prices) == Some(super::ranked_math::Candidate::Chunked),
                chosen,
                "chunked {chunked}, {bitmap_or_full_members} bitmap members"
            );
        }
        for sorted in [None, Some(0), Some(100)] {
            for dense in [None, Some(0), Some(90), Some(1_000)] {
                for chunked in [None, Some(10), Some(200)] {
                    for distinct in [0, 1, 32, 100] {
                        checks::auto_choice_is_eligible(Prices {
                            distinct,
                            sorted_total: 100,
                            sorted,
                            dense,
                            chunked,
                            payload: 50,
                            bitmap_or_full_members: 60,
                        });
                    }
                }
            }
        }
    }

    /// The production crate's reported prices and choice match the shared
    /// helpers applied to the same keys.
    #[test]
    fn production_prices_match_the_shared_helpers() {
        let mut keys: Vec<u32> = (0..10_000).collect(); // bitmap chunk
        keys.extend(0x0002_0000..0x0003_0000); // full chunk
        keys.extend((0..100).map(|i| 0x0005_0000 + i * 9)); // array chunk
        let mut census = ChunkCensus::default();
        for size in [10_000, 65_536, 100] {
            census.close(size);
        }
        for policy in [
            IntRankedPolicy::auto(),
            IntRankedPolicy::sorted(),
            IntRankedPolicy::dense(),
            IntRankedPolicy::chunked(),
            IntRankedPolicy::auto().with_dense_budget(0),
        ] {
            let prices = IntRankedKeys::price_keys(&keys, policy).unwrap();
            assert_eq!(
                Some(prices.price(IntRankRepr::ChunkedDirectory).rank_bytes()),
                chunked_rank_bytes(census, checks::MAX64)
            );
            assert_eq!(
                prices.bitmap_or_full_members(),
                u64::try_from(census.bitmap_or_full_members).unwrap()
            );
            let eligible = |layout| {
                let price = prices.price(layout);
                price.is_eligible().then(|| price.total_bytes())
            };
            let sorted = prices.price(IntRankRepr::SortedZeroCost);
            let expected = choose_auto(Prices {
                distinct: u128::from(prices.distinct_keys()),
                sorted_total: sorted.total_bytes(),
                sorted: eligible(IntRankRepr::SortedZeroCost),
                dense: eligible(IntRankRepr::DenseSuperblocks),
                chunked: eligible(IntRankRepr::ChunkedDirectory),
                payload: prices.payload_bytes(),
                bitmap_or_full_members: census.bitmap_or_full_members,
            });
            if policy.layout() == frost_integer::integer::IntRankedLayout::Auto {
                let expected = match expected.unwrap() {
                    super::ranked_math::Candidate::Sorted => IntRankRepr::SortedZeroCost,
                    super::ranked_math::Candidate::Dense => IntRankRepr::DenseSuperblocks,
                    super::ranked_math::Candidate::Chunked => IntRankRepr::ChunkedDirectory,
                };
                assert_eq!(prices.selected(), expected);
            }
            let built = IntRankedKeys::try_from_keys(keys.clone(), policy).unwrap();
            assert_eq!(built.rank_repr(), prices.selected());
            assert_eq!(
                built.rank_bytes() as u128,
                prices.price(prices.selected()).rank_bytes()
            );
        }
    }
}
