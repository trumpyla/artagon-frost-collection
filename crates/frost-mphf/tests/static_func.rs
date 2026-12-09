//! Conformance, algebraic (`[STATIC-FUNC-DOMAIN]`), normative space-bound,
//! key-drop, non-`Clone` rejection recovery, borrowed `dyn StaticFunction<Q>`,
//! and batch pre-write tests for keyless `FrozenStaticFunc<K, V>` (`T62`).
#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_core::SnapshotValue;
use frost_core::read::{Len, StaticFunction};
use frost_mphf::{FrozenStaticFunc, MphfError, MphfPolicy};
use frost_test_support::exotic_workloads::{random_u64_1k, random_u64_100k, random_u64_keys};
use frost_test_support::trackers::DropTracker;
use proptest::prelude::*;

/// Non-`Clone`, non-`Debug` key whose `Hash` always emits a constant word,
/// forcing seed retry exhaustion whenever two or more distinct keys are built.
#[derive(PartialEq, Eq)]
struct ConstantHashKey(u64);

impl Hash for ConstantHashKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(0xdead_beef);
    }
}

/// Non-`Clone`, non-`Debug` key with normal hashing, used to prove `Clone` and
/// `Debug` on `FrozenStaticFunc<K, V>` require no `Clone`/`Debug` bound on `K`.
#[derive(PartialEq, Eq, Hash)]
struct NonCloneNonDebugKey(u64);

fn assert_snapshot_value<T: SnapshotValue>() {}

fn ptr_in_slice<T>(ptr: *const T, slice: &[T]) -> bool {
    let range = slice.as_ptr_range();
    ptr >= range.start && ptr < range.end
}

fn verify_u64_static_func(keys: &[u64], absent: &[u64]) -> FrozenStaticFunc<u64, u64> {
    let entries: Vec<(u64, u64)> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            (
                k,
                u64::try_from(i)
                    .expect("index fits u64")
                    .wrapping_mul(37)
                    .wrapping_add(11),
            )
        })
        .collect();
    let oracle: HashMap<u64, u64> = entries.iter().copied().collect();

    let func = FrozenStaticFunc::try_from_entries(entries).expect("build FrozenStaticFunc");
    assert_eq!(func.len(), oracle.len());
    assert_eq!(Len::len(&func), oracle.len());
    assert_eq!(func.is_empty(), oracle.is_empty());
    assert_eq!(Len::is_empty(&func), oracle.is_empty());
    assert_eq!(func.values().len(), oracle.len());
    assert_eq!(func.key_retained_bytes(), 0);
    assert_eq!(
        func.index_retained_bytes(),
        func.index().index_retained_bytes()
    );

    for (&k, &v) in &oracle {
        assert_eq!(func.eval_if_nonempty(&k), Some(&v));
        assert_eq!(func.eval_unchecked_member(&k), &v);
    }

    for &q in absent {
        assert!(!oracle.contains_key(&q));
        if func.is_empty() {
            assert_eq!(func.eval_if_nonempty(&q), None);
        } else {
            let returned = func
                .eval_if_nonempty(&q)
                .expect("non-empty static function returns Some for any query");
            assert!(
                ptr_in_slice(returned, func.values()),
                "returned reference must point into stored values slice"
            );
            let unchecked = func.eval_unchecked_member(&q);
            assert!(std::ptr::eq(returned, unchecked));
        }
    }

    func
}

#[test]
fn empty_static_func_eval_and_batch_contracts() {
    let empty_a: FrozenStaticFunc<String, u32> = FrozenStaticFunc::empty();
    let empty_b: FrozenStaticFunc<String, u32> = FrozenStaticFunc::default();
    let empty_c: FrozenStaticFunc<String, u32> =
        FrozenStaticFunc::try_from_entries(Vec::new()).expect("empty entries succeed");

    for func in [&empty_a, &empty_b, &empty_c] {
        assert_eq!(func.len(), 0);
        assert!(func.is_empty());
        assert_eq!(Len::len(func), 0);
        assert!(Len::is_empty(func));
        assert_eq!(func.values(), [] as [u32; 0]);
        assert_eq!(func.key_retained_bytes(), 0);
        assert_eq!(func.index_bits_per_key().to_bits(), 0.0_f64.to_bits());
        assert_eq!(func.eval_if_nonempty("missing"), None);

        let dyn_fn: &dyn StaticFunction<str, Value = u32> = func;
        assert_eq!(dyn_fn.eval_if_nonempty("missing"), None);

        let panicked_inherent = catch_unwind(AssertUnwindSafe(|| {
            let _ = func.eval_unchecked_member("missing");
        }));
        assert!(
            panicked_inherent.is_err(),
            "eval_unchecked_member must panic on empty FrozenStaticFunc"
        );

        let panicked_dyn = catch_unwind(AssertUnwindSafe(|| {
            let _ = dyn_fn.eval_unchecked_member("missing");
        }));
        assert!(
            panicked_dyn.is_err(),
            "dyn StaticFunction::eval_unchecked_member must panic when empty"
        );

        // Two empty slices succeed without evaluating.
        let mut empty_out: [&u32; 0] = [];
        func.eval_unchecked_member_ref_batch(&[] as &[&str], &mut empty_out);
        dyn_fn.eval_unchecked_member_ref_batch(&[], &mut empty_out);

        // Non-empty matching-length batch on an empty function panics without overwriting out.
        let sentinel = 777_u32;
        let mut out = [&sentinel; 2];
        let panicked_batch = catch_unwind(AssertUnwindSafe(|| {
            func.eval_unchecked_member_ref_batch(&["a", "b"], &mut out);
        }));
        assert!(panicked_batch.is_err());
        assert!(std::ptr::eq(out[0], &raw const sentinel));
        assert!(std::ptr::eq(out[1], &raw const sentinel));
    }
}

#[test]
fn singleton_and_boundary_sizes_exact_build_keys_and_nonempty_misses() {
    let empty_absent = [0_u64, 1, 42, u64::MAX];
    let _ = verify_u64_static_func(&[], &empty_absent);

    // N = 1: single value returned for member and for every miss without panicking.
    let single = verify_u64_static_func(&[99], &[0, 1, 98, 100, u64::MAX]);
    assert_eq!(single.values(), &[11]);
    assert_eq!(single.eval_unchecked_member(&0), &11);
    assert_eq!(single.eval_if_nonempty(&u64::MAX), Some(&11));

    for (idx, n) in [2_usize, 3, 5, 16, 63, 64, 65, 255, 512]
        .into_iter()
        .enumerate()
    {
        let seed = 0x5346_5445_5354_0001_u64.wrapping_add(u64::try_from(idx).unwrap());
        let corpus = random_u64_keys(n, 256, seed);
        let _ = verify_u64_static_func(&corpus.keys, &corpus.absent_queries);
    }
}

#[test]
fn borrowed_str_and_bytes_dyn_static_function_and_batch_preflight() {
    let str_func = FrozenStaticFunc::try_from_entries(vec![
        ("alpha".to_string(), 10_u32),
        ("beta".to_string(), 20),
        ("gamma".to_string(), 30),
        (String::new(), 40),
    ])
    .expect("build string static func");

    let dyn_str: &dyn StaticFunction<str, Value = u32> = &str_func;
    assert_eq!(dyn_str.eval_if_nonempty("alpha"), Some(&10));
    assert_eq!(dyn_str.eval_unchecked_member("beta"), &20);
    assert_eq!(dyn_str.eval_unchecked_member("gamma"), &30);
    assert_eq!(dyn_str.eval_unchecked_member(""), &40);

    // Non-member borrowed query returns a stored value without panicking.
    let miss_val = dyn_str
        .eval_if_nonempty("not-present")
        .expect("non-empty static func returns Some on miss");
    assert!(ptr_in_slice(miss_val, str_func.values()));

    let queries = ["gamma", "", "alpha", "beta"];
    let sentinel = 999_u32;
    let mut out = [&sentinel; 4];
    dyn_str.eval_unchecked_member_ref_batch(&queries, &mut out);
    assert_eq!(out, [&30, &40, &10, &20]);

    // Pre-write length mismatch (queries > out and queries < out) panics leaving out untouched.
    let mut short_out = [&sentinel; 2];
    let res = catch_unwind(AssertUnwindSafe(|| {
        str_func.eval_unchecked_member_ref_batch(&["alpha", "beta", "gamma"], &mut short_out);
    }));
    assert!(res.is_err());
    assert!(
        short_out
            .iter()
            .all(|&p| std::ptr::eq(p, &raw const sentinel))
    );

    let mut long_out = [&sentinel; 3];
    let res = catch_unwind(AssertUnwindSafe(|| {
        dyn_str.eval_unchecked_member_ref_batch(&["alpha"], &mut long_out);
    }));
    assert!(res.is_err());
    assert!(
        long_out
            .iter()
            .all(|&p| std::ptr::eq(p, &raw const sentinel))
    );

    // Length mismatch on empty function also fails pre-write without modifying out.
    let empty_func: FrozenStaticFunc<String, u32> = FrozenStaticFunc::empty();
    let mut empty_mismatch_out = [&sentinel; 1];
    let res = catch_unwind(AssertUnwindSafe(|| {
        empty_func.eval_unchecked_member_ref_batch(&["a", "b"], &mut empty_mismatch_out);
    }));
    assert!(res.is_err());
    assert!(std::ptr::eq(empty_mismatch_out[0], &raw const sentinel));

    // Borrowed `&[u8]` queries including empty slice, NUL, and high non-UTF-8 bytes.
    let bytes_func = FrozenStaticFunc::try_from_entries(vec![
        (Vec::new(), 1_u64),
        (vec![0x00], 2),
        (vec![0xff, 0x00, 0xfe], 3),
    ])
    .expect("build byte-slice static func");
    let dyn_bytes: &dyn StaticFunction<[u8], Value = u64> = &bytes_func;
    assert_eq!(dyn_bytes.eval_unchecked_member(b"".as_slice()), &1);
    assert_eq!(dyn_bytes.eval_unchecked_member(b"\x00".as_slice()), &2);
    assert_eq!(
        dyn_bytes.eval_unchecked_member(b"\xff\x00\xfe".as_slice()),
        &3
    );
    let miss_bytes = dyn_bytes
        .eval_if_nonempty(b"\x01\x02".as_slice())
        .expect("non-empty byte static func returns Some on miss");
    assert!(ptr_in_slice(miss_bytes, bytes_func.values()));
}

#[test]
fn non_clone_duplicate_key_and_retry_exhaustion_zero_drop_recovery() {
    // 1. Duplicate key rejection preserves non-Clone keys and values with zero drops.
    let key_tracker = DropTracker::default();
    let val_tracker = DropTracker::default();
    let entries = vec![
        (key_tracker.track("a"), val_tracker.track(10_u32)),
        (key_tracker.track("b"), val_tracker.track(20_u32)),
        (key_tracker.track("a"), val_tracker.track(30_u32)),
        (key_tracker.track("b"), val_tracker.track(40_u32)),
    ];
    key_tracker.assert_counts(4, 0);
    val_tracker.assert_counts(4, 0);

    let dup_err = FrozenStaticFunc::try_from_entries(entries)
        .expect_err("duplicate key must reject build and return entries");
    assert_eq!(
        dup_err.error,
        MphfError::DuplicateKey {
            first: 0,
            second: 2
        }
    );
    key_tracker.assert_counts(4, 0);
    val_tracker.assert_counts(4, 0);

    let recovered = dup_err.into_input();
    let pairs: Vec<(&str, u32)> = recovered
        .iter()
        .map(|(k, v)| (*k.value(), *v.value()))
        .collect();
    assert_eq!(pairs, [("a", 10), ("b", 20), ("a", 30), ("b", 40)]);
    drop(recovered);
    key_tracker.assert_all_dropped(4);
    val_tracker.assert_all_dropped(4);

    // 2. Forced seed retry exhaustion preserves non-Clone keys and values with zero drops.
    let kt = DropTracker::default();
    let vt = DropTracker::default();
    let colliding = vec![
        (kt.track(ConstantHashKey(1)), vt.track(100_u32)),
        (kt.track(ConstantHashKey(2)), vt.track(200_u32)),
        (kt.track(ConstantHashKey(3)), vt.track(300_u32)),
    ];
    let policy = MphfPolicy::default().with_max_retries(2).with_max_pilot(16);
    let retry_err = FrozenStaticFunc::try_from_entries_with_policy(colliding, policy)
        .expect_err("constant-hash distinct keys must exhaust retries");
    assert_eq!(retry_err.error, MphfError::RetryExhausted { attempts: 3 });
    kt.assert_counts(3, 0);
    vt.assert_counts(3, 0);

    let recovered_colliding = retry_err.into_input();
    let recovered_pairs: Vec<(u64, u32)> = recovered_colliding
        .iter()
        .map(|(k, v)| (k.value().0, *v.value()))
        .collect();
    assert_eq!(recovered_pairs, [(1, 100), (2, 200), (3, 300)]);
    drop(recovered_colliding);
    kt.assert_all_dropped(3);
    vt.assert_all_dropped(3);
}

#[test]
fn keys_dropped_on_build_clone_without_key_clone_debug_and_snapshot_value() {
    assert_snapshot_value::<FrozenStaticFunc<String, u32>>();
    assert_snapshot_value::<FrozenStaticFunc<NonCloneNonDebugKey, String>>();

    // Proves all keys are dropped during construction while values remain retained.
    let key_tracker = DropTracker::default();
    let val_tracker = DropTracker::default();
    let entries = vec![
        (key_tracker.track(1_u64), val_tracker.track("one")),
        (key_tracker.track(2_u64), val_tracker.track("two")),
        (key_tracker.track(3_u64), val_tracker.track("three")),
    ];
    let func = FrozenStaticFunc::try_from_entries(entries).expect("build tracked static func");
    key_tracker.assert_all_dropped(3);
    val_tracker.assert_counts(3, 0);
    assert_eq!(func.key_retained_bytes(), 0);
    drop(func);
    val_tracker.assert_all_dropped(3);

    // Proves `Clone` and `Debug` do not require `K: Clone` or `K: Debug`.
    let non_clone_func = FrozenStaticFunc::try_from_entries(vec![
        (NonCloneNonDebugKey(10), "ten".to_string()),
        (NonCloneNonDebugKey(20), "twenty".to_string()),
    ])
    .expect("build static func over !Clone + !Debug keys");
    let cloned = non_clone_func.clone();
    assert_eq!(
        cloned.eval_unchecked_member(&NonCloneNonDebugKey(10)),
        "ten"
    );
    assert_eq!(
        cloned.eval_unchecked_member(&NonCloneNonDebugKey(20)),
        "twenty"
    );
    let dbg = format!("{cloned:?}");
    assert!(dbg.contains("FrozenStaticFunc"));
    assert!(dbg.contains("ten"));
    assert!(dbg.contains("twenty"));
    // The build seed stays out of `Debug` output, in decimal and hex.
    let seed = cloned.index().seed();
    assert!(!dbg.contains(&seed.to_string()));
    assert!(!dbg.contains(&format!("{seed:x}")));
    assert!(!dbg.contains("seed"));
}

#[test]
fn static_func_normative_1k_and_100k_footprint_and_eval() {
    let corpus_1k = random_u64_1k();
    let func_1k = verify_u64_static_func(&corpus_1k.keys, &corpus_1k.absent_queries);
    let bpk_1k = func_1k.index_bits_per_key();
    assert!(
        bpk_1k <= 4.5,
        "1k FrozenStaticFunc index bits/key {bpk_1k:.4} exceeded normative <= 4.5 b/k bound (bytes={})",
        func_1k.index_retained_bytes(),
    );
    assert_eq!(func_1k.key_retained_bytes(), 0);

    let corpus_100k = random_u64_100k();
    let func_100k = verify_u64_static_func(&corpus_100k.keys, &corpus_100k.absent_queries);
    let bpk_100k = func_100k.index_bits_per_key();
    assert!(
        bpk_100k <= 3.8,
        "100k FrozenStaticFunc index bits/key {bpk_100k:.4} exceeded normative <= 3.8 b/k bound (bytes={})",
        func_100k.index_retained_bytes(),
    );
    assert_eq!(func_100k.key_retained_bytes(), 0);

    eprintln!(
        "FrozenStaticFunc index_bits_per_key: n=1000 {bpk_1k:.4} ({} B), n=100000 {bpk_100k:.4} ({} B)",
        func_1k.index_retained_bytes(),
        func_100k.index_retained_bytes(),
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn proptest_static_func_matches_oracle_for_members_and_never_panics_on_misses(
        raw_entries in prop::collection::vec((any::<u64>(), any::<u32>()), 0..96),
        probes in prop::collection::vec(any::<u64>(), 0..64),
    ) {
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        let mut oracle = HashMap::new();
        for (k, v) in raw_entries {
            if seen.insert(k) {
                entries.push((k, v));
                oracle.insert(k, v);
            }
        }

        let func = FrozenStaticFunc::try_from_entries(entries).expect("deduped u64 entries build");
        prop_assert_eq!(func.len(), oracle.len());
        prop_assert_eq!(func.is_empty(), oracle.is_empty());
        prop_assert_eq!(func.key_retained_bytes(), 0);

        for (&k, &v) in &oracle {
            prop_assert_eq!(func.eval_if_nonempty(&k), Some(&v));
            prop_assert_eq!(func.eval_unchecked_member(&k), &v);
        }

        for q in probes {
            if func.is_empty() {
                prop_assert_eq!(func.eval_if_nonempty(&q), None);
            } else {
                let got = func.eval_if_nonempty(&q).expect("non-empty yields Some");
                prop_assert!(ptr_in_slice(got, func.values()));
                if let Some(&expected) = oracle.get(&q) {
                    prop_assert_eq!(*got, expected);
                }
            }
        }
    }
}
