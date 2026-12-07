//! Optional bounded Kani proof for `frost-adapters` dense bitset padding
//! invariants. Normal tests only type-check and exercise the property helper;
//! they are not a substitute for a successful `cargo kani`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(any(kani, test))]
mod checks {
    use alloc::vec::Vec;
    use frost::backend::fixedbitset::FixedBitSet;
    use frost::read::Cardinality;
    use frost::{FixedBitSetAdapter, FixedBitSetOps, FreezeWith, Retain};

    pub(super) fn dense_padding(left_len: usize, right_len: usize, words: [usize; 2]) {
        assert!(left_len <= 6 && right_len <= 6);
        // Bits outside the logical universes are unconstrained, including all
        // high machine-word bits. Expected membership uses a scalar bit oracle.
        let left = FixedBitSetAdapter::new(FixedBitSet::with_capacity_and_blocks(
            left_len,
            [words[0]],
        ))
        .freeze_with(Retain);
        let right = FixedBitSetAdapter::new(FixedBitSet::with_capacity_and_blocks(
            right_len,
            [words[1]],
        ))
        .freeze_with(Retain);
        let mut expected: [Vec<usize>; 4] = core::array::from_fn(|_| Vec::new());
        for position in 0..6 {
            let in_left = position < left_len && words[0] & (1 << position) != 0;
            let in_right = position < right_len && words[1] & (1 << position) != 0;
            for (set, present) in expected.iter_mut().zip([
                in_left || in_right,
                in_left && in_right,
                in_left && !in_right,
                in_left != in_right,
            ]) {
                if present {
                    set.push(position);
                }
            }
        }
        let results = [
            left.union(&right),
            left.intersection(&right),
            left.difference(&right),
            left.symmetric_difference(&right),
        ];
        let counts = [
            left.union_len(&right),
            left.intersection_len(&right),
            left.difference_len(&right),
            left.symmetric_difference_len(&right),
        ];
        let lengths = [
            left_len.max(right_len),
            left_len.min(right_len),
            left_len,
            left_len.max(right_len),
        ];
        for (index, result) in results.into_iter().enumerate() {
            assert_eq!(result.universe_len(), lengths[index]);
            assert_eq!(result.ones().collect::<Vec<_>>(), expected[index]);
            assert_eq!(counts[index], expected[index].len());
            assert_eq!(result.cardinality(), expected[index].len() as u64);
            assert!(
                result
                    .into_inner()
                    .into_inner()
                    .ones()
                    .all(|position| position < lengths[index])
            );
        }
        assert_eq!(left.is_subset(&right), expected[2].is_empty());
        assert_eq!(left.is_disjoint(&right), expected[1].is_empty());
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;

    #[kani::proof]
    #[kani::unwind(32)]
    fn dense_padding_does_not_create_members() {
        let left_len: usize = kani::any();
        let right_len: usize = kani::any();
        kani::assume(left_len <= 6 && right_len <= 6);
        checks::dense_padding(left_len, right_len, kani::any());
    }
}

#[cfg(test)]
mod tests {
    use super::checks;

    #[test]
    fn dense_padding_helper_executes_against_production_code() {
        for left_len in 0..=6 {
            for right_len in 0..=6 {
                checks::dense_padding(left_len, right_len, [usize::MAX, 0]);
                checks::dense_padding(left_len, right_len, [usize::MAX / 3, !(usize::MAX / 3)]);
            }
        }
    }
}
