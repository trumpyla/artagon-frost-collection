//! Differential backend parity (`ADR-0033` / `ADR-0034` Round D4) runners and
//! macros.
//!
//! Compares an opt-in external/accelerated backend against BOTH a lawful native
//! Frost reference AND an independent plain-data model across identical
//! separately materialized inputs, explicitly checking inherent dispatch and UFCS
//! trait dispatch (`<Backend as Trait>::method`) at every operation.

use std::fmt::Debug;

use crate::contracts::{ContractScope, assert_inherent_trait_parity};

/// Run differential parity between a native reference implementation, an
/// opt-in external/accelerated backend, and an independent plain-data model.
///
/// For each case:
/// 1. Materializes TWO independent copies of the plain input via `materialize`
///    so native and external builders share zero mutable state.
/// 2. Constructs `native = build_native(native_input)` and
///    `external = build_external(external_input)`, plus `model = make_model(&case)`.
/// 3. For every operation `op` in `operations(&case)`:
///    - Evaluates `inherent_obs = observe_inherent(&external, &op)`.
///    - Evaluates `ufcs_obs = observe_ufcs(&external, &op)` (explicit UFCS
///      trait dispatch `<External as Trait>::method`) and asserts exact parity
///      between inherent and UFCS observations when `require_inherent_ufcs_eq`
///      is `true`.
///    - Evaluates `compare_relation(&op, &model, &native, &inherent_obs, &ufcs_obs)`
///      which enforces the family's exact, unordered, approximate, or keyless
///      observation relation against BOTH `native` and `model`!
///
/// # Panics
///
/// Panics if inherent and UFCS observations diverge or `compare_relation`
/// returns `Err(reason)` at any case/operation.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_backend_differential_parity<
    Case,
    Input,
    Native,
    External,
    Model,
    Op,
    Obs,
    Mat,
    BuildNat,
    BuildExt,
    MakeMod,
    OpsFn,
    ObsInh,
    ObsUfcs,
    CmpRel,
>(
    scope: &ContractScope,
    cases: &[(&str, Case)],
    require_inherent_ufcs_eq: bool,
    mut materialize: Mat,
    mut build_native: BuildNat,
    mut build_external: BuildExt,
    mut make_model: MakeMod,
    mut operations: OpsFn,
    mut observe_inherent: ObsInh,
    mut observe_ufcs: ObsUfcs,
    mut compare_relation: CmpRel,
) where
    Op: Debug,
    Obs: PartialEq + Debug,
    Mat: FnMut(&Case) -> Input,
    BuildNat: FnMut(Input) -> Native,
    BuildExt: FnMut(Input) -> External,
    MakeMod: FnMut(&Case) -> Model,
    OpsFn: FnMut(&Case) -> Vec<Op>,
    ObsInh: FnMut(&External, &Op) -> Obs,
    ObsUfcs: FnMut(&External, &Op) -> Obs,
    CmpRel: FnMut(&Op, &Model, &Native, &Obs, &Obs) -> Result<(), String>,
{
    for (case_idx, (case_name, case)) in cases.iter().enumerate() {
        let native_in = materialize(case);
        let external_in = materialize(case);
        let native = build_native(native_in);
        let external = build_external(external_in);
        let model = make_model(case);
        let ops = operations(case);
        let ctx = scope.label(ops.len(), "backend_parity", case_name);

        for (op_idx, op) in ops.iter().enumerate() {
            let obs_i = observe_inherent(&external, op);
            let obs_t = observe_ufcs(&external, op);
            if require_inherent_ufcs_eq {
                assert_inherent_trait_parity(
                    &format!("{ctx} op#{op_idx} ({op:?})"),
                    "backend_op",
                    &obs_i,
                    &obs_t,
                );
            }
            if let Err(reason) = compare_relation(op, &model, &native, &obs_i, &obs_t) {
                panic!("{ctx}: case #{case_idx} op #{op_idx} ({op:?}) parity violation: {reason}");
            }
        }
    }
}

/// Expression-position contract macro verifying differential parity between an
/// external/accelerated backend, a native Frost reference, and an independent
/// plain-data model (`ADR-0033` / `ADR-0034`).
#[macro_export]
macro_rules! assert_backend_differential_parity {
    (
        scope: $scope:expr,
        cases: $cases:expr,
        materialize: $mat:expr,
        build_native: $build_nat:expr,
        build_external: $build_ext:expr,
        make_model: $make_mod:expr,
        operations: $ops:expr,
        observe_inherent: $obs_i:expr,
        observe_ufcs: $obs_t:expr,
        compare_relation: $cmp:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::backend_parity::run_backend_differential_parity(
            &__scope, $cases, true, $mat, $build_nat, $build_ext, $make_mod, $ops, $obs_i, $obs_t,
            $cmp,
        );
    }};
    (
        scope: $scope:expr,
        cases: $cases:expr,
        require_inherent_ufcs_eq: $req_eq:expr,
        materialize: $mat:expr,
        build_native: $build_nat:expr,
        build_external: $build_ext:expr,
        make_model: $make_mod:expr,
        operations: $ops:expr,
        observe_inherent: $obs_i:expr,
        observe_ufcs: $obs_t:expr,
        compare_relation: $cmp:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::backend_parity::run_backend_differential_parity(
            &__scope, $cases, $req_eq, $mat, $build_nat, $build_ext, $make_mod, $ops, $obs_i,
            $obs_t, $cmp,
        );
    }};
}
