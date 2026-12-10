//! Hash bags: [`MutableHashBag`] ⇄ [`FrozenHashBag`].

use core::borrow::Borrow;
use core::fmt;
use core::hash::{BuildHasher, Hash};
use std::collections::{HashMap, hash_map};
use std::hash::RandomState;
use std::vec::Vec;

use super::{BagCountOverflow, Op, add_total, checked_total_and_zeros};
use crate::iter::wrap_iter;
use crate::read::{BatchContains, SetContains};
use crate::{Compact, FreezeWith, Rejected, SnapshotValue};
use frost_core::__private::{rejected, sealed};

fn map_count<'a, K>((key, count): (&'a K, &'a u64)) -> (&'a K, u64) {
    (key, *count)
}

type MapCount<'a, K> = fn((&'a K, &'a u64)) -> (&'a K, u64);
type MapCounts<'a, K> = core::iter::Map<hash_map::Iter<'a, K, u64>, MapCount<'a, K>>;

wrap_iter! {
    /// `(key, multiplicity)` pairs of a hash bag, in unspecified order.
    pub struct HashBagIter<'a, K>(MapCounts<'a, K>) -> (&'a K, u64); exact, clone
}
wrap_iter! {
    /// Owning `(key, multiplicity)` pairs of a hash bag, in unspecified order.
    pub struct HashBagIntoIter<K>(hash_map::IntoIter<K, u64>) -> (K, u64); exact
}

/// Combine two count tables under `op`, with the left table's hasher.
///
/// Returns the nonzero result and its total. A key present in both tables is
/// cloned from the left one.
fn combine<K, S, S2>(
    left: &HashMap<K, u64, S>,
    right: &HashMap<K, u64, S2>,
    op: Op,
) -> Result<(HashMap<K, u64, S>, u64), BagCountOverflow>
where
    K: Eq + Hash + Clone,
    S: BuildHasher + Clone,
    S2: BuildHasher,
{
    let cap = match op {
        Op::Intersection => left.len().min(right.len()),
        Op::Difference => left.len(),
        Op::Sum | Op::MaxUnion | Op::AbsoluteDifference => left.len().saturating_add(right.len()),
    };
    let mut out = HashMap::with_capacity_and_hasher(cap, left.hasher().clone());
    let mut total = 0_u64;
    if matches!(op, Op::Intersection) && right.len() < left.len() {
        for (key, &b) in right {
            if let Some((left_key, &a)) = left.get_key_value(key) {
                // Every stored multiplicity is nonzero, so `a.min(b) >= 1`.
                let count = a.min(b);
                total = add_total(total, count)?;
                out.insert(left_key.clone(), count);
            }
        }
        return Ok((out, total));
    }
    for (key, &a) in left {
        let b = right.get(key).copied().unwrap_or(0);
        let count = op.apply(a, b)?;
        if count != 0 {
            total = add_total(total, count)?;
            out.insert(key.clone(), count);
        }
    }
    if op.keeps_right_only() {
        for (key, &b) in right {
            if !left.contains_key(key) {
                let count = op.apply(0, b)?;
                total = add_total(total, count)?;
                out.insert(key.clone(), count);
            }
        }
    }
    Ok((out, total))
}

/// Sum the counts of equal keys onto the first representative and drop zero
/// sums when any input count was zero. The caller has checked the total.
fn reduce<K: Eq + Hash, S: BuildHasher>(
    input: Vec<(K, u64)>,
    hasher: S,
    has_zero: bool,
) -> HashMap<K, u64, S> {
    let mut counts = HashMap::with_capacity_and_hasher(input.len(), hasher);
    for (key, count) in input {
        // Cannot overflow: the caller checked the sum of every count.
        *counts.entry(key).or_insert(0) += count;
    }
    if has_zero {
        counts.retain(|_, count| *count != 0);
    }
    counts
}

macro_rules! hash_bag_common {
    ($bag:ident) => {
        impl<K, S> $bag<K, S> {
            /// Sum of every multiplicity.
            pub fn total_count(&self) -> u64 {
                self.total
            }
            /// Number of distinct keys.
            pub fn distinct_len(&self) -> usize {
                self.counts.len()
            }
            /// `true` when no key is present.
            pub fn is_empty(&self) -> bool {
                self.counts.is_empty()
            }
            /// `(key, multiplicity)` pairs, in unspecified order.
            pub fn iter(&self) -> HashBagIter<'_, K> {
                let project: MapCount<'_, K> = map_count;
                HashBagIter(self.counts.iter().map(project))
            }
            /// The hasher.
            pub fn hasher(&self) -> &S {
                self.counts.hasher()
            }
        }

        impl<K: Eq + Hash, S: BuildHasher> $bag<K, S> {
            /// Multiplicity of `key`; zero when absent.
            pub fn count<Q>(&self, key: &Q) -> u64
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.counts.get(key).copied().unwrap_or(0)
            }

            /// `true` if `key` has a nonzero multiplicity.
            pub fn contains<Q>(&self, key: &Q) -> bool
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.counts.contains_key(key)
            }

            /// Stored key representative and its multiplicity.
            pub fn get<Q>(&self, key: &Q) -> Option<(&K, u64)>
            where
                K: Borrow<Q>,
                Q: Hash + Eq + ?Sized,
            {
                self.counts.get_key_value(key).map(map_count)
            }
        }

        /// Membership in the support: `true` for a key with a nonzero
        /// multiplicity.
        impl<K, S, Q> SetContains<Q> for $bag<K, S>
        where
            K: Eq + Hash + Borrow<Q>,
            Q: Hash + Eq + ?Sized,
            S: BuildHasher,
        {
            fn contains(&self, query: &Q) -> bool {
                Self::contains(self, query)
            }
        }

        /// The provided batch methods: one length check, then one lookup
        /// per query, in caller order.
        impl<K, S, Q> BatchContains<Q> for $bag<K, S>
        where
            K: Eq + Hash + Borrow<Q>,
            Q: Hash + Eq + ?Sized,
            S: BuildHasher,
        {
        }

        impl<K: Eq + Hash + Clone, S: BuildHasher + Clone> $bag<K, S> {
            /// Pointwise sum: each key has the sum of its two multiplicities.
            /// The result keeps this bag's hasher.
            ///
            /// # Errors
            /// [`BagCountOverflow`] if a multiplicity or the total would
            /// exceed `u64::MAX`. Both operands are unchanged.
            pub fn sum<S2: BuildHasher>(
                &self,
                other: &$bag<K, S2>,
            ) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::Sum)
            }

            /// Pointwise maximum: each key has the greater of its two
            /// multiplicities.
            ///
            /// # Errors
            /// [`BagCountOverflow`] if the total would exceed `u64::MAX`.
            /// Both operands are unchanged.
            pub fn max_union<S2: BuildHasher>(
                &self,
                other: &$bag<K, S2>,
            ) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::MaxUnion)
            }

            /// Pointwise minimum: each key has the lesser of its two
            /// multiplicities, and a key absent from either operand is
            /// absent.
            ///
            /// # Errors
            /// Never fails: no multiplicity or total exceeds the left
            /// operand's. The `Result` keeps the five operations uniform.
            pub fn intersection<S2: BuildHasher>(
                &self,
                other: &$bag<K, S2>,
            ) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::Intersection)
            }

            /// Pointwise truncated subtraction: each key has its left
            /// multiplicity less its right one, and is absent at zero or
            /// below.
            ///
            /// # Errors
            /// Never fails: no multiplicity or total exceeds the left
            /// operand's. The `Result` keeps the five operations uniform.
            pub fn difference<S2: BuildHasher>(
                &self,
                other: &$bag<K, S2>,
            ) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::Difference)
            }

            /// Pointwise absolute difference: each key has the distance
            /// between its two multiplicities.
            ///
            /// # Errors
            /// [`BagCountOverflow`] if the total would exceed `u64::MAX`.
            /// Both operands are unchanged.
            pub fn absolute_difference<S2: BuildHasher>(
                &self,
                other: &$bag<K, S2>,
            ) -> Result<Self, BagCountOverflow> {
                self.combine_with(other, Op::AbsoluteDifference)
            }

            fn combine_with<S2: BuildHasher>(
                &self,
                other: &$bag<K, S2>,
                op: Op,
            ) -> Result<Self, BagCountOverflow> {
                let (counts, total) = combine(&self.counts, &other.counts, op)?;
                Ok(Self { counts, total })
            }
        }

        /// Multiplicity equality, independent of insertion order and hasher
        /// state.
        impl<K: Eq + Hash, S: BuildHasher> PartialEq for $bag<K, S> {
            fn eq(&self, other: &Self) -> bool {
                self.total == other.total && self.counts == other.counts
            }
        }

        impl<K: Eq + Hash, S: BuildHasher> Eq for $bag<K, S> {}

        impl<K: fmt::Debug, S> fmt::Debug for $bag<K, S> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_map().entries(self.iter()).finish()
            }
        }

        // Manual: `derive(Default)` would demand `K: Default`.
        impl<K, S: Default> Default for $bag<K, S> {
            fn default() -> Self {
                Self {
                    counts: HashMap::default(),
                    total: 0,
                }
            }
        }

        impl<'a, K, S> IntoIterator for &'a $bag<K, S> {
            type Item = (&'a K, u64);
            type IntoIter = HashBagIter<'a, K>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter()
            }
        }

        impl<K, S> IntoIterator for $bag<K, S> {
            type Item = (K, u64);
            type IntoIter = HashBagIntoIter<K>;
            fn into_iter(self) -> Self::IntoIter {
                HashBagIntoIter(self.counts.into_iter())
            }
        }
    };
}

// ===========================================================================
// FrozenHashBag
// ===========================================================================

/// Frozen hash bag: a shrunk table from keys to multiplicities of at least
/// one, and the `u64` total. The representation is private.
///
/// The [module contract](super) applies. Lookup is `K: Borrow<Q>`,
/// `Q: Hash + Eq`, with the bag's own `S`, and allocates nothing. Traversal
/// order is unspecified. Equality is multiplicity equality.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::FrozenHashBag;
/// let a: FrozenHashBag<&str> =
///     FrozenHashBag::try_from_counts(vec![("x", 2), ("y", 1), ("x", 1), ("z", 0)]).unwrap();
/// let b: FrozenHashBag<&str> = FrozenHashBag::try_from_counts(vec![("x", 5)]).unwrap();
/// assert_eq!((a.count("x"), a.count("z"), a.total_count()), (3, 0, 4));
/// assert_eq!(a.max_union(&b).unwrap().count("x"), 5);
/// ```
#[derive(Clone)]
pub struct FrozenHashBag<K, S = RandomState> {
    // Invariants: every count is nonzero; `total` is the exact sum.
    counts: HashMap<K, u64, S>,
    total: u64,
}

hash_bag_common!(FrozenHashBag);

impl<K: Eq + Hash, S: BuildHasher> FrozenHashBag<K, S> {
    /// Build from `(key, count)` pairs with an explicit hashing policy: the
    /// counts of equal keys are summed onto the first representative, and
    /// zero sums are omitted.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if a multiplicity or the total would exceed
    /// `u64::MAX`. The check runs before any entry moves, so the error holds
    /// the input unchanged, in its original order, with its zero-count
    /// entries; nothing is dropped. `hasher` is dropped.
    pub fn try_from_counts_with_hasher(
        input: Vec<(K, u64)>,
        hasher: S,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, BagCountOverflow>> {
        MutableHashBag::try_from_counts_with_hasher(input, hasher).map(MutableHashBag::freeze)
    }

    /// Build from `(key, count)` pairs with the default hasher, as
    /// [`try_from_counts_with_hasher`](Self::try_from_counts_with_hasher).
    ///
    /// # Errors
    /// [`BagCountOverflow`] with the input unchanged, in its original order;
    /// nothing is dropped.
    pub fn try_from_counts(
        input: Vec<(K, u64)>,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, BagCountOverflow>>
    where
        S: Default,
    {
        Self::try_from_counts_with_hasher(input, S::default())
    }
}

impl<K, S> FrozenHashBag<K, S> {
    /// Back to the paired mutable family. O(1); same hasher and table.
    #[must_use]
    pub fn thaw(self) -> MutableHashBag<K, S> {
        MutableHashBag {
            counts: self.counts,
            total: self.total,
        }
    }
}

/// Each occurrence of a key adds one to its multiplicity; the first
/// representative is kept.
///
/// # Panics
/// If the iterator yields more than `u64::MAX` keys.
impl<K: Eq + Hash, S: BuildHasher + Default> FromIterator<K> for FrozenHashBag<K, S> {
    fn from_iter<I: IntoIterator<Item = K>>(iter: I) -> Self {
        iter.into_iter().collect::<MutableHashBag<K, S>>().freeze()
    }
}

impl<K, S> sealed::SnapshotValue for FrozenHashBag<K, S> {}
impl<K, S> SnapshotValue for FrozenHashBag<K, S> {}

// ===========================================================================
// MutableHashBag
// ===========================================================================

/// Mutable hash bag with a private table representation and a `u64` total.
///
/// The [module contract](super) applies. `freeze` creates its sole frozen
/// partner, [`FrozenHashBag`], with the same hasher.
///
/// ```
/// # extern crate frost_stored as frost;
/// use frost::family::MutableHashBag;
/// let mut bag = MutableHashBag::new();
/// assert_eq!(bag.try_add("x", 3).unwrap(), 3);
/// assert_eq!(bag.remove("x", 1), 1);
/// assert_eq!((bag.count("x"), bag.total_count()), (2, 2));
/// ```
#[derive(Clone)]
pub struct MutableHashBag<K, S = RandomState> {
    // Invariants: every count is nonzero; `total` is the exact sum.
    counts: HashMap<K, u64, S>,
    total: u64,
}

hash_bag_common!(MutableHashBag);

impl<K> MutableHashBag<K, RandomState> {
    /// Empty bag with std's randomized hasher.
    pub fn new() -> Self {
        Self::with_hasher(RandomState::new())
    }
}

impl<K, S> MutableHashBag<K, S> {
    /// Empty bag with `hasher`.
    pub fn with_hasher(hasher: S) -> Self {
        Self {
            counts: HashMap::with_hasher(hasher),
            total: 0,
        }
    }

    /// Remove every key; keeps capacity.
    ///
    /// If a key's `Drop` panics, the bag stays empty with a zero total.
    pub fn clear(&mut self) {
        // The total is zeroed first: std's table is already empty when a key
        // `Drop` unwinds out of `clear`.
        self.total = 0;
        self.counts.clear();
    }
}

impl<K: Eq + Hash, S: BuildHasher> MutableHashBag<K, S> {
    /// Build from `(key, count)` pairs with an explicit hashing policy, as
    /// [`FrozenHashBag::try_from_counts_with_hasher`].
    ///
    /// # Errors
    /// [`BagCountOverflow`] with the input unchanged, in its original order;
    /// nothing is dropped. `hasher` is dropped.
    pub fn try_from_counts_with_hasher(
        input: Vec<(K, u64)>,
        hasher: S,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, BagCountOverflow>> {
        match checked_total_and_zeros(&input) {
            Ok((total, has_zero)) => Ok(Self {
                counts: reduce(input, hasher, has_zero),
                total,
            }),
            Err(error) => Err(rejected(input, error)),
        }
    }

    /// Build from `(key, count)` pairs with the default hasher.
    ///
    /// # Errors
    /// [`BagCountOverflow`] with the input unchanged, in its original order;
    /// nothing is dropped.
    pub fn try_from_counts(
        input: Vec<(K, u64)>,
    ) -> Result<Self, Rejected<Vec<(K, u64)>, BagCountOverflow>>
    where
        S: Default,
    {
        Self::try_from_counts_with_hasher(input, S::default())
    }

    /// Add `count` occurrences of `key` and return its new multiplicity. An
    /// existing key keeps its stored representative. Adding zero changes
    /// nothing.
    ///
    /// # Errors
    /// [`BagCountOverflow`] if the multiplicity or the total would exceed
    /// `u64::MAX`. The error holds `key`; the bag is unchanged.
    pub fn try_add(&mut self, key: K, count: u64) -> Result<u64, Rejected<K, BagCountOverflow>> {
        // A multiplicity is at most the total, so this one check covers both.
        let Ok(total) = add_total(self.total, count) else {
            return Err(rejected(key, BagCountOverflow));
        };
        if count == 0 {
            return Ok(self.count(&key));
        }
        let slot = self.counts.entry(key).or_insert(0);
        *slot += count;
        self.total = total;
        Ok(*slot)
    }

    /// Add one occurrence of `key` and return its new multiplicity.
    ///
    /// # Errors
    /// As [`try_add`](Self::try_add).
    pub fn try_insert(&mut self, key: K) -> Result<u64, Rejected<K, BagCountOverflow>> {
        self.try_add(key, 1)
    }

    /// Remove up to `count` occurrences of `key` and return the number
    /// removed. A key whose multiplicity reaches zero is removed.
    ///
    /// A panic in a key hash or equality call leaves the bag unchanged. A
    /// panic in the `Drop` of a removed key leaves the bag without that key
    /// and with the matching total.
    pub fn remove<Q>(&mut self, key: &Q, count: u64) -> u64
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let Some(slot) = self.counts.get_mut(key) else {
            return 0;
        };
        if count < *slot {
            *slot -= count;
            self.total -= count;
            return count;
        }
        // The multiplicity reaches zero. The slot keeps its count until the
        // whole entry is detached, so a hash or equality call that panics in
        // this second probe cannot leave a zero count or a stale total.
        self.remove_all(key)
    }

    /// Remove every occurrence of `key` and return its former multiplicity.
    ///
    /// The panic contract of [`remove`](Self::remove) applies.
    pub fn remove_all<Q>(&mut self, key: &Q) -> u64
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let Some((detached, removed)) = self.counts.remove_entry(key) else {
            return 0;
        };
        self.total -= removed;
        // The key's `Drop` runs last, after the total is exact again.
        drop(detached);
        removed
    }

    /// Freeze into [`FrozenHashBag`]: shrinks the table, keeps the hasher.
    #[must_use]
    pub fn freeze(mut self) -> FrozenHashBag<K, S> {
        self.counts.shrink_to_fit();
        FrozenHashBag {
            counts: self.counts,
            total: self.total,
        }
    }
}

/// Each occurrence of a key adds one to its multiplicity; the first
/// representative is kept.
///
/// # Panics
/// If the iterator yields more than `u64::MAX` keys.
impl<K: Eq + Hash, S: BuildHasher + Default> FromIterator<K> for MutableHashBag<K, S> {
    fn from_iter<I: IntoIterator<Item = K>>(iter: I) -> Self {
        let mut bag = Self::with_hasher(S::default());
        bag.extend(iter);
        bag
    }
}

/// Each occurrence of a key adds one to its multiplicity.
///
/// # Panics
/// If the total would exceed `u64::MAX`.
impl<K: Eq + Hash, S: BuildHasher> Extend<K> for MutableHashBag<K, S> {
    fn extend<I: IntoIterator<Item = K>>(&mut self, iter: I) {
        let iter = iter.into_iter();
        let (lower, _) = iter.size_hint();
        if lower > 0 {
            let reserve = if self.counts.is_empty() {
                lower
            } else {
                lower / 2
            };
            self.counts.reserve(reserve);
        }
        for key in iter {
            assert!(self.try_insert(key).is_ok(), "bag count exceeds u64::MAX");
        }
    }
}

impl<K: Eq + Hash, S: BuildHasher> FreezeWith<Compact> for MutableHashBag<K, S> {
    type Output = FrozenHashBag<K, S>;
    fn freeze_with(self, _: Compact) -> Self::Output {
        self.freeze()
    }
}
