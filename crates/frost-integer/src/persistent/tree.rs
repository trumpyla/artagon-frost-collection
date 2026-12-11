//! Persistent structural-sharing B+ tree directory over `Shared<Container>`.
//!
//! Every node is immutable once wrapped in [`crate::shared::Shared`]. Point
//! insertions and removals copy only the `O(log_B C)` root-to-leaf path (plus
//! at most one adjacent sibling during rebalance) and leave every untouched
//! subtree and chunk container shared across historical snapshots.
//!
//! Bulk binary operations reuse pointer-identical and prefix-disjoint subtrees
//! in `O(1)` per subtree via `split_node` and `join_disjoint`, preserving all
//! B+ tree invariants after every derivation.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::layout::LOW_BITS;
use crate::shared::Shared;

use super::container::{BinaryChunk, Container, ContainerCursor, Operation, RemoveContainer};
use super::limits::{PersistentIntSetError, PersistentIntSetLimits, PersistentIntSetStats};

/// Maximum entries per leaf or children per internal node.
pub(crate) const MAX_KEYS: usize = 32;

/// Minimum entries per non-root leaf or children per non-root internal node.
pub(crate) const MIN_KEYS: usize = MAX_KEYS / 2;

/// Mathematical upper bound on tree height for 48-bit prefixes (`16^15 = 2^60 > 2^48`).
const MAX_TREE_HEIGHT: usize = 16;

/// Immutable snapshot root holding the optional directory tree and cached
/// root-level metadata.
#[derive(Debug)]
pub(crate) struct Root {
    pub(crate) tree: Option<Shared<Node>>,
    pub(crate) cardinality: u64,
    pub(crate) chunk_count: u64,
    pub(crate) payload_bytes: u128,
    pub(crate) bounds: Option<(u64, u64)>,
}

impl Root {
    /// Empty root with zero members, zero chunks, and zero payload bytes.
    pub(crate) fn empty() -> Self {
        Self {
            tree: None,
            cardinality: 0,
            chunk_count: 0,
            payload_bytes: 0,
            bounds: None,
        }
    }

    /// Validate `tree` metadata against `u64` cardinality and `limits`,
    /// returning a new immutable `Root` only after every check succeeds.
    pub(crate) fn from_tree_checked(
        tree: Option<Shared<Node>>,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        match tree {
            None => {
                limits.check(0, 0)?;
                Ok(Self::empty())
            }
            Some(node) => {
                let cardinality = u64::try_from(node.cardinality())
                    .map_err(|_| PersistentIntSetError::CardinalityOverflow)?;
                let chunk_count = node.chunk_count();
                let payload_bytes = node.payload_bytes();
                limits.check(chunk_count, payload_bytes)?;
                let bounds = Some(node.bounds());
                Ok(Self {
                    tree: Some(node),
                    cardinality,
                    chunk_count,
                    payload_bytes,
                    bounds,
                })
            }
        }
    }

    /// Height of the directory tree (`0` when empty).
    #[inline]
    pub(crate) fn tree_height(&self) -> u32 {
        self.tree.as_ref().map_or(0, |node| node.height())
    }

    /// Snapshot statistics derived in `O(1)` from root metadata.
    #[inline]
    pub(crate) fn stats(&self) -> PersistentIntSetStats {
        PersistentIntSetStats {
            cardinality: self.cardinality,
            chunk_count: self.chunk_count,
            payload_bytes: self.payload_bytes,
            tree_height: self.tree_height(),
        }
    }
}

/// Persistent B+ tree directory node.
#[derive(Debug)]
pub(crate) enum Node {
    Leaf(LeafNode),
    Internal(InternalNode),
}

/// Leaf directory node storing `1..=MAX_KEYS` ascending prefixes and shared containers.
#[derive(Clone, Debug)]
pub(crate) struct LeafNode {
    pub(crate) prefixes: Box<[u64]>,
    pub(crate) chunks: Box<[Shared<Container>]>,
    cardinality: u128,
    payload_bytes: u128,
    bounds: (u64, u64),
}

/// Internal directory node storing `2..=MAX_KEYS` same-height child subtrees.
#[derive(Clone, Debug)]
pub(crate) struct InternalNode {
    pub(crate) min_prefixes: Box<[u64]>,
    pub(crate) max_prefixes: Box<[u64]>,
    pub(crate) children: Box<[Shared<Node>]>,
    height: u32,
    chunk_count: u64,
    cardinality: u128,
    payload_bytes: u128,
    bounds: (u64, u64),
}

impl LeafNode {
    fn new(prefixes: Box<[u64]>, chunks: Box<[Shared<Container>]>) -> Self {
        debug_assert!(!prefixes.is_empty() && prefixes.len() == chunks.len());
        debug_assert!(prefixes.len() <= MAX_KEYS);
        let mut cardinality = 0_u128;
        let mut payload_bytes = 0_u128;
        for chunk in &chunks {
            cardinality += u128::from(chunk.cardinality());
            payload_bytes += u128::from(chunk.payload_bytes());
        }
        let min_word = (prefixes[0] << LOW_BITS) | u64::from(chunks[0].min());
        let last = prefixes.len() - 1;
        let max_word = (prefixes[last] << LOW_BITS) | u64::from(chunks[last].max());
        Self {
            prefixes,
            chunks,
            cardinality,
            payload_bytes,
            bounds: (min_word, max_word),
        }
    }

    fn from_slices(prefixes: &[u64], chunks: &[Shared<Container>]) -> Shared<Node> {
        Shared::new(Node::Leaf(Self::new(
            Box::from(prefixes),
            chunks.to_vec().into_boxed_slice(),
        )))
    }

    fn from_pairs(pairs: &[(u64, Shared<Container>)]) -> Shared<Node> {
        let mut prefixes = Vec::with_capacity(pairs.len());
        let mut chunks = Vec::with_capacity(pairs.len());
        for (prefix, chunk) in pairs {
            prefixes.push(*prefix);
            chunks.push(Shared::clone(chunk));
        }
        Shared::new(Node::Leaf(Self::new(
            prefixes.into_boxed_slice(),
            chunks.into_boxed_slice(),
        )))
    }

    #[inline]
    fn min_prefix(&self) -> u64 {
        self.prefixes[0]
    }

    #[inline]
    fn max_prefix(&self) -> u64 {
        self.prefixes[self.prefixes.len() - 1]
    }
}

impl InternalNode {
    fn from_children(children: Vec<Shared<Node>>) -> Shared<Node> {
        debug_assert!(children.len() >= 2 && children.len() <= MAX_KEYS);
        let child_height = children[0].height();
        let mut min_prefixes = Vec::with_capacity(children.len());
        let mut max_prefixes = Vec::with_capacity(children.len());
        let mut chunk_count = 0_u64;
        let mut cardinality = 0_u128;
        let mut payload_bytes = 0_u128;
        for child in &children {
            debug_assert_eq!(child.height(), child_height);
            min_prefixes.push(child.min_prefix());
            max_prefixes.push(child.max_prefix());
            chunk_count += child.chunk_count();
            cardinality += child.cardinality();
            payload_bytes += child.payload_bytes();
        }
        let bounds = (
            children[0].bounds().0,
            children[children.len() - 1].bounds().1,
        );
        Shared::new(Node::Internal(Self {
            min_prefixes: min_prefixes.into_boxed_slice(),
            max_prefixes: max_prefixes.into_boxed_slice(),
            children: children.into_boxed_slice(),
            height: child_height + 1,
            chunk_count,
            cardinality,
            payload_bytes,
            bounds,
        }))
    }

    #[inline]
    fn min_prefix(&self) -> u64 {
        self.min_prefixes[0]
    }

    #[inline]
    fn max_prefix(&self) -> u64 {
        self.max_prefixes[self.max_prefixes.len() - 1]
    }
}

impl Node {
    #[inline]
    pub(crate) fn height(&self) -> u32 {
        match self {
            Self::Leaf(_) => 1,
            Self::Internal(inner) => inner.height,
        }
    }

    #[inline]
    pub(crate) fn entry_count(&self) -> usize {
        match self {
            Self::Leaf(leaf) => leaf.prefixes.len(),
            Self::Internal(inner) => inner.children.len(),
        }
    }

    #[inline]
    pub(crate) fn chunk_count(&self) -> u64 {
        match self {
            Self::Leaf(leaf) => leaf.prefixes.len() as u64,
            Self::Internal(inner) => inner.chunk_count,
        }
    }

    #[inline]
    pub(crate) fn cardinality(&self) -> u128 {
        match self {
            Self::Leaf(leaf) => leaf.cardinality,
            Self::Internal(inner) => inner.cardinality,
        }
    }

    #[inline]
    pub(crate) fn payload_bytes(&self) -> u128 {
        match self {
            Self::Leaf(leaf) => leaf.payload_bytes,
            Self::Internal(inner) => inner.payload_bytes,
        }
    }

    #[inline]
    pub(crate) fn bounds(&self) -> (u64, u64) {
        match self {
            Self::Leaf(leaf) => leaf.bounds,
            Self::Internal(inner) => inner.bounds,
        }
    }

    #[inline]
    pub(crate) fn min_prefix(&self) -> u64 {
        match self {
            Self::Leaf(leaf) => leaf.min_prefix(),
            Self::Internal(inner) => inner.min_prefix(),
        }
    }

    #[inline]
    pub(crate) fn max_prefix(&self) -> u64 {
        match self {
            Self::Leaf(leaf) => leaf.max_prefix(),
            Self::Internal(inner) => inner.max_prefix(),
        }
    }
}

/// Iterative `O(log C)` membership lookup on an encoded `u64` word.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn contains_word(tree: Option<&Shared<Node>>, word: u64) -> bool {
    let Some(mut node) = tree.map(Shared::as_ref) else {
        return false;
    };
    let prefix = word >> LOW_BITS;
    let low = word as u16;
    loop {
        match node {
            Node::Internal(inner) => {
                let idx = inner.max_prefixes.partition_point(|&m| m < prefix);
                if idx == inner.children.len() || prefix < inner.min_prefixes[idx] {
                    return false;
                }
                node = &inner.children[idx];
            }
            Node::Leaf(leaf) => {
                return leaf
                    .prefixes
                    .binary_search(&prefix)
                    .is_ok_and(|idx| leaf.chunks[idx].contains(low));
            }
        }
    }
}

/// Bottom-up `O(C)` packed B+ tree builder from strictly ascending `(prefix, container)` pairs.
pub(crate) fn from_sorted_chunks(chunks: &[(u64, Shared<Container>)]) -> Option<Shared<Node>> {
    if chunks.is_empty() {
        return None;
    }
    let mut level: Vec<Shared<Node>> = partition_ranges(chunks.len())
        .into_iter()
        .map(|(start, end)| LeafNode::from_pairs(&chunks[start..end]))
        .collect();
    while level.len() > 1 {
        let ranges = partition_ranges(level.len());
        let mut next = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            next.push(InternalNode::from_children(level[start..end].to_vec()));
        }
        level = next;
    }
    level.pop()
}

/// Split `total > 0` items into contiguous `(start, end)` ranges each of length
/// in `[MIN_KEYS, MAX_KEYS]` (or a single range of length `total` when `total <= MAX_KEYS`).
fn partition_ranges(total: usize) -> Vec<(usize, usize)> {
    debug_assert!(total > 0);
    if total <= MAX_KEYS {
        return alloc::vec![(0, total)];
    }
    let group_count = total.div_ceil(MAX_KEYS);
    let mut ranges = Vec::with_capacity(group_count);
    let mut start = 0;
    let mut remaining = total;
    let mut groups_left = group_count;
    while groups_left > 0 {
        let len = if remaining <= MAX_KEYS {
            remaining
        } else if groups_left == 2 && remaining - MAX_KEYS < MIN_KEYS {
            remaining / 2
        } else {
            MAX_KEYS
        };
        ranges.push((start, start + len));
        start += len;
        remaining -= len;
        groups_left -= 1;
    }
    ranges
}

/// Outcome of a persistent point insertion at the tree root.
pub(crate) enum TreeInsert {
    /// Word was already present; caller can share the existing root.
    Unchanged,
    /// Word was inserted into a newly path-copied tree.
    Updated(Shared<Node>),
}

enum NodeInsert {
    Unchanged,
    Replaced(Shared<Node>),
    Split(Shared<Node>, Shared<Node>),
}

/// Persistent copy-on-write point insertion of one encoded `u64` word,
/// checking monotonic decoded order against adjacent existing words in the same
/// pass before copying any path nodes.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn insert_word_checked<F>(
    tree: Option<&Shared<Node>>,
    word: u64,
    check_neighbors: F,
) -> Result<TreeInsert, PersistentIntSetError>
where
    F: FnOnce(Option<u64>, Option<u64>) -> Result<(), PersistentIntSetError>,
{
    let prefix = word >> LOW_BITS;
    let low = word as u16;
    let Some(root) = tree else {
        check_neighbors(None, None)?;
        let leaf = LeafNode::from_slices(&[prefix], &[Shared::new(Container::singleton(low))]);
        return Ok(TreeInsert::Updated(leaf));
    };
    let (mut pred, mut succ) = (None, None);
    match insert_node_checked(
        root,
        prefix,
        low,
        &mut pred,
        &mut succ,
        Some(check_neighbors),
    )? {
        NodeInsert::Unchanged => Ok(TreeInsert::Unchanged),
        NodeInsert::Replaced(node) => Ok(TreeInsert::Updated(node)),
        NodeInsert::Split(left, right) => Ok(TreeInsert::Updated(InternalNode::from_children(
            alloc::vec![left, right],
        ))),
    }
}

fn insert_node_checked<F>(
    node: &Shared<Node>,
    prefix: u64,
    low: u16,
    pred: &mut Option<u64>,
    succ: &mut Option<u64>,
    check_neighbors: Option<F>,
) -> Result<NodeInsert, PersistentIntSetError>
where
    F: FnOnce(Option<u64>, Option<u64>) -> Result<(), PersistentIntSetError>,
{
    match node.as_ref() {
        Node::Leaf(leaf) => insert_leaf_checked(leaf, prefix, low, *pred, *succ, check_neighbors),
        Node::Internal(inner) => {
            let idx = inner
                .min_prefixes
                .partition_point(|&m| m <= prefix)
                .saturating_sub(1);
            if idx > 0 {
                *pred = Some(inner.children[idx - 1].bounds().1);
            }
            if idx + 1 < inner.children.len() {
                *succ = Some(inner.children[idx + 1].bounds().0);
            }
            match insert_node_checked(
                &inner.children[idx],
                prefix,
                low,
                pred,
                succ,
                check_neighbors,
            )? {
                NodeInsert::Unchanged => Ok(NodeInsert::Unchanged),
                NodeInsert::Replaced(new_child) => {
                    let mut children = inner.children.to_vec();
                    children[idx] = new_child;
                    Ok(NodeInsert::Replaced(InternalNode::from_children(children)))
                }
                NodeInsert::Split(left_child, right_child) => {
                    let mut children = Vec::with_capacity(inner.children.len() + 1);
                    children.extend_from_slice(&inner.children[..idx]);
                    children.push(left_child);
                    children.push(right_child);
                    children.extend_from_slice(&inner.children[idx + 1..]);
                    if children.len() <= MAX_KEYS {
                        Ok(NodeInsert::Replaced(InternalNode::from_children(children)))
                    } else {
                        let mid = children.len() / 2;
                        let right = children.split_off(mid);
                        Ok(NodeInsert::Split(
                            InternalNode::from_children(children),
                            InternalNode::from_children(right),
                        ))
                    }
                }
            }
        }
    }
}

fn insert_leaf_checked<F>(
    leaf: &LeafNode,
    prefix: u64,
    low: u16,
    outer_pred: Option<u64>,
    outer_succ: Option<u64>,
    check_neighbors: Option<F>,
) -> Result<NodeInsert, PersistentIntSetError>
where
    F: FnOnce(Option<u64>, Option<u64>) -> Result<(), PersistentIntSetError>,
{
    match leaf.prefixes.binary_search(&prefix) {
        Ok(idx) => {
            if leaf.chunks[idx].contains(low) {
                return Ok(NodeInsert::Unchanged);
            }
            if let Some(check) = check_neighbors {
                let pred = max_low_below(&leaf.chunks[idx], low)
                    .map(|l| (prefix << LOW_BITS) | u64::from(l))
                    .or_else(|| {
                        if idx > 0 {
                            Some(
                                (leaf.prefixes[idx - 1] << LOW_BITS)
                                    | u64::from(leaf.chunks[idx - 1].max()),
                            )
                        } else {
                            outer_pred
                        }
                    });
                let succ = min_low_above(&leaf.chunks[idx], low)
                    .map(|l| (prefix << LOW_BITS) | u64::from(l))
                    .or_else(|| {
                        if idx + 1 < leaf.prefixes.len() {
                            Some(
                                (leaf.prefixes[idx + 1] << LOW_BITS)
                                    | u64::from(leaf.chunks[idx + 1].min()),
                            )
                        } else {
                            outer_succ
                        }
                    });
                check(pred, succ)?;
            }
            let updated = leaf.chunks[idx]
                .with_inserted(low)
                .expect("checked absent above");
            let mut chunks = leaf.chunks.to_vec();
            chunks[idx] = Shared::new(updated);
            Ok(NodeInsert::Replaced(Shared::new(Node::Leaf(
                LeafNode::new(leaf.prefixes.clone(), chunks.into_boxed_slice()),
            ))))
        }
        Err(idx) => {
            if let Some(check) = check_neighbors {
                let pred = if idx > 0 {
                    Some(
                        (leaf.prefixes[idx - 1] << LOW_BITS)
                            | u64::from(leaf.chunks[idx - 1].max()),
                    )
                } else {
                    outer_pred
                };
                let succ = if idx < leaf.prefixes.len() {
                    Some((leaf.prefixes[idx] << LOW_BITS) | u64::from(leaf.chunks[idx].min()))
                } else {
                    outer_succ
                };
                check(pred, succ)?;
            }
            let mut prefixes = Vec::with_capacity(leaf.prefixes.len() + 1);
            prefixes.extend_from_slice(&leaf.prefixes[..idx]);
            prefixes.push(prefix);
            prefixes.extend_from_slice(&leaf.prefixes[idx..]);

            let mut chunks = Vec::with_capacity(leaf.chunks.len() + 1);
            chunks.extend_from_slice(&leaf.chunks[..idx]);
            chunks.push(Shared::new(Container::singleton(low)));
            chunks.extend_from_slice(&leaf.chunks[idx..]);

            if prefixes.len() <= MAX_KEYS {
                Ok(NodeInsert::Replaced(Shared::new(Node::Leaf(
                    LeafNode::new(prefixes.into_boxed_slice(), chunks.into_boxed_slice()),
                ))))
            } else {
                let mid = prefixes.len() / 2;
                let left = LeafNode::from_slices(&prefixes[..mid], &chunks[..mid]);
                let right = LeafNode::from_slices(&prefixes[mid..], &chunks[mid..]);
                Ok(NodeInsert::Split(left, right))
            }
        }
    }
}

/// Outcome of a persistent point removal at the tree root.
pub(crate) enum TreeRemove {
    /// Word was absent; caller can share the existing root.
    Unchanged,
    /// Word was removed, leaving an empty or newly path-copied tree.
    Updated(Option<Shared<Node>>),
}

enum NodeRemove {
    Unchanged,
    Emptied,
    Updated(Shared<Node>),
}

/// Persistent copy-on-write point removal of one encoded `u64` word.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn remove_word(tree: Option<&Shared<Node>>, word: u64) -> TreeRemove {
    let Some(root) = tree else {
        return TreeRemove::Unchanged;
    };
    let prefix = word >> LOW_BITS;
    let low = word as u16;
    match remove_node(root, prefix, low) {
        NodeRemove::Unchanged => TreeRemove::Unchanged,
        NodeRemove::Emptied => TreeRemove::Updated(None),
        NodeRemove::Updated(node) => {
            if let Node::Internal(inner) = node.as_ref()
                && inner.children.len() == 1
            {
                return TreeRemove::Updated(Some(Shared::clone(&inner.children[0])));
            }
            TreeRemove::Updated(Some(node))
        }
    }
}

fn remove_node(node: &Shared<Node>, prefix: u64, low: u16) -> NodeRemove {
    match node.as_ref() {
        Node::Leaf(leaf) => remove_leaf(leaf, prefix, low),
        Node::Internal(inner) => {
            let idx = inner.max_prefixes.partition_point(|&m| m < prefix);
            if idx == inner.children.len() || prefix < inner.min_prefixes[idx] {
                return NodeRemove::Unchanged;
            }
            match remove_node(&inner.children[idx], prefix, low) {
                NodeRemove::Unchanged => NodeRemove::Unchanged,
                NodeRemove::Emptied => {
                    unreachable!("non-root nodes keep >= MIN_KEYS >= 2 entries before removal")
                }
                NodeRemove::Updated(child) => {
                    let mut children = inner.children.to_vec();
                    children[idx] = child;
                    if children[idx].entry_count() < MIN_KEYS {
                        rebalance_child(&mut children, idx);
                    }
                    if children.len() == 1 {
                        NodeRemove::Updated(children.pop().expect("single child"))
                    } else {
                        NodeRemove::Updated(InternalNode::from_children(children))
                    }
                }
            }
        }
    }
}

fn remove_leaf(leaf: &LeafNode, prefix: u64, low: u16) -> NodeRemove {
    let Ok(idx) = leaf.prefixes.binary_search(&prefix) else {
        return NodeRemove::Unchanged;
    };
    match leaf.chunks[idx].with_removed(low) {
        RemoveContainer::Unchanged => NodeRemove::Unchanged,
        RemoveContainer::Updated(updated) => {
            let mut chunks = leaf.chunks.to_vec();
            chunks[idx] = Shared::new(updated);
            NodeRemove::Updated(Shared::new(Node::Leaf(LeafNode::new(
                leaf.prefixes.clone(),
                chunks.into_boxed_slice(),
            ))))
        }
        RemoveContainer::Emptied => {
            if leaf.prefixes.len() == 1 {
                return NodeRemove::Emptied;
            }
            let mut prefixes = Vec::with_capacity(leaf.prefixes.len() - 1);
            prefixes.extend_from_slice(&leaf.prefixes[..idx]);
            prefixes.extend_from_slice(&leaf.prefixes[idx + 1..]);

            let mut chunks = Vec::with_capacity(leaf.chunks.len() - 1);
            chunks.extend_from_slice(&leaf.chunks[..idx]);
            chunks.extend_from_slice(&leaf.chunks[idx + 1..]);

            NodeRemove::Updated(Shared::new(Node::Leaf(LeafNode::new(
                prefixes.into_boxed_slice(),
                chunks.into_boxed_slice(),
            ))))
        }
    }
}

/// Rebalance an underfull child (`entry_count == MIN_KEYS - 1`) inside `children`
/// (`children.len() >= 2`) by borrowing from an adjacent sibling or merging.
fn rebalance_child(children: &mut Vec<Shared<Node>>, idx: usize) {
    if idx > 0 && children[idx - 1].entry_count() > MIN_KEYS {
        let (new_left, new_cur) = borrow_from_left(&children[idx - 1], &children[idx]);
        children[idx - 1] = new_left;
        children[idx] = new_cur;
    } else if idx + 1 < children.len() && children[idx + 1].entry_count() > MIN_KEYS {
        let (new_cur, new_right) = borrow_from_right(&children[idx], &children[idx + 1]);
        children[idx] = new_cur;
        children[idx + 1] = new_right;
    } else if idx > 0 {
        let merged = merge_siblings(&children[idx - 1], &children[idx]);
        children[idx - 1] = merged;
        children.remove(idx);
    } else {
        let merged = merge_siblings(&children[0], &children[1]);
        children[0] = merged;
        children.remove(1);
    }
}

fn borrow_from_left(left: &Shared<Node>, right: &Shared<Node>) -> (Shared<Node>, Shared<Node>) {
    match (left.as_ref(), right.as_ref()) {
        (Node::Leaf(l), Node::Leaf(r)) => {
            let cut = l.prefixes.len() - 1;
            let new_l = LeafNode::from_slices(&l.prefixes[..cut], &l.chunks[..cut]);
            let mut r_prefixes = Vec::with_capacity(r.prefixes.len() + 1);
            r_prefixes.push(l.prefixes[cut]);
            r_prefixes.extend_from_slice(&r.prefixes);
            let mut r_chunks = Vec::with_capacity(r.chunks.len() + 1);
            r_chunks.push(Shared::clone(&l.chunks[cut]));
            r_chunks.extend_from_slice(&r.chunks);
            let new_r = LeafNode::from_slices(&r_prefixes, &r_chunks);
            (new_l, new_r)
        }
        (Node::Internal(l), Node::Internal(r)) => {
            let cut = l.children.len() - 1;
            let new_l = InternalNode::from_children(l.children[..cut].to_vec());
            let mut r_children = Vec::with_capacity(r.children.len() + 1);
            r_children.push(Shared::clone(&l.children[cut]));
            r_children.extend_from_slice(&r.children);
            let new_r = InternalNode::from_children(r_children);
            (new_l, new_r)
        }
        _ => unreachable!("siblings share the same tree height"),
    }
}

fn borrow_from_right(left: &Shared<Node>, right: &Shared<Node>) -> (Shared<Node>, Shared<Node>) {
    match (left.as_ref(), right.as_ref()) {
        (Node::Leaf(l), Node::Leaf(r)) => {
            let mut l_prefixes = Vec::with_capacity(l.prefixes.len() + 1);
            l_prefixes.extend_from_slice(&l.prefixes);
            l_prefixes.push(r.prefixes[0]);
            let mut l_chunks = Vec::with_capacity(l.chunks.len() + 1);
            l_chunks.extend_from_slice(&l.chunks);
            l_chunks.push(Shared::clone(&r.chunks[0]));
            let new_l = LeafNode::from_slices(&l_prefixes, &l_chunks);
            let new_r = LeafNode::from_slices(&r.prefixes[1..], &r.chunks[1..]);
            (new_l, new_r)
        }
        (Node::Internal(l), Node::Internal(r)) => {
            let mut l_children = Vec::with_capacity(l.children.len() + 1);
            l_children.extend_from_slice(&l.children);
            l_children.push(Shared::clone(&r.children[0]));
            let new_l = InternalNode::from_children(l_children);
            let new_r = InternalNode::from_children(r.children[1..].to_vec());
            (new_l, new_r)
        }
        _ => unreachable!("siblings share the same tree height"),
    }
}

fn merge_siblings(left: &Shared<Node>, right: &Shared<Node>) -> Shared<Node> {
    match (left.as_ref(), right.as_ref()) {
        (Node::Leaf(l), Node::Leaf(r)) => {
            let mut prefixes = Vec::with_capacity(l.prefixes.len() + r.prefixes.len());
            prefixes.extend_from_slice(&l.prefixes);
            prefixes.extend_from_slice(&r.prefixes);
            let mut chunks = Vec::with_capacity(l.chunks.len() + r.chunks.len());
            chunks.extend_from_slice(&l.chunks);
            chunks.extend_from_slice(&r.chunks);
            LeafNode::from_slices(&prefixes, &chunks)
        }
        (Node::Internal(l), Node::Internal(r)) => {
            let mut children = Vec::with_capacity(l.children.len() + r.children.len());
            children.extend_from_slice(&l.children);
            children.extend_from_slice(&r.children);
            InternalNode::from_children(children)
        }
        _ => unreachable!("siblings share the same tree height"),
    }
}

/// Redistribute two same-height nodes whose combined entries exceed `MAX_KEYS`
/// into two balanced nodes each having `>= MIN_KEYS` and `<= MAX_KEYS` entries.
fn balance_same_height_pair(
    left: &Shared<Node>,
    right: &Shared<Node>,
) -> (Shared<Node>, Shared<Node>) {
    if left.entry_count() >= MIN_KEYS && right.entry_count() >= MIN_KEYS {
        return (Shared::clone(left), Shared::clone(right));
    }
    match (left.as_ref(), right.as_ref()) {
        (Node::Leaf(l), Node::Leaf(r)) => {
            let mut prefixes = Vec::with_capacity(l.prefixes.len() + r.prefixes.len());
            prefixes.extend_from_slice(&l.prefixes);
            prefixes.extend_from_slice(&r.prefixes);
            let mut chunks = Vec::with_capacity(l.chunks.len() + r.chunks.len());
            chunks.extend_from_slice(&l.chunks);
            chunks.extend_from_slice(&r.chunks);
            let mid = prefixes.len() / 2;
            (
                LeafNode::from_slices(&prefixes[..mid], &chunks[..mid]),
                LeafNode::from_slices(&prefixes[mid..], &chunks[mid..]),
            )
        }
        (Node::Internal(l), Node::Internal(r)) => {
            let mut children = Vec::with_capacity(l.children.len() + r.children.len());
            children.extend_from_slice(&l.children);
            children.extend_from_slice(&r.children);
            let mid = children.len() / 2;
            let right_children = children.split_off(mid);
            (
                InternalNode::from_children(children),
                InternalNode::from_children(right_children),
            )
        }
        _ => unreachable!("balanced pair has equal height"),
    }
}

/// Join two strictly disjoint valid B+ trees (`left.max_prefix() < right.min_prefix()`)
/// in `O(|h_l - h_r| * B)` while reusing untouched subtrees.
pub(crate) fn join_disjoint(left: Shared<Node>, right: Shared<Node>) -> Shared<Node> {
    debug_assert!(left.max_prefix() < right.min_prefix());
    match left.height().cmp(&right.height()) {
        Ordering::Equal => {
            if left.entry_count() + right.entry_count() <= MAX_KEYS {
                merge_siblings(&left, &right)
            } else {
                let (l, r) = balance_same_height_pair(&left, &right);
                InternalNode::from_children(alloc::vec![l, r])
            }
        }
        Ordering::Greater => {
            let Node::Internal(inner) = left.as_ref() else {
                unreachable!("taller tree is internal");
            };
            let last_idx = inner.children.len() - 1;
            let joined = join_disjoint(Shared::clone(&inner.children[last_idx]), right);
            if joined.height() == inner.height - 1 {
                let mut children = inner.children.to_vec();
                children[last_idx] = joined;
                InternalNode::from_children(children)
            } else {
                let Node::Internal(split_pair) = joined.as_ref() else {
                    unreachable!("height-increased join returns 2-child internal node");
                };
                debug_assert_eq!(split_pair.children.len(), 2);
                let mut children = Vec::with_capacity(inner.children.len() + 1);
                children.extend_from_slice(&inner.children[..last_idx]);
                children.push(Shared::clone(&split_pair.children[0]));
                children.push(Shared::clone(&split_pair.children[1]));
                if children.len() <= MAX_KEYS {
                    InternalNode::from_children(children)
                } else {
                    let mid = children.len() / 2;
                    let right_children = children.split_off(mid);
                    InternalNode::from_children(alloc::vec![
                        InternalNode::from_children(children),
                        InternalNode::from_children(right_children),
                    ])
                }
            }
        }
        Ordering::Less => {
            let Node::Internal(inner) = right.as_ref() else {
                unreachable!("taller tree is internal");
            };
            let joined = join_disjoint(left, Shared::clone(&inner.children[0]));
            if joined.height() == inner.height - 1 {
                let mut children = inner.children.to_vec();
                children[0] = joined;
                InternalNode::from_children(children)
            } else {
                let Node::Internal(split_pair) = joined.as_ref() else {
                    unreachable!("height-increased join returns 2-child internal node");
                };
                debug_assert_eq!(split_pair.children.len(), 2);
                let mut children = Vec::with_capacity(inner.children.len() + 1);
                children.push(Shared::clone(&split_pair.children[0]));
                children.push(Shared::clone(&split_pair.children[1]));
                children.extend_from_slice(&inner.children[1..]);
                if children.len() <= MAX_KEYS {
                    InternalNode::from_children(children)
                } else {
                    let mid = children.len() / 2;
                    let right_children = children.split_off(mid);
                    InternalNode::from_children(alloc::vec![
                        InternalNode::from_children(children),
                        InternalNode::from_children(right_children),
                    ])
                }
            }
        }
    }
}

fn from_children_opt(slice: &[Shared<Node>]) -> Option<Shared<Node>> {
    match slice.len() {
        0 => None,
        1 => Some(Shared::clone(&slice[0])),
        _ => Some(InternalNode::from_children(slice.to_vec())),
    }
}

fn join_opt(left: Option<Shared<Node>>, right: Option<Shared<Node>>) -> Option<Shared<Node>> {
    match (left, right) {
        (None, r) => r,
        (l, None) => l,
        (Some(l), Some(r)) => Some(join_disjoint(l, r)),
    }
}

/// Split `node` into `(prefixes < pivot, prefixes >= pivot)` in `O(log C)`.
fn split_node(node: &Shared<Node>, pivot: u64) -> (Option<Shared<Node>>, Option<Shared<Node>>) {
    if node.max_prefix() < pivot {
        return (Some(Shared::clone(node)), None);
    }
    if node.min_prefix() >= pivot {
        return (None, Some(Shared::clone(node)));
    }
    match node.as_ref() {
        Node::Leaf(leaf) => {
            let idx = leaf.prefixes.partition_point(|&p| p < pivot);
            (
                Some(LeafNode::from_slices(
                    &leaf.prefixes[..idx],
                    &leaf.chunks[..idx],
                )),
                Some(LeafNode::from_slices(
                    &leaf.prefixes[idx..],
                    &leaf.chunks[idx..],
                )),
            )
        }
        Node::Internal(inner) => {
            let idx = inner.max_prefixes.partition_point(|&m| m < pivot);
            if idx < inner.children.len() && inner.min_prefixes[idx] < pivot {
                let (mid_l, mid_r) = split_node(&inner.children[idx], pivot);
                let left = join_opt(from_children_opt(&inner.children[..idx]), mid_l);
                let right = join_opt(mid_r, from_children_opt(&inner.children[idx + 1..]));
                (left, right)
            } else {
                (
                    from_children_opt(&inner.children[..idx]),
                    from_children_opt(&inner.children[idx..]),
                )
            }
        }
    }
}

/// Persistent binary set operation over two non-empty directory trees, reusing
/// pointer-identical and prefix-disjoint subtrees and unchanged containers.
pub(crate) fn binary_trees(
    left: &Shared<Node>,
    right: &Shared<Node>,
    op: Operation,
) -> Option<Shared<Node>> {
    let mut pieces = Vec::new();
    merge_nodes(left, right, op, &mut pieces);
    pieces.into_iter().reduce(join_disjoint)
}

#[allow(clippy::too_many_lines)]
fn merge_nodes(a: &Shared<Node>, b: &Shared<Node>, op: Operation, out: &mut Vec<Shared<Node>>) {
    if Shared::ptr_eq(a, b) {
        if matches!(op, Operation::Union | Operation::Intersection) {
            out.push(Shared::clone(a));
        }
        return;
    }
    if a.max_prefix() < b.min_prefix() {
        if op.keeps_left_only() {
            out.push(Shared::clone(a));
        }
        if op.keeps_right_only() {
            out.push(Shared::clone(b));
        }
        return;
    }
    if b.max_prefix() < a.min_prefix() {
        if op.keeps_right_only() {
            out.push(Shared::clone(b));
        }
        if op.keeps_left_only() {
            out.push(Shared::clone(a));
        }
        return;
    }

    match (a.as_ref(), b.as_ref()) {
        (Node::Leaf(la), Node::Leaf(lb)) => merge_leaves(la, lb, op, out),
        (_, Node::Internal(ib)) if b.height() > a.height() => {
            let lo = ib.max_prefixes.partition_point(|&m| m < a.min_prefix());
            let hi = ib.min_prefixes.partition_point(|&m| m <= a.max_prefix());
            if op.keeps_right_only() {
                out.extend(ib.children[..lo].iter().cloned());
            }
            if lo == hi {
                if op.keeps_left_only() {
                    out.push(Shared::clone(a));
                }
            } else if lo + 1 == hi {
                merge_nodes(a, &ib.children[lo], op, out);
            } else {
                let mut rem_a = Some(Shared::clone(a));
                for k in lo..hi {
                    let piece = if k + 1 < hi {
                        let pivot = ib.min_prefixes[k + 1];
                        match rem_a.take() {
                            Some(node) => {
                                let (p, rest) = split_node(&node, pivot);
                                rem_a = rest;
                                p
                            }
                            None => None,
                        }
                    } else {
                        rem_a.take()
                    };
                    match piece {
                        Some(pa) => merge_nodes(&pa, &ib.children[k], op, out),
                        None if op.keeps_right_only() => out.push(Shared::clone(&ib.children[k])),
                        None => {}
                    }
                }
            }
            if op.keeps_right_only() {
                out.extend(ib.children[hi..].iter().cloned());
            }
        }
        (Node::Internal(ia), _) => {
            let lo = ia.max_prefixes.partition_point(|&m| m < b.min_prefix());
            let hi = ia.min_prefixes.partition_point(|&m| m <= b.max_prefix());
            if op.keeps_left_only() {
                out.extend(ia.children[..lo].iter().cloned());
            }
            if lo == hi {
                if op.keeps_right_only() {
                    out.push(Shared::clone(b));
                }
            } else if lo + 1 == hi {
                merge_nodes(&ia.children[lo], b, op, out);
            } else {
                let mut rem_b = Some(Shared::clone(b));
                for k in lo..hi {
                    let piece = if k + 1 < hi {
                        let pivot = ia.min_prefixes[k + 1];
                        match rem_b.take() {
                            Some(node) => {
                                let (p, rest) = split_node(&node, pivot);
                                rem_b = rest;
                                p
                            }
                            None => None,
                        }
                    } else {
                        rem_b.take()
                    };
                    match piece {
                        Some(pb) => merge_nodes(&ia.children[k], &pb, op, out),
                        None if op.keeps_left_only() => out.push(Shared::clone(&ia.children[k])),
                        None => {}
                    }
                }
            }
            if op.keeps_left_only() {
                out.extend(ia.children[hi..].iter().cloned());
            }
        }
        (Node::Leaf(_), Node::Internal(_)) => {
            unreachable!("internal node always has height > leaf height")
        }
    }
}

fn merge_leaves(la: &LeafNode, lb: &LeafNode, op: Operation, out: &mut Vec<Shared<Node>>) {
    let mut pairs: Vec<(u64, Shared<Container>)> = Vec::with_capacity(match op {
        Operation::Intersection => la.prefixes.len().min(lb.prefixes.len()),
        Operation::Difference => la.prefixes.len(),
        Operation::Union | Operation::SymmetricDifference => la.prefixes.len() + lb.prefixes.len(),
    });
    let (mut i, mut j) = (0, 0);
    while i < la.prefixes.len() && j < lb.prefixes.len() {
        let pa = la.prefixes[i];
        let pb = lb.prefixes[j];
        match pa.cmp(&pb) {
            Ordering::Less => {
                if op.keeps_left_only() {
                    pairs.push((pa, Shared::clone(&la.chunks[i])));
                }
                i += 1;
            }
            Ordering::Greater => {
                if op.keeps_right_only() {
                    pairs.push((pb, Shared::clone(&lb.chunks[j])));
                }
                j += 1;
            }
            Ordering::Equal => {
                if Shared::ptr_eq(&la.chunks[i], &lb.chunks[j]) {
                    if matches!(op, Operation::Union | Operation::Intersection) {
                        pairs.push((pa, Shared::clone(&la.chunks[i])));
                    }
                } else {
                    match la.chunks[i].binary_shared(&lb.chunks[j], op) {
                        BinaryChunk::Empty => {}
                        BinaryChunk::Left => pairs.push((pa, Shared::clone(&la.chunks[i]))),
                        BinaryChunk::Right => pairs.push((pa, Shared::clone(&lb.chunks[j]))),
                        BinaryChunk::Owned(container) => pairs.push((pa, Shared::new(container))),
                    }
                }
                i += 1;
                j += 1;
            }
        }
    }
    if op.keeps_left_only() {
        while i < la.prefixes.len() {
            pairs.push((la.prefixes[i], Shared::clone(&la.chunks[i])));
            i += 1;
        }
    }
    if op.keeps_right_only() {
        while j < lb.prefixes.len() {
            pairs.push((lb.prefixes[j], Shared::clone(&lb.chunks[j])));
            j += 1;
        }
    }
    if !pairs.is_empty() {
        for (start, end) in partition_ranges(pairs.len()) {
            out.push(LeafNode::from_pairs(&pairs[start..end]));
        }
    }
}

/// Zero-allocation stack cursor iterating `(prefix, &Shared<Container>)` in
/// strictly ascending prefix order, with `O(log C)` prefix seeking.
#[derive(Clone, Debug)]
pub(crate) struct TreeChunkIter<'a> {
    root: Option<&'a Node>,
    stack: [Option<(&'a InternalNode, usize)>; MAX_TREE_HEIGHT],
    depth: usize,
    leaf: Option<(&'a LeafNode, usize)>,
}

impl<'a> TreeChunkIter<'a> {
    pub(crate) fn new(root: Option<&'a Shared<Node>>) -> Self {
        let mut iter = Self {
            root: root.map(Shared::as_ref),
            stack: [None; MAX_TREE_HEIGHT],
            depth: 0,
            leaf: None,
        };
        if let Some(node) = iter.root {
            iter.descend_leftmost(node);
        }
        iter
    }

    fn descend_leftmost(&mut self, mut node: &'a Node) {
        loop {
            match node {
                Node::Leaf(leaf) => {
                    self.leaf = Some((leaf, 0));
                    return;
                }
                Node::Internal(inner) => {
                    self.stack[self.depth] = Some((inner, 1));
                    self.depth += 1;
                    node = &inner.children[0];
                }
            }
        }
    }

    /// Peek the current `(prefix, chunk)` without advancing.
    #[inline]
    pub(crate) fn peek(&self) -> Option<(u64, &'a Shared<Container>)> {
        let (leaf, idx) = self.leaf?;
        Some((leaf.prefixes[idx], &leaf.chunks[idx]))
    }

    /// Advance and return the next `(prefix, chunk)`.
    pub(crate) fn next_chunk(&mut self) -> Option<(u64, &'a Shared<Container>)> {
        let (leaf, idx) = self.leaf?;
        let item = (leaf.prefixes[idx], &leaf.chunks[idx]);
        let next_idx = idx + 1;
        if next_idx < leaf.prefixes.len() {
            self.leaf = Some((leaf, next_idx));
        } else {
            self.leaf = None;
            while self.depth > 0 {
                let (inner, child_idx) = self.stack[self.depth - 1].expect("active stack frame");
                if child_idx < inner.children.len() {
                    self.stack[self.depth - 1] = Some((inner, child_idx + 1));
                    self.descend_leftmost(&inner.children[child_idx]);
                    break;
                }
                self.stack[self.depth - 1] = None;
                self.depth -= 1;
            }
        }
        Some(item)
    }

    /// Position the cursor at the first chunk with `prefix >= target`, or exhaust it.
    pub(crate) fn seek_prefix_ge(&mut self, target: u64) {
        let Some((leaf, idx)) = self.leaf else {
            return;
        };
        if leaf.prefixes[idx] >= target {
            return;
        }
        if target <= leaf.prefixes[leaf.prefixes.len() - 1] {
            let offset = leaf.prefixes[idx..].partition_point(|&p| p < target);
            self.leaf = Some((leaf, idx + offset));
            return;
        }
        self.depth = 0;
        self.leaf = None;
        let Some(mut node) = self.root else {
            return;
        };
        loop {
            match node {
                Node::Internal(inner) => {
                    let child_idx = inner.max_prefixes.partition_point(|&m| m < target);
                    if child_idx == inner.children.len() {
                        self.depth = 0;
                        self.leaf = None;
                        return;
                    }
                    self.stack[self.depth] = Some((inner, child_idx + 1));
                    self.depth += 1;
                    node = &inner.children[child_idx];
                }
                Node::Leaf(leaf) => {
                    let pos = leaf.prefixes.partition_point(|&p| p < target);
                    if pos < leaf.prefixes.len() {
                        self.leaf = Some((leaf, pos));
                    } else {
                        self.depth = 0;
                        self.leaf = None;
                    }
                    return;
                }
            }
        }
    }
}

/// Zero-allocation stack iterator yielding every encoded `u64` member in
/// strictly ascending order.
#[derive(Clone, Debug)]
pub(crate) struct TreeWordIter<'a> {
    chunks: TreeChunkIter<'a>,
    current: Option<(u64, &'a Container)>,
    cursor: ContainerCursor,
    remaining: u64,
}

impl<'a> TreeWordIter<'a> {
    pub(crate) fn new(root: &'a Root) -> Self {
        let mut chunks = TreeChunkIter::new(root.tree.as_ref());
        let current = chunks
            .next_chunk()
            .map(|(p, c)| (p << LOW_BITS, c.as_ref()));
        Self {
            chunks,
            current,
            cursor: ContainerCursor::Start,
            remaining: root.cardinality,
        }
    }

    #[inline]
    pub(crate) fn remaining(&self) -> u64 {
        self.remaining
    }

    pub(crate) fn next_word(&mut self) -> Option<u64> {
        loop {
            let (high, container) = self.current?;
            if let Some(low) = self.cursor.next_low(container) {
                self.remaining -= 1;
                return Some(high | u64::from(low));
            }
            self.current = self
                .chunks
                .next_chunk()
                .map(|(p, c)| (p << LOW_BITS, c.as_ref()));
            self.cursor = ContainerCursor::Start;
        }
    }

    pub(crate) fn fold_words<B>(mut self, mut accum: B, mut f: impl FnMut(B, u64) -> B) -> B {
        if let Some((high, container)) = self.current {
            accum = self
                .cursor
                .fold_lows(container, accum, |acc, low| f(acc, high | u64::from(low)));
        }
        while let Some((prefix, container)) = self.chunks.next_chunk() {
            let high = prefix << LOW_BITS;
            accum = ContainerCursor::Start.fold_lows(container.as_ref(), accum, |acc, low| {
                f(acc, high | u64::from(low))
            });
        }
        accum
    }
}

/// Exact cardinality of the intersection of two trees without decoding keys.
pub(crate) fn trees_intersection_len(a: &Root, b: &Root) -> u64 {
    let (Some(ta), Some(tb)) = (&a.tree, &b.tree) else {
        return 0;
    };
    if Shared::ptr_eq(ta, tb) {
        return a.cardinality;
    }
    if ta.max_prefix() < tb.min_prefix() || tb.max_prefix() < ta.min_prefix() {
        return 0;
    }
    let mut ia = TreeChunkIter::new(Some(ta));
    let mut ib = TreeChunkIter::new(Some(tb));
    let mut total = 0_u64;
    while let (Some((pa, ca)), Some((pb, cb))) = (ia.peek(), ib.peek()) {
        match pa.cmp(&pb) {
            Ordering::Less => ia.seek_prefix_ge(pb),
            Ordering::Greater => ib.seek_prefix_ge(pa),
            Ordering::Equal => {
                total += if Shared::ptr_eq(ca, cb) {
                    u64::from(ca.cardinality())
                } else {
                    ca.intersection_len(cb)
                };
                ia.next_chunk();
                ib.next_chunk();
            }
        }
    }
    total
}

/// Whether every member of `a` is contained in `b`.
pub(crate) fn trees_is_subset(a: &Root, b: &Root) -> bool {
    let Some(ta) = &a.tree else {
        return true;
    };
    let Some(tb) = &b.tree else {
        return false;
    };
    if Shared::ptr_eq(ta, tb) {
        return true;
    }
    if a.cardinality > b.cardinality
        || ta.min_prefix() < tb.min_prefix()
        || ta.max_prefix() > tb.max_prefix()
    {
        return false;
    }
    let mut ia = TreeChunkIter::new(Some(ta));
    let mut ib = TreeChunkIter::new(Some(tb));
    while let Some((pa, ca)) = ia.next_chunk() {
        ib.seek_prefix_ge(pa);
        let Some((pb, cb)) = ib.peek() else {
            return false;
        };
        if pb != pa {
            return false;
        }
        if !Shared::ptr_eq(ca, cb) && !ca.is_subset(cb) {
            return false;
        }
        ib.next_chunk();
    }
    true
}

/// Whether `a` and `b` have no member in common.
pub(crate) fn trees_is_disjoint(a: &Root, b: &Root) -> bool {
    let (Some(ta), Some(tb)) = (&a.tree, &b.tree) else {
        return true;
    };
    if Shared::ptr_eq(ta, tb) {
        return false;
    }
    if ta.max_prefix() < tb.min_prefix() || tb.max_prefix() < ta.min_prefix() {
        return true;
    }
    let mut ia = TreeChunkIter::new(Some(ta));
    let mut ib = TreeChunkIter::new(Some(tb));
    while let (Some((pa, ca)), Some((pb, cb))) = (ia.peek(), ib.peek()) {
        match pa.cmp(&pb) {
            Ordering::Less => ia.seek_prefix_ge(pb),
            Ordering::Greater => ib.seek_prefix_ge(pa),
            Ordering::Equal => {
                if Shared::ptr_eq(ca, cb) || !ca.is_disjoint(cb) {
                    return false;
                }
                ia.next_chunk();
                ib.next_chunk();
            }
        }
    }
    true
}

/// Logical set equality, independent of tree shape, split history, or limits.
pub(crate) fn trees_equal(a: &Root, b: &Root) -> bool {
    if a.cardinality != b.cardinality || a.chunk_count != b.chunk_count || a.bounds != b.bounds {
        return false;
    }
    let (Some(ta), Some(tb)) = (&a.tree, &b.tree) else {
        return a.tree.is_none() && b.tree.is_none();
    };
    if Shared::ptr_eq(ta, tb) {
        return true;
    }
    let mut ia = TreeChunkIter::new(Some(ta));
    let mut ib = TreeChunkIter::new(Some(tb));
    while let (Some((pa, ca)), Some((pb, cb))) = (ia.next_chunk(), ib.next_chunk()) {
        if pa != pb || (!Shared::ptr_eq(ca, cb) && **ca != **cb) {
            return false;
        }
    }
    true
}

/// Lexicographical logical ordering over ascending encoded words, skipping
/// identical leading chunks.
pub(crate) fn trees_cmp(a: &Root, b: &Root) -> Ordering {
    match (&a.tree, &b.tree) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(ta), Some(tb)) if Shared::ptr_eq(ta, tb) => Ordering::Equal,
        (Some(ta), Some(tb)) => {
            let mut ca = TreeChunkIter::new(Some(ta));
            let mut cb = TreeChunkIter::new(Some(tb));
            // Skip identical leading chunks in O(1) per shared chunk.
            while let (Some((pa, xa)), Some((pb, xb))) = (ca.peek(), cb.peek()) {
                if pa == pb && (Shared::ptr_eq(xa, xb) || **xa == **xb) {
                    ca.next_chunk();
                    cb.next_chunk();
                } else {
                    break;
                }
            }
            let mut wa = TreeWordIter {
                current: ca.next_chunk().map(|(p, c)| (p << LOW_BITS, c.as_ref())),
                chunks: ca,
                cursor: ContainerCursor::Start,
                remaining: u64::MAX,
            };
            let mut wb = TreeWordIter {
                current: cb.next_chunk().map(|(p, c)| (p << LOW_BITS, c.as_ref())),
                chunks: cb,
                cursor: ContainerCursor::Start,
                remaining: u64::MAX,
            };
            loop {
                match (wa.next_word(), wb.next_word()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(x), Some(y)) => match x.cmp(&y) {
                        Ordering::Equal => {}
                        non_eq => return non_eq,
                    },
                }
            }
        }
    }
}

/// Count 2^16-code chunk containers physically shared (`Shared::ptr_eq`) at
/// matching prefixes between `a` and `b`.
pub(crate) fn count_shared_chunks(a: &Root, b: &Root) -> u64 {
    let (Some(ta), Some(tb)) = (&a.tree, &b.tree) else {
        return 0;
    };
    if Shared::ptr_eq(ta, tb) {
        return a.chunk_count;
    }
    if ta.max_prefix() < tb.min_prefix() || tb.max_prefix() < ta.min_prefix() {
        return 0;
    }
    let mut ia = TreeChunkIter::new(Some(ta));
    let mut ib = TreeChunkIter::new(Some(tb));
    let mut shared = 0_u64;
    while let (Some((pa, ca)), Some((pb, cb))) = (ia.peek(), ib.peek()) {
        match pa.cmp(&pb) {
            Ordering::Less => ia.seek_prefix_ge(pb),
            Ordering::Greater => ib.seek_prefix_ge(pa),
            Ordering::Equal => {
                if Shared::ptr_eq(ca, cb) {
                    shared += 1;
                }
                ia.next_chunk();
                ib.next_chunk();
            }
        }
    }
    shared
}

/// Count directory tree nodes (`Shared<Node>`) physically shared between `a` and `b`.
pub(crate) fn count_shared_nodes(a: &Root, b: &Root) -> u64 {
    let (Some(ta), Some(tb)) = (&a.tree, &b.tree) else {
        return 0;
    };
    count_shared_node_pair(ta, tb)
}

fn subtree_node_count(node: &Node) -> u64 {
    match node {
        Node::Leaf(_) => 1,
        Node::Internal(inner) => {
            1 + inner
                .children
                .iter()
                .map(|c| subtree_node_count(c.as_ref()))
                .sum::<u64>()
        }
    }
}

fn count_shared_node_pair(a: &Shared<Node>, b: &Shared<Node>) -> u64 {
    if Shared::ptr_eq(a, b) {
        return subtree_node_count(a.as_ref());
    }
    if a.max_prefix() < b.min_prefix() || b.max_prefix() < a.min_prefix() {
        return 0;
    }
    match (a.as_ref(), b.as_ref()) {
        (Node::Internal(ia), _) if a.height() > b.height() => {
            let lo = ia.max_prefixes.partition_point(|&m| m < b.min_prefix());
            let hi = ia.min_prefixes.partition_point(|&m| m <= b.max_prefix());
            ia.children[lo..hi]
                .iter()
                .map(|c| count_shared_node_pair(c, b))
                .sum()
        }
        (_, Node::Internal(ib)) if b.height() > a.height() => {
            let lo = ib.max_prefixes.partition_point(|&m| m < a.min_prefix());
            let hi = ib.min_prefixes.partition_point(|&m| m <= a.max_prefix());
            ib.children[lo..hi]
                .iter()
                .map(|c| count_shared_node_pair(a, c))
                .sum()
        }
        (Node::Internal(ia), Node::Internal(ib)) => {
            let mut shared = 0_u64;
            let (mut i, mut j) = (0, 0);
            while i < ia.children.len() && j < ib.children.len() {
                if ia.max_prefixes[i] < ib.min_prefixes[j] {
                    i += 1;
                } else if ib.max_prefixes[j] < ia.min_prefixes[i] {
                    j += 1;
                } else {
                    shared += count_shared_node_pair(&ia.children[i], &ib.children[j]);
                    if ia.max_prefixes[i] <= ib.max_prefixes[j] {
                        i += 1;
                    } else {
                        j += 1;
                    }
                }
            }
            shared
        }
        _ => 0,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn max_low_below(container: &Container, target: u16) -> Option<u16> {
    if target == 0 {
        return None;
    }
    match container {
        Container::Array(lows) => {
            let pos = lows.partition_point(|&l| l < target);
            pos.checked_sub(1).map(|i| lows[i])
        }
        Container::Bitmap(words, _) => {
            let mut word_idx = usize::from((target - 1) >> 6);
            let bit = (target - 1) & 63;
            let mask = u64::MAX >> (63 - bit);
            let first = words[word_idx] & mask;
            if first != 0 {
                return Some((word_idx as u16) * 64 + first.ilog2() as u16);
            }
            while word_idx > 0 {
                word_idx -= 1;
                if words[word_idx] != 0 {
                    return Some((word_idx as u16) * 64 + words[word_idx].ilog2() as u16);
                }
            }
            None
        }
        Container::Full => unreachable!("full container already returned Unchanged"),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn min_low_above(container: &Container, target: u16) -> Option<u16> {
    if target == u16::MAX {
        return None;
    }
    match container {
        Container::Array(lows) => {
            let pos = lows.partition_point(|&l| l <= target);
            lows.get(pos).copied()
        }
        Container::Bitmap(words, _) => {
            let start = target + 1;
            let mut word_idx = usize::from(start >> 6);
            let bit = start & 63;
            let first = words[word_idx] & (u64::MAX << bit);
            if first != 0 {
                return Some((word_idx as u16) * 64 + first.trailing_zeros() as u16);
            }
            word_idx += 1;
            while word_idx < words.len() {
                if words[word_idx] != 0 {
                    return Some((word_idx as u16) * 64 + words[word_idx].trailing_zeros() as u16);
                }
                word_idx += 1;
            }
            None
        }
        Container::Full => unreachable!("full container already returned Unchanged"),
    }
}

#[cfg(test)]
pub(crate) fn assert_tree_invariants(root: &Root) {
    let Some(tree) = &root.tree else {
        assert_eq!(root.cardinality, 0);
        assert_eq!(root.chunk_count, 0);
        assert_eq!(root.payload_bytes, 0);
        assert_eq!(root.bounds, None);
        return;
    };
    let (h, chunks, card, bytes, bounds) = verify_node(tree.as_ref(), true);
    assert!(h >= 1 && usize::try_from(h).expect("height fits usize") <= MAX_TREE_HEIGHT);
    assert_eq!(root.chunk_count, chunks);
    assert_eq!(u128::from(root.cardinality), card);
    assert_eq!(root.payload_bytes, bytes);
    assert_eq!(root.bounds, Some(bounds));
}

#[cfg(test)]
fn verify_node(node: &Node, is_root: bool) -> (u32, u64, u128, u128, (u64, u64)) {
    match node {
        Node::Leaf(leaf) => {
            let min_len = if is_root { 1 } else { MIN_KEYS };
            assert!(
                leaf.prefixes.len() >= min_len && leaf.prefixes.len() <= MAX_KEYS,
                "leaf len {} outside [{min_len}, {MAX_KEYS}] (is_root={is_root})",
                leaf.prefixes.len()
            );
            assert_eq!(leaf.prefixes.len(), leaf.chunks.len());
            for w in leaf.prefixes.windows(2) {
                assert!(w[0] < w[1], "leaf prefixes not strictly ascending");
            }
            let mut card = 0_u128;
            let mut bytes = 0_u128;
            for c in &leaf.chunks {
                assert!(c.cardinality() >= 1);
                card += u128::from(c.cardinality());
                bytes += u128::from(c.payload_bytes());
            }
            let bounds = (
                (leaf.prefixes[0] << LOW_BITS) | u64::from(leaf.chunks[0].min()),
                (leaf.prefixes[leaf.prefixes.len() - 1] << LOW_BITS)
                    | u64::from(leaf.chunks[leaf.chunks.len() - 1].max()),
            );
            assert_eq!(leaf.cardinality, card);
            assert_eq!(leaf.payload_bytes, bytes);
            assert_eq!(leaf.bounds, bounds);
            (1, leaf.prefixes.len() as u64, card, bytes, bounds)
        }
        Node::Internal(inner) => {
            let min_len = if is_root { 2 } else { MIN_KEYS };
            assert!(
                inner.children.len() >= min_len && inner.children.len() <= MAX_KEYS,
                "internal len {} outside [{min_len}, {MAX_KEYS}] (is_root={is_root})",
                inner.children.len()
            );
            assert_eq!(inner.children.len(), inner.min_prefixes.len());
            assert_eq!(inner.children.len(), inner.max_prefixes.len());
            let mut total_chunks = 0_u64;
            let mut total_card = 0_u128;
            let mut total_bytes = 0_u128;
            let mut first_min = 0_u64;
            let mut last_max = 0_u64;
            for (i, child) in inner.children.iter().enumerate() {
                let (ch, child_chunks, child_card, child_bytes, child_bounds) =
                    verify_node(child.as_ref(), false);
                assert_eq!(ch + 1, inner.height);
                assert_eq!(inner.min_prefixes[i], child.min_prefix());
                assert_eq!(inner.max_prefixes[i], child.max_prefix());
                if i > 0 {
                    assert!(
                        inner.max_prefixes[i - 1] < inner.min_prefixes[i],
                        "overlapping child prefix ranges"
                    );
                } else {
                    first_min = child_bounds.0;
                }
                last_max = child_bounds.1;
                total_chunks += child_chunks;
                total_card += child_card;
                total_bytes += child_bytes;
            }
            assert_eq!(inner.chunk_count, total_chunks);
            assert_eq!(inner.cardinality, total_card);
            assert_eq!(inner.payload_bytes, total_bytes);
            assert_eq!(inner.bounds, (first_min, last_max));
            (
                inner.height,
                total_chunks,
                total_card,
                total_bytes,
                (first_min, last_max),
            )
        }
    }
}
