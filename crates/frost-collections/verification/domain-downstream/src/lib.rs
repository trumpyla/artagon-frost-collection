//! Isolated `#![no_std]` + `#![no_implicit_prelude]` consumer depending solely
//! on `frost-collections` under a renamed alias (`my_frost`).
//!
//! Verifies macro hygiene, generic compiler-private topology seals,
//! `ExtensionalDomain` vs `Continuum` firewalls, `Lex` separated bounds,
//! `DomainQuery` completeness, facade privacy, and pre-shortcut `Scoped` guards
//! with paired positive and negative sibling doctests.
//!
//! # Facade Privacy (`E0433`, `E0603` + positive siblings)
//!
//! Positive control: public `my_frost::domain::Interval` resolves cleanly:
//! ```
//! let iv = my_frost::domain::Interval::closed(1u32, 3u32);
//! assert!(iv.contains(&2));
//! ```
//!
//! Negative check: `my_frost::domain::__private` is unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = core::any::type_name::<my_frost::domain::__private::True>();
//! ```
//!
//! Negative check: `my_frost::domain::traits::__private` is unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = core::any::type_name::<my_frost::domain::traits::__private::True>();
//! ```
//!
//! Negative check: `my_frost::domain::sealed` is unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = core::any::type_name::<my_frost::domain::sealed::Density>();
//! ```
//!
//! Negative check: the compiler-private `traits::sealed` module is private (`E0603`):
//! ```compile_fail,E0603
//! use my_frost::domain::traits::sealed::LowerEnd as _;
//! ```
//!
//! Positive control: public `my_frost::region::FiniteSet` resolves cleanly:
//! ```
//! use my_frost::region::FiniteSet;
//! let universe = FiniteSet::<bool>::all();
//! assert!(universe.contains(&true));
//! ```
//!
//! Negative check: `my_frost::region::__private` and `my_frost::region::sealed`
//! are unreachable (`E0433`):
//! ```compile_fail,E0433
//! let _ = core::any::type_name::<my_frost::region::__private::True>();
//! ```
//! ```compile_fail,E0433
//! let _ = core::any::type_name::<my_frost::region::sealed::Density>();
//! ```
//!
//! # Topology Seals & `ExtensionalDomain` Firewall (`E0277`, `E0369` + positive siblings)
//!
//! Positive control: `Interval<LocalContinuum>` constructs and supports `contains` and `intersects`:
//! ```
//! use frost_domain_downstream::LocalContinuum;
//! use my_frost::domain::Interval;
//!
//! let a = Interval::closed(LocalContinuum(10), LocalContinuum(20));
//! let b = Interval::closed(LocalContinuum(15), LocalContinuum(25));
//! assert!(a.contains(&LocalContinuum(12)));
//! assert!(a.intersects(&b));
//! ```
//!
//! Negative check: `LocalContinuum` cannot satisfy `ExtensionalDomain` (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::LocalContinuum;
//! use my_frost::domain::ExtensionalDomain;
//!
//! fn need_ext<T: ExtensionalDomain>() {}
//! need_ext::<LocalContinuum>();
//! ```
//!
//! Negative check: `LocalContinuum` cannot manually implement `ExtensionalDomain` (`E0119`):
//! ```compile_fail,E0119
//! use my_frost::domain::{Continuum, Domain, ExtensionalDomain, NoGreatest, NoLeast, OrderedDomain};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct AnotherContinuum(u64);
//! impl Domain for AnotherContinuum {}
//! impl OrderedDomain for AnotherContinuum {
//!     type Density = Continuum;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! impl ExtensionalDomain for AnotherContinuum {}
//! ```
//!
//! Negative check: `Interval<LocalContinuum>::is_subset` fails (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::LocalContinuum;
//! use my_frost::domain::Interval;
//!
//! let a = Interval::closed(LocalContinuum(1), LocalContinuum(5));
//! let b = Interval::closed(LocalContinuum(0), LocalContinuum(10));
//! let _ = a.is_subset(&b);
//! ```
//!
//! Negative check: `Interval<LocalContinuum> ==` fails (`E0369`):
//! ```compile_fail,E0369
//! use frost_domain_downstream::LocalContinuum;
//! use my_frost::domain::Interval;
//!
//! let a = Interval::closed(LocalContinuum(1), LocalContinuum(5));
//! let _ = a == a;
//! ```
//!
//! Positive control (std): `Interval<SystemTime>` and `Interval<Instant>` support `contains` and `intersects`:
//! ```
//! # #[cfg(feature = "std")]
//! # {
//! use my_frost::domain::Interval;
//! use std::time::{Duration, Instant, SystemTime};
//!
//! let t0 = SystemTime::UNIX_EPOCH;
//! let t1 = t0 + Duration::from_secs(10);
//! let t2 = t0 + Duration::from_secs(20);
//! let iv1 = Interval::closed(t0, t1);
//! let iv2 = Interval::closed(t1, t2);
//! assert!(iv1.contains(&t0));
//! assert!(iv1.intersects(&iv2));
//!
//! let i0 = Instant::now();
//! let i1 = i0 + Duration::from_millis(5);
//! let iv_i = Interval::closed(i0, i1);
//! assert!(iv_i.contains(&i0));
//! assert!(iv_i.intersects(&iv_i));
//! # }
//! ```
//!
//! Negative check (std): `Interval<SystemTime>::is_subset` fails (`E0277`):
//! ```compile_fail,E0277
//! # #[cfg(feature = "std")]
//! # {
//! use my_frost::domain::Interval;
//! use std::time::SystemTime;
//!
//! let t = SystemTime::UNIX_EPOCH;
//! let a = Interval::singleton(t);
//! let _ = a.is_subset(&a);
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   fn need_ext<T: my_frost::domain::ExtensionalDomain>() {}
//! #   need_ext::<frost_domain_downstream::LocalContinuum>();
//! # }
//! ```
//!
//! Negative check (std): `Interval<Instant> ==` fails (`E0369`):
//! ```compile_fail,E0369
//! # #[cfg(feature = "std")]
//! # {
//! use my_frost::domain::Interval;
//! use std::time::Instant;
//!
//! let now = Instant::now();
//! let a = Interval::singleton(now);
//! let _ = a == a;
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   let a = my_frost::domain::Interval::singleton(frost_domain_downstream::LocalContinuum(1));
//! #   let _ = a == a;
//! # }
//! ```
//!
//! Negative check: generic per-carrier `LowerEnd<Evil>` blocks forgery (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::Evil;
//! use my_frost::domain::{Least, LowerEnd};
//!
//! fn forge<L: LowerEnd<Evil>>() {}
//! forge::<Least>();
//! ```
//!
//! Negative check: generic per-carrier `UpperEnd<Evil>` blocks forgery (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::Evil;
//! use my_frost::domain::{Greatest, UpperEnd};
//!
//! fn forge<U: UpperEnd<Evil>>() {}
//! forge::<Greatest>();
//! ```
//!
//! Negative check: generic per-carrier `DensityFor<Evil>` blocks forgery (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::Evil;
//! use my_frost::domain::{DensityFor, Discrete};
//!
//! fn forge<D: DensityFor<Evil>>() {}
//! forge::<Discrete>();
//! ```
//!
//! Negative check: bidirectional topology rejects `Dense` + `DiscreteDomain` (`E0271`):
//! ```compile_fail,E0271
//! use my_frost::domain::{
//!     CoveredDomain, Dense, DenseDomain, DiscreteDomain, Domain, NoGreatest, NoLeast,
//!     OrderedDomain,
//! };
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct BadDenseDiscrete(u32);
//! impl Domain for BadDenseDiscrete {}
//! impl OrderedDomain for BadDenseDiscrete {
//!     type Density = Dense;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! impl DenseDomain for BadDenseDiscrete {}
//! impl CoveredDomain for BadDenseDiscrete {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! impl DiscreteDomain for BadDenseDiscrete {
//!     fn pred(&self) -> Option<Self> { self.0.checked_sub(1).map(Self) }
//! }
//! ```
//!
//! Negative check: bidirectional topology rejects `Dense` + `CoveredDomain` (`E0277`):
//! ```compile_fail,E0277
//! use my_frost::domain::{CoveredDomain, Dense, DenseDomain, Domain, NoGreatest, NoLeast, OrderedDomain};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct BadDenseCovered(u32);
//! impl Domain for BadDenseCovered {}
//! impl OrderedDomain for BadDenseCovered {
//!     type Density = Dense;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! impl DenseDomain for BadDenseCovered {}
//! impl CoveredDomain for BadDenseCovered {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! ```
//!
//! # Sibling `WordCodec` vs `OrderedDomain` (`E0277` + positive siblings)
//!
//! Positive control: `SnowflakeId` satisfies `WordCodec<Word = u64>` and `BigRational` satisfies `OrderedDomain`:
//! ```
//! use frost_domain_downstream::{BigRational, SnowflakeId};
//! use my_frost::domain::{IntWord, OrderedDomain, WordCodec};
//!
//! fn need_int_codec<K: WordCodec<Word: IntWord> + Copy>() {}
//! fn need_ordered<V: OrderedDomain>() {}
//! need_int_codec::<SnowflakeId>();
//! need_ordered::<BigRational>();
//! ```
//!
//! Negative check: opaque `SnowflakeId` fails `IntervalKey` (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::SnowflakeId;
//! use my_frost::domain::IntervalKey;
//!
//! fn need_iv<V: IntervalKey>() {}
//! need_iv::<SnowflakeId>();
//! ```
//!
//! Negative check: order-only `BigRational` fails `WordCodec` (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::BigRational;
//! use my_frost::domain::WordCodec;
//!
//! fn need_codec<V: WordCodec>() {}
//! need_codec::<BigRational>();
//! ```
//!
//! # Separated `Lex<(A, B)>` Bounds (`E0277` + positive siblings)
//!
//! Positive control: order-only `Lex<(OrderOnlyA, OrderOnlyB)>` satisfies `OrderedDomain` and `Ranked`:
//! ```
//! use frost_domain_downstream::{OrderOnlyA, OrderOnlyB};
//! use my_frost::domain::{BoundedCardinality, Interval, Lex, OrderedDomain, Ranked};
//!
//! fn need_ordered<V: OrderedDomain>() {}
//! fn need_ranked<V: Ranked + BoundedCardinality>() {}
//! need_ordered::<Lex<(OrderOnlyA, OrderOnlyB)>>();
//! need_ranked::<Lex<(OrderOnlyA, OrderOnlyB)>>();
//! assert_eq!(Interval::<Lex<(OrderOnlyA, OrderOnlyB)>>::all().count(), 12);
//! ```
//!
//! Negative check: order-only `Lex<(OrderOnlyA, OrderOnlyB)>` fails `WordCodec` (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::{OrderOnlyA, OrderOnlyB};
//! use my_frost::domain::{Lex, WordCodec};
//!
//! fn need_codec<V: WordCodec>() {}
//! need_codec::<Lex<(OrderOnlyA, OrderOnlyB)>>();
//! ```
//!
//! Negative check: `Lex<(u8, DenseUnit)>` fails `OrderedDomain` (`E0277`):
//! ```compile_fail,E0277
//! use frost_domain_downstream::DenseUnit;
//! use my_frost::domain::{Lex, OrderedDomain};
//!
//! fn need_ordered<V: OrderedDomain>() {}
//! need_ordered::<Lex<(u8, DenseUnit)>>();
//! ```
//!
//! Negative check: `Lex<((), u128)>`, `Lex<(u128, ())>`, and `Lex<(u64, u64)>` fail `BoundedCardinality` (`E0277`):
//! ```compile_fail,E0277
//! use my_frost::domain::{BoundedCardinality, Lex};
//!
//! fn need_bounded<V: BoundedCardinality>() {}
//! need_bounded::<Lex<((), u128)>>();
//! ```
//!
//! ```compile_fail,E0277
//! use my_frost::domain::{BoundedCardinality, Lex};
//!
//! fn need_bounded<V: BoundedCardinality>() {}
//! need_bounded::<Lex<(u128, ())>>();
//! ```
//!
//! ```compile_fail,E0277
//! use my_frost::domain::{BoundedCardinality, Lex};
//!
//! fn need_bounded<V: BoundedCardinality>() {}
//! need_bounded::<Lex<(u64, u64)>>();
//! ```
//!
//! Negative check: `Lex<(NonZeroU128, NonZeroU128)>` and `Lex<(u128, u128)>` fail `Ranked` (`E0277`):
//! ```compile_fail,E0277
//! use core::num::NonZeroU128;
//! use my_frost::domain::{Lex, Ranked};
//!
//! fn need_ranked<V: Ranked>() {}
//! need_ranked::<Lex<(NonZeroU128, NonZeroU128)>>();
//! ```
//!
//! ```compile_fail,E0277
//! use my_frost::domain::{Lex, Ranked};
//!
//! fn need_ranked<V: Ranked>() {}
//! need_ranked::<Lex<(u128, u128)>>();
//! ```
//!
//! # Macro Gating (`E0271` + positive siblings) & `DomainQuery` Completeness (`E0046`)
//!
//! Positive control: `OrderId`, `Celsius`, `SubU128` support infallible `count()`:
//! ```
//! use frost_domain_downstream::{Celsius, OrderId, SubU128};
//! use my_frost::domain::Interval;
//!
//! assert_eq!(Interval::<OrderId>::all().count(), 1u128 << 64);
//! assert_eq!(Interval::<Celsius>::all().count(), 166);
//! assert_eq!(Interval::<SubU128>::all().count(), u128::MAX);
//! ```
//!
//! Negative check: `MyChar(char): CoverPreserving` fails (`E0271`):
//! ```compile_fail,E0271
//! use frost_domain_downstream::MyChar;
//! use my_frost::domain::CoverPreserving;
//!
//! fn need_cover<T: CoverPreserving>() {}
//! need_cover::<MyChar>();
//! ```
//!
//! Negative check: `MyU128(u128): BoundedCardinality` fails (`E0271`):
//! ```compile_fail,E0271
//! use frost_domain_downstream::MyU128;
//! use my_frost::domain::BoundedCardinality;
//!
//! fn need_bounded<T: BoundedCardinality>() {}
//! need_bounded::<MyU128>();
//! ```
//!
//! Negative check: `Interval::<FullU128>::all().count()` fails (`E0271`):
//! ```compile_fail,E0271
//! use frost_domain_downstream::FullU128;
//! use my_frost::domain::Interval;
//!
//! let _ = Interval::<FullU128>::all().count();
//! ```
//!
//! Negative check: incomplete 4-method `DomainQuery` fails (`E0046`):
//! ```compile_fail,E0046
//! use core::cmp::Ordering;
//! use my_frost::domain::{
//!     CoveredDomain, Discrete, DiscreteDomain, Domain, DomainQuery, Greatest, Least, LowerBounded,
//!     OrderedDomain, UpperBounded, WordCodec,
//! };
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct LocalKey(u8);
//! impl Domain for LocalKey {}
//! impl WordCodec for LocalKey {
//!     type Word = u32;
//!     fn encode(&self) -> u32 { u32::from(self.0) }
//!     fn decode(w: &u32) -> Option<Self> { u8::try_from(*w).ok().map(Self) }
//! }
//! impl OrderedDomain for LocalKey {
//!     type Density = Discrete;
//!     type Lower = Least;
//!     type Upper = Greatest;
//! }
//! impl CoveredDomain for LocalKey {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! impl DiscreteDomain for LocalKey {
//!     fn pred(&self) -> Option<Self> { self.0.checked_sub(1).map(Self) }
//! }
//! impl LowerBounded for LocalKey {
//!     fn least() -> Self { Self(0) }
//! }
//! impl UpperBounded for LocalKey {
//!     fn greatest() -> Self { Self(u8::MAX) }
//! }
//! impl DomainQuery<u8> for LocalKey {
//!     fn cmp_word(word: &u32, query: &u8) -> Ordering { word.cmp(&u32::from(*query)) }
//!     fn is_min_query(query: &u8) -> bool { *query == 0 }
//!     fn is_max_query(query: &u8) -> bool { *query == u8::MAX }
//!     fn is_cover_word(word: &u32, query: &u8) -> bool {
//!         query.checked_add(1).map(u32::from) == Some(*word)
//!     }
//! }
//! ```

#![no_std]
#![no_implicit_prelude]
#![forbid(unsafe_code)]

extern crate core;
extern crate my_frost;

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
pub struct SnowflakeId(pub u64);

my_frost::domain::newtype_codec!(SnowflakeId(u64));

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
pub struct OrderId(pub u64);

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
pub struct MyChar(pub char);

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
pub struct MyU128(pub u128);

my_frost::domain::newtype_domain!(OrderId(u64), MyChar(char), MyU128(u128));

my_frost::domain::bounded_domain!(pub Celsius(i16) in -40..=125);
my_frost::domain::bounded_domain!(pub FullU128(u128) in 0..=u128::MAX);
my_frost::domain::bounded_domain!(pub SubU128(u128) in 1..=u128::MAX);
my_frost::domain::bounded_domain!(
    /// Enabled `#[cfg]` bounded domain under `#![no_implicit_prelude]`.
    #[cfg(all())]
    pub CfgGauge(i8) in -2..=2
);
my_frost::domain::bounded_domain!(
    #[cfg(any())]
    /// Disabled `#[cfg]` bounded domain under `#![no_implicit_prelude]`.
    pub DisabledGauge(u8) in 0..=10
);

/// Local `Continuum` domain verifying downstream cannot opt into `ExtensionalDomain`.
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct LocalContinuum(pub u64);

impl my_frost::domain::Domain for LocalContinuum {}
impl my_frost::domain::OrderedDomain for LocalContinuum {
    type Density = my_frost::domain::Continuum;
    type Lower = my_frost::domain::NoLeast;
    type Upper = my_frost::domain::NoGreatest;
}

/// Unbounded continuum carrier used for generic seal forgery probes.
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct Evil(pub u64);

impl my_frost::domain::Domain for Evil {}
impl my_frost::domain::OrderedDomain for Evil {
    type Density = my_frost::domain::Continuum;
    type Lower = my_frost::domain::NoLeast;
    type Upper = my_frost::domain::NoGreatest;
}

/// Order-only continuum domain without `WordCodec`.
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct BigRational(pub i64);

impl my_frost::domain::Domain for BigRational {}
impl my_frost::domain::OrderedDomain for BigRational {
    type Density = my_frost::domain::Continuum;
    type Lower = my_frost::domain::NoLeast;
    type Upper = my_frost::domain::NoGreatest;
}

/// Dense carrier used to verify `Lex<(u8, DenseUnit)>` rejection.
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct DenseUnit(pub u32);

impl my_frost::domain::Domain for DenseUnit {}
impl my_frost::domain::OrderedDomain for DenseUnit {
    type Density = my_frost::domain::Dense;
    type Lower = my_frost::domain::NoLeast;
    type Upper = my_frost::domain::NoGreatest;
}
impl my_frost::domain::DenseDomain for DenseUnit {}

/// Order-only bounded discrete domain `0..=2` (3 elements, NO `WordCodec`).
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct OrderOnlyA(pub u8);

impl my_frost::domain::Domain for OrderOnlyA {}
impl my_frost::domain::OrderedDomain for OrderOnlyA {
    type Density = my_frost::domain::Discrete;
    type Lower = my_frost::domain::Least;
    type Upper = my_frost::domain::Greatest;
}
impl my_frost::domain::CoveredDomain for OrderOnlyA {
    fn succ(&self) -> ::core::option::Option<Self> {
        if self.0 < 2 {
            ::core::option::Option::Some(Self(self.0 + 1))
        } else {
            ::core::option::Option::None
        }
    }
}
impl my_frost::domain::DiscreteDomain for OrderOnlyA {
    fn pred(&self) -> ::core::option::Option<Self> {
        ::core::option::Option::map(self.0.checked_sub(1), Self)
    }
}
impl my_frost::domain::LowerBounded for OrderOnlyA {
    fn least() -> Self {
        Self(0)
    }
}
impl my_frost::domain::UpperBounded for OrderOnlyA {
    fn greatest() -> Self {
        Self(2)
    }
}
impl my_frost::domain::Ranked for OrderOnlyA {
    type CardClass = my_frost::domain::Below64;
    fn rank(&self) -> u128 {
        self.0 as u128
    }
}
impl my_frost::domain::BoundedCardinality for OrderOnlyA {
    const CARDINALITY: u128 = 3;
}

/// Order-only bounded discrete domain `0..=3` (4 elements, NO `WordCodec`).
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct OrderOnlyB(pub u8);

impl my_frost::domain::Domain for OrderOnlyB {}
impl my_frost::domain::OrderedDomain for OrderOnlyB {
    type Density = my_frost::domain::Discrete;
    type Lower = my_frost::domain::Least;
    type Upper = my_frost::domain::Greatest;
}
impl my_frost::domain::CoveredDomain for OrderOnlyB {
    fn succ(&self) -> ::core::option::Option<Self> {
        if self.0 < 3 {
            ::core::option::Option::Some(Self(self.0 + 1))
        } else {
            ::core::option::Option::None
        }
    }
}
impl my_frost::domain::DiscreteDomain for OrderOnlyB {
    fn pred(&self) -> ::core::option::Option<Self> {
        ::core::option::Option::map(self.0.checked_sub(1), Self)
    }
}
impl my_frost::domain::LowerBounded for OrderOnlyB {
    fn least() -> Self {
        Self(0)
    }
}
impl my_frost::domain::UpperBounded for OrderOnlyB {
    fn greatest() -> Self {
        Self(3)
    }
}
impl my_frost::domain::Ranked for OrderOnlyB {
    type CardClass = my_frost::domain::Below64;
    fn rank(&self) -> u128 {
        self.0 as u128
    }
}
impl my_frost::domain::BoundedCardinality for OrderOnlyB {
    const CARDINALITY: u128 = 4;
}

/// `!UpperBounded` discrete domain `0..=10` testing `Cut::canonicalize` maximal fix.
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct SubRange(pub u8);

impl my_frost::domain::Domain for SubRange {}
impl my_frost::domain::OrderedDomain for SubRange {
    type Density = my_frost::domain::Discrete;
    type Lower = my_frost::domain::Least;
    type Upper = my_frost::domain::NoGreatest;
}
impl my_frost::domain::CoveredDomain for SubRange {
    fn succ(&self) -> ::core::option::Option<Self> {
        if self.0 < 10 {
            ::core::option::Option::Some(Self(self.0 + 1))
        } else {
            ::core::option::Option::None
        }
    }
}
impl my_frost::domain::DiscreteDomain for SubRange {
    fn pred(&self) -> ::core::option::Option<Self> {
        ::core::option::Option::map(self.0.checked_sub(1), Self)
    }
}
impl my_frost::domain::LowerBounded for SubRange {
    fn least() -> Self {
        Self(0)
    }
}

/// Manual downstream `CoverPreserving` + `Ranked` + `BoundedCardinality` proving zero `E0119`.
#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
    ::core::cmp::PartialOrd,
    ::core::cmp::Ord,
)]
pub struct ManualTick(pub u128);

impl my_frost::domain::Domain for ManualTick {}
impl my_frost::domain::WordCodec for ManualTick {
    type Word = u128;
    fn encode(&self) -> u128 {
        self.0
    }
    fn decode(word: &u128) -> ::core::option::Option<Self> {
        ::core::option::Option::Some(Self(*word))
    }
}
impl my_frost::domain::OrderedDomain for ManualTick {
    type Density = my_frost::domain::Discrete;
    type Lower = my_frost::domain::Least;
    type Upper = my_frost::domain::Greatest;
}
impl my_frost::domain::CoveredDomain for ManualTick {
    fn succ(&self) -> ::core::option::Option<Self> {
        ::core::option::Option::map(self.0.checked_add(1), Self)
    }
}
impl my_frost::domain::DiscreteDomain for ManualTick {
    fn pred(&self) -> ::core::option::Option<Self> {
        ::core::option::Option::map(self.0.checked_sub(1), Self)
    }
}
impl my_frost::domain::LowerBounded for ManualTick {
    fn least() -> Self {
        Self(0)
    }
}
impl my_frost::domain::UpperBounded for ManualTick {
    fn greatest() -> Self {
        Self(u128::MAX)
    }
}
impl my_frost::domain::CoverPreserving for ManualTick {}
impl my_frost::domain::Ranked for ManualTick {
    type CardClass = my_frost::domain::FullU128;
    fn rank(&self) -> u128 {
        self.0
    }
}

#[derive(
    ::core::clone::Clone,
    ::core::marker::Copy,
    ::core::fmt::Debug,
    ::core::cmp::PartialEq,
    ::core::cmp::Eq,
)]
pub struct TenantScope(pub u32);
impl my_frost::domain::ScopeId for TenantScope {}

#[cfg(test)]
mod tests {
    use super::{
        Celsius, CfgGauge, FullU128, LocalContinuum, ManualTick, MyChar, OrderId, OrderOnlyA,
        OrderOnlyB, SnowflakeId, SubRange, SubU128, TenantScope,
    };
    use ::core::assert;
    use ::core::assert_eq;
    use ::core::option::Option::{None, Some};
    use ::core::result::Result::Err;
    use ::my_frost::domain::{
        CoveredDomain, DiscreteDomain, FiniteSet, Interval, Lex, ScopeMismatch, Scoped, WordCodec,
    };

    #[test]
    fn renamed_no_std_no_implicit_prelude_macros_and_bounds() {
        assert_eq!(Interval::<OrderId>::all().count(), 1u128 << 64);
        assert_eq!(Interval::<Celsius>::all().count(), 166);
        assert_eq!(Interval::<CfgGauge>::all().count(), 5);
        assert_eq!(Interval::<MyChar>::all().count(), 0x10_F800);
        assert_eq!(Interval::<FullU128>::all().checked_count(), None);
        assert_eq!(Interval::<SubU128>::all().count(), u128::MAX);
        assert_eq!(Interval::<ManualTick>::all().checked_count(), None);

        // Out-of-range Celsius decode returns None; boundary stepping clamps cleanly.
        assert_eq!(Celsius::decode(&(-41i16).encode()), None);
        assert_eq!(Celsius::decode(&(126i16).encode()), None);
        assert_eq!(Celsius::decode(&(-40i16).encode()), Some(Celsius::MIN));
        assert_eq!(Celsius::decode(&(125i16).encode()), Some(Celsius::MAX));
        assert_eq!(Celsius::MIN.pred(), None);
        assert_eq!(Celsius::MAX.succ(), None);

        // Opaque codec round-trips.
        let id = SnowflakeId(42);
        assert_eq!(SnowflakeId::decode(&id.encode()), Some(id));

        // The public siblings of the facade privacy probes.
        domain_traits_and_region_public_siblings_compile();
    }

    #[test]
    fn subrange_maximal_cut_canonicalize_and_continuum_controls() {
        let iv = Interval::closed(SubRange(0), SubRange(10));
        assert!(iv.contains(&SubRange(0)));
        assert!(iv.contains(&SubRange(10)));

        let c1 = Interval::closed(LocalContinuum(10), LocalContinuum(20));
        let c2 = Interval::closed(LocalContinuum(15), LocalContinuum(25));
        let c3 = Interval::closed(LocalContinuum(21), LocalContinuum(30));
        assert!(c1.contains(&LocalContinuum(10)));
        assert!(c1.contains(&LocalContinuum(20)));
        assert!(c1.intersects(&c2));
        assert!(!c1.intersects(&c3));

        #[cfg(feature = "std")]
        {
            extern crate std;
            let t0 = std::time::SystemTime::UNIX_EPOCH;
            let t1 = t0 + ::core::time::Duration::from_secs(10);
            let t2 = t0 + ::core::time::Duration::from_secs(20);
            let st1 = Interval::closed(t0, t1);
            let st2 = Interval::closed(t1, t2);
            assert!(st1.contains(&t0));
            assert!(st1.intersects(&st2));

            let i0 = std::time::Instant::now();
            let i1 = i0 + ::core::time::Duration::from_millis(5);
            let iv_i = Interval::closed(i0, i1);
            assert!(iv_i.contains(&i0));
            assert!(iv_i.intersects(&iv_i));
        }
    }

    #[test]
    fn lex_order_only_and_singleton_full_u128_and_u64_pair() {
        assert_eq!(Interval::<Lex<(OrderOnlyA, OrderOnlyB)>>::all().count(), 12);
        assert_eq!(Interval::<Lex<(u8, u8)>>::all().count(), 65_536);
        assert_eq!(Interval::<Lex<((), u128)>>::all().checked_count(), None);
        assert_eq!(Interval::<Lex<(u128, ())>>::all().checked_count(), None);
        assert_eq!(Interval::<Lex<(u64, u64)>>::all().checked_count(), None);
        assert_eq!(
            Interval::closed(Lex((0u64, 0u64)), Lex((u64::MAX, u64::MAX - 1))).checked_count(),
            Some(u128::MAX)
        );
    }

    #[test]
    fn scoped_rejects_mismatch_before_empty_shortcuts() {
        let left: Scoped<FiniteSet<bool>, TenantScope> = Scoped::empty(TenantScope(1));
        let right: Scoped<FiniteSet<bool>, TenantScope> = Scoped::empty(TenantScope(2));
        let mismatch = ScopeMismatch {
            left: TenantScope(1),
            right: TenantScope(2),
        };
        assert_eq!(left.try_union(&right), Err(mismatch));
        assert_eq!(left.try_intersection(&right), Err(mismatch));
        assert_eq!(left.try_difference(&right), Err(mismatch));
        assert_eq!(left.try_symmetric_difference(&right), Err(mismatch));
        assert_eq!(left.try_is_subset(&right), Err(mismatch));
        assert_eq!(left.try_is_superset(&right), Err(mismatch));
        assert_eq!(left.try_is_disjoint(&right), Err(mismatch));
    }

    /// Public siblings of the `domain`, `domain::traits` and `region` privacy
    /// probes: the sealed topology traits are public as bounds, and both
    /// modules export the region carriers.
    fn domain_traits_and_region_public_siblings_compile() {
        fn lower<V, L: ::my_frost::domain::traits::LowerEnd<V>>() {}
        fn upper<V, U: ::my_frost::domain::UpperEnd<V>>() {}
        lower::<u8, ::my_frost::domain::Least>();
        upper::<u8, ::my_frost::domain::Greatest>();

        let through_region = ::my_frost::region::FiniteSet::<bool>::all();
        let through_domain: FiniteSet<bool> = FiniteSet::all();
        assert!(through_region.contains(&true));
        assert!(through_region == through_domain);
    }
}

#[cfg(frost_compile_fail_probe = "e0433_private_path")]
pub fn __probe_e0433_private_path() {
    let _ = ::core::any::type_name::<my_frost::domain::__private::True>(); //^ TARGET(e0433_private_path)
}

#[cfg(frost_compile_fail_probe = "e0433_sealed_path")]
pub fn __probe_e0433_sealed_path() {
    let _ = ::core::any::type_name::<my_frost::domain::sealed::Density>(); //^ TARGET(e0433_sealed_path)
}

#[cfg(frost_compile_fail_probe = "e0603_traits_sealed_path")]
pub fn __probe_e0603_traits_sealed_path() {
    use my_frost::domain::traits::sealed::LowerEnd as _; //^ TARGET(e0603_traits_sealed_path)
}

#[cfg(frost_compile_fail_probe = "e0433_region_private_path")]
pub fn __probe_e0433_region_private_path() {
    let _ = ::core::any::type_name::<my_frost::region::__private::True>(); //^ TARGET(e0433_region_private_path)
}

#[cfg(frost_compile_fail_probe = "e0433_region_sealed_path")]
pub fn __probe_e0433_region_sealed_path() {
    let _ = ::core::any::type_name::<my_frost::region::sealed::Density>(); //^ TARGET(e0433_region_sealed_path)
}

#[cfg(frost_compile_fail_probe = "e0277_continuum_is_subset")]
pub fn __probe_e0277_continuum_is_subset() {
    let a = my_frost::domain::Interval::closed(LocalContinuum(1), LocalContinuum(5));
    let b = my_frost::domain::Interval::closed(LocalContinuum(0), LocalContinuum(10));
    let _ = a.is_subset(&b); //^ TARGET(e0277_continuum_is_subset)
}

#[cfg(frost_compile_fail_probe = "e0369_continuum_eq")]
pub fn __probe_e0369_continuum_eq() {
    let a = my_frost::domain::Interval::closed(LocalContinuum(1), LocalContinuum(5));
    let _ = a == a; //^ TARGET(e0369_continuum_eq)
}

#[cfg(frost_compile_fail_probe = "e0271_mychar_cover_preserving")]
pub fn __probe_e0271_mychar_cover_preserving() {
    fn need_cover<T: my_frost::domain::CoverPreserving>() {}
    need_cover::<MyChar>(); //^ TARGET(e0271_mychar_cover_preserving)
}

#[cfg(frost_compile_fail_probe = "e0271_full_u128_count")]
pub fn __probe_e0271_full_u128_count() {
    let iv = my_frost::domain::Interval::<FullU128>::all();
    let _ = iv.count(); //^ TARGET(e0271_full_u128_count)
}

#[cfg(frost_compile_fail_probe = "e0046_incomplete_domain_query")]
mod __probe_e0046 {
    use ::my_frost::domain::{
        CoveredDomain, Discrete, DiscreteDomain, Domain, DomainQuery, Greatest, Least,
        LowerBounded, OrderedDomain, UpperBounded, WordCodec,
    };

    #[derive(
        ::core::clone::Clone,
        ::core::marker::Copy,
        ::core::cmp::PartialEq,
        ::core::cmp::Eq,
        ::core::cmp::PartialOrd,
        ::core::cmp::Ord,
    )]
    struct ProbeKey(u8);
    impl Domain for ProbeKey {}
    impl WordCodec for ProbeKey {
        type Word = u32;
        fn encode(&self) -> u32 {
            u32::from(self.0)
        }
        fn decode(w: &u32) -> ::core::option::Option<Self> {
            ::core::option::Option::map(::core::result::Result::ok(u8::try_from(*w)), Self)
        }
    }
    impl OrderedDomain for ProbeKey {
        type Density = Discrete;
        type Lower = Least;
        type Upper = Greatest;
    }
    impl CoveredDomain for ProbeKey {
        fn succ(&self) -> ::core::option::Option<Self> {
            ::core::option::Option::map(self.0.checked_add(1), Self)
        }
    }
    impl DiscreteDomain for ProbeKey {
        fn pred(&self) -> ::core::option::Option<Self> {
            ::core::option::Option::map(self.0.checked_sub(1), Self)
        }
    }
    impl LowerBounded for ProbeKey {
        fn least() -> Self {
            Self(0)
        }
    }
    impl UpperBounded for ProbeKey {
        fn greatest() -> Self {
            Self(u8::MAX)
        }
    }
    impl DomainQuery<u8> for ProbeKey {
        //^ TARGET(e0046_incomplete_domain_query)
        fn cmp_word(w: &u32, q: &u8) -> ::core::cmp::Ordering {
            ::core::cmp::Ord::cmp(w, &u32::from(*q))
        }
        fn is_min_query(q: &u8) -> bool {
            *q == 0
        }
        fn is_max_query(q: &u8) -> bool {
            *q == u8::MAX
        }
        fn is_cover_word(w: &u32, q: &u8) -> bool {
            ::core::option::Option::map(q.checked_add(1), u32::from)
                == ::core::option::Option::Some(*w)
        }
    }
}

#[cfg(frost_compile_fail_probe = "e0119_manual_extensional")]
mod __probe_e0119 {
    use ::my_frost::domain::{
        Continuum, Domain, ExtensionalDomain, NoGreatest, NoLeast, OrderedDomain,
    };

    #[derive(
        ::core::clone::Clone,
        ::core::marker::Copy,
        ::core::cmp::PartialEq,
        ::core::cmp::Eq,
        ::core::cmp::PartialOrd,
        ::core::cmp::Ord,
    )]
    struct ProbeCont(u64);
    impl Domain for ProbeCont {}
    impl OrderedDomain for ProbeCont {
        type Density = Continuum;
        type Lower = NoLeast;
        type Upper = NoGreatest;
    }
    impl ExtensionalDomain for ProbeCont {} //^ TARGET(e0119_manual_extensional)
}

#[cfg(all(
    feature = "std",
    frost_compile_fail_probe = "e0277_std_system_time_is_subset"
))]
pub fn __probe_e0277_std_system_time_is_subset() {
    extern crate std;
    let t = std::time::SystemTime::UNIX_EPOCH;
    let a = my_frost::domain::Interval::singleton(t);
    let _ = a.is_subset(&a); //^ TARGET(e0277_std_system_time_is_subset)
}

#[cfg(all(feature = "std", frost_compile_fail_probe = "e0369_std_instant_eq"))]
pub fn __probe_e0369_std_instant_eq() {
    extern crate std;
    let t = std::time::Instant::now();
    let a = my_frost::domain::Interval::singleton(t);
    let _ = a == a; //^ TARGET(e0369_std_instant_eq)
}

#[cfg(frost_compile_fail_probe = "e0433_traits_private_path")]
pub fn __probe_e0433_traits_private_path() {
    let _ = ::core::any::type_name::<my_frost::domain::traits::__private::True>(); //^ TARGET(e0433_traits_private_path)
}

#[cfg(frost_compile_fail_probe = "e0277_local_continuum_extensional")]
pub fn __probe_e0277_local_continuum_extensional() {
    fn need_ext<T: my_frost::domain::ExtensionalDomain>() {}
    need_ext::<LocalContinuum>(); //^ TARGET(e0277_local_continuum_extensional)
}

#[cfg(frost_compile_fail_probe = "e0277_lower_end_evil")]
pub fn __probe_e0277_lower_end_evil() {
    fn forge<L: my_frost::domain::LowerEnd<Evil>>() {}
    forge::<my_frost::domain::Least>(); //^ TARGET(e0277_lower_end_evil)
}

#[cfg(frost_compile_fail_probe = "e0277_upper_end_evil")]
pub fn __probe_e0277_upper_end_evil() {
    fn forge<U: my_frost::domain::UpperEnd<Evil>>() {}
    forge::<my_frost::domain::Greatest>(); //^ TARGET(e0277_upper_end_evil)
}

#[cfg(frost_compile_fail_probe = "e0277_density_for_evil")]
pub fn __probe_e0277_density_for_evil() {
    fn forge<D: my_frost::domain::DensityFor<Evil>>() {}
    forge::<my_frost::domain::Discrete>(); //^ TARGET(e0277_density_for_evil)
}

#[cfg(frost_compile_fail_probe = "e0271_dense_discrete")]
mod __probe_e0271_dense_discrete {
    use ::my_frost::domain::{
        CoveredDomain, Dense, DenseDomain, DiscreteDomain, Domain, NoGreatest, NoLeast,
        OrderedDomain,
    };

    #[derive(
        ::core::clone::Clone,
        ::core::marker::Copy,
        ::core::cmp::PartialEq,
        ::core::cmp::Eq,
        ::core::cmp::PartialOrd,
        ::core::cmp::Ord,
    )]
    struct BadDenseDiscrete(u32);
    impl Domain for BadDenseDiscrete {}
    impl OrderedDomain for BadDenseDiscrete {
        type Density = Dense;
        type Lower = NoLeast;
        type Upper = NoGreatest;
    }
    impl DenseDomain for BadDenseDiscrete {}
    impl CoveredDomain for BadDenseDiscrete {
        fn succ(&self) -> ::core::option::Option<Self> {
            ::core::option::Option::map(self.0.checked_add(1), Self)
        }
    }
    impl DiscreteDomain for BadDenseDiscrete {
        //^ TARGET(e0271_dense_discrete)
        fn pred(&self) -> ::core::option::Option<Self> {
            ::core::option::Option::map(self.0.checked_sub(1), Self)
        }
    }
}

#[cfg(frost_compile_fail_probe = "e0277_dense_covered")]
mod __probe_e0277_dense_covered {
    use ::my_frost::domain::{
        CoveredDomain, Dense, DenseDomain, Domain, NoGreatest, NoLeast, OrderedDomain,
    };

    #[derive(
        ::core::clone::Clone,
        ::core::marker::Copy,
        ::core::cmp::PartialEq,
        ::core::cmp::Eq,
        ::core::cmp::PartialOrd,
        ::core::cmp::Ord,
    )]
    struct BadDenseCovered(u32);
    impl Domain for BadDenseCovered {}
    impl OrderedDomain for BadDenseCovered {
        type Density = Dense;
        type Lower = NoLeast;
        type Upper = NoGreatest;
    }
    impl DenseDomain for BadDenseCovered {}
    impl CoveredDomain for BadDenseCovered {
        //^ TARGET(e0277_dense_covered)
        fn succ(&self) -> ::core::option::Option<Self> {
            ::core::option::Option::map(self.0.checked_add(1), Self)
        }
    }
}

#[cfg(frost_compile_fail_probe = "e0277_snowflake_interval_key")]
pub fn __probe_e0277_snowflake_interval_key() {
    fn need_iv<V: my_frost::domain::IntervalKey>() {}
    need_iv::<SnowflakeId>(); //^ TARGET(e0277_snowflake_interval_key)
}

#[cfg(frost_compile_fail_probe = "e0277_big_rational_word_codec")]
pub fn __probe_e0277_big_rational_word_codec() {
    fn need_codec<V: my_frost::domain::WordCodec>() {}
    need_codec::<BigRational>(); //^ TARGET(e0277_big_rational_word_codec)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_order_only_word_codec")]
pub fn __probe_e0277_lex_order_only_word_codec() {
    fn need_codec<V: my_frost::domain::WordCodec>() {}
    need_codec::<my_frost::domain::Lex<(OrderOnlyA, OrderOnlyB)>>(); //^ TARGET(e0277_lex_order_only_word_codec)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_dense_ordered")]
pub fn __probe_e0277_lex_dense_ordered() {
    fn need_ordered<V: my_frost::domain::OrderedDomain>() {}
    need_ordered::<my_frost::domain::Lex<(u8, DenseUnit)>>(); //^ TARGET(e0277_lex_dense_ordered)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_unit_u128_bounded")]
pub fn __probe_e0277_lex_unit_u128_bounded() {
    fn need_bounded<V: my_frost::domain::BoundedCardinality>() {}
    need_bounded::<my_frost::domain::Lex<((), u128)>>(); //^ TARGET(e0277_lex_unit_u128_bounded)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_u128_unit_bounded")]
pub fn __probe_e0277_lex_u128_unit_bounded() {
    fn need_bounded<V: my_frost::domain::BoundedCardinality>() {}
    need_bounded::<my_frost::domain::Lex<(u128, ())>>(); //^ TARGET(e0277_lex_u128_unit_bounded)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_u64_u64_bounded")]
pub fn __probe_e0277_lex_u64_u64_bounded() {
    fn need_bounded<V: my_frost::domain::BoundedCardinality>() {}
    need_bounded::<my_frost::domain::Lex<(u64, u64)>>(); //^ TARGET(e0277_lex_u64_u64_bounded)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_nz128_nz128_ranked")]
pub fn __probe_e0277_lex_nz128_nz128_ranked() {
    fn need_ranked<V: my_frost::domain::Ranked>() {}
    need_ranked::<my_frost::domain::Lex<(::core::num::NonZeroU128, ::core::num::NonZeroU128)>>(); //^ TARGET(e0277_lex_nz128_nz128_ranked)
}

#[cfg(frost_compile_fail_probe = "e0277_lex_u128_u128_ranked")]
pub fn __probe_e0277_lex_u128_u128_ranked() {
    fn need_ranked<V: my_frost::domain::Ranked>() {}
    need_ranked::<my_frost::domain::Lex<(u128, u128)>>(); //^ TARGET(e0277_lex_u128_u128_ranked)
}

#[cfg(frost_compile_fail_probe = "e0271_myu128_bounded_cardinality")]
pub fn __probe_e0271_myu128_bounded_cardinality() {
    fn need_bounded<T: my_frost::domain::BoundedCardinality>() {}
    need_bounded::<MyU128>(); //^ TARGET(e0271_myu128_bounded_cardinality)
}

#[cfg(frost_compile_fail_probe = "e0080_bounded_domain_inverted_range")]
mod __probe_e0080_inverted {
    ::my_frost::domain::bounded_domain!(pub InvertedProbe(i16) in 10..=-10); //^ TARGET(e0080_bounded_domain_inverted_range)
}

#[cfg(frost_compile_fail_probe = "bounded_domain_bad_syntax")]
mod __probe_bounded_domain_bad_syntax {
    ::my_frost::domain::bounded_domain!(BadSyntax(u8)); //^ TARGET(bounded_domain_bad_syntax)
}

#[cfg(frost_compile_fail_probe = "decoy_wrong_span_e0277")]
pub fn __probe_decoy_wrong_span_e0277() {
    use ::my_frost::domain::{ExtensionalDomain, Interval};
    fn need_ext<T: ExtensionalDomain>() {}
    let _ok = Interval::singleton(LocalContinuum(1)); //^ TARGET(decoy_wrong_span_e0277)
    need_ext::<LocalContinuum>(); //^ ACTUAL(decoy_wrong_span_e0277)
}
