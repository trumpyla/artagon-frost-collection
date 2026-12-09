//! Batch query (`B`) conformance runners and macros.
//!
//! Verifies caller-order scalar/oracle/UFCS parity on matched batches (empty
//! and mixed/repeated hit+miss streams) and strict mismatch guards in both
//! length directions `(0, 1)`, `(1, 0)`, `(2, 1)`, `(1, 2)` using dual
//! complementary sentinels, out-of-slice guard canaries, and pre-check query
//! counter invariance (`0` lookups performed before panicking on mismatch).

use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::contracts::ownership::panic_payload_message;
use crate::contracts::{ContractScope, assert_inherent_trait_parity};

/// Standard mismatch `(queries_len, out_len)` shapes exercised in both
/// directions by [`run_batch_contract`].
pub const MISMATCH_SHAPES: [(usize, usize); 4] = [(0, 1), (1, 0), (2, 1), (1, 2)];

/// Verify a batch query method against its scalar counterpart, an independent
/// oracle, its UFCS trait dispatch (`<C as BatchTrait>::method`), and strict
/// length-mismatch + zero-write + zero-query + guard-canary invariants.
///
/// # Arguments
///
/// - `receiver`: collection under test.
/// - `method_name`: expected method label for diagnostics (when non-empty,
///   length-mismatch panic messages are checked for both lengths).
/// - `queries`: mixed/repeated hit+miss queries with at least `2` items so
///   mismatch shapes `(2, 1)` and `(1, 2)` can slice from it.
/// - `scalar`: scalar lookup `(&C, &Q) -> Out`.
/// - `inherent_batch`: inherent batch method `(&C, &[Q], &mut [Slot])`.
/// - `trait_batch`: UFCS trait batch method `(&C, &[Q], &mut [Slot])`.
/// - `oracle`: independent expected answer `(usize, &Q) -> Out`.
/// - `fresh_slots`: allocates `len` sentinel slots for pass `pass_id` (`0` or
///   `1` — must return distinct complementary sentinels, for example all-`false`
///   vs all-`true` for `bool`, or distinct sentinel values/references).
/// - `snapshot_slot`: projects one slot to an owned comparable `Snap` (for
///   example copying `bool`, or `(addr, val)` for `Option<&V>`).
/// - `project_out`: projects one filled slot to `Out` for comparison with
///   `scalar` and `oracle`.
/// - `read_query_count`: returns the current key-query counter (read BEFORE
///   constructing expected answers so mismatch checks verify `delta == 0`).
///
/// # Panics
///
/// Panics if any matched slot differs from `oracle`, `scalar`, or `trait_batch`,
/// if any mismatch shape fails to panic or mutates any slot/canary, or if any
/// query executes before the length mismatch panic.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_batch_contract<
    C,
    Q,
    Slot,
    Out,
    Snap,
    Scalar,
    BatchI,
    BatchT,
    Oracle,
    FreshSlots,
    SnapFn,
    ProjOut,
    QCount,
>(
    scope: &ContractScope,
    method_name: &str,
    receiver: &C,
    queries: &[Q],
    mut scalar: Scalar,
    mut inherent_batch: BatchI,
    mut trait_batch: BatchT,
    mut oracle: Oracle,
    mut fresh_slots: FreshSlots,
    mut snapshot_slot: SnapFn,
    mut project_out: ProjOut,
    mut read_query_count: QCount,
) where
    Out: PartialEq + Debug,
    Snap: PartialEq + Debug,
    Scalar: FnMut(&C, &Q) -> Out,
    BatchI: FnMut(&C, &[Q], &mut [Slot]),
    BatchT: FnMut(&C, &[Q], &mut [Slot]),
    Oracle: FnMut(usize, &Q) -> Out,
    FreshSlots: FnMut(usize, usize) -> Vec<Slot>,
    SnapFn: FnMut(&Slot) -> Snap,
    ProjOut: FnMut(&Slot) -> Out,
    QCount: FnMut() -> usize,
{
    assert!(
        queries.len() >= 2,
        "{}: run_batch_contract requires at least 2 queries to test mismatch shapes (2,1)/(1,2)",
        scope.label(queries.len(), method_name, "setup")
    );

    // 1. Matched empty batch `(0, 0)` with guard canaries untouched and zero queries.
    check_batch_empty(
        &scope.label(0, method_name, "matched_empty"),
        receiver,
        &queries[..0],
        &mut inherent_batch,
        &mut trait_batch,
        &mut fresh_slots,
        &mut snapshot_slot,
        &mut read_query_count,
    );

    // 2. Matched full batch: inherent vs UFCS trait vs scalar vs oracle + guard canaries.
    {
        let n = queries.len();
        let ctx = scope.label(n, method_name, "matched_full");
        for pass in 0..2 {
            let mut buf_i = fresh_slots(n + 2, pass);
            let mut buf_t = fresh_slots(n + 2, pass);
            let lead_i = snapshot_slot(&buf_i[0]);
            let trail_i = snapshot_slot(&buf_i[n + 1]);
            let lead_t = snapshot_slot(&buf_t[0]);
            let trail_t = snapshot_slot(&buf_t[n + 1]);

            inherent_batch(receiver, queries, &mut buf_i[1..=n]);
            trait_batch(receiver, queries, &mut buf_t[1..=n]);

            assert_eq!(
                snapshot_slot(&buf_i[0]),
                lead_i,
                "{ctx}: inherent batch overwrote leading guard canary"
            );
            assert_eq!(
                snapshot_slot(&buf_i[n + 1]),
                trail_i,
                "{ctx}: inherent batch overwrote trailing guard canary"
            );
            assert_eq!(
                snapshot_slot(&buf_t[0]),
                lead_t,
                "{ctx}: trait batch overwrote leading guard canary"
            );
            assert_eq!(
                snapshot_slot(&buf_t[n + 1]),
                trail_t,
                "{ctx}: trait batch overwrote trailing guard canary"
            );

            for (idx, q) in queries.iter().enumerate() {
                let got_i = project_out(&buf_i[idx + 1]);
                let got_t = project_out(&buf_t[idx + 1]);
                let got_scalar = scalar(receiver, q);
                let expected = oracle(idx, q);

                assert_inherent_trait_parity(&ctx, method_name, &got_i, &got_t);
                assert_eq!(
                    got_i, got_scalar,
                    "{ctx}: batch slot {idx} disagrees with scalar lookup"
                );
                assert_eq!(
                    got_i, expected,
                    "{ctx}: batch slot {idx} disagrees with independent oracle"
                );
            }
        }
    }

    // 3. Mismatch shapes in both directions with dual complementary sentinels,
    //    guard canaries, zero-query check, and both inherent & UFCS calls.
    for &(q_len, o_len) in &MISMATCH_SHAPES {
        let q_slice = &queries[..q_len];
        for pass in 0..2 {
            check_batch_mismatch(
                &scope.label(
                    q_len,
                    method_name,
                    &format!("mismatch_inherent_{q_len}x{o_len}_pass{pass}"),
                ),
                receiver,
                q_slice,
                o_len,
                pass,
                &mut inherent_batch,
                &mut fresh_slots,
                &mut snapshot_slot,
                &mut read_query_count,
            );
            check_batch_mismatch(
                &scope.label(
                    q_len,
                    method_name,
                    &format!("mismatch_trait_{q_len}x{o_len}_pass{pass}"),
                ),
                receiver,
                q_slice,
                o_len,
                pass,
                &mut trait_batch,
                &mut fresh_slots,
                &mut snapshot_slot,
                &mut read_query_count,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[track_caller]
fn check_batch_empty<C, Q, Slot, Snap, BatchI, BatchT, FreshSlots, SnapFn, QCount>(
    ctx: &str,
    receiver: &C,
    empty_queries: &[Q],
    inherent_batch: &mut BatchI,
    trait_batch: &mut BatchT,
    fresh_slots: &mut FreshSlots,
    snapshot_slot: &mut SnapFn,
    read_query_count: &mut QCount,
) where
    Snap: PartialEq + Debug,
    BatchI: FnMut(&C, &[Q], &mut [Slot]),
    BatchT: FnMut(&C, &[Q], &mut [Slot]),
    FreshSlots: FnMut(usize, usize) -> Vec<Slot>,
    SnapFn: FnMut(&Slot) -> Snap,
    QCount: FnMut() -> usize,
{
    for pass in 0..2 {
        let mut buf_i = fresh_slots(2, pass);
        let mut buf_t = fresh_slots(2, pass);
        let snap_i: Vec<Snap> = buf_i.iter().map(&mut *snapshot_slot).collect();
        let snap_t: Vec<Snap> = buf_t.iter().map(&mut *snapshot_slot).collect();
        let before_q = read_query_count();
        inherent_batch(receiver, empty_queries, &mut buf_i[1..1]);
        trait_batch(receiver, empty_queries, &mut buf_t[1..1]);
        let after_q = read_query_count();
        assert_eq!(
            after_q, before_q,
            "{ctx}: empty batch must execute zero queries"
        );
        let after_i: Vec<Snap> = buf_i.iter().map(&mut *snapshot_slot).collect();
        let after_t: Vec<Snap> = buf_t.iter().map(&mut *snapshot_slot).collect();
        assert_eq!(
            after_i, snap_i,
            "{ctx}: empty inherent batch modified canaries"
        );
        assert_eq!(
            after_t, snap_t,
            "{ctx}: empty trait batch modified canaries"
        );
    }
}

#[allow(clippy::too_many_arguments)]
#[track_caller]
fn check_batch_mismatch<C, Q, Slot, Snap, BatchFn, FreshSlots, SnapFn, QCount>(
    ctx: &str,
    receiver: &C,
    q_slice: &[Q],
    o_len: usize,
    pass: usize,
    batch_fn: &mut BatchFn,
    fresh_slots: &mut FreshSlots,
    snapshot_slot: &mut SnapFn,
    read_query_count: &mut QCount,
) where
    Snap: PartialEq + Debug,
    BatchFn: FnMut(&C, &[Q], &mut [Slot]),
    FreshSlots: FnMut(usize, usize) -> Vec<Slot>,
    SnapFn: FnMut(&Slot) -> Snap,
    QCount: FnMut() -> usize,
{
    let q_len = q_slice.len();
    let mut buf = fresh_slots(o_len + 2, pass);
    let before_snaps: Vec<Snap> = buf.iter().map(&mut *snapshot_slot).collect();
    let before_q = read_query_count();
    let caught = catch_unwind(AssertUnwindSafe(|| {
        batch_fn(receiver, q_slice, &mut buf[1..=o_len]);
    }));
    let after_q = read_query_count();
    let payload = caught
        .err()
        .unwrap_or_else(|| panic!("{ctx}: expected length-mismatch panic for ({q_len}, {o_len})"));
    let msg = panic_payload_message(payload.as_ref());
    assert!(
        msg.contains(&q_len.to_string()) && msg.contains(&o_len.to_string()),
        "{ctx}: mismatch panic message must mention both lengths ({q_len}, {o_len}), got {msg:?}"
    );
    assert_eq!(
        after_q,
        before_q,
        "{ctx}: mismatch must panic BEFORE executing any query (delta {})",
        after_q.saturating_sub(before_q)
    );
    let after_snaps: Vec<Snap> = buf.iter().map(snapshot_slot).collect();
    assert_eq!(
        after_snaps, before_snaps,
        "{ctx}: mismatch must not write any output or canary slot"
    );
}

/// Expression-position contract macro verifying batch queries (`B`): matched
/// scalar/oracle/UFCS parity plus dual-sentinel mismatch, zero-query, and
/// out-of-slice guard-canary invariants.
#[macro_export]
macro_rules! assert_frost_batch {
    (
        scope: $scope:expr,
        method: $method:expr,
        receiver: $recv:expr,
        queries: $queries:expr,
        scalar: $scalar:expr,
        batch: $batch:expr,
        trait_batch: $trait_batch:expr,
        oracle: $oracle:expr,
        fresh_slots: $fresh_slots:expr,
        snapshot_slot: $snap:expr,
        project_out: $proj:expr,
        query_count: $qcount:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::batch::run_batch_contract(
            &__scope,
            $method,
            $recv,
            $queries,
            $scalar,
            $batch,
            $trait_batch,
            $oracle,
            $fresh_slots,
            $snap,
            $proj,
            $qcount,
        );
    }};
    (
        receiver: $recv:expr,
        queries: $queries:expr,
        scalar: $scalar:expr,
        batch: $batch:expr,
        oracle: $oracle:expr,
        fresh_slots: $fresh_slots:expr,
        snapshot_slot: $snap:expr,
        project_out: $proj:expr,
        query_count: $qcount:expr $(,)?
    ) => {{
        let __scope = $crate::contracts::ContractScope::new("batch", "default");
        let __batch_i = $batch;
        let __batch_t = $batch;
        $crate::contracts::batch::run_batch_contract(
            &__scope,
            "batch",
            $recv,
            $queries,
            $scalar,
            __batch_i,
            __batch_t,
            $oracle,
            $fresh_slots,
            $snap,
            $proj,
            $qcount,
        );
    }};
}
