//! Parameterized contract conformance suite for `frost-concurrent`.
//!
//! Exercises `SnapshotStore` and `SnapshotGuard` via `assert_snapshot_store!`,
//! `assert_frost_publication!`, `assert_frost_rejected!`, and `assert_frost_value!`,
//! plus live concurrent backends (`dashmap-6`, `scc-3`, `crossbeam-skiplist-0_1`)
//! and default trait methods via `assert_frost_queries!`.

use std::collections::{BTreeMap, BTreeSet};

use frost_concurrent::concurrent::{
    ConcurrentLookup, ConcurrentSetLookup, LiveElementType, LiveMapTypes,
};
use frost_test_support::assert_frost_queries;
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope};

/// Minimal reference set exercising the default `ConcurrentSetLookup::contains`
/// and `ConcurrentSetLookup::get_cloned` implementations against `BTreeSet`.
struct DefaultTraitSet(BTreeSet<String>);

impl LiveElementType for DefaultTraitSet {
    type Item = String;
}

impl ConcurrentSetLookup<str> for DefaultTraitSet {
    fn with_value<R>(&self, key: &str, read: impl FnOnce(&Self::Item) -> R) -> Option<R> {
        self.0.get(key).map(read)
    }
}

/// Minimal reference map exercising the default `ConcurrentLookup::get_cloned`
/// implementation against `BTreeMap`.
struct DefaultTraitMap(BTreeMap<String, usize>);

impl LiveMapTypes for DefaultTraitMap {
    type Key = String;
    type Value = usize;
}

impl ConcurrentLookup<str> for DefaultTraitMap {
    fn with_entry<R>(
        &self,
        key: &str,
        read: impl FnOnce(&Self::Key, &Self::Value) -> R,
    ) -> Option<R> {
        self.0.get_key_value(key).map(|(k, v)| read(k, v))
    }
}

fn key_for(i: usize) -> String {
    format!("key-{i:02}")
}

fn boundary_key_fixtures() -> Vec<(&'static str, Vec<String>)> {
    let names = ["empty", "singleton", "pair", "triple", "n17"];
    names
        .into_iter()
        .zip(BOUNDARY_SIZES)
        .map(|(name, n)| (name, (0..n).map(key_for).collect()))
        .collect()
}

fn probe_keys(members: &[String]) -> Vec<String> {
    let mut out = members.to_vec();
    out.push(String::from("missing-alpha"));
    out.push(String::from("missing-omega"));
    out.push(String::new());
    out
}

#[test]
fn concurrent_trait_defaults_match_ordered_oracles() {
    let fixtures = boundary_key_fixtures();
    assert_frost_queries!(
        scope: ContractScope::new("concurrent_set_default", "std"),
        step: "default_contains_and_get_cloned",
        fixtures: &fixtures,
        build: |keys| DefaultTraitSet(keys.iter().cloned().collect()),
        queries: |keys| probe_keys(keys),
        query: |set, q| {
            let has = set.contains(q.as_str());
            let cloned = set.get_cloned(q.as_str());
            let seen = set.with_value(q.as_str(), String::len);
            (has, cloned, seen)
        },
        trait_query: |set, q| {
            let has = <DefaultTraitSet as ConcurrentSetLookup<str>>::contains(set, q.as_str());
            let cloned = <DefaultTraitSet as ConcurrentSetLookup<str>>::get_cloned(set, q.as_str());
            let seen = <DefaultTraitSet as ConcurrentSetLookup<str>>::with_value(
                set,
                q.as_str(),
                String::len,
            );
            (has, cloned, seen)
        },
        model: |keys, q| {
            let model: BTreeSet<&String> = keys.iter().collect();
            let has = model.contains(q);
            (has, has.then(|| q.clone()), has.then_some(q.len()))
        },
        relation: |_q, obs, expected| {
            if obs == expected {
                Ok(())
            } else {
                Err(format!("expected {expected:?}, got {obs:?}"))
            }
        },
    );

    assert_frost_queries!(
        scope: ContractScope::new("concurrent_map_default", "std"),
        step: "default_get_cloned",
        fixtures: &fixtures,
        build: |keys| {
            DefaultTraitMap(
                keys.iter()
                    .enumerate()
                    .map(|(i, k)| (k.clone(), i * 11))
                    .collect(),
            )
        },
        queries: |keys| probe_keys(keys),
        query: |map, q| {
            (
                map.get_cloned(q.as_str()),
                map.with_entry(q.as_str(), |k, v| (k.clone(), *v)),
            )
        },
        trait_query: |map, q| {
            (
                <DefaultTraitMap as ConcurrentLookup<str>>::get_cloned(map, q.as_str()),
                <DefaultTraitMap as ConcurrentLookup<str>>::with_entry(map, q.as_str(), |k, v| {
                    (k.clone(), *v)
                }),
            )
        },
        model: |keys, q| {
            let model: BTreeMap<&String, usize> =
                keys.iter().enumerate().map(|(i, k)| (k, i * 11)).collect();
            let val = model.get(q).copied();
            (val, val.map(|v| (q.clone(), v)))
        },
        relation: |_q, obs, expected| {
            if obs == expected {
                Ok(())
            } else {
                Err(format!("expected {expected:?}, got {obs:?}"))
            }
        },
    );
}

#[cfg(feature = "arc-swap-1")]
mod snapshot_contracts {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use frost_concurrent::concurrent::{SnapshotGuard, SnapshotStore};
    use frost_concurrent::{Frozen, SealExt};
    use frost_test_support::contracts::ContractScope;
    use frost_test_support::trackers::{DropTracked, DropTracker};
    use frost_test_support::{
        assert_frost_publication, assert_frost_rejected, assert_frost_value, assert_snapshot_store,
    };

    type VecGen = Frozen<Vec<DropTracked<i64>>>;
    type MapGen = Frozen<BTreeMap<i64, DropTracked<i64>>>;

    /// Adapter handle preserving real `Arc<G>` allocation identity across
    /// `load`/`publish`/`publish_if_current` while lending the observed `i64`
    /// inside `SnapshotStore::update(&F)` without requiring `G: Clone`.
    enum OwnedHandle<G> {
        Real(Arc<G>),
        CallbackView(i64),
    }

    #[test]
    fn snapshot_store_publication_contract() {
        assert_snapshot_store!(
            scope: ContractScope::new("snapshot_store_vec", "arc-swap-1"),
            make_gen: |val, tracker: &DropTracker| vec![tracker.track(val)].seal(),
            new_store: SnapshotStore::new,
            load_owned: |store: &SnapshotStore<VecGen>| OwnedHandle::Real(store.load()),
            load_guard: SnapshotStore::load_guard,
            publish: |store: &SnapshotStore<VecGen>, next: VecGen| {
                OwnedHandle::Real(store.publish(next))
            },
            publish_if_current: |store: &SnapshotStore<VecGen>, expected: &OwnedHandle<VecGen>, next: VecGen| {
                let OwnedHandle::Real(expected_arc) = expected else {
                    unreachable!("CAS expected handle is always a real Arc");
                };
                store
                    .publish_if_current(expected_arc, next)
                    .map(OwnedHandle::Real)
                    .map_err(|(rej, obs)| (rej, OwnedHandle::Real(obs)))
            },
            update: |store: &SnapshotStore<VecGen>,
                     derive: &dyn Fn(&OwnedHandle<VecGen>) -> VecGen| {
                OwnedHandle::Real(store.update(|cur| {
                    let view = OwnedHandle::CallbackView(*cur[0].value());
                    derive(&view)
                }))
            },
            observe_owned: |h: &OwnedHandle<VecGen>| match h {
                OwnedHandle::Real(arc) => *arc[0].value(),
                OwnedHandle::CallbackView(val) => *val,
            },
            observe_guard: |guard: &SnapshotGuard<VecGen>| *guard[0].value(),
            same_version: |a: &OwnedHandle<VecGen>, b: &OwnedHandle<VecGen>| match (a, b) {
                (OwnedHandle::Real(x), OwnedHandle::Real(y)) => Arc::ptr_eq(x, y),
                _ => false,
            },
        );
    }

    #[test]
    fn snapshot_store_publication_alias_btree_contract() {
        assert_frost_publication!(
            scope: ContractScope::new("snapshot_store_btree", "arc-swap-1"),
            make_gen: |val, tracker: &DropTracker| {
                let mut map = BTreeMap::new();
                map.insert(0_i64, tracker.track(val));
                map.seal()
            },
            new_store: SnapshotStore::new,
            load_owned: |store: &SnapshotStore<MapGen>| OwnedHandle::Real(store.load()),
            load_guard: SnapshotStore::load_guard,
            publish: |store: &SnapshotStore<MapGen>, next: MapGen| {
                OwnedHandle::Real(store.publish(next))
            },
            publish_if_current: |store: &SnapshotStore<MapGen>, expected: &OwnedHandle<MapGen>, next: MapGen| {
                let OwnedHandle::Real(expected_arc) = expected else {
                    unreachable!("CAS expected handle is always a real Arc");
                };
                store
                    .publish_if_current(expected_arc, next)
                    .map(OwnedHandle::Real)
                    .map_err(|(rej, obs)| (rej, OwnedHandle::Real(obs)))
            },
            update: |store: &SnapshotStore<MapGen>,
                     derive: &dyn Fn(&OwnedHandle<MapGen>) -> MapGen| {
                OwnedHandle::Real(store.update(|cur| {
                    let view =
                        OwnedHandle::CallbackView(*cur.get(&0).expect("key 0 present").value());
                    derive(&view)
                }))
            },
            observe_owned: |h: &OwnedHandle<MapGen>| match h {
                OwnedHandle::Real(arc) => *arc.get(&0).expect("key 0 present").value(),
                OwnedHandle::CallbackView(val) => *val,
            },
            observe_guard: |guard: &SnapshotGuard<MapGen>| {
                *guard.get(&0).expect("key 0 present").value()
            },
            same_version: |a: &OwnedHandle<MapGen>, b: &OwnedHandle<MapGen>| match (a, b) {
                (OwnedHandle::Real(x), OwnedHandle::Real(y)) => Arc::ptr_eq(x, y),
                _ => false,
            },
        );
    }

    #[test]
    fn snapshot_store_default_debug_guard_and_into_inner() {
        let empty_store: SnapshotStore<Frozen<Vec<i32>>> = SnapshotStore::default();
        assert!(empty_store.load().is_empty());
        let empty_guard = empty_store.load_guard();
        assert!(empty_guard.as_ref().is_empty());

        let populated = SnapshotStore::new(vec![10, 20, 30].seal());
        let populated_guard = populated.load_guard();
        assert_eq!(&**populated_guard.as_ref(), &[10, 20, 30]);
        assert_eq!(populated.peek(|v| v.iter().sum::<i32>()), 60);

        assert_frost_value!(
            scope: ContractScope::new("snapshot_store", "arc-swap-1"),
            empty: Some(&empty_store),
            nonempty: &populated,
            check_debug: |is_empty, compact, pretty| {
                assert!(compact.contains("SnapshotStore"));
                assert!(pretty.contains("SnapshotStore"));
                assert!(compact.contains("current"));
                if !is_empty {
                    assert!(compact.contains("10") && compact.contains("30"));
                }
            },
            flags: [debug],
        );

        assert_frost_value!(
            scope: ContractScope::new("snapshot_guard", "arc-swap-1"),
            empty: Some(&empty_guard),
            nonempty: &populated_guard,
            check_debug: |is_empty, compact, pretty| {
                assert!(compact.contains("SnapshotGuard"));
                assert!(pretty.contains("SnapshotGuard"));
                if !is_empty {
                    assert!(compact.contains("20"));
                }
            },
            flags: [debug],
        );

        let retained_from_guard = populated_guard.into_owned();
        let extracted = populated.into_inner();
        assert!(Arc::ptr_eq(&retained_from_guard, &extracted));
        assert_eq!(&**extracted, &[10, 20, 30]);
    }

    #[test]
    fn snapshot_store_rejected_move_only_recovery() {
        let tracked_store = SnapshotStore::new(Vec::<DropTracked<usize>>::new().seal());
        let tracked_stale = tracked_store.load();
        let _ = tracked_store.publish(Vec::<DropTracked<usize>>::new().seal());
        let tracked_current = tracked_store.load();
        assert!(!Arc::ptr_eq(&tracked_stale, &tracked_current));

        assert_frost_rejected!(
            scope: ContractScope::new("snapshot_store", "arc-swap-1"),
            step: "stale_cas_recovery",
            fresh: |tracker| {
                let items: Vec<DropTracked<usize>> = (0..5).map(|i| tracker.track(i * 10)).collect();
                let ids: Vec<usize> = items.iter().map(|t| *t.value()).collect();
                (items.seal(), ids)
            },
            try_build: |candidate| tracked_store.publish_if_current(&tracked_stale, candidate),
            split_error: |(recovered, observed)| (observed, recovered),
            expect_error: |observed| {
                assert!(Arc::ptr_eq(observed, &tracked_current));
            },
            identities: |recovered| recovered.iter().map(|t| *t.value()).collect(),
            retry: |recovered, _tracker| {
                let displaced = tracked_store
                    .publish_if_current(&tracked_current, recovered)
                    .expect("retry with observed current handle must succeed");
                assert!(Arc::ptr_eq(&displaced, &tracked_current));
                assert_eq!(tracked_store.load().len(), 5);
                let committed = tracked_store.publish(Vec::new().seal());
                assert_eq!(committed.len(), 5);
                drop(committed);
            },
        );
    }
}

#[cfg(feature = "dashmap-6")]
mod dashmap_contracts {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Barrier};
    use std::thread;

    use frost_concurrent::backend::dashmap::{DashMap, DashSet};
    use frost_concurrent::concurrent::{ConcurrentLookup, ConcurrentSetLookup, ConcurrentUpdate};
    use frost_test_support::assert_frost_queries;
    use frost_test_support::contracts::ContractScope;

    use super::{boundary_key_fixtures, probe_keys};

    #[test]
    fn dashmap_live_map_and_update_contract() {
        let fixtures = boundary_key_fixtures();
        assert_frost_queries!(
            scope: ContractScope::new("dashmap", "dashmap-6"),
            step: "map_lookup_ufcs",
            fixtures: &fixtures,
            build: |keys| {
                let map = DashMap::new();
                for (i, k) in keys.iter().enumerate() {
                    map.insert(k.clone(), i * 7);
                }
                map
            },
            queries: |keys| probe_keys(keys),
            query: |map, q| {
                (
                    map.with_entry(q.as_str(), |k, v| (k.clone(), *v)),
                    map.get_cloned(q.as_str()),
                )
            },
            trait_query: |map, q| {
                (
                    <DashMap<String, usize> as ConcurrentLookup<str>>::with_entry(
                        map,
                        q.as_str(),
                        |k, v| (k.clone(), *v),
                    ),
                    <DashMap<String, usize> as ConcurrentLookup<str>>::get_cloned(map, q.as_str()),
                )
            },
            model: |keys, q| {
                let model: BTreeMap<&String, usize> =
                    keys.iter().enumerate().map(|(i, k)| (k, i * 7)).collect();
                let val = model.get(q).copied();
                (val.map(|v| (q.clone(), v)), val)
            },
            relation: |_q, obs, expected| {
                if obs == expected {
                    Ok(())
                } else {
                    Err(format!("expected {expected:?}, got {obs:?}"))
                }
            },
        );

        let map: Arc<DashMap<String, usize>> = Arc::new(DashMap::new());
        map.insert(String::from("counter"), 0);
        assert_eq!(
            <DashMap<String, usize> as ConcurrentUpdate<str>>::with_entry_mut(
                &*map,
                "absent",
                |_, v| {
                    *v += 1;
                    *v
                }
            ),
            None
        );
        assert!(!map.contains_key("absent"));

        let barrier = Arc::new(Barrier::new(4));
        thread::scope(|s| {
            for _ in 0..4 {
                let m = Arc::clone(&map);
                let b = Arc::clone(&barrier);
                s.spawn(move || {
                    b.wait();
                    for _ in 0..50 {
                        let _ = m.with_entry_mut("counter", |k, v| {
                            assert_eq!(k, "counter");
                            *v += 1;
                        });
                    }
                });
            }
        });
        assert_eq!(map.get_cloned("counter"), Some(200));
    }

    #[test]
    fn dashmap_live_set_contract() {
        let fixtures = boundary_key_fixtures();
        assert_frost_queries!(
            scope: ContractScope::new("dashset", "dashmap-6"),
            step: "set_lookup_ufcs",
            fixtures: &fixtures,
            build: |keys| {
                let set = DashSet::new();
                for k in keys {
                    set.insert(k.clone());
                }
                set
            },
            queries: |keys| probe_keys(keys),
            query: |set, q| {
                (
                    set.contains(q.as_str()),
                    set.with_value(q.as_str(), String::len),
                    set.get_cloned(q.as_str()),
                )
            },
            trait_query: |set, q| {
                (
                    <DashSet<String> as ConcurrentSetLookup<str>>::contains(set, q.as_str()),
                    <DashSet<String> as ConcurrentSetLookup<str>>::with_value(
                        set,
                        q.as_str(),
                        String::len,
                    ),
                    <DashSet<String> as ConcurrentSetLookup<str>>::get_cloned(set, q.as_str()),
                )
            },
            model: |keys, q| {
                let model: BTreeSet<&String> = keys.iter().collect();
                let has = model.contains(q);
                (has, has.then_some(q.len()), has.then(|| q.clone()))
            },
            relation: |_q, obs, expected| {
                if obs == expected {
                    Ok(())
                } else {
                    Err(format!("expected {expected:?}, got {obs:?}"))
                }
            },
        );
    }
}

#[cfg(feature = "scc-3")]
mod scc_contracts {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Barrier};
    use std::thread;

    use frost_concurrent::backend::scc::{HashMap as SccHashMap, HashSet as SccHashSet};
    use frost_concurrent::concurrent::{ConcurrentLookup, ConcurrentSetLookup, ConcurrentUpdate};
    use frost_test_support::assert_frost_queries;
    use frost_test_support::contracts::ContractScope;

    use super::{boundary_key_fixtures, probe_keys};

    #[test]
    fn scc_live_map_and_update_contract() {
        let fixtures = boundary_key_fixtures();
        assert_frost_queries!(
            scope: ContractScope::new("scc_hashmap", "scc-3"),
            step: "map_lookup_ufcs",
            fixtures: &fixtures,
            build: |keys| {
                let map = SccHashMap::new();
                for (i, k) in keys.iter().enumerate() {
                    let _ = map.insert_sync(k.clone(), i * 13);
                }
                map
            },
            queries: |keys| probe_keys(keys),
            query: |map, q| {
                (
                    map.with_entry(q.as_str(), |k, v| (k.clone(), *v)),
                    map.get_cloned(q.as_str()),
                )
            },
            trait_query: |map, q| {
                (
                    <SccHashMap<String, usize> as ConcurrentLookup<str>>::with_entry(
                        map,
                        q.as_str(),
                        |k, v| (k.clone(), *v),
                    ),
                    <SccHashMap<String, usize> as ConcurrentLookup<str>>::get_cloned(
                        map,
                        q.as_str(),
                    ),
                )
            },
            model: |keys, q| {
                let model: BTreeMap<&String, usize> =
                    keys.iter().enumerate().map(|(i, k)| (k, i * 13)).collect();
                let val = model.get(q).copied();
                (val.map(|v| (q.clone(), v)), val)
            },
            relation: |_q, obs, expected| {
                if obs == expected {
                    Ok(())
                } else {
                    Err(format!("expected {expected:?}, got {obs:?}"))
                }
            },
        );

        let map: Arc<SccHashMap<String, usize>> = Arc::new(SccHashMap::new());
        let _ = map.insert_sync(String::from("counter"), 0);
        assert_eq!(
            <SccHashMap<String, usize> as ConcurrentUpdate<str>>::with_entry_mut(
                &*map,
                "absent",
                |_, v| {
                    *v += 1;
                    *v
                }
            ),
            None
        );

        let barrier = Arc::new(Barrier::new(4));
        thread::scope(|s| {
            for _ in 0..4 {
                let m = Arc::clone(&map);
                let b = Arc::clone(&barrier);
                s.spawn(move || {
                    b.wait();
                    for _ in 0..50 {
                        let _ = m.with_entry_mut("counter", |k, v| {
                            assert_eq!(k, "counter");
                            *v += 1;
                        });
                    }
                });
            }
        });
        assert_eq!(map.get_cloned("counter"), Some(200));
    }

    #[test]
    fn scc_live_set_contract() {
        let fixtures = boundary_key_fixtures();
        assert_frost_queries!(
            scope: ContractScope::new("scc_hashset", "scc-3"),
            step: "set_lookup_ufcs",
            fixtures: &fixtures,
            build: |keys| {
                let set = SccHashSet::new();
                for k in keys {
                    let _ = set.insert_sync(k.clone());
                }
                set
            },
            queries: |keys| probe_keys(keys),
            query: |set, q| {
                (
                    set.contains(q.as_str()),
                    set.with_value(q.as_str(), String::len),
                    set.get_cloned(q.as_str()),
                )
            },
            trait_query: |set, q| {
                (
                    <SccHashSet<String> as ConcurrentSetLookup<str>>::contains(set, q.as_str()),
                    <SccHashSet<String> as ConcurrentSetLookup<str>>::with_value(
                        set,
                        q.as_str(),
                        String::len,
                    ),
                    <SccHashSet<String> as ConcurrentSetLookup<str>>::get_cloned(set, q.as_str()),
                )
            },
            model: |keys, q| {
                let model: BTreeSet<&String> = keys.iter().collect();
                let has = model.contains(q);
                (has, has.then_some(q.len()), has.then(|| q.clone()))
            },
            relation: |_q, obs, expected| {
                if obs == expected {
                    Ok(())
                } else {
                    Err(format!("expected {expected:?}, got {obs:?}"))
                }
            },
        );
    }
}

#[cfg(feature = "crossbeam-skiplist-0_1")]
mod skiplist_contracts {
    use std::collections::{BTreeMap, BTreeSet};

    use frost_concurrent::backend::crossbeam_skiplist::{SkipMap, SkipSet};
    use frost_concurrent::concurrent::{ConcurrentLookup, ConcurrentSetLookup};
    use frost_test_support::assert_frost_queries;
    use frost_test_support::contracts::ContractScope;

    use super::{boundary_key_fixtures, probe_keys};

    #[test]
    fn skiplist_live_lookup_and_set_contracts() {
        let fixtures = boundary_key_fixtures();
        assert_frost_queries!(
            scope: ContractScope::new("skipmap", "crossbeam-skiplist-0_1"),
            step: "map_lookup_ufcs",
            fixtures: &fixtures,
            build: |keys| {
                let map = SkipMap::new();
                for (i, k) in keys.iter().enumerate() {
                    map.insert(k.clone(), i * 17);
                }
                map
            },
            queries: |keys| probe_keys(keys),
            query: |map, q| {
                (
                    map.with_entry(q.as_str(), |k, v| (k.clone(), *v)),
                    map.get_cloned(q.as_str()),
                )
            },
            trait_query: |map, q| {
                (
                    <SkipMap<String, usize> as ConcurrentLookup<str>>::with_entry(
                        map,
                        q.as_str(),
                        |k, v| (k.clone(), *v),
                    ),
                    <SkipMap<String, usize> as ConcurrentLookup<str>>::get_cloned(map, q.as_str()),
                )
            },
            model: |keys, q| {
                let model: BTreeMap<&String, usize> =
                    keys.iter().enumerate().map(|(i, k)| (k, i * 17)).collect();
                let val = model.get(q).copied();
                (val.map(|v| (q.clone(), v)), val)
            },
            relation: |_q, obs, expected| {
                if obs == expected {
                    Ok(())
                } else {
                    Err(format!("expected {expected:?}, got {obs:?}"))
                }
            },
        );

        assert_frost_queries!(
            scope: ContractScope::new("skipset", "crossbeam-skiplist-0_1"),
            step: "set_lookup_ufcs",
            fixtures: &fixtures,
            build: |keys| {
                let set = SkipSet::new();
                for k in keys {
                    set.insert(k.clone());
                }
                set
            },
            queries: |keys| probe_keys(keys),
            query: |set, q| {
                (
                    set.contains(q.as_str()),
                    set.with_value(q.as_str(), String::len),
                    set.get_cloned(q.as_str()),
                )
            },
            trait_query: |set, q| {
                (
                    <SkipSet<String> as ConcurrentSetLookup<str>>::contains(set, q.as_str()),
                    <SkipSet<String> as ConcurrentSetLookup<str>>::with_value(
                        set,
                        q.as_str(),
                        String::len,
                    ),
                    <SkipSet<String> as ConcurrentSetLookup<str>>::get_cloned(set, q.as_str()),
                )
            },
            model: |keys, q| {
                let model: BTreeSet<&String> = keys.iter().collect();
                let has = model.contains(q);
                (has, has.then_some(q.len()), has.then(|| q.clone()))
            },
            relation: |_q, obs, expected| {
                if obs == expected {
                    Ok(())
                } else {
                    Err(format!("expected {expected:?}, got {obs:?}"))
                }
            },
        );
    }
}
