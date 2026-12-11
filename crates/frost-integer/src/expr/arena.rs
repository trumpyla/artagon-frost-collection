//! Private `u32`-indexed acyclic expression arena, safe algebraic
//! normalization, and iterative short-circuiting membership evaluation.
//!
//! Normalization cites its admitted rewrite records (`REWRITE-INT-*`) and
//! avoids conjunctive/disjunctive normal form expansion:
//! - `REWRITE-INT-EMPTY`: empty absorbing/identity simplifications.
//! - `REWRITE-INT-SELF`: pointer-identical leaf absorption and cancellation.
//! - `REWRITE-INT-DISJOINT`: disjoint encoded support envelope elimination.
//! - `REWRITE-INT-FLATTEN-ALL` / `REWRITE-INT-FLATTEN-ANY`: adjacent group flattening.
//! - `REWRITE-INT-DIFF-CHAIN`: `(A - B) - C -> A - (B | C)` (never `A - (B - C)`).
//! - `REWRITE-INT-PARITY-FLATTEN-CANCEL`: adjacent XOR flattening with pair-only cancellation.
//! - `REWRITE-INT-RANGE-INTERSECT`: nested range restriction intersection.

use alloc::vec;
use alloc::vec::Vec;

use crate::integer::storage::Word;

use super::bounds::{
    Envelope, IntSetCardinalityBounds, combine_difference, combine_intersection, combine_parity,
    combine_range, combine_union, envelope_contains, envelopes_disjoint, universe_cap,
};
use super::leaf::DynLeaf;

/// Maximum leaf fan-in scanned for duplicate identity shortcuts in `O(1)`
/// amortized appends.
const SMALL_GROUP_SCAN: usize = 8;

/// Inline evaluation frame stack depth before spilling to heap.
const INLINE_EVAL_DEPTH: usize = 32;

#[derive(Clone)]
pub(crate) enum NodeKind<W: Word> {
    Leaf(u32),
    All(Vec<u32>),
    Any(Vec<u32>),
    Difference(u32, u32),
    Parity(Vec<u32>),
    Range { child: u32, lo: W, hi: W },
}

#[derive(Clone)]
pub(crate) struct Node<W: Word> {
    pub(crate) kind: NodeKind<W>,
    pub(crate) bounds: IntSetCardinalityBounds,
    pub(crate) envelope: Envelope,
    /// Fixed-size estimate of candidate cover cardinality (never stores a
    /// descendant-leaf vector per node, avoiding quadratic plan space).
    pub(crate) cover_estimate: u128,
    /// For `NodeKind::All`, index into `children` of the best cover driver.
    pub(crate) best_all_child: usize,
}

impl<W: Word> Node<W> {
    fn leaf(leaf_idx: u32, leaf: &DynLeaf<'_, W>) -> Self {
        let card = leaf.cardinality();
        let envelope = leaf
            .word_bounds()
            .map(|(lo, hi)| (lo.to_u64(), hi.to_u64()));
        let bounds = IntSetCardinalityBounds::exact_count(card);
        Self {
            kind: NodeKind::Leaf(leaf_idx),
            bounds,
            envelope,
            cover_estimate: u128::from(card),
            best_all_child: 0,
        }
    }
}

/// Flat `u32`-indexed acyclic expression arena. Dropping an `Arena` frees its
/// `Vec`s iteratively without call-stack recursion.
#[derive(Clone)]
pub(crate) struct Arena<'a, W: Word> {
    pub(crate) nodes: Vec<Node<W>>,
    pub(crate) leaves: Vec<&'a DynLeaf<'a, W>>,
    pub(crate) root: u32,
}

impl<'a, W: Word> Arena<'a, W> {
    #[inline]
    pub(crate) fn root_node(&self) -> &Node<W> {
        &self.nodes[self.root as usize]
    }

    #[inline]
    fn push_node(&mut self, node: Node<W>) -> u32 {
        let id = u32::try_from(self.nodes.len()).expect("expression arena exceeds u32::MAX nodes");
        self.nodes.push(node);
        id
    }

    #[inline]
    fn push_leaf(&mut self, leaf: &'a DynLeaf<'a, W>) -> u32 {
        let lid =
            u32::try_from(self.leaves.len()).expect("expression arena exceeds u32::MAX leaves");
        self.leaves.push(leaf);
        self.push_node(Node::leaf(lid, leaf))
    }

    fn from_non_empty_plan(plan: Plan<'a, W>) -> Self {
        match plan {
            Plan::Empty => unreachable!("empty plans are normalized before arena promotion"),
            Plan::Leaf(leaf) => {
                let mut arena = Self {
                    nodes: Vec::with_capacity(4),
                    leaves: Vec::with_capacity(4),
                    root: 0,
                };
                arena.root = arena.push_leaf(leaf);
                arena
            }
            Plan::LeafRange {
                leaf,
                lo,
                hi,
                bounds,
                envelope,
            } => {
                let mut arena = Self {
                    nodes: Vec::with_capacity(4),
                    leaves: Vec::with_capacity(4),
                    root: 0,
                };
                let child = arena.push_leaf(leaf);
                let cover = arena.nodes[child as usize].cover_estimate;
                arena.root = arena.push_node(Node {
                    kind: NodeKind::Range { child, lo, hi },
                    bounds,
                    envelope,
                    cover_estimate: cover,
                    best_all_child: 0,
                });
                arena
            }
            Plan::Arena(arena) => arena,
        }
    }

    /// Rebase all nodes and leaves of `other` into `self` in a single linear
    /// non-recursive pass, returning the rebased root node index of `other`.
    fn absorb(&mut self, other: Self) -> u32 {
        let node_offset =
            u32::try_from(self.nodes.len()).expect("expression arena exceeds u32::MAX nodes");
        let leaf_offset =
            u32::try_from(self.leaves.len()).expect("expression arena exceeds u32::MAX leaves");
        self.leaves.extend(other.leaves);
        self.nodes.reserve(other.nodes.len());
        for mut node in other.nodes {
            match &mut node.kind {
                NodeKind::Leaf(lid) => *lid += leaf_offset,
                NodeKind::All(children) | NodeKind::Any(children) | NodeKind::Parity(children) => {
                    for cid in children.iter_mut() {
                        *cid += node_offset;
                    }
                }
                NodeKind::Difference(l, r) => {
                    *l += node_offset;
                    *r += node_offset;
                }
                NodeKind::Range { child, .. } => {
                    *child += node_offset;
                }
            }
            self.nodes.push(node);
        }
        other.root + node_offset
    }

    fn leaf_identity(&self, node_id: u32) -> Option<(usize, usize)> {
        match self.nodes[node_id as usize].kind {
            NodeKind::Leaf(lid) => Some(self.leaves[lid as usize].identity_key()),
            _ => None,
        }
    }

    fn summary_all(&self, children: &[u32]) -> (IntSetCardinalityBounds, Envelope, u128, usize) {
        debug_assert_ne!(children.len(), 0);
        let cap = universe_cap::<W>();
        let first = &self.nodes[children[0] as usize];
        let mut bounds = first.bounds;
        let mut envelope = first.envelope;
        let mut best_cover = first.cover_estimate;
        let mut best_idx = 0_usize;
        for (idx, &cid) in children.iter().enumerate().skip(1) {
            let child = &self.nodes[cid as usize];
            (bounds, envelope) =
                combine_intersection(bounds, envelope, child.bounds, child.envelope, cap);
            if child.cover_estimate < best_cover {
                best_cover = child.cover_estimate;
                best_idx = idx;
            }
        }
        (bounds, envelope, best_cover, best_idx)
    }

    fn summary_any(&self, children: &[u32]) -> (IntSetCardinalityBounds, Envelope, u128) {
        debug_assert_ne!(children.len(), 0);
        let cap = universe_cap::<W>();
        let first = &self.nodes[children[0] as usize];
        let mut bounds = first.bounds;
        let mut envelope = first.envelope;
        let mut cover = first.cover_estimate;
        for &cid in &children[1..] {
            let child = &self.nodes[cid as usize];
            (bounds, envelope) = combine_union(bounds, envelope, child.bounds, child.envelope, cap);
            cover = cover.saturating_add(child.cover_estimate);
        }
        (bounds, envelope, cover)
    }

    fn summary_parity(&self, children: &[u32]) -> (IntSetCardinalityBounds, Envelope, u128) {
        debug_assert_ne!(children.len(), 0);
        let cap = universe_cap::<W>();
        let first = &self.nodes[children[0] as usize];
        let mut bounds = first.bounds;
        let mut envelope = first.envelope;
        let mut cover = first.cover_estimate;
        for &cid in &children[1..] {
            let child = &self.nodes[cid as usize];
            (bounds, envelope) =
                combine_parity(bounds, envelope, child.bounds, child.envelope, cap);
            cover = cover.saturating_add(child.cover_estimate);
        }
        (bounds, envelope, cover)
    }

    fn make_all_node(&mut self, children: Vec<u32>) -> Option<u32> {
        debug_assert_ne!(children.len(), 0);
        if children.len() == 1 {
            return Some(children[0]);
        }
        let (bounds, envelope, cover_estimate, best_all_child) = self.summary_all(&children);
        if bounds.is_empty() {
            return None;
        }
        Some(self.push_node(Node {
            kind: NodeKind::All(children),
            bounds,
            envelope,
            cover_estimate,
            best_all_child,
        }))
    }

    fn make_any_node(&mut self, children: Vec<u32>) -> u32 {
        debug_assert_ne!(children.len(), 0);
        if children.len() == 1 {
            return children[0];
        }
        let (bounds, envelope, cover_estimate) = self.summary_any(&children);
        self.push_node(Node {
            kind: NodeKind::Any(children),
            bounds,
            envelope,
            cover_estimate,
            best_all_child: 0,
        })
    }

    fn make_parity_node(&mut self, children: Vec<u32>) -> Option<u32> {
        match children.len() {
            0 => None,
            1 => Some(children[0]),
            _ => {
                let (bounds, envelope, cover_estimate) = self.summary_parity(&children);
                if bounds.is_empty() {
                    return None;
                }
                Some(self.push_node(Node {
                    kind: NodeKind::Parity(children),
                    bounds,
                    envelope,
                    cover_estimate,
                    best_all_child: 0,
                }))
            }
        }
    }

    fn make_diff_node(&mut self, left: u32, right: u32) -> Option<u32> {
        let l = &self.nodes[left as usize];
        let r = &self.nodes[right as usize];
        let cap = universe_cap::<W>();
        let (bounds, envelope) =
            combine_difference(l.bounds, l.envelope, r.bounds, r.envelope, cap);
        if bounds.is_empty() {
            return None;
        }
        if envelopes_disjoint(l.envelope, r.envelope) {
            // REWRITE-INT-DISJOINT: A \ B = A.
            return Some(left);
        }
        let cover_estimate = l.cover_estimate;
        Some(self.push_node(Node {
            kind: NodeKind::Difference(left, right),
            bounds,
            envelope,
            cover_estimate,
            best_all_child: 0,
        }))
    }

    /// Amortized `O(1)` append of a single leaf into a root `All` group, or
    /// wrapping a non-`All` root in `All([root, leaf])`.
    fn append_leaf_and(mut self, leaf: &'a DynLeaf<'a, W>) -> Plan<'a, W> {
        let leaf_id_ptr = leaf.identity_key();
        let leaf_env = leaf
            .word_bounds()
            .map(|(lo, hi)| (lo.to_u64(), hi.to_u64()));
        // REWRITE-INT-DISJOINT: disjoint envelope proves intersection empty.
        if envelopes_disjoint(self.root_node().envelope, leaf_env) {
            return Plan::Empty;
        }
        let cap = universe_cap::<W>();
        if let NodeKind::All(ref children) = self.nodes[self.root as usize].kind {
            // REWRITE-INT-SELF: skip duplicate identical leaf in small/adjacent check.
            let scan_start = children.len().saturating_sub(SMALL_GROUP_SCAN);
            if children[scan_start..]
                .iter()
                .any(|&cid| self.leaf_identity(cid) == Some(leaf_id_ptr))
            {
                return Plan::Arena(self);
            }
            let new_child = self.push_leaf(leaf);
            let child_bounds = self.nodes[new_child as usize].bounds;
            let child_env = self.nodes[new_child as usize].envelope;
            let child_cover = self.nodes[new_child as usize].cover_estimate;
            let root = &mut self.nodes[self.root as usize];
            let (bounds, envelope) =
                combine_intersection(root.bounds, root.envelope, child_bounds, child_env, cap);
            if bounds.is_empty() {
                return Plan::Empty;
            }
            root.bounds = bounds;
            root.envelope = envelope;
            let NodeKind::All(ref mut children_mut) = root.kind else {
                unreachable!("root verified as All");
            };
            let new_pos = children_mut.len();
            children_mut.push(new_child);
            if child_cover < root.cover_estimate {
                root.cover_estimate = child_cover;
                root.best_all_child = new_pos;
            }
            return Plan::Arena(self);
        }
        if self.leaf_identity(self.root) == Some(leaf_id_ptr) {
            return Plan::Arena(self);
        }
        let new_child = self.push_leaf(leaf);
        let old_root = self.root;
        match self.make_all_node(vec![old_root, new_child]) {
            Some(root) => {
                self.root = root;
                Plan::Arena(self)
            }
            None => Plan::Empty,
        }
    }

    /// Amortized `O(1)` append of a single leaf into a root `Any` group.
    fn append_leaf_or(mut self, leaf: &'a DynLeaf<'a, W>) -> Plan<'a, W> {
        let leaf_id_ptr = leaf.identity_key();
        let cap = universe_cap::<W>();
        if let NodeKind::Any(ref children) = self.nodes[self.root as usize].kind {
            let scan_start = children.len().saturating_sub(SMALL_GROUP_SCAN);
            if children[scan_start..]
                .iter()
                .any(|&cid| self.leaf_identity(cid) == Some(leaf_id_ptr))
            {
                return Plan::Arena(self);
            }
            let new_child = self.push_leaf(leaf);
            let child_bounds = self.nodes[new_child as usize].bounds;
            let child_env = self.nodes[new_child as usize].envelope;
            let child_cover = self.nodes[new_child as usize].cover_estimate;
            let root = &mut self.nodes[self.root as usize];
            let (bounds, envelope) =
                combine_union(root.bounds, root.envelope, child_bounds, child_env, cap);
            root.bounds = bounds;
            root.envelope = envelope;
            root.cover_estimate = root.cover_estimate.saturating_add(child_cover);
            let NodeKind::Any(ref mut children_mut) = root.kind else {
                unreachable!("root verified as Any");
            };
            children_mut.push(new_child);
            return Plan::Arena(self);
        }
        if self.leaf_identity(self.root) == Some(leaf_id_ptr) {
            return Plan::Arena(self);
        }
        let new_child = self.push_leaf(leaf);
        let old_root = self.root;
        self.root = self.make_any_node(vec![old_root, new_child]);
        Plan::Arena(self)
    }

    /// Amortized `O(1)` difference append applying `REWRITE-INT-DIFF-CHAIN`:
    /// `(A - B) - C -> A - (B | C)` (never `A - (B - C)`).
    fn append_leaf_and_not(mut self, leaf: &'a DynLeaf<'a, W>) -> Plan<'a, W> {
        let leaf_id_ptr = leaf.identity_key();
        let leaf_env = leaf
            .word_bounds()
            .map(|(lo, hi)| (lo.to_u64(), hi.to_u64()));
        // REWRITE-INT-DISJOINT: A \ B = A when disjoint.
        if envelopes_disjoint(self.root_node().envelope, leaf_env) {
            return Plan::Arena(self);
        }
        if self.leaf_identity(self.root) == Some(leaf_id_ptr) {
            return Plan::Empty;
        }
        let cap = universe_cap::<W>();
        if let NodeKind::Difference(left_id, right_id) = self.nodes[self.root as usize].kind {
            if self.leaf_identity(left_id) == Some(leaf_id_ptr) {
                // REWRITE-INT-SELF: (A - B) - A = Empty.
                return Plan::Empty;
            }
            if envelopes_disjoint(self.nodes[left_id as usize].envelope, leaf_env) {
                return Plan::Arena(self);
            }
            // REWRITE-INT-DIFF-CHAIN: fold C into the right-hand union (B | C).
            let new_right = if let NodeKind::Any(ref children) = self.nodes[right_id as usize].kind
            {
                let scan_start = children.len().saturating_sub(SMALL_GROUP_SCAN);
                if children[scan_start..]
                    .iter()
                    .any(|&cid| self.leaf_identity(cid) == Some(leaf_id_ptr))
                {
                    return Plan::Arena(self);
                }
                let c_node = self.push_leaf(leaf);
                let cb = self.nodes[c_node as usize].bounds;
                let ce = self.nodes[c_node as usize].envelope;
                let cc = self.nodes[c_node as usize].cover_estimate;
                let r_node = &mut self.nodes[right_id as usize];
                let (rb, re) = combine_union(r_node.bounds, r_node.envelope, cb, ce, cap);
                r_node.bounds = rb;
                r_node.envelope = re;
                r_node.cover_estimate = r_node.cover_estimate.saturating_add(cc);
                let NodeKind::Any(ref mut r_children) = r_node.kind else {
                    unreachable!("right_id verified as Any");
                };
                r_children.push(c_node);
                right_id
            } else {
                if self.leaf_identity(right_id) == Some(leaf_id_ptr) {
                    return Plan::Arena(self);
                }
                let c_node = self.push_leaf(leaf);
                self.make_any_node(vec![right_id, c_node])
            };
            let lb = self.nodes[left_id as usize].bounds;
            let le = self.nodes[left_id as usize].envelope;
            let l_cover = self.nodes[left_id as usize].cover_estimate;
            let rb = self.nodes[new_right as usize].bounds;
            let re = self.nodes[new_right as usize].envelope;
            let (bounds, envelope) = combine_difference(lb, le, rb, re, cap);
            if bounds.is_empty() {
                return Plan::Empty;
            }
            let root = &mut self.nodes[self.root as usize];
            root.kind = NodeKind::Difference(left_id, new_right);
            root.bounds = bounds;
            root.envelope = envelope;
            root.cover_estimate = l_cover;
            return Plan::Arena(self);
        }
        let new_child = self.push_leaf(leaf);
        let old_root = self.root;
        match self.make_diff_node(old_root, new_child) {
            Some(root) => {
                self.root = root;
                Plan::Arena(self)
            }
            None => Plan::Empty,
        }
    }

    /// Amortized `O(1)` XOR append with pair-only cancellation
    /// (`REWRITE-INT-PARITY-FLATTEN-CANCEL`).
    fn append_leaf_xor(mut self, leaf: &'a DynLeaf<'a, W>) -> Plan<'a, W> {
        let leaf_id_ptr = leaf.identity_key();
        let cap = universe_cap::<W>();
        if let NodeKind::Parity(ref children) = self.nodes[self.root as usize].kind {
            let scan_start = children.len().saturating_sub(SMALL_GROUP_SCAN);
            if let Some(rel) = children[scan_start..]
                .iter()
                .rposition(|&cid| self.leaf_identity(cid) == Some(leaf_id_ptr))
            {
                // Cancel one identical pair only (A ^ A -> Empty; A ^ A ^ A -> A).
                let remove_idx = scan_start + rel;
                let NodeKind::Parity(ref mut children_mut) = self.nodes[self.root as usize].kind
                else {
                    unreachable!("root verified as Parity");
                };
                children_mut.swap_remove(remove_idx);
                let remaining_len = children_mut.len();
                if remaining_len == 0 {
                    return Plan::Empty;
                }
                if remaining_len == 1 {
                    self.root = children_mut[0];
                    return Plan::Arena(self);
                }
                let cloned_children = children_mut.clone();
                let (bounds, envelope, cover_estimate) = self.summary_parity(&cloned_children);
                if bounds.is_empty() {
                    return Plan::Empty;
                }
                let root = &mut self.nodes[self.root as usize];
                root.bounds = bounds;
                root.envelope = envelope;
                root.cover_estimate = cover_estimate;
                return Plan::Arena(self);
            }
            let new_child = self.push_leaf(leaf);
            let child_bounds = self.nodes[new_child as usize].bounds;
            let child_env = self.nodes[new_child as usize].envelope;
            let child_cover = self.nodes[new_child as usize].cover_estimate;
            let root = &mut self.nodes[self.root as usize];
            let (bounds, envelope) =
                combine_parity(root.bounds, root.envelope, child_bounds, child_env, cap);
            if bounds.is_empty() {
                return Plan::Empty;
            }
            root.bounds = bounds;
            root.envelope = envelope;
            root.cover_estimate = root.cover_estimate.saturating_add(child_cover);
            let NodeKind::Parity(ref mut children_mut) = root.kind else {
                unreachable!("root verified as Parity");
            };
            children_mut.push(new_child);
            return Plan::Arena(self);
        }
        if self.leaf_identity(self.root) == Some(leaf_id_ptr) {
            return Plan::Empty;
        }
        let new_child = self.push_leaf(leaf);
        let old_root = self.root;
        match self.make_parity_node(vec![old_root, new_child]) {
            Some(root) => {
                self.root = root;
                Plan::Arena(self)
            }
            None => Plan::Empty,
        }
    }

    /// Cancel adjacent or small-window duplicate leaf pairs inside a parity
    /// child list (pair-only cancellation: `A ^ A` cancels, `A ^ A ^ A` leaves `A`).
    fn cancel_parity_pairs(&self, children: &mut Vec<u32>) {
        let mut out: Vec<u32> = Vec::with_capacity(children.len());
        for &cid in children.iter() {
            if let Some(id_ptr) = self.leaf_identity(cid) {
                let scan_start = out.len().saturating_sub(SMALL_GROUP_SCAN);
                if let Some(rel) = out[scan_start..]
                    .iter()
                    .rposition(|&prev| self.leaf_identity(prev) == Some(id_ptr))
                {
                    out.swap_remove(scan_start + rel);
                    continue;
                }
            }
            out.push(cid);
        }
        *children = out;
    }

    /// Deduplicate adjacent or small-window identical leaves in `All`/`Any`.
    fn dedup_idempotent_leaves(&self, children: &mut Vec<u32>) {
        let mut out: Vec<u32> = Vec::with_capacity(children.len());
        for &cid in children.iter() {
            if let Some(id_ptr) = self.leaf_identity(cid) {
                let scan_start = out.len().saturating_sub(SMALL_GROUP_SCAN);
                if out[scan_start..]
                    .iter()
                    .any(|&prev| self.leaf_identity(prev) == Some(id_ptr))
                {
                    continue;
                }
            }
            out.push(cid);
        }
        *children = out;
    }

    /// Fast zero-allocation membership path for flat single-level roots.
    fn try_eval_flat(&self, word: W) -> Option<bool> {
        match &self.root_node().kind {
            NodeKind::Leaf(lid) => Some(self.leaves[*lid as usize].contains_word(word)),
            NodeKind::All(children)
                if children
                    .iter()
                    .all(|&c| matches!(self.nodes[c as usize].kind, NodeKind::Leaf(_))) =>
            {
                Some(children.iter().all(|&c| {
                    let NodeKind::Leaf(lid) = self.nodes[c as usize].kind else {
                        unreachable!()
                    };
                    self.leaves[lid as usize].contains_word(word)
                }))
            }
            NodeKind::Any(children)
                if children
                    .iter()
                    .all(|&c| matches!(self.nodes[c as usize].kind, NodeKind::Leaf(_))) =>
            {
                Some(children.iter().any(|&c| {
                    let NodeKind::Leaf(lid) = self.nodes[c as usize].kind else {
                        unreachable!()
                    };
                    self.leaves[lid as usize].contains_word(word)
                }))
            }
            NodeKind::Difference(l, r)
                if matches!(self.nodes[*l as usize].kind, NodeKind::Leaf(_))
                    && matches!(self.nodes[*r as usize].kind, NodeKind::Leaf(_)) =>
            {
                let (NodeKind::Leaf(ll), NodeKind::Leaf(rl)) =
                    (&self.nodes[*l as usize].kind, &self.nodes[*r as usize].kind)
                else {
                    unreachable!()
                };
                Some(
                    self.leaves[*ll as usize].contains_word(word)
                        && !self.leaves[*rl as usize].contains_word(word),
                )
            }
            _ => None,
        }
    }

    /// Iterative short-circuiting membership evaluation at encoded word `word`.
    /// Uses `scratch` inline for depth `<= 32` and spills only for deeper plans,
    /// avoiding call-stack recursion.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn eval_word(&self, word: W, scratch: &mut EvalScratch) -> bool {
        let word_u64 = word.to_u64();
        if !envelope_contains(self.root_node().envelope, word_u64) {
            return false;
        }
        if let Some(answer) = self.try_eval_flat(word) {
            return answer;
        }

        scratch.clear();
        let mut current = self.root;
        'descend: loop {
            let node = &self.nodes[current as usize];
            let mut val = if envelope_contains(node.envelope, word_u64) {
                match &node.kind {
                    NodeKind::Leaf(lid) => self.leaves[*lid as usize].contains_word(word),
                    NodeKind::Range { child, lo, hi } => {
                        if word < *lo || word > *hi {
                            false
                        } else {
                            current = *child;
                            continue 'descend;
                        }
                    }
                    NodeKind::All(children) => {
                        scratch.push(EvalFrame::All {
                            node: current,
                            next_child: 1,
                        });
                        current = children[0];
                        continue 'descend;
                    }
                    NodeKind::Any(children) => {
                        scratch.push(EvalFrame::Any {
                            node: current,
                            next_child: 1,
                        });
                        current = children[0];
                        continue 'descend;
                    }
                    NodeKind::Difference(left, right) => {
                        scratch.push(EvalFrame::DiffLeft { right: *right });
                        current = *left;
                        continue 'descend;
                    }
                    NodeKind::Parity(children) => {
                        scratch.push(EvalFrame::Parity {
                            node: current,
                            next_child: 1,
                            acc: false,
                        });
                        current = children[0];
                        continue 'descend;
                    }
                }
            } else {
                false
            };

            while let Some(frame) = scratch.pop() {
                match frame {
                    EvalFrame::All { node, next_child } => {
                        if !val {
                            continue;
                        }
                        let NodeKind::All(ref children) = self.nodes[node as usize].kind else {
                            unreachable!("All frame must reference All node");
                        };
                        if next_child < children.len() {
                            scratch.push(EvalFrame::All {
                                node,
                                next_child: next_child + 1,
                            });
                            current = children[next_child];
                            continue 'descend;
                        }
                    }
                    EvalFrame::Any { node, next_child } => {
                        if val {
                            continue;
                        }
                        let NodeKind::Any(ref children) = self.nodes[node as usize].kind else {
                            unreachable!("Any frame must reference Any node");
                        };
                        if next_child < children.len() {
                            scratch.push(EvalFrame::Any {
                                node,
                                next_child: next_child + 1,
                            });
                            current = children[next_child];
                            continue 'descend;
                        }
                    }
                    EvalFrame::DiffLeft { right } => {
                        if !val {
                            continue;
                        }
                        scratch.push(EvalFrame::DiffRight);
                        current = right;
                        continue 'descend;
                    }
                    EvalFrame::DiffRight => {
                        val = !val;
                    }
                    EvalFrame::Parity {
                        node,
                        next_child,
                        acc,
                    } => {
                        let next_acc = acc ^ val;
                        let NodeKind::Parity(ref children) = self.nodes[node as usize].kind else {
                            unreachable!("Parity frame must reference Parity node");
                        };
                        if next_child < children.len() {
                            scratch.push(EvalFrame::Parity {
                                node,
                                next_child: next_child + 1,
                                acc: next_acc,
                            });
                            current = children[next_child];
                            continue 'descend;
                        }
                        val = next_acc;
                    }
                }
            }
            return val;
        }
    }

    /// Iteratively collect the deduplicated leaf indices forming a sound
    /// candidate cover for `self.root` (`result ⊆ ⋃ cover`).
    pub(crate) fn candidate_cover_leaves(&self) -> Vec<u32> {
        let mut stack = vec![self.root];
        let mut cover = Vec::new();
        let mut seen_ptrs = Vec::new();
        while let Some(nid) = stack.pop() {
            let node = &self.nodes[nid as usize];
            if node.bounds.is_empty() {
                continue;
            }
            match &node.kind {
                NodeKind::Leaf(lid) => {
                    let key = self.leaves[*lid as usize].identity_key();
                    if !seen_ptrs.contains(&key) {
                        seen_ptrs.push(key);
                        cover.push(*lid);
                    }
                }
                NodeKind::Range { child, .. } => stack.push(*child),
                NodeKind::Difference(left, _) => stack.push(*left),
                NodeKind::All(children) => {
                    // Selecting a child of All selects that child's whole cover.
                    stack.push(children[node.best_all_child]);
                }
                NodeKind::Any(children) | NodeKind::Parity(children) => {
                    for &cid in children {
                        stack.push(cid);
                    }
                }
            }
        }
        cover
    }
}

/// Top-level plan representation: single leaves and ranged leaves stay inline
/// with zero heap allocation; compound expressions promote into an [`Arena`].
#[derive(Clone)]
pub(crate) enum Plan<'a, W: Word> {
    Empty,
    Leaf(&'a DynLeaf<'a, W>),
    LeafRange {
        leaf: &'a DynLeaf<'a, W>,
        lo: W,
        hi: W,
        bounds: IntSetCardinalityBounds,
        envelope: Envelope,
    },
    Arena(Arena<'a, W>),
}

impl<'a, W: Word> Plan<'a, W> {
    #[inline]
    pub(crate) fn from_leaf(leaf: &'a DynLeaf<'a, W>) -> Self {
        if leaf.cardinality() == 0 {
            Self::Empty
        } else {
            Self::Leaf(leaf)
        }
    }

    #[inline]
    pub(crate) fn bounds(&self) -> IntSetCardinalityBounds {
        match self {
            Self::Empty => IntSetCardinalityBounds::empty(),
            Self::Leaf(leaf) => IntSetCardinalityBounds::exact_count(leaf.cardinality()),
            Self::LeafRange { bounds, .. } => *bounds,
            Self::Arena(arena) => arena.root_node().bounds,
        }
    }

    #[inline]
    pub(crate) fn envelope(&self) -> Envelope {
        match self {
            Self::Empty => None,
            Self::Leaf(leaf) => leaf
                .word_bounds()
                .map(|(lo, hi)| (lo.to_u64(), hi.to_u64())),
            Self::LeafRange { envelope, .. } => *envelope,
            Self::Arena(arena) => arena.root_node().envelope,
        }
    }

    pub(crate) fn node_count(&self) -> usize {
        match self {
            Self::Empty | Self::Leaf(_) => 1,
            Self::LeafRange { .. } => 2,
            Self::Arena(arena) => arena.nodes.len(),
        }
    }

    pub(crate) fn leaf_count(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Leaf(_) | Self::LeafRange { .. } => 1,
            Self::Arena(arena) => arena.leaves.len(),
        }
    }

    pub(crate) fn contains_word(&self, word: W) -> bool {
        match self {
            Self::Empty => false,
            Self::Leaf(leaf) => leaf.contains_word(word),
            Self::LeafRange {
                leaf,
                lo,
                hi,
                envelope,
                ..
            } => {
                envelope_contains(*envelope, word.to_u64())
                    && word >= *lo
                    && word <= *hi
                    && leaf.contains_word(word)
            }
            Self::Arena(arena) => {
                let mut scratch = EvalScratch::new();
                arena.eval_word(word, &mut scratch)
            }
        }
    }

    pub(crate) fn and(self, rhs: Self) -> Self {
        // REWRITE-INT-EMPTY / REWRITE-INT-DISJOINT
        if matches!(self, Self::Empty)
            || matches!(rhs, Self::Empty)
            || envelopes_disjoint(self.envelope(), rhs.envelope())
        {
            return Self::Empty;
        }
        match (self, rhs) {
            (Self::Leaf(a), Self::Leaf(b)) if a.identity_key() == b.identity_key() => {
                // REWRITE-INT-SELF
                Self::Leaf(a)
            }
            (Self::Arena(a), Self::Leaf(b)) => a.append_leaf_and(b),
            (Self::Leaf(a), Self::Arena(b)) => b.append_leaf_and(a),
            (lhs, rhs) => {
                let (mut main, other) = match (lhs, rhs) {
                    (Self::Arena(a), Self::Arena(b)) if b.nodes.len() > a.nodes.len() => (b, a),
                    (l, r) => (Arena::from_non_empty_plan(l), Arena::from_non_empty_plan(r)),
                };
                let left_root = main.root;
                let right_root = main.absorb(other);
                // REWRITE-INT-FLATTEN-ALL
                let mut children = Vec::new();
                for root_id in [left_root, right_root] {
                    if let NodeKind::All(ref sub) = main.nodes[root_id as usize].kind {
                        children.extend_from_slice(sub);
                    } else {
                        children.push(root_id);
                    }
                }
                main.dedup_idempotent_leaves(&mut children);
                match main.make_all_node(children) {
                    Some(root) => {
                        main.root = root;
                        Self::Arena(main)
                    }
                    None => Self::Empty,
                }
            }
        }
    }

    pub(crate) fn or(self, rhs: Self) -> Self {
        // REWRITE-INT-EMPTY
        if matches!(self, Self::Empty) {
            return rhs;
        }
        if matches!(rhs, Self::Empty) {
            return self;
        }
        match (self, rhs) {
            (Self::Leaf(a), Self::Leaf(b)) if a.identity_key() == b.identity_key() => {
                // REWRITE-INT-SELF
                Self::Leaf(a)
            }
            (Self::Arena(a), Self::Leaf(b)) => a.append_leaf_or(b),
            (Self::Leaf(a), Self::Arena(b)) => b.append_leaf_or(a),
            (lhs, rhs) => {
                let (mut main, other) = match (lhs, rhs) {
                    (Self::Arena(a), Self::Arena(b)) if b.nodes.len() > a.nodes.len() => (b, a),
                    (l, r) => (Arena::from_non_empty_plan(l), Arena::from_non_empty_plan(r)),
                };
                let left_root = main.root;
                let right_root = main.absorb(other);
                // REWRITE-INT-FLATTEN-ANY
                let mut children = Vec::new();
                for root_id in [left_root, right_root] {
                    if let NodeKind::Any(ref sub) = main.nodes[root_id as usize].kind {
                        children.extend_from_slice(sub);
                    } else {
                        children.push(root_id);
                    }
                }
                main.dedup_idempotent_leaves(&mut children);
                main.root = main.make_any_node(children);
                Self::Arena(main)
            }
        }
    }

    pub(crate) fn and_not(self, rhs: Self) -> Self {
        // REWRITE-INT-EMPTY / REWRITE-INT-DISJOINT
        if matches!(self, Self::Empty) {
            return Self::Empty;
        }
        if matches!(rhs, Self::Empty) || envelopes_disjoint(self.envelope(), rhs.envelope()) {
            return self;
        }
        match (self, rhs) {
            (Self::Leaf(a), Self::Leaf(b)) if a.identity_key() == b.identity_key() => {
                // REWRITE-INT-SELF
                Self::Empty
            }
            (Self::Arena(a), Self::Leaf(b)) => a.append_leaf_and_not(b),
            (lhs, rhs) => {
                let mut main = Arena::from_non_empty_plan(lhs);
                let other = Arena::from_non_empty_plan(rhs);
                let left_root = main.root;
                let right_root = main.absorb(other);
                let next_root = if let NodeKind::Difference(orig_left, orig_right) =
                    main.nodes[left_root as usize].kind
                {
                    // REWRITE-INT-DIFF-CHAIN: (A - B) - C -> A - (B | C).
                    let mut union_children = Vec::new();
                    for sub_id in [orig_right, right_root] {
                        if let NodeKind::Any(ref sub) = main.nodes[sub_id as usize].kind {
                            union_children.extend_from_slice(sub);
                        } else {
                            union_children.push(sub_id);
                        }
                    }
                    main.dedup_idempotent_leaves(&mut union_children);
                    let merged_right = main.make_any_node(union_children);
                    main.make_diff_node(orig_left, merged_right)
                } else {
                    main.make_diff_node(left_root, right_root)
                };
                match next_root {
                    Some(root) => {
                        main.root = root;
                        Self::Arena(main)
                    }
                    None => Self::Empty,
                }
            }
        }
    }

    pub(crate) fn xor(self, rhs: Self) -> Self {
        // REWRITE-INT-EMPTY
        if matches!(self, Self::Empty) {
            return rhs;
        }
        if matches!(rhs, Self::Empty) {
            return self;
        }
        match (self, rhs) {
            (Self::Leaf(a), Self::Leaf(b)) if a.identity_key() == b.identity_key() => {
                // REWRITE-INT-SELF
                Self::Empty
            }
            (Self::Arena(a), Self::Leaf(b)) => a.append_leaf_xor(b),
            (Self::Leaf(a), Self::Arena(b)) => b.append_leaf_xor(a),
            (lhs, rhs) => {
                let (mut main, other) = match (lhs, rhs) {
                    (Self::Arena(a), Self::Arena(b)) if b.nodes.len() > a.nodes.len() => (b, a),
                    (l, r) => (Arena::from_non_empty_plan(l), Arena::from_non_empty_plan(r)),
                };
                let left_root = main.root;
                let right_root = main.absorb(other);
                // REWRITE-INT-PARITY-FLATTEN-CANCEL
                let mut children = Vec::new();
                for root_id in [left_root, right_root] {
                    if let NodeKind::Parity(ref sub) = main.nodes[root_id as usize].kind {
                        children.extend_from_slice(sub);
                    } else {
                        children.push(root_id);
                    }
                }
                main.cancel_parity_pairs(&mut children);
                match main.make_parity_node(children) {
                    Some(root) => {
                        main.root = root;
                        Self::Arena(main)
                    }
                    None => Self::Empty,
                }
            }
        }
    }

    pub(crate) fn within_encoded_range(self, lo: W, hi: W) -> Self {
        if lo > hi {
            return Self::Empty;
        }
        let lo_u64 = lo.to_u64();
        let hi_u64 = hi.to_u64();
        let (bounds, envelope) = combine_range(self.bounds(), self.envelope(), lo_u64, hi_u64);
        if bounds.is_empty() {
            return Self::Empty;
        }
        // If existing envelope already fits within [lo, hi], range is a no-op.
        if let Some((e_lo, e_hi)) = self.envelope()
            && lo_u64 <= e_lo
            && e_hi <= hi_u64
        {
            return self;
        }
        match self {
            Self::Empty => Self::Empty,
            Self::Leaf(leaf) => Self::LeafRange {
                leaf,
                lo,
                hi,
                bounds,
                envelope,
            },
            Self::LeafRange {
                leaf,
                lo: prev_lo,
                hi: prev_hi,
                ..
            } => {
                // REWRITE-INT-RANGE-INTERSECT
                Self::LeafRange {
                    leaf,
                    lo: prev_lo.max(lo),
                    hi: prev_hi.min(hi),
                    bounds,
                    envelope,
                }
            }
            Self::Arena(mut arena) => {
                let root_idx = arena.root as usize;
                if let NodeKind::Range {
                    child,
                    lo: prev_lo,
                    hi: prev_hi,
                } = arena.nodes[root_idx].kind
                {
                    // REWRITE-INT-RANGE-INTERSECT
                    let new_lo = prev_lo.max(lo);
                    let new_hi = prev_hi.min(hi);
                    let child_node = &arena.nodes[child as usize];
                    let (new_bounds, new_env) = combine_range(
                        child_node.bounds,
                        child_node.envelope,
                        new_lo.to_u64(),
                        new_hi.to_u64(),
                    );
                    if new_bounds.is_empty() {
                        return Self::Empty;
                    }
                    arena.nodes[root_idx].kind = NodeKind::Range {
                        child,
                        lo: new_lo,
                        hi: new_hi,
                    };
                    arena.nodes[root_idx].bounds = new_bounds;
                    arena.nodes[root_idx].envelope = new_env;
                    return Self::Arena(arena);
                }
                let child = arena.root;
                let cover_estimate = arena.nodes[child as usize].cover_estimate;
                arena.root = arena.push_node(Node {
                    kind: NodeKind::Range { child, lo, hi },
                    bounds,
                    envelope,
                    cover_estimate,
                    best_all_child: 0,
                });
                Self::Arena(arena)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum EvalFrame {
    All {
        node: u32,
        next_child: usize,
    },
    Any {
        node: u32,
        next_child: usize,
    },
    DiffLeft {
        right: u32,
    },
    DiffRight,
    Parity {
        node: u32,
        next_child: usize,
        acc: bool,
    },
}

/// Reusable iterative evaluation stack: inline up to depth 32, spilling to
/// heap only for deeper expressions.
pub(crate) struct EvalScratch {
    inline: [EvalFrame; INLINE_EVAL_DEPTH],
    inline_len: usize,
    spill: Vec<EvalFrame>,
}

impl EvalScratch {
    #[inline]
    pub(crate) fn new() -> Self {
        Self {
            inline: [EvalFrame::DiffRight; INLINE_EVAL_DEPTH],
            inline_len: 0,
            spill: Vec::new(),
        }
    }

    #[inline]
    fn clear(&mut self) {
        self.inline_len = 0;
        self.spill.clear();
    }

    #[inline]
    fn push(&mut self, frame: EvalFrame) {
        if self.inline_len < INLINE_EVAL_DEPTH {
            self.inline[self.inline_len] = frame;
            self.inline_len += 1;
        } else {
            self.spill.push(frame);
        }
    }

    #[inline]
    fn pop(&mut self) -> Option<EvalFrame> {
        if let Some(frame) = self.spill.pop() {
            Some(frame)
        } else if self.inline_len > 0 {
            self.inline_len -= 1;
            Some(self.inline[self.inline_len])
        } else {
            None
        }
    }
}
