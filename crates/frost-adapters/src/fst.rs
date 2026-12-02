//! Safe transparent adapters for compressed byte-string maps and sets from
//! `fst` (`fst-0_4`).
//!
//! Lookups decode values; streams lend keys. A stream's key buffer is valid
//! only until its next advance, so it cannot be exposed as `Entries` or
//! `Elements`. Use [`FstFrozenExt::stream`] and `fst::Streamer` instead.
//! Retaining freeze is restricted to audited immutable byte storage (`Eligible`
//! such as `Vec<u8>`, `Box<[u8]>`, or arrays), not arbitrary user-defined
//! `AsRef` types.

use crate::{Adapter, AdapterRef};
use frost_core::__private::{frozen_backend, frozen_new, sealed};
use frost_core::read::{Len, LookupValue, SetContains};
use frost_core::{Eligible, FreezeWith, Frozen, Retain};

/// Transparent Frost adapter owning an [`fst::Map`].
pub type FstMap<D> = Adapter<fst::Map<D>>;

/// Transparent Frost adapter owning an [`fst::Set`].
pub type FstSet<D> = Adapter<fst::Set<D>>;

/// Extension trait exposing lexicographically ordered lending streams on
/// `Frozen<FstMap<D>>` and `Frozen<FstSet<D>>`.
pub trait FstFrozenExt {
    /// Lending stream type (`fst::map::Stream<'a>` or `fst::set::Stream<'a>`).
    type Stream<'a>
    where
        Self: 'a;

    /// Borrow a lexicographically ordered, lending stream over keys (or
    /// key/value pairs).
    fn stream(&self) -> Self::Stream<'_>;
}

impl<D: AsRef<[u8]>> Len for FstMap<D> {
    fn len(&self) -> usize {
        fst::Map::len(&self.0)
    }
}

impl<D: AsRef<[u8]>> Len for AdapterRef<'_, fst::Map<D>> {
    fn len(&self) -> usize {
        fst::Map::len(self.0)
    }
}

impl<D: AsRef<[u8]>, Q: ?Sized + AsRef<[u8]>> LookupValue<Q> for FstMap<D> {
    type Value = u64;

    fn get_value(&self, query: &Q) -> Option<u64> {
        self.0.get(query)
    }
}

impl<D: AsRef<[u8]>, Q: ?Sized + AsRef<[u8]>> LookupValue<Q> for AdapterRef<'_, fst::Map<D>> {
    type Value = u64;

    fn get_value(&self, query: &Q) -> Option<u64> {
        self.0.get(query)
    }
}

impl<D: AsRef<[u8]>> Len for FstSet<D> {
    fn len(&self) -> usize {
        fst::Set::len(&self.0)
    }
}

impl<D: AsRef<[u8]>> Len for AdapterRef<'_, fst::Set<D>> {
    fn len(&self) -> usize {
        fst::Set::len(self.0)
    }
}

impl<D: AsRef<[u8]>, Q: ?Sized + AsRef<[u8]>> SetContains<Q> for FstSet<D> {
    fn contains(&self, query: &Q) -> bool {
        fst::Set::contains(&self.0, query)
    }
}

impl<D: AsRef<[u8]>, Q: ?Sized + AsRef<[u8]>> SetContains<Q> for AdapterRef<'_, fst::Set<D>> {
    fn contains(&self, query: &Q) -> bool {
        fst::Set::contains(self.0, query)
    }
}

macro_rules! eligible {
    ($($name:ident);* $(;)?) => {$(
        impl<D: AsRef<[u8]> + Eligible> sealed::Eligible for Adapter<fst::$name<D>> {}
        impl<D: AsRef<[u8]> + Eligible> Eligible for Adapter<fst::$name<D>> {}

        impl<D: AsRef<[u8]> + Eligible> FreezeWith<Retain> for Adapter<fst::$name<D>> {
            type Output = Frozen<Self>;

            fn freeze_with(self, _: Retain) -> Self::Output {
                frozen_new(self)
            }
        }
    )*};
}

eligible! { Map; Set; }

impl<D: AsRef<[u8]> + Eligible> FstFrozenExt for Frozen<FstMap<D>> {
    type Stream<'a>
        = fst::map::Stream<'a>
    where
        Self: 'a;

    fn stream(&self) -> Self::Stream<'_> {
        frozen_backend(self).inner().stream()
    }
}

impl<D: AsRef<[u8]> + Eligible> FstFrozenExt for Frozen<FstSet<D>> {
    type Stream<'a>
        = fst::set::Stream<'a>
    where
        Self: 'a;

    fn stream(&self) -> Self::Stream<'_> {
        frozen_backend(self).inner().stream()
    }
}
