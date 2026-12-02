//! Built-in value domains for `core` primitives (`()`, `bool`, `u8..u128`,
//! `i8..i128`, `usize`/`isize` -> `u64`, `NonZeroU*`, `NonZeroI*`, `char`,
//! `Ipv4Addr`, `Ipv6Addr`, `Infallible`) and `alloc` covered domains
//! (`String`, `Vec<u8>`).

use crate::__private::{BoundedSpec, CoverSpec, False, True};
use crate::cut::Cut;
use crate::interval::Interval;
use crate::query::DomainQuery;
use crate::traits::{
    Above64, AffineDomain, Below64, BoundedCardinality, BoundedLattice, CoverPreserving,
    CoveredDomain, Discrete, DiscreteDomain, Domain, Exact64, FiniteDomain, FullU128, Greatest,
    Lattice, Least, LowerBounded, MachineWord, OrderedDomain, Poset, Ranked, Singleton,
    UpperBounded, WordCodec,
};
use core::cmp::Ordering;
use core::convert::Infallible;
use core::net::{Ipv4Addr, Ipv6Addr};
use core::num::NonZero;

// Compile-time guarantee that usize/isize fit losslessly in u64.
const _: () = assert!(
    usize::BITS <= 64 && isize::BITS <= 64,
    "frost-domain requires target pointer width <= 64 bits for deterministic u64 word codecs"
);

// ------------------------------------------------------------ unit & never

impl Domain for Infallible {}
impl FiniteDomain for Infallible {
    const CARDINALITY: usize = 0;
    #[inline]
    fn index(&self) -> usize {
        match *self {}
    }
    #[inline]
    fn from_index(_i: usize) -> Option<Self> {
        None
    }
}

impl Domain for () {}
impl WordCodec for () {
    crate::identity_encoding!();
}
impl OrderedDomain for () {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}
impl CoveredDomain for () {
    #[inline]
    fn succ(&self) -> Option<Self> {
        None
    }
}
impl DiscreteDomain for () {
    #[inline]
    fn pred(&self) -> Option<Self> {
        None
    }
}
impl LowerBounded for () {
    #[inline]
    fn least() -> Self {}
}
impl UpperBounded for () {
    #[inline]
    fn greatest() -> Self {}
}
impl Ranked for () {
    type CardClass = Singleton;
    #[inline]
    fn rank(&self) -> u128 {
        0
    }
}
impl BoundedCardinality for () {
    const CARDINALITY: u128 = 1;
}
impl CoverSpec for () {
    type Tag = False;
}
impl BoundedSpec for () {
    type FitsU128 = True;
    const CARDINALITY: u128 = 1;
}
impl DomainQuery<()> for () {
    #[inline]
    fn cmp_word(_word: &(), _query: &()) -> Ordering {
        Ordering::Equal
    }
    #[inline]
    fn is_min_query(_query: &()) -> bool {
        true
    }
    #[inline]
    fn is_max_query(_query: &()) -> bool {
        true
    }
    #[inline]
    fn is_cover_word(_word: &(), _query: &()) -> bool {
        false
    }
    #[inline]
    fn is_cover_query(_lo: &(), _hi: &()) -> bool {
        false
    }
}
impl FiniteDomain for () {
    const CARDINALITY: usize = 1;
    #[inline]
    fn index(&self) -> usize {
        0
    }
    #[inline]
    fn from_index(i: usize) -> Option<Self> {
        (i == 0).then_some(())
    }
}
impl Poset for () {
    #[inline]
    fn leq(&self, _other: &Self) -> bool {
        true
    }
}
impl Lattice for () {
    #[inline]
    fn join(&self, _other: &Self) -> Self {}
    #[inline]
    fn meet(&self, _other: &Self) -> Self {}
}
impl BoundedLattice for () {
    #[inline]
    fn bottom() -> Self {}
    #[inline]
    fn top() -> Self {}
}

// -------------------------------------------------------------------- bool

impl Domain for bool {}
impl WordCodec for bool {
    type Word = u32;
    #[inline]
    fn encode(&self) -> u32 {
        u32::from(*self)
    }
    #[inline]
    fn decode(word: &u32) -> Option<Self> {
        match *word {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl OrderedDomain for bool {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}
impl CoveredDomain for bool {
    #[inline]
    fn succ(&self) -> Option<Self> {
        (!*self).then_some(true)
    }
}
impl DiscreteDomain for bool {
    #[inline]
    fn pred(&self) -> Option<Self> {
        (*self).then_some(false)
    }
}
impl LowerBounded for bool {
    #[inline]
    fn least() -> Self {
        false
    }
}
impl UpperBounded for bool {
    #[inline]
    fn greatest() -> Self {
        true
    }
}
impl CoverPreserving for bool {}
impl Ranked for bool {
    type CardClass = Below64;
    #[inline]
    fn rank(&self) -> u128 {
        u128::from(*self)
    }
}
impl BoundedCardinality for bool {
    const CARDINALITY: u128 = 2;
}
impl CoverSpec for bool {
    type Tag = True;
}
impl BoundedSpec for bool {
    type FitsU128 = True;
    const CARDINALITY: u128 = 2;
}
impl DomainQuery<Self> for bool {
    #[inline]
    fn cmp_word(word: &u32, query: &Self) -> Ordering {
        word.cmp(&query.encode())
    }
    #[inline]
    fn is_min_query(query: &Self) -> bool {
        !*query
    }
    #[inline]
    fn is_max_query(query: &Self) -> bool {
        *query
    }
    #[inline]
    fn is_cover_word(word: &u32, query: &Self) -> bool {
        !*query && *word == 1
    }
    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        !*lo && *hi
    }
}
impl AffineDomain for bool {
    type Delta = u128;
    #[inline]
    fn zero_delta() -> u128 {
        0
    }
    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<u128> {
        (lo <= hi).then(|| hi.rank() - lo.rank())
    }
    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<u128> {
        Interval::new(*lo, *hi).checked_count()
    }
}
impl FiniteDomain for bool {
    const CARDINALITY: usize = 2;
    #[inline]
    fn index(&self) -> usize {
        usize::from(*self)
    }
    #[inline]
    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl Poset for bool {
    #[inline]
    fn leq(&self, other: &Self) -> bool {
        !*self || *other
    }
}
impl Lattice for bool {
    #[inline]
    fn join(&self, other: &Self) -> Self {
        *self || *other
    }
    #[inline]
    fn meet(&self, other: &Self) -> Self {
        *self && *other
    }
}
impl BoundedLattice for bool {
    #[inline]
    fn bottom() -> Self {
        false
    }
    #[inline]
    fn top() -> Self {
        true
    }
}

// -------------------------------------------------------- primitive ints

macro_rules! impl_discrete_affine_u128 {
    ($t:ty) => {
        impl AffineDomain for $t {
            type Delta = u128;
            #[inline]
            fn zero_delta() -> u128 {
                0
            }
            #[inline]
            fn point_delta(lo: &Self, hi: &Self) -> Option<u128> {
                (lo <= hi).then(|| hi.rank() - lo.rank())
            }
            #[inline]
            fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<u128> {
                Interval::new(*lo, *hi).checked_count()
            }
        }
    };
}

macro_rules! impl_cover_preserving_query {
    ($t:ty, $w:ty) => {
        impl DomainQuery<Self> for $t {
            #[inline]
            fn cmp_word(word: &$w, query: &Self) -> Ordering {
                word.cmp(&query.encode())
            }
            #[inline]
            fn is_min_query(query: &Self) -> bool {
                *query == Self::MIN
            }
            #[inline]
            fn is_max_query(query: &Self) -> bool {
                *query == Self::MAX
            }
            #[inline]
            fn is_cover_word(word: &$w, query: &Self) -> bool {
                *query < Self::MAX && query.encode().checked_add_one() == Some(*word)
            }
            #[inline]
            fn is_cover_query(lo: &Self, hi: &Self) -> bool {
                lo.succ() == Some(*hi)
            }
        }
    };
}

macro_rules! impl_bounded_int_domain {
    (
        $t:ty => $w:ty,
        class = $class:ty,
        card = $card:expr,
        encode = |$e:ident| $encode:expr,
        decode = |$d:ident| $decode:expr
    ) => {
        impl Domain for $t {}
        impl WordCodec for $t {
            type Word = $w;
            #[inline]
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_wrap,
                clippy::cast_lossless
            )]
            fn encode(&self) -> $w {
                let $e = *self;
                $encode
            }
            #[inline]
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_wrap,
                clippy::cast_possible_truncation
            )]
            fn decode(word: &$w) -> Option<Self> {
                let $d = *word;
                $decode
            }
        }
        impl OrderedDomain for $t {
            type Density = Discrete;
            type Lower = Least;
            type Upper = Greatest;
        }
        impl CoveredDomain for $t {
            #[inline]
            fn succ(&self) -> Option<Self> {
                self.checked_add(1)
            }
        }
        impl DiscreteDomain for $t {
            #[inline]
            fn pred(&self) -> Option<Self> {
                self.checked_sub(1)
            }
        }
        impl LowerBounded for $t {
            #[inline]
            fn least() -> Self {
                Self::MIN
            }
        }
        impl UpperBounded for $t {
            #[inline]
            fn greatest() -> Self {
                Self::MAX
            }
        }
        impl CoverPreserving for $t {}
        impl Ranked for $t {
            type CardClass = $class;
            #[inline]
            #[allow(clippy::cast_lossless)]
            fn rank(&self) -> u128 {
                self.abs_diff(Self::MIN) as u128
            }
        }
        impl BoundedCardinality for $t {
            const CARDINALITY: u128 = $card;
        }
        impl CoverSpec for $t {
            type Tag = True;
        }
        impl BoundedSpec for $t {
            type FitsU128 = True;
            const CARDINALITY: u128 = $card;
        }
        impl_cover_preserving_query!($t, $w);
        impl_discrete_affine_u128!($t);
    };
}

impl_bounded_int_domain!(
    u8 => u32,
    class = Below64,
    card = 1u128 << 8,
    encode = |v| u32::from(v),
    decode = |w| u8::try_from(w).ok()
);
impl_bounded_int_domain!(
    u16 => u32,
    class = Below64,
    card = 1u128 << 16,
    encode = |v| u32::from(v),
    decode = |w| u16::try_from(w).ok()
);
impl_bounded_int_domain!(
    u32 => u32,
    class = Below64,
    card = 1u128 << 32,
    encode = |v| v,
    decode = |w| Some(w)
);
impl_bounded_int_domain!(
    u64 => u64,
    class = Exact64,
    card = 1u128 << 64,
    encode = |v| v,
    decode = |w| Some(w)
);
impl_bounded_int_domain!(
    i8 => u32,
    class = Below64,
    card = 1u128 << 8,
    encode = |v| u32::from((v as u8) ^ 0x80),
    decode = |w| u8::try_from(w).ok().map(|n| (n ^ 0x80) as i8)
);
impl_bounded_int_domain!(
    i16 => u32,
    class = Below64,
    card = 1u128 << 16,
    encode = |v| u32::from((v as u16) ^ 0x8000),
    decode = |w| u16::try_from(w).ok().map(|n| (n ^ 0x8000) as i16)
);
impl_bounded_int_domain!(
    i32 => u32,
    class = Below64,
    card = 1u128 << 32,
    encode = |v| (v as u32) ^ (1u32 << 31),
    decode = |w| Some((w ^ (1u32 << 31)) as i32)
);
impl_bounded_int_domain!(
    i64 => u64,
    class = Exact64,
    card = 1u128 << 64,
    encode = |v| (v as u64) ^ (1u64 << 63),
    decode = |w| Some((w ^ (1u64 << 63)) as i64)
);

// `usize` and `isize` deterministically map to `Word = u64` across all target
// pointer widths (16/32/64-bit) with target-portable `Exact64` CardClass.
impl_bounded_int_domain!(
    usize => u64,
    class = Exact64,
    card = (usize::MAX as u128) + 1,
    encode = |v| v as u64,
    decode = |w| usize::try_from(w).ok()
);
impl_bounded_int_domain!(
    isize => u64,
    class = Exact64,
    card = (usize::MAX as u128) + 1,
    encode = |v| (v as i64 as u64) ^ (1u64 << 63),
    decode = |w| isize::try_from((w ^ (1u64 << 63)) as i64).ok()
);

// 128-bit integers: `Ranked` with `CardClass = FullU128`, intentionally NOT `BoundedCardinality`.
macro_rules! impl_full_u128_int_domain {
    (
        $t:ty,
        encode = |$e:ident| $encode:expr,
        decode = |$d:ident| $decode:expr
    ) => {
        impl Domain for $t {}
        impl WordCodec for $t {
            type Word = u128;
            #[inline]
            #[allow(clippy::cast_sign_loss)]
            fn encode(&self) -> u128 {
                let $e = *self;
                $encode
            }
            #[inline]
            #[allow(clippy::cast_possible_wrap)]
            fn decode(word: &u128) -> Option<Self> {
                let $d = *word;
                $decode
            }
        }
        impl OrderedDomain for $t {
            type Density = Discrete;
            type Lower = Least;
            type Upper = Greatest;
        }
        impl CoveredDomain for $t {
            #[inline]
            fn succ(&self) -> Option<Self> {
                self.checked_add(1)
            }
        }
        impl DiscreteDomain for $t {
            #[inline]
            fn pred(&self) -> Option<Self> {
                self.checked_sub(1)
            }
        }
        impl LowerBounded for $t {
            #[inline]
            fn least() -> Self {
                Self::MIN
            }
        }
        impl UpperBounded for $t {
            #[inline]
            fn greatest() -> Self {
                Self::MAX
            }
        }
        impl CoverPreserving for $t {}
        impl Ranked for $t {
            type CardClass = FullU128;
            #[inline]
            fn rank(&self) -> u128 {
                self.encode()
            }
        }
        impl CoverSpec for $t {
            type Tag = True;
        }
        impl BoundedSpec for $t {
            type FitsU128 = False;
            const CARDINALITY: u128 = 0;
        }
        impl_cover_preserving_query!($t, u128);
        impl_discrete_affine_u128!($t);
    };
}

impl_full_u128_int_domain!(u128, encode = |v| v, decode = |w| Some(w));
impl_full_u128_int_domain!(
    i128,
    encode = |v| (v as u128) ^ (1u128 << 127),
    decode = |w| Some((w ^ (1u128 << 127)) as i128)
);

// ---------------------------------------------------- NonZero unsigned

macro_rules! impl_nonzero_unsigned {
    ($($p:ty => $w:ty, class = $class:ty, card = $card:expr);* $(;)?) => {$(
        impl Domain for NonZero<$p> {}
        impl WordCodec for NonZero<$p> {
            type Word = $w;
            #[inline]
            #[allow(clippy::cast_lossless)]
            fn encode(&self) -> $w {
                self.get() as $w
            }
            #[inline]
            fn decode(word: &$w) -> Option<Self> {
                <$p>::try_from(*word).ok().and_then(NonZero::new)
            }
        }
        impl OrderedDomain for NonZero<$p> {
            type Density = Discrete;
            type Lower = Least;
            type Upper = Greatest;
        }
        impl CoveredDomain for NonZero<$p> {
            #[inline]
            fn succ(&self) -> Option<Self> {
                self.checked_add(1)
            }
        }
        impl DiscreteDomain for NonZero<$p> {
            #[inline]
            fn pred(&self) -> Option<Self> {
                NonZero::new(self.get() - 1)
            }
        }
        impl LowerBounded for NonZero<$p> {
            #[inline]
            fn least() -> Self {
                Self::MIN
            }
        }
        impl UpperBounded for NonZero<$p> {
            #[inline]
            fn greatest() -> Self {
                Self::MAX
            }
        }
        impl CoverPreserving for NonZero<$p> {}
        impl Ranked for NonZero<$p> {
            type CardClass = $class;
            #[inline]
            #[allow(clippy::cast_lossless)]
            fn rank(&self) -> u128 {
                (self.get() - 1) as u128
            }
        }
        impl BoundedCardinality for NonZero<$p> {
            const CARDINALITY: u128 = $card;
        }
        impl CoverSpec for NonZero<$p> {
            type Tag = True;
        }
        impl BoundedSpec for NonZero<$p> {
            type FitsU128 = True;
            const CARDINALITY: u128 = $card;
        }
        impl_cover_preserving_query!(NonZero<$p>, $w);
        impl_discrete_affine_u128!(NonZero<$p>);
    )*};
}

impl_nonzero_unsigned!(
    u8 => u32, class = Below64, card = u8::MAX as u128;
    u16 => u32, class = Below64, card = u16::MAX as u128;
    u32 => u32, class = Below64, card = u32::MAX as u128;
    u64 => u64, class = Below64, card = u64::MAX as u128;
    usize => u64, class = Below64, card = usize::MAX as u128;
    u128 => u128, class = Above64, card = u128::MAX;
);

// ------------------------------------------------------ NonZero signed

// NonZeroI* skips 0 in its word encoding: `!CoverPreserving` with explicit
// gap-aware `succ`/`pred`/`rank`/`is_cover_word`/`is_cover_query`.
macro_rules! impl_nonzero_signed {
    (
        $p:ty => $w:ty,
        class = $class:ty,
        card = $card:expr,
        encode = |$e:ident| $encode:expr,
        decode = |$d:ident| $decode:expr
    ) => {
        impl Domain for NonZero<$p> {}
        impl WordCodec for NonZero<$p> {
            type Word = $w;
            #[inline]
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_wrap,
                clippy::cast_lossless
            )]
            fn encode(&self) -> $w {
                let $e = self.get();
                $encode
            }
            #[inline]
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_wrap,
                clippy::cast_possible_truncation
            )]
            fn decode(word: &$w) -> Option<Self> {
                let $d = *word;
                let raw: $p = $decode?;
                NonZero::new(raw)
            }
        }
        impl OrderedDomain for NonZero<$p> {
            type Density = Discrete;
            type Lower = Least;
            type Upper = Greatest;
        }
        impl CoveredDomain for NonZero<$p> {
            #[inline]
            fn succ(&self) -> Option<Self> {
                let v = self.get();
                if v == -1 {
                    NonZero::new(1)
                } else {
                    v.checked_add(1).and_then(NonZero::new)
                }
            }
        }
        impl DiscreteDomain for NonZero<$p> {
            #[inline]
            fn pred(&self) -> Option<Self> {
                let v = self.get();
                if v == 1 {
                    NonZero::new(-1)
                } else {
                    v.checked_sub(1).and_then(NonZero::new)
                }
            }
        }
        impl LowerBounded for NonZero<$p> {
            #[inline]
            fn least() -> Self {
                Self::MIN
            }
        }
        impl UpperBounded for NonZero<$p> {
            #[inline]
            fn greatest() -> Self {
                Self::MAX
            }
        }
        impl Ranked for NonZero<$p> {
            type CardClass = $class;
            #[inline]
            #[allow(clippy::cast_lossless)]
            fn rank(&self) -> u128 {
                let dist = self.get().abs_diff(<$p>::MIN) as u128;
                if self.get() < 0 { dist } else { dist - 1 }
            }
        }
        impl BoundedCardinality for NonZero<$p> {
            const CARDINALITY: u128 = $card;
        }
        impl CoverSpec for NonZero<$p> {
            type Tag = False;
        }
        impl BoundedSpec for NonZero<$p> {
            type FitsU128 = True;
            const CARDINALITY: u128 = $card;
        }
        impl DomainQuery<Self> for NonZero<$p> {
            #[inline]
            fn cmp_word(word: &$w, query: &Self) -> Ordering {
                word.cmp(&query.encode())
            }
            #[inline]
            fn is_min_query(query: &Self) -> bool {
                *query == Self::MIN
            }
            #[inline]
            fn is_max_query(query: &Self) -> bool {
                *query == Self::MAX
            }
            #[inline]
            fn is_cover_word(word: &$w, query: &Self) -> bool {
                query.succ().is_some_and(|next| next.encode() == *word)
            }
            #[inline]
            fn is_cover_query(lo: &Self, hi: &Self) -> bool {
                lo.succ() == Some(*hi)
            }
        }
    };
}

impl_nonzero_signed!(
    i8 => u32,
    class = Below64,
    card = u8::MAX as u128,
    encode = |v| u32::from((v as u8) ^ 0x80),
    decode = |w| u8::try_from(w).ok().map(|n| (n ^ 0x80) as i8)
);
impl_nonzero_signed!(
    i16 => u32,
    class = Below64,
    card = u16::MAX as u128,
    encode = |v| u32::from((v as u16) ^ 0x8000),
    decode = |w| u16::try_from(w).ok().map(|n| (n ^ 0x8000) as i16)
);
impl_nonzero_signed!(
    i32 => u32,
    class = Below64,
    card = u32::MAX as u128,
    encode = |v| (v as u32) ^ (1u32 << 31),
    decode = |w| Some((w ^ (1u32 << 31)) as i32)
);
impl_nonzero_signed!(
    i64 => u64,
    class = Below64,
    card = u64::MAX as u128,
    encode = |v| (v as u64) ^ (1u64 << 63),
    decode = |w| Some((w ^ (1u64 << 63)) as i64)
);
impl_nonzero_signed!(
    isize => u64,
    class = Below64,
    card = usize::MAX as u128,
    encode = |v| (v as i64 as u64) ^ (1u64 << 63),
    decode = |w| isize::try_from((w ^ (1u64 << 63)) as i64).ok()
);
impl_nonzero_signed!(
    i128 => u128,
    class = Above64,
    card = u128::MAX,
    encode = |v| (v as u128) ^ (1u128 << 127),
    decode = |w| Some((w ^ (1u128 << 127)) as i128)
);

// -------------------------------------------------------------------- char

impl Domain for char {}
impl WordCodec for char {
    type Word = u32;
    #[inline]
    fn encode(&self) -> u32 {
        u32::from(*self)
    }
    #[inline]
    fn decode(word: &u32) -> Option<Self> {
        Self::from_u32(*word)
    }
}
impl OrderedDomain for char {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}
impl CoveredDomain for char {
    #[inline]
    fn succ(&self) -> Option<Self> {
        match *self {
            '\u{D7FF}' => Some('\u{E000}'),
            c => Self::from_u32(u32::from(c) + 1),
        }
    }
}
impl DiscreteDomain for char {
    #[inline]
    fn pred(&self) -> Option<Self> {
        match *self {
            '\u{E000}' => Some('\u{D7FF}'),
            c => u32::from(c).checked_sub(1).and_then(Self::from_u32),
        }
    }
}
impl LowerBounded for char {
    #[inline]
    fn least() -> Self {
        '\0'
    }
}
impl UpperBounded for char {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}
impl Ranked for char {
    type CardClass = Below64;
    #[inline]
    fn rank(&self) -> u128 {
        let c = u128::from(u32::from(*self));
        if c > 0xD7FF { c - 0x800 } else { c }
    }
}
impl BoundedCardinality for char {
    const CARDINALITY: u128 = 0x10_F800;
}
impl CoverSpec for char {
    type Tag = False;
}
impl BoundedSpec for char {
    type FitsU128 = True;
    const CARDINALITY: u128 = 0x10_F800;
}
impl DomainQuery<Self> for char {
    #[inline]
    fn cmp_word(word: &u32, query: &Self) -> Ordering {
        word.cmp(&query.encode())
    }
    #[inline]
    fn is_min_query(query: &Self) -> bool {
        *query == '\0'
    }
    #[inline]
    fn is_max_query(query: &Self) -> bool {
        *query == Self::MAX
    }
    #[inline]
    fn is_cover_word(word: &u32, query: &Self) -> bool {
        query.succ().is_some_and(|next| next.encode() == *word)
    }
    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

// ------------------------------------------------------ Ipv4Addr / Ipv6Addr

impl Domain for Ipv4Addr {}
impl WordCodec for Ipv4Addr {
    type Word = u32;
    #[inline]
    fn encode(&self) -> u32 {
        u32::from(*self)
    }
    #[inline]
    fn decode(word: &u32) -> Option<Self> {
        Some(Self::from(*word))
    }
}
impl OrderedDomain for Ipv4Addr {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}
impl CoveredDomain for Ipv4Addr {
    #[inline]
    fn succ(&self) -> Option<Self> {
        u32::from(*self).checked_add(1).map(Self::from)
    }
}
impl DiscreteDomain for Ipv4Addr {
    #[inline]
    fn pred(&self) -> Option<Self> {
        u32::from(*self).checked_sub(1).map(Self::from)
    }
}
impl LowerBounded for Ipv4Addr {
    #[inline]
    fn least() -> Self {
        Self::UNSPECIFIED
    }
}
impl UpperBounded for Ipv4Addr {
    #[inline]
    fn greatest() -> Self {
        Self::BROADCAST
    }
}
impl CoverPreserving for Ipv4Addr {}
impl Ranked for Ipv4Addr {
    type CardClass = Below64;
    #[inline]
    fn rank(&self) -> u128 {
        u128::from(u32::from(*self))
    }
}
impl BoundedCardinality for Ipv4Addr {
    const CARDINALITY: u128 = 1u128 << 32;
}
impl CoverSpec for Ipv4Addr {
    type Tag = True;
}
impl BoundedSpec for Ipv4Addr {
    type FitsU128 = True;
    const CARDINALITY: u128 = 1u128 << 32;
}
impl DomainQuery<Self> for Ipv4Addr {
    #[inline]
    fn cmp_word(word: &u32, query: &Self) -> Ordering {
        word.cmp(&query.encode())
    }
    #[inline]
    fn is_min_query(query: &Self) -> bool {
        *query == Self::UNSPECIFIED
    }
    #[inline]
    fn is_max_query(query: &Self) -> bool {
        *query == Self::BROADCAST
    }
    #[inline]
    fn is_cover_word(word: &u32, query: &Self) -> bool {
        query.encode().checked_add(1) == Some(*word)
    }
    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}
impl_discrete_affine_u128!(Ipv4Addr);

impl Domain for Ipv6Addr {}
impl WordCodec for Ipv6Addr {
    type Word = u128;
    #[inline]
    fn encode(&self) -> u128 {
        u128::from(*self)
    }
    #[inline]
    fn decode(word: &u128) -> Option<Self> {
        Some(Self::from(*word))
    }
}
impl OrderedDomain for Ipv6Addr {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}
impl CoveredDomain for Ipv6Addr {
    #[inline]
    fn succ(&self) -> Option<Self> {
        u128::from(*self).checked_add(1).map(Self::from)
    }
}
impl DiscreteDomain for Ipv6Addr {
    #[inline]
    fn pred(&self) -> Option<Self> {
        u128::from(*self).checked_sub(1).map(Self::from)
    }
}
impl LowerBounded for Ipv6Addr {
    #[inline]
    fn least() -> Self {
        Self::UNSPECIFIED
    }
}
impl UpperBounded for Ipv6Addr {
    #[inline]
    fn greatest() -> Self {
        Self::from(u128::MAX)
    }
}
impl CoverPreserving for Ipv6Addr {}
impl Ranked for Ipv6Addr {
    type CardClass = FullU128;
    #[inline]
    fn rank(&self) -> u128 {
        u128::from(*self)
    }
}
impl CoverSpec for Ipv6Addr {
    type Tag = True;
}
impl BoundedSpec for Ipv6Addr {
    type FitsU128 = False;
    const CARDINALITY: u128 = 0;
}
impl DomainQuery<Self> for Ipv6Addr {
    #[inline]
    fn cmp_word(word: &u128, query: &Self) -> Ordering {
        word.cmp(&query.encode())
    }
    #[inline]
    fn is_min_query(query: &Self) -> bool {
        *query == Self::UNSPECIFIED
    }
    #[inline]
    fn is_max_query(query: &Self) -> bool {
        u128::from(*query) == u128::MAX
    }
    #[inline]
    fn is_cover_word(word: &u128, query: &Self) -> bool {
        query.encode().checked_add(1) == Some(*word)
    }
    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}
impl_discrete_affine_u128!(Ipv6Addr);

// --------------------------------------------------- alloc: String, Vec<u8>

#[cfg(feature = "alloc")]
mod covered_alloc {
    use crate::query::DomainQuery;
    use crate::traits::{
        Covered, CoveredDomain, Domain, Least, LowerBounded, NoGreatest, OrderedDomain, WordCodec,
    };
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::cmp::Ordering;

    impl Domain for String {}

    impl WordCodec for String {
        crate::identity_encoding!();
    }

    impl OrderedDomain for String {
        type Density = Covered;
        type Lower = Least;
        type Upper = NoGreatest;
    }

    impl CoveredDomain for String {
        #[inline]
        fn succ(&self) -> Option<Self> {
            let mut out = Self::with_capacity(self.len() + 1);
            out.push_str(self);
            out.push('\0');
            Some(out)
        }
    }

    impl LowerBounded for String {
        #[inline]
        fn least() -> Self {
            Self::new()
        }

        #[inline]
        fn is_least(&self) -> bool {
            self.is_empty()
        }
    }

    impl DomainQuery<Self> for String {
        #[inline]
        fn cmp_word(word: &Self, query: &Self) -> Ordering {
            word.cmp(query)
        }
        #[inline]
        fn is_min_query(query: &Self) -> bool {
            query.is_empty()
        }
        #[inline]
        fn is_max_query(_query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_cover_word(word: &Self, query: &Self) -> bool {
            word.as_bytes().strip_prefix(query.as_bytes()) == Some(&[0])
        }
        #[inline]
        fn is_cover_query(lo: &Self, hi: &Self) -> bool {
            hi.as_bytes().strip_prefix(lo.as_bytes()) == Some(&[0])
        }
    }

    impl DomainQuery<str> for String {
        #[inline]
        fn cmp_word(word: &Self, query: &str) -> Ordering {
            word.as_str().cmp(query)
        }
        #[inline]
        fn is_min_query(query: &str) -> bool {
            query.is_empty()
        }
        #[inline]
        fn is_max_query(_query: &str) -> bool {
            false
        }
        #[inline]
        fn is_cover_word(word: &Self, query: &str) -> bool {
            word.as_bytes().strip_prefix(query.as_bytes()) == Some(&[0])
        }
        #[inline]
        fn is_cover_query(lo: &str, hi: &str) -> bool {
            hi.as_bytes().strip_prefix(lo.as_bytes()) == Some(&[0])
        }
    }

    impl Domain for Vec<u8> {}

    impl WordCodec for Vec<u8> {
        crate::identity_encoding!();
    }

    impl OrderedDomain for Vec<u8> {
        type Density = Covered;
        type Lower = Least;
        type Upper = NoGreatest;
    }

    impl CoveredDomain for Vec<u8> {
        #[inline]
        fn succ(&self) -> Option<Self> {
            let mut out = Self::with_capacity(self.len() + 1);
            out.extend_from_slice(self);
            out.push(0);
            Some(out)
        }
    }

    impl LowerBounded for Vec<u8> {
        #[inline]
        fn least() -> Self {
            Self::new()
        }

        #[inline]
        fn is_least(&self) -> bool {
            self.is_empty()
        }
    }

    impl DomainQuery<Self> for Vec<u8> {
        #[inline]
        fn cmp_word(word: &Self, query: &Self) -> Ordering {
            word.cmp(query)
        }
        #[inline]
        fn is_min_query(query: &Self) -> bool {
            query.is_empty()
        }
        #[inline]
        fn is_max_query(_query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_cover_word(word: &Self, query: &Self) -> bool {
            word.strip_prefix(query.as_slice()) == Some(&[0])
        }
        #[inline]
        fn is_cover_query(lo: &Self, hi: &Self) -> bool {
            hi.strip_prefix(lo.as_slice()) == Some(&[0])
        }
    }

    impl DomainQuery<[u8]> for Vec<u8> {
        #[inline]
        fn cmp_word(word: &Self, query: &[u8]) -> Ordering {
            word.as_slice().cmp(query)
        }
        #[inline]
        fn is_min_query(query: &[u8]) -> bool {
            query.is_empty()
        }
        #[inline]
        fn is_max_query(_query: &[u8]) -> bool {
            false
        }
        #[inline]
        fn is_cover_word(word: &Self, query: &[u8]) -> bool {
            word.strip_prefix(query) == Some(&[0])
        }
        #[inline]
        fn is_cover_query(lo: &[u8], hi: &[u8]) -> bool {
            hi.strip_prefix(lo) == Some(&[0])
        }
    }
}
