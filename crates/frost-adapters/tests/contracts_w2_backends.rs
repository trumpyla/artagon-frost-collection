//! Parameterized contract conformance and differential backend parity suite for
//! Wave W2 `ADR-0033` opt-in backends (`rapidhash-4`, `foldhash-0_2`, `rpds-1`,
//! and `hashbrown-0_17`).
#![forbid(unsafe_code)]

#[cfg(any(feature = "rapidhash-4", feature = "foldhash-0_2"))]
mod hasher_support {
    use core::hash::Hasher;

    /// Verify every individual `Hasher::write_*` method and a mixed write
    /// sequence against an independent upstream reference hasher so a no-op or
    /// misrouted forwarding method cannot hide behind same-wrapper comparisons.
    pub(crate) fn assert_hasher_matches_upstream<H1: Hasher, H2: Hasher>(
        make_frost: impl Fn() -> H1,
        make_upstream: impl Fn() -> H2,
    ) {
        macro_rules! check_single {
            ($op:expr) => {{
                let mut f = make_frost();
                let mut u = make_upstream();
                let op: fn(&mut dyn Hasher) = $op;
                op(&mut f);
                op(&mut u);
                assert_eq!(f.finish(), u.finish());
            }};
        }
        check_single!(|h| h.write(&[]));
        check_single!(|h| h.write(b"frost-parity"));
        check_single!(|h| h.write(&[0x5A_u8; 320]));
        check_single!(|h| h.write_u8(0x11));
        check_single!(|h| h.write_u16(0x2233));
        check_single!(|h| h.write_u32(0x4455_6677));
        check_single!(|h| h.write_u64(0x8899_AABB_CCDD_EEFF));
        check_single!(|h| h.write_u128(0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10));
        check_single!(|h| h.write_usize(0x1234_5678));
        check_single!(|h| h.write_i8(-7));
        check_single!(|h| h.write_i16(-1234));
        check_single!(|h| h.write_i32(-123_456));
        check_single!(|h| h.write_i64(-9_876_543_210));
        check_single!(|h| h.write_i128(-1_234_567_890_123_456_789));
        check_single!(|h| h.write_isize(-42));
        // Mixed sequence across all methods.
        let mut f = make_frost();
        let mut u = make_upstream();
        for h in [(&mut f as &mut dyn Hasher), (&mut u as &mut dyn Hasher)] {
            h.write(b"hdr");
            h.write_u8(0xAB);
            h.write_u16(0xCDEF);
            h.write_u32(0x1357_9BDF);
            h.write_u64(0x2468_ACE0_FDB9_7531);
            h.write_u128(0xDEAD_BEEF_CAFE_BABE_0123_4567_89AB_CDEF);
            h.write_usize(0x55AA_33CC);
            h.write_i8(-99);
            h.write_i16(-32000);
            h.write_i32(-1_000_000);
            h.write_i64(-42_000_000_000);
            h.write_i128(-999_999_999_999_999_999);
            h.write_isize(-77);
            h.write(&[0xE5_u8; 97]);
        }
        assert_eq!(f.finish(), u.finish());
    }

    /// Drive every primitive and byte-slice `Hasher` method so deterministic
    /// output, streaming behavior, and coverage cover all forwarding paths.
    pub(crate) fn exercise_all_hasher_writes<H: Hasher + Clone + core::fmt::Debug>(
        mut hasher: H,
    ) -> u64 {
        let debug_str = format!("{hasher:?}");
        assert_ne!(debug_str, "");
        hasher.write(&[]);
        hasher.write(b"frost");
        hasher.write(&[0x5A_u8; 320]);
        hasher.write_u8(0x11);
        hasher.write_u16(0x2233);
        hasher.write_u32(0x4455_6677);
        hasher.write_u64(0x8899_AABB_CCDD_EEFF);
        hasher.write_u128(0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10);
        hasher.write_usize(0x1234_5678);
        hasher.write_i8(-7);
        hasher.write_i16(-1234);
        hasher.write_i32(-123_456);
        hasher.write_i64(-9_876_543_210);
        hasher.write_i128(-1_234_567_890_123_456_789);
        hasher.write_isize(-42);
        let cloned = hasher.clone();
        let h1 = hasher.finish();
        let h2 = cloned.finish();
        assert_eq!(h1, h2);
        h1
    }
}

// ============================================================================
// Rapidhash (`rapidhash-4`) contracts & FrozenHash{Set,Map} parity
// ============================================================================

#[cfg(feature = "rapidhash-4")]
mod rapidhash_contracts {
    use core::hash::BuildHasher;
    use core::mem::size_of;
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    use frost_adapters::read::{Elements, Entries, Len, LookupRef, SetContains, SetGet};
    use frost_adapters::{
        RapidBuildHasher, RapidHasher, RapidQualityBuildHasher, RapidQualityHasher,
    };
    use frost_stored::family::{FrozenHashMap, FrozenHashSet};
    use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, TaggedKey};
    use frost_test_support::{assert_backend_differential_parity, assert_frost_value};

    use super::hasher_support::{assert_hasher_matches_upstream, exercise_all_hasher_writes};

    #[test]
    fn rapidhash_builders_determinism_value_and_write_paths() {
        assert_eq!(size_of::<RapidBuildHasher>(), size_of::<u64>());
        assert_eq!(size_of::<RapidQualityBuildHasher>(), size_of::<u64>());

        let fixed_fast = RapidBuildHasher::fixed();
        let seed_zero_fast = RapidBuildHasher::with_seed(0);
        let seed_alt_fast = RapidBuildHasher::with_seed(0x9E37_79B9_7F4A_7C15);
        assert_eq!(fixed_fast.seed(), 0);
        assert_eq!(seed_alt_fast.seed(), 0x9E37_79B9_7F4A_7C15);

        assert_frost_value!(
            scope: ContractScope::new("rapid_build_hasher", "rapidhash-4"),
            a: &fixed_fast,
            equal: &seed_zero_fast,
            different: &seed_alt_fast,
            flags: [eq, hash],
        );
        assert_frost_value!(
            scope: ContractScope::new("rapid_build_hasher", "rapidhash-4"),
            empty: Some(&fixed_fast),
            nonempty: &seed_alt_fast,
            check_debug: |_is_empty, compact, pretty| {
                assert!(compact.contains("RapidBuildHasher"));
                assert!(pretty.contains("RapidBuildHasher"));
            },
            flags: [debug],
        );

        let h_fast_a = exercise_all_hasher_writes(fixed_fast.build_hasher());
        let h_fast_b = exercise_all_hasher_writes(RapidHasher::with_seed(0));
        let h_fast_alt = exercise_all_hasher_writes(seed_alt_fast.build_hasher());
        assert_eq!(h_fast_a, h_fast_b);
        assert_ne!(h_fast_a, h_fast_alt);

        // Quality avalanche builder and hasher.
        let fixed_q = RapidQualityBuildHasher::fixed();
        let seed_zero_q = RapidQualityBuildHasher::with_seed(0);
        let seed_alt_q = RapidQualityBuildHasher::with_seed(42);
        assert_eq!(fixed_q.seed(), 0);
        assert_eq!(seed_alt_q.seed(), 42);

        assert_frost_value!(
            scope: ContractScope::new("rapid_quality_build_hasher", "rapidhash-4"),
            a: &fixed_q,
            equal: &seed_zero_q,
            different: &seed_alt_q,
            flags: [eq, hash],
        );
        assert_frost_value!(
            scope: ContractScope::new("rapid_quality_build_hasher", "rapidhash-4"),
            empty: Some(&fixed_q),
            nonempty: &seed_alt_q,
            check_debug: |_is_empty, compact, pretty| {
                assert!(compact.contains("RapidQualityBuildHasher"));
                assert!(pretty.contains("RapidQualityBuildHasher"));
            },
            flags: [debug],
        );

        let h_q_a = exercise_all_hasher_writes(fixed_q.build_hasher());
        let h_q_b = exercise_all_hasher_writes(RapidQualityHasher::with_seed(0));
        let h_q_alt = exercise_all_hasher_writes(seed_alt_q.build_hasher());
        assert_eq!(h_q_a, h_q_b);
        assert_ne!(h_q_a, h_q_alt);
        assert_ne!(h_fast_a, h_q_a);

        // Differential parity against upstream rapidhash::fast & rapidhash::quality
        // across every individual write_* method and mixed sequences at multiple seeds.
        for seed in [0_u64, 42, 0x9E37_79B9_7F4A_7C15] {
            assert_hasher_matches_upstream(
                || RapidBuildHasher::with_seed(seed).build_hasher(),
                || ::rapidhash::fast::RapidHasher::new(seed),
            );
            assert_hasher_matches_upstream(
                || RapidQualityBuildHasher::with_seed(seed).build_hasher(),
                || ::rapidhash::quality::RapidHasher::new(seed),
            );
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn rapidhash_std_random_and_default_constructors() {
        let fast_a = RapidBuildHasher::new_random();
        let fast_b = RapidBuildHasher::default();
        assert_eq!(fast_a.hash_one("frost"), fast_a.hash_one("frost"));
        assert_eq!(fast_b.hash_one("frost"), fast_b.hash_one("frost"));

        let qual_a = RapidQualityBuildHasher::new_random();
        let qual_b = RapidQualityBuildHasher::default();
        assert_eq!(qual_a.hash_one("frost"), qual_a.hash_one("frost"));
        assert_eq!(qual_b.hash_one("frost"), qual_b.hash_one("frost"));

        // Verify Default integrates seamlessly with FrozenHashMap/FrozenHashSet.
        let map: FrozenHashMap<String, usize, RapidBuildHasher> =
            [("alpha".to_owned(), 1), ("beta".to_owned(), 2)]
                .into_iter()
                .collect();
        assert_eq!(map.get("alpha"), Some(&1));
        assert_eq!(map.get("missing"), None);

        let set: FrozenHashSet<String, RapidQualityBuildHasher> =
            ["alpha".to_owned(), "beta".to_owned()]
                .into_iter()
                .collect();
        assert!(set.contains("beta"));
        assert!(!set.contains("missing"));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn rapidhash_frozen_hash_collections_differential_parity() {
        let cases: Vec<(&str, Vec<(String, usize)>)> = BOUNDARY_SIZES
            .iter()
            .map(|&n| {
                let mut pairs: Vec<(String, usize)> =
                    (0..n).map(|i| (format!("k{i:02}"), i * 7 + 1)).collect();
                if n > 0 {
                    pairs.push((String::from("k00"), 999));
                }
                let name: &'static str = match n {
                    0 => "n0",
                    1 => "n1",
                    2 => "n2",
                    3 => "n3",
                    _ => "n17",
                };
                (name, pairs)
            })
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("rapidhash_frozen_map", "rapidhash-4"),
            cases: &cases,
            materialize: Clone::clone,
            build_native: |pairs: Vec<(String, usize)>| {
                let mut m = HashMap::new();
                for (k, v) in pairs {
                    m.insert(k, v);
                }
                m
            },
            build_external: |pairs: Vec<(String, usize)>| {
                FrozenHashMap::from_iter_with_hasher(pairs, RapidBuildHasher::with_seed(11))
            },
            make_model: |pairs: &Vec<(String, usize)>| {
                let mut m = BTreeMap::new();
                for (k, v) in pairs {
                    m.insert(k.clone(), *v);
                }
                m
            },
            operations: |pairs: &Vec<(String, usize)>| {
                let mut queries: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
                queries.push(String::from("absent"));
                queries
            },
            observe_inherent: |ext, q| (ext.len(), ext.get(q.as_str()).copied()),
            observe_ufcs: |ext, q| {
                (
                    <FrozenHashMap<String, usize, RapidBuildHasher> as Len>::len(ext),
                    <FrozenHashMap<String, usize, RapidBuildHasher> as LookupRef<str>>::get(
                        ext,
                        q.as_str(),
                    )
                    .copied(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want = (model.len(), model.get(q).copied());
                let nat = (native.len(), native.get(q).copied());
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        let set_cases: Vec<(&str, Vec<String>)> = cases
            .iter()
            .map(|(name, pairs)| (*name, pairs.iter().map(|(k, _)| k.clone()).collect()))
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("rapidhash_frozen_set", "rapidhash-4"),
            cases: &set_cases,
            materialize: Clone::clone,
            build_native: |xs: Vec<String>| xs.into_iter().collect::<HashSet<_>>(),
            build_external: |xs: Vec<String>| {
                FrozenHashSet::from_iter_with_hasher(xs, RapidQualityBuildHasher::with_seed(17))
            },
            make_model: |xs: &Vec<String>| xs.iter().cloned().collect::<BTreeSet<_>>(),
            operations: |xs: &Vec<String>| {
                let mut queries = xs.clone();
                queries.push(String::from("absent"));
                queries
            },
            observe_inherent: |ext, q| (ext.len(), ext.contains(q.as_str()), ext.get(q.as_str()).cloned()),
            observe_ufcs: |ext, q| {
                (
                    <FrozenHashSet<String, RapidQualityBuildHasher> as Len>::len(ext),
                    <FrozenHashSet<String, RapidQualityBuildHasher> as SetContains<str>>::contains(
                        ext,
                        q.as_str(),
                    ),
                    <FrozenHashSet<String, RapidQualityBuildHasher> as SetGet<str>>::get(
                        ext,
                        q.as_str(),
                    )
                    .cloned(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want = (model.len(), model.contains(q), model.get(q).cloned());
                let nat = (native.len(), native.contains(q), native.get(q).cloned());
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        // Representative retention with RapidBuildHasher.
        let rep_map = FrozenHashMap::from_iter_with_hasher(
            [
                (TaggedKey::new(1_u32, "first"), 10_usize),
                (TaggedKey::new(1_u32, "second"), 20_usize),
            ],
            RapidBuildHasher::with_seed(7),
        );
        let (k, v) = LookupRef::get_key_value(&rep_map, &TaggedKey::new(1_u32, "probe"))
            .expect("key present");
        assert_eq!(*k.tag(), "first");
        assert_eq!(*v, 20);
        assert_eq!(Entries::entries(&rep_map).count(), 1);

        let rep_set = FrozenHashSet::from_iter_with_hasher(
            [
                TaggedKey::new(2_u32, "first"),
                TaggedKey::new(2_u32, "second"),
            ],
            RapidBuildHasher::with_seed(9),
        );
        assert_eq!(
            *SetGet::get(&rep_set, &TaggedKey::new(2_u32, "probe"))
                .expect("member present")
                .tag(),
            "first"
        );
        assert_eq!(Elements::elements(&rep_set).count(), 1);
    }
}

// ============================================================================
// Foldhash (`foldhash-0_2`) contracts & FrozenHash{Set,Map} parity
// ============================================================================

#[cfg(feature = "foldhash-0_2")]
mod foldhash_contracts {
    use core::hash::BuildHasher;
    use core::mem::size_of;
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    use frost_adapters::read::{Elements, Entries, Len, LookupRef, SetContains, SetGet};
    use frost_adapters::{FoldBuildHasher, FoldHasher, FoldQualityBuildHasher, FoldQualityHasher};
    use frost_stored::family::{FrozenHashMap, FrozenHashSet};
    use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, TaggedKey};
    use frost_test_support::{assert_backend_differential_parity, assert_frost_value};

    use super::hasher_support::{assert_hasher_matches_upstream, exercise_all_hasher_writes};

    #[test]
    fn foldhash_builders_determinism_value_and_write_paths() {
        assert_eq!(size_of::<FoldBuildHasher>(), size_of::<u64>());
        assert_eq!(size_of::<FoldQualityBuildHasher>(), size_of::<u64>());

        let fixed_fast = FoldBuildHasher::fixed();
        let seed_zero_fast = FoldBuildHasher::with_seed(0);
        let seed_alt_fast = FoldBuildHasher::with_seed(0x517C_C1B7_2722_0A95);
        assert_eq!(fixed_fast.seed(), 0);
        assert_eq!(seed_alt_fast.seed(), 0x517C_C1B7_2722_0A95);

        assert_frost_value!(
            scope: ContractScope::new("fold_build_hasher", "foldhash-0_2"),
            a: &fixed_fast,
            equal: &seed_zero_fast,
            different: &seed_alt_fast,
            flags: [eq, hash],
        );
        assert_frost_value!(
            scope: ContractScope::new("fold_build_hasher", "foldhash-0_2"),
            empty: Some(&fixed_fast),
            nonempty: &seed_alt_fast,
            check_debug: |_is_empty, compact, pretty| {
                assert!(compact.contains("FoldBuildHasher"));
                assert!(pretty.contains("FoldBuildHasher"));
            },
            flags: [debug],
        );

        let h_fast_a = exercise_all_hasher_writes(fixed_fast.build_hasher());
        let h_fast_b = exercise_all_hasher_writes(FoldHasher::with_seed(0));
        let h_fast_alt = exercise_all_hasher_writes(seed_alt_fast.build_hasher());
        assert_eq!(h_fast_a, h_fast_b);
        assert_ne!(h_fast_a, h_fast_alt);

        let fixed_q = FoldQualityBuildHasher::fixed();
        let seed_zero_q = FoldQualityBuildHasher::with_seed(0);
        let seed_alt_q = FoldQualityBuildHasher::with_seed(99);
        assert_eq!(fixed_q.seed(), 0);
        assert_eq!(seed_alt_q.seed(), 99);

        assert_frost_value!(
            scope: ContractScope::new("fold_quality_build_hasher", "foldhash-0_2"),
            a: &fixed_q,
            equal: &seed_zero_q,
            different: &seed_alt_q,
            flags: [eq, hash],
        );
        assert_frost_value!(
            scope: ContractScope::new("fold_quality_build_hasher", "foldhash-0_2"),
            empty: Some(&fixed_q),
            nonempty: &seed_alt_q,
            check_debug: |_is_empty, compact, pretty| {
                assert!(compact.contains("FoldQualityBuildHasher"));
                assert!(pretty.contains("FoldQualityBuildHasher"));
            },
            flags: [debug],
        );

        let h_q_a = exercise_all_hasher_writes(fixed_q.build_hasher());
        let h_q_b = exercise_all_hasher_writes(FoldQualityHasher::with_seed(0));
        let h_q_alt = exercise_all_hasher_writes(seed_alt_q.build_hasher());
        assert_eq!(h_q_a, h_q_b);
        assert_ne!(h_q_a, h_q_alt);
        assert_ne!(h_fast_a, h_q_a);

        // Differential parity against upstream foldhash::fast & foldhash::quality
        // across every individual write_* method and mixed sequences at multiple seeds.
        for seed in [0_u64, 99, 0x517C_C1B7_2722_0A95] {
            assert_hasher_matches_upstream(
                || FoldBuildHasher::with_seed(seed).build_hasher(),
                || ::foldhash::fast::FixedState::with_seed(seed).build_hasher(),
            );
            assert_hasher_matches_upstream(
                || FoldQualityBuildHasher::with_seed(seed).build_hasher(),
                || ::foldhash::quality::FixedState::with_seed(seed).build_hasher(),
            );
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn foldhash_std_random_and_default_constructors() {
        let fast_a = FoldBuildHasher::new_random();
        let fast_b = FoldBuildHasher::default();
        assert_eq!(fast_a.hash_one("frost"), fast_a.hash_one("frost"));
        assert_eq!(fast_b.hash_one("frost"), fast_b.hash_one("frost"));

        let qual_a = FoldQualityBuildHasher::new_random();
        let qual_b = FoldQualityBuildHasher::default();
        assert_eq!(qual_a.hash_one("frost"), qual_a.hash_one("frost"));
        assert_eq!(qual_b.hash_one("frost"), qual_b.hash_one("frost"));

        let map: FrozenHashMap<String, usize, FoldBuildHasher> =
            [("one".to_owned(), 1), ("two".to_owned(), 2)]
                .into_iter()
                .collect();
        assert_eq!(map.get("one"), Some(&1));

        let set: FrozenHashSet<String, FoldQualityBuildHasher> =
            ["one".to_owned(), "two".to_owned()].into_iter().collect();
        assert!(set.contains("two"));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn foldhash_frozen_hash_collections_differential_parity() {
        let cases: Vec<(&str, Vec<(String, usize)>)> = BOUNDARY_SIZES
            .iter()
            .map(|&n| {
                let mut pairs: Vec<(String, usize)> =
                    (0..n).map(|i| (format!("f{i:02}"), i * 11 + 3)).collect();
                if n > 0 {
                    pairs.push((String::from("f00"), 888));
                }
                let name: &'static str = match n {
                    0 => "n0",
                    1 => "n1",
                    2 => "n2",
                    3 => "n3",
                    _ => "n17",
                };
                (name, pairs)
            })
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("foldhash_frozen_map", "foldhash-0_2"),
            cases: &cases,
            materialize: Clone::clone,
            build_native: |pairs: Vec<(String, usize)>| {
                let mut m = HashMap::new();
                for (k, v) in pairs {
                    m.insert(k, v);
                }
                m
            },
            build_external: |pairs: Vec<(String, usize)>| {
                FrozenHashMap::from_iter_with_hasher(pairs, FoldBuildHasher::with_seed(23))
            },
            make_model: |pairs: &Vec<(String, usize)>| {
                let mut m = BTreeMap::new();
                for (k, v) in pairs {
                    m.insert(k.clone(), *v);
                }
                m
            },
            operations: |pairs: &Vec<(String, usize)>| {
                let mut queries: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
                queries.push(String::from("absent"));
                queries
            },
            observe_inherent: |ext, q| (ext.len(), ext.get(q.as_str()).copied()),
            observe_ufcs: |ext, q| {
                (
                    <FrozenHashMap<String, usize, FoldBuildHasher> as Len>::len(ext),
                    <FrozenHashMap<String, usize, FoldBuildHasher> as LookupRef<str>>::get(
                        ext,
                        q.as_str(),
                    )
                    .copied(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want = (model.len(), model.get(q).copied());
                let nat = (native.len(), native.get(q).copied());
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        let set_cases: Vec<(&str, Vec<String>)> = cases
            .iter()
            .map(|(name, pairs)| (*name, pairs.iter().map(|(k, _)| k.clone()).collect()))
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("foldhash_frozen_set", "foldhash-0_2"),
            cases: &set_cases,
            materialize: Clone::clone,
            build_native: |xs: Vec<String>| xs.into_iter().collect::<HashSet<_>>(),
            build_external: |xs: Vec<String>| {
                FrozenHashSet::from_iter_with_hasher(xs, FoldQualityBuildHasher::with_seed(29))
            },
            make_model: |xs: &Vec<String>| xs.iter().cloned().collect::<BTreeSet<_>>(),
            operations: |xs: &Vec<String>| {
                let mut queries = xs.clone();
                queries.push(String::from("absent"));
                queries
            },
            observe_inherent: |ext, q| (ext.len(), ext.contains(q.as_str()), ext.get(q.as_str()).cloned()),
            observe_ufcs: |ext, q| {
                (
                    <FrozenHashSet<String, FoldQualityBuildHasher> as Len>::len(ext),
                    <FrozenHashSet<String, FoldQualityBuildHasher> as SetContains<str>>::contains(
                        ext,
                        q.as_str(),
                    ),
                    <FrozenHashSet<String, FoldQualityBuildHasher> as SetGet<str>>::get(
                        ext,
                        q.as_str(),
                    )
                    .cloned(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want = (model.len(), model.contains(q), model.get(q).cloned());
                let nat = (native.len(), native.contains(q), native.get(q).cloned());
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        let rep_map = FrozenHashMap::from_iter_with_hasher(
            [
                (TaggedKey::new(3_u32, "first"), 100_usize),
                (TaggedKey::new(3_u32, "second"), 200_usize),
            ],
            FoldBuildHasher::with_seed(31),
        );
        let (k, v) = LookupRef::get_key_value(&rep_map, &TaggedKey::new(3_u32, "probe"))
            .expect("key present");
        assert_eq!(*k.tag(), "first");
        assert_eq!(*v, 200);
        assert_eq!(Entries::entries(&rep_map).count(), 1);

        let rep_set = FrozenHashSet::from_iter_with_hasher(
            [
                TaggedKey::new(4_u32, "first"),
                TaggedKey::new(4_u32, "second"),
            ],
            FoldBuildHasher::with_seed(37),
        );
        assert_eq!(
            *SetGet::get(&rep_set, &TaggedKey::new(4_u32, "probe"))
                .expect("member present")
                .tag(),
            "first"
        );
        assert_eq!(Elements::elements(&rep_set).count(), 1);
    }
}

// ============================================================================
// RPDS (`rpds-1`) persistent adapters, parity, representative & snapshot contracts
// ============================================================================

#[cfg(feature = "rpds-1")]
mod rpds_contracts {
    use core::mem::{align_of, size_of};
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    use frost_adapters::backend::rpds;
    use frost_adapters::read::{
        DequeRead, Elements, Entries, Len, LookupRef, OrderedElements, OrderedEntries, SetContains,
        SetGet, ValueRef,
    };
    use frost_adapters::write::{Push, SetInsert, SetRemove};
    use frost_adapters::{
        Adapter, AdapterRef, FreezeWith, Frozen, Retain, RpdsHashMap, RpdsHashSet, RpdsOrdMap,
        RpdsOrdSet, RpdsVector, SnapshotValue,
    };
    use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, TaggedKey};
    use frost_test_support::{
        assert_backend_differential_parity, assert_frost_iter, assert_frost_read,
        assert_frost_reclaim,
    };

    fn assert_snapshot_sync<T: SnapshotValue + Send + Sync>(_: &T) {}

    #[test]
    #[allow(clippy::too_many_lines)]
    fn rpds_layout_snapshot_isolation_and_key_retention_contracts() {
        assert_eq!(
            size_of::<RpdsHashMap<String, usize>>(),
            size_of::<rpds::HashTrieMapSync<String, usize>>()
        );
        assert_eq!(
            align_of::<RpdsHashMap<String, usize>>(),
            align_of::<rpds::HashTrieMapSync<String, usize>>()
        );
        assert_eq!(
            size_of::<RpdsOrdMap<String, usize>>(),
            size_of::<rpds::RedBlackTreeMapSync<String, usize>>()
        );
        assert_eq!(
            size_of::<RpdsHashSet<String>>(),
            size_of::<rpds::HashTrieSetSync<String>>()
        );
        assert_eq!(
            size_of::<RpdsOrdSet<String>>(),
            size_of::<rpds::RedBlackTreeSetSync<String>>()
        );
        assert_eq!(
            size_of::<RpdsVector<u32>>(),
            size_of::<rpds::VectorSync<u32>>()
        );
        assert_eq!(
            size_of::<AdapterRef<'_, rpds::RedBlackTreeMapSync<String, usize>>>(),
            size_of::<&rpds::RedBlackTreeMapSync<String, usize>>()
        );

        // Snapshot isolation on RpdsHashMap: MapInsert/MapRemove are deliberately
        // withheld due to rpds's cloning removal and copy-on-write key cloning,
        // so mutations use inner_mut() directly while snapshots remain isolated.
        {
            let mut map = RpdsHashMap::new(rpds::HashTrieMapSync::new_sync());
            map.inner_mut().insert_mut(String::from("a"), 1_usize);
            map.inner_mut().insert_mut(String::from("a"), 2_usize);
            let mut clone = map.clone();
            let frozen = map.freeze_with(Retain);
            assert_snapshot_sync(&frozen);
            clone.inner_mut().insert_mut(String::from("b"), 99);
            assert!(clone.inner_mut().remove_mut("a"));
            assert_eq!(Len::len(&frozen), 1);
            assert_eq!(LookupRef::get(&frozen, "a"), Some(&2));
            assert_eq!(LookupRef::get(&frozen, "b"), None);
            let mut reclaimed = frozen.into_inner();
            assert!(reclaimed.inner_mut().remove_mut("a"));
            assert!(!reclaimed.inner_mut().remove_mut("a"));
        }

        // Snapshot isolation on RpdsOrdMap.
        {
            let mut map = RpdsOrdMap::new(rpds::RedBlackTreeMapSync::new_sync());
            map.inner_mut().insert_mut(String::from("b"), 2_usize);
            map.inner_mut().insert_mut(String::from("a"), 1_usize);
            let mut clone = map.clone();
            let frozen = map.freeze_with(Retain);
            assert_snapshot_sync(&frozen);
            clone.inner_mut().insert_mut(String::from("c"), 3);
            assert_eq!(Len::len(&frozen), 2);
            assert_eq!(LookupRef::get(&frozen, "c"), None);
            let mut reclaimed = frozen.into_inner();
            assert!(reclaimed.inner_mut().remove_mut("b"));
            assert!(!reclaimed.inner_mut().remove_mut("missing"));
        }

        // Representative retention on RpdsHashSet and RpdsOrdSet.
        {
            let mut set = RpdsHashSet::new(rpds::HashTrieSetSync::new_sync());
            assert!(SetInsert::insert(&mut set, TaggedKey::new(1_u32, "first")));
            assert!(!SetInsert::insert(
                &mut set,
                TaggedKey::new(1_u32, "second")
            ));
            assert_eq!(
                *SetGet::get(&set, &TaggedKey::new(1_u32, "probe"))
                    .expect("present")
                    .tag(),
                "first"
            );
            let mut clone = set.clone();
            let frozen = set.freeze_with(Retain);
            assert_snapshot_sync(&frozen);
            assert!(SetRemove::remove(&mut clone, &TaggedKey::new(1_u32, "p")));
            assert!(SetContains::contains(&frozen, &TaggedKey::new(1_u32, "p")));
            let mut reclaimed = frozen.into_inner();
            assert!(SetRemove::remove(
                &mut reclaimed,
                &TaggedKey::new(1_u32, "p")
            ));
            assert!(!SetRemove::remove(
                &mut reclaimed,
                &TaggedKey::new(1_u32, "p")
            ));
        }

        {
            let mut set = RpdsOrdSet::new(rpds::RedBlackTreeSetSync::new_sync());
            assert!(SetInsert::insert(&mut set, TaggedKey::new(5_u32, "first")));
            assert!(!SetInsert::insert(
                &mut set,
                TaggedKey::new(5_u32, "second")
            ));
            assert_eq!(
                *SetGet::get(&set, &TaggedKey::new(5_u32, "probe"))
                    .expect("present")
                    .tag(),
                "first"
            );
            let mut clone = set.clone();
            let frozen = set.freeze_with(Retain);
            assert_snapshot_sync(&frozen);
            assert!(SetRemove::remove(&mut clone, &TaggedKey::new(5_u32, "p")));
            assert!(SetContains::contains(&frozen, &TaggedKey::new(5_u32, "p")));
            let mut reclaimed = frozen.into_inner();
            assert!(SetRemove::remove(
                &mut reclaimed,
                &TaggedKey::new(5_u32, "p")
            ));
            assert!(!SetRemove::remove(
                &mut reclaimed,
                &TaggedKey::new(5_u32, "p")
            ));
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn rpds_maps_and_sets_differential_parity() {
        let map_cases: Vec<(&str, Vec<(String, usize)>)> = BOUNDARY_SIZES
            .iter()
            .map(|&n| {
                let mut pairs: Vec<(String, usize)> =
                    (0..n).map(|i| (format!("k{i:02}"), i * 5 + 2)).collect();
                if n > 0 {
                    pairs.push((String::from("k00"), 777));
                }
                let name: &'static str = match n {
                    0 => "n0",
                    1 => "n1",
                    2 => "n2",
                    3 => "n3",
                    _ => "n17",
                };
                (name, pairs)
            })
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("rpds_hashmap", "rpds-1"),
            cases: &map_cases,
            materialize: Clone::clone,
            build_native: |pairs: Vec<(String, usize)>| {
                let mut m = HashMap::new();
                for (k, v) in pairs {
                    m.insert(k, v);
                }
                m
            },
            build_external: |pairs: Vec<(String, usize)>| {
                let mut m = RpdsHashMap::new(rpds::HashTrieMapSync::new_sync());
                for (k, v) in pairs {
                    m.inner_mut().insert_mut(k, v);
                }
                m
            },
            make_model: |pairs: &Vec<(String, usize)>| {
                let mut m = BTreeMap::new();
                for (k, v) in pairs {
                    m.insert(k.clone(), *v);
                }
                m
            },
            operations: |pairs: &Vec<(String, usize)>| {
                let mut queries: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
                queries.push(String::from("missing"));
                queries
            },
            observe_inherent: |ext, q| {
                let borrowed = Adapter::borrow(ext.inner());
                assert_eq!(Len::len(&borrowed), Len::len(ext));
                assert_eq!(
                    LookupRef::get_key_value(&borrowed, q.as_str()),
                    LookupRef::get_key_value(ext, q.as_str())
                );
                let mut ref_entries: Vec<(String, usize)> = Entries::entries(&borrowed)
                    .map(|(k, v)| (k.clone(), *v))
                    .collect();
                ref_entries.sort();
                let mut own_entries: Vec<(String, usize)> =
                    Entries::entries(ext).map(|(k, v)| (k.clone(), *v)).collect();
                own_entries.sort();
                assert_eq!(ref_entries, own_entries);
                (ext.inner().size(), ext.inner().get(q.as_str()).copied())
            },
            observe_ufcs: |ext, q| {
                (
                    <RpdsHashMap<String, usize> as Len>::len(ext),
                    <RpdsHashMap<String, usize> as LookupRef<str>>::get(ext, q.as_str()).copied(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want = (model.len(), model.get(q).copied());
                let nat = (native.len(), native.get(q).copied());
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        assert_backend_differential_parity!(
            scope: ContractScope::new("rpds_ordmap", "rpds-1"),
            cases: &map_cases,
            materialize: Clone::clone,
            build_native: |pairs: Vec<(String, usize)>| {
                let mut m = BTreeMap::new();
                for (k, v) in pairs {
                    m.insert(k, v);
                }
                m
            },
            build_external: |pairs: Vec<(String, usize)>| {
                let mut m = RpdsOrdMap::new(rpds::RedBlackTreeMapSync::new_sync());
                for (k, v) in pairs {
                    m.inner_mut().insert_mut(k, v);
                }
                m
            },
            make_model: |pairs: &Vec<(String, usize)>| {
                let mut m = BTreeMap::new();
                for (k, v) in pairs {
                    m.insert(k.clone(), *v);
                }
                m
            },
            operations: |pairs: &Vec<(String, usize)>| {
                let mut queries: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
                queries.push(String::from("missing"));
                queries
            },
            observe_inherent: |ext, q| {
                let borrowed = Adapter::borrow(ext.inner());
                assert_eq!(Len::len(&borrowed), Len::len(ext));
                assert_eq!(
                    LookupRef::get_key_value(&borrowed, q.as_str()),
                    LookupRef::get_key_value(ext, q.as_str())
                );
                assert_eq!(
                    OrderedEntries::first_key_value(&borrowed),
                    OrderedEntries::first_key_value(ext)
                );
                assert_eq!(
                    OrderedEntries::last_key_value(&borrowed),
                    OrderedEntries::last_key_value(ext)
                );
                let ref_entries: Vec<(String, usize)> = Entries::entries(&borrowed)
                    .map(|(k, v)| (k.clone(), *v))
                    .collect();
                let own_entries: Vec<(String, usize)> =
                    Entries::entries(ext).map(|(k, v)| (k.clone(), *v)).collect();
                assert_eq!(ref_entries, own_entries);
                (
                    ext.inner().size(),
                    ext.inner().get(q.as_str()).copied(),
                    ext.inner().first().map(|(k, v)| (k.clone(), *v)),
                    ext.inner().last().map(|(k, v)| (k.clone(), *v)),
                    own_entries,
                )
            },
            observe_ufcs: |ext, q| {
                (
                    <RpdsOrdMap<String, usize> as Len>::len(ext),
                    <RpdsOrdMap<String, usize> as LookupRef<str>>::get(ext, q.as_str()).copied(),
                    <RpdsOrdMap<String, usize> as OrderedEntries>::first_key_value(ext)
                        .map(|(k, v)| (k.clone(), *v)),
                    <RpdsOrdMap<String, usize> as OrderedEntries>::last_key_value(ext)
                        .map(|(k, v)| (k.clone(), *v)),
                    <RpdsOrdMap<String, usize> as Entries>::entries(ext)
                        .map(|(k, v)| (k.clone(), *v))
                        .collect(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let expected_entries: Vec<(String, usize)> =
                    model.iter().map(|(k, v)| (k.clone(), *v)).collect();
                let want = (
                    model.len(),
                    model.get(q).copied(),
                    model.first_key_value().map(|(k, v)| (k.clone(), *v)),
                    model.last_key_value().map(|(k, v)| (k.clone(), *v)),
                    expected_entries,
                );
                let nat_entries: Vec<(String, usize)> =
                    native.iter().map(|(k, v)| (k.clone(), *v)).collect();
                let nat = (
                    native.len(),
                    native.get(q).copied(),
                    native.first_key_value().map(|(k, v)| (k.clone(), *v)),
                    native.last_key_value().map(|(k, v)| (k.clone(), *v)),
                    nat_entries,
                );
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        let set_cases: Vec<(&str, Vec<String>)> = map_cases
            .iter()
            .map(|(name, pairs)| (*name, pairs.iter().map(|(k, _)| k.clone()).collect()))
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("rpds_hashset", "rpds-1"),
            cases: &set_cases,
            materialize: Clone::clone,
            build_native: |xs: Vec<String>| xs.into_iter().collect::<HashSet<_>>(),
            build_external: |xs: Vec<String>| {
                let mut s = RpdsHashSet::new(rpds::HashTrieSetSync::new_sync());
                for x in xs {
                    let _ = SetInsert::insert(&mut s, x);
                }
                s
            },
            make_model: |xs: &Vec<String>| xs.iter().cloned().collect::<BTreeSet<_>>(),
            operations: |xs: &Vec<String>| {
                let mut queries = xs.clone();
                queries.push(String::from("missing"));
                queries
            },
            observe_inherent: |ext, q| {
                let borrowed = Adapter::borrow(ext.inner());
                assert_eq!(Len::len(&borrowed), Len::len(ext));
                assert_eq!(
                    SetContains::contains(&borrowed, q.as_str()),
                    SetContains::contains(ext, q.as_str())
                );
                assert_eq!(
                    SetGet::get(&borrowed, q.as_str()),
                    SetGet::get(ext, q.as_str())
                );
                let mut ref_elems: Vec<String> = Elements::elements(&borrowed).cloned().collect();
                ref_elems.sort();
                let mut own_elems: Vec<String> = Elements::elements(ext).cloned().collect();
                own_elems.sort();
                assert_eq!(ref_elems, own_elems);
                (
                    ext.inner().size(),
                    ext.inner().contains(q.as_str()),
                    ext.inner().get(q.as_str()).cloned(),
                )
            },
            observe_ufcs: |ext, q| {
                (
                    <RpdsHashSet<String> as Len>::len(ext),
                    <RpdsHashSet<String> as SetContains<str>>::contains(ext, q.as_str()),
                    <RpdsHashSet<String> as SetGet<str>>::get(ext, q.as_str()).cloned(),
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want = (model.len(), model.contains(q), model.get(q).cloned());
                let nat = (native.len(), native.contains(q), native.get(q).cloned());
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        assert_frost_read!(
            scope: ContractScope::new("rpds_ordset", "rpds-1"),
            fixtures: &set_cases,
            build: |xs| {
                let mut s = RpdsOrdSet::new(rpds::RedBlackTreeSetSync::new_sync());
                for x in xs {
                    let _ = SetInsert::insert(&mut s, x.clone());
                }
                s
            },
            oracle: |xs| xs.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect(),
            len: |s| s.inner().size(),
            trait_len: <RpdsOrdSet<String> as Len>::len,
            is_empty: |s| s.inner().is_empty(),
            trait_is_empty: <RpdsOrdSet<String> as Len>::is_empty,
            observe: |s| {
                let borrowed = Adapter::borrow(s.inner());
                assert_eq!(Len::len(&borrowed), Len::len(s));
                assert_eq!(
                    OrderedElements::first_element(&borrowed),
                    OrderedElements::first_element(s)
                );
                assert_eq!(
                    OrderedElements::last_element(&borrowed),
                    OrderedElements::last_element(s)
                );
                let ref_elems: Vec<String> = Elements::elements(&borrowed).cloned().collect();
                let own_elems: Vec<String> = Elements::elements(s).cloned().collect();
                assert_eq!(ref_elems, own_elems);
                for x in &own_elems {
                    assert!(SetContains::contains(&borrowed, x.as_str()));
                    assert!(SetContains::contains(s, x.as_str()));
                    assert_eq!(SetGet::get(&borrowed, x.as_str()), Some(x));
                    assert_eq!(SetGet::get(s, x.as_str()), Some(x));
                }
                assert!(!SetContains::contains(&borrowed, "missing"));
                assert_eq!(SetGet::get(&borrowed, "missing"), None);
                own_elems
            },
            normalize: |v| v,
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn rpds_vector_and_non_clone_reclaim_contracts() {
        let vec_cases: Vec<(&str, Vec<u32>)> = BOUNDARY_SIZES
            .iter()
            .map(|&n| {
                let xs: Vec<u32> = (0..n)
                    .map(|i| u32::try_from(i).expect("small") * 10 + 1)
                    .collect();
                let name: &'static str = match n {
                    0 => "n0",
                    1 => "n1",
                    2 => "n2",
                    3 => "n3",
                    _ => "n17",
                };
                (name, xs)
            })
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new("rpds_vector", "rpds-1"),
            cases: &vec_cases,
            materialize: Clone::clone,
            build_native: |xs: Vec<u32>| xs,
            build_external: |xs: Vec<u32>| {
                let mut v = RpdsVector::new(rpds::VectorSync::new_sync());
                for x in xs {
                    Push::push(&mut v, x);
                }
                v
            },
            make_model: Clone::clone,
            operations: |xs: &Vec<u32>| (0..=xs.len()).collect::<Vec<_>>(),
            observe_inherent: |ext, idx| {
                let borrowed = Adapter::borrow(ext.inner());
                assert_eq!(Len::len(&borrowed), Len::len(ext));
                assert_eq!(DequeRead::front(&borrowed), DequeRead::front(ext));
                assert_eq!(DequeRead::back(&borrowed), DequeRead::back(ext));
                assert_eq!(
                    ValueRef::get_ref(&borrowed, idx),
                    ValueRef::get_ref(ext, idx)
                );
                let ref_elems: Vec<u32> = Elements::elements(&borrowed).copied().collect();
                let own_elems: Vec<u32> = Elements::elements(ext).copied().collect();
                assert_eq!(ref_elems, own_elems);
                (
                    ext.inner().len(),
                    ext.inner().first().copied(),
                    ext.inner().last().copied(),
                    ext.inner().get(*idx).copied(),
                )
            },
            observe_ufcs: |ext, idx| {
                (
                    <RpdsVector<u32> as Len>::len(ext),
                    <RpdsVector<u32> as DequeRead>::front(ext).copied(),
                    <RpdsVector<u32> as DequeRead>::back(ext).copied(),
                    <RpdsVector<u32> as ValueRef<usize>>::get_ref(ext, idx).copied(),
                )
            },
            compare_relation: |idx, model, native, obs_i, _obs_t| {
                let want = (
                    model.len(),
                    model.first().copied(),
                    model.last().copied(),
                    model.get(*idx).copied(),
                );
                let nat = (
                    native.len(),
                    native.first().copied(),
                    native.last().copied(),
                    native.get(*idx).copied(),
                );
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        let mut vec_adp = RpdsVector::new(rpds::VectorSync::new_sync());
        for i in [10_u32, 20, 30, 40] {
            Push::push(&mut vec_adp, i);
        }
        let mut vec_clone = vec_adp.clone();
        let frozen_vec = vec_adp.freeze_with(Retain);
        assert_snapshot_sync(&frozen_vec);
        Push::push(&mut vec_clone, 50);
        assert_eq!(Len::len(&frozen_vec), 4);
        assert_eq!(DequeRead::back(&frozen_vec), Some(&40));
        assert_frost_iter!(
            scope: ContractScope::new("rpds_vector_iter", "rpds-1"),
            step: "elements",
            model: &[10_u32, 20, 30, 40],
            make_iter: || Elements::elements(&frozen_vec).copied(),
            flags: [back, exact],
        );

        // Non-Clone DropTracked ownership/reclaim across RpdsVector, RpdsHashSet, RpdsOrdSet.
        assert_frost_reclaim!(
            scope: ContractScope::new("rpds_vector_reclaim", "rpds-1"),
            fresh: |tracker| {
                let mut v = RpdsVector::new(rpds::VectorSync::new_sync());
                for i in 0..4_usize {
                    Push::push(&mut v, tracker.track(i));
                }
                v
            },
            seal: |v| v.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |v| Elements::elements(v).map(|t| *t.value()).collect::<Vec<_>>(),
            observe_sealed: |f| Elements::elements(f).map(|t| *t.value()).collect::<Vec<_>>(),
            identity_raw: |_| None,
            identity_sealed: |_| None,
            expected_drops: 4,
        );
        assert_frost_reclaim!(
            scope: ContractScope::new("rpds_hashset_reclaim", "rpds-1"),
            fresh: |tracker| {
                let mut s = RpdsHashSet::new(rpds::HashTrieSetSync::new_sync());
                for i in 0..4_usize {
                    assert!(SetInsert::insert(&mut s, tracker.track(i)));
                }
                s
            },
            seal: |s| s.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |s| {
                let mut v: Vec<usize> = Elements::elements(s).map(|t| *t.value()).collect();
                v.sort_unstable();
                v
            },
            observe_sealed: |f| {
                let mut v: Vec<usize> = Elements::elements(f).map(|t| *t.value()).collect();
                v.sort_unstable();
                v
            },
            identity_raw: |_| None,
            identity_sealed: |_| None,
            expected_drops: 4,
        );
        assert_frost_reclaim!(
            scope: ContractScope::new("rpds_ordset_reclaim", "rpds-1"),
            fresh: |tracker| {
                let mut s = RpdsOrdSet::new(rpds::RedBlackTreeSetSync::new_sync());
                for i in 0..4_usize {
                    assert!(SetInsert::insert(&mut s, tracker.track(i)));
                }
                s
            },
            seal: |s| s.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |s| Elements::elements(s).map(|t| *t.value()).collect::<Vec<_>>(),
            observe_sealed: |f| Elements::elements(f).map(|t| *t.value()).collect::<Vec<_>>(),
            identity_raw: |_| None,
            identity_sealed: |_| None,
            expected_drops: 4,
        );
    }
}

// ============================================================================
// Hashbrown (`hashbrown-0_17`) differential parity & custom-hasher composition
// ============================================================================

#[cfg(feature = "hashbrown-0_17")]
mod hashbrown_parity_contracts {
    use core::hash::BuildHasher;
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    use frost_adapters::backend::hashbrown::{HashMap as HbMap, HashSet as HbSet};
    use frost_adapters::read::{Elements, Entries, Len, LookupRef, SetContains, SetGet};
    use frost_adapters::write::{MapInsert, SetInsert};
    use frost_adapters::{Adapter, FreezeWith, HashbrownMap, HashbrownSet, Shrink};
    use frost_test_support::assert_backend_differential_parity;
    use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope, DeterministicBuildHasher};

    #[allow(clippy::too_many_lines)]
    fn check_hashbrown_parity<S: BuildHasher + Clone>(
        label: &'static str,
        feature: &'static str,
        build_hasher: impl Fn() -> S,
    ) {
        let map_cases: Vec<(&str, Vec<(String, usize)>)> = BOUNDARY_SIZES
            .iter()
            .map(|&n| {
                let mut pairs: Vec<(String, usize)> =
                    (0..n).map(|i| (format!("h{i:02}"), i * 13 + 5)).collect();
                if n > 0 {
                    pairs.push((String::from("h00"), 555));
                }
                let name: &'static str = match n {
                    0 => "n0",
                    1 => "n1",
                    2 => "n2",
                    3 => "n3",
                    _ => "n17",
                };
                (name, pairs)
            })
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new(label, feature),
            cases: &map_cases,
            materialize: Clone::clone,
            build_native: |pairs: Vec<(String, usize)>| {
                let mut m = HashMap::new();
                for (k, v) in pairs {
                    m.insert(k, v);
                }
                m
            },
            build_external: |pairs: Vec<(String, usize)>| {
                let mut m = HashbrownMap::new(HbMap::with_hasher(build_hasher()));
                for (k, v) in pairs {
                    let _ = MapInsert::insert(&mut m, k, v);
                }
                m.freeze_with(Shrink)
            },
            make_model: |pairs: &Vec<(String, usize)>| {
                let mut m = BTreeMap::new();
                for (k, v) in pairs {
                    m.insert(k.clone(), *v);
                }
                m
            },
            operations: |pairs: &Vec<(String, usize)>| {
                let mut queries: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
                queries.push(String::from("missing"));
                queries
            },
            observe_inherent: |ext, q| {
                let mut entries: Vec<(String, usize)> =
                    Entries::entries(ext).map(|(k, v)| (k.clone(), *v)).collect();
                entries.sort();
                (Len::len(ext), LookupRef::get(ext, q.as_str()).copied(), entries)
            },
            observe_ufcs: |ext, q| {
                let mut entries: Vec<(String, usize)> =
                    <frost_adapters::Frozen<HashbrownMap<String, usize, S>> as Entries>::entries(ext)
                        .map(|(k, v)| (k.clone(), *v))
                        .collect();
                entries.sort();
                (
                    <frost_adapters::Frozen<HashbrownMap<String, usize, S>> as Len>::len(ext),
                    <frost_adapters::Frozen<HashbrownMap<String, usize, S>> as LookupRef<str>>::get(
                        ext,
                        q.as_str(),
                    )
                    .copied(),
                    entries,
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want_entries: Vec<(String, usize)> =
                    model.iter().map(|(k, v)| (k.clone(), *v)).collect();
                let want = (model.len(), model.get(q).copied(), want_entries);
                let mut nat_entries: Vec<(String, usize)> =
                    native.iter().map(|(k, v)| (k.clone(), *v)).collect();
                nat_entries.sort();
                let nat = (native.len(), native.get(q).copied(), nat_entries);
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );

        let set_cases: Vec<(&str, Vec<String>)> = map_cases
            .iter()
            .map(|(name, pairs)| (*name, pairs.iter().map(|(k, _)| k.clone()).collect()))
            .collect();

        assert_backend_differential_parity!(
            scope: ContractScope::new(label, feature),
            cases: &set_cases,
            materialize: Clone::clone,
            build_native: |xs: Vec<String>| xs.into_iter().collect::<HashSet<_>>(),
            build_external: |xs: Vec<String>| {
                let mut s = HashbrownSet::new(HbSet::with_hasher(build_hasher()));
                for x in xs {
                    let _ = SetInsert::insert(&mut s, x);
                }
                s
            },
            make_model: |xs: &Vec<String>| xs.iter().cloned().collect::<BTreeSet<_>>(),
            operations: |xs: &Vec<String>| {
                let mut queries = xs.clone();
                queries.push(String::from("missing"));
                queries
            },
            observe_inherent: |ext, q| {
                let borrowed = Adapter::borrow(ext.inner());
                assert_eq!(Len::len(&borrowed), Len::len(ext));
                assert_eq!(
                    SetContains::contains(&borrowed, q.as_str()),
                    SetContains::contains(ext, q.as_str())
                );
                assert_eq!(
                    SetGet::get(&borrowed, q.as_str()),
                    SetGet::get(ext, q.as_str())
                );
                let mut elems: Vec<String> = Elements::elements(&borrowed).cloned().collect();
                elems.sort();
                (
                    ext.inner().len(),
                    ext.inner().contains(q.as_str()),
                    ext.inner().get(q.as_str()).cloned(),
                    elems,
                )
            },
            observe_ufcs: |ext, q| {
                let mut elems: Vec<String> =
                    <HashbrownSet<String, S> as Elements>::elements(ext)
                        .cloned()
                        .collect();
                elems.sort();
                (
                    <HashbrownSet<String, S> as Len>::len(ext),
                    <HashbrownSet<String, S> as SetContains<str>>::contains(ext, q.as_str()),
                    <HashbrownSet<String, S> as SetGet<str>>::get(ext, q.as_str()).cloned(),
                    elems,
                )
            },
            compare_relation: |q, model, native, obs_i, _obs_t| {
                let want_elems: Vec<String> = model.iter().cloned().collect();
                let want = (
                    model.len(),
                    model.contains(q),
                    model.get(q).cloned(),
                    want_elems,
                );
                let mut nat_elems: Vec<String> = native.iter().cloned().collect();
                nat_elems.sort();
                let nat = (
                    native.len(),
                    native.contains(q),
                    native.get(q).cloned(),
                    nat_elems,
                );
                if *obs_i != want || *obs_i != nat {
                    return Err(format!("got {obs_i:?}, model {want:?}, native {nat:?}"));
                }
                Ok(())
            },
        );
    }

    #[test]
    fn hashbrown_differential_parity_deterministic() {
        check_hashbrown_parity("hashbrown_det", "hashbrown-0_17", || {
            DeterministicBuildHasher::new(41)
        });
    }

    #[cfg(feature = "rapidhash-4")]
    #[test]
    fn hashbrown_differential_parity_with_rapidhash() {
        use frost_adapters::{RapidBuildHasher, RapidQualityBuildHasher};
        check_hashbrown_parity("hashbrown_rapid", "hashbrown-0_17+rapidhash-4", || {
            RapidBuildHasher::with_seed(43)
        });
        check_hashbrown_parity(
            "hashbrown_rapid_quality",
            "hashbrown-0_17+rapidhash-4",
            || RapidQualityBuildHasher::with_seed(47),
        );
    }

    #[cfg(feature = "foldhash-0_2")]
    #[test]
    fn hashbrown_differential_parity_with_foldhash() {
        use frost_adapters::{FoldBuildHasher, FoldQualityBuildHasher};
        check_hashbrown_parity("hashbrown_fold", "hashbrown-0_17+foldhash-0_2", || {
            FoldBuildHasher::with_seed(53)
        });
        check_hashbrown_parity(
            "hashbrown_fold_quality",
            "hashbrown-0_17+foldhash-0_2",
            || FoldQualityBuildHasher::with_seed(59),
        );
    }
}

#[cfg(all(feature = "rpds-1", feature = "rapidhash-4", feature = "foldhash-0_2"))]
#[test]
fn rpds_with_rapidhash_and_foldhash_custom_hasher_composition() {
    use frost_adapters::backend::rpds;
    use frost_adapters::read::{Elements, Entries, Len, LookupRef, SetContains, SetGet};
    use frost_adapters::write::SetInsert;
    use frost_adapters::{FoldBuildHasher, RapidBuildHasher, RpdsHashMap, RpdsHashSet};

    let mut rmap: RpdsHashMap<String, usize, RapidBuildHasher> = RpdsHashMap::new(
        rpds::HashTrieMapSync::new_with_hasher_and_ptr_kind(RapidBuildHasher::with_seed(61)),
    );
    rmap.inner_mut().insert_mut(String::from("a"), 1);
    rmap.inner_mut().insert_mut(String::from("b"), 2);
    assert_eq!(Len::len(&rmap), 2);
    assert_eq!(LookupRef::get(&rmap, "a"), Some(&1));
    assert_eq!(Entries::entries(&rmap).count(), 2);

    let mut fset: RpdsHashSet<String, FoldBuildHasher> = RpdsHashSet::new(
        rpds::HashTrieSetSync::new_with_hasher_with_ptr_kind(FoldBuildHasher::with_seed(67)),
    );
    assert!(SetInsert::insert(&mut fset, String::from("x")));
    assert!(!SetInsert::insert(&mut fset, String::from("x")));
    assert!(SetInsert::insert(&mut fset, String::from("y")));
    assert_eq!(Len::len(&fset), 2);
    assert!(SetContains::contains(&fset, "x"));
    assert_eq!(SetGet::get(&fset, "y"), Some(&String::from("y")));
    assert_eq!(Elements::elements(&fset).count(), 2);
}
