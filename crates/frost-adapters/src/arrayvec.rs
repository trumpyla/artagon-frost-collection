//! Safe transparent adapters for `arrayvec::{ArrayVec, ArrayString}` (`arrayvec-0_7`).
//!
//! Fixed-capacity sequences work without `alloc`; overflow returns its value.
//! `ArrayVecAdapter` implements [`ContiguousSlice`], unlocking `Deref<Target = [T]>`
//! and `AsRef<[T]>` on `Frozen<ArrayVecAdapter<T, N>>` via `frost-core`.
//! Both `ArrayVecAdapter` and `ArrayStringAdapter` implement `FreezeWith<Retain>`
//! only (no `Shrink`).

use arrayvec::{ArrayString, ArrayVec};

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_backend, frozen_new, length_mismatch, rejected, sealed};
use frost_core::plan::{LengthMismatch, TryFreezePlan};
use frost_core::read::{ContiguousSlice, ElementType, Elements, Len};
use frost_core::write::{PushRejected, TryPush};
use frost_core::{Eligible, ExactLen, FreezeWith, Frozen, Rejected, Retain};

/// Transparent Frost adapter owning an [`arrayvec::ArrayVec`].
pub type ArrayVecAdapter<T, const N: usize> = Adapter<ArrayVec<T, N>>;

/// Transparent Frost adapter owning an [`arrayvec::ArrayString`].
pub type ArrayStringAdapter<const N: usize> = Adapter<ArrayString<N>>;

impl<T, const N: usize> sealed::Eligible for ArrayVecAdapter<T, N> {}
impl<T, const N: usize> Eligible for ArrayVecAdapter<T, N> {}
impl<const N: usize> sealed::Eligible for ArrayStringAdapter<N> {}
impl<const N: usize> Eligible for ArrayStringAdapter<N> {}

impl<T, const N: usize> ContiguousSlice for ArrayVecAdapter<T, N> {
    type Item = T;

    #[inline]
    fn as_slice(&self) -> &[T] {
        self.0.as_slice()
    }
}

impl<T, const N: usize> ContiguousSlice for AdapterRef<'_, ArrayVec<T, N>> {
    type Item = T;

    #[inline]
    fn as_slice(&self) -> &[T] {
        self.0.as_slice()
    }
}

macro_rules! impl_vec_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty {
            fn len(&self) -> usize {
                ArrayVec::len(&self.0)
            }
        }
        impl<$($g)*> ElementType for $ty {
            type Item = T;
        }
        impl<$($g)*> Elements for $ty {
            type Iter<'a>
                = core::slice::Iter<'a, T>
            where
                Self: 'a;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.as_slice().iter()
            }
        }
    )*};
}

impl_vec_reads! {
    ArrayVecAdapter<T, N> => [T, const N: usize],
    AdapterRef<'r, ArrayVec<T, N>> => ['r, T, const N: usize],
}

impl<T, const N: usize> FreezeWith<Retain> for ArrayVecAdapter<T, N> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

impl<T, const CAP: usize, const N: usize> TryFreezePlan<ArrayVecAdapter<T, CAP>> for ExactLen<N> {
    type Output = Frozen<[T; N]>;
    type Error = Rejected<ArrayVecAdapter<T, CAP>, LengthMismatch>;

    fn try_freeze(self, source: ArrayVecAdapter<T, CAP>) -> Result<Self::Output, Self::Error> {
        let actual = source.0.len();
        if actual != N {
            return Err(rejected(source, length_mismatch(N, actual)));
        }
        let mut values = source.0.into_iter();
        let array = core::array::from_fn(|_| {
            values
                .next()
                .expect("ArrayVec length was checked before moving elements")
        });
        Ok(frozen_new(array))
    }
}

impl<T, const N: usize> TryPush for ArrayVecAdapter<T, N> {
    type Item = T;
    type Error = arrayvec::CapacityError;
    fn try_push(&mut self, value: T) -> Result<(), PushRejected<T, Self::Error>> {
        ArrayVec::try_push(&mut self.0, value)
            .map_err(|error| PushRejected::new(error.element(), arrayvec::CapacityError::new(())))
    }
}

/// Extension queries on `Frozen<ArrayVecAdapter<T, N>>` and
/// `Frozen<ArrayStringAdapter<N>>`.
pub trait ArrayVecFrozenExt {
    /// Fixed capacity, including currently unused inline slots.
    fn capacity(&self) -> usize;
}

impl<T, const N: usize> ArrayVecFrozenExt for Frozen<ArrayVecAdapter<T, N>> {
    #[inline]
    fn capacity(&self) -> usize {
        frozen_backend(self).inner().capacity()
    }
}

impl<const N: usize> ArrayVecFrozenExt for Frozen<ArrayStringAdapter<N>> {
    #[inline]
    fn capacity(&self) -> usize {
        frozen_backend(self).inner().capacity()
    }
}

impl<const N: usize> Len for ArrayStringAdapter<N> {
    fn len(&self) -> usize {
        ArrayString::len(&self.0)
    }
}

impl<const N: usize> Len for AdapterRef<'_, ArrayString<N>> {
    fn len(&self) -> usize {
        ArrayString::len(self.0)
    }
}

impl<const N: usize> FreezeWith<Retain> for ArrayStringAdapter<N> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}
