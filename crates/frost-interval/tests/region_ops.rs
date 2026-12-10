//! Region algebra, ownership, and scoped universe contracts.

#![forbid(unsafe_code)]

use core::cell::Cell;
use core::convert::Infallible;
use core::ptr;
use frost_core::SnapshotValue;
use frost_interval::{
    BooleanRegion, BoundedLattice, CyclicDomain, CyclicInterval, CyclicSet, Dense, DenseDomain,
    Domain, DownSet, FiniteSet, FrozenIntervalSet, Interval, Lattice, NoGreatest, NoLeast,
    NotNanF64, OrderedDomain, Poset, ProductFiber, ProductSet, Region, Scoped, ScopedIntervalExt,
    Universe, UpSet, WordCodec, bounded_domain, identity_encoding,
};
use proptest::prelude::*;

const PERIOD: u8 = 6;
const CIRCLE: u8 = (1 << PERIOD) - 1;

bounded_domain!(Wheel(u8) in 0..=5);
impl CyclicDomain for Wheel {}

fn wheel_points() -> impl Iterator<Item = Wheel> {
    (0..PERIOD).map(Wheel)
}

fn cyclic(mask: u8) -> CyclicSet<Wheel> {
    wheel_points()
        .filter(|v| mask & (1 << v.0) != 0)
        .map(|v| CyclicInterval::closed(v, v))
        .collect()
}

fn assert_cyclic(set: &CyclicSet<Wheel>, mask: u8) {
    assert_eq!(set.is_empty(), mask == 0);
    assert_eq!(set.is_all(), mask == CIRCLE);
    let arcs = set.arcs();
    let previous = ((mask << 1) | (mask >> (PERIOD - 1))) & CIRCLE;
    let runs = if mask == CIRCLE {
        1
    } else {
        (mask & !previous).count_ones() as usize
    };
    assert_eq!(arcs.len(), runs);
    for x in wheel_points() {
        let expected = mask & (1 << x.0) != 0;
        assert_eq!(set.contains(&x), expected);
        assert_eq!(
            arcs.iter().filter(|arc| arc.contains(&x)).count(),
            usize::from(expected)
        );
    }
    assert_eq!(&CyclicSet::from_arcs(arcs), set);
}

#[test]
fn cyclic_arcs_match_modular_distance_with_all_endpoint_forms() {
    for lo in wheel_points() {
        for hi in wheel_points() {
            let endpoint = (hi.0 + PERIOD - lo.0) % PERIOD;
            for (include_lo, include_hi, arc) in [
                (true, true, CyclicInterval::closed(lo, hi)),
                (true, false, CyclicInterval::closed_open(lo, hi)),
                (false, true, CyclicInterval::open_closed(lo, hi)),
                (false, false, CyclicInterval::open(lo, hi)),
            ] {
                let mask = wheel_points().fold(0, |mask, x| {
                    let distance = (x.0 + PERIOD - lo.0) % PERIOD;
                    let present = (distance > 0 || include_lo)
                        && (distance < endpoint || (distance == endpoint && include_hi));
                    mask | (u8::from(present) << x.0)
                });
                assert_cyclic(&CyclicSet::from(arc), mask);
            }
        }
    }

    let wrap = CyclicSet::from_arcs([
        CyclicInterval::closed(Wheel(0), Wheel(1)),
        CyclicInterval::closed(Wheel(4), Wheel(5)),
        CyclicInterval::closed(Wheel(1), Wheel(2)),
    ]);
    assert_eq!(
        wrap.arcs(),
        vec![CyclicInterval::closed(Wheel(4), Wheel(2))]
    );
}

#[test]
fn cyclic_boolean_ops_exhaust_modular_subsets() {
    let sets: Vec<_> = (0..=CIRCLE).map(cyclic).collect();
    assert_eq!(CyclicSet::empty(), sets[0]);
    assert_eq!(CyclicSet::all(), sets[usize::from(CIRCLE)]);
    for (a, left) in (0..=CIRCLE).zip(&sets) {
        assert_cyclic(left, a);
        assert_cyclic(&left.complement(), CIRCLE ^ a);
        for (b, right) in (0..=CIRCLE).zip(&sets) {
            assert_cyclic(&left.union(right), a | b);
            assert_cyclic(&left.intersection(right), a & b);
            assert_cyclic(&left.difference(right), a & !b);
            assert_cyclic(&left.symmetric_difference(right), a ^ b);
            assert_eq!(left.is_subset(right), a & !b == 0);
            assert_eq!(left.is_superset(right), b & !a == 0);
            assert_eq!(left.is_disjoint(right), a & b == 0);
        }
    }
}

type BoolProduct = ProductSet<Wheel, FiniteSet<bool>>;

fn bool_fiber(mask: u8) -> FiniteSet<bool> {
    [false, true]
        .into_iter()
        .filter(|&v| mask & (1 << u8::from(v)) != 0)
        .collect()
}

fn product(entries: &[(u8, u8, u8)]) -> BoolProduct {
    BoolProduct::from_entries(
        entries
            .iter()
            .map(|&(lo, hi, mask)| (Interval::closed(Wheel(lo), Wheel(hi)), bool_fiber(mask))),
    )
}

fn model_fiber(entries: &[(u8, u8, u8)], key: u8) -> u8 {
    entries
        .iter()
        .rev()
        .find_map(|&(lo, hi, mask)| (lo <= key && key <= hi && mask != 0).then_some(mask))
        .unwrap_or(0)
}

fn assert_product(product: &BoolProduct, model: impl Fn(u8) -> u8) {
    assert_eq!(product.is_empty(), wheel_points().all(|x| model(x.0) == 0));
    assert_eq!(product.is_all(), wheel_points().all(|x| model(x.0) == 3));
    assert!(product.entries().all(|(_, fiber)| !fiber.is_empty()));
    for x in wheel_points() {
        let expected = model(x.0);
        assert_eq!(
            product.fiber(&x).copied(),
            (expected != 0).then(|| bool_fiber(expected))
        );
        for (value, bit) in [(false, 1), (true, 2)] {
            assert_eq!(product.contains(&(x, value)), expected & bit != 0);
        }
    }
}

proptest! {
    #[test]
    fn product_boolean_ops_match_pointwise_fibers(
        a in proptest::collection::vec((0..PERIOD, 0..PERIOD, 0u8..4), 0..16),
        b in proptest::collection::vec((0..PERIOD, 0..PERIOD, 0u8..4), 0..16),
    ) {
        let left = product(&a);
        let right = product(&b);
        let a = |key| model_fiber(&a, key);
        let b = |key| model_fiber(&b, key);
        assert_product(&left, a);
        assert_product(&right, b);
        assert_product(&left.union(&right), |x| a(x) | b(x));
        assert_product(&left.intersection(&right), |x| a(x) & b(x));
        assert_product(&left.difference(&right), |x| a(x) & !b(x));
        assert_product(&left.symmetric_difference(&right), |x| a(x) ^ b(x));
        assert_product(&left.complement(), |x| 3 ^ a(x));
        assert_eq!(left.is_superset(&right), (0..PERIOD).all(|x| b(x) & !a(x) == 0));
        assert_eq!(left.is_subset(&right), (0..PERIOD).all(|x| a(x) & !b(x) == 0));
        assert_eq!(left.is_disjoint(&right), (0..PERIOD).all(|x| a(x) & b(x) == 0));
        assert_eq!(left.union(&left.complement()), BoolProduct::all());
        assert_eq!(left.intersection(&left.complement()), BoolProduct::empty());
        assert_eq!(left.complement().complement(), left);
    }
}

#[derive(Debug)]
struct TrackedFiber<'a> {
    mask: u8,
    tag: usize,
    drops: &'a Cell<u8>,
}

impl PartialEq for TrackedFiber<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.mask == other.mask
    }
}
impl Eq for TrackedFiber<'_> {}

impl ProductFiber for TrackedFiber<'_> {
    fn is_empty_fiber(&self) -> bool {
        self.mask == 0
    }
}
impl Drop for TrackedFiber<'_> {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn product_disjoint_recovery_keeps_all_nonclone_inputs_in_original_order() {
    let drops = [const { Cell::new(0u8) }; 4];
    let ranges = [
        Interval::closed(4u8, 9),
        Interval::all(),
        Interval::closed(1, 6),
        Interval::empty(),
    ];
    let inputs = ranges
        .into_iter()
        .enumerate()
        .map(|(tag, span)| {
            (
                span,
                TrackedFiber {
                    mask: u8::from(tag != 1),
                    tag,
                    drops: &drops[tag],
                },
            )
        })
        .collect();
    let rejected = ProductSet::try_from_disjoint(inputs).unwrap_err();
    assert_eq!(rejected.error.interval, Interval::closed(4, 6));
    assert_eq!(
        rejected
            .input
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        ranges
    );
    assert_eq!(
        rejected
            .input
            .iter()
            .map(|entry| entry.1.tag)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert!(drops.iter().all(|count| count.get() == 0));
    drop(rejected);
    assert!(drops.iter().all(|count| count.get() == 1));
}

#[test]
fn product_disjoint_elides_empty_fibers_and_keeps_the_left_representative() {
    let drops = [const { Cell::new(0u8) }; 4];
    let inputs = [
        (Interval::closed(4u8, 6), 1),
        (Interval::all(), 0),
        (Interval::closed(1, 3), 1),
        (Interval::empty(), 1),
    ]
    .into_iter()
    .enumerate()
    .map(|(tag, (span, mask))| {
        (
            span,
            TrackedFiber {
                mask,
                tag,
                drops: &drops[tag],
            },
        )
    })
    .collect();
    let product = ProductSet::try_from_disjoint(inputs).unwrap();
    let (span, fiber) = product.entries().next().unwrap();
    assert_eq!(product.entries().count(), 1);
    assert_eq!(span, Interval::closed(1, 6));
    assert_eq!(fiber.tag, 2);
    assert_eq!(product.fiber(&6).unwrap().tag, 2);
    assert!(product.fiber(&7).is_none());
    assert_eq!(drops.each_ref().map(Cell::get), [1, 1, 0, 1]);
    drop(product);
    assert!(drops.iter().all(|count| count.get() == 1));
}

#[test]
fn product_with_uninhabited_fibers_is_both_empty_and_full() {
    type EmptyProduct = ProductSet<Wheel, FiniteSet<Infallible>>;
    let empty = EmptyProduct::empty();
    let full = EmptyProduct::all();
    assert_eq!(empty, full);
    assert!(full.is_all());
    assert!(full.is_empty());
    assert!(full.is_disjoint(&full));
    assert_eq!(full.entries().count(), 0);
    assert_eq!(empty.complement(), empty);
    assert_eq!(
        EmptyProduct::try_from_disjoint(vec![(Interval::all(), FiniteSet::all())]).unwrap(),
        full
    );
}

#[test]
fn region_snapshots_accept_cyclic_sets_and_recursive_products() {
    fn assert_snapshot<T: SnapshotValue>(_: &T) {}
    let fiber = cyclic(3);
    assert_snapshot(&fiber);
    let nested = ProductSet::from_entries([(Interval::all(), fiber)]);
    assert_snapshot(&nested);
    let product = ProductSet::<Wheel, _>::from_entries([(Interval::<Wheel>::all(), nested)]);
    assert_snapshot(&product);
    assert!(product.contains(&(Wheel(5), (Wheel(4), Wheel(1)))));
    assert_eq!(product.clone(), product);
    assert_ne!(format!("{product:?}"), "");
    let full_set = FrozenIntervalSet::<u8>::all();
    assert!(<FrozenIntervalSet<u8> as Region>::is_all(&full_set));
    let left_set = FrozenIntervalSet::of(Interval::closed(1_u8, 4));
    let right_set = FrozenIntervalSet::of(Interval::closed(3_u8, 6));
    let sym = <FrozenIntervalSet<u8> as BooleanRegion>::symmetric_difference(&left_set, &right_set);
    for x in 0_u8..=8 {
        assert_eq!(
            sym.contains(&x),
            matches!(x, 1 | 2 | 5 | 6),
            "symmetric difference membership mismatch at {x}"
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bits(u8);

impl Domain for Bits {}
impl Poset for Bits {
    fn leq(&self, other: &Self) -> bool {
        self.0 & !other.0 == 0
    }
}
impl Lattice for Bits {
    fn join(&self, other: &Self) -> Self {
        Self(self.0 | other.0)
    }

    fn meet(&self, other: &Self) -> Self {
        Self(self.0 & other.0)
    }
}
impl BoundedLattice for Bits {
    fn bottom() -> Self {
        Self(0)
    }

    fn top() -> Self {
        Self(3)
    }
}

#[test]
fn downsets_and_upsets_match_exhaustive_partial_order_oracles() {
    let points = [Bits(0), Bits(1), Bits(2), Bits(3)];
    let masks: Vec<_> = (0u8..16)
        .map(|mask| {
            let generators: Vec<_> = points
                .into_iter()
                .filter(|x| mask & (1 << x.0) != 0)
                .collect();
            let down: DownSet<_> = generators.iter().copied().collect();
            let up: UpSet<_> = generators.iter().rev().copied().collect();
            let model_down = points.map(|x| generators.iter().any(|g| x.0 & g.0 == x.0));
            let model_up = points.map(|x| generators.iter().any(|g| x.0 & g.0 == g.0));
            assert_eq!(points.map(|x| down.contains(&x)), model_down);
            assert_eq!(points.map(|x| up.contains(&x)), model_up);
            assert_eq!(down, generators.iter().rev().copied().collect());
            assert_eq!(up, generators.iter().copied().collect());
            for (i, a) in down.generators().iter().enumerate() {
                assert!(
                    down.generators()[i + 1..]
                        .iter()
                        .all(|b| !a.leq(b) && !b.leq(a))
                );
            }
            for (i, a) in up.generators().iter().enumerate() {
                assert!(
                    up.generators()[i + 1..]
                        .iter()
                        .all(|b| !a.leq(b) && !b.leq(a))
                );
            }
            assert_eq!(down.is_empty(), mask == 0);
            assert_eq!(up.is_empty(), mask == 0);
            assert_eq!(down.is_all(), model_down.into_iter().all(|present| present));
            assert_eq!(up.is_all(), model_up.into_iter().all(|present| present));
            (down, up, model_down, model_up)
        })
        .collect();

    assert_eq!(masks[15].0, DownSet::all());
    assert_eq!(masks[15].1, UpSet::all());
    for (down_a, up_a, da, ua) in &masks {
        for (down_b, up_b, db, ub) in &masks {
            let down_union = down_a.union(down_b);
            let down_intersection = down_a.intersection(down_b);
            let up_union = up_a.union(up_b);
            let up_intersection = up_a.intersection(up_b);
            for (i, x) in points.into_iter().enumerate() {
                assert_eq!(down_union.contains(&x), da[i] || db[i]);
                assert_eq!(down_intersection.contains(&x), da[i] && db[i]);
                assert_eq!(up_union.contains(&x), ua[i] || ub[i]);
                assert_eq!(up_intersection.contains(&x), ua[i] && ub[i]);
            }
            assert_eq!(down_a.is_subset(down_b), (0..4).all(|i| !da[i] || db[i]));
            assert_eq!(down_a.is_superset(down_b), (0..4).all(|i| !db[i] || da[i]));
            assert_eq!(up_a.is_subset(up_b), (0..4).all(|i| !ua[i] || ub[i]));
            assert_eq!(up_a.is_superset(up_b), (0..4).all(|i| !ub[i] || ua[i]));
        }
    }
}

#[test]
fn finite_set_of_infallible_obeys_the_single_element_boolean_algebra() {
    fn laws<R: BooleanRegion + core::fmt::Debug>() {
        let empty = R::empty();
        let all = R::all();
        assert_eq!(empty, all);
        assert!(empty.is_empty() && empty.is_all());
        assert!(empty.is_subset(&all) && all.is_superset(&empty));
        assert!(empty.is_disjoint(&all));
        assert_eq!(empty.intersection(&all), empty);
        assert_eq!(empty.union(&all), empty);
        assert_eq!(empty.difference(&all), empty);
        assert_eq!(empty.symmetric_difference(&all), empty);
        assert_eq!(empty.complement(), empty);
    }
    laws::<FiniteSet<Infallible>>();
    assert_eq!(FiniteSet::<Infallible>::all().iter().next(), None);
    assert_eq!(FiniteSet::<Infallible>::all().count(), 0);
}

#[test]
fn universes_share_storage_compare_by_cuts_and_validate_scope_first() {
    fn snapshot<T: SnapshotValue>(_: &T) {}

    let universe = Universe::new(FrozenIntervalSet::of(2u8..=8));
    let shared = universe.clone();
    assert!(ptr::eq(universe.as_set(), shared.as_set()));
    let equivalent = Universe::new(FrozenIntervalSet::from_intervals([2..=5, 6..=8]));
    assert_eq!(shared, equivalent);

    snapshot(&universe);
    let a = universe.try_scope(FrozenIntervalSet::of(3..=5)).unwrap();
    snapshot(&a);
    let b = equivalent.try_scope(FrozenIntervalSet::of(5..=6)).unwrap();
    let overlap = a.try_intersection(&b).unwrap();
    assert_eq!(overlap.inner(), &FrozenIntervalSet::of(5..=5));
    assert!(ptr::eq(overlap.scope().as_set(), universe.as_set()));

    let empty = Scoped::<FrozenIntervalSet<u8>, _>::empty(universe);
    let other_empty = Scoped::empty(Universe::new(FrozenIntervalSet::of(3..=8)));
    assert!(empty.try_union(&other_empty).is_err());
}

// Lexicographic words over {a, b} ending in b form an unbounded dense order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct DenseWord(&'static str);
impl Domain for DenseWord {}
impl WordCodec for DenseWord {
    identity_encoding!();
}
impl OrderedDomain for DenseWord {
    type Density = Dense;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl DenseDomain for DenseWord {}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum DenseCycle {
    First,
    Interior(DenseWord),
    Last,
}

impl Domain for DenseCycle {}
impl WordCodec for DenseCycle {
    identity_encoding!();
}
impl OrderedDomain for DenseCycle {
    type Density = Dense;
    type Lower = frost_interval::Least;
    type Upper = frost_interval::Greatest;
}
impl DenseDomain for DenseCycle {}
impl frost_interval::LowerBounded for DenseCycle {
    fn least() -> Self {
        Self::First
    }
}
impl frost_interval::UpperBounded for DenseCycle {
    fn greatest() -> Self {
        Self::Last
    }
}
impl CyclicDomain for DenseCycle {}

#[test]
fn cyclic_dense_seam_coalesces_around_a_single_excluded_point() {
    let excluded = DenseCycle::Interior(DenseWord("b"));
    let set =
        CyclicSet::from(CyclicInterval::closed(excluded.clone(), excluded.clone())).complement();
    let arcs = set.arcs();
    assert_eq!(arcs.len(), 1);
    assert!(arcs[0].wraps());
    assert!(arcs[0].contains(&DenseCycle::First));
    assert!(arcs[0].contains(&DenseCycle::Last));
    assert!(!arcs[0].contains(&excluded));
    assert_eq!(CyclicSet::from_arcs(arcs), set);
}

fn witness_for_gap<
    V: frost_interval::IntervalKey + frost_interval::ExtensionalDomain + core::fmt::Debug,
>(
    x: V,
    middle: &V,
    y: V,
) {
    let universe = Universe::new(FrozenIntervalSet::from_intervals([
        Interval::at_most(x.clone()),
        Interval::at_least(y.clone()),
    ]));
    let witness = Scoped::try_in_universe(universe.clone(), FrozenIntervalSet::all())
        .unwrap_err()
        .outside;
    assert!(witness.contains(middle));
    assert!(!witness.contains(&x) && !witness.contains(&y));
    assert!(
        universe
            .try_scope(FrozenIntervalSet::of(Interval::at_most(x.clone())))
            .is_ok()
    );
    let gap = Interval::open(x, y);
    assert_eq!(witness.lo(), gap.lo());
    assert_eq!(witness.hi(), gap.hi());
}

#[test]
fn unbounded_dense_universe_returns_exact_open_interval_and_tail_witnesses() {
    witness_for_gap(DenseWord("ab"), &DenseWord("abb"), DenseWord("b"));
    let universe = Universe::new(FrozenIntervalSet::of(Interval::at_most(DenseWord("b"))));
    assert_eq!(
        universe
            .try_scope(FrozenIntervalSet::all())
            .unwrap_err()
            .outside,
        Interval::greater_than(DenseWord("b")),
    );
}

#[test]
fn not_nan_universe_returns_the_gap_between_inclusive_tails() {
    let value = |v| NotNanF64::new(v).unwrap();
    witness_for_gap(value(-1.0), &value(0.0), value(1.0));
}

#[cfg(feature = "std")]
#[test]
fn system_time_universe_returns_open_interval_witness_without_a_rank() {
    use std::time::{Duration, SystemTime};
    let x = SystemTime::UNIX_EPOCH;
    let y = x + Duration::from_secs(2);
    let universe = Universe::new(FrozenIntervalSet::from_intervals([
        Interval::at_most(x),
        Interval::at_least(y),
    ]));
    let gap = universe.as_set().complement();
    let intervals = gap.intervals();
    let expected = Interval::open(x, y);
    assert_eq!(intervals.len(), 1);
    assert_eq!(intervals[0].lo(), expected.lo());
    assert_eq!(intervals[0].hi(), expected.hi());
    assert!(gap.contains(&(x + Duration::from_secs(1))));
    assert!(!gap.contains(&x) && !gap.contains(&y));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TwoPoints(bool);

impl Domain for TwoPoints {}
impl WordCodec for TwoPoints {
    identity_encoding!();
}
impl OrderedDomain for TwoPoints {
    type Density = frost_interval::Continuum;
    type Lower = frost_interval::Least;
    type Upper = frost_interval::Greatest;
}
impl frost_interval::LowerBounded for TwoPoints {
    fn least() -> Self {
        Self(false)
    }
}
impl frost_interval::UpperBounded for TwoPoints {
    fn greatest() -> Self {
        Self(true)
    }
}

#[test]
fn two_point_continuum_has_an_uninhabited_gap_between_cuts() {
    let points = [TwoPoints(false), TwoPoints(true)];
    let universe = Universe::new(FrozenIntervalSet::from_intervals(
        points.map(Interval::singleton),
    ));
    let outside = universe.as_set().complement().intervals();
    assert_eq!(outside.len(), 1);
    let gap = Interval::open(points[0], points[1]);
    assert_eq!(outside[0].lo(), gap.lo());
    assert_eq!(outside[0].hi(), gap.hi());
    for point in points {
        assert!(universe.as_set().contains(&point));
        assert!(!outside[0].contains(&point));
    }
}

#[derive(Clone, PartialEq, Eq)]
struct TaggedFiber {
    occupied: bool,
    tag: u8,
}

impl Region for TaggedFiber {
    type Value = ();
    fn empty() -> Self {
        Self {
            occupied: false,
            tag: 0,
        }
    }
    fn all() -> Self {
        Self {
            occupied: true,
            tag: 0,
        }
    }
    fn is_empty(&self) -> bool {
        !self.occupied
    }
    fn is_all(&self) -> bool {
        self.occupied
    }
    fn contains(&self, (): &()) -> bool {
        self.occupied
    }
    fn is_superset(&self, other: &Self) -> bool {
        self.occupied || other.is_empty()
    }
    fn intersection(&self, other: &Self) -> Self {
        Self {
            occupied: self.occupied && other.occupied,
            tag: self.tag,
        }
    }
}

#[test]
fn product_recognizes_full_coverage_across_distinct_fiber_tags() {
    let product = |start| {
        ProductSet::from_entries([
            (Interval::less_than(4u8), TaggedFiber::all()),
            (
                Interval::at_least(start),
                TaggedFiber {
                    occupied: true,
                    tag: 1,
                },
            ),
        ])
    };
    let full = product(4);
    assert_eq!(full.entries().count(), 2);
    assert!(full.is_all());
    assert!((u8::MIN..=u8::MAX).all(|key| full.contains(&(key, ()))));
    assert!(!product(5).is_all());
}

#[test]
fn scoped_universe_complement_and_all_stay_inside_universe() {
    fn assert_snapshot<T: SnapshotValue>(_: &T) {}

    let universe = Universe::new(FrozenIntervalSet::of(2u8..=8));
    let inner = FrozenIntervalSet::of(3u8..=5);
    let scoped = universe.try_scope(inner).expect("3..=5 fits inside 2..=8");
    assert_snapshot(&scoped);

    let comp = scoped.complement();
    assert_eq!(comp.inner().closed_intervals(), vec![(2, 2), (6, 8)]);
    for x in [2u8, 6, 7, 8] {
        assert!(comp.contains(&x), "{x} must belong to U \\ A");
    }
    for x in [0u8, 1, 3, 4, 5, 9, 255] {
        assert!(!comp.contains(&x), "{x} must not escape U \\ A");
    }
    assert!(universe.try_scope(comp.into_inner()).is_ok());

    let full = Scoped::<FrozenIntervalSet<u8>, _>::all(universe);
    assert_eq!(full.inner().closed_intervals(), vec![(2, 8)]);
    assert!(full.is_all());
    assert!(!scoped.is_all());
}
