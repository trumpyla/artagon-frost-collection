//! Hygienic `#![no_std]` / `#![no_implicit_prelude]` domain definition macros:
//! [`crate::identity_encoding!`], [`crate::newtype_codec!`],
//! [`crate::newtype_domain!`], and [`crate::bounded_domain!`].

use core::fmt;

/// Error returned by `TryFrom<Inner>` on a [`crate::bounded_domain!`] newtype
/// when a value lies outside the declared inclusive range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OutOfRange<T> {
    /// Rejected input value.
    pub value: T,
    /// Inclusive lower bound of the domain.
    pub min: T,
    /// Inclusive upper bound of the domain.
    pub max: T,
}

impl<T: fmt::Debug> fmt::Display for OutOfRange<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "value {:?} is outside bounded domain {:?}..={:?}",
            self.value, self.min, self.max
        )
    }
}

impl<T: fmt::Debug> core::error::Error for OutOfRange<T> {}

/// Emits the identity [`WordCodec`](crate::WordCodec) methods (`Word = Self`,
/// zero-allocation `with_word`) inside a `WordCodec` impl block.
#[macro_export]
macro_rules! identity_encoding {
    () => {
        type Word = Self;

        #[inline]
        fn encode(&self) -> Self {
            ::core::clone::Clone::clone(self)
        }

        #[inline]
        fn decode(word: &Self) -> ::core::option::Option<Self> {
            ::core::option::Option::Some(::core::clone::Clone::clone(word))
        }

        #[inline]
        fn into_word(self) -> Self {
            self
        }

        #[inline]
        fn with_word<R>(&self, f: impl ::core::ops::FnOnce(&Self) -> R) -> R {
            f(self)
        }
    };
}

/// Implements [`Domain`](crate::Domain) and [`WordCodec`](crate::WordCodec)
/// (including zero-allocation `into_word` and `with_word`) for one or more
/// single-field tuple newtypes without claiming [`OrderedDomain`](crate::OrderedDomain).
///
/// Opaque identifiers declared with `newtype_codec!` satisfy `IntKey` (for
/// `Copy` `u32`/`u64` words) while being rejected from interval families.
///
/// Works under `#![no_std]` and `#![no_implicit_prelude]` with a renamed
/// facade crate.
#[macro_export]
macro_rules! newtype_codec {
    ($($name:ident($inner:ty)),+ $(,)?) => {
        $(
            impl $crate::Domain for $name {}

            impl $crate::WordCodec for $name {
                type Word = <$inner as $crate::WordCodec>::Word;

                #[inline]
                fn encode(&self) -> Self::Word {
                    <$inner as $crate::WordCodec>::encode(&self.0)
                }

                #[inline]
                fn decode(word: &Self::Word) -> ::core::option::Option<Self> {
                    ::core::option::Option::map(
                        <$inner as $crate::WordCodec>::decode(word),
                        $name,
                    )
                }

                #[inline]
                fn into_word(self) -> Self::Word {
                    <$inner as $crate::WordCodec>::into_word(self.0)
                }

                #[inline]
                fn with_word<R>(&self, f: impl ::core::ops::FnOnce(&Self::Word) -> R) -> R {
                    <$inner as $crate::WordCodec>::with_word(&self.0, f)
                }
            }
        )+
    };
}

/// Delegates full value-domain capabilities (`Domain`, `WordCodec` including
/// zero-allocation `into_word`/`with_word`, `OrderedDomain`, `CoveredDomain`,
/// `DiscreteDomain`, `LowerBounded`, `UpperBounded`, `Ranked`,
/// `CoverPreserving`, `BoundedCardinality`, and `DomainQuery`) for one or more
/// whole-carrier single-field tuple newtypes (`[DOM-NEWTYPE]`).
///
/// Forms and carrier requirements:
/// - `newtype_domain!(OrderId(u64), MyChar(char))` — discrete bounded carriers
///   (`Density = Discrete`, `Lower = Least`, `Upper = Greatest`). Requires the
///   newtype to implement `Copy` (for [`CoverPreserving`](crate::CoverPreserving)'s
///   supertrait check) in addition to `Clone + Eq + Ord`, and gates
///   `CoverPreserving` and `BoundedCardinality` via internal
///   `__private::{CoverSpec, BoundedSpec}` tags so `MyChar: CoverPreserving`
///   and `MyU128: BoundedCardinality` fail with `E0271`, while `OrderId` gets
///   infallible `Interval::<OrderId>::all().count()`.
/// - `newtype_domain!(Label(String): covered)` — covered lower-bounded carriers
///   (`Density = Covered`, `Lower = Least`, `Upper = NoGreatest`, plus
///   `WordCodec` and `DomainQuery<Inner>`, such as `String` and `Vec<u8>`),
///   delegating zero-allocation `into_word`, `with_word`, `CoveredDomain`,
///   `LowerBounded`, and `DomainQuery`. Does not emit `DiscreteDomain` or
///   `UpperBounded`; discrete carriers (`Density = Discrete`) should use the
///   default discrete form or implement the traits manually.
/// - `newtype_domain!(MyDense(DenseCarrier): dense)` — unbounded dense carriers
///   (`Density = Dense`, `Lower = NoLeast`, `Upper = NoGreatest`). Emits
///   `DenseDomain` and no `LowerBounded`/`UpperBounded` impls.
/// - `newtype_domain!(MyInstant(SystemTime): continuum)` — unbounded continuum
///   carriers (`Lower = NoLeast`, `Upper = NoGreatest`, such as `SystemTime`
///   and `Instant`). Emits no `LowerBounded`/`UpperBounded` impls.
///
/// Works under `#![no_std]` and `#![no_implicit_prelude]` with a renamed
/// facade crate.
#[macro_export]
macro_rules! newtype_domain {
    ($name:ident($inner:ty): covered $(,)?) => {
        $crate::newtype_domain!(@base $name($inner));

        impl $crate::CoveredDomain for $name {
            #[inline]
            fn succ(&self) -> ::core::option::Option<Self> {
                ::core::option::Option::map(
                    <$inner as $crate::CoveredDomain>::succ(&self.0),
                    $name,
                )
            }
        }

        impl $crate::LowerBounded for $name {
            #[inline]
            fn least() -> Self {
                $name(<$inner as $crate::LowerBounded>::least())
            }

            #[inline]
            fn is_least(&self) -> bool {
                <$inner as $crate::LowerBounded>::is_least(&self.0)
            }
        }

        $crate::newtype_domain!(@query $name($inner));
    };
    ($name:ident($inner:ty): dense $(,)?) => {
        $crate::newtype_domain!(@base $name($inner));

        impl $crate::DenseDomain for $name {}

        $crate::newtype_domain!(@query $name($inner));
    };
    ($name:ident($inner:ty): continuum $(,)?) => {
        $crate::newtype_domain!(@base $name($inner));
        $crate::newtype_domain!(@query $name($inner));
    };
    ($($name:ident($inner:ty)),+ $(,)?) => {
        $(
            $crate::newtype_domain!(@base $name($inner));

            impl $crate::CoveredDomain for $name {
                #[inline]
                fn succ(&self) -> ::core::option::Option<Self> {
                    ::core::option::Option::map(
                        <$inner as $crate::CoveredDomain>::succ(&self.0),
                        $name,
                    )
                }
            }

            impl $crate::DiscreteDomain for $name {
                #[inline]
                fn pred(&self) -> ::core::option::Option<Self> {
                    ::core::option::Option::map(
                        <$inner as $crate::DiscreteDomain>::pred(&self.0),
                        $name,
                    )
                }
            }

            impl $crate::LowerBounded for $name {
                #[inline]
                fn least() -> Self {
                    $name(<$inner as $crate::LowerBounded>::least())
                }

                #[inline]
                fn is_least(&self) -> bool {
                    <$inner as $crate::LowerBounded>::is_least(&self.0)
                }
            }

            impl $crate::UpperBounded for $name {
                #[inline]
                fn greatest() -> Self {
                    $name(<$inner as $crate::UpperBounded>::greatest())
                }

                #[inline]
                fn is_greatest(&self) -> bool {
                    <$inner as $crate::UpperBounded>::is_greatest(&self.0)
                }
            }

            impl $crate::Ranked for $name {
                type CardClass = <$inner as $crate::Ranked>::CardClass;

                #[inline]
                fn rank(&self) -> u128 {
                    <$inner as $crate::Ranked>::rank(&self.0)
                }
            }

            impl $crate::__private::CoverSpec for $name {
                type Tag = <$inner as $crate::__private::CoverSpec>::Tag;
            }

            impl $crate::__private::BoundedSpec for $name {
                type FitsU128 = <$inner as $crate::__private::BoundedSpec>::FitsU128;
                const CARDINALITY: u128 = <$inner as $crate::__private::BoundedSpec>::CARDINALITY;
            }

            impl $crate::CoverPreserving for $name
            where
                for<'__frost> &'__frost $inner:
                    $crate::__private::CoverSpec<Tag = $crate::__private::True>,
            {}

            impl $crate::BoundedCardinality for $name
            where
                for<'__frost> &'__frost $inner:
                    $crate::__private::BoundedSpec<FitsU128 = $crate::__private::True>,
            {
                const CARDINALITY: u128 = <$inner as $crate::__private::BoundedSpec>::CARDINALITY;
            }

            $crate::newtype_domain!(@query $name($inner));
        )+
    };
    (@base $name:ident($inner:ty)) => {
        impl $crate::Domain for $name {}

        impl $crate::WordCodec for $name {
            type Word = <$inner as $crate::WordCodec>::Word;

            #[inline]
            fn encode(&self) -> Self::Word {
                <$inner as $crate::WordCodec>::encode(&self.0)
            }

            #[inline]
            fn decode(word: &Self::Word) -> ::core::option::Option<Self> {
                ::core::option::Option::map(
                    <$inner as $crate::WordCodec>::decode(word),
                    $name,
                )
            }

            #[inline]
            fn into_word(self) -> Self::Word {
                <$inner as $crate::WordCodec>::into_word(self.0)
            }

            #[inline]
            fn with_word<R>(&self, f: impl ::core::ops::FnOnce(&Self::Word) -> R) -> R {
                <$inner as $crate::WordCodec>::with_word(&self.0, f)
            }
        }

        impl $crate::OrderedDomain for $name {
            type Density = <$inner as $crate::OrderedDomain>::Density;
            type Lower = <$inner as $crate::OrderedDomain>::Lower;
            type Upper = <$inner as $crate::OrderedDomain>::Upper;
        }
    };
    (@query $name:ident($inner:ty)) => {
        impl $crate::DomainQuery<Self> for $name {
            #[inline]
            fn cmp_word(
                word: &Self::Word,
                query: &Self,
            ) -> ::core::cmp::Ordering {
                <$inner as $crate::DomainQuery<$inner>>::cmp_word(word, &query.0)
            }

            #[inline]
            fn is_min_query(query: &Self) -> bool {
                <$inner as $crate::DomainQuery<$inner>>::is_min_query(&query.0)
            }

            #[inline]
            fn is_max_query(query: &Self) -> bool {
                <$inner as $crate::DomainQuery<$inner>>::is_max_query(&query.0)
            }

            #[inline]
            fn is_cover_word(word: &Self::Word, query: &Self) -> bool {
                <$inner as $crate::DomainQuery<$inner>>::is_cover_word(word, &query.0)
            }

            #[inline]
            fn is_cover_query(lo: &Self, hi: &Self) -> bool {
                <$inner as $crate::DomainQuery<$inner>>::is_cover_query(&lo.0, &hi.0)
            }
        }
    };
}

/// Defines a bounded primitive-integer newtype with a **private** inner field,
/// compile-time `LO <= HI` assertion, clamped `new`/`decode`/`succ`/`pred`,
/// negative signed bound support, full `u128` range safety (zero `E0600`/`E0080`),
/// forwarded `#[cfg(...)]` attributes across the struct and all generated
/// `impl` blocks, and `BoundedSpec`-gated
/// [`BoundedCardinality`](crate::BoundedCardinality) (`E0271` on
/// `2^128`-element universes) (`[DOM-NEWTYPE]`).
///
/// Works under `#![no_std]` and `#![no_implicit_prelude]` with a renamed
/// facade crate.
///
/// Malformed invocations fail cleanly with `compile_error!` rather than hitting
/// the macro recursion limit:
///
/// ```compile_fail
/// frost_domain::bounded_domain!(Bad(u8));
/// ```
#[macro_export]
macro_rules! bounded_domain {
    (
        @split_attrs
        cfg = [$($cfg:tt)*],
        other = [$($other:tt)*],
        #[cfg($($c:tt)*)]
        $($rest:tt)*
    ) => {
        $crate::bounded_domain!(
            @split_attrs
            cfg = [$($cfg)* #[cfg($($c)*)]],
            other = [$($other)*],
            $($rest)*
        );
    };
    (
        @split_attrs
        cfg = [$($cfg:tt)*],
        other = [$($other:tt)*],
        #[$attr:meta]
        $($rest:tt)*
    ) => {
        $crate::bounded_domain!(
            @split_attrs
            cfg = [$($cfg)*],
            other = [$($other)* #[$attr]],
            $($rest)*
        );
    };
    (
        @split_attrs
        cfg = [$(#[$cfg:meta])*],
        other = [$(#[$other:meta])*],
        $vis:vis struct $name:ident($inner:ty) in $range:expr
    ) => {
        $crate::bounded_domain!(
            @emit
            cfg = [$(#[$cfg])*],
            other = [$(#[$other])*],
            $vis $name($inner) in $range
        );
    };
    (
        @split_attrs
        cfg = [$(#[$cfg:meta])*],
        other = [$(#[$other:meta])*],
        $vis:vis $name:ident($inner:ty) in $range:expr
    ) => {
        $crate::bounded_domain!(
            @emit
            cfg = [$(#[$cfg])*],
            other = [$(#[$other])*],
            $vis $name($inner) in $range
        );
    };
    (
        @emit
        cfg = [$(#[$cfg:meta])*],
        other = [$(#[$other:meta])*],
        $vis:vis $name:ident($inner:ty) in $range:expr
    ) => {
        $(#[$cfg])*
        $(#[$other])*
        #[derive(
            ::core::clone::Clone,
            ::core::marker::Copy,
            ::core::fmt::Debug,
            ::core::cmp::PartialEq,
            ::core::cmp::Eq,
            ::core::cmp::PartialOrd,
            ::core::cmp::Ord,
            ::core::hash::Hash,
        )]
        #[repr(transparent)]
        $vis struct $name($inner);

        $(#[$cfg])*
        impl $name {
            const __RANGE: ::core::ops::RangeInclusive<$inner> = $range;
            const __LO: $inner = *Self::__RANGE.start();
            const __HI: $inner = *Self::__RANGE.end();
            const __CHECK_ORDER: () = ::core::assert!(
                Self::__LO <= Self::__HI,
                "bounded_domain! lower bound must be <= upper bound"
            );
            #[allow(
                clippy::cast_lossless,
                reason = "abs_diff returns an unsigned primitive width <= 128 bits"
            )]
            const __SPAN: u128 = {
                let _ = Self::__CHECK_ORDER;
                Self::__HI.abs_diff(Self::__LO) as u128
            };
            const __FITS_U128: bool = Self::__SPAN < u128::MAX;
            const __CARDINALITY: u128 = if Self::__FITS_U128 {
                Self::__SPAN + 1
            } else {
                0
            };
            const __CARD_KIND: u8 = if Self::__SPAN == 0 {
                0
            } else if Self::__SPAN < (u64::MAX as u128) {
                1
            } else if Self::__SPAN == (u64::MAX as u128) {
                2
            } else if Self::__SPAN < u128::MAX {
                3
            } else {
                4
            };

            /// Inclusive minimum value of this bounded domain.
            pub const MIN: Self = Self(Self::__LO);
            /// Inclusive maximum value of this bounded domain.
            pub const MAX: Self = Self(Self::__HI);

            /// Constructs `Self` iff `value` lies within `MIN..=MAX`.
            #[inline]
            pub const fn new(value: $inner) -> ::core::option::Option<Self> {
                if value >= Self::__LO && value <= Self::__HI {
                    ::core::option::Option::Some(Self(value))
                } else {
                    ::core::option::Option::None
                }
            }

            /// Returns the underlying primitive integer.
            #[inline]
            pub const fn get(self) -> $inner {
                self.0
            }
        }

        $(#[$cfg])*
        impl ::core::convert::TryFrom<$inner> for $name {
            type Error = $crate::OutOfRange<$inner>;

            #[inline]
            fn try_from(value: $inner) -> ::core::result::Result<Self, Self::Error> {
                match Self::new(value) {
                    ::core::option::Option::Some(v) => ::core::result::Result::Ok(v),
                    ::core::option::Option::None => ::core::result::Result::Err($crate::OutOfRange {
                        value,
                        min: Self::__LO,
                        max: Self::__HI,
                    }),
                }
            }
        }

        $(#[$cfg])*
        impl ::core::convert::From<$name> for $inner {
            #[inline]
            fn from(value: $name) -> $inner {
                value.0
            }
        }

        $(#[$cfg])*
        impl $crate::Domain for $name {}

        $(#[$cfg])*
        impl $crate::WordCodec for $name {
            type Word = <$inner as $crate::WordCodec>::Word;

            #[inline]
            fn encode(&self) -> Self::Word {
                <$inner as $crate::WordCodec>::encode(&self.0)
            }

            #[inline]
            fn decode(word: &Self::Word) -> ::core::option::Option<Self> {
                ::core::option::Option::and_then(
                    <$inner as $crate::WordCodec>::decode(word),
                    Self::new,
                )
            }

            #[inline]
            fn into_word(self) -> Self::Word {
                <$inner as $crate::WordCodec>::into_word(self.0)
            }

            #[inline]
            fn with_word<R>(&self, f: impl ::core::ops::FnOnce(&Self::Word) -> R) -> R {
                <$inner as $crate::WordCodec>::with_word(&self.0, f)
            }
        }

        $(#[$cfg])*
        impl $crate::OrderedDomain for $name {
            type Density = $crate::Discrete;
            type Lower = $crate::Least;
            type Upper = $crate::Greatest;
        }

        $(#[$cfg])*
        impl $crate::CoveredDomain for $name {
            #[inline]
            fn succ(&self) -> ::core::option::Option<Self> {
                if self.0 < Self::__HI {
                    ::core::option::Option::map(
                        <$inner as $crate::CoveredDomain>::succ(&self.0),
                        Self,
                    )
                } else {
                    ::core::option::Option::None
                }
            }
        }

        $(#[$cfg])*
        impl $crate::DiscreteDomain for $name {
            #[inline]
            fn pred(&self) -> ::core::option::Option<Self> {
                if self.0 > Self::__LO {
                    ::core::option::Option::map(
                        <$inner as $crate::DiscreteDomain>::pred(&self.0),
                        Self,
                    )
                } else {
                    ::core::option::Option::None
                }
            }
        }

        $(#[$cfg])*
        impl $crate::LowerBounded for $name {
            #[inline]
            fn least() -> Self {
                Self::MIN
            }
        }

        $(#[$cfg])*
        impl $crate::UpperBounded for $name {
            #[inline]
            fn greatest() -> Self {
                Self::MAX
            }
        }

        $(#[$cfg])*
        impl $crate::CoverPreserving for $name {}

        $(#[$cfg])*
        impl $crate::Ranked for $name {
            type CardClass = <() as $crate::__private::CardClassFromKind<{ Self::__CARD_KIND }>>::Class;

            #[inline]
            #[allow(
                clippy::cast_lossless,
                reason = "abs_diff returns an unsigned primitive width <= 128 bits"
            )]
            fn rank(&self) -> u128 {
                self.0.abs_diff(Self::__LO) as u128
            }
        }

        $(#[$cfg])*
        impl $crate::__private::CoverSpec for $name {
            type Tag = $crate::__private::True;
        }

        $(#[$cfg])*
        impl $crate::__private::BoundedSpec for $name {
            type FitsU128 = $crate::__private::BoolTag<{ Self::__FITS_U128 }>;
            const CARDINALITY: u128 = Self::__CARDINALITY;
        }

        $(#[$cfg])*
        impl $crate::BoundedCardinality for $name
        where
            for<'__frost> &'__frost Self:
                $crate::__private::BoundedSpec<FitsU128 = $crate::__private::True>,
        {
            const CARDINALITY: u128 = Self::__CARDINALITY;
        }

        $(#[$cfg])*
        impl $crate::DomainQuery<Self> for $name {
            #[inline]
            fn cmp_word(word: &Self::Word, query: &Self) -> ::core::cmp::Ordering {
                <$inner as $crate::DomainQuery<$inner>>::cmp_word(word, &query.0)
            }

            #[inline]
            fn is_min_query(query: &Self) -> bool {
                query.0 == Self::__LO
            }

            #[inline]
            fn is_max_query(query: &Self) -> bool {
                query.0 == Self::__HI
            }

            #[inline]
            fn is_cover_word(word: &Self::Word, query: &Self) -> bool {
                query.0 < Self::__HI
                    && <$inner as $crate::DomainQuery<$inner>>::is_cover_word(word, &query.0)
            }

            #[inline]
            fn is_cover_query(lo: &Self, hi: &Self) -> bool {
                lo.0 < Self::__HI
                    && <$inner as $crate::DomainQuery<$inner>>::is_cover_query(&lo.0, &hi.0)
            }
        }

        $(#[$cfg])*
        impl $crate::AffineDomain for $name {
            type Delta = u128;

            #[inline]
            fn zero_delta() -> u128 {
                0
            }

            #[inline]
            fn point_delta(lo: &Self, hi: &Self) -> ::core::option::Option<u128> {
                if lo.0 <= hi.0 {
                    ::core::option::Option::Some(
                        <$name as $crate::Ranked>::rank(hi) - <$name as $crate::Ranked>::rank(lo),
                    )
                } else {
                    ::core::option::Option::None
                }
            }

            #[inline]
            fn cut_measure(
                lo: &$crate::Cut<Self>,
                hi: &$crate::Cut<Self>,
            ) -> ::core::option::Option<u128> {
                let iv = $crate::Interval::new(*lo, *hi);
                iv.checked_count()
            }
        }
    };
    (@split_attrs $($tt:tt)*) => {
        ::core::compile_error!(
            "invalid `bounded_domain!` syntax; expected `[#[attr]...] [vis] [struct] Name(InnerInt) in LO..=HI`"
        );
    };
    (@emit $($tt:tt)*) => {
        ::core::compile_error!(
            "invalid `bounded_domain!` syntax; expected `[#[attr]...] [vis] [struct] Name(InnerInt) in LO..=HI`"
        );
    };
    ($($tt:tt)+) => {
        $crate::bounded_domain!(@split_attrs cfg = [], other = [], $($tt)+);
    };
}
