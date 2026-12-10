//! Value trait (`V`) conformance runners and macros (`Eq`, `Hash`, `Ord`,
//! `PartialOrd`, `Clone`, and `Debug`).

use std::cmp::Ordering;
use std::fmt::Debug;
use std::hash::Hash;

use crate::contracts::{ContractScope, deterministic_hash};

/// Verify `PartialEq`/`Eq` reflexivity, symmetry, transitivity, and inequality
/// consistency across two equal values built via independent histories and one
/// distinct value.
///
/// # Panics
///
/// Panics if any equality axiom fails.
#[track_caller]
pub fn run_eq_laws<T: Eq + Debug>(
    scope: &ContractScope,
    a: &T,
    equal_other_layout: &T,
    different: &T,
) {
    let ctx = scope.label(3, "value_eq", "eq");
    assert!(PartialEq::eq(a, a), "{ctx}: reflexivity violated for a");
    assert!(
        PartialEq::eq(equal_other_layout, equal_other_layout),
        "{ctx}: reflexivity violated for equal_other_layout"
    );
    assert!(
        PartialEq::eq(different, different),
        "{ctx}: reflexivity violated for different"
    );

    assert_eq!(
        a, equal_other_layout,
        "{ctx}: a must equal equal_other_layout"
    );
    assert_eq!(
        equal_other_layout, a,
        "{ctx}: symmetry violated (equal_other_layout != a)"
    );
    assert!(
        !(a != equal_other_layout),
        "{ctx}: ne disagrees with eq for equal pair"
    );

    assert_ne!(a, different, "{ctx}: a must differ from different");
    assert_ne!(different, a, "{ctx}: symmetry violated (different == a)");
    assert_ne!(
        equal_other_layout, different,
        "{ctx}: transitivity violated (equal_other_layout == different)"
    );
    assert_ne!(
        different, equal_other_layout,
        "{ctx}: transitivity/symmetry violated"
    );
}

/// Verify that two logically equal values produce identical hashes across
/// multiple fresh deterministic hash seeds.
///
/// # Panics
///
/// Panics if `a != equal_other_layout` or any deterministic seed produces
/// different hash digests.
#[track_caller]
pub fn run_hash_law<T: Eq + Hash + Debug>(scope: &ContractScope, a: &T, equal_other_layout: &T) {
    let ctx = scope.label(2, "value_hash", "hash");
    assert_eq!(
        a, equal_other_layout,
        "{ctx}: hash law requires logically equal inputs"
    );
    for seed in [0_u64, 0x9e37_79b9_7f4a_7c15, 0x517c_c1b7_2722_0a95] {
        let ha = deterministic_hash(a, seed);
        let hb = deterministic_hash(equal_other_layout, seed);
        assert_eq!(
            ha, hb,
            "{ctx}: equal logical values hashed differently under seed {seed:#x}"
        );
    }
}

/// Verify total [`Ord`] and [`PartialOrd`] laws over a strictly ascending slice
/// of distinct values and an equal pair built via independent layouts.
///
/// # Panics
///
/// Panics if `cmp` and `partial_cmp` disagree, antisymmetry/transitivity fail,
/// or the ascending order is violated.
#[track_caller]
pub fn run_ord_laws<T: Ord + Debug>(
    scope: &ContractScope,
    strictly_ascending: &[T],
    equal_pair: (&T, &T),
) {
    let n = strictly_ascending.len();
    let ctx = scope.label(n, "value_ord", "ord");

    assert_eq!(
        equal_pair.0.cmp(equal_pair.1),
        Ordering::Equal,
        "{ctx}: equal pair must compare Equal"
    );
    assert_eq!(
        equal_pair.1.cmp(equal_pair.0),
        Ordering::Equal,
        "{ctx}: equal pair reverse must compare Equal"
    );
    assert_eq!(
        equal_pair.0.partial_cmp(equal_pair.1),
        Some(Ordering::Equal),
        "{ctx}: partial_cmp must agree with cmp on equal pair"
    );

    for (i, x) in strictly_ascending.iter().enumerate() {
        assert_eq!(x.cmp(x), Ordering::Equal, "{ctx}: irreflexive cmp at {i}");
        assert_eq!(
            x.partial_cmp(x),
            Some(Ordering::Equal),
            "{ctx}: partial_cmp reflexivity failed at {i}"
        );
        for (j, y) in strictly_ascending.iter().enumerate() {
            let expected = i.cmp(&j);
            assert_eq!(
                x.cmp(y),
                expected,
                "{ctx}: cmp mismatch for pair ({i}, {j})"
            );
            assert_eq!(
                x.partial_cmp(y),
                Some(expected),
                "{ctx}: partial_cmp disagrees with cmp for pair ({i}, {j})"
            );
            assert_eq!(
                y.cmp(x),
                expected.reverse(),
                "{ctx}: antisymmetry violated for pair ({i}, {j})"
            );
        }
    }
}

/// Verify [`PartialOrd`] laws including documented incomparable pairs.
///
/// # Panics
///
/// Panics if comparable pairs violate partial-order axioms or incomparable pairs
/// fail to return `None` in both directions.
#[track_caller]
pub fn run_partial_ord_laws<T: PartialOrd + Debug>(
    scope: &ContractScope,
    strictly_ascending: &[T],
    equal_pair: (&T, &T),
    incomparable: &[(&T, &T)],
) {
    let ctx = scope.label(strictly_ascending.len(), "value_partial_ord", "partial_ord");
    assert_eq!(
        equal_pair.0.partial_cmp(equal_pair.1),
        Some(Ordering::Equal),
        "{ctx}: equal pair must return Some(Equal)"
    );
    for (i, x) in strictly_ascending.iter().enumerate() {
        for (j, y) in strictly_ascending.iter().enumerate() {
            let expected = Some(i.cmp(&j));
            assert_eq!(
                x.partial_cmp(y),
                expected,
                "{ctx}: partial_cmp mismatch for ({i}, {j})"
            );
        }
    }
    for (idx, &(left, right)) in incomparable.iter().enumerate() {
        assert_eq!(
            left.partial_cmp(right),
            None,
            "{ctx}: incomparable pair {idx} must return None"
        );
        assert_eq!(
            right.partial_cmp(left),
            None,
            "{ctx}: incomparable pair {idx} reverse must return None"
        );
    }
}

/// Verify [`Clone`] fidelity and (when `mutate_clone` is provided) independence
/// of the original value after mutating the clone.
///
/// # Panics
///
/// Panics if the clone observes differently from the original, or if mutating
/// the clone alters the original's observation.
#[track_caller]
pub fn run_clone_law<T, Obs, O, M>(
    scope: &ContractScope,
    original: &T,
    mut observe: Obs,
    mut mutate_clone: Option<M>,
) where
    T: Clone + Debug,
    Obs: FnMut(&T) -> O,
    O: PartialEq + Debug,
    M: FnMut(&mut T),
{
    let ctx = scope.label(1, "value_clone", "clone");
    let before = observe(original);
    let mut cloned = original.clone();
    assert_eq!(
        observe(&cloned),
        before,
        "{ctx}: cloned observation differs from original"
    );
    if let Some(ref mut mutate) = mutate_clone {
        mutate(&mut cloned);
        assert_eq!(
            observe(original),
            before,
            "{ctx}: mutating clone unexpectedly altered original"
        );
    }
}

/// Verify [`Debug`] formatting on optional empty and nonempty values using an
/// independent caller-supplied structured predicate.
///
/// # Panics
///
/// Panics if either compact (`{:?}`) or alternate (`{:#?}`) output is empty or
/// fails `check_debug`.
#[track_caller]
pub fn run_debug_law<T: Debug, F>(
    scope: &ContractScope,
    empty: Option<&T>,
    nonempty: &T,
    mut check_debug: F,
) where
    F: FnMut(bool, &str, &str),
{
    let ctx = scope.label(1, "value_debug", "debug");
    if let Some(e) = empty {
        let compact = format!("{e:?}");
        let pretty = format!("{e:#?}");
        assert!(!compact.is_empty(), "{ctx}: empty Debug output is blank");
        assert!(
            !pretty.is_empty(),
            "{ctx}: empty alternate Debug output is blank"
        );
        check_debug(true, &compact, &pretty);
    }
    let compact = format!("{nonempty:?}");
    let pretty = format!("{nonempty:#?}");
    assert!(!compact.is_empty(), "{ctx}: nonempty Debug output is blank");
    assert!(
        !pretty.is_empty(),
        "{ctx}: nonempty alternate Debug output is blank"
    );
    check_debug(false, &compact, &pretty);
}

/// Expression-position contract macro verifying value traits (`V`) with
/// compile-time trait bounds per selected flag arm.
///
/// # Supported Arms
///
/// - `flags: [eq]`
/// - `flags: [eq, hash]`
/// - `flags: [eq, hash, ord]`
/// - `flags: [eq, ord]`
/// - `flags: [partial_ord]`
/// - `flags: [clone]`
/// - `flags: [debug]`
#[macro_export]
macro_rules! assert_frost_value {
    (
        scope: $scope:expr,
        a: $a:expr,
        equal: $eq:expr,
        different: $diff:expr,
        flags: [eq] $(,)?
    ) => {{
        let __scope = $scope;
        let __a = $a;
        let __eq = $eq;
        let __diff = $diff;
        $crate::contracts::value::run_eq_laws(&__scope, __a, __eq, __diff);
    }};
    (
        scope: $scope:expr,
        a: $a:expr,
        equal: $eq:expr,
        different: $diff:expr,
        flags: [eq, hash] $(,)?
    ) => {{
        let __scope = $scope;
        let __a = $a;
        let __eq = $eq;
        let __diff = $diff;
        $crate::contracts::value::run_eq_laws(&__scope, __a, __eq, __diff);
        $crate::contracts::value::run_hash_law(&__scope, __a, __eq);
    }};
    (
        scope: $scope:expr,
        a: $a:expr,
        equal: $eq:expr,
        different: $diff:expr,
        ascending: $asc:expr,
        flags: [eq, hash, ord] $(,)?
    ) => {{
        let __scope = $scope;
        let __a = $a;
        let __eq = $eq;
        let __diff = $diff;
        let __asc = $asc;
        $crate::contracts::value::run_eq_laws(&__scope, __a, __eq, __diff);
        $crate::contracts::value::run_hash_law(&__scope, __a, __eq);
        $crate::contracts::value::run_ord_laws(&__scope, __asc, (__a, __eq));
    }};
    (
        scope: $scope:expr,
        a: $a:expr,
        equal: $eq:expr,
        different: $diff:expr,
        ascending: $asc:expr,
        flags: [eq, ord] $(,)?
    ) => {{
        let __scope = $scope;
        let __a = $a;
        let __eq = $eq;
        let __diff = $diff;
        let __asc = $asc;
        $crate::contracts::value::run_eq_laws(&__scope, __a, __eq, __diff);
        $crate::contracts::value::run_ord_laws(&__scope, __asc, (__a, __eq));
    }};
    (
        scope: $scope:expr,
        equal_pair: ($e0:expr, $e1:expr),
        ascending: $asc:expr,
        incomparable: $incomp:expr,
        flags: [partial_ord] $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::value::run_partial_ord_laws(&__scope, $asc, ($e0, $e1), $incomp);
    }};
    (
        scope: $scope:expr,
        original: $orig:expr,
        observe: $obs:expr,
        mutate_clone: $mut_opt:expr,
        flags: [clone] $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::value::run_clone_law(&__scope, $orig, $obs, $mut_opt);
    }};
    (
        scope: $scope:expr,
        empty: $empty:expr,
        nonempty: $nonempty:expr,
        check_debug: $check:expr,
        flags: [debug] $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::value::run_debug_law(&__scope, $empty, $nonempty, $check);
    }};
}
