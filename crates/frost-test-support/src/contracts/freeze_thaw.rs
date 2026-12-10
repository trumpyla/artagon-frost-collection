//! Freeze/thaw round-trip (`F`) and retain/reclaim (`K`) conformance runners
//! and macros.

use std::fmt::Debug;

use crate::contracts::ContractScope;
use crate::trackers::DropTracker;

/// Verify a full freeze -> thaw -> edit -> refreeze -> thaw -> refreeze cycle
/// against an independent mutable model, confirming observation preservation
/// and freeze/thaw idempotence.
///
/// # Panics
///
/// Panics if any observation after freeze, thaw, edit, or second cycle disagrees
/// with the independent model.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_round_trip<M, F, Model, Obs, Fresh, Frz, Thw, Edit, ObsM, ObsF, EditModel>(
    scope: &ContractScope,
    mut fresh: Fresh,
    mut freeze: Frz,
    mut thaw: Thw,
    mut edit: Edit,
    mut observe_mut: ObsM,
    mut observe_frozen: ObsF,
    mut initial_model: Model,
    mut model_edit: EditModel,
    mut model_observe: impl FnMut(&Model) -> Obs,
) where
    Obs: PartialEq + Debug,
    Fresh: FnMut() -> M,
    Frz: FnMut(M) -> F,
    Thw: FnMut(F) -> M,
    Edit: FnMut(&mut M),
    ObsM: FnMut(&M) -> Obs,
    ObsF: FnMut(&F) -> Obs,
    EditModel: FnMut(&mut Model),
{
    let m0 = fresh();
    let expected0 = model_observe(&initial_model);
    let s0 = observe_mut(&m0);
    assert_eq!(
        s0,
        expected0,
        "{}: initial mutable observation differs from model",
        scope.label(0, "round_trip", "initial_mut")
    );

    let f1 = freeze(m0);
    assert_eq!(
        observe_frozen(&f1),
        expected0,
        "{}: observation changed across first freeze",
        scope.label(1, "round_trip", "freeze_1")
    );

    let mut m1 = thaw(f1);
    assert_eq!(
        observe_mut(&m1),
        expected0,
        "{}: observation changed across first thaw",
        scope.label(2, "round_trip", "thaw_1")
    );

    edit(&mut m1);
    model_edit(&mut initial_model);
    let expected1 = model_observe(&initial_model);
    assert_eq!(
        observe_mut(&m1),
        expected1,
        "{}: observation after thaw+edit differs from edited model",
        scope.label(3, "round_trip", "edit_1")
    );

    let f2 = freeze(m1);
    assert_eq!(
        observe_frozen(&f2),
        expected1,
        "{}: observation changed across refreeze",
        scope.label(4, "round_trip", "freeze_2")
    );

    let m2 = thaw(f2);
    assert_eq!(
        observe_mut(&m2),
        expected1,
        "{}: observation changed across second thaw (idempotence)",
        scope.label(5, "round_trip", "thaw_2")
    );

    let f3 = freeze(m2);
    assert_eq!(
        observe_frozen(&f3),
        expected1,
        "{}: observation changed across second refreeze (idempotence)",
        scope.label(6, "round_trip", "freeze_3")
    );
}

/// Verify concrete retain/reclaim operations (`FreezeWith<Retain>` /
/// `Frozen::into_inner` / `FrozenVec::into_vec` / `Prefiltered::into_inner`)
/// across two full seal -> reclaim cycles, checking observed elements, optional
/// allocation identity (`Some(ptr_addr)`), and exact drop conservation.
///
/// # Panics
///
/// Panics if observations, promised allocation identities, or live/drop counts
/// diverge across either seal/reclaim cycle.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_reclaim<Raw, Sealed, Obs, Fresh, Seal, Reclaim, ObsRaw, ObsSealed, IdRaw, IdSealed>(
    scope: &ContractScope,
    mut fresh: Fresh,
    mut seal: Seal,
    mut reclaim: Reclaim,
    mut observe_raw: ObsRaw,
    mut observe_sealed: ObsSealed,
    mut identity_raw: IdRaw,
    mut identity_sealed: IdSealed,
    expected_drops: usize,
) where
    Obs: PartialEq + Debug,
    Fresh: FnMut(&DropTracker) -> Raw,
    Seal: FnMut(Raw) -> Sealed,
    Reclaim: FnMut(Sealed) -> Raw,
    ObsRaw: FnMut(&Raw) -> Obs,
    ObsSealed: FnMut(&Sealed) -> Obs,
    IdRaw: FnMut(&Raw) -> Option<usize>,
    IdSealed: FnMut(&Sealed) -> Option<usize>,
{
    let tracker = DropTracker::default();
    let raw0 = fresh(&tracker);
    let baseline_obs = observe_raw(&raw0);
    let baseline_id = identity_raw(&raw0);
    tracker.assert_counts(expected_drops, 0);

    // Cycle 1: seal -> observe -> reclaim -> observe.
    let sealed1 = seal(raw0);
    tracker.assert_counts(expected_drops, 0);
    assert_eq!(
        observe_sealed(&sealed1),
        baseline_obs,
        "{}: observation changed across first seal",
        scope.label(expected_drops, "reclaim", "seal_1")
    );
    if let Some(before) = baseline_id {
        let during = identity_sealed(&sealed1).unwrap_or_else(|| {
            panic!(
                "{}: backing allocation identity disappeared on first seal",
                scope.label(expected_drops, "reclaim", "seal_1_id")
            )
        });
        assert_eq!(
            during,
            before,
            "{}: backing allocation identity changed on first seal",
            scope.label(expected_drops, "reclaim", "seal_1_id")
        );
    }

    let raw1 = reclaim(sealed1);
    tracker.assert_counts(expected_drops, 0);
    assert_eq!(
        observe_raw(&raw1),
        baseline_obs,
        "{}: observation changed across first reclaim",
        scope.label(expected_drops, "reclaim", "reclaim_1")
    );
    if let Some(before) = baseline_id {
        let after = identity_raw(&raw1).unwrap_or_else(|| {
            panic!(
                "{}: backing allocation identity disappeared on first reclaim",
                scope.label(expected_drops, "reclaim", "reclaim_1_id")
            )
        });
        assert_eq!(
            after,
            before,
            "{}: backing allocation identity changed on first reclaim",
            scope.label(expected_drops, "reclaim", "reclaim_1_id")
        );
    }

    // Cycle 2: reseal -> observe -> reclaim -> observe -> final drop.
    let sealed2 = seal(raw1);
    tracker.assert_counts(expected_drops, 0);
    assert_eq!(
        observe_sealed(&sealed2),
        baseline_obs,
        "{}: observation changed across second seal",
        scope.label(expected_drops, "reclaim", "seal_2")
    );
    if let Some(before) = baseline_id {
        let during2 = identity_sealed(&sealed2).unwrap_or_else(|| {
            panic!(
                "{}: backing allocation identity disappeared on second seal",
                scope.label(expected_drops, "reclaim", "seal_2_id")
            )
        });
        assert_eq!(
            during2,
            before,
            "{}: backing allocation identity changed on second seal",
            scope.label(expected_drops, "reclaim", "seal_2_id")
        );
    }
    let raw2 = reclaim(sealed2);
    tracker.assert_counts(expected_drops, 0);
    assert_eq!(
        observe_raw(&raw2),
        baseline_obs,
        "{}: observation changed across second reclaim",
        scope.label(expected_drops, "reclaim", "reclaim_2")
    );
    if let Some(before) = baseline_id {
        let after = identity_raw(&raw2).unwrap_or_else(|| {
            panic!(
                "{}: backing allocation identity disappeared on second reclaim",
                scope.label(expected_drops, "reclaim", "reclaim_2_id")
            )
        });
        assert_eq!(
            after,
            before,
            "{}: backing allocation identity changed on second reclaim",
            scope.label(expected_drops, "reclaim", "reclaim_2_id")
        );
    }

    drop(raw2);
    tracker.assert_all_dropped(expected_drops);
}

/// Expression-position contract macro verifying freeze/thaw round-trip and
/// idempotence (`F`).
#[macro_export]
macro_rules! assert_frost_round_trip {
    (
        scope: $scope:expr,
        fresh: $fresh:expr,
        freeze: $freeze:expr,
        thaw: $thaw:expr,
        edit: $edit:expr,
        observe_mut: $obs_mut:expr,
        observe_frozen: $obs_frozen:expr,
        model: $model:expr,
        model_edit: $model_edit:expr,
        model_observe: $model_obs:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::freeze_thaw::run_round_trip(
            &__scope,
            $fresh,
            $freeze,
            $thaw,
            $edit,
            $obs_mut,
            $obs_frozen,
            $model,
            $model_edit,
            $model_obs,
        );
    }};
}

/// Expression-position contract macro verifying retain/reclaim (`K`) across two
/// full seal/reclaim cycles with optional allocation-identity checks and exact
/// drop conservation.
#[macro_export]
macro_rules! assert_frost_reclaim {
    (
        scope: $scope:expr,
        fresh: $fresh:expr,
        seal: $seal:expr,
        reclaim: $reclaim:expr,
        observe_raw: $obs_raw:expr,
        observe_sealed: $obs_sealed:expr,
        identity_raw: $id_raw:expr,
        identity_sealed: $id_sealed:expr,
        expected_drops: $expected_drops:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::freeze_thaw::run_reclaim(
            &__scope,
            $fresh,
            $seal,
            $reclaim,
            $obs_raw,
            $obs_sealed,
            $id_raw,
            $id_sealed,
            $expected_drops,
        );
    }};
}
