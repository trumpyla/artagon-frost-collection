//! Comprehensive `frost-domain` unit & algebraic contract tests covering
//! core carriers, `Cut::canonicalize`, `Interval`, Allen's 13 relations
//! (including independent 6-endpoint & 7-endpoint composition oracle + bit-flip
//! control), `NotNan` floats, `Lex` 5-class `CardClass`, `CyclicInterval`,
//! `LatticeInterval`, `FiniteSet`, `DownSet`/`UpSet`, `Scoped`, `QueryRange`,
//! `OrderedRange`, `Duration`, `EpochNanos`, and `Continuum` (`SystemTime`/`Instant`).

use core::any::TypeId;
use core::convert::Infallible;
use core::net::{Ipv4Addr, Ipv6Addr};
use core::num::{
    NonZeroI8, NonZeroI32, NonZeroI64, NonZeroI128, NonZeroU8, NonZeroU64, NonZeroU128,
};
use core::ops::Bound;
use core::time::Duration;
#[cfg(any(feature = "alloc", feature = "std"))]
use frost_domain::OrderedRange;
use frost_domain::{
    AffineDomain, BoundedCardinality, BoundedLattice, Continuum, Convex, CoverPreserving, Covered,
    CoveredDomain, Cut, CyclicDomain, CyclicInterval, Dense, DenseDomain, Discrete, DiscreteDomain,
    Domain, DomainQuery, EpochNanos, ExtensionalDomain, FiniteDomain, FiniteSet, Greatest, IntWord,
    Interval, Lattice, LatticeInterval, Least, Lex, LowerBounded, MAX_DURATION_NANOS, MachineWord,
    NanError, NoGreatest, NoLeast, NotNanF32, NotNanF64, OrderedDomain, OutOfUniverse, Pieces,
    Poset, ProductRegion, QueryRange, Ranked, Region, Relation, RelationSet, ScopeCarrier, ScopeId,
    ScopeMismatch, Scoped, UpperBounded, WordCodec, bounded_domain, by_bounds, by_endpoint_bounds,
    duration_from_u128_nanos, newtype_codec, newtype_domain,
};

#[test]
fn usize_isize_deterministically_encode_to_u64() {
    fn require_int_word<W: IntWord>() {}

    assert_eq!(
        TypeId::of::<<usize as WordCodec>::Word>(),
        TypeId::of::<u64>()
    );
    assert_eq!(
        TypeId::of::<<isize as WordCodec>::Word>(),
        TypeId::of::<u64>()
    );
    require_int_word::<<usize as WordCodec>::Word>();
    require_int_word::<<isize as WordCodec>::Word>();

    for v in [0usize, 1, 42, usize::MAX / 2, usize::MAX] {
        let w = v.encode();
        assert_eq!(usize::decode(&w), Some(v));
    }
    let isize_samples = [
        isize::MIN,
        isize::MIN + 1,
        -1,
        0,
        1,
        isize::MAX - 1,
        isize::MAX,
    ];
    for &a in &isize_samples {
        let wa = a.encode();
        assert_eq!(isize::decode(&wa), Some(a));
        for &b in &isize_samples {
            assert_eq!(a.cmp(&b), wa.cmp(&b.encode()));
        }
    }
    assert_eq!(isize::MIN.rank(), 0);
    assert_eq!(isize::MAX.rank() + 1, isize::CARDINALITY);
}

#[test]
fn core_primitive_codecs_ranks_and_affine_measures() {
    // bool
    assert_eq!(<bool as BoundedCardinality>::CARDINALITY, 2);
    assert_eq!(<bool as FiniteDomain>::CARDINALITY, 2);
    assert_eq!(false.encode(), 0u32);
    assert_eq!(true.encode(), 1u32);
    assert_eq!(bool::decode(&2), None);
    assert_eq!(Interval::<bool>::all().count(), 2);

    // unit ()
    assert_eq!(<() as BoundedCardinality>::CARDINALITY, 1);
    assert_eq!(Interval::<()>::all().count(), 1);
    assert_eq!(Interval::<()>::singleton(()), Interval::all());
    assert_eq!(Interval::<()>::empty().count(), 0);

    // signed & unsigned integers
    assert_eq!(i8::MIN.encode(), 0u32);
    assert_eq!(i8::MAX.encode(), 255u32);
    assert_eq!(i8::decode(&256), None);
    assert_eq!(Interval::closed(0u32, 10).measure(), Some(11));
    assert_eq!(Interval::closed_open(0u32, 10).measure(), Some(10));
    assert_eq!(u32::point_delta(&5, &10), Some(5));
    assert_eq!(u32::point_delta(&10, &5), None);

    // u128 / i128 / Ipv6Addr overflow handling
    assert_eq!(Interval::<u128>::all().checked_count(), None);
    assert_eq!(Interval::<u128>::all().measure(), None);
    assert_eq!(
        Interval::closed(1u128, u128::MAX).checked_count(),
        Some(u128::MAX)
    );
    assert_eq!(
        Interval::closed_open(0u128, u128::MAX).checked_count(),
        Some(u128::MAX)
    );
    assert_eq!(Interval::<i128>::all().checked_count(), None);
    assert_eq!(i128::MIN.rank(), 0);
    assert_eq!(i128::MAX.rank(), u128::MAX);
    assert_eq!(Interval::<Ipv6Addr>::all().checked_count(), None);
    assert_eq!(Interval::<Ipv4Addr>::all().count(), 1u128 << 32);

    // NonZero unsigned & signed (0 gap)
    assert_eq!(NonZeroU8::decode(&0), None);
    assert_eq!(NonZeroU8::decode(&1), NonZeroU8::new(1));
    assert_eq!(NonZeroU128::CARDINALITY, u128::MAX);
    assert_eq!(Interval::<NonZeroU128>::all().count(), u128::MAX);

    let neg1 = NonZeroI8::new(-1).unwrap();
    let pos1 = NonZeroI8::new(1).unwrap();
    assert_eq!(neg1.succ(), Some(pos1));
    assert_eq!(pos1.pred(), Some(neg1));
    assert_eq!(NonZeroI8::decode(&0x80), None);
    assert_eq!(neg1.rank(), 127);
    assert_eq!(pos1.rank(), 128);
    assert_eq!(NonZeroI8::MAX.rank(), 254);
    assert_eq!(NonZeroI8::CARDINALITY, 255);
    assert_eq!(Interval::open(neg1, pos1), Interval::empty());

    let neg1_128 = NonZeroI128::new(-1).unwrap();
    let pos1_128 = NonZeroI128::new(1).unwrap();
    assert_eq!(neg1_128.succ(), Some(pos1_128));
    assert_eq!(pos1_128.pred(), Some(neg1_128));
    assert_eq!(NonZeroI128::decode(&(1u128 << 127)), None);
    assert_eq!(NonZeroI128::MAX.rank(), u128::MAX - 1);
    assert_eq!(Interval::<NonZeroI128>::all().count(), u128::MAX);

    // NonZeroI32 & NonZeroI64 gap checks
    let n32 = NonZeroI32::new(-1).unwrap();
    let p32 = NonZeroI32::new(1).unwrap();
    assert_eq!(n32.succ(), Some(p32));
    assert_eq!(NonZeroI32::decode(&(1u32 << 31)), None);
    let n64 = NonZeroI64::new(-1).unwrap();
    let p64 = NonZeroI64::new(1).unwrap();
    assert_eq!(n64.succ(), Some(p64));
    assert_eq!(NonZeroI64::decode(&(1u64 << 63)), None);

    // char surrogate gap
    assert_eq!('\u{D7FF}'.succ(), Some('\u{E000}'));
    assert_eq!('\u{E000}'.pred(), Some('\u{D7FF}'));
    assert_eq!(char::decode(&0xD800), None);
    assert_eq!(char::decode(&0xDFFF), None);
    assert_eq!(Interval::open('\u{D7FF}', '\u{E000}'), Interval::empty());
    assert_eq!(Interval::<char>::all().count(), 0x10_F800);
    assert_eq!(char::MAX.rank() + 1, 0x10_F800);

    // MachineWord checks
    assert_eq!(u32::MAX_WORD.to_u128(), u128::from(u32::MAX));
    assert_eq!(u64::MAX_WORD.to_u128(), u128::from(u64::MAX));
    assert_eq!(u128::MAX_WORD.to_u128(), u128::MAX);
    assert_eq!(u32::MAX.checked_add_one(), None);
    assert_eq!(0u64.checked_sub_one(), None);
}

#[test]
fn cut_canonicalize_protects_unbounded_discrete_maximal_element() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct SubRange(u8);
    impl Domain for SubRange {}
    impl OrderedDomain for SubRange {
        type Density = Discrete;
        type Lower = Least;
        type Upper = NoGreatest;
    }
    impl CoveredDomain for SubRange {
        fn succ(&self) -> Option<Self> {
            (self.0 < 10).then_some(Self(self.0 + 1))
        }
    }
    impl DiscreteDomain for SubRange {
        fn pred(&self) -> Option<Self> {
            self.0.checked_sub(1).map(Self)
        }
    }
    impl LowerBounded for SubRange {
        fn least() -> Self {
            Self(0)
        }
    }

    assert_eq!(Cut::Below(SubRange(0)).canonicalize(), Cut::Bottom);
    assert_eq!(Cut::Above(SubRange(10)).canonicalize(), Cut::Top);
    assert_eq!(
        Cut::Above(SubRange(5)).canonicalize(),
        Cut::Below(SubRange(6))
    );

    let iv = Interval::closed(SubRange(0), SubRange(10));
    assert_eq!(iv, Interval::all());
    assert!(iv.contains(&SubRange(0)));
    assert!(iv.contains(&SubRange(10)));
    assert_eq!(iv.first(), Some(SubRange(0)));
    assert_eq!(iv.last(), None); // Upper = NoGreatest
}

fn classify_abstract((a0, a1): (u8, u8), (b0, b1): (u8, u8)) -> Relation {
    if a1 < b0 {
        Relation::Before
    } else if a1 == b0 {
        Relation::Meets
    } else if b1 < a0 {
        Relation::After
    } else if b1 == a0 {
        Relation::MetBy
    } else {
        match (a0.cmp(&b0), a1.cmp(&b1)) {
            (core::cmp::Ordering::Less, core::cmp::Ordering::Less) => Relation::Overlaps,
            (core::cmp::Ordering::Equal, core::cmp::Ordering::Less) => Relation::Starts,
            (core::cmp::Ordering::Greater, core::cmp::Ordering::Less) => Relation::During,
            (core::cmp::Ordering::Greater, core::cmp::Ordering::Equal) => Relation::Finishes,
            (core::cmp::Ordering::Equal, core::cmp::Ordering::Equal) => Relation::Equals,
            (core::cmp::Ordering::Less, core::cmp::Ordering::Equal) => Relation::FinishedBy,
            (core::cmp::Ordering::Less, core::cmp::Ordering::Greater) => Relation::Contains,
            (core::cmp::Ordering::Equal, core::cmp::Ordering::Greater) => Relation::StartedBy,
            (core::cmp::Ordering::Greater, core::cmp::Ordering::Greater) => Relation::OverlappedBy,
        }
    }
}

/// Normalizes six endpoint coordinates into their canonical weak order
/// (`0..k`, `k <= 6`) encoded as a base-6 integer in `0..46_656`.
fn normalize_six_endpoint_order(coords: [u8; 6]) -> usize {
    let mut sorted = coords;
    // Insertion sort on 6 elements (pure `core`, zero allocation).
    let mut i = 1;
    while i < 6 {
        let key = sorted[i];
        let mut j = i;
        while j > 0 && sorted[j - 1] > key {
            sorted[j] = sorted[j - 1];
            j -= 1;
        }
        sorted[j] = key;
        i += 1;
    }
    let mut unique = [0u8; 6];
    let mut unique_len = 0usize;
    for v in sorted {
        if unique_len == 0 || unique[unique_len - 1] != v {
            unique[unique_len] = v;
            unique_len += 1;
        }
    }
    let mut code = 0usize;
    for c in coords {
        let mut rank = 0usize;
        while unique[rank] != c {
            rank += 1;
        }
        code = code * 6 + rank;
    }
    code
}

struct AllenOracleReport {
    table: [[RelationSet; 13]; 13],
    placements: usize,
    normalized_weak_orders: usize,
}

fn build_allen_oracle_table(slots: u8) -> AllenOracleReport {
    let mut spans = [(0u8, 0u8); 28];
    let mut count = 0usize;
    for lo in 0..slots {
        for hi in (lo + 1)..slots {
            spans[count] = (lo, hi);
            count += 1;
        }
    }
    let mut table = [[RelationSet::EMPTY; 13]; 13];
    let mut placements = 0usize;
    // `6^6 = 46_656 = 729 * 64` bits cover every normalized 6-endpoint weak order.
    let mut seen_orders = [0u64; 729];
    for &first in &spans[..count] {
        for &second in &spans[..count] {
            let r1 = classify_abstract(first, second);
            for &third in &spans[..count] {
                placements += 1;
                let r2 = classify_abstract(second, third);
                let r3 = classify_abstract(first, third);
                table[r1 as usize][r2 as usize].insert(r3);
                let order_code = normalize_six_endpoint_order([
                    first.0, first.1, second.0, second.1, third.0, third.1,
                ]);
                seen_orders[order_code / 64] |= 1u64 << (order_code % 64);
            }
        }
    }
    let mut normalized_weak_orders = 0usize;
    for word in seen_orders {
        normalized_weak_orders += word.count_ones() as usize;
    }
    AllenOracleReport {
        table,
        placements,
        normalized_weak_orders,
    }
}

/// Independent set-theoretic carrier-membership oracle for Allen's 13 relations.
///
/// Classifies two intervals purely from boolean `Interval::contains` evaluations
/// over a sorted witness carrier `samples` containing every relevant endpoint and
/// strict inter-endpoint / out-of-range witnesses, without inspecting `Cut`s or
/// calling `Interval::relate`.
fn classify_by_carrier_membership<V: OrderedDomain>(
    lhs: &Interval<V>,
    rhs: &Interval<V>,
    samples: &[V],
) -> Option<Relation> {
    let span_indices = |iv: &Interval<V>| -> Option<(usize, usize)> {
        let mut first = None;
        let mut last = None;
        for (idx, point) in samples.iter().enumerate() {
            if iv.contains(point) {
                if first.is_none() {
                    first = Some(idx);
                }
                if let Some(prev) = last {
                    assert_eq!(
                        idx,
                        prev + 1,
                        "interval membership must be convex over witness carrier"
                    );
                }
                last = Some(idx);
            }
        }
        first.zip(last)
    };

    let (a_lo, a_hi) = span_indices(lhs)?;
    let (b_lo, b_hi) = span_indices(rhs)?;

    Some(if a_hi < b_lo {
        if a_hi + 1 == b_lo {
            Relation::Meets
        } else {
            Relation::Before
        }
    } else if b_hi < a_lo {
        if b_hi + 1 == a_lo {
            Relation::MetBy
        } else {
            Relation::After
        }
    } else {
        match (a_lo.cmp(&b_lo), a_hi.cmp(&b_hi)) {
            (core::cmp::Ordering::Less, core::cmp::Ordering::Less) => Relation::Overlaps,
            (core::cmp::Ordering::Equal, core::cmp::Ordering::Less) => Relation::Starts,
            (core::cmp::Ordering::Greater, core::cmp::Ordering::Less) => Relation::During,
            (core::cmp::Ordering::Greater, core::cmp::Ordering::Equal) => Relation::Finishes,
            (core::cmp::Ordering::Equal, core::cmp::Ordering::Equal) => Relation::Equals,
            (core::cmp::Ordering::Less, core::cmp::Ordering::Equal) => Relation::FinishedBy,
            (core::cmp::Ordering::Less, core::cmp::Ordering::Greater) => Relation::Contains,
            (core::cmp::Ordering::Equal, core::cmp::Ordering::Greater) => Relation::StartedBy,
            (core::cmp::Ordering::Greater, core::cmp::Ordering::Greater) => Relation::OverlappedBy,
        }
    })
}

#[test]
fn interval_ops_pieces_and_allen_13_relations_match_independent_oracle() {
    // 1. Default == empty & Pieces checks
    assert_eq!(Interval::<u8>::default(), Interval::empty());
    let iv_a = Interval::closed(1u8, 5);
    let iv_b = Interval::closed(3u8, 7);
    assert_eq!(iv_a.intersection(&iv_b), Interval::closed(3, 5));
    assert_eq!(iv_a.hull(&iv_b), Interval::closed(1, 7));
    assert_eq!(iv_a.gap(&iv_b), Interval::empty());
    assert_eq!(iv_a.difference(&iv_b), Pieces::One(Interval::closed(1, 2)));
    assert_eq!(
        iv_a.symmetric_difference(&iv_b),
        Pieces::Two(Interval::closed(1, 2), Interval::closed(6, 7))
    );
    let iv_c = Interval::closed(6u8, 9);
    assert!(iv_a.is_connected(&iv_c));
    assert_eq!(iv_a.union(&iv_c), Pieces::One(Interval::closed(1, 9)));
    assert_eq!(
        iv_a.symmetric_difference(&iv_c),
        Pieces::One(Interval::closed(1, 9))
    );

    let iv_d = Interval::closed(8u8, 10);
    assert_eq!(iv_a.gap(&iv_d), Interval::closed(6, 7));
    assert_eq!(iv_a.union(&iv_d), Pieces::Two(iv_a, iv_d));
    let mut rev_iter = iv_a.union(&iv_d).into_iter();
    assert_eq!(rev_iter.len(), 2);
    assert_eq!(rev_iter.next_back(), Some(iv_d));
    assert_eq!(rev_iter.next(), Some(iv_a));
    assert_eq!(rev_iter.next(), None);

    // 2. Carrier edge cases: empty, singleton Meets, Unbounded vs MIN/MAX
    assert_eq!(Interval::<u8>::empty().relate(&iv_a), None);
    assert_eq!(iv_a.relate(&Interval::empty()), None);
    assert_eq!(
        Interval::singleton(1u8).relate(&Interval::singleton(2u8)),
        Some(Relation::Meets)
    );
    assert_eq!(
        Interval::singleton(2u8).relate(&Interval::singleton(1u8)),
        Some(Relation::MetBy)
    );
    assert_eq!(
        Interval::from_bounds(..=5u8).relate(&Interval::from_bounds(0u8..=5u8)),
        Some(Relation::Equals)
    );
    assert_eq!(
        Interval::from_bounds(5u8..).relate(&Interval::from_bounds(5u8..=255u8)),
        Some(Relation::Equals)
    );

    // 3. Exhaustive discrete carrier check on 0..=5
    let mut intervals = [Interval::<u8>::empty(); 22];
    let mut idx = 0;
    intervals[idx] = Interval::empty();
    idx += 1;
    for lo in 0..=5u8 {
        for hi in lo..=5u8 {
            intervals[idx] = Interval::closed(lo, hi);
            idx += 1;
        }
    }
    assert_eq!(idx, 22);
    for lhs in intervals {
        for rhs in intervals {
            let rel = lhs.relate(&rhs);
            let rel_rev = rhs.relate(&lhs);
            match (rel, rel_rev) {
                (None, None) => assert!(lhs.is_empty() || rhs.is_empty()),
                (Some(r1), Some(r2)) => {
                    assert_eq!(r1.converse(), r2);
                    assert_eq!(r1.converse().converse(), r1);
                    assert_eq!(r1 == Relation::Equals, lhs == rhs);
                    assert_eq!(RelationSet::DISJOINT.contains(r1), lhs.is_disjoint(&rhs));
                    assert_eq!(RelationSet::INTERSECTS.contains(r1), lhs.intersects(&rhs));
                }
                _ => panic!("asymmetric relate"),
            }
        }
    }

    verify_allen_composition_against_oracles();
}

fn verify_allen_composition_against_oracles() {
    // Independent 6-endpoint abstract oracle across all 3,375 placements (15^3;
    // 409 distinct normalized weak orders) and 7-endpoint abstract oracle across
    // all 9,261 placements (21^3; same 409 distinct normalized weak orders).
    let oracle6 = build_allen_oracle_table(6);
    let oracle7 = build_allen_oracle_table(7);
    assert_eq!(oracle6.placements, 3_375);
    assert_eq!(oracle6.normalized_weak_orders, 409);
    assert_eq!(oracle7.placements, 9_261);
    assert_eq!(oracle7.normalized_weak_orders, 409);

    let mut nonempty_cells = 0usize;
    for r1 in Relation::ALL {
        for r2 in Relation::ALL {
            let actual = r1.compose(r2);
            let exp6 = oracle6.table[r1 as usize][r2 as usize];
            let exp7 = oracle7.table[r1 as usize][r2 as usize];
            assert_eq!(
                exp6, exp7,
                "6-slot and 7-slot models must agree on ({r1:?}, {r2:?})"
            );
            assert_eq!(
                actual, exp6,
                "Allen composition mismatch at ({r1:?}, {r2:?})"
            );
            assert_eq!(
                actual.converse(),
                r2.converse().compose(r1.converse()),
                "converse anti-homomorphism at ({r1:?}, {r2:?})"
            );
            if !actual.is_empty() {
                nonempty_cells += 1;
            }
        }
    }
    assert_eq!(nonempty_cells, 169);

    // Negative bit-flip control: flipping any bit in any cell fails oracle equality.
    let flipped = RelationSet::from_bits_truncate(
        Relation::Overlaps.compose(Relation::During).bits() ^ Relation::Before.bit(),
    );
    assert_ne!(
        flipped,
        oracle6.table[Relation::Overlaps as usize][Relation::During as usize]
    );

    // RelationSet bitset ops
    assert_eq!(!RelationSet::DISJOINT, RelationSet::INTERSECTS);
    assert_eq!(
        RelationSet::DISJOINT | RelationSet::INTERSECTS,
        RelationSet::ALL
    );
    assert_eq!(
        RelationSet::DISJOINT & RelationSet::INTERSECTS,
        RelationSet::EMPTY
    );
    assert_eq!(RelationSet::ALL.iter().count(), 13);
}

/// Finite half-integer witness encoding (`k / 2`) for an abstract unbounded
/// dense carrier (`Density = Dense`, `Lower = NoLeast`, `Upper = NoGreatest`).
///
/// Because the Rust test representation is discrete (`i32`), adjacent raw
/// coordinates such as `0` and `1` have no representable carrier value between
/// them even though `Dense` cut semantics treat `(DyadicRat(0), DyadicRat(1))`
/// as nonempty. Matrix tests therefore keep endpoint construction on even
/// coordinates ([`DyadicRat::endpoint`], `2 * whole`) strictly separated from
/// interior midpoint witnesses ([`DyadicRat::midpoint_after`], `2 * whole + 1`),
/// and [`check_dense_carrier_bound_matrix`] enforces that spacing invariant at
/// the matrix boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct DyadicRat(i32);

impl DyadicRat {
    /// Even coordinate `2 * whole` reserved for tested interval endpoints
    /// (and exterior whole-unit witnesses).
    const fn endpoint(whole: i32) -> Self {
        Self(whole.checked_mul(2).expect("DyadicRat endpoint overflow"))
    }

    /// Odd midpoint coordinate `2 * whole + 1` (`whole + 1/2`) reserved for
    /// strict interior witness sampling between adjacent whole endpoints.
    const fn midpoint_after(whole: i32) -> Self {
        let base = whole.checked_mul(2).expect("DyadicRat midpoint overflow");
        Self(base.checked_add(1).expect("DyadicRat midpoint overflow"))
    }
}

impl Domain for DyadicRat {}
impl OrderedDomain for DyadicRat {
    type Density = Dense;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl DenseDomain for DyadicRat {}

/// Finite half-integer witness encoding (`k / 2` for `k in 0..=6`) for an
/// abstract bounded dense carrier over `[0, 3]` (`Density = Dense`,
/// `Lower = Least`, `Upper = Greatest`).
///
/// Tested interval endpoints use even coordinates `{0, 2, 4, 6}` via
/// [`BoundedDyadic::endpoint`], while odd coordinates `{1, 3, 5}` via
/// [`BoundedDyadic::midpoint_after`] supply strict interior witnesses for open
/// intervals between adjacent endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct BoundedDyadic(u8);

impl BoundedDyadic {
    /// Even endpoint coordinate `2 * whole` in `{0, 2, 4, 6}` (`whole in 0..=3`).
    const fn endpoint(whole: u8) -> Self {
        assert!(whole <= 3, "BoundedDyadic endpoint out of [0, 3]");
        Self(whole * 2)
    }

    /// Odd interior midpoint coordinate `2 * whole + 1` in `{1, 3, 5}` (`whole in 0..3`).
    const fn midpoint_after(whole: u8) -> Self {
        assert!(whole < 3, "BoundedDyadic midpoint out of [0, 3)");
        Self(whole * 2 + 1)
    }
}

impl Domain for BoundedDyadic {}
impl OrderedDomain for BoundedDyadic {
    type Density = Dense;
    type Lower = Least;
    type Upper = Greatest;
}
impl DenseDomain for BoundedDyadic {}
impl LowerBounded for BoundedDyadic {
    fn least() -> Self {
        Self::endpoint(0)
    }
}
impl UpperBounded for BoundedDyadic {
    fn greatest() -> Self {
        Self::endpoint(3)
    }
}

trait DenseWitnessFixture:
    OrderedDomain<Density = Dense> + ExtensionalDomain + Copy + core::fmt::Debug
{
    fn raw_coord(self) -> i64;
}

impl DenseWitnessFixture for DyadicRat {
    fn raw_coord(self) -> i64 {
        i64::from(self.0)
    }
}

impl DenseWitnessFixture for BoundedDyadic {
    fn raw_coord(self) -> i64 {
        i64::from(self.0)
    }
}

fn validate_dense_witness_grid<V: DenseWitnessFixture>(
    endpoints: &[V],
    samples: &[V],
    least: Option<V>,
    greatest: Option<V>,
) -> Result<(), &'static str> {
    if endpoints.is_empty() {
        return Err("dense witness grid requires at least one endpoint");
    }
    for &ep in endpoints {
        if ep.raw_coord().rem_euclid(2) != 0 {
            return Err("dense endpoints must lie on the even witness sublattice");
        }
        if !samples.contains(&ep) {
            return Err("every dense endpoint must appear in the sample set");
        }
    }
    for pair in endpoints.windows(2) {
        if pair[0] >= pair[1] || pair[1].raw_coord() - pair[0].raw_coord() < 2 {
            return Err("dense endpoints must be strictly ascending with raw spacing >= 2");
        }
        if !samples.iter().any(|&s| pair[0] < s && s < pair[1]) {
            return Err("every adjacent dense endpoint pair requires a strict interior witness");
        }
    }
    if let Some(lo) = least {
        if endpoints.first() != Some(&lo) || samples.iter().any(|&s| s < lo) {
            return Err("bounded dense grid must start at Least with no lower samples");
        }
    } else {
        let first_ep = endpoints[0];
        if !samples.iter().any(|&s| s < first_ep) {
            return Err("unbounded dense grid requires an exterior witness below first endpoint");
        }
    }
    if let Some(hi) = greatest {
        if endpoints.last() != Some(&hi) || samples.iter().any(|&s| s > hi) {
            return Err("bounded dense grid must end at Greatest with no higher samples");
        }
    } else {
        let final_ep = *endpoints.last().expect("nonempty endpoints");
        if !samples.iter().any(|&s| s > final_ep) {
            return Err("unbounded dense grid requires an exterior witness above last endpoint");
        }
    }
    Ok(())
}

fn check_dense_carrier_bound_matrix<V: DenseWitnessFixture>(
    label: &str,
    endpoints: &[V],
    samples: &[V],
    least: Option<V>,
    greatest: Option<V>,
) -> RelationSet {
    if let Err(reason) = validate_dense_witness_grid(endpoints, samples, least, greatest) {
        panic!("{label}: invalid dense finite-witness grid: {reason}");
    }
    check_carrier_bound_matrix(label, endpoints, samples)
}

/// Truly unbounded discrete integer window (`NoLeast`, `NoGreatest`) whose `succ`
/// and `pred` stay defined strictly beyond the tested endpoint window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct UnboundedInt(i32);

impl Domain for UnboundedInt {}
impl OrderedDomain for UnboundedInt {
    type Density = Discrete;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl CoveredDomain for UnboundedInt {
    fn succ(&self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}
impl DiscreteDomain for UnboundedInt {
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(1).map(Self)
    }
}

/// Core-only `Covered` carrier (`Lower = Least`, `Upper = NoGreatest`, no `pred`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct CoveredNat(u16);

impl Domain for CoveredNat {}
impl OrderedDomain for CoveredNat {
    type Density = Covered;
    type Lower = Least;
    type Upper = NoGreatest;
}
impl CoveredDomain for CoveredNat {
    fn succ(&self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}
impl LowerBounded for CoveredNat {
    fn least() -> Self {
        Self(0)
    }
}

fn check_carrier_bound_matrix<V: OrderedDomain + ExtensionalDomain + Copy + core::fmt::Debug>(
    label: &str,
    endpoints: &[V],
    samples: &[V],
) -> RelationSet {
    let mut bounds = [Bound::Unbounded; 16];
    let mut nb = 0usize;
    bounds[nb] = Bound::Unbounded;
    nb += 1;
    for &ep in endpoints {
        bounds[nb] = Bound::Included(ep);
        nb += 1;
        bounds[nb] = Bound::Excluded(ep);
        nb += 1;
    }

    let mut intervals = [Interval::empty(); 128];
    let mut ni = 0usize;
    for &lo in &bounds[..nb] {
        for &hi in &bounds[..nb] {
            let iv = Interval::from_bounds((lo, hi));
            // Deduplicate canonical forms while keeping every distinct interval
            // including empty and unbounded combinations.
            if !intervals[..ni].contains(&iv) {
                intervals[ni] = iv;
                ni += 1;
            }
        }
    }

    let mut seen = RelationSet::EMPTY;
    for &lhs in &intervals[..ni] {
        for &rhs in &intervals[..ni] {
            let actual = lhs.relate(&rhs);
            let oracle = classify_by_carrier_membership(&lhs, &rhs, samples);
            assert_eq!(
                actual, oracle,
                "{label}: Interval::relate disagreed with carrier-membership oracle for lhs={lhs:?}, rhs={rhs:?}"
            );
            let actual_rev = rhs.relate(&lhs);
            assert_eq!(
                actual_rev,
                actual.map(Relation::converse),
                "{label}: converse mismatch for lhs={lhs:?}, rhs={rhs:?}"
            );
            if let Some(rel) = actual {
                seen.insert(rel);
                assert_eq!(rel == Relation::Equals, lhs == rhs, "{label}");
                assert_eq!(
                    RelationSet::DISJOINT.contains(rel),
                    lhs.is_disjoint(&rhs),
                    "{label}"
                );
                assert_eq!(
                    RelationSet::INTERSECTS.contains(rel),
                    lhs.intersects(&rhs),
                    "{label}"
                );
                assert_eq!(
                    lhs.is_connected(&rhs),
                    RelationSet::INTERSECTS.contains(rel)
                        || matches!(rel, Relation::Meets | Relation::MetBy),
                    "{label}"
                );
                assert_eq!(
                    lhs.is_subset(&rhs),
                    matches!(
                        rel,
                        Relation::Starts | Relation::During | Relation::Finishes | Relation::Equals
                    ),
                    "{label}"
                );
            } else {
                assert!(lhs.is_empty() || rhs.is_empty(), "{label}");
            }
        }
    }
    seen
}

#[test]
fn allen_carrier_membership_oracle_discrete_dense_and_unbounded() {
    // 1. Bounded discrete carrier (`0..=5`, Least + Greatest)
    bounded_domain!(SmallU8(u8) in 0..=5);
    let s = |v: u8| SmallU8::new(v).unwrap();
    let discrete_bounded_samples = [s(0), s(1), s(2), s(3), s(4), s(5)];
    let discrete_bounded_seen = check_carrier_bound_matrix(
        "discrete-bounded(0..=5)",
        &[s(0), s(2), s(5)],
        &discrete_bounded_samples,
    );
    assert_eq!(
        discrete_bounded_seen,
        RelationSet::ALL,
        "bounded discrete sweep must realize all 13 Allen relations"
    );

    // 2. Undeclared-extrema discrete carrier (`0..=10`, NoLeast + NoGreatest)
    let undeclared_samples = [
        UnboundedEndDiscrete(0),
        UnboundedEndDiscrete(1),
        UnboundedEndDiscrete(2),
        UnboundedEndDiscrete(3),
        UnboundedEndDiscrete(4),
        UnboundedEndDiscrete(5),
        UnboundedEndDiscrete(6),
        UnboundedEndDiscrete(7),
        UnboundedEndDiscrete(8),
        UnboundedEndDiscrete(9),
        UnboundedEndDiscrete(10),
    ];
    let undeclared_seen = check_carrier_bound_matrix(
        "discrete-undeclared-extrema(0..=10)",
        &[
            UnboundedEndDiscrete(0),
            UnboundedEndDiscrete(3),
            UnboundedEndDiscrete(6),
            UnboundedEndDiscrete(10),
        ],
        &undeclared_samples,
    );
    assert_eq!(undeclared_seen, RelationSet::ALL);

    // 3. Truly unbounded discrete carrier (`UnboundedInt`, NoLeast + NoGreatest)
    let unbounded_int_samples = [
        UnboundedInt(-1),
        UnboundedInt(0),
        UnboundedInt(1),
        UnboundedInt(2),
        UnboundedInt(3),
        UnboundedInt(4),
    ];
    let unbounded_int_seen = check_carrier_bound_matrix(
        "discrete-unbounded",
        &[UnboundedInt(0), UnboundedInt(1), UnboundedInt(3)],
        &unbounded_int_samples,
    );
    assert_eq!(unbounded_int_seen, RelationSet::ALL);

    verify_dense_carrier_bound_matrices();
}

fn verify_dense_carrier_bound_matrices() {
    // 4. Unbounded dense carrier (`DyadicRat`, Dense + NoLeast + NoGreatest):
    // even endpoints at whole units 0, 1, 2, 3 separated from odd half-integer
    // interior midpoint witnesses 1/2, 3/2, 5/2 and exterior witnesses -1, 4.
    let dense_unbounded_endpoints = [
        DyadicRat::endpoint(0),
        DyadicRat::endpoint(1),
        DyadicRat::endpoint(2),
        DyadicRat::endpoint(3),
    ];
    let dense_unbounded_samples = [
        DyadicRat::endpoint(-1),
        DyadicRat::endpoint(0),
        DyadicRat::midpoint_after(0),
        DyadicRat::endpoint(1),
        DyadicRat::midpoint_after(1),
        DyadicRat::endpoint(2),
        DyadicRat::midpoint_after(2),
        DyadicRat::endpoint(3),
        DyadicRat::endpoint(4),
    ];
    // Guard verification: unspaced adjacent raw coordinates or missing interior
    // midpoints are rejected at the dense matrix boundary.
    assert!(
        validate_dense_witness_grid(
            &[DyadicRat::endpoint(0), DyadicRat::midpoint_after(0)],
            &dense_unbounded_samples,
            None,
            None,
        )
        .is_err(),
        "odd midpoint used as dense endpoint must fail spacing validation"
    );
    assert!(
        validate_dense_witness_grid(
            &dense_unbounded_endpoints,
            &[
                DyadicRat::endpoint(-1),
                DyadicRat::endpoint(0),
                DyadicRat::endpoint(1),
                DyadicRat::endpoint(2),
                DyadicRat::endpoint(3),
                DyadicRat::endpoint(4),
            ],
            None,
            None,
        )
        .is_err(),
        "missing interior midpoint witnesses must fail spacing validation"
    );
    let dense_unbounded_seen = check_dense_carrier_bound_matrix(
        "dense-unbounded",
        &dense_unbounded_endpoints,
        &dense_unbounded_samples,
        None,
        None,
    );
    assert_eq!(
        dense_unbounded_seen,
        RelationSet::ALL,
        "unbounded dense sweep must realize all 13 Allen relations"
    );

    // 5. Bounded dense carrier (`BoundedDyadic` on `[0, 3]`, Dense + Least + Greatest):
    // even endpoints `{0, 2, 4, 6}` separated from odd midpoints `{1, 3, 5}`.
    let dense_bounded_endpoints = [
        BoundedDyadic::endpoint(0),
        BoundedDyadic::endpoint(1),
        BoundedDyadic::endpoint(2),
        BoundedDyadic::endpoint(3),
    ];
    let dense_bounded_samples = [
        BoundedDyadic::endpoint(0),
        BoundedDyadic::midpoint_after(0),
        BoundedDyadic::endpoint(1),
        BoundedDyadic::midpoint_after(1),
        BoundedDyadic::endpoint(2),
        BoundedDyadic::midpoint_after(2),
        BoundedDyadic::endpoint(3),
    ];
    assert!(
        validate_dense_witness_grid(
            &[BoundedDyadic::endpoint(0), BoundedDyadic::midpoint_after(0)],
            &dense_bounded_samples,
            Some(BoundedDyadic::least()),
            Some(BoundedDyadic::greatest()),
        )
        .is_err()
    );
    let dense_bounded_seen = check_dense_carrier_bound_matrix(
        "dense-bounded([0,3])",
        &dense_bounded_endpoints,
        &dense_bounded_samples,
        Some(BoundedDyadic::least()),
        Some(BoundedDyadic::greatest()),
    );
    assert_eq!(
        dense_bounded_seen,
        RelationSet::ALL,
        "bounded dense sweep must realize all 13 Allen relations"
    );
}

fn verify_allen_dense_endpoints_and_singletons() {
    let assert_pair = |a: Interval<DyadicRat>, b: Interval<DyadicRat>, expected: Relation| {
        assert_eq!(a.relate(&b), Some(expected), "forward: {a:?} vs {b:?}");
        assert_eq!(
            b.relate(&a),
            Some(expected.converse()),
            "converse: {b:?} vs {a:?}"
        );
    };

    let (a, b, c) = (
        DyadicRat::endpoint(0),
        DyadicRat::endpoint(1),
        DyadicRat::endpoint(2),
    );

    // Explicit dense endpoint matrix at shared boundary `b`:
    // Meets vs point-overlap (`Overlaps`) vs strict gap (`Before`).
    assert_pair(
        Interval::closed_open(a, b),
        Interval::closed_open(b, c),
        Relation::Meets,
    );
    assert_pair(
        Interval::open_closed(a, b),
        Interval::open_closed(b, c),
        Relation::Meets,
    );
    assert_pair(
        Interval::closed(a, b),
        Interval::closed(b, c),
        Relation::Overlaps,
    );
    assert_pair(Interval::open(a, b), Interval::open(b, c), Relation::Before);
    assert_pair(
        Interval::closed_open(a, b),
        Interval::open(b, c),
        Relation::Before,
    );
    assert_pair(
        Interval::open(a, b),
        Interval::closed_open(b, c),
        Relation::Meets,
    );
    assert_pair(
        Interval::closed(a, b),
        Interval::open(b, c),
        Relation::Meets,
    );
    assert_pair(
        Interval::open_closed(a, b),
        Interval::closed(b, c),
        Relation::Overlaps,
    );

    // Dense singleton `[b, b]` against open, half-open, closed, and singleton intervals.
    let sb = Interval::singleton(b);
    assert_pair(Interval::closed_open(a, b), sb, Relation::Meets);
    assert_pair(Interval::open(a, b), sb, Relation::Meets);
    assert_pair(sb, Interval::open_closed(b, c), Relation::Meets);
    assert_pair(sb, Interval::open(b, c), Relation::Meets);
    assert_pair(sb, Interval::closed(b, c), Relation::Starts);
    assert_pair(sb, Interval::closed(a, b), Relation::Finishes);
    assert_pair(sb, Interval::open(a, c), Relation::During);
    assert_pair(sb, Interval::closed(a, c), Relation::During);
    assert_pair(sb, sb, Relation::Equals);
    // Distinct singletons in a dense domain are strictly separated (`Before`),
    // contrasting with adjacent singletons in a discrete domain (`Meets`).
    assert_pair(Interval::singleton(a), sb, Relation::Before);
    assert_pair(sb, Interval::singleton(c), Relation::Before);
    assert_eq!(
        Interval::singleton(1u8).relate(&Interval::singleton(2u8)),
        Some(Relation::Meets)
    );
    assert_eq!(
        Interval::singleton(2u8).relate(&Interval::singleton(1u8)),
        Some(Relation::MetBy)
    );

    // Unbounded rays in both directions on unbounded dense carrier.
    assert_pair(
        Interval::less_than(b),
        Interval::at_least(b),
        Relation::Meets,
    );
    assert_pair(
        Interval::at_most(b),
        Interval::at_least(b),
        Relation::Overlaps,
    );
    assert_pair(
        Interval::less_than(b),
        Interval::greater_than(b),
        Relation::Before,
    );
    assert_pair(
        Interval::at_most(b),
        Interval::greater_than(b),
        Relation::Meets,
    );
    assert_pair(Interval::less_than(b), Interval::all(), Relation::Starts);
    assert_pair(Interval::at_least(b), Interval::all(), Relation::Finishes);
    assert_pair(Interval::open(a, c), Interval::all(), Relation::During);
    assert_pair(sb, Interval::all(), Relation::During);
    assert_pair(Interval::all(), Interval::all(), Relation::Equals);
}

fn verify_allen_bidirectional_extrema() {
    // Bidirectional extrema on bounded discrete (`u8`) and bounded dense (`BoundedDyadic`).
    let assert_u8 = |lhs: Interval<u8>, rhs: Interval<u8>, expected: Relation| {
        assert_eq!(lhs.relate(&rhs), Some(expected));
        assert_eq!(rhs.relate(&lhs), Some(expected.converse()));
    };
    assert_u8(
        Interval::from_bounds(..=5u8),
        Interval::from_bounds(0u8..=5u8),
        Relation::Equals,
    );
    assert_u8(
        Interval::from_bounds(5u8..),
        Interval::from_bounds(5u8..=255u8),
        Relation::Equals,
    );
    assert_u8(
        Interval::singleton(0u8),
        Interval::from_bounds(..1u8),
        Relation::Equals,
    );
    assert_u8(
        Interval::singleton(255u8),
        Interval::from_bounds(255u8..),
        Relation::Equals,
    );
    assert_u8(
        Interval::singleton(0u8),
        Interval::from_bounds(1u8..),
        Relation::Meets,
    );
    assert_u8(
        Interval::from_bounds(..=254u8),
        Interval::singleton(255u8),
        Relation::Meets,
    );
    assert_u8(Interval::singleton(0u8), Interval::all(), Relation::Starts);
    assert_u8(
        Interval::singleton(255u8),
        Interval::all(),
        Relation::Finishes,
    );
    assert_eq!(Interval::<u8>::empty().relate(&Interval::empty()), None);

    let lo = BoundedDyadic::endpoint(0);
    let mid = BoundedDyadic::midpoint_after(1);
    let hi = BoundedDyadic::endpoint(3);
    let assert_bd =
        |lhs: Interval<BoundedDyadic>, rhs: Interval<BoundedDyadic>, expected: Relation| {
            assert_eq!(lhs.relate(&rhs), Some(expected));
            assert_eq!(rhs.relate(&lhs), Some(expected.converse()));
        };
    assert_eq!(Interval::less_than(lo).relate(&Interval::all()), None);
    assert_eq!(Interval::all().relate(&Interval::greater_than(hi)), None);
    assert_bd(
        Interval::at_most(lo),
        Interval::singleton(lo),
        Relation::Equals,
    );
    assert_bd(
        Interval::at_least(hi),
        Interval::singleton(hi),
        Relation::Equals,
    );
    assert_bd(
        Interval::at_most(mid),
        Interval::closed(lo, mid),
        Relation::Equals,
    );
    assert_bd(
        Interval::at_least(mid),
        Interval::closed(mid, hi),
        Relation::Equals,
    );
    assert_bd(Interval::closed(lo, hi), Interval::all(), Relation::Equals);
    assert_bd(
        Interval::singleton(lo),
        Interval::open(lo, hi),
        Relation::Meets,
    );
    assert_bd(
        Interval::open(lo, hi),
        Interval::singleton(hi),
        Relation::Meets,
    );
    assert_bd(Interval::open(lo, hi), Interval::all(), Relation::During);
    assert_bd(
        Interval::closed_open(lo, hi),
        Interval::all(),
        Relation::Starts,
    );
    assert_bd(
        Interval::open_closed(lo, hi),
        Interval::all(),
        Relation::Finishes,
    );
}

#[test]
fn allen_dense_endpoints_singletons_and_bidirectional_extrema() {
    verify_allen_dense_endpoints_and_singletons();
    verify_allen_bidirectional_extrema();
}

#[test]
fn allen_compose_table_all_169_cells_per_bit_flip_and_algebra_axioms() {
    let oracle6 = build_allen_oracle_table(6);
    let oracle7 = build_allen_oracle_table(7);

    // Explicit placement and normalized weak-order counts for both abstract models.
    assert_eq!(oracle6.placements, 3_375);
    assert_eq!(oracle6.normalized_weak_orders, 409);
    assert_eq!(oracle7.placements, 9_261);
    assert_eq!(oracle7.normalized_weak_orders, 409);

    // Exhaustive per-cell bit-flip control across all 169 cells x 13 bits (2,197 mutations).
    let mut mutations_caught = 0usize;
    for r1 in Relation::ALL {
        for r2 in Relation::ALL {
            let actual = r1.compose(r2);
            let exp6 = oracle6.table[r1 as usize][r2 as usize];
            let exp7 = oracle7.table[r1 as usize][r2 as usize];
            assert_eq!(actual, exp6, "6-slot mismatch at ({r1:?}, {r2:?})");
            assert_eq!(actual, exp7, "7-slot mismatch at ({r1:?}, {r2:?})");
            assert!(!actual.is_empty(), "every Allen compose cell is nonempty");

            for bit_rel in Relation::ALL {
                let mutated = RelationSet::from_bits_truncate(actual.bits() ^ bit_rel.bit());
                assert_ne!(
                    mutated, exp6,
                    "6-slot oracle failed to catch bit flip {bit_rel:?} in ({r1:?}, {r2:?})"
                );
                assert_ne!(
                    mutated, exp7,
                    "7-slot oracle failed to catch bit flip {bit_rel:?} in ({r1:?}, {r2:?})"
                );
                assert_eq!(
                    mutated.contains(bit_rel),
                    !exp6.contains(bit_rel),
                    "polarity mismatch for bit flip {bit_rel:?} in ({r1:?}, {r2:?})"
                );
                mutations_caught += 1;
            }
        }
    }
    assert_eq!(mutations_caught, 169 * 13);

    // Full finite relation-algebra axioms over all 13^3 = 2,197 atomic triples.
    let eq_set = RelationSet::singleton(Relation::Equals);
    for r1 in Relation::ALL {
        let s1 = RelationSet::singleton(r1);
        assert_eq!(Relation::Equals.compose(r1), s1);
        assert_eq!(r1.compose(Relation::Equals), s1);
        assert_eq!(s1.compose(eq_set), s1);
        assert_eq!(eq_set.compose(s1), s1);
        assert_eq!(s1.compose(RelationSet::EMPTY), RelationSet::EMPTY);
        assert_eq!(RelationSet::EMPTY.compose(s1), RelationSet::EMPTY);
        assert_eq!(r1.converse().converse(), r1);

        for r2 in Relation::ALL {
            let s2 = RelationSet::singleton(r2);
            assert_eq!(s1.compose(s2), r1.compose(r2));
            assert_eq!(
                r1.compose(r2).converse(),
                r2.converse().compose(r1.converse())
            );
            for r3 in Relation::ALL {
                let s3 = RelationSet::singleton(r3);
                // Associativity: (r1 ∘ r2) ∘ r3 == r1 ∘ (r2 ∘ r3)
                assert_eq!(
                    r1.compose(r2).compose(s3),
                    s1.compose(r2.compose(r3)),
                    "associativity failed at ({r1:?}, {r2:?}, {r3:?})"
                );
                // Peircean law: r3 in (r1 ∘ r2) <=> r2 in (r1^-1 ∘ r3) <=> r1 in (r3 ∘ r2^-1)
                let lhs = r1.compose(r2).contains(r3);
                let mid = r1.converse().compose(r3).contains(r2);
                let rhs = r3.compose(r2.converse()).contains(r1);
                assert_eq!(
                    lhs, mid,
                    "Peircean law (1) failed at ({r1:?}, {r2:?}, {r3:?})"
                );
                assert_eq!(
                    lhs, rhs,
                    "Peircean law (2) failed at ({r1:?}, {r2:?}, {r3:?})"
                );
            }
        }
    }

    // RelationSetIter exact length, discriminant order, and fusion.
    let mut iter = RelationSet::ALL.iter();
    assert_eq!(iter.len(), 13);
    for expected in Relation::ALL {
        assert_eq!(iter.next(), Some(expected));
    }
    assert_eq!(iter.len(), 0);
    assert_eq!(iter.next(), None);
    assert_eq!(iter.next(), None);
}

/// Core-only `Continuum` carrier used to verify structural `OrderedDomain`
/// operations stay available outside `ExtensionalDomain`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct LocalContinuum(u64);

impl Domain for LocalContinuum {}
impl OrderedDomain for LocalContinuum {
    type Density = Continuum;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}

#[cfg(feature = "alloc")]
fn verify_allen_string_covered_carrier() {
    extern crate alloc;
    use alloc::string::String;

    fn assert_extensional<V: ExtensionalDomain>() {}

    assert_extensional::<String>();
    let samples = [
        String::new(),
        String::from("\0"),
        String::from("a"),
        String::from("a\0"),
        String::from("a\0\0"),
        String::from("b"),
        String::from("b\0"),
        String::from("b\0\0"),
        String::from("c"),
        String::from("c\0"),
        String::from("d"),
    ];
    let endpoints = [
        String::new(),
        String::from("a"),
        String::from("a\0"),
        String::from("b"),
    ];
    let mut bounds = alloc::vec::Vec::new();
    bounds.push(Bound::Unbounded);
    for ep in &endpoints {
        bounds.push(Bound::Included(ep.clone()));
        bounds.push(Bound::Excluded(ep.clone()));
    }
    let mut intervals = alloc::vec::Vec::new();
    for lo in &bounds {
        for hi in &bounds {
            let iv = Interval::from_bounds((lo.clone(), hi.clone()));
            if !intervals.contains(&iv) {
                intervals.push(iv);
            }
        }
    }
    let mut seen = RelationSet::EMPTY;
    for lhs in &intervals {
        for rhs in &intervals {
            let actual = lhs.relate(rhs);
            let oracle = classify_by_carrier_membership(lhs, rhs, &samples);
            assert_eq!(
                actual, oracle,
                "String covered carrier mismatch for lhs={lhs:?}, rhs={rhs:?}"
            );
            if let Some(rel) = actual {
                seen.insert(rel);
            }
        }
    }
    assert_eq!(seen, RelationSet::ALL);
    // Explicit cover-adjacent checks on `String`:
    assert_eq!(
        Interval::closed(String::from("a"), String::from("a"))
            .relate(&Interval::closed(String::from("a\0"), String::from("a\0"))),
        Some(Relation::Meets)
    );
    assert_eq!(
        Interval::closed(String::new(), String::from("b"))
            .relate(&Interval::at_most(String::from("b"))),
        Some(Relation::Equals)
    );
    assert_eq!(
        Interval::open(String::from("a"), String::from("a\0")).relate(&Interval::<String>::all()),
        None
    );
}

#[test]
fn allen_covered_and_non_extensional_topology_boundaries() {
    fn assert_extensional<V: ExtensionalDomain>() {}
    fn assert_ordered<V: OrderedDomain>() {}

    // All three extensional topologies satisfy `ExtensionalDomain`.
    assert_extensional::<u8>();
    assert_extensional::<UnboundedInt>();
    assert_extensional::<CoveredNat>();
    assert_extensional::<DyadicRat>();
    assert_extensional::<BoundedDyadic>();

    // Core-only `Covered` carrier (`Lower = Least`, `Upper = NoGreatest`, no `pred`)
    // matches the independent carrier-membership oracle across all bound pairs.
    let covered_samples = [
        CoveredNat(0),
        CoveredNat(1),
        CoveredNat(2),
        CoveredNat(3),
        CoveredNat(4),
    ];
    let covered_seen = check_carrier_bound_matrix(
        "covered-nat",
        &[CoveredNat(0), CoveredNat(1), CoveredNat(3)],
        &covered_samples,
    );
    assert_eq!(covered_seen, RelationSet::ALL);

    // Core-only `Continuum` carrier satisfies `OrderedDomain` for `contains` and
    // `intersects` while remaining outside `ExtensionalDomain` (compile-fail on
    // `Interval::relate` is enforced by the `E0277` doctest on `Interval::relate`).
    assert_ordered::<LocalContinuum>();
    let c1 = Interval::closed(LocalContinuum(10), LocalContinuum(20));
    let c2 = Interval::closed(LocalContinuum(20), LocalContinuum(30));
    let c3 = Interval::open_closed(LocalContinuum(20), LocalContinuum(30));
    assert!(c1.contains(&LocalContinuum(20)));
    assert!(c1.intersects(&c2));
    assert!(!c1.intersects(&c3));
    assert!(!c1.is_empty());
    assert!(Interval::<LocalContinuum>::open(LocalContinuum(5), LocalContinuum(5)).is_empty());

    #[cfg(feature = "alloc")]
    verify_allen_string_covered_carrier();
}

#[test]
fn not_nan_floats_reject_nan_canonicalize_zero_and_step_extrema() {
    assert_eq!(NotNanF32::new(f32::NAN), None);
    assert_eq!(NotNanF32::try_from(f32::NAN), Err(NanError));
    assert_eq!(NotNanF64::new(f64::NAN), None);
    assert_eq!(NotNanF64::try_from(-f64::NAN), Err(NanError));

    // NanError implements Display + core::error::Error
    let err: &dyn core::error::Error = &NanError;
    assert!(!err.to_string_len_is_zero());

    let neg_zero_32 = NotNanF32::new(-0.0).unwrap();
    let pos_zero_32 = NotNanF32::new(0.0).unwrap();
    assert_eq!(neg_zero_32, pos_zero_32);
    assert_eq!(neg_zero_32.get().to_bits(), 0.0f32.to_bits());
    assert_eq!(neg_zero_32.encode(), pos_zero_32.encode());

    let neg_zero_64 = NotNanF64::new(-0.0).unwrap();
    let pos_zero_64 = NotNanF64::new(0.0).unwrap();
    assert_eq!(neg_zero_64, pos_zero_64);
    assert_eq!(neg_zero_64.get().to_bits(), 0.0f64.to_bits());

    // Extrema stepping
    assert_eq!(NotNanF32::NEG_INFINITY.pred(), None);
    assert_eq!(NotNanF32::NEG_INFINITY.succ(), Some(NotNanF32::MIN_FINITE));
    assert_eq!(NotNanF32::MIN_FINITE.pred(), Some(NotNanF32::NEG_INFINITY));
    assert_eq!(NotNanF32::MAX_FINITE.succ(), Some(NotNanF32::INFINITY));
    assert_eq!(NotNanF32::INFINITY.pred(), Some(NotNanF32::MAX_FINITE));
    assert_eq!(NotNanF32::INFINITY.succ(), None);
    assert_eq!(NotNanF32::ZERO.succ(), NotNanF32::new(f32::from_bits(1)));
    assert_eq!(NotNanF32::ZERO.pred(), NotNanF32::new(-f32::from_bits(1)));

    assert_eq!(NotNanF64::NEG_INFINITY.pred(), None);
    assert_eq!(NotNanF64::NEG_INFINITY.succ(), Some(NotNanF64::MIN_FINITE));
    assert_eq!(NotNanF64::MAX_FINITE.succ(), Some(NotNanF64::INFINITY));
    assert_eq!(NotNanF64::INFINITY.succ(), None);
    assert_eq!(NotNanF64::ZERO.succ(), NotNanF64::new(f64::from_bits(1)));
    assert_eq!(NotNanF64::ZERO.pred(), NotNanF64::new(-f64::from_bits(1)));

    // NaN bounds rejected by interval helper
    assert!(NotNanF32::interval(0.0..f32::NAN).is_none());
    let iv = NotNanF64::interval(-0.0..=1.0).unwrap();
    assert!(iv.contains(&NotNanF64::ZERO));
    assert_eq!(NotNanF32::INFINITY.rank() + 1, NotNanF32::CARDINALITY);
    assert_eq!(NotNanF64::INFINITY.rank() + 1, NotNanF64::CARDINALITY);
}

trait ErrorLenCheck {
    fn to_string_len_is_zero(&self) -> bool;
}
impl ErrorLenCheck for dyn core::error::Error {
    fn to_string_len_is_zero(&self) -> bool {
        struct Counter(usize);
        impl core::fmt::Write for Counter {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                self.0 += s.len();
                Ok(())
            }
        }
        let mut c = Counter(0);
        let _ = core::fmt::write(&mut c, format_args!("{self}"));
        c.0 == 0
    }
}

#[test]
fn lex_ranks_overflow_boundaries_and_separated_bounds() {
    assert_eq!(Interval::<Lex<(u8, u8)>>::all().count(), 65_536);
    assert_eq!(Lex((0u8, 0u8)).rank(), 0);
    assert_eq!(Lex((0u8, 255u8)).succ(), Some(Lex((1u8, 0u8))));
    assert_eq!(Lex((1u8, 0u8)).pred(), Some(Lex((0u8, 255u8))));
    assert_eq!(Lex((255u8, 255u8)).rank(), 65_535);
    assert_eq!(Lex((255u8, 255u8)).succ(), None);

    // Singleton x FullU128 and FullU128 x Singleton
    assert_eq!(Lex(((), 0u128)).rank(), 0);
    assert_eq!(Lex(((), u128::MAX)).rank(), u128::MAX);
    assert_eq!(Interval::<Lex<((), u128)>>::all().checked_count(), None);
    assert_eq!(
        Interval::closed(Lex(((), 1u128)), Lex(((), u128::MAX))).checked_count(),
        Some(u128::MAX)
    );
    assert_eq!(Lex((0u128, ())).rank(), 0);
    assert_eq!(Lex((u128::MAX, ())).rank(), u128::MAX);
    assert_eq!(Interval::<Lex<(u128, ())>>::all().checked_count(), None);

    // Exact64 x Exact64 -> FullU128
    assert_eq!(Lex((0u64, 0u64)).rank(), 0);
    assert_eq!(Lex((1u64, 0u64)).rank(), 1u128 << 64);
    assert_eq!(Lex((u64::MAX, u64::MAX)).rank(), u128::MAX);
    assert_eq!(Interval::<Lex<(u64, u64)>>::all().checked_count(), None);
    assert_eq!(
        Interval::closed_open(Lex((0u64, 0u64)), Lex((u64::MAX, u64::MAX))).checked_count(),
        Some(u128::MAX)
    );

    // Below64 x Exact64 -> Above64 (fits u128::MAX!)
    assert_eq!(
        <Lex<(NonZeroU64, u64)> as BoundedCardinality>::CARDINALITY,
        u128::from(u64::MAX) * (1u128 << 64)
    );
    assert_eq!(
        Lex((NonZeroU64::MAX, u64::MAX)).rank() + 1,
        <Lex<(NonZeroU64, u64)> as BoundedCardinality>::CARDINALITY
    );
}

#[test]
fn cyclic_interval_mod8_wraparound_and_complement() {
    bounded_domain!(Mod8(u8) in 0..=7);
    impl CyclicDomain for Mod8 {}

    let m = |v: u8| Mod8::new(v).unwrap();
    let single = CyclicInterval::closed(m(3), m(3));
    for i in 0..=7 {
        assert_eq!(single.contains(&m(i)), i == 3);
    }
    assert!(!single.wraps());

    let full = CyclicInterval::<Mod8>::full();
    assert!(full.is_full());
    assert_eq!(full, CyclicInterval::all());
    for i in 0..=7 {
        assert!(full.contains(&m(i)));
    }

    let wrap = CyclicInterval::closed(m(6), m(2));
    assert!(wrap.wraps());
    for i in 0..=7 {
        let expected = i >= 6 || i <= 2;
        assert_eq!(wrap.contains(&m(i)), expected, "at {i}");
    }
    let comp = wrap.complement();
    assert_eq!(comp, CyclicInterval::closed(m(3), m(5)));
    assert_eq!(comp.complement(), wrap);

    // Adjacent wraparound fills entire circle
    assert_eq!(CyclicInterval::closed(m(3), m(2)), full);
    assert!(CyclicInterval::closed_open(m(4), m(4)).is_empty());
    assert_eq!(CyclicInterval::<Mod8>::empty().complement(), full);
    assert_eq!(full.complement(), CyclicInterval::empty());
    assert_eq!(m(7).wrapping_succ(), m(0));
    assert_eq!(m(0).wrapping_pred(), m(7));
}

// 5-element non-distributive pentagon lattice N5:
//   Bot < A < B < Top, Bot < C < Top, C incomparable with A and B.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum N5 {
    Bot,
    A,
    B,
    C,
    Top,
}

const ALL_N5: [N5; 5] = [N5::Bot, N5::A, N5::B, N5::C, N5::Top];

impl Domain for N5 {}

impl Poset for N5 {
    fn leq(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Bot, _)
                | (_, Self::Top)
                | (Self::A, Self::A | Self::B)
                | (Self::B, Self::B)
                | (Self::C, Self::C)
        )
    }
}

impl Lattice for N5 {
    fn join(&self, other: &Self) -> Self {
        if self.leq(other) {
            *other
        } else if other.leq(self) {
            *self
        } else {
            Self::Top
        }
    }

    fn meet(&self, other: &Self) -> Self {
        if self.leq(other) {
            *self
        } else if other.leq(self) {
            *other
        } else {
            Self::Bot
        }
    }
}

impl BoundedLattice for N5 {
    fn bottom() -> Self {
        Self::Bot
    }

    fn top() -> Self {
        Self::Top
    }
}

impl FiniteDomain for N5 {
    const CARDINALITY: usize = 5;

    fn index(&self) -> usize {
        *self as usize
    }

    fn from_index(i: usize) -> Option<Self> {
        ALL_N5.get(i).copied()
    }
}

#[test]
fn non_distributive_lattice_interval_and_finite_set() {
    // Verify N5 is genuinely non-distributive: B ∧ (C ∨ A) = B != A = (B ∧ C) ∨ (B ∧ A).
    assert_ne!(
        N5::B.meet(&N5::C.join(&N5::A)),
        N5::B.meet(&N5::C).join(&N5::B.meet(&N5::A))
    );

    // Exhaustive LatticeInterval check against point-membership oracle
    let mut intervals = [LatticeInterval::<N5>::empty(); 26];
    let mut k = 0;
    intervals[k] = LatticeInterval::empty();
    k += 1;
    for lo in ALL_N5 {
        for hi in ALL_N5 {
            intervals[k] = LatticeInterval::new(lo, hi);
            k += 1;
        }
    }
    assert_eq!(
        LatticeInterval::all(),
        LatticeInterval::new(N5::Bot, N5::Top)
    );
    assert!(LatticeInterval::<N5>::all().is_all());

    for x in &intervals {
        for y in &intervals {
            let inter = x.intersection(y);
            let hull = x.hull(y);
            for p in ALL_N5 {
                assert_eq!(inter.contains(&p), x.contains(&p) && y.contains(&p));
                if x.contains(&p) || y.contains(&p) {
                    assert!(hull.contains(&p));
                }
            }
            assert_eq!(
                x.is_subset(y),
                ALL_N5.iter().all(|p| !x.contains(p) || y.contains(p))
            );
            assert_eq!(x.is_disjoint(y), inter.is_empty());
        }
    }

    // FiniteSet on Never (Infallible, CARDINALITY == 0)
    assert_eq!(Infallible::CARDINALITY, 0);
    assert_eq!(Infallible::from_index(0), None);
    assert_eq!(Infallible::from_index(usize::MAX), None);
    let never_empty = FiniteSet::<Infallible>::empty();
    let never_all = FiniteSet::<Infallible>::all();
    assert_eq!(never_empty, never_all);
    assert!(never_empty.is_empty());
    assert!(never_empty.is_all());
    assert_eq!(never_empty.count(), 0);
    assert_eq!(never_empty.iter().next(), None);

    // FiniteSet on N5 and (bool, N5) product
    assert_eq!(N5::from_index(5), None);
    assert_eq!(N5::from_index(usize::MAX), None);
    let s1: FiniteSet<N5> = [N5::A, N5::C].into_iter().collect();
    let s2: FiniteSet<N5> = [N5::B, N5::C].into_iter().collect();
    assert_eq!(s1.union(s2).count(), 3);
    assert_eq!(s1.intersection(s2), FiniteSet::singleton(&N5::C));
    assert_eq!(s1.difference(s2), FiniteSet::singleton(&N5::A));
    assert_eq!(s1.symmetric_difference(s2).count(), 2);
    assert_eq!(s1.complement().complement(), s1);
    assert_eq!(s1.complement().count(), 3);
    assert_eq!(<(bool, N5) as FiniteDomain>::CARDINALITY, 10);
    assert_eq!(<(bool, N5) as FiniteDomain>::from_index(10), None);
    assert_eq!(<(bool, N5) as FiniteDomain>::from_index(usize::MAX), None);
    for i in 0..10 {
        let pair = <(bool, N5) as FiniteDomain>::from_index(i).unwrap();
        assert_eq!(pair.index(), i);
    }

    // ProductRegion short-circuit & Convex
    let p1 = ProductRegion::new(Interval::closed(0u8, 5), LatticeInterval::new(N5::A, N5::B));
    let p2 = ProductRegion::new(
        Interval::closed(3u8, 8),
        LatticeInterval::new(N5::B, N5::Top),
    );
    assert!(!p1.is_disjoint(&p2));
    assert!(p1.intersection(&p2).contains(&(4u8, N5::B)));
    assert!(!p1.intersection(&p2).contains(&(4u8, N5::A)));
    let p3 = ProductRegion::new(Interval::closed(6u8, 9), LatticeInterval::all());
    assert!(p1.is_disjoint(&p3));
    assert!(p1.hull(&p3).contains(&(5u8, N5::C)));

    #[cfg(feature = "alloc")]
    {
        use frost_domain::{DownSet, UpSet};
        let mut d1 = DownSet::empty();
        assert!(d1.insert(N5::A));
        assert!(d1.insert(N5::B)); // supersedes A
        assert_eq!(d1.generators(), &[N5::B]);
        assert!(d1.insert(N5::C));
        assert_eq!(d1.generators().len(), 2);
        let d2: DownSet<N5> = [N5::C, N5::B].into_iter().collect();
        assert_eq!(d1, d2); // order-independent
        assert_eq!(
            d1.intersection(&[N5::B].into_iter().collect()),
            [N5::B].into_iter().collect()
        );
        assert!(DownSet::<N5>::all().is_all());

        let mut u1 = UpSet::empty();
        assert!(u1.insert(N5::B));
        assert!(u1.insert(N5::A)); // A <= B supersedes B in UpSet
        assert_eq!(u1.generators(), &[N5::A]);
        assert!(u1.contains(&N5::B));
        assert!(u1.contains(&N5::Top));
        assert!(!u1.contains(&N5::C));
        assert!(UpSet::<N5>::all().is_all());
    }
}

#[test]
#[should_panic(expected = "FiniteDomain law")]
fn finite_set_panics_consistently_on_broken_from_index() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct BrokenFinite(usize);
    impl Domain for BrokenFinite {}
    impl FiniteDomain for BrokenFinite {
        const CARDINALITY: usize = 4;
        fn index(&self) -> usize {
            self.0
        }
        fn from_index(_i: usize) -> Option<Self> {
            None
        }
    }
    let set = FiniteSet::singleton(&BrokenFinite(1));
    let _ = set.iter().next();
}

#[test]
fn core_duration_and_epoch_nanos_affine_duration_max_boundary() {
    // core::time::Duration (core-only)
    assert_eq!(Duration::ZERO.rank(), 0);
    assert_eq!(Duration::MAX.rank(), MAX_DURATION_NANOS);
    assert_eq!(Duration::CARDINALITY, MAX_DURATION_NANOS + 1);
    assert_eq!(Duration::decode(&MAX_DURATION_NANOS), Some(Duration::MAX));
    assert_eq!(Duration::decode(&(MAX_DURATION_NANOS + 1)), None);
    assert_eq!(
        duration_from_u128_nanos(MAX_DURATION_NANOS),
        Some(Duration::MAX)
    );
    assert_eq!(duration_from_u128_nanos(MAX_DURATION_NANOS + 1), None);
    assert_eq!(
        Interval::closed_open(Duration::ZERO, Duration::MAX).measure(),
        Some(Duration::MAX)
    );
    assert_eq!(Interval::<Duration>::all().measure(), None);
    assert_eq!(
        Duration::point_delta(&Duration::ZERO, &Duration::MAX),
        Some(Duration::MAX)
    );

    // EpochNanos
    assert_eq!(EpochNanos::MIN.rank(), 0);
    assert_eq!(EpochNanos::MAX.rank(), u128::MAX);
    assert_eq!(Interval::<EpochNanos>::all().checked_count(), None);
    assert_eq!(Interval::<EpochNanos>::all().measure(), None);
    #[allow(clippy::cast_possible_wrap)]
    let limit = EpochNanos(MAX_DURATION_NANOS as i128);
    assert_eq!(
        Interval::closed_open(EpochNanos::UNIX_EPOCH, limit).measure(),
        Some(Duration::MAX)
    );
    assert_eq!(
        Interval::closed(EpochNanos::UNIX_EPOCH, limit).measure(),
        None
    );
    assert_eq!(
        EpochNanos::point_delta(&EpochNanos::UNIX_EPOCH, &limit),
        Some(Duration::MAX)
    );
    assert_eq!(
        EpochNanos::point_delta(&EpochNanos::UNIX_EPOCH, &limit.succ().unwrap()),
        None
    );

    // OutOfUniverse point witness
    let witness = OutOfUniverse {
        outside: Interval::closed(10u32, 20u32),
    };
    assert_eq!(witness.point_witness(), Some(10u32));
}

#[test]
fn scoped_and_macro_roundtrips() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct Opaque(u32);
    newtype_codec!(Opaque(u32));

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct Wrapped(u16);
    newtype_domain!(Wrapped(u16));

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct S(u8);
    impl ScopeId for S {}

    fn assert_cover<T: CoverPreserving>() {}

    assert_eq!(Opaque::decode(&Opaque(7).encode()), Some(Opaque(7)));
    assert_cover::<Wrapped>();
    assert_eq!(Interval::<Wrapped>::all().count(), 65_536);

    let a: Scoped<FiniteSet<bool>, S> = Scoped::empty(S(1));
    let b: Scoped<FiniteSet<bool>, S> = Scoped::empty(S(2));
    assert_eq!(
        a.try_union(&b),
        Err(ScopeMismatch {
            left: S(1),
            right: S(2),
        })
    );
    assert_eq!(a.try_union(&a), Ok(Scoped::empty(S(1))));

    // QueryRange on &u64..&u64 (verifies zero E0283!)
    let (lo, hi) = (10u64, 20u64);
    let iv = Interval::closed(5u64, 15u64);
    assert!(iv.intersects_query(&(&lo..&hi)));
    assert!(iv.intersects_query(&..));
    assert!(<core::ops::Range<&u64> as QueryRange<u64>>::contains_word(
        &(&lo..&hi),
        &15
    ));
    assert!(!<core::ops::Range<&u64> as QueryRange<u64>>::contains_word(
        &(&lo..&hi),
        &20
    ));
}

#[cfg(feature = "alloc")]
#[test]
fn alloc_covered_domains_and_ordered_ranges() {
    extern crate alloc;
    use alloc::borrow::Cow;
    use alloc::boxed::Box;
    use alloc::rc::Rc;
    use alloc::string::String;
    use alloc::vec::Vec;

    // String & Vec<u8> cover canonicalization
    assert_eq!(
        Interval::open(String::from("b"), String::from("b\0")),
        Interval::empty()
    );
    assert_eq!(Interval::less_than(String::new()), Interval::empty());
    assert_eq!(
        Interval::open(b"b".to_vec(), b"b\0".to_vec()),
        Interval::empty()
    );
    assert_eq!(Interval::less_than(Vec::<u8>::new()), Interval::empty());

    // Borrowed queries match owned Interval bounds identically
    let all_s = Interval::<String>::all();
    assert!(!all_s.intersects_query(&(Bound::Excluded("b"), Bound::Excluded("b\0"))));
    assert!(all_s.intersects_query(&(Bound::Excluded("b"), Bound::Excluded("b\0\0"))));
    assert!(!all_s.intersects_query(&(.."")));
    assert!(all_s.intersects_query(&..));

    let iv_s = Interval::closed_open(String::from("a"), String::from("b\0"));
    assert!(!iv_s.intersects_query(&(Bound::Excluded("b"), Bound::Unbounded)));
    assert!(iv_s.intersects_query(&(Bound::Included("b"), Bound::Unbounded)));

    // OrderedRange smart pointers & invalid bounds parity
    let key_s = String::from("beta");
    let key_box: Box<str> = Box::from("beta");
    let key_rc: Rc<str> = Rc::from("beta");
    let key_cow: Cow<'_, str> = Cow::Borrowed("beta");
    let range = by_endpoint_bounds("alpha".."gamma");
    assert!(OrderedRange::contains_key(&range, &key_s));
    assert!(OrderedRange::contains_key(&range, &key_box));
    assert!(OrderedRange::contains_key(&range, &key_rc));
    assert!(OrderedRange::contains_key(&range, &key_cow));

    let inv_rev = "z".."a";
    assert!(<core::ops::Range<&str> as OrderedRange<String>>::is_invalid_bounds(&inv_rev));
    let inv_excl = (Bound::Excluded("m"), Bound::Excluded("m"));
    assert!(<(Bound<&str>, Bound<&str>) as OrderedRange<String>>::is_invalid_bounds(&inv_excl));

    let static_key: &'static str = "beta";
    let local_lo = String::from("alpha");
    let borrowed = by_bounds::<str, _>((Bound::Included(local_lo.as_str()), Bound::Unbounded));
    assert!(borrowed.contains_key(&static_key));

    #[cfg(target_has_atomic = "ptr")]
    {
        use alloc::sync::Arc;
        let arc_str: Arc<str> = Arc::from("beta");
        let arc_bytes: Arc<[u8]> = Arc::from(b"beta".as_slice());
        assert!(OrderedRange::contains_key(&range, &arc_str));
        assert!(OrderedRange::contains_key(
            &(b"alpha".as_slice()..b"gamma".as_slice()),
            &arc_bytes,
        ));
    }
}

#[cfg(feature = "std")]
#[test]
fn std_continuum_and_paths_and_epoch_nanos_roundtrip() {
    use std::ffi::{CString, OsString};
    use std::path::{Path, PathBuf};
    use std::time::{Instant, SystemTime};

    // Positive controls for Continuum SystemTime / Instant
    let t0 = SystemTime::UNIX_EPOCH;
    let t1 = t0 + Duration::from_secs(10);
    let t2 = t0 + Duration::from_secs(20);
    let iv1 = Interval::closed(t0, t1);
    let iv2 = Interval::closed(t1, t2);
    let iv3 = Interval::open_closed(t1, t2);
    assert!(iv1.contains(&t0));
    assert!(iv1.contains(&t1));
    assert!(!iv1.contains(&t2));
    assert!(iv1.intersects(&iv2));
    assert!(!iv1.intersects(&iv3));

    let i0 = Instant::now();
    let i1 = i0 + Duration::from_millis(5);
    let iv_i = Interval::closed(i0, i1);
    assert!(iv_i.contains(&i0));
    assert!(iv_i.contains(&i1));
    assert!(iv_i.intersects(&iv_i));

    // EpochNanos <-> SystemTime roundtrip (before & after epoch)
    let after = SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789);
    let en_after = EpochNanos::try_from(after).unwrap();
    assert_eq!(en_after.get(), 1_700_000_000_123_456_789);
    assert_eq!(SystemTime::try_from(en_after).unwrap(), after);

    let before = SystemTime::UNIX_EPOCH - Duration::new(42, 500);
    let en_before = EpochNanos::try_from(before).unwrap();
    assert_eq!(en_before.get(), -42_000_000_500);
    assert_eq!(SystemTime::try_from(en_before).unwrap(), before);

    // std OrderedEndpoint for PathBuf / OsString / CString
    let pb = PathBuf::from("b");
    assert!(OrderedRange::contains_key(
        &(Path::new("a")..Path::new("c")),
        &pb
    ));
    let os = OsString::from("b");
    assert!(OrderedRange::contains_key(
        &(std::ffi::OsStr::new("a")..std::ffi::OsStr::new("c")),
        &os
    ));
    let cs = CString::new("b").unwrap();
    let lo_c = CString::new("a").unwrap();
    let hi_c = CString::new("c").unwrap();
    assert!(OrderedRange::contains_key(
        &(lo_c.as_c_str()..hi_c.as_c_str()),
        &cs
    ));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct UnboundedEndDiscrete(u8);

impl Domain for UnboundedEndDiscrete {}

impl WordCodec for UnboundedEndDiscrete {
    frost_domain::identity_encoding!();
}

impl OrderedDomain for UnboundedEndDiscrete {
    type Density = Discrete;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}

impl CoveredDomain for UnboundedEndDiscrete {
    fn succ(&self) -> Option<Self> {
        (self.0 < 10).then_some(Self(self.0 + 1))
    }
}

impl DiscreteDomain for UnboundedEndDiscrete {
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(1).map(Self)
    }
}

impl DomainQuery<Self> for UnboundedEndDiscrete {
    fn cmp_word(word: &Self, query: &Self) -> core::cmp::Ordering {
        word.cmp(query)
    }

    fn is_min_query(query: &Self) -> bool {
        query.pred().is_none()
    }

    fn is_max_query(query: &Self) -> bool {
        query.succ().is_none()
    }

    fn is_cover_word(word: &Self, query: &Self) -> bool {
        query.succ() == Some(*word)
    }

    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

#[test]
fn cut_canonicalize_protects_unbounded_discrete_minimal_and_borrowed_query_parity() {
    assert_eq!(
        Cut::Below(UnboundedEndDiscrete(0)).canonicalize(),
        Cut::Bottom
    );
    assert_eq!(
        Cut::Above(UnboundedEndDiscrete(10)).canonicalize(),
        Cut::Top
    );
    assert!(Interval::less_than(UnboundedEndDiscrete(0)).is_empty());
    assert!(Interval::greater_than(UnboundedEndDiscrete(10)).is_empty());
    assert_eq!(Interval::at_least(UnboundedEndDiscrete(0)), Interval::all());
    assert_eq!(Interval::at_most(UnboundedEndDiscrete(10)), Interval::all());
    assert_eq!(
        Interval::closed(UnboundedEndDiscrete(0), UnboundedEndDiscrete(10)),
        Interval::all()
    );

    // Explicit `first()` / `last()` contrast between declared extrema (`Least`/`Greatest`)
    // and undeclared extrema (`NoLeast`/`NoGreatest`) after `[IV-CANON]` boundary collapse.
    assert_eq!(Interval::<u8>::empty().first(), None);
    assert_eq!(Interval::<u8>::empty().last(), None);
    assert_eq!(Interval::singleton(0u8).first(), Some(0));
    assert_eq!(Interval::singleton(0u8).last(), Some(0));
    assert_eq!(Interval::singleton(255u8).first(), Some(255));
    assert_eq!(Interval::singleton(255u8).last(), Some(255));

    assert_eq!(Interval::<UnboundedEndDiscrete>::empty().first(), None);
    assert_eq!(Interval::<UnboundedEndDiscrete>::empty().last(), None);
    assert_eq!(Interval::singleton(UnboundedEndDiscrete(0)).first(), None);
    assert_eq!(
        Interval::singleton(UnboundedEndDiscrete(0)).last(),
        Some(UnboundedEndDiscrete(0))
    );
    assert_eq!(
        Interval::singleton(UnboundedEndDiscrete(5)).first(),
        Some(UnboundedEndDiscrete(5))
    );
    assert_eq!(
        Interval::singleton(UnboundedEndDiscrete(5)).last(),
        Some(UnboundedEndDiscrete(5))
    );
    assert_eq!(
        Interval::singleton(UnboundedEndDiscrete(10)).first(),
        Some(UnboundedEndDiscrete(10))
    );
    assert_eq!(Interval::singleton(UnboundedEndDiscrete(10)).last(), None);

    let bounds = [
        Bound::Unbounded,
        Bound::Included(UnboundedEndDiscrete(0)),
        Bound::Excluded(UnboundedEndDiscrete(0)),
        Bound::Included(UnboundedEndDiscrete(5)),
        Bound::Excluded(UnboundedEndDiscrete(5)),
        Bound::Included(UnboundedEndDiscrete(10)),
        Bound::Excluded(UnboundedEndDiscrete(10)),
    ];
    let probe_intervals = [
        Interval::empty(),
        Interval::all(),
        Interval::singleton(UnboundedEndDiscrete(0)),
        Interval::singleton(UnboundedEndDiscrete(5)),
        Interval::singleton(UnboundedEndDiscrete(10)),
        Interval::closed(UnboundedEndDiscrete(2), UnboundedEndDiscrete(8)),
    ];

    for lo in bounds {
        for hi in bounds {
            let owned = Interval::from_bounds((lo, hi));
            let pair = (lo, hi);
            let wrapped = by_bounds::<UnboundedEndDiscrete, _>(pair);
            let endpoint_wrapped = by_endpoint_bounds(pair);

            assert_eq!(
                <(_, _) as QueryRange<UnboundedEndDiscrete>>::is_empty_query(&pair),
                owned.is_empty(),
                "pair empty mismatch for ({lo:?}, {hi:?})"
            );
            assert_eq!(
                <frost_domain::ByBounds<'_, _, _> as QueryRange<UnboundedEndDiscrete>>::is_empty_query(&wrapped),
                owned.is_empty(),
                "by_bounds empty mismatch for ({lo:?}, {hi:?})"
            );
            assert_eq!(
                <frost_domain::ByEndpointBounds<'_, _, _> as QueryRange<UnboundedEndDiscrete>>::is_empty_query(&endpoint_wrapped),
                owned.is_empty(),
                "by_endpoint_bounds empty mismatch for ({lo:?}, {hi:?})"
            );
            for iv in &probe_intervals {
                assert_eq!(
                    iv.intersects_query(&pair),
                    iv.intersects(&owned),
                    "pair intersects mismatch for iv={iv:?}, query=({lo:?}, {hi:?})"
                );
                assert_eq!(
                    iv.intersects_query(&wrapped),
                    iv.intersects(&owned),
                    "by_bounds intersects mismatch for iv={iv:?}, query=({lo:?}, {hi:?})"
                );
                assert_eq!(
                    iv.intersects_query(&endpoint_wrapped),
                    iv.intersects(&owned),
                    "by_endpoint_bounds intersects mismatch for iv={iv:?}, query=({lo:?}, {hi:?})"
                );
            }
        }
    }
}

#[test]
fn product_region_is_all_handles_empty_universe_factors() {
    let left_empty: ProductRegion<FiniteSet<Infallible>, FiniteSet<bool>> = ProductRegion::all();
    assert!(left_empty.is_empty());
    assert!(left_empty.is_all());
    assert!(ProductRegion::<FiniteSet<Infallible>, FiniteSet<bool>>::empty().is_all());

    let right_empty: ProductRegion<FiniteSet<bool>, FiniteSet<Infallible>> = ProductRegion::all();
    assert!(right_empty.is_empty());
    assert!(right_empty.is_all());
    assert!(ProductRegion::<FiniteSet<bool>, FiniteSet<Infallible>>::empty().is_all());

    let both_empty: ProductRegion<FiniteSet<Infallible>, FiniteSet<Infallible>> =
        ProductRegion::all();
    assert!(both_empty.is_empty());
    assert!(both_empty.is_all());

    let nonempty_universe_empty: ProductRegion<FiniteSet<bool>, FiniteSet<bool>> =
        ProductRegion::empty();
    assert!(nonempty_universe_empty.is_empty());
    assert!(!nonempty_universe_empty.is_all());
    assert!(ProductRegion::<FiniteSet<bool>, FiniteSet<bool>>::all().is_all());
}

#[test]
fn bounded_domain_forwards_cfg_attributes_to_all_impls() {
    frost_domain::bounded_domain!(
        /// Enabled bounded domain with doc comment before `#[cfg]`.
        #[cfg(all())]
        #[allow(dead_code)]
        CfgEnabled(i8) in -5..=5
    );
    frost_domain::bounded_domain!(
        #[cfg(any())]
        /// Disabled bounded domain whose impls must also be compiled out.
        CfgDisabled(u8) in 0..=10
    );
    frost_domain::bounded_domain!(
        /// Enabled bounded domain using `struct` keyword form.
        #[cfg(all())]
        struct CfgEnabledStruct(u8) in 1..=3
    );
    frost_domain::bounded_domain!(
        #[cfg(any())]
        struct CfgDisabledStruct(u8) in 1..=3
    );

    assert_eq!(CfgEnabled::MIN.get(), -5);
    assert_eq!(CfgEnabled::MAX.get(), 5);
    assert_eq!(Interval::<CfgEnabled>::all().count(), 11);
    assert_eq!(Interval::<CfgEnabledStruct>::all().count(), 3);
}

/// Three values `0`, `1`, `2`, so a universe can omit one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tri(u8);

impl Domain for Tri {}
impl FiniteDomain for Tri {
    const CARDINALITY: usize = 3;
    fn index(&self) -> usize {
        usize::from(self.0)
    }
    fn from_index(i: usize) -> Option<Self> {
        u8::try_from(i).ok().filter(|&v| v < 3).map(Tri)
    }
}

/// A checked universe: the scope admits only the values of its set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Within(FiniteSet<Tri>);

impl ScopeId for Within {}
impl ScopeCarrier<FiniteSet<Tri>> for Within {
    fn carrier(&self) -> FiniteSet<Tri> {
        self.0
    }
}

fn tri_set(values: &[u8]) -> FiniteSet<Tri> {
    values.iter().map(|&v| Tri(v)).collect()
}

#[test]
fn scoped_complement_and_all_stay_inside_a_checked_universe() {
    let universe = Within(tri_set(&[1, 2]));
    let one = Scoped::new(universe, tri_set(&[1]));

    // U = {1, 2} and A = {1}: the complement is U \ A = {2}, never {0, 2}.
    let complement = one.complement();
    assert_eq!(complement.inner(), &tri_set(&[2]));
    assert!(!complement.contains(&Tri(0)));
    assert!(universe.0.is_superset(complement.inner()));
    assert_eq!(complement.scope(), &universe);
    assert_eq!(complement.complement(), one);

    // `all` is the universe, not the whole domain, and `is_all` follows it.
    let all = Scoped::<FiniteSet<Tri>, _>::all(universe);
    assert_eq!(all.inner(), &tri_set(&[1, 2]));
    assert!(all.is_all());
    assert!(!one.is_all());
    assert!(one.try_union(&complement).unwrap().is_all());
    assert_eq!(all.complement().inner(), &FiniteSet::empty());
    assert_eq!(
        Scoped::<FiniteSet<Tri>, _>::empty(universe).complement(),
        all
    );

    // Every result fits the universe again, so the carrier never leaks.
    for region in [
        complement,
        all,
        all.complement(),
        one.complement().complement(),
    ] {
        assert!(universe.0.is_superset(region.inner()));
    }
}

#[test]
fn scoped_identity_tags_complement_over_the_whole_domain() {
    let one = Scoped::new(7_u8, tri_set(&[1]));
    assert_eq!(one.complement().inner(), &tri_set(&[0, 2]));
    assert_eq!(one.complement().complement(), one);

    let all = Scoped::<FiniteSet<Tri>, u8>::all(7);
    assert_eq!(all.inner(), &FiniteSet::all());
    assert!(all.is_all());
    assert!(!one.is_all());
    assert_eq!(
        ScopeCarrier::<FiniteSet<Tri>>::carrier(&()),
        FiniteSet::all()
    );
}
