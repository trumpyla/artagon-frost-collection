//! Integer-interval conversion bridge tests: zero-allocation `u64::all()`
//! rejection under `stats_alloc`, `char` surrogate-gap round-tripping, sparse
//! discrete domains, `{u64::MAX}` extrema across all four `FrozenIntSet`
//! storage variants, and `proptest` differential equivalence.
//!
//! Uses `harness = false` (like `zero_alloc_queries.rs`) so `stats_alloc`'s
//! process-wide `#[global_allocator]` never observes background allocations
//! from `libtest`'s multi-threaded test dispatcher.
#![forbid(unsafe_code)]

use core::hint::black_box;
use frost_core::TryFreezeWith;
use frost_integer::integer::{FrozenIntSet, IntSetError, IntSetPolicy, IntSetRepr};
use frost_interval::{
    CoveredDomain, Discrete, DiscreteDomain, Domain, FrozenIntervalSet, Greatest, IntBridgeError,
    IntBridgePolicy, Least, LowerBounded, OrderedDomain, UpperBounded, WordCodec, bounded_domain,
};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::collections::BTreeSet;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const CALIBRATION_RUNS: usize = 50;

const POLICIES: [IntSetPolicy; 4] = [
    IntSetPolicy::sorted(),
    IntSetPolicy::dense(),
    IntSetPolicy::roaring(),
    IntSetPolicy::chunked(),
];

fn assert_zero_alloc<T>(name: &str, mut f: impl FnMut() -> T) {
    let _ = black_box(f());
    for run in 0..CALIBRATION_RUNS {
        let region = Region::new(GLOBAL);
        let result = black_box(f());
        let delta: Stats = region.change();
        drop(result);
        assert_eq!(
            delta.allocations, 0,
            "{name} run {run}: unexpected allocation(s): {delta:?}"
        );
        assert_eq!(
            delta.reallocations, 0,
            "{name} run {run}: unexpected reallocation(s): {delta:?}"
        );
        assert_eq!(
            delta.bytes_allocated, 0,
            "{name} run {run}: unexpected allocated bytes: {delta:?}"
        );
    }
}

fn verify_zero_alloc_u64_all_rejection_and_positive_alloc_controls() {
    // Positive control 1: fresh heap allocation is observed by `stats_alloc`.
    let fresh_delta = {
        let region = Region::new(GLOBAL);
        let mut buf: Vec<u8> = Vec::with_capacity(black_box(128));
        buf.push(black_box(7));
        let delta = region.change();
        black_box(&buf);
        drop(buf);
        delta
    };
    assert!(
        fresh_delta.allocations >= 1 && fresh_delta.bytes_allocated >= 128,
        "positive fresh-alloc control failed: {fresh_delta:?}"
    );

    // Positive control 2: Vec reallocation is observed by `stats_alloc`.
    let mut growing: Vec<u64> = Vec::with_capacity(black_box(2));
    growing.push(black_box(1));
    growing.push(black_box(2));
    let realloc_delta = {
        let region = Region::new(GLOBAL);
        for i in 0..64_u64 {
            growing.push(black_box(i));
        }
        let delta = region.change();
        black_box(&growing);
        delta
    };
    drop(growing);
    assert!(
        realloc_delta.reallocations >= 1,
        "positive realloc control failed: {realloc_delta:?}"
    );

    let all_u64 = FrozenIntervalSet::<u64>::all();
    let multi_u64 = FrozenIntervalSet::<u64>::from_intervals([0..=500, 10_000..=u64::MAX]);
    let policy = IntBridgePolicy::with_max_members(1_024);

    assert_zero_alloc(
        "FrozenIntervalSet::<u64>::all().try_to_int_set rejection",
        || {
            let err = black_box(&all_u64)
                .try_to_int_set(black_box(policy))
                .expect_err("0..=u64::MAX must exceed finite max_members");
            assert_eq!(
                err,
                IntBridgeError::MemberLimitExceeded { max_members: 1_024 }
            );
        },
    );

    assert_zero_alloc(
        "FrozenIntervalSet::<u64> multi-run borrowed-cut rejection",
        || {
            let err = black_box(&multi_u64)
                .try_to_int_set(black_box(policy))
                .expect_err("multi-span set reaching u64::MAX must exceed max_members");
            assert_eq!(
                err,
                IntBridgeError::MemberLimitExceeded { max_members: 1_024 }
            );
        },
    );

    let zero_cap = IntBridgePolicy::with_max_members(0);
    let single = FrozenIntervalSet::<u64>::of(42..=42);
    assert_zero_alloc("max_members = 0 rejects singleton with zero allocs", || {
        let err = black_box(&single)
            .try_to_int_set(black_box(zero_cap))
            .expect_err("singleton exceeds max_members = 0");
        assert_eq!(err, IntBridgeError::MemberLimitExceeded { max_members: 0 });
    });

    let empty_round_trip = FrozenIntervalSet::<u64>::empty()
        .try_to_int_set(zero_cap)
        .expect("empty interval set fits max_members = 0");
    assert!(empty_round_trip.is_empty());
}

fn verify_char_surrogate_gap_round_trip() {
    for policy in POLICIES {
        let seam_chars =
            FrozenIntSet::try_from_iter(['\u{D7FF}', '\u{E000}'], policy).expect("valid chars");
        let intervals = FrozenIntervalSet::from_int_set(&seam_chars);
        assert_eq!(
            intervals.interval_count(),
            1,
            "adjacent scalar values across UTF-16 surrogate gap must coalesce into one span"
        );
        assert_eq!(intervals.boundary_count(), 2);
        assert_eq!(intervals.closed_intervals(), vec![('\u{D7FF}', '\u{E000}')]);
        assert_eq!(intervals.count(), 2);

        let rebuilt = intervals
            .try_to_int_set(IntBridgePolicy::new(16, policy))
            .expect("2 members fit max_members = 16");
        assert_eq!(rebuilt, seam_chars);
        assert_eq!(rebuilt.cardinality(), 2);
        assert_eq!(
            rebuilt.encoded_values().collect::<Vec<u32>>(),
            vec![0xD7FF, 0xE000],
            "zero UTF-16 surrogates (0xD800..=0xDFFF) may be emitted"
        );

        let mut expected_chars: Vec<char> = vec!['\0'];
        expected_chars.extend('\u{D7F0}'..='\u{D7FF}');
        expected_chars.extend('\u{E000}'..='\u{E010}');
        expected_chars.push(char::MAX);
        let wide_set = FrozenIntSet::try_from_iter(expected_chars.iter().copied(), policy)
            .expect("all explicit policies accept the valid wide character set");
        let wide_iv = FrozenIntervalSet::from_int_set(&wide_set);
        assert_eq!(wide_iv.interval_count(), 3);
        assert_eq!(wide_iv.count(), expected_chars.len() as u128);
        let wide_back = wide_iv
            .try_to_int_set(IntBridgePolicy::new(128, policy))
            .unwrap();
        assert_eq!(wide_back, wide_set);
        assert!(
            wide_back
                .encoded_values()
                .all(|code| !(0xD800..=0xDFFF).contains(&code))
        );
    }

    let direct = FrozenIntervalSet::<char>::of('\u{D7FE}'..='\u{E001}');
    let direct_ints = direct
        .try_to_int_set(IntBridgePolicy::with_max_members(4))
        .expect("exact 4 Unicode scalar values");
    assert_eq!(
        direct_ints.iter().collect::<Vec<_>>(),
        vec!['\u{D7FE}', '\u{D7FF}', '\u{E000}', '\u{E001}']
    );
    assert_eq!(
        direct.try_to_int_set(IntBridgePolicy::with_max_members(3)),
        Err(IntBridgeError::MemberLimitExceeded { max_members: 3 })
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct EvenU16(u16);

impl Domain for EvenU16 {}

impl WordCodec for EvenU16 {
    type Word = u32;

    fn encode(&self) -> u32 {
        u32::from(self.0)
    }

    fn decode(word: &u32) -> Option<Self> {
        let raw = u16::try_from(*word).ok()?;
        (raw % 2 == 0).then_some(Self(raw))
    }
}

impl OrderedDomain for EvenU16 {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for EvenU16 {
    fn succ(&self) -> Option<Self> {
        self.0.checked_add(2).map(Self)
    }
}

impl DiscreteDomain for EvenU16 {
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(2).map(Self)
    }
}

impl LowerBounded for EvenU16 {
    fn least() -> Self {
        Self(0)
    }
}

impl UpperBounded for EvenU16 {
    fn greatest() -> Self {
        Self(65_534)
    }
}

fn verify_sparse_domains_and_sparse_u64() {
    for policy in POLICIES {
        let sparse_u64 = FrozenIntSet::try_from_iter([0_u64, 2, 4], policy).unwrap();
        let iv_u64 = FrozenIntervalSet::from_int_set(&sparse_u64);
        assert_eq!(iv_u64.closed_intervals(), vec![(0, 0), (2, 2), (4, 4)]);
        let back_u64 = iv_u64
            .try_to_int_set(IntBridgePolicy::new(3, policy))
            .unwrap();
        assert_eq!(back_u64, sparse_u64);

        let even_members = [EvenU16(0), EvenU16(2), EvenU16(4)];
        let even_ints = FrozenIntSet::try_from_iter(even_members, policy).unwrap();
        let even_iv = FrozenIntervalSet::from_int_set(&even_ints);
        assert_eq!(even_iv.interval_count(), 1);
        assert_eq!(even_iv.closed_intervals(), vec![(EvenU16(0), EvenU16(4))]);
        let even_back = even_iv
            .try_to_int_set(IntBridgePolicy::new(3, policy))
            .expect("exact domain member count is 3, even though word span is 5");
        assert_eq!(even_back, even_ints);
        assert_eq!(even_back.iter().collect::<Vec<_>>(), even_members);
    }
}

fn verify_u64_max_singleton_and_extrema_runs() {
    fn expected_repr(policy: IntSetPolicy) -> IntSetRepr {
        match policy.backend() {
            frost_integer::integer::IntSetBackend::Sorted => IntSetRepr::Sorted,
            frost_integer::integer::IntSetBackend::Dense => IntSetRepr::Dense,
            frost_integer::integer::IntSetBackend::Roaring => IntSetRepr::Roaring,
            frost_integer::integer::IntSetBackend::Chunked => IntSetRepr::Chunked,
            _ => unreachable!("explicit forced policy"),
        }
    }

    for policy in POLICIES {
        let max_set = FrozenIntSet::try_from_iter([u64::MAX], policy).unwrap();
        assert_eq!(max_set.representation(), expected_repr(policy));
        let max_iv: FrozenIntervalSet<u64> = (&max_set).into();
        assert_eq!(max_iv.closed_intervals(), vec![(u64::MAX, u64::MAX)]);
        assert_eq!(max_iv.boundary_count(), 1);
        let max_back = (&max_iv)
            .try_freeze_with(IntBridgePolicy::new(1, policy))
            .unwrap();
        assert_eq!(max_back, max_set);
        assert_eq!(max_back.representation(), expected_repr(policy));

        let tail_members: Vec<u64> = (u64::MAX - 4_500..=u64::MAX).collect();
        let tail_set = FrozenIntSet::try_from_iter(tail_members, policy).unwrap();
        assert_eq!(tail_set.representation(), expected_repr(policy));
        let tail_iv = FrozenIntervalSet::from(tail_set.clone());
        assert_eq!(tail_iv.interval_count(), 1);
        assert_eq!(
            tail_iv.closed_intervals(),
            vec![(u64::MAX - 4_500, u64::MAX)]
        );
        let tail_back = tail_iv
            .clone()
            .try_freeze_with(IntBridgePolicy::new(4_501, policy))
            .unwrap();
        assert_eq!(tail_back, tail_set);

        let rejected = tail_iv
            .clone()
            .try_freeze_with(IntBridgePolicy::new(4_500, policy))
            .expect_err("4,501 members must exceed max_members = 4,500");
        assert_eq!(
            rejected.error,
            IntBridgeError::MemberLimitExceeded { max_members: 4_500 }
        );
        assert_eq!(rejected.into_input(), tail_iv);
    }

    for policy in [
        IntSetPolicy::sorted(),
        IntSetPolicy::roaring(),
        IntSetPolicy::chunked(),
    ] {
        let extrema = FrozenIntSet::try_from_iter([0_u64, u64::MAX], policy).unwrap();
        let extrema_iv = FrozenIntervalSet::from_int_set(&extrema);
        assert_eq!(
            extrema_iv.closed_intervals(),
            vec![(0, 0), (u64::MAX, u64::MAX)]
        );
        let extrema_back = extrema_iv
            .try_to_int_set(IntBridgePolicy::new(2, policy))
            .unwrap();
        assert_eq!(extrema_back, extrema);
    }

    let extrema_iv = FrozenIntervalSet::<u64>::from_intervals([0..=0, u64::MAX..=u64::MAX]);
    let dense_err = extrema_iv
        .try_to_int_set(IntBridgePolicy::new(
            2,
            IntSetPolicy::dense().with_dense_budget(64),
        ))
        .expect_err("full u64 span must exceed 64-byte dense budget");
    assert!(matches!(
        dense_err,
        IntBridgeError::IntSet(IntSetError::DenseBudgetExceeded { .. })
    ));
}

bounded_domain!(Celsius(i16) in -40..=125);

fn verify_proptest_differential_bridge_round_trip() {
    let mut runner = TestRunner::default();
    let strategy = (
        prop::collection::vec(-200_i16..=200_i16, 0..80),
        prop::collection::vec(-40_i16..=125_i16, 0..80),
    );
    runner
        .run(&strategy, |(raw, celsius_raw)| {
            let oracle: BTreeSet<i16> = raw.iter().copied().collect();
            let expected: Vec<i16> = oracle.iter().copied().collect();

            for in_policy in POLICIES {
                let int_set = FrozenIntSet::try_from_iter(raw.iter().copied(), in_policy).unwrap();
                let iv_set = FrozenIntervalSet::from_int_set(&int_set);
                prop_assert_eq!(iv_set.iter().collect::<Vec<_>>(), expected.as_slice());
                prop_assert_eq!(iv_set.count(), expected.len() as u128);

                for out_policy in POLICIES {
                    let round_trip = iv_set
                        .try_to_int_set(IntBridgePolicy::new(expected.len(), out_policy))
                        .unwrap();
                    prop_assert_eq!(&round_trip, &int_set);
                }
                if !expected.is_empty() {
                    let too_small = iv_set.try_to_int_set(
                        IntBridgePolicy::with_max_members(expected.len() - 1)
                            .with_set_policy(in_policy),
                    );
                    prop_assert_eq!(
                        too_small,
                        Err(IntBridgeError::MemberLimitExceeded {
                            max_members: expected.len() - 1,
                        })
                    );
                }
            }

            let celsius_vals: Vec<Celsius> = celsius_raw
                .into_iter()
                .map(|v| Celsius::new(v).unwrap())
                .collect();
            let celsius_oracle: BTreeSet<Celsius> = celsius_vals.iter().copied().collect();
            let celsius_int: FrozenIntSet<Celsius> = celsius_vals.into_iter().collect();
            let celsius_iv = FrozenIntervalSet::from_int_set(&celsius_int);
            prop_assert_eq!(
                celsius_iv.iter().collect::<Vec<_>>(),
                celsius_oracle.into_iter().collect::<Vec<_>>()
            );
            let celsius_back = celsius_iv
                .try_to_int_set(IntBridgePolicy::with_max_members(256))
                .unwrap();
            prop_assert_eq!(celsius_back, celsius_int);
            Ok(())
        })
        .expect("differential integer-interval bridge proptest must pass");
}

fn verify_freeze_with_intervals_plan() {
    use frost_core::FreezeWith;
    use frost_interval::Intervals;

    let chars: FrozenIntSet<char> = ['\u{D7FF}', '\u{E000}'].into_iter().collect();
    let expected = FrozenIntervalSet::from_int_set(&chars);
    let from_ref = (&chars).freeze_with(Intervals);
    let from_owned = chars.freeze_with(Intervals);
    assert_eq!(from_ref, expected);
    assert_eq!(from_owned, expected);
    assert_eq!(from_owned.interval_count(), 1);
    assert_eq!(from_owned.count(), 2);
}

/// Minimal libtest-compatible CLI handling for `harness = false` test binaries
/// so `cargo nextest` (`--list --format terse`, `--ignored`, `--exact`) and
/// `cargo test` (no arguments) both run cleanly without spawning libtest
/// threads under `#[global_allocator]`.
fn should_run(test_name: &str) -> bool {
    let mut list = false;
    let mut ignored = false;
    let mut exact = false;
    let mut after_double_dash = false;
    let mut filters: Vec<String> = Vec::new();
    let mut skips: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        if after_double_dash {
            filters.push(arg);
            continue;
        }
        if let Some(skip) = arg.strip_prefix("--skip=") {
            skips.push(skip.to_owned());
            continue;
        }
        match arg.as_str() {
            "--" => after_double_dash = true,
            "--list" => list = true,
            "--ignored" => ignored = true,
            "--exact" => exact = true,
            "--skip" => {
                if let Some(skip) = args.next() {
                    skips.push(skip);
                }
            }
            "--format" | "--color" | "--test-threads" | "--logfile" => {
                let _ = args.next();
            }
            flag if flag.starts_with('-') => {}
            _ => filters.push(arg),
        }
    }

    let matches_pattern = |pattern: &str| {
        if exact {
            pattern == test_name
        } else {
            test_name.contains(pattern)
        }
    };
    let selected = !skips.iter().any(|skip| matches_pattern(skip))
        && (filters.is_empty() || filters.iter().any(|filter| matches_pattern(filter)));

    if list {
        if !ignored && selected {
            println!("{test_name}: test");
        }
        return false;
    }
    !ignored && selected
}

fn main() {
    if !should_run("int_bridge") {
        return;
    }
    verify_zero_alloc_u64_all_rejection_and_positive_alloc_controls();
    verify_char_surrogate_gap_round_trip();
    verify_sparse_domains_and_sparse_u64();
    verify_u64_max_singleton_and_extrema_runs();
    verify_freeze_with_intervals_plan();
    verify_proptest_differential_bridge_round_trip();
}
