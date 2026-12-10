//! Deterministic ownership, panic, and work counters for conformance tests.

use std::cell::Cell;
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// A shared operation count. Clones observe the same count.
#[derive(Clone, Debug, Default)]
pub struct Counter(Arc<AtomicUsize>);

impl Counter {
    /// Add work and return the updated count.
    pub fn add(&self, amount: usize) -> usize {
        self.0.fetch_add(amount, Relaxed) + amount
    }

    /// Read the current count.
    pub fn get(&self) -> usize {
        self.0.load(Relaxed)
    }

    /// Start a new measurement once all previous operations have finished.
    pub fn reset(&self) {
        self.0.store(0, Relaxed);
    }
}

#[derive(Debug, Default)]
struct DropCounts {
    live: AtomicUsize,
    dropped: AtomicUsize,
}

/// Counts live values and destructor calls across one ownership test.
#[derive(Clone, Debug, Default)]
pub struct DropTracker(Arc<DropCounts>);

impl DropTracker {
    /// Start tracking a value. Its wrapper cannot be cloned.
    pub fn track<T>(&self, value: T) -> DropTracked<T> {
        self.0.live.fetch_add(1, Relaxed);
        DropTracked {
            value,
            counts: Arc::clone(&self.0),
            dropped: AtomicBool::new(false),
        }
    }

    /// Number of wrappers still live.
    pub fn live(&self) -> usize {
        self.0.live.load(Relaxed)
    }

    /// Number of destructor calls.
    pub fn dropped(&self) -> usize {
        self.0.dropped.load(Relaxed)
    }

    /// Return `(live, dropped)` at the current instant.
    pub fn snapshot(&self) -> (usize, usize) {
        (self.live(), self.dropped())
    }

    /// Check ownership after all tracked operations have finished.
    ///
    /// # Panics
    ///
    /// Panics if either count differs from its expected value.
    #[track_caller]
    pub fn assert_counts(&self, live: usize, dropped: usize) {
        assert_eq!(self.live(), live, "unexpected live count");
        assert_eq!(self.dropped(), dropped, "unexpected drop count");
    }

    /// Check that all expected values were dropped exactly once.
    ///
    /// # Panics
    ///
    /// Panics if a value remains live or the drop count differs.
    #[track_caller]
    pub fn assert_all_dropped(&self, expected: usize) {
        self.assert_counts(0, expected);
    }
}

/// A tracked value whose equality, ordering and hash follow the wrapped value.
#[derive(Debug)]
pub struct DropTracked<T> {
    value: T,
    counts: Arc<DropCounts>,
    dropped: AtomicBool,
}

impl<T> DropTracked<T> {
    /// Borrow the wrapped value.
    pub const fn value(&self) -> &T {
        &self.value
    }
}

impl<T> Drop for DropTracked<T> {
    fn drop(&mut self) {
        assert!(!self.dropped.swap(true, Relaxed), "value dropped twice");
        self.counts.live.fetch_sub(1, Relaxed);
        self.counts.dropped.fetch_add(1, Relaxed);
    }
}

impl<T: PartialEq> PartialEq for DropTracked<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T: Eq> Eq for DropTracked<T> {}

impl<T: PartialOrd> PartialOrd for DropTracked<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.value.partial_cmp(&other.value)
    }
}

impl<T: Ord> Ord for DropTracked<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.value.cmp(&other.value)
    }
}

impl<T: Hash> Hash for DropTracked<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.value.hash(state);
    }
}

/// Operation intercepted by a panic sentinel.
#[derive(Clone, Copy, Debug)]
pub enum Operation {
    /// Clone the payload.
    Clone,
    /// Compare the order of two payloads.
    Compare,
    /// Hash the payload.
    Hash,
    /// Drop the payload.
    Drop,
    /// Compare two payloads for equality.
    Eq,
}

#[derive(Debug, Default)]
struct Trigger {
    calls: AtomicUsize,
    nth: AtomicUsize,
}

/// Shared one-shot panic controls for clone, comparison, hash, drop and equality.
#[derive(Clone, Debug, Default)]
pub struct PanicProbe(Arc<[Trigger; 5]>);

impl PanicProbe {
    /// Restart the operation count and panic on its `nth` call.
    ///
    /// Use zero to disable the panic. Configure the probe before running work
    /// against it.
    pub fn arm(&self, operation: Operation, nth: usize) {
        let trigger = &self.0[operation as usize];
        trigger.calls.store(0, Relaxed);
        trigger.nth.store(nth, Relaxed);
    }

    /// Disable a single panic arm without resetting its observed call count.
    ///
    /// Call this before inspecting or dropping surviving values after catching
    /// a panic so cleanup cannot trigger a second panic.
    pub fn disarm(&self, operation: Operation) {
        self.0[operation as usize].nth.store(0, Relaxed);
    }

    /// Disable every panic arm without resetting observed call counts.
    ///
    /// Call this immediately after `catch_unwind` in single-arm unwind tests
    /// so dropping surviving sentinels cannot abort with a double panic.
    pub fn disarm_all(&self) {
        for trigger in self.0.iter() {
            trigger.nth.store(0, Relaxed);
        }
    }

    /// Read the number of calls observed since the operation was last armed.
    pub fn calls(&self, operation: Operation) -> usize {
        self.0[operation as usize].calls.load(Relaxed)
    }

    /// Wrap a payload that reports operations to this probe.
    pub fn wrap<T>(&self, value: T) -> PanicSentinel<T> {
        PanicSentinel {
            value,
            probe: self.clone(),
        }
    }

    fn hit(&self, operation: Operation) {
        let trigger = &self.0[operation as usize];
        let count = trigger.calls.fetch_add(1, Relaxed) + 1;
        assert_ne!(
            count,
            trigger.nth.load(Relaxed),
            "panic on {operation:?} call {count}"
        );
    }
}

/// A value that reports trait operations before delegating them to its payload.
#[derive(Debug)]
pub struct PanicSentinel<T> {
    value: T,
    probe: PanicProbe,
}

impl<T> PanicSentinel<T> {
    /// Borrow the payload without recording an operation.
    pub const fn value(&self) -> &T {
        &self.value
    }
}

impl<T: Clone> Clone for PanicSentinel<T> {
    fn clone(&self) -> Self {
        self.probe.hit(Operation::Clone);
        self.probe.wrap(self.value.clone())
    }
}

impl<T: PartialEq> PartialEq for PanicSentinel<T> {
    fn eq(&self, other: &Self) -> bool {
        self.probe.hit(Operation::Eq);
        self.value == other.value
    }
}

impl<T: Eq> Eq for PanicSentinel<T> {}

impl<T: PartialOrd> PartialOrd for PanicSentinel<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.probe.hit(Operation::Compare);
        self.value.partial_cmp(&other.value)
    }
}

impl<T: Ord> Ord for PanicSentinel<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.probe.hit(Operation::Compare);
        self.value.cmp(&other.value)
    }
}

impl<T: Hash> Hash for PanicSentinel<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.probe.hit(Operation::Hash);
        self.value.hash(state);
    }
}

impl<T> Drop for PanicSentinel<T> {
    fn drop(&mut self) {
        self.probe.hit(Operation::Drop);
    }
}

/// A key that records each ordering comparison in a shared counter.
#[derive(Clone, Debug)]
pub struct MeasuredKey<T> {
    value: T,
    comparisons: Counter,
}

impl<T> MeasuredKey<T> {
    /// Make a key that counts comparisons initiated through this value.
    pub fn new(value: T, comparisons: &Counter) -> Self {
        Self {
            value,
            comparisons: comparisons.clone(),
        }
    }

    /// Borrow the payload without recording a comparison.
    pub const fn value(&self) -> &T {
        &self.value
    }
}

impl<T: PartialEq> PartialEq for MeasuredKey<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T: Eq> Eq for MeasuredKey<T> {}

impl<T: PartialOrd> PartialOrd for MeasuredKey<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.comparisons.add(1);
        self.value.partial_cmp(&other.value)
    }
}

impl<T: Ord> Ord for MeasuredKey<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.comparisons.add(1);
        self.value.cmp(&other.value)
    }
}

impl<T: Hash> Hash for MeasuredKey<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.value.hash(state);
    }
}

/// Counts explicit allocation, reallocation, and copy events at a test seam.
///
/// Use a test allocator for traffic outside the instrumented seam.
#[derive(Clone, Debug, Default)]
pub struct WorkCounters {
    /// Allocation calls reported at the seam.
    pub allocations: Counter,
    /// Reallocation calls reported at the seam.
    pub reallocations: Counter,
    /// Allocated bytes reported at the seam.
    pub bytes_allocated: Counter,
    /// Copied elements reported at the seam.
    pub elements_copied: Counter,
}

impl WorkCounters {
    /// Record one allocation of `bytes` bytes.
    pub fn record_allocation(&self, bytes: usize) {
        self.allocations.add(1);
        self.bytes_allocated.add(bytes);
    }

    /// Record one reallocation and the number of extra bytes allocated.
    pub fn record_reallocation(&self, extra_bytes: usize) {
        self.reallocations.add(1);
        self.bytes_allocated.add(extra_bytes);
    }

    /// Copy a slice and record its element count.
    ///
    /// # Panics
    ///
    /// Panics if the slices have different lengths.
    #[track_caller]
    pub fn copy_slice<T: Copy>(&self, destination: &mut [T], source: &[T]) {
        destination.copy_from_slice(source);
        self.elements_copied.add(source.len());
    }
}

/// Shared counters for equality, ordering, and hashing operations on a query key.
#[derive(Clone, Debug, Default)]
pub struct QueryCounters {
    /// Number of `PartialEq::eq` invocations recorded.
    pub eq: Counter,
    /// Number of `PartialOrd::partial_cmp` / `Ord::cmp` invocations recorded.
    pub cmp: Counter,
    /// Number of `Hash::hash` invocations recorded.
    pub hash: Counter,
}

impl QueryCounters {
    /// Total number of recorded key-query operations across all three axes.
    pub fn total(&self) -> usize {
        self.eq.get() + self.cmp.get() + self.hash.get()
    }

    /// Reset all three counters to zero.
    pub fn reset(&self) {
        self.eq.reset();
        self.cmp.reset();
        self.hash.reset();
    }
}

/// A query key that counts `Eq`, `Ord`/`PartialOrd`, and `Hash` calls through a
/// shared [`QueryCounters`] handle while preserving the payload's semantics.
#[derive(Clone, Debug)]
pub struct CountedKey<T> {
    value: T,
    counters: QueryCounters,
}

impl<T> CountedKey<T> {
    /// Wrap `value` so every equality, ordering, or hash call increments `counters`.
    pub fn new(value: T, counters: &QueryCounters) -> Self {
        Self {
            value,
            counters: counters.clone(),
        }
    }

    /// Borrow the underlying value without recording a query operation.
    pub const fn value(&self) -> &T {
        &self.value
    }
}

impl<T: PartialEq> PartialEq for CountedKey<T> {
    fn eq(&self, other: &Self) -> bool {
        self.counters.eq.add(1);
        self.value == other.value
    }
}

impl<T: Eq> Eq for CountedKey<T> {}

impl<T: PartialOrd> PartialOrd for CountedKey<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.counters.cmp.add(1);
        self.value.partial_cmp(&other.value)
    }
}

impl<T: Ord> Ord for CountedKey<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.counters.cmp.add(1);
        self.value.cmp(&other.value)
    }
}

impl<T: Hash> Hash for CountedKey<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.counters.hash.add(1);
        self.value.hash(state);
    }
}

thread_local! {
    static COPY_COMPARISONS: Cell<usize> = const { Cell::new(0) };
    static COPY_EQ_CALLS: Cell<usize> = const { Cell::new(0) };
}

/// A `Copy`, `!needs_drop`, zero-overhead-size comparison-counting key backed
/// by a thread-local counter.
///
/// Unlike [`MeasuredKey`], which holds an `Arc<AtomicUsize>` and therefore has
/// `core::mem::needs_drop::<MeasuredKey<T>>() == true`, `CopyMeasuredKey<T>`
/// has the exact size and drop glue of `T`. This lets comparison-count tests
/// exercise `!needs_drop` and small-key size-gated fast paths (such as 4-ary
/// ordered search and inline interval-tree cuts) without cross-thread test
/// interference.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CopyMeasuredKey<T>(T);

const _: () = {
    assert!(!core::mem::needs_drop::<CopyMeasuredKey<u32>>());
    assert!(!core::mem::needs_drop::<CopyMeasuredKey<u64>>());
    assert!(core::mem::size_of::<CopyMeasuredKey<u32>>() == core::mem::size_of::<u32>());
    assert!(core::mem::size_of::<CopyMeasuredKey<u64>>() == core::mem::size_of::<u64>());
};

impl<T> CopyMeasuredKey<T> {
    /// Wrap `value` without modifying any counter.
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Borrow the underlying value without recording a comparison.
    #[inline]
    pub const fn value(&self) -> &T {
        &self.0
    }

    /// Unwrap the underlying value without recording a comparison.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }

    /// Read the current thread-local ordering comparison count.
    #[inline]
    pub fn comparisons() -> usize {
        COPY_COMPARISONS.with(Cell::get)
    }

    /// Reset the current thread-local ordering comparison count to zero.
    #[inline]
    pub fn reset_comparisons() {
        COPY_COMPARISONS.with(|c| c.set(0));
    }

    /// Read the current thread-local equality call count.
    #[inline]
    pub fn eq_calls() -> usize {
        COPY_EQ_CALLS.with(Cell::get)
    }

    /// Reset both thread-local comparison and equality counters to zero.
    #[inline]
    pub fn reset_all() {
        COPY_COMPARISONS.with(|c| c.set(0));
        COPY_EQ_CALLS.with(|c| c.set(0));
    }

    /// Execute `f` and return `(result, comparisons_performed_on_this_thread)`.
    ///
    /// Safe under nesting and unwinding because it computes a delta from the
    /// thread-local counter before and after `f`.
    #[inline]
    pub fn count_comparisons<R>(f: impl FnOnce() -> R) -> (R, usize) {
        let before = Self::comparisons();
        let out = f();
        let after = Self::comparisons();
        (out, after.saturating_sub(before))
    }
}

impl<T: PartialEq> PartialEq for CopyMeasuredKey<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        COPY_EQ_CALLS.with(|c| c.set(c.get().saturating_add(1)));
        self.0 == other.0
    }
}

impl<T: Eq> Eq for CopyMeasuredKey<T> {}

impl<T: PartialOrd> PartialOrd for CopyMeasuredKey<T> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        COPY_COMPARISONS.with(|c| c.set(c.get().saturating_add(1)));
        self.0.partial_cmp(&other.0)
    }
}

impl<T: Ord> Ord for CopyMeasuredKey<T> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        COPY_COMPARISONS.with(|c| c.set(c.get().saturating_add(1)));
        self.0.cmp(&other.0)
    }
}

impl<T: Hash> Hash for CopyMeasuredKey<T> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}
