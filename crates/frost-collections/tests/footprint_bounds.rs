//! Deterministic retained-space and operation-count bounds on fixed workloads.
//! The frozen integer and interval baselines run with `std,int-set,interval`.
//! Enable all features to include the prefix, MPHF, succinct and LPM workloads.
//! Run the same fixtures under both Cargo test and Cargo test with `--release`.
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

#[cfg(any(
    feature = "succinct",
    feature = "mphf",
    feature = "prefix",
    feature = "lpm"
))]
fn check_retained(workload: &'static str, measured: usize, ceiling: usize) {
    let measured = FootprintReport {
        workload,
        retained_bytes: measured as u128,
        bound_bytes: ceiling as u128,
        rank_bytes: 0,
    };
    measured.check().unwrap();
    let at_limit = FootprintReport {
        retained_bytes: measured.bound_bytes,
        ..measured
    };
    assert!(at_limit.shifted(-1).check().is_ok());
    assert!(at_limit.check().is_ok());
    assert!(at_limit.shifted(1).check().is_err());
}

/// E5 calibrated Elias-Fano sizes include the retained shared storage.
#[cfg(feature = "succinct")]
#[test]
fn e5_elias_fano_calibrated_footprint_bounds() {
    use frost::succinct::FrozenEliasFanoSet;
    use frost_test_support::exotic_workloads::{
        elias_fano_seam_8k_span_32767, monotone_gap16, monotone_gap256,
    };

    for (name, corpus, low_bits, hundredths) in [
        ("gap16", monotone_gap16(), 4, 680),
        ("gap256", monotone_gap256(), 8, 1080),
        ("seam", elias_fano_seam_8k_span_32767(), 1, 485),
    ] {
        assert_eq!(corpus.keys.len(), 8192, "{name}");
        if name == "seam" {
            assert_eq!(corpus.span, 32767);
        }
        let set = FrozenEliasFanoSet::try_from_sorted_unique(corpus.keys).unwrap();
        assert_eq!(set.low_bits(), low_bits, "{name}");
        let retained = size_of_val(&set) + set.heap_bytes();
        check_retained(name, retained, hundredths * set.len() / 800);
    }

    // Clustered 8,192-key corpus (128 tight 64-key bursts separated by 2^32 jumps):
    // retained bytes (`size_of_val + heap_bytes`) must stay within 3.85 + l bits/key.
    let mut clustered_keys = Vec::with_capacity(8_192);
    for cluster in 0..128_u64 {
        let origin = cluster * (1_u64 << 32);
        for offset in 0..64_u64 {
            clustered_keys.push(origin + offset * 3);
        }
    }
    let clustered = FrozenEliasFanoSet::try_from_sorted_unique(clustered_keys).unwrap();
    assert_eq!(clustered.low_bits(), 25, "clustered");
    let clustered_hundredths = 385 + (clustered.low_bits() as usize) * 100;
    let clustered_retained = size_of_val(&clustered) + clustered.heap_bytes();
    check_retained(
        "clustered",
        clustered_retained,
        clustered_hundredths * clustered.len() / 800,
    );
}

/// Check all rank positions and both select polarities on the prescribed runs.
#[cfg(feature = "succinct")]
#[test]
fn e5_rank_select_footprint_and_probe_bounds() {
    use frost::succinct::{FrozenRankSelectBitSet, ProbeCounts};
    use frost_test_support::exotic_workloads::{
        BITSET_UNIVERSE_1M, BITSET_UNIVERSE_256K, dense_long_one_runs_bitset,
        sparse_long_zero_runs_bitset,
    };

    let cap = u64::from(u32::MAX);
    assert_eq!(
        frost::succinct::RankSelectLayout::for_universe(cap)
            .unwrap()
            .universe_len,
        u32::MAX
    );
    assert_eq!(
        frost::succinct::RankSelectLayout::for_universe(cap + 1)
            .unwrap_err()
            .universe_len,
        cap + 1
    );

    for universe in [BITSET_UNIVERSE_256K, BITSET_UNIVERSE_1M] {
        for corpus in [
            sparse_long_zero_runs_bitset(universe),
            dense_long_one_runs_bitset(universe),
        ] {
            let bits =
                FrozenRankSelectBitSet::try_from_words(universe, corpus.words.clone()).unwrap();
            assert_eq!(bits.cardinality(), corpus.ones_count);
            assert_eq!(bits.count_zeros(), corpus.zeros_count);
            let retained = size_of_val(&bits) + bits.heap_bytes();
            check_retained("rank/select long runs", retained, 5 * universe / 32);
            let mut ones = 0;
            let mut zeros = 0;
            for pos in 0..universe {
                let mut probes = ProbeCounts::default();
                assert_eq!(bits.rank1_counted(pos, &mut probes), ones);
                assert!(probes.total() <= 9, "rank1({pos}): {}", probes.total());
                let mut probes = ProbeCounts::default();
                assert_eq!(bits.rank0_counted(pos, &mut probes), zeros);
                assert!(probes.total() <= 9, "rank0({pos}): {}", probes.total());
                let is_one = corpus.words[pos / 64] & (1_u64 << (pos % 64)) != 0;
                let mut probes = ProbeCounts::default();
                let selected = if is_one {
                    bits.select1_counted(ones, &mut probes)
                } else {
                    bits.select0_counted(zeros, &mut probes)
                };
                assert_eq!(selected, Some(pos));
                assert!(probes.total() <= 20, "select at {pos}: {}", probes.total());
                ones += usize::from(is_one);
                zeros += usize::from(!is_one);
            }
        }
    }
}

/// Only MPHF index bytes count toward the bits-per-key limit.
#[cfg(feature = "mphf")]
#[test]
fn e5_mphf_index_footprint_bounds() {
    use frost::mphf::FrozenMphfMap;
    use frost_test_support::exotic_workloads::{random_u64_1k, random_u64_100k};

    for (corpus, count, tenths) in [
        (random_u64_1k(), 1000, 45),
        (random_u64_100k(), 100_000, 38),
    ] {
        assert_eq!(corpus.keys.len(), count);
        let entries = corpus.keys.into_iter().zip(0u32..).collect();
        let map = FrozenMphfMap::try_from_unique_entries(entries).unwrap();
        assert_eq!(map.len(), count);
        check_retained(
            "random u64 MPHF index",
            map.index_retained_bytes(),
            tenths * count / 80,
        );
    }
}

/// The prefix set is compared with an owned boxed slice and its strings.
#[cfg(feature = "prefix")]
#[test]
fn e5_prefix_urn_footprint_bound() {
    use frost::prefix::FrozenPrefixSet;
    use frost_test_support::exotic_workloads::hierarchical_urn_8k;

    let corpus = hierarchical_urn_8k();
    assert_eq!(corpus.keys.len(), 8192);
    let baseline: Box<[String]> = corpus
        .keys
        .iter()
        .map(|key| key.as_str().to_owned())
        .collect();
    let baseline_bytes = size_of::<Box<[String]>>()
        + baseline.len() * size_of::<String>()
        + baseline.iter().map(String::capacity).sum::<usize>();
    let set = FrozenPrefixSet::try_from_sorted_unique(corpus.keys).unwrap();
    check_retained(
        "hierarchical URNs",
        set.retained_bytes(),
        55 * baseline_bytes / 100,
    );
}

/// Include the map value and map header in the canonical IPv4 BGP bound.
#[cfg(feature = "lpm")]
#[test]
fn e5_lpm_bgp_footprint_bound() {
    use frost::lpm::{FrozenLpmMap, Ipv4Net};
    use frost_test_support::exotic_workloads::ipv4_bgp_10k_overlapping;
    use std::net::Ipv4Addr;

    let corpus = ipv4_bgp_10k_overlapping();
    assert_eq!(corpus.rules.len(), 10000);
    let entries = corpus
        .rules
        .into_iter()
        .map(|((bits, len), value)| (Ipv4Net::new(Ipv4Addr::from_bits(bits), len).unwrap(), value))
        .collect();
    let map = FrozenLpmMap::try_from_entries(entries).unwrap();
    assert_eq!(map.len(), 10000);
    let retained = size_of_val(&map) + map.heap_bytes();
    check_retained("overlapping IPv4 BGP rules", retained, 45 * map.len());
}

#[cfg(feature = "mphf")]
#[test]
fn static_function_discards_keys_within_index_budget() {
    use frost::mphf::FrozenStaticFunc;
    use frost_test_support::exotic_workloads::{random_u64_1k, random_u64_100k};
    for (corpus, count, tenths) in [
        (random_u64_1k(), 1000, 45),
        (random_u64_100k(), 100_000, 38),
    ] {
        let function =
            FrozenStaticFunc::try_from_entries(corpus.keys.into_iter().zip(0u32..).collect())
                .unwrap();
        assert_eq!(function.len(), count);
        assert_eq!(function.key_retained_bytes(), 0);
        check_retained(
            "static function index",
            function.index_retained_bytes(),
            tenths * count / 80,
        );
        eprintln!(
            "static function n={count}: {} index bits/key, zero retained key bytes",
            function.index_bits_per_key()
        );
    }
}

#[cfg(feature = "filter")]
#[test]
fn filters_meet_footprint_and_error_bounds() {
    use frost::filter::{
        BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
        FrozenXor16,
    };
    use frost::read::MayContain;
    use frost_test_support::exotic_workloads::{
        FilterU64Corpus, filter_random_u64_4k_q1m, filter_random_u64_4k_q100k,
        filter_random_u64_100k_q1m, filter_random_u64_100k_q100k,
    };
    use frost_test_support::fpr_bounds::{
        BLOCKED_BLOOM_10_BOUNDS, BLOCKED_BLOOM_12_BOUNDS, FUSE8_BOUNDS, FUSE16_BOUNDS, FprBounds,
        XOR8_BOUNDS, XOR16_BOUNDS,
    };

    fn check(
        filter: &impl MayContain<u64>,
        bits: f64,
        corpus: &FilterU64Corpus,
        bounds: FprBounds,
    ) {
        let count = corpus.keys.len();
        assert!(bounds.accepts_build_len(count));
        assert_eq!(filter.exact_len(), count);
        assert_eq!(corpus.absent_queries.len(), bounds.query_len);
        let missed = corpus
            .keys
            .iter()
            .filter(|k| !filter.may_contain(k))
            .count();
        let spurious = corpus
            .absent_queries
            .iter()
            .filter(|k| filter.may_contain(k))
            .count();
        eprintln!(
            "{} n={count}: {bits:.5} bits/key, FN={missed}, FP={spurious}/{}",
            bounds.name, bounds.query_len
        );
        bounds.assert_valid(missed, spurious, bits);
    }

    let corpus8 = filter_random_u64_100k_q100k();
    let fuse = FrozenBinaryFuse8::try_from_keys(corpus8.keys.clone()).unwrap();
    check(&fuse, fuse.bits_per_key(), &corpus8, FUSE8_BOUNDS);
    for (bits, bounds) in [(10, BLOCKED_BLOOM_10_BOUNDS), (12, BLOCKED_BLOOM_12_BOUNDS)] {
        let bloom = FrozenBlockedBloom::try_from_keys(
            corpus8.keys.clone(),
            BlockedBloomConfig::bits_per_key(bits).unwrap(),
        )
        .unwrap();
        assert_eq!(Some(bloom.probe_count()), bounds.hash_probes);
        check(&bloom, bloom.bits_per_key(), &corpus8, bounds);
    }
    for corpus in [filter_random_u64_4k_q100k(), corpus8] {
        let xor = FrozenXor8::try_from_keys(corpus.keys.clone()).unwrap();
        check(&xor, xor.bits_per_key(), &corpus, XOR8_BOUNDS);
    }

    let corpus16 = filter_random_u64_100k_q1m();
    let fuse = FrozenBinaryFuse16::try_from_keys(corpus16.keys.clone()).unwrap();
    check(&fuse, fuse.bits_per_key(), &corpus16, FUSE16_BOUNDS);
    for corpus in [filter_random_u64_4k_q1m(), corpus16] {
        let xor = FrozenXor16::try_from_keys(corpus.keys.clone()).unwrap();
        check(&xor, xor.bits_per_key(), &corpus, XOR16_BOUNDS);
    }
}
