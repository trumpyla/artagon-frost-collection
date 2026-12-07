//! IEEE-754 floating-point discrete value domains [`NotNanF32`] and
//! [`NotNanF64`].
//!
//! - `#[repr(transparent)]` over the primitive float.
//! - `NaN` is rejected on construction (`NanError`).
//! - `-0.0` is canonicalized to `+0.0`, giving every value one representation.
//! - Encodes via offset binary into `u32`/`u64`, preserving strict order and
//!   cover-preserving adjacency across `[-inf, +inf]` (including subnormals and
//!   finite extrema).

use crate::__private::{BoundedSpec, CoverSpec, True};
use crate::interval::Interval;
use crate::query::DomainQuery;
use crate::traits::{
    Below64, BoundedCardinality, CoverPreserving, CoveredDomain, Discrete, DiscreteDomain, Domain,
    Greatest, Least, LowerBounded, OrderedDomain, OrderedDomainExt, Ranked, UpperBounded,
    WordCodec,
};
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::ops::{Bound, RangeBounds};

/// Error returned when attempting to construct a [`NotNanF32`] or
/// [`NotNanF64`] from `NaN`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NanError;

impl fmt::Display for NanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NaN is not a member of a NotNan floating-point domain")
    }
}

impl core::error::Error for NanError {}

macro_rules! float_domain {
    ($name:ident, $f:ty, $w:ty, $i:ty, $sign:expr, $inf:expr) => {
        #[doc = concat!("A non-`NaN` `", stringify!($f), "` with `-0.0` canonicalized to `+0.0`.")]
        #[derive(Clone, Copy, Debug, Default)]
        #[repr(transparent)]
        pub struct $name($f);

        impl $name {
            const SIGN: $w = $sign;
            const INF_BITS: $w = $inf;
            const MIN_WORD: $w = Self::SIGN - Self::INF_BITS;
            const MAX_WORD: $w = Self::SIGN + Self::INF_BITS;

            /// Negative infinity (domain minimum).
            pub const NEG_INFINITY: Self = Self(<$f>::NEG_INFINITY);
            /// Positive infinity (domain maximum).
            pub const INFINITY: Self = Self(<$f>::INFINITY);
            /// Most negative finite float (`f::MIN`).
            pub const MIN_FINITE: Self = Self(<$f>::MIN);
            /// Most positive finite float (`f::MAX`).
            pub const MAX_FINITE: Self = Self(<$f>::MAX);
            /// Canonical positive zero (`+0.0`).
            pub const ZERO: Self = Self(0.0);

            /// Constructs `Self`, returning `None` for `NaN` and canonicalizing `-0.0` to `+0.0`.
            #[inline]
            pub const fn new(x: $f) -> Option<Self> {
                if x.is_nan() {
                    None
                } else {
                    Some(Self(x + 0.0))
                }
            }

            /// Returns the underlying non-`NaN` primitive float.
            #[inline]
            pub const fn get(self) -> $f {
                self.0
            }

            #[inline]
            #[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
            const fn word(self) -> $w {
                let bits = self.0.to_bits();
                let neg = ((bits as $i) >> (<$w>::BITS - 1)) as $w;
                let mag = bits & !Self::SIGN;
                Self::SIGN.wrapping_add((mag ^ neg).wrapping_sub(neg))
            }

            #[inline]
            const fn from_word(w: $w) -> Option<Self> {
                let (neg, mag) = if w >= Self::SIGN {
                    (0, w - Self::SIGN)
                } else {
                    (Self::SIGN, Self::SIGN - w)
                };
                if mag <= Self::INF_BITS {
                    Some(Self(<$f>::from_bits(neg | mag)))
                } else {
                    None
                }
            }

            /// Builds a canonical [`Interval`] from primitive float bounds;
            /// returns `None` if any bound is `NaN`.
            pub fn interval<R: RangeBounds<$f>>(r: R) -> Option<Interval<Self>> {
                let conv = |b: Bound<&$f>| -> Option<Bound<Self>> {
                    Some(match b {
                        Bound::Included(&x) => Bound::Included(Self::new(x)?),
                        Bound::Excluded(&x) => Bound::Excluded(Self::new(x)?),
                        Bound::Unbounded => Bound::Unbounded,
                    })
                };
                Some(Self::from_bounds((
                    conv(r.start_bound())?,
                    conv(r.end_bound())?,
                )))
            }
        }

        impl PartialEq for $name {
            #[inline]
            fn eq(&self, other: &Self) -> bool {
                self.word() == other.word()
            }
        }

        impl Eq for $name {}

        impl PartialOrd for $name {
            #[inline]
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for $name {
            #[inline]
            fn cmp(&self, other: &Self) -> Ordering {
                self.word().cmp(&other.word())
            }
        }

        impl Hash for $name {
            #[inline]
            fn hash<H: Hasher>(&self, state: &mut H) {
                self.word().hash(state);
            }
        }

        impl TryFrom<$f> for $name {
            type Error = NanError;

            #[inline]
            fn try_from(x: $f) -> Result<Self, NanError> {
                Self::new(x).ok_or(NanError)
            }
        }

        impl From<$name> for $f {
            #[inline]
            fn from(x: $name) -> $f {
                x.0
            }
        }

        impl Domain for $name {}

        impl WordCodec for $name {
            type Word = $w;

            #[inline]
            fn encode(&self) -> $w {
                self.word()
            }

            #[inline]
            fn decode(word: &$w) -> Option<Self> {
                Self::from_word(*word)
            }
        }

        impl OrderedDomain for $name {
            type Density = Discrete;
            type Lower = Least;
            type Upper = Greatest;
        }

        impl CoveredDomain for $name {
            #[inline]
            fn succ(&self) -> Option<Self> {
                Self::from_word(self.word() + 1)
            }
        }

        impl DiscreteDomain for $name {
            #[inline]
            fn pred(&self) -> Option<Self> {
                Self::from_word(self.word() - 1)
            }
        }

        impl LowerBounded for $name {
            #[inline]
            fn least() -> Self {
                Self::NEG_INFINITY
            }
        }

        impl UpperBounded for $name {
            #[inline]
            fn greatest() -> Self {
                Self::INFINITY
            }
        }

        impl CoverPreserving for $name {}

        impl Ranked for $name {
            type CardClass = Below64;

            #[inline]
            fn rank(&self) -> u128 {
                u128::from(self.word() - Self::MIN_WORD)
            }
        }

        impl BoundedCardinality for $name {
            const CARDINALITY: u128 = (Self::MAX_WORD - Self::MIN_WORD) as u128 + 1;
        }

        impl CoverSpec for $name {
            type Tag = True;
        }

        impl BoundedSpec for $name {
            type FitsU128 = True;
            const CARDINALITY: u128 = <Self as BoundedCardinality>::CARDINALITY;
        }

        impl DomainQuery<Self> for $name {
            #[inline]
            fn cmp_word(word: &$w, query: &Self) -> Ordering {
                word.cmp(&query.word())
            }

            #[inline]
            fn is_min_query(query: &Self) -> bool {
                *query == Self::NEG_INFINITY
            }

            #[inline]
            fn is_max_query(query: &Self) -> bool {
                *query == Self::INFINITY
            }

            #[inline]
            fn is_cover_word(word: &$w, query: &Self) -> bool {
                query.word().checked_add(1) == Some(*word) && *word <= Self::MAX_WORD
            }

            #[inline]
            fn is_cover_query(lo: &Self, hi: &Self) -> bool {
                lo.word().checked_add(1) == Some(hi.word())
            }
        }
    };
}

float_domain!(NotNanF32, f32, u32, i32, 1 << 31, 0x7F80_0000);
float_domain!(NotNanF64, f64, u64, i64, 1 << 63, 0x7FF0_0000_0000_0000);
