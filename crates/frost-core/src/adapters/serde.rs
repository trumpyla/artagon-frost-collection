//! `serde` 1.x (feature `serde-1`) for [`Frozen<B>`] and strict decoding
//! traits implemented by Tier 2 collection crates.

use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;

use ::serde::de::{self, MapAccess, SeqAccess, Visitor};
use ::serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::__private::sealed;
use crate::{DuplicateKey, Eligible, Frozen};

/// Cap on pre-allocation from untrusted size hints (bytes).
const MAX_PREALLOC_BYTES: usize = 1 << 20;

fn cautious<T>(hint: Option<usize>) -> usize {
    let per = core::mem::size_of::<T>().max(1);
    hint.unwrap_or(0).min(MAX_PREALLOC_BYTES / per)
}

/// Collect a serde map into `Vec<(K, V)>` preserving input order.
struct EntriesVisitor<K, V>(PhantomData<(K, V)>);

impl<'de, K: Deserialize<'de>, V: Deserialize<'de>> Visitor<'de> for EntriesVisitor<K, V> {
    type Value = Vec<(K, V)>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::with_capacity(cautious::<(K, V)>(access.size_hint()));
        while let Some(entry) = access.next_entry()? {
            out.push(entry);
        }
        Ok(out)
    }
}

/// Deserialize a serde map into `Vec<(K, V)>` with cautious size-hint capping.
///
/// # Errors
/// Returns any error produced by the deserializer.
pub(crate) fn entries<'de, D, K, V>(d: D) -> Result<Vec<(K, V)>, D::Error>
where
    D: Deserializer<'de>,
    K: Deserialize<'de>,
    V: Deserialize<'de>,
{
    d.deserialize_map(EntriesVisitor(PhantomData))
}

/// Collect a serde sequence into `Vec<T>` with a cautious pre-allocation.
struct ElementsVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for ElementsVisitor<T> {
    type Value = Vec<T>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a sequence")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::with_capacity(cautious::<T>(access.size_hint()));
        while let Some(x) = access.next_element()? {
            out.push(x);
        }
        Ok(out)
    }
}

/// Deserialize a serde sequence into `Vec<T>` with cautious size-hint capping.
///
/// # Errors
/// Returns any error produced by the deserializer.
pub(crate) fn elements<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    d.deserialize_seq(ElementsVisitor(PhantomData))
}

// ---------------------------------------------------------------------------
// Exact frozen wrapper: transparent, eligibility-gated decoding.
// ---------------------------------------------------------------------------

impl<B: Serialize> Serialize for Frozen<B> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.backend().serialize(s)
    }
}

/// Decodes with the **backend's** semantics (exact-wrapper rule).
impl<'de, B: Eligible + Deserialize<'de>> Deserialize<'de> for Frozen<B> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        B::deserialize(d).map(Frozen::new_unchecked)
    }
}

// ---------------------------------------------------------------------------
// Strict decoding
// ---------------------------------------------------------------------------

/// Map families that can be built strictly (rejecting duplicate keys).
///
/// Workspace-sealed: implemented for Frost's map families and profiles.
pub trait StrictEntries: Sized + sealed::StrictEntries {
    /// Key type.
    type Key;
    /// Value type.
    type Value;
    /// Build, rejecting the first duplicate key.
    ///
    /// # Errors
    /// [`DuplicateKey`] carrying the rejected entry.
    fn try_from_unique_entries(
        entries: Vec<(Self::Key, Self::Value)>,
    ) -> Result<Self, DuplicateKey<Self::Key, Self::Value>>;
}

/// `#[serde(deserialize_with = "frost::adapters::serde::unique::deserialize")]`:
/// reject duplicate keys instead of applying the last-value policy.
pub mod unique {
    use super::{Deserialize, Deserializer, StrictEntries, de, entries};

    /// Strict map decoding for any map family.
    ///
    /// # Errors
    /// A decoding error, or a custom error on the first duplicate key.
    pub fn deserialize<'de, D, M>(d: D) -> Result<M, D::Error>
    where
        D: Deserializer<'de>,
        M: StrictEntries,
        M::Key: Deserialize<'de>,
        M::Value: Deserialize<'de>,
    {
        let v = entries::<D, M::Key, M::Value>(d)?;
        M::try_from_unique_entries(v).map_err(|_| de::Error::custom("duplicate key in map"))
    }
}

/// `#[serde(deserialize_with = "frost::adapters::serde::sorted_unique::deserialize")]`
/// for ordered families: require canonical (strictly ascending) input.
/// Validates in O(n) without sorting.
pub mod sorted_unique {
    use super::Deserializer;
    use crate::__private::sealed;

    /// Ordered families with a canonical (strictly ascending) encoding.
    ///
    /// Workspace-sealed separately from [`StrictEntries`](super::StrictEntries)
    /// so ordered sets cannot forge map-only `StrictEntries`.
    pub trait Canonical<'de>: Sized + sealed::SortedUniqueCanonical {
        #[doc(hidden)]
        fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error>;
    }

    /// Strict canonical decoding.
    ///
    /// # Errors
    /// A decoding error, or a custom error naming the first out-of-order index.
    pub fn deserialize<'de, D: Deserializer<'de>, C: Canonical<'de>>(d: D) -> Result<C, D::Error> {
        C::decode(d)
    }
}
