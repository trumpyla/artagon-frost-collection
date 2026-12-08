//! Optional bounded Kani proof for `frost-adapters` dense bitset padding
//! invariants. Normal tests only type-check and exercise the property helper;
//! they are not a substitute for a successful `cargo kani`.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    use frost::backend::fixedbitset::FixedBitSet;
    use frost::read::Cardinality;
    use frost::{FixedBitSetAdapter, FixedBitSetOps, FreezeWith, Frozen, Retain};

    pub(super) const MAX_LEN: usize = 6;

    /// Builds a frozen `FixedBitSetAdapter` with a compile-time concrete
    /// logical length `LEN` (`0` words when `LEN == 0`, `1` word retaining all
    /// high padding bits of `word` when `1 <= LEN <= MAX_LEN`), eliminating
    /// symbolic-length `Vec` allocations during model checking.
    pub(super) fn build_fixed_bitset<const LEN: usize>(word: usize) -> Frozen<FixedBitSetAdapter> {
        let bits = if LEN == 0 {
            FixedBitSet::new()
        } else {
            FixedBitSet::with_capacity_and_blocks(LEN, [word])
        };
        FixedBitSetAdapter::new(bits).freeze_with(Retain)
    }

    fn collect_ones(iter: impl Iterator<Item = usize>) -> ([usize; MAX_LEN], usize) {
        let mut positions = [0_usize; MAX_LEN];
        let mut len = 0;
        for position in iter {
            assert!(
                len < MAX_LEN,
                "dense bitset yielded more members than bounded logical universe",
            );
            positions[len] = position;
            len += 1;
        }
        (positions, len)
    }

    pub(super) fn check_dense_padding_pair(
        left: &Frozen<FixedBitSetAdapter>,
        left_len: usize,
        right: &Frozen<FixedBitSetAdapter>,
        right_len: usize,
        words: [usize; 2],
    ) {
        assert!(left_len <= MAX_LEN && right_len <= MAX_LEN);
        // Bits outside the logical universes are unconstrained, including all
        // high machine-word bits. Expected membership uses a scalar bit oracle
        // accumulated in fixed-size stack arrays with zero heap allocation.
        let mut expected = [([0_usize; MAX_LEN], 0_usize); 4];
        for position in 0..MAX_LEN {
            let in_left = position < left_len && words[0] & (1 << position) != 0;
            let in_right = position < right_len && words[1] & (1 << position) != 0;
            let memberships = [
                in_left || in_right,
                in_left && in_right,
                in_left && !in_right,
                in_left != in_right,
            ];
            for index in 0..4 {
                if memberships[index] {
                    let len = expected[index].1;
                    expected[index].0[len] = position;
                    expected[index].1 = len + 1;
                }
            }
        }
        let results = [
            left.union(right),
            left.intersection(right),
            left.difference(right),
            left.symmetric_difference(right),
        ];
        let counts = [
            left.union_len(right),
            left.intersection_len(right),
            left.difference_len(right),
            left.symmetric_difference_len(right),
        ];
        let lengths = [
            left_len.max(right_len),
            left_len.min(right_len),
            left_len,
            left_len.max(right_len),
        ];
        for (index, result) in results.into_iter().enumerate() {
            assert_eq!(result.universe_len(), lengths[index]);
            assert_eq!(collect_ones(result.ones()), expected[index]);
            assert_eq!(counts[index], expected[index].1);
            assert_eq!(result.cardinality(), expected[index].1 as u64);
            assert!(
                result
                    .into_inner()
                    .into_inner()
                    .ones()
                    .all(|position| position < lengths[index])
            );
        }
        assert_eq!(left.is_subset(right), expected[2].1 == 0);
        assert_eq!(left.is_superset(right), right.is_subset(left));
        assert_eq!(left.is_disjoint(right), expected[1].1 == 0);
    }

    pub(super) fn dense_padding_all_lengths(words: [usize; 2]) {
        let lefts = [
            build_fixed_bitset::<0>(words[0]),
            build_fixed_bitset::<1>(words[0]),
            build_fixed_bitset::<2>(words[0]),
            build_fixed_bitset::<3>(words[0]),
            build_fixed_bitset::<4>(words[0]),
            build_fixed_bitset::<5>(words[0]),
            build_fixed_bitset::<6>(words[0]),
        ];
        let rights = [
            build_fixed_bitset::<0>(words[1]),
            build_fixed_bitset::<1>(words[1]),
            build_fixed_bitset::<2>(words[1]),
            build_fixed_bitset::<3>(words[1]),
            build_fixed_bitset::<4>(words[1]),
            build_fixed_bitset::<5>(words[1]),
            build_fixed_bitset::<6>(words[1]),
        ];
        for (left_len, left) in lefts.iter().enumerate() {
            for (right_len, right) in rights.iter().enumerate() {
                check_dense_padding_pair(left, left_len, right, right_len, words);
            }
        }
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;

    // Concrete logical lengths `0..=6` pair zero-word (`0`) and fixed one-word
    // (`1..=6`) allocations across all 49 length combinations with two full
    // symbolic machine words. Loops traverse `0..7` (7 body steps, 8 checks)
    // and at most `MAX_LEN = 6` set bits (6 body steps, 7 checks), calibrated
    // under `unwind(9)`.
    #[kani::proof]
    #[kani::unwind(9)]
    fn dense_padding_does_not_create_members() {
        checks::dense_padding_all_lengths(kani::any());
    }
}

#[cfg(test)]
mod tests {
    use super::checks;

    #[test]
    fn dense_padding_helper_executes_against_production_code() {
        let boundary_words = [
            [usize::MAX, 0],
            [0, usize::MAX],
            [usize::MAX, usize::MAX],
            [usize::MAX / 3, !(usize::MAX / 3)],
            [!0_usize << checks::MAX_LEN, (!0_usize << 1) ^ 1],
        ];
        for words in boundary_words {
            checks::dense_padding_all_lengths(words);
        }

        // Exhaustively verify all 64 x 64 six-bit membership masks with all
        // high padding bits set above `MAX_LEN` across asymmetric and equal
        // zero-word / one-word length pairs.
        let dirty_high = !((1_usize << checks::MAX_LEN) - 1);
        for left_mask in 0..(1_usize << checks::MAX_LEN) {
            let lw = left_mask | dirty_high;
            let l0 = checks::build_fixed_bitset::<0>(lw);
            let l3 = checks::build_fixed_bitset::<3>(lw);
            let l6 = checks::build_fixed_bitset::<6>(lw);
            for right_mask in 0..(1_usize << checks::MAX_LEN) {
                let rw = right_mask | dirty_high;
                let r0 = checks::build_fixed_bitset::<0>(rw);
                let r5 = checks::build_fixed_bitset::<5>(rw);
                let r6 = checks::build_fixed_bitset::<6>(rw);
                checks::check_dense_padding_pair(&l0, 0, &r5, 5, [lw, rw]);
                checks::check_dense_padding_pair(&l3, 3, &r0, 0, [lw, rw]);
                checks::check_dense_padding_pair(&l3, 3, &r5, 5, [lw, rw]);
                checks::check_dense_padding_pair(&l6, 6, &r6, 6, [lw, rw]);
            }
        }
    }
}
