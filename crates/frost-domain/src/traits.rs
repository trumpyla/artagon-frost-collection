//! Core value-domain trait hierarchy, compiler-private seals, topology markers,
//! cardinality classes, and algebraic order traits.

use crate::cut::Cut;
use crate::interval::Interval;
use core::fmt::Debug;
use core::hash::Hash;
use core::ops::RangeBounds;

/// Base capability: a value belonging to one declared logical domain (`[DOM-EQ]`).
pub trait Domain: Clone + Eq {}

/// Compiler-private seals unreachable from any downstream crate, even via a
/// direct dependency on `frost-domain`.
#[allow(
    unreachable_pub,
    reason = "sealed supertraits must be pub-in-priv so public traits avoid private-bounds"
)]
mod sealed {
    pub trait MachineWord {}
    pub trait IntWord {}
    pub trait Density {}
    pub trait HasCover {}
    pub trait LowerEnd<V> {}
    pub trait UpperEnd<V> {}
    pub trait DensityFor<V> {}
    pub trait CardClass {}
}

// ------------------------------------------------------------------- words

/// Sealed fixed-width unsigned machine word: `u32`, `u64`, or `u128`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a supported `MachineWord`",
    label = "only `u32`, `u64`, and `u128` implement `MachineWord`"
)]
pub trait MachineWord:
    sealed::MachineWord + Copy + Ord + Hash + Debug + Send + Sync + TryFrom<u128> + 'static
{
    /// Smallest representable word (`0`).
    const MIN_WORD: Self;
    /// Largest representable word (`Self::MAX`).
    const MAX_WORD: Self;
    /// Widens the word to `u128` without loss.
    fn to_u128(self) -> u128;
    /// Returns `self + 1`, or `None` at [`Self::MAX_WORD`].
    fn checked_add_one(self) -> Option<Self>;
    /// Returns `self - 1`, or `None` at [`Self::MIN_WORD`].
    fn checked_sub_one(self) -> Option<Self>;
}

impl sealed::MachineWord for u32 {}
impl MachineWord for u32 {
    const MIN_WORD: Self = 0;
    const MAX_WORD: Self = Self::MAX;
    #[inline]
    fn to_u128(self) -> u128 {
        u128::from(self)
    }
    #[inline]
    fn checked_add_one(self) -> Option<Self> {
        self.checked_add(1)
    }
    #[inline]
    fn checked_sub_one(self) -> Option<Self> {
        self.checked_sub(1)
    }
}

impl sealed::MachineWord for u64 {}
impl MachineWord for u64 {
    const MIN_WORD: Self = 0;
    const MAX_WORD: Self = Self::MAX;
    #[inline]
    fn to_u128(self) -> u128 {
        u128::from(self)
    }
    #[inline]
    fn checked_add_one(self) -> Option<Self> {
        self.checked_add(1)
    }
    #[inline]
    fn checked_sub_one(self) -> Option<Self> {
        self.checked_sub(1)
    }
}

impl sealed::MachineWord for u128 {}
impl MachineWord for u128 {
    const MIN_WORD: Self = 0;
    const MAX_WORD: Self = Self::MAX;
    #[inline]
    fn to_u128(self) -> u128 {
        self
    }
    #[inline]
    fn checked_add_one(self) -> Option<Self> {
        self.checked_add(1)
    }
    #[inline]
    fn checked_sub_one(self) -> Option<Self> {
        self.checked_sub(1)
    }
}

/// Sealed integer-set storage word: strictly `u32` or `u64`.
///
/// Used by the `Encoded` integer-set profile (`IntKey`). 128-bit keys do not
/// implement `IntWord` and belong in ordered or interval families instead.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a supported `IntWord` storage width",
    label = "only `u32` and `u64` implement `IntWord`",
    note = "encode narrow integers into `u32` and 64-bit keys (`usize`/`isize`) into `u64`; 128-bit keys cannot use the `Encoded` integer profile"
)]
pub trait IntWord: sealed::IntWord + MachineWord {
    /// Widens the storage word to `u64` without loss.
    fn to_u64(self) -> u64;
}

impl sealed::IntWord for u32 {}
impl IntWord for u32 {
    #[inline]
    fn to_u64(self) -> u64 {
        u64::from(self)
    }
}

impl sealed::IntWord for u64 {}
impl IntWord for u64 {
    #[inline]
    fn to_u64(self) -> u64 {
        self
    }
}

// ------------------------------------------------------------- word codec

/// Sibling rung 2a: lossless, canonical, strictly order-preserving word
/// embedding (`[DOM-CODE]`).
///
/// `WordCodec` is intentionally a sibling of [`OrderedDomain`]: an opaque
/// identifier such as `SnowflakeId(u64)` can implement `WordCodec` (admitting
/// it to the `Encoded` profile) without claiming interval or complement
/// semantics (`OrderedDomain`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not implement `WordCodec`",
    label = "a lossless, canonical, order-preserving word encoding is required",
    note = "implement `Domain` and `WordCodec`, or derive one with `newtype_codec!`, `newtype_domain!`, or `bounded_domain!`"
)]
pub trait WordCodec: Domain + Ord {
    /// Encoded word representation.
    type Word: Ord + Clone;

    /// Encodes `self` into its canonical word.
    fn encode(&self) -> Self::Word;

    /// Decodes a canonical word back to its complete logical value, returning
    /// `None` for any invalid or non-canonical word.
    fn decode(word: &Self::Word) -> Option<Self>;

    /// Consuming encoding; identity encodings move `self` without cloning.
    #[inline]
    fn into_word(self) -> Self::Word {
        self.encode()
    }

    /// Borrows the encoded word without allocating when the encoding is the
    /// identity (for example `String` or `Vec<u8>`).
    #[inline]
    fn with_word<R>(&self, f: impl FnOnce(&Self::Word) -> R) -> R {
        f(&self.encode())
    }
}

// --------------------------------------------------------------- topology

/// 4-way sealed density marker describing the local order topology of a domain.
pub trait Density: sealed::Density + 'static {
    /// Whether canonical cuts require a `Below`/`Above` side bit (`true` for
    /// [`Dense`] and [`Continuum`]; `false` for [`Discrete`] and [`Covered`]).
    const USES_SIDE_BITS: bool;

    /// Internal zero-cost storage slot selector (`NoSideSlot` for zero-side-bit
    /// topologies, `WithSideSlot<T>` for side-bit topologies).
    #[doc(hidden)]
    type __Slot<T: Clone + Debug + PartialEq + Eq + PartialOrd + Ord + Default>: crate::__private::SideSlot<T>;
}

/// Discrete topology: every non-maximal value has a unique `succ`, and every
/// non-minimal value has a unique `pred`. Uses zero side bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Discrete {}

/// Covered topology: every non-maximal value has a unique immediate upper cover
/// (`succ`), such as `s + "\0"` on `String`, without requiring `pred`. Uses
/// zero side bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Covered {}

/// Dense topology: strictly between any `a < b` lies a witness `a < z < b`.
/// Uses side bits and is extensional.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dense {}

/// Ambient continuum topology (for example `SystemTime` and `Instant`):
/// platform-specific tick resolution is unknown, so distinct boundary forms
/// cannot claim extensional equality or subset containment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Continuum {}

impl sealed::Density for Discrete {}
impl Density for Discrete {
    const USES_SIDE_BITS: bool = false;
    type __Slot<T: Clone + Debug + PartialEq + Eq + PartialOrd + Ord + Default> =
        crate::__private::NoSideSlot;
}

impl sealed::Density for Covered {}
impl Density for Covered {
    const USES_SIDE_BITS: bool = false;
    type __Slot<T: Clone + Debug + PartialEq + Eq + PartialOrd + Ord + Default> =
        crate::__private::NoSideSlot;
}

impl sealed::Density for Dense {}
impl Density for Dense {
    const USES_SIDE_BITS: bool = true;
    type __Slot<T: Clone + Debug + PartialEq + Eq + PartialOrd + Ord + Default> =
        crate::__private::WithSideSlot<T>;
}

impl sealed::Density for Continuum {}
impl Density for Continuum {
    const USES_SIDE_BITS: bool = true;
    type __Slot<T: Clone + Debug + PartialEq + Eq + PartialOrd + Ord + Default> =
        crate::__private::WithSideSlot<T>;
}

/// Sealed marker satisfied by extensional topologies ([`Discrete`],
/// [`Covered`], and [`Dense`]), and deliberately withheld from [`Continuum`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an extensional domain topology",
    label = "`Continuum` domains (such as `SystemTime` and `Instant`) do not support extensional equality, subset checks, or Allen relations",
    note = "use structural `contains` / `intersects`, or switch to a discrete timestamp domain such as `EpochNanos`, `jiff::Timestamp`, or `time::UtcDateTime`"
)]
pub trait Extensional: Density {}

impl Extensional for Discrete {}
impl Extensional for Covered {}
impl Extensional for Dense {}

/// Sealed marker satisfied by zero-side-bit topologies with an immediate upper
/// cover ([`Discrete`] and [`Covered`]), and deliberately withheld from
/// [`Dense`] and [`Continuum`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not have immediate upper covers",
    label = "`CoveredDomain` requires a zero-side-bit topology (`Discrete` or `Covered`)",
    note = "set `type Density = Discrete` or `type Density = Covered` on `OrderedDomain`"
)]
pub trait HasCover: sealed::HasCover + Density {}

impl sealed::HasCover for Discrete {}
impl HasCover for Discrete {}

impl sealed::HasCover for Covered {}
impl HasCover for Covered {}

/// Generic per-carrier seal binding a [`Density`] marker to a carrier `V`.
///
/// Sealing per `(marker, V)` prevents any downstream crate from forging a
/// density claim without implementing the corresponding capability trait.
pub trait DensityFor<V>: Density + sealed::DensityFor<V> {
    /// Returns the immediate upper cover of `v`, if the topology has covers and
    /// `v` is not maximal.
    fn upper_cover(v: &V) -> Option<V>;

    /// Returns `true` iff `v` has no predecessor on a [`Discrete`] topology
    /// (`v.pred().is_none()`), allowing [`Cut::canonicalize`](crate::Cut::canonicalize)
    /// to collapse `Cut::Below(min)` to `Cut::Bottom` even when `Lower = NoLeast`.
    fn is_minimal(v: &V) -> bool;
}

impl<V: DiscreteDomain> sealed::DensityFor<V> for Discrete {}
impl<V: DiscreteDomain> DensityFor<V> for Discrete {
    #[inline]
    fn upper_cover(v: &V) -> Option<V> {
        v.succ()
    }

    #[inline]
    fn is_minimal(v: &V) -> bool {
        v.pred().is_none()
    }
}

impl<V: CoveredDomain> sealed::DensityFor<V> for Covered {}
impl<V: CoveredDomain> DensityFor<V> for Covered {
    #[inline]
    fn upper_cover(v: &V) -> Option<V> {
        v.succ()
    }

    #[inline]
    fn is_minimal(_v: &V) -> bool {
        false
    }
}

impl<V: DenseDomain> sealed::DensityFor<V> for Dense {}
impl<V: DenseDomain> DensityFor<V> for Dense {
    #[inline]
    fn upper_cover(_v: &V) -> Option<V> {
        None
    }

    #[inline]
    fn is_minimal(_v: &V) -> bool {
        false
    }
}

impl<V: OrderedDomain> sealed::DensityFor<V> for Continuum {}
impl<V: OrderedDomain> DensityFor<V> for Continuum {
    #[inline]
    fn upper_cover(_v: &V) -> Option<V> {
        None
    }

    #[inline]
    fn is_minimal(_v: &V) -> bool {
        false
    }
}

// ---------------------------------------------------------------- extrema

/// Lower-extremum marker for domains with no declared least value.
///
/// Carriers that possess a true least value should declare `Lower = Least` and
/// implement [`LowerBounded`]. In particular, [`Covered`] domains have no
/// `pred()` operation to detect an undeclared minimum, and on [`Discrete`]
/// domains `[IV-CANON]` collapses `Cut::Below(min)` to `Cut::Bottom` so
/// [`Interval::first`] returns `None` at that boundary unless `Lower = Least`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoLeast {}

/// Lower-extremum marker for domains implementing [`LowerBounded`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Least {}

/// Upper-extremum marker for domains with no declared greatest value.
///
/// Carriers that possess a true greatest value should declare
/// `Upper = Greatest` and implement [`UpperBounded`]. On zero-side-bit domains
/// (`Discrete` / `Covered`), `[IV-CANON]` collapses `Cut::Above(max)` (where
/// `succ(max).is_none()`) to `Cut::Top`, so [`Interval::last`] returns `None`
/// at that boundary unless `Upper = Greatest`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoGreatest {}

/// Upper-extremum marker for domains implementing [`UpperBounded`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Greatest {}

/// Generic per-carrier lower-extremum seal.
pub trait LowerEnd<V>: sealed::LowerEnd<V> + 'static {
    /// Returns the domain's least value, or `None` when unbounded below.
    fn least() -> Option<V>;
    /// Returns `true` iff `v` is the declared least value of `V`.
    fn is_least(v: &V) -> bool;
}

/// Generic per-carrier upper-extremum seal.
pub trait UpperEnd<V>: sealed::UpperEnd<V> + 'static {
    /// Returns the domain's greatest value, or `None` when unbounded above.
    fn greatest() -> Option<V>;
    /// Returns `true` iff `v` is the declared greatest value of `V`.
    fn is_greatest(v: &V) -> bool;
}

impl<V> sealed::LowerEnd<V> for NoLeast {}
impl<V> LowerEnd<V> for NoLeast {
    #[inline]
    fn least() -> Option<V> {
        None
    }
    #[inline]
    fn is_least(_v: &V) -> bool {
        false
    }
}

impl<V: LowerBounded> sealed::LowerEnd<V> for Least {}
impl<V: LowerBounded> LowerEnd<V> for Least {
    #[inline]
    fn least() -> Option<V> {
        Some(V::least())
    }
    #[inline]
    fn is_least(v: &V) -> bool {
        V::is_least(v)
    }
}

impl<V> sealed::UpperEnd<V> for NoGreatest {}
impl<V> UpperEnd<V> for NoGreatest {
    #[inline]
    fn greatest() -> Option<V> {
        None
    }
    #[inline]
    fn is_greatest(_v: &V) -> bool {
        false
    }
}

impl<V: UpperBounded> sealed::UpperEnd<V> for Greatest {}
impl<V: UpperBounded> UpperEnd<V> for Greatest {
    #[inline]
    fn greatest() -> Option<V> {
        Some(V::greatest())
    }
    #[inline]
    fn is_greatest(v: &V) -> bool {
        V::is_greatest(v)
    }
}

// --------------------------------------------------------- ordered domain

/// Sibling rung 2b: an inhabited carrier with a semantic total order,
/// 4-way topology, and compile-time extremum markers (`[DOM-ORDER]`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not implement `OrderedDomain`",
    label = "intervals and order topology require an `OrderedDomain` implementation",
    note = "implement `OrderedDomain` (or use `newtype_domain!` / `bounded_domain!`); opaque `WordCodec` types intentionally omit `OrderedDomain`"
)]
pub trait OrderedDomain: Domain + Ord {
    /// Local order topology ([`Discrete`], [`Covered`], [`Dense`], or [`Continuum`]).
    type Density: DensityFor<Self>;
    /// Lower-extremum marker ([`Least`] or [`NoLeast`]).
    type Lower: LowerEnd<Self>;
    /// Upper-extremum marker ([`Greatest`] or [`NoGreatest`]).
    type Upper: UpperEnd<Self>;
}

/// Ordered domain whose non-maximal values have a unique immediate upper cover
/// (`[DOM-COVER]`, requiring `Density: HasCover` — [`Discrete`] or [`Covered`]).
///
/// Carriers with a least or greatest element should declare `Lower = Least`
/// ([`LowerBounded`]) / `Upper = Greatest` ([`UpperBounded`]): [`Covered`]
/// domains lack `pred()` to identify an undeclared minimum, and `[IV-CANON]`
/// collapses `Cut::Above(max)` to `Cut::Top` whenever `succ(max).is_none()`.
pub trait CoveredDomain: OrderedDomain<Density: HasCover> {
    /// Returns the unique least value strictly greater than `self`, or `None`
    /// if `self` is maximal.
    fn succ(&self) -> Option<Self>;
}

/// Discrete ordered domain with mutually inverse `succ` and `pred`
/// (`[DOM-STEP]`, requiring `Density = Discrete`).
///
/// Carriers with a true minimum or maximum should declare `Lower = Least`
/// ([`LowerBounded`]) / `Upper = Greatest` ([`UpperBounded`]): `[IV-CANON]`
/// collapses `Cut::Below(min)` to `Cut::Bottom` (when `pred(min).is_none()`)
/// and `Cut::Above(max)` to `Cut::Top` (when `succ(max).is_none()`), so
/// [`Interval::first`] and [`Interval::last`] rely on `LowerBounded` /
/// `UpperBounded` to recover endpoints at `Cut::Bottom` / `Cut::Top`.
pub trait DiscreteDomain: CoveredDomain + OrderedDomain<Density = Discrete> {
    /// Returns the unique greatest value strictly less than `self`, or `None`
    /// if `self` is minimal.
    fn pred(&self) -> Option<Self>;
}

/// Dense ordered domain: strictly between any `a < b` lies a witness `a < z < b`
/// (`[DOM-DENSITY]`, requiring `Density = Dense`).
pub trait DenseDomain: OrderedDomain<Density = Dense> {}

/// Ordered domain with a single declared least value (`Lower = Least`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not `LowerBounded`",
    label = "this operation requires a declared least value (`Lower = Least`)"
)]
pub trait LowerBounded: OrderedDomain<Lower = Least> {
    /// The least value of the domain.
    fn least() -> Self;

    /// Returns `true` iff `self` equals [`Self::least`]. Override to avoid
    /// allocating when checking empties such as `String::is_empty`.
    #[inline]
    fn is_least(&self) -> bool {
        *self == Self::least()
    }
}

/// Ordered domain with a single declared greatest value (`Upper = Greatest`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not `UpperBounded`",
    label = "this operation requires a declared greatest value (`Upper = Greatest`)"
)]
pub trait UpperBounded: OrderedDomain<Upper = Greatest> {
    /// The greatest value of the domain.
    fn greatest() -> Self;

    /// Returns `true` iff `self` equals [`Self::greatest`].
    #[inline]
    fn is_greatest(&self) -> bool {
        *self == Self::greatest()
    }
}

/// Convenience supertrait for domains that are both [`LowerBounded`] and
/// [`UpperBounded`].
pub trait BoundedDomain: LowerBounded + UpperBounded {}
impl<V: LowerBounded + UpperBounded> BoundedDomain for V {}

/// Density-sealed extensional ordered domain (`Density: Extensional`).
///
/// Blanket-implemented exclusively for domains whose `Density` implements
/// [`Extensional`] ([`Discrete`], [`Covered`], or [`Dense`]). `Continuum`
/// domains cannot satisfy or manually implement this trait.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an `ExtensionalDomain`",
    label = "extensional equality, subset checks, and interval algebra require `Density: Extensional` (`Discrete`, `Covered`, or `Dense`)",
    note = "`Continuum` domains (`SystemTime`, `Instant`) support `contains` and `intersects` only"
)]
pub trait ExtensionalDomain: OrderedDomain<Density: Extensional> {}
impl<V: OrderedDomain<Density: Extensional>> ExtensionalDomain for V {}

/// Combined ordered domain and order-preserving word codec required by encoded
/// interval collections.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not implement `IntervalKey`",
    label = "interval collections require both `OrderedDomain` and `WordCodec`",
    note = "opaque `WordCodec` keys (for example `newtype_codec!`) omit `OrderedDomain`, and order-only domains omit `WordCodec`"
)]
pub trait IntervalKey: OrderedDomain + WordCodec {}
impl<V: OrderedDomain + WordCodec> IntervalKey for V {}

// -------------------------------------------------- cardinality & ranking

/// Marker claiming that a discrete word encoding has no gaps between adjacent
/// values: `encode(succ(v)) == encode(v) + 1` (`[DOM-STEP]`).
pub trait CoverPreserving: DiscreteDomain + WordCodec + Copy {}

/// Sealed 5-class universe cardinality classification used to gate product
/// ranking and cardinality bounds in stable Rust without `generic_const_exprs`.
pub trait CardClass: sealed::CardClass + 'static {}

/// Universe cardinality is exactly `1` (max rank `0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Singleton {}

/// Universe cardinality is in `2..=2^64 - 1` (strictly below `2^64`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Below64 {}

/// Universe cardinality is `2^64` (or bounded by `2^64`, as for `usize`/`isize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exact64 {}

/// Conservative upper-bound class for universes with cardinality `<= u128::MAX`
/// (`2^128 - 1`).
///
/// Built-in primitive carriers use `Above64` strictly for cardinalities in
/// `2^64 + 1..=u128::MAX` (such as `NonZeroU128`, `Duration`, `EpochNanos`),
/// while [`Lex<(A, B)>`](crate::Lex) conservatively promotes `Below64 x Below64`,
/// `Below64 x Exact64`, and `Exact64 x Below64` into `Above64` on stable Rust
/// without `generic_const_exprs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Above64 {}

/// Universe cardinality is exactly `2^128` (ranks span `0..=u128::MAX`, total
/// count overflows `u128`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FullU128 {}

impl sealed::CardClass for Singleton {}
impl CardClass for Singleton {}

impl sealed::CardClass for Below64 {}
impl CardClass for Below64 {}

impl sealed::CardClass for Exact64 {}
impl CardClass for Exact64 {}

impl sealed::CardClass for Above64 {}
impl CardClass for Above64 {}

impl sealed::CardClass for FullU128 {}
impl CardClass for FullU128 {}

/// Type-level proof that the Cartesian product of two [`CardClass`]es has
/// total cardinality `<= 2^128`, so every rank fits in `0..=u128::MAX`.
///
/// The 5-class stable-Rust table (`Singleton`, `Below64`, `Exact64`, `Above64`,
/// `FullU128`) is intentionally sound and conservative without requiring
/// `generic_const_exprs`: `Below64 x Below64` promotes to `Above64`, so every
/// admitted product is guaranteed to fit in `u128`, while nested products such
/// as `Lex<(Lex<(u8, u8)>, u8)>` or mixed `Above64` products such as
/// `Lex<(bool, Duration)>` are conservatively rejected rather than risking
/// overflow.
pub trait ProductRankSpec<CA: CardClass, CB: CardClass> {
    /// Cardinality class of the product `A x B`.
    type Product: CardClass;
    /// Whether `A` is a singleton (rank equals `b.rank()` without multiplying by `|B|`).
    const LEFT_SINGLETON: bool;
    /// Whether `B` is a singleton (rank equals `a.rank()` without multiplying by `|B|`).
    const RIGHT_SINGLETON: bool;
}

/// Type-level proof that the Cartesian product of two [`CardClass`]es has
/// total cardinality `<= u128::MAX` (`2^128 - 1`), admitting [`BoundedCardinality`].
///
/// Uses the same conservative 5-class table as [`ProductRankSpec`], withholding
/// `BoundedCardinality` from `Exact64 x Exact64` (`2^128`), `Singleton x FullU128`,
/// `FullU128 x Singleton`, and any pair whose class product can exceed `u128::MAX`.
pub trait ProductCardSpec<CA: CardClass, CB: CardClass>: ProductRankSpec<CA, CB> {}

/// Sealed marker type owning the concrete 5x5 product-class tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProductTable {}

// Singleton x * (all 5 classes)
impl<CB: CardClass> ProductRankSpec<Singleton, CB> for ProductTable {
    type Product = CB;
    const LEFT_SINGLETON: bool = true;
    const RIGHT_SINGLETON: bool = false;
}
impl ProductCardSpec<Singleton, Singleton> for ProductTable {}
impl ProductCardSpec<Singleton, Below64> for ProductTable {}
impl ProductCardSpec<Singleton, Exact64> for ProductTable {}
impl ProductCardSpec<Singleton, Above64> for ProductTable {}

// * x Singleton (4 non-Singleton left classes)
macro_rules! impl_right_singleton {
    ($($ca:ty),* $(,)?) => {$(
        impl ProductRankSpec<$ca, Singleton> for ProductTable {
            type Product = $ca;
            const LEFT_SINGLETON: bool = false;
            const RIGHT_SINGLETON: bool = true;
        }
    )*};
}
impl_right_singleton!(Below64, Exact64, Above64, FullU128);
impl ProductCardSpec<Below64, Singleton> for ProductTable {}
impl ProductCardSpec<Exact64, Singleton> for ProductTable {}
impl ProductCardSpec<Above64, Singleton> for ProductTable {}

// {Below64, Exact64} x {Below64, Exact64}
impl ProductRankSpec<Below64, Below64> for ProductTable {
    type Product = Above64;
    const LEFT_SINGLETON: bool = false;
    const RIGHT_SINGLETON: bool = false;
}
impl ProductCardSpec<Below64, Below64> for ProductTable {}

impl ProductRankSpec<Below64, Exact64> for ProductTable {
    type Product = Above64;
    const LEFT_SINGLETON: bool = false;
    const RIGHT_SINGLETON: bool = false;
}
impl ProductCardSpec<Below64, Exact64> for ProductTable {}

impl ProductRankSpec<Exact64, Below64> for ProductTable {
    type Product = Above64;
    const LEFT_SINGLETON: bool = false;
    const RIGHT_SINGLETON: bool = false;
}
impl ProductCardSpec<Exact64, Below64> for ProductTable {}

impl ProductRankSpec<Exact64, Exact64> for ProductTable {
    type Product = FullU128;
    const LEFT_SINGLETON: bool = false;
    const RIGHT_SINGLETON: bool = false;
}
// Intentionally NO ProductCardSpec<Exact64, Exact64>: 2^64 * 2^64 = 2^128 > u128::MAX.

/// Discrete bounded domain whose values carry an exact 0-based ordinal rank
/// fitting in `0..=u128::MAX` (`[DOM-RANK]`).
///
/// `Ranked` deliberately has no blanket implementation so downstream carriers
/// (such as 128-bit ticks) can implement `Ranked` without `E0119` conflicts.
pub trait Ranked: DiscreteDomain + BoundedDomain {
    /// Coarse cardinality class governing product rank and cardinality bounds.
    type CardClass: CardClass;

    /// Number of values strictly below `self` (`rank(least()) == 0`,
    /// `rank(succ(v)) == rank(v) + 1`).
    fn rank(&self) -> u128;
}

/// [`Ranked`] domain whose full universe cardinality fits strictly within
/// `u128` (`<= u128::MAX`), unlocking infallible [`Interval::count`].
pub trait BoundedCardinality: Ranked {
    /// Total number of distinct values in the domain (`<= u128::MAX`).
    const CARDINALITY: u128;
}

// ----------------------------------------------------------------- affine

/// Ordered domain equipped with a non-negative metric delta and an additive,
/// monotone cut-space measure (`[DOM-STEP]` / temporal metric contract).
///
/// Separating `point_delta` (distance between two points, used by hull extent
/// and nearest-neighbor queries) from `cut_measure` (additive span of a
/// canonical interval `[lo, hi)`) guarantees that `measure([09:00, 09:30))`
/// equals `Some(1800s)` and `measure([0u32, 10])` equals `Some(11)` while
/// never wrapping on overflow.
pub trait AffineDomain: OrderedDomain {
    /// Non-negative measure type (for example `u128` or `core::time::Duration`).
    type Delta: Copy + Ord + Debug;

    /// Additive identity for [`Self::Delta`].
    fn zero_delta() -> Self::Delta;

    /// Exact distance from `lo` to `hi` (`lo <= hi`), or `None` if `lo > hi`
    /// or the distance exceeds the representable range of [`Self::Delta`].
    fn point_delta(lo: &Self, hi: &Self) -> Option<Self::Delta>;

    /// Exact additive monotone measure of the canonical cut interval `[lo, hi)`,
    /// returning `Some(zero_delta())` when `lo >= hi`, `Some(Delta::MAX)` at
    /// the inclusive limit, and `None` strictly above the limit.
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<Self::Delta>;
}

// ------------------------------------------------------- derived extension

/// Derived convenience methods blanket-implemented for every [`OrderedDomain`].
pub trait OrderedDomainExt: OrderedDomain {
    /// `true` when cuts use zero side bits (`Discrete` or `Covered`).
    const ZERO_SIDE_BITS: bool = !<Self::Density as Density>::USES_SIDE_BITS;

    /// The domain's least cut: `Cut::Below(least)` if lower-bounded, else `Cut::Bottom`.
    #[inline]
    fn min_cut() -> Cut<Self> {
        <Self::Lower as LowerEnd<Self>>::least().map_or(Cut::Bottom, Cut::Below)
    }

    /// The domain's greatest cut: `Cut::Above(greatest)` if upper-bounded, else `Cut::Top`.
    #[inline]
    fn max_cut() -> Cut<Self> {
        <Self::Upper as UpperEnd<Self>>::greatest().map_or(Cut::Top, Cut::Above)
    }

    /// The interval of all values of the domain.
    #[inline]
    fn all() -> Interval<Self> {
        Interval::all()
    }

    /// The closed interval `[a, b]`.
    #[inline]
    fn closed(a: Self, b: Self) -> Interval<Self> {
        Interval::closed(a, b)
    }

    /// The half-open interval `[a, b)`.
    #[inline]
    fn closed_open(a: Self, b: Self) -> Interval<Self> {
        Interval::closed_open(a, b)
    }

    /// The open interval `(a, b)`.
    #[inline]
    fn open(a: Self, b: Self) -> Interval<Self> {
        Interval::open(a, b)
    }

    /// The half-open interval `(a, b]`.
    #[inline]
    fn open_closed(a: Self, b: Self) -> Interval<Self> {
        Interval::open_closed(a, b)
    }

    /// The lower-bounded ray `[a, +inf)`.
    #[inline]
    fn at_least(a: Self) -> Interval<Self> {
        Interval::at_least(a)
    }

    /// The open lower-bounded ray `(a, +inf)`.
    #[inline]
    fn greater_than(a: Self) -> Interval<Self> {
        Interval::greater_than(a)
    }

    /// The upper-bounded ray `(-inf, b]`.
    #[inline]
    fn at_most(b: Self) -> Interval<Self> {
        Interval::at_most(b)
    }

    /// The open upper-bounded ray `(-inf, b)`.
    #[inline]
    fn less_than(b: Self) -> Interval<Self> {
        Interval::less_than(b)
    }

    /// The singleton interval `[v, v]`.
    #[inline]
    fn singleton(v: Self) -> Interval<Self> {
        Interval::singleton(v)
    }

    /// Converts any standard range (`a..b`, `a..=b`, `..`, `(Bound, Bound)`).
    #[inline]
    fn from_bounds<R: RangeBounds<Self>>(range: R) -> Interval<Self> {
        Interval::from_bounds(range)
    }
}

impl<V: OrderedDomain> OrderedDomainExt for V {}

// ------------------------------------------------ cyclic, finite, poset

/// Bounded ordered domain whose order wraps around from `greatest()` to
/// `least()` (`[DOM-CYCLE]`).
pub trait CyclicDomain: BoundedDomain {
    /// `[a, b]` going forward around the cycle; wraps when `a > b`.
    #[inline]
    fn wrap_closed(a: Self, b: Self) -> [Interval<Self>; 2] {
        if a <= b {
            [Interval::closed(a, b), Interval::empty()]
        } else {
            [Interval::at_least(a), Interval::at_most(b)]
        }
    }

    /// `[a, b)` going forward around the cycle; empty when `a == b`; wraps when `a > b`.
    #[inline]
    fn wrap_closed_open(a: Self, b: Self) -> [Interval<Self>; 2] {
        if a <= b {
            [Interval::closed_open(a, b), Interval::empty()]
        } else {
            [Interval::at_least(a), Interval::less_than(b)]
        }
    }

    /// Next value around the cycle; wraps from `greatest()` to `least()`.
    #[inline]
    #[must_use]
    fn wrapping_succ(self) -> Self
    where
        Self: DiscreteDomain,
    {
        self.succ().unwrap_or_else(Self::least)
    }

    /// Previous value around the cycle; wraps from `least()` to `greatest()`.
    #[inline]
    #[must_use]
    fn wrapping_pred(self) -> Self
    where
        Self: DiscreteDomain,
    {
        self.pred().unwrap_or_else(Self::greatest)
    }
}

/// Finite universe equipped with a dense 0-based bijection onto
/// `0..CARDINALITY` (`[DOM-FINITE]`). Permits `CARDINALITY == 0`.
pub trait FiniteDomain: Domain {
    /// Total number of values in the universe.
    const CARDINALITY: usize;

    /// Position of `self` in `0..CARDINALITY`.
    fn index(&self) -> usize;

    /// Value at index `i`, or `None` iff `i >= CARDINALITY`.
    fn from_index(i: usize) -> Option<Self>;
}

/// Hierarchical prefix value naming one contiguous interval of an ordered key
/// domain.
pub trait PrefixDomain: Domain {
    /// Underlying ordered key domain.
    type Key: OrderedDomain;

    /// Interval of keys matching this prefix.
    fn to_interval(&self) -> Interval<Self::Key>;
}

/// Semantic partial order (`[DOM-POSET]`), independent of storage `Ord`.
pub trait Poset: Domain {
    /// `true` iff `self <= other` in the semantic partial order.
    fn leq(&self, other: &Self) -> bool;
}

/// Lattice: every pair has a unique join (LUB) and meet (GLB) (`[DOM-LATTICE]`).
pub trait Lattice: Poset {
    /// Least upper bound of `self` and `other`.
    #[must_use]
    fn join(&self, other: &Self) -> Self;

    /// Greatest lower bound of `self` and `other`.
    #[must_use]
    fn meet(&self, other: &Self) -> Self;
}

/// Bounded lattice with a unique bottom and top element (`[DOM-LATTICE]`).
pub trait BoundedLattice: Lattice {
    /// Least element of the lattice.
    fn bottom() -> Self;

    /// Greatest element of the lattice.
    fn top() -> Self;
}
