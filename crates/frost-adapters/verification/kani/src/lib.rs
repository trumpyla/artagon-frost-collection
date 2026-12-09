//! Bounded Kani proofs for dense bitset padding. The native test exercises the
//! same operation checks against the production adapter.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    use frost::backend::fixedbitset::FixedBitSet;
    use frost::read::Cardinality;
    use frost::{FixedBitSetAdapter, FixedBitSetOps, FreezeWith, Frozen, Retain};

    #[cfg(test)]
    pub(super) const MAX_LEN: usize = 6;
    #[cfg(kani)]
    pub(super) const KANI_MAX_LEN: usize = 4;

    /// Builds a frozen `FixedBitSetAdapter` with a compile-time concrete
    /// logical length `LEN` (`0` words when `LEN == 0`, `1` word retaining all
    /// high padding bits of `word` when `1 <= LEN <= MAX_LEN`), eliminating
    /// symbolic-length `Vec` allocations during model checking.
    fn build_fixed_bitset<const LEN: usize>(word: usize) -> Frozen<FixedBitSetAdapter> {
        let bits = if LEN == 0 {
            FixedBitSet::new()
        } else {
            FixedBitSet::with_capacity_and_blocks(LEN, [word])
        };
        FixedBitSetAdapter::new(bits).freeze_with(Retain)
    }

    pub(super) struct Operand {
        set: Frozen<FixedBitSetAdapter>,
        len: usize,
        members: usize,
    }

    impl Operand {
        #[cfg(test)]
        pub(super) fn new(len: usize, word: usize) -> Self {
            // The input keeps arbitrary padding. Only the scalar oracle masks it.
            let set = match len {
                0 => build_fixed_bitset::<0>(word),
                1 => build_fixed_bitset::<1>(word),
                2 => build_fixed_bitset::<2>(word),
                3 => build_fixed_bitset::<3>(word),
                4 => build_fixed_bitset::<4>(word),
                5 => build_fixed_bitset::<5>(word),
                6 => build_fixed_bitset::<6>(word),
                _ => panic!("length exceeds bounded universe"),
            };
            Self {
                set,
                len,
                members: word & ((1 << len) - 1),
            }
        }

        #[cfg(kani)]
        pub(super) fn new_kani(len: usize, word: usize) -> Self {
            // Keep five concrete lengths (0..=4) so CBMC merges 25 fixed-size
            // operand pairs instead of 49 while preserving arbitrary dirty high
            // padding bits in `len..usize::BITS`.
            let set = match len {
                0 => build_fixed_bitset::<0>(word),
                1 => build_fixed_bitset::<1>(word),
                2 => build_fixed_bitset::<2>(word),
                3 => build_fixed_bitset::<3>(word),
                4 => build_fixed_bitset::<4>(word),
                _ => panic!("length exceeds Kani bounded universe"),
            };
            Self {
                set,
                len,
                members: word & ((1 << len) - 1),
            }
        }
    }

    fn check_result(result: Frozen<FixedBitSetAdapter>, count: usize, len: usize, members: usize) {
        assert_eq!(result.universe_len(), len);
        let mut observed = 0_usize;
        let mut prev: Option<usize> = None;
        for bit in result.ones() {
            assert!(bit < len);
            if let Some(last) = prev {
                assert!(bit > last);
            }
            observed |= 1_usize << bit;
            prev = Some(bit);
        }
        assert_eq!(observed, members);
        assert_eq!(count, members.count_ones() as usize);
        assert_eq!(result.cardinality(), u64::from(members.count_ones()));

        // Inspect the underlying word too: logical iteration can hide dirty padding.
        let raw = result.into_inner().into_inner();
        if len == 0 {
            assert!(raw.as_slice().is_empty());
        } else {
            assert_eq!(raw.as_slice(), &[members]);
        }
    }

    pub(super) fn union(left: &Operand, right: &Operand) {
        check_result(
            left.set.union(&right.set),
            left.set.union_len(&right.set),
            left.len.max(right.len),
            left.members | right.members,
        );
    }

    pub(super) fn intersection(left: &Operand, right: &Operand) {
        check_result(
            left.set.intersection(&right.set),
            left.set.intersection_len(&right.set),
            left.len.min(right.len),
            left.members & right.members,
        );
    }

    pub(super) fn difference(left: &Operand, right: &Operand) {
        check_result(
            left.set.difference(&right.set),
            left.set.difference_len(&right.set),
            left.len,
            left.members & !right.members,
        );
    }

    pub(super) fn symmetric_difference(left: &Operand, right: &Operand) {
        check_result(
            left.set.symmetric_difference(&right.set),
            left.set.symmetric_difference_len(&right.set),
            left.len.max(right.len),
            left.members ^ right.members,
        );
    }

    pub(super) fn relations(left: &Operand, right: &Operand) {
        assert_eq!(
            left.set.is_subset(&right.set),
            left.members & !right.members == 0
        );
        assert_eq!(
            left.set.is_superset(&right.set),
            right.members & !left.members == 0
        );
        assert_eq!(
            left.set.is_disjoint(&right.set),
            left.members & right.members == 0
        );
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;

    fn symbolic_pair() -> (checks::Operand, checks::Operand) {
        let lengths: [u8; 2] = kani::any();
        kani::assume(
            usize::from(lengths[0]) <= checks::KANI_MAX_LEN
                && usize::from(lengths[1]) <= checks::KANI_MAX_LEN,
        );
        let words: [usize; 2] = kani::any();
        (
            checks::Operand::new_kani(usize::from(lengths[0]), words[0]),
            checks::Operand::new_kani(usize::from(lengths[1]), words[1]),
        )
    }

    // One pair of at most four active bits plus unconstrained high padding
    // bits per proof, including the final single-iterator membership check.
    #[kani::proof]
    #[kani::unwind(7)]
    fn dense_padding_union() {
        let (left, right) = symbolic_pair();
        checks::union(&left, &right);
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn dense_padding_intersection() {
        let (left, right) = symbolic_pair();
        checks::intersection(&left, &right);
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn dense_padding_difference() {
        let (left, right) = symbolic_pair();
        checks::difference(&left, &right);
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn dense_padding_symmetric_difference() {
        let (left, right) = symbolic_pair();
        checks::symmetric_difference(&left, &right);
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn dense_padding_relations() {
        let (left, right) = symbolic_pair();
        checks::relations(&left, &right);
    }
}

#[cfg(test)]
mod tests {
    use super::checks;

    fn check_pair(left: &checks::Operand, right: &checks::Operand) {
        checks::union(left, right);
        checks::intersection(left, right);
        checks::difference(left, right);
        checks::symmetric_difference(left, right);
        checks::relations(left, right);
    }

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
            for left_len in 0..=checks::MAX_LEN {
                let left = checks::Operand::new(left_len, words[0]);
                for right_len in 0..=checks::MAX_LEN {
                    check_pair(&left, &checks::Operand::new(right_len, words[1]));
                }
            }
        }

        // Exhaustively verify all 64 x 64 six-bit membership masks with all
        // high padding bits set above `MAX_LEN` across asymmetric and equal
        // zero-word / one-word length pairs.
        let dirty_high = !((1_usize << checks::MAX_LEN) - 1);
        for left_mask in 0..(1_usize << checks::MAX_LEN) {
            let lw = left_mask | dirty_high;
            let l0 = checks::Operand::new(0, lw);
            let l3 = checks::Operand::new(3, lw);
            let l6 = checks::Operand::new(6, lw);
            for right_mask in 0..(1_usize << checks::MAX_LEN) {
                let rw = right_mask | dirty_high;
                let r0 = checks::Operand::new(0, rw);
                let r5 = checks::Operand::new(5, rw);
                let r6 = checks::Operand::new(6, rw);
                check_pair(&l0, &r5);
                check_pair(&l3, &r0);
                check_pair(&l3, &r5);
                check_pair(&l6, &r6);
            }
        }
    }
}
