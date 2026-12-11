//! Stored [`SeqSource`] bindings, re-exports of core [`SeqView`] types, and
//! stored materialization helpers ([`SeqViewMaterializeExt`]).

pub use frost_core::seq_view::{
    Concat, Empty, Leaf, Reverse, SeqNode, SeqNodeLen, SeqSource, SeqView, SeqViewIter, Slice,
    SliceIter, SliceOutOfBounds, StableMerge, StableMergeIter, Zip, ZipExact, ZipIter, empty_seq,
    seq_view,
};

use crate::adaptive::{InlineFrozenVec, InlineVec};
use crate::family::{FrozenOrderedBag, FrozenOrderedSet, FrozenVec, MutableVec};

impl<T> SeqSource for FrozenVec<T> {}
impl<T> SeqSource for MutableVec<T> {}
impl<T, const N: usize> SeqSource for InlineFrozenVec<T, N> {}
impl<T, const N: usize> SeqSource for InlineVec<T, N> {}

/// Materialization extension methods for [`SeqView`] targeting Frost's stored
/// sequence, ordered bag, and ordered set families.
pub trait SeqViewMaterializeExt<N> {
    /// Materialize this view into a [`FrozenVec`] by cloning each occurrence.
    fn to_frozen_vec<'a>(&self) -> FrozenVec<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Clone;

    /// Occurrence-count homomorphism `count: Seq(K) -> Bag(K)`.
    ///
    /// Maps concatenation `++` to additive bag sum (`count(s ++ t) ==
    /// sum(count(s), count(t))`) and preserves the first occurrence
    /// representative of each equivalence class.
    ///
    /// # Panics
    /// If the view yields more than `u64::MAX` occurrences.
    fn to_ordered_bag<'a>(&self) -> FrozenOrderedBag<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Ord + Clone;

    /// Support homomorphism `support ∘ count: Seq(K) -> Set(K)`.
    ///
    /// Maps concatenation `++` to set union and keeps the first representative
    /// of each equivalence class.
    fn to_ordered_set<'a>(&self) -> FrozenOrderedSet<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Ord + Clone;
}

impl<N> SeqViewMaterializeExt<N> for SeqView<N> {
    fn to_frozen_vec<'a>(&self) -> FrozenVec<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Clone,
    {
        self.iter().cloned().collect()
    }

    fn to_ordered_bag<'a>(&self) -> FrozenOrderedBag<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Ord + Clone,
    {
        self.iter().cloned().collect()
    }

    fn to_ordered_set<'a>(&self) -> FrozenOrderedSet<N::Item>
    where
        N: SeqNode<'a>,
        N::Item: Ord + Clone,
    {
        self.iter().cloned().collect()
    }
}
