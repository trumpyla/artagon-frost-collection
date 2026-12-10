//! Concurrent snapshot publication (`S`) conformance runners and macros.
//!
//! Uses deterministic channel handshakes with bounded deadlock-guard timeouts
//! (zero sleeps, zero timing assertions) to verify:
//! - unconditional `publish` vs allocation-identity `publish_if_current`,
//! - stale equal-content CAS rejection returning the exact move-only candidate
//!   and currently observed generation without cloning or dropping,
//! - coordinated multi-threaded `update` retry producing a cumulative history,
//! - reader guard survival after dropping the store, and
//! - exact owner release (`DropTracker::assert_all_dropped`) once the final
//!   guard and handle drop.

use std::fmt::Debug;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::contracts::ContractScope;
use crate::contracts::ownership::panic_payload_message;
use crate::trackers::DropTracker;

/// Capabilities supplied by a snapshot store family for [`run_snapshot_publication`].
#[allow(clippy::struct_field_names)]
pub struct SnapshotStoreOps<
    MakeGen,
    NewStore,
    LoadOwned,
    LoadGuard,
    Publish,
    PublishIfCurrent,
    Update,
    ObserveOwned,
    ObserveGuard,
    SameVersion,
> {
    /// Construct a fresh move-only generation carrying logical value `i64`
    /// tracked by `DropTracker`.
    pub make_gen: MakeGen,
    /// Create a new store initialized with the given generation.
    pub new_store: NewStore,
    /// Load an owned handle to the current generation.
    pub load_owned: LoadOwned,
    /// Load a borrowed reader guard to the current generation.
    pub load_guard: LoadGuard,
    /// Unconditionally publish a new generation and return the displaced one.
    pub publish: Publish,
    /// Conditionally publish `candidate` only if `expected` still matches by
    /// allocation identity, returning `Ok(displaced)` or `Err((candidate, observed))`.
    pub publish_if_current: PublishIfCurrent,
    /// Atomically derive and publish a next generation, retrying if another
    /// writer published concurrently, and returning the displaced generation.
    pub update: Update,
    /// Project an owned generation handle to its logical `i64` value.
    pub observe_owned: ObserveOwned,
    /// Project a reader guard to its logical `i64` value.
    pub observe_guard: ObserveGuard,
    /// Return `true` iff two owned handles refer to the exact same allocation
    /// (for example `Arc::ptr_eq`).
    pub same_version: SameVersion,
}

impl<A, B, C, D, E, F, G, H, I, J> Debug for SnapshotStoreOps<A, B, C, D, E, F, G, H, I, J> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapshotStoreOps").finish_non_exhaustive()
    }
}

/// Execute the full deterministic snapshot publication contract (`S`).
///
/// # Panics
///
/// Panics if allocation-identity CAS accepts a stale equal-content handle,
/// drops or clones a rejected move-only candidate, fails to retry on a
/// barrier-coordinated concurrent publish, loses a guard's generation after
/// store drop, or leaks any tracked generation.
#[allow(clippy::type_complexity)]
#[track_caller]
pub fn run_snapshot_publication<
    Store,
    Gen,
    Owned,
    Guard,
    MakeGen,
    NewStore,
    LoadOwned,
    LoadGuard,
    Publish,
    PublishIfCurrent,
    Update,
    ObserveOwned,
    ObserveGuard,
    SameVersion,
>(
    scope: &ContractScope,
    ops: &SnapshotStoreOps<
        MakeGen,
        NewStore,
        LoadOwned,
        LoadGuard,
        Publish,
        PublishIfCurrent,
        Update,
        ObserveOwned,
        ObserveGuard,
        SameVersion,
    >,
) where
    Store: Send + Sync,
    Gen: Send,
    Owned: Send,
    MakeGen: Fn(i64, &DropTracker) -> Gen + Sync,
    NewStore: Fn(Gen) -> Store,
    LoadOwned: Fn(&Store) -> Owned + Sync,
    LoadGuard: Fn(&Store) -> Guard,
    Publish: Fn(&Store, Gen) -> Owned + Sync,
    PublishIfCurrent: Fn(&Store, &Owned, Gen) -> Result<Owned, (Gen, Owned)>,
    Update: Fn(&Store, &dyn Fn(&Owned) -> Gen) -> Owned + Sync,
    ObserveOwned: Fn(&Owned) -> i64 + Sync,
    ObserveGuard: Fn(&Guard) -> i64,
    SameVersion: Fn(&Owned, &Owned) -> bool + Sync,
{
    let tracker = DropTracker::default();
    let ctx = scope.label(0, "snapshot_publication", "lifecycle");

    // 1. Initial generation and guard/owned parity.
    let gen0 = (ops.make_gen)(10, &tracker);
    let store = (ops.new_store)(gen0);
    let owned0 = (ops.load_owned)(&store);
    let guard0 = (ops.load_guard)(&store);
    assert_eq!(
        (ops.observe_owned)(&owned0),
        10,
        "{ctx}: initial load_owned value mismatch"
    );
    assert_eq!(
        (ops.observe_guard)(&guard0),
        10,
        "{ctx}: initial load_guard value mismatch"
    );

    // 2. Publish EQUAL logical content (10) in a FRESH allocation.
    let gen1_same_val = (ops.make_gen)(10, &tracker);
    let displaced0 = (ops.publish)(&store, gen1_same_val);
    assert!(
        (ops.same_version)(&displaced0, &owned0),
        "{ctx}: publish must return the displaced allocation"
    );
    let owned1 = (ops.load_owned)(&store);
    assert!(
        !(ops.same_version)(&owned0, &owned1),
        "{ctx}: freshly published equal-content generation must have distinct identity"
    );
    assert_eq!(
        (ops.observe_guard)(&guard0),
        10,
        "{ctx}: old guard must continue observing generation 0"
    );

    // 3. Stale CAS using `owned0` (equal logical content 10, stale identity!)
    //    must fail and return the exact move-only candidate AND currently observed `owned1`.
    let live_before_cas = tracker.live();
    let dropped_before_cas = tracker.dropped();
    let stale_candidate = (ops.make_gen)(99, &tracker);
    assert_eq!(tracker.live(), live_before_cas + 1);
    match (ops.publish_if_current)(&store, &owned0, stale_candidate) {
        Ok(_) => {
            panic!("{ctx}: stale publish_if_current succeeded despite distinct allocation identity")
        }
        Err((returned_candidate, observed)) => {
            assert_eq!(
                tracker.snapshot(),
                (live_before_cas + 1, dropped_before_cas),
                "{ctx}: stale CAS must not drop or clone candidate"
            );
            assert!(
                (ops.same_version)(&observed, &owned1),
                "{ctx}: stale CAS must return the currently published allocation"
            );
            // Prove the returned move-only candidate is still usable with current `observed`.
            let Ok(displaced1) = (ops.publish_if_current)(&store, &observed, returned_candidate)
            else {
                panic!("{ctx}: publish_if_current with fresh observed handle must succeed");
            };
            assert!(
                (ops.same_version)(&displaced1, &owned1),
                "{ctx}: successful CAS must return displaced generation 1"
            );
            drop(displaced1);
            drop(observed);
        }
    }
    let owned_after_cas = (ops.load_owned)(&store);
    assert_eq!(
        (ops.observe_owned)(&owned_after_cas),
        99,
        "{ctx}: store did not publish recovered candidate"
    );

    // Release gen 0 and gen 1 handles; gen 0 stays alive while guard0 is held.
    drop(displaced0);
    drop(owned0);
    drop(owned1);
    drop(owned_after_cas);

    // 4. Deterministic barrier-coordinated concurrent `update` retry.
    run_coordinated_retry(
        &ctx,
        &store,
        &tracker,
        &ops.make_gen,
        &ops.load_owned,
        &ops.publish,
        &ops.update,
        &ops.observe_owned,
    );

    // 5. Hold a guard on the latest generation, DROP the store, verify BOTH
    //    `guard0` (gen 0 = 10) and `final_guard` (gen final = 110) survive store
    //    destruction, then drop all guards and prove every generation drops once.
    let final_guard = (ops.load_guard)(&store);
    drop(store);

    assert_eq!(
        (ops.observe_guard)(&guard0),
        10,
        "{ctx}: old guard corrupted after store drop"
    );
    assert_eq!(
        (ops.observe_guard)(&final_guard),
        110,
        "{ctx}: latest guard corrupted after store drop"
    );

    let total_created = tracker.live() + tracker.dropped();
    drop(guard0);
    drop(final_guard);
    tracker.assert_all_dropped(total_created);
}

#[allow(clippy::too_many_arguments)]
#[track_caller]
fn run_coordinated_retry<Store, Gen, Owned, MakeGen, LoadOwned, Publish, Update, ObserveOwned>(
    ctx: &str,
    store: &Store,
    tracker: &DropTracker,
    make_gen: &MakeGen,
    load_owned: &LoadOwned,
    publish: &Publish,
    update: &Update,
    observe_owned: &ObserveOwned,
) where
    Store: Send + Sync,
    Gen: Send,
    Owned: Send,
    MakeGen: Fn(i64, &DropTracker) -> Gen + Sync,
    LoadOwned: Fn(&Store) -> Owned + Sync,
    Publish: Fn(&Store, Gen) -> Owned + Sync,
    Update: Fn(&Store, &dyn Fn(&Owned) -> Gen) -> Owned + Sync,
    ObserveOwned: Fn(&Owned) -> i64 + Sync,
{
    const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

    struct ReleaseOnDrop(Mutex<Option<mpsc::SyncSender<()>>>);
    impl ReleaseOnDrop {
        fn new(tx: mpsc::SyncSender<()>) -> Self {
            Self(Mutex::new(Some(tx)))
        }
        fn signal(&self) {
            if let Ok(mut slot) = self.0.lock()
                && let Some(tx) = slot.take()
            {
                let _ = tx.send(());
            }
        }
    }
    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            // Dropping without sending disconnects the receiver immediately so
            // a skipped callback or early panic wakes the peer instead of hanging.
            if let Ok(mut slot) = self.0.lock() {
                drop(slot.take());
            }
        }
    }

    let (entered_tx, entered_rx) = mpsc::sync_channel::<()>(1);
    let (published_tx, published_rx) = mpsc::sync_channel::<()>(1);
    let first_attempt = AtomicBool::new(true);
    let callback_calls = AtomicUsize::new(0);

    thread::scope(|s| {
        let first_ref = &first_attempt;
        let calls_ref = &callback_calls;

        let handle_a = s.spawn(move || {
            let entered_guard = ReleaseOnDrop::new(entered_tx);
            let displaced = update(store, &|cur| {
                calls_ref.fetch_add(1, Ordering::AcqRel);
                let cur_val = observe_owned(cur);
                if first_ref.swap(false, Ordering::AcqRel) {
                    entered_guard.signal();
                    match published_rx.recv_timeout(HANDSHAKE_TIMEOUT) {
                        Ok(()) => {}
                        Err(RecvTimeoutError::Disconnected) => {
                            panic!("{ctx}: competing publisher disconnected before signaling");
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            panic!("{ctx}: timed out waiting for competing publisher handshake");
                        }
                    }
                }
                make_gen(cur_val + 10, tracker)
            });
            drop(entered_guard);
            observe_owned(&displaced)
        });

        let handle_b = s.spawn(move || {
            let published_guard = ReleaseOnDrop::new(published_tx);
            match entered_rx.recv_timeout(HANDSHAKE_TIMEOUT) {
                Ok(()) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    panic!(
                        "{ctx}: update thread exited or panicked before entering update callback"
                    );
                }
                Err(RecvTimeoutError::Timeout) => {
                    panic!("{ctx}: timed out waiting for update thread to enter callback");
                }
            }
            let cur_val = observe_owned(&load_owned(store));
            let bumped = make_gen(cur_val + 1, tracker);
            let _displaced = publish(store, bumped);
            published_guard.signal();
        });

        let res_a = handle_a.join();
        let res_b = handle_b.join();
        let displaced_by_retry = res_a.unwrap_or_else(|payload| {
            panic!(
                "{ctx}: update retry thread panicked: {}",
                panic_payload_message(payload.as_ref())
            )
        });
        res_b.unwrap_or_else(|payload| {
            panic!(
                "{ctx}: competing publisher thread panicked: {}",
                panic_payload_message(payload.as_ref())
            )
        });
        assert_eq!(
            displaced_by_retry, 100,
            "{ctx}: retried update must displace the competing generation (100)"
        );
    });

    assert!(
        callback_calls.load(Ordering::Acquire) >= 2,
        "{ctx}: coordinated race must trigger at least one update retry"
    );
    let final_owned = load_owned(store);
    assert_eq!(
        observe_owned(&final_owned),
        110,
        "{ctx}: retried update must preserve cumulative result (99 + 1 + 10 = 110)"
    );
}

/// Expression-position contract macro verifying concurrent snapshot publication
/// (`S`: allocation-identity CAS, move-only rejection, barrier-coordinated
/// retry, and post-store-drop guard lifetime).
#[macro_export]
macro_rules! assert_snapshot_store {
    (
        scope: $scope:expr,
        make_gen: $make_gen:expr,
        new_store: $new_store:expr,
        load_owned: $load_owned:expr,
        load_guard: $load_guard:expr,
        publish: $publish:expr,
        publish_if_current: $pic:expr,
        update: $update:expr,
        observe_owned: $obs_owned:expr,
        observe_guard: $obs_guard:expr,
        same_version: $same_ver:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::concurrent::run_snapshot_publication(
            &__scope,
            &$crate::contracts::concurrent::SnapshotStoreOps {
                make_gen: $make_gen,
                new_store: $new_store,
                load_owned: $load_owned,
                load_guard: $load_guard,
                publish: $publish,
                publish_if_current: $pic,
                update: $update,
                observe_owned: $obs_owned,
                observe_guard: $obs_guard,
                same_version: $same_ver,
            },
        );
    }};
}

/// Alias for [`assert_snapshot_store!`] matching the `assert_frost_publication!`
/// design spelling.
#[macro_export]
macro_rules! assert_frost_publication {
    ($($tt:tt)*) => {
        $crate::assert_snapshot_store!($($tt)*)
    };
}
