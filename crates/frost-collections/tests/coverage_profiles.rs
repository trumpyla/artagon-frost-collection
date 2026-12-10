//! Facade-only isolated-profile coverage probes across the 10 Frost profiles.
//!
//! Direct package test runs on `frost-core`, `frost-integer`, or `frost-mphf`
//! pull `frost-stored/std` via dev-dependencies, activating `frost-core/std`
//! even under `--no-default-features`. Running only this facade integration
//! target under `--no-default-features [--features <profile>]` with
//! `--exclude-from-test` and `--exclude-from-report` isolates the measured
//! Frost library feature closure to each profile.
#![forbid(unsafe_code)]

use frost::prelude::*;

#[derive(Clone, Copy)]
struct CoreSliceSet<'a>(&'a [u32]);

impl SetContains<u32> for CoreSliceSet<'_> {
    fn contains(&self, query: &u32) -> bool {
        self.0.binary_search(query).is_ok()
    }
}

impl BatchContains<u32> for CoreSliceSet<'_> {}

#[test]
fn profile_core_only_probe() {
    use frost::algebra::{Band, BitOr, CheckedSum, Monoid, Semigroup, Sum};
    use frost::policy::{
        Candidate, Eligibility, MemoryBudget, OptimizeFor, PolicyReason, SelectionReceipt,
        TargetFpr,
    };

    fn assert_band<B: Band>(_v: B) {}

    let raw = [10_u32, 20, 30];
    assert_eq!(ContiguousSlice::as_slice(&raw), &[10, 20, 30]);
    assert_eq!(Len::len(&raw), 3);
    assert!(!Len::is_empty(&raw));

    let sealed = raw.seal();
    assert_eq!(Len::len(&sealed), 3);
    assert_eq!(sealed.as_array(), &[10, 20, 30]);
    assert_eq!(sealed.first(), Some(&10));
    assert_eq!(sealed.get(1), Some(&20));
    assert_eq!(sealed.get(2), Some(&30));
    assert_eq!(sealed.get(3), None);

    let collected: Vec<u32> = Elements::elements(&raw).copied().collect();
    assert_eq!(collected, vec![10, 20, 30]);

    let slice_set = CoreSliceSet(sealed.as_array());
    let queries = [5_u32, 10, 25, 30, 40];
    let mut out = [false; 5];
    slice_set.contains_batch(&queries, &mut out);
    assert_eq!(out, [false, true, false, true, false]);
    assert_eq!(slice_set.count_present(&queries), 2);

    let restored = sealed.into_inner();
    assert_eq!(restored, [10, 20, 30]);

    // Verify bare core facade re-exports (`frost::policy`, `frost::algebra`).
    assert_eq!(Sum(2_u64).combine(&Sum(3)), Sum(5));
    assert_eq!(
        CheckedSum::new(u8::MAX).combine(&CheckedSum::new(1)),
        CheckedSum::overflow()
    );
    let or_val = BitOr(0b0101_u8);
    assert_eq!(<BitOr<u8> as Semigroup>::combine(&or_val, &or_val), or_val);
    assert_band(or_val);
    assert_eq!(Sum::<u64>::identity(), Sum(0));

    let fpr = TargetFpr::new(0.01).unwrap();
    assert_eq!(fpr.get(), 0.01);
    let receipt = SelectionReceipt::new(
        1,
        "auto",
        OptimizeFor::Balanced,
        MemoryBudget::UNLIMITED,
        Some("sorted"),
        [Candidate::new(
            "sorted",
            Some(32),
            Eligibility::Eligible,
            PolicyReason::OnlyEligible,
        )],
    );
    assert_eq!(receipt.selected(), Some("sorted"));
}

#[cfg(feature = "alloc")]
#[test]
fn profile_alloc_probe() {
    use frost::adaptive::InlineVec;
    use frost::domain::Interval;
    use frost::family::{MutableOrderedMap, MutableOrderedSet};

    let mut set = MutableOrderedSet::new();
    for item in [30_u32, 10, 20, 10] {
        set.insert(item);
    }
    let frozen_set = set.freeze();
    assert_eq!(frozen_set.len(), 3);
    assert!(frozen_set.contains(&20));
    assert!(!frozen_set.contains(&15));
    let thawed_set = frozen_set.thaw();
    assert_eq!(thawed_set.len(), 3);

    let mut map = MutableOrderedMap::new();
    map.insert("beta", 2_u32);
    map.insert("alpha", 1_u32);
    let frozen_map = map.freeze();
    assert_eq!(frozen_map.get("alpha"), Some(&1));
    assert_eq!(frozen_map.get("gamma"), None);

    let mut inline: InlineVec<u32, 4> = InlineVec::new();
    inline.push(7);
    inline.push(11);
    inline.push(13);
    let frozen_inline = inline.freeze();
    assert_eq!(frozen_inline.as_slice(), &[7, 11, 13]);
    let mut restored_inline = frozen_inline.thaw();
    assert_eq!(restored_inline.pop(), Some(13));
    assert_eq!(restored_inline.as_slice(), &[7, 11]);

    let exact_ok = vec![1_u32, 2, 3].try_freeze_with(ExactLen::<3>).unwrap();
    assert_eq!(exact_ok.into_inner(), [1, 2, 3]);
    let exact_err = vec![1_u32, 2].try_freeze_with(ExactLen::<3>).unwrap_err();
    assert_eq!(exact_err.input, vec![1, 2]);

    let span = Interval::closed(10_u32, 20);
    assert!(span.contains(&15));
    assert!(!span.contains(&21));
}

#[cfg(feature = "int-set")]
#[test]
fn profile_int_set_probe() {
    use frost::integer::{FrozenIntSet, IntSetPolicy};

    let left = FrozenIntSet::try_from_iter([2_u32, 4, 6, 8, 10], IntSetPolicy::auto()).unwrap();
    let right = FrozenIntSet::try_from_iter([4_u32, 6, 12], IntSetPolicy::roaring()).unwrap();

    assert!(left.contains(&6));
    assert!(!left.contains(&7));
    assert_eq!(left.intersection_len(&right), 2);
    assert_eq!(
        left.intersection(&right).iter().collect::<Vec<_>>(),
        vec![4, 6]
    );
    assert_eq!(
        left.union(&right).iter().collect::<Vec<_>>(),
        vec![2, 4, 6, 8, 10, 12]
    );
    assert_eq!(
        left.difference(&right).iter().collect::<Vec<_>>(),
        vec![2, 8, 10]
    );
}

#[cfg(feature = "succinct")]
#[test]
fn profile_succinct_probe() {
    use frost::succinct::{FrozenEliasFanoSet, FrozenRankSelectBitSet};

    let ef = FrozenEliasFanoSet::try_from_iter([12_u64, 30, 45, 60]).unwrap();
    assert!(ef.contains(&30));
    assert!(!ef.contains(&31));
    assert_eq!(ef.rank(&42), 2);
    assert_eq!(ef.select(0), Some(12));
    assert_eq!(ef.select(3), Some(60));
    assert_eq!(ef.select(4), None);

    let bits = FrozenRankSelectBitSet::try_from_ones(16, [1_usize, 4, 9]).unwrap();
    assert!(bits.contains(4));
    assert!(!bits.contains(5));
    assert_eq!(bits.rank1(5), 2);
    assert_eq!(bits.select1(2), Some(9));
}

#[cfg(feature = "interval")]
#[test]
fn profile_interval_probe() {
    use frost::interval::{FrozenIntervalMap, FrozenIntervalSet, Interval, IntervalTree};

    let set: FrozenIntervalSet<u64> = FrozenIntervalSet::from_intervals([10..20, 30..40]);
    assert!(set.contains(&10));
    assert!(set.contains(&19));
    assert!(!set.contains(&20));
    assert!(!set.contains(&25));
    assert!(set.contains(&30));
    assert!(!set.contains(&40));
    assert_eq!(set.count(), 20);

    let map: FrozenIntervalMap<u64, u32> = [(0..10, 1), (10..20, 2)].into_iter().collect();
    assert_eq!(map.get(&9), Some(&1));
    assert_eq!(map.get(&10), Some(&2));
    assert_eq!(map.get(&20), None);

    let mut mutable_tree: IntervalTree<u64, &str> = IntervalTree::new();
    mutable_tree
        .try_insert(Interval::closed(5, 14), "first")
        .unwrap();
    mutable_tree
        .try_insert(Interval::closed(10, 24), "second")
        .unwrap();
    let tree = mutable_tree.freeze().unwrap();
    let mut hits: Vec<&str> = tree.stab(&12).map(|entry| *entry.value).collect();
    hits.sort_unstable();
    assert_eq!(hits, vec!["first", "second"]);
    assert_eq!(tree.stab(&30).count(), 0);
}

#[cfg(feature = "lpm")]
#[test]
fn profile_lpm_probe() {
    use frost::lpm::{FrozenLpmMap, FrozenLpmSet, Ipv4Net};
    use std::net::Ipv4Addr;

    let net8 = Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 8).unwrap();
    let net16 = Ipv4Net::new(Ipv4Addr::new(10, 1, 0, 0), 16).unwrap();

    let routes = FrozenLpmMap::try_from_entries(vec![(net8, "backbone"), (net16, "edge")]).unwrap();
    assert_eq!(
        routes.longest_match(&Ipv4Addr::new(10, 1, 2, 3)),
        Some((&net16, &"edge"))
    );
    assert_eq!(
        routes.longest_match(&Ipv4Addr::new(10, 9, 0, 1)),
        Some((&net8, &"backbone"))
    );
    assert_eq!(routes.longest_match(&Ipv4Addr::new(192, 168, 0, 1)), None);

    let prefix_set = FrozenLpmSet::try_from_prefixes(vec![net8, net16]).unwrap();
    assert_eq!(
        prefix_set.longest_match(&Ipv4Addr::new(10, 1, 9, 9)),
        Some(&net16)
    );
    assert_eq!(
        prefix_set.longest_match(&Ipv4Addr::new(172, 16, 0, 1)),
        None
    );
}

#[cfg(feature = "prefix")]
#[test]
fn profile_prefix_probe() {
    use frost::prefix::{FrozenPrefixMap, FrozenPrefixSet};

    let set: FrozenPrefixSet<String> = ["api", "api/v2", "web"]
        .into_iter()
        .map(String::from)
        .collect();
    assert!(set.contains("api/v2"));
    assert!(!set.contains("api/v3"));
    assert_eq!(set.longest_prefix("api/v2/items"), Some("api/v2"));
    assert_eq!(set.longest_prefix("db/primary"), None);
    assert_eq!(PrefixCount::prefix_count(&set, "api"), 2);

    let map: FrozenPrefixMap<String, u16> = FrozenPrefixMap::try_from_sorted_unique(vec![
        (String::from("svc"), 80),
        (String::from("svc/tls"), 443),
    ])
    .unwrap();
    assert_eq!(map.get("svc/tls"), Some(&443));
    assert_eq!(
        map.longest_prefix_entry("svc/tls/v1"),
        Some(("svc/tls", &443))
    );
    assert_eq!(map.longest_prefix_entry("other"), None);
}

#[cfg(feature = "mphf")]
#[test]
fn profile_mphf_probe() {
    use frost::mphf::{FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc};

    let keys = vec![
        String::from("alpha"),
        String::from("beta"),
        String::from("gamma"),
    ];
    let set = FrozenMphfSet::try_from_unique(keys.clone()).unwrap();
    assert!(set.contains("beta"));
    assert!(!set.contains("delta"));

    let map = FrozenMphfMap::try_from_unique_entries(vec![
        (String::from("alpha"), 1_u32),
        (String::from("beta"), 2_u32),
        (String::from("gamma"), 3_u32),
    ])
    .unwrap();
    assert_eq!(ValueRef::get_ref(&map, "gamma"), Some(&3));
    assert_eq!(ValueRef::get_ref(&map, "delta"), None);

    let func = FrozenStaticFunc::try_from_entries(vec![
        (String::from("alpha"), 10_u32),
        (String::from("beta"), 20_u32),
    ])
    .unwrap();
    assert_eq!(func.eval_unchecked_member("alpha"), &10);
    assert_eq!(func.eval_unchecked_member("beta"), &20);
}

#[cfg(feature = "filter")]
#[test]
fn profile_filter_probe() {
    use frost::filter::{
        BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
        FrozenXor16, Prefiltered,
    };
    use std::collections::BTreeSet;

    let keys: Vec<u64> = (0_u64..64).map(|i| i * 17 + 3).collect();
    let fuse8 = FrozenBinaryFuse8::try_from_keys(keys.clone()).unwrap();
    let fuse16 = FrozenBinaryFuse16::try_from_keys(keys.clone()).unwrap();
    let xor8 = FrozenXor8::try_from_keys(keys.clone()).unwrap();
    let xor16 = FrozenXor16::try_from_keys(keys.clone()).unwrap();
    let bloom = FrozenBlockedBloom::try_from_keys(
        keys.clone(),
        BlockedBloomConfig::bits_per_key(10).unwrap(),
    )
    .unwrap();

    let filters: [&dyn MayContain<u64>; 5] = [&fuse8, &fuse16, &xor8, &xor16, &bloom];
    for key in &keys {
        for filter in &filters {
            assert!(filter.may_contain(key));
        }
    }

    let probe_keys = [keys[0], keys[17], 2_u64, 999_999_u64, keys[63]];
    let mut batch = [false; 5];
    fuse8.may_contain_batch(&probe_keys, &mut batch);
    for (idx, key) in probe_keys.iter().enumerate() {
        assert_eq!(batch[idx], fuse8.may_contain(key));
    }

    let exact = keys.iter().copied().collect::<BTreeSet<_>>().seal();
    let prefiltered = Prefiltered::try_build_set(exact, FrozenBinaryFuse8::try_from_keys).unwrap();
    assert!(prefiltered.contains(&keys[0]));
    assert!(prefiltered.contains(&keys[63]));
    assert!(!prefiltered.contains(&2_u64));
    assert!(!prefiltered.contains(&999_999_u64));
}

#[cfg(feature = "arc-swap-1")]
#[test]
fn profile_concurrent_probe() {
    use frost::concurrent::SnapshotStore;
    use frost::family::FrozenVec;
    use std::sync::Arc;

    let store = SnapshotStore::new(FrozenVec::from([1_u32, 2, 3]));
    let before = store.load();
    let guard = store.load_guard();
    assert_eq!(guard.as_slice(), &[1, 2, 3]);

    let replaced = store.publish(FrozenVec::from([4_u32, 5]));
    assert!(Arc::ptr_eq(&before, &replaced));
    assert_eq!(before.as_slice(), &[1, 2, 3]);
    assert_eq!(guard.as_slice(), &[1, 2, 3]);
    assert_eq!(
        store.peek(|snapshot| snapshot.as_slice().to_vec()),
        vec![4, 5]
    );

    let prior = store.update(|snapshot| {
        let mut next: Vec<u32> = snapshot.as_slice().to_vec();
        next.push(6);
        FrozenVec::from(next)
    });
    assert_eq!(prior.as_slice(), &[4, 5]);
    assert_eq!(store.load().as_slice(), &[4, 5, 6]);
}
