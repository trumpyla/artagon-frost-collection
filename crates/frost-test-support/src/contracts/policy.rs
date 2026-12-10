//! Adaptive policy builder conformance runners and macros (`ADR-0034`).
//!
//! Verifies:
//! - `[PLAN-PURE]` and `[PLAN-COMMIT]` via [`run_policy_plan_matches_build`]
//!   and [`crate::assert_policy_plan_matches_build!`],
//! - Crossover thresholds `t - 1, t, t + 1`, budget cutoffs `c - 1, c, c + 1`,
//!   goal axes, tie-break ordering, and active winner coverage via
//!   [`run_policy_crossovers`] and [`crate::assert_policy_crossovers!`],
//! - Move-only (`!Clone`) lossless rejection recovery and single-arm unwind
//!   safety via [`run_policy_rejected_recovery`] and
//!   [`crate::assert_policy_rejected_recovery!`], and
//! - Invalid `TargetFpr` rejection (`0.0, -0.0, -0.1, 1.0, 1.1, NaN, ±∞`) via
//!   [`assert_invalid_fpr_targets_rejected`].

use std::collections::BTreeSet;
use std::fmt::Debug;

use crate::contracts::ownership::{run_rejected_recovery, run_unwind_safety};
use crate::contracts::{ContractScope, threshold_neighbors};
use crate::trackers::{DropTracker, Operation, PanicProbe};

/// Invalid floating-point false-positive-rate targets that every `TargetFpr`
/// parser/constructor must reject (`ADR-0034` §2, `TargetFpr` validation).
pub const INVALID_FPR_TARGETS: [f64; 8] = [
    0.0,
    -0.0,
    -0.1,
    1.0,
    1.1,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
];

/// Frost-agnostic structured projection of a planner receipt for conformance
/// comparison across backends, strategies, budgets, and fallback reasons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyDecision<B, S> {
    /// Winning backend identifier.
    pub selected_backend: B,
    /// Winning internal strategy/representation identifier.
    pub selected_strategy: S,
    /// Eligible candidates in deterministic score + tie-break order.
    pub eligible_candidates: Vec<B>,
    /// Ineligible candidates paired with their stable rejection reason code.
    pub rejected_candidates: Vec<(B, String)>,
    /// Modeled retained bytes for the selected plan.
    pub estimated_retained_bytes: u64,
    /// Modeled peak staging bytes for the selected plan.
    pub estimated_staging_bytes: u64,
    /// Optional fallback reason when a preferred strategy downgraded.
    pub fallback_reason: Option<String>,
}

/// Frost-agnostic observation of the actual built collection's storage
/// discriminant (for example `repr()`, `strategy()`, `lookup_strategy()`, or
/// `is_inline()`), never synthesized by returning the saved plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedLayout<B, S> {
    /// Actual backend observed on the constructed value.
    pub backend: B,
    /// Actual storage strategy observed on the constructed value.
    pub strategy: S,
    /// Optional observed heap/retained bytes (checked when promised).
    pub observed_bytes: Option<u64>,
    /// Actual runtime fallback reason, if any.
    pub fallback_reason: Option<String>,
}

/// Assert that every value in [`INVALID_FPR_TARGETS`] (`0.0, -0.0, -0.1, 1.0,
/// 1.1, NaN, +∞, -∞`) is rejected by `validate_fpr`.
///
/// # Panics
///
/// Panics if any invalid target is accepted (`Ok`).
#[track_caller]
pub fn assert_invalid_fpr_targets_rejected<OkVal, ErrVal, F>(
    scope: &ContractScope,
    mut validate_fpr: F,
) where
    OkVal: Debug,
    F: FnMut(f64) -> Result<OkVal, ErrVal>,
{
    for (idx, &raw) in INVALID_FPR_TARGETS.iter().enumerate() {
        let ctx = scope.label(idx, "invalid_fpr", &format!("{raw:?}"));
        if let Ok(accepted) = validate_fpr(raw) {
            panic!("{ctx}: invalid TargetFpr {raw:?} was unexpectedly accepted as {accepted:?}");
        }
    }
}

/// Verify `[PLAN-PURE]` and `[PLAN-COMMIT]` across cases and canonical
/// permutations:
///
/// 1. Calls `plan_ref` TWICE on the same borrowed input and asserts identical
///    decisions (read-only determinism).
/// 2. Calls `explain_ref` on the borrowed input and verifies non-empty
///    explanation agreement with the receipt.
/// 3. Compares `plan_ref` against an independently authored `expected(&case)`.
/// 4. Calls `build_owned(input)` and verifies `observe_layout(&built)` matches
///    the planned backend, strategy, and fallback reason, then runs
///    `observe_queries(&case, &built)`.
/// 5. Replays every permutation returned by `permutations(&case)`, asserting
///    permutation-invariant planning fields (`selected_backend`,
///    `selected_strategy`, `eligible_candidates`, `rejected_candidates`) and
///    built layout/queries match.
///
/// # Panics
///
/// Panics if planning is non-deterministic, diverges from `expected`, disagrees
/// with the built layout, or drifts across permutations.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_policy_plan_matches_build<
    Case,
    In,
    Built,
    B,
    S,
    Fresh,
    Perms,
    PlanRef,
    ExplainRef,
    BuildOwned,
    ObsLayout,
    ObsQueries,
    Expected,
>(
    scope: &ContractScope,
    cases: &[(&str, Case)],
    mut fresh: Fresh,
    mut permutations: Perms,
    mut plan_ref: PlanRef,
    mut explain_ref: ExplainRef,
    mut build_owned: BuildOwned,
    mut observe_layout: ObsLayout,
    mut observe_queries: ObsQueries,
    mut expected: Expected,
) where
    B: PartialEq + Debug,
    S: PartialEq + Debug,
    Fresh: FnMut(&Case) -> In,
    Perms: FnMut(&Case) -> Vec<(&'static str, In)>,
    PlanRef: FnMut(&Case, &In) -> PolicyDecision<B, S>,
    ExplainRef: FnMut(&Case, &In) -> String,
    BuildOwned: FnMut(&Case, In) -> Built,
    ObsLayout: FnMut(&Built) -> ObservedLayout<B, S>,
    ObsQueries: FnMut(&Case, &Built),
    Expected: FnMut(&Case) -> PolicyDecision<B, S>,
{
    for (idx, (case_name, case)) in cases.iter().enumerate() {
        let ctx = scope.label(idx, "plan_matches_build", case_name);
        let input = fresh(case);

        // Two consecutive borrowed plan calls must be identical (`[PLAN-PURE]`).
        let plan1 = plan_ref(case, &input);
        let plan2 = plan_ref(case, &input);
        assert_eq!(
            plan1, plan2,
            "{ctx}: repeated plan(&input) on same borrowed input was non-deterministic"
        );

        let explanation = explain_ref(case, &input);
        assert!(
            !explanation.trim().is_empty(),
            "{ctx}: explain() must return non-empty human-readable diagnostic"
        );

        let want = expected(case);
        assert_eq!(
            plan1, want,
            "{ctx}: planned decision disagrees with independent expected decision"
        );

        // Build and verify real storage discriminant (`[PLAN-COMMIT]`).
        let built = build_owned(case, input);
        let observed = observe_layout(&built);
        assert_eq!(
            observed.backend, plan1.selected_backend,
            "{ctx}: built backend disagrees with planned backend"
        );
        assert_eq!(
            observed.strategy, plan1.selected_strategy,
            "{ctx}: built strategy disagrees with planned strategy"
        );
        assert_eq!(
            observed.fallback_reason, plan1.fallback_reason,
            "{ctx}: built fallback reason disagrees with planned fallback reason"
        );
        if let Some(obs_bytes) = observed.observed_bytes {
            assert_eq!(
                obs_bytes, plan1.estimated_retained_bytes,
                "{ctx}: observed retained bytes disagree with planned retained bytes"
            );
        }
        observe_queries(case, &built);

        // Replay permutations and verify permutation-invariant planning & built parity.
        for (perm_name, perm_input) in permutations(case) {
            let pctx = scope.label(idx, case_name, &format!("perm:{perm_name}"));
            let perm_plan = plan_ref(case, &perm_input);
            assert_eq!(
                perm_plan.selected_backend, plan1.selected_backend,
                "{pctx}: selected_backend drifted across permutation"
            );
            assert_eq!(
                perm_plan.selected_strategy, plan1.selected_strategy,
                "{pctx}: selected_strategy drifted across permutation"
            );
            assert_eq!(
                perm_plan.eligible_candidates, plan1.eligible_candidates,
                "{pctx}: eligible_candidates drifted across permutation"
            );
            assert_eq!(
                perm_plan.rejected_candidates, plan1.rejected_candidates,
                "{pctx}: rejected_candidates drifted across permutation"
            );
            let perm_built = build_owned(case, perm_input);
            let perm_obs = observe_layout(&perm_built);
            assert_eq!(
                perm_obs.backend, perm_plan.selected_backend,
                "{pctx}: permuted built backend disagrees with plan"
            );
            assert_eq!(
                perm_obs.strategy, perm_plan.selected_strategy,
                "{pctx}: permuted built strategy disagrees with plan"
            );
            if let Some(obs_bytes) = perm_obs.observed_bytes {
                assert_eq!(
                    obs_bytes, perm_plan.estimated_retained_bytes,
                    "{pctx}: permuted observed retained bytes disagree with plan"
                );
            }
            observe_queries(case, &perm_built);
        }
    }
}

/// Verify adaptive policy crossover thresholds (`t - 1, t, t + 1`) across every
/// goal/budget axis against an independent cost/prediction model:
///
/// 1. Sweeps deduplicated checked `threshold_neighbors(thresholds)` x `axes`.
/// 2. Compares actual `plan_ref` (both feasible `Ok(PolicyDecision)` and
///    infeasible `Err(reason)`) against independent `predict(n, axis, &model)`.
/// 3. For every feasible point, runs `build_owned` and asserts `observe_layout`
///    matches both the plan and the independent prediction.
/// 4. Asserts every distinct advertised winner in `required_winners` was
///    actually selected and constructed by an automatic (`is_auto_axis`) axis
///    in at least one sweep witness (no dead candidates or inverted cutoffs!).
///
/// # Panics
///
/// Panics if any point disagrees on feasibility, eligible/rejected candidates,
/// winning tie-break, byte budget, built layout, or if any required winner is
/// never observed on an automatic axis.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_policy_crossovers<
    Axis,
    Case,
    Est,
    Built,
    B,
    S,
    AutoAxis,
    MakeCase,
    Estimate,
    Predict,
    PlanRef,
    BuildOwned,
    ObsLayout,
>(
    scope: &ContractScope,
    thresholds: &[usize],
    axes: &[Axis],
    required_winners: &[S],
    mut is_auto_axis: AutoAxis,
    mut make_case: MakeCase,
    mut estimate_model: Estimate,
    mut predict: Predict,
    mut plan_ref: PlanRef,
    mut build_owned: BuildOwned,
    mut observe_layout: ObsLayout,
) where
    Axis: Debug,
    B: PartialEq + Debug,
    S: Ord + Clone + Debug,
    AutoAxis: FnMut(&Axis) -> bool,
    MakeCase: FnMut(usize, &Axis) -> Case,
    Estimate: FnMut(usize, &Axis) -> Est,
    Predict: FnMut(usize, &Axis, &Est) -> Result<PolicyDecision<B, S>, String>,
    PlanRef: FnMut(&Case) -> Result<PolicyDecision<B, S>, String>,
    BuildOwned: FnMut(Case) -> Result<Built, String>,
    ObsLayout: FnMut(&Built) -> ObservedLayout<B, S>,
{
    let sweep_sizes = threshold_neighbors(thresholds);
    let mut observed_winners: BTreeSet<S> = BTreeSet::new();

    for &n in &sweep_sizes {
        for axis in axes {
            let ctx = scope.label(n, "policy_crossover", &format!("{axis:?}"));
            let case = make_case(n, axis);
            let est = estimate_model(n, axis);
            let expected = predict(n, axis, &est);
            let actual_plan = plan_ref(&case);

            match (expected, actual_plan) {
                (Ok(exp_dec), Ok(act_dec)) => {
                    assert_eq!(
                        act_dec, exp_dec,
                        "{ctx}: planned decision/ledger disagrees with independent crossover model"
                    );
                    let built = build_owned(case).unwrap_or_else(|e| {
                        panic!("{ctx}: feasible plan failed during build_owned: {e}")
                    });
                    let obs = observe_layout(&built);
                    assert_eq!(
                        obs.backend, act_dec.selected_backend,
                        "{ctx}: built backend disagrees with crossover plan"
                    );
                    assert_eq!(
                        obs.strategy, act_dec.selected_strategy,
                        "{ctx}: built strategy disagrees with crossover plan"
                    );
                    if let Some(obs_bytes) = obs.observed_bytes {
                        assert_eq!(
                            obs_bytes, act_dec.estimated_retained_bytes,
                            "{ctx}: observed retained bytes disagree with crossover plan"
                        );
                    }
                    if is_auto_axis(axis) {
                        observed_winners.insert(obs.strategy);
                    }
                }
                (Err(exp_err), Err(act_err)) => {
                    assert_eq!(
                        act_err, exp_err,
                        "{ctx}: infeasible rejection reason disagrees with model"
                    );
                    assert!(
                        build_owned(case).is_err(),
                        "{ctx}: infeasible plan unexpectedly succeeded in build_owned"
                    );
                }
                (Ok(exp_dec), Err(act_err)) => {
                    panic!(
                        "{ctx}: crossover model predicted feasible {exp_dec:?}, but planner rejected with {act_err:?}"
                    );
                }
                (Err(exp_err), Ok(act_dec)) => {
                    panic!(
                        "{ctx}: crossover model predicted rejection {exp_err:?}, but planner selected {act_dec:?}"
                    );
                }
            }
        }
    }

    for winner in required_winners {
        assert!(
            observed_winners.contains(winner),
            "{}: advertised candidate {winner:?} was never selected by an auto axis across crossover sweep (observed auto winners: {observed_winners:?})",
            scope.label(sweep_sizes.len(), "policy_crossover", "winner_coverage")
        );
    }
}

/// Verify lossless move-only (`!Clone`) policy rejection recovery across a list
/// of failure cases PLUS a separate single-arm unwind safety fixture.
///
/// # Panics
///
/// Panics if any rejection loses/drops/reorders tracked owners, returns the
/// wrong error, leaks after retry/disposal, or fails single-arm unwind cleanup.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_policy_rejected_recovery<
    Case,
    In,
    Out,
    Rej,
    ErrKind,
    Id,
    RetryOut,
    RetryErr,
    UState,
    MkIn,
    FailOwned,
    SplitRej,
    ProjIds,
    ExpErr,
    RetryOwned,
    UFresh,
    UAct,
    UCheck,
>(
    scope: &ContractScope,
    cases: &[(&str, Case)],
    mut tracked_input: MkIn,
    mut fail_owned: FailOwned,
    mut split_rejected: SplitRej,
    mut project_ids: ProjIds,
    mut expected_error: ExpErr,
    mut retry_owned: RetryOwned,
    unwind_operation: Operation,
    unwind_triggers: &[usize],
    unwind_fresh: UFresh,
    unwind_act: UAct,
    unwind_check_after: UCheck,
) where
    Out: Debug,
    Id: PartialEq + Debug,
    RetryErr: Debug,
    MkIn: FnMut(&Case, &DropTracker) -> (In, Vec<Id>),
    FailOwned: FnMut(&Case, In) -> Result<Out, Rej>,
    SplitRej: FnMut(Rej) -> (ErrKind, In),
    ProjIds: FnMut(&In) -> Vec<Id>,
    ExpErr: FnMut(&Case, &ErrKind),
    RetryOwned: FnMut(&Case, In, &DropTracker) -> Result<RetryOut, RetryErr>,
    UFresh: FnMut(&PanicProbe, &DropTracker) -> UState,
    UAct: FnMut(&mut UState),
    UCheck: FnMut(&UState, &DropTracker),
{
    for (name, case) in cases {
        run_rejected_recovery(
            scope,
            name,
            |tracker| tracked_input(case, tracker),
            |input| fail_owned(case, input),
            &mut split_rejected,
            |err| expected_error(case, err),
            &mut project_ids,
            |recovered, tracker| retry_owned(case, recovered, tracker),
        );
    }

    run_unwind_safety(
        scope,
        "policy_unwind",
        unwind_operation,
        unwind_triggers,
        unwind_fresh,
        unwind_act,
        unwind_check_after,
    );
}

/// Expression-position contract macro verifying `[PLAN-PURE]` and
/// `[PLAN-COMMIT]` across fixtures and canonical permutations (`ADR-0034`).
#[macro_export]
macro_rules! assert_policy_plan_matches_build {
    (
        scope: $scope:expr,
        cases: $cases:expr,
        fresh: $fresh:expr,
        permutations: $perms:expr,
        plan_ref: $plan:expr,
        explain_ref: $explain:expr,
        build_owned: $build:expr,
        observe_layout: $obs_layout:expr,
        observe_queries: $obs_q:expr,
        expected: $exp:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::policy::run_policy_plan_matches_build(
            &__scope,
            $cases,
            $fresh,
            $perms,
            $plan,
            $explain,
            $build,
            $obs_layout,
            $obs_q,
            $exp,
        );
    }};
}

/// Expression-position contract macro verifying policy crossover thresholds
/// (`t - 1, t, t + 1`), budget cutoffs, goal axes, and advertised winner
/// coverage (`ADR-0034`).
#[macro_export]
macro_rules! assert_policy_crossovers {
    (
        scope: $scope:expr,
        thresholds: $thresholds:expr,
        axes: $axes:expr,
        required_winners: $winners:expr,
        auto_axis: $auto_axis:expr,
        make_case: $make_case:expr,
        estimate_model: $estimate:expr,
        predict: $predict:expr,
        plan_ref: $plan:expr,
        build_owned: $build:expr,
        observe_layout: $obs:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::policy::run_policy_crossovers(
            &__scope,
            $thresholds,
            $axes,
            $winners,
            $auto_axis,
            $make_case,
            $estimate,
            $predict,
            $plan,
            $build,
            $obs,
        );
    }};
}

/// Expression-position contract macro verifying lossless move-only policy
/// rejection recovery and single-arm unwind safety (`ADR-0034`).
#[macro_export]
macro_rules! assert_policy_rejected_recovery {
    (
        scope: $scope:expr,
        cases: $cases:expr,
        tracked_input: $tracked:expr,
        fail_owned: $fail:expr,
        split_rejected: $split:expr,
        project_ids: $ids:expr,
        expected_error: $exp_err:expr,
        retry_owned: $retry:expr,
        unwind_operation: $u_op:expr,
        unwind_triggers: $u_trig:expr,
        unwind_fresh: $u_fresh:expr,
        unwind_act: $u_act:expr,
        unwind_check_after: $u_check:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::policy::run_policy_rejected_recovery(
            &__scope, $cases, $tracked, $fail, $split, $ids, $exp_err, $retry, $u_op, $u_trig,
            $u_fresh, $u_act, $u_check,
        );
    }};
}
