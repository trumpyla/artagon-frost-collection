//! Value domains, order-preserving word codecs, canonical cuts, intervals,
//! Allen interval algebra, borrowed ranges, and exact temporal domains for Frost.
//!
//! This package is a Tier 0 `#![no_std]` leaf with zero required allocations
//! and `#![forbid(unsafe_code)]`. It is internal: depend on
//! `frost-collections` (imported as `frost`) via the `domain` feature.
//!
//! # Topology and extensionality firewall
//!
//! `OrderedDomain` selects one of four compiler-sealed [`Density`] markers:
//! [`Discrete`], [`Covered`], [`Dense`], or [`Continuum`]. Only the first three
//! implement [`Extensional`] (and therefore [`ExtensionalDomain`]).
//!
//! A downstream crate cannot forge topology seals or opt a local `Continuum`
//! carrier into `ExtensionalDomain`:
//!
//! ```compile_fail,E0277
//! use frost_domain::{Continuum, Domain, ExtensionalDomain, NoGreatest, NoLeast, OrderedDomain};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct LocalContinuum(u64);
//!
//! impl Domain for LocalContinuum {}
//! impl OrderedDomain for LocalContinuum {
//!     type Density = Continuum;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//!
//! fn need_extensional<T: ExtensionalDomain>() {}
//! need_extensional::<LocalContinuum>();
//! ```
//!
//! ```compile_fail,E0277
//! use frost_domain::{Domain, LowerEnd, Least, NoGreatest, NoLeast, OrderedDomain, Continuum};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct Evil(u64);
//!
//! impl Domain for Evil {}
//! impl OrderedDomain for Evil {
//!     type Density = Continuum;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//!
//! fn forge_lower<L: LowerEnd<Evil>>() {}
//! forge_lower::<Least>();
//! ```
//!
//! ```compile_fail,E0277
//! use frost_domain::{Domain, Discrete, NoGreatest, NoLeast, OrderedDomain};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct ForgotDiscrete(u32);
//!
//! impl Domain for ForgotDiscrete {}
//! impl OrderedDomain for ForgotDiscrete {
//!     type Density = Discrete;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! ```
//!
//! ```compile_fail,E0271
//! use frost_domain::{Continuum, Domain, LowerBounded, NoGreatest, NoLeast, OrderedDomain};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct ConflictingBound(u32);
//!
//! impl Domain for ConflictingBound {}
//! impl OrderedDomain for ConflictingBound {
//!     type Density = Continuum;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! impl LowerBounded for ConflictingBound {
//!     fn least() -> Self { Self(0) }
//! }
//! ```
//!
//! Bidirectional topology bounds also prevent claiming `DiscreteDomain` or
//! `CoveredDomain` on a `Dense` carrier (`E0271` / `E0277`):
//!
//! ```compile_fail,E0271
//! use frost_domain::{
//!     CoveredDomain, Dense, DenseDomain, DiscreteDomain, Domain, NoGreatest, NoLeast,
//!     OrderedDomain,
//! };
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct ContradictoryDense(u32);
//!
//! impl Domain for ContradictoryDense {}
//! impl OrderedDomain for ContradictoryDense {
//!     type Density = Dense;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! impl DenseDomain for ContradictoryDense {}
//! impl CoveredDomain for ContradictoryDense {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! impl DiscreteDomain for ContradictoryDense {
//!     fn pred(&self) -> Option<Self> { self.0.checked_sub(1).map(Self) }
//! }
//! ```
//!
//! ```compile_fail,E0277
//! use frost_domain::{CoveredDomain, Dense, DenseDomain, Domain, NoGreatest, NoLeast, OrderedDomain};
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct DenseNotCovered(u32);
//!
//! impl Domain for DenseNotCovered {}
//! impl OrderedDomain for DenseNotCovered {
//!     type Density = Dense;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! impl DenseDomain for DenseNotCovered {}
//! impl CoveredDomain for DenseNotCovered {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! ```
//!
//! `Interval<SystemTime>` (`Continuum`) supports `contains` and `intersects`
//! while rejecting `is_subset` (`E0277`) and `==` (`E0369`):
//!
//! ```compile_fail,E0277
//! # #[cfg(feature = "std")]
//! # {
//! use frost_domain::Interval;
//! use std::time::SystemTime;
//!
//! let t = SystemTime::UNIX_EPOCH;
//! let a = Interval::singleton(t);
//! let b = Interval::singleton(t);
//! let _ = a.is_subset(&b);
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   struct Missing;
//! #   fn require<T: frost_domain::ExtensionalDomain>() {}
//! #   require::<Missing>();
//! # }
//! ```
//!
//! ```compile_fail,E0369
//! # #[cfg(feature = "std")]
//! # {
//! use frost_domain::Interval;
//! use std::time::SystemTime;
//!
//! let t = SystemTime::UNIX_EPOCH;
//! let a = Interval::singleton(t);
//! let b = Interval::singleton(t);
//! let _ = a == b;
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   struct NoEq;
//! #   let _ = NoEq == NoEq;
//! # }
//! ```
//!
//! Omitting any of the five required methods of [`DomainQuery`] fails with `E0046`:
//!
//! ```compile_fail,E0046
//! use core::cmp::Ordering;
//! use frost_domain::{
//!     CoveredDomain, Discrete, DiscreteDomain, Domain, DomainQuery, Greatest, Least, LowerBounded,
//!     OrderedDomain, UpperBounded, WordCodec,
//! };
//!
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct Incomplete(u8);
//! impl Domain for Incomplete {}
//! impl WordCodec for Incomplete {
//!     type Word = u32;
//!     fn encode(&self) -> u32 { u32::from(self.0) }
//!     fn decode(w: &u32) -> Option<Self> { u8::try_from(*w).ok().map(Self) }
//! }
//! impl OrderedDomain for Incomplete {
//!     type Density = Discrete;
//!     type Lower = Least;
//!     type Upper = Greatest;
//! }
//! impl CoveredDomain for Incomplete {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(Self) }
//! }
//! impl DiscreteDomain for Incomplete {
//!     fn pred(&self) -> Option<Self> { self.0.checked_sub(1).map(Self) }
//! }
//! impl LowerBounded for Incomplete {
//!     fn least() -> Self { Self(0) }
//! }
//! impl UpperBounded for Incomplete {
//!     fn greatest() -> Self { Self(u8::MAX) }
//! }
//! impl DomainQuery<Incomplete> for Incomplete {
//!     fn cmp_word(word: &u32, query: &Incomplete) -> Ordering { word.cmp(&query.encode()) }
//!     fn is_min_query(query: &Incomplete) -> bool { query.0 == 0 }
//!     fn is_max_query(query: &Incomplete) -> bool { query.0 == u8::MAX }
//!     fn is_cover_word(word: &u32, query: &Incomplete) -> bool {
//!         query.0 < u8::MAX && u32::from(query.0) + 1 == *word
//!     }
//! }
//! ```
//!
//! `Lex<(A, B)>` rejects dense components (`E0277`) and cardinality overflow (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost_domain::{BoundedCardinality, Lex};
//!
//! fn need_bounded<T: BoundedCardinality>() {}
//! need_bounded::<Lex<(u64, u64)>>();
//! ```
//!
//! ```compile_fail,E0277
//! use core::num::NonZeroU128;
//! use frost_domain::{Lex, Ranked};
//!
//! fn need_ranked<T: Ranked>() {}
//! need_ranked::<Lex<(NonZeroU128, NonZeroU128)>>();
//! ```
//!
//! ```compile_fail,E0277
//! use frost_domain::{Lex, Ranked};
//!
//! fn need_ranked<T: Ranked>() {}
//! need_ranked::<Lex<(u128, u128)>>();
//! ```
//!
//! Macro gating rejects `CoverPreserving` on `char` newtypes and `count()` on
//! `2^128`-element bounded domains with `E0271`:
//!
//! ```compile_fail,E0271
//! use frost_domain::{CoverPreserving, newtype_domain};
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
//! struct MyChar(char);
//! newtype_domain!(MyChar(char));
//!
//! fn need_cover<T: CoverPreserving>() {}
//! need_cover::<MyChar>();
//! ```
//!
//! ```compile_fail,E0271
//! use frost_domain::{Interval, bounded_domain};
//!
//! bounded_domain!(FullU128(u128) in 0..=u128::MAX);
//! let _ = Interval::<FullU128>::all().count();
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod allen;
pub mod backend;
mod builtins;
pub mod cut;
#[cfg(feature = "jiff-0_2")]
mod ext_jiff;
#[cfg(feature = "time-0_3")]
mod ext_time;
pub mod float;
pub mod interval;
pub mod lex;
pub mod macros;
pub mod query;
pub mod region;
pub mod scoped;
pub mod temporal;
pub mod traits;

pub use allen::{Relation, RelationSet, RelationSetIter};
pub use cut::Cut;
pub use float::{NanError, NotNanF32, NotNanF64};
pub use interval::{Interval, IntoInterval, Pieces, PiecesIter};
pub use lex::Lex;
pub use macros::OutOfRange;
pub use query::{
    ByBounds, ByEndpointBounds, DomainEndpoint, DomainQuery, OrderedEndpoint, OrderedRange,
    QueryRange, by_bounds, by_endpoint_bounds,
};
pub use region::{
    BooleanRegion, Convex, CyclicInterval, FiniteSet, LatticeInterval, ProductRegion, Region,
};
#[cfg(feature = "alloc")]
pub use region::{DownSet, UpSet};
pub use scoped::{OutOfUniverse, ScopeCarrier, ScopeId, ScopeMismatch, Scoped};
#[cfg(feature = "std")]
pub use temporal::EpochNanosError;
pub use temporal::{EpochNanos, MAX_DURATION_NANOS, duration_from_u128_nanos};
pub use traits::{
    Above64, AffineDomain, Below64, BoundedCardinality, BoundedDomain, BoundedLattice, CardClass,
    Continuum, CoverPreserving, Covered, CoveredDomain, CyclicDomain, Dense, DenseDomain, Density,
    DensityFor, Discrete, DiscreteDomain, Domain, Exact64, Extensional, ExtensionalDomain,
    FiniteDomain, FullU128, Greatest, HasCover, IntWord, IntervalKey, Lattice, Least, LowerBounded,
    LowerEnd, MachineWord, NoGreatest, NoLeast, OrderedDomain, OrderedDomainExt, Poset,
    PrefixDomain, ProductCardSpec, ProductRankSpec, ProductTable, Ranked, Singleton, UpperBounded,
    UpperEnd, WordCodec,
};

/// Internal macro-support tags and side-slot storage helpers used by
/// `newtype_domain!`, `bounded_domain!`, and `frost-interval`.
///
/// Never re-exported directly through the `frost` facade (`E0433`). Note that
/// the `#[doc(hidden)]` GAT projection [`Density::__Slot`] references the
/// internal side-slot markers here to achieve zero-side-bit storage layouts and
/// is not part of the public API.
#[doc(hidden)]
pub mod __private {
    use crate::traits::{Above64, Below64, CardClass, Exact64, FullU128, Singleton};

    /// Type-level boolean `true` for macro trait gating (`E0271` on mismatch).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum True {}

    /// Type-level boolean `false` for macro trait gating (`E0271` on mismatch).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum False {}

    /// Maps a `const bool` to [`True`] or [`False`] on stable Rust.
    pub trait BoolHelper<const B: bool> {
        /// Resulting boolean marker type.
        type Tag;
    }

    impl BoolHelper<true> for () {
        type Tag = True;
    }

    impl BoolHelper<false> for () {
        type Tag = False;
    }

    /// Stable type alias turning a `const bool` into [`True`] or [`False`].
    pub type BoolTag<const B: bool> = <() as BoolHelper<B>>::Tag;

    /// Maps a 5-way integer tag `0..=4` to the corresponding [`CardClass`].
    pub trait CardClassFromKind<const KIND: u8> {
        /// Resulting cardinality class.
        type Class: CardClass;
    }

    impl CardClassFromKind<0> for () {
        type Class = Singleton;
    }

    impl CardClassFromKind<1> for () {
        type Class = Below64;
    }

    impl CardClassFromKind<2> for () {
        type Class = Exact64;
    }

    impl CardClassFromKind<3> for () {
        type Class = Above64;
    }

    impl CardClassFromKind<4> for () {
        type Class = FullU128;
    }

    /// Declares whether a carrier's word encoding is cover-preserving (`Tag = True`
    /// vs `Tag = False`), enabling `newtype_domain!` to reject `CoverPreserving`
    /// delegation on gapped carriers such as `char` with `E0271`.
    pub trait CoverSpec {
        /// [`True`] iff the carrier is [`crate::CoverPreserving`], else [`False`].
        type Tag;
    }

    impl<T: CoverSpec> CoverSpec for &T {
        type Tag = T::Tag;
    }

    /// Declares whether a ranked carrier's universe fits in `u128::MAX`
    /// (`FitsU128 = True` vs `False`) and its compile-time cardinality, enabling
    /// `newtype_domain!` and `bounded_domain!` to reject `BoundedCardinality`
    /// on 2^128-element carriers with `E0271`.
    pub trait BoundedSpec {
        /// [`True`] iff the full universe cardinality is `<= u128::MAX`, else [`False`].
        type FitsU128;
        /// Exact cardinality when `FitsU128 = True`; unused (`0`) otherwise.
        const CARDINALITY: u128;
    }

    impl<T: BoundedSpec> BoundedSpec for &T {
        type FitsU128 = T::FitsU128;
        const CARDINALITY: u128 = T::CARDINALITY;
    }

    /// Pure-`core` zero-cost slot holding `T` on side-bit topologies (`Dense`,
    /// `Continuum`) and collapsing to a zero-sized marker on zero-side-bit
    /// topologies (`Discrete`, `Covered`).
    pub trait SideSlot<T>:
        Clone + core::fmt::Debug + PartialEq + Eq + PartialOrd + Ord + Default
    {
        /// Borrows the stored `T` iff this topology uses side bits.
        fn as_ref(&self) -> Option<&T>;
        /// Mutably borrows the stored `T` iff this topology uses side bits.
        fn as_mut(&mut self) -> Option<&mut T>;
        /// Constructs the slot, evaluating `f` only when side bits are active.
        fn from_fn(f: impl FnOnce() -> T) -> Self;
    }

    /// Zero-sized side slot for `Discrete` and `Covered` topologies (`0` bytes).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct NoSideSlot;

    impl<T> SideSlot<T> for NoSideSlot {
        #[inline]
        fn as_ref(&self) -> Option<&T> {
            None
        }
        #[inline]
        fn as_mut(&mut self) -> Option<&mut T> {
            None
        }
        #[inline]
        fn from_fn(_f: impl FnOnce() -> T) -> Self {
            Self
        }
    }

    /// Transparent value-holding side slot for `Dense` and `Continuum` topologies.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct WithSideSlot<T>(pub T);

    impl<T: Clone + core::fmt::Debug + PartialEq + Eq + PartialOrd + Ord + Default> SideSlot<T>
        for WithSideSlot<T>
    {
        #[inline]
        fn as_ref(&self) -> Option<&T> {
            Some(&self.0)
        }
        #[inline]
        fn as_mut(&mut self) -> Option<&mut T> {
            Some(&mut self.0)
        }
        #[inline]
        fn from_fn(f: impl FnOnce() -> T) -> Self {
            Self(f())
        }
    }
}
