//! Safe `#[repr(transparent)]` adapters for non-concurrent third-party
//! collection crates (`hashbrown-0_17`, `indexmap-2`, `smallvec-1`,
//! `arrayvec-0_7`, `imbl-7`, `rpds-1`, `roaring-0_12`, `fixedbitset-0_5`,
//! `slotmap-1`, `phf-0_14`, `fst-0_4`) and fast non-cryptographic hasher
//! builders (`rapidhash-4`, `foldhash-0_2`), enforcing `#![forbid(unsafe_code)]`
//! with zero pointer casts and zero size overhead.
//!
//! This package is internal. Depend on `frost-collections`, whose library
//! `frost` re-exports everything here under `frost::adapters` and
//! `frost::backend`.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "schemars-1")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "arrayvec-0_7")]
mod arrayvec;
#[cfg(any(feature = "roaring-0_12", feature = "fixedbitset-0_5"))]
mod bitmap;
#[cfg(any(
    feature = "serde-1",
    feature = "rayon-1",
    feature = "arbitrary-1",
    feature = "borsh-1",
    feature = "schemars-1",
))]
mod framework;
#[cfg(feature = "fst-0_4")]
mod fst;
#[cfg(feature = "hashbrown-0_17")]
mod hashbrown;
#[cfg(any(feature = "rapidhash-4", feature = "foldhash-0_2"))]
pub mod hashers;
#[cfg(feature = "indexmap-2")]
mod indexmap;
#[cfg(feature = "imbl-7")]
mod persistent;
#[cfg(feature = "phf-0_14")]
mod phf;
#[cfg(feature = "rpds-1")]
mod rpds;
#[cfg(feature = "slotmap-1")]
mod slotmap;
#[cfg(feature = "smallvec-1")]
mod smallvec;

/// Safe `#[repr(transparent)]` owned wrapper adapting a supported third-party
/// collection to Frost's capability traits, [`Eligible`],
/// [`FreezeWith`], and [`Frozen`].
///
/// Layout guarantee: `size_of::<Adapter<T>>() == size_of::<T>()` and
/// `align_of::<Adapter<T>>() == align_of::<T>()`.
#[repr(transparent)]
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Adapter<T>(T);

impl<T> Adapter<T> {
    /// Wrap an owned collection without copying or allocating.
    #[inline]
    pub const fn new(inner: T) -> Self {
        Self(inner)
    }

    /// Unwrap and return the underlying collection.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }

    /// Borrow the underlying collection.
    #[inline]
    pub const fn inner(&self) -> &T {
        &self.0
    }

    /// Mutably borrow the underlying collection.
    #[inline]
    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.0
    }

    /// Borrow a reference to a third-party collection as a zero-overhead
    /// [`AdapterRef`] implementing Frost's read traits without copying or
    /// `unsafe` reference casts.
    #[inline]
    pub const fn borrow(inner: &T) -> AdapterRef<'_, T> {
        AdapterRef::new(inner)
    }
}

impl<T> From<T> for Adapter<T> {
    #[inline]
    fn from(inner: T) -> Self {
        Self(inner)
    }
}

impl<T, A> FromIterator<A> for Adapter<T>
where
    T: FromIterator<A>,
{
    fn from_iter<I: IntoIterator<Item = A>>(iter: I) -> Self {
        Self(T::from_iter(iter))
    }
}

impl<T: IntoIterator> IntoIterator for Adapter<T> {
    type Item = T::Item;
    type IntoIter = T::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

#[allow(
    clippy::into_iter_without_iter,
    reason = "Adapter<T> forwards IntoIterator generically; backend traversal lives on capability traits or inner()"
)]
impl<'a, T> IntoIterator for &'a Adapter<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        (&self.0).into_iter()
    }
}

/// Safe `#[repr(transparent)]` borrowed view adapting `&T` to Frost's read
/// capabilities with zero copies, zero allocations, and zero `unsafe` casts.
///
/// Layout guarantee: `size_of::<AdapterRef<'_, T>>() == size_of::<&T>()`.
#[repr(transparent)]
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdapterRef<'a, T: ?Sized>(&'a T);

impl<T: ?Sized> Copy for AdapterRef<'_, T> {}

impl<T: ?Sized> Clone for AdapterRef<'_, T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, T: ?Sized> AdapterRef<'a, T> {
    /// Wrap a shared reference without copying or `unsafe` casts.
    #[inline]
    pub const fn new(inner: &'a T) -> Self {
        Self(inner)
    }

    /// Recover the underlying shared reference.
    #[inline]
    pub const fn inner(self) -> &'a T {
        self.0
    }
}

impl<'a, T: ?Sized> From<&'a T> for AdapterRef<'a, T> {
    #[inline]
    fn from(inner: &'a T) -> Self {
        Self(inner)
    }
}

impl<'a, T: ?Sized> IntoIterator for AdapterRef<'a, T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

#[cfg(feature = "arrayvec-0_7")]
pub use arrayvec::{ArrayStringAdapter, ArrayVecAdapter, ArrayVecFrozenExt};
#[cfg(feature = "fixedbitset-0_5")]
pub use bitmap::{FixedBitSetAdapter, FixedBitSetOps, FixedBitSetValues};
#[cfg(feature = "roaring-0_12")]
pub use bitmap::{RoaringBitmapAdapter, RoaringSetOps, RoaringTreemapAdapter};
#[cfg(feature = "fst-0_4")]
pub use fst::{FstFrozenExt, FstMap, FstSet};
#[cfg(feature = "hashbrown-0_17")]
pub use hashbrown::{HashbrownMap, HashbrownSet};
#[cfg(feature = "foldhash-0_2")]
pub use hashers::{FoldBuildHasher, FoldHasher, FoldQualityBuildHasher, FoldQualityHasher};
#[cfg(feature = "rapidhash-4")]
pub use hashers::{RapidBuildHasher, RapidHasher, RapidQualityBuildHasher, RapidQualityHasher};
#[cfg(feature = "indexmap-2")]
pub use indexmap::{IndexMapAdapter, IndexSetAdapter, IndexSetFrozenExt};
#[cfg(feature = "imbl-7")]
pub use persistent::{ImblMap, ImblOrdMap, ImblOrdSet, ImblSet, ImblVector};
#[cfg(feature = "phf-0_14")]
pub use phf::{PhfMap, PhfOrderedMap, PhfOrderedSet, PhfSet};
#[cfg(feature = "rpds-1")]
pub use rpds::{RpdsHashMap, RpdsHashSet, RpdsOrdMap, RpdsOrdSet, RpdsVector};
#[cfg(feature = "slotmap-1")]
pub use slotmap::{DenseSlotMapAdapter, SecondaryMapAdapter, SlotMapAdapter, SlotMapFrozenExt};
#[cfg(feature = "smallvec-1")]
pub use smallvec::{SmallVecAdapter, SmallVecFrozenExt};

/// Re-exports of the compatibility-line third-party collection crates adapted here.
pub mod backend {
    #[cfg(feature = "fixedbitset-0_5")]
    pub use crate::bitmap::FixedBitSetValues;
    #[cfg(feature = "arrayvec-0_7")]
    pub use ::arrayvec;
    #[cfg(feature = "fixedbitset-0_5")]
    pub use ::fixedbitset;
    #[cfg(feature = "fst-0_4")]
    pub use ::fst;
    #[cfg(feature = "hashbrown-0_17")]
    pub use ::hashbrown;
    #[cfg(feature = "imbl-7")]
    pub use ::imbl;
    #[cfg(feature = "indexmap-2")]
    pub use ::indexmap;
    #[cfg(feature = "phf-0_14")]
    pub use ::phf;
    #[cfg(feature = "roaring-0_12")]
    pub use ::roaring;
    #[cfg(feature = "rpds-1")]
    pub use ::rpds;
    #[cfg(feature = "slotmap-1")]
    pub use ::slotmap;
    #[cfg(feature = "smallvec-1")]
    pub use ::smallvec;
}

pub use frost_core::{
    Eligible, ExactLen, FreezeWith, Frozen, LengthMismatch, Rejected, Retain, SealExt, Shrink,
    SnapshotValue, TryFreezeWith, plan, prelude, read, write,
};
