//! Optional bounded Kani proofs for `frost-stored` ordered set algebra and
//! sorted-unique validation. Normal tests only type-check and exercise the
//! property helpers; they are not a substitute for a successful `cargo kani`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

// `SET-REP` and `SET-BOOLEAN` refinement on the real ordered merge kernels.
#[cfg(any(kani, test))]
mod set_laws;

#[cfg(any(kani, test))]
mod checks {
    use alloc::vec::Vec;
    use frost::family::FrozenOrderedSet;

    pub(super) const KEYS: u8 = 4;
    const MAX_ELEMENTS: usize = KEYS as usize;
    const MASK_LIMIT: u8 = 1 << KEYS;

    fn expected_members(mask: u8) -> ([u8; MAX_ELEMENTS], usize) {
        let mut values = [0_u8; MAX_ELEMENTS];
        let mut len = 0;
        for bit in 0..KEYS {
            if mask & (1 << bit) != 0 {
                values[len] = bit;
                len += 1;
            }
        }
        (values, len)
    }

    fn collect_members(iter: impl Iterator<Item = u8>) -> ([u8; MAX_ELEMENTS], usize) {
        let mut values = [0_u8; MAX_ELEMENTS];
        let mut len = 0;
        for value in iter {
            assert!(
                len < MAX_ELEMENTS,
                "ordered set operation exceeded four-element domain",
            );
            values[len] = value;
            len += 1;
        }
        (values, len)
    }

    /// Builds a frozen set from a fixed-size strictly ascending array so both
    /// the backing allocation size and slice length `N` stay concrete during
    /// symbolic execution, avoiding symbolic `Vec` growth/reallocation and
    /// unreachable `SEEK_RATIO = 32` galloping branches.
    pub(super) fn fixed_ordered_set<const N: usize>(values: [u8; N]) -> (FrozenOrderedSet<u8>, u8) {
        let mut mask = 0_u8;
        let mut index = 0;
        while index < N {
            assert!(values[index] < KEYS);
            if index > 0 {
                assert!(values[index - 1] < values[index]);
            }
            mask |= 1 << values[index];
            index += 1;
        }
        let set = match FrozenOrderedSet::try_from_sorted_unique(Vec::from(values)) {
            Ok(set) => set,
            Err(_) => panic!("strictly ascending fixed array must be accepted"),
        };
        assert_eq!(set.len(), N);
        assert_eq!(set.as_slice(), &values);
        (set, mask)
    }

    pub(super) fn check_ordered_pair(
        left: &FrozenOrderedSet<u8>,
        left_mask: u8,
        right: &FrozenOrderedSet<u8>,
        right_mask: u8,
    ) {
        assert!(left_mask < MASK_LIMIT && right_mask < MASK_LIMIT);
        let expected = [
            left_mask | right_mask,
            left_mask & right_mask,
            left_mask & !right_mask,
            left_mask ^ right_mask,
        ];
        let actual = [
            collect_members(left.union(right).copied()),
            collect_members(left.intersection(right).copied()),
            collect_members(left.difference(right).copied()),
            collect_members(left.symmetric_difference(right).copied()),
        ];
        let counts = [
            left.union_len(right),
            left.intersection_len(right),
            left.difference_len(right),
            left.symmetric_difference_len(right),
        ];
        for index in 0..4 {
            let expected_set = expected_members(expected[index]);
            assert_eq!(actual[index], expected_set);
            assert_eq!(counts[index], actual[index].1);
        }
        assert_eq!(left.is_subset(right), left_mask & !right_mask == 0);
        assert_eq!(left.is_superset(right), right_mask & !left_mask == 0);
        assert_eq!(left.is_disjoint(right), left_mask & right_mask == 0);
    }

    pub(super) fn ordered_fixed_matrix(
        left_1: [u8; 1],
        left_2: [u8; 2],
        left_3: [u8; 3],
        right_1: [u8; 1],
        right_2: [u8; 2],
        right_3: [u8; 3],
    ) {
        let lefts = [
            fixed_ordered_set([]),
            fixed_ordered_set(left_1),
            fixed_ordered_set(left_2),
            fixed_ordered_set(left_3),
            fixed_ordered_set([0, 1, 2, 3]),
        ];
        let rights = [
            fixed_ordered_set([]),
            fixed_ordered_set(right_1),
            fixed_ordered_set(right_2),
            fixed_ordered_set(right_3),
            fixed_ordered_set([0, 1, 2, 3]),
        ];
        for (left, left_mask) in &lefts {
            for (right, right_mask) in &rights {
                check_ordered_pair(left, *left_mask, right, *right_mask);
            }
        }
    }

    pub(super) fn sorted_validation(values: [u8; 4], len: usize) {
        assert!(len <= 4);
        let input = Vec::from(&values[..len]);
        let first_invalid = (1..len).find(|&index| values[index - 1] >= values[index]);
        match FrozenOrderedSet::try_from_sorted_unique(input) {
            Ok(set) => {
                assert_eq!(first_invalid, None);
                assert_eq!(set.as_slice(), &values[..len]);
            }
            Err(rejected) => {
                assert_eq!(Some(rejected.error.index), first_invalid);
                assert_eq!(rejected.input, &values[..len]);
            }
        }
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;

    fn symbolic_sorted_1() -> [u8; 1] {
        let values: [u8; 1] = kani::any();
        kani::assume(values[0] < checks::KEYS);
        values
    }

    fn symbolic_sorted_2() -> [u8; 2] {
        let values: [u8; 2] = kani::any();
        kani::assume(values[0] < values[1] && values[1] < checks::KEYS);
        values
    }

    fn symbolic_sorted_3() -> [u8; 3] {
        let values: [u8; 3] = kani::any();
        kani::assume(values[0] < values[1] && values[1] < values[2] && values[2] < checks::KEYS);
        values
    }

    // Partitioning the 16 subsets of `{0, 1, 2, 3}` by concrete cardinality
    // `0..=4` gives every operand a fixed-size `[u8; N]` allocation and concrete
    // slice length while symbolically covering all `16 * 16 = 256` subset pairs.
    // Merge loops over two `<= 4`-element slices run at most `4 + 4 - 1 = 7`
    // body iterations (8 condition checks), calibrated under `unwind(9)`.
    #[kani::proof]
    #[kani::unwind(9)]
    fn ordered_set_algebra() {
        checks::ordered_fixed_matrix(
            symbolic_sorted_1(),
            symbolic_sorted_2(),
            symbolic_sorted_3(),
            symbolic_sorted_1(),
            symbolic_sorted_2(),
            symbolic_sorted_3(),
        );
    }

    #[kani::proof]
    #[kani::unwind(16)]
    fn sorted_constructor_preserves_or_rejects_input() {
        let len: usize = kani::any();
        kani::assume(len <= 4);
        checks::sorted_validation(kani::any(), len);
    }
}

#[cfg(test)]
mod tests {
    use super::checks;
    use frost::family::FrozenOrderedSet;

    fn set_for_mask(mask: u8) -> FrozenOrderedSet<u8> {
        let (set, built_mask) = match mask {
            0b0000 => checks::fixed_ordered_set([]),
            0b0001 => checks::fixed_ordered_set([0]),
            0b0010 => checks::fixed_ordered_set([1]),
            0b0011 => checks::fixed_ordered_set([0, 1]),
            0b0100 => checks::fixed_ordered_set([2]),
            0b0101 => checks::fixed_ordered_set([0, 2]),
            0b0110 => checks::fixed_ordered_set([1, 2]),
            0b0111 => checks::fixed_ordered_set([0, 1, 2]),
            0b1000 => checks::fixed_ordered_set([3]),
            0b1001 => checks::fixed_ordered_set([0, 3]),
            0b1010 => checks::fixed_ordered_set([1, 3]),
            0b1011 => checks::fixed_ordered_set([0, 1, 3]),
            0b1100 => checks::fixed_ordered_set([2, 3]),
            0b1101 => checks::fixed_ordered_set([0, 2, 3]),
            0b1110 => checks::fixed_ordered_set([1, 2, 3]),
            0b1111 => checks::fixed_ordered_set([0, 1, 2, 3]),
            _ => panic!("mask out of four-bit domain"),
        };
        assert_eq!(built_mask, mask);
        set
    }

    #[test]
    fn property_helpers_execute_against_production_code() {
        let sets: [FrozenOrderedSet<u8>; 16] =
            core::array::from_fn(|mask| set_for_mask(mask as u8));
        for (left_mask, left) in sets.iter().enumerate() {
            for (right_mask, right) in sets.iter().enumerate() {
                checks::check_ordered_pair(left, left_mask as u8, right, right_mask as u8);
            }
        }

        let singletons = [[0], [1], [2], [3]];
        let pairs = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
        let triples = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
        for &l1 in &singletons {
            for &r1 in &singletons {
                checks::ordered_fixed_matrix(l1, pairs[0], triples[0], r1, pairs[5], triples[3]);
            }
        }
        for &l2 in &pairs {
            for &r2 in &pairs {
                checks::ordered_fixed_matrix([0], l2, triples[1], [3], r2, triples[2]);
            }
        }
        for &l3 in &triples {
            for &r3 in &triples {
                checks::ordered_fixed_matrix([1], pairs[2], l3, [2], pairs[3], r3);
            }
        }

        for len in 0..=4 {
            for a in 0..checks::KEYS {
                for b in 0..checks::KEYS {
                    for c in 0..checks::KEYS {
                        for d in 0..checks::KEYS {
                            checks::sorted_validation([a, b, c, d], len);
                        }
                    }
                }
            }
        }
    }
}
