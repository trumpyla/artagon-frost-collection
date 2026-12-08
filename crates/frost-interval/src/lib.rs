//! Interval sets and maps over unified [`frost_domain`] value domains.
//!
//! All domain traits, seals, built-in carriers, temporal codecs, canonical cuts,
//! intervals, Allen relations, and hygienic macros live in Tier 0 `frost-domain`
//! and are re-exported here for callers using `frost::interval`.
//!
//! Three ideas carry the design:
//!
//! 1. **The domain is the type.** A value type declares its topology, extrema,
//!    and encoding via `frost-domain` traits. Collections hold no domain data.
//! 2. **Collections work on words.** Every [`IntervalKey`] has an
//!    order-preserving [`WordCodec`] into a word type (`u64` for `i64`,
//!    `NotNanF64`, a newtype of `u64`, ...). The crate-private set and map
//!    kernels see sorted words only, with zero side bits for `Discrete` and
//!    `Covered` topologies.
//! 3. **Capabilities are traits.** `checked_count()` needs [`Ranked`];
//!    infallible `count()` needs [`BoundedCardinality`]; member iteration needs
//!    [`DiscreteDomain`] + [`BoundedDomain`]; extensional equality and subset
//!    checks need [`ExtensionalDomain`].
//!
//! ```
//! # #[cfg(feature = "interval")]
//! # {
//! use frost_interval::{Cut, FrozenIntervalSet, Interval, OrderedDomainExt};
//! let q: FrozenIntervalSet<u8> = FrozenIntervalSet::of(1..=3);
//! // Complement stays inside the domain of the type, 0..=255.
//! assert_eq!(q.complement().closed_intervals(), vec![(0, 0), (4, 255)]);
//! assert_eq!(q.complement().count(), 253);
//! // Every interval is canonical, so equal intervals compare equal.
//! assert_eq!(Interval::closed(2u8, 4), Interval::open(1u8, 5));
//! // The set stores words, not values.
//! assert_eq!(q.words(), &[1u32, 4]);
//! assert_eq!(u8::min_cut(), Cut::Below(0));
//! # }
//! ```
//!
//! Domains with equal words do not mix:
//!
//! ```compile_fail,E0308
//! use frost_interval::*;
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
//! struct UserId(u64);
//! newtype_domain!(UserId(u64));
//! let users: FrozenIntervalSet<UserId> = FrozenIntervalSet::of(UserId(10)..);
//! let numbers: FrozenIntervalSet<u64> = FrozenIntervalSet::of(10..);
//! let _ = users.union(&numbers);
//! ```
//!
//! A domain with no order claim has no intervals:
//!
//! ```compile_fail,E0599
//! use frost_interval::{Domain, OrderedDomainExt};
//! #[derive(Clone, PartialEq, Eq)]
//! enum Color { Red, Blue }
//! impl Domain for Color {}
//! let _ = Color::closed(Color::Red, Color::Blue);
//! ```
//!
//! A discrete domain cannot forget `DiscreteDomain`: `Density = Discrete`
//! requires `DiscreteDomain` via compiler-sealed `DensityFor<Self>`:
//!
//! ```compile_fail,E0277
//! use frost_interval::*;
//! #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
//! struct Forgot(u32);
//! impl Domain for Forgot {}
//! impl OrderedDomain for Forgot {
//!     type Density = Discrete;
//!     type Lower = NoLeast;
//!     type Upper = NoGreatest;
//! }
//! ```
//!
//! Infallible `count()` requires [`BoundedCardinality`] (`CARDINALITY <= u128::MAX`);
//! `i128` has `2^128` values so it offers `checked_count()` and rejects `count()`:
//!
//! ```compile_fail,E0599
//! use frost_interval::FrozenIntervalSet;
//! let s: FrozenIntervalSet<i128> = FrozenIntervalSet::of(0..10);
//! let _ = s.count();
//! ```
//!
//! A member query on a domain with a missing extremum fails at type-check time:
//!
//! ```compile_fail,E0599
//! use frost_interval::*;
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct NoMax(u32);
//! impl Domain for NoMax {}
//! impl WordCodec for NoMax {
//!     identity_encoding!();
//! }
//! impl OrderedDomain for NoMax {
//!     type Density = Discrete;
//!     type Lower = Least;
//!     type Upper = NoGreatest;
//! }
//! impl CoveredDomain for NoMax {
//!     fn succ(&self) -> Option<Self> { self.0.checked_add(1).map(NoMax) }
//! }
//! impl DiscreteDomain for NoMax {
//!     fn pred(&self) -> Option<Self> { self.0.checked_sub(1).map(NoMax) }
//! }
//! impl LowerBounded for NoMax {
//!     fn least() -> Self { NoMax(0) }
//! }
//! let s: FrozenIntervalSet<NoMax> = FrozenIntervalSet::of(NoMax(5)..);
//! let _ = s.closed_intervals();
//! ```
//!
//! `Continuum` domains (`SystemTime`, `Instant`) reject extensional equality
//! (`E0369`) and subset checks (`E0277`) on `FrozenIntervalSet`:
//!
//! ```compile_fail,E0369
//! # #[cfg(feature = "std")]
//! # {
//! use frost_interval::FrozenIntervalSet;
//! use std::time::SystemTime;
//! let t = SystemTime::UNIX_EPOCH;
//! let a: FrozenIntervalSet<SystemTime> = FrozenIntervalSet::of(t..=t);
//! let _ = a == a;
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   struct NoEq;
//! #   let _ = NoEq == NoEq;
//! # }
//! ```
//!
//! ```compile_fail,E0277
//! # #[cfg(feature = "std")]
//! # {
//! use frost_interval::FrozenIntervalSet;
//! use std::time::SystemTime;
//! let t = SystemTime::UNIX_EPOCH;
//! let a: FrozenIntervalSet<SystemTime> = FrozenIntervalSet::of(t..=t);
//! let _ = a.is_subset(&a);
//! # }
//! # #[cfg(not(feature = "std"))]
//! # {
//! #   fn need_ext<T: frost_interval::ExtensionalDomain>() {}
//! #   need_ext::<u8>();
//! #   struct NotExt;
//! #   need_ext::<NotExt>();
//! # }
//! ```
//!
//! Internal storage kernels and the mutable boundary tree stay private to this
//! crate:
//!
//! ```compile_fail,E0603
//! use frost_interval::kernel::RawSet;
//! ```
//!
//! ```compile_fail,E0603
//! use frost_interval::tree::BoundaryTree;
//! ```

#![no_std]
#![forbid(unsafe_code)]

// Widen this gate to `any(feature = "interval", feature = "lpm")` when the
// first allocating LPM type lands.
#[cfg(feature = "interval")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod backend {
    //! Optional temporal and CIDR interop backend re-exports.
    #[cfg(feature = "cidr-0_3")]
    pub use ::cidr;
    #[cfg(feature = "ipnet-2")]
    pub use ::ipnet;
    #[cfg(feature = "jiff-0_2")]
    pub use frost_domain::backend::jiff;
    #[cfg(feature = "time-0_3")]
    pub use frost_domain::backend::time;
}

#[cfg(all(feature = "interval", feature = "int-set"))]
pub mod bridge;
pub mod domain;
#[cfg(feature = "interval")]
pub mod interval_map;
#[cfg(feature = "interval")]
pub mod interval_set;
#[cfg(feature = "interval")]
pub(crate) mod kernel;
#[cfg(feature = "lpm")]
pub mod lpm;
#[cfg(feature = "interval")]
pub mod map;
#[cfg(feature = "interval")]
pub mod overlap_tree;
#[cfg(feature = "interval")]
pub mod profile;
#[cfg(feature = "interval")]
pub mod region;
#[cfg(feature = "interval")]
pub mod set;
#[cfg(feature = "interval")]
pub(crate) mod tree;

#[cfg(feature = "std")]
pub use frost_domain::EpochNanosError;
pub use frost_domain::{
    Above64, AffineDomain, Below64, BoundedCardinality, BoundedDomain, BoundedLattice, ByBounds,
    ByEndpointBounds, CardClass, Continuum, CoverPreserving, Covered, CoveredDomain, Cut,
    CyclicDomain, Dense, DenseDomain, Density, DensityFor, Discrete, DiscreteDomain, Domain,
    DomainEndpoint, DomainQuery, EpochNanos, Exact64, Extensional, ExtensionalDomain, FiniteDomain,
    FullU128, Greatest, HasCover, IntWord, Interval, IntervalKey, IntoInterval, Lattice, Least,
    Lex, LowerBounded, LowerEnd, MAX_DURATION_NANOS, MachineWord, NanError, NoGreatest, NoLeast,
    NotNanF32, NotNanF64, OrderedDomain, OrderedDomainExt, OrderedEndpoint, OrderedRange,
    OutOfRange, OutOfUniverse, Pieces, PiecesIter, Poset, PrefixDomain, ProductCardSpec,
    ProductRankSpec, ProductTable, QueryRange, Ranked, Relation, RelationSet, RelationSetIter,
    ScopeCarrier, ScopeId, ScopeMismatch, Scoped, Singleton, UpperBounded, UpperEnd, WordCodec,
    allen, bounded_domain, by_bounds, by_endpoint_bounds, cut, duration_from_u128_nanos, float,
    identity_encoding, interval, lex, macros, newtype_codec, newtype_domain, query, scoped,
    temporal,
};

#[cfg(all(feature = "interval", feature = "int-set"))]
pub use bridge::{IntBridgeError, IntBridgePolicy};
#[cfg(feature = "interval")]
pub use interval_map::IntervalMap;
#[cfg(feature = "interval")]
pub use interval_set::IntervalSet;
#[cfg(feature = "interval")]
pub use map::{DisjointError, FrozenIntervalMap, Overlap, RawIntervalMap};
#[cfg(feature = "interval")]
pub use overlap_tree::{
    EntryId, FrozenIntervalTree, IntervalTree, TreeEntryRef, TreeError, TreeLimits, TreeMatches,
    TreeRejection,
};
#[cfg(feature = "interval")]
pub use profile::Intervals;
#[cfg(feature = "interval")]
pub use region::{
    BooleanRegion, Convex, CyclicInterval, CyclicIntervalExt, CyclicSet, DownSet, FiniteSet,
    LatticeInterval, ProductFiber, ProductRegion, ProductSet, Region, ScopedIntervalExt, Universe,
    UpSet,
};
#[cfg(feature = "interval")]
pub use set::FrozenIntervalSet;
