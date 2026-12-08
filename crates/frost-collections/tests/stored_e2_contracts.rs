//! Stored-family contracts of phase E2: batch reads through erased traits and
//! unsized queries, the pre-write length check of every batch method,
//! `MutableOrderedSet::range` parity, relation composition over any multimap,
//! and the read capabilities of the domain regions.

#![cfg(feature = "std")]
#![forbid(unsafe_code)]

use core::cell::{Cell, RefCell};
use core::cmp::Ordering;
use core::hash::{Hash, Hasher};
use core::ops::Bound::{self, Excluded, Included, Unbounded};
use core::ops::RangeInclusive;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use frost::SnapshotValue;
use frost::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap, AdaptiveOrderedMap};
use frost::domain::{Interval, ProductRegion, Region, ScopeMismatch, Scoped};
use frost::family::ordered::{by_bounds, by_endpoint_bounds};
use frost::family::{
    FrozenHashBag, FrozenHashMap, FrozenHashMultimap, FrozenHashSet, FrozenHashSetMultimap,
    FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, MutableHashBag, MutableHashMap, MutableHashMultimap, MutableHashSet,
    MutableHashSetMultimap, MutableOrderedBag, MutableOrderedMap, MutableOrderedMultimap,
    MutableOrderedSet, MutableOrderedSetMultimap,
};
use frost::read::{
    BatchContains, BatchMultimapSliceRef, BatchValueRef, MultimapSliceRef, RangeElements,
    SetContains, ValueRef,
};

// ---------------------------------------------------------------------------
// Panic capture: message and `#[track_caller]` location, without output
// ---------------------------------------------------------------------------

thread_local! {
    static CAPTURE: Cell<bool> = const { Cell::new(false) };
    static LOCATION: RefCell<Option<(String, u32)>> = const { RefCell::new(None) };
    static EVALS: Cell<usize> = const { Cell::new(0) };
}

/// Routes panics of a capturing thread to `LOCATION`; every other panic goes
/// to the hook that was installed before.
fn install_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if CAPTURE.with(Cell::get) {
                let location = info.location().map(|at| (at.file().to_owned(), at.line()));
                LOCATION.with(|slot| *slot.borrow_mut() = location);
            } else {
                previous(info);
            }
        }));
    });
}

struct Caught {
    message: String,
    file: String,
    line: u32,
}

/// Runs `f`, which must panic, and returns what the panic reported.
fn caught(f: impl FnOnce()) -> Caught {
    install_hook();
    CAPTURE.with(|flag| flag.set(true));
    let result = catch_unwind(AssertUnwindSafe(f));
    CAPTURE.with(|flag| flag.set(false));
    let payload = result.expect_err("the call must panic");
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_default();
    let (file, line) = LOCATION
        .with(|slot| slot.borrow_mut().take())
        .expect("the hook records a location");
    Caught {
        message,
        file,
        line,
    }
}

fn panics<T>(f: impl FnOnce() -> T) -> bool {
    install_hook();
    CAPTURE.with(|flag| flag.set(true));
    let result = catch_unwind(AssertUnwindSafe(f));
    CAPTURE.with(|flag| flag.set(false));
    result.is_err()
}

impl Caught {
    /// The panic is the batch length check of `method`, reported at a call
    /// in this file between `lines`.
    fn assert_mismatch(
        &self,
        name: &str,
        method: &str,
        queries: usize,
        out: usize,
        lines: RangeInclusive<u32>,
    ) {
        let message = &self.message;
        assert!(
            message.starts_with(&format!("{method}: ")),
            "{name}: {message}"
        );
        assert!(
            message.contains(&format!("queries.len() is {queries} ")),
            "{name}: {message}"
        );
        assert!(
            message.contains(&format!("out.len() is {out};")),
            "{name}: {message}"
        );
        // `#[track_caller]`: the location is the caller's, not the trait's.
        assert_eq!(self.file, file!(), "{name}: {method}");
        assert!(
            lines.contains(&self.line),
            "{name}: {method} reported line {} outside {lines:?}",
            self.line
        );
    }
}

// ---------------------------------------------------------------------------
// A key that counts every comparison and hash
// ---------------------------------------------------------------------------

fn reset_evals() {
    EVALS.with(|count| count.set(0));
}

fn evals() -> usize {
    EVALS.with(Cell::get)
}

/// Each `eq`, `cmp` and `hash` adds one to the thread's counter, so a lookup
/// in a nonempty collection always counts.
#[derive(Clone, Debug)]
struct Probe(u32);

impl Probe {
    fn tick() {
        EVALS.with(|count| count.set(count.get() + 1));
    }
}

impl PartialEq for Probe {
    fn eq(&self, other: &Self) -> bool {
        Self::tick();
        self.0 == other.0
    }
}
impl Eq for Probe {}
impl PartialOrd for Probe {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Probe {
    fn cmp(&self, other: &Self) -> Ordering {
        Self::tick();
        self.0.cmp(&other.0)
    }
}
impl Hash for Probe {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Self::tick();
        self.0.hash(state);
    }
}

fn probes<C: FromIterator<Probe>>(members: &[u32]) -> C {
    members.iter().copied().map(Probe).collect()
}

/// Key `n` maps to the value `n * 10`.
fn probe_entries<C: FromIterator<(Probe, u32)>>(members: &[u32]) -> C {
    members.iter().map(|&n| (Probe(n), n * 10)).collect()
}

/// Empty and nonempty member lists; `2` is a member of the nonempty one and
/// `9` of neither.
const MEMBER_LISTS: [&[u32]; 2] = [&[], &[1, 2, 3]];
const HIT: u32 = 2;
const MISS: u32 = 9;
/// Output lengths that are shorter and longer than the two queries.
const WRONG_LENGTHS: [usize; 2] = [1, 3];

static SENTINELS: [u32; 3] = [901, 902, 903];

// ---------------------------------------------------------------------------
// Length mismatch: panic before any key evaluation or write
// ---------------------------------------------------------------------------

fn contains_contract<C: BatchContains<Probe>>(name: &str, build: impl Fn(&[u32]) -> C) {
    for members in MEMBER_LISTS {
        let set = build(members);
        let (hit, miss) = (Probe(HIT), Probe(MISS));
        let owned = [miss.clone(), hit.clone()];
        let present = !members.is_empty();

        // Matched lengths: caller order, and the counter is live.
        let mut out = [true, true];
        reset_evals();
        set.contains_ref_batch(&[&miss, &hit], &mut out);
        assert_eq!(out, [false, present], "{name}");
        // A lookup in a nonempty collection evaluates a key.
        assert!(!present || evals() > 0, "{name}: the counter is not live");
        out = [true, true];
        set.contains_batch(&owned, &mut out);
        assert_eq!(out, [false, present], "{name}");
        assert_eq!(
            set.count_ref_present(&[&hit, &miss, &hit]),
            2 * usize::from(present)
        );
        assert_eq!(set.count_present(&owned), usize::from(present), "{name}");

        for out_len in WRONG_LENGTHS {
            let mut cells = [true, false, true];
            reset_evals();
            let first = line!();
            let by_ref = caught(|| set.contains_ref_batch(&[&miss, &hit], &mut cells[..out_len]));
            let sized = caught(|| set.contains_batch(&owned, &mut cells[..out_len]));
            let last = line!();
            assert_eq!(evals(), 0, "{name}: a key was evaluated before the panic");
            assert_eq!(cells, [true, false, true], "{name}: a slot was written");
            by_ref.assert_mismatch(name, "contains_ref_batch", 2, out_len, first..=last);
            sized.assert_mismatch(name, "contains_batch", 2, out_len, first..=last);
        }
    }
}

fn values_contract<M>(name: &str, build: impl Fn(&[u32]) -> M)
where
    M: BatchValueRef<Probe, Value = u32>,
{
    for members in MEMBER_LISTS {
        let map = build(members);
        let (hit, miss) = (Probe(HIT), Probe(MISS));
        let owned = [miss.clone(), hit.clone()];
        let expected = [None, (!members.is_empty()).then_some(&(HIT * 10))];

        let mut out = [Some(&SENTINELS[0]); 2];
        reset_evals();
        map.get_ref_batch(&[&miss, &hit], &mut out);
        assert_eq!(out, expected, "{name}");
        assert!(
            members.is_empty() || evals() > 0,
            "{name}: the counter is not live"
        );
        assert_eq!(out, [map.get_ref(&miss), map.get_ref(&hit)], "{name}");
        out = [Some(&SENTINELS[0]); 2];
        map.get_batch(&owned, &mut out);
        assert_eq!(out, expected, "{name}");

        for out_len in WRONG_LENGTHS {
            let mut cells = [
                Some(&SENTINELS[0]),
                Some(&SENTINELS[1]),
                Some(&SENTINELS[2]),
            ];
            reset_evals();
            let first = line!();
            let by_ref = caught(|| map.get_ref_batch(&[&miss, &hit], &mut cells[..out_len]));
            let sized = caught(|| map.get_batch(&owned, &mut cells[..out_len]));
            let last = line!();
            assert_eq!(evals(), 0, "{name}: a key was evaluated before the panic");
            for (cell, sentinel) in cells.iter().zip(&SENTINELS) {
                assert!(
                    cell.is_some_and(|held| core::ptr::eq(held, sentinel)),
                    "{name}: a slot was written"
                );
            }
            by_ref.assert_mismatch(name, "get_ref_batch", 2, out_len, first..=last);
            sized.assert_mismatch(name, "get_batch", 2, out_len, first..=last);
        }
    }
}

fn fibers_contract<M>(name: &str, build: impl Fn(&[u32]) -> M)
where
    M: BatchMultimapSliceRef<Probe, Value = u32>,
{
    for members in MEMBER_LISTS {
        let map = build(members);
        let (hit, miss) = (Probe(HIT), Probe(MISS));
        let owned = [miss.clone(), hit.clone()];
        let fiber: &[u32] = if members.is_empty() { &[] } else { &[HIT * 10] };

        let mut out: [&[u32]; 2] = [&SENTINELS; 2];
        reset_evals();
        map.get_values_ref_batch(&[&miss, &hit], &mut out);
        assert_eq!(out, [&[][..], fiber], "{name}");
        assert!(
            members.is_empty() || evals() > 0,
            "{name}: the counter is not live"
        );
        assert_eq!(out, [map.get_values(&miss), map.get_values(&hit)], "{name}");
        out = [&SENTINELS; 2];
        map.get_values_batch(&owned, &mut out);
        assert_eq!(out, [&[][..], fiber], "{name}");

        for out_len in WRONG_LENGTHS {
            let mut cells: [&[u32]; 3] = [&SENTINELS[..1], &SENTINELS[1..2], &SENTINELS[2..]];
            reset_evals();
            let first = line!();
            let by_ref = caught(|| map.get_values_ref_batch(&[&miss, &hit], &mut cells[..out_len]));
            let sized = caught(|| map.get_values_batch(&owned, &mut cells[..out_len]));
            let last = line!();
            assert_eq!(evals(), 0, "{name}: a key was evaluated before the panic");
            for (at, cell) in cells.iter().enumerate() {
                assert!(
                    cell.len() == 1 && core::ptr::eq(&raw const cell[0], &raw const SENTINELS[at]),
                    "{name}: a slot was written"
                );
            }
            by_ref.assert_mismatch(name, "get_values_ref_batch", 2, out_len, first..=last);
            sized.assert_mismatch(name, "get_values_batch", 2, out_len, first..=last);
        }
    }
}

#[test]
fn batch_contains_checks_lengths_before_any_evaluation_or_write() {
    contains_contract("FrozenOrderedSet", probes::<FrozenOrderedSet<Probe>>);
    contains_contract("MutableOrderedSet", probes::<MutableOrderedSet<Probe>>);
    contains_contract("FrozenHashSet", probes::<FrozenHashSet<Probe>>);
    contains_contract("MutableHashSet", probes::<MutableHashSet<Probe>>);
    contains_contract("FrozenOrderedBag", probes::<FrozenOrderedBag<Probe>>);
    contains_contract("MutableOrderedBag", probes::<MutableOrderedBag<Probe>>);
    contains_contract("FrozenHashBag", probes::<FrozenHashBag<Probe>>);
    contains_contract("MutableHashBag", probes::<MutableHashBag<Probe>>);
    // `Scoped` forwards each batch method, and the caller location with it.
    contains_contract("Scoped<FrozenOrderedSet>", |members| {
        Scoped::new(7_u8, probes::<FrozenOrderedSet<Probe>>(members))
    });
    contains_contract("Scoped<MutableHashBag>", |members| {
        Scoped::new(7_u8, probes::<MutableHashBag<Probe>>(members))
    });
}

#[test]
fn batch_value_ref_checks_lengths_before_any_evaluation_or_write() {
    values_contract(
        "FrozenOrderedMap",
        probe_entries::<FrozenOrderedMap<Probe, u32>>,
    );
    values_contract(
        "MutableOrderedMap",
        probe_entries::<MutableOrderedMap<Probe, u32>>,
    );
    values_contract("FrozenHashMap", probe_entries::<FrozenHashMap<Probe, u32>>);
    values_contract(
        "MutableHashMap",
        probe_entries::<MutableHashMap<Probe, u32>>,
    );
    values_contract(
        "AdaptiveOrderedMap",
        probe_entries::<AdaptiveOrderedMap<Probe, u32>>,
    );
    values_contract(
        "AdaptiveHashMap",
        probe_entries::<AdaptiveHashMap<Probe, u32>>,
    );
    values_contract("AdaptiveFrozenHashMap", |members| {
        probe_entries::<AdaptiveHashMap<Probe, u32>>(members).freeze()
    });
}

#[test]
fn batch_multimap_slices_check_lengths_before_any_evaluation_or_write() {
    fibers_contract(
        "FrozenOrderedMultimap",
        probe_entries::<FrozenOrderedMultimap<Probe, u32>>,
    );
    fibers_contract(
        "MutableOrderedMultimap",
        probe_entries::<MutableOrderedMultimap<Probe, u32>>,
    );
    fibers_contract(
        "FrozenOrderedSetMultimap",
        probe_entries::<FrozenOrderedSetMultimap<Probe, u32>>,
    );
    fibers_contract(
        "MutableOrderedSetMultimap",
        probe_entries::<MutableOrderedSetMultimap<Probe, u32>>,
    );
    fibers_contract(
        "FrozenHashMultimap",
        probe_entries::<FrozenHashMultimap<Probe, u32>>,
    );
    fibers_contract(
        "MutableHashMultimap",
        probe_entries::<MutableHashMultimap<Probe, u32>>,
    );
    fibers_contract(
        "FrozenHashSetMultimap",
        probe_entries::<FrozenHashSetMultimap<Probe, u32>>,
    );
    fibers_contract(
        "MutableHashSetMultimap",
        probe_entries::<MutableHashSetMultimap<Probe, u32>>,
    );
}

// ---------------------------------------------------------------------------
// Erased traits over unsized queries
// ---------------------------------------------------------------------------

fn words<C: FromIterator<String>>() -> C {
    ["a", "b", "c"].into_iter().map(str::to_owned).collect()
}

fn erased_contains(name: &str, set: &dyn BatchContains<str>) {
    let queries = ["a", "z", "c", "a"];
    let mut out = [false; 4];
    set.contains_ref_batch(&queries, &mut out);
    assert_eq!(out, [true, false, true, true], "{name}");
    assert_eq!(out, queries.map(|query| set.contains(query)), "{name}");
    assert_eq!(set.count_ref_present(&queries), 3, "{name}");
    // No query and no slot is a valid batch.
    set.contains_ref_batch(&[], &mut []);
    assert_eq!(set.count_ref_present(&[]), 0, "{name}");
}

#[test]
fn erased_batch_contains_answers_str_queries_in_caller_order() {
    erased_contains("FrozenOrderedSet", &words::<FrozenOrderedSet<String>>());
    erased_contains("MutableOrderedSet", &words::<MutableOrderedSet<String>>());
    erased_contains("FrozenHashSet", &words::<FrozenHashSet<String>>());
    erased_contains("MutableHashSet", &words::<MutableHashSet<String>>());
    erased_contains("FrozenOrderedBag", &words::<FrozenOrderedBag<String>>());
    erased_contains("MutableOrderedBag", &words::<MutableOrderedBag<String>>());
    erased_contains("FrozenHashBag", &words::<FrozenHashBag<String>>());
    erased_contains("MutableHashBag", &words::<MutableHashBag<String>>());
    erased_contains(
        "Interval<String>",
        &Interval::closed("a".to_owned(), "c".to_owned()),
    );
    erased_contains(
        "Scoped<FrozenHashSet<String>>",
        &Scoped::new(1_u8, words::<FrozenHashSet<String>>()),
    );
    erased_contains(
        "Scoped<Interval<String>>",
        &Scoped::new(1_u8, Interval::closed("a".to_owned(), "c".to_owned())),
    );
}

fn word_pairs<C: FromIterator<(String, String)>>() -> C {
    [("a", "A"), ("b", "B")]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// An unsized view: the values of a `String`-valued map, read as `str`.
struct StrValues<'a, M>(&'a M);

impl<M: ValueRef<str, Value = String>> ValueRef<str> for StrValues<'_, M> {
    type Value = str;
    fn get_ref(&self, query: &str) -> Option<&str> {
        self.0.get_ref(query).map(String::as_str)
    }
}
impl<M: ValueRef<str, Value = String>> BatchValueRef<str> for StrValues<'_, M> {}

fn erased_values<M: BatchValueRef<str, Value = String>>(name: &str, map: &M) {
    let queries = ["b", "z", "a"];

    let sized: &dyn BatchValueRef<str, Value = String> = map;
    let mut out = [None; 3];
    sized.get_ref_batch(&queries, &mut out);
    assert_eq!(
        out.map(|value| value.map(String::as_str)),
        [Some("B"), None, Some("A")],
        "{name}"
    );
    assert_eq!(out, queries.map(|query| sized.get_ref(query)), "{name}");

    let view = StrValues(map);
    let erased: &dyn BatchValueRef<str, Value = str> = &view;
    let mut out: [Option<&str>; 3] = [None; 3];
    erased.get_ref_batch(&queries, &mut out);
    assert_eq!(out, [Some("B"), None, Some("A")], "{name}: str values");
}

#[test]
fn erased_batch_value_ref_serves_string_and_str_values() {
    erased_values("FrozenOrderedMap", &word_pairs::<FrozenOrderedMap<_, _>>());
    erased_values(
        "MutableOrderedMap",
        &word_pairs::<MutableOrderedMap<_, _>>(),
    );
    erased_values("FrozenHashMap", &word_pairs::<FrozenHashMap<_, _>>());
    erased_values("MutableHashMap", &word_pairs::<MutableHashMap<_, _>>());
    erased_values(
        "AdaptiveOrderedMap",
        &word_pairs::<AdaptiveOrderedMap<_, _>>(),
    );
    erased_values("AdaptiveHashMap", &word_pairs::<AdaptiveHashMap<_, _>>());
    let frozen: AdaptiveFrozenHashMap<String, String> =
        word_pairs::<AdaptiveHashMap<_, _>>().freeze();
    erased_values("AdaptiveFrozenHashMap", &frozen);
}

fn word_fibers<C: FromIterator<(String, u32)>>() -> C {
    [("k", 2), ("j", 7), ("k", 1), ("k", 2)]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn erased_fibers(name: &str, map: &dyn BatchMultimapSliceRef<str, Value = u32>, k: &[u32]) {
    let queries = ["k", "absent", "j"];
    let mut out: [&[u32]; 3] = [&SENTINELS; 3];
    map.get_values_ref_batch(&queries, &mut out);
    assert_eq!(out, [k, &[], &[7]], "{name}");
    assert_eq!(out, queries.map(|query| map.get_values(query)), "{name}");
}

#[test]
fn erased_batch_multimap_slices_answer_str_queries() {
    let sequence: &[u32] = &[2, 1, 2];
    let set: &[u32] = &[1, 2];
    erased_fibers(
        "FrozenOrderedMultimap",
        &word_fibers::<FrozenOrderedMultimap<_, _>>(),
        sequence,
    );
    erased_fibers(
        "MutableOrderedMultimap",
        &word_fibers::<MutableOrderedMultimap<_, _>>(),
        sequence,
    );
    erased_fibers(
        "FrozenHashMultimap",
        &word_fibers::<FrozenHashMultimap<_, _>>(),
        sequence,
    );
    erased_fibers(
        "MutableHashMultimap",
        &word_fibers::<MutableHashMultimap<_, _>>(),
        sequence,
    );
    erased_fibers(
        "FrozenOrderedSetMultimap",
        &word_fibers::<FrozenOrderedSetMultimap<_, _>>(),
        set,
    );
    erased_fibers(
        "MutableOrderedSetMultimap",
        &word_fibers::<MutableOrderedSetMultimap<_, _>>(),
        set,
    );
    erased_fibers(
        "FrozenHashSetMultimap",
        &word_fibers::<FrozenHashSetMultimap<_, _>>(),
        set,
    );
    erased_fibers(
        "MutableHashSetMultimap",
        &word_fibers::<MutableHashSetMultimap<_, _>>(),
        set,
    );
}

// ---------------------------------------------------------------------------
// Relation composition over any multimap
// ---------------------------------------------------------------------------

type Join = Vec<(&'static str, Vec<char>)>;

/// Independent relational join: `{(a, c) | exists b: (a, b) and (b, c)}`.
fn join_oracle(left: &[(&'static str, u8)], right: &[(u8, char)]) -> Join {
    let mut joined: BTreeMap<&'static str, BTreeSet<char>> = BTreeMap::new();
    for &(a, b) in left {
        for &(middle, c) in right {
            if b == middle {
                joined.entry(a).or_default().insert(c);
            }
        }
    }
    joined
        .into_iter()
        .map(|(a, image)| (a, image.into_iter().collect()))
        .collect()
}

fn composed<M>(left: &FrozenOrderedSetMultimap<&'static str, u8>, right: &M) -> Join
where
    M: MultimapSliceRef<u8, Value = char> + ?Sized,
{
    left.compose(right)
        .iter()
        .map(|(a, image)| (*a, image.to_vec()))
        .collect()
}

#[test]
fn compose_reads_any_multimap_as_the_relation_of_its_values() {
    // A diamond (`a` reaches `x` through 1 and 2), an unmatched key (`c`),
    // and right fibers that are unordered and hold duplicates.
    let left = [("a", 1), ("a", 2), ("b", 3), ("c", 9), ("d", 2)];
    let right = [
        (1, 'y'),
        (1, 'x'),
        (1, 'y'),
        (2, 'x'),
        (3, 'z'),
        (3, 'z'),
        (4, 'w'),
    ];
    let expected = join_oracle(&left, &right);
    assert_eq!(
        expected,
        [("a", vec!['x', 'y']), ("b", vec!['z']), ("d", vec!['x'])]
    );

    let relation: FrozenOrderedSetMultimap<&str, u8> = left.into_iter().collect();
    let name = "right operand";
    let sequence: FrozenOrderedMultimap<u8, char> = right.into_iter().collect();
    assert_eq!(sequence.get_values(&1), ['y', 'x', 'y'], "a sequence fiber");
    assert_eq!(composed(&relation, &sequence), expected, "{name}: sequence");
    let hashed: FrozenHashMultimap<u8, char> = right.into_iter().collect();
    assert_eq!(
        composed(&relation, &hashed),
        expected,
        "{name}: hash sequence"
    );
    let mutable: MutableOrderedMultimap<u8, char> = right.into_iter().collect();
    assert_eq!(composed(&relation, &mutable), expected, "{name}: mutable");
    let mutable_set: MutableHashSetMultimap<u8, char> = right.into_iter().collect();
    assert_eq!(
        composed(&relation, &mutable_set),
        expected,
        "{name}: mutable set"
    );
    let set: FrozenHashSetMultimap<u8, char> = right.into_iter().collect();
    assert_eq!(composed(&relation, &set), expected, "{name}: hash set");
    let erased: &dyn MultimapSliceRef<u8, Value = char> = &sequence;
    assert_eq!(composed(&relation, erased), expected, "{name}: erased");

    // The hash relation gives the same fibers.
    let hash_relation: FrozenHashSetMultimap<&str, u8> = left.into_iter().collect();
    let by_hash = hash_relation.compose(&sequence);
    assert_eq!(by_hash.distinct_keys_len(), expected.len());
    for (a, image) in &expected {
        assert_eq!(by_hash.get_values(a), image.as_slice());
    }

    // An empty operand on either side gives the empty relation.
    let nothing = FrozenOrderedMultimap::<u8, char>::default();
    assert!(relation.compose(&nothing).is_empty());
    let no_relation = FrozenOrderedSetMultimap::<&str, u8>::default();
    assert!(no_relation.compose(&sequence).is_empty());
}

// ---------------------------------------------------------------------------
// MutableOrderedSet::range parity
// ---------------------------------------------------------------------------

fn all_bounds() -> Vec<Bound<u8>> {
    let mut bounds = vec![Unbounded];
    for value in 0..=4 {
        bounds.push(Included(value));
        bounds.push(Excluded(value));
    }
    bounds
}

fn accepts(low: Bound<u8>, high: Bound<u8>, value: u8) -> bool {
    let above = match low {
        Included(bound) => value >= bound,
        Excluded(bound) => value > bound,
        Unbounded => true,
    };
    let below = match high {
        Included(bound) => value <= bound,
        Excluded(bound) => value < bound,
        Unbounded => true,
    };
    above && below
}

/// Bounds with `start > end`, which a nonempty ordered collection rejects.
const REVERSED: (Bound<u8>, Bound<u8>) = (Included(5), Excluded(1));

/// The bounds `BTreeSet::range` rejects.
fn rejected(low: Bound<u8>, high: Bound<u8>) -> bool {
    match (low, high) {
        (Excluded(start), Excluded(end)) => start >= end,
        (Included(start) | Excluded(start), Included(end) | Excluded(end)) => start > end,
        _ => false,
    }
}

#[test]
fn mutable_ordered_set_range_matches_the_ordered_families() {
    let member_lists: [&[u8]; 4] = [&[], &[2], &[1, 3], &[0, 1, 2, 3, 4]];
    for members in member_lists {
        let set: MutableOrderedSet<u8> = members.iter().copied().collect();
        let frozen: FrozenOrderedSet<u8> = members.iter().copied().collect();
        let native: BTreeSet<u8> = members.iter().copied().collect();
        for low in all_bounds() {
            for high in all_bounds() {
                let bounds = (low, high);
                let case = format!("{members:?} {bounds:?}");
                if !members.is_empty() && rejected(low, high) {
                    assert!(panics(|| set.range(bounds).count()), "{case}");
                    assert!(
                        panics(|| set.range_by_bounds::<u8, _>(bounds).count()),
                        "{case}"
                    );
                    assert!(panics(|| set.range_elements(bounds).count()), "{case}");
                    // The frozen partner and the native control reject too.
                    assert!(panics(|| frozen.range(bounds).count()), "{case}");
                    assert!(panics(|| native.range(bounds).count()), "{case}");
                    continue;
                }
                // An empty set accepts every pair of bounds.
                let expected: Vec<u8> = members
                    .iter()
                    .copied()
                    .filter(|&value| accepts(low, high, value))
                    .collect();
                let reversed: Vec<u8> = expected.iter().rev().copied().collect();
                assert_eq!(
                    set.range(bounds).copied().collect::<Vec<_>>(),
                    expected,
                    "{case}"
                );
                assert_eq!(
                    set.range(bounds).rev().copied().collect::<Vec<_>>(),
                    reversed,
                    "{case}"
                );
                assert_eq!(
                    set.range_by_bounds::<u8, _>(bounds)
                        .copied()
                        .collect::<Vec<_>>(),
                    expected,
                    "{case}"
                );
                assert_eq!(
                    set.range_elements(bounds).copied().collect::<Vec<_>>(),
                    expected,
                    "{case}"
                );
                assert_eq!(
                    frozen.range(bounds).copied().collect::<Vec<_>>(),
                    expected,
                    "{case}"
                );
                if !rejected(low, high) {
                    assert_eq!(
                        native.range(bounds).copied().collect::<Vec<_>>(),
                        expected,
                        "{case}"
                    );
                }
            }
        }
    }

    // A set emptied by removal is empty: it accepts rejected bounds too.
    let mut drained: MutableOrderedSet<u8> = [7].into_iter().collect();
    assert!(drained.remove(&7));
    assert_eq!(drained.range(REVERSED).count(), 0);
    assert_eq!(drained.range((Excluded(3), Excluded(3))).count(), 0);
    assert_eq!(drained.range_by_bounds::<u8, _>(REVERSED).next_back(), None);
    assert_eq!(drained.range_elements(REVERSED).count(), 0);
    drained.insert(7);
    assert_eq!(drained.range(..).collect::<Vec<_>>(), [&7]);
    assert!(panics(|| drained.range(REVERSED).count()));
}

#[test]
fn mutable_ordered_set_range_accepts_borrowed_bounds() {
    let set: MutableOrderedSet<String> = ["a", "c", "f"].into_iter().map(str::to_owned).collect();
    let listed = |range: frost::family::sets::OrderedSetRange<'_, String>| -> Vec<String> {
        range.cloned().collect()
    };
    assert_eq!(listed(set.range("a".."f")), ["a", "c"]);
    assert_eq!(listed(set.range(..)), ["a", "c", "f"]);
    let low = String::from("b");
    assert_eq!(listed(set.range(&low..)), ["c", "f"]);
    assert_eq!(listed(set.range(low.clone()..=String::from("c"))), ["c"]);
    assert_eq!(
        listed(set.range(by_bounds::<str, _>((Excluded("a"), Unbounded)))),
        ["c", "f"]
    );
    assert_eq!(listed(set.range(by_endpoint_bounds("c"..="f"))), ["c", "f"]);
    assert_eq!(
        listed(set.range_by_bounds::<str, _>((Unbounded, Excluded("c")))),
        ["a"]
    );
    assert_eq!(
        set.range("a"..="f").next_back().map(String::as_str),
        Some("f")
    );

    // `'static` members stay `'static` under a bound that lives less long.
    let statics: MutableOrderedSet<&'static str> = ["alpha", "beta", "gamma"].into_iter().collect();
    let kept: Vec<&'static str> = {
        let prefix = String::from("b");
        statics
            .range_by_bounds::<str, _>((Included(prefix.as_str()), Unbounded))
            .copied()
            .collect()
    };
    assert_eq!(kept, ["beta", "gamma"]);
}

// ---------------------------------------------------------------------------
// Domain regions
// ---------------------------------------------------------------------------

#[test]
fn domain_regions_answer_membership_and_batches() {
    let interval = Interval::closed(10_u32, 20);
    let queries = [9, 10, 20, 21];
    let mut out = [true; 4];
    interval.contains_batch(&queries, &mut out);
    assert_eq!(out, [false, true, true, false]);
    assert_eq!(
        out,
        queries.map(|query| SetContains::contains(&interval, &query))
    );
    assert_eq!(interval.count_present(&queries), 2);
    interval.contains_ref_batch(&[&21, &20], &mut out[..2]);
    assert_eq!(out[..2], [false, true]);
    assert_eq!(Interval::<u32>::empty().count_present(&queries), 0);
    assert_eq!(Interval::<u32>::all().count_present(&queries), 4);

    // Borrowed byte queries on an owned-bytes interval.
    let bytes = Interval::closed_open(b"b".to_vec(), b"d".to_vec());
    let erased: &dyn BatchContains<[u8]> = &bytes;
    let mut out = [true; 3];
    erased.contains_ref_batch(&[b"a", b"c", b"d"], &mut out);
    assert_eq!(out, [false, true, false]);

    // A product holds a pair when each side holds its component.
    let product = ProductRegion::new(Interval::closed(0_u8, 3), Interval::closed(5_u8, 9));
    let pairs = [(1, 5), (1, 4), (4, 5), (3, 9)];
    let mut out = [false; 4];
    product.contains_batch(&pairs, &mut out);
    assert_eq!(out, [true, false, false, true]);
    assert_eq!(out, pairs.map(|pair| Region::contains(&product, &pair)));
    assert_eq!(product.count_present(&pairs), 2);
    let empty = ProductRegion::new(Interval::closed(0_u8, 3), Interval::<u8>::empty());
    assert_eq!(empty.count_present(&pairs), 0);
    let erased: &dyn BatchContains<(u8, u8)> = &product;
    assert_eq!(erased.count_ref_present(&[&(0, 5), &(0, 0)]), 1);
}

#[test]
fn scoped_membership_is_per_collection_and_binary_operations_check_scopes() {
    let east = Scoped::new(1_u8, Interval::closed(0_u32, 9));
    let west = Scoped::new(2_u8, Interval::closed(5_u32, 20));
    let queries = [3, 7, 15];

    // One scoped operand: each answers for its own collection.
    let mut out = [false; 3];
    east.contains_batch(&queries, &mut out);
    assert_eq!(out, [true, true, false]);
    west.contains_batch(&queries, &mut out);
    assert_eq!(out, [false, true, true]);
    assert_eq!(
        out,
        queries.map(|query| SetContains::contains(&west, &query))
    );
    assert_eq!(east.count_present(&queries), 2);
    assert_eq!(west.count_ref_present(&[&3, &15]), 1);

    // Two scoped operands: the scopes are compared first, also when both
    // regions are empty.
    let mismatch = ScopeMismatch { left: 1, right: 2 };
    assert_eq!(east.try_intersection(&west), Err(mismatch));
    let no_east = Scoped::<Interval<u32>, u8>::empty(1);
    let no_west = Scoped::<Interval<u32>, u8>::empty(2);
    assert_eq!(no_east.try_intersection(&no_west), Err(mismatch));
    assert_eq!(no_east.try_is_subset(&no_west), Err(mismatch));
    assert_eq!(no_east.try_is_disjoint(&no_west), Err(mismatch));
    // The same scope gives the region answer.
    let near = Scoped::new(1_u8, Interval::closed(5_u32, 20));
    let both = east.try_intersection(&near).unwrap();
    east.contains_batch(&queries, &mut out);
    assert_eq!(both.count_present(&queries), 1);
    assert_eq!(out, [true, true, false]);
}

fn admits<T: SnapshotValue>() {}

#[test]
fn domain_regions_are_snapshot_values_when_their_components_are() {
    admits::<Interval<u32>>();
    admits::<Interval<String>>();
    admits::<Scoped<Interval<u32>, u8>>();
    admits::<ProductRegion<Interval<u8>, Interval<u16>>>();
    admits::<Scoped<ProductRegion<Interval<u8>, Scoped<Interval<u8>, u64>>, String>>();
    admits::<Scoped<FrozenOrderedSet<String>, u8>>();
    admits::<ProductRegion<FrozenOrderedBag<u8>, FrozenOrderedSetMultimap<u8, u8>>>();
}
