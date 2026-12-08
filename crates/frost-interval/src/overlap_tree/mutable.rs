//! Mutable arena of owning, augmented AVL nodes.

use alloc::vec::Vec;
use core::cmp::Ordering;

use frost_core::__private::rejected;

use crate::{Interval, IntervalKey};

use super::{
    EntryId, FIRST_ID, FrozenIntervalTree, FrozenPlan, Input, TreeEntryRef, TreeError, TreeLimits,
    TreeRejection, reserve,
};

/// Mutable overlapping intervals with stable entry IDs.
///
/// An owning AVL index orders entries by lower cut and ID and augments each
/// subtree with its maximum upper cut. A sorted sparse directory maps live
/// IDs to arena slots. Mutations plan the index and reserve storage before
/// committing moves. The directory works even when surviving IDs are sparse.
///
/// A mutable tree cannot be published as a snapshot.
///
/// ```compile_fail,E0277
/// use frost_interval::IntervalTree;
/// fn require_snapshot<T: frost_core::SnapshotValue>() {}
/// require_snapshot::<IntervalTree<u8, ()>>();
/// ```
#[derive(Debug)]
pub struct IntervalTree<V: IntervalKey, T> {
    root: Option<usize>,
    slots: Vec<Slot<V, T>>,
    free: Option<usize>,
    live: Vec<(EntryId, usize)>,
    next: Option<EntryId>,
    limits: TreeLimits,
}

#[derive(Debug)]
enum Slot<V, T> {
    Entry(Node<V, T>),
    Vacant(Option<usize>),
}

#[derive(Debug)]
struct Node<V, T> {
    id: EntryId,
    span: Interval<V>,
    value: T,
    links: Links,
}

#[derive(Clone, Copy, Debug)]
struct Links {
    left: Option<usize>,
    right: Option<usize>,
    max_hi: usize,
    height: u8,
}

impl Links {
    const fn leaf(slot: usize) -> Self {
        Self {
            left: None,
            right: None,
            max_hi: slot,
            height: 1,
        }
    }
}

impl<V: IntervalKey, T> Default for IntervalTree<V, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: IntervalKey, T> IntervalTree<V, T> {
    /// Creates an empty tree with default limits.
    pub fn new() -> Self {
        Self::with_limits(TreeLimits::default())
    }

    /// Creates an empty tree subject to explicit construction and ID limits.
    pub const fn with_limits(limits: TreeLimits) -> Self {
        Self {
            root: None,
            slots: Vec::new(),
            free: None,
            live: Vec::new(),
            next: Some(FIRST_ID),
            limits,
        }
    }

    /// Number of live entries.
    pub fn len(&self) -> usize {
        self.live.len()
    }

    /// Whether there are no live entries.
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// Borrows the live record with this identity.
    pub fn get(&self, id: EntryId) -> Option<TreeEntryRef<'_, V, T>> {
        let at = self.live.binary_search_by_key(&id, |&(id, _)| id).ok()?;
        Some(self.entry(self.live[at].1))
    }

    /// Borrows entries in ascending ID order.
    pub fn entries(
        &self,
    ) -> impl ExactSizeIterator<Item = TreeEntryRef<'_, V, T>> + DoubleEndedIterator + '_ {
        self.live.iter().map(|&(_, slot)| self.entry(slot))
    }

    /// Whether any live record overlaps a nonempty query.
    pub fn overlaps(&self, query: &Interval<V>) -> bool {
        if query.is_empty() {
            return false;
        }
        let mut root = self.root;
        while let Some(slot) = root {
            let node = self.node(slot);
            if node.span.lo() < query.hi() && node.span.hi() > query.lo() {
                return true;
            }
            root = match node.links.left {
                Some(left) if self.node(self.node(left).links.max_hi).span.hi() > query.lo() => {
                    Some(left)
                }
                _ => node.links.right,
            };
        }
        false
    }

    /// Inserts one record. An empty span is ignored and returns `Ok(None)`.
    ///
    /// # Errors
    /// Returns the original interval and payload if capacity or IDs are exhausted.
    pub fn try_insert(
        &mut self,
        interval: Interval<V>,
        value: T,
    ) -> Result<Option<EntryId>, TreeRejection<Input<V, T>>> {
        if interval.is_empty() {
            return Ok(None);
        }
        let Some(id) = self.next else {
            return Err(rejected((interval, value), TreeError::IdExhausted));
        };
        if self.len() >= self.limits.records() {
            return Err(rejected((interval, value), TreeError::RecordLimit));
        }
        if self.live.try_reserve(1).is_err()
            || (self.free.is_none() && self.slots.try_reserve(1).is_err())
        {
            return Err(rejected((interval, value), TreeError::Allocation));
        }
        let slot = self.free.unwrap_or(self.slots.len());
        let mut plan = match Plan::new(self, Some((slot, &interval))) {
            Ok(plan) => plan,
            Err(error) => return Err(rejected((interval, value), error)),
        };
        let root = plan.insert(self.root, slot);
        let edits = plan.edits;

        let node = Slot::Entry(Node {
            id,
            span: interval,
            value,
            links: Links::leaf(slot),
        });
        if self.free.is_some() {
            let Slot::Vacant(next) = core::mem::replace(&mut self.slots[slot], node) else {
                unreachable!("the free list points to a vacant slot");
            };
            self.free = next;
        } else {
            self.slots.push(node);
        }
        self.commit(Some(root), edits);
        self.live.push((id, slot));
        self.next = self.limits.successor(id);
        Ok(Some(id))
    }

    /// Removes an entry and drops its data after committing the tree update.
    /// Returns whether the ID was found. See [`Self::remove_entry`] for costs.
    /// A successful removal updates O(log n) index nodes and shifts up to O(n)
    /// entries in the sorted ID directory.
    ///
    /// # Errors
    /// Returns a capacity error if the update plan cannot be reserved.
    pub fn remove(&mut self, id: EntryId) -> Result<bool, TreeError> {
        let entry = self.remove_entry(id)?;
        let found = entry.is_some();
        drop(entry);
        Ok(found)
    }

    /// Removes only the addressed entry and returns its interval and payload.
    /// The interval index updates O(log n) nodes. Removing the ID from the
    /// sorted directory shifts the entries that follow it, taking O(n) time
    /// in the worst case for n live entries.
    ///
    /// # Errors
    /// Returns a capacity error if the update plan cannot be reserved.
    pub fn remove_entry(&mut self, id: EntryId) -> Result<Option<Input<V, T>>, TreeError> {
        let Some(root) = self.root else {
            return Ok(None);
        };
        let Ok(at) = self.live.binary_search_by_key(&id, |&(id, _)| id) else {
            return Ok(None);
        };
        let slot = self.live[at].1;
        let mut plan = Plan::new(self, None)?;
        let root = plan.remove(root, slot);
        let edits = plan.edits;
        self.commit(root, edits);
        self.live.remove(at);
        let removed = core::mem::replace(&mut self.slots[slot], Slot::Vacant(self.free));
        self.free = Some(slot);
        let Slot::Entry(removed) = removed else {
            unreachable!("the directory points to a live entry");
        };
        Ok(Some((removed.span, removed.value)))
    }

    /// Moves all entries and the ID high-water mark into a frozen index.
    ///
    /// # Errors
    /// Returns the original mutable tree if frozen index construction fails.
    pub fn freeze(mut self) -> Result<FrozenIntervalTree<V, T>, TreeRejection<Self>> {
        let mut plan = match FrozenPlan::new(
            self.entries().map(|entry| entry.interval),
            self.len(),
            self.limits,
        ) {
            Ok(plan) => plan,
            Err(error) => return Err(rejected(self, error)),
        };
        for &(id, slot) in &self.live {
            let Slot::Entry(node) = core::mem::replace(&mut self.slots[slot], Slot::Vacant(None))
            else {
                unreachable!("the directory points to a live entry");
            };
            plan.push(id, node.span, node.value);
        }
        Ok(plan.finish(self.next, self.limits))
    }

    fn node(&self, slot: usize) -> &Node<V, T> {
        let Slot::Entry(node) = &self.slots[slot] else {
            unreachable!("an index link points to a live entry");
        };
        node
    }

    fn entry(&self, slot: usize) -> TreeEntryRef<'_, V, T> {
        let node = self.node(slot);
        TreeEntryRef {
            id: node.id,
            interval: &node.span,
            value: &node.value,
        }
    }

    fn commit(&mut self, root: Option<usize>, edits: Vec<(usize, Links)>) {
        for (slot, links) in edits {
            let Slot::Entry(node) = &mut self.slots[slot] else {
                unreachable!("a planned edit points to a live entry");
            };
            node.links = links;
        }
        self.root = root;
    }
}

impl<V: IntervalKey, T> FrozenIntervalTree<V, T> {
    /// Moves all entries and the ID high-water mark into a mutable tree.
    ///
    /// # Errors
    /// Returns the original frozen tree if staging cannot be reserved.
    #[expect(clippy::result_large_err, reason = "recovery itself must not allocate")]
    pub fn thaw(self) -> Result<IntervalTree<V, T>, TreeRejection<Self>> {
        let ThawPlan {
            mut slots,
            mut live,
            links,
            root,
        } = match ThawPlan::build(&self.spans) {
            Ok(plan) => plan,
            Err(error) => return Err(rejected(self, error)),
        };
        let entries = self
            .ids
            .into_iter()
            .zip(self.spans)
            .zip(self.values)
            .zip(links);
        for (slot, (((id, span), value), links)) in entries.enumerate() {
            slots.push(Slot::Entry(Node {
                id,
                span,
                value,
                links,
            }));
            live.push((id, slot));
        }
        Ok(IntervalTree {
            root,
            slots,
            free: None,
            live,
            next: self.next,
            limits: self.limits,
        })
    }
}

// The overlay stages only the edited path and rotation links. Augmentation
// compares the proposed child maxima here, while the actual tree is unchanged.
struct Plan<'a, V: IntervalKey, T> {
    tree: &'a IntervalTree<V, T>,
    fresh: Option<(usize, &'a Interval<V>)>,
    edits: Vec<(usize, Links)>,
}

impl<'a, V: IntervalKey, T> Plan<'a, V, T> {
    fn new(
        tree: &'a IntervalTree<V, T>,
        fresh: Option<(usize, &'a Interval<V>)>,
    ) -> Result<Self, TreeError> {
        let height = tree
            .root
            .map_or(0, |root| usize::from(tree.node(root).links.height));
        // A path visit rewrites one node and can perform up to two rotations
        // (two edits each). Two-child removal visits the successor path.
        Ok(Self {
            tree,
            fresh,
            edits: reserve(6 * height + 8)?,
        })
    }

    fn links(&self, slot: usize) -> Links {
        self.edits
            .iter()
            .rev()
            .find_map(|&(edited, links)| (edited == slot).then_some(links))
            .unwrap_or_else(|| self.tree.node(slot).links)
    }

    fn span(&self, slot: usize) -> &Interval<V> {
        if let Some((fresh, span)) = self.fresh
            && fresh == slot
        {
            return span;
        }
        &self.tree.node(slot).span
    }

    fn compare(&self, a: usize, b: usize) -> Ordering {
        self.span(a).lo().cmp(self.span(b).lo()).then_with(|| {
            let id = |slot| {
                if self.fresh.is_some_and(|(fresh, _)| fresh == slot) {
                    self.tree.next.expect("fresh records have a checked ID")
                } else {
                    self.tree.node(slot).id
                }
            };
            id(a).cmp(&id(b))
        })
    }

    fn height(&self, root: Option<usize>) -> u8 {
        root.map_or(0, |slot| self.links(slot).height)
    }

    fn rewrite(&mut self, slot: usize, left: Option<usize>, right: Option<usize>) {
        let mut max_hi = slot;
        for child in [left, right].into_iter().flatten() {
            let candidate = self.links(child).max_hi;
            if self.span(candidate).hi() > self.span(max_hi).hi() {
                max_hi = candidate;
            }
        }
        let height = 1 + self.height(left).max(self.height(right));
        debug_assert!(self.edits.len() < self.edits.capacity());
        self.edits.push((
            slot,
            Links {
                left,
                right,
                max_hi,
                height,
            },
        ));
    }

    fn rotate_left(&mut self, root: usize, right: usize) -> usize {
        let old = self.links(root);
        let pivot = self.links(right);
        self.rewrite(root, old.left, pivot.left);
        self.rewrite(right, Some(root), pivot.right);
        right
    }

    fn rotate_right(&mut self, root: usize, left: usize) -> usize {
        let old = self.links(root);
        let pivot = self.links(left);
        self.rewrite(root, pivot.right, old.right);
        self.rewrite(left, pivot.left, Some(root));
        left
    }

    fn balance(&mut self, root: usize, mut left: Option<usize>, mut right: Option<usize>) -> usize {
        let lh = self.height(left);
        let rh = self.height(right);
        if lh > rh + 1 {
            let child = left.expect("left subtree is taller");
            let child_links = self.links(child);
            if self.height(child_links.right) > self.height(child_links.left) {
                left = Some(
                    self.rotate_left(child, child_links.right.expect("inner subtree is taller")),
                );
            }
            self.rewrite(root, left, right);
            return self.rotate_right(root, left.expect("left subtree exists"));
        }
        if rh > lh + 1 {
            let child = right.expect("right subtree is taller");
            let child_links = self.links(child);
            if self.height(child_links.left) > self.height(child_links.right) {
                right = Some(
                    self.rotate_right(child, child_links.left.expect("inner subtree is taller")),
                );
            }
            self.rewrite(root, left, right);
            return self.rotate_left(root, right.expect("right subtree exists"));
        }
        self.rewrite(root, left, right);
        root
    }

    fn insert(&mut self, root: Option<usize>, slot: usize) -> usize {
        let Some(root) = root else {
            self.rewrite(slot, None, None);
            return slot;
        };
        let old = self.links(root);
        if self.compare(slot, root).is_lt() {
            let left = self.insert(old.left, slot);
            self.balance(root, Some(left), old.right)
        } else {
            let right = self.insert(old.right, slot);
            self.balance(root, old.left, Some(right))
        }
    }

    fn remove(&mut self, root: usize, slot: usize) -> Option<usize> {
        let old = self.links(root);
        match self.compare(slot, root) {
            Ordering::Less => {
                let left = self.remove(old.left.expect("entry present in left branch"), slot);
                Some(self.balance(root, left, old.right))
            }
            Ordering::Greater => {
                let right = self.remove(old.right.expect("entry present in right branch"), slot);
                Some(self.balance(root, old.left, right))
            }
            Ordering::Equal => match (old.left, old.right) {
                (Some(left), Some(right)) => {
                    let (replacement, right) = self.detach_min(right);
                    Some(self.balance(replacement, Some(left), right))
                }
                (left, right) => left.or(right),
            },
        }
    }

    fn detach_min(&mut self, root: usize) -> (usize, Option<usize>) {
        let old = self.links(root);
        if let Some(left) = old.left {
            let (minimum, left) = self.detach_min(left);
            (minimum, Some(self.balance(root, left, old.right)))
        } else {
            (root, old.right)
        }
    }
}

struct ThawPlan<V, T> {
    slots: Vec<Slot<V, T>>,
    live: Vec<(EntryId, usize)>,
    links: Vec<Links>,
    root: Option<usize>,
}

impl<V: IntervalKey, T> ThawPlan<V, T> {
    fn build(spans: &[Interval<V>]) -> Result<Self, TreeError> {
        let count = spans.len();
        let mut order = reserve(count)?;
        order.extend(0..count);
        // Input is already in ID order, which supplies the secondary key.
        order.sort_unstable_by(|&a, &b| spans[a].lo().cmp(spans[b].lo()).then(a.cmp(&b)));
        let mut links = reserve(count)?;
        links.extend((0..count).map(Links::leaf));
        let root = Self::balanced(spans, &order, &mut links);
        Ok(Self {
            slots: reserve(count)?,
            live: reserve(count)?,
            links,
            root,
        })
    }

    fn balanced(spans: &[Interval<V>], order: &[usize], links: &mut [Links]) -> Option<usize> {
        let (left, rest) = order.split_at(order.len() / 2);
        let (&root, right) = rest.split_first()?;
        let left = Self::balanced(spans, left, links);
        let right = Self::balanced(spans, right, links);
        let mut max_hi = root;
        let mut height = 0;
        for child in [left, right].into_iter().flatten() {
            height = height.max(links[child].height);
            let candidate = links[child].max_hi;
            if spans[candidate].hi() > spans[max_hi].hi() {
                max_hi = candidate;
            }
        }
        links[root] = Links {
            left,
            right,
            max_hi,
            height: height + 1,
        };
        Some(root)
    }
}
