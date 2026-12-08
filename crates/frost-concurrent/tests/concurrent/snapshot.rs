use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use frost::concurrent::{SnapshotGuard, SnapshotStore};
use frost::{Frozen, SealExt};

#[derive(Debug)]
struct DropProbe {
    value: usize,
    drops: Arc<AtomicUsize>,
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

fn tracked_version(value: usize, drops: &Arc<AtomicUsize>) -> Frozen<Vec<DropProbe>> {
    vec![DropProbe {
        value,
        drops: Arc::clone(drops),
    }]
    .seal()
}

#[test]
fn publication_preserves_owned_versions() {
    let store = SnapshotStore::new(vec![1, 2].seal());
    let original = store.load();
    let replaced = store.publish(vec![3, 4].seal());
    assert!(Arc::ptr_eq(&original, &replaced));
    assert_eq!(&**original, &[1, 2]);
    let latest = store.load();
    assert_eq!(&**latest, &[3, 4]);
    assert!(!Arc::ptr_eq(&original, &latest));
    let extracted = store.into_inner();
    assert!(Arc::ptr_eq(&latest, &extracted));
    assert_eq!(&**original, &[1, 2]);
    let empty = SnapshotStore::<Frozen<Vec<usize>>>::default();
    assert_eq!(&**empty.load(), &[] as &[usize]);
}

#[test]
fn guard_and_peek_observe_the_selected_version() {
    let store = SnapshotStore::new(vec![1, 2, 3].seal());
    let original = store.load();
    let guard: SnapshotGuard<Frozen<Vec<i32>>> = store.load_guard();
    assert!(std::ptr::eq(guard.as_ref(), original.as_ref()));

    let calls = Cell::new(0);
    assert_eq!(
        store.peek(|version| {
            calls.set(calls.get() + 1);
            assert!(std::ptr::eq(version, original.as_ref()));
            version.iter().sum::<i32>()
        }),
        6
    );
    assert_eq!(calls.get(), 1);

    store.publish(vec![4, 5, 6].seal());
    assert_eq!(&**guard, &[1, 2, 3]);
    let retained = guard.into_owned();
    assert!(Arc::ptr_eq(&original, &retained));
    assert_eq!(store.peek(|version| version[0]), 4);
}

#[test]
fn many_guards_remain_valid_after_publication_and_store_drop() {
    let store = SnapshotStore::new(vec![17, 23].seal());
    let original = store.load();
    // More than the pinned publisher's fast slots exercises its owned fallback
    // without making the slot count part of Frost's public contract.
    let guards: Vec<_> = (0..64).map(|_| store.load_guard()).collect();
    store.publish(vec![29, 31].seal());
    drop(store);

    for guard in guards {
        assert_eq!(&**guard, &[17, 23]);
        assert!(Arc::ptr_eq(&original, &guard.into_owned()));
    }
}

#[test]
fn conditional_publication_compares_identity_and_returns_displaced_version() {
    let store = SnapshotStore::new(vec![7].seal());
    let stale = store.load();
    let first_displaced = store.publish(vec![7].seal());
    let current = store.load();
    assert!(Arc::ptr_eq(&stale, &first_displaced));
    assert_eq!(&**stale, &**current);
    assert!(!Arc::ptr_eq(&stale, &current));

    let (rejected, observed) = store
        .publish_if_current(&stale, vec![8].seal())
        .unwrap_err();
    assert_eq!(&*rejected, &[8]);
    assert!(Arc::ptr_eq(&current, &observed));
    assert!(Arc::ptr_eq(&current, &store.load()));

    let displaced = store.publish_if_current(&current, rejected).unwrap();
    assert!(Arc::ptr_eq(&current, &displaced));
    assert_eq!(store.peek(|version| version[0]), 8);
    assert_eq!(&**stale, &[7]);
}

#[test]
fn rejected_non_clone_candidate_keeps_its_storage_and_is_dropped_once() {
    let old_drops = Arc::new(AtomicUsize::new(0));
    let current_drops = Arc::new(AtomicUsize::new(0));
    let candidate_drops = Arc::new(AtomicUsize::new(0));
    let store = SnapshotStore::new(tracked_version(0, &old_drops));
    let stale = store.load();
    store.publish(tracked_version(1, &current_drops));

    let candidate = tracked_version(2, &candidate_drops);
    let candidate_storage = candidate.as_ptr();
    let (rejected, observed) = store.publish_if_current(&stale, candidate).unwrap_err();
    assert_eq!(rejected.as_ptr(), candidate_storage);
    assert_eq!(rejected[0].value, 2);
    assert_eq!(observed[0].value, 1);
    assert_eq!(candidate_drops.load(Ordering::Relaxed), 0);

    drop(rejected);
    assert_eq!(candidate_drops.load(Ordering::Relaxed), 1);
    drop(store);
    assert_eq!(current_drops.load(Ordering::Relaxed), 0);
    drop(observed);
    assert_eq!(current_drops.load(Ordering::Relaxed), 1);
    assert_eq!(old_drops.load(Ordering::Relaxed), 0);
    drop(stale);
    assert_eq!(old_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn never_published_equal_value_allocation_is_rejected_with_zero_drops() {
    let current_drops = Arc::new(AtomicUsize::new(0));
    let impostor_drops = Arc::new(AtomicUsize::new(0));
    let candidate_drops = Arc::new(AtomicUsize::new(0));
    let store = SnapshotStore::new(tracked_version(7, &current_drops));
    let current = store.load();

    // Equal contents in an allocation that the store never held.
    let impostor = Arc::new(tracked_version(7, &impostor_drops));
    assert_eq!(impostor[0].value, current[0].value);
    assert!(!Arc::ptr_eq(&impostor, &current));

    let candidate = tracked_version(8, &candidate_drops);
    let candidate_storage = candidate.as_ptr();
    let (rejected, observed) = store.publish_if_current(&impostor, candidate).unwrap_err();
    assert_eq!(rejected.as_ptr(), candidate_storage);
    assert_eq!(rejected[0].value, 8);
    assert!(Arc::ptr_eq(&observed, &current));
    assert!(Arc::ptr_eq(&store.load(), &current));
    assert_eq!(Arc::strong_count(&impostor), 1);
    for drops in [&current_drops, &impostor_drops, &candidate_drops] {
        assert_eq!(drops.load(Ordering::Relaxed), 0);
    }

    // The same input commits against the observed allocation.
    let displaced = store.publish_if_current(&observed, rejected).unwrap();
    assert!(Arc::ptr_eq(&displaced, &current));
    assert_eq!(store.load().as_ptr(), candidate_storage);
    assert_eq!(candidate_drops.load(Ordering::Relaxed), 0);

    drop((current, observed, displaced));
    assert_eq!(current_drops.load(Ordering::Relaxed), 1);
    drop(impostor);
    assert_eq!(impostor_drops.load(Ordering::Relaxed), 1);
    drop(store);
    assert_eq!(candidate_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn racing_conditional_publications_from_one_version_have_one_winner() {
    const WRITERS: usize = 4;
    const ROUNDS: usize = 200;
    for _ in 0..ROUNDS {
        let initial_drops = Arc::new(AtomicUsize::new(0));
        let store = Arc::new(SnapshotStore::new(tracked_version(0, &initial_drops)));
        let initial = store.load();
        let barrier = Arc::new(Barrier::new(WRITERS));
        let writers: Vec<_> = (1..=WRITERS)
            .map(|id| {
                let store = Arc::clone(&store);
                let expected = Arc::clone(&initial);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    let drops = Arc::new(AtomicUsize::new(0));
                    let candidate = tracked_version(id, &drops);
                    let storage = candidate.as_ptr();
                    barrier.wait();
                    let result = store.publish_if_current(&expected, candidate);
                    if let Err((rejected, _)) = &result {
                        // The loser gets its own input back, not a copy.
                        assert_eq!(rejected.as_ptr(), storage);
                        assert_eq!(rejected[0].value, id);
                    }
                    assert_eq!(drops.load(Ordering::Relaxed), 0);
                    result
                })
            })
            .collect();
        let results: Vec<_> = writers
            .into_iter()
            .map(|writer| writer.join().unwrap())
            .collect();

        let published = store.load();
        let mut winners = 0;
        for result in results {
            match result {
                Ok(displaced) => {
                    winners += 1;
                    assert!(Arc::ptr_eq(&displaced, &initial));
                }
                // `initial` is stale after the one commit, so each loser
                // observed the winner's version.
                Err((_, observed)) => assert!(Arc::ptr_eq(&observed, &published)),
            }
        }
        assert_eq!(winners, 1);
        assert_ne!(published[0].value, 0);
        assert_eq!(initial_drops.load(Ordering::Relaxed), 0);
        drop(initial);
        assert_eq!(initial_drops.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn successful_conditional_publication_transfers_non_clone_ownership_once() {
    let old_drops = Arc::new(AtomicUsize::new(0));
    let next_drops = Arc::new(AtomicUsize::new(0));
    let store = SnapshotStore::new(tracked_version(0, &old_drops));
    let expected = store.load();
    let previous = store
        .publish_if_current(&expected, tracked_version(1, &next_drops))
        .unwrap();
    assert!(Arc::ptr_eq(&expected, &previous));
    assert_eq!(old_drops.load(Ordering::Relaxed), 0);
    assert_eq!(next_drops.load(Ordering::Relaxed), 0);
    drop(expected);
    assert_eq!(old_drops.load(Ordering::Relaxed), 0);
    drop(previous);
    assert_eq!(old_drops.load(Ordering::Relaxed), 1);
    assert_eq!(next_drops.load(Ordering::Relaxed), 0);
    drop(store);
    assert_eq!(next_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn update_retries_after_a_forced_conflict_and_returns_its_actual_predecessor() {
    let store = Arc::new(SnapshotStore::new(vec![0_usize].seal()));
    let deriving = Arc::new(Barrier::new(2));
    let published = Arc::new(Barrier::new(2));
    let original = store.load();
    let writer = {
        let store = Arc::clone(&store);
        let deriving = Arc::clone(&deriving);
        let published = Arc::clone(&published);
        std::thread::spawn(move || {
            let mut observations = Vec::new();
            let previous = store.update(|version| {
                let value = version[0];
                observations.push(value);
                if observations.len() == 1 {
                    deriving.wait();
                    published.wait();
                }
                vec![value + 1].seal()
            });
            (previous, observations)
        })
    };

    deriving.wait();
    let displaced = store.publish(vec![10].seal());
    let intervening = store.load();
    published.wait();

    let (previous, observations) = writer.join().unwrap();
    assert_eq!(observations, [0, 10]);
    assert!(Arc::ptr_eq(&original, &displaced));
    assert!(Arc::ptr_eq(&intervening, &previous));
    assert_eq!(store.peek(|version| version[0]), 11);
    assert_eq!(&**original, &[0]);
}

#[test]
fn update_retry_drops_its_rejected_candidate_once_and_publishes_the_next() {
    let initial_drops = Arc::new(AtomicUsize::new(0));
    let intervening_drops = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(SnapshotStore::new(tracked_version(0, &initial_drops)));
    let deriving = Arc::new(Barrier::new(2));
    let published = Arc::new(Barrier::new(2));
    let writer = {
        let store = Arc::clone(&store);
        let deriving = Arc::clone(&deriving);
        let published = Arc::clone(&published);
        std::thread::spawn(move || {
            // One drop counter per derived candidate, in derivation order.
            let mut candidates = Vec::new();
            let previous = store.update(|version| {
                let drops = Arc::new(AtomicUsize::new(0));
                candidates.push((version[0].value, Arc::clone(&drops)));
                if candidates.len() == 1 {
                    deriving.wait();
                    published.wait();
                }
                tracked_version(version[0].value + 1, &drops)
            });
            (previous, candidates)
        })
    };

    deriving.wait();
    let displaced = store.publish(tracked_version(10, &intervening_drops));
    let intervening = store.load();
    published.wait();

    let (previous, candidates) = writer.join().unwrap();
    assert_eq!(displaced[0].value, 0);
    assert!(Arc::ptr_eq(&previous, &intervening));
    let observed: Vec<_> = candidates.iter().map(|(value, _)| *value).collect();
    assert_eq!(observed, [0, 10]);
    // The rejected first candidate was dropped once; the second is current.
    assert_eq!(candidates[0].1.load(Ordering::Relaxed), 1);
    assert_eq!(candidates[1].1.load(Ordering::Relaxed), 0);
    assert_eq!(store.peek(|version| version[0].value), 11);
    assert_eq!(intervening_drops.load(Ordering::Relaxed), 0);
    drop((previous, intervening));
    assert_eq!(intervening_drops.load(Ordering::Relaxed), 1);
    drop(store);
    assert_eq!(candidates[1].1.load(Ordering::Relaxed), 1);
    assert_eq!(initial_drops.load(Ordering::Relaxed), 0);
    drop(displaced);
    assert_eq!(initial_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn guards_keep_a_drop_counted_version_alive_after_store_drop() {
    let old_drops = Arc::new(AtomicUsize::new(0));
    let next_drops = Arc::new(AtomicUsize::new(0));
    let store = SnapshotStore::new(tracked_version(0, &old_drops));
    // More guards than the publisher's fast slots, so both guard forms are held.
    let mut guards: Vec<_> = (0..64).map(|_| store.load_guard()).collect();
    let version = std::ptr::from_ref::<Frozen<Vec<DropProbe>>>(&guards[0]);

    drop(store.publish(tracked_version(1, &next_drops)));
    assert_eq!(old_drops.load(Ordering::Relaxed), 0);
    let current = store.load_guard();
    drop(store);
    // The store released its owner; each guard still protects its version.
    assert_eq!(next_drops.load(Ordering::Relaxed), 0);
    assert_eq!(current[0].value, 1);
    drop(current);
    assert_eq!(next_drops.load(Ordering::Relaxed), 1);

    let last = guards.pop().unwrap();
    for guard in guards {
        assert!(std::ptr::eq(guard.as_ref(), version));
        assert_eq!(guard[0].value, 0);
        drop(guard);
        assert_eq!(old_drops.load(Ordering::Relaxed), 0);
    }
    assert_eq!(last[0].value, 0);
    drop(last);
    assert_eq!(old_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn reader_guard_outlives_the_last_store_owner_on_another_thread() {
    let old_drops = Arc::new(AtomicUsize::new(0));
    let next_drops = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(SnapshotStore::new(tracked_version(0, &old_drops)));
    let loaded = Arc::new(Barrier::new(2));
    let released = Arc::new(Barrier::new(2));
    let reader = {
        let store = Arc::clone(&store);
        let loaded = Arc::clone(&loaded);
        let released = Arc::clone(&released);
        let old_drops = Arc::clone(&old_drops);
        std::thread::spawn(move || {
            let guard = store.load_guard();
            loaded.wait();
            released.wait();
            // This thread now holds the last owner of the store.
            let store = Arc::into_inner(store).expect("the publisher released its owner");
            drop(store);
            assert_eq!(guard[0].value, 0);
            assert_eq!(old_drops.load(Ordering::Relaxed), 0);
            drop(guard);
            old_drops.load(Ordering::Relaxed)
        })
    };

    loaded.wait();
    drop(store.publish(tracked_version(1, &next_drops)));
    drop(store);
    released.wait();
    assert_eq!(reader.join().unwrap(), 1);
    assert_eq!(next_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn update_panic_leaves_that_attempt_unpublished_and_the_store_usable() {
    let store = SnapshotStore::new(vec![3_usize].seal());
    let original = store.load();
    let calls = Cell::new(0);
    let result = catch_unwind(AssertUnwindSafe(|| {
        store.update(|_| {
            calls.set(calls.get() + 1);
            panic!("intentional derivation panic");
        });
    }));
    assert!(result.is_err());
    assert_eq!(calls.get(), 1);
    assert!(Arc::ptr_eq(&original, &store.load()));

    let previous = store.update(|version| vec![version[0] + 1].seal());
    assert!(Arc::ptr_eq(&original, &previous));
    assert_eq!(store.peek(|version| version[0]), 4);
}

#[test]
fn panic_on_a_retry_preserves_the_competing_publication() {
    let store = Arc::new(SnapshotStore::new(vec![0_usize].seal()));
    let deriving = Arc::new(Barrier::new(2));
    let published = Arc::new(Barrier::new(2));
    let writer = {
        let store = Arc::clone(&store);
        let deriving = Arc::clone(&deriving);
        let published = Arc::clone(&published);
        std::thread::spawn(move || {
            let mut calls = 0;
            let result = catch_unwind(AssertUnwindSafe(|| {
                store.update(|version| {
                    calls += 1;
                    if calls == 1 {
                        deriving.wait();
                        published.wait();
                        vec![version[0] + 1].seal()
                    } else {
                        panic!("intentional retry panic");
                    }
                });
            }));
            assert!(result.is_err());
            calls
        })
    };

    deriving.wait();
    store.publish(vec![10].seal());
    let intervening = store.load();
    published.wait();
    assert_eq!(writer.join().unwrap(), 2);
    assert!(Arc::ptr_eq(&intervening, &store.load()));
}

#[test]
fn peek_unwinding_releases_its_guard_and_calls_the_callback_once() {
    let old_drops = Arc::new(AtomicUsize::new(0));
    let next_drops = Arc::new(AtomicUsize::new(0));
    let store = SnapshotStore::new(tracked_version(0, &old_drops));
    let calls = Cell::new(0);
    let result = catch_unwind(AssertUnwindSafe(|| {
        store.peek(|version| {
            calls.set(calls.get() + 1);
            // Snapshot reads hold no live-entry lock. Publication can retire
            // this version while the callback still reads it safely.
            store.publish(tracked_version(1, &next_drops));
            assert_eq!(version[0].value, 0);
            assert_eq!(old_drops.load(Ordering::Relaxed), 0);
            panic!("intentional reader panic");
        });
    }));
    assert!(result.is_err());
    assert_eq!(calls.get(), 1);
    assert_eq!(old_drops.load(Ordering::Relaxed), 1);
    assert_eq!(store.peek(|version| version[0].value), 1);
    drop(store);
    assert_eq!(next_drops.load(Ordering::Relaxed), 1);
}

#[test]
fn competing_updates_have_a_complete_displaced_version_history() {
    const WRITERS: usize = 8;
    const UPDATES: usize = 250;
    let store = Arc::new(SnapshotStore::new(vec![0_usize].seal()));
    let original = store.load();
    let barrier = Arc::new(Barrier::new(WRITERS));
    let writers: Vec<_> = (0..WRITERS)
        .map(|_| {
            let store = Arc::clone(&store);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                (0..UPDATES)
                    .map(|_| store.update(|version| vec![version[0] + 1].seal()))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut displaced: Vec<_> = writers
        .into_iter()
        .flat_map(|writer| writer.join().unwrap())
        .collect();
    displaced.sort_unstable_by_key(|version| version[0]);
    assert!(Arc::ptr_eq(&original, &displaced[0]));
    assert_eq!(displaced.len(), WRITERS * UPDATES);
    for (expected, version) in displaced.iter().enumerate() {
        assert_eq!(&***version, &[expected]);
    }
    assert_eq!(store.peek(|version| version[0]), WRITERS * UPDATES);
}

#[test]
fn readers_hold_one_version_across_a_synchronized_publication() {
    let store = Arc::new(SnapshotStore::new(vec![0, 0].seal()));
    let loaded = Arc::new(Barrier::new(5));
    let published = Arc::new(Barrier::new(5));
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let store = Arc::clone(&store);
            let loaded = Arc::clone(&loaded);
            let published = Arc::clone(&published);
            std::thread::spawn(move || {
                let held = store.load_guard();
                loaded.wait();
                published.wait();
                assert_eq!(&**held, &[0, 0]);
                assert_eq!(store.peek(|version| version.to_vec()), [1, 1]);
            })
        })
        .collect();
    loaded.wait();
    store.publish(vec![1, 1].seal());
    published.wait();
    for reader in readers {
        reader.join().unwrap();
    }
}

#[test]
fn readers_observe_one_complete_published_version() {
    let store = Arc::new(SnapshotStore::new(vec![0_usize, 0].seal()));
    let retained = store.load();
    let barrier = Arc::new(Barrier::new(5));
    let writer = {
        let store = Arc::clone(&store);
        let barrier = Arc::clone(&barrier);
        std::thread::spawn(move || {
            barrier.wait();
            for generation in 1..=2_000 {
                store.publish(vec![generation, generation].seal());
            }
        })
    };
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let store = Arc::clone(&store);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                for iteration in 0..4_000 {
                    let check = |snapshot: &Frozen<Vec<usize>>| {
                        assert_eq!(snapshot.len(), 2);
                        assert_eq!(snapshot[0], snapshot[1]);
                        assert!(snapshot[0] <= 2_000);
                    };
                    match iteration % 3 {
                        0 => check(&store.load()),
                        1 => check(&store.load_guard()),
                        _ => store.peek(check),
                    }
                }
            })
        })
        .collect();
    writer.join().unwrap();
    for reader in readers {
        reader.join().unwrap();
    }
    assert_eq!(&**store.load(), &[2_000, 2_000]);
    assert_eq!(&**retained, &[0, 0]);
}
