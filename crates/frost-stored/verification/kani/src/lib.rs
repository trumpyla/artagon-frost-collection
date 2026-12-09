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

    fn set_for_mask(mask: u8) -> FrozenOrderedSet<u8> {
        let (set, built_mask) = match mask {
            0b0000 => fixed_ordered_set([]),
            0b0001 => fixed_ordered_set([0]),
            0b0010 => fixed_ordered_set([1]),
            0b0011 => fixed_ordered_set([0, 1]),
            0b0100 => fixed_ordered_set([2]),
            0b0101 => fixed_ordered_set([0, 2]),
            0b0110 => fixed_ordered_set([1, 2]),
            0b0111 => fixed_ordered_set([0, 1, 2]),
            0b1000 => fixed_ordered_set([3]),
            0b1001 => fixed_ordered_set([0, 3]),
            0b1010 => fixed_ordered_set([1, 3]),
            0b1011 => fixed_ordered_set([0, 1, 3]),
            0b1100 => fixed_ordered_set([2, 3]),
            0b1101 => fixed_ordered_set([0, 2, 3]),
            0b1110 => fixed_ordered_set([1, 2, 3]),
            0b1111 => fixed_ordered_set([0, 1, 2, 3]),
            _ => panic!("mask out of four-bit domain"),
        };
        assert_eq!(built_mask, mask);
        set
    }

    fn check_members(iter: impl Iterator<Item = u8>, count: usize, mask: u8) {
        let expected = expected_members(mask);
        assert_eq!(collect_members(iter), expected);
        assert_eq!(count, expected.1);
    }

    pub(super) fn union([a, b]: [u8; 2]) {
        let left = set_for_mask(a);
        let right = set_for_mask(b);
        check_members(left.union(&right).copied(), left.union_len(&right), a | b);
    }

    pub(super) fn symmetric_difference([a, b]: [u8; 2]) {
        let left = set_for_mask(a);
        let right = set_for_mask(b);
        check_members(
            left.symmetric_difference(&right).copied(),
            left.symmetric_difference_len(&right),
            a ^ b,
        );
    }

    pub(super) fn intersection([a, b]: [u8; 2]) {
        let left = set_for_mask(a);
        let right = set_for_mask(b);
        check_members(
            left.intersection(&right).copied(),
            left.intersection_len(&right),
            a & b,
        );
    }

    pub(super) fn difference([a, b]: [u8; 2]) {
        let left = set_for_mask(a);
        let right = set_for_mask(b);
        check_members(
            left.difference(&right).copied(),
            left.difference_len(&right),
            a & !b,
        );
    }

    pub(super) fn relations([a, b]: [u8; 2]) {
        let left = set_for_mask(a);
        let right = set_for_mask(b);
        assert_eq!(left.is_subset(&right), a & !b == 0);
        assert_eq!(left.is_superset(&right), b & !a == 0);
        assert_eq!(left.is_disjoint(&right), a & b == 0);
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

    #[kani::proof]
    #[kani::unwind(9)]
    fn ordered_set_algebra_union() {
        let masks: [u8; 2] = kani::any();
        kani::assume(masks[0] < 16 && masks[1] < 16);
        checks::union(masks);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn ordered_set_algebra_symmetric_difference() {
        let masks: [u8; 2] = kani::any();
        kani::assume(masks[0] < 16 && masks[1] < 16);
        checks::symmetric_difference(masks);
    }

    // Concrete masks keep operand lengths known at the strategy selection,
    // as in set_laws. Each harness covers all 64 pairs in the three-key domain.
    fn every_three_key_pair(check: impl Fn([u8; 2])) {
        const KEYS: u8 = 3;
        for left in 0..1 << KEYS {
            for right in 0..1 << KEYS {
                check([left, right]);
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn ordered_set_algebra_intersection() {
        every_three_key_pair(checks::intersection);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn ordered_set_algebra_difference() {
        every_three_key_pair(checks::difference);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn ordered_set_algebra_relations() {
        every_three_key_pair(checks::relations);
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

    #[test]
    fn property_helpers_execute_against_production_code() {
        for a in 0..1 << checks::KEYS {
            for b in 0..1 << checks::KEYS {
                checks::union([a, b]);
                checks::symmetric_difference([a, b]);
                checks::intersection([a, b]);
                checks::difference([a, b]);
                checks::relations([a, b]);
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
