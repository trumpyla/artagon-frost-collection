//! Deterministic ownership, panic, and work counters for conformance tests.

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
