//! Parameterized P0 contract conformance suite for `frost-filter`
//! (`FrozenBinaryFuse8`, `FrozenBinaryFuse16`, `FrozenXor8`, `FrozenXor16`,
//! `FrozenBlockedBloom`, `BlockedBloomConfig`, and `Prefiltered<F, C>`).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, btree_map};
use std::error::Error as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::__private::sealed;
use frost_core::SnapshotValue;
use frost_core::read::{
    BatchContains, BatchValueRef, ElementType, Elements, Entries, Len, LookupRef, MapTypes,
    MayContain, SetContains, SetGet, ValueRef,
};
use frost_filter::{
    BlockedBloomConfig, FilterError, FilterPolicy, FrozenBinaryFuse8, FrozenBinaryFuse16,
    FrozenBlockedBloom, FrozenXor8, FrozenXor16, PrefilterError, Prefiltered,
};
use frost_test_support::contracts::policy::assert_invalid_fpr_targets_rejected;
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope};
use frost_test_support::fpr_bounds::{ConstantHashKey, XOR8_BOUNDS};
use frost_test_support::trackers::DropTracked;
use frost_test_support::{
    assert_amq, assert_frost_batch, assert_frost_iter, assert_frost_read, assert_frost_reclaim,
    assert_frost_rejected, assert_frost_value, assert_prefiltered,
};

type AllPrimitives = (
    u8,
    u16,
    u32,
    u64,
    u128,
    usize,
    i8,
    i16,
    i32,
    i64,
    i128,
    isize,
);

/// Unified test filter enum so `assert_prefiltered!` exercises an
/// always-positive filter, a real `FrozenBinaryFuse8`, AND a move-only
/// incomplete filter under a single `PF` type.
#[derive(Debug)]
enum ContractTestFilter {
    AlwaysPositive(usize),
    RealFuse8(FrozenBinaryFuse8<String>),
    Incomplete(#[allow(dead_code)] DropTracked<u32>),
}

impl<Q: core::hash::Hash + ?Sized> MayContain<Q> for ContractTestFilter
where
    String: core::borrow::Borrow<Q>,
{
    fn may_contain(&self, query: &Q) -> bool {
        match self {
            Self::AlwaysPositive(_) => true,
            Self::RealFuse8(f) => f.may_contain(query),
            Self::Incomplete(_) => false,
        }
    }
    fn false_positive_bound(&self) -> f64 {
        match self {
            Self::AlwaysPositive(_) => 1.0,
            Self::RealFuse8(f) => f.false_positive_bound(),
            Self::Incomplete(_) => 0.0,
        }
    }
    fn exact_len(&self) -> usize {
        match self {
            Self::AlwaysPositive(n) => *n,
            Self::RealFuse8(f) => f.exact_len(),
            Self::Incomplete(_) => 0,
        }
    }
}
impl sealed::SnapshotValue for ContractTestFilter {}
impl SnapshotValue for ContractTestFilter {}

/// Exact frozen test container over `BTreeMap<String, V>` implementing all
/// Frost read/batch traits plus an atomic query counter to verify zero-query
/// batch mismatch guards.
#[derive(Debug)]
struct ExactStore<V> {
    data: BTreeMap<String, V>,
    reads: Arc<AtomicUsize>,
    _token: Option<DropTracked<u32>>,
}

impl<V> ExactStore<V> {
    fn from_pairs(pairs: impl IntoIterator<Item = (String, V)>) -> Self {
        Self {
            data: pairs.into_iter().collect(),
            reads: Arc::new(AtomicUsize::new(0)),
            _token: None,
        }
    }

    fn from_pairs_with_token(
        pairs: impl IntoIterator<Item = (String, V)>,
        token: DropTracked<u32>,
    ) -> Self {
        Self {
            data: pairs.into_iter().collect(),
            reads: Arc::new(AtomicUsize::new(0)),
            _token: Some(token),
        }
    }
}

impl<V> sealed::SnapshotValue for ExactStore<V> {}
impl<V> SnapshotValue for ExactStore<V> {}
impl<V> Len for ExactStore<V> {
    fn len(&self) -> usize {
        self.data.len()
    }
}
impl<V> ElementType for ExactStore<V> {
    type Item = String;
}
impl<V> Elements for ExactStore<V> {
    type Iter<'a>
        = btree_map::Keys<'a, String, V>
    where
        V: 'a;
    fn elements(&self) -> Self::Iter<'_> {
        self.data.keys()
    }
}
impl<V> MapTypes for ExactStore<V> {
    type Key = String;
    type Value = V;
}
impl<V> Entries for ExactStore<V> {
    type Iter<'a>
        = btree_map::Iter<'a, String, V>
    where
        V: 'a;
    fn entries(&self) -> Self::Iter<'_> {
        self.data.iter()
    }
}
impl<V> SetContains<str> for ExactStore<V> {
    fn contains(&self, query: &str) -> bool {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.data.contains_key(query)
    }
}
impl<V> BatchContains<str> for ExactStore<V> {}
impl<V> SetGet<str> for ExactStore<V> {
    fn get(&self, query: &str) -> Option<&String> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.data.get_key_value(query).map(|(k, _)| k)
    }
}
impl<V> ValueRef<str> for ExactStore<V> {
    type Value = V;
    fn get_ref(&self, query: &str) -> Option<&V> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.data.get(query)
    }
}
impl<V> BatchValueRef<str> for ExactStore<V> {}
impl<V> LookupRef<str> for ExactStore<V> {
    fn get_key_value(&self, query: &str) -> Option<(&String, &V)> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.data.get_key_value(query)
    }
}

#[test]
fn filter_binary_fuse8_and_fuse16_amq_and_value_contracts() {
    let absent: Vec<u64> = (10_000_u64..10_256).collect();
    for n in BOUNDARY_SIZES {
        let mut members: Vec<u64> = (0..n as u64).map(|i| i * 31 + 7).collect();
        if n >= 2 {
            // Include duplicate build keys to confirm distinct exact_len counting.
            members.push(members[0]);
        }

        assert_amq!(
            scope: ContractScope::new("FrozenBinaryFuse8", "default"),
            members: &members,
            absent: &absent,
            fpr_envelope: None,
            build: |ks: &[u64]| FrozenBinaryFuse8::try_from_keys(ks.to_vec()).expect("fuse8"),
            exact_len: FrozenBinaryFuse8::exact_len,
            trait_exact_len: <FrozenBinaryFuse8<u64> as MayContain<u64>>::exact_len,
            may_contain: |f: &FrozenBinaryFuse8<u64>, k: &u64| f.may_contain(k),
            trait_may_contain: <FrozenBinaryFuse8<u64> as MayContain<u64>>::may_contain,
        );

        assert_amq!(
            scope: ContractScope::new("FrozenBinaryFuse16", "default"),
            members: &members,
            absent: &absent,
            fpr_envelope: None,
            build: |ks: &[u64]| FrozenBinaryFuse16::try_from_keys(ks.to_vec()).expect("fuse16"),
            exact_len: FrozenBinaryFuse16::exact_len,
            trait_exact_len: <FrozenBinaryFuse16<u64> as MayContain<u64>>::exact_len,
            may_contain: |f: &FrozenBinaryFuse16<u64>, k: &u64| f.may_contain(k),
            trait_may_contain: <FrozenBinaryFuse16<u64> as MayContain<u64>>::may_contain,
        );
    }

    // Exercise Debug, Clone, is_empty, slots, retained_bytes, bits_per_key, false_positive_bound,
    // and colliding-hash distinct keys (`ConstantHashKey`).
    let empty8 = FrozenBinaryFuse8::<u64>::try_from_keys(vec![]).expect("empty8");
    let empty16 = FrozenBinaryFuse16::<u64>::try_from_keys(vec![]).expect("empty16");
    assert!(empty8.is_empty() && empty8.slots() == 0 && empty8.bits_per_key() == 0.0);
    assert!(empty16.is_empty() && empty16.slots() == 0 && empty16.bits_per_key() == 0.0);
    assert_eq!(empty8.false_positive_bound(), 0.0);
    assert_eq!(empty16.false_positive_bound(), 0.0);

    let full8 = FrozenBinaryFuse8::try_from_keys((0_u64..17).collect()).expect("full8");
    let full16 = FrozenBinaryFuse16::try_from_keys((0_u64..17).collect()).expect("full16");
    assert!(
        !full8.is_empty()
            && full8.slots() > 0
            && full8.retained_bytes() > 0
            && full8.bits_per_key() > 0.0
    );
    assert!(
        !full16.is_empty()
            && full16.slots() > 0
            && full16.retained_bytes() > 0
            && full16.bits_per_key() > 0.0
    );
    assert_eq!(
        full8.false_positive_bound(),
        <FrozenBinaryFuse8<u64> as MayContain<u64>>::false_positive_bound(&full8)
    );
    assert_eq!(
        full16.false_positive_bound(),
        <FrozenBinaryFuse16<u64> as MayContain<u64>>::false_positive_bound(&full16)
    );

    assert_frost_value!(
        scope: ContractScope::new("FrozenBinaryFuse8", "default"),
        original: &full8,
        observe: |f: &FrozenBinaryFuse8<u64>| (f.exact_len(), f.slots(), (0_u64..17).all(|k| f.may_contain(&k))),
        mutate_clone: None::<fn(&mut FrozenBinaryFuse8<u64>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: ContractScope::new("FrozenBinaryFuse8", "default"),
        empty: Some(&empty8),
        nonempty: &full8,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenBinaryFuse8"));
        },
        flags: [debug],
    );
    assert_frost_value!(
        scope: ContractScope::new("FrozenBinaryFuse16", "default"),
        empty: Some(&empty16),
        nonempty: &full16,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenBinaryFuse16"));
        },
        flags: [debug],
    );

    let colliding = vec![
        ConstantHashKey::new(1_u32),
        ConstantHashKey::new(2),
        ConstantHashKey::new(1),
        ConstantHashKey::new(3),
    ];
    let col_fuse = FrozenBinaryFuse8::try_from_keys(colliding).expect("colliding fuse8");
    assert_eq!(col_fuse.exact_len(), 3);
    for id in [1_u32, 2, 3] {
        assert!(col_fuse.may_contain(&ConstantHashKey::new(id)));
    }
}

#[test]
fn filter_xor8_and_xor16_amq_calibrated_and_value_contracts() {
    let absent: Vec<u64> = (20_000_u64..20_256).collect();
    for n in BOUNDARY_SIZES {
        let mut members: Vec<u64> = (0..n as u64).map(|i| i * 37 + 11).collect();
        if n >= 2 {
            members.push(members[0]);
        }

        assert_amq!(
            scope: ContractScope::new("FrozenXor8", "default"),
            members: &members,
            absent: &absent,
            fpr_envelope: None,
            build: |ks: &[u64]| FrozenXor8::try_from_keys(ks.to_vec()).expect("xor8"),
            exact_len: FrozenXor8::exact_len,
            trait_exact_len: <FrozenXor8<u64> as MayContain<u64>>::exact_len,
            may_contain: |f: &FrozenXor8<u64>, k: &u64| f.may_contain(k),
            trait_may_contain: <FrozenXor8<u64> as MayContain<u64>>::may_contain,
        );

        assert_amq!(
            scope: ContractScope::new("FrozenXor16", "default"),
            members: &members,
            absent: &absent,
            fpr_envelope: None,
            build: |ks: &[u64]| FrozenXor16::try_from_keys(ks.to_vec()).expect("xor16"),
            exact_len: FrozenXor16::exact_len,
            trait_exact_len: <FrozenXor16<u64> as MayContain<u64>>::exact_len,
            may_contain: |f: &FrozenXor16<u64>, k: &u64| f.may_contain(k),
            trait_may_contain: <FrozenXor16<u64> as MayContain<u64>>::may_contain,
        );
    }

    // Calibrated §6.2 FPR + bits_per_key check on `FrozenXor8` at `n = 4_000, Q = 100_000`.
    let cal_members: Vec<u64> = (0_u64..4_000).collect();
    let cal_absent: Vec<u64> = (1_000_000_u64..1_100_000).collect();
    let cal_filter = FrozenXor8::try_from_keys(cal_members.clone()).expect("xor8 calibrated");
    let bpk = cal_filter.bits_per_key();
    assert_amq!(
        scope: ContractScope::new("FrozenXor8", "calibrated_4k"),
        members: &cal_members,
        absent: &cal_absent,
        fpr_envelope: Some((XOR8_BOUNDS, bpk)),
        build: |ks: &[u64]| FrozenXor8::try_from_keys(ks.to_vec()).expect("xor8"),
        exact_len: FrozenXor8::exact_len,
        trait_exact_len: <FrozenXor8<u64> as MayContain<u64>>::exact_len,
        may_contain: |f: &FrozenXor8<u64>, k: &u64| f.may_contain(k),
        trait_may_contain: <FrozenXor8<u64> as MayContain<u64>>::may_contain,
    );

    let empty8 = FrozenXor8::<u64>::try_from_keys(vec![]).expect("empty xor8");
    let empty16 = FrozenXor16::<u64>::try_from_keys(vec![]).expect("empty xor16");
    let full16 = FrozenXor16::try_from_keys((0_u64..17).collect()).expect("full16");
    assert_frost_value!(
        scope: ContractScope::new("FrozenXor8", "default"),
        empty: Some(&empty8),
        nonempty: &cal_filter,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenXor8"));
        },
        flags: [debug],
    );
    assert_frost_value!(
        scope: ContractScope::new("FrozenXor16", "default"),
        empty: Some(&empty16),
        nonempty: &full16,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenXor16"));
        },
        flags: [debug],
    );
    assert_frost_value!(
        scope: ContractScope::new("FrozenXor16", "default"),
        original: &full16,
        observe: |f: &FrozenXor16<u64>| (f.exact_len(), f.slots()),
        mutate_clone: None::<fn(&mut FrozenXor16<u64>)>,
        flags: [clone],
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn filter_blocked_bloom_amq_invalid_fpr_unattainable_and_hash_primitives() {
    let scope = ContractScope::new("FrozenBlockedBloom", "default");

    // Reject all 8 invalid FPR targets (0.0, -0.0, -0.1, 1.0, 1.1, NaN, +inf, -inf).
    assert_invalid_fpr_targets_rejected(&scope, BlockedBloomConfig::target_fpr);
    assert_eq!(
        BlockedBloomConfig::bits_per_key(0),
        Err(FilterError::InvalidBitsPerKey)
    );

    let cfg10 = BlockedBloomConfig::bits_per_key(10).expect("10 bpk");
    let absent: Vec<u64> = (30_000_u64..30_256).collect();
    for n in BOUNDARY_SIZES {
        let mut members: Vec<u64> = (0..n as u64).map(|i| i * 41 + 3).collect();
        if n >= 2 {
            members.push(members[0]);
        }
        assert_amq!(
            scope: scope.clone(),
            members: &members,
            absent: &absent,
            fpr_envelope: None,
            build: |ks: &[u64]| FrozenBlockedBloom::try_from_keys(ks.to_vec(), cfg10).expect("bloom"),
            exact_len: FrozenBlockedBloom::exact_len,
            trait_exact_len: <FrozenBlockedBloom<u64> as MayContain<u64>>::exact_len,
            may_contain: |f: &FrozenBlockedBloom<u64>, k: &u64| f.may_contain(k),
            trait_may_contain: <FrozenBlockedBloom<u64> as MayContain<u64>>::may_contain,
        );
    }

    // Target-FPR success + unattainable rejection with lossless `!Clone` recovery.
    let target_ok = BlockedBloomConfig::target_fpr(0.02).expect("valid fpr");
    let built_target = FrozenBlockedBloom::try_from_keys((0_u64..64).collect(), target_ok)
        .expect("target fpr 0.02 attainable");
    assert!(built_target.false_positive_bound() <= 0.02);
    assert_eq!(
        built_target.false_positive_bound(),
        <FrozenBlockedBloom<u64> as MayContain<u64>>::false_positive_bound(&built_target)
    );
    assert!(built_target.block_count() >= 1);
    assert!(built_target.probe_count() >= 1);
    assert!(built_target.retained_bytes() > 0);
    assert!(built_target.bits_per_key() > 0.0);

    let empty_bloom = FrozenBlockedBloom::<u64>::try_from_keys(vec![], cfg10).expect("empty");
    assert_eq!(empty_bloom.block_count(), 0);
    assert_eq!(empty_bloom.probe_count(), 0);
    assert_eq!(empty_bloom.bits_per_key(), 0.0);
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_bloom),
        nonempty: &built_target,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenBlockedBloom"));
        },
        flags: [debug],
    );

    // Unattainable FPR (below 64-bit collision allowance) must reject losslessly with `!Clone` recovery.
    let tiny_target = BlockedBloomConfig::target_fpr(1e-25).expect("valid float");
    assert_frost_rejected!(
        scope: scope.clone(),
        step: "bloom_unattainable_fpr_collision",
        fresh: |tracker| {
            let keys = vec![tracker.track(1_u64), tracker.track(2_u64), tracker.track(3_u64)];
            (keys, vec![1_u64, 2, 3])
        },
        try_build: |ks: Vec<DropTracked<u64>>| FrozenBlockedBloom::try_from_keys(ks, tiny_target),
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err: &FilterError| {
            assert_eq!(*err, FilterError::TargetFprUnattainable);
        },
        identities: |v: &Vec<DropTracked<u64>>| v.iter().map(|t| *t.value()).collect(),
        retry: |recovered: Vec<DropTracked<u64>>, _tracker| {
            let built = FrozenBlockedBloom::try_from_keys(recovered, cfg10)?;
            assert_eq!(built.exact_len(), 3);
            Ok::<_, frost_core::Rejected<_, FilterError>>(built)
        },
    );

    // Unattainable FPR via probe-count saturation (`probes == 512`):
    // With 1_000 distinct keys, Poisson block overload keeps `modeled_bound` well above
    // `1e-15` (which is above `collision_allowance(1_000) ~= 5.4e-17`) across all
    // doubling steps until `probes == 512` triggers `TargetFprUnattainable`.
    let tight_target = BlockedBloomConfig::target_fpr(1e-15).expect("valid float");
    let many_keys: Vec<u64> = (0_u64..1_000).collect();
    let sat_err = FrozenBlockedBloom::try_from_keys_with_policy(
        many_keys,
        tight_target,
        FilterPolicy::new().with_seed(0x99),
    )
    .expect_err("saturation must reject");
    assert_eq!(sat_err.error, FilterError::TargetFprUnattainable);
    assert_eq!(sat_err.into_input().len(), 1_000);

    // Exercise ALL 12 integer primitive `Hasher::write_*` paths in `frost-filter/src/hash.rs`
    // including signed/unsigned min/max extremes!
    let prim_keys: Vec<AllPrimitives> = vec![
        (
            u8::MIN,
            u16::MIN,
            u32::MIN,
            u64::MIN,
            u128::MIN,
            usize::MIN,
            i8::MIN,
            i16::MIN,
            i32::MIN,
            i64::MIN,
            i128::MIN,
            isize::MIN,
        ),
        (
            u8::MAX,
            u16::MAX,
            u32::MAX,
            u64::MAX,
            u128::MAX,
            usize::MAX,
            i8::MAX,
            i16::MAX,
            i32::MAX,
            i64::MAX,
            i128::MAX,
            isize::MAX,
        ),
        (0, 1, 2, 3, 4, 5, -1, -2, -3, -4, -5, -6),
        (
            42, 420, 4_200, 42_000, 420_000, 42, -42, -420, -4_200, -42_000, -420_000, -42,
        ),
    ];
    let prim_bloom =
        FrozenBlockedBloom::try_from_keys(prim_keys.clone(), cfg10).expect("prim bloom");
    let prim_fuse = FrozenBinaryFuse8::try_from_keys(prim_keys.clone()).expect("prim fuse");
    for k in &prim_keys {
        assert!(prim_bloom.may_contain(k));
        assert!(prim_fuse.may_contain(k));
    }
}

#[test]
#[allow(clippy::too_many_lines, clippy::result_large_err)]
fn prefiltered_set_and_map_contracts() {
    let set_scope = ContractScope::new("PrefilteredSet", "default");
    let map_scope = ContractScope::new("PrefilteredMap", "default");

    let map_members: Vec<(String, u32)> = vec![
        ("alpha".into(), 10),
        ("beta".into(), 20),
        ("gamma".into(), 30),
        ("delta".into(), 40),
    ];
    let absent: Vec<String> = vec!["epsilon".into(), "zeta".into(), "eta".into()];

    // Checked Prefiltered map contract (`assert_prefiltered!`): always-positive filter,
    // real BinaryFuse8 filter, and lossless `!Clone` rejection of an incomplete filter.
    assert_prefiltered!(
        scope: map_scope.clone(),
        members: &map_members,
        absent: &absent,
        build_always_positive: |ms: &[(String, u32)]| {
            let exact = ExactStore::from_pairs(ms.iter().cloned());
            let filter = ContractTestFilter::AlwaysPositive(exact.len());
            Prefiltered::try_from_map_parts_checked(filter, exact).expect("always positive")
        },
        build_real: |ms: &[(String, u32)]| {
            let exact = ExactStore::from_pairs(ms.iter().cloned());
            let keys: Vec<String> = ms.iter().map(|(k, _)| k.clone()).collect();
            let filter = ContractTestFilter::RealFuse8(
                FrozenBinaryFuse8::try_from_keys(keys).expect("fuse8"),
            );
            Prefiltered::try_from_map_parts_checked(filter, exact).expect("real")
        },
        lookup: |pf: &Prefiltered<ContractTestFilter, ExactStore<u32>>, k: &String| {
            pf.get_ref(k.as_str()).copied()
        },
        trait_lookup: |pf: &Prefiltered<ContractTestFilter, ExactStore<u32>>, k: &String| {
            let v = <Prefiltered<_, _> as ValueRef<str>>::get_ref(pf, k.as_str()).copied();
            let kv = <Prefiltered<_, _> as LookupRef<str>>::get_key_value(pf, k.as_str())
                .map(|(_, &val)| val);
            assert_eq!(v, kv);
            v
        },
        make_incomplete_pair: |tracker| {
            let bad_filter = ContractTestFilter::Incomplete(tracker.track(1_u32));
            let exact = ExactStore::from_pairs_with_token(
                [("k".to_owned(), 99_u32)],
                tracker.track(2_u32),
            );
            (bad_filter, exact)
        },
        try_from_incomplete: |bad, exact| {
            Prefiltered::try_from_map_parts_checked(bad, exact).map_err(|rej| {
                let ((f, e), err) = rej.into_parts();
                assert_eq!(err, PrefilterError::MissingExactKey);
                assert!(err.source().is_none());
                assert_ne!(err.to_string(), "");
                (err, f, e)
            })
        },
    );

    // Real FrozenBinaryFuse8-backed Prefiltered map (`try_build_map`, `iter`, `batch`).
    let exact_map = ExactStore::from_pairs(map_members.iter().cloned());
    let map_reads = Arc::clone(&exact_map.reads);
    let pf_map = Prefiltered::try_build_map(exact_map, FrozenBinaryFuse8::try_from_keys)
        .expect("try_build_map");
    assert!(format!("{pf_map:?}").contains("Prefiltered"));
    assert_eq!(pf_map.filter().exact_len(), 4);
    assert_eq!(pf_map.inner().len(), 4);
    assert_eq!(pf_map.len(), 4);
    assert!(!pf_map.is_empty());
    assert_eq!(pf_map.get_key_value("absent"), None);

    let mut expected_entries = map_members.clone();
    expected_entries.sort();
    assert_frost_iter!(
        scope: map_scope.clone(),
        step: "prefiltered_map_entries",
        model: &expected_entries,
        make_iter: || pf_map.entries().map(|(k, &v)| (k.clone(), v)),
        flags: [back, exact, fused],
    );

    let oracle_map: BTreeMap<&str, u32> =
        map_members.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let queries = vec!["alpha", "absent", "delta", "alpha", "nope"];
    let s0 = 11_u32;
    let s1 = 22_u32;
    assert_frost_batch!(
        scope: map_scope,
        method: "get_ref_batch",
        receiver: &&pf_map,
        queries: &queries,
        scalar: |m: &&Prefiltered<FrozenBinaryFuse8<String>, ExactStore<u32>>, q: &&str| {
            m.get_ref(*q).copied()
        },
        batch: |m: &&Prefiltered<FrozenBinaryFuse8<String>, ExactStore<u32>>,
                qs: &[&str],
                out: &mut [Option<&u32>]| {
            m.get_ref_batch(qs, out);
        },
        trait_batch: |m: &&Prefiltered<FrozenBinaryFuse8<String>, ExactStore<u32>>,
                      qs: &[&str],
                      out: &mut [Option<&u32>]| {
            <Prefiltered<_, _> as BatchValueRef<str>>::get_ref_batch(*m, qs, out);
        },
        oracle: |_idx, q: &&str| oracle_map.get(*q).copied(),
        fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0 } else { &s1 }); len],
        snapshot_slot: |slot| slot.map(|r| (std::ptr::from_ref(r) as usize, *r)),
        project_out: |slot| slot.copied(),
        query_count: || map_reads.load(Ordering::Relaxed),
    );

    // Real FrozenBlockedBloom-backed Prefiltered set (`read`, `batch`, `reclaim`, `SetGet`).
    let cfg = BlockedBloomConfig::bits_per_key(10).expect("cfg");
    let set_fixtures: Vec<(&str, Vec<String>)> = vec![
        ("empty", vec![]),
        ("singleton", vec!["one".into()]),
        ("triple", vec!["c".into(), "a".into(), "b".into()]),
    ];
    assert_frost_read!(
        scope: set_scope.clone(),
        fixtures: &set_fixtures,
        build: |xs: &Vec<String>| {
            let exact = ExactStore::from_pairs(xs.iter().cloned().map(|k| (k, ())));
            Prefiltered::try_build_set(exact, |ks| FrozenBlockedBloom::try_from_keys(ks, cfg))
                .expect("try_build_set")
        },
        oracle: |xs: &Vec<String>| xs.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect(),
        len: |p: &Prefiltered<FrozenBlockedBloom<String>, ExactStore<()>>| p.len(),
        trait_len: <Prefiltered<FrozenBlockedBloom<String>, ExactStore<()>> as Len>::len,
        is_empty: |p: &Prefiltered<FrozenBlockedBloom<String>, ExactStore<()>>| p.is_empty(),
        trait_is_empty: <Prefiltered<FrozenBlockedBloom<String>, ExactStore<()>> as Len>::is_empty,
        observe: |p: &Prefiltered<FrozenBlockedBloom<String>, ExactStore<()>>| {
            p.elements().cloned().collect()
        },
        normalize: |v| v,
    );

    let exact_set = ExactStore::from_pairs(
        ["alpha", "beta", "gamma"]
            .into_iter()
            .map(|k| (k.to_owned(), ())),
    );
    let set_reads = Arc::clone(&exact_set.reads);
    let pf_set =
        Prefiltered::try_build_set(exact_set, FrozenXor8::try_from_keys).expect("xor8 set");
    assert_eq!(
        SetGet::get(&pf_set, "alpha").map(String::as_str),
        Some("alpha")
    );
    assert_eq!(SetGet::get(&pf_set, "missing"), None);
    let set_queries = vec!["alpha", "missing", "gamma", "alpha"];
    let set_oracle: BTreeSet<&str> = ["alpha", "beta", "gamma"].into_iter().collect();
    assert_frost_batch!(
        scope: set_scope.clone(),
        method: "contains_ref_batch",
        receiver: &pf_set,
        queries: &set_queries,
        scalar: |s: &Prefiltered<FrozenXor8<String>, ExactStore<()>>, q: &&str| {
            let i = s.contains(*q);
            let t = <Prefiltered<_, _> as SetContains<str>>::contains(s, *q);
            assert_eq!(i, t);
            i
        },
        batch: |s: &Prefiltered<FrozenXor8<String>, ExactStore<()>>,
                qs: &[&str],
                out: &mut [bool]| {
            s.contains_ref_batch(qs, out);
        },
        trait_batch: |s: &Prefiltered<FrozenXor8<String>, ExactStore<()>>,
                      qs: &[&str],
                      out: &mut [bool]| {
            <Prefiltered<_, _> as BatchContains<str>>::contains_ref_batch(s, qs, out);
        },
        oracle: |_idx, q: &&str| set_oracle.contains(*q),
        fresh_slots: |len, pass| vec![pass == 1; len],
        snapshot_slot: |slot: &bool| *slot,
        project_out: |slot: &bool| *slot,
        query_count: || set_reads.load(Ordering::Relaxed),
    );

    // Reclaim contract (`K`) on `Prefiltered::into_inner` with tracked values.
    assert_frost_reclaim!(
        scope: set_scope,
        fresh: |tracker| {
            let exact = ExactStore::from_pairs([
                ("x".to_owned(), tracker.track(1_u32)),
                ("y".to_owned(), tracker.track(2_u32)),
            ]);
            (ContractTestFilter::AlwaysPositive(2), exact)
        },
        seal: |(filter, exact)| Prefiltered::try_from_map_parts_checked(filter, exact).expect("seal"),
        reclaim: Prefiltered::into_inner,
        observe_raw: |(_, exact): &(ContractTestFilter, ExactStore<DropTracked<u32>>)| {
            exact
                .entries()
                .map(|(k, v)| (k.clone(), *v.value()))
                .collect::<Vec<_>>()
        },
        observe_sealed: |pf: &Prefiltered<ContractTestFilter, ExactStore<DropTracked<u32>>>| {
            pf.entries()
                .map(|(k, v)| (k.clone(), *v.value()))
                .collect::<Vec<_>>()
        },
        identity_raw: |_| None,
        identity_sealed: |_| None,
        expected_drops: 2,
    );

    // Exercise `try_build_set` / `try_build_map` error paths (`FilterBuild` and `MissingExactKey`).
    let fail_set = ExactStore::from_pairs([("a".to_owned(), ())]);
    let fb_err = Prefiltered::try_build_set(fail_set, |ks| {
        FrozenBlockedBloom::try_from_keys(ks, BlockedBloomConfig::target_fpr(1e-25).expect("valid"))
    })
    .expect_err("FilterBuild error");
    assert_eq!(
        fb_err.error,
        PrefilterError::FilterBuild(FilterError::TargetFprUnattainable)
    );
    assert!(fb_err.error.source().is_some());
    assert_eq!(fb_err.into_input().len(), 1);

    let fail_map = ExactStore::from_pairs([("a".to_owned(), 1_u32)]);
    let miss_err = Prefiltered::try_build_map(fail_map, |_ks| {
        Ok(FrozenXor8::<String>::try_from_keys(vec![]).expect("empty xor8"))
    })
    .expect_err("MissingExactKey from builder");
    assert_eq!(miss_err.error, PrefilterError::MissingExactKey);
    assert_eq!(miss_err.into_input().len(), 1);
}
