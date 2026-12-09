//! Shared fixture and kernel for the `ordered.balanced_65536.frost_count`
//! Criterion pilot (`frost-d1s`).
//!
//! Included by path from both `crates/frost-stored/benches/ordered_sets.rs`
//! and `verification/criterion-pilot/benches/ordered_set.rs` so both runners
//! time the exact same preflight-verified inputs and operation.

use ::frost_stored::family::FrozenOrderedSet;
use std::collections::BTreeSet;
use std::hint::black_box;

/// Registered case name shared by the native and Criterion pilot harnesses.
pub(crate) const PILOT_CASE_NAME: &str = "ordered.balanced_65536.frost_count";

/// Cardinality of each operand (`2 * i` and `3 * i`, `0 <= i < 65_536`).
#[allow(dead_code, reason = "used by ordered_sets and pilot verification")]
pub(crate) const PILOT_CARDINALITY: u32 = 65_536;

/// Exact intersection cardinality verified against `std::collections::BTreeSet`.
#[allow(dead_code, reason = "used by pilot verification")]
pub(crate) const PILOT_EXPECTED_COUNT: u64 = 21_846;

/// Prepared and oracle-verified operands for the paired pilot measurement.
pub(crate) struct OrderedSetPilot {
    /// Frozen ordered set `{ 2 * i | 0 <= i < 65_536 }`.
    pub(crate) left: FrozenOrderedSet<u32>,
    /// Frozen ordered set `{ 3 * i | 0 <= i < 65_536 }`.
    pub(crate) right: FrozenOrderedSet<u32>,
    /// Exact intersection cardinality verified against `BTreeSet`.
    #[allow(dead_code, reason = "used by native ordered_sets preflight")]
    pub(crate) expected: u64,
}

/// Construct the paired operands and verify exact `BTreeSet` parity outside timing.
#[must_use]
pub(crate) fn build_and_verify() -> OrderedSetPilot {
    let left_vec: Vec<u32> = (0..PILOT_CARDINALITY).map(|key| key * 2).collect();
    let right_vec: Vec<u32> = (0..PILOT_CARDINALITY).map(|key| key * 3).collect();

    let left_std: BTreeSet<u32> = left_vec.iter().copied().collect();
    let right_std: BTreeSet<u32> = right_vec.iter().copied().collect();
    let expected = u64::try_from(left_std.intersection(&right_std).count())
        .expect("pilot intersection count fits u64");
    assert_eq!(
        expected, PILOT_EXPECTED_COUNT,
        "BTreeSet oracle mismatch for {PILOT_CASE_NAME}"
    );

    let left: FrozenOrderedSet<u32> = left_vec.into_iter().collect();
    let right: FrozenOrderedSet<u32> = right_vec.into_iter().collect();
    let pilot = OrderedSetPilot {
        left,
        right,
        expected,
    };
    assert_eq!(
        kernel(&pilot),
        PILOT_EXPECTED_COUNT,
        "FrozenOrderedSet parity mismatch for {PILOT_CASE_NAME}"
    );
    pilot
}

/// Timed intersection-length kernel shared verbatim by both runners.
#[inline]
#[must_use]
pub(crate) fn kernel(pilot: &OrderedSetPilot) -> u64 {
    let count = black_box(&pilot.left).intersection_len(black_box(&pilot.right));
    u64::try_from(count).expect("pilot intersection count fits u64")
}
