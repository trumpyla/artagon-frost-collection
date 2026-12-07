//! Safe transparent adapter for `smallvec::SmallVec` (`smallvec-1`).
//!
//! `Adapter<SmallVec<A>>` implements [`ContiguousSlice`], unlocking
//! `Deref<Target = [A::Item]>` and `AsRef<[A::Item]>` on
//! `Frozen<SmallVecAdapter<A>>` via `frost-core`'s blanket impl with zero
//! `E0117`. `FreezeWith<Shrink>` shrinks in place via `shrink_to_fit()`.

use smallvec::{Array, CollectionAllocErr, SmallVec};

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_backend, frozen_new, sealed};
use frost_core::read::{ContiguousSlice, ElementType, Elements, Len};
use frost_core::write::{Push, PushRejected, TryPush};
use frost_core::{Eligible, FreezeWith, Frozen, Retain, Shrink};

/// Transparent Frost adapter owning a [`smallvec::SmallVec`].
pub type SmallVecAdapter<A> = Adapter<SmallVec<A>>;

impl<A: Array> sealed::Eligible for SmallVecAdapter<A> {}
impl<A: Array> Eligible for SmallVecAdapter<A> {}

impl<A: Array> ContiguousSlice for SmallVecAdapter<A> {
    type Item = A::Item;

    #[inline]
    fn as_slice(&self) -> &[A::Item] {
        self.0.as_slice()
    }
}

impl<A: Array> ContiguousSlice for AdapterRef<'_, SmallVec<A>> {
    type Item = A::Item;

    #[inline]
    fn as_slice(&self) -> &[A::Item] {
        self.0.as_slice()
    }
}

macro_rules! impl_reads {
    ($($ty:ty => [$($g:tt)*]),* $(,)?) => {$(
        impl<$($g)*> Len for $ty
        where
            A: Array,
        {
            fn len(&self) -> usize {
                SmallVec::len(&self.0)
            }
        }
        impl<$($g)*> ElementType for $ty
        where
            A: Array,
        {
            type Item = A::Item;
        }
        impl<$($g)*> Elements for $ty
        where
            A: Array,
        {
            type Iter<'a>
                = core::slice::Iter<'a, A::Item>
            where
                Self: 'a;
            fn elements(&self) -> Self::Iter<'_> {
                self.0.as_slice().iter()
            }
        }
    )*};
}

impl_reads! {
    SmallVecAdapter<A> => [A],
    AdapterRef<'r, SmallVec<A>> => ['r, A],
}

impl<A: Array> FreezeWith<Retain> for SmallVecAdapter<A> {
    type Output = Frozen<Self>;
    fn freeze_with(self, _: Retain) -> Self::Output {
        frozen_new(self)
    }
}

/// Shrink excess capacity in place via `SmallVec::shrink_to_fit()`.
impl<A: Array> FreezeWith<Shrink> for SmallVecAdapter<A> {
    type Output = Frozen<Self>;
    fn freeze_with(mut self, _: Shrink) -> Self::Output {
        self.0.shrink_to_fit();
        frozen_new(self)
    }
}

impl<A: Array> Push for SmallVecAdapter<A> {
    type Item = A::Item;
    fn push(&mut self, value: Self::Item) {
        SmallVec::push(&mut self.0, value);
    }
}

impl<A: Array> TryPush for SmallVecAdapter<A> {
    type Item = A::Item;
    type Error = CollectionAllocErr;
    fn try_push(&mut self, value: Self::Item) -> Result<(), PushRejected<Self::Item, Self::Error>> {
        if let Err(error) = self.0.try_reserve(1) {
            return Err(PushRejected::new(value, error));
        }
        self.0.push(value);
        Ok(())
    }
}

/// Extension queries on `Frozen<SmallVecAdapter<A>>`.
pub trait SmallVecFrozenExt {
    /// Whether the retained backend currently uses heap storage.
    fn spilled(&self) -> bool;
    /// Capacity of the retained inline buffer or heap allocation.
    fn capacity(&self) -> usize;
}

impl<A: Array> SmallVecFrozenExt for Frozen<SmallVecAdapter<A>> {
    #[inline]
    fn spilled(&self) -> bool {
        frozen_backend(self).inner().spilled()
    }

    #[inline]
    fn capacity(&self) -> usize {
        frozen_backend(self).inner().capacity()
    }
}
