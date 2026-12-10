#![forbid(unsafe_code)]
//! Parameterized P0 contract conformance and high-yield coverage tests for
//! `frost-domain`: built-in domains, borrowed query/ordered ranges, temporal
//! domains (`core`/`std`/`jiff-0_2`/`time-0_3`), domain macros, canonical
//! intervals/cuts/Allen algebra, lexicographic products, algebraic regions,
//! runtime scopes, and IEEE-754 `NotNan` float domains.

use core::cmp::Ordering;
use core::convert::Infallible;
use core::fmt::Debug;
use core::hash::{Hash, Hasher};
use core::net::{Ipv4Addr, Ipv6Addr};
use core::num::{
    NonZeroI8, NonZeroI16, NonZeroI32, NonZeroI64, NonZeroI128, NonZeroIsize, NonZeroU8,
    NonZeroU16, NonZeroU32, NonZeroU64, NonZeroU128, NonZeroUsize,
};
use core::ops::Bound;
use core::time::Duration;

use frost_domain::{
    AffineDomain, BooleanRegion, BoundedCardinality, BoundedLattice, Convex, CoveredDomain, Cut,
    CyclicDomain, CyclicInterval, Dense, DenseDomain, DensityFor, Discrete, DiscreteDomain, Domain,
    DomainEndpoint, DomainQuery, EpochNanos, FiniteDomain, FiniteSet, Greatest, IntWord, Interval,
    IntervalKey, IntoInterval, Lattice, LatticeInterval, Least, Lex, LowerBounded, LowerEnd,
    MAX_DURATION_NANOS, MachineWord, NanError, NoGreatest, NoLeast, NotNanF32, NotNanF64,
    OrderedDomain, OrderedDomainExt, OrderedEndpoint, OrderedRange, OutOfRange, OutOfUniverse,
    Pieces, Poset, ProductRegion, QueryRange, Ranked, Region, Relation, RelationSet, ScopeCarrier,
    ScopeId, ScopeMismatch, Scoped, UpperBounded, UpperEnd, WordCodec, bounded_domain, by_bounds,
    by_endpoint_bounds, duration_from_u128_nanos, identity_encoding, newtype_codec, newtype_domain,
};
use frost_test_support::contracts::ContractScope;
use frost_test_support::{
    assert_frost_domain, assert_frost_iter, assert_frost_set_laws, assert_frost_value,
};

fn qr_empty<V: IntervalKey, R: QueryRange<V>>(r: &R) -> bool {
    r.is_empty_query()
}

fn qr_has<V: IntervalKey, R: QueryRange<V>>(r: &R, w: &V::Word) -> bool {
    r.contains_word(w)
}

fn domain_scope(name: &'static str) -> ContractScope {
    ContractScope::new("frost-domain", name)
}

// ---------------------------------------------------------------------------
// Local helper domains exercising side-bit, unbounded, cyclic, and finite paths
// ---------------------------------------------------------------------------

/// Dense side-bit carrier (`USES_SIDE_BITS = true`) over rational-like keys so
/// `Cut::Above` survives canonicalization in `Cut`, `Interval`, and `QueryRange`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct DenseKey(u16);

impl Domain for DenseKey {}
impl WordCodec for DenseKey {
    identity_encoding!();
}
impl OrderedDomain for DenseKey {
    type Density = Dense;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl DenseDomain for DenseKey {}
impl DomainQuery<Self> for DenseKey {
    fn cmp_word(word: &Self, query: &Self) -> Ordering {
        word.cmp(query)
    }
    fn is_min_query(_query: &Self) -> bool {
        false
    }
    fn is_max_query(_query: &Self) -> bool {
        false
    }
    fn is_cover_word(_word: &Self, _query: &Self) -> bool {
        false
    }
    fn is_cover_query(_lo: &Self, _hi: &Self) -> bool {
        false
    }
}

/// Unbounded discrete carrier (`Lower = NoLeast`, `Upper = NoGreatest`) over
/// `i8` with `pred(i8::MIN) = None` and `succ(i8::MAX) = None`, used to test
/// `NoLeast`/`NoGreatest` `Interval::{first, last}` and `OutOfUniverse::point_witness`
/// fallback to `last()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct UnboundedDisc(i8);

impl Domain for UnboundedDisc {}
impl OrderedDomain for UnboundedDisc {
    type Density = Discrete;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl CoveredDomain for UnboundedDisc {
    fn succ(&self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}
impl DiscreteDomain for UnboundedDisc {
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(1).map(Self)
    }
}

/// 64-element finite domain (`0..64`) for `assert_frost_set_laws!` on `FiniteSet`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Fin64(u8);

impl Fin64 {
    fn new(v: u8) -> Self {
        assert!(v < 64);
        Self(v)
    }
}

impl Domain for Fin64 {}
impl FiniteDomain for Fin64 {
    const CARDINALITY: usize = 64;
    fn index(&self) -> usize {
        usize::from(self.0)
    }
    fn from_index(i: usize) -> Option<Self> {
        (i < 64).then(|| Self(u8::try_from(i).expect("i < 64")))
    }
}

/// 128-element finite domain (`0..128`) exercising `FiniteSet::MASK == u128::MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Fin128(u8);

impl Domain for Fin128 {}
impl FiniteDomain for Fin128 {
    const CARDINALITY: usize = 128;
    fn index(&self) -> usize {
        usize::from(self.0)
    }
    fn from_index(i: usize) -> Option<Self> {
        (i < 128).then(|| Self(u8::try_from(i).expect("i < 128")))
    }
}

/// Wrapper exercising the default `BooleanRegion::{symmetric_difference, complement_in}`
/// implementations directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DefaultBoolRegion(FiniteSet<Fin64>);

impl Region for DefaultBoolRegion {
    type Value = Fin64;
    fn empty() -> Self {
        Self(FiniteSet::empty())
    }
    fn all() -> Self {
        Self(FiniteSet::all())
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn is_all(&self) -> bool {
        self.0.is_all()
    }
    fn contains(&self, v: &Fin64) -> bool {
        self.0.contains(v)
    }
    fn is_superset(&self, other: &Self) -> bool {
        self.0.is_superset(&other.0)
    }
    fn intersection(&self, other: &Self) -> Self {
        Self(self.0.intersection(other.0))
    }
}

impl BooleanRegion for DefaultBoolRegion {
    fn union(&self, other: &Self) -> Self {
        Self(self.0.union(other.0))
    }
    fn difference(&self, other: &Self) -> Self {
        Self(self.0.difference(other.0))
    }
    fn complement(&self) -> Self {
        Self(self.0.complement())
    }
}

bounded_domain!(
    /// 8-element cyclic clock domain `0..=7`.
    struct Mod8(u8) in 0..=7
);

impl CyclicDomain for Mod8 {}

/// Restricted universe scope exercising default `ScopeCarrier::{covers, complement_within}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RestrictedScope(FiniteSet<Fin64>);

impl ScopeId for RestrictedScope {}
impl ScopeCarrier<FiniteSet<Fin64>> for RestrictedScope {
    fn carrier(&self) -> FiniteSet<Fin64> {
        self.0
    }
}

// ---------------------------------------------------------------------------
// Generic conformance helpers for Discrete + DomainQuery + AffineDomain
// ---------------------------------------------------------------------------

#[allow(
    clippy::too_many_lines,
    reason = "comprehensive per-domain query and affine conformance helper"
)]
fn check_discrete_domain_query<V>(
    name: &'static str,
    samples: &[V],
    invalid_words: &[V::Word],
    exp_pred: impl Fn(&V) -> Option<V>,
    exp_succ: impl Fn(&V) -> Option<V>,
) where
    V: DiscreteDomain + LowerBounded + UpperBounded + WordCodec + DomainQuery<V> + Ranked + Debug,
    V::Word: Debug,
{
    let scope = domain_scope(name);
    assert_frost_domain!(
        scope: scope,
        step: "discrete_codec",
        samples: samples,
        invalid_words: invalid_words,
        encode: |v: &V| v.encode(),
        decode: |w: &V::Word| V::decode(w).ok_or(()),
        compare_val: Ord::cmp,
        compare_word: Ord::cmp,
        pred: DiscreteDomain::pred,
        succ: CoveredDomain::succ,
        expected_pred: &exp_pred,
        expected_succ: &exp_succ,
    );

    let min_v = V::least();
    let max_v = V::greatest();
    assert!(min_v.is_least());
    assert!(max_v.is_greatest());
    assert!(V::is_min_query(&min_v));
    assert!(V::is_max_query(&max_v));
    assert_eq!(min_v.rank(), 0);
    assert_eq!(min_v.clone().into_word(), min_v.encode());
    assert_eq!(max_v.with_word(Clone::clone), max_v.encode());

    for (i, s) in samples.iter().enumerate() {
        let w = s.encode();
        assert_eq!(V::cmp_word(&w, s), Ordering::Equal);
        assert_eq!(V::is_min_query(s), *s == min_v);
        assert_eq!(V::is_max_query(s), *s == max_v);
        assert!(!V::is_cover_word(&w, s));
        assert!(!V::is_cover_query(s, s));

        if let Some(next) = s.succ() {
            let nw = next.encode();
            assert_eq!(V::cmp_word(&nw, s), Ordering::Greater);
            assert_eq!(V::cmp_word(&w, &next), Ordering::Less);
            assert!(V::is_cover_word(&nw, s));
            assert!(V::is_cover_query(s, &next));
            assert!(!V::is_cover_query(&next, s));
            assert_eq!(next.rank(), s.rank() + 1);
            if let Some(next2) = next.succ() {
                assert!(!V::is_cover_word(&next2.encode(), s));
                assert!(!V::is_cover_query(s, &next2));
            }
        } else {
            assert_eq!(*s, max_v);
            assert!(!V::is_cover_word(&w, s));
        }

        if let Some(prev) = s.pred() {
            assert_eq!(prev.rank() + 1, s.rank());
        } else {
            assert_eq!(*s, min_v);
        }

        for (j, other) in samples.iter().enumerate() {
            assert_eq!(V::cmp_word(&w, other), i.cmp(&j));
        }
    }
}

fn check_affine_u128<V>(samples: &[V], full_measure: Option<u128>)
where
    V: DiscreteDomain
        + LowerBounded
        + UpperBounded
        + WordCodec
        + DomainQuery<V>
        + Ranked
        + AffineDomain<Delta = u128>
        + Debug,
{
    assert_eq!(V::zero_delta(), 0);
    assert_eq!(Interval::<V>::empty().measure(), Some(0));
    assert_eq!(Interval::<V>::all().measure(), full_measure);
    assert_eq!(V::cut_measure(&Cut::Top, &Cut::Bottom), Some(0));

    for (i, a) in samples.iter().enumerate() {
        assert_eq!(V::point_delta(a, a), Some(0));
        assert_eq!(Interval::singleton(a.clone()).measure(), Some(1));
        for (j, b) in samples.iter().enumerate() {
            if i <= j {
                let d = b.rank() - a.rank();
                assert_eq!(V::point_delta(a, b), Some(d));
                let iv = Interval::closed(a.clone(), b.clone());
                assert_eq!(iv.measure(), d.checked_add(1));
                assert_eq!(V::cut_measure(iv.lo(), iv.hi()), d.checked_add(1));
            } else {
                assert_eq!(V::point_delta(a, b), None);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Built-in primitives, NonZero*, char, IP, and alloc String / Vec<u8>
// ---------------------------------------------------------------------------

#[test]
#[allow(
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "covers all core built-in primitive, NonZero, char, and IP domain impls"
)]
fn domain_builtins_primitives_nonzero_char_ip_contract() {
    // Infallible (CARDINALITY == 0)
    assert_eq!(<Infallible as FiniteDomain>::CARDINALITY, 0);
    assert!(Infallible::from_index(0).is_none());
    assert!(Infallible::from_index(1).is_none());

    // Unit `()`
    check_discrete_domain_query("unit", &[()], &[], |&()| None, |&()| None);
    assert_eq!(<() as BoundedCardinality>::CARDINALITY, 1);
    assert_eq!(<() as FiniteDomain>::CARDINALITY, 1);
    assert_eq!(().index(), 0);
    assert_eq!(<() as FiniteDomain>::from_index(0), Some(()));
    assert_eq!(<() as FiniteDomain>::from_index(1), None);
    assert!(().leq(&()));
    assert_eq!(().join(&()), ());
    assert_eq!(().meet(&()), ());
    assert_eq!(<() as BoundedLattice>::bottom(), ());
    assert_eq!(<() as BoundedLattice>::top(), ());

    // `bool`
    check_discrete_domain_query(
        "bool",
        &[false, true],
        &[2, u32::MAX],
        |&b| b.then_some(false),
        |&b| (!b).then_some(true),
    );
    check_affine_u128(&[false, true], Some(2));
    assert_eq!(<bool as FiniteDomain>::CARDINALITY, 2);
    assert_eq!(false.index(), 0);
    assert_eq!(true.index(), 1);
    assert_eq!(bool::from_index(0), Some(false));
    assert_eq!(bool::from_index(1), Some(true));
    assert_eq!(bool::from_index(2), None);
    assert!(false.leq(&false) && false.leq(&true) && !true.leq(&false) && true.leq(&true));
    assert!(false.join(&true));
    assert!(!false.join(&false));
    assert!(!true.meet(&false));
    assert!(true.meet(&true));
    assert!(!<bool as BoundedLattice>::bottom());
    assert!(<bool as BoundedLattice>::top());

    // Unsigned & signed primitives
    let u8s = [0_u8, 1, 127, 254, 255];
    check_discrete_domain_query(
        "u8",
        &u8s,
        &[256, u32::MAX],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&u8s, Some(1 << 8));

    let u16s = [0_u16, 1, 1000, 65534, 65535];
    check_discrete_domain_query(
        "u16",
        &u16s,
        &[65536, u32::MAX],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&u16s, Some(1 << 16));

    let u32s = [0_u32, 1, 1_000_000, u32::MAX - 1, u32::MAX];
    check_discrete_domain_query(
        "u32",
        &u32s,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&u32s, Some(1 << 32));

    let u64s = [0_u64, 1, 1 << 40, u64::MAX - 1, u64::MAX];
    check_discrete_domain_query(
        "u64",
        &u64s,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&u64s, Some(1 << 64));

    let i8s = [i8::MIN, i8::MIN + 1, -1, 0, 1, i8::MAX - 1, i8::MAX];
    check_discrete_domain_query(
        "i8",
        &i8s,
        &[256, u32::MAX],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&i8s, Some(1 << 8));

    let i16s = [i16::MIN, i16::MIN + 1, -1, 0, 1, i16::MAX - 1, i16::MAX];
    check_discrete_domain_query(
        "i16",
        &i16s,
        &[65536, u32::MAX],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&i16s, Some(1 << 16));

    let i32s = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX];
    check_discrete_domain_query(
        "i32",
        &i32s,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&i32s, Some(1 << 32));

    let i64s = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX];
    check_discrete_domain_query(
        "i64",
        &i64s,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&i64s, Some(1 << 64));

    let usizes = [0_usize, 1, 42, usize::MAX - 1, usize::MAX];
    check_discrete_domain_query(
        "usize",
        &usizes,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&usizes, Some((usize::MAX as u128) + 1));

    let isizes = [
        isize::MIN,
        isize::MIN + 1,
        -1,
        0,
        1,
        isize::MAX - 1,
        isize::MAX,
    ];
    check_discrete_domain_query(
        "isize",
        &isizes,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&isizes, Some((usize::MAX as u128) + 1));

    let u128s = [0_u128, 1, 1 << 80, u128::MAX - 1, u128::MAX];
    check_discrete_domain_query(
        "u128",
        &u128s,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&u128s, None);

    let i128s = [i128::MIN, i128::MIN + 1, -1, 0, 1, i128::MAX - 1, i128::MAX];
    check_discrete_domain_query(
        "i128",
        &i128s,
        &[],
        |v| v.checked_sub(1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&i128s, None);

    // NonZero unsigned (all 6 widths)
    let nzu8 = [NonZeroU8::MIN, NonZeroU8::new(2).unwrap(), NonZeroU8::MAX];
    check_discrete_domain_query(
        "NonZeroU8",
        &nzu8,
        &[0, 256, u32::MAX],
        |v| NonZeroU8::new(v.get() - 1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&nzu8, Some(u128::from(u8::MAX)));

    let nzu16 = [
        NonZeroU16::MIN,
        NonZeroU16::new(2).unwrap(),
        NonZeroU16::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroU16",
        &nzu16,
        &[0, 65536, u32::MAX],
        |v| NonZeroU16::new(v.get() - 1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&nzu16, Some(u128::from(u16::MAX)));

    let nzu32 = [
        NonZeroU32::MIN,
        NonZeroU32::new(2).unwrap(),
        NonZeroU32::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroU32",
        &nzu32,
        &[0],
        |v| NonZeroU32::new(v.get() - 1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&nzu32, Some(u128::from(u32::MAX)));

    let nzu64 = [
        NonZeroU64::MIN,
        NonZeroU64::new(2).unwrap(),
        NonZeroU64::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroU64",
        &nzu64,
        &[0],
        |v| NonZeroU64::new(v.get() - 1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&nzu64, Some(u128::from(u64::MAX)));

    let nzusize = [
        NonZeroUsize::MIN,
        NonZeroUsize::new(2).unwrap(),
        NonZeroUsize::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroUsize",
        &nzusize,
        &[0],
        |v| NonZeroUsize::new(v.get() - 1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&nzusize, Some(usize::MAX as u128));

    let nzu128 = [
        NonZeroU128::MIN,
        NonZeroU128::new(2).unwrap(),
        NonZeroU128::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroU128",
        &nzu128,
        &[0],
        |v| NonZeroU128::new(v.get() - 1),
        |v| v.checked_add(1),
    );
    check_affine_u128(&nzu128, Some(u128::MAX));

    // NonZero signed (all 6 widths, explicitly testing the gap across -1 <-> +1)
    let nzi8 = [
        NonZeroI8::MIN,
        NonZeroI8::new(-2).unwrap(),
        NonZeroI8::new(-1).unwrap(),
        NonZeroI8::new(1).unwrap(),
        NonZeroI8::new(2).unwrap(),
        NonZeroI8::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroI8",
        &nzi8,
        &[0x80, 256, u32::MAX],
        |v| match v.get() {
            1 => NonZeroI8::new(-1),
            x => x.checked_sub(1).and_then(NonZeroI8::new),
        },
        |v| match v.get() {
            -1 => NonZeroI8::new(1),
            x => x.checked_add(1).and_then(NonZeroI8::new),
        },
    );
    assert!(!<NonZeroI8 as DomainQuery<NonZeroI8>>::is_cover_word(
        &0x80,
        &NonZeroI8::new(-1).unwrap()
    ));

    let nzi16 = [
        NonZeroI16::MIN,
        NonZeroI16::new(-1).unwrap(),
        NonZeroI16::new(1).unwrap(),
        NonZeroI16::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroI16",
        &nzi16,
        &[0x8000, 65536, u32::MAX],
        |v| match v.get() {
            1 => NonZeroI16::new(-1),
            x => x.checked_sub(1).and_then(NonZeroI16::new),
        },
        |v| match v.get() {
            -1 => NonZeroI16::new(1),
            x => x.checked_add(1).and_then(NonZeroI16::new),
        },
    );

    let nzi32 = [
        NonZeroI32::MIN,
        NonZeroI32::new(-1).unwrap(),
        NonZeroI32::new(1).unwrap(),
        NonZeroI32::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroI32",
        &nzi32,
        &[1 << 31],
        |v| match v.get() {
            1 => NonZeroI32::new(-1),
            x => x.checked_sub(1).and_then(NonZeroI32::new),
        },
        |v| match v.get() {
            -1 => NonZeroI32::new(1),
            x => x.checked_add(1).and_then(NonZeroI32::new),
        },
    );

    let nzi64 = [
        NonZeroI64::MIN,
        NonZeroI64::new(-1).unwrap(),
        NonZeroI64::new(1).unwrap(),
        NonZeroI64::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroI64",
        &nzi64,
        &[1 << 63],
        |v| match v.get() {
            1 => NonZeroI64::new(-1),
            x => x.checked_sub(1).and_then(NonZeroI64::new),
        },
        |v| match v.get() {
            -1 => NonZeroI64::new(1),
            x => x.checked_add(1).and_then(NonZeroI64::new),
        },
    );

    let nzisize = [
        NonZeroIsize::MIN,
        NonZeroIsize::new(-1).unwrap(),
        NonZeroIsize::new(1).unwrap(),
        NonZeroIsize::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroIsize",
        &nzisize,
        &[1 << 63],
        |v| match v.get() {
            1 => NonZeroIsize::new(-1),
            x => x.checked_sub(1).and_then(NonZeroIsize::new),
        },
        |v| match v.get() {
            -1 => NonZeroIsize::new(1),
            x => x.checked_add(1).and_then(NonZeroIsize::new),
        },
    );

    let nzi128 = [
        NonZeroI128::MIN,
        NonZeroI128::new(-1).unwrap(),
        NonZeroI128::new(1).unwrap(),
        NonZeroI128::MAX,
    ];
    check_discrete_domain_query(
        "NonZeroI128",
        &nzi128,
        &[1 << 127],
        |v| match v.get() {
            1 => NonZeroI128::new(-1),
            x => x.checked_sub(1).and_then(NonZeroI128::new),
        },
        |v| match v.get() {
            -1 => NonZeroI128::new(1),
            x => x.checked_add(1).and_then(NonZeroI128::new),
        },
    );

    // `char` (surrogate gap 0xD7FF <-> 0xE000)
    let chars = [
        '\0',
        '\u{1}',
        'A',
        '\u{D7FE}',
        '\u{D7FF}',
        '\u{E000}',
        '\u{E001}',
        '\u{10FFFE}',
        char::MAX,
    ];
    check_discrete_domain_query(
        "char",
        &chars,
        &[0xD800, 0xDFFF, 0x11_0000, u32::MAX],
        |&c| match c {
            '\u{E000}' => Some('\u{D7FF}'),
            x => u32::from(x).checked_sub(1).and_then(char::from_u32),
        },
        |&c| match c {
            '\u{D7FF}' => Some('\u{E000}'),
            x => char::from_u32(u32::from(x) + 1),
        },
    );
    assert!(!<char as DomainQuery<char>>::is_cover_word(
        &0xD800,
        &'\u{D7FF}'
    ));
    assert!(<char as DomainQuery<char>>::is_cover_word(
        &0xE000,
        &'\u{D7FF}'
    ));
    assert!(char::is_cover_query(&'\u{D7FF}', &'\u{E000}'));
    assert_eq!('\u{D7FF}'.rank() + 1, '\u{E000}'.rank());

    // `Ipv4Addr` & `Ipv6Addr`
    let v4s = [
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::new(0, 0, 0, 1),
        Ipv4Addr::LOCALHOST,
        Ipv4Addr::new(255, 255, 255, 254),
        Ipv4Addr::BROADCAST,
    ];
    check_discrete_domain_query(
        "Ipv4Addr",
        &v4s,
        &[],
        |v| u32::from(*v).checked_sub(1).map(Ipv4Addr::from),
        |v| u32::from(*v).checked_add(1).map(Ipv4Addr::from),
    );
    check_affine_u128(&v4s, Some(1 << 32));

    let v6s = [
        Ipv6Addr::UNSPECIFIED,
        Ipv6Addr::LOCALHOST,
        Ipv6Addr::from(1_u128 << 64),
        Ipv6Addr::from(u128::MAX - 1),
        Ipv6Addr::from(u128::MAX),
    ];
    check_discrete_domain_query(
        "Ipv6Addr",
        &v6s,
        &[],
        |v| u128::from(*v).checked_sub(1).map(Ipv6Addr::from),
        |v| u128::from(*v).checked_add(1).map(Ipv6Addr::from),
    );
    check_affine_u128(&v6s, None);
}

#[cfg(feature = "alloc")]
#[test]
fn domain_builtins_alloc_covered_contract() {
    // String (`Covered`, `Lower = Least`, `Upper = NoGreatest`)
    let empty_s = String::least();
    assert!(empty_s.is_least());
    let a = String::from("a");
    assert!(!a.is_least());
    let a0 = a.succ().unwrap();
    assert_eq!(a0, "a\0");
    assert_eq!(a.encode(), "a");
    assert_eq!(String::decode(&a), Some(String::from("a")));
    assert_eq!(a.clone().into_word(), "a");
    assert_eq!(a.with_word(String::len), 1);

    // DomainQuery<String>
    assert_eq!(
        <String as DomainQuery<String>>::cmp_word(&a, &a),
        Ordering::Equal
    );
    assert_eq!(
        <String as DomainQuery<String>>::cmp_word(&empty_s, &a),
        Ordering::Less
    );
    assert_eq!(
        <String as DomainQuery<String>>::cmp_word(&a0, &a),
        Ordering::Greater
    );
    assert!(<String as DomainQuery<String>>::is_min_query(&empty_s));
    assert!(!<String as DomainQuery<String>>::is_min_query(&a));
    assert!(!<String as DomainQuery<String>>::is_max_query(&a));
    assert!(<String as DomainQuery<String>>::is_cover_word(&a0, &a));
    assert!(!<String as DomainQuery<String>>::is_cover_word(&a, &a));
    assert!(<String as DomainQuery<String>>::is_cover_query(&a, &a0));
    assert!(!<String as DomainQuery<String>>::is_cover_query(&a0, &a));

    // DomainQuery<str>
    assert_eq!(
        <String as DomainQuery<str>>::cmp_word(&a, "a"),
        Ordering::Equal
    );
    assert_eq!(
        <String as DomainQuery<str>>::cmp_word(&a, "b"),
        Ordering::Less
    );
    assert!(<String as DomainQuery<str>>::is_min_query(""));
    assert!(!<String as DomainQuery<str>>::is_min_query("a"));
    assert!(!<String as DomainQuery<str>>::is_max_query("z"));
    assert!(<String as DomainQuery<str>>::is_cover_word(&a0, "a"));
    assert!(!<String as DomainQuery<str>>::is_cover_word(&a, "a"));
    assert!(<String as DomainQuery<str>>::is_cover_query("a", "a\0"));
    assert!(!<String as DomainQuery<str>>::is_cover_query("a", "b"));

    // Vec<u8> (`Covered`, `Lower = Least`, `Upper = NoGreatest`)
    let empty_b = Vec::<u8>::least();
    assert!(empty_b.is_least());
    let b = vec![1_u8, 2];
    assert!(!b.is_least());
    let b0 = b.succ().unwrap();
    assert_eq!(b0, vec![1, 2, 0]);
    assert_eq!(b.encode(), vec![1, 2]);
    assert_eq!(Vec::<u8>::decode(&b), Some(vec![1, 2]));
    assert_eq!(b.clone().into_word(), vec![1, 2]);
    assert_eq!(b.with_word(Vec::len), 2);

    // DomainQuery<Vec<u8>>
    assert_eq!(
        <Vec<u8> as DomainQuery<Vec<u8>>>::cmp_word(&b, &b),
        Ordering::Equal
    );
    assert!(<Vec<u8> as DomainQuery<Vec<u8>>>::is_min_query(&empty_b));
    assert!(!<Vec<u8> as DomainQuery<Vec<u8>>>::is_min_query(&b));
    assert!(!<Vec<u8> as DomainQuery<Vec<u8>>>::is_max_query(&b));
    assert!(<Vec<u8> as DomainQuery<Vec<u8>>>::is_cover_word(&b0, &b));
    assert!(!<Vec<u8> as DomainQuery<Vec<u8>>>::is_cover_word(&b, &b));
    assert!(<Vec<u8> as DomainQuery<Vec<u8>>>::is_cover_query(&b, &b0));
    assert!(!<Vec<u8> as DomainQuery<Vec<u8>>>::is_cover_query(&b0, &b));

    // DomainQuery<[u8]>
    assert_eq!(
        <Vec<u8> as DomainQuery<[u8]>>::cmp_word(&b, &[1, 2][..]),
        Ordering::Equal
    );
    assert!(<Vec<u8> as DomainQuery<[u8]>>::is_min_query(&[][..]));
    assert!(!<Vec<u8> as DomainQuery<[u8]>>::is_min_query(&[1][..]));
    assert!(!<Vec<u8> as DomainQuery<[u8]>>::is_max_query(&[255][..]));
    assert!(<Vec<u8> as DomainQuery<[u8]>>::is_cover_word(
        &b0,
        &[1, 2][..]
    ));
    assert!(!<Vec<u8> as DomainQuery<[u8]>>::is_cover_word(
        &b,
        &[1, 2][..]
    ));
    assert!(<Vec<u8> as DomainQuery<[u8]>>::is_cover_query(
        &[1, 2][..],
        &[1, 2, 0][..]
    ));
    assert!(!<Vec<u8> as DomainQuery<[u8]>>::is_cover_query(
        &[1, 2][..],
        &[1, 3][..]
    ));
}

// ---------------------------------------------------------------------------
// 2. Borrowed QueryRange, DomainEndpoint, OrderedEndpoint, OrderedRange
// ---------------------------------------------------------------------------

#[test]
#[allow(
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::items_after_statements,
    clippy::reversed_empty_ranges,
    reason = "exhaustive endpoint/range matrix including intentionally inverted empty ranges"
)]
fn domain_query_range_and_ordered_endpoints_contract() {
    // DomainEndpoint<V> & DomainEndpoint<&V> on u8
    let v5 = 5_u8;
    let r5 = &v5;
    let w6 = 6_u8.encode();
    assert_eq!(*<u8 as DomainEndpoint<u8>>::as_query(&v5), 5);
    assert_eq!(
        <u8 as DomainEndpoint<u8>>::cmp_word(&w6, &v5),
        Ordering::Greater
    );
    assert!(<u8 as DomainEndpoint<u8>>::is_min_endpoint(&0));
    assert!(<u8 as DomainEndpoint<u8>>::is_max_endpoint(&255));
    assert!(<u8 as DomainEndpoint<u8>>::is_cover_word(&w6, &v5));
    assert!(<u8 as DomainEndpoint<u8>>::is_cover_endpoint(&5, &6));

    assert_eq!(*<u8 as DomainEndpoint<&u8>>::as_query(&r5), 5);
    assert_eq!(
        <u8 as DomainEndpoint<&u8>>::cmp_word(&w6, &r5),
        Ordering::Greater
    );
    assert!(<u8 as DomainEndpoint<&u8>>::is_min_endpoint(&&0_u8));
    assert!(<u8 as DomainEndpoint<&u8>>::is_max_endpoint(&&255_u8));
    assert!(<u8 as DomainEndpoint<&u8>>::is_cover_word(&w6, &r5));
    assert!(<u8 as DomainEndpoint<&u8>>::is_cover_endpoint(
        &&5_u8, &&6_u8
    ));

    // ByBounds & ByEndpointBounds inner/into_inner
    let bb = by_bounds::<u8, _>(2_u8..=5_u8);
    assert_eq!(*bb.inner(), 2_u8..=5_u8);
    assert_eq!(bb.into_inner(), 2_u8..=5_u8);
    let beb = by_endpoint_bounds(2_u8..5_u8);
    assert_eq!(*beb.inner(), 2_u8..5_u8);
    assert_eq!(beb.into_inner(), 2_u8..5_u8);

    // Exhaustive matrix over u8: QueryRange on (Bound, Bound), ByBounds, ByEndpointBounds,
    // all 6 std range types, RangeFull, Interval, and &Interval.
    let pts = [0_u8, 1, 2, 3, 254, 255];
    let mut bounds: Vec<Bound<u8>> = vec![Bound::Unbounded];
    for &p in &pts {
        bounds.push(Bound::Included(p));
        bounds.push(Bound::Excluded(p));
    }
    let test_intervals = [
        Interval::empty(),
        Interval::all(),
        Interval::singleton(0_u8),
        Interval::singleton(2_u8),
        Interval::singleton(255_u8),
        Interval::closed(1_u8, 3_u8),
        Interval::at_least(254_u8),
        Interval::at_most(1_u8),
    ];

    for &sb in &bounds {
        for &eb in &bounds {
            let tuple = (sb, eb);
            let canonical = Interval::<u8>::from_bounds(tuple);
            let via_bb = by_bounds::<u8, _>(tuple);
            let via_beb = by_endpoint_bounds(tuple);

            assert_eq!(
                <(_, _) as QueryRange<u8>>::is_empty_query(&tuple),
                canonical.is_empty()
            );
            assert_eq!(qr_empty::<u8, _>(&canonical), canonical.is_empty());
            assert_eq!(qr_empty::<u8, _>(&&canonical), canonical.is_empty());
            assert_eq!(
                <frost_domain::ByBounds<'_, u8, _> as QueryRange<u8>>::is_empty_query(&via_bb),
                canonical.is_empty()
            );
            assert_eq!(
                <frost_domain::ByEndpointBounds<'_, u8, _> as QueryRange<u8>>::is_empty_query(
                    &via_beb
                ),
                canonical.is_empty()
            );

            for &x in &pts {
                let w = x.encode();
                let want = canonical.contains(&x);
                assert_eq!(qr_has::<u8, _>(&tuple, &w), want);
                assert_eq!(qr_has::<u8, _>(&via_bb, &w), want);
                assert_eq!(qr_has::<u8, _>(&via_beb, &w), want);
                assert_eq!(qr_has::<u8, _>(&canonical, &w), want);
                assert_eq!(qr_has::<u8, _>(&&canonical, &w), want);
                assert_eq!(canonical.contains_query(&x), want);
            }

            for iv in &test_intervals {
                let want = canonical.intersects(iv);
                assert_eq!(tuple.intersects_interval(iv), want);
                assert_eq!(via_bb.intersects_interval(iv), want);
                assert_eq!(via_beb.intersects_interval(iv), want);
                assert_eq!(iv.intersects_query(&tuple), want);
                assert_eq!(iv.intersects_query(&via_bb), want);
                assert_eq!(iv.intersects_query(&via_beb), want);
                assert_eq!(canonical.intersects_interval(iv), want);
                assert_eq!(
                    <&Interval<u8> as QueryRange<u8>>::intersects_interval(&(&canonical), iv),
                    want
                );
            }
        }
    }

    // All 6 std range types + RangeFull on QueryRange<u8>
    assert!(!<core::ops::RangeFull as QueryRange<u8>>::is_empty_query(
        &(..)
    ));
    assert!(<core::ops::RangeFull as QueryRange<u8>>::contains_word(
        &(..),
        &42_u8.encode()
    ));
    assert!(
        <core::ops::RangeFull as QueryRange<u8>>::intersects_interval(
            &(..),
            &Interval::singleton(0_u8)
        )
    );
    assert!(
        !<core::ops::RangeFull as QueryRange<u8>>::intersects_interval(
            &(..),
            &Interval::<u8>::empty()
        )
    );
    assert!(!qr_empty::<u8, _>(&(1_u8..3_u8)));
    assert!(qr_empty::<u8, _>(&(3_u8..1_u8)));
    assert!(qr_has::<u8, _>(&(1_u8..3_u8), &2_u8.encode()));
    assert!((1_u8..3_u8).intersects_interval(&Interval::singleton(2_u8)));
    assert!(!qr_empty::<u8, _>(&(1_u8..=3_u8)));
    assert!(qr_has::<u8, _>(&(1_u8..=3_u8), &3_u8.encode()));
    assert!((1_u8..=3_u8).intersects_interval(&Interval::singleton(3_u8)));
    assert!(!qr_empty::<u8, _>(&(1_u8..)));
    assert!(qr_has::<u8, _>(&(1_u8..), &255_u8.encode()));
    assert!((1_u8..).intersects_interval(&Interval::singleton(255_u8)));
    assert!(!qr_empty::<u8, _>(&(..3_u8)));
    assert!(qr_empty::<u8, _>(&(..0_u8)));
    assert!(qr_has::<u8, _>(&(..3_u8), &0_u8.encode()));
    assert!((..3_u8).intersects_interval(&Interval::singleton(2_u8)));
    assert!(!qr_empty::<u8, _>(&(..=3_u8)));
    assert!(qr_has::<u8, _>(&(..=3_u8), &3_u8.encode()));
    assert!((..=3_u8).intersects_interval(&Interval::singleton(3_u8)));

    // Dense side-bit QueryRange + Interval::{contains_word, contains_query, intersects_query}
    // hitting Cut::Above and USES_SIDE_BITS == true branches!
    let d_open = Interval::open(DenseKey(2), DenseKey(5));
    let d_closed = Interval::closed(DenseKey(2), DenseKey(5));
    let d_oc = Interval::open_closed(DenseKey(2), DenseKey(5));
    let d_co = Interval::closed_open(DenseKey(2), DenseKey(5));
    let d_gt = Interval::greater_than(DenseKey(2));
    let d_lt = Interval::less_than(DenseKey(5));
    let d_empty = Interval::<DenseKey>::empty();
    let d_all = Interval::<DenseKey>::all();

    // (Excluded(2), Excluded(3)) is NON-EMPTY on Dense!
    let dense_gap = (Bound::Excluded(DenseKey(2)), Bound::Excluded(DenseKey(3)));
    assert!(!<(_, _) as QueryRange<DenseKey>>::is_empty_query(
        &dense_gap
    ));
    assert!(!<frost_domain::ByBounds<'_, DenseKey, _> as QueryRange<
        DenseKey,
    >>::is_empty_query(&by_bounds::<DenseKey, _>(
        dense_gap
    )));
    assert!(dense_gap.intersects_interval(&Interval::closed_open(DenseKey(1), DenseKey(3))));
    assert!(
        by_bounds::<DenseKey, _>(dense_gap)
            .intersects_interval(&Interval::closed_open(DenseKey(1), DenseKey(3)))
    );
    assert!(!d_open.contains_word(&DenseKey(2)));
    assert!(d_open.contains_word(&DenseKey(3)));
    assert!(!d_open.contains_word(&DenseKey(5)));
    assert!(!d_empty.contains_word(&DenseKey(3)));
    assert!(d_all.contains_word(&DenseKey(3)));
    assert!(d_closed.contains_word(&DenseKey(2)));
    assert!(d_closed.contains_word(&DenseKey(5)));
    assert!(d_open.contains_query(&DenseKey(3)));
    assert!(!d_open.contains_query(&DenseKey(2)));
    assert!(!d_open.contains_query(&DenseKey(5)));
    assert!(!d_empty.contains_query(&DenseKey(3)));
    assert!(d_all.contains_query(&DenseKey(3)));
    assert!(d_closed.contains_query(&DenseKey(2)));
    assert!(d_closed.contains_query(&DenseKey(5)));
    // Exercise Cut::Above in query_bounds_intersects_interval & endpoint_bounds_intersects_interval
    for iv in [
        &d_open, &d_closed, &d_oc, &d_co, &d_gt, &d_lt, &d_empty, &d_all,
    ] {
        let q1 = (Bound::Excluded(DenseKey(2)), Bound::Included(DenseKey(5)));
        let q2 = (Bound::Included(DenseKey(2)), Bound::Excluded(DenseKey(5)));
        let q3 = (Bound::Excluded(DenseKey(5)), Bound::Unbounded);
        let q4 = (Bound::Unbounded, Bound::Excluded(DenseKey(2)));
        for q in [q1, q2, q3, q4] {
            let want = iv.intersects(&Interval::from_bounds(q));
            assert_eq!(q.intersects_interval(iv), want);
            assert_eq!(by_bounds::<DenseKey, _>(q).intersects_interval(iv), want);
            assert_eq!(by_endpoint_bounds(q).intersects_interval(iv), want);
        }
    }

    // Core OrderedEndpoint & OrderedRange (K, &K, RangeFull, all 6 std ranges, ByBounds, ByEndpointBounds)
    let k10 = 10_u32;
    assert_eq!(*<u32 as OrderedEndpoint<u32>>::as_query(&k10), 10);
    assert_eq!(
        <u32 as OrderedEndpoint<u32>>::cmp_endpoint(&12, &10),
        Ordering::Greater
    );
    assert_eq!(*<u32 as OrderedEndpoint<&u32>>::as_query(&&k10), 10);
    assert_eq!(
        <u32 as OrderedEndpoint<&u32>>::cmp_endpoint(&8, &&10),
        Ordering::Less
    );

    assert!(<core::ops::RangeFull as OrderedRange<u32>>::contains_key(
        &(..),
        &10
    ));
    assert!(!<core::ops::RangeFull as OrderedRange<u32>>::is_invalid_bounds(&(..)));
    assert!(<core::ops::Range<u32> as OrderedRange<u32>>::contains_key(
        &(5..15),
        &10
    ));
    assert!(<core::ops::Range<u32> as OrderedRange<u32>>::is_invalid_bounds(&(15..5)));
    assert!(!<core::ops::Range<u32> as OrderedRange<u32>>::is_invalid_bounds(&(5..5)));
    assert!(<core::ops::RangeInclusive<u32> as OrderedRange<u32>>::contains_key(&(5..=10), &10));
    assert!(<core::ops::RangeInclusive<u32> as OrderedRange<u32>>::is_invalid_bounds(&(11..=10)));
    assert!(<core::ops::RangeFrom<u32> as OrderedRange<u32>>::contains_key(&(10..), &10));
    assert!(<core::ops::RangeTo<u32> as OrderedRange<u32>>::contains_key(&(..11), &10));
    assert!(<core::ops::RangeToInclusive<u32> as OrderedRange<u32>>::contains_key(&(..=10), &10));
    let excl_eq = (Bound::Excluded(10_u32), Bound::Excluded(10_u32));
    assert!(<(_, _) as OrderedRange<u32>>::is_invalid_bounds(&excl_eq));
    assert!(
        <frost_domain::ByBounds<'_, u32, _> as OrderedRange<u32>>::is_invalid_bounds(&by_bounds::<
            u32,
            _,
        >(
            excl_eq
        ))
    );
    assert!(
        <frost_domain::ByEndpointBounds<'_, u32, _> as OrderedRange<u32>>::is_invalid_bounds(
            &by_endpoint_bounds(excl_eq)
        )
    );

    let valid_open = (Bound::Excluded(5_u32), Bound::Excluded(15_u32));
    assert!(!<(_, _) as OrderedRange<u32>>::is_invalid_bounds(
        &valid_open
    ));
    assert!(<(_, _) as OrderedRange<u32>>::contains_key(
        &valid_open,
        &10
    ));
    assert!(!<(_, _) as OrderedRange<u32>>::contains_key(
        &valid_open,
        &5
    ));
    assert!(!<(_, _) as OrderedRange<u32>>::contains_key(
        &valid_open,
        &15
    ));
    assert!(
        <frost_domain::ByBounds<'_, u32, _> as OrderedRange<u32>>::contains_key(
            &by_bounds::<u32, _>(valid_open),
            &10
        )
    );
    assert!(
        <frost_domain::ByBounds<'_, u32, _> as OrderedRange<u32>>::contains_key(
            &by_bounds::<u32, _>(5_u32..=15_u32),
            &5
        )
    );
    assert!(
        <frost_domain::ByBounds<'_, u32, _> as OrderedRange<u32>>::contains_key(
            &by_bounds::<u32, _>(..),
            &5
        )
    );
    assert!(
        <frost_domain::ByEndpointBounds<'_, u32, _> as OrderedRange<u32>>::contains_key(
            &by_endpoint_bounds(valid_open),
            &10
        )
    );
    assert!(
        <frost_domain::ByEndpointBounds<'_, u32, _> as OrderedRange<u32>>::contains_key(
            &by_endpoint_bounds(5_u32..=15_u32),
            &15
        )
    );
    assert!(
        <frost_domain::ByEndpointBounds<'_, u32, _> as OrderedRange<u32>>::contains_key(
            &by_endpoint_bounds(..),
            &15
        )
    );
    assert!(
        !<frost_domain::ByEndpointBounds<'_, u32, _> as OrderedRange<u32>>::is_invalid_bounds(
            &by_endpoint_bounds(5_u32..15_u32)
        )
    );

    // alloc DomainEndpoint (&str / &[u8]) & OrderedEndpoint (String, Box, Rc, Cow, Arc)
    #[cfg(feature = "alloc")]
    {
        use std::borrow::Cow;
        use std::rc::Rc;

        // DomainEndpoint<&str> for String
        let s_a0 = String::from("a\0");
        assert_eq!(<String as DomainEndpoint<&str>>::as_query(&"a"), "a");
        assert_eq!(
            <String as DomainEndpoint<&str>>::cmp_word(&s_a0, &"a"),
            Ordering::Greater
        );
        assert!(<String as DomainEndpoint<&str>>::is_min_endpoint(&""));
        assert!(!<String as DomainEndpoint<&str>>::is_max_endpoint(&"z"));
        assert!(<String as DomainEndpoint<&str>>::is_cover_word(&s_a0, &"a"));
        assert!(<String as DomainEndpoint<&str>>::is_cover_endpoint(
            &"a", &"a\0"
        ));
        let str_cover_empty = (Bound::Excluded("a"), Bound::Excluded("a\0"));
        assert!(<(_, _) as QueryRange<String>>::is_empty_query(
            &str_cover_empty
        ));
        assert!(qr_has::<String, _>(&("a".."z"), &s_a0));
        assert!(("a".."z").intersects_interval(&Interval::singleton(String::from("m"))));

        // DomainEndpoint<&[u8]> for Vec<u8>
        let v_a0 = vec![1_u8, 0];
        let p1: &[u8] = &[1];
        let p10: &[u8] = &[1, 0];
        let p_empty: &[u8] = &[];
        assert_eq!(<Vec<u8> as DomainEndpoint<&[u8]>>::as_query(&p1), p1);
        assert_eq!(
            <Vec<u8> as DomainEndpoint<&[u8]>>::cmp_word(&v_a0, &p1),
            Ordering::Greater
        );
        assert!(<Vec<u8> as DomainEndpoint<&[u8]>>::is_min_endpoint(
            &p_empty
        ));
        assert!(!<Vec<u8> as DomainEndpoint<&[u8]>>::is_max_endpoint(&p1));
        assert!(<Vec<u8> as DomainEndpoint<&[u8]>>::is_cover_word(
            &v_a0, &p1
        ));
        assert!(<Vec<u8> as DomainEndpoint<&[u8]>>::is_cover_endpoint(
            &p1, &p10
        ));
        let bytes_cover_empty = (Bound::Excluded(p1), Bound::Excluded(p10));
        assert!(<(_, _) as QueryRange<Vec<u8>>>::is_empty_query(
            &bytes_cover_empty
        ));

        // OrderedEndpoint for str smart pointers
        fn check_str_oe<K: for<'e> OrderedEndpoint<&'e str, Query = str>>(k: &K) {
            assert_eq!(K::as_query(&"m"), "m");
            assert_eq!(k.cmp_endpoint(&"m"), Ordering::Equal);
            assert!(("a".."z").contains_key(k));
            assert!(!<core::ops::Range<&str> as OrderedRange<K>>::is_invalid_bounds(&("a".."z")));
        }
        check_str_oe(&String::from("m"));
        check_str_oe(&Box::<str>::from("m"));
        check_str_oe(&Rc::<str>::from("m"));
        check_str_oe(&Cow::Borrowed("m"));

        // OrderedEndpoint for [u8] smart pointers
        fn check_bytes_oe<K: for<'e> OrderedEndpoint<&'e [u8], Query = [u8]>>(k: &K) {
            let mid: &[u8] = b"m";
            let lo: &[u8] = b"a";
            let hi: &[u8] = b"z";
            assert_eq!(K::as_query(&mid), mid);
            assert_eq!(k.cmp_endpoint(&mid), Ordering::Equal);
            assert!((lo..hi).contains_key(k));
        }
        check_bytes_oe(&b"m".to_vec());
        check_bytes_oe(&Box::<[u8]>::from(&b"m"[..]));
        check_bytes_oe(&Rc::<[u8]>::from(&b"m"[..]));
        check_bytes_oe(&Cow::Borrowed(&b"m"[..]));

        // OrderedEndpoint for generic T smart pointers
        fn check_u32_oe<K: for<'e> OrderedEndpoint<&'e u32, Query = u32>>(k: &K) {
            assert_eq!(*K::as_query(&&5_u32), 5);
            assert_eq!(k.cmp_endpoint(&&5_u32), Ordering::Equal);
            assert!((&1_u32..&9_u32).contains_key(k));
        }
        check_u32_oe(&Box::new(5_u32));
        check_u32_oe(&Rc::new(5_u32));
        check_u32_oe(&Cow::Borrowed(&5_u32));

        #[cfg(target_has_atomic = "ptr")]
        {
            use std::sync::Arc;
            check_str_oe(&Arc::<str>::from("m"));
            check_bytes_oe(&Arc::<[u8]>::from(&b"m"[..]));
            check_u32_oe(&Arc::new(5_u32));
        }
    }

    // std OrderedEndpoint (Path, OsStr, CStr + Box/Rc/Cow/Arc)
    #[cfg(feature = "std")]
    {
        use std::borrow::Cow;
        use std::ffi::{CStr, CString, OsStr, OsString};
        use std::path::{Path, PathBuf};
        use std::rc::Rc;

        fn check_path_oe<K: for<'e> OrderedEndpoint<&'e Path, Query = Path>>(k: &K) {
            let p = Path::new("m");
            assert_eq!(K::as_query(&p), p);
            assert_eq!(k.cmp_endpoint(&p), Ordering::Equal);
            assert!((Path::new("a")..Path::new("z")).contains_key(k));
        }
        let pb = PathBuf::from("m");
        check_path_oe(&pb);
        check_path_oe(&pb.clone().into_boxed_path());
        check_path_oe(&Rc::<Path>::from(Path::new("m")));
        check_path_oe(&Cow::Borrowed(Path::new("m")));

        fn check_os_oe<K: for<'e> OrderedEndpoint<&'e OsStr, Query = OsStr>>(k: &K) {
            let o = OsStr::new("m");
            assert_eq!(K::as_query(&o), o);
            assert_eq!(k.cmp_endpoint(&o), Ordering::Equal);
            assert!((OsStr::new("a")..OsStr::new("z")).contains_key(k));
        }
        let os = OsString::from("m");
        check_os_oe(&os);
        check_os_oe(&os.clone().into_boxed_os_str());
        check_os_oe(&Rc::<OsStr>::from(OsStr::new("m")));
        check_os_oe(&Cow::Borrowed(OsStr::new("m")));

        fn check_cstr_oe<K: for<'e> OrderedEndpoint<&'e CStr, Query = CStr>>(k: &K) {
            let c = c"m";
            assert_eq!(K::as_query(&c), c);
            assert_eq!(k.cmp_endpoint(&c), Ordering::Equal);
            assert!((c"a"..c"z").contains_key(k));
        }
        let cs = CString::new("m").unwrap();
        check_cstr_oe(&cs);
        check_cstr_oe(&cs.clone().into_boxed_c_str());
        check_cstr_oe(&Rc::<CStr>::from(c"m"));
        check_cstr_oe(&Cow::Borrowed(c"m"));

        #[cfg(target_has_atomic = "ptr")]
        {
            use std::sync::Arc;
            check_path_oe(&Arc::<Path>::from(Path::new("m")));
            check_os_oe(&Arc::<OsStr>::from(OsStr::new("m")));
            check_cstr_oe(&Arc::<CStr>::from(c"m"));
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Temporal domains: core Duration, EpochNanos, std SystemTime / Instant
// ---------------------------------------------------------------------------

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers Duration, EpochNanos, SystemTime, and Instant temporal domains"
)]
fn domain_temporal_core_and_std_contract() {
    assert_eq!(duration_from_u128_nanos(0), Some(Duration::ZERO));
    assert_eq!(
        duration_from_u128_nanos(1_000_000_005),
        Some(Duration::new(1, 5))
    );
    assert_eq!(
        duration_from_u128_nanos(MAX_DURATION_NANOS),
        Some(Duration::MAX)
    );
    assert_eq!(duration_from_u128_nanos(MAX_DURATION_NANOS + 1), None);
    assert_eq!(duration_from_u128_nanos(u128::MAX), None);

    let durs = [
        Duration::ZERO,
        Duration::from_nanos(1),
        Duration::from_secs(1),
        Duration::MAX.checked_sub(Duration::from_nanos(1)).unwrap(),
        Duration::MAX,
    ];
    check_discrete_domain_query(
        "Duration",
        &durs,
        &[MAX_DURATION_NANOS + 1, u128::MAX],
        |d| d.checked_sub(Duration::from_nanos(1)),
        |d| d.checked_add(Duration::from_nanos(1)),
    );
    assert_eq!(Duration::zero_delta(), Duration::ZERO);
    assert_eq!(
        Duration::point_delta(&Duration::from_secs(1), &Duration::from_secs(3)),
        Some(Duration::from_secs(2))
    );
    assert_eq!(
        Duration::point_delta(&Duration::from_secs(3), &Duration::from_secs(1)),
        None
    );
    assert_eq!(
        Interval::closed(Duration::ZERO, Duration::from_nanos(9)).measure(),
        Some(Duration::from_nanos(10))
    );
    assert_eq!(Interval::<Duration>::all().measure(), None);

    // EpochNanos
    let e0 = EpochNanos::new(0);
    assert_eq!(e0.get(), 0);
    assert_eq!(e0, EpochNanos::UNIX_EPOCH);
    assert_eq!(
        e0.checked_add_duration(Duration::from_nanos(5)),
        Some(EpochNanos::new(5))
    );
    assert_eq!(
        e0.checked_sub_duration(Duration::from_nanos(5)),
        Some(EpochNanos::new(-5))
    );
    assert_eq!(
        EpochNanos::MAX.checked_add_duration(Duration::from_nanos(1)),
        None
    );
    assert_eq!(
        EpochNanos::MIN.checked_sub_duration(Duration::from_nanos(1)),
        None
    );
    // Duration exceeding i128::MAX nanos (MAX_DURATION_NANOS < 2^127? No: 1.84e28 < 1.7e38, so
    // checked_add/sub overflow on EpochNanos::MAX / MIN handles both branches cleanly).
    let epochs = [
        EpochNanos::MIN,
        EpochNanos::new(i128::MIN + 1),
        EpochNanos::new(-1),
        EpochNanos::UNIX_EPOCH,
        EpochNanos::new(1),
        EpochNanos::new(i128::MAX - 1),
        EpochNanos::MAX,
    ];
    check_discrete_domain_query(
        "EpochNanos",
        &epochs,
        &[],
        |e| e.get().checked_sub(1).map(EpochNanos::new),
        |e| e.get().checked_add(1).map(EpochNanos::new),
    );
    assert_eq!(EpochNanos::zero_delta(), Duration::ZERO);
    assert_eq!(
        EpochNanos::point_delta(&EpochNanos::new(-5), &EpochNanos::new(5)),
        Some(Duration::from_nanos(10))
    );
    assert_eq!(
        EpochNanos::point_delta(&EpochNanos::new(5), &EpochNanos::new(-5)),
        None
    );
    assert_eq!(
        EpochNanos::point_delta(&EpochNanos::MIN, &EpochNanos::MAX),
        None
    );
    assert_eq!(
        Interval::closed(EpochNanos::new(-2), EpochNanos::new(2)).measure(),
        Some(Duration::from_nanos(5))
    );
    assert_eq!(Interval::<EpochNanos>::all().measure(), None);

    // std: SystemTime, Instant, EpochNanosError
    #[cfg(feature = "std")]
    {
        use frost_domain::EpochNanosError;
        use std::time::{Instant, SystemTime};

        assert_ne!(format!("{EpochNanosError}"), "");
        let _: &dyn core::error::Error = &EpochNanosError;

        let t0 = SystemTime::UNIX_EPOCH;
        let t_pos = t0 + Duration::from_secs(10);
        let t_neg = t0 - Duration::from_secs(10);
        assert_eq!(EpochNanos::try_from(t0), Ok(EpochNanos::UNIX_EPOCH));
        assert_eq!(
            EpochNanos::try_from(t_pos),
            Ok(EpochNanos::new(10_000_000_000))
        );
        assert_eq!(
            EpochNanos::try_from(t_neg),
            Ok(EpochNanos::new(-10_000_000_000))
        );
        assert_eq!(SystemTime::try_from(EpochNanos::UNIX_EPOCH), Ok(t0));
        assert_eq!(
            SystemTime::try_from(EpochNanos::new(10_000_000_000)),
            Ok(t_pos)
        );
        assert_eq!(
            SystemTime::try_from(EpochNanos::new(-10_000_000_000)),
            Ok(t_neg)
        );
        assert_eq!(SystemTime::try_from(EpochNanos::MAX), Err(EpochNanosError));
        assert_eq!(SystemTime::try_from(EpochNanos::MIN), Err(EpochNanosError));

        // SystemTime WordCodec + DomainQuery
        assert_eq!(t0.encode(), t0);
        assert_eq!(SystemTime::decode(&t0), Some(t0));
        assert_eq!(t0.into_word(), t0);
        assert_eq!(t0.with_word(|w| *w), t0);
        assert_eq!(
            <SystemTime as DomainQuery<SystemTime>>::cmp_word(&t0, &t_pos),
            Ordering::Less
        );
        assert!(!SystemTime::is_min_query(&t0));
        assert!(!SystemTime::is_max_query(&t0));
        assert!(!<SystemTime as DomainQuery<SystemTime>>::is_cover_word(
            &t_pos, &t0
        ));
        assert!(!SystemTime::is_cover_query(&t0, &t_pos));
        let st_iv = Interval::closed(t_neg, t_pos);
        assert!(st_iv.contains(&t0));
        assert!(st_iv.contains_query(&t0));
        assert!(st_iv.intersects_query(&(t0..)));

        // Instant WordCodec + DomainQuery
        let i0 = Instant::now();
        let i1 = i0 + Duration::from_millis(5);
        assert_eq!(i0.encode(), i0);
        assert_eq!(Instant::decode(&i0), Some(i0));
        assert_eq!(i0.into_word(), i0);
        assert_eq!(i0.with_word(|w| *w), i0);
        assert_eq!(
            <Instant as DomainQuery<Instant>>::cmp_word(&i0, &i1),
            Ordering::Less
        );
        assert!(!Instant::is_min_query(&i0));
        assert!(!Instant::is_max_query(&i0));
        assert!(!<Instant as DomainQuery<Instant>>::is_cover_word(&i1, &i0));
        assert!(!Instant::is_cover_query(&i0, &i1));
        assert!(Interval::closed(i0, i1).contains_query(&i0));
    }
}

// ---------------------------------------------------------------------------
// 4. Optional temporal domains: jiff-0_2 and time-0_3
// ---------------------------------------------------------------------------

#[cfg(feature = "jiff-0_2")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers all five jiff temporal domains"
)]
fn domain_jiff_query_and_affine_contract() {
    use frost_domain::backend::jiff::{
        SignedDuration, Timestamp,
        civil::{Date, DateTime, Time},
    };

    let dates = [
        Date::MIN,
        Date::constant(1969, 12, 31),
        Date::constant(1970, 1, 1),
        Date::constant(2024, 2, 28),
        Date::constant(2024, 2, 29),
        Date::constant(2024, 3, 1),
        Date::MAX,
    ];
    check_discrete_domain_query(
        "jiff::Date",
        &dates,
        &[8_000_000, u32::MAX],
        |d| d.yesterday().ok(),
        |d| d.tomorrow().ok(),
    );
    assert_eq!(Date::zero_delta(), Duration::ZERO);
    assert_eq!(
        Date::point_delta(&Date::constant(2024, 2, 28), &Date::constant(2024, 3, 1)),
        Some(Duration::from_hours(48))
    );
    assert_eq!(
        Date::point_delta(&Date::constant(2024, 3, 1), &Date::constant(2024, 2, 28)),
        None
    );
    assert_eq!(
        Interval::closed(Date::constant(2024, 2, 28), Date::constant(2024, 3, 1)).measure(),
        Some(Duration::from_hours(72))
    );

    let times = [
        Time::MIN,
        Time::constant(0, 0, 0, 1),
        Time::constant(12, 34, 56, 789),
        Time::constant(23, 59, 59, 999_999_998),
        Time::MAX,
    ];
    check_discrete_domain_query(
        "jiff::Time",
        &times,
        &[86_400_000_000_000, u64::MAX],
        |t| t.encode().checked_sub(1).and_then(|w| Time::decode(&w)),
        |t| Time::decode(&(t.encode() + 1)),
    );
    assert_eq!(Time::zero_delta(), Duration::ZERO);
    assert_eq!(
        Time::point_delta(&Time::MIN, &Time::constant(0, 0, 1, 0)),
        Some(Duration::from_secs(1))
    );
    assert_eq!(Time::point_delta(&Time::MAX, &Time::MIN), None);
    assert_eq!(
        Interval::closed(Time::MIN, Time::constant(0, 0, 0, 9)).measure(),
        Some(Duration::from_nanos(10))
    );

    let ts = [
        Timestamp::MIN,
        Timestamp::UNIX_EPOCH,
        Timestamp::from_second(1_700_000_000).unwrap(),
        Timestamp::MAX,
    ];
    check_discrete_domain_query(
        "jiff::Timestamp",
        &ts,
        &[u128::MAX],
        |t| t.checked_sub(SignedDuration::from_nanos(1)).ok(),
        |t| t.checked_add(SignedDuration::from_nanos(1)).ok(),
    );
    assert_eq!(Timestamp::zero_delta(), Duration::ZERO);
    assert_eq!(
        Timestamp::point_delta(&Timestamp::UNIX_EPOCH, &Timestamp::from_second(10).unwrap()),
        Some(Duration::from_secs(10))
    );
    assert_eq!(
        Timestamp::point_delta(&Timestamp::MAX, &Timestamp::MIN),
        None
    );
    assert_eq!(
        Interval::singleton(Timestamp::UNIX_EPOCH).measure(),
        Some(Duration::from_nanos(1))
    );

    let dts = [
        DateTime::MIN,
        Date::constant(2024, 2, 29).to_datetime(Time::MAX),
        Date::constant(2024, 3, 1).to_datetime(Time::MIN),
        DateTime::MAX,
    ];
    check_discrete_domain_query(
        "jiff::DateTime",
        &dts,
        &[u128::MAX],
        |dt| dt.checked_sub(SignedDuration::from_nanos(1)).ok(),
        |dt| dt.checked_add(SignedDuration::from_nanos(1)).ok(),
    );
    assert_eq!(DateTime::zero_delta(), Duration::ZERO);
    assert_eq!(
        DateTime::point_delta(&dts[1], &dts[2]),
        Some(Duration::from_nanos(1))
    );
    assert_eq!(DateTime::point_delta(&dts[2], &dts[1]), None);
    assert_eq!(
        Interval::closed(dts[1], dts[2]).measure(),
        Some(Duration::from_nanos(2))
    );

    let sdurs = [
        SignedDuration::MIN,
        SignedDuration::from_nanos(-1),
        SignedDuration::ZERO,
        SignedDuration::from_nanos(1),
        SignedDuration::MAX,
    ];
    check_discrete_domain_query(
        "jiff::SignedDuration",
        &sdurs,
        &[u128::MAX],
        |d| d.checked_sub(SignedDuration::from_nanos(1)),
        |d| d.checked_add(SignedDuration::from_nanos(1)),
    );
    assert_eq!(SignedDuration::zero_delta(), Duration::ZERO);
    assert_eq!(
        SignedDuration::point_delta(
            &SignedDuration::from_secs(-2),
            &SignedDuration::from_secs(3)
        ),
        Some(Duration::from_secs(5))
    );
    assert_eq!(
        SignedDuration::point_delta(
            &SignedDuration::from_secs(3),
            &SignedDuration::from_secs(-2)
        ),
        None
    );
    assert_eq!(
        Interval::closed(SignedDuration::ZERO, SignedDuration::from_nanos(4)).measure(),
        Some(Duration::from_nanos(5))
    );
}

#[cfg(feature = "time-0_3")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers all five time-0_3 temporal domains"
)]
fn domain_time_query_and_affine_contract() {
    use frost_domain::backend::time::{
        Date, Duration as TimeDuration, Month, PrimitiveDateTime, Time, UtcDateTime,
    };

    let d_leap = Date::from_calendar_date(2024, Month::February, 29).unwrap();
    let d_next = Date::from_calendar_date(2024, Month::March, 1).unwrap();
    let dates = [
        Date::MIN,
        Date::from_calendar_date(1970, Month::January, 1).unwrap(),
        d_leap,
        d_next,
        Date::MAX,
    ];
    check_discrete_domain_query(
        "time::Date",
        &dates,
        &[0, u32::MAX],
        |d| d.previous_day(),
        |d| d.next_day(),
    );
    assert_eq!(Date::zero_delta(), Duration::ZERO);
    assert_eq!(
        Date::point_delta(&d_leap, &d_next),
        Some(Duration::from_hours(24))
    );
    assert_eq!(Date::point_delta(&d_next, &d_leap), None);
    assert_eq!(
        Interval::closed(d_leap, d_next).measure(),
        Some(Duration::from_hours(48))
    );

    let times = [
        Time::MIDNIGHT,
        Time::from_hms_nano(0, 0, 0, 1).unwrap(),
        Time::from_hms_nano(12, 34, 56, 789).unwrap(),
        Time::MAX,
    ];
    check_discrete_domain_query(
        "time::Time",
        &times,
        &[86_400_000_000_000, u64::MAX],
        |t| t.encode().checked_sub(1).and_then(|w| Time::decode(&w)),
        |t| Time::decode(&(t.encode() + 1)),
    );
    assert_eq!(Time::zero_delta(), Duration::ZERO);
    assert_eq!(
        Time::point_delta(&Time::MIDNIGHT, &Time::from_hms_nano(0, 0, 1, 0).unwrap()),
        Some(Duration::from_secs(1))
    );
    assert_eq!(Time::point_delta(&Time::MAX, &Time::MIDNIGHT), None);
    assert_eq!(
        Interval::closed(Time::MIDNIGHT, Time::from_hms_nano(0, 0, 0, 9).unwrap()).measure(),
        Some(Duration::from_nanos(10))
    );

    let pdts = [
        PrimitiveDateTime::MIN,
        PrimitiveDateTime::new(d_leap, Time::MAX),
        PrimitiveDateTime::new(d_next, Time::MIDNIGHT),
        PrimitiveDateTime::MAX,
    ];
    check_discrete_domain_query(
        "time::PrimitiveDateTime",
        &pdts,
        &[0, u128::MAX],
        |dt| dt.checked_sub(TimeDuration::NANOSECOND),
        |dt| dt.checked_add(TimeDuration::NANOSECOND),
    );
    assert_eq!(PrimitiveDateTime::zero_delta(), Duration::ZERO);
    assert_eq!(
        PrimitiveDateTime::point_delta(&pdts[1], &pdts[2]),
        Some(Duration::from_nanos(1))
    );
    assert_eq!(PrimitiveDateTime::point_delta(&pdts[2], &pdts[1]), None);
    assert_eq!(
        Interval::closed(pdts[1], pdts[2]).measure(),
        Some(Duration::from_nanos(2))
    );

    let udts = [
        UtcDateTime::MIN,
        UtcDateTime::new(d_leap, Time::MAX),
        UtcDateTime::new(d_next, Time::MIDNIGHT),
        UtcDateTime::MAX,
    ];
    check_discrete_domain_query(
        "time::UtcDateTime",
        &udts,
        &[0, u128::MAX],
        |dt| dt.checked_sub(TimeDuration::NANOSECOND),
        |dt| dt.checked_add(TimeDuration::NANOSECOND),
    );
    assert_eq!(UtcDateTime::zero_delta(), Duration::ZERO);
    assert_eq!(
        UtcDateTime::point_delta(&udts[1], &udts[2]),
        Some(Duration::from_nanos(1))
    );
    assert_eq!(UtcDateTime::point_delta(&udts[2], &udts[1]), None);
    assert_eq!(
        Interval::closed(udts[1], udts[2]).measure(),
        Some(Duration::from_nanos(2))
    );

    let tdurs = [
        TimeDuration::MIN,
        TimeDuration::nanoseconds(-1),
        TimeDuration::ZERO,
        TimeDuration::nanoseconds(1),
        TimeDuration::MAX,
    ];
    check_discrete_domain_query(
        "time::Duration",
        &tdurs,
        &[u128::MAX],
        |d| d.checked_sub(TimeDuration::NANOSECOND),
        |d| d.checked_add(TimeDuration::NANOSECOND),
    );
    assert_eq!(TimeDuration::zero_delta(), Duration::ZERO);
    assert_eq!(
        TimeDuration::point_delta(&TimeDuration::seconds(-1), &TimeDuration::seconds(2)),
        Some(Duration::from_secs(3))
    );
    assert_eq!(
        TimeDuration::point_delta(&TimeDuration::seconds(2), &TimeDuration::seconds(-1)),
        None
    );
    assert_eq!(
        Interval::closed(TimeDuration::ZERO, TimeDuration::nanoseconds(4)).measure(),
        Some(Duration::from_nanos(5))
    );
}

// ---------------------------------------------------------------------------
// 5. Macros: newtype_codec!, newtype_domain! (all 4 forms), bounded_domain!
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct OpaqueId(u16);
newtype_codec!(OpaqueId(u16));

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct OrderId(u16);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct WrappedChar(char);
newtype_domain!(OrderId(u16), WrappedChar(char));

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct WrappedDense(DenseKey);
newtype_domain!(WrappedDense(DenseKey): dense);

#[cfg(feature = "alloc")]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct WrappedLabel(String);
#[cfg(feature = "alloc")]
newtype_domain!(WrappedLabel(String): covered);

#[cfg(feature = "std")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct WrappedSysTime(std::time::SystemTime);
#[cfg(feature = "std")]
newtype_domain!(WrappedSysTime(std::time::SystemTime): continuum);

bounded_domain!(
    #[doc = "Signed Celsius range"]
    #[cfg(not(target_os = "none"))]
    TempC(i16) in -40..=125
);
bounded_domain!(OnlySeven(u8) in 7..=7);
bounded_domain!(ExactU64(u64) in 0..=u64::MAX);
bounded_domain!(AboveU128(u128) in 1..=u128::MAX);
bounded_domain!(FullU128Bound(u128) in 0..=u128::MAX);

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers newtype_codec!, all four newtype_domain! forms, and bounded_domain!"
)]
fn domain_macros_newtype_and_bounded_contract() {
    // newtype_codec!
    let oid = OpaqueId(42);
    assert_eq!(oid.encode(), 42_u32);
    assert_eq!(OpaqueId::decode(&42), Some(oid));
    assert_eq!(OpaqueId::decode(&70_000), None);
    assert_eq!(oid.into_word(), 42);
    assert_eq!(oid.with_word(|w| *w), 42);

    // newtype_domain! discrete (CoverPreserving + non-CoverPreserving)
    let oids = [OrderId(0), OrderId(1), OrderId(500), OrderId(u16::MAX)];
    check_discrete_domain_query(
        "newtype_domain!OrderId",
        &oids,
        &[65536, u32::MAX],
        |v| v.0.checked_sub(1).map(OrderId),
        |v| v.0.checked_add(1).map(OrderId),
    );
    assert_eq!(<OrderId as BoundedCardinality>::CARDINALITY, 65536);

    let wchars = [
        WrappedChar('\0'),
        WrappedChar('\u{D7FF}'),
        WrappedChar('\u{E000}'),
        WrappedChar(char::MAX),
    ];
    check_discrete_domain_query(
        "newtype_domain!WrappedChar",
        &wchars,
        &[0xD800, 0x11_0000],
        |v| v.0.pred().map(WrappedChar),
        |v| v.0.succ().map(WrappedChar),
    );

    // newtype_domain! dense
    let wd1 = WrappedDense(DenseKey(1));
    let wd2 = WrappedDense(DenseKey(2));
    assert_eq!(wd1.encode(), DenseKey(1));
    assert_eq!(WrappedDense::decode(&DenseKey(1)), Some(wd1));
    assert_eq!(wd1.into_word(), DenseKey(1));
    assert_eq!(wd1.with_word(|w| *w), DenseKey(1));
    assert_eq!(
        <WrappedDense as DomainQuery<WrappedDense>>::cmp_word(&DenseKey(1), &wd2),
        Ordering::Less
    );
    assert!(!WrappedDense::is_min_query(&wd1));
    assert!(!WrappedDense::is_max_query(&wd1));
    assert!(!<WrappedDense as DomainQuery<WrappedDense>>::is_cover_word(
        &DenseKey(2),
        &wd1
    ));
    assert!(!WrappedDense::is_cover_query(&wd1, &wd2));

    // newtype_domain! covered (alloc)
    #[cfg(feature = "alloc")]
    {
        let wl_min = WrappedLabel::least();
        assert!(wl_min.is_least());
        let wl = WrappedLabel(String::from("hi"));
        assert!(!wl.is_least());
        let wl_next = wl.succ().unwrap();
        assert_eq!(wl_next.0, "hi\0");
        assert_eq!(wl.encode(), "hi");
        assert_eq!(WrappedLabel::decode(&String::from("hi")), Some(wl.clone()));
        assert_eq!(wl.clone().into_word(), "hi");
        assert_eq!(wl.with_word(String::len), 2);
        assert_eq!(
            <WrappedLabel as DomainQuery<WrappedLabel>>::cmp_word(&String::from("hi"), &wl),
            Ordering::Equal
        );
        assert!(WrappedLabel::is_min_query(&wl_min));
        assert!(!WrappedLabel::is_max_query(&wl));
        assert!(<WrappedLabel as DomainQuery<WrappedLabel>>::is_cover_word(
            &String::from("hi\0"),
            &wl
        ));
        assert!(WrappedLabel::is_cover_query(&wl, &wl_next));
    }

    // newtype_domain! continuum (std)
    #[cfg(feature = "std")]
    {
        let t0 = WrappedSysTime(std::time::SystemTime::UNIX_EPOCH);
        let t1 = WrappedSysTime(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1));
        assert_eq!(t0.encode(), t0.0);
        assert_eq!(WrappedSysTime::decode(&t0.0), Some(t0));
        assert_eq!(t0.into_word(), t0.0);
        assert_eq!(t0.with_word(|w| *w), t0.0);
        assert_eq!(
            <WrappedSysTime as DomainQuery<WrappedSysTime>>::cmp_word(&t0.0, &t1),
            Ordering::Less
        );
        assert!(!WrappedSysTime::is_min_query(&t0));
        assert!(!WrappedSysTime::is_max_query(&t0));
        assert!(!<WrappedSysTime as DomainQuery<WrappedSysTime>>::is_cover_word(&t1.0, &t0));
        assert!(!WrappedSysTime::is_cover_query(&t0, &t1));
    }

    // bounded_domain!: TempC (-40..=125)
    assert_eq!(TempC::MIN.get(), -40);
    assert_eq!(TempC::MAX.get(), 125);
    assert_eq!(TempC::new(-41), None);
    assert_eq!(TempC::new(126), None);
    assert_eq!(TempC::try_from(0), Ok(TempC::new(0).unwrap()));
    let err = TempC::try_from(-41).unwrap_err();
    assert_eq!(
        err,
        OutOfRange {
            value: -41,
            min: -40,
            max: 125
        }
    );
    assert!(format!("{err}").contains("-41"));
    let _: &dyn core::error::Error = &err;
    assert_eq!(i16::from(TempC::new(20).unwrap()), 20);

    let temps = [
        TempC::MIN,
        TempC::new(-1).unwrap(),
        TempC::new(0).unwrap(),
        TempC::new(1).unwrap(),
        TempC::MAX,
    ];
    let inv_lo = (-41_i16).encode();
    let inv_hi = 126_i16.encode();
    check_discrete_domain_query(
        "bounded_domain!TempC",
        &temps,
        &[inv_lo, inv_hi, 70_000],
        |v| TempC::new(v.get() - 1),
        |v| TempC::new(v.get() + 1),
    );
    check_affine_u128(&temps, Some(166));
    assert_eq!(<TempC as BoundedCardinality>::CARDINALITY, 166);
    assert!(!<TempC as DomainQuery<TempC>>::is_cover_word(
        &inv_hi,
        &TempC::MAX
    ));
    assert!(!TempC::is_cover_query(&TempC::MAX, &TempC::MAX));

    // Singleton, Exact64, Above64, FullU128 bounded domains
    check_discrete_domain_query(
        "bounded_domain!OnlySeven",
        &[OnlySeven::MIN],
        &[6, 8],
        |_| None,
        |_| None,
    );
    check_affine_u128(&[OnlySeven::MIN], Some(1));
    assert_eq!(<ExactU64 as BoundedCardinality>::CARDINALITY, 1 << 64);
    assert_eq!(ExactU64::MAX.rank(), u128::from(u64::MAX));
    assert_eq!(<AboveU128 as BoundedCardinality>::CARDINALITY, u128::MAX);
    assert_eq!(AboveU128::MIN.rank(), 0);
    assert_eq!(FullU128Bound::MAX.rank(), u128::MAX);
    assert_eq!(Interval::<FullU128Bound>::all().checked_count(), None);
}

// ---------------------------------------------------------------------------
// 6. Intervals, Pieces, Allen RelationSet, Cut, Traits (MachineWord/Ext)
// ---------------------------------------------------------------------------

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers Interval, PiecesIter, IntoInterval, RelationSet, Cut, and traits"
)]
fn domain_interval_pieces_allen_and_cut_contract() {
    // Interval value traits: Eq, Hash, Ord, Clone, Debug, Default, into_cuts, to_bounds
    let iv_empty = Interval::<u8>::default();
    let iv_all = Interval::<u8>::all();
    let iv_lo = Interval::at_most(3_u8);
    let iv_mid = Interval::closed(2_u8, 5_u8);
    let iv_hi = Interval::at_least(10_u8);
    let iv_sing = Interval::singleton(7_u8);

    let ordered_ivs = [iv_lo, iv_all, iv_mid, iv_sing, iv_hi, iv_empty];
    assert_frost_value!(
        scope: domain_scope("Interval<u8>"),
        a: &iv_mid,
        equal: &Interval::closed(2_u8, 5_u8),
        different: &iv_hi,
        ascending: &ordered_ivs,
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: domain_scope("Interval<u8>"),
        original: &iv_mid,
        observe: |iv: &Interval<u8>| *iv,
        mutate_clone: None::<fn(&mut Interval<u8>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: domain_scope("Interval<u8>"),
        empty: Some(&iv_empty),
        nonempty: &iv_mid,
        check_debug: |_is_empty: bool, compact: &str, pretty: &str| {
            assert!(!compact.is_empty() && !pretty.is_empty());
        },
        flags: [debug],
    );

    assert_eq!(iv_empty.into_cuts(), (Cut::Top, Cut::Bottom));
    assert_eq!(iv_empty.to_bounds(), None);
    assert_eq!(
        iv_all.to_bounds(),
        Some((Bound::Unbounded, Bound::Unbounded))
    );
    assert_eq!(
        iv_lo.to_bounds(),
        Some((Bound::Unbounded, Bound::Excluded(&4_u8)))
    );
    assert_eq!(
        iv_hi.to_bounds(),
        Some((Bound::Included(&10_u8), Bound::Unbounded))
    );
    // Dense Cut::Above in to_bounds (both lo and hi)
    let d_oc = Interval::open_closed(DenseKey(1), DenseKey(4));
    assert_eq!(
        d_oc.to_bounds(),
        Some((Bound::Excluded(&DenseKey(1)), Bound::Included(&DenseKey(4))))
    );
    let d_co = Interval::closed_open(DenseKey(1), DenseKey(4));
    assert_eq!(
        d_co.to_bounds(),
        Some((Bound::Included(&DenseKey(1)), Bound::Excluded(&DenseKey(4))))
    );

    // first / last on bounded vs unbounded discrete domain
    assert_eq!(iv_empty.first(), None);
    assert_eq!(iv_empty.last(), None);
    assert_eq!(iv_all.first(), Some(0_u8));
    assert_eq!(iv_all.last(), Some(255_u8));
    assert_eq!(iv_mid.first(), Some(2_u8));
    assert_eq!(iv_mid.last(), Some(5_u8));
    let u_all = Interval::<UnboundedDisc>::all();
    assert_eq!(u_all.first(), None);
    assert_eq!(u_all.last(), None);
    assert_eq!(Interval::at_most(UnboundedDisc(5)).first(), None);
    assert_eq!(
        Interval::at_most(UnboundedDisc(5)).last(),
        Some(UnboundedDisc(5))
    );
    assert_eq!(
        Interval::at_least(UnboundedDisc(5)).first(),
        Some(UnboundedDisc(5))
    );
    assert_eq!(Interval::at_least(UnboundedDisc(5)).last(), None);

    // Pieces len / is_empty / PartialEq / PiecesIter [back, exact, fused]
    let p0: Pieces<u8> = iv_empty.union(&iv_empty);
    let p1: Pieces<u8> = iv_mid.union(&iv_empty);
    let p2: Pieces<u8> = iv_mid.union(&iv_hi);
    assert!(p0.is_empty());
    assert_eq!(p0.len(), 0);
    assert!(!p1.is_empty() && p1.len() == 1);
    assert!(!p2.is_empty() && p2.len() == 2);
    assert_eq!(p0, Pieces::Zero);
    assert_eq!(p1, Pieces::One(iv_mid));
    assert_eq!(p2, Pieces::Two(iv_mid, iv_hi));
    assert_ne!(p0, p1);
    assert_ne!(p1, p2);
    assert_eq!(iv_hi.union(&iv_mid), p2);
    assert_eq!(iv_empty.union(&iv_mid), p1);
    assert_eq!(iv_empty.difference(&iv_mid), Pieces::Zero);
    assert_eq!(iv_mid.difference(&iv_mid), Pieces::Zero);
    assert_eq!(
        Interval::closed(1_u8, 10_u8).difference(&Interval::closed(4_u8, 6_u8)),
        Pieces::Two(Interval::closed(1_u8, 3_u8), Interval::closed(7_u8, 10_u8))
    );
    assert_eq!(iv_empty.symmetric_difference(&iv_empty), Pieces::Zero);
    assert_eq!(iv_empty.symmetric_difference(&iv_mid), Pieces::One(iv_mid));
    assert_eq!(iv_mid.symmetric_difference(&iv_empty), Pieces::One(iv_mid));
    assert_eq!(iv_mid.symmetric_difference(&iv_hi), p2);
    assert_eq!(iv_hi.symmetric_difference(&iv_mid), p2);

    assert_frost_iter!(
        scope: domain_scope("PiecesIter"),
        step: "zero_one_two",
        model: &[iv_mid, iv_hi],
        make_iter: || p2.into_iter(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: domain_scope("PiecesIter"),
        step: "one",
        model: &[iv_mid],
        make_iter: || p1.into_iter(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: domain_scope("PiecesIter"),
        step: "zero",
        model: &[],
        make_iter: || p0.into_iter(),
        flags: [back, exact, fused],
    );

    // IntoInterval across all impls (including core::range::*)
    assert_eq!(iv_mid.into_interval(), iv_mid);
    assert_eq!((&iv_mid).into_interval(), iv_mid);
    assert_eq!((..).into_interval(), Interval::<u8>::all());
    assert_eq!((2_u8..6_u8).into_interval(), iv_mid);
    assert_eq!((2_u8..=5_u8).into_interval(), iv_mid);
    assert_eq!((10_u8..).into_interval(), iv_hi);
    assert_eq!((..4_u8).into_interval(), iv_lo);
    assert_eq!((..=3_u8).into_interval(), iv_lo);
    assert_eq!(
        (Bound::Included(2_u8), Bound::Included(5_u8)).into_interval(),
        iv_mid
    );
    assert_eq!(
        core::range::Range {
            start: 2_u8,
            end: 6_u8
        }
        .into_interval(),
        iv_mid
    );
    assert_eq!(
        core::range::RangeInclusive {
            start: 2_u8,
            last: 5_u8
        }
        .into_interval(),
        iv_mid
    );
    assert_eq!(
        core::range::RangeFrom { start: 10_u8 }.into_interval(),
        iv_hi
    );

    // Allen RelationSet + RelationSetIter [exact, fused]
    assert!(RelationSet::EMPTY.is_empty());
    assert_eq!(RelationSet::EMPTY.len(), 0);
    assert_eq!(RelationSet::ALL.len(), 13);
    assert_eq!(RelationSet::from_bits_truncate(u16::MAX), RelationSet::ALL);
    assert_eq!(RelationSet::ALL.bits(), (1 << 13) - 1);
    assert_eq!(!RelationSet::DISJOINT, RelationSet::INTERSECTS);
    assert_eq!(
        RelationSet::DISJOINT | RelationSet::INTERSECTS,
        RelationSet::ALL
    );
    assert_eq!(
        RelationSet::DISJOINT & RelationSet::INTERSECTS,
        RelationSet::EMPTY
    );
    let mut rs = RelationSet::from(Relation::Before);
    rs.insert(Relation::Meets);
    assert_eq!(rs, Relation::Before | Relation::Meets);
    let rs3 = rs | Relation::After;
    assert_eq!(rs3.len(), 3);
    assert!(
        rs3.contains(Relation::Before)
            && rs3.contains(Relation::Meets)
            && rs3.contains(Relation::After)
    );
    assert_eq!(rs3.converse().converse(), rs3);
    assert_eq!(rs3.compose(RelationSet::singleton(Relation::Equals)), rs3);
    assert_eq!(RelationSet::singleton(Relation::Equals).compose(rs3), rs3);
    assert_eq!(
        RelationSet::EMPTY.compose(RelationSet::ALL),
        RelationSet::EMPTY
    );
    assert_frost_iter!(
        scope: domain_scope("RelationSetIter"),
        step: "all_13",
        model: &Relation::ALL,
        make_iter: || RelationSet::ALL.into_iter(),
        flags: [exact, fused],
    );
    assert_frost_iter!(
        scope: domain_scope("RelationSetIter"),
        step: "empty",
        model: &[],
        make_iter: || RelationSet::EMPTY.into_iter(),
        flags: [exact, fused],
    );

    // Cut cmp (all 16 variant combinations), le_below, ge_above, canonicalize
    let cuts = [
        Cut::Bottom,
        Cut::Below(1_u8),
        Cut::Above(1_u8),
        Cut::Below(2_u8),
        Cut::Above(2_u8),
        Cut::Top,
    ];
    for (i, a) in cuts.iter().enumerate() {
        for (j, b) in cuts.iter().enumerate() {
            assert_eq!(a.cmp(b), i.cmp(&j));
            assert_eq!(a.partial_cmp(b), Some(i.cmp(&j)));
        }
    }
    assert!(Cut::Bottom.le_below(&1_u8));
    assert!(Cut::Below(1_u8).le_below(&1_u8) && !Cut::Below(2_u8).le_below(&1_u8));
    assert!(Cut::Above(0_u8).le_below(&1_u8) && !Cut::Above(1_u8).le_below(&1_u8));
    assert!(!Cut::Top.le_below(&1_u8));
    assert!(!Cut::Bottom.ge_above(&1_u8));
    assert!(Cut::Below(2_u8).ge_above(&1_u8) && !Cut::Below(1_u8).ge_above(&1_u8));
    assert!(Cut::Above(1_u8).ge_above(&1_u8) && !Cut::Above(0_u8).ge_above(&1_u8));
    assert!(Cut::Top.ge_above(&1_u8));

    // Canonicalize on UnboundedDisc (minimal/maximal without LowerBounded/UpperBounded)
    assert_eq!(
        Cut::Below(UnboundedDisc(i8::MIN)).canonicalize(),
        Cut::Bottom
    );
    assert_eq!(Cut::Above(UnboundedDisc(i8::MAX)).canonicalize(), Cut::Top);
    assert_eq!(
        Cut::Above(UnboundedDisc(3)).canonicalize(),
        Cut::Below(UnboundedDisc(4))
    );
    assert_eq!(
        Cut::Above(DenseKey(3)).canonicalize(),
        Cut::Above(DenseKey(3))
    );

    // MachineWord, IntWord, OrderedDomainExt, DensityFor, LowerEnd/UpperEnd
    assert_eq!(u32::MIN_WORD.to_u128(), 0);
    assert_eq!(u32::MAX_WORD.checked_add_one(), None);
    assert_eq!(u32::MIN_WORD.checked_sub_one(), None);
    assert_eq!(5_u32.checked_sub_one(), Some(4));
    assert_eq!(5_u32.to_u64(), 5);
    assert_eq!(u64::MAX_WORD.to_u128(), u128::from(u64::MAX));
    assert_eq!(u64::MAX_WORD.checked_add_one(), None);
    assert_eq!(u64::MIN_WORD.checked_sub_one(), None);
    assert_eq!(5_u64.checked_sub_one(), Some(4));
    assert_eq!(5_u64.to_u64(), 5);
    assert_eq!(u128::MAX_WORD.to_u128(), u128::MAX);
    assert_eq!(u128::MAX_WORD.checked_add_one(), None);
    assert_eq!(u128::MIN_WORD.checked_sub_one(), None);
    assert_eq!(5_u128.checked_sub_one(), Some(4));

    assert_eq!(u8::min_cut(), Cut::Below(0));
    assert_eq!(u8::max_cut(), Cut::Above(255));
    assert_eq!(DenseKey::min_cut(), Cut::Bottom);
    assert_eq!(DenseKey::max_cut(), Cut::Top);
    assert_eq!(u8::all(), Interval::all());
    assert_eq!(u8::closed(1, 3), Interval::closed(1, 3));
    assert_eq!(u8::closed_open(1, 3), Interval::closed_open(1, 3));
    assert_eq!(u8::open(1, 4), Interval::open(1, 4));
    assert_eq!(u8::open_closed(1, 3), Interval::open_closed(1, 3));
    assert_eq!(u8::at_least(5), Interval::at_least(5));
    assert_eq!(u8::greater_than(5), Interval::greater_than(5));
    assert_eq!(u8::at_most(5), Interval::at_most(5));
    assert_eq!(u8::less_than(5), Interval::less_than(5));
    assert_eq!(u8::singleton(5), Interval::singleton(5));
    assert_eq!(u8::from_bounds(1..=3), Interval::closed(1, 3));

    assert_eq!(<Discrete as DensityFor<u8>>::upper_cover(&1), Some(2));
    assert!(<Discrete as DensityFor<u8>>::is_minimal(&0));
    assert_eq!(
        <Dense as DensityFor<DenseKey>>::upper_cover(&DenseKey(1)),
        None
    );
    assert!(!<Dense as DensityFor<DenseKey>>::is_minimal(&DenseKey(1)));
    assert_eq!(<NoLeast as LowerEnd<DenseKey>>::least(), None);
    assert!(!<NoLeast as LowerEnd<DenseKey>>::is_least(&DenseKey(0)));
    assert_eq!(<NoGreatest as UpperEnd<DenseKey>>::greatest(), None);
    assert!(!<NoGreatest as UpperEnd<DenseKey>>::is_greatest(&DenseKey(
        0
    )));
    assert_eq!(<Least as LowerEnd<u8>>::least(), Some(0));
    assert!(<Least as LowerEnd<u8>>::is_least(&0));
    assert_eq!(<Greatest as UpperEnd<u8>>::greatest(), Some(255));
    assert!(<Greatest as UpperEnd<u8>>::is_greatest(&255));

    #[cfg(feature = "alloc")]
    {
        use frost_domain::Covered;
        assert_eq!(
            <Covered as DensityFor<String>>::upper_cover(&String::from("a")),
            Some(String::from("a\0"))
        );
        assert!(!<Covered as DensityFor<String>>::is_minimal(&String::new()));
    }
    #[cfg(feature = "std")]
    {
        use frost_domain::Continuum;
        let t0 = std::time::SystemTime::UNIX_EPOCH;
        assert_eq!(
            <Continuum as DensityFor<std::time::SystemTime>>::upper_cover(&t0),
            None
        );
        assert!(!<Continuum as DensityFor<std::time::SystemTime>>::is_minimal(&t0));
    }
}

// ---------------------------------------------------------------------------
// 7. Lex<(A, B)> and bare tuples (A, B)
// ---------------------------------------------------------------------------

#[test]
fn domain_lex_and_bare_tuples_contract() {
    // Bare tuple (bool, bool): Poset, Lattice, BoundedLattice, FiniteDomain
    let all_pairs = [(false, false), (false, true), (true, false), (true, true)];
    assert_eq!(<(bool, bool) as FiniteDomain>::CARDINALITY, 4);
    assert_eq!(<(bool, bool) as BoundedLattice>::bottom(), (false, false));
    assert_eq!(<(bool, bool) as BoundedLattice>::top(), (true, true));
    for (idx, p) in all_pairs.iter().enumerate() {
        assert_eq!(p.index(), idx);
        assert_eq!(<(bool, bool) as FiniteDomain>::from_index(idx), Some(*p));
        for q in &all_pairs {
            assert_eq!(p.leq(q), (!p.0 || q.0) && (!p.1 || q.1));
            assert_eq!(p.join(q), (p.0 || q.0, p.1 || q.1));
            assert_eq!(p.meet(q), (p.0 && q.0, p.1 && q.1));
        }
    }
    assert_eq!(<(bool, bool) as FiniteDomain>::from_index(4), None);
    assert_eq!(<(bool, Infallible) as FiniteDomain>::CARDINALITY, 0);
    assert_eq!(<(bool, Infallible) as FiniteDomain>::from_index(0), None);

    // Lex<(bool, bool)>
    let lex_bb = [
        Lex((false, false)),
        Lex((false, true)),
        Lex((true, false)),
        Lex((true, true)),
    ];
    check_discrete_domain_query(
        "Lex<(bool,bool)>",
        &lex_bb,
        &[(2, 0), (0, 2)],
        |&Lex((a, b))| match (a, b) {
            (false, false) => None,
            (false, true) => Some(Lex((false, false))),
            (true, false) => Some(Lex((false, true))),
            (true, true) => Some(Lex((true, false))),
        },
        |&Lex((a, b))| match (a, b) {
            (false, false) => Some(Lex((false, true))),
            (false, true) => Some(Lex((true, false))),
            (true, false) => Some(Lex((true, true))),
            (true, true) => None,
        },
    );
    assert_eq!(<Lex<(bool, bool)> as BoundedCardinality>::CARDINALITY, 4);

    // Lex<((), u8)> (LEFT_SINGLETON rank path) & Lex<(u8, ())> (RIGHT_SINGLETON rank path)
    let left_s = [Lex(((), 0_u8)), Lex(((), 1_u8)), Lex(((), 255_u8))];
    check_discrete_domain_query(
        "Lex<((),u8)>",
        &left_s,
        &[((), 256)],
        |&Lex(((), x))| x.checked_sub(1).map(|p| Lex(((), p))),
        |&Lex(((), x))| x.checked_add(1).map(|n| Lex(((), n))),
    );
    assert_eq!(Lex(((), 42_u8)).rank(), 42);

    let right_s = [Lex((0_u8, ())), Lex((1_u8, ())), Lex((255_u8, ()))];
    check_discrete_domain_query(
        "Lex<(u8,())>",
        &right_s,
        &[(256, ())],
        |&Lex((x, ()))| x.checked_sub(1).map(|p| Lex((p, ()))),
        |&Lex((x, ()))| x.checked_add(1).map(|n| Lex((n, ()))),
    );
    assert_eq!(Lex((42_u8, ())).rank(), 42);

    // Lex<(u8, u8)> carry & borrow at (0, 255) <-> (1, 0)
    let lex_u8 = [
        Lex((0_u8, 0_u8)),
        Lex((0, 255)),
        Lex((1, 0)),
        Lex((255, 254)),
        Lex((255, 255)),
    ];
    check_discrete_domain_query(
        "Lex<(u8,u8)>",
        &lex_u8,
        &[(256, 0), (0, 256)],
        |&Lex((a, b))| {
            if b > 0 {
                Some(Lex((a, b - 1)))
            } else {
                a.checked_sub(1).map(|pa| Lex((pa, 255)))
            }
        },
        |&Lex((a, b))| {
            if b < 255 {
                Some(Lex((a, b + 1)))
            } else {
                a.checked_add(1).map(|na| Lex((na, 0)))
            }
        },
    );
    assert_eq!(Lex((1_u8, 0_u8)).rank(), 256);
    assert_eq!(<Lex<(u8, u8)> as BoundedCardinality>::CARDINALITY, 65536);
}

// ---------------------------------------------------------------------------
// 8. Regions: FiniteSet, CyclicInterval, LatticeInterval, ProductRegion, DownSet/UpSet
// ---------------------------------------------------------------------------

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers all Region, Convex, BooleanRegion, and order-set carriers"
)]
fn domain_region_finite_cyclic_lattice_product_order_sets_contract() {
    // Default BooleanRegion::{symmetric_difference, complement_in}
    let da = DefaultBoolRegion(FiniteSet::empty().with(&Fin64::new(1)).with(&Fin64::new(2)));
    let db = DefaultBoolRegion(FiniteSet::empty().with(&Fin64::new(2)).with(&Fin64::new(3)));
    let duniv = DefaultBoolRegion(
        FiniteSet::empty()
            .with(&Fin64::new(1))
            .with(&Fin64::new(2))
            .with(&Fin64::new(3))
            .with(&Fin64::new(4)),
    );
    assert_eq!(
        BooleanRegion::symmetric_difference(&da, &db),
        DefaultBoolRegion(FiniteSet::empty().with(&Fin64::new(1)).with(&Fin64::new(3)))
    );
    assert_eq!(
        BooleanRegion::complement_in(&da, &duniv),
        DefaultBoolRegion(FiniteSet::empty().with(&Fin64::new(3)).with(&Fin64::new(4)))
    );
    assert!(Region::is_subset(&da, &duniv));
    assert!(!Region::is_disjoint(&da, &db));

    // Interval as Region & Convex via trait UFCS
    let r_empty = <Interval<u8> as Region>::empty();
    let r_all = <Interval<u8> as Region>::all();
    let r_a = Interval::closed(2_u8, 5_u8);
    let r_b = Interval::closed(7_u8, 9_u8);
    assert!(<Interval<u8> as Region>::is_empty(&r_empty));
    assert!(<Interval<u8> as Region>::is_all(&r_all));
    assert!(<Interval<u8> as Region>::contains(&r_a, &3));
    assert!(<Interval<u8> as Region>::is_superset(&r_all, &r_a));
    assert!(<Interval<u8> as Region>::is_subset(&r_a, &r_all));
    assert!(<Interval<u8> as Region>::is_disjoint(&r_a, &r_b));
    assert_eq!(<Interval<u8> as Region>::intersection(&r_a, &r_b), r_empty);
    assert_eq!(
        <Interval<u8> as Convex>::hull(&r_a, &r_b),
        Interval::closed(2_u8, 9_u8)
    );

    // FiniteSet<Fin64>: assert_frost_set_laws! + value traits + UFCS
    assert_frost_set_laws!(
        scope: domain_scope("FiniteSet<Fin64>"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| {
            xs.iter()
                .map(|&x| Fin64::new(u8::try_from(x).expect("x < 64")))
                .collect::<FiniteSet<Fin64>>()
        },
        project: |s: &FiniteSet<Fin64>| s.iter().map(|v| u64::from(v.0)).collect(),
        union: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| BooleanRegion::union(a, b),
        intersection: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| Region::intersection(a, b),
        difference: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| BooleanRegion::difference(a, b),
        symmetric_difference: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| {
            BooleanRegion::symmetric_difference(a, b)
        },
        union_count: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| {
            usize::try_from(FiniteSet::union(*a, *b).count()).expect("<= 64")
        },
        intersection_count: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| {
            usize::try_from(FiniteSet::intersection(*a, *b).count()).expect("<= 64")
        },
        difference_count: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| {
            usize::try_from(FiniteSet::difference(*a, *b).count()).expect("<= 64")
        },
        symmetric_difference_count: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| {
            usize::try_from(FiniteSet::symmetric_difference(*a, *b).count()).expect("<= 64")
        },
        is_subset: FiniteSet::is_subset,
        is_superset: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| Region::is_superset(a, b),
        is_disjoint: |a: &FiniteSet<Fin64>, b: &FiniteSet<Fin64>| Region::is_disjoint(a, b),
    );

    let fs_empty = FiniteSet::<Fin64>::default();
    let fs_all = <FiniteSet<Fin64> as Region>::all();
    let fs_s = FiniteSet::singleton(&Fin64::new(3))
        .with(&Fin64::new(5))
        .without(&Fin64::new(3));
    assert!(<FiniteSet<Fin64> as Region>::is_empty(&fs_empty));
    assert!(<FiniteSet<Fin64> as Region>::is_all(&fs_all));
    assert!(<FiniteSet<Fin64> as Region>::contains(
        &fs_s,
        &Fin64::new(5)
    ));
    assert!(!fs_s.contains(&Fin64::new(3)));
    assert_eq!(BooleanRegion::complement(&fs_empty), fs_all);
    assert_eq!(<FiniteSet<Fin64> as Region>::empty(), fs_empty);
    assert_frost_value!(
        scope: domain_scope("FiniteSet<Fin64>"),
        a: &fs_s,
        equal: &FiniteSet::singleton(&Fin64::new(5)),
        different: &fs_all,
        flags: [eq, hash],
    );
    assert_frost_value!(
        scope: domain_scope("FiniteSet<Fin64>"),
        original: &fs_s,
        observe: |s: &FiniteSet<Fin64>| *s,
        mutate_clone: None::<fn(&mut FiniteSet<Fin64>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: domain_scope("FiniteSet<Fin64>"),
        empty: Some(&fs_empty),
        nonempty: &fs_s,
        check_debug: |_is_empty: bool, compact: &str, pretty: &str| {
            assert!(!compact.is_empty() && !pretty.is_empty());
        },
        flags: [debug],
    );

    // FiniteSet<Infallible> (CARDINALITY == 0) & FiniteSet<Fin128> (CARDINALITY == 128)
    let inf_all = FiniteSet::<Infallible>::all();
    assert!(inf_all.is_empty() && inf_all.is_all() && inf_all.count() == 0);
    assert!(inf_all.iter().next().is_none());
    let f128_all = FiniteSet::<Fin128>::all();
    assert_eq!(f128_all.count(), 128);
    assert!(f128_all.contains(&Fin128(127)));

    // CyclicDomain & CyclicInterval<Mod8>
    let m = |v: u8| Mod8::new(v).unwrap();
    assert_eq!(m(7).wrapping_succ(), m(0));
    assert_eq!(m(2).wrapping_succ(), m(3));
    assert_eq!(m(0).wrapping_pred(), m(7));
    assert_eq!(m(3).wrapping_pred(), m(2));

    let cyc_empty = CyclicInterval::<Mod8>::default();
    let cyc_all = CyclicInterval::<Mod8>::all();
    assert!(cyc_empty.is_empty() && !cyc_empty.is_all() && !cyc_empty.wraps());
    assert!(cyc_all.is_all() && cyc_all.is_full() && !cyc_all.wraps());
    let cyc_lin = CyclicInterval::closed(m(2), m(4));
    let cyc_wrap = CyclicInterval::closed(m(6), m(1));
    let cyc_collapse = CyclicInterval::closed(m(5), m(4));
    assert_eq!(cyc_collapse, cyc_all);
    assert!(cyc_wrap.wraps());
    assert_eq!(cyc_wrap.linear_intervals()[0], &Interval::at_least(m(6)));
    assert_eq!(cyc_wrap.linear_intervals()[1], &Interval::at_most(m(1)));
    assert!(cyc_wrap.contains(&m(7)) && cyc_wrap.contains(&m(0)) && !cyc_wrap.contains(&m(3)));
    assert_eq!(cyc_empty.complement(), cyc_all);
    assert_eq!(cyc_all.complement(), cyc_empty);
    assert_eq!(cyc_wrap.complement(), CyclicInterval::closed(m(2), m(5)));
    assert_eq!(cyc_lin.complement(), CyclicInterval::closed(m(5), m(1)));
    assert_eq!(CyclicInterval::closed_open(m(3), m(3)), cyc_empty);
    assert_eq!(
        CyclicInterval::closed_open(m(6), m(2)).complement(),
        CyclicInterval::closed(m(2), m(5))
    );
    assert_eq!(
        CyclicInterval::open(m(2), m(5)),
        CyclicInterval::closed(m(3), m(4))
    );
    assert_eq!(
        CyclicInterval::open(m(6), m(2)),
        CyclicInterval::closed(m(7), m(1))
    );
    // head becomes empty when open(7, 3): triggers head.is_empty() normalization branch!
    assert_eq!(
        CyclicInterval::open(m(7), m(3)),
        CyclicInterval::closed(m(0), m(2))
    );
    assert_eq!(
        CyclicInterval::open_closed(m(2), m(5)),
        CyclicInterval::closed(m(3), m(5))
    );
    assert_eq!(
        CyclicInterval::open_closed(m(6), m(2)),
        CyclicInterval::closed(m(7), m(2))
    );
    assert_frost_value!(
        scope: domain_scope("CyclicInterval<Mod8>"),
        a: &cyc_wrap,
        equal: &CyclicInterval::closed(m(6), m(1)),
        different: &cyc_lin,
        flags: [eq, hash],
    );

    // LatticeInterval<(bool, bool)>
    let li_empty = LatticeInterval::<(bool, bool)>::default();
    let li_bad = LatticeInterval::new((true, false), (false, true));
    assert_eq!(li_bad, li_empty);
    assert!(li_empty.is_empty() && li_empty.bounds().is_none());
    let li_all = <LatticeInterval<(bool, bool)> as Region>::all();
    assert!(<LatticeInterval<(bool, bool)> as Region>::is_all(&li_all));
    assert_eq!(li_all.bounds(), Some((&(false, false), &(true, true))));
    let li_up = LatticeInterval::up_from((true, false));
    let li_down = LatticeInterval::down_from((false, true));
    assert!(li_up.is_subset(&li_all));
    assert!(<LatticeInterval<(bool, bool)> as Region>::is_superset(
        &li_all, &li_up
    ));
    assert!(<LatticeInterval<(bool, bool)> as Region>::is_disjoint(
        &li_up, &li_down
    ));
    assert_eq!(
        <LatticeInterval<(bool, bool)> as Region>::intersection(&li_up, &li_down),
        li_empty
    );
    assert_eq!(
        <LatticeInterval<(bool, bool)> as Region>::intersection(&li_up, &li_empty),
        li_empty
    );
    assert_eq!(
        <LatticeInterval<(bool, bool)> as Convex>::hull(&li_up, &li_down),
        li_all
    );
    assert_eq!(
        <LatticeInterval<(bool, bool)> as Convex>::hull(&li_up, &li_empty),
        li_up
    );
    assert_eq!(
        <LatticeInterval<(bool, bool)> as Convex>::hull(&li_empty, &li_down),
        li_down
    );
    assert!(<LatticeInterval<(bool, bool)> as Region>::contains(
        &li_up,
        &(true, true)
    ));
    assert!(!<LatticeInterval<(bool, bool)> as Region>::contains(
        &li_up,
        &(false, true)
    ));
    assert_eq!(<LatticeInterval<(bool, bool)> as Region>::empty(), li_empty);
    assert!(<LatticeInterval<(bool, bool)> as Region>::is_empty(
        &li_empty
    ));

    // ProductRegion<Interval<u8>, Interval<u8>>
    let p_empty = ProductRegion::<Interval<u8>, Interval<u8>>::empty();
    let p_norm = ProductRegion::new(Interval::empty(), Interval::singleton(1_u8));
    assert_eq!(p_norm, p_empty);
    let p_all = ProductRegion::<Interval<u8>, Interval<u8>>::all();
    assert!(p_all.is_all());
    let pa = ProductRegion::new(Interval::closed(1_u8, 3_u8), Interval::closed(10_u8, 20_u8));
    let pb = ProductRegion::new(Interval::closed(2_u8, 5_u8), Interval::closed(15_u8, 25_u8));
    assert_eq!(
        pa.sides(),
        (
            &Interval::closed(1_u8, 3_u8),
            &Interval::closed(10_u8, 20_u8)
        )
    );
    assert_eq!(
        pa.into_sides(),
        (Interval::closed(1_u8, 3_u8), Interval::closed(10_u8, 20_u8))
    );
    assert!(pa.contains(&(2, 15)) && !pa.contains(&(4, 15)));
    assert!(pa.is_subset(&p_all) && p_all.is_superset(&pa) && pa.is_superset(&p_empty));
    assert!(!pa.is_disjoint(&pb));
    assert_eq!(
        pa.intersection(&pb),
        ProductRegion::new(Interval::closed(2_u8, 3_u8), Interval::closed(15_u8, 20_u8))
    );
    assert_eq!(
        pa.hull(&pb),
        ProductRegion::new(Interval::closed(1_u8, 5_u8), Interval::closed(10_u8, 25_u8))
    );
    assert_eq!(p_empty.hull(&pa), pa);
    assert_eq!(pa.hull(&p_empty), pa);
    // Product with an empty-universe factor
    let p_inf = ProductRegion::<FiniteSet<Infallible>, FiniteSet<bool>>::all();
    assert!(p_inf.is_empty() && p_inf.is_all());

    // alloc: DownSet & UpSet on (bool, bool)
    #[cfg(feature = "alloc")]
    {
        use frost_domain::{DownSet, UpSet};

        let mut ds = DownSet::<(bool, bool)>::default();
        assert!(ds.is_empty() && ds.generators().is_empty());
        assert!(ds.insert((false, false)));
        assert!(!ds.insert((false, false)));
        assert!(ds.insert((true, false))); // dominates (false, false)
        assert_eq!(ds.generators(), &[(true, false)]);
        assert!(ds.insert((false, true)));
        assert_eq!(ds.generators().len(), 2);
        assert!(ds.contains(&(false, false)) && !ds.contains(&(true, true)));
        let ds_rev: DownSet<(bool, bool)> = [(false, true), (true, false)].into_iter().collect();
        assert_eq!(ds, ds_rev);
        assert!(ds.is_subset(&DownSet::all()));
        assert!(DownSet::all().is_superset(&ds));
        assert!(DownSet::<(bool, bool)>::all().is_all());
        assert!(!ds.is_all());
        let ds_a: DownSet<(bool, bool)> = [(true, false)].into_iter().collect();
        let ds_b: DownSet<(bool, bool)> = [(false, true)].into_iter().collect();
        assert_eq!(ds_a.union(&ds_b), ds);
        assert_eq!(
            ds_a.intersection(&ds_b),
            [(false, false)].into_iter().collect()
        );

        let mut us = UpSet::<(bool, bool)>::default();
        assert!(us.is_empty() && us.generators().is_empty());
        assert!(us.insert((true, true)));
        assert!(!us.insert((true, true)));
        assert!(us.insert((true, false))); // dominates (true, true) below
        assert_eq!(us.generators(), &[(true, false)]);
        assert!(us.insert((false, true)));
        assert_eq!(us.generators().len(), 2);
        assert!(us.contains(&(true, true)) && !us.contains(&(false, false)));
        let us_rev: UpSet<(bool, bool)> = [(false, true), (true, false)].into_iter().collect();
        assert_eq!(us, us_rev);
        assert!(us.is_subset(&UpSet::all()));
        assert!(UpSet::all().is_superset(&us));
        assert!(UpSet::<(bool, bool)>::all().is_all());
        assert!(!us.is_all());
        let us_a: UpSet<(bool, bool)> = [(true, false)].into_iter().collect();
        let us_b: UpSet<(bool, bool)> = [(false, true)].into_iter().collect();
        assert_eq!(us_a.union(&us_b), us);
        assert_eq!(
            us_a.intersection(&us_b),
            [(true, true)].into_iter().collect()
        );
    }
}

// ---------------------------------------------------------------------------
// 9. Scoped<C, S>, ScopeCarrier, ScopeMismatch, OutOfUniverse, and NotNanF32/F64
// ---------------------------------------------------------------------------

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "covers Scoped same/mismatched ops, OutOfUniverse witness fallback, and NotNan floats"
)]
fn domain_scoped_and_float_contract() {
    // ScopeMismatch Display & Error
    let mm = ScopeMismatch {
        left: 1_u8,
        right: 2_u8,
    };
    assert!(format!("{mm}").contains('1') && format!("{mm}").contains('2'));
    let _: &dyn core::error::Error = &mm;

    // OutOfUniverse Eq, Display, Error, and point_witness (first, last fallback, None)
    let oou_a = OutOfUniverse {
        outside: Interval::closed(2_u8, 5_u8),
    };
    let oou_b = OutOfUniverse {
        outside: Interval::closed(2_u8, 5_u8),
    };
    assert_eq!(oou_a, oou_b);
    assert_ne!(format!("{oou_a}"), "");
    let _: &dyn core::error::Error = &oou_a;
    assert_eq!(oou_a.point_witness(), Some(2_u8));
    let oou_empty = OutOfUniverse {
        outside: Interval::<u8>::empty(),
    };
    assert_eq!(oou_empty.point_witness(), None);
    // Unbounded below (`first() == None`), finite above (`last() == Some(5)`) -> fallback!
    let oou_last = OutOfUniverse {
        outside: Interval::at_most(UnboundedDisc(5)),
    };
    assert_eq!(oou_last.outside.first(), None);
    assert_eq!(oou_last.point_witness(), Some(UnboundedDisc(5)));

    // Scoped<FiniteSet<Fin64>, u8> (identity scope) — all methods + mismatched-scope rejection
    let s1_a = Scoped::new(
        1_u8,
        FiniteSet::empty().with(&Fin64::new(1)).with(&Fin64::new(2)),
    );
    let s1_b = Scoped::new(
        1_u8,
        FiniteSet::empty().with(&Fin64::new(2)).with(&Fin64::new(3)),
    );
    let s1_empty = Scoped::<FiniteSet<Fin64>, u8>::empty(1_u8);
    let s2_empty = Scoped::<FiniteSet<Fin64>, u8>::empty(2_u8);
    let s1_all = Scoped::<FiniteSet<Fin64>, u8>::all(1_u8);

    assert_eq!(*s1_a.scope(), 1);
    assert!(s1_a.inner().contains(&Fin64::new(1)));
    assert_eq!(s1_a.into_inner(), *s1_a.inner());
    assert_eq!(s1_a.into_parts(), (1_u8, *s1_a.inner()));
    assert_eq!(s1_a.map_inner(|s| s.count()), Scoped::new(1_u8, 2_u128));
    assert!(s1_empty.is_empty() && !s1_a.is_empty());
    assert!(s1_a.contains(&Fin64::new(1)) && !s1_a.contains(&Fin64::new(9)));
    assert!(s1_all.is_all() && !s1_a.is_all());
    assert_eq!(s1_empty.complement(), s1_all);

    // Same-scope BooleanRegion & Region operations
    assert_eq!(
        s1_a.try_intersection(&s1_b),
        Ok(Scoped::new(1_u8, FiniteSet::singleton(&Fin64::new(2))))
    );
    assert_eq!(s1_a.try_is_subset(&s1_all), Ok(true));
    assert_eq!(s1_all.try_is_superset(&s1_a), Ok(true));
    assert_eq!(s1_a.try_is_disjoint(&s1_b), Ok(false));
    assert_eq!(
        s1_a.try_union(&s1_b),
        Ok(Scoped::new(
            1_u8,
            FiniteSet::empty()
                .with(&Fin64::new(1))
                .with(&Fin64::new(2))
                .with(&Fin64::new(3))
        ))
    );
    assert_eq!(
        s1_a.try_difference(&s1_b),
        Ok(Scoped::new(1_u8, FiniteSet::singleton(&Fin64::new(1))))
    );
    assert_eq!(
        s1_a.try_symmetric_difference(&s1_b),
        Ok(Scoped::new(
            1_u8,
            FiniteSet::empty().with(&Fin64::new(1)).with(&Fin64::new(3))
        ))
    );

    // Mismatched scope MUST fail EVEN on empty-empty pairs!
    assert_eq!(s1_empty.try_intersection(&s2_empty), Err(mm));
    assert_eq!(s1_empty.try_is_subset(&s2_empty), Err(mm));
    assert_eq!(s1_empty.try_is_superset(&s2_empty), Err(mm));
    assert_eq!(s1_empty.try_is_disjoint(&s2_empty), Err(mm));
    assert_eq!(s1_empty.try_union(&s2_empty), Err(mm));
    assert_eq!(s1_empty.try_difference(&s2_empty), Err(mm));
    assert_eq!(s1_empty.try_symmetric_difference(&s2_empty), Err(mm));

    // Scoped<Interval<u8>, u8> for Convex::try_hull
    let si1 = Scoped::new(1_u8, Interval::closed(1_u8, 3_u8));
    let si2 = Scoped::new(1_u8, Interval::closed(5_u8, 7_u8));
    let si_other = Scoped::new(2_u8, Interval::<u8>::empty());
    assert_eq!(
        si1.try_hull(&si2),
        Ok(Scoped::new(1_u8, Interval::closed(1_u8, 7_u8)))
    );
    assert_eq!(si1.try_hull(&si_other), Err(mm));

    // Custom RestrictedScope exercising default ScopeCarrier::{covers, complement_within}
    let carrier = FiniteSet::empty()
        .with(&Fin64::new(1))
        .with(&Fin64::new(2))
        .with(&Fin64::new(3));
    let rs = RestrictedScope(carrier);
    let r_all = Scoped::<FiniteSet<Fin64>, RestrictedScope>::all(rs);
    assert!(r_all.is_all());
    let r_sub = Scoped::new(rs, FiniteSet::singleton(&Fin64::new(2)));
    assert!(!r_sub.is_all());
    assert_eq!(
        r_sub.complement(),
        Scoped::new(
            rs,
            FiniteSet::empty().with(&Fin64::new(1)).with(&Fin64::new(3))
        )
    );

    #[cfg(feature = "alloc")]
    {
        let sa = Scoped::<FiniteSet<Fin64>, String>::all(String::from("tenant-a"));
        assert!(sa.is_all());
        assert!(sa.complement().is_empty());
    }

    // NotNanF32 & NotNanF64
    assert_ne!(format!("{NanError}"), "");
    let _: &dyn core::error::Error = &NanError;

    // -0.0 canonicalization, TryFrom/From, NaN rejection, interval()
    let neg_zero_32 = NotNanF32::try_from(-0.0_f32).unwrap();
    let pos_zero_32 = NotNanF32::try_from(0.0_f32).unwrap();
    assert_eq!(neg_zero_32, pos_zero_32);
    assert_eq!(neg_zero_32.get().to_bits(), 0.0_f32.to_bits());
    assert_eq!(f32::from(neg_zero_32).to_bits(), 0.0_f32.to_bits());
    assert_eq!(NotNanF32::try_from(f32::NAN), Err(NanError));
    assert!(NotNanF32::interval(f32::NAN..1.0_f32).is_none());
    assert!(NotNanF32::interval(0.0_f32..f32::NAN).is_none());
    assert!(NotNanF32::interval((Bound::Excluded(f32::NAN), Bound::Unbounded)).is_none());
    assert_eq!(
        NotNanF32::interval(-1.0_f32..=1.0_f32).unwrap(),
        Interval::closed(NotNanF32::new(-1.0).unwrap(), NotNanF32::new(1.0).unwrap())
    );
    assert_eq!(
        NotNanF32::interval((Bound::Excluded(-1.0_f32), Bound::Unbounded)).unwrap(),
        Interval::greater_than(NotNanF32::new(-1.0).unwrap())
    );
    assert_eq!(
        NotNanF32::interval(..).unwrap(),
        Interval::<NotNanF32>::all()
    );

    let f32s = [
        NotNanF32::NEG_INFINITY,
        NotNanF32::MIN_FINITE,
        NotNanF32::new(-1.0).unwrap(),
        NotNanF32::new(-f32::from_bits(1)).unwrap(),
        NotNanF32::ZERO,
        NotNanF32::new(f32::from_bits(1)).unwrap(),
        NotNanF32::new(1.0).unwrap(),
        NotNanF32::MAX_FINITE,
        NotNanF32::INFINITY,
    ];
    assert_frost_value!(
        scope: domain_scope("NotNanF32"),
        a: &neg_zero_32,
        equal: &pos_zero_32,
        different: &NotNanF32::INFINITY,
        ascending: &f32s,
        flags: [eq, hash, ord],
    );
    check_discrete_domain_query(
        "NotNanF32",
        &f32s,
        &[0, 0x007F_FFFF, 0xFF80_0001, u32::MAX],
        |v| NotNanF32::decode(&(v.encode() - 1)),
        |v| NotNanF32::decode(&(v.encode() + 1)),
    );
    // Verify hash agreement on -0.0 and +0.0 directly
    let mut h1 = std::collections::hash_map::DefaultHasher::new();
    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    neg_zero_32.hash(&mut h1);
    pos_zero_32.hash(&mut h2);
    assert_eq!(h1.finish(), h2.finish());

    let neg_zero_64 = NotNanF64::try_from(-0.0_f64).unwrap();
    let pos_zero_64 = NotNanF64::try_from(0.0_f64).unwrap();
    assert_eq!(neg_zero_64, pos_zero_64);
    assert_eq!(f64::from(neg_zero_64).to_bits(), 0.0_f64.to_bits());
    assert_eq!(NotNanF64::try_from(f64::NAN), Err(NanError));
    assert!(NotNanF64::interval(f64::NAN..1.0_f64).is_none());
    assert_eq!(
        NotNanF64::interval(-1.0_f64..=1.0_f64).unwrap(),
        Interval::closed(NotNanF64::new(-1.0).unwrap(), NotNanF64::new(1.0).unwrap())
    );
    assert_eq!(
        NotNanF64::interval((Bound::Excluded(-1.0_f64), Bound::Unbounded)).unwrap(),
        Interval::greater_than(NotNanF64::new(-1.0).unwrap())
    );
    let f64s = [
        NotNanF64::NEG_INFINITY,
        NotNanF64::MIN_FINITE,
        NotNanF64::new(-1.0).unwrap(),
        NotNanF64::new(-f64::from_bits(1)).unwrap(),
        NotNanF64::ZERO,
        NotNanF64::new(f64::from_bits(1)).unwrap(),
        NotNanF64::new(1.0).unwrap(),
        NotNanF64::MAX_FINITE,
        NotNanF64::INFINITY,
    ];
    assert_frost_value!(
        scope: domain_scope("NotNanF64"),
        a: &neg_zero_64,
        equal: &pos_zero_64,
        different: &NotNanF64::INFINITY,
        ascending: &f64s,
        flags: [eq, hash, ord],
    );
    check_discrete_domain_query(
        "NotNanF64",
        &f64s,
        &[0, 0x000F_FFFF_FFFF_FFFF, 0xFFF0_0000_0000_0001, u64::MAX],
        |v| NotNanF64::decode(&(v.encode() - 1)),
        |v| NotNanF64::decode(&(v.encode() + 1)),
    );
}
