//! Read (`R`) and iterator (`I`) contract conformance runners and macros.

use std::collections::VecDeque;
use std::fmt::Debug;
use std::iter::FusedIterator;

use crate::contracts::{ContractScope, assert_inherent_trait_parity};
use crate::trackers::DropTracker;

/// Run read conformance across a slice of named fixtures against an independent
/// model, verifying cardinality, emptiness, projected elements (including
/// multiplicity), and inherent vs UFCS trait parity.
///
/// `normalize` must be identity for ordered collections; sort only the
/// explicitly unordered side when a collection contract permits permutation.
///
/// # Panics
///
/// Panics with full `(family, profile, n, step, dir)` context on any contract violation.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_read_contract<In, C, Elem, B, O, LenI, LenT, EmpI, EmpT, Obs, Norm>(
    scope: &ContractScope,
    fixtures: &[(&str, In)],
    mut build: B,
    mut oracle: O,
    mut inherent_len: LenI,
    mut trait_len: LenT,
    mut inherent_is_empty: EmpI,
    mut trait_is_empty: EmpT,
    mut observe: Obs,
    mut normalize: Norm,
) where
    Elem: PartialEq + Debug,
    B: FnMut(&In) -> C,
    O: FnMut(&In) -> Vec<Elem>,
    LenI: FnMut(&C) -> usize,
    LenT: FnMut(&C) -> usize,
    EmpI: FnMut(&C) -> bool,
    EmpT: FnMut(&C) -> bool,
    Obs: FnMut(&C) -> Vec<Elem>,
    Norm: FnMut(Vec<Elem>) -> Vec<Elem>,
{
    for (fixture_name, input) in fixtures {
        let expected = normalize(oracle(input));
        let expected_len = expected.len();
        let ctx = scope.label(expected_len, fixture_name, "read");

        let candidate = build(input);

        let len_i = inherent_len(&candidate);
        let len_t = trait_len(&candidate);
        assert_inherent_trait_parity(&ctx, "len", &len_i, &len_t);
        assert_eq!(len_i, expected_len, "{ctx}: len mismatch vs oracle");

        let emp_i = inherent_is_empty(&candidate);
        let emp_t = trait_is_empty(&candidate);
        assert_inherent_trait_parity(&ctx, "is_empty", &emp_i, &emp_t);
        assert_eq!(
            emp_i,
            expected_len == 0,
            "{ctx}: is_empty mismatch vs oracle"
        );

        let observed = normalize(observe(&candidate));
        assert_eq!(
            observed.len(),
            expected_len,
            "{ctx}: observed element count differs from len()"
        );
        assert_eq!(observed, expected, "{ctx}: projected elements differ");
    }
}

/// Verify forward iteration (`next`, `size_hint`, `fold`, exhaustion) against
/// an exact ordered model.
///
/// # Panics
///
/// Panics if `size_hint` bounds are violated, any item differs from `model`, or
/// `fold` disagrees with step-by-step iteration.
#[track_caller]
pub fn run_iter_forward<I, T, F>(scope: &ContractScope, step: &str, model: &[T], mut make_iter: F)
where
    I: Iterator<Item = T>,
    T: PartialEq + Debug,
    F: FnMut() -> I,
{
    let n = model.len();
    let ctx = scope.label(n, step, "forward");
    let mut iter = make_iter();
    let mut collected = Vec::with_capacity(n);
    for (idx, expected) in model.iter().enumerate() {
        let remaining = n - idx;
        check_size_hint(&ctx, idx, remaining, iter.size_hint());
        let actual = iter.next();
        assert_eq!(
            actual.as_ref(),
            Some(expected),
            "{ctx}: forward item mismatch at index {idx}"
        );
        if let Some(item) = actual {
            collected.push(item);
        }
    }
    check_size_hint(&ctx, n, 0, iter.size_hint());
    assert_eq!(iter.next(), None, "{ctx}: expected exhaustion after {n}");
    assert_eq!(collected.as_slice(), model, "{ctx}: collected mismatch");

    // Verify `fold` produces the exact same sequence as `next`.
    let folded: Vec<T> = make_iter().fold(Vec::with_capacity(n), |mut acc, item| {
        acc.push(item);
        acc
    });
    assert_eq!(
        folded.as_slice(),
        model,
        "{ctx}: fold disagrees with forward next"
    );
}

/// Verify unordered forward iteration against a canonical sorted multiset model,
/// checking `size_hint` bounds, count at each step, and `fold` agreement without
/// assuming a fixed permutation order.
///
/// # Panics
///
/// Panics if `size_hint` bounds, total count, multiset contents, or `fold` disagree.
#[track_caller]
pub fn run_iter_unordered<I, T, F>(
    scope: &ContractScope,
    step: &str,
    expected_sorted: &[T],
    mut make_iter: F,
) where
    I: Iterator<Item = T>,
    T: Ord + Debug,
    F: FnMut() -> I,
{
    let n = expected_sorted.len();
    let ctx = scope.label(n, step, "unordered");
    let mut iter = make_iter();
    let mut collected = Vec::with_capacity(n);
    for idx in 0..n {
        let remaining = n - idx;
        check_size_hint(&ctx, idx, remaining, iter.size_hint());
        let item = iter
            .next()
            .unwrap_or_else(|| panic!("{ctx}: exhausted early at step {idx}/{n}"));
        collected.push(item);
    }
    check_size_hint(&ctx, n, 0, iter.size_hint());
    assert_eq!(iter.next(), None, "{ctx}: extra item after {n}");
    collected.sort();
    assert_eq!(
        collected.as_slice(),
        expected_sorted,
        "{ctx}: unordered multiset mismatch"
    );

    let mut folded: Vec<T> = make_iter().fold(Vec::with_capacity(n), |mut acc, item| {
        acc.push(item);
        acc
    });
    folded.sort();
    assert_eq!(
        folded.as_slice(),
        expected_sorted,
        "{ctx}: unordered fold mismatch"
    );
}

/// Verify [`DoubleEndedIterator`] schedules (`all_back`, `alternating_fb`,
/// `alternating_bf`, `two_front_one_back`, and `rfold`) against an ordered model.
///
/// # Panics
///
/// Panics if any schedule yields a wrong element, violates `size_hint`, or
/// fails to exhaust cleanly from both ends.
#[track_caller]
pub fn run_iter_double_ended<I, T, F>(
    scope: &ContractScope,
    step: &str,
    model: &[T],
    mut make_iter: F,
) where
    I: DoubleEndedIterator<Item = T>,
    T: PartialEq + Debug,
    F: FnMut() -> I,
{
    #[derive(Clone, Copy)]
    enum Schedule {
        AllBack,
        AltFrontBack,
        AltBackFront,
        TwoFrontOneBack,
    }

    let n = model.len();
    for (dir_name, schedule) in [
        ("all_back", Schedule::AllBack),
        ("alt_front_back", Schedule::AltFrontBack),
        ("alt_back_front", Schedule::AltBackFront),
        ("two_front_one_back", Schedule::TwoFrontOneBack),
    ] {
        let ctx = scope.label(n, step, dir_name);
        let mut iter = make_iter();
        let mut expected: VecDeque<&T> = model.iter().collect();
        let mut step_idx = 0usize;
        while !expected.is_empty() {
            check_size_hint(&ctx, step_idx, expected.len(), iter.size_hint());
            let take_front = match schedule {
                Schedule::AllBack => false,
                Schedule::AltFrontBack => step_idx.is_multiple_of(2),
                Schedule::AltBackFront => !step_idx.is_multiple_of(2),
                Schedule::TwoFrontOneBack => step_idx % 3 != 2,
            };
            if take_front {
                let want = expected.pop_front();
                let got = iter.next();
                assert_eq!(
                    got.as_ref(),
                    want,
                    "{ctx}: front mismatch at step {step_idx}"
                );
            } else {
                let want = expected.pop_back();
                let got = iter.next_back();
                assert_eq!(
                    got.as_ref(),
                    want,
                    "{ctx}: back mismatch at step {step_idx}"
                );
            }
            step_idx += 1;
        }
        check_size_hint(&ctx, step_idx, 0, iter.size_hint());
        assert_eq!(iter.next(), None, "{ctx}: front not exhausted");
        assert_eq!(iter.next_back(), None, "{ctx}: back not exhausted");
    }

    let ctx = scope.label(n, step, "rfold");
    let rfolded: Vec<T> = make_iter().rfold(Vec::with_capacity(n), |mut acc, item| {
        acc.push(item);
        acc
    });
    let expected_rev: Vec<&T> = model.iter().rev().collect();
    let actual_rev: Vec<&T> = rfolded.iter().collect();
    assert_eq!(actual_rev, expected_rev, "{ctx}: rfold mismatch");
}

/// Verify [`ExactSizeIterator`] invariants (`len()` and exact `size_hint()`)
/// before and after every step through exhaustion.
///
/// # Panics
///
/// Panics if `len()` or `size_hint()` ever disagrees with the remaining count.
#[track_caller]
pub fn run_iter_exact_size<I, T, F>(
    scope: &ContractScope,
    step: &str,
    expected_len: usize,
    mut make_iter: F,
) where
    I: ExactSizeIterator<Item = T>,
    T: Debug,
    F: FnMut() -> I,
{
    let ctx = scope.label(expected_len, step, "exact_size");
    let mut iter = make_iter();
    for idx in 0..expected_len {
        let remaining = expected_len - idx;
        assert_eq!(
            iter.len(),
            remaining,
            "{ctx}: ExactSizeIterator::len mismatch at step {idx}"
        );
        assert_eq!(
            iter.size_hint(),
            (remaining, Some(remaining)),
            "{ctx}: ExactSizeIterator::size_hint must be exact at step {idx}"
        );
        assert!(
            iter.next().is_some(),
            "{ctx}: ExactSizeIterator exhausted early at step {idx}"
        );
    }
    assert_eq!(
        iter.len(),
        0,
        "{ctx}: ExactSizeIterator::len nonzero at end"
    );
    assert_eq!(iter.size_hint(), (0, Some(0)));
    assert!(iter.next().is_none(), "{ctx}: extra item after exact len");
}

/// Verify [`FusedIterator`] invariants: repeated `next()` calls after exhaustion
/// continue returning `None`.
///
/// # Panics
///
/// Panics if any call after exhaustion produces `Some(_)`.
#[track_caller]
pub fn run_iter_fused<I, T, F>(
    scope: &ContractScope,
    step: &str,
    expected_len: usize,
    mut make_iter: F,
) where
    I: FusedIterator<Item = T>,
    T: Debug,
    F: FnMut() -> I,
{
    let ctx = scope.label(expected_len, step, "fused");
    let mut iter = make_iter();
    let mut count = 0usize;
    while iter.next().is_some() {
        count += 1;
        assert!(
            count <= expected_len + 1,
            "{ctx}: iterator yielded more than {expected_len} items"
        );
    }
    assert_eq!(count, expected_len, "{ctx}: fused count mismatch");
    for extra in 0..3 {
        assert!(
            iter.next().is_none(),
            "{ctx}: FusedIterator yielded Some on post-exhaustion call {extra}"
        );
    }
}

/// Verify [`FusedIterator`] + [`DoubleEndedIterator`] post-exhaustion stability
/// on both `next()` and `next_back()`.
///
/// # Panics
///
/// Panics if either end yields `Some(_)` after exhaustion.
#[track_caller]
pub fn run_iter_fused_double_ended<I, T, F>(
    scope: &ContractScope,
    step: &str,
    expected_len: usize,
    mut make_iter: F,
) where
    I: FusedIterator<Item = T> + DoubleEndedIterator,
    T: Debug,
    F: FnMut() -> I,
{
    let ctx = scope.label(expected_len, step, "fused_double_ended");
    let mut iter = make_iter();
    let mut count = 0usize;
    while iter.next_back().is_some() {
        count += 1;
        assert!(count <= expected_len + 1, "{ctx}: over-yield from back");
    }
    assert_eq!(count, expected_len, "{ctx}: back-drain count mismatch");
    for extra in 0..3 {
        assert!(
            iter.next().is_none(),
            "{ctx}: FusedIterator yielded Some from front on call {extra}"
        );
        assert!(
            iter.next_back().is_none(),
            "{ctx}: FusedIterator yielded Some from back on call {extra}"
        );
    }
}

/// Verify partial-consumption drop conservation for owned iterators over tracked
/// `!Clone` items: drops the iterator after `0`, `1`, `n.saturating_sub(1)`,
/// and `n` consumed items while holding consumed items alive, asserting every
/// unconsumed item drops immediately with the iterator and every consumed item
/// drops once when released.
///
/// # Panics
///
/// Panics if live/dropped counts disagree at any cut point.
#[track_caller]
pub fn run_iter_owned_partial_drop<I, Item, F>(
    scope: &ContractScope,
    sizes: &[usize],
    mut make_owned_iter: F,
) where
    I: Iterator<Item = Item>,
    F: FnMut(usize, &DropTracker) -> I,
{
    for &n in sizes {
        let mut cuts = vec![0, 1, n.saturating_sub(1), n];
        cuts.sort_unstable();
        cuts.dedup();
        for take in cuts {
            if take > n {
                continue;
            }
            let ctx = scope.label(n, "owned_partial_drop", &format!("take_{take}"));
            let tracker = DropTracker::default();
            let mut iter = make_owned_iter(n, &tracker);
            assert_eq!(
                tracker.live(),
                n,
                "{ctx}: expected {n} live tracked items before iteration"
            );
            assert_eq!(
                tracker.dropped(),
                0,
                "{ctx}: premature drop before iteration"
            );

            let mut held = Vec::with_capacity(take);
            for idx in 0..take {
                let item = iter
                    .next()
                    .unwrap_or_else(|| panic!("{ctx}: exhausted early at {idx}/{take}"));
                held.push(item);
            }
            drop(iter);
            assert_eq!(
                tracker.live(),
                take,
                "{ctx}: unconsumed items must drop when iterator drops"
            );
            assert_eq!(
                tracker.dropped(),
                n - take,
                "{ctx}: unexpected drop count after dropping iterator"
            );

            drop(held);
            tracker.assert_all_dropped(n);
        }
    }
}

#[track_caller]
fn check_size_hint(ctx: &str, step: usize, remaining: usize, hint: (usize, Option<usize>)) {
    assert!(
        hint.0 <= remaining,
        "{ctx}: size_hint lower bound {} exceeds remaining {remaining} at step {step}",
        hint.0
    );
    if let Some(upper) = hint.1 {
        assert!(
            remaining <= upper,
            "{ctx}: size_hint upper bound {upper} below remaining {remaining} at step {step}"
        );
        assert!(
            hint.0 <= upper,
            "{ctx}: size_hint inverted ({}, Some({upper})) at step {step}",
            hint.0
        );
    }
}

/// Expression-position contract macro verifying read operations (`R`):
/// cardinality, emptiness, projected elements (with multiplicity), and inherent
/// vs UFCS trait parity.
///
/// # Forms
///
/// 1. Named form with explicit inherent + UFCS trait slots:
///    ```text
///    assert_frost_read!(
///        scope: ContractScope::new("ordered_set", "default"),
///        fixtures: &[("empty", vec![]), ("three", vec![3, 1, 2])],
///        build: |xs| build_set(xs),
///        oracle: |xs| oracle_set(xs),
///        len: |c| c.len(),
///        trait_len: <Set as Len>::len,
///        is_empty: |c| c.is_empty(),
///        trait_is_empty: <Set as Len>::is_empty,
///        observe: |c| c.iter().copied().collect(),
///        normalize: |v| v,
///    );
///    ```
/// 2. Concise 7-argument positional form (uses `len`/`is_empty` for both slots):
///    ```text
///    assert_frost_read!(fixtures, build, oracle, len, is_empty, observe, normalize);
///    ```
#[macro_export]
macro_rules! assert_frost_read {
    (
        scope: $scope:expr,
        fixtures: $fixtures:expr,
        build: $build:expr,
        oracle: $oracle:expr,
        len: $len:expr,
        trait_len: $trait_len:expr,
        is_empty: $is_empty:expr,
        trait_is_empty: $trait_is_empty:expr,
        observe: $observe:expr,
        normalize: $normalize:expr $(,)?
    ) => {{
        let __scope = $scope;
        let __fixtures = $fixtures;
        $crate::contracts::read::run_read_contract(
            &__scope,
            __fixtures,
            $build,
            $oracle,
            $len,
            $trait_len,
            $is_empty,
            $trait_is_empty,
            $observe,
            $normalize,
        );
    }};
    (
        $fixtures:expr,
        $build:expr,
        $oracle:expr,
        $len:expr,
        $is_empty:expr,
        $observe:expr,
        $normalize:expr $(,)?
    ) => {{
        let __scope = $crate::contracts::ContractScope::new("read", "default");
        let __fixtures = $fixtures;
        let __len_i = $len;
        let __len_t = $len;
        let __emp_i = $is_empty;
        let __emp_t = $is_empty;
        $crate::contracts::read::run_read_contract(
            &__scope, __fixtures, $build, $oracle, __len_i, __len_t, __emp_i, __emp_t, $observe,
            $normalize,
        );
    }};
}

/// Expression-position contract macro verifying iterator laws (`I`) with
/// compile-time trait bounds per declared flag arm (never runtime skips).
///
/// # Supported Flag Arms
///
/// - `flags: [forward]` — forward `next`, `size_hint`, `fold`, exhaustion
/// - `flags: [unordered]` — unordered multiset `next`, `size_hint`, `fold`, exhaustion
/// - `flags: [back]` — forward + `DoubleEndedIterator` schedules + `rfold`
/// - `flags: [exact]` — forward + `ExactSizeIterator`
/// - `flags: [fused]` — forward + `FusedIterator`
/// - `flags: [back, exact]` — forward + `DoubleEndedIterator` + `ExactSizeIterator`
/// - `flags: [back, fused]` — forward + `DoubleEndedIterator` + `FusedIterator`
/// - `flags: [exact, fused]` — forward + `ExactSizeIterator` + `FusedIterator`
/// - `flags: [back, exact, fused]` — all three iterator bounds
/// - `flags: [unordered, exact, fused]` — unordered + `ExactSizeIterator` + `FusedIterator`
/// - `flags: [owned_drop]` — partial-consumption drop conservation at `0/1/n-1/n`
#[macro_export]
macro_rules! assert_frost_iter {
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [forward] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [unordered] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_unordered(&__scope, __step, __model, || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [back] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_double_ended(&__scope, __step, __model, || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [exact] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_exact_size(&__scope, __step, __model.len(), || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [fused] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_fused(&__scope, __step, __model.len(), || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [back, exact] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_double_ended(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_exact_size(&__scope, __step, __model.len(), || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [back, fused] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_double_ended(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_fused(&__scope, __step, __model.len(), || __make());
        $crate::contracts::read::run_iter_fused_double_ended(
            &__scope,
            __step,
            __model.len(),
            || __make(),
        );
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [exact, fused] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_exact_size(&__scope, __step, __model.len(), || __make());
        $crate::contracts::read::run_iter_fused(&__scope, __step, __model.len(), || __make());
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [back, exact, fused] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_forward(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_double_ended(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_exact_size(&__scope, __step, __model.len(), || __make());
        $crate::contracts::read::run_iter_fused(&__scope, __step, __model.len(), || __make());
        $crate::contracts::read::run_iter_fused_double_ended(
            &__scope,
            __step,
            __model.len(),
            || __make(),
        );
    }};
    (
        scope: $scope:expr,
        step: $step:expr,
        model: $model:expr,
        make_iter: $make_iter:expr,
        flags: [unordered, exact, fused] $(,)?
    ) => {{
        let __scope = $scope;
        let __step = $step;
        let __model = $model;
        let mut __make = $make_iter;
        $crate::contracts::read::run_iter_unordered(&__scope, __step, __model, || __make());
        $crate::contracts::read::run_iter_exact_size(&__scope, __step, __model.len(), || __make());
        $crate::contracts::read::run_iter_fused(&__scope, __step, __model.len(), || __make());
    }};
    (
        scope: $scope:expr,
        sizes: $sizes:expr,
        make_owned_iter: $make_owned:expr,
        flags: [owned_drop] $(,)?
    ) => {{
        let __scope = $scope;
        let __sizes = $sizes;
        $crate::contracts::read::run_iter_owned_partial_drop(&__scope, __sizes, $make_owned);
    }};
}
