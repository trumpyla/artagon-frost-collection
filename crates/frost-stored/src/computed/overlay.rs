//! Strictly ordered base-plus-delta overlay (`[DELTA-REPLAY]`).
//!
//! [`DeltaOverlay`] pairs a borrowed immutable base set at watermark `b` with a
//! validated contiguous suffix of [`SetEvent`]s `(b, r]`.
//!
//! # Replay contract (`[DELTA-REPLAY]`)
//! - Sequence numbers must be strictly contiguous: `b + 1, b + 2, ..., r`.
//!   Gaps, duplicates/reordering, and `u64::MAX` overflow are rejected with
//!   [`DeltaError`].
//! - For each key, ordered event fold applies (`delete(k); insert(k)` retains
//!   `k` with the re-inserted representative, avoiding the unsound
//!   `(base ∪ inserts) \ deletes` formula).
//! - Point membership runs in `O(log D + base_lookup)`, exact cardinality runs
//!   in `O(1)` when `B: Len`, ascending ordered traversal merges `base` and
//!   `delta` in `O(N + D)` with `O(1)` auxiliary memory, zero-copy overlay
//!   stacking chains [`DeltaOverlay::try_overlay`] without cloning `base`, and
//!   compaction preserves answers at every intermediate watermark cut `c`.
//! - `DeltaOverlay` never implements [`SnapshotValue`](crate::SnapshotValue).

use alloc::collections::BTreeMap;
use alloc::collections::btree_map;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::cmp::Ordering;
use core::fmt;
use core::iter::{Fuse, FusedIterator};

use crate::computed::{ExactUpper, KnownSetView, SetFacts};
use crate::family::FrozenOrderedSet;
use crate::read::{
    BatchContains, ElementType, Elements, Len, OrderedElements, SetContains, SetGet,
};
use crate::set_view::{Leaf, SetSource, SortedSetSource, view};

// ---------------------------------------------------------------------------
// Delta events and errors
// ---------------------------------------------------------------------------

/// Single ordered membership mutation event in a `[DELTA-REPLAY]` log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SetEvent<K> {
    /// Insert `K` into the logical set (retaining the existing stored
    /// representative if already present).
    Insert(K),
    /// Delete the element equivalent to `K` from the logical set.
    Delete(K),
}

/// Error returned when a delta event sequence violates strict contiguity
/// (`[DELTA-REPLAY]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DeltaError {
    /// An event carried a sequence number `<= previous`, indicating duplicate
    /// or out-of-order replay.
    OutOfOrder {
        /// Highest watermark applied before this event.
        previous: u64,
        /// Non-increasing sequence number encountered.
        found: u64,
    },
    /// An event skipped one or more sequence numbers (`found > expected`).
    Gap {
        /// Next contiguous sequence number required (`previous + 1`).
        expected: u64,
        /// Larger sequence number encountered.
        found: u64,
    },
    /// Advancing past `u64::MAX` would overflow the watermark counter.
    WatermarkOverflow {
        /// Saturated watermark reached before the next event.
        watermark: u64,
    },
}

impl fmt::Display for DeltaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::OutOfOrder { previous, found } => write!(
                f,
                "delta event sequence {found} is out of order after watermark {previous}"
            ),
            Self::Gap { expected, found } => write!(
                f,
                "delta event sequence gap: expected {expected}, found {found}"
            ),
            Self::WatermarkOverflow { watermark } => write!(
                f,
                "delta watermark {watermark} cannot advance without u64 overflow"
            ),
        }
    }
}

impl core::error::Error for DeltaError {}

#[inline]
fn validate_next_seq(previous: u64, seq: u64) -> Result<u64, DeltaError> {
    let Some(expected) = previous.checked_add(1) else {
        return Err(DeltaError::WatermarkOverflow {
            watermark: previous,
        });
    };
    if seq <= previous {
        return Err(DeltaError::OutOfOrder {
            previous,
            found: seq,
        });
    }
    if seq != expected {
        return Err(DeltaError::Gap {
            expected,
            found: seq,
        });
    }
    Ok(expected)
}

// ---------------------------------------------------------------------------
// `DeltaOverlay<'a, B, K>`
// ---------------------------------------------------------------------------

/// Borrowed base set at `base_watermark` overlaid with a validated contiguous
/// suffix of [`SetEvent`]s through `through` (`[DELTA-REPLAY]`).
///
/// Each entry in the internal delta map records the effective post-replay
/// state relative to `base`:
/// - `Some(true)`: key is present with the delta map's stored representative
///   (either absent from `base`, or deleted and later re-inserted in the
///   suffix).
/// - `Some(false)`: key is present in `base` and deleted by the suffix.
/// - `None`: key retains its exact state and representative from `base`.
///
/// `DeltaOverlay` never implements [`SnapshotValue`](crate::SnapshotValue).
#[derive(Clone)]
pub struct DeltaOverlay<'a, B: ?Sized, K> {
    base: &'a B,
    base_watermark: u64,
    through: u64,
    delta: BTreeMap<K, bool>,
    net_inserts: usize,
    net_deletes: usize,
}

impl<B: ?Sized, K: fmt::Debug> fmt::Debug for DeltaOverlay<'_, B, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaOverlay")
            .field("base_watermark", &self.base_watermark)
            .field("through", &self.through)
            .field("delta_len", &self.delta.len())
            .field("net_inserts", &self.net_inserts)
            .field("net_deletes", &self.net_deletes)
            .finish_non_exhaustive()
    }
}

impl<'a, B: ?Sized, K> DeltaOverlay<'a, B, K> {
    /// Construct an empty overlay over `base` pinned at `base_watermark`.
    #[inline]
    pub const fn from_empty(base: &'a B, base_watermark: u64) -> Self {
        Self {
            base,
            base_watermark,
            through: base_watermark,
            delta: BTreeMap::new(),
            net_inserts: 0,
            net_deletes: 0,
        }
    }

    /// Borrow the underlying base set.
    #[inline]
    pub const fn base(&self) -> &'a B {
        self.base
    }

    /// Watermark of the immutable base snapshot `S_b`.
    #[inline]
    pub const fn base_watermark(&self) -> u64 {
        self.base_watermark
    }

    /// Highest contiguous event watermark applied (`r >= b`).
    #[inline]
    pub const fn through(&self) -> u64 {
        self.through
    }

    /// Number of contiguous events replayed onto this overlay (`through - base_watermark`).
    #[inline]
    pub const fn event_count(&self) -> u64 {
        self.through - self.base_watermark
    }

    /// Number of keys currently stored in the effective delta map.
    #[inline]
    pub fn delta_len(&self) -> usize {
        self.delta.len()
    }

    /// Returns `true` when at least one key differs from `base` (or carries a
    /// re-inserted representative).
    #[inline]
    pub fn has_pending_delta(&self) -> bool {
        !self.delta.is_empty()
    }

    /// Number of keys present in the overlay that were absent from `base`.
    #[inline]
    pub const fn net_inserts(&self) -> usize {
        self.net_inserts
    }

    /// Number of keys present in `base` that are currently tombstoned.
    #[inline]
    pub const fn net_deletes(&self) -> usize {
        self.net_deletes
    }

    /// Exact logical cardinality in O(1) when `base` implements [`Len`].
    #[inline]
    pub fn len(&self) -> usize
    where
        B: Len,
    {
        self.base
            .len()
            .saturating_sub(self.net_deletes)
            .saturating_add(self.net_inserts)
    }

    /// Returns `true` when the overlaid set is empty in O(1) when `B: Len`.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        B: Len,
    {
        self.len() == 0
    }
}

impl<'a, B: ?Sized + SetContains<K>, K: Ord> DeltaOverlay<'a, B, K> {
    /// Construct a validated overlay from `base` at `base_watermark` and an
    /// ordered event iterator whose sequence numbers must equal
    /// `base_watermark + 1, base_watermark + 2, ...`.
    ///
    /// # Errors
    /// Returns [`DeltaError::OutOfOrder`], [`DeltaError::Gap`], or
    /// [`DeltaError::WatermarkOverflow`] if the sequence violates strict
    /// contiguity.
    pub fn try_new<I>(base: &'a B, base_watermark: u64, events: I) -> Result<Self, DeltaError>
    where
        I: IntoIterator<Item = (u64, SetEvent<K>)>,
    {
        let mut overlay = Self::from_empty(base, base_watermark);
        for (seq, event) in events {
            overlay.try_apply(seq, event)?;
        }
        Ok(overlay)
    }

    /// Apply a single contiguous event at `seq == self.through() + 1` in place,
    /// without cloning `base`.
    ///
    /// On error, `self` is left completely unchanged.
    ///
    /// # Errors
    /// Returns [`DeltaError`] if `seq` is not `self.through() + 1` or if
    /// advancing would overflow `u64::MAX`.
    pub fn try_apply(&mut self, seq: u64, event: SetEvent<K>) -> Result<(), DeltaError> {
        let next_watermark = validate_next_seq(self.through, seq)?;
        self.apply_event_unchecked(event);
        self.through = next_watermark;
        Ok(())
    }

    /// Atomically validate and apply a contiguous batch of events starting at
    /// `self.through() + 1`.
    ///
    /// All sequence numbers are checked before mutating `self`; on any
    /// [`DeltaError`], `self` remains unchanged.
    ///
    /// # Errors
    /// Returns [`DeltaError`] if any event breaks strict contiguity or
    /// overflows `u64::MAX`.
    pub fn try_extend<I>(&mut self, events: I) -> Result<(), DeltaError>
    where
        I: IntoIterator<Item = (u64, SetEvent<K>)>,
    {
        let staged: Vec<(u64, SetEvent<K>)> = events.into_iter().collect();
        let mut cursor = self.through;
        for &(seq, _) in &staged {
            cursor = validate_next_seq(cursor, seq)?;
        }
        for (_, event) in staged {
            self.apply_event_unchecked(event);
        }
        self.through = cursor;
        Ok(())
    }

    /// Stack a zero-copy child overlay over `self` starting at `self.through()`.
    ///
    /// Neither `base` nor `self`'s delta map is cloned; reads probe the child
    /// delta, then `self`'s delta, then `base`.
    ///
    /// # Errors
    /// Returns [`DeltaError`] if `events` violates strict contiguity starting
    /// at `self.through() + 1`.
    pub fn try_overlay<I>(&self, events: I) -> Result<DeltaOverlay<'_, Self, K>, DeltaError>
    where
        I: IntoIterator<Item = (u64, SetEvent<K>)>,
    {
        DeltaOverlay::try_new(self, self.through, events)
    }

    fn apply_event_unchecked(&mut self, event: SetEvent<K>) {
        match event {
            SetEvent::Insert(key) => {
                if let Some(&was_present) = self.delta.get(&key) {
                    if !was_present {
                        // Key existed in `base`, was deleted in this suffix,
                        // and is now re-inserted: remove tombstone so the
                        // re-inserted key becomes the stored representative.
                        let _ = self.delta.remove(&key);
                        let _ = self.delta.insert(key, true);
                        self.net_deletes -= 1;
                    }
                    // If `was_present` is already true, keep first-inserted
                    // representative matching `BTreeSet::insert`.
                } else if !self.base.contains(&key) {
                    let _ = self.delta.insert(key, true);
                    self.net_inserts += 1;
                }
                // Otherwise key is already present in `base` with no delta:
                // keep `base`'s representative without growing `delta`.
            }
            SetEvent::Delete(key) => {
                if let Some(&was_present) = self.delta.get(&key) {
                    if was_present {
                        if self.base.contains(&key) {
                            // Key existed in `base`, was deleted then re-inserted,
                            // and is now deleted again.
                            let _ = self.delta.insert(key, false);
                            self.net_deletes += 1;
                        } else {
                            // Key was only in delta; removing cancels it out.
                            let _ = self.delta.remove(&key);
                            self.net_inserts -= 1;
                        }
                    }
                    // Already tombstoned -> idempotent no-op.
                } else if self.base.contains(&key) {
                    let _ = self.delta.insert(key, false);
                    self.net_deletes += 1;
                }
            }
        }
    }
}

impl<B: ?Sized, K: Ord> DeltaOverlay<'_, B, K> {
    /// Point membership query in `O(log D)` delta probe plus `base` probe on
    /// miss.
    #[inline]
    pub fn contains<Q>(&self, query: &Q) -> bool
    where
        B: SetContains<Q>,
        K: Borrow<Q>,
        Q: ?Sized + Ord,
    {
        if let Some(&present) = self.delta.get(query) {
            present
        } else {
            self.base.contains(query)
        }
    }

    /// Retrieve the surviving stored representative equivalent to `query`.
    #[inline]
    pub fn get<Q>(&self, query: &Q) -> Option<&K>
    where
        B: SetGet<Q, Item = K>,
        K: Borrow<Q>,
        Q: ?Sized + Ord,
    {
        if let Some((k, &present)) = self.delta.get_key_value(query) {
            present.then_some(k)
        } else {
            self.base.get(query)
        }
    }

    /// Ascending ordered merge-join iterator over `base` + `delta` with exact
    /// remaining-length `size_hint` (when `B: Len`) and zero heap allocation.
    ///
    /// Requires [`SortedSetSource`] because the linear merge relies on
    /// strictly ascending unique base traversal (not merely [`OrderedElements`]
    /// endpoints).
    #[inline]
    pub fn iter(&self) -> DeltaOverlayIter<'_, B, K>
    where
        B: SortedSetSource + Elements<Item = K> + Len,
    {
        DeltaOverlayIter::new(self.base.elements(), self.delta.iter(), Some(self.len()))
    }

    /// Unordered zero-allocation iterator valid for any enumerable base `B`
    /// (including unordered hash sets), yielding each surviving member once
    /// with exact representative retention.
    #[inline]
    pub fn iter_unordered(&self) -> DeltaOverlayUnorderedIter<'_, B, K>
    where
        B: Elements<Item = K>,
    {
        DeltaOverlayUnorderedIter {
            base: Some(self.base.elements().fuse()),
            delta: self.delta.iter(),
            delta_map: &self.delta,
            done: false,
        }
    }

    /// Least surviving element in ascending order.
    #[inline]
    pub fn first(&self) -> Option<&K>
    where
        B: SortedSetSource + Elements<Item = K>,
    {
        DeltaOverlayIter::<'_, B, K>::new(self.base.elements(), self.delta.iter(), None).next()
    }

    /// Greatest surviving element in ascending order using reverse traversal.
    #[inline]
    pub fn last<'s>(&'s self) -> Option<&'s K>
    where
        B: SortedSetSource + Elements<Item = K>,
        B::Iter<'s>: DoubleEndedIterator,
    {
        DeltaOverlayIter::<'s, B, K>::new(self.base.elements(), self.delta.iter(), None).next_back()
    }

    /// Proven exact [`SetFacts`] for an ascending sorted base with known [`Len`].
    #[inline]
    pub fn facts(&self) -> SetFacts
    where
        B: SortedSetSource + Len,
    {
        SetFacts::exact(self.len() as u128, true)
    }

    /// Borrow `self` as an exact [`KnownSetView`] carrying proven cardinality
    /// and ascending-order [`SetFacts`].
    #[inline]
    pub fn as_known_view(&self) -> KnownSetView<Leaf<'_, Self>, ExactUpper>
    where
        B: SortedSetSource + Elements<Item = K> + Len,
    {
        KnownSetView::exact_with_facts(view(self), self.facts())
    }

    /// Materialize the overlaid ascending sorted set into a canonical
    /// [`FrozenOrderedSet`] in one linear `O(N + D)` ascending pass without
    /// re-sorting.
    #[must_use]
    pub fn materialize_ordered(&self) -> FrozenOrderedSet<K>
    where
        B: SortedSetSource + Elements<Item = K> + Len,
        K: Clone,
    {
        let mut out = Vec::with_capacity(self.len());
        out.extend(self.iter().cloned());
        FrozenOrderedSet {
            items: out.into_boxed_slice(),
        }
    }

    /// Compact the overlay at its current watermark `through`, returning the
    /// exact materialized [`FrozenOrderedSet`] and watermark `c = self.through()`
    /// (`[DELTA-REPLAY]`).
    #[must_use]
    pub fn compact_into_ordered_set(&self) -> (FrozenOrderedSet<K>, u64)
    where
        B: SortedSetSource + Elements<Item = K> + Len,
        K: Clone,
    {
        (self.materialize_ordered(), self.through)
    }

    /// Compact any enumerable [`Elements`] base (including unordered hash sets
    /// or [`OrderedElements`] sources whose traversal order is not ascending)
    /// into a canonical [`FrozenOrderedSet`] and watermark `through`.
    #[must_use]
    pub fn compact_unordered_into_ordered_set(&self) -> (FrozenOrderedSet<K>, u64)
    where
        B: Elements<Item = K>,
        K: Clone,
    {
        let set: FrozenOrderedSet<K> = self.iter_unordered().cloned().collect();
        (set, self.through)
    }
}

impl<K: Ord> DeltaOverlay<'static, FrozenOrderedSet<K>, K> {
    /// Consume an owned [`FrozenOrderedSet`] at `base_watermark` and apply a
    /// contiguous event suffix directly into a compacted [`FrozenOrderedSet`]
    /// without requiring `K: Clone`.
    ///
    /// # Errors
    /// Returns [`DeltaError`] if `events` violates strict contiguity.
    pub fn try_compact_owned<I>(
        base: FrozenOrderedSet<K>,
        base_watermark: u64,
        events: I,
    ) -> Result<(FrozenOrderedSet<K>, u64), DeltaError>
    where
        I: IntoIterator<Item = (u64, SetEvent<K>)>,
    {
        let (delta, through, expected_len) = {
            let overlay = DeltaOverlay::try_new(&base, base_watermark, events)?;
            let expected_len = overlay.len();
            (overlay.delta, overlay.through, expected_len)
        };
        if delta.is_empty() {
            return Ok((base, through));
        }

        let mut base_iter = base.items.into_vec().into_iter().peekable();
        let mut delta_iter = delta.into_iter().peekable();
        let mut out = Vec::with_capacity(expected_len);

        loop {
            match (base_iter.peek(), delta_iter.peek()) {
                (Some(bk), Some((dk, _))) => match bk.cmp(dk) {
                    Ordering::Less => {
                        if let Some(item) = base_iter.next() {
                            out.push(item);
                        }
                    }
                    Ordering::Greater => {
                        if let Some((item, true)) = delta_iter.next() {
                            out.push(item);
                        }
                    }
                    Ordering::Equal => {
                        let _dropped_base = base_iter.next();
                        if let Some((item, true)) = delta_iter.next() {
                            out.push(item);
                        }
                    }
                },
                (Some(_), None) => {
                    out.extend(base_iter);
                    break;
                }
                (None, Some(_)) => {
                    for (item, present) in delta_iter {
                        if present {
                            out.push(item);
                        }
                    }
                    break;
                }
                (None, None) => break,
            }
        }

        Ok((
            FrozenOrderedSet {
                items: out.into_boxed_slice(),
            },
            through,
        ))
    }
}

// ---------------------------------------------------------------------------
// Trait implementations on `DeltaOverlay` (never `SnapshotValue`)
// ---------------------------------------------------------------------------

impl<B: ?Sized, K> ElementType for DeltaOverlay<'_, B, K> {
    type Item = K;
}

impl<B, K, Q> SetContains<Q> for DeltaOverlay<'_, B, K>
where
    B: SetContains<Q> + ?Sized,
    K: Borrow<Q> + Ord,
    Q: ?Sized + Ord,
{
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        Self::contains(self, query)
    }
}

impl<B, K, Q> BatchContains<Q> for DeltaOverlay<'_, B, K>
where
    B: SetContains<Q> + ?Sized,
    K: Borrow<Q> + Ord,
    Q: ?Sized + Ord,
{
}

impl<B, K, Q> SetGet<Q> for DeltaOverlay<'_, B, K>
where
    B: SetGet<Q, Item = K> + ?Sized,
    K: Borrow<Q> + Ord,
    Q: ?Sized + Ord,
{
    #[inline]
    fn get(&self, query: &Q) -> Option<&Self::Item> {
        Self::get(self, query)
    }
}

impl<B: Len + ?Sized, K> Len for DeltaOverlay<'_, B, K> {
    #[inline]
    fn len(&self) -> usize {
        Self::len(self)
    }
}

impl<B, K> Elements for DeltaOverlay<'_, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized,
    K: Ord,
{
    type Iter<'s>
        = DeltaOverlayIter<'s, B, K>
    where
        Self: 's;

    #[inline]
    fn elements(&self) -> Self::Iter<'_> {
        DeltaOverlayIter::new(self.base.elements(), self.delta.iter(), None)
    }
}

impl<B, K> OrderedElements for DeltaOverlay<'_, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized,
    K: Ord,
{
    #[inline]
    fn first_element(&self) -> Option<&Self::Item> {
        self.first()
    }

    #[inline]
    fn last_element(&self) -> Option<&Self::Item> {
        DeltaOverlayIter::<'_, B, K>::new(self.base.elements(), self.delta.iter(), None).last()
    }
}

impl<B, K> SetSource for DeltaOverlay<'_, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized,
    K: Ord,
{
}

impl<B, K> SortedSetSource for DeltaOverlay<'_, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized,
    K: Ord,
{
}

impl<'s, B, K> IntoIterator for &'s DeltaOverlay<'_, B, K>
where
    B: SortedSetSource + Elements<Item = K> + Len + ?Sized,
    K: Ord,
{
    type Item = &'s K;
    type IntoIter = DeltaOverlayIter<'s, B, K>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// ---------------------------------------------------------------------------
// Ordered double-ended fused merge-join iterator (`DeltaOverlayIter`)
// ---------------------------------------------------------------------------

/// Fused, zero-allocation ascending merge-join iterator over a
/// [`DeltaOverlay`] with an ascending sorted base ([`SortedSetSource`]).
///
/// Implements [`DoubleEndedIterator`] whenever the base iterator is
/// double-ended.
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct DeltaOverlayIter<'s, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized + 's,
{
    base: Fuse<B::Iter<'s>>,
    delta: btree_map::Iter<'s, K, bool>,
    front_base: Option<&'s K>,
    front_delta: Option<(&'s K, bool)>,
    back_base: Option<&'s K>,
    back_delta: Option<(&'s K, bool)>,
    exact_remaining: Option<usize>,
    done: bool,
}

impl<'s, B, K> fmt::Debug for DeltaOverlayIter<'s, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized + 's,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaOverlayIter")
            .field("exact_remaining", &self.exact_remaining)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'s, B, K> DeltaOverlayIter<'s, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized + 's,
{
    #[inline]
    fn new(
        base: B::Iter<'s>,
        delta: btree_map::Iter<'s, K, bool>,
        exact_remaining: Option<usize>,
    ) -> Self {
        Self {
            base: base.fuse(),
            delta,
            front_base: None,
            front_delta: None,
            back_base: None,
            back_delta: None,
            exact_remaining,
            done: exact_remaining == Some(0),
        }
    }

    #[inline]
    fn fill_front(&mut self) {
        if self.front_base.is_none() {
            self.front_base = self.base.next().or_else(|| self.back_base.take());
        }
        if self.front_delta.is_none() {
            self.front_delta = self
                .delta
                .next()
                .map(|(k, &p)| (k, p))
                .or_else(|| self.back_delta.take());
        }
    }

    #[inline]
    fn on_yield(&mut self) {
        if let Some(rem) = self.exact_remaining.as_mut() {
            *rem = rem.saturating_sub(1);
        }
    }
}

impl<'s, B, K> Iterator for DeltaOverlayIter<'s, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized + 's,
    K: Ord + 's,
{
    type Item = &'s K;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        loop {
            self.fill_front();
            match (self.front_base, self.front_delta) {
                (Some(bk), Some((dk, present))) => match bk.cmp(dk) {
                    Ordering::Less => {
                        self.front_base = None;
                        self.on_yield();
                        return Some(bk);
                    }
                    Ordering::Greater => {
                        self.front_delta = None;
                        if present {
                            self.on_yield();
                            return Some(dk);
                        }
                    }
                    Ordering::Equal => {
                        self.front_base = None;
                        self.front_delta = None;
                        if present {
                            self.on_yield();
                            return Some(dk);
                        }
                    }
                },
                (Some(bk), None) => {
                    self.front_base = None;
                    self.on_yield();
                    return Some(bk);
                }
                (None, Some((dk, present))) => {
                    self.front_delta = None;
                    if present {
                        self.on_yield();
                        return Some(dk);
                    }
                }
                (None, None) => {
                    self.done = true;
                    self.exact_remaining = Some(0);
                    return None;
                }
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        if let Some(rem) = self.exact_remaining {
            return (rem, Some(rem));
        }
        let (_, base_hi) = self.base.size_hint();
        let buffered_base =
            usize::from(self.front_base.is_some()) + usize::from(self.back_base.is_some());
        let delta_rem = self.delta.len()
            + usize::from(self.front_delta.is_some())
            + usize::from(self.back_delta.is_some());
        let upper = base_hi
            .and_then(|h| h.checked_add(buffered_base))
            .and_then(|h| h.checked_add(delta_rem));
        (0, upper)
    }
}

impl<'s, B, K> DoubleEndedIterator for DeltaOverlayIter<'s, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized + 's,
    B::Iter<'s>: DoubleEndedIterator,
    K: Ord + 's,
{
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        loop {
            if self.back_base.is_none() {
                self.back_base = self.base.next_back().or_else(|| self.front_base.take());
            }
            if self.back_delta.is_none() {
                self.back_delta = self
                    .delta
                    .next_back()
                    .map(|(k, &p)| (k, p))
                    .or_else(|| self.front_delta.take());
            }
            match (self.back_base, self.back_delta) {
                (Some(bk), Some((dk, present))) => match bk.cmp(dk) {
                    Ordering::Greater => {
                        self.back_base = None;
                        self.on_yield();
                        return Some(bk);
                    }
                    Ordering::Less => {
                        self.back_delta = None;
                        if present {
                            self.on_yield();
                            return Some(dk);
                        }
                    }
                    Ordering::Equal => {
                        self.back_base = None;
                        self.back_delta = None;
                        if present {
                            self.on_yield();
                            return Some(dk);
                        }
                    }
                },
                (Some(bk), None) => {
                    self.back_base = None;
                    self.on_yield();
                    return Some(bk);
                }
                (None, Some((dk, present))) => {
                    self.back_delta = None;
                    if present {
                        self.on_yield();
                        return Some(dk);
                    }
                }
                (None, None) => {
                    self.done = true;
                    self.exact_remaining = Some(0);
                    return None;
                }
            }
        }
    }
}

impl<'s, B, K> FusedIterator for DeltaOverlayIter<'s, B, K>
where
    B: SortedSetSource + Elements<Item = K> + ?Sized + 's,
    K: Ord + 's,
{
}

// ---------------------------------------------------------------------------
// Unordered iterator (`DeltaOverlayUnorderedIter`, works over hash sets too)
// ---------------------------------------------------------------------------

/// Fused, zero-allocation unordered iterator over a [`DeltaOverlay`] backed by
/// any [`Elements`] base (including unordered hash sets).
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct DeltaOverlayUnorderedIter<'s, B, K>
where
    B: Elements<Item = K> + ?Sized + 's,
{
    base: Option<Fuse<B::Iter<'s>>>,
    delta: btree_map::Iter<'s, K, bool>,
    delta_map: &'s BTreeMap<K, bool>,
    done: bool,
}

impl<'s, B, K> fmt::Debug for DeltaOverlayUnorderedIter<'s, B, K>
where
    B: Elements<Item = K> + ?Sized + 's,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaOverlayUnorderedIter")
            .field("in_base", &self.base.is_some())
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'s, B, K> Iterator for DeltaOverlayUnorderedIter<'s, B, K>
where
    B: Elements<Item = K> + ?Sized + 's,
    K: Ord + 's,
{
    type Item = &'s K;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        if let Some(base) = self.base.as_mut() {
            for item in base.by_ref() {
                if !self.delta_map.contains_key(item) {
                    return Some(item);
                }
            }
            self.base = None;
        }
        for (key, &present) in self.delta.by_ref() {
            if present {
                return Some(key);
            }
        }
        self.done = true;
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        let delta_rem = self.delta.len();
        if let Some(base) = self.base.as_ref() {
            let (_, base_hi) = base.size_hint();
            (0, base_hi.and_then(|h| h.checked_add(delta_rem)))
        } else {
            (0, Some(delta_rem))
        }
    }
}

impl<'s, B, K> FusedIterator for DeltaOverlayUnorderedIter<'s, B, K>
where
    B: Elements<Item = K> + ?Sized + 's,
    K: Ord + 's,
{
}
