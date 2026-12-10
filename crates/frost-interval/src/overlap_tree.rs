//! Overlapping interval trees with stable record IDs.

mod index;
mod mutable;

use alloc::vec::Vec;
use core::fmt;
use core::iter::FusedIterator;
use core::num::NonZeroU64;

use frost_core::__private::{rejected, sealed};
use frost_core::SnapshotValue;
use frost_core::plan::Rejected;

use crate::{Interval, IntervalKey};

use index::{Cursor, Index, WalkQuery};
pub use mutable::IntervalTree;

/// Identity of an entry within an interval tree and its freeze/thaw lineage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(NonZeroU64);

impl EntryId {
    /// The nonzero numeric identifier.
    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

/// Construction and ID limits for overlapping trees.
///
/// Frozen node and offset limits apply to frozen construction and to freezing
/// a mutable tree. Record and ID limits also apply to mutable insertion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeLimits {
    /// Maximum number of nonempty live records.
    pub max_records: u32,
    /// Maximum number of frozen pivot nodes.
    pub max_nodes: u32,
    /// Maximum slice endpoint in either frozen bucket array.
    pub max_offsets: u32,
    /// Largest ID that may be allocated in this tree's lineage.
    pub max_id: NonZeroU64,
}

impl Default for TreeLimits {
    fn default() -> Self {
        Self {
            max_records: u32::MAX - 1,
            max_nodes: u32::MAX - 1,
            max_offsets: u32::MAX - 1,
            max_id: NonZeroU64::MAX,
        }
    }
}

impl TreeLimits {
    fn records(self) -> usize {
        index_limit(self.max_records)
    }

    fn nodes(self) -> usize {
        index_limit(self.max_nodes)
    }

    fn offsets(self) -> usize {
        index_limit(self.max_offsets)
    }

    fn successor(self, issued: EntryId) -> Option<EntryId> {
        issued
            .get()
            .checked_add(1)
            .filter(|&next| next <= self.max_id.get())
            .and_then(NonZeroU64::new)
            .map(EntryId)
    }
}

fn index_limit(requested: u32) -> usize {
    // Keep the largest index out of all record, node, and offset lanes.
    usize::try_from(requested.min(u32::MAX - 1)).unwrap_or(usize::MAX)
}

/// Reason an overlapping interval tree refused an update or construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TreeError {
    /// The live-record limit would be exceeded.
    RecordLimit,
    /// The frozen index would exceed its node limit.
    NodeLimit,
    /// A frozen bucket slice would exceed its offset limit.
    OffsetLimit,
    /// The lineage has used every allowed identifier.
    IdExhausted,
    /// A staging or output allocation exceeds the available capacity.
    Allocation,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RecordLimit => "interval tree record limit exceeded",
            Self::NodeLimit => "interval tree node limit exceeded",
            Self::OffsetLimit => "interval tree bucket offset limit exceeded",
            Self::IdExhausted => "interval tree entry identifiers exhausted",
            Self::Allocation => "interval tree allocation failed",
        })
    }
}

impl core::error::Error for TreeError {}

/// A rejected operation and the original owned input it returns.
pub type TreeRejection<I> = Rejected<I, TreeError>;

type Input<V, T> = (Interval<V>, T);

const FIRST_ID: EntryId = EntryId(NonZeroU64::MIN);

fn reserve<T>(count: usize) -> Result<Vec<T>, TreeError> {
    let mut storage = Vec::new();
    storage
        .try_reserve_exact(count)
        .map_err(|_| TreeError::Allocation)?;
    Ok(storage)
}

/// Borrowed interval, payload, and identity of one record.
#[derive(Debug)]
pub struct TreeEntryRef<'a, V, T> {
    /// Record identity.
    pub id: EntryId,
    /// The canonical interval of the record.
    pub interval: &'a Interval<V>,
    /// The stored payload.
    pub value: &'a T,
}

/// Immutable overlapping intervals with separate payload and query storage.
///
/// Multiple records may have the same span. Queries borrow payloads and
/// keep their traversal state on the stack. The order of query results is
/// unspecified. Use [`Self::entries`] when identity order is needed.
///
/// The tree inherits its domain key's auto-trait restrictions.
///
/// ```compile_fail,E0277
/// use core::marker::PhantomData;
/// use frost_interval::{Dense, DenseDomain, Domain, FrozenIntervalTree,
///     NoGreatest, NoLeast, OrderedDomain, WordCodec};
/// use std::rc::Rc;
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
/// struct Local(u8, PhantomData<Rc<()>>);
/// impl Domain for Local {}
/// impl OrderedDomain for Local {
///     type Density = Dense;
///     type Lower = NoLeast;
///     type Upper = NoGreatest;
/// }
/// impl DenseDomain for Local {}
/// impl WordCodec for Local {
///     type Word = u8;
///     fn encode(&self) -> u8 { self.0 }
///     fn decode(word: &u8) -> Option<Self> { Some(Self(*word, PhantomData)) }
/// }
/// fn require_copy<T: Copy>() {}
/// fn require_send<T: Send>() {}
/// require_copy::<Local>();
/// require_send::<FrozenIntervalTree<Local, ()>>();
/// ```
///
/// A key can move between threads while restricting shared access to its tree.
///
/// ```compile_fail,E0277
/// use core::{cell::Cell, marker::PhantomData};
/// use frost_interval::{Dense, DenseDomain, Domain, FrozenIntervalTree,
///     NoGreatest, NoLeast, OrderedDomain, WordCodec};
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
/// struct LocalCell(u8, PhantomData<Cell<()>>);
/// impl Domain for LocalCell {}
/// impl OrderedDomain for LocalCell {
///     type Density = Dense;
///     type Lower = NoLeast;
///     type Upper = NoGreatest;
/// }
/// impl DenseDomain for LocalCell {}
/// impl WordCodec for LocalCell {
///     type Word = u8;
///     fn encode(&self) -> u8 { self.0 }
///     fn decode(word: &u8) -> Option<Self> { Some(Self(*word, PhantomData)) }
/// }
/// fn require_send<T: Send>() {}
/// fn require_sync<T: Sync>() {}
/// require_send::<FrozenIntervalTree<LocalCell, ()>>();
/// require_sync::<FrozenIntervalTree<LocalCell, ()>>();
/// ```
#[derive(Debug)]
pub struct FrozenIntervalTree<V: IntervalKey, T> {
    index: Index<V>,
    spans: Vec<Interval<V>>,
    ids: Vec<EntryId>,
    values: Vec<T>,
    next: Option<EntryId>,
    limits: TreeLimits,
}

impl<V: IntervalKey, T> sealed::SnapshotValue for FrozenIntervalTree<V, T> {}
impl<V: IntervalKey, T> SnapshotValue for FrozenIntervalTree<V, T> {}

struct FrozenPlan<V, T> {
    index: Index<V>,
    spans: Vec<Interval<V>>,
    ids: Vec<EntryId>,
    values: Vec<T>,
}

impl<V: IntervalKey, T> FrozenPlan<V, T> {
    // Each yielded span is nonempty. The caller runs this phase on borrowed
    // inputs; on rejection it can still return every owned entry.
    fn new<'a>(
        spans: impl Iterator<Item = &'a Interval<V>>,
        count: usize,
        limits: TreeLimits,
    ) -> Result<Self, TreeError>
    where
        V: 'a,
    {
        if count > limits.records() {
            return Err(TreeError::RecordLimit);
        }
        let mut input = reserve(count)?;
        input.extend(spans);
        let index = Index::build_with(count, |idx| input[idx], limits)?;
        Ok(Self {
            index,
            spans: reserve(count)?,
            ids: reserve(count)?,
            values: reserve(count)?,
        })
    }

    // Builds directly over the input slice when all entries are nonempty,
    // avoiding a temporary pointer vector (`Vec<&Interval<V>>`).
    fn from_entries(
        entries: &[Input<V, T>],
        count: usize,
        limits: TreeLimits,
    ) -> Result<Self, TreeError> {
        if count > limits.records() {
            return Err(TreeError::RecordLimit);
        }
        let index = if count == entries.len() {
            Index::build_with(count, |idx| &entries[idx].0, limits)?
        } else {
            let mut input = reserve(count)?;
            input.extend(
                entries
                    .iter()
                    .map(|(span, _)| span)
                    .filter(|span| !span.is_empty()),
            );
            Index::build_with(count, |idx| input[idx], limits)?
        };
        Ok(Self {
            index,
            spans: reserve(count)?,
            ids: reserve(count)?,
            values: reserve(count)?,
        })
    }

    fn push(&mut self, id: EntryId, interval: Interval<V>, value: T) {
        self.spans.push(interval);
        self.ids.push(id);
        self.values.push(value);
    }

    fn finish(self, next: Option<EntryId>, limits: TreeLimits) -> FrozenIntervalTree<V, T> {
        FrozenIntervalTree {
            index: self.index,
            spans: self.spans,
            ids: self.ids,
            values: self.values,
            next,
            limits,
        }
    }
}

impl<V: IntervalKey, T> FrozenIntervalTree<V, T> {
    /// Builds with default limits. Empty intervals contribute no record or ID.
    ///
    /// # Errors
    /// Returns the original input on a capacity or ID failure.
    pub fn try_from_entries(
        entries: Vec<Input<V, T>>,
    ) -> Result<Self, TreeRejection<Vec<Input<V, T>>>> {
        Self::try_from_entries_with_limits(entries, TreeLimits::default())
    }

    /// Builds using explicit limits. Nonempty entries receive IDs in input order.
    ///
    /// # Errors
    /// Returns the original input in input order on failure, including empty
    /// entries and their payloads.
    #[expect(
        clippy::missing_panics_doc,
        reason = "the accepted count fits the allocated ID space"
    )]
    pub fn try_from_entries_with_limits(
        entries: Vec<Input<V, T>>,
        limits: TreeLimits,
    ) -> Result<Self, TreeRejection<Vec<Input<V, T>>>> {
        let count = entries.iter().filter(|(span, _)| !span.is_empty()).count();
        if u64::try_from(count).map_or(true, |count| count > limits.max_id.get()) {
            return Err(rejected(entries, TreeError::IdExhausted));
        }
        let mut plan = match FrozenPlan::from_entries(&entries, count, limits) {
            Ok(plan) => plan,
            Err(error) => return Err(rejected(entries, error)),
        };
        let mut next = Some(FIRST_ID);
        for (span, value) in entries {
            if !span.is_empty() {
                let id = next.expect("entry IDs preflighted");
                plan.push(id, span, value);
                next = limits.successor(id);
            }
        }
        Ok(plan.finish(next, limits))
    }

    /// Number of nonempty records.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether there are no records.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Number of pivot levels in the centered index, or zero when empty.
    pub fn height(&self) -> u8 {
        self.index.depth
    }

    /// Borrows entries ordered by ascending ID.
    pub fn entries(
        &self,
    ) -> impl ExactSizeIterator<Item = TreeEntryRef<'_, V, T>> + DoubleEndedIterator + '_ {
        (0..self.len()).map(|slot| self.entry(slot))
    }

    #[inline]
    fn entry(&self, slot: usize) -> TreeEntryRef<'_, V, T> {
        TreeEntryRef {
            id: self.ids[slot],
            interval: &self.spans[slot],
            value: &self.values[slot],
        }
    }

    /// Borrows the entries containing a point.
    #[inline]
    pub fn stab<'a>(&'a self, point: &'a V) -> TreeMatches<'a, V, T> {
        TreeMatches {
            tree: self,
            cursor: self.index.stab(&self.spans, point),
        }
    }

    /// Borrows the entries overlapping a query. An empty query matches nothing.
    #[inline]
    pub fn overlapping<'a>(&'a self, query: &'a Interval<V>) -> TreeMatches<'a, V, T> {
        let cursor = if query.is_empty() {
            self.index.empty(&self.spans)
        } else {
            self.index.walk(&self.spans, WalkQuery::Overlap(query))
        };
        TreeMatches { tree: self, cursor }
    }

    /// Borrows the entries contained in a query. An empty query matches nothing.
    #[inline]
    pub fn contained_in<'a>(&'a self, query: &'a Interval<V>) -> TreeMatches<'a, V, T> {
        let cursor = if query.is_empty() {
            self.index.empty(&self.spans)
        } else {
            self.index.walk(&self.spans, WalkQuery::Inside(query))
        };
        TreeMatches { tree: self, cursor }
    }

    /// Borrows the entries containing a query. An empty query matches every entry.
    #[inline]
    pub fn containing<'a>(&'a self, query: &'a Interval<V>) -> TreeMatches<'a, V, T> {
        let cursor = if query.is_empty() {
            self.index.all(&self.spans)
        } else {
            self.index.cover(&self.spans, query)
        };
        TreeMatches { tree: self, cursor }
    }

    /// Materializes maximal runs with constant positive coverage depth.
    ///
    /// Counts include duplicate entries. Zero-depth gaps are omitted. The sweep
    /// allocates two boundary events per entry and an output vector for the runs.
    /// Both vectors use infallible allocation. Allocation failure follows the
    /// allocator’s failure handler.
    #[expect(
        clippy::missing_panics_doc,
        reason = "event counts are bounded by the validated record count"
    )]
    pub fn depth(&self) -> Vec<(Interval<V>, u32)> {
        if self.spans.is_empty() {
            return Vec::new();
        }
        let mut events = Vec::with_capacity(self.spans.len().saturating_mul(2));
        for span in &self.spans {
            events.push((span.lo(), true));
            events.push((span.hi(), false));
        }
        events.sort_unstable_by(|a, b| a.0.cmp(b.0));
        let mut run_count = 0_usize;
        let mut count = 0_u32;
        let mut open = false;
        for group in events.chunk_by(|a, b| a.0 == b.0) {
            let opens = u32::try_from(group.iter().filter(|event| event.1).count())
                .expect("opens bounded by record count");
            let closes = u32::try_from(group.len()).expect("one event per record at a cut") - opens;
            let new_count = count
                .checked_sub(closes)
                .and_then(|count| count.checked_add(opens))
                .expect("event totals follow from nonempty spans");
            if new_count != count {
                if open {
                    run_count += 1;
                }
                open = new_count != 0;
                count = new_count;
            }
        }
        let mut runs = Vec::with_capacity(run_count);
        let mut start = None;
        let mut count = 0_u32;
        for group in events.chunk_by(|a, b| a.0 == b.0) {
            let boundary = group[0].0;
            let opens = u32::try_from(group.iter().filter(|event| event.1).count())
                .expect("opens bounded by record count");
            let closes = u32::try_from(group.len()).expect("one event per record at a cut") - opens;
            let new_count = count
                .checked_sub(closes)
                .and_then(|count| count.checked_add(opens))
                .expect("event totals follow from nonempty spans");
            if new_count != count {
                if let Some(lo) = start {
                    runs.push((Interval::new(lo, boundary.clone()), count));
                }
                start = (new_count != 0).then(|| boundary.clone());
                count = new_count;
            }
        }
        runs
    }
}

/// Allocation-free borrowed traversal of matching tree entries.
#[derive(Debug)]
pub struct TreeMatches<'a, V: IntervalKey, T> {
    tree: &'a FrozenIntervalTree<V, T>,
    cursor: Cursor<'a, V>,
}

impl<'a, V: IntervalKey, T> Iterator for TreeMatches<'a, V, T> {
    type Item = TreeEntryRef<'a, V, T>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.cursor.next().map(|slot| self.tree.entry(slot))
    }
}

impl<V: IntervalKey, T> FusedIterator for TreeMatches<'_, V, T> {}
