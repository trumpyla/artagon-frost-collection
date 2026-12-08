//! Optional Loom exploration of the production publication policy (the retry
//! loop and conditional publication), with a trusted instrumented atomic
//! store. This does not model arc-swap's implementation.
//!
//! [`tests::ModelStore`] holds its current version behind a Loom mutex, so
//! each load, swap and compare-and-swap is one atomic step. Version handles
//! are Loom `Arc`s: Loom explores every order of their clones and drops and
//! fails an execution that leaks one. The store calls the production
//! `publication::publish_if_current` and `publication::update` functions, as
//! `SnapshotStore` does. A model guard is an owned handle, the form that a
//! production guard can always fall back to.
#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "../../../src/concurrent/publication.rs"]
mod publication;

#[cfg(test)]
mod tests {
    use core::mem;
    use core::ops::Deref;
    use std::sync::Arc as StdArc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use loom::sync::{Arc, Mutex};
    use loom::thread;

    use super::publication::{self, VersionHandle};

    #[derive(Clone, Copy, Debug)]
    struct Version {
        identity: usize,
        value: usize,
    }

    impl Deref for Version {
        type Target = usize;

        fn deref(&self) -> &usize {
            &self.value
        }
    }

    fn builder(threads: usize) -> loom::model::Builder {
        let mut builder = loom::model::Builder::new();
        builder.max_threads = threads;
        builder.max_branches = 256;
        // Do not let environment-variable defaults silently truncate a proof
        // run while retaining a green test status.
        builder.max_permutations = None;
        builder.max_duration = None;
        builder.preemption_bound = None;
        builder.checkpoint_file = None;
        builder.expect_explicit_explore = false;
        builder
    }

    fn explore<const WRITERS: usize>() {
        builder(WRITERS + 1).check(|| {
            let store = Arc::new(Mutex::new(Version {
                identity: 0,
                value: 0,
            }));
            let workers: Vec<_> = (0..WRITERS)
                .map(|_| {
                    let store = Arc::clone(&store);
                    thread::spawn(move || {
                        let current = *store.lock().unwrap();
                        publication::update(
                            current,
                            |value| value + 1,
                            |expected, candidate| {
                                let mut current = store.lock().unwrap();
                                let previous = *current;
                                if current.identity == expected.identity {
                                    *current = Version {
                                        identity: previous.identity + 1,
                                        value: candidate,
                                    };
                                    Ok(previous)
                                } else {
                                    Err((candidate, previous))
                                }
                            },
                        )
                    })
                })
                .collect();
            let mut displaced: Vec<_> = workers
                .into_iter()
                .map(|worker| worker.join().unwrap().value)
                .collect();
            displaced.sort_unstable();
            assert_eq!(displaced, (0..WRITERS).collect::<Vec<_>>());
            let final_version = store.lock().unwrap();
            assert_eq!(final_version.value, WRITERS);
            assert_eq!(final_version.identity, WRITERS);
        });
    }

    #[test]
    fn two_writers_have_no_lost_updates() {
        explore::<2>();
    }

    #[test]
    fn three_writers_have_no_lost_updates() {
        explore::<3>();
    }

    impl<F> VersionHandle<F> for Arc<F> {
        fn new(value: F) -> Self {
            Arc::new(value)
        }

        fn same_allocation(left: &Self, right: &Self) -> bool {
            Arc::ptr_eq(left, right)
        }

        fn into_unique(self) -> Option<F> {
            Arc::try_unwrap(self).ok()
        }
    }

    /// A payload without `Clone` that counts its drops.
    ///
    /// The counter is an ordinary atomic: it records a fact for the
    /// assertions and is not part of the explored protocol.
    struct Tracked {
        value: usize,
        drops: StdArc<AtomicUsize>,
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn tracked(value: usize) -> (Tracked, StdArc<AtomicUsize>) {
        let drops = StdArc::new(AtomicUsize::new(0));
        let version = Tracked {
            value,
            drops: StdArc::clone(&drops),
        };
        (version, drops)
    }

    fn count(drops: &AtomicUsize) -> usize {
        drops.load(Ordering::Relaxed)
    }

    /// The trusted atomic store. Each method mirrors the `SnapshotStore`
    /// method of the same name over the production publication policy.
    struct ModelStore<F> {
        current: Mutex<Arc<F>>,
    }

    impl<F> ModelStore<F> {
        fn new(value: F) -> Self {
            Self {
                current: Mutex::new(Arc::new(value)),
            }
        }

        fn load(&self) -> Arc<F> {
            Arc::clone(&self.current.lock().unwrap())
        }

        fn publish(&self, value: F) -> Arc<F> {
            mem::replace(&mut *self.current.lock().unwrap(), Arc::new(value))
        }

        /// Install `next` only over the allocation of `expected`; return the
        /// observed handle. A rejected `next` is dropped here, unpublished.
        fn compare_and_swap(&self, expected: &Arc<F>, next: Arc<F>) -> Arc<F> {
            let mut current = self.current.lock().unwrap();
            if Arc::ptr_eq(&current, expected) {
                mem::replace(&mut *current, next)
            } else {
                Arc::clone(&current)
            }
        }

        fn publish_if_current(&self, expected: &Arc<F>, value: F) -> Result<Arc<F>, (F, Arc<F>)> {
            publication::publish_if_current(expected, value, |expected, next| {
                self.compare_and_swap(expected, next)
            })
        }

        fn update(&self, derive: impl FnMut(&F) -> F) -> Arc<F> {
            publication::update(self.load(), derive, |expected, next| {
                self.publish_if_current(expected, next)
            })
        }
    }

    #[test]
    fn racing_conditional_publications_have_one_winner_and_return_the_losing_input() {
        builder(3).check(|| {
            let (initial, initial_drops) = tracked(0);
            let store = Arc::new(ModelStore::new(initial));
            let expected = store.load();
            let writers: Vec<_> = (1..=2)
                .map(|id| {
                    let store = Arc::clone(&store);
                    let expected = Arc::clone(&expected);
                    thread::spawn(move || {
                        let (candidate, drops) = tracked(id);
                        let result = store.publish_if_current(&expected, candidate);
                        // Committed or returned: the input is never dropped here.
                        assert_eq!(count(&drops), 0);
                        (result, drops)
                    })
                })
                .collect();
            let results: Vec<_> = writers
                .into_iter()
                .map(|writer| writer.join().unwrap())
                .collect();

            let published = store.load();
            let mut winners = 0;
            for (id, (result, drops)) in (1..=2).zip(results) {
                match result {
                    Ok(displaced) => {
                        winners += 1;
                        assert!(Arc::ptr_eq(&displaced, &expected));
                        assert_eq!(published.value, id);
                    }
                    Err((rejected, observed)) => {
                        assert_eq!(rejected.value, id);
                        assert!(Arc::ptr_eq(&observed, &published));
                        assert_ne!(published.value, id);
                        drop(rejected);
                        assert_eq!(count(&drops), 1);
                    }
                }
            }
            assert_eq!(winners, 1);
            assert_eq!(count(&initial_drops), 0);
            drop(expected);
            assert_eq!(count(&initial_drops), 1);
        });
    }

    #[test]
    fn equal_value_in_a_distinct_allocation_is_rejected_in_every_schedule() {
        let saw_committed = StdArc::new(AtomicBool::new(false));
        let saw_aba_rejected = StdArc::new(AtomicBool::new(false));
        let (committed, aba_rejected) =
            (StdArc::clone(&saw_committed), StdArc::clone(&saw_aba_rejected));
        builder(3).check(move || {
            let (initial, _) = tracked(7);
            let store = Arc::new(ModelStore::new(initial));
            let expected = store.load();
            let publisher = {
                let store = Arc::clone(&store);
                // Unconditionally publish an equal value in a fresh allocation.
                thread::spawn(move || drop(store.publish(tracked(7).0)))
            };
            let conditional = {
                let store = Arc::clone(&store);
                let expected = Arc::clone(&expected);
                let committed = StdArc::clone(&committed);
                let aba_rejected = StdArc::clone(&aba_rejected);
                thread::spawn(move || {
                    // 1. An impostor allocation the store never held is always rejected.
                    let (equal, equal_drops) = tracked(7);
                    let impostor = Arc::new(equal);
                    let (impostor_candidate, impostor_candidate_drops) = tracked(8);
                    let Err((rejected, observed)) =
                        store.publish_if_current(&impostor, impostor_candidate)
                    else {
                        panic!("a distinct allocation matched the current version");
                    };
                    assert_eq!(rejected.value, 8);
                    assert_eq!(observed.value, impostor.value);
                    assert!(!Arc::ptr_eq(&observed, &impostor));
                    assert_eq!(count(&impostor_candidate_drops), 0);
                    assert_eq!(count(&equal_drops), 0);
                    drop(rejected);
                    assert_eq!(count(&impostor_candidate_drops), 1);

                    // 2. ABA-by-value: `expected` was once current; if `publisher`
                    //    replaced it with a fresh equal `7`, CAS must reject with 0 drops.
                    let (candidate, candidate_drops) = tracked(9);
                    match store.publish_if_current(&expected, candidate) {
                        Ok(displaced) => {
                            assert!(Arc::ptr_eq(&displaced, &expected));
                            committed.store(true, Ordering::Relaxed);
                        }
                        Err((rejected, observed)) => {
                            assert_eq!(rejected.value, 9);
                            assert_eq!(observed.value, expected.value);
                            assert!(!Arc::ptr_eq(&observed, &expected));
                            assert_eq!(count(&candidate_drops), 0);
                            aba_rejected.store(true, Ordering::Relaxed);
                            drop(rejected);
                            assert_eq!(count(&candidate_drops), 1);
                        }
                    }
                })
            };
            publisher.join().unwrap();
            conditional.join().unwrap();
            assert!(matches!(store.load().value, 7 | 9));
        });
        assert!(saw_committed.load(Ordering::Relaxed));
        assert!(saw_aba_rejected.load(Ordering::Relaxed));
    }

    #[test]
    fn update_retries_under_contention_and_returns_the_version_it_displaced() {
        let retried = StdArc::new(AtomicBool::new(false));
        let committed_first = StdArc::new(AtomicBool::new(false));
        let (saw_retry, saw_first) = (StdArc::clone(&retried), StdArc::clone(&committed_first));
        builder(3).check(move || {
            let (initial, initial_drops) = tracked(0);
            let store = Arc::new(ModelStore::new(initial));
            let updater = {
                let store = Arc::clone(&store);
                thread::spawn(move || {
                    let mut candidates = Vec::new();
                    let previous = store.update(|version| {
                        let (next, drops) = tracked(version.value + 1);
                        candidates.push((version.value, drops));
                        next
                    });
                    (previous, candidates)
                })
            };
            let publisher = {
                let store = Arc::clone(&store);
                thread::spawn(move || store.publish(tracked(10).0))
            };
            let (previous, candidates) = updater.join().unwrap();
            let displaced = publisher.join().unwrap();
            let observed: Vec<_> = candidates.iter().map(|(value, _)| *value).collect();
            let current = store.load();

            if previous.value == 0 {
                // The update committed first; the publication displaced it.
                assert_eq!(observed, [0]);
                assert_eq!(displaced.value, 1);
                assert_eq!(current.value, 10);
                saw_first.store(true, Ordering::Relaxed);
            } else {
                // The publication committed first. The update displaced that
                // exact version, after a retry if it had derived from 0.
                assert_eq!(previous.value, 10);
                assert_eq!(displaced.value, 0);
                assert_eq!(current.value, 11);
                assert!(observed == [10] || observed == [0, 10]);
                if observed.len() == 2 {
                    // The rejected candidate was dropped once, unpublished.
                    assert_eq!(count(&candidates[0].1), 1);
                    saw_retry.store(true, Ordering::Relaxed);
                }
            }
            let committed = candidates.last().unwrap();
            assert_eq!(count(&committed.1), 0);
            // Releasing every handle and the store drops each version once.
            drop((previous, displaced, current));
            drop(store);
            assert_eq!(count(&committed.1), 1);
            assert_eq!(count(&initial_drops), 1);
        });
        // The exploration reached both commit orders, including a forced retry.
        assert!(retried.load(Ordering::Relaxed));
        assert!(committed_first.load(Ordering::Relaxed));
    }

    #[test]
    fn reader_version_survives_store_drop_and_is_released_once() {
        let read_old = StdArc::new(AtomicBool::new(false));
        let read_new = StdArc::new(AtomicBool::new(false));
        let (saw_old, saw_new) = (StdArc::clone(&read_old), StdArc::clone(&read_new));
        builder(2).check(move || {
            let (old, old_drops) = tracked(0);
            let (new, new_drops) = tracked(1);
            let store = Arc::new(ModelStore::new(old));
            let reader = {
                let store = Arc::clone(&store);
                thread::spawn(move || {
                    let guard = store.load();
                    // Either thread can hold the last owner of the store.
                    drop(store);
                    guard
                })
            };
            drop(store.publish(new));
            drop(store);
            let guard = reader.join().unwrap();

            // The store is gone. The guarded version is intact and unreleased.
            let (kept, other) = if guard.value == 0 {
                saw_old.store(true, Ordering::Relaxed);
                (&old_drops, &new_drops)
            } else {
                assert_eq!(guard.value, 1);
                saw_new.store(true, Ordering::Relaxed);
                (&new_drops, &old_drops)
            };
            assert_eq!(count(kept), 0);
            assert_eq!(count(other), 1);
            drop(guard);
            assert_eq!(count(kept), 1);
        });
        assert!(read_old.load(Ordering::Relaxed));
        assert!(read_new.load(Ordering::Relaxed));
    }
}
