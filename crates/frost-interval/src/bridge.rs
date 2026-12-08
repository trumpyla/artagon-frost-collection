//! Bounded discrete conversion bridge between [`FrozenIntSet`] and
//! [`FrozenIntervalSet`].
//!
//! Available when `frost-interval` is built with the `int-set` feature (or via
//! `frost-collections` with both `interval` and `int-set` enabled). Both
//! directions require `K: IntKey + DiscreteDomain + BoundedDomain` and operate
//! uniformly without specialization:
//!
//! - [`FrozenIntervalSet::from_int_set`] streams coalesced encoded word runs from
//!   `frost_integer::__private::word_runs` with `O(1)` scratch space apart from
//!   output boundary storage and merges adjacent domain runs whenever
//!   `prev_hi.succ() == Some(next_lo)` (for
//!   example collapsing `'\u{D7FF}'` and `'\u{E000}'` across the UTF-16
//!   surrogate gap into one span).
//!   If emitted boundaries are not monotonic, conversion falls back to general
//!   interval normalization, which allocates additional space proportional to
//!   the number of runs.
//! - [`FrozenIntervalSet::try_to_int_set`] preflights exact domain cardinality
//!   over borrowed cuts using bounded allocation-free `succ()` stepping before
//!   allocating any staging buffer, rejecting oversized intervals such as
//!   `FrozenIntervalSet::<u64>::all()` with zero heap allocations and zero
//!   reallocations.
//!
//! ```
//! use frost_integer::integer::FrozenIntSet;
//! use frost_interval::{FrozenIntervalSet, IntBridgePolicy};
//!
//! let chars: FrozenIntSet<char> = ['\u{D7FF}', '\u{E000}'].into_iter().collect();
//! let intervals = FrozenIntervalSet::from_int_set(&chars);
//! assert_eq!(intervals.interval_count(), 1);
//! assert_eq!(intervals.count(), 2);
//!
//! let round_trip = intervals
//!     .try_to_int_set(IntBridgePolicy::with_max_members(16))
//!     .unwrap();
//! assert_eq!(round_trip, chars);
//! ```
//!
//! Opaque `IntKey` identifiers without [`OrderedDomain`](frost_domain::OrderedDomain)
//! topology are rejected at compile time (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost_integer::integer::FrozenIntSet;
//! use frost_interval::{FrozenIntervalSet, newtype_codec};
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
//! struct SnowflakeId(u64);
//! newtype_codec!(SnowflakeId(u64));
//!
//! let ints: FrozenIntSet<SnowflakeId> = [SnowflakeId(7)].into_iter().collect();
//! let _: FrozenIntervalSet<SnowflakeId> = FrozenIntervalSet::from(&ints);
//! ```
//!
//! Dense word-coded domains without [`DiscreteDomain`] are rejected (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost_integer::integer::FrozenIntSet;
//! use frost_interval::{
//!     Dense, DenseDomain, Domain, FrozenIntervalSet, Greatest, Least, LowerBounded,
//!     OrderedDomain, UpperBounded, WordCodec,
//! };
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
//! struct DenseWord(u32);
//! impl Domain for DenseWord {}
//! impl WordCodec for DenseWord {
//!     type Word = u32;
//!     fn encode(&self) -> u32 { self.0 }
//!     fn decode(w: &u32) -> Option<Self> { Some(Self(*w)) }
//! }
//! impl OrderedDomain for DenseWord {
//!     type Density = Dense;
//!     type Lower = Least;
//!     type Upper = Greatest;
//! }
//! impl DenseDomain for DenseWord {}
//! impl LowerBounded for DenseWord {
//!     fn least() -> Self { Self(0) }
//! }
//! impl UpperBounded for DenseWord {
//!     fn greatest() -> Self { Self(u32::MAX) }
//! }
//!
//! let ints: FrozenIntSet<DenseWord> = [DenseWord(1)].into_iter().collect();
//! let _ = FrozenIntervalSet::from_int_set(&ints);
//! ```
//!
//! Unbounded discrete domains lacking [`BoundedDomain`] are rejected (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost_interval::{
//!     CoveredDomain, Discrete, DiscreteDomain, Domain, FrozenIntervalSet, IntBridgePolicy, Least,
//!     LowerBounded, NoGreatest, OrderedDomain, WordCodec,
//! };
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
//! struct UnboundedSub(u32);
//! impl Domain for UnboundedSub {}
//! impl WordCodec for UnboundedSub {
//!     type Word = u32;
//!     fn encode(&self) -> u32 { self.0 }
//!     fn decode(w: &u32) -> Option<Self> { Some(Self(*w)) }
//! }
//! impl OrderedDomain for UnboundedSub {
//!     type Density = Discrete;
//!     type Lower = Least;
//!     type Upper = NoGreatest;
//! }
//! impl CoveredDomain for UnboundedSub {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! impl DiscreteDomain for UnboundedSub {
//!     fn pred(&self) -> Option<Self> { self.0.checked_sub(1).map(Self) }
//! }
//! impl LowerBounded for UnboundedSub {
//!     fn least() -> Self { Self(0) }
//! }
//!
//! let ivs = FrozenIntervalSet::of(UnboundedSub(0)..=UnboundedSub(5));
//! let _ = ivs.try_to_int_set(IntBridgePolicy::default());
//! ```

use crate::kernel::{BoundariesOf, RawCut, RawSet, cut_to_boundary};
use crate::set::FrozenIntervalSet;
use alloc::vec::Vec;
use core::fmt;
use frost_core::plan::{Rejected, TryFreezePlan};
use frost_domain::{BoundedDomain, Cut, DiscreteDomain, Interval, IntervalKey};
use frost_integer::integer::{FrozenIntSet, IntKey, IntSetError, IntSetPolicy};

/// Member-expansion budget and target storage policy for converting a
/// [`FrozenIntervalSet`] into a [`FrozenIntSet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntBridgePolicy {
    /// Maximum number of discrete domain members that may be materialized.
    pub max_members: usize,
    /// Storage representation and budget policy for the resulting [`FrozenIntSet`].
    pub set_policy: IntSetPolicy,
}

impl IntBridgePolicy {
    /// Default member expansion limit (`65,536` discrete members).
    pub const DEFAULT_MAX_MEMBERS: usize = 65_536;

    /// Construct an explicit bridge policy from a member cap and [`IntSetPolicy`].
    pub const fn new(max_members: usize, set_policy: IntSetPolicy) -> Self {
        Self {
            max_members,
            set_policy,
        }
    }

    /// Construct a bridge policy with `max_members` and [`IntSetPolicy::auto`].
    pub const fn with_max_members(max_members: usize) -> Self {
        Self {
            max_members,
            set_policy: IntSetPolicy::auto(),
        }
    }

    /// Override the target [`IntSetPolicy`] while retaining `max_members`.
    #[must_use]
    pub const fn with_set_policy(self, set_policy: IntSetPolicy) -> Self {
        Self { set_policy, ..self }
    }
}

impl Default for IntBridgePolicy {
    fn default() -> Self {
        Self::with_max_members(Self::DEFAULT_MAX_MEMBERS)
    }
}

/// Failure returned when converting a [`FrozenIntervalSet`] into a [`FrozenIntSet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IntBridgeError {
    /// Expanding the interval set's discrete domain members would exceed
    /// [`IntBridgePolicy::max_members`] (or addressable memory).
    MemberLimitExceeded {
        /// Configured member cap from [`IntBridgePolicy::max_members`].
        max_members: usize,
    },
    /// [`FrozenIntSet`] rejected the target storage policy or encoded keys.
    IntSet(IntSetError),
}

impl fmt::Display for IntBridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MemberLimitExceeded { max_members } => write!(
                f,
                "interval set member count exceeds bridge limit of {max_members}"
            ),
            Self::IntSet(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl core::error::Error for IntBridgeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::MemberLimitExceeded { .. } => None,
            Self::IntSet(error) => Some(error),
        }
    }
}

impl From<IntSetError> for IntBridgeError {
    fn from(error: IntSetError) -> Self {
        Self::IntSet(error)
    }
}

fn decode_validated<K: IntKey>(word: &K::Word) -> K {
    K::decode(word).expect("WordCodec::decode rejected a validated FrozenIntSet code")
}

impl<V: IntervalKey> FrozenIntervalSet<V> {
    /// Convert a [`FrozenIntSet`] into a canonical [`FrozenIntervalSet`] by
    /// streaming coalesced encoded runs with `O(1)` scratch space apart from
    /// output boundary storage and merging adjacent domain runs whenever
    /// `prev_hi.succ() == Some(next_lo)`.
    /// Nonmonotonic boundaries use general normalization with additional space
    /// proportional to the number of runs.
    #[must_use]
    pub fn from_int_set(set: &FrozenIntSet<V>) -> Self
    where
        V: IntKey + DiscreteDomain + BoundedDomain,
    {
        let mut runs = frost_integer::__private::word_runs(set);
        let Some((first_lo_w, first_hi_w)) = runs.next() else {
            return Self::empty();
        };

        let mut cur_lo = decode_validated::<V>(&first_lo_w);
        let mut cur_hi = decode_validated::<V>(&first_hi_w);
        let mut starts_inside = false;
        let mut bounds: Vec<V::Word> = Vec::new();
        let mut monotonic = true;

        let mut emit_merged = |lo: V, hi: V| {
            match cut_to_boundary::<V>(Cut::Below(lo)) {
                RawCut::BelowAll => starts_inside = true,
                RawCut::At(b) => {
                    if bounds.last().is_some_and(|prev| prev >= &b.word) {
                        monotonic = false;
                    }
                    bounds.push(b.word);
                }
                RawCut::AboveAll => {}
            }
            if let RawCut::At(b) = cut_to_boundary::<V>(Cut::Above(hi)) {
                if bounds.last().is_some_and(|prev| prev >= &b.word) {
                    monotonic = false;
                }
                bounds.push(b.word);
            }
        };

        for (lo_w, hi_w) in runs {
            let next_lo = decode_validated::<V>(&lo_w);
            let next_hi = decode_validated::<V>(&hi_w);
            if cur_hi.succ().as_ref() == Some(&next_lo) {
                cur_hi = next_hi;
            } else {
                emit_merged(cur_lo, cur_hi);
                cur_lo = next_lo;
                cur_hi = next_hi;
            }
        }
        emit_merged(cur_lo, cur_hi);

        if monotonic {
            Self::from_raw(RawSet {
                starts_inside,
                bounds: BoundariesOf::<V>::from_discrete_words(bounds),
            })
        } else {
            drop(bounds);
            frost_integer::__private::word_runs(set)
                .map(|(lo_w, hi_w)| {
                    Interval::closed(decode_validated::<V>(&lo_w), decode_validated::<V>(&hi_w))
                })
                .collect()
        }
    }

    /// Materialize this interval set into a [`FrozenIntSet`] under `policy`.
    ///
    /// Preflights exact discrete domain cardinality over borrowed boundaries
    /// before allocating any output buffer: rejecting an oversized set (such as
    /// `FrozenIntervalSet::<u64>::all()`) performs zero heap allocations and
    /// zero reallocations.
    ///
    /// # Errors
    /// Returns [`IntBridgeError::MemberLimitExceeded`] if the discrete member
    /// count exceeds `policy.max_members` (or addressable capacity), or
    /// [`IntBridgeError::IntSet`] if `policy.set_policy` rejects the set.
    pub fn try_to_int_set(&self, policy: IntBridgePolicy) -> Result<FrozenIntSet<V>, IntBridgeError>
    where
        V: IntKey + DiscreteDomain + BoundedDomain,
    {
        let layout_max = (isize::MAX as usize)
            .checked_div(core::mem::size_of::<V>())
            .unwrap_or(isize::MAX as usize);
        let u64_max = usize::try_from(u64::MAX).unwrap_or(usize::MAX);
        let effective_max = policy.max_members.min(layout_max).min(u64_max);

        // Phase 1: allocation-free domain-member preflight over borrowed cuts.
        let mut exact_count: usize = 0;
        for (first, end) in self.spans() {
            let mut cursor = Some(first);
            while let Some(v) = cursor {
                if end.as_ref().is_some_and(|e| v >= *e) {
                    break;
                }
                if exact_count >= effective_max {
                    return Err(IntBridgeError::MemberLimitExceeded {
                        max_members: policy.max_members,
                    });
                }
                exact_count += 1;
                cursor = v.succ();
            }
        }

        if exact_count == 0 {
            return FrozenIntSet::try_from_iter(core::iter::empty(), policy.set_policy)
                .map_err(IntBridgeError::IntSet);
        }

        // Phase 2: stream domain-valid `succ()` members directly without a second Vec<V>.
        let iter = self.spans().flat_map(|(first, end)| {
            let mut cursor = Some(first);
            core::iter::from_fn(move || {
                let v = cursor?;
                if end.as_ref().is_some_and(|e| v >= *e) {
                    cursor = None;
                    return None;
                }
                cursor = v.succ();
                Some(v)
            })
        });
        FrozenIntSet::try_from_iter(iter, policy.set_policy).map_err(IntBridgeError::IntSet)
    }
}

impl<K: IntKey + DiscreteDomain + BoundedDomain> From<&FrozenIntSet<K>> for FrozenIntervalSet<K> {
    #[inline]
    fn from(set: &FrozenIntSet<K>) -> Self {
        Self::from_int_set(set)
    }
}

impl<K: IntKey + DiscreteDomain + BoundedDomain> From<FrozenIntSet<K>> for FrozenIntervalSet<K> {
    #[inline]
    fn from(set: FrozenIntSet<K>) -> Self {
        Self::from_int_set(&set)
    }
}

impl<K: IntKey + DiscreteDomain + BoundedDomain> TryFreezePlan<&FrozenIntervalSet<K>>
    for IntBridgePolicy
{
    type Output = FrozenIntSet<K>;
    type Error = IntBridgeError;

    #[inline]
    fn try_freeze(self, source: &FrozenIntervalSet<K>) -> Result<Self::Output, Self::Error> {
        source.try_to_int_set(self)
    }
}

impl<K: IntKey + DiscreteDomain + BoundedDomain> TryFreezePlan<FrozenIntervalSet<K>>
    for IntBridgePolicy
{
    type Output = FrozenIntSet<K>;
    type Error = Rejected<FrozenIntervalSet<K>, IntBridgeError>;

    #[inline]
    fn try_freeze(self, source: FrozenIntervalSet<K>) -> Result<Self::Output, Self::Error> {
        match source.try_to_int_set(self) {
            Ok(set) => Ok(set),
            Err(error) => Err(frost_core::__private::rejected(source, error)),
        }
    }
}
