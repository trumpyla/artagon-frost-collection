//! Separated-bound lexicographic products [`Lex<(A, B)>`] and bare componentwise
//! tuple domains `(A, B)`.
//!
//! Bare tuples `(A, B)` intentionally do **not** implement [`OrderedDomain`] so
//! callers cannot accidentally form 1-dimensional stripes when a 2-dimensional
//! [`ProductRegion`](crate::ProductRegion) is meant. Opt into lexicographic
//! order explicitly with [`Lex<(A, B)>`].

use crate::query::DomainQuery;
use crate::traits::{
    BoundedCardinality, BoundedDomain, BoundedLattice, Discrete, DiscreteDomain, Domain,
    FiniteDomain, Greatest, Lattice, Least, LowerBounded, OrderedDomain, Poset, ProductCardSpec,
    ProductRankSpec, ProductTable, Ranked, UpperBounded, WordCodec,
};
use core::cmp::Ordering;

// ------------------------------------------------------------ bare tuples

impl<A: Domain, B: Domain> Domain for (A, B) {}

impl<A: Poset, B: Poset> Poset for (A, B) {
    #[inline]
    fn leq(&self, other: &Self) -> bool {
        self.0.leq(&other.0) && self.1.leq(&other.1)
    }
}

impl<A: Lattice, B: Lattice> Lattice for (A, B) {
    #[inline]
    fn join(&self, other: &Self) -> Self {
        (self.0.join(&other.0), self.1.join(&other.1))
    }

    #[inline]
    fn meet(&self, other: &Self) -> Self {
        (self.0.meet(&other.0), self.1.meet(&other.1))
    }
}

impl<A: BoundedLattice, B: BoundedLattice> BoundedLattice for (A, B) {
    #[inline]
    fn bottom() -> Self {
        (A::bottom(), B::bottom())
    }

    #[inline]
    fn top() -> Self {
        (A::top(), B::top())
    }
}

impl<A: FiniteDomain, B: FiniteDomain> FiniteDomain for (A, B) {
    const CARDINALITY: usize = match A::CARDINALITY.checked_mul(B::CARDINALITY) {
        Some(n) => n,
        None => panic!("FiniteDomain product cardinality overflows usize"),
    };

    #[inline]
    fn index(&self) -> usize {
        self.0.index() * B::CARDINALITY + self.1.index()
    }

    #[inline]
    fn from_index(i: usize) -> Option<Self> {
        if i >= Self::CARDINALITY || B::CARDINALITY == 0 {
            return None;
        }
        Some((
            A::from_index(i / B::CARDINALITY)?,
            B::from_index(i % B::CARDINALITY)?,
        ))
    }
}

// -------------------------------------------------------------- Lex<(A, B)>

/// Explicit lexicographic wrapper for ordered discrete bounded products.
///
/// Trait bounds are separated cleanly:
/// - [`OrderedDomain`], [`CoveredDomain`](crate::CoveredDomain),
///   [`DiscreteDomain`], [`LowerBounded`], and [`UpperBounded`] require only
///   `A: DiscreteDomain + BoundedDomain, B: DiscreteDomain + BoundedDomain`
///   (supporting order-only components without [`WordCodec`]).
/// - [`WordCodec`] requires only `A: WordCodec, B: WordCodec` (`Word = (A::Word, B::Word)`).
/// - [`Ranked`] uses the stable 5-class [`CardClass`](crate::CardClass) table
///   [`ProductRankSpec`], admitting products whose class guarantees ranks fit
///   in `u128::MAX` (including `Lex<((), u128)>`, `Lex<(u128, ())>`, and
///   `Lex<(u64, u64)>`) while rejecting `Lex<(NonZeroU128, NonZeroU128)>` and
///   `Lex<(u128, u128)>`. Because the 5-class table is intentionally
///   conservative on stable Rust without `generic_const_exprs`
///   (`Below64 x Below64 -> Above64`), nested products such as
///   `Lex<(Lex<(u8, u8)>, u8)>` or mixed `Above64` products such as
///   `Lex<(bool, Duration)>` are also conservatively rejected rather than
///   risking overflow.
/// - [`BoundedCardinality`] uses [`ProductCardSpec`], admitting products whose
///   exact cardinality is guaranteed `<= u128::MAX` and rejecting
///   `Lex<(u64, u64)>`, `Lex<((), u128)>`, `Lex<(NonZeroU128, NonZeroU128)>`,
///   and `Lex<(u128, u128)>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Lex<T>(pub T);

impl<A: Domain, B: Domain> Domain for Lex<(A, B)> {}

impl<A, B> OrderedDomain for Lex<(A, B)>
where
    A: DiscreteDomain + BoundedDomain,
    B: DiscreteDomain + BoundedDomain,
{
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl<A, B> crate::CoveredDomain for Lex<(A, B)>
where
    A: DiscreteDomain + BoundedDomain,
    B: DiscreteDomain + BoundedDomain,
{
    #[inline]
    fn succ(&self) -> Option<Self> {
        match self.0.1.succ() {
            Some(next_b) => Some(Self((self.0.0.clone(), next_b))),
            None => self.0.0.succ().map(|next_a| Self((next_a, B::least()))),
        }
    }
}

impl<A, B> DiscreteDomain for Lex<(A, B)>
where
    A: DiscreteDomain + BoundedDomain,
    B: DiscreteDomain + BoundedDomain,
{
    #[inline]
    fn pred(&self) -> Option<Self> {
        match self.0.1.pred() {
            Some(prev_b) => Some(Self((self.0.0.clone(), prev_b))),
            None => self.0.0.pred().map(|prev_a| Self((prev_a, B::greatest()))),
        }
    }
}

impl<A, B> LowerBounded for Lex<(A, B)>
where
    A: DiscreteDomain + BoundedDomain,
    B: DiscreteDomain + BoundedDomain,
{
    #[inline]
    fn least() -> Self {
        Self((A::least(), B::least()))
    }

    #[inline]
    fn is_least(&self) -> bool {
        self.0.0.is_least() && self.0.1.is_least()
    }
}

impl<A, B> UpperBounded for Lex<(A, B)>
where
    A: DiscreteDomain + BoundedDomain,
    B: DiscreteDomain + BoundedDomain,
{
    #[inline]
    fn greatest() -> Self {
        Self((A::greatest(), B::greatest()))
    }

    #[inline]
    fn is_greatest(&self) -> bool {
        self.0.0.is_greatest() && self.0.1.is_greatest()
    }
}

impl<A: WordCodec, B: WordCodec> WordCodec for Lex<(A, B)> {
    type Word = (A::Word, B::Word);

    #[inline]
    fn encode(&self) -> Self::Word {
        (self.0.0.encode(), self.0.1.encode())
    }

    #[inline]
    fn decode(word: &Self::Word) -> Option<Self> {
        Some(Self((A::decode(&word.0)?, B::decode(&word.1)?)))
    }

    #[inline]
    fn into_word(self) -> Self::Word {
        (self.0.0.into_word(), self.0.1.into_word())
    }
}

impl<A, B> DomainQuery<Self> for Lex<(A, B)>
where
    A: DiscreteDomain + BoundedDomain + WordCodec,
    B: DiscreteDomain + BoundedDomain + WordCodec,
{
    #[inline]
    fn cmp_word(word: &Self::Word, query: &Self) -> Ordering {
        query
            .0
            .0
            .with_word(|wa| word.0.cmp(wa))
            .then_with(|| query.0.1.with_word(|wb| word.1.cmp(wb)))
    }

    #[inline]
    fn is_min_query(query: &Self) -> bool {
        query.is_least()
    }

    #[inline]
    fn is_max_query(query: &Self) -> bool {
        query.is_greatest()
    }

    #[inline]
    fn is_cover_word(word: &Self::Word, query: &Self) -> bool {
        crate::CoveredDomain::succ(query).is_some_and(|next| {
            next.0.0.with_word(|wa| word.0 == *wa) && next.0.1.with_word(|wb| word.1 == *wb)
        })
    }

    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        crate::CoveredDomain::succ(lo).as_ref() == Some(hi)
    }
}

impl<A, B> Ranked for Lex<(A, B)>
where
    A: Ranked,
    B: Ranked,
    ProductTable: ProductRankSpec<A::CardClass, B::CardClass>,
{
    type CardClass = <ProductTable as ProductRankSpec<A::CardClass, B::CardClass>>::Product;

    #[inline]
    fn rank(&self) -> u128 {
        if <ProductTable as ProductRankSpec<A::CardClass, B::CardClass>>::LEFT_SINGLETON {
            return self.0.1.rank();
        }
        if <ProductTable as ProductRankSpec<A::CardClass, B::CardClass>>::RIGHT_SINGLETON {
            return self.0.0.rank();
        }
        // Guaranteed by ProductRankSpec: both A and B are Below64 or Exact64,
        // so |B| <= 2^64 fits in u128 and a.rank() * |B| + b.rank() <= u128::MAX.
        // Checked arithmetic still guards against unlawful downstream CardClass claims.
        let b_card = B::greatest()
            .rank()
            .checked_add(1)
            .expect("ProductRankSpec guarantees |B| <= 2^64 when both factors are non-singleton");
        self.0
            .0
            .rank()
            .checked_mul(b_card)
            .and_then(|hi| hi.checked_add(self.0.1.rank()))
            .expect("ProductRankSpec guarantees lexicographic rank fits in u128")
    }
}

impl<A, B> BoundedCardinality for Lex<(A, B)>
where
    A: BoundedCardinality,
    B: BoundedCardinality,
    ProductTable: ProductCardSpec<A::CardClass, B::CardClass>,
{
    const CARDINALITY: u128 = A::CARDINALITY
        .checked_mul(B::CARDINALITY)
        .expect("ProductCardSpec guarantees lexicographic cardinality fits in u128");
}
