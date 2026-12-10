//! Borrowed integer set expressions (`IntSetExpr`), sound `u128` cardinality
//! bounds (`IntSetCardinalityBounds`), and cursor/windowed execution
//! (`ADR-0023`, `frost-6am.5`).
//!
//! An [`IntSetExpr`] composes borrowed integer sets using intersection
//! ([`and`](IntSetExpr::and)), union ([`or`](IntSetExpr::or)), left difference
//! ([`and_not`](IntSetExpr::and_not)), symmetric difference / odd parity
//! ([`xor`](IntSetExpr::xor)), bounded-universe complement
//! ([`complement_in`](IntSetExpr::complement_in)), and inclusive range
//! restriction ([`within_range`](IntSetExpr::within_range)) without
//! materializing intermediate result sets.
//!
//! Single-leaf views are inline and allocation-free. Compound plans are stored
//! in a private `u32`-indexed acyclic arena with iterative evaluation and
//! `Drop`, so deep expressions never overflow the call stack.
//!
//! # Trait Firewalls
//!
//! [`IntSetExpr`] implements [`ElementType`], [`SetContains<K>`], and
//! [`ValueElements`]. It deliberately withholds [`SnapshotValue`](crate::SnapshotValue),
//! [`Elements`](crate::read::Elements), [`SetGet`](crate::read::SetGet),
//! [`Len`](crate::read::Len), [`Cardinality`](crate::read::Cardinality) (`u64`),
//! [`Eq`], and [`Hash`]. Materialize with [`IntSetExpr::materialize`] before
//! publishing a snapshot or storing an owned set.

mod arena;
mod bounds;
mod exec;
mod leaf;

use core::fmt;
use core::marker::PhantomData;
use core::ops::{Bound, RangeBounds};

use crate::integer::storage::{Storage, Word};
use crate::integer::{FrozenIntSet, IntKey, IntSetError, IntSetPolicy};
use crate::read::{ElementType, SetContains, ValueElements};
use crate::shared::Shared;
use frost_domain::IntWord as _;

use arena::Plan;
use bounds::word_max_u64;
use exec::{collect_words_plan, count_wide_plan, first_word_plan};

pub use bounds::IntSetCardinalityBounds;
pub use exec::IntSetExprIter;

#[allow(
    unused_imports,
    reason = "crate-private leaf protocol re-exported for sibling families (persistent/flat)"
)]
pub(crate) use leaf::{DynCursor, DynLeaf, LeafCursor, LeafSource};

/// Convert an arbitrary `RangeBounds<K>` into an inclusive encoded word pair
/// `(lo, hi)`, or `None` if the range is empty.
///
/// Never fabricates codes: only keys supplied by the caller are encoded, and
/// cursors skip any codec gaps inside `[lo, hi]`.
fn encode_range_bounds<K: IntKey>(bounds: impl RangeBounds<K>) -> Option<(K::Word, K::Word)> {
    let max_u64 = word_max_u64::<K::Word>();
    let lo_u64 = match bounds.start_bound() {
        Bound::Unbounded => 0_u64,
        Bound::Included(k) => k.encode().to_u64(),
        Bound::Excluded(k) => {
            let v = k.encode().to_u64();
            if v >= max_u64 {
                return None;
            }
            v + 1
        }
    };
    let hi_u64 = match bounds.end_bound() {
        Bound::Unbounded => max_u64,
        Bound::Included(k) => k.encode().to_u64(),
        Bound::Excluded(k) => k.encode().to_u64().checked_sub(1)?,
    };
    if lo_u64 > hi_u64 {
        return None;
    }
    Some((K::Word::from_u64(lo_u64), K::Word::from_u64(hi_u64)))
}

/// A borrowed, composable boolean expression over integer sets of one logical
/// key type `K`.
///
/// Construct a leaf view with [`FrozenIntSet::view`] or `IntSetExpr::from(&set)`,
/// combine expressions with [`and`](Self::and), [`or`](Self::or),
/// [`and_not`](Self::and_not), [`xor`](Self::xor),
/// [`complement_in`](Self::complement_in), and
/// [`within_range`](Self::within_range), and terminate with
/// [`contains`](Self::contains), [`is_empty`](Self::is_empty),
/// [`first`](Self::first), [`iter`](Self::iter),
/// [`iter_range`](Self::iter_range), [`iter_window`](Self::iter_window),
/// [`cardinality_bounds`](Self::cardinality_bounds),
/// [`count_wide`](Self::count_wide), [`try_cardinality`](Self::try_cardinality),
/// or [`materialize`](Self::materialize).
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::integer::{FrozenIntSet, IntSetPolicy};
/// let a: FrozenIntSet<u32> = [1, 2, 3, 4, 5].into_iter().collect();
/// let b: FrozenIntSet<u32> = [3, 4, 5, 6].into_iter().collect();
/// let c: FrozenIntSet<u32> = [4].into_iter().collect();
/// let expr = a.view().and(&b).and_not(&c);
/// assert_eq!(expr.count_wide(), 2);
/// assert_eq!(expr.iter().collect::<Vec<_>>(), [3, 5]);
/// let frozen = expr.materialize(IntSetPolicy::auto()).unwrap();
/// assert_eq!(frozen.iter().collect::<Vec<_>>(), [3, 5]);
/// ```
#[must_use]
pub struct IntSetExpr<'a, K: IntKey> {
    plan: Plan<'a, K::Word>,
    key: PhantomData<K>,
}

impl<K: IntKey> FrozenIntSet<K> {
    /// Borrow this set as a zero-allocation leaf [`IntSetExpr`].
    #[inline]
    pub fn view(&self) -> IntSetExpr<'_, K> {
        IntSetExpr::from(self)
    }
}

impl<'a, K: IntKey> From<&'a FrozenIntSet<K>> for IntSetExpr<'a, K> {
    #[inline]
    fn from(set: &'a FrozenIntSet<K>) -> Self {
        Self::from_leaf(set.shared_storage())
    }
}

impl<K: IntKey> Default for IntSetExpr<'_, K> {
    #[inline]
    fn default() -> Self {
        Self::empty()
    }
}

impl<K: IntKey> Clone for IntSetExpr<'_, K> {
    /// Clones the lightweight plan structure without cloning underlying set data.
    fn clone(&self) -> Self {
        Self {
            plan: self.plan.clone(),
            key: PhantomData,
        }
    }
}

impl<'a, K: IntKey> IntSetExpr<'a, K> {
    /// Construct an empty integer set expression without heap allocation.
    #[inline]
    pub fn empty() -> Self {
        Self {
            plan: Plan::Empty,
            key: PhantomData,
        }
    }

    /// Construct a leaf expression from any crate-private [`DynLeaf`] source
    /// (used by [`FrozenIntSet`] and reserved for sibling integer families).
    #[inline]
    pub(crate) fn from_leaf(leaf: &'a DynLeaf<'a, K::Word>) -> Self {
        Self {
            plan: Plan::from_leaf(leaf),
            key: PhantomData,
        }
    }

    /// Intersect this expression with `rhs` (`self ∩ rhs`).
    #[inline]
    pub fn and(self, rhs: impl Into<Self>) -> Self {
        Self {
            plan: self.plan.and(rhs.into().plan),
            key: PhantomData,
        }
    }

    /// Form the union of this expression with `rhs` (`self ∪ rhs`).
    #[inline]
    pub fn or(self, rhs: impl Into<Self>) -> Self {
        Self {
            plan: self.plan.or(rhs.into().plan),
            key: PhantomData,
        }
    }

    /// Subtract `rhs` from this expression (`self \ rhs`, left difference).
    #[inline]
    pub fn and_not(self, rhs: impl Into<Self>) -> Self {
        Self {
            plan: self.plan.and_not(rhs.into().plan),
            key: PhantomData,
        }
    }

    /// Symmetric difference / odd-parity XOR with `rhs` (`self △ rhs`).
    #[inline]
    pub fn xor(self, rhs: impl Into<Self>) -> Self {
        Self {
            plan: self.plan.xor(rhs.into().plan),
            key: PhantomData,
        }
    }

    /// Bounded complement of `self` within an explicit valid `universe`
    /// (`universe \ self`).
    ///
    /// Never synthesizes unobserved codes for restricted codecs because every
    /// candidate originates from `universe`.
    #[inline]
    pub fn complement_in(self, universe: impl Into<Self>) -> Self {
        universe.into().and_not(self)
    }

    /// Restrict this expression to keys lying within `range`.
    ///
    /// Never fabricates codes: cursors seek directly to the encoded lower bound
    /// and stop at the encoded upper bound, skipping any codec gaps.
    pub fn within_range(self, range: impl RangeBounds<K>) -> Self {
        match encode_range_bounds(range) {
            Some((lo, hi)) => Self {
                plan: self.plan.within_encoded_range(lo, hi),
                key: PhantomData,
            },
            None => Self::empty(),
        }
    }

    /// Membership lookup without materializing intermediate sets.
    ///
    /// Encodes `key` once and evaluates the plan iteratively with envelope and
    /// boolean short-circuiting.
    #[inline]
    pub fn contains(&self, key: &K) -> bool {
        self.plan.contains_word(key.encode())
    }

    /// Guaranteed `u128` cardinality lower and upper bounds in `O(1)`.
    #[inline]
    pub fn cardinality_bounds(&self) -> IntSetCardinalityBounds {
        self.plan.bounds()
    }

    /// Whether the expression produces no members.
    ///
    /// Answers in `O(1)` when [`cardinality_bounds`](Self::cardinality_bounds)
    /// proves emptiness or non-emptiness; otherwise short-circuits at the first
    /// verified member.
    pub fn is_empty(&self) -> bool {
        let bounds = self.plan.bounds();
        if bounds.is_empty() {
            return true;
        }
        if bounds.is_non_empty() {
            return false;
        }
        first_word_plan(&self.plan).is_none()
    }

    /// Return the minimum logical member of the expression, short-circuiting
    /// without computing the full set.
    pub fn first(&self) -> Option<K> {
        first_word_plan(&self.plan).map(FrozenIntSet::<K>::decode_word)
    }

    /// Exact logical cardinality in `u128`.
    ///
    /// Never overflows even for a full `2^64` union over `u64` keys. Uses
    /// cached exact bounds, native two-leaf kernels, or `2^16`-windowed 64-bit
    /// evaluation when eligible without decoding keys.
    pub fn count_wide(&self) -> u128 {
        count_wide_plan(&self.plan)
    }

    /// Exact logical cardinality checked against `u64`.
    ///
    /// # Errors
    /// Returns [`IntSetError::CardinalityOverflow`] only when the actual exact
    /// cardinality exceeds `u64::MAX`.
    pub fn try_cardinality(&self) -> Result<u64, IntSetError> {
        u64::try_from(self.count_wide()).map_err(|_| IntSetError::CardinalityOverflow)
    }

    /// Ascending iterator over all logical members of this expression.
    ///
    /// Each call constructs independent cursor state. No `&K` reference is
    /// borrowed from compressed or computed storage.
    pub fn iter(&self) -> IntSetExprIter<'_, 'a, K> {
        IntSetExprIter::new(&self.plan, None, 0, None)
    }

    /// Ascending iterator restricted to members within `range`.
    ///
    /// Cursors seek directly to the encoded lower bound and stop at the upper
    /// bound without scanning outside the requested range.
    pub fn iter_range(&self, range: impl RangeBounds<K>) -> IntSetExprIter<'_, 'a, K> {
        match encode_range_bounds(range) {
            Some(encoded) => IntSetExprIter::new(&self.plan, Some(encoded), 0, None),
            None => IntSetExprIter::new(&Plan::Empty, None, 0, Some(0)),
        }
    }

    /// Ascending windowed iterator skipping the first `offset` matching members
    /// and yielding at most `limit` members.
    ///
    /// Skipped matches are not decoded to `K`.
    pub fn iter_window(&self, offset: u64, limit: usize) -> IntSetExprIter<'_, 'a, K> {
        IntSetExprIter::new(&self.plan, None, offset, Some(limit))
    }

    /// Ascending iterator combining an encoded range seek (`range`) with
    /// result-window slicing (`offset`, `limit`).
    pub fn iter_range_window(
        &self,
        range: impl RangeBounds<K>,
        offset: u64,
        limit: usize,
    ) -> IntSetExprIter<'_, 'a, K> {
        match encode_range_bounds(range) {
            Some(encoded) => IntSetExprIter::new(&self.plan, Some(encoded), offset, Some(limit)),
            None => IntSetExprIter::new(&Plan::Empty, None, 0, Some(0)),
        }
    }

    /// Materialize the expression into an owned [`FrozenIntSet`] under an
    /// explicit [`IntSetPolicy`].
    ///
    /// Feeds canonical ascending encoded codes directly to the storage planner
    /// without decoding and re-encoding `K`. Identity and empty shortcuts still
    /// validate `policy` so forced-backend errors remain observable.
    ///
    /// # Errors
    /// Returns [`IntSetError::DenseBudgetExceeded`],
    /// [`IntSetError::RoaringPartitionLimit`], or
    /// [`IntSetError::CardinalityOverflow`] when `policy` rejects the result.
    pub fn materialize(&self, policy: IntSetPolicy) -> Result<FrozenIntSet<K>, IntSetError> {
        if self.plan.bounds().is_empty() {
            return Storage::<K::Word>::from_sorted(alloc::vec::Vec::new(), policy)
                .map(|storage| FrozenIntSet::from_shared(Shared::new(storage), policy.limits()));
        }
        if let Plan::Leaf(leaf) = &self.plan
            && let Some(shared) = leaf.as_shared_storage()
        {
            return shared
                .replan_shared(policy)
                .map(|storage| FrozenIntSet::from_shared(storage, policy.limits()));
        }
        let words = collect_words_plan(&self.plan);
        let storage = Storage::<K::Word>::from_sorted(words, policy)?;
        Ok(FrozenIntSet::from_shared(
            Shared::new(storage),
            policy.limits(),
        ))
    }
}

impl<K: IntKey> fmt::Debug for IntSetExpr<'_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntSetExpr")
            .field("nodes", &self.plan.node_count())
            .field("leaves", &self.plan.leaf_count())
            .field("bounds", &self.plan.bounds())
            .finish_non_exhaustive()
    }
}

impl<K: IntKey> ElementType for IntSetExpr<'_, K> {
    type Item = K;
}

impl<K: IntKey> SetContains<K> for IntSetExpr<'_, K> {
    #[inline]
    fn contains(&self, key: &K) -> bool {
        self.contains(key)
    }
}

impl<'a, K: IntKey> ValueElements for IntSetExpr<'a, K> {
    type Values<'s>
        = IntSetExprIter<'s, 'a, K>
    where
        Self: 's;

    #[inline]
    fn values(&self) -> Self::Values<'_> {
        self.iter()
    }
}

impl<'e, 'a, K: IntKey> IntoIterator for &'e IntSetExpr<'a, K> {
    type Item = K;
    type IntoIter = IntSetExprIter<'e, 'a, K>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
