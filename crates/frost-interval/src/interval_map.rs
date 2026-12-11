//! Mutable disjoint interval maps. Leaves own full records. Internal nodes use
//! the last record of each child as their separator, so a separator never owns
//! a second copy of a key or payload.

use crate::tree::FANOUT;
use crate::{FrozenIntervalMap, Overlap};
use alloc::{boxed::Box, vec, vec::Vec};
use core::{fmt, mem, ops::Range};
use frost_core::plan::Rejected;
use frost_domain::{Cut, Interval, IntervalKey, IntoInterval, Ranked};

type Entry<V, T> = (Interval<V>, T);

enum Children<V, T> {
    Leaf(Vec<Entry<V, T>>),
    // Nodes have stable ownership while a replacement subtree is prepared.
    #[allow(clippy::vec_box, reason = "branches own independent B+tree nodes")]
    Branch(Vec<Box<Node<V, T>>>),
}

enum Value<T> {
    Existing(usize),
    Owned(T),
}

type Planned<V, T> = (Interval<V>, Value<T>);

struct Node<V, T> {
    len: usize,
    children: Children<V, T>,
}

// Capacity bounds for a non-root subtree at this height. Saturation keeps
// sizing arithmetic valid even when the theoretical tree exceeds usize.
fn capacity(fanout: usize, height: u32) -> usize {
    fanout.saturating_pow(height + 1)
}

impl<V, T> Node<V, T> {
    fn empty() -> Self {
        Self {
            len: 0,
            children: Children::Leaf(Vec::new()),
        }
    }

    /// Allocate every leaf and branch in a balanced replacement. The leaves
    /// receive their planned records during the move-only commit.
    fn planned(len: usize, height: u32, root: bool) -> Self {
        let children = if height == 0 {
            Children::Leaf(Vec::with_capacity(len))
        } else {
            let max = capacity(FANOUT, height - 1);
            let min = capacity(FANOUT / 2, height - 1);
            let count = len
                .div_ceil(max - max / 4)
                .clamp(if root { 2 } else { FANOUT / 2 }, FANOUT)
                .min(len / min);
            let children = (0..count)
                .map(|i| {
                    let size = len / count + usize::from(i < len % count);
                    Box::new(Self::planned(size, height - 1, false))
                })
                .collect();
            Children::Branch(children)
        };
        Self { len, children }
    }

    fn last(&self) -> &Entry<V, T> {
        match &self.children {
            Children::Leaf(rows) => rows.last().unwrap(),
            Children::Branch(children) => children.last().unwrap().last(),
        }
    }

    fn at(&self, mut pos: usize) -> &Entry<V, T> {
        match &self.children {
            Children::Leaf(rows) => &rows[pos],
            Children::Branch(children) => {
                for child in children {
                    if pos < child.len {
                        return child.at(pos);
                    }
                    pos -= child.len;
                }
                unreachable!("record rank is in bounds")
            }
        }
    }

    fn partition(&self, before: &impl Fn(&Interval<V>) -> bool) -> usize {
        match &self.children {
            Children::Leaf(rows) => rows.partition_point(|(run, _)| before(run)),
            Children::Branch(children) => {
                let i = children.partition_point(|child| before(&child.last().0));
                let prefix: usize = children[..i].iter().map(|child| child.len).sum();
                prefix + children.get(i).map_or(0, |child| child.partition(before))
            }
        }
    }

    fn drain_into(&mut self, dst: &mut Vec<Entry<V, T>>) {
        match &mut self.children {
            Children::Leaf(rows) => dst.append(rows),
            Children::Branch(children) => {
                for child in children {
                    child.drain_into(dst);
                }
            }
        }
    }

    fn fill(&mut self, records: &mut impl Iterator<Item = Entry<V, T>>) {
        match &mut self.children {
            Children::Leaf(rows) => {
                for _ in 0..self.len {
                    rows.push(records.next().unwrap());
                }
            }
            Children::Branch(children) => {
                for child in children {
                    child.fill(records);
                }
            }
        }
    }

    fn heap_bytes(&self) -> usize {
        match &self.children {
            Children::Leaf(rows) => rows.capacity() * size_of::<Entry<V, T>>(),
            Children::Branch(children) => {
                children.capacity() * size_of::<Box<Self>>()
                    + children
                        .iter()
                        .map(|c| size_of::<Self>() + c.heap_bytes())
                        .sum::<usize>()
            }
        }
    }
}

/// A mutable B+tree of nonempty, disjoint intervals. Whole-entry operations
/// move arbitrary payloads. Range-splitting writes coalesce equal neighbors.
///
/// Freeze before publishing a snapshot.
///
/// ```compile_fail,E0277
/// use frost_interval::IntervalMap;
/// fn snapshot<T: frost_core::SnapshotValue>() {}
/// snapshot::<IntervalMap<u8, u8>>();
/// ```
pub struct IntervalMap<V: IntervalKey, T> {
    root: Node<V, T>,
    height: u32,
}

impl<V: IntervalKey, T> frost_core::read::SetContains<V> for IntervalMap<V, T> {
    fn contains(&self, query: &V) -> bool {
        self.point(query).is_some()
    }
}

impl<V: IntervalKey, T> frost_core::read::BatchContains<V> for IntervalMap<V, T> {}

impl<V: IntervalKey, T> frost_core::read::MapTypes for IntervalMap<V, T> {
    type Key = V;
    type Value = T;
}

impl<V: IntervalKey, T> frost_core::map_view::MapSource for IntervalMap<V, T> {}

impl<V: IntervalKey, T> frost_core::read::ValueRef<V> for IntervalMap<V, T> {
    type Value = T;

    fn get_ref(&self, query: &V) -> Option<&T> {
        self.get(query)
    }
}

impl<V: IntervalKey, T> frost_core::read::BatchValueRef<V> for IntervalMap<V, T> {}

impl<V: IntervalKey, T> Default for IntervalMap<V, T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<V: IntervalKey + fmt::Debug, T: fmt::Debug> fmt::Debug for IntervalMap<V, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.entries()).finish()
    }
}

impl<V: IntervalKey, T> IntervalMap<V, T> {
    /// An empty map with no allocated nodes.
    pub fn empty() -> Self {
        Self {
            root: Node::empty(),
            height: 0,
        }
    }
    /// Number of stored entries.
    pub fn entry_count(&self) -> usize {
        self.root.len
    }
    /// Whether there are no mapped points.
    pub fn is_empty(&self) -> bool {
        self.root.len == 0
    }
    /// Bytes occupied by tree buffers and nodes, excluding payload-owned memory.
    pub fn heap_bytes(&self) -> usize {
        self.root.heap_bytes()
    }

    /// Entries in ascending order.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = (&Interval<V>, &T)> {
        (0..self.root.len).map(|i| {
            let (run, v) = self.root.at(i);
            (run, v)
        })
    }

    fn point(&self, x: &V) -> Option<usize> {
        let index = self.root.partition(&|run| run.hi().le_below(x));
        (index < self.root.len && self.root.at(index).0.contains(x)).then_some(index)
    }

    /// Returns the value at a point.
    pub fn get(&self, x: &V) -> Option<&T> {
        self.point(x).map(|i| &self.root.at(i).1)
    }

    fn hits(&self, run: &Interval<V>) -> Range<usize> {
        if run.is_empty() {
            return 0..0;
        }
        self.root.partition(&|entry| entry.hi() <= run.lo())
            ..self.root.partition(&|entry| entry.lo() < run.hi())
    }

    // Select the smallest enclosing subtree whose new occupancy fits its
    // level. Repacking can reach the root for a cross-branch range edit.
    fn splice(
        &mut self,
        range: Range<usize>,
        added: Vec<Planned<V, T>>,
    ) -> Vec<(Interval<V>, Option<T>)> {
        let removed = range.len();
        let inserted = added.len();
        let mut start = range.start;
        let mut height = self.height;
        let mut path = Vec::with_capacity(height as usize);
        let mut target = &self.root;
        while let Children::Branch(children) = &target.children {
            let mut offset = 0;
            let mut next = None;
            for (i, child) in children.iter().enumerate() {
                let end = offset + child.len;
                if start >= offset && start + removed <= end {
                    let len = child.len - removed + inserted;
                    if (capacity(FANOUT / 2, height - 1)..=capacity(FANOUT, height - 1))
                        .contains(&len)
                    {
                        next = Some((i, offset));
                        break;
                    }
                }
                offset = end;
            }
            let Some((i, offset)) = next else { break };
            path.push(i);
            start -= offset;
            target = &children[i];
            height -= 1;
        }
        let len = target.len - removed + inserted;
        if path.is_empty() {
            height = 0;
            while len > capacity(FANOUT, height) {
                height += 1;
            }
        }
        let planned = Node::planned(len, height, path.is_empty());
        let mut existing = Vec::with_capacity(target.len);
        let mut displaced = Vec::with_capacity(removed);

        // Commit by rank. All reservations and user callbacks have finished.
        if path.is_empty() {
            self.height = height;
        }
        let mut target = &mut self.root;
        for i in path {
            target.len = target.len - removed + inserted;
            let Children::Branch(children) = &mut target.children else {
                unreachable!()
            };
            target = &mut children[i];
        }
        let mut old = mem::replace(target, planned);
        old.drain_into(&mut existing);
        displaced.extend(
            existing
                .drain(start..start + removed)
                .map(|(run, value)| (run, Some(value))),
        );
        let mut tail = existing.into_iter();
        // Fill from the prefix, replacements, then suffix without reallocating
        // or dropping displaced records while counts are inconsistent.
        let mut added = added.into_iter().map(|(run, v)| {
            let value = match v {
                Value::Existing(index) => displaced[index - range.start].1.take().unwrap(),
                Value::Owned(value) => value,
            };
            (run, value)
        });
        let mut pos = 0;
        target.fill(&mut core::iter::from_fn(|| {
            let record = if (start..start + inserted).contains(&pos) {
                added.next()
            } else {
                tail.next()
            };
            pos += 1;
            record
        }));
        displaced
    }

    /// Inserts a whole disjoint entry. Empty inputs leave the map unchanged.
    ///
    /// # Errors
    /// Returns the input entry and an intersection witness on overlap.
    pub fn try_insert(
        &mut self,
        range: impl IntoInterval<V>,
        value: T,
    ) -> Result<bool, Rejected<Entry<V, T>, Overlap<V>>> {
        let run = range.into_interval();
        if run.is_empty() {
            return Ok(false);
        }
        let hits = self.hits(&run);
        if !hits.is_empty() {
            let existing = &self.root.at(hits.start).0;
            let interval = Interval::new(
                run.lo().max(existing.lo()).clone(),
                run.hi().min(existing.hi()).clone(),
            );
            return Err(frost_core::__private::rejected(
                (run, value),
                Overlap { interval },
            ));
        }
        self.splice(hits, vec![(run, Value::Owned(value))]);
        Ok(true)
    }

    /// Removes the entire entry containing the point.
    pub fn remove_entry(&mut self, point: &V) -> Option<Entry<V, T>> {
        let i = self.point(point)?;
        self.splice(i..i + 1, Vec::new())
            .pop()
            .and_then(|(run, v)| Some((run, v?)))
    }

    /// Removes intersecting entries without splitting them, in ascending order.
    pub fn take_overlapping(&mut self, range: impl IntoInterval<V>) -> Vec<Entry<V, T>> {
        let hits = self.hits(&range.into_interval());
        if hits.is_empty() {
            return Vec::new();
        }
        self.splice(hits, Vec::new())
            .into_iter()
            .filter_map(|(run, v)| Some((run, v?)))
            .collect()
    }

    /// Exact count of mapped members, or `None` for a full 128-bit universe.
    pub fn checked_count(&self) -> Option<u128>
    where
        V: Ranked,
    {
        self.entries()
            .try_fold(0u128, |n, (run, _)| n.checked_add(run.checked_count()?))
    }
}

impl<V: IntervalKey, T: Clone + Eq> IntervalMap<V, T> {
    /// Overwrites the range and coalesces adjacent equal values. Where values
    /// compare equal, the leftmost surviving run supplies the representative.
    pub fn insert(&mut self, range: impl IntoInterval<V>, value: T) {
        let run = range.into_interval();
        if run.is_empty() {
            return;
        }
        let hits = self.hits(&run);
        let replacement = vec![(run.clone(), Value::Owned(value))];
        self.replace_range(&run, hits, replacement);
    }

    /// Removes mapped points within the range, splitting existing runs as needed.
    pub fn remove(&mut self, range: impl IntoInterval<V>) {
        let run = range.into_interval();
        let hits = self.hits(&run);
        if !hits.is_empty() {
            self.replace_range(&run, hits, Vec::new());
        }
    }

    /// Visits occupied segments and gaps in ascending order. A returned value
    /// maps the segment and `None` leaves it empty. All calls precede mutation.
    pub fn update_range(
        &mut self,
        range: impl IntoInterval<V>,
        mut f: impl FnMut(Option<&T>) -> Option<T>,
    ) {
        let run = range.into_interval();
        if run.is_empty() {
            return;
        }
        let hits = self.hits(&run);
        let mut added = Vec::new();
        let mut cursor = run.lo();
        let mut emit = |lo: &Cut<V>, hi: &Cut<V>, value| {
            if let Some(v) = f(value) {
                added.push((Interval::new(lo.clone(), hi.clone()), Value::Owned(v)));
            }
        };
        for i in hits.clone() {
            let (entry, value) = self.root.at(i);
            let lo = run.lo().max(entry.lo());
            let hi = run.hi().min(entry.hi());
            if cursor < lo {
                emit(cursor, lo, None);
            }
            emit(lo, hi, Some(value));
            cursor = hi;
        }
        if cursor < run.hi() {
            emit(cursor, run.hi(), None);
        }
        self.replace_range(&run, hits, added);
    }

    fn value<'a>(&'a self, v: &'a Value<T>) -> &'a T {
        match v {
            Value::Existing(i) => &self.root.at(*i).1,
            Value::Owned(v) => v,
        }
    }

    fn replace_range(&mut self, run: &Interval<V>, hits: Range<usize>, added: Vec<Planned<V, T>>) {
        let mut rows = Vec::new();
        let mut affected = hits.clone();
        if hits.start > 0 {
            let i = hits.start - 1;
            let (left, _) = self.root.at(i);
            if left.hi() == run.lo() {
                rows.push((left.clone(), Value::Existing(i)));
                affected.start = i;
            }
        }
        if !hits.is_empty() {
            let (first, _) = self.root.at(hits.start);
            if first.lo() < run.lo() {
                rows.push((
                    Interval::new(first.lo().clone(), run.lo().clone()),
                    Value::Existing(hits.start),
                ));
            }
        }
        rows.extend(added);
        if !hits.is_empty() {
            let (last, _) = self.root.at(hits.end - 1);
            if last.hi() > run.hi() {
                rows.push((
                    Interval::new(run.hi().clone(), last.hi().clone()),
                    Value::Existing(hits.end - 1),
                ));
            }
        }
        if hits.end < self.root.len {
            let (right, _) = self.root.at(hits.end);
            if right.lo() == run.hi() {
                rows.push((right.clone(), Value::Existing(hits.end)));
                affected.end += 1;
            }
        }
        let mut output: Vec<Planned<V, T>> = Vec::new();
        let mut trash = Vec::new();
        for (range, value) in rows {
            if let Some((prev, left)) = output.last_mut()
                && prev.hi() == range.lo()
                && self.value(left) == self.value(&value)
            {
                let merged = Interval::new(prev.lo().clone(), range.hi().clone());
                trash.push((mem::replace(prev, merged), value));
            } else {
                output.push((range, value));
            }
        }
        // Only a split surviving on both sides needs a payload clone.
        let mut seen = vec![false; affected.len()];
        for (_, source) in &mut output {
            if let Value::Existing(i) = *source
                && mem::replace(&mut seen[i - affected.start], true)
            {
                *source = Value::Owned(self.root.at(i).1.clone());
            }
        }
        let displaced = self.splice(affected, output);
        drop((displaced, trash));
    }

    /// Copies the current entries into canonical frozen storage.
    pub fn freeze(&self) -> FrozenIntervalMap<V, T> {
        self.entries()
            .map(|(r, v)| (r.clone(), v.clone()))
            .collect()
    }
}

impl<V: IntervalKey, T: Eq> From<IntervalMap<V, T>> for FrozenIntervalMap<V, T> {
    fn from(mut map: IntervalMap<V, T>) -> Self {
        let mut entries = Vec::with_capacity(map.entry_count());
        map.root.drain_into(&mut entries);
        match Self::try_from_disjoint(entries) {
            Ok(frozen) => frozen,
            Err(_) => unreachable!("mutable entries are disjoint"),
        }
    }
}
