//! The `Encoded` profile marker: integer-coded keys in [`FrozenIntSet`].

use frost_core::__private::sealed;
use frost_core::profile::{FrozenSetEngine, SetProfile};

use super::{FrozenIntSet, IntKey};

/// Frozen-only profile for keys with an order-preserving integer code.
///
/// `<Encoded as SetProfile<K>>::Frozen` is [`FrozenIntSet<K>`] for every
/// [`IntKey`]. There is no mutable encoded set: build one with
/// [`FrozenIntSet::try_from_iter`] and an [`IntSetPolicy`](super::IntSetPolicy),
/// or collect into it.
///
/// ```
/// # extern crate frost_integer as frost;
/// # use frost_core::profile::SetProfile;
/// use frost::integer::{Encoded, FrozenIntSet};
/// let s: <Encoded as SetProfile<u32>>::Frozen = [3_u32, 1].into_iter().collect();
/// let _: &FrozenIntSet<u32> = &s;
/// assert!(s.contains(&3));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Encoded;

// Seal and public impl carry the identical bound `K: IntKey`.
impl<K: IntKey> sealed::SetProfile<K> for Encoded {}
impl<K: IntKey> SetProfile<K> for Encoded {
    type Frozen = FrozenIntSet<K>;
}

impl<K: IntKey> FrozenSetEngine for FrozenIntSet<K> {
    type Key = K;
    type Profile = Encoded;
}
