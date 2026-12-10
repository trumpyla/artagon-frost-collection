//! Safe transparent adapters for compressed (`roaring-0_12`) and dense
//! (`fixedbitset-0_5`) bitsets.
//!
//! Bitset iterators yield member indices by value. They cannot implement
//! reference-based element capabilities because those indices are not stored
//! as addressable elements. Cardinality is separate from allocation size.
//!
//! `roaring` adapters here are gated strictly on `roaring-0_12` (never
//! `int-set`), keeping `frost-integer`'s `int-set` engine private.

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_backend, frozen_new, sealed};
use frost_core::read::{Cardinality, ElementType, SetContains, ValueElements};
use frost_core::{Eligible, FreezeWith, Frozen, Retain};

#[cfg(feature = "roaring-0_12")]
mod compressed {
    use super::{
        Adapter, AdapterRef, Cardinality, ElementType, Eligible, FreezeWith, Frozen, Retain,
        SetContains, ValueElements, frozen_backend, frozen_new, sealed,
    };
    use frost_core::write::{SetInsert, SetRemove};

    /// Transparent Frost adapter owning a [`roaring::RoaringBitmap`].
    pub type RoaringBitmapAdapter = Adapter<roaring::RoaringBitmap>;

    /// Transparent Frost adapter owning a [`roaring::RoaringTreemap`].
    pub type RoaringTreemapAdapter = Adapter<roaring::RoaringTreemap>;

    /// Set-algebra operations on frozen roaring bitmap and treemap adapters.
    ///
    /// Cardinality (`Cardinality::cardinality`), membership
    /// (`SetContains::contains`), and ascending value iteration
    /// (`ValueElements::values`) are implemented directly on `Frozen<B>`.
    pub trait RoaringSetOps: Sized {
        /// Materialize the union using the backend's container operations.
        #[must_use]
        fn union(&self, other: &Self) -> Self;

        /// Materialize the intersection using the backend's container operations.
        #[must_use]
        fn intersection(&self, other: &Self) -> Self;

        /// Materialize members of `self` absent from `other`.
        #[must_use]
        fn difference(&self, other: &Self) -> Self;

        /// Materialize members occurring in exactly one input.
        #[must_use]
        fn symmetric_difference(&self, other: &Self) -> Self;

        /// Count union members without allocating or materializing a bitmap.
        ///
        /// # Panics
        /// If the result's cardinality exceeds `u64::MAX`.
        fn union_len(&self, other: &Self) -> u64;

        /// Count intersection members without allocating or materializing a bitmap.
        fn intersection_len(&self, other: &Self) -> u64;

        /// Count members of `self` absent from `other` without allocating.
        fn difference_len(&self, other: &Self) -> u64;

        /// Count members occurring in exactly one input without allocating.
        ///
        /// # Panics
        /// If the result's cardinality exceeds `u64::MAX`.
        fn symmetric_difference_len(&self, other: &Self) -> u64;

        /// Whether every member of `self` occurs in `other`, without allocating.
        fn is_subset(&self, other: &Self) -> bool;

        /// Whether every member of `other` occurs in `self`, without allocating.
        fn is_superset(&self, other: &Self) -> bool;

        /// Whether the inputs have no common member, without allocating.
        fn is_disjoint(&self, other: &Self) -> bool;
    }

    #[inline]
    pub(super) fn union_cardinality(left: u64, right: u64, overlap: u64) -> u64 {
        (left - overlap)
            .checked_add(right)
            .expect("set cardinality exceeds u64::MAX")
    }

    #[inline]
    pub(super) fn symmetric_difference_cardinality(left: u64, right: u64, overlap: u64) -> u64 {
        (left - overlap)
            .checked_add(right - overlap)
            .expect("set cardinality exceeds u64::MAX")
    }

    macro_rules! roaring_adapter {
        ($bitmap:ident, $element:ty, $iter:ty) => {
            impl sealed::Eligible for Adapter<roaring::$bitmap> {}
            impl Eligible for Adapter<roaring::$bitmap> {}

            impl FreezeWith<Retain> for Adapter<roaring::$bitmap> {
                type Output = Frozen<Self>;

                #[inline]
                fn freeze_with(self, _: Retain) -> Self::Output {
                    frozen_new(self)
                }
            }

            impl Cardinality for Adapter<roaring::$bitmap> {
                #[inline]
                fn cardinality(&self) -> u64 {
                    self.0.len()
                }
            }

            impl Cardinality for AdapterRef<'_, roaring::$bitmap> {
                #[inline]
                fn cardinality(&self) -> u64 {
                    self.0.len()
                }
            }

            impl ElementType for Adapter<roaring::$bitmap> {
                type Item = $element;
            }

            impl ElementType for AdapterRef<'_, roaring::$bitmap> {
                type Item = $element;
            }

            impl ValueElements for Adapter<roaring::$bitmap> {
                type Values<'a> = $iter;

                #[inline]
                fn values(&self) -> Self::Values<'_> {
                    self.0.iter()
                }
            }

            impl ValueElements for AdapterRef<'_, roaring::$bitmap> {
                type Values<'a>
                    = $iter
                where
                    Self: 'a;

                #[inline]
                fn values(&self) -> Self::Values<'_> {
                    self.0.iter()
                }
            }

            impl SetContains<$element> for Adapter<roaring::$bitmap> {
                #[inline]
                fn contains(&self, value: &$element) -> bool {
                    roaring::$bitmap::contains(&self.0, *value)
                }
            }

            impl SetContains<$element> for AdapterRef<'_, roaring::$bitmap> {
                #[inline]
                fn contains(&self, value: &$element) -> bool {
                    roaring::$bitmap::contains(self.0, *value)
                }
            }

            impl SetInsert for Adapter<roaring::$bitmap> {
                #[inline]
                fn insert(&mut self, value: $element) -> bool {
                    roaring::$bitmap::insert(&mut self.0, value)
                }
            }

            impl SetRemove<$element> for Adapter<roaring::$bitmap> {
                #[inline]
                fn remove(&mut self, value: &$element) -> bool {
                    roaring::$bitmap::remove(&mut self.0, *value)
                }
            }

            impl RoaringSetOps for Frozen<Adapter<roaring::$bitmap>> {
                #[inline]
                fn union(&self, other: &Self) -> Self {
                    frozen_new(Adapter::new(
                        frozen_backend(self).inner() | frozen_backend(other).inner(),
                    ))
                }

                #[inline]
                fn intersection(&self, other: &Self) -> Self {
                    frozen_new(Adapter::new(
                        frozen_backend(self).inner() & frozen_backend(other).inner(),
                    ))
                }

                #[inline]
                fn difference(&self, other: &Self) -> Self {
                    frozen_new(Adapter::new(
                        frozen_backend(self).inner() - frozen_backend(other).inner(),
                    ))
                }

                #[inline]
                fn symmetric_difference(&self, other: &Self) -> Self {
                    frozen_new(Adapter::new(
                        frozen_backend(self).inner() ^ frozen_backend(other).inner(),
                    ))
                }

                #[inline]
                fn union_len(&self, other: &Self) -> u64 {
                    union_cardinality(
                        self.cardinality(),
                        other.cardinality(),
                        self.intersection_len(other),
                    )
                }

                #[inline]
                fn intersection_len(&self, other: &Self) -> u64 {
                    frozen_backend(self)
                        .inner()
                        .intersection_len(frozen_backend(other).inner())
                }

                #[inline]
                fn difference_len(&self, other: &Self) -> u64 {
                    frozen_backend(self)
                        .inner()
                        .difference_len(frozen_backend(other).inner())
                }

                #[inline]
                fn symmetric_difference_len(&self, other: &Self) -> u64 {
                    symmetric_difference_cardinality(
                        self.cardinality(),
                        other.cardinality(),
                        self.intersection_len(other),
                    )
                }

                #[inline]
                fn is_subset(&self, other: &Self) -> bool {
                    frozen_backend(self)
                        .inner()
                        .is_subset(frozen_backend(other).inner())
                }

                #[inline]
                fn is_superset(&self, other: &Self) -> bool {
                    frozen_backend(self)
                        .inner()
                        .is_superset(frozen_backend(other).inner())
                }

                #[inline]
                fn is_disjoint(&self, other: &Self) -> bool {
                    frozen_backend(self)
                        .inner()
                        .is_disjoint(frozen_backend(other).inner())
                }
            }
        };
    }

    roaring_adapter!(RoaringBitmap, u32, roaring::bitmap::Iter<'a>);
    roaring_adapter!(RoaringTreemap, u64, roaring::treemap::Iter<'a>);
}

#[cfg(feature = "roaring-0_12")]
pub use compressed::{RoaringBitmapAdapter, RoaringSetOps, RoaringTreemapAdapter};

#[cfg(feature = "fixedbitset-0_5")]
mod dense {
    use super::{
        Adapter, AdapterRef, Cardinality, ElementType, Eligible, FreezeWith, Frozen, Retain,
        SetContains, ValueElements, frozen_backend, frozen_new, sealed,
    };
    use fixedbitset::FixedBitSet;

    /// Transparent Frost adapter owning a [`fixedbitset::FixedBitSet`].
    pub type FixedBitSetAdapter = Adapter<FixedBitSet>;

    const WORD_BITS: usize = core::mem::size_of::<usize>() * 8;

    /// Read a boundary word, masking native padding and zero-extending beyond
    /// the logical universe. Bulk loops use slices and do not call this helper.
    #[inline]
    fn boundary_word(bits: &FixedBitSet, index: usize) -> usize {
        let full_words = bits.len() / WORD_BITS;
        match index.cmp(&full_words) {
            core::cmp::Ordering::Less => bits.as_slice()[index],
            core::cmp::Ordering::Equal => {
                let tail_bits = bits.len() % WORD_BITS;
                if tail_bits == 0 {
                    0
                } else {
                    bits.as_slice()[index] & ((1_usize << tail_bits) - 1)
                }
            }
            core::cmp::Ordering::Greater => 0,
        }
    }

    /// Combine full shared words in a straight slice loop. At most two boundary
    /// words need padding masks; between them only one source can have members.
    /// Splitting these spans removes per-word zero-extension state from the hot
    /// loop and lets iterator `fold` specialize to independent slice loops.
    #[inline]
    fn combined_words<'a, F>(
        left: &'a FixedBitSet,
        right: &'a FixedBitSet,
        universe_len: usize,
        combine: F,
    ) -> impl Iterator<Item = usize> + 'a
    where
        F: Fn(usize, usize) -> usize + Copy + 'a,
    {
        let output_full = universe_len / WORD_BITS;
        let output_words = universe_len.div_ceil(WORD_BITS);
        let shared_full = (left.len() / WORD_BITS)
            .min(right.len() / WORD_BITS)
            .min(output_full);
        let shared = left.as_slice()[..shared_full]
            .iter()
            .zip(&right.as_slice()[..shared_full])
            .map(move |(&left, &right)| combine(left, right));

        // The shorter input can end inside this word. Mask it before combining
        // so dirty native padding cannot become a member of a larger universe.
        let boundary = (shared_full < output_words).then(|| {
            combine(
                boundary_word(left, shared_full),
                boundary_word(right, shared_full),
            )
        });

        let (longer, left_is_longer) = if left.len() >= right.len() {
            (left, true)
        } else {
            (right, false)
        };
        let suffix_start = (shared_full + 1).min(output_full);
        let suffix = longer.as_slice()[suffix_start..output_full]
            .iter()
            .map(move |&word| {
                if left_is_longer {
                    combine(word, 0)
                } else {
                    combine(0, word)
                }
            });
        // If the result ends in the first boundary, it is already emitted.
        let tail =
            (output_full > shared_full && !universe_len.is_multiple_of(WORD_BITS)).then(|| {
                combine(
                    boundary_word(left, output_full),
                    boundary_word(right, output_full),
                )
            });
        shared.chain(boundary).chain(suffix).chain(tail)
    }

    #[inline]
    fn count_words(words: impl Iterator<Item = usize>) -> usize {
        // Every input word represents disjoint positions within a logical
        // universe whose length is a usize. Consequently the sum is at most
        // that universe length; per-word checked addition cannot discover an
        // overflow and would obstruct optimized popcount reduction loops.
        words.map(|word| word.count_ones() as usize).sum()
    }

    /// One or two words need no span-iterator setup. The bulk reduction retains
    /// its straight slice loops for larger logical universes.
    #[inline]
    fn combined_count<F>(
        left: &FixedBitSet,
        right: &FixedBitSet,
        universe_len: usize,
        combine: F,
    ) -> usize
    where
        F: Fn(usize, usize) -> usize + Copy,
    {
        if universe_len <= 2 * WORD_BITS {
            if universe_len == 0 {
                return 0;
            }
            let first = combine(boundary_word(left, 0), boundary_word(right, 0));
            let count = first.count_ones() as usize;
            return if universe_len <= WORD_BITS {
                count
            } else {
                count
                    + combine(boundary_word(left, 1), boundary_word(right, 1)).count_ones() as usize
            };
        }
        count_words(combined_words(left, right, universe_len, combine))
    }

    #[inline]
    fn materialize_combined<F>(
        left: &FixedBitSet,
        right: &FixedBitSet,
        universe_len: usize,
        combine: F,
    ) -> FixedBitSet
    where
        F: Fn(usize, usize) -> usize + Copy,
    {
        if universe_len == 0 {
            return FixedBitSet::with_capacity(0);
        }
        if universe_len <= 2 * WORD_BITS {
            let first = combine(boundary_word(left, 0), boundary_word(right, 0));
            if universe_len <= WORD_BITS {
                return FixedBitSet::with_capacity_and_blocks(universe_len, [first]);
            }
            let second = combine(boundary_word(left, 1), boundary_word(right, 1));
            return FixedBitSet::with_capacity_and_blocks(universe_len, [first, second]);
        }
        FixedBitSet::with_capacity_and_blocks(
            universe_len,
            combined_words(left, right, universe_len, combine),
        )
    }

    #[inline]
    fn combined_is_empty<F>(
        left: &FixedBitSet,
        right: &FixedBitSet,
        universe_len: usize,
        combine: F,
    ) -> bool
    where
        F: Fn(usize, usize) -> usize + Copy,
    {
        if universe_len <= 2 * WORD_BITS {
            return universe_len == 0
                || (combine(boundary_word(left, 0), boundary_word(right, 0)) == 0
                    && (universe_len <= WORD_BITS
                        || combine(boundary_word(left, 1), boundary_word(right, 1)) == 0));
        }
        combined_words(left, right, universe_len, combine).all(|word| word == 0)
    }

    /// Iterates over set-bit indices within a dense bitset's logical universe.
    ///
    /// Unlike the native block iterator, this excludes any nonzero padding bits
    /// supplied through block-based construction or mutable block access.
    /// It is created by [`ValueElements::values`] or [`FixedBitSetOps::ones`].
    #[derive(Clone)]
    pub struct FixedBitSetValues<'a> {
        inner: fixedbitset::Ones<'a>,
        universe_len: usize,
    }

    impl core::fmt::Debug for FixedBitSetValues<'_> {
        fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            formatter
                .debug_struct("FixedBitSetValues")
                .field("universe_len", &self.universe_len)
                .finish_non_exhaustive()
        }
    }

    impl Iterator for FixedBitSetValues<'_> {
        type Item = usize;

        #[inline]
        fn next(&mut self) -> Option<usize> {
            // Native iteration is ascending, so all remaining values are also
            // out of bounds after the first padding index is encountered.
            self.inner.next().filter(|&index| index < self.universe_len)
        }

        #[inline]
        fn size_hint(&self) -> (usize, Option<usize>) {
            (0, self.inner.size_hint().1)
        }
    }

    impl DoubleEndedIterator for FixedBitSetValues<'_> {
        #[inline]
        fn next_back(&mut self) -> Option<usize> {
            self.inner
                .by_ref()
                .rev()
                .find(|&index| index < self.universe_len)
        }
    }

    impl core::iter::FusedIterator for FixedBitSetValues<'_> {}

    impl sealed::Eligible for FixedBitSetAdapter {}
    impl Eligible for FixedBitSetAdapter {}

    impl FreezeWith<Retain> for FixedBitSetAdapter {
        type Output = Frozen<Self>;

        #[inline]
        fn freeze_with(self, _: Retain) -> Self::Output {
            frozen_new(self)
        }
    }

    impl Cardinality for FixedBitSetAdapter {
        #[inline]
        fn cardinality(&self) -> u64 {
            self.0.count_ones(..) as u64
        }
    }

    impl Cardinality for AdapterRef<'_, FixedBitSet> {
        #[inline]
        fn cardinality(&self) -> u64 {
            self.0.count_ones(..) as u64
        }
    }

    impl ElementType for FixedBitSetAdapter {
        type Item = usize;
    }

    impl ElementType for AdapterRef<'_, FixedBitSet> {
        type Item = usize;
    }

    impl ValueElements for FixedBitSetAdapter {
        type Values<'a> = FixedBitSetValues<'a>;

        #[inline]
        fn values(&self) -> Self::Values<'_> {
            FixedBitSetValues {
                inner: self.0.ones(),
                universe_len: self.0.len(),
            }
        }
    }

    impl ValueElements for AdapterRef<'_, FixedBitSet> {
        type Values<'a>
            = FixedBitSetValues<'a>
        where
            Self: 'a;

        #[inline]
        fn values(&self) -> Self::Values<'_> {
            FixedBitSetValues {
                inner: self.0.ones(),
                universe_len: self.0.len(),
            }
        }
    }

    impl SetContains<usize> for FixedBitSetAdapter {
        #[inline]
        fn contains(&self, value: &usize) -> bool {
            FixedBitSet::contains(&self.0, *value)
        }
    }

    impl SetContains<usize> for AdapterRef<'_, FixedBitSet> {
        #[inline]
        fn contains(&self, value: &usize) -> bool {
            FixedBitSet::contains(self.0, *value)
        }
    }

    /// Padding-safe universe queries and set-algebra operations on
    /// `Frozen<FixedBitSetAdapter>`.
    ///
    /// Cardinality (`Cardinality::cardinality`), membership
    /// (`SetContains::contains`), and value iteration (`ValueElements::values`)
    /// are implemented directly on `Frozen<B>`.
    pub trait FixedBitSetOps: Sized {
        /// Returns the exclusive upper bound on representable member indices.
        fn universe_len(&self) -> usize;

        /// Iterates over set-bit indices within the logical universe, excluding
        /// any nonzero padding bits outside the logical universe.
        fn ones(&self) -> FixedBitSetValues<'_>;

        /// Materialize the union with the larger input universe, ignoring and
        /// clearing padding outside each input's logical universe.
        #[must_use]
        fn union(&self, other: &Self) -> Self;

        /// Materialize the intersection with the smaller input universe.
        #[must_use]
        fn intersection(&self, other: &Self) -> Self;

        /// Materialize members of `self` absent from `other`, retaining
        /// `self`'s universe.
        #[must_use]
        fn difference(&self, other: &Self) -> Self;

        /// Materialize members occurring in exactly one input, with the larger
        /// universe.
        #[must_use]
        fn symmetric_difference(&self, other: &Self) -> Self;

        /// Count union members with word operations and no allocation.
        fn union_len(&self, other: &Self) -> usize;

        /// Count intersection members with word operations and no allocation.
        fn intersection_len(&self, other: &Self) -> usize;

        /// Count members of `self` absent from `other`, without allocating.
        fn difference_len(&self, other: &Self) -> usize;

        /// Count members occurring in exactly one input, without allocating.
        fn symmetric_difference_len(&self, other: &Self) -> usize;

        /// Whether every logical member of `self` occurs in `other`.
        fn is_subset(&self, other: &Self) -> bool;

        /// Whether every logical member of `other` occurs in `self`.
        fn is_superset(&self, other: &Self) -> bool;

        /// Whether the inputs have no logical member in common.
        fn is_disjoint(&self, other: &Self) -> bool;
    }

    impl FixedBitSetOps for Frozen<FixedBitSetAdapter> {
        #[inline]
        fn universe_len(&self) -> usize {
            frozen_backend(self).inner().len()
        }

        #[inline]
        fn ones(&self) -> FixedBitSetValues<'_> {
            ValueElements::values(frozen_backend(self))
        }

        #[inline]
        fn union(&self, other: &Self) -> Self {
            let universe_len = self.universe_len().max(other.universe_len());
            frozen_new(Adapter::new(materialize_combined(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                universe_len,
                |a, b| a | b,
            )))
        }

        #[inline]
        fn intersection(&self, other: &Self) -> Self {
            let universe_len = self.universe_len().min(other.universe_len());
            frozen_new(Adapter::new(materialize_combined(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                universe_len,
                |a, b| a & b,
            )))
        }

        #[inline]
        fn difference(&self, other: &Self) -> Self {
            let universe_len = self.universe_len();
            frozen_new(Adapter::new(materialize_combined(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                universe_len,
                |a, b| a & !b,
            )))
        }

        #[inline]
        fn symmetric_difference(&self, other: &Self) -> Self {
            let universe_len = self.universe_len().max(other.universe_len());
            frozen_new(Adapter::new(materialize_combined(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                universe_len,
                |a, b| a ^ b,
            )))
        }

        #[inline]
        fn union_len(&self, other: &Self) -> usize {
            combined_count(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                self.universe_len().max(other.universe_len()),
                |a, b| a | b,
            )
        }

        #[inline]
        fn intersection_len(&self, other: &Self) -> usize {
            combined_count(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                self.universe_len().min(other.universe_len()),
                |a, b| a & b,
            )
        }

        #[inline]
        fn difference_len(&self, other: &Self) -> usize {
            combined_count(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                self.universe_len(),
                |a, b| a & !b,
            )
        }

        #[inline]
        fn symmetric_difference_len(&self, other: &Self) -> usize {
            combined_count(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                self.universe_len().max(other.universe_len()),
                |a, b| a ^ b,
            )
        }

        #[inline]
        fn is_subset(&self, other: &Self) -> bool {
            combined_is_empty(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                self.universe_len(),
                |a, b| a & !b,
            )
        }

        #[inline]
        fn is_superset(&self, other: &Self) -> bool {
            other.is_subset(self)
        }

        #[inline]
        fn is_disjoint(&self, other: &Self) -> bool {
            combined_is_empty(
                frozen_backend(self).inner(),
                frozen_backend(other).inner(),
                self.universe_len().min(other.universe_len()),
                |a, b| a & b,
            )
        }
    }
}

#[cfg(feature = "fixedbitset-0_5")]
pub use dense::{FixedBitSetAdapter, FixedBitSetOps, FixedBitSetValues};

#[cfg(all(test, feature = "roaring-0_12"))]
mod cardinality_tests {
    use super::compressed::{symmetric_difference_cardinality, union_cardinality};

    #[test]
    fn overlap_prevents_spurious_intermediate_overflow() {
        assert_eq!(union_cardinality(u64::MAX, u64::MAX, u64::MAX), u64::MAX);
        assert_eq!(union_cardinality(u64::MAX, 3, 3), u64::MAX);
        assert_eq!(
            symmetric_difference_cardinality(u64::MAX, u64::MAX, u64::MAX),
            0,
        );
        assert_eq!(
            symmetric_difference_cardinality(u64::MAX, u64::MAX, u64::MAX - 1),
            2,
        );
    }

    #[test]
    #[should_panic(expected = "set cardinality exceeds u64::MAX")]
    fn union_rejects_actual_cardinality_overflow() {
        union_cardinality(u64::MAX, 1, 0);
    }

    #[test]
    #[should_panic(expected = "set cardinality exceeds u64::MAX")]
    fn symmetric_difference_rejects_actual_cardinality_overflow() {
        symmetric_difference_cardinality(u64::MAX, 1, 0);
    }
}
