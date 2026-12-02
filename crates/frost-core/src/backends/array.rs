//! `[T; N]` — available in `core`-only builds.

use crate::__private::sealed;
use crate::{Eligible, FreezeWith, Frozen, Retain};

impl<T, const N: usize> sealed::Eligible for [T; N] {}
impl<T, const N: usize> Eligible for [T; N] {}

impl<T, const N: usize> FreezeWith<Retain> for [T; N] {
    type Output = Frozen<[T; N]>;
    #[inline]
    fn freeze_with(self, _: Retain) -> Self::Output {
        Frozen::new_unchecked(self)
    }
}

impl<T, const N: usize> Frozen<[T; N]> {
    /// The array by shared reference (arrays expose no `&self` mutation).
    #[inline]
    pub const fn as_array(&self) -> &[T; N] {
        self.backend()
    }
}
