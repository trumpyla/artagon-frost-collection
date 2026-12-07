//! `rayon` 1.x (feature `rayon-1`) for [`Frozen<B>`].

use ::rayon::iter::{FromParallelIterator, IntoParallelIterator};

use crate::{Eligible, Frozen};

impl<'a, B> IntoParallelIterator for &'a Frozen<B>
where
    &'a B: IntoParallelIterator,
{
    type Iter = <&'a B as IntoParallelIterator>::Iter;
    type Item = <&'a B as IntoParallelIterator>::Item;
    fn into_par_iter(self) -> Self::Iter {
        self.backend().into_par_iter()
    }
}

impl<B: IntoParallelIterator> IntoParallelIterator for Frozen<B> {
    type Iter = B::Iter;
    type Item = B::Item;
    fn into_par_iter(self) -> Self::Iter {
        self.into_inner().into_par_iter()
    }
}

/// Backend semantics (exact-wrapper rule); eligibility-gated.
impl<B, T> FromParallelIterator<T> for Frozen<B>
where
    B: Eligible + FromParallelIterator<T>,
    T: Send,
{
    fn from_par_iter<I: IntoParallelIterator<Item = T>>(iter: I) -> Self {
        Frozen::new_unchecked(B::from_par_iter(iter))
    }
}
