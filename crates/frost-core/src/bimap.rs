//! Composable frozen bimaps: [`BimapEngine<LS, RS>`] joins one left side and
//! one right side, each chosen independently through
//! [`BimapSideProfile`](crate::profile::BimapSideProfile).
//!
//! # Pair model
//! A bimap of `n` pairs numbers its pairs `0..n`. Each side stores its key of
//! pair `p` and an index from keys to pair numbers. A lookup on one side finds
//! the pair number, and the other side returns the key of that pair. Pair
//! numbers are an internal detail: equality compares the logical set of pairs.
//!
//! # Side protocols
//! Sides implement the protocol traits in this module. Each protocol trait has
//! a workspace-convention seal in `frost_core::__private::sealed`, so only
//! Frost engine crates provide sides, and callers cannot build a side that
//! breaks the bijection. The `frost-collections` facade re-exports the engine
//! and its errors, never the protocol traits. Construction is two-phase: both
//! sides plan from borrowed keys before either side takes ownership, so a
//! conflict returns every input pair intact.

use core::fmt;

use crate::__private::sealed;

/// Shared view of a bimap side: its key type and its number of keys.
pub trait BimapSideInspect: sealed::BimapSideInspect {
    /// Key type stored on this side.
    type Key;
    /// Number of keys on this side; equals the number of pairs.
    fn side_len(&self) -> usize;
}

/// Lookup of a pair number by a borrowed query.
pub trait BorrowedBimapSide<Q: ?Sized>: BimapSideInspect + sealed::BorrowedBimapSide<Q> {
    /// Number of the pair whose key on this side is equivalent to `query`.
    fn pair_of(&self, query: &Q) -> Option<usize>;
}

/// Side that stores each key at an address it can lend.
pub trait RefValueBimapSide: BimapSideInspect + sealed::RefValueBimapSide {
    /// Key of pair `pair`.
    ///
    /// # Panics
    /// May panic when `pair >= self.side_len()`.
    fn key_at(&self, pair: usize) -> &Self::Key;
}

/// Side that reconstructs each key, for example by decoding a word.
pub trait DecodedValueBimapSide: BimapSideInspect + sealed::DecodedValueBimapSide {
    /// Key of pair `pair`, reconstructed.
    ///
    /// # Panics
    /// May panic when `pair >= self.side_len()`.
    fn decoded_key_at(&self, pair: usize) -> Self::Key;
}

/// Side whose keys form a shareable frozen set, returned without copying keys.
pub trait EncodedSetSide: BimapSideInspect + sealed::EncodedSetSide {
    /// Frozen set of this side's keys.
    type Set;
    /// The keys of this side as a frozen set.
    fn key_set(&self) -> Self::Set;
}

/// Reason one side rejects a planned key column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SidePlanError {
    /// Input positions `first < second` hold equivalent keys.
    Duplicate {
        /// Earlier input position.
        first: usize,
        /// Later input position.
        second: usize,
    },
    /// The side cannot represent this many keys or this key range.
    Capacity,
}

impl fmt::Display for SidePlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate { first, second } => {
                write!(
                    f,
                    "input positions {first} and {second} hold equivalent keys"
                )
            }
            Self::Capacity => f.write_str("the bimap side cannot represent these keys"),
        }
    }
}

impl core::error::Error for SidePlanError {}

/// Two-phase construction of a side from a column of keys.
///
/// [`plan_from_keys`](Self::plan_from_keys) reads the keys and allocates any
/// index, but takes no key. [`commit`](Self::commit) moves the keys in and
/// cannot fail, so a bimap never drops a key before both sides accept.
#[cfg(feature = "alloc")]
pub trait BimapSideBuild<K>: BimapSideInspect<Key = K> + Sized + sealed::BimapSideBuild<K> {
    /// Construction settings, for example a hasher.
    type Config;
    /// Index and layout computed from the borrowed keys.
    type Plan;

    /// Plan a side for `items`, where `items[p]` is the key of pair `p`.
    ///
    /// # Errors
    /// Returns [`SidePlanError::Duplicate`] for the first pair of equivalent
    /// keys found, or [`SidePlanError::Capacity`].
    fn plan_from_keys(config: &Self::Config, items: &[K]) -> Result<Self::Plan, SidePlanError>;

    /// Build the side from a plan and the same keys, in the same order.
    fn commit(plan: Self::Plan, items: alloc::vec::Vec<K>) -> Self;
}

/// Decomposition of a side back into its key column, used to form unions.
#[cfg(feature = "alloc")]
pub trait BimapSideBuildUnion<K>: BimapSideBuild<K> + sealed::BimapSideBuildUnion<K> {
    /// The keys in pair order, consuming the side.
    fn into_keys(self) -> alloc::vec::Vec<K>;
}

/// Public name for a bimap side usable inside [`BimapEngine`].
///
/// Implemented for every side; the methods live on the sealed protocol
/// traits, which only Frost engine crates implement.
pub trait BimapSide: BimapSideInspect {}

impl<T: BimapSideInspect> BimapSide for T {}

/// Why a bimap cannot be built from a list of pairs.
///
/// Positions refer to the input list. A pair repeated exactly conflicts on
/// both sides and is reported as [`BothConflict`](Self::BothConflict).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BimapError {
    /// Two pairs share a left key.
    LeftConflict {
        /// Earlier input position.
        first: usize,
        /// Later input position.
        second: usize,
    },
    /// Two pairs share a right key.
    RightConflict {
        /// Earlier input position.
        first: usize,
        /// Later input position.
        second: usize,
    },
    /// Pairs conflict on both sides.
    BothConflict {
        /// Conflicting `(first, second)` positions on the left side.
        left: (usize, usize),
        /// Conflicting `(first, second)` positions on the right side.
        right: (usize, usize),
    },
    /// The left side cannot represent its keys.
    LeftCapacity,
    /// The right side cannot represent its keys.
    RightCapacity,
}

impl fmt::Display for BimapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LeftConflict { first, second } => {
                write!(f, "pairs {first} and {second} share a left key")
            }
            Self::RightConflict { first, second } => {
                write!(f, "pairs {first} and {second} share a right key")
            }
            Self::BothConflict { left, right } => write!(
                f,
                "pairs {} and {} share a left key, and pairs {} and {} share a right key",
                left.0, left.1, right.0, right.1
            ),
            Self::LeftCapacity => f.write_str("the left side cannot represent its keys"),
            Self::RightCapacity => f.write_str("the right side cannot represent its keys"),
        }
    }
}

impl core::error::Error for BimapError {}

/// Frozen bijection between left keys and right keys.
///
/// `LS` and `RS` are bimap sides chosen through
/// [`BimapSideProfile`](crate::profile::BimapSideProfile). Each key occurs in
/// at most one pair on its side. [`inverse`](Self::inverse) swaps the sides in
/// `O(1)` without allocating.
#[derive(Clone)]
pub struct BimapEngine<LS, RS> {
    left: LS,
    right: RS,
    len: usize,
}

impl<LS: BimapSide, RS: BimapSide> BimapEngine<LS, RS> {
    /// Number of pairs.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// `true` when the bimap holds no pair.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Swap the sides: the right keys become the left keys.
    #[inline]
    #[must_use]
    pub fn inverse(self) -> BimapEngine<RS, LS> {
        BimapEngine {
            left: self.right,
            right: self.left,
            len: self.len,
        }
    }

    /// `true` if a pair has a left key equivalent to `query`.
    #[inline]
    pub fn contains_left<Q: ?Sized>(&self, query: &Q) -> bool
    where
        LS: BorrowedBimapSide<Q>,
    {
        self.left.pair_of(query).is_some()
    }

    /// `true` if a pair has a right key equivalent to `query`.
    #[inline]
    pub fn contains_right<Q: ?Sized>(&self, query: &Q) -> bool
    where
        RS: BorrowedBimapSide<Q>,
    {
        self.right.pair_of(query).is_some()
    }

    /// Right key paired with the left key equivalent to `query`.
    #[inline]
    pub fn get_by_left<Q: ?Sized>(&self, query: &Q) -> Option<&RS::Key>
    where
        LS: BorrowedBimapSide<Q>,
        RS: RefValueBimapSide,
    {
        self.left.pair_of(query).map(|p| self.right.key_at(p))
    }

    /// Left key paired with the right key equivalent to `query`.
    #[inline]
    pub fn get_by_right<Q: ?Sized>(&self, query: &Q) -> Option<&LS::Key>
    where
        RS: BorrowedBimapSide<Q>,
        LS: RefValueBimapSide,
    {
        self.right.pair_of(query).map(|p| self.left.key_at(p))
    }

    /// Reconstructed right key paired with the left key equivalent to `query`.
    #[inline]
    pub fn decode_by_left<Q: ?Sized>(&self, query: &Q) -> Option<RS::Key>
    where
        LS: BorrowedBimapSide<Q>,
        RS: DecodedValueBimapSide,
    {
        self.left
            .pair_of(query)
            .map(|p| self.right.decoded_key_at(p))
    }

    /// Reconstructed left key paired with the right key equivalent to `query`.
    #[inline]
    pub fn decode_by_right<Q: ?Sized>(&self, query: &Q) -> Option<LS::Key>
    where
        RS: BorrowedBimapSide<Q>,
        LS: DecodedValueBimapSide,
    {
        self.right
            .pair_of(query)
            .map(|p| self.left.decoded_key_at(p))
    }

    /// The left keys as a frozen set, shared without copying keys.
    #[inline]
    pub fn left_set(&self) -> LS::Set
    where
        LS: EncodedSetSide,
    {
        self.left.key_set()
    }

    /// The right keys as a frozen set, shared without copying keys.
    #[inline]
    pub fn right_set(&self) -> RS::Set
    where
        RS: EncodedSetSide,
    {
        self.right.key_set()
    }

    /// Borrowed pairs in an unspecified but fixed order.
    pub fn pairs(&self) -> Pairs<'_, LS, RS>
    where
        LS: RefValueBimapSide,
        RS: RefValueBimapSide,
    {
        Pairs {
            bimap: self,
            front: 0,
            back: self.len,
        }
    }
}

#[cfg(feature = "alloc")]
impl<LS, RS> BimapEngine<LS, RS> {
    /// Build from pairs with default side settings.
    ///
    /// # Errors
    /// Returns every input pair, in input order, with the first conflict on
    /// each side; no key is dropped.
    pub fn try_from_pairs<L, R>(
        pairs: alloc::vec::Vec<(L, R)>,
    ) -> Result<Self, crate::Rejected<alloc::vec::Vec<(L, R)>, BimapError>>
    where
        LS: BimapSideBuild<L>,
        RS: BimapSideBuild<R>,
        LS::Config: Default,
        RS::Config: Default,
    {
        Self::try_from_pairs_with(&LS::Config::default(), &RS::Config::default(), pairs)
    }

    /// Build from pairs with explicit side settings.
    ///
    /// Both sides plan from borrowed keys first; keys move into the sides
    /// only when both plans succeed.
    ///
    /// # Errors
    /// Returns every input pair, in input order, with the first conflict on
    /// each side; no key is dropped.
    pub fn try_from_pairs_with<L, R>(
        left_config: &LS::Config,
        right_config: &RS::Config,
        pairs: alloc::vec::Vec<(L, R)>,
    ) -> Result<Self, crate::Rejected<alloc::vec::Vec<(L, R)>, BimapError>>
    where
        LS: BimapSideBuild<L>,
        RS: BimapSideBuild<R>,
    {
        let len = pairs.len();
        let (left_keys, right_keys): (alloc::vec::Vec<L>, alloc::vec::Vec<R>) =
            pairs.into_iter().unzip();
        let left_plan = LS::plan_from_keys(left_config, &left_keys);
        let right_plan = RS::plan_from_keys(right_config, &right_keys);
        match (left_plan, right_plan) {
            (Ok(lp), Ok(rp)) => Ok(Self {
                left: LS::commit(lp, left_keys),
                right: RS::commit(rp, right_keys),
                len,
            }),
            (left, right) => {
                let error = conflict(left.err(), right.err());
                let input = left_keys.into_iter().zip(right_keys).collect();
                Err(crate::Rejected { input, error })
            }
        }
    }
}

#[cfg(feature = "alloc")]
fn conflict(left: Option<SidePlanError>, right: Option<SidePlanError>) -> BimapError {
    match (left, right) {
        (
            Some(SidePlanError::Duplicate {
                first: l1,
                second: l2,
            }),
            Some(SidePlanError::Duplicate {
                first: r1,
                second: r2,
            }),
        ) => BimapError::BothConflict {
            left: (l1, l2),
            right: (r1, r2),
        },
        (Some(SidePlanError::Duplicate { first, second }), _) => {
            BimapError::LeftConflict { first, second }
        }
        (Some(SidePlanError::Capacity), _) => BimapError::LeftCapacity,
        (None, Some(SidePlanError::Duplicate { first, second })) => {
            BimapError::RightConflict { first, second }
        }
        (None, Some(SidePlanError::Capacity) | None) => BimapError::RightCapacity,
    }
}

/// Iterator over the borrowed pairs of a [`BimapEngine`].
pub struct Pairs<'a, LS, RS> {
    bimap: &'a BimapEngine<LS, RS>,
    front: usize,
    back: usize,
}

impl<LS, RS> fmt::Debug for Pairs<'_, LS, RS> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pairs")
            .field("remaining", &(self.back - self.front))
            .finish_non_exhaustive()
    }
}

impl<LS, RS> Clone for Pairs<'_, LS, RS> {
    fn clone(&self) -> Self {
        Self {
            bimap: self.bimap,
            front: self.front,
            back: self.back,
        }
    }
}

impl<'a, LS, RS> Iterator for Pairs<'a, LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
{
    type Item = (&'a LS::Key, &'a RS::Key);

    fn next(&mut self) -> Option<Self::Item> {
        if self.front == self.back {
            return None;
        }
        let p = self.front;
        self.front += 1;
        Some((self.bimap.left.key_at(p), self.bimap.right.key_at(p)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.back - self.front;
        (n, Some(n))
    }
}

impl<LS, RS> DoubleEndedIterator for Pairs<'_, LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
{
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front == self.back {
            return None;
        }
        self.back -= 1;
        let p = self.back;
        Some((self.bimap.left.key_at(p), self.bimap.right.key_at(p)))
    }
}

impl<LS, RS> ExactSizeIterator for Pairs<'_, LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
{
}

impl<LS, RS> core::iter::FusedIterator for Pairs<'_, LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
{
}

/// Logical equality: the same set of pairs, independent of pair numbers.
impl<LS, RS> PartialEq for BimapEngine<LS, RS>
where
    LS: RefValueBimapSide + BorrowedBimapSide<<LS as BimapSideInspect>::Key>,
    RS: RefValueBimapSide,
    RS::Key: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self
                .pairs()
                .all(|(l, r)| other.get_by_left(l).is_some_and(|o| o == r))
    }
}

impl<LS, RS> Eq for BimapEngine<LS, RS>
where
    LS: RefValueBimapSide + BorrowedBimapSide<<LS as BimapSideInspect>::Key>,
    RS: RefValueBimapSide,
    RS::Key: Eq,
{
}

impl<LS, RS> fmt::Debug for BimapEngine<LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
    LS::Key: fmt::Debug,
    RS::Key: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.pairs()).finish()
    }
}

impl<LS: crate::SnapshotBimapSide, RS: crate::SnapshotBimapSide> sealed::SnapshotValue
    for BimapEngine<LS, RS>
{
}
impl<LS: crate::SnapshotBimapSide, RS: crate::SnapshotBimapSide> crate::SnapshotValue
    for BimapEngine<LS, RS>
{
}
