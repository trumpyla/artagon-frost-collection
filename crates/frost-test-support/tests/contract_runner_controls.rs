//! Positive and negative control self-tests for every contract conformance
//! runner and expression-position macro in `frost_test_support::contracts`.
//!
//! Each test proves both that a clean lawful implementation passes and that
//! deliberately buggy implementations (off-by-one length, inherent/UFCS
//! divergence, dropped representative tag, premature drop on rejection,
//! pre-check write or lookup on batch mismatch, inverted policy cutoff, dead
//! advertised candidate, value-equality CAS, etc.) trigger exact assertion
//! failures.
#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use frost_test_support::contracts::exotic::RANK_SELECT_BOUNDARY_LENS;
use frost_test_support::contracts::ownership::panic_payload_message;
use frost_test_support::contracts::policy::{
    ObservedLayout, PolicyDecision, assert_invalid_fpr_targets_rejected,
};
use frost_test_support::contracts::{
    BOUNDARY_SIZES, ConstantBuildHasher, ContractScope, DeterministicBuildHasher, TaggedKey,
    budget_sweep, canonical_permutations, deterministic_hash, subset_pairs_of_universe,
    threshold_neighbors,
};
use frost_test_support::fpr_bounds::FprBounds;
use frost_test_support::trackers::{
    CountedKey, DropTracked, DropTracker, Operation, PanicProbe, QueryCounters,
};
use frost_test_support::{
    assert_amq, assert_backend_differential_parity, assert_bimap_pair_conformance,
    assert_frost_adapter, assert_frost_algebra, assert_frost_batch, assert_frost_domain,
    assert_frost_iter, assert_frost_publication, assert_frost_queries, assert_frost_read,
    assert_frost_reclaim, assert_frost_rejected, assert_frost_rep, assert_frost_representatives,
    assert_frost_round_trip, assert_frost_set_laws, assert_frost_unwind, assert_frost_value,
    assert_interval, assert_lpm, assert_policy_crossovers, assert_policy_plan_matches_build,
    assert_policy_rejected_recovery, assert_prefiltered, assert_prefix, assert_rank_select,
    assert_snapshot_store, assert_static_fn,
};

fn assert_fails(label: &str, needle: &str, f: impl FnOnce()) {
    let outcome = catch_unwind(AssertUnwindSafe(f));
    let payload = outcome
        .err()
        .unwrap_or_else(|| panic!("negative control {label:?} unexpectedly passed"));
    let msg = panic_payload_message(payload.as_ref());
    assert!(
        msg.contains(needle),
        "negative control {label:?} panicked with unexpected message {msg:?} (expected substring {needle:?})"
    );
}

// ---------------------------------------------------------------------------
// 1. Read (`R`) + UFCS inherent/trait parity
// ---------------------------------------------------------------------------

trait LocalLen {
    fn len_trait(&self) -> usize;
    fn is_empty_trait(&self) -> bool;
}

struct MockSet {
    items: Vec<u64>,
    bug_off_by_one_len: bool,
    bug_trait_divergence: bool,
    bug_unsorted: bool,
}

impl MockSet {
    fn from_slice(xs: &[u64]) -> Self {
        let sorted: BTreeSet<u64> = xs.iter().copied().collect();
        Self {
            items: sorted.into_iter().collect(),
            bug_off_by_one_len: false,
            bug_trait_divergence: false,
            bug_unsorted: false,
        }
    }

    fn len(&self) -> usize {
        if self.bug_off_by_one_len {
            self.items.len() + 1
        } else {
            self.items.len()
        }
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn observe(&self) -> Vec<u64> {
        let mut out = self.items.clone();
        if self.bug_unsorted {
            out.reverse();
        }
        out
    }
}

impl LocalLen for MockSet {
    fn len_trait(&self) -> usize {
        if self.bug_trait_divergence {
            self.items.len().saturating_add(2)
        } else {
            self.len()
        }
    }

    fn is_empty_trait(&self) -> bool {
        self.is_empty()
    }
}

#[test]
fn read_contract_passes_clean_and_catches_off_by_one_and_trait_divergence() {
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty_0", vec![]),
        ("singleton_1", vec![42]),
        ("pair_2", vec![9, 2]),
        ("triple_dups_3", vec![5, 1, 5, 3]),
        ("n17", (0_u64..17).rev().collect()),
    ];
    let oracle = |xs: &Vec<u64>| -> Vec<u64> {
        let s: BTreeSet<u64> = xs.iter().copied().collect();
        s.into_iter().collect()
    };

    // Clean pass (named UFCS form).
    assert_frost_read!(
        scope: ContractScope::new("mock_ordered_set", "default"),
        fixtures: &fixtures,
        build: |xs| MockSet::from_slice(xs),
        oracle: oracle,
        len: MockSet::len,
        trait_len: <MockSet as LocalLen>::len_trait,
        is_empty: MockSet::is_empty,
        trait_is_empty: <MockSet as LocalLen>::is_empty_trait,
        observe: MockSet::observe,
        normalize: |v| v,
    );

    // Negative control 1: off-by-one len.
    assert_fails("off_by_one_len", "len mismatch vs oracle", || {
        assert_frost_read!(
            scope: ContractScope::new("mock_ordered_set", "default"),
            fixtures: &fixtures,
            build: |xs| {
                let mut m = MockSet::from_slice(xs);
                m.bug_off_by_one_len = true;
                m
            },
            oracle: oracle,
            len: MockSet::len,
            trait_len: <MockSet as LocalLen>::len_trait,
            is_empty: MockSet::is_empty,
            trait_is_empty: <MockSet as LocalLen>::is_empty_trait,
            observe: MockSet::observe,
            normalize: |v| v,
        );
    });

    // Negative control 2: inherent vs UFCS trait divergence.
    assert_fails("trait_len_divergence", "inherent vs UFCS", || {
        assert_frost_read!(
            scope: ContractScope::new("mock_ordered_set", "default"),
            fixtures: &fixtures,
            build: |xs| {
                let mut m = MockSet::from_slice(xs);
                m.bug_trait_divergence = true;
                m
            },
            oracle: oracle,
            len: MockSet::len,
            trait_len: <MockSet as LocalLen>::len_trait,
            is_empty: MockSet::is_empty,
            trait_is_empty: <MockSet as LocalLen>::is_empty_trait,
            observe: MockSet::observe,
            normalize: |v| v,
        );
    });

    // Negative control 3: ordered family returning reversed order (normalize is identity!).
    assert_fails("ordered_wrong_order", "projected elements differ", || {
        assert_frost_read!(
            scope: ContractScope::new("mock_ordered_set", "default"),
            fixtures: &fixtures,
            build: |xs| {
                let mut m = MockSet::from_slice(xs);
                m.bug_unsorted = true;
                m
            },
            oracle: oracle,
            len: MockSet::len,
            trait_len: <MockSet as LocalLen>::len_trait,
            is_empty: MockSet::is_empty,
            trait_is_empty: <MockSet as LocalLen>::is_empty_trait,
            observe: MockSet::observe,
            normalize: |v| v,
        );
    });
}

// ---------------------------------------------------------------------------
// 2. Iterator (`I`) — all compile-time flag arms + partial drop
// ---------------------------------------------------------------------------

struct BadFusedIter {
    items: Vec<u64>,
    idx: usize,
    re_emitted: bool,
}

impl Iterator for BadFusedIter {
    type Item = u64;

    fn next(&mut self) -> Option<Self::Item> {
        if self.idx < self.items.len() {
            let v = self.items[self.idx];
            self.idx += 1;
            Some(v)
        } else if !self.re_emitted {
            self.re_emitted = true;
            None
        } else {
            Some(999)
        }
    }
}

impl std::iter::FusedIterator for BadFusedIter {}

struct BadHintIter {
    inner: std::vec::IntoIter<u64>,
}

impl Iterator for BadHintIter {
    type Item = u64;

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.inner.len() + 5, Some(self.inner.len() + 5))
    }
}

struct LeakingOwnedIter<T> {
    inner: std::vec::IntoIter<T>,
    _leaked: Vec<T>,
}

impl<T> Iterator for LeakingOwnedIter<T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
}

fn check_iter_positive_flags(scope: &ContractScope) {
    for &n in &BOUNDARY_SIZES {
        let model: Vec<u64> = (0..n as u64).collect();
        let rev_unordered: Vec<u64> = model.iter().rev().copied().collect();

        assert_frost_iter!(
            scope: scope.clone(),
            step: "forward",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [forward],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "back_exact_fused",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [back, exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "back",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [back],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "exact",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [exact],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "fused",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "back_exact",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [back, exact],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "back_fused",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [back, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "exact_fused",
            model: &model,
            make_iter: || model.iter().copied(),
            flags: [exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "unordered",
            model: &model,
            make_iter: || rev_unordered.iter().copied(),
            flags: [unordered],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "unordered_exact_fused",
            model: &model,
            make_iter: || rev_unordered.iter().copied(),
            flags: [unordered, exact, fused],
        );
    }
}

#[test]
fn iter_contract_passes_all_flags_and_catches_bad_hint_unfused_and_leak() {
    let scope = ContractScope::new("mock_vec", "default");
    check_iter_positive_flags(&scope);

    // Clean owned partial drop across 0/1/2/3/17.
    assert_frost_iter!(
        scope: scope.clone(),
        sizes: &BOUNDARY_SIZES,
        make_owned_iter: |n, tracker| {
            let items: Vec<DropTracked<usize>> = (0..n).map(|i| tracker.track(i)).collect();
            items.into_iter()
        },
        flags: [owned_drop],
    );

    // Negative control 1: falsely claiming FusedIterator.
    assert_fails("unfused_after_none", "FusedIterator yielded Some", || {
        let model = vec![1_u64, 2];
        assert_frost_iter!(
            scope: scope.clone(),
            step: "bad_fused",
            model: &model,
            make_iter: || BadFusedIter {
                items: model.clone(),
                idx: 0,
                re_emitted: false,
            },
            flags: [fused],
        );
    });

    // Negative control 2: invalid size_hint lower bound.
    assert_fails("bad_size_hint", "size_hint lower bound", || {
        let model = vec![1_u64, 2, 3];
        assert_frost_iter!(
            scope: scope.clone(),
            step: "bad_hint",
            model: &model,
            make_iter: || BadHintIter {
                inner: model.clone().into_iter(),
            },
            flags: [forward],
        );
    });

    // Negative control 3: owned iterator holding extra tracked item alive unexpectedly.
    assert_fails(
        "owned_iter_count_mismatch",
        "exhausted early at 2/3",
        || {
            assert_frost_iter!(
                scope: scope.clone(),
                sizes: &[3],
                make_owned_iter: |n, tracker| {
                    let mut items: Vec<DropTracked<usize>> =
                        (0..n).map(|i| tracker.track(i)).collect();
                    let extra = items.pop().expect("nonempty");
                    LeakingOwnedIter {
                        inner: items.into_iter(),
                        _leaked: vec![extra],
                    }
                },
                flags: [owned_drop],
            );
        },
    );
}

// ---------------------------------------------------------------------------
// 3. Value Traits (`V`) — Eq, Hash, Ord, PartialOrd, Clone, Debug
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct BadHashVal {
    logical: u64,
    layout_tag: u8,
}

impl PartialEq for BadHashVal {
    fn eq(&self, other: &Self) -> bool {
        self.logical == other.logical
    }
}
impl Eq for BadHashVal {}
impl Hash for BadHashVal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.logical.hash(state);
        self.layout_tag.hash(state); // BUG: depends on internal layout!
    }
}

#[derive(Clone, Debug)]
struct SharedBugClone(Arc<Mutex<Vec<u64>>>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct PartialOnly(Option<u64>);

impl PartialOrd for PartialOnly {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (self.0, other.0) {
            (Some(a), Some(b)) => Some(a.cmp(&b)),
            _ => None,
        }
    }
}

#[test]
fn value_contract_passes_all_flags_and_catches_hash_order_clone_violations() {
    let scope = ContractScope::new("mock_value", "default");
    let a = vec![1_u64, 2, 3];
    let eq_other = [1_u64, 2, 3].to_vec();
    let diff = vec![1_u64, 2, 4];
    let asc = [vec![], vec![1], vec![1, 2], vec![2]];

    assert_frost_value!(scope: scope.clone(), a: &a, equal: &eq_other, different: &diff, flags: [eq]);
    assert_frost_value!(scope: scope.clone(), a: &a, equal: &eq_other, different: &diff, flags: [eq, hash]);
    assert_frost_value!(
        scope: scope.clone(),
        a: &a,
        equal: &eq_other,
        different: &diff,
        ascending: &asc,
        flags: [eq, ord],
    );
    assert_frost_value!(
        scope: scope.clone(),
        a: &a,
        equal: &eq_other,
        different: &diff,
        ascending: &asc,
        flags: [eq, hash, ord],
    );

    let p_asc = [PartialOnly(Some(1)), PartialOnly(Some(2))];
    let p_eq0 = PartialOnly(Some(1));
    let p_eq1 = PartialOnly(Some(1));
    let p_incomp = PartialOnly(None);
    assert_frost_value!(
        scope: scope.clone(),
        equal_pair: (&p_eq0, &p_eq1),
        ascending: &p_asc,
        incomparable: &[(&p_eq0, &p_incomp)],
        flags: [partial_ord],
    );

    assert_frost_value!(
        scope: scope.clone(),
        original: &a,
        observe: |v: &Vec<u64>| v.clone(),
        mutate_clone: Some(|v: &mut Vec<u64>| v.push(99)),
        flags: [clone],
    );

    let empty_vec: Vec<u64> = Vec::new();
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_vec),
        nonempty: &a,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "[]");
            } else {
                assert!(compact.contains('1') && compact.contains('3'));
            }
        },
        flags: [debug],
    );

    // Negative control 1: equal values with different layout hash differently.
    assert_fails(
        "layout_dependent_hash",
        "equal logical values hashed differently",
        || {
            let x = BadHashVal {
                logical: 7,
                layout_tag: 0,
            };
            let y = BadHashVal {
                logical: 7,
                layout_tag: 1,
            };
            let z = BadHashVal {
                logical: 8,
                layout_tag: 0,
            };
            assert_frost_value!(scope: scope.clone(), a: &x, equal: &y, different: &z, flags: [eq, hash]);
        },
    );

    // Negative control 2: clone shares interior mutable state with original.
    assert_fails("shared_mutable_clone", "mutating clone", || {
        let orig = SharedBugClone(Arc::new(Mutex::new(vec![1, 2])));
        assert_frost_value!(
            scope: scope.clone(),
            original: &orig,
            observe: |s: &SharedBugClone| s.0.lock().expect("lock").clone(),
            mutate_clone: Some(|s: &mut SharedBugClone| s.0.lock().expect("lock").push(99)),
            flags: [clone],
        );
    });
}

// ---------------------------------------------------------------------------
// 4. Freeze/Thaw Round-Trip (`F`) & Reclaim (`K`)
// ---------------------------------------------------------------------------

struct FrozenSlice(Box<[u64]>);
struct SealedVec<T>(Vec<T>);

#[test]
fn freeze_thaw_and_reclaim_pass_clean_and_catch_mutation_or_identity_drift() {
    let scope = ContractScope::new("mock_vec", "default");
    assert_frost_round_trip!(
        scope: scope.clone(),
        fresh: || vec![1_u64, 2, 3],
        freeze: |v: Vec<u64>| FrozenSlice(v.into_boxed_slice()),
        thaw: |b: FrozenSlice| b.0.into_vec(),
        edit: |v: &mut Vec<u64>| v.push(4),
        observe_mut: |v: &Vec<u64>| v.clone(),
        observe_frozen: |b: &FrozenSlice| b.0.to_vec(),
        model: vec![1_u64, 2, 3],
        model_edit: |m: &mut Vec<u64>| m.push(4),
        model_observe: |m: &Vec<u64>| m.clone(),
    );

    // Negative control: thaw loses an element.
    assert_fails(
        "thaw_drops_element",
        "observation changed across first thaw",
        || {
            assert_frost_round_trip!(
                scope: scope.clone(),
                fresh: || vec![1_u64, 2, 3],
                freeze: |v: Vec<u64>| FrozenSlice(v.into_boxed_slice()),
                thaw: |b: FrozenSlice| {
                    let mut v = b.0.into_vec();
                    v.pop();
                    v
                },
                edit: |v: &mut Vec<u64>| v.push(4),
                observe_mut: |v: &Vec<u64>| v.clone(),
                observe_frozen: |b: &FrozenSlice| b.0.to_vec(),
                model: vec![1_u64, 2, 3],
                model_edit: |m: &mut Vec<u64>| m.push(4),
                model_observe: |m: &Vec<u64>| m.clone(),
            );
        },
    );

    // Clean Retain/reclaim preserving Vec heap allocation identity and drop counts.
    assert_frost_reclaim!(
        scope: scope.clone(),
        fresh: |tracker: &DropTracker| vec![tracker.track(10_u64), tracker.track(20), tracker.track(30)],
        seal: SealedVec,
        reclaim: |s: SealedVec<DropTracked<u64>>| s.0,
        observe_raw: |v: &Vec<DropTracked<u64>>| v.iter().map(|d| *d.value()).collect::<Vec<_>>(),
        observe_sealed: |s: &SealedVec<DropTracked<u64>>| s.0.iter().map(|d| *d.value()).collect::<Vec<_>>(),
        identity_raw: |v: &Vec<DropTracked<u64>>| Some(v.as_ptr() as usize),
        identity_sealed: |s: &SealedVec<DropTracked<u64>>| Some(s.0.as_ptr() as usize),
        expected_drops: 3,
    );

    // Negative control: reclaim reallocates to a different heap pointer.
    assert_fails(
        "reclaim_changes_allocation_identity",
        "backing allocation identity changed on first reclaim",
        || {
            assert_frost_reclaim!(
                scope: scope.clone(),
                fresh: |tracker: &DropTracker| vec![tracker.track(10_u64), tracker.track(20)],
                seal: SealedVec,
                reclaim: |s: SealedVec<DropTracked<u64>>| {
                    let mut moved = Vec::with_capacity(s.0.len() + 64);
                    moved.extend(s.0);
                    moved
                },
                observe_raw: |v: &Vec<DropTracked<u64>>| v.iter().map(|d| *d.value()).collect::<Vec<_>>(),
                observe_sealed: |s: &SealedVec<DropTracked<u64>>| s.0.iter().map(|d| *d.value()).collect::<Vec<_>>(),
                identity_raw: |v: &Vec<DropTracked<u64>>| Some(v.as_ptr() as usize),
                identity_sealed: |s: &SealedVec<DropTracked<u64>>| Some(s.0.as_ptr() as usize),
                expected_drops: 2,
            );
        },
    );
}

// ---------------------------------------------------------------------------
// 5. Ownership (`O` Rejected 0-drop, `P` single-arm unwind without double-panic)
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
enum MockBuildError {
    Duplicate(usize),
}

type TrackedKeyPair = DropTracked<(u64, usize)>;
type TrackedBuildResult = Result<Vec<TrackedKeyPair>, (MockBuildError, Vec<TrackedKeyPair>)>;

fn mock_try_build_unique(
    mut input: Vec<TrackedKeyPair>,
    bug_drop_one: bool,
    bug_reverse: bool,
) -> TrackedBuildResult {
    let mut seen = BTreeSet::new();
    for (idx, item) in input.iter().enumerate() {
        if !seen.insert(item.value().0) {
            if bug_drop_one {
                input.pop();
            }
            if bug_reverse {
                input.reverse();
            }
            return Err((MockBuildError::Duplicate(idx), input));
        }
    }
    Ok(input)
}

#[allow(clippy::too_many_lines)]
fn check_rejected_controls(scope: &ContractScope) {
    // Clean !Clone Rejected 0-drop recovery and repaired retry.
    assert_frost_rejected!(
        scope: scope.clone(),
        step: "duplicate_key",
        fresh: |tracker: &DropTracker| {
            let items = vec![
                tracker.track((10_u64, 1_usize)),
                tracker.track((20, 2)),
                tracker.track((10, 3)),
            ];
            (items, vec![1_usize, 2, 3])
        },
        try_build: |input| mock_try_build_unique(input, false, false),
        split_error: |rej| rej,
        expect_error: |err: &MockBuildError| assert_eq!(*err, MockBuildError::Duplicate(2)),
        identities: |recovered: &Vec<TrackedKeyPair>| {
            recovered.iter().map(|d| d.value().1).collect()
        },
        retry: |mut recovered, tracker| -> Result<Vec<TrackedKeyPair>, &'static str> {
            let removed = recovered.remove(2);
            drop(removed);
            tracker.assert_counts(2, 1);
            let built = mock_try_build_unique(recovered, false, false)
                .map_err(|_| "repaired_failed")?;
            assert_eq!(built.len(), 2);
            Ok(built)
        },
    );

    // Negative control 1: builder drops an item before returning Err.
    assert_fails(
        "rejected_premature_drop",
        "try_build dropped or leaked a tracked value inside Rejected",
        || {
            assert_frost_rejected!(
                scope: scope.clone(),
                step: "premature_drop",
                fresh: |tracker: &DropTracker| {
                    let items = vec![
                        tracker.track((10_u64, 1_usize)),
                        tracker.track((10, 2)),
                    ];
                    (items, vec![1_usize, 2])
                },
                try_build: |input| mock_try_build_unique(input, true, false),
                split_error: |rej| rej,
                expect_error: |err: &MockBuildError| assert_eq!(*err, MockBuildError::Duplicate(1)),
                identities: |recovered: &Vec<TrackedKeyPair>| {
                    recovered.iter().map(|d| d.value().1).collect()
                },
                retry: |recovered, _tracker| -> Result<Vec<TrackedKeyPair>, &'static str> {
                    Ok(recovered)
                },
            );
        },
    );

    // Negative control 2: builder reorders recovered tokens.
    assert_fails(
        "rejected_reordered_ids",
        "recovered input identities/order differ from original input",
        || {
            assert_frost_rejected!(
                scope: scope.clone(),
                step: "reordered",
                fresh: |tracker: &DropTracker| {
                    let items = vec![
                        tracker.track((10_u64, 1_usize)),
                        tracker.track((20, 2)),
                        tracker.track((10, 3)),
                    ];
                    (items, vec![1_usize, 2, 3])
                },
                try_build: |input| mock_try_build_unique(input, false, true),
                split_error: |rej| rej,
                expect_error: |err: &MockBuildError| assert_eq!(*err, MockBuildError::Duplicate(2)),
                identities: |recovered: &Vec<TrackedKeyPair>| {
                    recovered.iter().map(|d| d.value().1).collect()
                },
                retry: |recovered, _tracker| -> Result<Vec<TrackedKeyPair>, &'static str> {
                    Ok(recovered)
                },
            );
        },
    );

    // Negative control 2b: fixture tracks zero DropTracked values -> fails instead of passing vacuously.
    assert_fails(
        "rejected_zero_tracked_owners",
        "fixture must track at least one live DropTracked owner",
        || {
            assert_frost_rejected!(
                scope: scope.clone(),
                step: "zero_tracked",
                fresh: |_tracker: &DropTracker| (vec![1_u64, 1], vec![1_u64, 1]),
                try_build: |v: Vec<u64>| -> Result<Vec<u64>, (&'static str, Vec<u64>)> {
                    Err(("dup", v))
                },
                split_error: |rej| rej,
                expect_error: |err: &&'static str| assert_eq!(*err, "dup"),
                identities: Clone::clone,
                retry: |v, _| -> Result<Vec<u64>, &'static str> { Ok(v) },
            );
        },
    );

    // Negative control 2c: recovery retry returns Err -> fails instead of succeeding.
    assert_fails(
        "rejected_retry_returns_err",
        "recovery retry unexpectedly failed",
        || {
            assert_frost_rejected!(
                scope: scope.clone(),
                step: "failed_retry",
                fresh: |tracker: &DropTracker| {
                    let items = vec![
                        tracker.track((10_u64, 1_usize)),
                        tracker.track((10, 2)),
                    ];
                    (items, vec![1_usize, 2])
                },
                try_build: |input| mock_try_build_unique(input, false, false),
                split_error: |rej| rej,
                expect_error: |err: &MockBuildError| assert_eq!(*err, MockBuildError::Duplicate(1)),
                identities: |recovered: &Vec<TrackedKeyPair>| {
                    recovered.iter().map(|d| d.value().1).collect()
                },
                retry: |_recovered, _tracker| -> Result<Vec<TrackedKeyPair>, &'static str> {
                    Err("retry_broken")
                },
            );
        },
    );
}

#[test]
fn ownership_rejected_and_unwind_pass_clean_and_catch_premature_drop_and_leaks() {
    let scope = ContractScope::new("mock_strict_set", "default");
    check_rejected_controls(&scope);

    // Clean single-arm unwind safety on Compare (first and later call), without double-panic!
    assert_frost_unwind!(
        scope: scope.clone(),
        step: "sort_compare_unwind",
        operation: Operation::Compare,
        trigger_calls: &[1, 2],
        fresh: |probe: &PanicProbe, tracker: &DropTracker| {
            vec![
                probe.wrap(tracker.track(4_u64)),
                probe.wrap(tracker.track(1_u64)),
                probe.wrap(tracker.track(3_u64)),
                probe.wrap(tracker.track(2_u64)),
            ]
        },
        act: |items: &mut Vec<_>| items.sort(),
        check_after: |items: &Vec<_>, tracker: &DropTracker| {
            assert_eq!(items.len(), 4);
            tracker.assert_counts(4, 0);
        },
    );

    // Clean single-arm unwind safety on Drop (disarmed immediately after catch!).
    assert_frost_unwind!(
        scope: scope.clone(),
        step: "drop_unwind",
        operation: Operation::Drop,
        trigger_calls: &[1],
        fresh: |probe: &PanicProbe, tracker: &DropTracker| {
            vec![
                probe.wrap(tracker.track(1_u64)),
                probe.wrap(tracker.track(2_u64)),
            ]
        },
        act: |items: &mut Vec<_>| items.clear(),
        check_after: |items: &Vec<_>, _tracker: &DropTracker| {
            assert_eq!(items.len(), 0);
        },
    );

    // Negative control 3: fixture never exercises the armed operation -> must fail!
    assert_fails(
        "unwind_never_reached_operation",
        "unarmed control never exercised Hash",
        || {
            assert_frost_unwind!(
                scope: scope.clone(),
                step: "noop_act",
                operation: Operation::Hash,
                trigger_calls: &[1],
                fresh: |probe: &PanicProbe, tracker: &DropTracker| vec![probe.wrap(tracker.track(1_u64))],
                act: |_items: &mut Vec<_>| {},
                check_after: |_items: &Vec<_>, _tracker: &DropTracker| {},
            );
        },
    );

    // Negative control 4: unwind fixture tracks zero DropTracked values -> fails!
    assert_fails(
        "unwind_zero_tracked_owners",
        "unwind fixture must track at least one live DropTracked owner",
        || {
            assert_frost_unwind!(
                scope: scope.clone(),
                step: "untracked_unwind",
                operation: Operation::Compare,
                trigger_calls: &[1],
                fresh: |probe: &PanicProbe, _tracker: &DropTracker| {
                    vec![probe.wrap(2_u64), probe.wrap(1_u64)]
                },
                act: |items: &mut Vec<_>| items.sort(),
                check_after: |_items: &Vec<_>, _tracker: &DropTracker| {},
            );
        },
    );
}

// ---------------------------------------------------------------------------
// 6. Batch (`B`) — dual sentinels, guard canaries, zero-query mismatch, UFCS
// ---------------------------------------------------------------------------

trait LocalBatchContains<Q> {
    fn contains_batch_trait(&self, queries: &[Q], out: &mut [bool]);
}

struct MockBatchSet {
    keys: BTreeSet<u64>,
    bug_write_before_panic: bool,
    bug_query_before_panic: bool,
    bug_trait_mismatch: bool,
}

impl MockBatchSet {
    fn contains_scalar(&self, q: &CountedKey<u64>) -> bool {
        let target = CountedKey::new(0, &QueryCounters::default());
        let _ = target;
        // Look up via comparison against keys wrapped on the fly so CountedKey records work.
        self.keys.iter().any(|&k| {
            let probe = CountedKey::new(k, &QueryCounters::default());
            q == &probe
        })
    }

    fn contains_batch(&self, queries: &[CountedKey<u64>], out: &mut [bool]) {
        if self.bug_query_before_panic && !queries.is_empty() {
            let _ = self.contains_scalar(&queries[0]);
        }
        if self.bug_write_before_panic && !out.is_empty() {
            out[0] = !out[0];
        }
        assert_eq!(
            queries.len(),
            out.len(),
            "contains_batch: queries.len() is {} but out.len() is {}; the lengths must be equal",
            queries.len(),
            out.len()
        );
        for (q, slot) in queries.iter().zip(out.iter_mut()) {
            *slot = self.contains_scalar(q);
        }
    }
}

impl LocalBatchContains<CountedKey<u64>> for MockBatchSet {
    fn contains_batch_trait(&self, queries: &[CountedKey<u64>], out: &mut [bool]) {
        self.contains_batch(queries, out);
        if self.bug_trait_mismatch && !out.is_empty() {
            out[0] = !out[0];
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn batch_contract_passes_clean_and_catches_precheck_write_and_query_before_panic() {
    let scope = ContractScope::new("mock_batch", "default");
    let counters = QueryCounters::default();
    let queries: Vec<CountedKey<u64>> = [10, 99, 20, 10, 42]
        .into_iter()
        .map(|k| CountedKey::new(k, &counters))
        .collect();
    let expected_set: BTreeSet<u64> = [10, 20, 30].into_iter().collect();

    let clean = MockBatchSet {
        keys: expected_set.clone(),
        bug_write_before_panic: false,
        bug_query_before_panic: false,
        bug_trait_mismatch: false,
    };

    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_batch",
        receiver: &clean,
        queries: &queries,
        scalar: MockBatchSet::contains_scalar,
        batch: MockBatchSet::contains_batch,
        trait_batch: <MockBatchSet as LocalBatchContains<CountedKey<u64>>>::contains_batch_trait,
        oracle: |_idx, q: &CountedKey<u64>| expected_set.contains(q.value()),
        fresh_slots: |len, pass| vec![pass != 0; len],
        snapshot_slot: |b: &bool| *b,
        project_out: |b: &bool| *b,
        query_count: || counters.total(),
    );

    // Negative control 1: mutates output slot before panicking on mismatch.
    assert_fails(
        "batch_write_before_panic",
        "mismatch must not write any output or canary slot",
        || {
            let buggy = MockBatchSet {
                keys: expected_set.clone(),
                bug_write_before_panic: true,
                bug_query_before_panic: false,
                bug_trait_mismatch: false,
            };
            assert_frost_batch!(
                scope: scope.clone(),
                method: "contains_batch",
                receiver: &buggy,
                queries: &queries,
                scalar: MockBatchSet::contains_scalar,
                batch: MockBatchSet::contains_batch,
                trait_batch: <MockBatchSet as LocalBatchContains<CountedKey<u64>>>::contains_batch_trait,
                oracle: |_idx, q: &CountedKey<u64>| expected_set.contains(q.value()),
                fresh_slots: |len, pass| vec![pass != 0; len],
                snapshot_slot: |b: &bool| *b,
                project_out: |b: &bool| *b,
                query_count: || counters.total(),
            );
        },
    );

    // Negative control 2: performs a query before panicking on length mismatch.
    assert_fails(
        "batch_query_before_panic",
        "mismatch must panic BEFORE executing any query",
        || {
            let buggy = MockBatchSet {
                keys: expected_set.clone(),
                bug_write_before_panic: false,
                bug_query_before_panic: true,
                bug_trait_mismatch: false,
            };
            assert_frost_batch!(
                scope: scope.clone(),
                method: "contains_batch",
                receiver: &buggy,
                queries: &queries,
                scalar: MockBatchSet::contains_scalar,
                batch: MockBatchSet::contains_batch,
                trait_batch: <MockBatchSet as LocalBatchContains<CountedKey<u64>>>::contains_batch_trait,
                oracle: |_idx, q: &CountedKey<u64>| expected_set.contains(q.value()),
                fresh_slots: |len, pass| vec![pass != 0; len],
                snapshot_slot: |b: &bool| *b,
                project_out: |b: &bool| *b,
                query_count: || counters.total(),
            );
        },
    );

    // Negative control 3: UFCS trait batch diverges from inherent batch.
    assert_fails("batch_trait_divergence", "inherent vs UFCS", || {
        let buggy = MockBatchSet {
            keys: expected_set.clone(),
            bug_write_before_panic: false,
            bug_query_before_panic: false,
            bug_trait_mismatch: true,
        };
        assert_frost_batch!(
            scope: scope.clone(),
            method: "contains_batch",
            receiver: &buggy,
            queries: &queries,
            scalar: MockBatchSet::contains_scalar,
            batch: MockBatchSet::contains_batch,
            trait_batch: <MockBatchSet as LocalBatchContains<CountedKey<u64>>>::contains_batch_trait,
            oracle: |_idx, q: &CountedKey<u64>| expected_set.contains(q.value()),
            fresh_slots: |len, pass| vec![pass != 0; len],
            snapshot_slot: |b: &bool| *b,
            project_out: |b: &bool| *b,
            query_count: || counters.total(),
        );
    });
}

// ---------------------------------------------------------------------------
// 7. Algebra (`A`), Representatives (`T`), and Existing Bimap Macro (`J`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct MockBimap {
    pairs: Vec<(u16, u32)>,
}

impl MockBimap {
    fn from_pairs(mut pairs: Vec<(u16, u32)>) -> Self {
        pairs.sort_unstable();
        Self { pairs }
    }
    fn len(&self) -> usize {
        self.pairs.len()
    }
    fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }
    fn pair_views(&self) -> std::iter::Copied<std::slice::Iter<'_, (u16, u32)>> {
        self.pairs.iter().copied()
    }
    fn get_by_left(&self, left: u16) -> Option<u32> {
        self.pairs
            .iter()
            .find(|&&(l, _)| l == left)
            .map(|&(_, r)| r)
    }
    fn get_by_right(&self, right: u32) -> Option<u16> {
        self.pairs
            .iter()
            .find(|&&(_, r)| r == right)
            .map(|&(l, _)| l)
    }
    fn left_set(&self) -> BTreeSet<u16> {
        self.pairs.iter().map(|&(l, _)| l).collect()
    }
    fn right_set(&self) -> BTreeSet<u32> {
        self.pairs.iter().map(|&(_, r)| r).collect()
    }
    fn inverse(&self) -> MockBimapSwapped {
        let mut pairs: Vec<(u32, u16)> = self.pairs.iter().map(|&(l, r)| (r, l)).collect();
        pairs.sort_unstable();
        MockBimapSwapped { pairs }
    }
}

struct MockBimapSwapped {
    pairs: Vec<(u32, u16)>,
}

impl MockBimapSwapped {
    fn left_set(&self) -> BTreeSet<u32> {
        self.pairs.iter().map(|&(l, _)| l).collect()
    }
    fn right_set(&self) -> BTreeSet<u16> {
        self.pairs.iter().map(|&(_, r)| r).collect()
    }
    fn inverse(&self) -> MockBimap {
        MockBimap::from_pairs(self.pairs.iter().map(|&(r, l)| (l, r)).collect())
    }
}

type BagMap = BTreeMap<u64, u64>;
type RepPair = (
    Vec<TaggedKey<u64, &'static str>>,
    Vec<TaggedKey<u64, &'static str>>,
);

fn check_set_laws_controls(scope: &ContractScope) {
    assert_frost_set_laws!(
        scope: scope.clone(),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| xs.iter().copied().collect::<BTreeSet<u64>>(),
        project: |s: &BTreeSet<u64>| s.iter().copied().collect(),
        union: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.union(b).copied().collect(),
        intersection: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.intersection(b).copied().collect(),
        difference: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.difference(b).copied().collect(),
        symmetric_difference: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| {
            a.symmetric_difference(b).copied().collect()
        },
        union_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.union(b).count(),
        intersection_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.intersection(b).count(),
        difference_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.difference(b).count(),
        symmetric_difference_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| {
            a.symmetric_difference(b).count()
        },
        is_subset: BTreeSet::is_subset,
        is_superset: BTreeSet::is_superset,
        is_disjoint: BTreeSet::is_disjoint,
    );

    // Negative control: wrong intersection_count breaks inclusion-exclusion & oracle.
    assert_fails(
        "set_laws_wrong_intersection_count",
        "intersection_count mismatch",
        || {
            assert_frost_set_laws!(
                scope: scope.clone(),
                universe: &[0, 1],
                build: |xs: &[u64]| xs.iter().copied().collect::<BTreeSet<u64>>(),
                project: |s: &BTreeSet<u64>| s.iter().copied().collect(),
                union: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.union(b).copied().collect(),
                intersection: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.intersection(b).copied().collect(),
                difference: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.difference(b).copied().collect(),
                symmetric_difference: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| {
                    a.symmetric_difference(b).copied().collect()
                },
                union_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.union(b).count(),
                intersection_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.intersection(b).count() + 1,
                difference_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| a.difference(b).count(),
                symmetric_difference_count: |a: &BTreeSet<u64>, b: &BTreeSet<u64>| {
                    a.symmetric_difference(b).count()
                },
                is_subset: BTreeSet::is_subset,
                is_superset: BTreeSet::is_superset,
                is_disjoint: BTreeSet::is_disjoint,
            );
        },
    );
}

fn check_rep_and_bimap_controls(scope: &ContractScope) {
    let rep_cases: Vec<(&str, RepPair)> = vec![
        (
            "left_then_right",
            (
                vec![TaggedKey::new(2, "L2"), TaggedKey::new(1, "L1")],
                vec![TaggedKey::new(2, "R2"), TaggedKey::new(3, "R3")],
            ),
        ),
        (
            "right_then_left",
            (
                vec![TaggedKey::new(2, "R2"), TaggedKey::new(3, "R3")],
                vec![TaggedKey::new(2, "L2"), TaggedKey::new(1, "L1")],
            ),
        ),
    ];

    let build_left_union = |(l, r): &RepPair| -> BTreeMap<u64, &'static str> {
        let mut out = BTreeMap::new();
        for tk in l {
            out.entry(*tk.key()).or_insert(*tk.tag());
        }
        for tk in r {
            out.entry(*tk.key()).or_insert(*tk.tag());
        }
        out
    };
    let expected_left_tags = |(l, r): &RepPair| -> Vec<(u64, &'static str)> {
        let mut out = BTreeMap::new();
        for tk in l {
            out.entry(*tk.key()).or_insert(*tk.tag());
        }
        for tk in r {
            out.entry(*tk.key()).or_insert(*tk.tag());
        }
        out.into_iter().collect()
    };

    assert_frost_rep!(
        scope: scope.clone(),
        step: "union_left_rep",
        cases: &rep_cases,
        unique_classes: true,
        build: build_left_union,
        project_tags: |m: &BTreeMap<u64, &'static str>| m.iter().map(|(&k, &t)| (k, t)).collect(),
        expected_tags: expected_left_tags,
        probe: |m: &BTreeMap<u64, &'static str>, k: &u64| m.get(k).copied(),
    );

    assert_frost_representatives!(
        scope: scope.clone(),
        step: "union_left_rep_alias",
        cases: &rep_cases,
        unique_classes: true,
        build: build_left_union,
        project_tags: |m: &BTreeMap<u64, &'static str>| m.iter().map(|(&k, &t)| (k, t)).collect(),
        expected_tags: expected_left_tags,
        probe: |m: &BTreeMap<u64, &'static str>, k: &u64| m.get(k).copied(),
    );

    assert_fails(
        "discarded_left_representative",
        "retained representative tags differ from contract",
        || {
            assert_frost_rep!(
                scope: scope.clone(),
                step: "bug_right_overwrites_left",
                cases: &rep_cases,
                unique_classes: true,
                build: |(l, r): &RepPair| -> BTreeMap<u64, &'static str> {
                    let mut out = BTreeMap::new();
                    for tk in l {
                        out.insert(*tk.key(), *tk.tag());
                    }
                    for tk in r {
                        out.insert(*tk.key(), *tk.tag());
                    }
                    out
                },
                project_tags: |m: &BTreeMap<u64, &'static str>| m.iter().map(|(&k, &t)| (k, t)).collect(),
                expected_tags: expected_left_tags,
                probe: |m: &BTreeMap<u64, &'static str>, k: &u64| m.get(k).copied(),
            );
        },
    );

    assert_bimap_pair_conformance!(
        [(1_u16, 10_u32), (2, 20), (3, 30)],
        MockBimap::from_pairs,
        MockBimap::get_by_left,
        MockBimap::get_by_right,
    );
}

#[test]
fn algebra_and_representatives_pass_clean_and_catch_wrong_rep_and_asymmetry() {
    let scope = ContractScope::new("mock_btree_set", "default");
    check_set_laws_controls(&scope);

    // General binary algebra: bag pointwise sum (commutative).
    let bag_cases: Vec<(&str, BagMap, BagMap)> = vec![
        ("empty", BagMap::new(), BagMap::new()),
        (
            "overlap",
            BagMap::from([(1, 3), (2, 1)]),
            BagMap::from([(2, 4), (3, 2)]),
        ),
    ];
    assert_frost_algebra!(
        scope: ContractScope::new("mock_bag", "default"),
        op: "sum",
        cases: &bag_cases,
        commutative: true,
        build_left: Clone::clone,
        build_right: Clone::clone,
        apply: |a: &BagMap, b: &BagMap| {
            let mut out = a.clone();
            for (&k, &v) in b {
                *out.entry(k).or_insert(0) += v;
            }
            out
        },
        project: Clone::clone,
        model_op: |a: &BagMap, b: &BagMap| {
            let mut out = a.clone();
            for (&k, &v) in b {
                *out.entry(k).or_insert(0) += v;
            }
            out
        },
    );

    check_rep_and_bimap_controls(&scope);
}

// ---------------------------------------------------------------------------
// 8. Exotic Structures (`X`) — AMQ, Prefiltered, StaticFunc, RankSelect, LPM, Interval, Prefix
// ---------------------------------------------------------------------------

struct MockPrefiltered {
    always_yes: bool,
    inner: BTreeMap<u64, u64>,
}

type IncompletePrefilterResult =
    Result<MockPrefiltered, (&'static str, DropTracked<bool>, DropTracked<Vec<u64>>)>;

fn check_exotic_queries_amq_prefilter_static() {
    let scope = ContractScope::new("mock_exotic", "default");

    // 8a. General `assert_frost_queries!`
    let q_fixtures: Vec<(&str, Vec<u64>)> = vec![("empty", vec![]), ("three", vec![2, 4, 6])];
    assert_frost_queries!(
        scope: scope,
        step: "general_queries",
        fixtures: &q_fixtures,
        build: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<u64>>(),
        queries: |_xs: &Vec<u64>| vec![0_u64, 2, 3, 6, 9],
        query: |s: &BTreeSet<u64>, q: &u64| s.contains(q),
        trait_query: |s: &BTreeSet<u64>, q: &u64| s.contains(q),
        model: |xs: &Vec<u64>, q: &u64| xs.contains(q),
        relation: |_q, obs: &bool, exp: &bool| {
            if obs == exp {
                Ok(())
            } else {
                Err(format!("expected {exp}, got {obs}"))
            }
        },
    );

    // 8b. AMQ (`assert_amq!`): clean pass + FPR envelope + false negative catch.
    let amq_members = vec![10_u64, 20, 30, 20];
    let amq_absent = vec![1_u64, 2, 3, 4, 5, 6, 7, 8, 9, 11];
    let amq_bounds = FprBounds {
        name: "mock_exact_amq",
        primary_build_len: 3,
        secondary_build_len: None,
        query_len: 10,
        hash_probes: Some(1),
        min_fp: 0,
        max_fp: 2,
        upper_cap: None,
        max_bits_per_key: 12.0,
    };
    assert_amq!(
        scope: ContractScope::new("mock_amq", "filter"),
        members: &amq_members,
        absent: &amq_absent,
        fpr_envelope: Some((amq_bounds, 8.5)),
        build: |xs: &[u64]| xs.iter().copied().collect::<BTreeSet<u64>>(),
        exact_len: BTreeSet::len,
        trait_exact_len: BTreeSet::len,
        may_contain: BTreeSet::contains,
        trait_may_contain: BTreeSet::contains,
    );
    assert_fails("amq_false_negative", "[FILTER-NO-FN] violated", || {
        assert_amq!(
            scope: ContractScope::new("mock_amq", "filter"),
            members: &amq_members,
            absent: &amq_absent,
            fpr_envelope: None,
            build: |xs: &[u64]| xs.iter().copied().collect::<BTreeSet<u64>>(),
            exact_len: BTreeSet::len,
            trait_exact_len: BTreeSet::len,
            may_contain: |s: &BTreeSet<u64>, k: &u64| *k != 20 && s.contains(k),
            trait_may_contain: |s: &BTreeSet<u64>, k: &u64| *k != 20 && s.contains(k),
        );
    });

    check_exotic_prefiltered();
}

fn check_exotic_prefiltered() {
    // 8c. Prefiltered (`assert_prefiltered!`)
    let pf_members = vec![(1_u64, 100_u64), (2, 200), (3, 300)];
    let pf_absent = vec![4_u64, 5, 99];
    assert_prefiltered!(
        scope: ContractScope::new("mock_prefiltered", "filter"),
        members: &pf_members,
        absent: &pf_absent,
        build_always_positive: |xs: &[(u64, u64)]| MockPrefiltered {
            always_yes: true,
            inner: xs.iter().copied().collect(),
        },
        build_real: |xs: &[(u64, u64)]| MockPrefiltered {
            always_yes: false,
            inner: xs.iter().copied().collect(),
        },
        lookup: |pf: &MockPrefiltered, k: &u64| {
            let pass = pf.always_yes || pf.inner.contains_key(k);
            if pass { pf.inner.get(k).copied() } else { None }
        },
        trait_lookup: |pf: &MockPrefiltered, k: &u64| pf.inner.get(k).copied(),
        make_incomplete_pair: |tracker: &DropTracker| {
            (tracker.track(false), tracker.track(vec![1_u64, 2, 3]))
        },
        try_from_incomplete: |f: DropTracked<bool>, inner: DropTracked<Vec<u64>>| -> IncompletePrefilterResult {
            if *f.value() {
                Ok(MockPrefiltered {
                    always_yes: true,
                    inner: BTreeMap::new(),
                })
            } else {
                Err(("incomplete_filter", f, inner))
            }
        },
    );
    assert_fails(
        "prefiltered_admits_incomplete",
        "incomplete filter with false negatives must be rejected",
        || {
            assert_prefiltered!(
                scope: ContractScope::new("mock_prefiltered", "filter"),
                members: &pf_members,
                absent: &pf_absent,
                build_always_positive: |xs: &[(u64, u64)]| MockPrefiltered {
                    always_yes: true,
                    inner: xs.iter().copied().collect(),
                },
                build_real: |xs: &[(u64, u64)]| MockPrefiltered {
                    always_yes: false,
                    inner: xs.iter().copied().collect(),
                },
                lookup: |pf: &MockPrefiltered, k: &u64| pf.inner.get(k).copied(),
                trait_lookup: |pf: &MockPrefiltered, k: &u64| pf.inner.get(k).copied(),
                make_incomplete_pair: |tracker: &DropTracker| {
                    (tracker.track(false), tracker.track(vec![1_u64]))
                },
                try_from_incomplete: |_f, _inner| -> IncompletePrefilterResult {
                    Ok(MockPrefiltered {
                        always_yes: true,
                        inner: BTreeMap::new(),
                    })
                },
            );
        },
    );
}

fn check_exotic_static_rank_select_and_lpm() {
    // 8d. StaticFunc (`assert_static_fn!`)
    let sf_entries = vec![(1_u64, 10_u64), (2, 20), (3, 30)];
    let sf_nonmembers = vec![100_u64, 200];
    assert_static_fn!(
        scope: ContractScope::new("mock_static_fn", "mphf"),
        entries: &sf_entries,
        nonmembers: &sf_nonmembers,
        build: |xs: &[(u64, u64)]| xs.iter().copied().collect::<BTreeMap<u64, u64>>(),
        eval: |m: &BTreeMap<u64, u64>, k: &u64| {
            m.get(k).copied().unwrap_or_else(|| *m.values().next().expect("nonempty"))
        },
        trait_eval: |m: &BTreeMap<u64, u64>, k: &u64| {
            m.get(k).copied().unwrap_or_else(|| *m.values().next().expect("nonempty"))
        },
        eval_if_nonempty: |m: &BTreeMap<u64, u64>, k: &u64| {
            if m.is_empty() {
                None
            } else {
                Some(m.get(k).copied().unwrap_or_else(|| *m.values().next().expect("nonempty")))
            }
        },
    );
    assert_fails(
        "static_fn_nonmember_out_of_domain",
        "is not in the stored value set",
        || {
            assert_static_fn!(
                scope: ContractScope::new("mock_static_fn", "mphf"),
                entries: &sf_entries,
                nonmembers: &sf_nonmembers,
                build: |xs: &[(u64, u64)]| xs.iter().copied().collect::<BTreeMap<u64, u64>>(),
                eval: |m: &BTreeMap<u64, u64>, k: &u64| m.get(k).copied().unwrap_or(999_999),
                trait_eval: |m: &BTreeMap<u64, u64>, k: &u64| m.get(k).copied().unwrap_or(999_999),
                eval_if_nonempty: |m: &BTreeMap<u64, u64>, k: &u64| {
                    if m.is_empty() { None } else { Some(m.get(k).copied().unwrap_or(999_999)) }
                },
            );
        },
    );

    // 8e. Rank/Select (`assert_rank_select!`)
    let rs_fixtures: Vec<(&str, Vec<bool>)> = RANK_SELECT_BOUNDARY_LENS
        .iter()
        .map(|&len| {
            let bits: Vec<bool> = (0..len).map(|i| i % 3 == 0 || i + 1 == len).collect();
            let name: &'static str = match len {
                0 => "u0",
                1 => "u1",
                63 => "u63",
                64 => "u64",
                65 => "u65",
                511 => "u511",
                512 => "u512",
                _ => "u513",
            };
            (name, bits)
        })
        .collect();
    assert_rank_select!(
        scope: ContractScope::new("mock_rank_select", "succinct"),
        fixtures: &rs_fixtures,
        build: <[bool]>::to_vec,
        universe_len: Vec::len,
        ones_count: |b: &Vec<bool>| b.iter().filter(|&&x| x).count(),
        rank1: |b: &Vec<bool>, pos: usize| b[..pos].iter().filter(|&&x| x).count(),
        rank0: |b: &Vec<bool>, pos: usize| b[..pos].iter().filter(|&&x| !x).count(),
        select1: |b: &Vec<bool>, k: usize| {
            b.iter().enumerate().filter(|&(_, &x)| x).nth(k).map(|(i, _)| i)
        },
        select0: |b: &Vec<bool>, k: usize| {
            b.iter().enumerate().filter(|&(_, &x)| !x).nth(k).map(|(i, _)| i)
        },
    );
    assert_fails("rank_select_off_by_one_select1", "select1(", || {
        assert_rank_select!(
            scope: ContractScope::new("mock_rank_select", "succinct"),
            fixtures: &[("u65", (0..65).map(|i| i % 2 == 0).collect())],
            build: <[bool]>::to_vec,
            universe_len: Vec::len,
            ones_count: |b: &Vec<bool>| b.iter().filter(|&&x| x).count(),
            rank1: |b: &Vec<bool>, pos: usize| b[..pos].iter().filter(|&&x| x).count(),
            rank0: |b: &Vec<bool>, pos: usize| b[..pos].iter().filter(|&&x| !x).count(),
            select1: |b: &Vec<bool>, k: usize| {
                b.iter().enumerate().filter(|&(_, &x)| x).nth(k).map(|(i, _)| i + 1)
            },
            select0: |b: &Vec<bool>, k: usize| {
                b.iter().enumerate().filter(|&(_, &x)| !x).nth(k).map(|(i, _)| i)
            },
        );
    });

    check_exotic_lpm();
}

fn check_exotic_lpm() {
    // 8f. LPM (`assert_lpm!`)
    let mask_v4 = |addr: u32, plen: u8| -> u32 {
        if plen == 0 {
            0
        } else {
            addr & (!0_u32 << (32 - plen))
        }
    };
    let lpm_rules: Vec<((u32, u8), u32)> = vec![
        ((0, 0), 1),
        ((0x0a00_0000, 8), 2),
        ((0x0a01_0200, 24), 3),
        ((0x0a01_0200, 24), 4),
        ((0x0a01_0203, 32), 5),
    ];
    let lpm_addrs = vec![0x0101_0101_u32, 0x0a00_0001, 0x0a01_0201, 0x0a01_0203];
    let lpm_exact = vec![(0, 0), (0x0a01_0200, 24), (0x0b00_0000, 8)];
    let lpm_lookup = |tbl: &BTreeMap<(u32, u8), u32>, addr: &u32| {
        tbl.iter()
            .filter(|&(&(net, plen), _)| mask_v4(*addr, plen) == net)
            .max_by_key(|&(&(_, plen), _)| plen)
            .map(|(&p, &v)| (p, v))
    };
    assert_lpm!(
        scope: ContractScope::new("mock_lpm", "lpm"),
        step: "ipv4_hierarchy",
        rules: &lpm_rules,
        probe_addrs: &lpm_addrs,
        exact_probes: &lpm_exact,
        build: |rs: &[((u32, u8), u32)]| rs.iter().copied().collect::<BTreeMap<(u32, u8), u32>>(),
        prefix_matches: |&(net, plen): &(u32, u8), &addr: &u32| mask_v4(addr, plen) == net,
        prefix_len: |&(_, plen): &(u32, u8)| plen,
        longest_match: lpm_lookup,
        trait_longest_match: lpm_lookup,
        get_exact: |tbl: &BTreeMap<(u32, u8), u32>, p: &(u32, u8)| tbl.get(p).copied(),
    );
    assert_fails(
        "lpm_returns_shortest_instead_of_longest",
        "longest_match",
        || {
            let buggy_lpm = |tbl: &BTreeMap<(u32, u8), u32>, addr: &u32| {
                tbl.iter()
                    .filter(|&(&(net, plen), _)| mask_v4(*addr, plen) == net)
                    .min_by_key(|&(&(_, plen), _)| plen)
                    .map(|(&p, &v)| (p, v))
            };
            assert_lpm!(
                scope: ContractScope::new("mock_lpm", "lpm"),
                step: "buggy_min_prefix",
                rules: &lpm_rules,
                probe_addrs: &lpm_addrs,
                exact_probes: &lpm_exact,
                build: |rs: &[((u32, u8), u32)]| rs.iter().copied().collect::<BTreeMap<(u32, u8), u32>>(),
                prefix_matches: |&(net, plen): &(u32, u8), &addr: &u32| mask_v4(addr, plen) == net,
                prefix_len: |&(_, plen): &(u32, u8)| plen,
                longest_match: buggy_lpm,
                trait_longest_match: buggy_lpm,
                get_exact: |tbl: &BTreeMap<(u32, u8), u32>, p: &(u32, u8)| tbl.get(p).copied(),
            );
        },
    );
}

#[test]
fn exotic_contracts_pass_clean_and_catch_fn_leaks_domain_and_lpm_defects() {
    check_exotic_queries_amq_prefilter_static();
    check_exotic_static_rank_select_and_lpm();

    // 8g. Interval (`assert_interval!`): clean + wrong segment count catch.
    let segs: Vec<(i32, i32)> = vec![(1, 3), (6, 8)];
    let pts: Vec<i32> = (0..=10).collect();
    assert_interval!(
        scope: ContractScope::new("mock_interval", "interval"),
        step: "two_segments",
        collection: &segs,
        domain_points: &pts,
        expected_segments: 2,
        observe_point: |c: &Vec<(i32, i32)>, &p: &i32| c.iter().any(|&(lo, hi)| lo <= p && p <= hi),
        oracle_point: |&p: &i32| (1..=3).contains(&p) || (6..=8).contains(&p),
        segment_count: Vec::len,
    );
    assert_fails("interval_wrong_segment_count", "segment count", || {
        assert_interval!(
            scope: ContractScope::new("mock_interval", "interval"),
            step: "uncoalesced",
            collection: &vec![(1, 2), (3, 3), (6, 8)],
            domain_points: &pts,
            expected_segments: 2,
            observe_point: |c: &Vec<(i32, i32)>, &p: &i32| c.iter().any(|&(lo, hi)| lo <= p && p <= hi),
            oracle_point: |&p: &i32| (1..=3).contains(&p) || (6..=8).contains(&p),
            segment_count: Vec::len,
        );
    });

    // 8h. Prefix (`assert_prefix!`): clean + missing proper ancestor catch.
    check_exotic_prefix();
}

fn check_exotic_prefix() {
    let p_entries = vec![
        (b"".to_vec(), 0_u32),
        (b"\x00".to_vec(), 1),
        (b"app".to_vec(), 2),
        (b"apple".to_vec(), 3),
        (b"\xff".to_vec(), 4),
    ];
    let p_exact = vec![
        b"".to_vec(),
        b"app".to_vec(),
        b"ap".to_vec(),
        b"\xff".to_vec(),
    ];
    let p_prefixes = vec![b"".to_vec(), b"ap".to_vec(), b"app".to_vec(), b"z".to_vec()];
    let p_ancestors = vec![b"applesauce".to_vec(), b"\x00x".to_vec(), b"z".to_vec()];
    assert_prefix!(
        scope: ContractScope::new("mock_prefix", "prefix"),
        step: "byte_edges",
        entries: &p_entries,
        exact_probes: &p_exact,
        prefix_probes: &p_prefixes,
        ancestor_probes: &p_ancestors,
        build: |es: &[(Vec<u8>, u32)]| es.iter().cloned().collect::<BTreeMap<Vec<u8>, u32>>(),
        get: |m: &BTreeMap<Vec<u8>, u32>, k: &[u8]| m.get(k).copied(),
        longest_prefix: |m: &BTreeMap<Vec<u8>, u32>, q: &[u8]| {
            m.iter()
                .rfind(|(k, _)| q.starts_with(k.as_slice()))
                .map(|(k, &v)| (k.clone(), v))
        },
        common_prefixes: |m: &BTreeMap<Vec<u8>, u32>, q: &[u8]| {
            m.iter()
                .filter(|(k, _)| q.starts_with(k.as_slice()))
                .map(|(k, &v)| (k.clone(), v))
                .collect()
        },
        keys_with_prefix: |m: &BTreeMap<Vec<u8>, u32>, p: &[u8]| {
            m.keys().filter(|k| k.starts_with(p)).cloned().collect()
        },
        prefix_count: |m: &BTreeMap<Vec<u8>, u32>, p: &[u8]| {
            m.keys().filter(|k| k.starts_with(p)).count()
        },
    );
    assert_fails(
        "prefix_drops_empty_ancestor",
        "common_prefixes mismatch",
        || {
            assert_prefix!(
                scope: ContractScope::new("mock_prefix", "prefix"),
                step: "missing_empty_ancestor",
                entries: &p_entries,
                exact_probes: &p_exact,
                prefix_probes: &p_prefixes,
                ancestor_probes: &p_ancestors,
                build: |es: &[(Vec<u8>, u32)]| es.iter().cloned().collect::<BTreeMap<Vec<u8>, u32>>(),
                get: |m: &BTreeMap<Vec<u8>, u32>, k: &[u8]| m.get(k).copied(),
                longest_prefix: |m: &BTreeMap<Vec<u8>, u32>, q: &[u8]| {
                    m.iter()
                        .rfind(|(k, _)| !k.is_empty() && q.starts_with(k.as_slice()))
                        .map(|(k, &v)| (k.clone(), v))
                },
                common_prefixes: |m: &BTreeMap<Vec<u8>, u32>, q: &[u8]| {
                    m.iter()
                        .filter(|(k, _)| !k.is_empty() && q.starts_with(k.as_slice()))
                        .map(|(k, &v)| (k.clone(), v))
                        .collect()
                },
                keys_with_prefix: |m: &BTreeMap<Vec<u8>, u32>, p: &[u8]| {
                    m.keys().filter(|k| k.starts_with(p)).cloned().collect()
                },
                prefix_count: |m: &BTreeMap<Vec<u8>, u32>, p: &[u8]| {
                    m.keys().filter(|k| k.starts_with(p)).count()
                },
            );
        },
    );
}

// ---------------------------------------------------------------------------
// 9. Concurrent Snapshot Publication (`S`)
// ---------------------------------------------------------------------------

struct MockSnapStore {
    current: Mutex<Arc<DropTracked<i64>>>,
    bug_value_cas: bool,
    bug_no_retry: bool,
}

type SnapHandle = Arc<DropTracked<i64>>;
type SnapCasResult = Result<SnapHandle, (DropTracked<i64>, SnapHandle)>;

impl MockSnapStore {
    fn new(gen0: DropTracked<i64>, bug_value_cas: bool, bug_no_retry: bool) -> Self {
        Self {
            current: Mutex::new(Arc::new(gen0)),
            bug_value_cas,
            bug_no_retry,
        }
    }
    fn load(&self) -> SnapHandle {
        Arc::clone(&self.current.lock().expect("lock"))
    }
    fn publish(&self, next: DropTracked<i64>) -> SnapHandle {
        let mut guard = self.current.lock().expect("lock");
        std::mem::replace(&mut *guard, Arc::new(next))
    }
    fn publish_if_current(
        &self,
        expected: &SnapHandle,
        candidate: DropTracked<i64>,
    ) -> SnapCasResult {
        let mut guard = self.current.lock().expect("lock");
        let matches = if self.bug_value_cas {
            guard.value() == expected.value()
        } else {
            Arc::ptr_eq(&guard, expected)
        };
        if matches {
            Ok(std::mem::replace(&mut *guard, Arc::new(candidate)))
        } else {
            Err((candidate, Arc::clone(&guard)))
        }
    }
    fn update(&self, derive: &dyn Fn(&SnapHandle) -> DropTracked<i64>) -> SnapHandle {
        let mut cur = self.load();
        loop {
            let candidate = derive(&cur);
            if self.bug_no_retry {
                return self.publish(candidate);
            }
            match self.publish_if_current(&cur, candidate) {
                Ok(displaced) => return displaced,
                Err((_returned, observed)) => cur = observed,
            }
        }
    }
    fn update_skip_callback(
        &self,
        _derive: &dyn Fn(&SnapHandle) -> DropTracked<i64>,
    ) -> SnapHandle {
        self.load()
    }
}

#[test]
fn concurrent_snapshot_contract_passes_clean_and_catches_value_cas_and_lost_update() {
    let scope = ContractScope::new("mock_snapshot_store", "arc-swap-1");

    // Clean pass via both macro spellings.
    assert_snapshot_store!(
        scope: scope.clone(),
        make_gen: |val, tracker: &DropTracker| tracker.track(val),
        new_store: |g| MockSnapStore::new(g, false, false),
        load_owned: MockSnapStore::load,
        load_guard: MockSnapStore::load,
        publish: MockSnapStore::publish,
        publish_if_current: MockSnapStore::publish_if_current,
        update: MockSnapStore::update,
        observe_owned: |h: &Arc<DropTracked<i64>>| *h.value(),
        observe_guard: |g: &Arc<DropTracked<i64>>| *g.value(),
        same_version: Arc::ptr_eq,
    );
    assert_frost_publication!(
        scope: scope.clone(),
        make_gen: |val, tracker: &DropTracker| tracker.track(val),
        new_store: |g| MockSnapStore::new(g, false, false),
        load_owned: MockSnapStore::load,
        load_guard: MockSnapStore::load,
        publish: MockSnapStore::publish,
        publish_if_current: MockSnapStore::publish_if_current,
        update: MockSnapStore::update,
        observe_owned: |h: &Arc<DropTracked<i64>>| *h.value(),
        observe_guard: |g: &Arc<DropTracked<i64>>| *g.value(),
        same_version: Arc::ptr_eq,
    );

    // Negative control 1: value-equality CAS instead of allocation identity fails!
    assert_fails(
        "snapshot_value_cas",
        "stale publish_if_current succeeded despite distinct allocation",
        || {
            assert_snapshot_store!(
                scope: scope.clone(),
                make_gen: |val, tracker: &DropTracker| tracker.track(val),
                new_store: |g| MockSnapStore::new(g, true, false),
                load_owned: MockSnapStore::load,
                load_guard: MockSnapStore::load,
                publish: MockSnapStore::publish,
                publish_if_current: MockSnapStore::publish_if_current,
                update: MockSnapStore::update,
                observe_owned: |h: &Arc<DropTracked<i64>>| *h.value(),
                observe_guard: |g: &Arc<DropTracked<i64>>| *g.value(),
                same_version: Arc::ptr_eq,
            );
        },
    );

    // Negative control 2: update overwrites without retrying -> loses competing publish!
    assert_fails(
        "snapshot_lost_update",
        "must trigger at least one update retry",
        || {
            assert_snapshot_store!(
                scope: scope.clone(),
                make_gen: |val, tracker: &DropTracker| tracker.track(val),
                new_store: |g| MockSnapStore::new(g, false, true),
                load_owned: MockSnapStore::load,
                load_guard: MockSnapStore::load,
                publish: MockSnapStore::publish,
                publish_if_current: MockSnapStore::publish_if_current,
                update: MockSnapStore::update,
                observe_owned: |h: &Arc<DropTracked<i64>>| *h.value(),
                observe_guard: |g: &Arc<DropTracked<i64>>| *g.value(),
                same_version: Arc::ptr_eq,
            );
        },
    );

    // Negative control 3: update skips invoking callback -> fails fast via channel disconnect (no hang!).
    assert_fails(
        "snapshot_skipped_update_callback_no_hang",
        "update thread exited or panicked before entering update callback",
        || {
            assert_snapshot_store!(
                scope: scope.clone(),
                make_gen: |val, tracker: &DropTracker| tracker.track(val),
                new_store: |g| MockSnapStore::new(g, false, false),
                load_owned: MockSnapStore::load,
                load_guard: MockSnapStore::load,
                publish: MockSnapStore::publish,
                publish_if_current: MockSnapStore::publish_if_current,
                update: MockSnapStore::update_skip_callback,
                observe_owned: |h: &Arc<DropTracked<i64>>| *h.value(),
                observe_guard: |g: &Arc<DropTracked<i64>>| *g.value(),
                same_version: Arc::ptr_eq,
            );
        },
    );
}

// ---------------------------------------------------------------------------
// 10. Adapters (`Y`) & Domains (`D`)
// ---------------------------------------------------------------------------

#[test]
fn adapters_and_domain_contracts_pass_clean_and_catch_malformed_and_order_bugs() {
    // 10a. Adapter (`Y`)
    let valid_fix = vec![("pair", vec![1_u8, 2]), ("empty", vec![])];
    let bad_wire = vec![("truncated", vec![0xff_u8]), ("bad_magic", vec![0, 1, 2])];
    assert_frost_adapter!(
        scope: ContractScope::new("mock_adapter", "serde"),
        step: "wire_round_trip",
        valid_fixtures: &valid_fix,
        malformed_inputs: &bad_wire,
        adapt: |xs: &Vec<u8>| {
            let mut wire = vec![u8::try_from(xs.len()).expect("small")];
            wire.extend_from_slice(xs);
            wire
        },
        operation: |wire: &Vec<u8>| wire[1..].to_vec(),
        model: Clone::clone,
        decode_malformed: |raw: &Vec<u8>| -> Result<Vec<u8>, &'static str> {
            let (&len, body) = raw.split_first().ok_or("empty")?;
            if body.len() != usize::from(len) {
                return Err("length mismatch");
            }
            Ok(body.to_vec())
        },
    );
    assert_fails(
        "adapter_accepts_malformed",
        "malformed input unexpectedly succeeded",
        || {
            assert_frost_adapter!(
                scope: ContractScope::new("mock_adapter", "serde"),
                step: "buggy_decode",
                valid_fixtures: &valid_fix,
                malformed_inputs: &bad_wire,
                adapt: Clone::clone,
                operation: Clone::clone,
                model: Clone::clone,
                decode_malformed: |raw: &Vec<u8>| -> Result<Vec<u8>, &'static str> { Ok(raw.clone()) },
            );
        },
    );

    // 10b. Domain (`D`): discrete NonZero-like domain `1..=10` encoded to `0..=9` (`10, 11, 255` invalid).
    let samples = [1_u8, 2, 5, 9, 10];
    let invalid = [10_u8, 11, 255];
    assert_frost_domain!(
        scope: ContractScope::new("mock_domain", "default"),
        step: "bounded_1_10",
        samples: &samples,
        invalid_words: &invalid,
        encode: |&v: &u8| v - 1,
        decode: |&w: &u8| if w < 10 { Ok(w + 1) } else { Err("out of range") },
        compare_val: u8::cmp,
        compare_word: u8::cmp,
        pred: |&v: &u8| (v > 1).then_some(v - 1),
        succ: |&v: &u8| (v < 10).then_some(v + 1),
        expected_pred: |&v: &u8| (v > 1).then_some(v - 1),
        expected_succ: |&v: &u8| (v < 10).then_some(v + 1),
    );
    assert_fails("domain_decodes_invalid_gap", "unexpectedly decoded", || {
        assert_frost_domain!(
            scope: ContractScope::new("mock_domain", "default"),
            step: "buggy_decode_gap",
            samples: &samples,
            invalid_words: &invalid,
            encode: |&v: &u8| v - 1,
            decode: |&w: &u8| Ok::<u8, &'static str>(w.wrapping_add(1)),
            compare_val: u8::cmp,
            compare_word: u8::cmp,
            pred: |&v: &u8| (v > 1).then_some(v - 1),
            succ: |&v: &u8| (v < 10).then_some(v + 1),
            expected_pred: |&v: &u8| (v > 1).then_some(v - 1),
            expected_succ: |&v: &u8| (v < 10).then_some(v + 1),
        );
    });
    assert_fails(
        "domain_inverted_word_order",
        "encoded word order disagrees with value order",
        || {
            assert_frost_domain!(
                scope: ContractScope::new("mock_domain", "default"),
                step: "buggy_inverted_word_order",
                samples: &samples,
                invalid_words: &invalid,
                encode: |&v: &u8| 10 - v,
                decode: |&w: &u8| if w < 10 { Ok(10 - w) } else { Err("out of range") },
                compare_val: u8::cmp,
                compare_word: u8::cmp,
                pred: |&v: &u8| (v > 1).then_some(v - 1),
                succ: |&v: &u8| (v < 10).then_some(v + 1),
                expected_pred: |&v: &u8| (v > 1).then_some(v - 1),
                expected_succ: |&v: &u8| (v < 10).then_some(v + 1),
            );
        },
    );
}

// ---------------------------------------------------------------------------
// 11. Adaptive Policy Contracts (`ADR-0034`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MockStrategy {
    Inline,
    Sorted,
    Dense,
}

#[derive(Clone, Copy, Debug)]
struct MockAxis {
    budget: u64,
    prefer_dense: bool,
}

fn mock_plan(
    n: usize,
    axis: &MockAxis,
    invert_cutoff: bool,
) -> Result<PolicyDecision<&'static str, MockStrategy>, String> {
    let bytes = (n as u64) * 8;
    if bytes > axis.budget {
        return Err("budget_exceeded".to_string());
    }
    let strategy = if (!invert_cutoff && n <= 4) || (invert_cutoff && n < 4) {
        MockStrategy::Inline
    } else if axis.prefer_dense && n >= 16 {
        MockStrategy::Dense
    } else {
        MockStrategy::Sorted
    };
    Ok(PolicyDecision {
        selected_backend: "native",
        selected_strategy: strategy,
        eligible_candidates: vec!["native"],
        rejected_candidates: vec![],
        estimated_retained_bytes: bytes,
        estimated_staging_bytes: bytes,
        fallback_reason: None,
    })
}

struct MockBuiltPolicy {
    strategy: MockStrategy,
    data: BTreeSet<u64>,
}

fn check_policy_plan_and_fpr(scope: &ContractScope) {
    let cases: Vec<(&str, Vec<u64>)> = vec![
        ("small_3", vec![3, 1, 2]),
        ("medium_10", (0_u64..10).collect()),
        ("dense_17", (0_u64..17).collect()),
    ];
    let default_axis = MockAxis {
        budget: 1024,
        prefer_dense: true,
    };

    // 11a. `assert_policy_plan_matches_build!` clean pass.
    assert_policy_plan_matches_build!(
        scope: scope.clone(),
        cases: &cases,
        fresh: Clone::clone,
        permutations: |xs: &Vec<u64>| canonical_permutations(xs),
        plan_ref: |_case: &Vec<u64>, input: &Vec<u64>| {
            let distinct: BTreeSet<u64> = input.iter().copied().collect();
            mock_plan(distinct.len(), &default_axis, false).expect("feasible")
        },
        explain_ref: |_case: &Vec<u64>, input: &Vec<u64>| format!("planned for {} keys", input.len()),
        build_owned: |_case: &Vec<u64>, input: Vec<u64>| {
            let data: BTreeSet<u64> = input.into_iter().collect();
            let dec = mock_plan(data.len(), &default_axis, false).expect("feasible");
            MockBuiltPolicy {
                strategy: dec.selected_strategy,
                data,
            }
        },
        observe_layout: |built: &MockBuiltPolicy| ObservedLayout {
            backend: "native",
            strategy: built.strategy,
            observed_bytes: Some((built.data.len() as u64) * 8),
            fallback_reason: None,
        },
        observe_queries: |case: &Vec<u64>, built: &MockBuiltPolicy| {
            for k in case {
                assert!(built.data.contains(k));
            }
            assert!(!built.data.contains(&999_999));
        },
        expected: |case: &Vec<u64>| {
            let distinct: BTreeSet<u64> = case.iter().copied().collect();
            mock_plan(distinct.len(), &default_axis, false).expect("feasible")
        },
    );

    // Negative control: built layout disagrees with planned strategy!
    assert_fails(
        "policy_built_layout_drift",
        "built strategy disagrees with planned strategy",
        || {
            assert_policy_plan_matches_build!(
                scope: scope.clone(),
                cases: &cases,
                fresh: Clone::clone,
                permutations: |xs: &Vec<u64>| canonical_permutations(xs),
                plan_ref: |_case: &Vec<u64>, input: &Vec<u64>| {
                    let distinct: BTreeSet<u64> = input.iter().copied().collect();
                    mock_plan(distinct.len(), &default_axis, false).expect("feasible")
                },
                explain_ref: |_case: &Vec<u64>, _input: &Vec<u64>| "ok".to_string(),
                build_owned: |_case: &Vec<u64>, input: Vec<u64>| MockBuiltPolicy {
                    strategy: MockStrategy::Sorted, // BUG: always builds Sorted!
                    data: input.into_iter().collect(),
                },
                observe_layout: |built: &MockBuiltPolicy| ObservedLayout {
                    backend: "native",
                    strategy: built.strategy,
                    observed_bytes: None,
                    fallback_reason: None,
                },
                observe_queries: |_case: &Vec<u64>, _built: &MockBuiltPolicy| {},
                expected: |case: &Vec<u64>| {
                    let distinct: BTreeSet<u64> = case.iter().copied().collect();
                    mock_plan(distinct.len(), &default_axis, false).expect("feasible")
                },
            );
        },
    );

    // 11d. `assert_invalid_fpr_targets_rejected` clean + NaN-accepting bug catch.
    let valid_fpr = |p: f64| -> Result<f64, &'static str> {
        if p.is_finite() && p > 0.0 && p < 1.0 {
            Ok(p)
        } else {
            Err("invalid_fpr")
        }
    };
    assert_invalid_fpr_targets_rejected(scope, valid_fpr);
    assert_fails(
        "fpr_accepts_nan_via_negated_cmp",
        "invalid TargetFpr NaN was unexpectedly accepted",
        || {
            assert_invalid_fpr_targets_rejected(scope, |p: f64| {
                if p.is_nan() || (p > 0.0 && p < 1.0) {
                    Ok(p) // BUG: NaN passes negated comparisons!
                } else {
                    Err("invalid_fpr")
                }
            });
        },
    );
}

#[allow(clippy::too_many_lines)]
fn check_policy_crossovers_controls(scope: &ContractScope) {
    let sweep_axes = vec![
        MockAxis {
            budget: 1024,
            prefer_dense: true,
        },
        MockAxis {
            budget: 64, // rejects n >= 9!
            prefer_dense: false,
        },
    ];
    assert_policy_crossovers!(
        scope: scope.clone(),
        thresholds: &[4, 16],
        axes: &sweep_axes,
        required_winners: &[MockStrategy::Inline, MockStrategy::Sorted, MockStrategy::Dense],
        auto_axis: |_ax: &MockAxis| true,
        make_case: |n, ax: &MockAxis| (n, *ax),
        estimate_model: |n, _ax: &MockAxis| (n as u64) * 8,
        predict: |n, ax: &MockAxis, _est: &u64| mock_plan(n, ax, false),
        plan_ref: |&(n, ax): &(usize, MockAxis)| mock_plan(n, &ax, false),
        build_owned: |(n, ax): (usize, MockAxis)| {
            let dec = mock_plan(n, &ax, false)?;
            Ok(MockBuiltPolicy {
                strategy: dec.selected_strategy,
                data: (0..n as u64).collect(),
            })
        },
        observe_layout: |built: &MockBuiltPolicy| ObservedLayout {
            backend: "native",
            strategy: built.strategy,
            observed_bytes: None,
            fallback_reason: None,
        },
    );

    // Negative control: inverted cutoff (`n < 4` vs `n <= 4`) caught at `t = 4`!
    assert_fails(
        "policy_inverted_cutoff",
        "planned decision/ledger disagrees with independent crossover model",
        || {
            assert_policy_crossovers!(
                scope: scope.clone(),
                thresholds: &[4, 16],
                axes: &sweep_axes,
                required_winners: &[MockStrategy::Inline, MockStrategy::Sorted, MockStrategy::Dense],
                auto_axis: |_ax: &MockAxis| true,
                make_case: |n, ax: &MockAxis| (n, *ax),
                estimate_model: |n, _ax: &MockAxis| (n as u64) * 8,
                predict: |n, ax: &MockAxis, _est: &u64| mock_plan(n, ax, false),
                plan_ref: |&(n, ax): &(usize, MockAxis)| mock_plan(n, &ax, true),
                build_owned: |(n, ax): (usize, MockAxis)| {
                    let dec = mock_plan(n, &ax, true)?;
                    Ok(MockBuiltPolicy {
                        strategy: dec.selected_strategy,
                        data: (0..n as u64).collect(),
                    })
                },
                observe_layout: |built: &MockBuiltPolicy| ObservedLayout {
                    backend: "native",
                    strategy: built.strategy,
                    observed_bytes: None,
                    fallback_reason: None,
                },
            );
        },
    );

    // Negative control: advertised candidate `Dense` never selected when `prefer_dense = false`!
    assert_fails(
        "policy_dead_advertised_winner",
        "was never selected by an auto axis across crossover sweep",
        || {
            let no_dense_axes = vec![MockAxis {
                budget: 1024,
                prefer_dense: false,
            }];
            assert_policy_crossovers!(
                scope: scope.clone(),
                thresholds: &[4, 16],
                axes: &no_dense_axes,
                required_winners: &[MockStrategy::Inline, MockStrategy::Sorted, MockStrategy::Dense],
                auto_axis: |_ax: &MockAxis| true,
                make_case: |n, ax: &MockAxis| (n, *ax),
                estimate_model: |n, _ax: &MockAxis| (n as u64) * 8,
                predict: |n, ax: &MockAxis, _est: &u64| mock_plan(n, ax, false),
                plan_ref: |&(n, ax): &(usize, MockAxis)| mock_plan(n, &ax, false),
                build_owned: |(n, ax): (usize, MockAxis)| {
                    let dec = mock_plan(n, &ax, false)?;
                    Ok(MockBuiltPolicy {
                        strategy: dec.selected_strategy,
                        data: (0..n as u64).collect(),
                    })
                },
                observe_layout: |built: &MockBuiltPolicy| ObservedLayout {
                    backend: "native",
                    strategy: built.strategy,
                    observed_bytes: None,
                    fallback_reason: None,
                },
            );
        },
    );

    // Negative control: non-auto forced axis selects `Dense`, but auto axes do not -> fails!
    assert_fails(
        "policy_forced_axis_cannot_satisfy_auto_winner_coverage",
        "was never selected by an auto axis across crossover sweep",
        || {
            assert_policy_crossovers!(
                scope: scope.clone(),
                thresholds: &[4, 16],
                axes: &sweep_axes,
                required_winners: &[MockStrategy::Inline, MockStrategy::Sorted, MockStrategy::Dense],
                auto_axis: |ax: &MockAxis| !ax.prefer_dense,
                make_case: |n, ax: &MockAxis| (n, *ax),
                estimate_model: |n, _ax: &MockAxis| (n as u64) * 8,
                predict: |n, ax: &MockAxis, _est: &u64| mock_plan(n, ax, false),
                plan_ref: |&(n, ax): &(usize, MockAxis)| mock_plan(n, &ax, false),
                build_owned: |(n, ax): (usize, MockAxis)| {
                    let dec = mock_plan(n, &ax, false)?;
                    Ok(MockBuiltPolicy {
                        strategy: dec.selected_strategy,
                        data: (0..n as u64).collect(),
                    })
                },
                observe_layout: |built: &MockBuiltPolicy| ObservedLayout {
                    backend: "native",
                    strategy: built.strategy,
                    observed_bytes: None,
                    fallback_reason: None,
                },
            );
        },
    );
}

#[test]
fn policy_contracts_pass_clean_and_catch_drift_inverted_cutoff_dead_winner_and_bad_fpr() {
    let scope = ContractScope::new("mock_policy", "adaptive");
    check_policy_plan_and_fpr(&scope);
    check_policy_crossovers_controls(&scope);

    // 11c. `assert_policy_rejected_recovery!` clean pass (`!Clone` + single-arm unwind).
    let rej_cases: Vec<(&str, usize)> = vec![("budget_zero", 3), ("over_cap", 5)];
    assert_policy_rejected_recovery!(
        scope: scope,
        cases: &rej_cases,
        tracked_input: |&n: &usize, tracker: &DropTracker| {
            let items: Vec<DropTracked<usize>> = (0..n).map(|i| tracker.track(i)).collect();
            let ids: Vec<usize> = (0..n).collect();
            (items, ids)
        },
        fail_owned: |_n: &usize, input: Vec<DropTracked<usize>>| -> Result<(), (&'static str, Vec<DropTracked<usize>>)> {
            Err(("budget_exceeded", input))
        },
        split_rejected: |rej| rej,
        project_ids: |recovered: &Vec<DropTracked<usize>>| recovered.iter().map(|d| *d.value()).collect(),
        expected_error: |_n: &usize, err: &&'static str| assert_eq!(*err, "budget_exceeded"),
        retry_owned: |_n: &usize, recovered: Vec<DropTracked<usize>>, tracker: &DropTracker| -> Result<Vec<DropTracked<usize>>, &'static str> {
            tracker.assert_counts(recovered.len(), 0);
            Ok(recovered)
        },
        unwind_operation: Operation::Compare,
        unwind_triggers: &[1],
        unwind_fresh: |probe: &PanicProbe, tracker: &DropTracker| {
            vec![
                probe.wrap(tracker.track(3_u64)),
                probe.wrap(tracker.track(1_u64)),
                probe.wrap(tracker.track(2_u64)),
            ]
        },
        unwind_act: |items: &mut Vec<_>| items.sort(),
        unwind_check_after: |items: &Vec<_>, tracker: &DropTracker| {
            assert_eq!(items.len(), 3);
            tracker.assert_counts(3, 0);
        },
    );
}

// ---------------------------------------------------------------------------
// 12. Backend Differential Parity (`ADR-0033` / `ADR-0034`)
// ---------------------------------------------------------------------------

trait LocalLookup {
    fn contains_ufcs(&self, key: u64) -> bool;
}

struct MockExtBackend {
    keys: BTreeSet<u64>,
    bug_wrong_key: Option<u64>,
    bug_ufcs_flip: bool,
}

impl MockExtBackend {
    fn contains(&self, key: u64) -> bool {
        if self.bug_wrong_key == Some(key) {
            !self.keys.contains(&key)
        } else {
            self.keys.contains(&key)
        }
    }
}

impl LocalLookup for MockExtBackend {
    fn contains_ufcs(&self, key: u64) -> bool {
        let base = self.contains(key);
        if self.bug_ufcs_flip { !base } else { base }
    }
}

#[test]
fn backend_differential_parity_passes_clean_and_catches_divergence_and_ufcs_drift() {
    let scope = ContractScope::new("mock_backend_parity", "opt-in");
    let cases: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("mixed", vec![10, 20, 30, 10]),
        ("n17", (0_u64..17).collect()),
    ];

    assert_backend_differential_parity!(
        scope: scope.clone(),
        cases: &cases,
        materialize: Clone::clone,
        build_native: |xs: Vec<u64>| xs.into_iter().collect::<BTreeSet<u64>>(),
        build_external: |xs: Vec<u64>| MockExtBackend {
            keys: xs.into_iter().collect(),
            bug_wrong_key: None,
            bug_ufcs_flip: false,
        },
        make_model: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<u64>>(),
        operations: |_xs: &Vec<u64>| vec![0_u64, 10, 15, 20, 99],
        observe_inherent: |b: &MockExtBackend, &k: &u64| b.contains(k),
        observe_ufcs: |b: &MockExtBackend, &k: &u64| <MockExtBackend as LocalLookup>::contains_ufcs(b, k),
        compare_relation: |op: &u64, model: &BTreeSet<u64>, native: &BTreeSet<u64>, ext_i: &bool, _ext_t: &bool| {
            let want_model = model.contains(op);
            let want_native = native.contains(op);
            if *ext_i == want_model && *ext_i == want_native {
                Ok(())
            } else {
                Err(format!("model={want_model} native={want_native} ext={ext_i}"))
            }
        },
    );

    // Negative control 1: external backend disagrees with native and model.
    assert_fails(
        "backend_parity_wrong_answer",
        "parity violation: divergence",
        || {
            assert_backend_differential_parity!(
                scope: scope.clone(),
                cases: &cases,
                materialize: Clone::clone,
                build_native: |xs: Vec<u64>| xs.into_iter().collect::<BTreeSet<u64>>(),
                build_external: |xs: Vec<u64>| MockExtBackend {
                    keys: xs.into_iter().collect(),
                    bug_wrong_key: Some(20),
                    bug_ufcs_flip: false,
                },
                make_model: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<u64>>(),
                operations: |_xs: &Vec<u64>| vec![10_u64, 20],
                observe_inherent: |b: &MockExtBackend, &k: &u64| b.contains(k),
                observe_ufcs: |b: &MockExtBackend, &k: &u64| <MockExtBackend as LocalLookup>::contains_ufcs(b, k),
                compare_relation: |op: &u64, model: &BTreeSet<u64>, native: &BTreeSet<u64>, ext_i: &bool, _ext_t: &bool| {
                    if *ext_i == model.contains(op) && *ext_i == native.contains(op) {
                        Ok(())
                    } else {
                        Err("divergence".to_string())
                    }
                },
            );
        },
    );

    // Negative control 2: inherent vs UFCS trait dispatch disagrees!
    assert_fails("backend_parity_ufcs_drift", "inherent vs UFCS", || {
        assert_backend_differential_parity!(
            scope: scope.clone(),
            cases: &cases,
            materialize: Clone::clone,
            build_native: |xs: Vec<u64>| xs.into_iter().collect::<BTreeSet<u64>>(),
            build_external: |xs: Vec<u64>| MockExtBackend {
                keys: xs.into_iter().collect(),
                bug_wrong_key: None,
                bug_ufcs_flip: true,
            },
            make_model: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<u64>>(),
            operations: |_xs: &Vec<u64>| vec![10_u64],
            observe_inherent: |b: &MockExtBackend, &k: &u64| b.contains(k),
            observe_ufcs: |b: &MockExtBackend, &k: &u64| <MockExtBackend as LocalLookup>::contains_ufcs(b, k),
            compare_relation: |op: &u64, model: &BTreeSet<u64>, native: &BTreeSet<u64>, ext_i: &bool, _ext_t: &bool| {
                if *ext_i == model.contains(op) && *ext_i == native.contains(op) {
                    Ok(())
                } else {
                    Err("divergence".to_string())
                }
            },
        );
    });
}

// ---------------------------------------------------------------------------
// 13. Shared Harness Helpers & Tracker Extensions
// ---------------------------------------------------------------------------

#[test]
fn shared_helpers_cover_thresholds_budgets_permutations_hashers_and_counted_keys() {
    // Checked neighbor generation handles 0 and usize::MAX without overflow.
    let neighbors = threshold_neighbors(&[0, 8, usize::MAX]);
    assert_eq!(
        neighbors,
        vec![0, 1, 2, 3, 7, 8, 9, 17, usize::MAX - 1, usize::MAX]
    );

    let sweep = budget_sweep(64);
    assert_eq!(sweep, vec![0, 1, 63, 64, 65, usize::MAX]);
    assert_eq!(budget_sweep(0), vec![0, 1, usize::MAX]);

    // Exhaustive small-universe pairs: 2^3 * 2^3 = 64 ordered pairs.
    assert_eq!(subset_pairs_of_universe(&[1, 2, 3]).len(), 64);

    // Canonical permutations preserve multiset of elements.
    let perms = canonical_permutations(&[10_u64, 20, 30, 40, 50]);
    assert_eq!(perms.len(), 5);
    for (_, p) in perms {
        let mut s = p;
        s.sort_unstable();
        assert_eq!(s, vec![10, 20, 30, 40, 50]);
    }

    // DeterministicBuildHasher vs ConstantBuildHasher.
    let det_a = DeterministicBuildHasher::new(42);
    let det_b = DeterministicBuildHasher::new(42);
    assert_eq!(det_a.hash_one("frost"), det_b.hash_one("frost"));
    assert_eq!(det_a.hash_one("frost"), deterministic_hash("frost", 42));

    let constant = ConstantBuildHasher::new(7);
    assert_eq!(constant.hash_one(1_u64), 7);
    assert_eq!(constant.hash_one("different"), 7);

    // TaggedKey compares strictly by key, ignoring tag.
    let tk1 = TaggedKey::new(5_u64, "left");
    let tk2 = TaggedKey::new(5_u64, "right");
    assert_eq!(tk1, tk2);
    assert_eq!(tk1.cmp(&tk2), Ordering::Equal);
    assert_eq!(deterministic_hash(&tk1, 9), deterministic_hash(&tk2, 9));
    assert_eq!(tk1.into_parts(), (5, "left"));

    // PanicProbe::disarm & disarm_all preserve observed call count while disabling panics.
    let probe = PanicProbe::default();
    let s1 = probe.wrap(1_u64);
    let s2 = probe.wrap(2_u64);
    probe.arm(Operation::Eq, 2);
    assert_ne!(s1, s2);
    probe.disarm(Operation::Eq);
    assert_ne!(s1, s2); // call 2 does NOT panic after disarm
    assert_eq!(probe.calls(Operation::Eq), 2);
    probe.disarm_all();

    // CountedKey records eq, cmp, and hash independently.
    let counters = QueryCounters::default();
    let ck1 = CountedKey::new(10_u64, &counters);
    let ck2 = CountedKey::new(20_u64, &counters);
    assert_ne!(ck1, ck2);
    assert_eq!(ck1.cmp(&ck2), Ordering::Less);
    let _ = det_a.hash_one(&ck1);
    assert_eq!(counters.eq.get(), 1);
    assert_eq!(counters.cmp.get(), 1);
    assert_eq!(counters.hash.get(), 1);
    assert_eq!(counters.total(), 3);
    counters.reset();
    assert_eq!(counters.total(), 0);
}
