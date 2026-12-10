//! Verified prefilter construction, exact reads and ownership recovery.
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::{BTreeMap, btree_map};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{
    BatchContains, BatchValueRef, ElementType, Elements, Entries, Len, LookupRef, MapTypes,
    MayContain, SetContains, SetGet, ValueRef,
};
use frost_core::{Rejected, SealExt, SnapshotValue};
use frost_filter::{FilterError, PrefilterError, Prefiltered};

// Both doubles are move-only. Shared counters observe calls and destruction;
// the stored keys and the filter's answers remain immutable.
#[derive(Debug, Default)]
struct Counts {
    reads: Cell<usize>,
    drops: Cell<usize>,
}

#[derive(Debug)]
struct Probe {
    keys: Vec<String>,
    counts: Rc<Counts>,
}

impl Probe {
    fn new(keys: Vec<String>) -> Self {
        Self {
            keys,
            counts: Rc::default(),
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.counts.drops.set(self.counts.drops.get() + 1);
    }
}

impl<Q: AsRef<[u8]> + ?Sized> MayContain<Q> for Probe {
    fn may_contain(&self, query: &Q) -> bool {
        self.counts.reads.set(self.counts.reads.get() + 1);
        let bytes = query.as_ref();
        self.keys.iter().any(|key| key.as_bytes() == bytes)
            || (!self.keys.is_empty() && bytes == b"alias")
    }
    fn false_positive_bound(&self) -> f64 {
        if self.keys.is_empty() { 0.0 } else { 1.0 }
    }
    fn exact_len(&self) -> usize {
        self.keys.len()
    }
}

impl sealed::SnapshotValue for Probe {}
impl SnapshotValue for Probe {}

#[derive(Debug)]
struct Exact {
    data: BTreeMap<String, u16>,
    counts: Rc<Counts>,
}

impl Exact {
    fn new(keys: &[&str]) -> Self {
        Self {
            data: keys
                .iter()
                .zip(1..)
                .map(|(&k, v)| (k.to_owned(), v))
                .collect(),
            counts: Rc::default(),
        }
    }
    fn lookup(&self, bytes: &[u8]) -> Option<(&String, &u16)> {
        self.counts.reads.set(self.counts.reads.get() + 1);
        self.data.get_key_value(std::str::from_utf8(bytes).ok()?)
    }
}

impl Drop for Exact {
    fn drop(&mut self) {
        self.counts.drops.set(self.counts.drops.get() + 1);
    }
}

impl sealed::SnapshotValue for Exact {}
impl SnapshotValue for Exact {}
impl Len for Exact {
    fn len(&self) -> usize {
        self.data.len()
    }
}
impl ElementType for Exact {
    type Item = String;
}
impl Elements for Exact {
    type Iter<'a> = btree_map::Keys<'a, String, u16>;
    fn elements(&self) -> Self::Iter<'_> {
        self.data.keys()
    }
}
impl MapTypes for Exact {
    type Key = String;
    type Value = u16;
}
impl Entries for Exact {
    type Iter<'a> = btree_map::Iter<'a, String, u16>;
    fn entries(&self) -> Self::Iter<'_> {
        self.data.iter()
    }
}
impl<Q: AsRef<[u8]> + ?Sized> SetContains<Q> for Exact {
    fn contains(&self, q: &Q) -> bool {
        self.lookup(q.as_ref()).is_some()
    }
}
impl<Q: AsRef<[u8]> + ?Sized> BatchContains<Q> for Exact {}
impl<Q: AsRef<[u8]> + ?Sized> SetGet<Q> for Exact {
    fn get(&self, q: &Q) -> Option<&String> {
        self.lookup(q.as_ref()).map(|p| p.0)
    }
}
impl<Q: AsRef<[u8]> + ?Sized> LookupRef<Q> for Exact {
    fn get_key_value(&self, q: &Q) -> Option<(&String, &u16)> {
        self.lookup(q.as_ref())
    }
}
impl<Q: AsRef<[u8]> + ?Sized> ValueRef<Q> for Exact {
    type Value = u16;
    fn get_ref(&self, q: &Q) -> Option<&u16> {
        self.lookup(q.as_ref()).map(|p| p.1)
    }
}
impl<Q: AsRef<[u8]> + ?Sized> BatchValueRef<Q> for Exact {}

type Pair = Prefiltered<Probe, Exact>;

fn keys(names: &[&str]) -> Vec<String> {
    names.iter().map(|&s| s.to_owned()).collect()
}

fn reads<Q: AsRef<[u8]> + ?Sized>(pair: &Pair, queries: [&Q; 4]) {
    let exact = pair.inner();
    let expected = queries.map(|q| exact.get_key_value(q));
    let present = expected.map(|p| p.is_some());
    let values = expected.map(|p| p.map(|(_, v)| v));
    let before = exact.counts.reads.get();
    let probes = pair.filter().counts.reads.get();
    for (q, entry) in queries.into_iter().zip(expected) {
        assert_eq!(pair.contains(q), entry.is_some());
        assert_eq!(pair.get_ref(q), entry.map(|p| p.1));
        assert_eq!(pair.get_key_value(q), entry);
    }
    let mut found = [false; 4];
    pair.contains_ref_batch(&queries, &mut found);
    assert_eq!(found, present);
    let mut out = [None; 4];
    pair.get_ref_batch(&queries, &mut out);
    assert_eq!(out, values);
    // Two hits (including a repeat), one false positive, one definite negative.
    assert_eq!(exact.counts.reads.get() - before, 5 * 3);
    assert_eq!(pair.filter().counts.reads.get() - probes, 5 * 4);
}

#[test]
fn owned_and_borrowed_reads_short_circuit_and_confirm_positives() {
    let pair =
        Pair::try_from_map_parts_checked(Probe::new(keys(&["alpha"])), Exact::new(&["alpha"]))
            .unwrap();
    let names = ["alpha", "missing", "alias", "alpha"];
    reads(&pair, names);
    reads(&pair, names.map(str::as_bytes));
    let owned = names.map(str::to_owned);
    reads(&pair, owned.each_ref());
    let before = pair.inner().counts.reads.get();
    let mut found = [false; 4];
    pair.contains_batch(&owned, &mut found);
    assert_eq!(found, [true, false, false, true]);
    let mut out = [None; 4];
    pair.get_batch(&owned, &mut out);
    assert_eq!(out, [Some(&1), None, None, Some(&1)]);
    assert_eq!(pair.inner().counts.reads.get() - before, 6);
    assert_eq!(pair.len(), 1);
    assert_eq!(
        pair.elements().next(),
        pair.inner().data.first_key_value().map(|p| p.0)
    );
    assert!(std::ptr::eq(
        pair.entries().next().unwrap().1,
        pair.get_ref("alpha").unwrap()
    ));
    let filter_reads = pair.filter().counts.reads.get();
    let exact_reads = pair.inner().counts.reads.get();
    assert_eq!(SetGet::get(&pair, "alpha"), pair.elements().next());
    assert_eq!(pair.filter().counts.reads.get(), filter_reads + 1);
    assert_eq!(pair.inner().counts.reads.get(), exact_reads + 1);
    assert_eq!(SetGet::get(&pair, "omega"), None);
    assert_eq!(pair.filter().counts.reads.get(), filter_reads + 2);
    assert_eq!(pair.inner().counts.reads.get(), exact_reads + 1);
}

#[test]
fn parts_checks_recover_move_only_inputs_and_accept_false_positive_coverage() {
    for check in [
        Pair::try_from_parts_checked,
        Pair::try_from_map_parts_checked,
    ] {
        let f = Probe::new(keys(&["alpha"]));
        let c = Exact::new(&["alpha", "omega"]);
        let (fc, cc) = (Rc::clone(&f.counts), Rc::clone(&c.counts));
        let failure = check(f, c).unwrap_err();
        assert_eq!(failure.error, PrefilterError::MissingExactKey);
        let (f, c) = failure.into_input();
        assert_eq!(c.len(), 2);
        assert_eq!(f.keys, keys(&["alpha"]));
        assert_eq!((fc.drops.get(), cc.drops.get()), (0, 0));
        drop((f, c));
        assert_eq!((fc.drops.get(), cc.drops.get()), (1, 1));

        let pair = check(Probe::new(keys(&["alpha"])), Exact::new(&["alias"])).unwrap();
        assert!(pair.contains("alias"));
        assert!(!pair.contains("alpha"));
        let (filter, exact) = pair.into_inner();
        assert_eq!(filter.keys, keys(&["alpha"]));
        assert_eq!(exact.data.get("alias"), Some(&1));

        let empty = check(Probe::new(Vec::new()), Exact::new(&[])).unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.filter().counts.reads.get(), 0);
        assert!(!empty.contains("alpha"));
        assert_eq!(empty.inner().counts.reads.get(), 0);
    }
}

#[test]
fn builders_check_returned_filters_and_preserve_the_exact_input_on_failure() {
    fn snapshot<T: SnapshotValue>(_: &T) {}

    type Build = fn(Vec<String>) -> Result<Probe, Rejected<Vec<String>, FilterError>>;
    type Constructor = fn(Exact, Build) -> Result<Pair, Rejected<Exact, PrefilterError>>;
    let constructors: [Constructor; 2] = [Pair::try_build_set, Pair::try_build_map];
    for build in constructors {
        let exact = Exact::new(&["alpha", "omega"]);
        let cc = Rc::clone(&exact.counts);
        let pair = build(exact, |keys| Ok(Probe::new(keys))).unwrap();
        snapshot(&pair);
        assert_eq!(pair.filter().keys, keys(&["alpha", "omega"]));
        assert_eq!(pair.get_ref("omega"), Some(&2));
        let (_, exact) = pair.into_inner();
        let failed = build(exact, |keys| {
            Err(rejected(keys, FilterError::CapacityExceeded))
        })
        .unwrap_err();
        assert_eq!(
            failed.error,
            PrefilterError::FilterBuild(FilterError::CapacityExceeded)
        );
        let failed = build(failed.into_input(), |_| Ok(Probe::new(Vec::new()))).unwrap_err();
        assert_eq!(failed.error, PrefilterError::MissingExactKey);
        assert_eq!(failed.input.data.get("omega"), Some(&2));
        assert_eq!(cc.drops.get(), 0);
        drop(failed);
        assert_eq!(cc.drops.get(), 1);
    }
}

#[test]
fn batch_length_errors_precede_all_probes_and_writes() {
    for names in [&[][..], &["alpha"][..]] {
        let pair =
            Pair::try_from_parts_checked(Probe::new(keys(names)), Exact::new(names)).unwrap();
        let queries = keys(&["alpha", "alias"]);
        for len in [1, 3] {
            let mut found = [false, true, false];
            let mut values = [Some(&99); 3];
            let before = pair.filter().counts.reads.get();
            let refs = queries.iter().map(String::as_str).collect::<Vec<_>>();
            assert!(
                catch_unwind(AssertUnwindSafe(
                    || pair.contains_batch(&queries, &mut found[..len])
                ))
                .is_err()
            );
            assert!(
                catch_unwind(AssertUnwindSafe(
                    || pair.contains_ref_batch(&refs, &mut found[..len])
                ))
                .is_err()
            );
            assert!(
                catch_unwind(AssertUnwindSafe(
                    || pair.get_batch(&queries, &mut values[..len])
                ))
                .is_err()
            );
            assert!(
                catch_unwind(AssertUnwindSafe(
                    || pair.get_ref_batch(&refs, &mut values[..len])
                ))
                .is_err()
            );
            assert_eq!(found, [false, true, false]);
            assert_eq!(values, [Some(&99); 3]);
            assert_eq!(pair.filter().counts.reads.get(), before);
            assert_eq!(pair.inner().counts.reads.get(), 0);
        }
    }
}

#[test]
fn sealed_standard_sets_and_maps_support_borrowed_lookups() {
    use std::collections::BTreeSet;

    let exact: BTreeSet<_> = keys(&["alpha", "alias"]).into_iter().collect();
    let set =
        Prefiltered::try_from_parts_checked(Probe::new(keys(&["alpha"])), exact.seal()).unwrap();
    assert!(set.contains("alias"));
    assert!(!set.contains("other"));

    let map = BTreeMap::from([("alpha".to_owned(), 17)]).seal();
    let pair = Prefiltered::try_build_map(map, |keys| Ok(Probe::new(keys))).unwrap();
    assert_eq!(pair.get("alpha"), Some(&17));
    assert_eq!(pair.get("alias"), None);
}

struct FilteredExact(Vec<u64>);
impl sealed::SnapshotValue for FilteredExact {}
impl SnapshotValue for FilteredExact {}
impl ElementType for FilteredExact {
    type Item = u64;
}
impl Elements for FilteredExact {
    type Iter<'a> = std::iter::Filter<std::slice::Iter<'a, u64>, fn(&&u64) -> bool>;
    fn elements(&self) -> Self::Iter<'_> {
        #[allow(clippy::trivially_copy_pass_by_ref)]
        fn keep_even(x: &&u64) -> bool {
            (**x).is_multiple_of(2)
        }
        self.0.iter().filter(keep_even)
    }
}
impl SetContains<u64> for FilteredExact {
    fn contains(&self, query: &u64) -> bool {
        (*query).is_multiple_of(2) && self.0.contains(query)
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn pipelined_batch_chunks_tails_sentinels_and_exact_probe_counts() {
    use frost_filter::{FrozenBinaryFuse8, FrozenXor8};

    let present_names: Vec<String> = (0..32).map(|i| format!("key-{i}")).collect();
    let present_refs: Vec<&str> = present_names.iter().map(String::as_str).collect();
    let pair = Pair::try_from_map_parts_checked(
        Probe::new(present_names.clone()),
        Exact::new(&present_refs),
    )
    .unwrap();

    // Build a 135-query sequence spanning >2 64-item Prefiltered chunks and 0..=3 4-way tails,
    // mixing hits, "alias" false positives, and definite negatives.
    let queries: Vec<String> = (0..135)
        .map(|i| match i % 5 {
            0 => format!("key-{}", i % 32),
            1 => "alias".to_owned(),
            _ => format!("absent-{i}"),
        })
        .collect();
    let query_refs: Vec<&str> = queries.iter().map(String::as_str).collect();
    let sentinel_val: u16 = 9_999;

    for batch_len in [0_usize, 1, 2, 3, 4, 5, 63, 64, 65, 128, 135] {
        let owned_slice = &queries[..batch_len];
        let borrowed_slice = &query_refs[..batch_len];
        let expected_filter_positives = owned_slice
            .iter()
            .filter(|q| pair.filter().keys.contains(q) || q.as_str() == "alias")
            .count();
        let expected_bools: Vec<bool> = owned_slice
            .iter()
            .map(|q| pair.inner().data.contains_key(q))
            .collect();
        let expected_vals: Vec<Option<&u16>> = owned_slice
            .iter()
            .map(|q| pair.inner().data.get(q))
            .collect();

        let f0 = pair.filter().counts.reads.get();
        let e0 = pair.inner().counts.reads.get();
        let mut found_owned = vec![true; batch_len];
        pair.contains_batch(owned_slice, &mut found_owned);
        assert_eq!(found_owned, expected_bools);
        assert_eq!(pair.filter().counts.reads.get() - f0, batch_len);
        assert_eq!(
            pair.inner().counts.reads.get() - e0,
            expected_filter_positives
        );

        let f1 = pair.filter().counts.reads.get();
        let e1 = pair.inner().counts.reads.get();
        let mut found_borrowed = vec![true; batch_len];
        pair.contains_ref_batch(borrowed_slice, &mut found_borrowed);
        assert_eq!(found_borrowed, expected_bools);
        assert_eq!(pair.filter().counts.reads.get() - f1, batch_len);
        assert_eq!(
            pair.inner().counts.reads.get() - e1,
            expected_filter_positives
        );

        let f2 = pair.filter().counts.reads.get();
        let e2 = pair.inner().counts.reads.get();
        let mut vals_owned = vec![Some(&sentinel_val); batch_len];
        pair.get_batch(owned_slice, &mut vals_owned);
        assert_eq!(vals_owned, expected_vals);
        assert_eq!(pair.filter().counts.reads.get() - f2, batch_len);
        assert_eq!(
            pair.inner().counts.reads.get() - e2,
            expected_filter_positives
        );

        let f3 = pair.filter().counts.reads.get();
        let e3 = pair.inner().counts.reads.get();
        let mut vals_borrowed = vec![Some(&sentinel_val); batch_len];
        pair.get_ref_batch(borrowed_slice, &mut vals_borrowed);
        assert_eq!(vals_borrowed, expected_vals);
        assert_eq!(pair.filter().counts.reads.get() - f3, batch_len);
        assert_eq!(
            pair.inner().counts.reads.get() - e3,
            expected_filter_positives
        );
    }

    // Exercise real FrozenBinaryFuse8 and FrozenXor8 4-way pipelined filters inside Prefiltered.
    let fuse_pair =
        Prefiltered::try_build_map(Exact::new(&present_refs), FrozenBinaryFuse8::try_from_keys)
            .unwrap();
    let xor_pair =
        Prefiltered::try_build_map(Exact::new(&present_refs), FrozenXor8::try_from_keys).unwrap();
    let mut fuse_out = vec![true; queries.len()];
    let mut xor_out = vec![true; queries.len()];
    fuse_pair.contains_ref_batch(&query_refs, &mut fuse_out);
    xor_pair.contains_ref_batch(&query_refs, &mut xor_out);
    assert_eq!(fuse_out, xor_out);
    assert!(fuse_pair.inner().counts.reads.get() < queries.len());
    assert!(xor_pair.inner().counts.reads.get() < queries.len());

    // Also exercise `Prefiltered::try_build_set` on a snapshot collection whose
    // `Elements::Iter` has a non-exact `size_hint` (`(0, Some(n))`), covering
    // incremental `try_reserve(1)` growth in `build_filter`.
    let non_exact = FilteredExact((0..32_u64).collect());
    let built_non_exact =
        Prefiltered::try_build_set(non_exact, FrozenBinaryFuse8::try_from_keys).unwrap();
    assert!(built_non_exact.contains(&14));
    assert!(!built_non_exact.contains(&15));
}
