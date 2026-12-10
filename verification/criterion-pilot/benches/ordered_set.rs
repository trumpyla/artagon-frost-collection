//! Isolated Criterion 0.5.1 pilot paired against native `ordered_sets`
//! (`ordered.balanced_65536.frost_count`, exact answer `21_846`).
//!
//! Shares the exact preflight-verified fixture and timed kernel from
//! `crates/frost-stored/benches/support/ordered_set_pilot.rs`.
//!
//! - With `FROST_BENCH_LIST=1`, verifies the `BTreeSet` oracle (`21_846`),
//!   emits `case<TAB>ordered.balanced_65536.frost_count<TAB>operation`, and
//!   exits before starting Criterion.
//! - With `--list --format terse`, Criterion emits
//!   `ordered.balanced_65536.frost_count: benchmark`, matching the same
//!   `PILOT_CASE_NAME` constant verbatim.
//!
//! Note on Criterion 0.5.1 sampling mode: `Criterion::bench_function` is used
//! so the registered benchmark ID carries no `/` group suffix and matches
//! `PILOT_CASE_NAME` verbatim (`BenchmarkGroup::sampling_mode(Flat)` in
//! Criterion 0.5.1 requires a non-empty sub-ID and forces a `<group>/<id>`
//! name). Actual `sampling_mode`, `iters`, and `times` are recorded directly
//! from `new/sample.json`.
#![forbid(unsafe_code)]

#[path = "../../../crates/frost-stored/benches/support/ordered_set_pilot.rs"]
mod pilot;

use criterion::Criterion;
use frost_test_support::bench as support;
use std::hint::black_box;
use std::time::Duration;

fn main() {
    let fixture = pilot::build_and_verify();
    if support::listing() {
        let _ = support::list_case(pilot::PILOT_CASE_NAME, "operation");
        return;
    }

    let mut criterion = Criterion::default()
        .sample_size(20)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(2))
        .configure_from_args();

    criterion.bench_function(pilot::PILOT_CASE_NAME, |b| {
        b.iter(|| black_box(pilot::kernel(&fixture)));
    });
    criterion.final_summary();
}
