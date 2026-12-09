//! Framework and external backend adapter (`Y`) conformance runners and macros.
//!
//! Verifies real adapter operations against native or independent wire/schema
//! models, including round-trip parity and explicit rejection of malformed or
//! deceptively valid inputs.

use std::fmt::Debug;

use crate::contracts::ContractScope;

/// Verify an adapter (`Y`) over valid fixtures and malformed negative inputs:
///
/// 1. For every `(name, fixture)` in `valid_fixtures`: adapts the fixture,
///    applies `operation` and `observe`, and compares against an independent
///    `native_or_wire_model(fixture)`.
/// 2. For every `(name, bad_input)` in `malformed_inputs`: asserts
///    `decode_malformed(bad_input)` returns `Err(_)` (never silently accepting
///    corrupt or truncated inputs).
///
/// # Panics
///
/// Panics if any adapted result diverges from its native/wire oracle or if any
/// malformed input unexpectedly succeeds.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_adapter_contract<Fix, Adapted, Out, Bad, BadOk, BadErr, Adapt, Op, Model, DecodeBad>(
    scope: &ContractScope,
    step: &str,
    valid_fixtures: &[(&str, Fix)],
    malformed_inputs: &[(&str, Bad)],
    mut adapt: Adapt,
    mut operation_and_observe: Op,
    mut native_or_wire_model: Model,
    mut decode_malformed: DecodeBad,
) where
    Out: PartialEq + Debug,
    BadOk: Debug,
    Adapt: FnMut(&Fix) -> Adapted,
    Op: FnMut(&Adapted) -> Out,
    Model: FnMut(&Fix) -> Out,
    DecodeBad: FnMut(&Bad) -> Result<BadOk, BadErr>,
{
    for (idx, (name, fixture)) in valid_fixtures.iter().enumerate() {
        let ctx = scope.label(idx, step, &format!("valid:{name}"));
        let adapted = adapt(fixture);
        let actual = operation_and_observe(&adapted);
        let expected = native_or_wire_model(fixture);
        assert_eq!(
            actual, expected,
            "{ctx}: adapter observation differs from native/wire model"
        );
    }

    for (idx, (name, bad)) in malformed_inputs.iter().enumerate() {
        let ctx = scope.label(idx, step, &format!("malformed:{name}"));
        if let Ok(unexpected) = decode_malformed(bad) {
            panic!("{ctx}: malformed input unexpectedly succeeded with {unexpected:?}");
        }
    }
}

/// Expression-position contract macro verifying adapter operations and
/// malformed-input rejection (`Y`).
#[macro_export]
macro_rules! assert_frost_adapter {
    (
        scope: $scope:expr,
        step: $step:expr,
        valid_fixtures: $valid:expr,
        malformed_inputs: $malformed:expr,
        adapt: $adapt:expr,
        operation: $op:expr,
        model: $model:expr,
        decode_malformed: $bad:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::adapters::run_adapter_contract(
            &__scope, $step, $valid, $malformed, $adapt, $op, $model, $bad,
        );
    }};
}
