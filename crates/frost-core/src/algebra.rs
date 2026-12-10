//! Open algebraic traits and pure-`core` canonical combinators shared by
//! range-fold structures and mergeable sketches.
//!
//! Placing these traits in Tier 1 `frost-core` lets Tier 2 packages share a
//! single algebraic vocabulary with zero lateral Tier 2 dependencies and zero
//! new workspace seals.
//!
//! # Algebraic firewalls
//!
//! Non-idempotent combinators (`Sum`, `CheckedSum`, `BitXor`) deliberately do
//! not implement [`Band`], and signed integers do not implement [`CheckedSum`]
//! because signed checked addition is not associative across intermediate
//! overflows:
//!
//! ```compile_fail,E0277
//! # extern crate frost_core as frost;
//! use frost::algebra::{Band, Sum};
//! fn require_band<B: Band>(_x: B) {}
//! require_band(Sum(1_u64));
//! ```
//!
//! ```compile_fail,E0277
//! # extern crate frost_core as frost;
//! use frost::algebra::{Band, CheckedSum};
//! fn require_band<B: Band>(_x: B) {}
//! require_band(CheckedSum::new(1_u64));
//! ```
//!
//! ```compile_fail,E0277
//! # extern crate frost_core as frost;
//! use frost::algebra::{Band, BitXor};
//! fn require_band<B: Band>(_x: B) {}
//! require_band(BitXor(1_u64));
//! ```
//!
//! ```compile_fail,E0277
//! # extern crate frost_core as frost;
//! use frost::algebra::{CheckedSum, Semigroup};
//! fn require_semigroup<S: Semigroup>(_x: S) {}
//! require_semigroup(CheckedSum::new(1_i32));
//! ```

use core::error::Error;
use core::fmt;

/// Associative binary operation:
/// `a.combine(b).combine(c) == a.combine(&b.combine(c))`.
pub trait Semigroup: Sized {
    /// Associatively combine `self` and `other`.
    #[must_use]
    fn combine(&self, other: &Self) -> Self;
}

/// [`Semigroup`] equipped with a two-sided identity element:
/// `Self::identity().combine(&a) == a == a.combine(&Self::identity())`.
pub trait Monoid: Semigroup {
    /// Return the two-sided identity element of [`Semigroup::combine`].
    #[must_use]
    fn identity() -> Self;
}

/// Idempotent [`Semigroup`] ("band"):
/// `a.combine(&a) == a`.
///
/// Structures that overlap sub-ranges (such as sparse tables) require `Band`
/// so duplicate coverage of shared sub-ranges leaves the fold unchanged.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an idempotent semigroup (`Band`)",
    label = "overlapping folds require idempotence: `a.combine(&a) == a`",
    note = "use a non-overlapping `Semigroup` structure for sums, XOR, or other non-idempotent operations"
)]
pub trait Band: Semigroup {}

/// Error returned by [`FibredSemigroup::try_combine`] when two operands belong
/// to different runtime parameter fibres (`left.params() != right.params()`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ParamMismatch;

impl ParamMismatch {
    /// Construct a parameter-fibre mismatch error.
    #[inline]
    pub const fn new() -> Self {
        Self
    }
}

impl fmt::Display for ParamMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("cannot combine values from different parameter fibres")
    }
}

impl Error for ParamMismatch {}

/// Semigroup indexed by runtime parameters (`Params`).
///
/// Within any single parameter fibre (`a.params() == b.params()`),
/// [`try_combine`](Self::try_combine) is total and associative and
/// [`fibre_identity`](Self::fibre_identity) is a two-sided identity on that
/// fibre. Combining values from distinct fibres must return
/// `Err(ParamMismatch)`.
pub trait FibredSemigroup: Sized {
    /// Parameter descriptor identifying the algebraic fibre (such as sketch
    /// dimensions, precision, and hash seed).
    type Params: Eq;

    /// Borrow this value's runtime parameter fibre descriptor.
    fn params(&self) -> &Self::Params;

    /// Associatively combine `self` and `other` when they share the same fibre.
    ///
    /// # Errors
    /// Returns [`ParamMismatch`] when `self.params() != other.params()`.
    fn try_combine(&self, other: &Self) -> Result<Self, ParamMismatch>;

    /// Return the two-sided identity element on `self`'s parameter fibre.
    #[must_use]
    fn fibre_identity(&self) -> Self;
}

/// Idempotent [`FibredSemigroup`]: on any single parameter fibre,
/// `a.try_combine(&a) == Ok(a)`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an idempotent fibred semigroup (`FibredBand`)",
    label = "idempotent merge (`a.try_combine(&a) == Ok(a)`) is required here",
    note = "frequency sketches that sum counters are not idempotent; only join-semilattice sketches implement `FibredBand`"
)]
pub trait FibredBand: FibredSemigroup {}

/// Marker trait for fibred sketches whose [`FibredSemigroup::try_combine`]
/// behaves as a linear homomorphism over frequency/weight streams.
///
/// Implemented by linear sketches (such as standard Count-Min Sketch and Count
/// Sketch) and withheld from non-linear estimators (such as conservative-update
/// or top-k sketches).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a linear mergeable sketch (`LinearSketch`)",
    label = "a linear stream homomorphism is required here",
    note = "non-linear sketches such as conservative-update or top-k estimators do not implement `LinearSketch`"
)]
pub trait LinearSketch: FibredSemigroup {}

impl<S: Semigroup + Clone> Semigroup for Option<S> {
    #[inline]
    fn combine(&self, other: &Self) -> Self {
        match (self, other) {
            (Some(a), Some(b)) => Some(a.combine(b)),
            (Some(a), None) => Some(a.clone()),
            (None, Some(b)) => Some(b.clone()),
            (None, None) => None,
        }
    }
}

impl<S: Semigroup + Clone> Monoid for Option<S> {
    #[inline]
    fn identity() -> Self {
        None
    }
}

impl<B: Band + Clone> Band for Option<B> {}

/// Wrapping integer addition combinator (`Semigroup` + `Monoid`, not `Band`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Sum<T>(pub T);

impl<T> Sum<T> {
    /// Wrap `value` for wrapping addition.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

macro_rules! impl_sum {
    ($($t:ty),* $(,)?) => {
        $(
            impl Semigroup for Sum<$t> {
                #[inline]
                fn combine(&self, other: &Self) -> Self {
                    Self(self.0.wrapping_add(other.0))
                }
            }

            impl Monoid for Sum<$t> {
                #[inline]
                fn identity() -> Self {
                    Self(0)
                }
            }
        )*
    };
}

impl_sum!(
    u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
);

/// Unsigned-only checked integer addition combinator (`Semigroup` + `Monoid`,
/// not `Band`).
///
/// Overflow transitions to an absorbing `None` state so associativity holds
/// unconditionally for all unsigned widths. Signed integers are intentionally
/// omitted because signed intermediate overflow violates associativity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CheckedSum<T>(Option<T>);

impl<T> CheckedSum<T> {
    /// Construct a non-overflowed sum carrier holding `value`.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(Some(value))
    }

    /// Construct the absorbing overflow sentinel (`None`).
    #[inline]
    pub const fn overflow() -> Self {
        Self(None)
    }

    /// Borrow the summed value, or `None` if overflow occurred.
    #[inline]
    pub const fn get(&self) -> Option<&T> {
        self.0.as_ref()
    }

    /// Unwrap into `Option<T>`, yielding `None` on overflow.
    #[inline]
    pub fn into_option(self) -> Option<T> {
        self.0
    }

    /// Return whether this sum has overflowed.
    #[inline]
    pub const fn is_overflow(&self) -> bool {
        self.0.is_none()
    }
}

impl<T> From<T> for CheckedSum<T> {
    #[inline]
    fn from(value: T) -> Self {
        Self(Some(value))
    }
}

impl<T> From<Option<T>> for CheckedSum<T> {
    #[inline]
    fn from(value: Option<T>) -> Self {
        Self(value)
    }
}

macro_rules! impl_checked_sum_unsigned {
    ($($t:ty),* $(,)?) => {
        $(
            impl Default for CheckedSum<$t> {
                #[inline]
                fn default() -> Self {
                    Self(Some(0))
                }
            }

            impl Semigroup for CheckedSum<$t> {
                #[inline]
                fn combine(&self, other: &Self) -> Self {
                    match (self.0, other.0) {
                        (Some(a), Some(b)) => Self(a.checked_add(b)),
                        _ => Self(None),
                    }
                }
            }

            impl Monoid for CheckedSum<$t> {
                #[inline]
                fn identity() -> Self {
                    Self(Some(0))
                }
            }
        )*
    };
}

impl_checked_sum_unsigned!(u8, u16, u32, u64, u128, usize);

/// Left-biased minimum combinator (`Semigroup` + `Band`).
///
/// Retains `self` when `self.0 == other.0` to preserve left-representative
/// semantics. Lift into `Option<Min<T>>` when an empty identity is needed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Min<T>(pub T);

impl<T> Min<T> {
    /// Wrap `value` for minimum combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T: Ord + Clone> Semigroup for Min<T> {
    #[inline]
    fn combine(&self, other: &Self) -> Self {
        if self.0 <= other.0 {
            self.clone()
        } else {
            other.clone()
        }
    }
}

impl<T: Ord + Clone> Band for Min<T> {}

/// Left-biased maximum combinator (`Semigroup` + `Band`).
///
/// Retains `self` when `self.0 == other.0` to preserve left-representative
/// semantics. Lift into `Option<Max<T>>` when an empty identity is needed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Max<T>(pub T);

impl<T> Max<T> {
    /// Wrap `value` for maximum combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T: Ord + Clone> Semigroup for Max<T> {
    #[inline]
    fn combine(&self, other: &Self) -> Self {
        if self.0 >= other.0 {
            self.clone()
        } else {
            other.clone()
        }
    }
}

impl<T: Ord + Clone> Band for Max<T> {}

/// Bitwise OR combinator (`Semigroup` + `Monoid` + `Band`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct BitOr<T>(pub T);

impl<T> BitOr<T> {
    /// Wrap `value` for bitwise OR combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// Bitwise AND combinator (`Semigroup` + `Monoid` + `Band`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct BitAnd<T>(pub T);

impl<T> BitAnd<T> {
    /// Wrap `value` for bitwise AND combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// Bitwise XOR combinator (`Semigroup` + `Monoid`, not `Band`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct BitXor<T>(pub T);

impl<T> BitXor<T> {
    /// Wrap `value` for bitwise XOR combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

macro_rules! impl_bitwise {
    ($($t:ty => ($zero:expr, $ones:expr)),* $(,)?) => {
        $(
            impl Semigroup for BitOr<$t> {
                #[inline]
                fn combine(&self, other: &Self) -> Self {
                    Self(self.0 | other.0)
                }
            }

            impl Monoid for BitOr<$t> {
                #[inline]
                fn identity() -> Self {
                    Self($zero)
                }
            }

            impl Band for BitOr<$t> {}

            impl Semigroup for BitAnd<$t> {
                #[inline]
                fn combine(&self, other: &Self) -> Self {
                    Self(self.0 & other.0)
                }
            }

            impl Monoid for BitAnd<$t> {
                #[inline]
                fn identity() -> Self {
                    Self($ones)
                }
            }

            impl Band for BitAnd<$t> {}

            impl Semigroup for BitXor<$t> {
                #[inline]
                fn combine(&self, other: &Self) -> Self {
                    Self(self.0 ^ other.0)
                }
            }

            impl Monoid for BitXor<$t> {
                #[inline]
                fn identity() -> Self {
                    Self($zero)
                }
            }
        )*
    };
}

impl_bitwise!(
    u8 => (0, !0),
    u16 => (0, !0),
    u32 => (0, !0),
    u64 => (0, !0),
    u128 => (0, !0),
    usize => (0, !0),
    i8 => (0, !0),
    i16 => (0, !0),
    i32 => (0, !0),
    i64 => (0, !0),
    i128 => (0, !0),
    isize => (0, !0),
    bool => (false, true),
);

/// Left-projection combinator (`Semigroup` + `Band`, non-commutative).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct First<T>(pub T);

impl<T> First<T> {
    /// Wrap `value` for left-projection combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T: Clone> Semigroup for First<T> {
    #[inline]
    fn combine(&self, _other: &Self) -> Self {
        self.clone()
    }
}

impl<T: Clone> Band for First<T> {}

/// Right-projection combinator (`Semigroup` + `Band`, non-commutative).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Last<T>(pub T);

impl<T> Last<T> {
    /// Wrap `value` for right-projection combination.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Unwrap the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T: Clone> Semigroup for Last<T> {
    #[inline]
    fn combine(&self, other: &Self) -> Self {
        other.clone()
    }
}

impl<T: Clone> Band for Last<T> {}
