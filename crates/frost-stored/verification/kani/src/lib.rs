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

    fn members(mask: u8) -> Vec<u8> {
        (0..4).filter(|bit| mask & (1 << bit) != 0).collect()
    }

    pub(super) fn ordered_masks(left_mask: u8, right_mask: u8) {
        assert!(left_mask < 16 && right_mask < 16);
        let left = FrozenOrderedSet::try_from_sorted_unique(members(left_mask)).unwrap();
        let right = FrozenOrderedSet::try_from_sorted_unique(members(right_mask)).unwrap();
        let expected = [
            left_mask | right_mask,
            left_mask & right_mask,
            left_mask & !right_mask,
            left_mask ^ right_mask,
        ];
        let actual = [
            left.union(&right).copied().collect::<Vec<_>>(),
            left.intersection(&right).copied().collect(),
            left.difference(&right).copied().collect(),
            left.symmetric_difference(&right).copied().collect(),
        ];
        let counts = [
            left.union_len(&right),
            left.intersection_len(&right),
            left.difference_len(&right),
            left.symmetric_difference_len(&right),
        ];
        for index in 0..4 {
            assert_eq!(actual[index], members(expected[index]));
            assert_eq!(counts[index], actual[index].len());
        }
        assert_eq!(left.is_subset(&right), left_mask & !right_mask == 0);
        assert_eq!(left.is_superset(&right), right_mask & !left_mask == 0);
        assert_eq!(left.is_disjoint(&right), left_mask & right_mask == 0);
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
    #[kani::unwind(16)]
    fn ordered_set_algebra() {
        let left: u8 = kani::any();
        let right: u8 = kani::any();
        kani::assume(left < 16 && right < 16);
        checks::ordered_masks(left, right);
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
        for left in 0..16 {
            for right in 0..16 {
                checks::ordered_masks(left, right);
            }
        }
        for len in 0..=4 {
            checks::sorted_validation([0, 1, 2, 3], len);
            checks::sorted_validation([1, 0, 1, 0], len);
        }
    }
}
