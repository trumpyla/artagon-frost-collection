//! Profile projections and a pointwise heterogeneous join over a finite key domain.
#![cfg(all(feature = "alloc", feature = "interval"))]

use frost::SnapshotValue;
use frost::interval::{FrozenIntervalMap, FrozenIntervalSet, IntervalMap, IntervalSet};
use frost::profile::{
    FrozenMap, FrozenMapEngine, FrozenSet, FrozenSetEngine, Intervals, MutableMap, MutableSet,
};
use frost::read::{BatchContains, BatchValueRef, MapTypes, ValueRef};

fn join<'a, E, K, V1, V2>(
    left: &'a E,
    right: &'a FrozenMap<K, V2, E::Profile>,
    keys: impl IntoIterator<Item = K>,
) -> Vec<(K, &'a V1, &'a V2)>
where
    E: FrozenMapEngine<Key = K, Value = V1> + ValueRef<K, Value = V1>,
    FrozenMap<K, V2, E::Profile>: ValueRef<K, Value = V2>,
{
    keys.into_iter()
        .filter_map(|key| {
            let left_value = left.get_ref(&key)?;
            let right_value = right.get_ref(&key)?;
            Some((key, left_value, right_value))
        })
        .collect()
}

#[test]
fn interval_gat_heterogeneous_map_join() {
    let left: FrozenMap<u8, &str, Intervals> =
        FrozenIntervalMap::from_entries([(0..4, "low"), (5..8, "high")]);
    let right: FrozenMap<u8, u16, Intervals> =
        FrozenIntervalMap::from_entries([(2..6, 11), (7..9, 22)]);

    assert_eq!(
        join(&left, &right, u8::MIN..=u8::MAX),
        [
            (2, &"low", &11),
            (3, &"low", &11),
            (5, &"high", &11),
            (7, &"high", &22)
        ]
    );
}

fn check_batch(collection: &impl BatchContains<u8>) {
    let queries = [5, 1, 4, 1, 0];
    let refs = queries.each_ref();
    let expected = [false, true, true, true, false];
    let mut out = [false; 5];
    collection.contains_batch(&queries, &mut out);
    assert_eq!(out, expected);
    out.fill(false);
    collection.contains_ref_batch(&refs, &mut out);
    assert_eq!(out, expected);
    assert_eq!(collection.count_present(&queries), 3);
    assert_eq!(collection.count_ref_present(&refs), 3);
}

#[test]
fn interval_profile_batches_before_and_after_freeze() {
    fn snapshot<T: SnapshotValue>(_: &T) {}
    fn set_profile<E: FrozenSetEngine<Key = u8, Profile = Intervals>>(_: &E) {}

    let set: MutableSet<u8, Intervals> = IntervalSet::from_iter([1, 4]);
    let mut map: MutableMap<u8, String, Intervals> = IntervalMap::empty();
    map.insert(1..=1, String::from("one"));
    map.insert(4..=4, String::from("four"));
    check_batch(&set);
    check_batch(&map);

    let set: FrozenSet<u8, Intervals> = set.freeze();
    let map: FrozenMap<u8, String, Intervals> = map.freeze();
    snapshot(&set);
    snapshot(&map);
    set_profile(&set);
    let concrete: &FrozenIntervalSet<u8> = &set;
    check_batch(concrete);
    check_batch(&map);
}

thread_local! {
    static EVALUATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CAPTURING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CALL_LINE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Probe(u8);

impl Ord for Probe {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        EVALUATIONS.set(EVALUATIONS.get() + 1);
        self.0.cmp(&other.0)
    }
}
impl PartialOrd for Probe {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl frost::interval::Domain for Probe {}
impl frost::interval::WordCodec for Probe {
    type Word = Self;
    fn encode(&self) -> Self {
        EVALUATIONS.set(EVALUATIONS.get() + 1);
        *self
    }
    fn decode(word: &Self) -> Option<Self> {
        Some(*word)
    }
}
impl frost::interval::OrderedDomain for Probe {
    type Density = frost::interval::Continuum;
    type Lower = frost::interval::Least;
    type Upper = frost::interval::Greatest;
}
impl frost::interval::LowerBounded for Probe {
    fn least() -> Self {
        Self(u8::MIN)
    }
}
impl frost::interval::UpperBounded for Probe {
    fn greatest() -> Self {
        Self(u8::MAX)
    }
}
impl frost::interval::CyclicDomain for Probe {}

fn mismatch(method: &str, out_len: usize, line: u32, f: impl FnOnce()) {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if CAPTURING.get() {
                CALL_LINE.set(
                    info.location()
                        .filter(|at| at.file() == file!())
                        .map(std::panic::Location::line),
                );
            } else {
                previous(info);
            }
        }));
    });

    EVALUATIONS.set(0);
    CAPTURING.set(true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    CAPTURING.set(false);
    let payload = result.expect_err("mismatched lengths must panic");
    let expected = format!(
        "{method}: queries.len() is 2 but out.len() is {out_len}; the lengths must be equal"
    );
    assert_eq!(payload.downcast_ref::<String>(), Some(&expected));
    assert_eq!(CALL_LINE.take(), Some(line), "{method} caller location");
    assert_eq!(EVALUATIONS.get(), 0, "{method} evaluated a key");
}

// The method call and line!() expand at the same call site.
macro_rules! check_mismatch {
    ($collection:ident, $method:ident, $queries:expr, $out:ident, $len:ident) => {{
        mismatch(stringify!($method), $len, line!(), || {
            $collection.$method($queries, &mut $out[..$len]);
        });
    }};
}

fn membership_matrix<Q>(collection: &impl BatchContains<Q>, queries: &[Q; 2], occupied: bool) {
    let refs = queries.each_ref();
    let sentinel = [!occupied, true, true];
    for len in [1, 3] {
        let mut slots = sentinel;
        check_mismatch!(collection, contains_batch, queries, slots, len);
        assert_eq!(slots, sentinel);
        check_mismatch!(collection, contains_ref_batch, &refs, slots, len);
        assert_eq!(slots, sentinel);
    }
    let mut slots = [!occupied, true];
    EVALUATIONS.set(0);
    collection.contains_batch(queries, &mut slots);
    assert_eq!(slots, [occupied, false]);
    if occupied {
        assert!(EVALUATIONS.get() > 0);
    }
    slots = [!occupied, true];
    collection.contains_ref_batch(&refs, &mut slots);
    assert_eq!(slots, [occupied, false]);
}

fn value_matrix<M>(map: &M, queries: [Probe; 2], occupied: bool)
where
    M: MapTypes<Key = Probe, Value = i32> + BatchValueRef<Probe, Value = i32>,
{
    let refs = queries.each_ref();
    for len in [1, 3] {
        let mut slots = [Some(&-1); 3];
        check_mismatch!(map, get_batch, &queries, slots, len);
        assert_eq!(slots, [Some(&-1); 3]);
        check_mismatch!(map, get_ref_batch, &refs, slots, len);
        assert_eq!(slots, [Some(&-1); 3]);
    }
    let mut slots = [Some(&-1); 2];
    EVALUATIONS.set(0);
    map.get_ref_batch(&refs, &mut slots);
    assert_eq!(slots, [occupied.then_some(&7), None]);
    if occupied {
        assert!(EVALUATIONS.get() > 0);
    }
    slots.fill(Some(&-1));
    map.get_batch(&queries, &mut slots);
    assert_eq!(slots, [occupied.then_some(&7), None]);
}

#[test]
fn interval_batches_reject_mismatches_before_lookup_or_write() {
    use frost::interval::{CyclicInterval, CyclicSet, FiniteSet, Interval, ProductSet};
    let keys = [Probe(2), Probe(5)];
    for occupied in [false, true] {
        let mut set = IntervalSet::empty();
        let mut map = IntervalMap::empty();
        if occupied {
            set.insert(keys[0]);
            map.insert(Interval::singleton(keys[0]), 7);
        }
        membership_matrix(&set, &keys, occupied);
        membership_matrix(&map, &keys, occupied);
        value_matrix(&map, keys, occupied);
        let (set, map) = (set.freeze(), map.freeze());
        membership_matrix(&set, &keys, occupied);
        membership_matrix(&map, &keys, occupied);
        value_matrix(&map, keys, occupied);

        let arc = CyclicInterval::closed(keys[0], keys[0]);
        let cyclic = CyclicSet::from_arcs(occupied.then_some(arc));
        membership_matrix(&cyclic, &keys, occupied);
        let fiber: FiniteSet<bool> = [true].into_iter().collect();
        let product =
            ProductSet::from_entries(occupied.then_some((Interval::singleton(keys[0]), fiber)));
        membership_matrix(&product, &keys.map(|key| (key, true)), occupied);
    }
}
