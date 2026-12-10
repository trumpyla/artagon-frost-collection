//! Lossless rejection (`O`) and single-arm unwind safety (`P`) conformance
//! runners and macros.

use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::contracts::ContractScope;
use crate::trackers::{DropTracker, Operation, PanicProbe};

/// Verify lossless move-only (`!Clone`) rejection recovery (`O`):
///
/// 1. Builds `!Clone` tracked input via `make_input(&tracker)`, asserting
///    `(n, 0)` live/dropped counts before calling `try_build`.
/// 2. Asserts `try_build(input)` returns `Err(rejected)` with `(n, 0)` BEFORE
///    extracting the returned input.
/// 3. Splits `rejected` into `(err, recovered)`, calls `expect_error(&err)`,
///    asserts `(n, 0)` AFTER extraction, and verifies `identities(&recovered)`
///    matches the exact original identity sequence.
/// 4. Invokes `retry(recovered, &tracker)` so the caller can repair/remove the
///    conflict, succeed with the recovered owners, drop the built result, and
///    finally proves every single tracked token was dropped exactly once
///    (`assert_all_dropped(n)`).
///
/// # Panics
///
/// Panics if construction unexpectedly succeeds, any value drops prematurely,
/// identity order/serials change, or any tracked value leaks.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_rejected_recovery<
    In,
    Out,
    Rej,
    ErrKind,
    Id,
    RetryOut,
    RetryErr,
    Mk,
    TryB,
    Split,
    ExpErr,
    Ids,
    Retry,
>(
    scope: &ContractScope,
    step: &str,
    mut make_input: Mk,
    mut try_build: TryB,
    mut split_error: Split,
    mut expect_error: ExpErr,
    mut identities: Ids,
    mut retry: Retry,
) where
    Out: Debug,
    Id: PartialEq + Debug,
    RetryErr: Debug,
    Mk: FnMut(&DropTracker) -> (In, Vec<Id>),
    TryB: FnMut(In) -> Result<Out, Rej>,
    Split: FnMut(Rej) -> (ErrKind, In),
    ExpErr: FnMut(&ErrKind),
    Ids: FnMut(&In) -> Vec<Id>,
    Retry: FnMut(In, &DropTracker) -> Result<RetryOut, RetryErr>,
{
    let tracker = DropTracker::default();
    let (input, original_ids) = make_input(&tracker);
    let n = tracker.live();
    let ctx = scope.label(n, step, "rejected");
    assert!(
        n > 0,
        "{ctx}: fixture must track at least one live DropTracked owner"
    );

    assert_eq!(
        tracker.dropped(),
        0,
        "{ctx}: fixture construction dropped a tracked value before try_build"
    );

    let rejected = match try_build(input) {
        Ok(unexpected) => {
            panic!("{ctx}: expected fallible build rejection, got Ok({unexpected:?})")
        }
        Err(rej) => rej,
    };

    assert_eq!(
        tracker.snapshot(),
        (n, 0),
        "{ctx}: try_build dropped or leaked a tracked value inside Rejected"
    );

    let (err, recovered) = split_error(rejected);
    expect_error(&err);

    assert_eq!(
        tracker.snapshot(),
        (n, 0),
        "{ctx}: splitting Rejected dropped or leaked a tracked value"
    );

    let recovered_ids = identities(&recovered);
    assert_eq!(
        recovered_ids, original_ids,
        "{ctx}: recovered input identities/order differ from original input"
    );

    let recovered_out = retry(recovered, &tracker)
        .unwrap_or_else(|e| panic!("{ctx}: recovery retry unexpectedly failed: {e:?}"));
    drop(recovered_out);
    assert_eq!(
        tracker.snapshot(),
        (0, n),
        "{ctx}: after retry and cleanup, every tracked owner must drop exactly once"
    );
}

/// Extract a human-readable message from a caught panic payload.
pub fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

/// Verify single-arm unwind safety (`P`) without risking double-panic aborts:
///
/// 1. Runs an unarmed control pass (`nth = 0`) to confirm normal completion
///    and verifies `operation` is actually exercised (`calls > 0`).
/// 2. For each `nth` in `trigger_calls`:
///    - Constructs fresh state with `probe` DISARMED during setup.
///    - Arms **only** `(operation, nth)` AFTER setup completes.
///    - Runs `act(&mut state)` inside `catch_unwind`.
///    - Immediately calls `probe.disarm_all()` BEFORE inspecting or dropping
///      any surviving sentinel so cleanup can never double-panic.
///    - Asserts the caught panic originated from `PanicProbe` on `operation`
///      at call `nth`.
///    - Calls `check_after(&state, &tracker)` so the caller verifies surviving
///      invariants.
///    - Drops `state` and asserts exact owner conservation (`assert_all_dropped`).
///
/// # Panics
///
/// Panics if the unarmed control panics, `operation` is never reached, an armed
/// trigger fails to panic, the panic came from an unexpected source, or tracked
/// owners leak or double-drop on unwind cleanup.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_unwind_safety<State, Fresh, Act, CheckAfter>(
    scope: &ContractScope,
    step: &str,
    operation: Operation,
    trigger_calls: &[usize],
    mut fresh: Fresh,
    mut act: Act,
    mut check_after: CheckAfter,
) where
    Fresh: FnMut(&PanicProbe, &DropTracker) -> State,
    Act: FnMut(&mut State),
    CheckAfter: FnMut(&State, &DropTracker),
{
    // 1. Unarmed control pass proves the operation succeeds and actually hits `operation`.
    {
        let probe = PanicProbe::default();
        let tracker = DropTracker::default();
        let mut state = fresh(&probe, &tracker);
        let initial_live = tracker.live();
        let ctx = scope.label(initial_live, step, "unwind_control");
        assert!(
            initial_live > 0,
            "{ctx}: unwind fixture must track at least one live DropTracked owner"
        );
        probe.arm(operation, 0);
        let control_result = catch_unwind(AssertUnwindSafe(|| act(&mut state)));
        probe.disarm_all();
        if let Err(payload) = control_result {
            panic!(
                "{ctx}: unarmed control unexpectedly panicked: {}",
                panic_payload_message(payload.as_ref())
            );
        }
        let observed_calls = probe.calls(operation);
        assert!(
            observed_calls > 0,
            "{ctx}: unarmed control never exercised {operation:?}; fixture did not reach target operation"
        );
        let total_created = tracker.live() + tracker.dropped();
        drop(state);
        tracker.assert_all_dropped(total_created);
    }

    // 2. Armed single-shot unwind pass per requested call index.
    for &nth in trigger_calls {
        assert!(
            nth > 0,
            "{}: trigger call index must be >= 1",
            scope.label(0, step, "unwind_armed")
        );
        let probe = PanicProbe::default();
        let tracker = DropTracker::default();
        let mut state = fresh(&probe, &tracker);
        let initial_live = tracker.live();
        let ctx = scope.label(
            initial_live,
            step,
            &format!("unwind_{operation:?}_call_{nth}"),
        );
        assert!(
            initial_live > 0,
            "{ctx}: unwind fixture must track at least one live DropTracked owner"
        );

        // Arm strictly AFTER setup completes.
        probe.arm(operation, nth);
        let caught = catch_unwind(AssertUnwindSafe(|| act(&mut state)));
        // Immediately disarm BEFORE inspecting or dropping survivors.
        probe.disarm_all();

        let payload = caught.err().unwrap_or_else(|| {
            panic!("{ctx}: armed trigger {operation:?} call {nth} did not panic")
        });
        let message = panic_payload_message(payload.as_ref());
        let expected_needle = format!("panic on {operation:?} call {nth}");
        assert!(
            message.contains(&expected_needle),
            "{ctx}: expected panic message containing {expected_needle:?}, got {message:?}"
        );
        assert!(
            probe.calls(operation) >= nth,
            "{ctx}: probe recorded only {} calls before panic",
            probe.calls(operation)
        );

        check_after(&state, &tracker);
        let total_created = tracker.live() + tracker.dropped();
        drop(state);
        tracker.assert_all_dropped(total_created);
    }
}

/// Expression-position contract macro verifying lossless move-only (`!Clone`)
/// rejection recovery (`O`).
#[macro_export]
macro_rules! assert_frost_rejected {
    (
        scope: $scope:expr,
        step: $step:expr,
        fresh: $fresh:expr,
        try_build: $try_build:expr,
        split_error: $split:expr,
        expect_error: $expect_err:expr,
        identities: $ids:expr,
        retry: $retry:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::ownership::run_rejected_recovery(
            &__scope,
            $step,
            $fresh,
            $try_build,
            $split,
            $expect_err,
            $ids,
            $retry,
        );
    }};
    (
        $fresh:expr,
        $try_build:expr,
        $split:expr,
        $expect_err:expr,
        $ids:expr,
        $retry:expr $(,)?
    ) => {{
        let __scope = $crate::contracts::ContractScope::new("ownership", "default");
        $crate::contracts::ownership::run_rejected_recovery(
            &__scope,
            "rejected",
            $fresh,
            $try_build,
            $split,
            $expect_err,
            $ids,
            $retry,
        );
    }};
}

/// Expression-position contract macro verifying single-arm unwind safety (`P`)
/// with guaranteed disarming before survivor inspection or cleanup.
#[macro_export]
macro_rules! assert_frost_unwind {
    (
        scope: $scope:expr,
        step: $step:expr,
        operation: $op:expr,
        trigger_calls: $calls:expr,
        fresh: $fresh:expr,
        act: $act:expr,
        check_after: $check_after:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::ownership::run_unwind_safety(
            &__scope,
            $step,
            $op,
            $calls,
            $fresh,
            $act,
            $check_after,
        );
    }};
}
