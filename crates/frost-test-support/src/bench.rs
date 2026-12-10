//! Small, dependency-free timing support shared by the benchmark targets.
//!
//! Samples are warm-cache wall-clock measurements, not statistical confidence
//! intervals. Raw samples remain in execution order so drift is visible.

#![allow(
    clippy::pedantic,
    reason = "test-support code moved unchanged from tests/ and benches/"
)]

/// The workload factories, re-exported so a benchmark target can reach them
/// through the same module as the timing helpers.
pub use crate::bench_workloads;
pub use crate::workload;

use crate::bench_workloads::BenchFilter;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Number of timed samples per case; the reported median is the middle one.
pub const SAMPLE_COUNT: usize = 7;
const MIN_BATCH: Duration = Duration::from_millis(4);
const QUICK_MIN_BATCH: Duration = Duration::from_millis(1);
const MAX_OP_ITERATIONS: u32 = 1 << 24;
const QUICK_MAX_OP_ITERATIONS: u32 = 2_048;
const MAX_SETUP_ITERATIONS: u32 = 256;
const QUICK_MAX_SETUP_ITERATIONS: u32 = 16;

static EXECUTED_CASES: AtomicUsize = AtomicUsize::new(0);

/// Print the CSV header row for the timing output.
///
/// In quick smoke mode (`FROST_BENCH_QUICK=1`), emits an in-band comment marker
/// on the first line so quick output can never be mistaken for publishable full
/// benchmark data.
pub fn header() {
    if quick_mode() {
        println!("# frost-bench mode=quick publishable=false");
    }
    println!(
        "case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns"
    );
}

/// Convert a benchmark cardinality to `u64`.
pub fn as_u64(value: usize) -> u64 {
    u64::try_from(value).expect("benchmark cardinality fits u64")
}

/// Print one CSV row: the case name, iterations, median, min and max, then every raw sample in nanoseconds.
pub fn report(name: &str, iterations: u32, samples: [f64; SAMPLE_COUNT]) {
    EXECUTED_CASES.fetch_add(1, Ordering::Relaxed);
    let mut sorted = samples;
    sorted.sort_by(f64::total_cmp);
    print!(
        "{name},{iterations},{:.3},{:.3},{:.3}",
        sorted[SAMPLE_COUNT / 2],
        sorted[0],
        sorted[SAMPLE_COUNT - 1]
    );
    for sample in samples {
        print!(",{sample:.3}");
    }
    println!();
}

fn elapsed(iterations: u32, kernel: &mut impl FnMut() -> u64) -> Duration {
    let started = Instant::now();
    for _ in 0..iterations {
        black_box(kernel());
    }
    started.elapsed()
}

/// Inventory mode: when `FROST_BENCH_LIST` equals `"1"` exactly, every
/// registered case prints one `case<TAB>name<TAB>timing` line to stdout and
/// timing is skipped, so a validator can compare the executed inventory with
/// the catalog. Empty or `"0"` values do not activate listing mode.
pub fn listing() -> bool {
    std::env::var_os("FROST_BENCH_LIST").is_some_and(|value| value == "1")
}

/// Quick smoke mode: when `FROST_BENCH_QUICK` equals `"1"` exactly and
/// inventory listing is inactive, benchmarks restrict fixtures to their
/// documented quick roster and cap per-sample calibration budgets.
///
/// Listing mode (`FROST_BENCH_LIST=1`) always takes precedence over quick mode.
pub fn quick_mode() -> bool {
    !listing() && std::env::var_os("FROST_BENCH_QUICK").is_some_and(|value| value == "1")
}

/// Read the active benchmark case filter (`FROST_BENCH_FILTER`).
///
/// Always inactive during `FROST_BENCH_LIST=1`.
pub fn active_filter() -> BenchFilter {
    BenchFilter::from_env()
}

/// Return `true` if `name` should run under the active environment settings.
///
/// Always returns `true` in listing mode (`FROST_BENCH_LIST=1`).
pub fn matches_filter(name: &str) -> bool {
    listing() || BenchFilter::from_env().matches(name)
}

/// Number of benchmark cases listed or timed so far in this process.
pub fn executed_cases() -> usize {
    EXECUTED_CASES.load(Ordering::Relaxed)
}

/// Reset the process-wide executed case counter (intended for harness checks).
pub fn reset_executed_cases() {
    EXECUTED_CASES.store(0, Ordering::Relaxed);
}

/// Finalize a benchmark binary run and exit with status `2` when an explicit
/// `FROST_BENCH_FILTER` matched zero cases.
pub fn finish() {
    if listing() {
        return;
    }
    let filter = BenchFilter::from_env();
    if let Some(needle) = filter.needle()
        && executed_cases() == 0
    {
        eprintln!("error: FROST_BENCH_FILTER={needle:?} matched zero benchmark cases");
        std::process::exit(2);
    }
}

/// Print the inventory line for `name` when listing; returns whether timing
/// must be skipped (either because listing mode is active or because
/// `FROST_BENCH_FILTER` does not match `name`).
///
/// Benchmarks that call `report` directly must consult this before their own
/// timing loops.
pub fn list_case(name: &str, timing: &str) -> bool {
    if listing() {
        println!("case\t{name}\t{timing}");
        EXECUTED_CASES.fetch_add(1, Ordering::Relaxed);
        return true;
    }
    !BenchFilter::from_env().matches(name)
}

/// Measure a reusable operation with inputs prepared by the caller.
pub fn measure(name: &str, expected: u64, mut kernel: impl FnMut() -> u64) {
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    assert_eq!(black_box(kernel()), expected, "benchmark answer: {name}");
    if list_case(name, "operation") {
        return;
    }
    let (min_batch, max_iterations) = if quick_mode() {
        (QUICK_MIN_BATCH, QUICK_MAX_OP_ITERATIONS)
    } else {
        (MIN_BATCH, MAX_OP_ITERATIONS)
    };
    let mut iterations = 1_u32;
    while elapsed(iterations, &mut kernel) < min_batch && iterations < max_iterations {
        iterations *= 2;
    }
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed(iterations, &mut kernel).as_secs_f64() * 1e9 / f64::from(iterations);
    }
    report(name, iterations, samples);
}

fn elapsed_with_setup<T>(
    iterations: u32,
    setup: &mut impl FnMut() -> T,
    kernel: &mut impl FnMut(&mut T) -> u64,
) -> Duration {
    let mut elapsed = Duration::ZERO;
    for _ in 0..iterations {
        let mut input = setup();
        let started = Instant::now();
        let output = black_box(kernel(black_box(&mut input)));
        elapsed += started.elapsed();
        black_box(output);
        // Input construction and the remaining fixture's destruction are
        // outside timing. Destruction performed by the operation is included.
        drop(input);
    }
    elapsed
}

/// Measure a destructive operation on a freshly prepared input each time.
///
/// This times each invocation separately to keep setup outside the region;
/// use it for operations lasting microseconds or longer, where timer overhead
/// is small. Allocations and drops performed inside `kernel` are included.
pub fn measure_with_setup<T>(
    name: &str,
    expected: u64,
    mut setup: impl FnMut() -> T,
    mut kernel: impl FnMut(&mut T) -> u64,
) {
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    let mut preflight = setup();
    assert_eq!(
        black_box(kernel(black_box(&mut preflight))),
        expected,
        "benchmark answer: {name}"
    );
    drop(preflight);
    if list_case(name, "destructive-with-setup") {
        return;
    }
    let (min_batch, max_iterations) = if quick_mode() {
        (QUICK_MIN_BATCH, QUICK_MAX_SETUP_ITERATIONS)
    } else {
        (MIN_BATCH, MAX_SETUP_ITERATIONS)
    };
    let mut iterations = 1_u32;
    while elapsed_with_setup(iterations, &mut setup, &mut kernel) < min_batch
        && iterations < max_iterations
    {
        iterations *= 2;
    }
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed_with_setup(iterations, &mut setup, &mut kernel).as_secs_f64() * 1e9
            / f64::from(iterations);
    }
    report(name, iterations, samples);
}

fn elapsed_with_setup_output<T, O>(
    iterations: u32,
    setup: &mut impl FnMut() -> T,
    kernel: &mut impl FnMut(T) -> O,
) -> Duration {
    let mut elapsed = Duration::ZERO;
    let mut result_slot: Option<O> = None;
    for _ in 0..iterations {
        let input = setup();
        let started = Instant::now();
        let output = black_box(kernel(black_box(input)));
        elapsed += started.elapsed();
        // Retain the produced output in a slot and drop it outside timing.
        let previous = result_slot.replace(output);
        drop(previous);
        drop(result_slot.take());
    }
    elapsed
}

/// Measure a consuming or constructing operation on a freshly prepared input
/// each time, retaining the produced output `O` in an owned slot dropped
/// outside the timed region.
///
/// Input preparation (`setup`), exact output verification (`verify`), and final
/// destruction of the produced output stay outside timing. Allocations and
/// internal drops executed by `kernel` itself remain included.
pub fn measure_with_setup_output<T, O>(
    name: &str,
    expected: u64,
    mut setup: impl FnMut() -> T,
    mut kernel: impl FnMut(T) -> O,
    mut verify: impl FnMut(&O) -> u64,
) {
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    let preflight_output = black_box(kernel(black_box(setup())));
    assert_eq!(
        verify(&preflight_output),
        expected,
        "benchmark answer: {name}"
    );
    drop(preflight_output);
    if list_case(name, "destructive-with-setup") {
        return;
    }
    let (min_batch, max_iterations) = if quick_mode() {
        (QUICK_MIN_BATCH, QUICK_MAX_SETUP_ITERATIONS)
    } else {
        (MIN_BATCH, MAX_SETUP_ITERATIONS)
    };
    let mut iterations = 1_u32;
    while elapsed_with_setup_output(iterations, &mut setup, &mut kernel) < min_batch
        && iterations < max_iterations
    {
        iterations *= 2;
    }
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed_with_setup_output(iterations, &mut setup, &mut kernel).as_secs_f64()
            * 1e9
            / f64::from(iterations);
    }
    report(name, iterations, samples);
}

fn elapsed_batched_setup_output<T, O>(
    outer_iters: u32,
    batch_k: usize,
    setup: &mut impl FnMut() -> T,
    kernel: &mut impl FnMut(T) -> O,
) -> Duration {
    let mut elapsed = Duration::ZERO;
    for _ in 0..outer_iters {
        let mut inputs = Vec::with_capacity(batch_k);
        for _ in 0..batch_k {
            inputs.push(setup());
        }
        let mut outputs = Vec::with_capacity(batch_k);
        let started = Instant::now();
        for item in inputs {
            outputs.push(black_box(kernel(black_box(item))));
        }
        elapsed += started.elapsed();
        black_box(&outputs);
        // Destruction of all `batch_k` outputs stays outside timing.
        drop(outputs);
    }
    elapsed
}

/// Measure a fast O(1) consuming operation by preparing `batch_k` inputs
/// outside timing, timing one loop over all `batch_k` consuming calls into a
/// pre-allocated output vector, and dropping all `batch_k` outputs after the
/// clock stops.
///
/// This prevents single-call timer-tick quantization (for example ~41.7 ns
/// ticks on Apple Silicon) from dominating sub-100 ns consuming moves.
pub fn measure_batched_setup_output<T, O>(
    name: &str,
    expected: u64,
    batch_k: usize,
    mut setup: impl FnMut() -> T,
    mut kernel: impl FnMut(T) -> O,
    mut verify: impl FnMut(&O) -> u64,
) {
    assert!(
        batch_k > 0,
        "measure_batched_setup_output requires batch_k > 0"
    );
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    let preflight_output = black_box(kernel(black_box(setup())));
    assert_eq!(
        verify(&preflight_output),
        expected,
        "benchmark answer: {name}"
    );
    drop(preflight_output);
    if list_case(name, "destructive-with-setup") {
        return;
    }
    let effective_k = if quick_mode() {
        batch_k.min(8)
    } else {
        batch_k
    };
    let (min_batch, max_outer) = if quick_mode() {
        (QUICK_MIN_BATCH, 4_u32)
    } else {
        (MIN_BATCH, 32_u32)
    };
    let mut outer = 1_u32;
    while elapsed_batched_setup_output(outer, effective_k, &mut setup, &mut kernel) < min_batch
        && outer < max_outer
    {
        outer *= 2;
    }
    let total_calls = outer.saturating_mul(u32::try_from(effective_k).unwrap_or(u32::MAX));
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed_batched_setup_output(outer, effective_k, &mut setup, &mut kernel)
            .as_secs_f64()
            * 1e9
            / f64::from(total_calls);
    }
    report(name, total_calls, samples);
}
