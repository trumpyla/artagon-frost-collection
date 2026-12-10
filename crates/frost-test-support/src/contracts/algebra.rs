//! Set/bag/map algebra (`A`), representative retention (`T`), and bimap (`J`)
//! conformance runners and macros.

use std::collections::BTreeSet;
use std::fmt::Debug;

use crate::contracts::{ContractScope, subset_pairs_of_universe};
use crate::workload::SetOracle;

/// Canonical named set pairs covering empty/singleton/identical/disjoint/
/// partial/subset/superset/skewed shapes (including `N = 17`).
pub fn canonical_set_pairs() -> Vec<(&'static str, Vec<u64>, Vec<u64>)> {
    let skew_large: Vec<u64> = (0_u64..17).map(|i| i * 3).collect();
    vec![
        ("empty_empty", vec![], vec![]),
        ("empty_singleton", vec![], vec![7]),
        ("singleton_empty", vec![7], vec![]),
        ("identical_triple", vec![1, 5, 9], vec![1, 5, 9]),
        ("disjoint_small", vec![1, 3, 5], vec![2, 4, 6]),
        ("partial_overlap", vec![1, 2, 3, 4], vec![3, 4, 5, 6]),
        ("strict_subset", vec![2, 4], vec![1, 2, 3, 4, 5]),
        ("strict_superset", vec![1, 2, 3, 4, 5], vec![2, 4]),
        ("skew_1_vs_17", vec![12], skew_large.clone()),
        ("skew_17_vs_1", skew_large, vec![12]),
        ("with_duplicates", vec![4, 1, 4, 2, 1], vec![2, 5, 2, 4]),
    ]
}

/// Capabilities supplied by a set family for full Boolean set-algebra
/// verification against [`SetOracle`].
#[allow(clippy::struct_field_names)]
pub struct SetAlgebraOps<
    Build,
    Proj,
    Union,
    Inter,
    Diff,
    SymDiff,
    UCount,
    ICount,
    DCount,
    SDCount,
    Sub,
    Sup,
    Disj,
> {
    /// Construct a set from a slice of plain `u64` keys.
    pub build: Build,
    /// Project a set to a sorted `Vec<u64>` of its members (callers for ordered
    /// sets MUST NOT sort inside `project`, so ordering bugs surface).
    pub project: Proj,
    /// Materialized union `A ∪ B`.
    pub union: Union,
    /// Materialized intersection `A ∩ B`.
    pub intersection: Inter,
    /// Materialized difference `A \ B`.
    pub difference: Diff,
    /// Materialized symmetric difference `A △ B`.
    pub symmetric_difference: SymDiff,
    /// Count-only union `|A ∪ B|`.
    pub union_count: UCount,
    /// Count-only intersection `|A ∩ B|`.
    pub intersection_count: ICount,
    /// Count-only difference `|A \ B|`.
    pub difference_count: DCount,
    /// Count-only symmetric difference `|A △ B|`.
    pub symmetric_difference_count: SDCount,
    /// Subset predicate `A ⊆ B`.
    pub is_subset: Sub,
    /// Superset predicate `A ⊇ B`.
    pub is_superset: Sup,
    /// Disjointness predicate `A ∩ B = ∅`.
    pub is_disjoint: Disj,
}

impl<B, P, U, I, D, SD, UC, IC, DC, SDC, Sub, Sup, Disj> Debug
    for SetAlgebraOps<B, P, U, I, D, SD, UC, IC, DC, SDC, Sub, Sup, Disj>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetAlgebraOps").finish_non_exhaustive()
    }
}

/// Verify Boolean set-algebra laws against [`SetOracle`] across both
/// canonical pairs (`empty`, `singleton`, `skew 1 vs 17`, duplicates), all
/// `2^u * 2^u` ordered subset pairs of `small_universe` (for example
/// `&[0, 1, 2, 3]`), and representative triples for associativity of union,
/// intersection, and symmetric difference.
///
/// Checks materialized results, count-only operations, predicates, commutativity
/// and associativity of union/intersection/symmetric difference, and
/// inclusion-exclusion `|A ∪ B| + |A ∩ B| == |A| + |B|`.
///
/// # Panics
///
/// Panics with full `(family, profile, n, step, dir)` context on any law failure.
#[allow(clippy::type_complexity)]
#[track_caller]
pub fn run_set_laws<
    S,
    Build,
    Proj,
    Union,
    Inter,
    Diff,
    SymDiff,
    UCount,
    ICount,
    DCount,
    SDCount,
    Sub,
    Sup,
    Disj,
>(
    scope: &ContractScope,
    small_universe: &[u64],
    mut ops: SetAlgebraOps<
        Build,
        Proj,
        Union,
        Inter,
        Diff,
        SymDiff,
        UCount,
        ICount,
        DCount,
        SDCount,
        Sub,
        Sup,
        Disj,
    >,
) where
    Build: FnMut(&[u64]) -> S,
    Proj: FnMut(&S) -> Vec<u64>,
    Union: FnMut(&S, &S) -> S,
    Inter: FnMut(&S, &S) -> S,
    Diff: FnMut(&S, &S) -> S,
    SymDiff: FnMut(&S, &S) -> S,
    UCount: FnMut(&S, &S) -> usize,
    ICount: FnMut(&S, &S) -> usize,
    DCount: FnMut(&S, &S) -> usize,
    SDCount: FnMut(&S, &S) -> usize,
    Sub: FnMut(&S, &S) -> bool,
    Sup: FnMut(&S, &S) -> bool,
    Disj: FnMut(&S, &S) -> bool,
{
    for (name, left, right) in canonical_set_pairs() {
        check_set_law_pair(scope, name, &left, &right, &mut ops);
    }

    for (idx, (left, right)) in subset_pairs_of_universe(small_universe)
        .into_iter()
        .enumerate()
    {
        check_set_law_pair(scope, &format!("exhaustive_{idx}"), &left, &right, &mut ops);
    }

    // Representative triple associativity for union, intersection, and symmetric difference.
    let triples: [(&[u64], &[u64], &[u64]); 4] = [
        (&[], &[1], &[1, 2]),
        (&[0, 1], &[1, 2], &[2, 3]),
        (&[0, 2, 4], &[1, 2, 3], &[0, 3, 5]),
        (&[1, 2, 3], &[1, 2, 3], &[2, 4]),
    ];
    for (idx, (a_in, b_in, c_in)) in triples.into_iter().enumerate() {
        let a = (ops.build)(a_in);
        let b = (ops.build)(b_in);
        let c = (ops.build)(c_in);
        let ctx = scope.label(idx, "associativity", "triple");

        let u_ab = (ops.union)(&a, &b);
        let u_ab_c = (ops.union)(&u_ab, &c);
        let u_bc = (ops.union)(&b, &c);
        let u_a_bc = (ops.union)(&a, &u_bc);
        assert_eq!(
            (ops.project)(&u_ab_c),
            (ops.project)(&u_a_bc),
            "{ctx}: union associativity violated"
        );

        let i_ab = (ops.intersection)(&a, &b);
        let i_ab_c = (ops.intersection)(&i_ab, &c);
        let i_bc = (ops.intersection)(&b, &c);
        let i_a_bc = (ops.intersection)(&a, &i_bc);
        assert_eq!(
            (ops.project)(&i_ab_c),
            (ops.project)(&i_a_bc),
            "{ctx}: intersection associativity violated"
        );

        let sd_ab = (ops.symmetric_difference)(&a, &b);
        let sd_ab_c = (ops.symmetric_difference)(&sd_ab, &c);
        let sd_bc = (ops.symmetric_difference)(&b, &c);
        let sd_a_bc = (ops.symmetric_difference)(&a, &sd_bc);
        assert_eq!(
            (ops.project)(&sd_ab_c),
            (ops.project)(&sd_a_bc),
            "{ctx}: symmetric_difference associativity violated"
        );
    }
}

#[allow(clippy::type_complexity)]
#[track_caller]
fn check_set_law_pair<
    S,
    Build,
    Proj,
    Union,
    Inter,
    Diff,
    SymDiff,
    UCount,
    ICount,
    DCount,
    SDCount,
    Sub,
    Sup,
    Disj,
>(
    scope: &ContractScope,
    label: &str,
    left_in: &[u64],
    right_in: &[u64],
    ops: &mut SetAlgebraOps<
        Build,
        Proj,
        Union,
        Inter,
        Diff,
        SymDiff,
        UCount,
        ICount,
        DCount,
        SDCount,
        Sub,
        Sup,
        Disj,
    >,
) where
    Build: FnMut(&[u64]) -> S,
    Proj: FnMut(&S) -> Vec<u64>,
    Union: FnMut(&S, &S) -> S,
    Inter: FnMut(&S, &S) -> S,
    Diff: FnMut(&S, &S) -> S,
    SymDiff: FnMut(&S, &S) -> S,
    UCount: FnMut(&S, &S) -> usize,
    ICount: FnMut(&S, &S) -> usize,
    DCount: FnMut(&S, &S) -> usize,
    SDCount: FnMut(&S, &S) -> usize,
    Sub: FnMut(&S, &S) -> bool,
    Sup: FnMut(&S, &S) -> bool,
    Disj: FnMut(&S, &S) -> bool,
{
    let oracle = SetOracle::from_slices(left_in, right_in);
    let n = oracle.union.len();
    let ctx = scope.label(n, label, "set_laws");

    let left = (ops.build)(left_in);
    let right = (ops.build)(right_in);

    assert_eq!(
        (ops.project)(&left),
        oracle.left,
        "{ctx}: left build mismatch"
    );
    assert_eq!(
        (ops.project)(&right),
        oracle.right,
        "{ctx}: right build mismatch"
    );

    let u_lr = (ops.union)(&left, &right);
    let u_rl = (ops.union)(&right, &left);
    assert_eq!(
        (ops.project)(&u_lr),
        oracle.union,
        "{ctx}: union(L,R) mismatch"
    );
    assert_eq!(
        (ops.project)(&u_rl),
        oracle.union,
        "{ctx}: union commutativity violated"
    );

    let i_lr = (ops.intersection)(&left, &right);
    let i_rl = (ops.intersection)(&right, &left);
    assert_eq!(
        (ops.project)(&i_lr),
        oracle.intersection,
        "{ctx}: intersection(L,R) mismatch"
    );
    assert_eq!(
        (ops.project)(&i_rl),
        oracle.intersection,
        "{ctx}: intersection commutativity violated"
    );

    let d_lr = (ops.difference)(&left, &right);
    assert_eq!(
        (ops.project)(&d_lr),
        oracle.difference,
        "{ctx}: difference(L,R) mismatch"
    );

    let sd_lr = (ops.symmetric_difference)(&left, &right);
    let sd_rl = (ops.symmetric_difference)(&right, &left);
    assert_eq!(
        (ops.project)(&sd_lr),
        oracle.symmetric_difference,
        "{ctx}: symmetric_difference(L,R) mismatch"
    );
    assert_eq!(
        (ops.project)(&sd_rl),
        oracle.symmetric_difference,
        "{ctx}: symmetric_difference commutativity violated"
    );

    let uc = (ops.union_count)(&left, &right);
    let ic = (ops.intersection_count)(&left, &right);
    let dc = (ops.difference_count)(&left, &right);
    let sdc = (ops.symmetric_difference_count)(&left, &right);
    let subset_ok = (ops.is_subset)(&left, &right);
    let superset_ok = (ops.is_superset)(&left, &right);
    let disjoint_ok = (ops.is_disjoint)(&left, &right);
    check_set_counts_and_preds(
        &ctx,
        &oracle,
        (uc, ic, dc, sdc),
        (subset_ok, superset_ok, disjoint_ok),
    );
}

#[track_caller]
fn check_set_counts_and_preds(
    ctx: &str,
    oracle: &SetOracle<u64>,
    (uc, ic, dc, sdc): (usize, usize, usize, usize),
    (subset_ok, superset_ok, disjoint_ok): (bool, bool, bool),
) {
    assert_eq!(uc, oracle.union.len(), "{ctx}: union_count mismatch");
    assert_eq!(
        ic,
        oracle.intersection.len(),
        "{ctx}: intersection_count mismatch"
    );
    assert_eq!(
        dc,
        oracle.difference.len(),
        "{ctx}: difference_count mismatch"
    );
    assert_eq!(
        sdc,
        oracle.symmetric_difference.len(),
        "{ctx}: symmetric_difference_count mismatch"
    );
    assert_eq!(
        uc + ic,
        oracle.left.len() + oracle.right.len(),
        "{ctx}: inclusion-exclusion violated"
    );
    assert_eq!(subset_ok, oracle.is_subset, "{ctx}: is_subset mismatch");
    assert_eq!(
        superset_ok, oracle.is_superset,
        "{ctx}: is_superset mismatch"
    );
    assert_eq!(
        disjoint_ok, oracle.is_disjoint,
        "{ctx}: is_disjoint mismatch"
    );
    assert_eq!(
        disjoint_ok,
        ic == 0,
        "{ctx}: is_disjoint disagrees with intersection_count == 0"
    );
    assert_eq!(
        subset_ok,
        dc == 0,
        "{ctx}: is_subset disagrees with difference_count == 0"
    );
}

/// General binary algebra conformance runner for sets, bags, multimaps, maps,
/// intervals, and regions (`A`).
///
/// Evaluates `apply` against an independent `model_op` over every case,
/// additionally verifying commutativity `(right, left)` when `commutative` is `true`.
///
/// # Panics
///
/// Panics if any projected result differs from `model_op` or violates
/// commutativity when declared commutative.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_binary_algebra<In, C, Out, BuildL, BuildR, Apply, Proj, ModelOp>(
    scope: &ContractScope,
    op_name: &str,
    cases: &[(&str, In, In)],
    commutative: bool,
    mut build_left: BuildL,
    mut build_right: BuildR,
    mut apply: Apply,
    mut project: Proj,
    mut model_op: ModelOp,
) where
    Out: PartialEq + Debug,
    BuildL: FnMut(&In) -> C,
    BuildR: FnMut(&In) -> C,
    Apply: FnMut(&C, &C) -> C,
    Proj: FnMut(&C) -> Out,
    ModelOp: FnMut(&In, &In) -> Out,
{
    for (idx, (case_name, left_in, right_in)) in cases.iter().enumerate() {
        let ctx = scope.label(idx, &format!("{op_name}:{case_name}"), "lr");
        let left = build_left(left_in);
        let right = build_right(right_in);
        let expected = model_op(left_in, right_in);
        let actual = project(&apply(&left, &right));
        assert_eq!(
            actual, expected,
            "{ctx}: binary algebra result differs from model"
        );

        if commutative {
            let ctx_rev = scope.label(idx, &format!("{op_name}:{case_name}"), "rl");
            let actual_rev = project(&apply(&right, &left));
            let expected_rev = model_op(right_in, left_in);
            assert_eq!(
                actual_rev, expected_rev,
                "{ctx_rev}: swapped-operand result differs from model"
            );
            assert_eq!(
                actual_rev, actual,
                "{ctx_rev}: commutative operation produced asymmetric logical output"
            );
        }
    }
}

/// Representative-retention conformance runner (`T` — `[SET-REP]`,
/// first-key/last-value, duplicate retention).
///
/// Compares projected `(equivalence_class, provenance_tag)` identities across
/// construction duplicates, binary collisions, and swapped operand orders
/// against independent expected tag sequences (never collapsing away tags via a
/// plain `BTreeSet`!).
///
/// # Panics
///
/// Panics if any retained representative tag disagrees with `expected_tags` or
/// if duplicate classes appear in the projected output when `unique_classes` is `true`.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_representatives<In, C, K, Tag, Build, Op, Proj, Exp>(
    scope: &ContractScope,
    step: &str,
    cases: &[(&str, In)],
    unique_classes: bool,
    mut build_and_op: Build,
    mut project_tags: Proj,
    mut expected_tags: Exp,
    mut probe_check: Op,
) where
    K: Ord + Debug,
    Tag: PartialEq + Debug,
    Build: FnMut(&In) -> C,
    Proj: FnMut(&C) -> Vec<(K, Tag)>,
    Exp: FnMut(&In) -> Vec<(K, Tag)>,
    Op: FnMut(&C, &K) -> Option<Tag>,
{
    for (case_name, input) in cases {
        let expected = expected_tags(input);
        let ctx = scope.label(expected.len(), step, case_name);
        let built = build_and_op(input);
        let actual = project_tags(&built);
        assert_eq!(
            actual, expected,
            "{ctx}: retained representative tags differ from contract"
        );
        if unique_classes {
            let classes: BTreeSet<&K> = actual.iter().map(|(k, _)| k).collect();
            assert_eq!(
                classes.len(),
                actual.len(),
                "{ctx}: duplicate equivalence classes retained"
            );
        }
        for (class, want_tag) in &expected {
            let got_tag = probe_check(&built, class);
            assert_eq!(
                got_tag.as_ref(),
                Some(want_tag),
                "{ctx}: lookup representative tag mismatch for class {class:?}"
            );
        }
    }
}

/// Expression-position contract macro verifying complete Boolean set algebra
/// (`A`) over canonical pairs and exhaustive small-universe subset pairs.
#[macro_export]
macro_rules! assert_frost_set_laws {
    (
        scope: $scope:expr,
        universe: $universe:expr,
        build: $build:expr,
        project: $project:expr,
        union: $union:expr,
        intersection: $intersection:expr,
        difference: $difference:expr,
        symmetric_difference: $sym_diff:expr,
        union_count: $u_count:expr,
        intersection_count: $i_count:expr,
        difference_count: $d_count:expr,
        symmetric_difference_count: $sd_count:expr,
        is_subset: $is_sub:expr,
        is_superset: $is_sup:expr,
        is_disjoint: $is_disj:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::algebra::run_set_laws(
            &__scope,
            $universe,
            $crate::contracts::algebra::SetAlgebraOps {
                build: $build,
                project: $project,
                union: $union,
                intersection: $intersection,
                difference: $difference,
                symmetric_difference: $sym_diff,
                union_count: $u_count,
                intersection_count: $i_count,
                difference_count: $d_count,
                symmetric_difference_count: $sd_count,
                is_subset: $is_sub,
                is_superset: $is_sup,
                is_disjoint: $is_disj,
            },
        );
    }};
}

/// Expression-position contract macro verifying a general binary algebra
/// operation (`A`) against an independent model.
#[macro_export]
macro_rules! assert_frost_algebra {
    (
        scope: $scope:expr,
        op: $op:expr,
        cases: $cases:expr,
        commutative: $comm:expr,
        build_left: $build_l:expr,
        build_right: $build_r:expr,
        apply: $apply:expr,
        project: $proj:expr,
        model_op: $model:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::algebra::run_binary_algebra(
            &__scope, $op, $cases, $comm, $build_l, $build_r, $apply, $proj, $model,
        );
    }};
}

/// Expression-position contract macro verifying representative retention (`T`,
/// `[SET-REP]`, first-key/last-value) via tagged equivalence-class keys.
#[macro_export]
macro_rules! assert_frost_rep {
    (
        scope: $scope:expr,
        step: $step:expr,
        cases: $cases:expr,
        unique_classes: $unique:expr,
        build: $build:expr,
        project_tags: $proj:expr,
        expected_tags: $exp:expr,
        probe: $probe:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::algebra::run_representatives(
            &__scope, $step, $cases, $unique, $build, $proj, $exp, $probe,
        );
    }};
}

/// Alias for [`assert_frost_rep!`] matching the `assert_frost_representatives!`
/// design spelling.
#[macro_export]
macro_rules! assert_frost_representatives {
    ($($tt:tt)*) => {
        $crate::assert_frost_rep!($($tt)*)
    };
}
