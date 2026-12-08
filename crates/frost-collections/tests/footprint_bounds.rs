//! Deterministic space bounds from the binding footprint table: exact
//! `FrozenIntSet<u64>` payloads, zero rank bytes and dense-cap boundaries on
//! three fixed workloads, and the `FrozenIntervalSet` retain bound.
//!
//! Each bound is checked below, at and above its inclusive limit. Workloads
//! use fixed seeds and fixed layouts, so results are identical in debug and
//! `--release`:
//! - `cargo test -p frost-collections --test footprint_bounds --features std,int-set,interval --locked`
//! - `cargo test -p frost-collections --test footprint_bounds --features std,int-set,interval --release --locked`
#![forbid(unsafe_code)]
#![cfg(all(feature = "std", feature = "int-set", feature = "interval"))]

use frost::integer::{
    FrozenIntSet, IntRankRepr, IntRankedKeys, IntRankedPolicy, IntSetError, IntSetPolicy,
    IntSetRepr,
};
use frost::interval::FrozenIntervalSet;

/// The retained-slack bound of a collapsed `FrozenIntervalSet`, in bytes.
const RETAIN_SLACK_BYTES: u128 = 256;

/// One measured footprint and the inclusive bound it is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FootprintReport {
    /// Workload and structure, for failure messages.
    workload: &'static str,
    /// Measured retained bytes.
    retained_bytes: u128,
    /// Measured rank-directory bytes.
    rank_bytes: u128,
    /// Inclusive upper bound on `retained_bytes`.
    bound_bytes: u128,
}

impl FootprintReport {
    /// `Ok` when the retained bytes are at or below the inclusive bound.
    fn check(self) -> Result<Self, String> {
        if self.retained_bytes <= self.bound_bytes {
            Ok(self)
        } else {
            Err(format!(
                "{}: {} retained bytes exceed the inclusive bound of {}",
                self.workload, self.retained_bytes, self.bound_bytes
            ))
        }
    }

    /// The same report with `retained_bytes` moved by `delta`, for boundary
    /// controls on a measured report.
    fn shifted(self, delta: i128) -> Self {
        let retained = i128::try_from(self.retained_bytes).expect("fixture bytes fit i128") + delta;
        Self {
            retained_bytes: u128::try_from(retained).expect("controls stay non-negative"),
            ..self
        }
    }
}

/// A fixed-seed `SplitMix64` generator: identical on every target and build.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Keys of one workload, strictly ascending.
struct Workload {
    name: &'static str,
    keys: Vec<u64>,
}

/// `random16`: 4,096 keys with a mean stride near 16 (steps 2 to 30).
/// `two_clusters`: two runs of 2,048 even codes, 4 Mi codes apart.
/// `outlier`: 4,095 consecutive codes and one code 16 Mi codes above them.
fn workloads() -> [Workload; 3] {
    let mut rng = SplitMix64(0x1616_1616);
    let mut cursor = 16_u64;
    let random16 = (0..4_096)
        .map(|_| {
            cursor += 2 + rng.next() % 29;
            cursor
        })
        .collect();
    let base = 1_u64 << 20;
    let two_clusters = (0..2_048)
        .map(|i| base + i * 2)
        .chain((0..2_048).map(|i| base + (1 << 22) + i * 2))
        .collect();
    let start = 1_u64 << 30;
    let outlier = (start..start + 4_095).chain([start + (1 << 24)]).collect();
    [
        Workload {
            name: "random16",
            keys: random16,
        },
        Workload {
            name: "two_clusters",
            keys: two_clusters,
        },
        Workload {
            name: "outlier",
            keys: outlier,
        },
    ]
}

/// Payload bytes of the dense window over `keys`: 64-bit words from the
/// first key rounded down to a multiple of 64 through the last key.
fn dense_cap(keys: &[u64]) -> u128 {
    let low = u128::from(keys[0] & !63);
    let high = u128::from(*keys.last().expect("workloads are nonempty"));
    ((high - low) / 64 + 1) * 8
}

fn bytes(value: Option<usize>) -> u128 {
    u128::try_from(value.expect("sorted and dense payloads are contiguous")).expect("fits u128")
}

fn budget(cap: u128) -> usize {
    usize::try_from(cap).expect("fixture caps fit usize")
}

/// Sorted payloads are exactly eight bytes per key, a dense payload is exactly
/// its window, and neither a set nor its ranked projection adds rank bytes.
#[test]
fn int_set_workloads_retain_exact_payloads_and_zero_rank_bytes() {
    for Workload { name, keys } in workloads() {
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{name}");
        let count = u128::try_from(keys.len()).expect("fits u128");
        let cap = dense_cap(&keys);

        let sorted = FrozenIntSet::try_from_iter(keys.iter().copied(), IntSetPolicy::sorted())
            .expect("sorted storage has no budget");
        assert_eq!(sorted.representation(), IntSetRepr::Sorted, "{name}");
        assert_eq!(sorted.cardinality(), u64::try_from(keys.len()).unwrap());
        let sorted_report = FootprintReport {
            workload: name,
            retained_bytes: bytes(sorted.contiguous_payload_bytes()),
            rank_bytes: 0,
            bound_bytes: count * 8,
        };
        assert_eq!(sorted_report.retained_bytes, count * 8, "{name}");
        assert_eq!(u128::from(sorted.payload_bytes()), count * 8, "{name}");

        let dense_policy = IntSetPolicy::dense().with_dense_budget(budget(cap));
        let dense = FrozenIntSet::try_from_iter(keys.iter().copied(), dense_policy)
            .expect("the window fits a budget of its own size");
        assert_eq!(dense.representation(), IntSetRepr::Dense, "{name}");
        assert_eq!(bytes(dense.contiguous_payload_bytes()), cap, "{name}");
        assert_eq!(u128::from(dense.payload_bytes()), cap, "{name}");

        // A sorted ranked key set stores no rank directory, and its key-set
        // projection shares the stored codes with no added bytes.
        let ranked = IntRankedKeys::try_from_keys(keys.clone(), IntRankedPolicy::sorted())
            .expect("sorted ranked keys have no budget");
        assert_eq!(ranked.rank_repr(), IntRankRepr::SortedZeroCost, "{name}");
        let projected = ranked.keys_set();
        let rank_report = FootprintReport {
            rank_bytes: u128::try_from(ranked.rank_bytes()).expect("fits u128"),
            retained_bytes: bytes(projected.contiguous_payload_bytes()),
            ..sorted_report
        };
        assert_eq!(rank_report.rank_bytes, 0, "{name}");
        assert_eq!(
            rank_report.retained_bytes, sorted_report.retained_bytes,
            "{name}"
        );
        assert_eq!(rank_report.check(), Ok(rank_report));
        assert_eq!(projected, sorted, "{name}");
    }
}

/// Verifies `cap - 1` rejection with intact input and `cap` / `cap + 1`
/// acceptance plus zero-copy storage-sharing projection parity for one forced
/// ranked layout.
fn assert_ranked_layout_cap(
    name: &'static str,
    entries: &[(u64, u8)],
    layout_policy: IntRankedPolicy,
    rank_repr: IntRankRepr,
    set_repr: IntSetRepr,
    price: frost::integer::IntRankedPrice,
) {
    assert!(
        price.is_eligible(),
        "{name} {rank_repr:?} eligible unbounded"
    );
    let ranked_cap = price.total_bytes();
    assert_eq!(
        ranked_cap,
        price.storage_bytes() + price.rank_bytes(),
        "{name} {rank_repr:?} exact total"
    );
    assert!(ranked_cap > 0, "{name} {rank_repr:?} nonempty");

    let below_policy = layout_policy.with_total_budget(budget(ranked_cap - 1));
    let rejected = IntRankedKeys::try_from_entries(entries.to_vec(), below_policy)
        .expect_err("total budget cap - 1 must reject");
    assert_eq!(
        rejected.error,
        IntSetError::BudgetExceeded {
            required_bytes: ranked_cap,
            max_bytes: budget(ranked_cap - 1),
        },
        "{name} {rank_repr:?} cap - 1"
    );
    assert_eq!(
        rejected.into_input(),
        entries,
        "{name} {rank_repr:?} cap - 1 returns input intact"
    );

    for limit in [ranked_cap, ranked_cap + 1] {
        let (ranked, values) = IntRankedKeys::try_from_entries(
            entries.to_vec(),
            layout_policy.with_total_budget(budget(limit)),
        )
        .unwrap_or_else(|err| panic!("{name} {rank_repr:?} cap {limit}: {:?}", err.error));
        assert_eq!(values.len(), entries.len(), "{name} {rank_repr:?}");
        assert_eq!(ranked.rank_repr(), rank_repr, "{name} budget {limit}");
        assert_eq!(ranked.representation(), set_repr, "{name} budget {limit}");
        assert_eq!(
            u128::try_from(ranked.rank_bytes()).expect("fits u128"),
            price.rank_bytes(),
            "{name} {rank_repr:?} rank_bytes matches priced rank_bytes"
        );
        let projected = ranked.keys_set();
        assert!(
            ranked.shares_storage_with(&projected),
            "{name} {rank_repr:?} zero-copy projection"
        );
        assert_eq!(projected.representation(), set_repr, "{name} {rank_repr:?}");
        assert_eq!(
            projected.payload_bytes(),
            ranked.payload_bytes(),
            "{name} {rank_repr:?} projection adds zero rank or storage bytes"
        );
        let projected_payload = u128::from(projected.payload_bytes());
        match rank_repr {
            IntRankRepr::SortedZeroCost | IntRankRepr::DenseSuperblocks => {
                assert_eq!(
                    projected_payload,
                    price.storage_bytes(),
                    "{name} {rank_repr:?} payload equals priced storage_bytes"
                );
            }
            IntRankRepr::ChunkedDirectory => {
                assert!(
                    projected_payload > 0 && projected_payload <= price.storage_bytes(),
                    "{name} chunked container payload ({projected_payload}) fits priced storage ({})",
                    price.storage_bytes()
                );
            }
            _ => unreachable!("all three forced rank layouts are covered"),
        }
        let ranked_report = FootprintReport {
            workload: name,
            retained_bytes: price.storage_bytes() + price.rank_bytes(),
            rank_bytes: u128::try_from(ranked.rank_bytes()).expect("fits u128"),
            bound_bytes: limit,
        };
        assert_eq!(ranked_report.check(), Ok(ranked_report));
    }
}

/// Verifies priced ranked total-budget boundaries (`cap - 1` / `cap` / `cap + 1`)
/// across `SortedZeroCost`, `DenseSuperblocks`, and `ChunkedDirectory` (`design/05` §6.2).
fn assert_ranked_total_budget_bounds(name: &'static str, keys: &[u64]) {
    let entries: Vec<(u64, u8)> = keys.iter().map(|&key| (key, 1)).collect();
    let unbounded = IntRankedPolicy::auto()
        .with_dense_budget(usize::MAX)
        .with_total_budget(usize::MAX);
    let prices = IntRankedKeys::price_entries(&entries, unbounded)
        .expect("unbounded ranked pricing succeeds for all workloads");
    for (layout_policy, rank_repr, set_repr) in [
        (
            IntRankedPolicy::sorted(),
            IntRankRepr::SortedZeroCost,
            IntSetRepr::Sorted,
        ),
        (
            IntRankedPolicy::dense().with_dense_budget(usize::MAX),
            IntRankRepr::DenseSuperblocks,
            IntSetRepr::Dense,
        ),
        (
            IntRankedPolicy::chunked(),
            IntRankRepr::ChunkedDirectory,
            IntSetRepr::Chunked,
        ),
    ] {
        assert_ranked_layout_cap(
            name,
            &entries,
            layout_policy,
            rank_repr,
            set_repr,
            prices.price(rank_repr),
        );
    }
}

/// A dense budget one byte below the window rejects it with the exact
/// required size; the window itself and one byte more admit it. Also checks
/// ranked total-budget boundaries across all three forced rank layouts.
#[test]
fn int_set_dense_cap_is_exact_below_at_and_above() {
    for Workload { name, keys } in workloads() {
        let cap = dense_cap(&keys);
        let count = u128::try_from(keys.len()).expect("fits u128");

        let below = IntSetPolicy::dense().with_dense_budget(budget(cap - 1));
        assert_eq!(
            FrozenIntSet::try_from_iter(keys.iter().copied(), below).err(),
            Some(IntSetError::DenseBudgetExceeded {
                required_bytes: cap,
                max_bytes: budget(cap - 1),
            }),
            "{name} cap - 1"
        );
        for limit in [cap, cap + 1] {
            let policy = IntSetPolicy::dense().with_dense_budget(budget(limit));
            let set = FrozenIntSet::try_from_iter(keys.iter().copied(), policy)
                .unwrap_or_else(|error| panic!("{name} cap {limit}: {error:?}"));
            let report = FootprintReport {
                workload: name,
                retained_bytes: bytes(set.contiguous_payload_bytes()),
                rank_bytes: 0,
                bound_bytes: limit,
            };
            assert_eq!(report.retained_bytes, cap, "{name} budget {limit}");
            assert_eq!(report.check(), Ok(report));
            assert_eq!(set.limits().max_dense_bytes(), budget(limit));
        }

        // Automatic planning with Roaring disabled: below the cap the window
        // is never chosen; at the cap it is chosen exactly when it is cheaper
        // than sorted storage (window + 24 < 8 * keys + 16).
        let automatic = |limit: u128| {
            let policy = IntSetPolicy::auto()
                .with_dense_budget(budget(limit))
                .with_roaring_partition_limit(0);
            FrozenIntSet::try_from_iter(keys.iter().copied(), policy)
                .expect("automatic planning always has a sorted fallback")
                .representation()
        };
        let dense_pays = cap + 24 < count * 8 + 16;
        assert_eq!(
            automatic(cap - 1),
            IntSetRepr::Sorted,
            "{name} auto cap - 1"
        );
        for limit in [cap, cap + 1] {
            let expected = if dense_pays {
                IntSetRepr::Dense
            } else {
                IntSetRepr::Sorted
            };
            assert_eq!(automatic(limit), expected, "{name} auto budget {limit}");
        }

        assert_ranked_total_budget_bounds(name, &keys);
    }
    // The three workloads cover both automatic outcomes.
    let outcomes: Vec<bool> = workloads()
        .iter()
        .map(|workload| {
            dense_cap(&workload.keys) + 24 < u128::try_from(workload.keys.len()).unwrap() * 8 + 16
        })
        .collect();
    assert_eq!(outcomes, [true, false, false]);
}

/// 100,000 contiguous intervals collapse to one run whose retained storage is
/// within 256 bytes of a set built from that run; the inclusive bound accepts
/// 255 and 256 bytes of slack and rejects 257.
#[test]
fn interval_set_retain_slack_is_bounded_below_at_and_above() {
    let collapsed = FrozenIntervalSet::from_intervals((1..=100_000_u64).map(|i| i..i + 1));
    let reference = FrozenIntervalSet::of(1..100_001_u64);
    assert_eq!(collapsed, reference);
    assert_eq!(collapsed.interval_count(), 1);
    let single_run = u128::try_from(reference.heap_bytes()).expect("fits u128");
    assert_eq!(single_run, 2 * 8, "one run stores two u64 boundaries");

    let measured = FootprintReport {
        workload: "FrozenIntervalSet retain (100,000 -> 1 run)",
        retained_bytes: u128::try_from(collapsed.heap_bytes()).expect("fits u128"),
        rank_bytes: 0,
        bound_bytes: single_run + RETAIN_SLACK_BYTES,
    };
    assert_eq!(measured.check(), Ok(measured));
    assert_eq!(
        measured.retained_bytes, single_run,
        "exact-length storage keeps no slack"
    );

    let at_bound = measured.shifted(i128::try_from(RETAIN_SLACK_BYTES).unwrap());
    assert_eq!(at_bound.retained_bytes, measured.bound_bytes);
    assert!(at_bound.shifted(-1).check().is_ok(), "below the bound");
    assert!(at_bound.check().is_ok(), "at the bound");
    let above = at_bound.shifted(1).check();
    assert_eq!(
        above,
        Err(format!(
            "FrozenIntervalSet retain (100,000 -> 1 run): {} retained bytes exceed the inclusive bound of {}",
            measured.bound_bytes + 1,
            measured.bound_bytes
        )),
        "above the bound"
    );
}
