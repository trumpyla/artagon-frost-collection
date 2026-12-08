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
//!
//! Reference sides implement [`BimapSideInspect::KeyView`] with `&'a K`.
//! Decoding sides can use `K`. [`BimapEngine::pair_views`] supports either
//! representation, and [`BimapEngine::pairs`] continues to lend stored keys.
//! Side planners receive a projection over the original input. They report
//! key-specific failures with [`SidePlanError::Invalid`]. The engine maps
//! these to [`BimapError::LeftInvalid`] or [`BimapError::RightInvalid`]
//! with the original input position. Column-wide limits retain the existing
//! side capacity errors.

use core::borrow::Borrow;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::FusedIterator;

use crate::__private::sealed;
use crate::read::{Len, SetContains};

/// Shared view of a bimap side: its key type and its number of keys.
pub trait BimapSideInspect: sealed::BimapSideInspect {
    /// Key type stored on this side.
    type Key;
    /// A logical key, borrowed from storage or reconstructed by the side.
    type KeyView<'a>: Borrow<Self::Key>
    where
        Self: 'a;

    /// Logical key of pair `pair`.
    ///
    /// # Panics
    /// May panic when `pair >= self.side_len()`.
    fn key_view_at(&self, pair: usize) -> Self::KeyView<'_>;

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

    /// Pair at position `index` of this side's native traversal order.
    ///
    /// The default order is pair order. An ordered side traverses in
    /// ascending key order. Hashing does not use this method; it uses
    /// [`SortedBimapSide::sorted_pair`], which has no default.
    ///
    /// # Panics
    /// May panic when `index >= self.side_len()`.
    #[inline]
    fn pair_in_order(&self, index: usize) -> usize {
        index
    }
}

/// Side that can visit its keys in strictly ascending key order.
///
/// The order depends only on the keys, never on pair numbers, so a bimap with
/// a sorted left side hashes its logical pair set. The rank method has no
/// default: a side opts in only by stating its sorted order explicitly.
///
/// This trait has no seal of its own. Its supertrait
/// [`BimapSideInspect`] is sealed, so only Frost engine crates implement it.
pub trait SortedBimapSide: BimapSideInspect {
    /// Pair whose key has rank `rank` in strictly ascending key order.
    ///
    /// For `rank` in `0..self.side_len()` the results are a permutation of
    /// the pair numbers, and the keys they name strictly ascend.
    ///
    /// # Panics
    /// May panic when `rank >= self.side_len()`.
    fn sorted_pair(&self, rank: usize) -> usize;
}

/// Side that reconstructs each key, for example by decoding a word.
pub trait DecodedValueBimapSide: BimapSideInspect + sealed::DecodedValueBimapSide {
    /// Key of pair `pair`, reconstructed.
    ///
    /// # Panics
    /// May panic when `pair >= self.side_len()`.
    fn decoded_key_at(&self, pair: usize) -> Self::Key;
}

/// Side whose keys form a frozen set, returned without copying keys.
///
/// A side that stores its keys returns a borrowed [`BimapSet`] view. A side
/// that encodes its keys may return a shared frozen set instead.
pub trait EncodedSetSide: BimapSideInspect + sealed::EncodedSetSide {
    /// Frozen set of this side's keys.
    type Set<'a>
    where
        Self: 'a;
    /// The keys of this side as a frozen set.
    fn key_set(&self) -> Self::Set<'_>;
}

/// Why a side cannot represent the key at a particular input position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SidePlanCause {
    /// The key cannot round-trip through its codec.
    Codec,
    /// Representing the key would exceed the side's capacity or policy limit.
    Capacity,
    /// The key lies outside the side's supported domain.
    Domain,
}

impl fmt::Display for SidePlanCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Codec => "key encoding failed",
            Self::Capacity => "capacity limit exceeded",
            Self::Domain => "key outside the supported domain",
        })
    }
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
    /// An input key failed validation or exceeded a limit.
    Invalid {
        /// Position in the planned key column.
        index: usize,
        /// Reason this key was rejected.
        cause: SidePlanCause,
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
            Self::Invalid { index, cause } => {
                write!(f, "key at input position {index} was rejected ({cause})")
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

    /// Plan a side without moving inputs. `key(&items[p])` borrows the key of pair `p`.
    ///
    /// # Errors
    /// Returns [`SidePlanError::Duplicate`] for the first pair of equivalent
    /// keys found, an indexed validation error, or a capacity error.
    fn plan_from_keys<I>(
        config: &Self::Config,
        items: &[I],
        key: impl Fn(&I) -> &K,
    ) -> Result<Self::Plan, SidePlanError>;

    /// Build the side from a plan and the same keys, in the same order.
    fn commit(plan: Self::Plan, items: alloc::vec::Vec<K>) -> Self;
}

/// Planning of a union side from borrowed keys, and decomposition of a side
/// back into its key column.
#[cfg(feature = "alloc")]
pub trait BimapSideBuildUnion<K>: BimapSideBuild<K> + sealed::BimapSideBuildUnion<K> {
    /// Plan a side for `items` with the settings of `self`, for example its
    /// hasher. `items[p]` is the key of pair `p` of the union.
    ///
    /// # Errors
    /// Returns [`SidePlanError::Duplicate`] for the first pair of equivalent
    /// keys found, an indexed validation error, or a capacity error.
    fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Self::Plan, SidePlanError>;

    /// Move or decode keys in pair order into the caller's reserved output.
    fn into_keys(self) -> impl Iterator<Item = K>;
}

/// Public name for a bimap side usable inside [`BimapEngine`].
///
/// Implemented for every side; the methods live on the sealed protocol
/// traits, which only Frost engine crates implement.
pub trait BimapSide: BimapSideInspect {}

impl<T: BimapSideInspect> BimapSide for T {}

/// Why a bimap cannot be built from a list of pairs, take a pair, or form a
/// union.
///
/// Positions refer to the input list. For a union they index the
/// concatenation of both operands' pairs; for an insertion the new pair has
/// position [`len`](BimapEngine::len). A pair repeated exactly conflicts on
/// both sides and is reported as [`BothConflict`](Self::BothConflict).
/// If both side plans report duplicates, the error includes both witnesses.
/// For every other combination of side failures, the left failure takes precedence.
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
    /// The left side rejected a key at its original input position.
    LeftInvalid {
        /// Index in the original input sequence.
        index: usize,
        /// Reason this key was rejected.
        cause: SidePlanCause,
    },
    /// The right side rejected a key at its original input position.
    RightInvalid {
        /// Index in the original input sequence.
        index: usize,
        /// Reason this key was rejected.
        cause: SidePlanCause,
    },
    /// The left side cannot represent its keys.
    LeftCapacity,
    /// The right side cannot represent its keys.
    RightCapacity,
    /// Storage shared by both sides, for example the pair list, cannot grow.
    Capacity,
}

impl BimapError {
    /// The conflict witnessed by an optional left and right position pair,
    /// or `None` when neither side conflicts.
    #[must_use]
    pub const fn from_witnesses(
        left: Option<(usize, usize)>,
        right: Option<(usize, usize)>,
    ) -> Option<Self> {
        match (left, right) {
            (Some(left), Some(right)) => Some(Self::BothConflict { left, right }),
            (Some((first, second)), None) => Some(Self::LeftConflict { first, second }),
            (None, Some((first, second))) => Some(Self::RightConflict { first, second }),
            (None, None) => None,
        }
    }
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
            Self::LeftInvalid { index, cause } => write!(
                f,
                "left key at input position {index} was rejected ({cause})"
            ),
            Self::RightInvalid { index, cause } => write!(
                f,
                "right key at input position {index} was rejected ({cause})"
            ),
            Self::LeftCapacity => f.write_str("the left side cannot represent its keys"),
            Self::RightCapacity => f.write_str("the right side cannot represent its keys"),
            Self::Capacity => f.write_str("the bimap cannot reserve storage for its pairs"),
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
    /// Join two sides of equal length. Pair `p` of the bimap is key `p` of
    /// each side; the caller guarantees that both sides are bijective.
    pub(crate) fn from_sides(left: LS, right: RS) -> Self {
        let len = left.side_len();
        assert_eq!(len, right.side_len(), "bimap sides differ in length");
        Self { left, right, len }
    }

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
    pub fn left_set(&self) -> LS::Set<'_>
    where
        LS: EncodedSetSide,
    {
        self.left.key_set()
    }

    /// The right keys as a frozen set, shared without copying keys.
    #[inline]
    pub fn right_set(&self) -> RS::Set<'_>
    where
        RS: EncodedSetSide,
    {
        self.right.key_set()
    }

    /// Logical key views in input pair order. Stored sides lend their keys;
    /// encoded sides may reconstruct them.
    pub fn pair_views(
        &self,
    ) -> impl DoubleEndedIterator<Item = (LS::KeyView<'_>, RS::KeyView<'_>)>
    + ExactSizeIterator
    + FusedIterator {
        (0..self.len).map(|p| (self.left.key_view_at(p), self.right.key_view_at(p)))
    }

    /// Logical pairs in ascending left-key order.
    pub fn sorted_pair_views(
        &self,
    ) -> impl DoubleEndedIterator<Item = (LS::KeyView<'_>, RS::KeyView<'_>)>
    + ExactSizeIterator
    + FusedIterator
    where
        LS: SortedBimapSide,
    {
        (0..self.len).map(|rank| {
            let p = self.left.sorted_pair(rank);
            (self.left.key_view_at(p), self.right.key_view_at(p))
        })
    }

    /// Borrowed pairs in pair order: input order for a bimap built from
    /// pairs. [`inverse`](Self::inverse) keeps this order.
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

    /// Borrowed pairs in pair order; the same iterator as
    /// [`pairs`](Self::pairs).
    #[inline]
    pub fn iter(&self) -> Pairs<'_, LS, RS>
    where
        LS: RefValueBimapSide,
        RS: RefValueBimapSide,
    {
        self.pairs()
    }
}

impl<LS, RS> BimapEngine<LS, RS> {
    /// The two sides, in order.
    pub(crate) fn into_sides(self) -> (LS, RS) {
        (self.left, self.right)
    }
}

#[cfg(feature = "alloc")]
type PairRejection<L, R> = crate::Rejected<alloc::vec::Vec<(L, R)>, BimapError>;

#[cfg(feature = "alloc")]
impl<LS, RS> BimapEngine<LS, RS> {
    /// Build from pairs with default side settings.
    ///
    /// # Errors
    /// Returns every input pair, in input order and in the input allocation,
    /// with the first conflict on each side; no key is dropped.
    pub fn try_from_pairs<L, R>(pairs: alloc::vec::Vec<(L, R)>) -> Result<Self, PairRejection<L, R>>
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
    /// Returns every input pair, in input order and in the input allocation,
    /// with the first conflict on each side; no key is dropped. An exact
    /// duplicate pair is a [`BimapError::BothConflict`]. A key column that
    /// cannot be reserved is a [`BimapError::LeftCapacity`] or
    /// [`BimapError::RightCapacity`]. When both sides reject, two duplicates
    /// produce a combined conflict. For other combinations the left failure takes precedence.
    pub fn try_from_pairs_with<L, R>(
        left_config: &LS::Config,
        right_config: &RS::Config,
        pairs: alloc::vec::Vec<(L, R)>,
    ) -> Result<Self, PairRejection<L, R>>
    where
        LS: BimapSideBuild<L>,
        RS: BimapSideBuild<R>,
    {
        let len = pairs.len();
        let mut left_keys = alloc::vec::Vec::new();
        if left_keys.try_reserve_exact(len).is_err() {
            return Err(crate::Rejected {
                input: pairs,
                error: BimapError::LeftCapacity,
            });
        }
        let mut right_keys = alloc::vec::Vec::new();
        if right_keys.try_reserve_exact(len).is_err() {
            return Err(crate::Rejected {
                input: pairs,
                error: BimapError::RightCapacity,
            });
        }
        let left_plan = LS::plan_from_keys(left_config, &pairs, |pair| &pair.0);
        let right_plan = RS::plan_from_keys(right_config, &pairs, |pair| &pair.1);
        let (lp, rp) = match (left_plan, right_plan) {
            (Ok(lp), Ok(rp)) => (lp, rp),
            (left, right) => {
                return Err(crate::Rejected {
                    input: pairs,
                    error: conflict(left.err(), right.err(), |p| p),
                });
            }
        };
        for (left, right) in pairs {
            left_keys.push(left);
            right_keys.push(right);
        }
        Ok(Self {
            left: LS::commit(lp, left_keys),
            right: RS::commit(rp, right_keys),
            len,
        })
    }
}

#[cfg(feature = "alloc")]
type UnionPlan<LP, RP> = (alloc::vec::Vec<bool>, LP, RP);

#[cfg(feature = "alloc")]
impl<L, R, LS, RS> BimapEngine<LS, RS>
where
    LS: BimapSideInspect<Key = L> + BimapSideBuildUnion<L> + BorrowedBimapSide<L>,
    RS: BimapSideInspect<Key = R> + BimapSideBuildUnion<R> + BorrowedBimapSide<R>,
{
    /// Move two bimaps into their union. A pair of `other` equal to a pair of
    /// `self` keeps the keys of `self`; the keys of `other` are dropped.
    ///
    /// The union keeps the side settings of `self`, for example its hashers.
    ///
    /// # Errors
    /// Returns both inputs intact, with no key dropped, when a pair of
    /// `other` shares exactly one key with `self`, or shares its keys with two
    /// different pairs of `self`, or when storage cannot be reserved. The
    /// left operand’s settings validate retained keys from both operands.
    /// Positions index the pairs of `self` followed by the pairs of `other`.
    pub fn try_union_owned(
        self,
        other: Self,
    ) -> Result<Self, crate::Rejected<(Self, Self), BimapError>> {
        let (keep, left_plan, right_plan) = match self.union_plan(&other) {
            Ok(plan) => plan,
            Err(error) => {
                return Err(crate::Rejected {
                    input: (self, other),
                    error,
                });
            }
        };
        // Reserve before consuming either side. After planning, only moves and
        // the drop of the redundant keys of `other` remain.
        let total = self.len + keep.iter().filter(|&&kept| kept).count();
        let mut left = alloc::vec::Vec::new();
        let mut right = alloc::vec::Vec::new();
        if left.try_reserve_exact(total).is_err() {
            return Err(crate::Rejected {
                input: (self, other),
                error: BimapError::LeftCapacity,
            });
        }
        if right.try_reserve_exact(total).is_err() {
            return Err(crate::Rejected {
                input: (self, other),
                error: BimapError::RightCapacity,
            });
        }
        left.extend(self.left.into_keys());
        right.extend(self.right.into_keys());
        left.extend(
            other
                .left
                .into_keys()
                .zip(&keep)
                .filter_map(|(key, &kept)| kept.then_some(key)),
        );
        right.extend(
            other
                .right
                .into_keys()
                .zip(&keep)
                .filter_map(|(key, &kept)| kept.then_some(key)),
        );
        Ok(Self {
            left: LS::commit(left_plan, left),
            right: RS::commit(right_plan, right),
            len: total,
        })
    }

    /// Clone the union of two bimaps. A pair of `other` equal to a pair of
    /// `self` keeps the keys of `self`.
    ///
    /// The union keeps the side settings of `self`, for example its hashers.
    /// Validation and planning finish before any key is cloned.
    ///
    /// # Errors
    /// Returns the conflict as [`try_union_owned`](Self::try_union_owned)
    /// does, including indexed validation errors under the left operand's settings.
    pub fn try_union(&self, other: &Self) -> Result<Self, BimapError>
    where
        L: Clone,
        R: Clone,
    {
        let (keep, left_plan, right_plan) = self.union_plan(other)?;
        let total = self.len + keep.iter().filter(|&&kept| kept).count();
        let mut left = alloc::vec::Vec::new();
        let mut right = alloc::vec::Vec::new();
        left.try_reserve_exact(total)
            .map_err(|_| BimapError::LeftCapacity)?;
        right
            .try_reserve_exact(total)
            .map_err(|_| BimapError::RightCapacity)?;
        for (l, r) in self.pair_views().chain(
            other
                .pair_views()
                .zip(keep)
                .filter_map(|(pair, kept)| kept.then_some(pair)),
        ) {
            left.push(l.borrow().clone());
            right.push(r.borrow().clone());
        }
        Ok(Self {
            left: LS::commit(left_plan, left),
            right: RS::commit(right_plan, right),
            len: total,
        })
    }

    /// Mark the pairs of `other` absent from `self`, and plan both union
    /// sides from borrowed keys.
    fn union_plan(&self, other: &Self) -> Result<UnionPlan<LS::Plan, RS::Plan>, BimapError> {
        self.len
            .checked_add(other.len)
            .ok_or(BimapError::Capacity)?;
        let mut keep = alloc::vec::Vec::new();
        keep.try_reserve_exact(other.len)
            .map_err(|_| BimapError::Capacity)?;
        let mut left_conflict = None;
        let mut right_conflict = None;
        for (pair, (l, r)) in other.pair_views().enumerate() {
            let left = self.left.pair_of(l.borrow());
            let right = self.right.pair_of(r.borrow());
            if left != right {
                if let Some(first) = left {
                    left_conflict.get_or_insert((first, self.len + pair));
                }
                if let Some(first) = right {
                    right_conflict.get_or_insert((first, self.len + pair));
                }
                if left_conflict.is_some() && right_conflict.is_some() {
                    break;
                }
            }
            keep.push(left.is_none() && right.is_none());
        }
        if let Some(error) = BimapError::from_witnesses(left_conflict, right_conflict) {
            return Err(error);
        }

        let capacity = self.len + keep.iter().filter(|&&kept| kept).count();
        let mut left = alloc::vec::Vec::new();
        let mut right = alloc::vec::Vec::new();
        left.try_reserve_exact(capacity)
            .map_err(|_| BimapError::LeftCapacity)?;
        right
            .try_reserve_exact(capacity)
            .map_err(|_| BimapError::RightCapacity)?;
        for (l, r) in self.pair_views().chain(
            other
                .pair_views()
                .zip(&keep)
                .filter_map(|(pair, &kept)| kept.then_some(pair)),
        ) {
            left.push(l);
            right.push(r);
        }
        let left_plan = self.left.plan_union(&left);
        let right_plan = self.right.plan_union(&right);
        match (left_plan, right_plan) {
            (Ok(lp), Ok(rp)) => Ok((keep, lp, rp)),
            (left, right) => Err(conflict(left.err(), right.err(), |p| {
                if p < self.len {
                    p
                } else {
                    // The plan indexes the compacted output. Recover the witness
                    // in the original concatenation, including skipped duplicates.
                    self.len
                        + keep
                            .iter()
                            .enumerate()
                            .filter(|(_, kept)| **kept)
                            .nth(p - self.len)
                            .expect("plan index names a retained input")
                            .0
                }
            })),
        }
    }
}

#[cfg(feature = "alloc")]
fn conflict(
    left: Option<SidePlanError>,
    right: Option<SidePlanError>,
    pos: impl Fn(usize) -> usize,
) -> BimapError {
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
            left: (pos(l1), pos(l2)),
            right: (pos(r1), pos(r2)),
        },
        (Some(SidePlanError::Duplicate { first, second }), _) => BimapError::LeftConflict {
            first: pos(first),
            second: pos(second),
        },
        (Some(SidePlanError::Invalid { index, cause }), _) => BimapError::LeftInvalid {
            index: pos(index),
            cause,
        },
        (None, Some(SidePlanError::Invalid { index, cause })) => BimapError::RightInvalid {
            index: pos(index),
            cause,
        },
        (Some(SidePlanError::Capacity), _) => BimapError::LeftCapacity,
        (None, Some(SidePlanError::Duplicate { first, second })) => BimapError::RightConflict {
            first: pos(first),
            second: pos(second),
        },
        (None, Some(SidePlanError::Capacity)) => BimapError::RightCapacity,
        (None, None) => unreachable!("conflict() requires at least one side error"),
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

impl<LS, RS> FusedIterator for Pairs<'_, LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
{
}

impl<'a, LS, RS> IntoIterator for &'a BimapEngine<LS, RS>
where
    LS: RefValueBimapSide,
    RS: RefValueBimapSide,
{
    type Item = (&'a LS::Key, &'a RS::Key);
    type IntoIter = Pairs<'a, LS, RS>;

    fn into_iter(self) -> Self::IntoIter {
        self.pairs()
    }
}

/// Logical equality: the same set of pairs, independent of pair numbers and
/// of the side representations.
///
/// Each pair of `self` must be found, by its key on each side, at the same
/// pair of `other`.
impl<LS, RS, A, B> PartialEq<BimapEngine<A, B>> for BimapEngine<LS, RS>
where
    LS: BimapSideInspect,
    RS: BimapSideInspect,
    A: BorrowedBimapSide<LS::Key>,
    B: BorrowedBimapSide<RS::Key>,
{
    fn eq(&self, other: &BimapEngine<A, B>) -> bool {
        self.len == other.len
            && self.pair_views().all(|(l, r)| {
                other
                    .left
                    .pair_of(l.borrow())
                    .is_some_and(|pair| other.right.pair_of(r.borrow()) == Some(pair))
            })
    }
}

impl<LS, RS> Eq for BimapEngine<LS, RS>
where
    LS: BimapSideInspect + BorrowedBimapSide<<LS as BimapSideInspect>::Key>,
    RS: BimapSideInspect + BorrowedBimapSide<<RS as BimapSideInspect>::Key>,
{
}

/// Hash of the logical pair set: pairs in ascending left-key order.
///
/// Equal bimaps hash equally because their sorted left sides visit the same
/// keys in the same order.
impl<LS, RS> Hash for BimapEngine<LS, RS>
where
    LS: SortedBimapSide,
    RS: BimapSideInspect,
    LS::Key: Hash,
    RS::Key: Hash,
{
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.len.hash(state);
        for (left, right) in self.sorted_pair_views() {
            left.borrow().hash(state);
            right.borrow().hash(state);
        }
    }
}

impl<LS, RS> fmt::Debug for BimapEngine<LS, RS>
where
    LS: BimapSideInspect,
    RS: BimapSideInspect,
    LS::Key: fmt::Debug,
    RS::Key: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        for (left, right) in self.pair_views() {
            map.entry(left.borrow(), right.borrow());
        }
        map.finish()
    }
}

/// Lexicographic order of logical pairs in ascending left-key order.
impl<LS, RS> Ord for BimapEngine<LS, RS>
where
    LS: SortedBimapSide + BorrowedBimapSide<<LS as BimapSideInspect>::Key>,
    RS: BorrowedBimapSide<<RS as BimapSideInspect>::Key>,
    LS::Key: Ord,
    RS::Key: Ord,
{
    fn cmp(&self, other: &Self) -> Ordering {
        for ((a, b), (c, d)) in self.sorted_pair_views().zip(other.sorted_pair_views()) {
            let order = a
                .borrow()
                .cmp(c.borrow())
                .then_with(|| b.borrow().cmp(d.borrow()));
            if order != Ordering::Equal {
                return order;
            }
        }
        self.len.cmp(&other.len)
    }
}

impl<LS, RS> PartialOrd for BimapEngine<LS, RS>
where
    LS: SortedBimapSide + BorrowedBimapSide<<LS as BimapSideInspect>::Key>,
    RS: BorrowedBimapSide<<RS as BimapSideInspect>::Key>,
    LS::Key: Ord,
    RS::Key: Ord,
{
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<LS: BimapSide, RS: BimapSide> Len for BimapEngine<LS, RS> {
    #[inline]
    fn len(&self) -> usize {
        self.len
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

/// Borrowed set of the keys on one side of a bimap.
///
/// It traverses the keys in the side's native order: ascending for an ordered
/// side, pair order otherwise. It copies and allocates nothing.
pub struct BimapSet<'a, S> {
    side: &'a S,
}

/// Engine-crate access to raw sides. Not public API.
///
/// A raw side constructor could join two unrelated sides, so these functions
/// stay outside the `frost-collections` facade, which re-exports only named
/// items of this module. Callers guarantee the bijection invariant.
#[doc(hidden)]
pub mod __private {
    use super::{BimapEngine, BimapSet, BimapSide};

    /// Join two sides of equal length. Pair `p` is key `p` of each side.
    ///
    /// # Panics
    /// Panics when the sides differ in length.
    #[inline]
    pub fn from_sides<LS: BimapSide, RS: BimapSide>(left: LS, right: RS) -> BimapEngine<LS, RS> {
        BimapEngine::from_sides(left, right)
    }

    /// Split a bimap into its left and right sides.
    #[inline]
    pub fn into_sides<LS, RS>(bimap: BimapEngine<LS, RS>) -> (LS, RS) {
        bimap.into_sides()
    }

    /// Borrowed key set of `side`.
    #[inline]
    pub const fn key_set<S>(side: &S) -> BimapSet<'_, S> {
        BimapSet { side }
    }
}

impl<S> Clone for BimapSet<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for BimapSet<'_, S> {}

impl<'a, S: RefValueBimapSide> BimapSet<'a, S> {
    /// Number of keys.
    #[inline]
    pub fn len(&self) -> usize {
        self.side.side_len()
    }

    /// `true` when the side holds no key.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `true` if a key equivalent to `query` is a member.
    #[inline]
    pub fn contains<Q: ?Sized>(&self, query: &Q) -> bool
    where
        S: BorrowedBimapSide<Q>,
    {
        self.side.pair_of(query).is_some()
    }

    /// The keys in the side's native order.
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = &'a S::Key> + ExactSizeIterator + FusedIterator + 'a {
        let side = self.side;
        (0..side.side_len()).map(move |index| side.key_at(side.pair_in_order(index)))
    }
}

impl<S: RefValueBimapSide> fmt::Debug for BimapSet<'_, S>
where
    S::Key: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<S: RefValueBimapSide> Len for BimapSet<'_, S> {
    #[inline]
    fn len(&self) -> usize {
        self.side.side_len()
    }
}

impl<Q: ?Sized, S: RefValueBimapSide + BorrowedBimapSide<Q>> SetContains<Q> for BimapSet<'_, S> {
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        self.side.pair_of(query).is_some()
    }
}
