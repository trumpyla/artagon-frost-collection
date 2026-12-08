//! Conversions between [`FrozenEliasFanoSet`] and
//! [`FrozenIntSet`](crate::integer::FrozenIntSet), under `int-set` and
//! `succinct` together.
//!
//! The two sets stay separate types with separate storage. A conversion
//! copies the keys; it never adds a storage variant to `FrozenIntSet`.

use crate::integer::{FrozenIntSet, IntKey, IntSetError, IntSetPolicy};

use super::elias_fano::{EliasFanoError, FrozenEliasFanoSet};

impl<K: IntKey> FrozenEliasFanoSet<K> {
    /// Builds an Elias-Fano set with the keys of an encoded integer set.
    ///
    /// # Errors
    /// Returns the error that [`try_from_iter`](Self::try_from_iter) gives
    /// for the keys.
    pub fn try_from_int_set(set: &FrozenIntSet<K>) -> Result<Self, EliasFanoError> {
        Self::try_from_iter(set.iter())
    }

    /// Builds an encoded integer set with the keys of this set, under
    /// `policy`.
    ///
    /// # Errors
    /// Returns the error that `FrozenIntSet::try_from_iter` gives for the
    /// keys and `policy`.
    pub fn try_to_int_set(&self, policy: IntSetPolicy) -> Result<FrozenIntSet<K>, IntSetError> {
        FrozenIntSet::try_from_iter(self.iter(), policy)
    }
}
