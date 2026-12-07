//! Mutable, domain-free kernel: an owning `Box<Node>` B+tree of boundaries
//! with 2-phase deferred-`Drop` updates.
//!
//! [`BoundaryTree<E>`] holds a sorted set of boundaries `E` (a word, or a word
//! and a side bit). Each branch node stores, for each child, the number of
//! boundaries in that child. So the tree gives the rank of a position in
//! one descent, and the rank parity gives membership.
//!
//! Mutations (`toggle` and joint two-path `toggle_pair`) execute in two strict
//! phases:
//!
//! 1. **Phase 1 (read-only planning on `&self`):** performs every `Ord::cmp`,
//!    `Eq::eq`, separator `Clone::clone`, and heap allocation (`Box<Node>` and
//!    bounded `Vec` buffers) without mutating `self`. Any panic in user code
//!    during Phase 1 leaves the tree byte-for-byte in its pre-commit state.
//! 2. **Phase 2 (pure-move commit with zero `Ord`/`Eq`/`Clone` bounds on `E`):**
//!    applies the pre-computed plan by moving elements and nodes only, placing
//!    every displaced boundary, replaced separator, and merged `Box<Node>` into
//!    a pre-reserved deferred `Trash` buffer. `Trash` drops only after all
//!    pointers, ancestor counts, `self.len`, and `starts_inside` finish
//!    updating, so a panicking `Drop` still leaves committed tree state 100%
//!    valid with zero double drops.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::mem;

/// Default number of boundaries in a full leaf.
pub(crate) const LEAF: usize = 64;
/// Default number of children in a full branch node.
pub(crate) const FANOUT: usize = 64;

#[derive(Debug)]
enum Node<E> {
    Leaf(Leaf<E>),
    Branch(Branch<E>),
}

#[derive(Debug)]
struct Leaf<E> {
    keys: Vec<E>,
}

/// `seps[j]` is a lower bound for `children[j + 1]` and an exclusive upper
/// bound for `children[j]`. A separator can be stale after a delete; the bound
/// property still holds, so routing stays correct.
#[derive(Debug)]
#[allow(
    clippy::vec_box,
    reason = "owning Box<Node<E>> children keep node addresses stable and move pointers in O(1)"
)]
struct Branch<E> {
    seps: Vec<E>,
    children: Vec<Box<Node<E>>>,
    counts: Vec<usize>,
}

impl<E: Clone> Node<E> {
    /// Clones a subtree while preserving exact `(F - 1, F, F)` branch buffer
    /// capacities and bounded `<= L` leaf capacities so Phase 2 commits never
    /// allocate or over-grow after `.clone()`.
    fn clone_with_caps(&self, leaf_cap: usize, fanout: usize) -> Self {
        match self {
            Node::Leaf(leaf) => {
                if leaf.keys.is_empty() {
                    return Node::Leaf(Leaf::new_empty());
                }
                let cap = if mem::size_of::<E>() == 0 {
                    0
                } else {
                    leaf.keys.capacity().min(leaf_cap).max(leaf.keys.len())
                };
                let mut keys = Vec::with_capacity(cap);
                keys.extend(leaf.keys.iter().cloned());
                Node::Leaf(Leaf { keys })
            }
            Node::Branch(branch) => {
                let mut out = Branch::with_capacity(fanout);
                out.seps.extend(branch.seps.iter().cloned());
                for child in &branch.children {
                    out.children
                        .push(Box::new(child.clone_with_caps(leaf_cap, fanout)));
                }
                out.counts.extend_from_slice(&branch.counts);
                Node::Branch(out)
            }
        }
    }
}

impl<E> Leaf<E> {
    fn new_empty() -> Self {
        Leaf { keys: Vec::new() }
    }

    fn with_capacity(cap: usize) -> Self {
        Leaf {
            keys: Vec::with_capacity(cap),
        }
    }
}

impl<E> Branch<E> {
    fn with_capacity(fanout: usize) -> Self {
        Branch {
            seps: Vec::with_capacity(fanout - 1),
            children: Vec::with_capacity(fanout),
            counts: Vec::with_capacity(fanout),
        }
    }

    #[inline]
    fn total_count(&self) -> usize {
        self.counts.iter().sum()
    }
}

/// A sorted set of boundaries with rank queries. See the module docs.
///
/// `L` is the leaf capacity and `F` the branch fan-out. Both must be at least 4.
#[allow(
    unreachable_pub,
    reason = "pub-in-priv type used by sealed Density supertrait; module tree is pub(crate)"
)]
#[derive(Debug)]
pub struct BoundaryTree<E, const L: usize = LEAF, const F: usize = FANOUT> {
    root: Box<Node<E>>,
    len: usize,
}

impl<E: Clone, const L: usize, const F: usize> Clone for BoundaryTree<E, L, F> {
    fn clone(&self) -> Self {
        BoundaryTree {
            root: Box::new(self.root.clone_with_caps(L, F)),
            len: self.len,
        }
    }
}

impl<E: Ord + Clone, const L: usize, const F: usize> Default for BoundaryTree<E, L, F> {
    fn default() -> Self {
        Self::new()
    }
}

// ------------------------------------------------------------ Phase 1 types

struct SearchHit {
    path: Vec<usize>,
    pos: usize,
    found: bool,
}

enum LeafOp<E> {
    Single {
        pos: usize,
        found: bool,
        key: E,
    },
    Pair {
        pos_lo: usize,
        found_lo: bool,
        lo: E,
        pos_hi: usize,
        found_hi: bool,
        hi: E,
    },
}

impl<E> LeafOp<E> {
    fn result_len(&self, current_len: usize) -> usize {
        match self {
            LeafOp::Single { found: false, .. } => current_len + 1,
            LeafOp::Single { found: true, .. } => current_len - 1,
            LeafOp::Pair {
                found_lo, found_hi, ..
            } => match (*found_lo, *found_hi) {
                (false, false) => current_len + 2,
                (true, true) => current_len - 2,
                _ => current_len,
            },
        }
    }
}

enum RootLeafPlan<E> {
    InPlace { op: LeafOp<E> },
    Split { op: LeafOp<E>, sep: E },
}

enum ParentLeafEdit<E> {
    InPlace {
        idx: usize,
        op: LeafOp<E>,
    },
    Split {
        idx: usize,
        op: LeafOp<E>,
        sep: E,
    },
    Merge2 {
        left_idx: usize,
        op_left: Option<LeafOp<E>>,
        op_right: Option<LeafOp<E>>,
    },
    Rebalance2 {
        left_idx: usize,
        op_left: Option<LeafOp<E>>,
        op_right: Option<LeafOp<E>>,
        new_sep: E,
    },
    Merge3 {
        op_0: LeafOp<E>,
        op_2: LeafOp<E>,
    },
    Rebalance3 {
        op_0: LeafOp<E>,
        op_2: LeafOp<E>,
        new_sep: E,
    },
}

impl<E> ParentLeafEdit<E> {
    fn may_split_branch(&self) -> bool {
        matches!(self, ParentLeafEdit::Split { .. })
    }

    fn may_underflow_branch(&self) -> bool {
        matches!(
            self,
            ParentLeafEdit::Merge2 { .. }
                | ParentLeafEdit::Merge3 { .. }
                | ParentLeafEdit::Rebalance3 { .. }
        )
    }

    fn is_in_place(&self) -> bool {
        matches!(self, ParentLeafEdit::InPlace { .. })
    }
}

enum CommitPlan<E> {
    /// Two equal keys cancelled out: no structural mutation, just defer-drop inputs.
    NoOp { drop_a: E, drop_b: E },
    RootLeaf {
        plan: RootLeafPlan<E>,
        len_delta: isize,
    },
    SingleParent {
        parent_path: Vec<usize>,
        edit: ParentLeafEdit<E>,
        len_delta: isize,
    },
    SameParentDisjoint {
        parent_path: Vec<usize>,
        edit_lo: ParentLeafEdit<E>,
        edit_hi: ParentLeafEdit<E>,
        len_delta: isize,
    },
    TwoParents {
        parent_path_lo: Vec<usize>,
        edit_lo: ParentLeafEdit<E>,
        parent_path_hi: Vec<usize>,
        edit_hi: ParentLeafEdit<E>,
        len_delta: isize,
    },
}

/// Deferred-drop staging buffer. Every displaced boundary `E`, removed or
/// replaced separator, and merged/collapsed `Box<Node<E>>` is moved here during
/// Phase 2 and dropped only after the tree commit completes.
#[allow(
    clippy::vec_box,
    reason = "deferred-drop owning Box<Node<E>> trash buffer"
)]
struct Trash<E> {
    keys: Vec<E>,
    nodes: Vec<Box<Node<E>>>,
}

impl<E> Trash<E> {
    fn with_capacity(keys_cap: usize, nodes_cap: usize) -> Self {
        Trash {
            keys: Vec::with_capacity(keys_cap),
            nodes: Vec::with_capacity(nodes_cap),
        }
    }
}

/// All heap buffers required by Phase 2, pre-allocated during Phase 1 so Phase 2
/// never allocates and never triggers user `Drop` before commit completes.
#[allow(
    clippy::vec_box,
    reason = "pre-allocated owning Box<Node<E>> pools and branch staging buffers"
)]
struct CommitCtx<E> {
    free_key_bufs: Vec<Vec<E>>,
    free_leaves: Vec<Box<Node<E>>>,
    free_branches: Vec<Box<Node<E>>>,
    scratch_keys: Vec<E>,
    scratch_seps: Vec<E>,
    scratch_children: Vec<Box<Node<E>>>,
    scratch_counts: Vec<usize>,
    rebal_seps: Vec<E>,
    rebal_children: Vec<Box<Node<E>>>,
    rebal_counts: Vec<usize>,
    trash: Trash<E>,
}

impl<E> CommitCtx<E> {
    fn for_plan<const L: usize, const F: usize>(plan: &CommitPlan<E>, depth: usize) -> Self {
        match plan {
            CommitPlan::NoOp { .. } => CommitCtx {
                free_key_bufs: Vec::new(),
                free_leaves: Vec::new(),
                free_branches: Vec::new(),
                scratch_keys: Vec::new(),
                scratch_seps: Vec::new(),
                scratch_children: Vec::new(),
                scratch_counts: Vec::new(),
                rebal_seps: Vec::new(),
                rebal_children: Vec::new(),
                rebal_counts: Vec::new(),
                trash: Trash::with_capacity(2, 0),
            },
            CommitPlan::RootLeaf { plan: rplan, .. } => {
                let splits = matches!(rplan, RootLeafPlan::Split { .. });
                let key_buf_count = if splits { 2 } else { 1 };
                let mut free_key_bufs = Vec::with_capacity(key_buf_count);
                for _ in 0..key_buf_count {
                    free_key_bufs.push(Vec::with_capacity(L));
                }
                let free_leaves = if splits {
                    vec![Box::new(Node::Leaf(Leaf::with_capacity(L)))]
                } else {
                    Vec::new()
                };
                let free_branches = if splits {
                    vec![Box::new(Node::Branch(Branch::with_capacity(F)))]
                } else {
                    Vec::new()
                };
                CommitCtx {
                    free_key_bufs,
                    free_leaves,
                    free_branches,
                    scratch_keys: Vec::with_capacity(L + 2),
                    scratch_seps: Vec::new(),
                    scratch_children: Vec::new(),
                    scratch_counts: Vec::new(),
                    rebal_seps: Vec::new(),
                    rebal_children: Vec::new(),
                    rebal_counts: Vec::new(),
                    trash: Trash::with_capacity(4, 0),
                }
            }
            CommitPlan::SingleParent { edit, .. } => {
                let may_split = edit.may_split_branch();
                let may_underflow = edit.may_underflow_branch();
                let need_branch_scratch = !edit.is_in_place();
                Self::allocate_branch_ctx::<L, F>(
                    depth,
                    usize::from(may_split),
                    if matches!(
                        edit,
                        ParentLeafEdit::Split { .. }
                            | ParentLeafEdit::Rebalance2 { .. }
                            | ParentLeafEdit::Rebalance3 { .. }
                    ) {
                        2
                    } else {
                        1
                    },
                    may_split,
                    may_underflow,
                    need_branch_scratch,
                    matches!(
                        edit,
                        ParentLeafEdit::Merge3 { .. } | ParentLeafEdit::Rebalance3 { .. }
                    ),
                )
            }
            CommitPlan::SameParentDisjoint {
                edit_lo, edit_hi, ..
            }
            | CommitPlan::TwoParents {
                edit_lo, edit_hi, ..
            } => {
                let split_leaves = usize::from(edit_lo.may_split_branch())
                    + usize::from(edit_hi.may_split_branch());
                let may_split = split_leaves > 0;
                let may_underflow =
                    edit_lo.may_underflow_branch() || edit_hi.may_underflow_branch();
                let need_branch_scratch = true;
                Self::allocate_branch_ctx::<L, F>(
                    depth,
                    split_leaves,
                    4,
                    may_split,
                    may_underflow,
                    need_branch_scratch,
                    false,
                )
            }
        }
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "internal pre-allocation sizing derived directly from CommitPlan"
    )]
    fn allocate_branch_ctx<const L: usize, const F: usize>(
        depth: usize,
        split_leaves: usize,
        key_buf_count: usize,
        may_split: bool,
        may_underflow: bool,
        need_branch_scratch: bool,
        three_leaf_group: bool,
    ) -> Self {
        let mut free_key_bufs = Vec::with_capacity(key_buf_count);
        for _ in 0..key_buf_count {
            free_key_bufs.push(Vec::with_capacity(L));
        }
        let mut free_leaves = Vec::with_capacity(split_leaves);
        for _ in 0..split_leaves {
            free_leaves.push(Box::new(Node::Leaf(Leaf::with_capacity(L))));
        }
        let branch_pool_count = if may_split { 2 * depth + 2 } else { 0 };
        let mut free_branches = Vec::with_capacity(branch_pool_count);
        for _ in 0..branch_pool_count {
            free_branches.push(Box::new(Node::Branch(Branch::with_capacity(F))));
        }
        let scratch_key_cap = if three_leaf_group { 3 * L } else { 2 * L + 2 };
        let scratch_branch_cap = if need_branch_scratch { F + 3 } else { 0 };
        let rebal_cap = if may_underflow { 2 * F + 2 } else { 0 };
        let trash_nodes_cap = if may_underflow { 2 * depth + 4 } else { 0 };
        CommitCtx {
            free_key_bufs,
            free_leaves,
            free_branches,
            scratch_keys: Vec::with_capacity(scratch_key_cap),
            scratch_seps: Vec::with_capacity(scratch_branch_cap),
            scratch_children: Vec::with_capacity(scratch_branch_cap),
            scratch_counts: Vec::with_capacity(scratch_branch_cap),
            rebal_seps: Vec::with_capacity(rebal_cap),
            rebal_children: Vec::with_capacity(rebal_cap),
            rebal_counts: Vec::with_capacity(rebal_cap),
            trash: Trash::with_capacity(8, trash_nodes_cap),
        }
    }
}

enum BranchDelta<E> {
    Same {
        count: usize,
    },
    Underflow {
        count: usize,
    },
    Split {
        left_count: usize,
        sep: E,
        right: Box<Node<E>>,
        right_count: usize,
    },
}

// ------------------------------------------------------ Phase 1 (Ord + Clone)

impl<E: Ord + Clone, const L: usize, const F: usize> BoundaryTree<E, L, F> {
    const CHECK: () = assert!(
        L >= 4 && F >= 4,
        "leaf capacity and fan-out must be at least 4"
    );

    /// An empty tree.
    ///
    /// The build fails if `L` or `F` is less than 4.
    pub(crate) fn new() -> Self {
        let () = Self::CHECK;
        BoundaryTree {
            root: Box::new(Node::Leaf(Leaf::new_empty())),
            len: 0,
        }
    }

    /// Builds from strictly increasing boundaries in O(n). Every leaf and
    /// branch node gets at least half of its capacity and never exceeds `L`/`F`.
    pub(crate) fn from_sorted(keys: impl IntoIterator<Item = E>) -> Self {
        let () = Self::CHECK;
        let keys: Vec<E> = keys.into_iter().collect();
        debug_assert!(
            keys.windows(2).all(|w| w[0] < w[1]),
            "boundaries must be strictly increasing"
        );
        let len = keys.len();
        if len == 0 {
            return Self::new();
        }
        if len <= L {
            let mut leaf = Vec::with_capacity(len);
            leaf.extend(keys);
            return BoundaryTree {
                root: Box::new(Node::Leaf(Leaf { keys: leaf })),
                len,
            };
        }
        // Level of (node, smallest key, count).
        let mut level: Vec<(Box<Node<E>>, E, usize)> = Vec::new();
        let mut it = keys.into_iter();
        for size in even_sizes(len, L) {
            let mut leaf = Vec::with_capacity(L);
            leaf.extend(it.by_ref().take(size));
            let min = leaf[0].clone();
            level.push((Box::new(Node::Leaf(Leaf { keys: leaf })), min, size));
        }
        while level.len() > 1 {
            let mut next = Vec::new();
            let mut it = level.into_iter();
            for size in even_sizes(it.len(), F) {
                let mut branch = Branch::with_capacity(F);
                let mut group_min: Option<E> = None;
                let mut total = 0usize;
                for (node, min, count) in it.by_ref().take(size) {
                    if group_min.is_none() {
                        group_min = Some(min);
                    } else {
                        branch.seps.push(min);
                    }
                    branch.children.push(node);
                    branch.counts.push(count);
                    total += count;
                }
                next.push((
                    Box::new(Node::Branch(branch)),
                    group_min.expect("even_sizes yields non-empty groups"),
                    total,
                ));
            }
            level = next;
        }
        let (root, _, _) = level.pop().expect("non-empty level");
        BoundaryTree { root, len }
    }

    /// Number of boundaries `<= key`.
    #[cfg(test)]
    #[inline]
    pub(crate) fn rank_le(&self, key: &E) -> usize {
        self.rank_by(|e| e <= key)
    }

    /// Removes `e` if present, adds it if absent. Returns `true` if it added.
    ///
    /// 2-phase deferred-`Drop`: any panic in `Ord`, `Eq`, or `Clone` leaves
    /// `self` unchanged; any panic in `Drop` of displaced elements leaves the
    /// committed tree structurally valid with zero double drops.
    pub(crate) fn toggle(&mut self, e: E) -> bool {
        let (added, plan, depth) = self.plan_single(e);
        let ctx = CommitCtx::for_plan::<L, F>(&plan, depth);
        self.commit_plan(plan, ctx);
        added
    }

    /// Atomically toggles both `a` and `b` in one 2-phase deferred-`Drop`
    /// commit. If `a == b`, the two toggles cancel with no mutation to `self`.
    pub(crate) fn toggle_pair(&mut self, a: E, b: E) {
        let (plan, depth) = self.plan_pair(a, b);
        let ctx = CommitCtx::for_plan::<L, F>(&plan, depth);
        self.commit_plan(plan, ctx);
    }

    /// The boundaries in increasing order.
    pub(crate) fn to_vec(&self) -> Vec<E> {
        let mut out = Vec::with_capacity(self.len);
        self.for_each(|e| out.push(e.clone()));
        out
    }

    // ------------------------------------------------- Phase 1 read-only planners

    fn search(&self, key: &E) -> SearchHit {
        let mut path = Vec::new();
        let mut node = self.root.as_ref();
        loop {
            match node {
                Node::Leaf(leaf) => {
                    let pos = leaf.keys.partition_point(|k| k < key);
                    let found = pos < leaf.keys.len() && leaf.keys[pos] == *key;
                    return SearchHit { path, pos, found };
                }
                Node::Branch(branch) => {
                    let i = branch.seps.partition_point(|s| s <= key);
                    path.push(i);
                    node = branch.children[i].as_ref();
                }
            }
        }
    }

    fn branch_at(&self, path: &[usize]) -> &Branch<E> {
        let mut node = self.root.as_ref();
        for &idx in path {
            match node {
                Node::Branch(branch) => node = branch.children[idx].as_ref(),
                Node::Leaf(_) => unreachable!("path descended past a leaf"),
            }
        }
        match node {
            Node::Branch(branch) => branch,
            Node::Leaf(_) => unreachable!("expected a branch at parent path"),
        }
    }

    fn root_leaf(&self) -> &Leaf<E> {
        match self.root.as_ref() {
            Node::Leaf(leaf) => leaf,
            Node::Branch(_) => unreachable!("expected root leaf at depth 0"),
        }
    }

    fn leaf_child(branch: &Branch<E>, idx: usize) -> &Leaf<E> {
        match branch.children[idx].as_ref() {
            Node::Leaf(leaf) => leaf,
            Node::Branch(_) => unreachable!("expected leaf child of leaf-parent branch"),
        }
    }

    fn plan_single(&self, e: E) -> (bool, CommitPlan<E>, usize) {
        let hit = self.search(&e);
        let added = !hit.found;
        let len_delta: isize = if added { 1 } else { -1 };
        let depth = hit.path.len();
        let op = LeafOp::Single {
            pos: hit.pos,
            found: hit.found,
            key: e,
        };
        if depth == 0 {
            let leaf = self.root_leaf();
            let plan = plan_root_leaf::<E, L>(&leaf.keys, op);
            return (added, CommitPlan::RootLeaf { plan, len_delta }, 0);
        }
        let parent_path = hit.path[..depth - 1].to_vec();
        let child_idx = hit.path[depth - 1];
        let parent = self.branch_at(&parent_path);
        let sib_idx = if child_idx > 0 { child_idx - 1 } else { 1 };
        let edit = plan_single_leaf_in_parent::<E, L>(parent, child_idx, sib_idx, op);
        (
            added,
            CommitPlan::SingleParent {
                parent_path,
                edit,
                len_delta,
            },
            depth,
        )
    }

    fn plan_pair(&self, a: E, b: E) -> (CommitPlan<E>, usize) {
        let (lo, hi) = match a.cmp(&b) {
            Ordering::Equal => {
                return (
                    CommitPlan::NoOp {
                        drop_a: a,
                        drop_b: b,
                    },
                    0,
                );
            }
            Ordering::Less => (a, b),
            Ordering::Greater => (b, a),
        };
        let hit_lo = self.search(&lo);
        let hit_hi = self.search(&hi);
        let depth = hit_lo.path.len();
        debug_assert_eq!(depth, hit_hi.path.len());
        let len_delta: isize =
            (if hit_lo.found { -1 } else { 1 }) + (if hit_hi.found { -1 } else { 1 });

        if depth == 0 {
            let leaf = self.root_leaf();
            let op = LeafOp::Pair {
                pos_lo: hit_lo.pos,
                found_lo: hit_lo.found,
                lo,
                pos_hi: hit_hi.pos,
                found_hi: hit_hi.found,
                hi,
            };
            let plan = plan_root_leaf::<E, L>(&leaf.keys, op);
            return (CommitPlan::RootLeaf { plan, len_delta }, 0);
        }

        // Same leaf inside a multi-level tree.
        if hit_lo.path == hit_hi.path {
            let parent_path = hit_lo.path[..depth - 1].to_vec();
            let child_idx = hit_lo.path[depth - 1];
            let parent = self.branch_at(&parent_path);
            let sib_idx = if child_idx > 0 { child_idx - 1 } else { 1 };
            let op = LeafOp::Pair {
                pos_lo: hit_lo.pos,
                found_lo: hit_lo.found,
                lo,
                pos_hi: hit_hi.pos,
                found_hi: hit_hi.found,
                hi,
            };
            let edit = plan_single_leaf_in_parent::<E, L>(parent, child_idx, sib_idx, op);
            return (
                CommitPlan::SingleParent {
                    parent_path,
                    edit,
                    len_delta,
                },
                depth,
            );
        }

        let parent_path_lo = hit_lo.path[..depth - 1].to_vec();
        let parent_path_hi = hit_hi.path[..depth - 1].to_vec();
        let i_lo = hit_lo.path[depth - 1];
        let i_hi = hit_hi.path[depth - 1];
        let op_lo = LeafOp::Single {
            pos: hit_lo.pos,
            found: hit_lo.found,
            key: lo,
        };
        let op_hi = LeafOp::Single {
            pos: hit_hi.pos,
            found: hit_hi.found,
            key: hi,
        };

        // Different leaf-parent branches: completely disjoint leaf neighborhoods.
        if parent_path_lo != parent_path_hi {
            let parent_lo = self.branch_at(&parent_path_lo);
            let parent_hi = self.branch_at(&parent_path_hi);
            let sib_lo = if i_lo > 0 { i_lo - 1 } else { 1 };
            let sib_hi = if i_hi > 0 { i_hi - 1 } else { 1 };
            let edit_lo = plan_single_leaf_in_parent::<E, L>(parent_lo, i_lo, sib_lo, op_lo);
            let edit_hi = plan_single_leaf_in_parent::<E, L>(parent_hi, i_hi, sib_hi, op_hi);
            return (
                CommitPlan::TwoParents {
                    parent_path_lo,
                    edit_lo,
                    parent_path_hi,
                    edit_hi,
                    len_delta,
                },
                depth,
            );
        }

        // Same leaf-parent branch, distinct leaves `i_lo < i_hi`.
        self.plan_same_parent_distinct_leaves(
            parent_path_lo,
            i_lo,
            op_lo,
            i_hi,
            op_hi,
            len_delta,
            depth,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal helper passing pre-resolved same-parent pair indices and ops"
    )]
    fn plan_same_parent_distinct_leaves(
        &self,
        parent_path: Vec<usize>,
        i_lo: usize,
        op_lo: LeafOp<E>,
        i_hi: usize,
        op_hi: LeafOp<E>,
        len_delta: isize,
        depth: usize,
    ) -> (CommitPlan<E>, usize) {
        debug_assert!(i_lo < i_hi);
        let parent = self.branch_at(&parent_path);
        let child_count = parent.children.len();
        let leaf_lo = Self::leaf_child(parent, i_lo);
        let leaf_hi = Self::leaf_child(parent, i_hi);
        let new_lo = op_lo.result_len(leaf_lo.keys.len());
        let new_hi = op_hi.result_len(leaf_hi.keys.len());

        // Case 3b: adjacent siblings `(i_lo, i_lo + 1)`.
        if i_hi == i_lo + 1 {
            if new_lo < L / 2 || new_hi < L / 2 {
                let edit = plan_two_adjacent_leaves::<E, L>(
                    &leaf_lo.keys,
                    Some(op_lo),
                    &leaf_hi.keys,
                    Some(op_hi),
                    i_lo,
                );
                return (
                    CommitPlan::SingleParent {
                        parent_path,
                        edit,
                        len_delta,
                    },
                    depth,
                );
            }
            let edit_lo = plan_non_underflowing_leaf::<E, L>(&leaf_lo.keys, i_lo, op_lo);
            let edit_hi = plan_non_underflowing_leaf::<E, L>(&leaf_hi.keys, i_hi, op_hi);
            return (
                CommitPlan::SameParentDisjoint {
                    parent_path,
                    edit_lo,
                    edit_hi,
                    len_delta,
                },
                depth,
            );
        }

        // Case 3c: 3-child parent with `i_lo == 0` and `i_hi == 2`.
        if i_lo == 0 && i_hi == 2 && child_count == 3 {
            return plan_three_child_outer_pair::<E, L>(
                parent,
                parent_path,
                op_lo,
                op_hi,
                new_lo,
                new_hi,
                len_delta,
                depth,
            );
        }

        // Case 3a: disjoint sibling pairs within the same parent.
        let sib_lo = if i_lo > 0 { i_lo - 1 } else { 1 };
        let sib_hi = if i_lo == 0 && i_hi == 2 { 3 } else { i_hi - 1 };
        let edit_lo = plan_single_leaf_in_parent::<E, L>(parent, i_lo, sib_lo, op_lo);
        let edit_hi = plan_single_leaf_in_parent::<E, L>(parent, i_hi, sib_hi, op_hi);
        (
            CommitPlan::SameParentDisjoint {
                parent_path,
                edit_lo,
                edit_hi,
                len_delta,
            },
            depth,
        )
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal planner for the 3-child outer-pair case"
)]
fn plan_three_child_outer_pair<E: Ord + Clone, const L: usize>(
    parent: &Branch<E>,
    parent_path: Vec<usize>,
    op_lo: LeafOp<E>,
    op_hi: LeafOp<E>,
    new_lo: usize,
    new_hi: usize,
    len_delta: isize,
    depth: usize,
) -> (CommitPlan<E>, usize) {
    let Node::Leaf(leaf_lo) = parent.children[0].as_ref() else {
        unreachable!("expected leaf 0");
    };
    let Node::Leaf(leaf_mid) = parent.children[1].as_ref() else {
        unreachable!("expected leaf 1");
    };
    let Node::Leaf(leaf_hi) = parent.children[2].as_ref() else {
        unreachable!("expected leaf 2");
    };
    if new_lo < L / 2 && new_hi < L / 2 {
        let total = new_lo + leaf_mid.keys.len() + new_hi;
        let edit = if total <= L {
            ParentLeafEdit::Merge3 {
                op_0: op_lo,
                op_2: op_hi,
            }
        } else {
            let mid = total / 2;
            let new_sep = triple_elem_at(
                &leaf_lo.keys,
                &op_lo,
                &leaf_mid.keys,
                &leaf_hi.keys,
                &op_hi,
                mid,
            )
            .clone();
            ParentLeafEdit::Rebalance3 {
                op_0: op_lo,
                op_2: op_hi,
                new_sep,
            }
        };
        return (
            CommitPlan::SingleParent {
                parent_path,
                edit,
                len_delta,
            },
            depth,
        );
    }
    let (edit_lo, edit_hi) = if new_lo < L / 2 {
        (
            plan_single_leaf_in_parent::<E, L>(parent, 0, 1, op_lo),
            plan_non_underflowing_leaf::<E, L>(&leaf_hi.keys, 2, op_hi),
        )
    } else if new_hi < L / 2 {
        (
            plan_non_underflowing_leaf::<E, L>(&leaf_lo.keys, 0, op_lo),
            plan_single_leaf_in_parent::<E, L>(parent, 2, 1, op_hi),
        )
    } else {
        (
            plan_non_underflowing_leaf::<E, L>(&leaf_lo.keys, 0, op_lo),
            plan_non_underflowing_leaf::<E, L>(&leaf_hi.keys, 2, op_hi),
        )
    };
    (
        CommitPlan::SameParentDisjoint {
            parent_path,
            edit_lo,
            edit_hi,
            len_delta,
        },
        depth,
    )
}

fn plan_root_leaf<E: Clone, const L: usize>(keys: &[E], op: LeafOp<E>) -> RootLeafPlan<E> {
    let new_len = op.result_len(keys.len());
    if new_len <= L {
        RootLeafPlan::InPlace { op }
    } else {
        let mid = new_len / 2;
        let sep = leaf_elem_at(keys, &op, mid).clone();
        RootLeafPlan::Split { op, sep }
    }
}

fn plan_non_underflowing_leaf<E: Clone, const L: usize>(
    keys: &[E],
    idx: usize,
    op: LeafOp<E>,
) -> ParentLeafEdit<E> {
    let new_len = op.result_len(keys.len());
    if new_len <= L {
        ParentLeafEdit::InPlace { idx, op }
    } else {
        let mid = new_len / 2;
        let sep = leaf_elem_at(keys, &op, mid).clone();
        ParentLeafEdit::Split { idx, op, sep }
    }
}

fn plan_single_leaf_in_parent<E: Clone, const L: usize>(
    parent: &Branch<E>,
    idx: usize,
    sib_idx: usize,
    op: LeafOp<E>,
) -> ParentLeafEdit<E> {
    let leaf = match parent.children[idx].as_ref() {
        Node::Leaf(leaf) => leaf,
        Node::Branch(_) => unreachable!("expected leaf child"),
    };
    let new_len = op.result_len(leaf.keys.len());
    if new_len > L {
        let mid = new_len / 2;
        let sep = leaf_elem_at(&leaf.keys, &op, mid).clone();
        return ParentLeafEdit::Split { idx, op, sep };
    }
    if new_len >= L / 2 {
        return ParentLeafEdit::InPlace { idx, op };
    }
    let sib = match parent.children[sib_idx].as_ref() {
        Node::Leaf(sib) => sib,
        Node::Branch(_) => unreachable!("expected leaf sibling"),
    };
    if idx < sib_idx {
        debug_assert_eq!(sib_idx, idx + 1);
        plan_two_adjacent_leaves::<E, L>(&leaf.keys, Some(op), &sib.keys, None, idx)
    } else {
        debug_assert_eq!(idx, sib_idx + 1);
        plan_two_adjacent_leaves::<E, L>(&sib.keys, None, &leaf.keys, Some(op), sib_idx)
    }
}

fn plan_two_adjacent_leaves<E: Clone, const L: usize>(
    left_keys: &[E],
    op_left: Option<LeafOp<E>>,
    right_keys: &[E],
    op_right: Option<LeafOp<E>>,
    left_idx: usize,
) -> ParentLeafEdit<E> {
    let left_len = op_left
        .as_ref()
        .map_or(left_keys.len(), |op| op.result_len(left_keys.len()));
    let right_len = op_right
        .as_ref()
        .map_or(right_keys.len(), |op| op.result_len(right_keys.len()));
    let total = left_len + right_len;
    if total <= L {
        ParentLeafEdit::Merge2 {
            left_idx,
            op_left,
            op_right,
        }
    } else {
        let mid = total / 2;
        let new_sep = if mid < left_len {
            opt_leaf_elem_at(left_keys, op_left.as_ref(), mid).clone()
        } else {
            opt_leaf_elem_at(right_keys, op_right.as_ref(), mid - left_len).clone()
        };
        ParentLeafEdit::Rebalance2 {
            left_idx,
            op_left,
            op_right,
            new_sep,
        }
    }
}

fn opt_leaf_elem_at<'a, E>(keys: &'a [E], op: Option<&'a LeafOp<E>>, target: usize) -> &'a E {
    match op {
        Some(op) => leaf_elem_at(keys, op, target),
        None => &keys[target],
    }
}

fn triple_elem_at<'a, E>(
    keys0: &'a [E],
    op0: &'a LeafOp<E>,
    keys1: &'a [E],
    keys2: &'a [E],
    op2: &'a LeafOp<E>,
    target: usize,
) -> &'a E {
    let len0 = op0.result_len(keys0.len());
    if target < len0 {
        return leaf_elem_at(keys0, op0, target);
    }
    let rem = target - len0;
    if rem < keys1.len() {
        return &keys1[rem];
    }
    leaf_elem_at(keys2, op2, rem - keys1.len())
}

/// Returns a reference to the `target`-th element in the conceptual post-op
/// sequence of `keys`, without mutating or cloning anything.
fn leaf_elem_at<'a, E>(keys: &'a [E], op: &'a LeafOp<E>, target: usize) -> &'a E {
    match op {
        LeafOp::Single { pos, found, key } => {
            if *found {
                if target < *pos {
                    &keys[target]
                } else {
                    &keys[target + 1]
                }
            } else {
                match target.cmp(pos) {
                    Ordering::Less => &keys[target],
                    Ordering::Equal => key,
                    Ordering::Greater => &keys[target - 1],
                }
            }
        }
        LeafOp::Pair {
            pos_lo,
            found_lo,
            lo,
            pos_hi,
            found_hi,
            hi,
        } => {
            let mut cursor = 0usize;
            for i in 0..=keys.len() {
                if !*found_lo && i == *pos_lo {
                    if cursor == target {
                        return lo;
                    }
                    cursor += 1;
                }
                if !*found_hi && i == *pos_hi {
                    if cursor == target {
                        return hi;
                    }
                    cursor += 1;
                }
                if i < keys.len() {
                    let removed = (*found_lo && i == *pos_lo) || (*found_hi && i == *pos_hi);
                    if !removed {
                        if cursor == target {
                            return &keys[i];
                        }
                        cursor += 1;
                    }
                }
            }
            unreachable!("target index out of bounds for planned leaf sequence")
        }
    }
}

// -------------------------------------------- Phase 2 & bound-free operations
//
// ZERO trait bounds on `E`: Rust's type checker proves statically that nothing
// in this `impl` block can invoke `Ord`, `Eq`, or `Clone` on `E`.

impl<E, const L: usize, const F: usize> BoundaryTree<E, L, F> {
    /// The number of boundaries.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// `true` if the tree has no boundaries.
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of boundaries for which `before` is true. `before` must be
    /// true on a prefix of the sorted boundaries and false after it.
    #[inline]
    pub(crate) fn rank_by(&self, before: impl Fn(&E) -> bool) -> usize {
        let mut node = self.root.as_ref();
        let mut rank = 0;
        loop {
            match node {
                Node::Leaf(leaf) => return rank + leaf.keys.partition_point(&before),
                Node::Branch(branch) => {
                    let i = branch.seps.partition_point(&before);
                    rank += branch.counts[..i].iter().sum::<usize>();
                    node = branch.children[i].as_ref();
                }
            }
        }
    }

    /// Calls `f` on every boundary in increasing order.
    pub(crate) fn for_each(&self, mut f: impl FnMut(&E)) {
        visit_node(self.root.as_ref(), &mut f);
    }

    /// Bytes of heap memory: owned nodes plus their live buffers.
    pub(crate) fn heap_bytes(&self) -> usize {
        node_heap_bytes(self.root.as_ref())
    }

    /// Height of the tree: 1 for a single leaf.
    #[cfg(test)]
    pub(crate) fn height(&self) -> usize {
        let mut node = self.root.as_ref();
        let mut h = 1;
        while let Node::Branch(branch) = node {
            node = branch.children[0].as_ref();
            h += 1;
        }
        h
    }

    /// Executes a pre-validated Phase 1 plan by moving keys and nodes only,
    /// deferring all drops into `ctx.trash` until `self` is fully committed.
    /// Returns `ctx` so a caller (`RawTreeSet`) can also update its own flags
    /// (e.g. `starts_inside`) before `ctx.trash` is dropped.
    fn commit_plan_deferred(&mut self, plan: CommitPlan<E>, mut ctx: CommitCtx<E>) -> CommitCtx<E> {
        match plan {
            CommitPlan::NoOp { drop_a, drop_b } => {
                ctx.trash.keys.push(drop_a);
                ctx.trash.keys.push(drop_b);
            }
            CommitPlan::RootLeaf {
                plan: rplan,
                len_delta,
            } => {
                self.commit_root_leaf(rplan, &mut ctx);
                self.len = self
                    .len
                    .checked_add_signed(len_delta)
                    .expect("length stays non-negative");
            }
            CommitPlan::SingleParent {
                parent_path,
                edit,
                len_delta,
            } => {
                let delta = commit_single_parent::<E, L, F>(
                    self.root.as_mut(),
                    &parent_path,
                    edit,
                    &mut ctx,
                );
                self.finish_root_delta(delta, &mut ctx);
                self.len = self
                    .len
                    .checked_add_signed(len_delta)
                    .expect("length stays non-negative");
            }
            CommitPlan::SameParentDisjoint {
                parent_path,
                edit_lo,
                edit_hi,
                len_delta,
            } => {
                let delta = commit_same_parent_disjoint::<E, L, F>(
                    self.root.as_mut(),
                    &parent_path,
                    edit_lo,
                    edit_hi,
                    &mut ctx,
                );
                self.finish_root_delta(delta, &mut ctx);
                self.len = self
                    .len
                    .checked_add_signed(len_delta)
                    .expect("length stays non-negative");
            }
            CommitPlan::TwoParents {
                parent_path_lo,
                edit_lo,
                parent_path_hi,
                edit_hi,
                len_delta,
            } => {
                let delta = commit_two_parents::<E, L, F>(
                    self.root.as_mut(),
                    &parent_path_lo,
                    edit_lo,
                    &parent_path_hi,
                    edit_hi,
                    &mut ctx,
                );
                self.finish_root_delta(delta, &mut ctx);
                self.len = self
                    .len
                    .checked_add_signed(len_delta)
                    .expect("length stays non-negative");
            }
        }
        debug_assert!(ctx.scratch_keys.is_empty());
        debug_assert!(ctx.scratch_seps.is_empty());
        debug_assert!(ctx.scratch_children.is_empty());
        debug_assert_eq!(ctx.scratch_counts.len(), 0);
        debug_assert!(ctx.rebal_seps.is_empty());
        debug_assert!(ctx.rebal_children.is_empty());
        debug_assert_eq!(ctx.rebal_counts.len(), 0);
        ctx
    }

    fn commit_plan(&mut self, plan: CommitPlan<E>, ctx: CommitCtx<E>) {
        let trash_ctx = self.commit_plan_deferred(plan, ctx);
        drop(trash_ctx);
    }

    fn commit_root_leaf(&mut self, plan: RootLeafPlan<E>, ctx: &mut CommitCtx<E>) {
        match plan {
            RootLeafPlan::InPlace { op } => {
                let Node::Leaf(leaf) = self.root.as_mut() else {
                    unreachable!("expected root leaf");
                };
                drain_leaf_op(&mut leaf.keys, op, &mut ctx.scratch_keys, &mut ctx.trash);
                if ctx.scratch_keys.is_empty() {
                    // Release empty root buffer immediately; old `leaf.keys` is already empty.
                    leaf.keys = Vec::new();
                } else {
                    let mut buf = ctx.free_key_bufs.pop().expect("pre-allocated key buf");
                    buf.append(&mut ctx.scratch_keys);
                    leaf.keys = buf;
                }
            }
            RootLeafPlan::Split { op, sep } => {
                let (left_count, right_count, right_leaf) = {
                    let Node::Leaf(leaf) = self.root.as_mut() else {
                        unreachable!("expected root leaf");
                    };
                    drain_leaf_op(&mut leaf.keys, op, &mut ctx.scratch_keys, &mut ctx.trash);
                    let total = ctx.scratch_keys.len();
                    let mid = total / 2;
                    let mut left_buf = ctx.free_key_bufs.pop().expect("pre-allocated left buf");
                    let mut right_buf = ctx.free_key_bufs.pop().expect("pre-allocated right buf");
                    left_buf.extend(ctx.scratch_keys.drain(..mid));
                    right_buf.append(&mut ctx.scratch_keys);
                    leaf.keys = left_buf;
                    let mut right_node = ctx.free_leaves.pop().expect("pre-allocated leaf");
                    let Node::Leaf(rleaf) = right_node.as_mut() else {
                        unreachable!("free_leaves holds leaves");
                    };
                    rleaf.keys = right_buf;
                    (mid, total - mid, right_node)
                };
                let new_root = ctx.free_branches.pop().expect("pre-allocated root branch");
                let old_root = mem::replace(&mut self.root, new_root);
                let Node::Branch(root_branch) = self.root.as_mut() else {
                    unreachable!("free_branches holds branches");
                };
                root_branch.seps.push(sep);
                root_branch.children.push(old_root);
                root_branch.children.push(right_leaf);
                root_branch.counts.push(left_count);
                root_branch.counts.push(right_count);
            }
        }
    }

    fn finish_root_delta(&mut self, delta: BranchDelta<E>, ctx: &mut CommitCtx<E>) {
        match delta {
            BranchDelta::Split {
                left_count,
                sep,
                right,
                right_count,
            } => {
                let new_root = ctx.free_branches.pop().expect("pre-allocated root branch");
                let old_root = mem::replace(&mut self.root, new_root);
                let Node::Branch(root_branch) = self.root.as_mut() else {
                    unreachable!("free_branches holds branches");
                };
                root_branch.seps.push(sep);
                root_branch.children.push(old_root);
                root_branch.children.push(right);
                root_branch.counts.push(left_count);
                root_branch.counts.push(right_count);
            }
            BranchDelta::Same { .. } | BranchDelta::Underflow { .. } => {
                let collapse = matches!(
                    self.root.as_ref(),
                    Node::Branch(branch) if branch.children.len() == 1
                );
                if collapse {
                    let sole = match self.root.as_mut() {
                        Node::Branch(branch) => {
                            branch.counts.clear();
                            branch.children.pop().expect("branch had 1 child")
                        }
                        Node::Leaf(_) => unreachable!(),
                    };
                    let old_root = mem::replace(&mut self.root, sole);
                    ctx.trash.nodes.push(old_root);
                }
            }
        }
    }
}

fn commit_single_parent<E, const L: usize, const F: usize>(
    node: &mut Node<E>,
    parent_path: &[usize],
    edit: ParentLeafEdit<E>,
    ctx: &mut CommitCtx<E>,
) -> BranchDelta<E> {
    let Node::Branch(branch) = node else {
        unreachable!("expected branch on parent_path");
    };
    if let Some((&child_idx, rest)) = parent_path.split_first() {
        let delta =
            commit_single_parent::<E, L, F>(branch.children[child_idx].as_mut(), rest, edit, ctx);
        return finish_branch_single_delta::<E, F>(branch, child_idx, delta, ctx);
    }
    // We are at the leaf-parent branch.
    if let ParentLeafEdit::InPlace { idx, op } = edit {
        let new_count = apply_leaf_in_place(
            branch.children[idx].as_mut(),
            op,
            &mut ctx.scratch_keys,
            &mut ctx.free_key_bufs,
            &mut ctx.trash,
        );
        branch.counts[idx] = new_count;
        return BranchDelta::Same {
            count: branch.total_count(),
        };
    }
    move_branch_into_scratch(branch, ctx);
    apply_parent_leaf_edit_in_scratch(edit, ctx);
    finish_branch_from_scratch::<E, F>(branch, ctx)
}

fn commit_same_parent_disjoint<E, const L: usize, const F: usize>(
    node: &mut Node<E>,
    parent_path: &[usize],
    edit_lo: ParentLeafEdit<E>,
    edit_hi: ParentLeafEdit<E>,
    ctx: &mut CommitCtx<E>,
) -> BranchDelta<E> {
    let Node::Branch(branch) = node else {
        unreachable!("expected branch on parent_path");
    };
    if let Some((&child_idx, rest)) = parent_path.split_first() {
        let delta = commit_same_parent_disjoint::<E, L, F>(
            branch.children[child_idx].as_mut(),
            rest,
            edit_lo,
            edit_hi,
            ctx,
        );
        return finish_branch_single_delta::<E, F>(branch, child_idx, delta, ctx);
    }
    move_branch_into_scratch(branch, ctx);
    // Apply higher-index edit first so lower-index positions remain untouched.
    apply_parent_leaf_edit_in_scratch(edit_hi, ctx);
    apply_parent_leaf_edit_in_scratch(edit_lo, ctx);
    finish_branch_from_scratch::<E, F>(branch, ctx)
}

fn commit_two_parents<E, const L: usize, const F: usize>(
    node: &mut Node<E>,
    path_lo: &[usize],
    edit_lo: ParentLeafEdit<E>,
    path_hi: &[usize],
    edit_hi: ParentLeafEdit<E>,
    ctx: &mut CommitCtx<E>,
) -> BranchDelta<E> {
    let Node::Branch(branch) = node else {
        unreachable!("expected branch on two-parent descent");
    };
    debug_assert!(!path_lo.is_empty() && path_lo.len() == path_hi.len());
    let (c_lo, rest_lo) = (path_lo[0], &path_lo[1..]);
    let (c_hi, rest_hi) = (path_hi[0], &path_hi[1..]);
    if c_lo == c_hi {
        let delta = commit_two_parents::<E, L, F>(
            branch.children[c_lo].as_mut(),
            rest_lo,
            edit_lo,
            rest_hi,
            edit_hi,
            ctx,
        );
        return finish_branch_single_delta::<E, F>(branch, c_lo, delta, ctx);
    }
    debug_assert!(c_lo < c_hi);
    let delta_lo =
        commit_single_parent::<E, L, F>(branch.children[c_lo].as_mut(), rest_lo, edit_lo, ctx);
    let delta_hi =
        commit_single_parent::<E, L, F>(branch.children[c_hi].as_mut(), rest_hi, edit_hi, ctx);
    finish_branch_two_deltas::<E, F>(branch, c_lo, delta_lo, c_hi, delta_hi, ctx)
}

fn apply_leaf_in_place<E>(
    node: &mut Node<E>,
    op: LeafOp<E>,
    scratch_keys: &mut Vec<E>,
    free_key_bufs: &mut Vec<Vec<E>>,
    trash: &mut Trash<E>,
) -> usize {
    let Node::Leaf(leaf) = node else {
        unreachable!("expected leaf node");
    };
    drain_leaf_op(&mut leaf.keys, op, scratch_keys, trash);
    let count = scratch_keys.len();
    let mut buf = free_key_bufs.pop().expect("pre-allocated key buf");
    buf.append(scratch_keys);
    leaf.keys = buf;
    count
}

fn apply_parent_leaf_edit_in_scratch<E>(edit: ParentLeafEdit<E>, ctx: &mut CommitCtx<E>) {
    match edit {
        ParentLeafEdit::InPlace { idx, op } => {
            let count = apply_leaf_in_place(
                ctx.scratch_children[idx].as_mut(),
                op,
                &mut ctx.scratch_keys,
                &mut ctx.free_key_bufs,
                &mut ctx.trash,
            );
            ctx.scratch_counts[idx] = count;
        }
        ParentLeafEdit::Split { idx, op, sep } => {
            drain_opt_leaf(
                ctx.scratch_children[idx].as_mut(),
                Some(op),
                &mut ctx.scratch_keys,
                &mut ctx.trash,
            );
            let mut right_node = ctx.free_leaves.pop().expect("pre-allocated leaf");
            let total = ctx.scratch_keys.len();
            let mid = total / 2;
            let mut left_buf = ctx.free_key_bufs.pop().expect("pre-allocated left buf");
            let mut right_buf = ctx.free_key_bufs.pop().expect("pre-allocated right buf");
            left_buf.extend(ctx.scratch_keys.drain(..mid));
            right_buf.append(&mut ctx.scratch_keys);
            let Node::Leaf(left) = ctx.scratch_children[idx].as_mut() else {
                unreachable!("expected leaf node");
            };
            left.keys = left_buf;
            let Node::Leaf(right) = right_node.as_mut() else {
                unreachable!("free_leaves holds leaves");
            };
            right.keys = right_buf;
            ctx.scratch_counts[idx] = mid;
            ctx.scratch_counts.insert(idx + 1, total - mid);
            ctx.scratch_children.insert(idx + 1, right_node);
            ctx.scratch_seps.insert(idx, sep);
        }
        ParentLeafEdit::Merge2 {
            left_idx,
            op_left,
            op_right,
        } => {
            drain_opt_leaf(
                ctx.scratch_children[left_idx].as_mut(),
                op_left,
                &mut ctx.scratch_keys,
                &mut ctx.trash,
            );
            drain_opt_leaf(
                ctx.scratch_children[left_idx + 1].as_mut(),
                op_right,
                &mut ctx.scratch_keys,
                &mut ctx.trash,
            );
            let total = ctx.scratch_keys.len();
            let mut buf = ctx.free_key_bufs.pop().expect("pre-allocated key buf");
            buf.append(&mut ctx.scratch_keys);
            let Node::Leaf(left) = ctx.scratch_children[left_idx].as_mut() else {
                unreachable!("expected left leaf");
            };
            left.keys = buf;
            ctx.scratch_counts[left_idx] = total;
            let removed_sep = ctx.scratch_seps.remove(left_idx);
            let removed_node = ctx.scratch_children.remove(left_idx + 1);
            ctx.scratch_counts.remove(left_idx + 1);
            ctx.trash.keys.push(removed_sep);
            ctx.trash.nodes.push(removed_node);
        }
        ParentLeafEdit::Rebalance2 {
            left_idx,
            op_left,
            op_right,
            new_sep,
        } => {
            apply_rebalance2_in_scratch(left_idx, op_left, op_right, new_sep, ctx);
        }
        ParentLeafEdit::Merge3 { op_0, op_2 } => {
            apply_triple_leaf_edit(op_0, op_2, None, ctx);
        }
        ParentLeafEdit::Rebalance3 {
            op_0,
            op_2,
            new_sep,
        } => {
            apply_triple_leaf_edit(op_0, op_2, Some(new_sep), ctx);
        }
    }
}

fn apply_rebalance2_in_scratch<E>(
    left_idx: usize,
    op_left: Option<LeafOp<E>>,
    op_right: Option<LeafOp<E>>,
    new_sep: E,
    ctx: &mut CommitCtx<E>,
) {
    drain_opt_leaf(
        ctx.scratch_children[left_idx].as_mut(),
        op_left,
        &mut ctx.scratch_keys,
        &mut ctx.trash,
    );
    drain_opt_leaf(
        ctx.scratch_children[left_idx + 1].as_mut(),
        op_right,
        &mut ctx.scratch_keys,
        &mut ctx.trash,
    );
    let total = ctx.scratch_keys.len();
    let mid = total / 2;
    let mut left_buf = ctx.free_key_bufs.pop().expect("pre-allocated left buf");
    let mut right_buf = ctx.free_key_bufs.pop().expect("pre-allocated right buf");
    left_buf.extend(ctx.scratch_keys.drain(..mid));
    right_buf.append(&mut ctx.scratch_keys);
    let Node::Leaf(left) = ctx.scratch_children[left_idx].as_mut() else {
        unreachable!("expected left leaf");
    };
    left.keys = left_buf;
    let Node::Leaf(right) = ctx.scratch_children[left_idx + 1].as_mut() else {
        unreachable!("expected right leaf");
    };
    right.keys = right_buf;
    ctx.scratch_counts[left_idx] = mid;
    ctx.scratch_counts[left_idx + 1] = total - mid;
    let old_sep = mem::replace(&mut ctx.scratch_seps[left_idx], new_sep);
    ctx.trash.keys.push(old_sep);
}

fn apply_triple_leaf_edit<E>(
    op_0: LeafOp<E>,
    op_2: LeafOp<E>,
    new_sep: Option<E>,
    ctx: &mut CommitCtx<E>,
) {
    drain_opt_leaf(
        ctx.scratch_children[0].as_mut(),
        Some(op_0),
        &mut ctx.scratch_keys,
        &mut ctx.trash,
    );
    drain_opt_leaf(
        ctx.scratch_children[1].as_mut(),
        None,
        &mut ctx.scratch_keys,
        &mut ctx.trash,
    );
    drain_opt_leaf(
        ctx.scratch_children[2].as_mut(),
        Some(op_2),
        &mut ctx.scratch_keys,
        &mut ctx.trash,
    );
    if let Some(new_sep) = new_sep {
        let total = ctx.scratch_keys.len();
        let mid = total / 2;
        let mut left_buf = ctx.free_key_bufs.pop().expect("pre-allocated left buf");
        let mut right_buf = ctx.free_key_bufs.pop().expect("pre-allocated right buf");
        left_buf.extend(ctx.scratch_keys.drain(..mid));
        right_buf.append(&mut ctx.scratch_keys);
        let Node::Leaf(leaf0) = ctx.scratch_children[0].as_mut() else {
            unreachable!("expected leaf 0");
        };
        leaf0.keys = left_buf;
        let Node::Leaf(leaf1) = ctx.scratch_children[1].as_mut() else {
            unreachable!("expected leaf 1");
        };
        leaf1.keys = right_buf;
        ctx.scratch_counts[0] = mid;
        ctx.scratch_counts[1] = total - mid;
        let node2 = ctx.scratch_children.pop().expect("leaf 2");
        ctx.scratch_counts.pop();
        let sep1 = ctx.scratch_seps.pop().expect("sep 1");
        let old_sep0 = mem::replace(&mut ctx.scratch_seps[0], new_sep);
        ctx.trash.keys.push(old_sep0);
        ctx.trash.keys.push(sep1);
        ctx.trash.nodes.push(node2);
    } else {
        let total = ctx.scratch_keys.len();
        let mut buf = ctx.free_key_bufs.pop().expect("pre-allocated key buf");
        buf.append(&mut ctx.scratch_keys);
        let Node::Leaf(leaf0) = ctx.scratch_children[0].as_mut() else {
            unreachable!("expected leaf 0");
        };
        leaf0.keys = buf;
        ctx.scratch_counts[0] = total;
        let node2 = ctx.scratch_children.pop().expect("leaf 2");
        let node1 = ctx.scratch_children.pop().expect("leaf 1");
        ctx.scratch_counts.pop();
        ctx.scratch_counts.pop();
        let sep1 = ctx.scratch_seps.pop().expect("sep 1");
        let sep0 = ctx.scratch_seps.pop().expect("sep 0");
        ctx.trash.keys.push(sep0);
        ctx.trash.keys.push(sep1);
        ctx.trash.nodes.push(node1);
        ctx.trash.nodes.push(node2);
    }
}

fn drain_opt_leaf<E>(
    node: &mut Node<E>,
    op: Option<LeafOp<E>>,
    scratch_keys: &mut Vec<E>,
    trash: &mut Trash<E>,
) {
    let Node::Leaf(leaf) = node else {
        unreachable!("expected leaf node");
    };
    match op {
        Some(op) => drain_leaf_op(&mut leaf.keys, op, scratch_keys, trash),
        None => scratch_keys.append(&mut leaf.keys),
    }
}

/// Applies `op` to `keys`, moving surviving keys into `out` and removed/input
/// keys into `trash`. `keys` is left empty. Zero drops occur here.
fn drain_leaf_op<E>(keys: &mut Vec<E>, op: LeafOp<E>, out: &mut Vec<E>, trash: &mut Trash<E>) {
    match op {
        LeafOp::Single { pos, found, key } => {
            if found {
                trash.keys.push(key);
                for (i, k) in keys.drain(..).enumerate() {
                    if i == pos {
                        trash.keys.push(k);
                    } else {
                        out.push(k);
                    }
                }
            } else {
                let mut ins = Some(key);
                for (i, k) in keys.drain(..).enumerate() {
                    if i == pos
                        && let Some(v) = ins.take()
                    {
                        out.push(v);
                    }
                    out.push(k);
                }
                if let Some(v) = ins.take() {
                    out.push(v);
                }
            }
        }
        LeafOp::Pair {
            pos_lo,
            found_lo,
            lo,
            pos_hi,
            found_hi,
            hi,
        } => {
            let mut ins_lo = if found_lo {
                trash.keys.push(lo);
                None
            } else {
                Some(lo)
            };
            let mut ins_hi = if found_hi {
                trash.keys.push(hi);
                None
            } else {
                Some(hi)
            };
            for (i, k) in keys.drain(..).enumerate() {
                if !found_lo
                    && i == pos_lo
                    && let Some(v) = ins_lo.take()
                {
                    out.push(v);
                }
                if !found_hi
                    && i == pos_hi
                    && let Some(v) = ins_hi.take()
                {
                    out.push(v);
                }
                let removed = (found_lo && i == pos_lo) || (found_hi && i == pos_hi);
                if removed {
                    trash.keys.push(k);
                } else {
                    out.push(k);
                }
            }
            if let Some(v) = ins_lo.take() {
                out.push(v);
            }
            if let Some(v) = ins_hi.take() {
                out.push(v);
            }
        }
    }
}

fn move_branch_into_scratch<E>(branch: &mut Branch<E>, ctx: &mut CommitCtx<E>) {
    debug_assert!(ctx.scratch_seps.is_empty());
    debug_assert!(ctx.scratch_children.is_empty());
    debug_assert_eq!(ctx.scratch_counts.len(), 0);
    ctx.scratch_seps.append(&mut branch.seps);
    ctx.scratch_children.append(&mut branch.children);
    ctx.scratch_counts.append(&mut branch.counts);
}

fn finish_branch_single_delta<E, const F: usize>(
    branch: &mut Branch<E>,
    child_idx: usize,
    delta: BranchDelta<E>,
    ctx: &mut CommitCtx<E>,
) -> BranchDelta<E> {
    if let BranchDelta::Same { count } = delta {
        branch.counts[child_idx] = count;
        return BranchDelta::Same {
            count: branch.total_count(),
        };
    }
    move_branch_into_scratch(branch, ctx);
    let had_underflow = matches!(delta, BranchDelta::Underflow { .. });
    apply_child_delta_in_scratch(child_idx, delta, ctx);
    if had_underflow {
        fix_branch_underflows_in_scratch::<E, F>(ctx);
    }
    finish_branch_from_scratch::<E, F>(branch, ctx)
}

fn finish_branch_two_deltas<E, const F: usize>(
    branch: &mut Branch<E>,
    c_lo: usize,
    delta_lo: BranchDelta<E>,
    c_hi: usize,
    delta_hi: BranchDelta<E>,
    ctx: &mut CommitCtx<E>,
) -> BranchDelta<E> {
    if let (BranchDelta::Same { count: count_lo }, BranchDelta::Same { count: count_hi }) =
        (&delta_lo, &delta_hi)
    {
        branch.counts[c_lo] = *count_lo;
        branch.counts[c_hi] = *count_hi;
        return BranchDelta::Same {
            count: branch.total_count(),
        };
    }
    move_branch_into_scratch(branch, ctx);
    let had_underflow = matches!(delta_lo, BranchDelta::Underflow { .. })
        || matches!(delta_hi, BranchDelta::Underflow { .. });
    // Apply higher index first so `c_lo` stays valid.
    apply_child_delta_in_scratch(c_hi, delta_hi, ctx);
    apply_child_delta_in_scratch(c_lo, delta_lo, ctx);
    if had_underflow {
        fix_branch_underflows_in_scratch::<E, F>(ctx);
    }
    finish_branch_from_scratch::<E, F>(branch, ctx)
}

fn apply_child_delta_in_scratch<E>(
    child_idx: usize,
    delta: BranchDelta<E>,
    ctx: &mut CommitCtx<E>,
) {
    match delta {
        BranchDelta::Same { count } | BranchDelta::Underflow { count } => {
            ctx.scratch_counts[child_idx] = count;
        }
        BranchDelta::Split {
            left_count,
            sep,
            right,
            right_count,
        } => {
            ctx.scratch_counts[child_idx] = left_count;
            ctx.scratch_counts.insert(child_idx + 1, right_count);
            ctx.scratch_children.insert(child_idx + 1, right);
            ctx.scratch_seps.insert(child_idx, sep);
        }
    }
}

fn is_underflowing_branch<E, const F: usize>(node: &Node<E>) -> bool {
    matches!(node, Node::Branch(branch) if branch.children.len() < F / 2)
}

fn fix_branch_underflows_in_scratch<E, const F: usize>(ctx: &mut CommitCtx<E>) {
    let mut idx = 0;
    while idx < ctx.scratch_children.len() && ctx.scratch_children.len() >= 2 {
        if is_underflowing_branch::<E, F>(ctx.scratch_children[idx].as_ref()) {
            let a = idx.saturating_sub(1);
            let merged = merge_or_rebalance_branch_pair::<E, F>(a, ctx);
            if merged {
                idx = a;
            } else {
                idx = a + 2;
            }
        } else {
            idx += 1;
        }
    }
}

/// Merges or rebalances branch children `(a, a + 1)` inside `ctx.scratch_*`
/// using pre-allocated `ctx.rebal_*` buffers so neither live branch ever
/// exceeds capacity `F`. Returns `true` if merged, `false` if rebalanced.
fn merge_or_rebalance_branch_pair<E, const F: usize>(a: usize, ctx: &mut CommitCtx<E>) -> bool {
    let left_len = match ctx.scratch_children[a].as_ref() {
        Node::Branch(b) => b.children.len(),
        Node::Leaf(_) => unreachable!("expected branch sibling"),
    };
    let right_len = match ctx.scratch_children[a + 1].as_ref() {
        Node::Branch(b) => b.children.len(),
        Node::Leaf(_) => unreachable!("expected branch sibling"),
    };
    let total = left_len + right_len;
    if total <= F {
        let parent_sep = ctx.scratch_seps.remove(a);
        let mut right_box = ctx.scratch_children.remove(a + 1);
        let right_count = ctx.scratch_counts.remove(a + 1);
        let Node::Branch(right) = right_box.as_mut() else {
            unreachable!("expected branch sibling");
        };
        let Node::Branch(left) = ctx.scratch_children[a].as_mut() else {
            unreachable!("expected branch sibling");
        };
        left.seps.push(parent_sep);
        left.seps.append(&mut right.seps);
        left.children.append(&mut right.children);
        left.counts.append(&mut right.counts);
        ctx.scratch_counts[a] += right_count;
        ctx.trash.nodes.push(right_box);
        true
    } else {
        debug_assert!(ctx.rebal_seps.is_empty());
        debug_assert!(ctx.rebal_children.is_empty());
        debug_assert_eq!(ctx.rebal_counts.len(), 0);
        let parent_sep = ctx.scratch_seps.remove(a);
        {
            let Node::Branch(left) = ctx.scratch_children[a].as_mut() else {
                unreachable!("expected branch sibling");
            };
            ctx.rebal_seps.append(&mut left.seps);
            ctx.rebal_children.append(&mut left.children);
            ctx.rebal_counts.append(&mut left.counts);
        }
        ctx.rebal_seps.push(parent_sep);
        {
            let Node::Branch(right) = ctx.scratch_children[a + 1].as_mut() else {
                unreachable!("expected branch sibling");
            };
            ctx.rebal_seps.append(&mut right.seps);
            ctx.rebal_children.append(&mut right.children);
            ctx.rebal_counts.append(&mut right.counts);
        }
        let mid = total / 2;
        let left_count: usize = ctx.rebal_counts[..mid].iter().sum();
        let right_count: usize = ctx.rebal_counts[mid..].iter().sum();
        {
            let Node::Branch(left) = ctx.scratch_children[a].as_mut() else {
                unreachable!("expected branch sibling");
            };
            left.seps.extend(ctx.rebal_seps.drain(..mid - 1));
            left.children.extend(ctx.rebal_children.drain(..mid));
            left.counts.extend(ctx.rebal_counts.drain(..mid));
        }
        let new_parent_sep = ctx.rebal_seps.remove(0);
        {
            let Node::Branch(right) = ctx.scratch_children[a + 1].as_mut() else {
                unreachable!("expected branch sibling");
            };
            right.seps.append(&mut ctx.rebal_seps);
            right.children.append(&mut ctx.rebal_children);
            right.counts.append(&mut ctx.rebal_counts);
        }
        ctx.scratch_seps.insert(a, new_parent_sep);
        ctx.scratch_counts[a] = left_count;
        ctx.scratch_counts[a + 1] = right_count;
        false
    }
}

fn finish_branch_from_scratch<E, const F: usize>(
    branch: &mut Branch<E>,
    ctx: &mut CommitCtx<E>,
) -> BranchDelta<E> {
    let m = ctx.scratch_children.len();
    if m <= F {
        branch.seps.append(&mut ctx.scratch_seps);
        branch.children.append(&mut ctx.scratch_children);
        branch.counts.append(&mut ctx.scratch_counts);
        let count = branch.total_count();
        if m < F / 2 {
            BranchDelta::Underflow { count }
        } else {
            BranchDelta::Same { count }
        }
    } else {
        let mid = m / 2;
        let left_count: usize = ctx.scratch_counts[..mid].iter().sum();
        let right_count: usize = ctx.scratch_counts[mid..].iter().sum();
        branch.seps.extend(ctx.scratch_seps.drain(..mid - 1));
        branch.children.extend(ctx.scratch_children.drain(..mid));
        branch.counts.extend(ctx.scratch_counts.drain(..mid));
        let up_sep = ctx.scratch_seps.remove(0);
        let mut right_node = ctx.free_branches.pop().expect("pre-allocated branch");
        let Node::Branch(right) = right_node.as_mut() else {
            unreachable!("free_branches holds branches");
        };
        right.seps.append(&mut ctx.scratch_seps);
        right.children.append(&mut ctx.scratch_children);
        right.counts.append(&mut ctx.scratch_counts);
        BranchDelta::Split {
            left_count,
            sep: up_sep,
            right: right_node,
            right_count,
        }
    }
}

fn visit_node<E>(node: &Node<E>, f: &mut impl FnMut(&E)) {
    match node {
        Node::Leaf(leaf) => leaf.keys.iter().for_each(f),
        Node::Branch(branch) => branch.children.iter().for_each(|c| visit_node(c, f)),
    }
}

fn node_heap_bytes<E>(node: &Node<E>) -> usize {
    let self_box = size_of::<Node<E>>();
    match node {
        Node::Leaf(leaf) => self_box + leaf.keys.capacity() * size_of::<E>(),
        Node::Branch(branch) => {
            let own = branch.seps.capacity() * size_of::<E>()
                + branch.children.capacity() * size_of::<Box<Node<E>>>()
                + branch.counts.capacity() * size_of::<usize>();
            let kids: usize = branch.children.iter().map(|c| node_heap_bytes(c)).sum();
            self_box + own + kids
        }
    }
}

impl<W, S, const L: usize, const F: usize> BoundaryTree<crate::kernel::RawBoundary<W, S>, L, F>
where
    W: Ord + Clone,
    S: frost_domain::__private::SideSlot<crate::kernel::Side>,
{
    /// Number of boundaries at or below `Below(word)`.
    #[inline]
    pub(crate) fn rank_word(&self, word: &W) -> usize {
        self.rank_by(|entry| match entry.side.as_ref() {
            None => &entry.word <= word,
            Some(side) => {
                &entry.word < word || (&entry.word == word && *side == crate::kernel::Side::Below)
            }
        })
    }
}

/// Splits `n` items into `ceil(n / cap)` groups whose sizes differ by at most one.
fn even_sizes(n: usize, cap: usize) -> impl Iterator<Item = usize> {
    let groups = n.div_ceil(cap).max(1);
    let (base, extra) = (n / groups, n % groups);
    (0..groups).map(move |g| base + usize::from(g < extra))
}

// ------------------------------------------------------------ test-only check

#[cfg(test)]
impl<E: Ord + Clone, const L: usize, const F: usize> BoundaryTree<E, L, F> {
    /// Checks every structural and capacity-bound invariant and panics on the
    /// first failure. Test-only; walks the whole tree.
    pub(crate) fn check(&self) {
        let mut leaf_depth = None;
        let mut prev: Option<E> = None;
        let count = Self::check_at(
            self.root.as_ref(),
            1,
            true,
            None,
            None,
            &mut leaf_depth,
            &mut prev,
        );
        assert_eq!(
            count, self.len,
            "len does not match the number of boundaries"
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn check_at(
        node: &Node<E>,
        depth: usize,
        is_root: bool,
        lo: Option<&E>,
        hi: Option<&E>,
        leaf_depth: &mut Option<usize>,
        prev: &mut Option<E>,
    ) -> usize {
        let in_bounds = |e: &E| lo.is_none_or(|lo| lo <= e) && hi.is_none_or(|hi| e < hi);
        match node {
            Node::Leaf(leaf) => {
                assert_eq!(
                    *leaf_depth.get_or_insert(depth),
                    depth,
                    "leaves at different depths"
                );
                assert!(
                    is_root || leaf.keys.len() >= L / 2,
                    "leaf under minimum fill: {}",
                    leaf.keys.len()
                );
                assert!(leaf.keys.len() <= L, "leaf over capacity");
                assert!(
                    mem::size_of::<E>() == 0 || leaf.keys.capacity() <= L,
                    "leaf buffer capacity {} exceeded L={L}",
                    leaf.keys.capacity()
                );
                for k in &leaf.keys {
                    assert!(in_bounds(k), "boundary outside its separators");
                    assert!(
                        prev.as_ref().is_none_or(|p| p < k),
                        "boundaries not strictly increasing"
                    );
                    *prev = Some(k.clone());
                }
                leaf.keys.len()
            }
            Node::Branch(branch) => {
                assert_eq!(
                    branch.seps.len() + 1,
                    branch.children.len(),
                    "separator count"
                );
                assert_eq!(
                    branch.counts.len(),
                    branch.children.len(),
                    "count array length"
                );
                assert!(branch.children.len() <= F, "branch over capacity");
                assert!(
                    branch.children.capacity() == F
                        && branch.counts.capacity() == F
                        && (mem::size_of::<E>() == 0 || branch.seps.capacity() == F - 1),
                    "branch buffer capacity (seps={}, children={}, counts={}) violated exact F={F}",
                    branch.seps.capacity(),
                    branch.children.capacity(),
                    branch.counts.capacity()
                );
                assert!(
                    if is_root {
                        branch.children.len() >= 2
                    } else {
                        branch.children.len() >= F / 2
                    },
                    "branch under minimum fill: {}",
                    branch.children.len()
                );
                assert!(
                    branch.seps.windows(2).all(|w| w[0] < w[1]),
                    "separators not increasing"
                );
                assert!(
                    branch.seps.iter().all(in_bounds),
                    "separator outside parent bounds"
                );
                let mut total = 0;
                for (j, child) in branch.children.iter().enumerate() {
                    let klo = if j == 0 {
                        lo
                    } else {
                        Some(&branch.seps[j - 1])
                    };
                    let khi = if j == branch.seps.len() {
                        hi
                    } else {
                        Some(&branch.seps[j])
                    };
                    let c = Self::check_at(child, depth + 1, false, klo, khi, leaf_depth, prev);
                    assert_eq!(c, branch.counts[j], "stale child count");
                    total += c;
                }
                total
            }
        }
    }
}

// ------------------------------------------------------------- RawTreeSet

/// A set of boundaries plus the state below the first one: the mutable
/// counterpart of [`RawSet`](crate::kernel::RawSet).
#[derive(Clone, Debug)]
pub(crate) struct RawTreeSet<E, const L: usize = LEAF, const F: usize = FANOUT> {
    pub(crate) starts_inside: bool,
    pub(crate) tree: BoundaryTree<E, L, F>,
}

impl<E: Ord + Clone, const L: usize, const F: usize> RawTreeSet<E, L, F> {
    /// The empty set.
    pub(crate) fn empty() -> Self {
        RawTreeSet {
            starts_inside: false,
            tree: BoundaryTree::new(),
        }
    }

    /// The set of all elements.
    pub(crate) fn all() -> Self {
        RawTreeSet {
            starts_inside: true,
            tree: BoundaryTree::new(),
        }
    }

    /// Membership of a segment, from the number of boundaries below it.
    #[inline]
    pub(crate) fn inside(&self, segment: usize) -> bool {
        self.starts_inside ^ (segment & 1 == 1)
    }

    /// Atomically toggles two cuts via one 2-phase deferred-`Drop` commit.
    /// Any `BelowAll` flip happens inside Phase 2 before `Trash` drops.
    pub(crate) fn toggle_pair(&mut self, a: crate::kernel::RawCut<E>, b: crate::kernel::RawCut<E>) {
        use crate::kernel::RawCut;
        match (a, b) {
            (RawCut::BelowAll, RawCut::BelowAll) | (RawCut::AboveAll, RawCut::AboveAll) => {}
            (RawCut::BelowAll, RawCut::AboveAll) | (RawCut::AboveAll, RawCut::BelowAll) => {
                self.starts_inside = !self.starts_inside;
            }
            (RawCut::BelowAll, RawCut::At(e)) | (RawCut::At(e), RawCut::BelowAll) => {
                let (_, plan, depth) = self.tree.plan_single(e);
                let ctx = CommitCtx::for_plan::<L, F>(&plan, depth);
                let trash_ctx = self.tree.commit_plan_deferred(plan, ctx);
                self.starts_inside = !self.starts_inside;
                drop(trash_ctx);
            }
            (RawCut::AboveAll, RawCut::At(e)) | (RawCut::At(e), RawCut::AboveAll) => {
                self.tree.toggle(e);
            }
            (RawCut::At(e1), RawCut::At(e2)) => {
                self.tree.toggle_pair(e1, e2);
            }
        }
    }

    /// `true` if the set has no members.
    pub(crate) fn is_empty(&self) -> bool {
        !self.starts_inside && self.tree.is_empty()
    }

    /// `true` if every element is a member.
    pub(crate) fn is_all(&self) -> bool {
        self.starts_inside && self.tree.is_empty()
    }

    /// The number of maximal disjoint intervals.
    pub(crate) fn interval_count(&self) -> usize {
        (self.tree.len() + usize::from(self.starts_inside)).div_ceil(2)
    }

    /// Builds from a frozen kernel in O(n).
    pub(crate) fn from_raw_set<B: crate::kernel::Boundaries<Owned = E>>(
        s: &crate::kernel::RawSet<B>,
    ) -> Self {
        let tree = BoundaryTree::from_sorted((0..s.bounds.len()).map(|i| B::own(s.bounds.get(i))));
        RawTreeSet {
            starts_inside: s.starts_inside,
            tree,
        }
    }

    /// Copies into a frozen kernel in O(n).
    pub(crate) fn to_raw_set<B: crate::kernel::Boundaries<Owned = E>>(
        &self,
    ) -> crate::kernel::RawSet<B> {
        let mut bounds = B::with_capacity(self.tree.len());
        self.tree.for_each(|e| bounds.push(e.clone()));
        crate::kernel::RawSet {
            starts_inside: self.starts_inside,
            bounds,
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    reason = "unit test helpers and property tests"
)]
mod tests {
    extern crate std;

    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config as ProptestConfig, FileFailurePersistence, TestRunner};
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};
    use std::format;
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    /// Small capacities so a few hundred boundaries build a tree of height 4+.
    type Small = BoundaryTree<u16, 4, 4>;

    fn check_against<const L: usize, const F: usize>(
        t: &BoundaryTree<u16, L, F>,
        model: &BTreeSet<u16>,
    ) {
        t.check();
        assert_eq!(t.len(), model.len());
        assert_eq!(t.to_vec(), model.iter().copied().collect::<Vec<_>>());
    }

    #[test]
    fn toggle_grows_and_shrinks_through_every_height() {
        let mut t = Small::new();
        let mut model = BTreeSet::new();
        let order: Vec<u16> = (0..600)
            .chain((600..1200).rev())
            .chain((1200..1800).step_by(2))
            .chain((1201..1800).step_by(2))
            .collect();
        for &k in &order {
            assert!(t.toggle(k));
            model.insert(k);
        }
        check_against(&t, &model);
        assert!(t.height() >= 5, "height {}", t.height());
        let peak_heap = t.heap_bytes();
        let mut rm: Vec<u16> = order.clone();
        rm.sort_by_key(|&k| (i32::from(k) - 900).abs());
        for (n, &k) in rm.iter().enumerate() {
            assert!(!t.toggle(k));
            model.remove(&k);
            if n % 97 == 0 {
                check_against(&t, &model);
            }
        }
        check_against(&t, &model);
        assert_eq!(t.height(), 1);
        assert!(
            t.heap_bytes() < peak_heap / 10,
            "owning Box<Node> must reclaim emptied nodes: end={} peak={peak_heap}",
            t.heap_bytes()
        );
    }

    #[test]
    fn rank_le_matches_model() {
        let keys: Vec<u16> = (0..500).map(|k| k * 3).collect();
        let t = Small::from_sorted(keys.clone());
        t.check();
        for probe in 0..1600u16 {
            assert_eq!(
                t.rank_le(&probe),
                keys.partition_point(|k| *k <= probe),
                "probe {probe}"
            );
        }
    }

    #[test]
    fn from_sorted_fills_every_node_to_half() {
        for n in 0..300u16 {
            let t = Small::from_sorted(0..n);
            t.check();
            assert_eq!(t.len(), usize::from(n));
        }
    }

    fn verify_toggle_sequence(
        start: BTreeSet<u16>,
        ops: Vec<u16>,
    ) -> Result<(), proptest::test_runner::TestCaseError> {
        let mut t = Small::from_sorted(start.iter().copied());
        let mut model = start;
        check_against(&t, &model);
        for k in ops {
            let added = t.toggle(k);
            prop_assert_eq!(added, model.insert(k));
            if !added {
                model.remove(&k);
            }
            t.check();
        }
        check_against(&t, &model);
        for probe in 0..400u16 {
            prop_assert_eq!(t.rank_le(&probe), model.range(..=probe).count());
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        /// Any toggle sequence: the tree equals a sorted-set model, and every
        /// invariant holds after every step.
        #[test]
        fn toggle_sequence_matches_model(
            start in proptest::collection::btree_set(0u16..400, 0..120),
            ops in proptest::collection::vec(0u16..400, 0..300),
        ) {
            verify_toggle_sequence(start, ops)?;
        }

        /// Any joint two-path `toggle_pair` sequence on a 4x4 tree equals a
        /// sorted-set model and satisfies every structural and capacity bound.
        #[test]
        fn toggle_pair_sequence_matches_model(
            start in proptest::collection::btree_set(0u16..300, 0..100),
            ops in proptest::collection::vec((0u16..300, 0u16..300), 0..250),
        ) {
            let mut t = Small::from_sorted(start.iter().copied());
            let mut model = start;
            check_against(&t, &model);
            for (a, b) in ops {
                t.toggle_pair(a, b);
                if a != b {
                    if !model.insert(a) {
                        model.remove(&a);
                    }
                    if !model.insert(b) {
                        model.remove(&b);
                    }
                }
                t.check();
            }
            check_against(&t, &model);
            for probe in 0..300u16 {
                prop_assert_eq!(t.rank_le(&probe), model.range(..=probe).count());
            }
        }
    }

    static TEMP_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct TempSeedFile {
        path: PathBuf,
        leaked: &'static str,
    }

    impl TempSeedFile {
        fn new(contents: Option<&str>) -> Self {
            let id = TEMP_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "frost-interval-tree-seed-{}-{id}.proptest-regressions",
                std::process::id()
            ));
            if let Some(body) = contents {
                fs::write(&path, body).expect("write temp proptest regression seed");
            }
            let leaked: &'static str =
                Box::leak(path.to_string_lossy().into_owned().into_boxed_str());
            TempSeedFile { path, leaked }
        }
    }

    impl Drop for TempSeedFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    /// Deterministic `proptest 1.12.0` `FileFailurePersistence::Direct` replay
    /// (`cases: 0`, callback count = 1) for the saved `BoundaryTree` `cc` seed
    /// in `tests/tree.proptest-regressions`, plus non-vacuous missing/corrupt
    /// seed controls.
    #[test]
    fn direct_replay_saved_boundary_tree_cc_seed() {
        const EXPECTED_SEED: &str =
            "12bf46a0325465dfa2a19da46588c249f92b1da24538a9b5e01eb3197852abe4";
        const REGRESSIONS_PATH: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/tree.proptest-regressions"
        );

        let text = fs::read_to_string(REGRESSIONS_PATH)
            .expect("tests/tree.proptest-regressions must exist");
        let seed_line = text
            .lines()
            .find(|line| line.starts_with(&std::format!("cc {EXPECTED_SEED}")))
            .expect("saved BoundaryTree cc seed missing from tests/tree.proptest-regressions");

        let single = TempSeedFile::new(Some(&std::format!("{seed_line}\n")));
        let strategy = (
            proptest::collection::btree_set(0u16..400, 0..120),
            proptest::collection::vec(0u16..400, 0..300),
        );
        let config = ProptestConfig {
            cases: 0,
            failure_persistence: Some(Box::new(FileFailurePersistence::Direct(single.leaked))),
            ..ProptestConfig::default()
        };
        let mut runner = TestRunner::new(config);
        let executed = Cell::new(0usize);
        runner
            .run(&strategy, |(start, ops)| {
                executed.set(executed.get() + 1);
                verify_toggle_sequence(start, ops)
            })
            .expect("Direct replay of saved BoundaryTree cc seed must pass");
        assert_eq!(
            executed.get(),
            1,
            "Direct replay with cases=0 must execute the single saved cc seed exactly once"
        );

        // Non-vacuous control: missing file must execute 0 cases.
        let missing = TempSeedFile::new(None);
        let mut missing_runner = TestRunner::new(ProptestConfig {
            cases: 0,
            failure_persistence: Some(Box::new(FileFailurePersistence::Direct(missing.leaked))),
            ..ProptestConfig::default()
        });
        let missing_count = Cell::new(0usize);
        missing_runner
            .run(&strategy, |_| {
                missing_count.set(missing_count.get() + 1);
                Ok(())
            })
            .expect("missing seed file with cases=0 runs no cases");
        assert_eq!(missing_count.get(), 0);

        // Non-vacuous control: corrupted cc line must execute 0 cases.
        let corrupt = TempSeedFile::new(Some("cc not_valid_hex_seed\n"));
        let mut corrupt_runner = TestRunner::new(ProptestConfig {
            cases: 0,
            failure_persistence: Some(Box::new(FileFailurePersistence::Direct(corrupt.leaked))),
            ..ProptestConfig::default()
        });
        let corrupt_count = Cell::new(0usize);
        corrupt_runner
            .run(&strategy, |_| {
                corrupt_count.set(corrupt_count.get() + 1);
                Ok(())
            })
            .expect("corrupt seed line with cases=0 runs no cases");
        assert_eq!(corrupt_count.get(), 0);
    }

    /// Replays the exact minimized `(start, ops)` history recorded beside the
    /// `BoundaryTree` `cc` seed in `tests/tree.proptest-regressions`.
    #[test]
    fn minimized_boundary_tree_regression_history() {
        let start: BTreeSet<u16> = [
            0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 18, 20, 21, 22, 23, 24, 27, 41, 51, 53, 61, 63, 64,
            76, 90, 91, 114, 122, 124, 125, 128, 129, 130, 131, 132, 144, 145, 147, 148, 150, 151,
            152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 174, 182, 184, 185, 186, 187, 188,
            189, 200, 203, 204, 208, 210, 243, 247, 294, 377,
        ]
        .into_iter()
        .collect();
        let ops = vec![
            51, 25, 12, 175, 133, 162, 77, 26, 248, 249, 54, 351, 352, 250, 28, 353, 354, 251, 0,
            252, 29, 24,
        ];
        verify_toggle_sequence(start, ops).expect("minimized BoundaryTree history must pass");
    }

    /// Exercises `toggle_pair` across all structural seams on `4x4`, `4x6`, and
    /// production `64x64` trees: same-leaf (`-2`/`0`/`+2`/split/underflow),
    /// adjacent siblings (merge/rebalance/double-split/mixed), 3-child-triple
    /// (`Merge3`/`Rebalance3`), disjoint siblings, and multi-height LCA ops.
    #[test]
    fn toggle_pair_matches_model_4x4_and_64x64_seams() {
        // 4x4: 3-child parent Merge3 (6 keys -> 4 keys) and Rebalance3 (8 keys -> 6 keys).
        {
            // 9 keys under L=4 builds 3 leaves of 3; toggling 1 out of each yields
            // 3 leaves [0,1], [10,11], [20,21] under a 3-child root.
            let mut t = Small::from_sorted([0, 1, 2, 10, 11, 12, 20, 21, 22]);
            for k in [2u16, 12, 22] {
                assert!(!t.toggle(k));
            }
            t.check();
            assert_eq!(t.height(), 2);
            t.toggle_pair(0, 20);
            check_against(&t, &[1, 10, 11, 21].into_iter().collect());
            assert_eq!(t.height(), 1);
        }
        {
            // 3 leaves [0,1], [10,11,12,13], [20,21]: deleting 0 and 20 leaves
            // total = 1 + 4 + 1 = 6 > 4 => Rebalance3 into 2 leaves of 3 keys.
            let mut t = Small::from_sorted([0, 1, 2, 10, 11, 12, 20, 21, 22]);
            for k in [2u16, 22] {
                assert!(!t.toggle(k));
            }
            assert!(t.toggle(13));
            t.check();
            let mut model: BTreeSet<u16> = [0, 1, 10, 11, 12, 13, 20, 21].into_iter().collect();
            t.toggle_pair(0, 20);
            model.remove(&0);
            model.remove(&20);
            check_against(&t, &model);
            assert_eq!(t.height(), 2);
        }
        {
            // Non-root 3-child branch under F=6 (F/2 = 3): Merge3 drops branch to 1 child (F/2 - 2),
            // exercising grandparent underflow fixup.
            type Tree4x6 = BoundaryTree<u16, 4, 6>;
            let mut t = Tree4x6::from_sorted((0..40u16).map(|k| k * 4));
            let mut model: BTreeSet<u16> = (0..40u16).map(|k| k * 4).collect();
            check_against(&t, &model);
            for step in 0..20u16 {
                let a = step * 4;
                let b = (step * 4 + 8) % 160;
                t.toggle_pair(a, b);
                if a != b {
                    if !model.insert(a) {
                        model.remove(&a);
                    }
                    if !model.insert(b) {
                        model.remove(&b);
                    }
                }
                check_against(&t, &model);
            }
        }
        // Production 64x64 seam: cross 64->65 leaf split, 32->31 leaf merge/rebalance,
        // and multi-level LCA splits/merges.
        {
            type Prod = BoundaryTree<u16, LEAF, FANOUT>;
            let mut t = Prod::new();
            let mut model = BTreeSet::new();
            // Insert 260 pairs across 0..520 to grow past 64 and into height 2+.
            for i in 0..260u16 {
                let a = i * 2;
                let b = i * 2 + 1;
                t.toggle_pair(a, b);
                model.insert(a);
                model.insert(b);
                if i == 31 || i == 32 || i == 63 || i == 64 || i == 259 {
                    check_against(&t, &model);
                }
            }
            assert!(t.height() >= 2);
            // Toggle pairs across distant leaves, adjacent leaves, and equal keys.
            t.toggle_pair(100, 100);
            check_against(&t, &model);
            for i in (0..260u16).rev() {
                let a = i * 2;
                let b = i * 2 + 1;
                t.toggle_pair(a, b);
                model.remove(&a);
                model.remove(&b);
                if i == 200 || i == 64 || i == 32 || i == 0 {
                    check_against(&t, &model);
                }
            }
            assert!(t.is_empty());
            assert_eq!(t.height(), 1);
        }
        verify_cloned_branch_capacities_4x4_and_64x64();
    }

    fn verify_cloned_branch_capacities_4x4_and_64x64() {
        type Prod = BoundaryTree<u16, LEAF, FANOUT>;

        // Exact 4x4 3-child clone + split regression: cloned branch must keep
        // exact (F - 1, F, F) capacities and never reallocate or exceed F in Phase 2.
        let t = Small::from_sorted([0, 1, 2, 10, 11, 12, 20, 21, 22]);
        let mut c = t.clone();
        c.check();
        let mut model: BTreeSet<u16> = [0, 1, 2, 10, 11, 12, 20, 21, 22].into_iter().collect();
        for k in [3u16, 4, 13, 14, 23, 24] {
            assert!(c.toggle(k));
            model.insert(k);
            check_against(&c, &model);
        }

        // Height-3+ 4x4 clone -> splits + merges via toggle_pair.
        let deep = Small::from_sorted((0..48u16).map(|k| k * 4));
        assert!(deep.height() >= 3);
        let mut dc = deep.clone();
        let mut dmodel: BTreeSet<u16> = (0..48u16).map(|k| k * 4).collect();
        check_against(&dc, &dmodel);
        for k in 0..48u16 {
            let a = k * 4 + 1;
            let b = k * 4 + 2;
            dc.toggle_pair(a, b);
            dmodel.insert(a);
            dmodel.insert(b);
            dc.check();
        }
        check_against(&dc, &dmodel);
        for k in (0..48u16).rev() {
            dc.toggle_pair(k * 4, k * 4 + 1);
            dmodel.remove(&(k * 4));
            dmodel.remove(&(k * 4 + 1));
            dc.check();
        }
        check_against(&dc, &dmodel);

        // Production 64x64 clone + split/merge: 33 leaves (33 children < 64) cloned,
        // then split past 64 children into height 3 and merged back down.
        let prod_keys: Vec<u16> = (0..2_080u16).map(|k| k * 2).collect();
        let prod = Prod::from_sorted(prod_keys.iter().copied());
        assert_eq!(prod.height(), 2);
        let mut pc = prod.clone();
        let mut pmodel: BTreeSet<u16> = prod_keys.into_iter().collect();
        check_against(&pc, &pmodel);
        for leaf in 0..32u16 {
            let a = leaf * 128 + 1;
            let b = leaf * 128 + 3;
            pc.toggle_pair(a, b);
            pmodel.insert(a);
            pmodel.insert(b);
            pc.check();
        }
        check_against(&pc, &pmodel);
        assert!(pc.height() >= 3);
        for k in 0..96u16 {
            let a = k * 2;
            let b = k * 2 + 128;
            pc.toggle_pair(a, b);
            if !pmodel.insert(a) {
                pmodel.remove(&a);
            }
            if !pmodel.insert(b) {
                pmodel.remove(&b);
            }
            if k % 16 == 15 {
                pc.check();
            }
        }
        check_against(&pc, &pmodel);

        // ZST element check: Vec::<()>::capacity() == usize::MAX must not fail check().
        let mut zst = BoundaryTree::<(), 4, 4>::new();
        zst.check();
        assert!(zst.toggle(()));
        zst.check();
        let zst_clone = zst.clone();
        zst_clone.check();
        assert_eq!(zst_clone.len(), 1);
        assert!(!zst.toggle(()));
        zst.check();
        assert!(zst.is_empty());
    }

    // ----------------------------------------- Phase-split unwind sweep harness

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Hook {
        Ord,
        Eq,
        Clone,
        Drop,
    }

    #[derive(Debug, Default)]
    struct TrackerState {
        armed: Option<(Hook, usize)>,
        ord_calls: usize,
        eq_calls: usize,
        clone_calls: usize,
        drop_calls: usize,
        panics_fired: [usize; 4],
        next_id: u64,
        drop_counts: BTreeMap<u64, usize>,
        live_count: usize,
        double_drops: usize,
    }

    #[derive(Clone, Debug, Default)]
    struct Tracker(Rc<RefCell<TrackerState>>);

    impl Tracker {
        fn new_key(&self, val: u16) -> PanicKey {
            let mut st = self.0.borrow_mut();
            let id = st.next_id;
            st.next_id += 1;
            st.drop_counts.insert(id, 0);
            st.live_count += 1;
            PanicKey {
                val,
                id,
                tracker: self.clone(),
            }
        }

        fn reset_op_counts(&self) {
            let mut st = self.0.borrow_mut();
            st.armed = None;
            st.ord_calls = 0;
            st.eq_calls = 0;
            st.clone_calls = 0;
            st.drop_calls = 0;
        }

        fn arm(&self, hook: Hook, step: usize) {
            let mut st = self.0.borrow_mut();
            st.ord_calls = 0;
            st.eq_calls = 0;
            st.clone_calls = 0;
            st.drop_calls = 0;
            st.armed = Some((hook, step));
        }

        fn disarm(&self) {
            self.0.borrow_mut().armed = None;
        }

        fn counts(&self) -> (usize, usize, usize, usize) {
            let st = self.0.borrow();
            (st.ord_calls, st.eq_calls, st.clone_calls, st.drop_calls)
        }

        fn live_count(&self) -> usize {
            self.0.borrow().live_count
        }

        fn double_drops(&self) -> usize {
            self.0.borrow().double_drops
        }

        fn panics_fired(&self) -> [usize; 4] {
            self.0.borrow().panics_fired
        }

        fn hook_hit(&self, hook: Hook) -> bool {
            let mut st = self.0.borrow_mut();
            let count = match hook {
                Hook::Ord => {
                    st.ord_calls += 1;
                    st.ord_calls
                }
                Hook::Eq => {
                    st.eq_calls += 1;
                    st.eq_calls
                }
                Hook::Clone => {
                    st.clone_calls += 1;
                    st.clone_calls
                }
                Hook::Drop => {
                    st.drop_calls += 1;
                    st.drop_calls
                }
            };
            if st.armed == Some((hook, count)) {
                st.armed = None;
                st.panics_fired[hook as usize] += 1;
                true
            } else {
                false
            }
        }
    }

    #[derive(Debug)]
    struct PanicKey {
        val: u16,
        id: u64,
        tracker: Tracker,
    }

    impl Clone for PanicKey {
        fn clone(&self) -> Self {
            assert!(!self.tracker.hook_hit(Hook::Clone), "injected Clone panic");
            self.tracker.new_key(self.val)
        }
    }

    impl PartialEq for PanicKey {
        fn eq(&self, other: &Self) -> bool {
            assert!(!self.tracker.hook_hit(Hook::Eq), "injected Eq panic");
            self.val == other.val
        }
    }

    impl Eq for PanicKey {}

    impl PartialOrd for PanicKey {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for PanicKey {
        fn cmp(&self, other: &Self) -> Ordering {
            assert!(!self.tracker.hook_hit(Hook::Ord), "injected Ord panic");
            self.val.cmp(&other.val)
        }
    }

    impl Drop for PanicKey {
        fn drop(&mut self) {
            let should_panic = {
                let mut st = self.tracker.0.borrow_mut();
                let entry = st.drop_counts.entry(self.id).or_insert(0);
                *entry += 1;
                if *entry > 1 {
                    st.double_drops += 1;
                }
                st.live_count -= 1;
                st.drop_calls += 1;
                if st.armed == Some((Hook::Drop, st.drop_calls)) && !std::thread::panicking() {
                    st.armed = None;
                    st.panics_fired[Hook::Drop as usize] += 1;
                    true
                } else {
                    false
                }
            };
            assert!(!should_panic, "injected Drop panic");
        }
    }

    fn key_vals<const L: usize, const F: usize>(t: &BoundaryTree<PanicKey, L, F>) -> Vec<u16> {
        let mut out = Vec::with_capacity(t.len());
        t.for_each(|k| out.push(k.val));
        out
    }

    fn build_panic_tree<const L: usize, const F: usize>(
        vals: &[u16],
        tracker: &Tracker,
    ) -> BoundaryTree<PanicKey, L, F> {
        tracker.disarm();
        BoundaryTree::from_sorted(vals.iter().map(|&v| tracker.new_key(v)))
    }

    enum OpSpec {
        Toggle(u16),
        Pair(u16, u16),
    }

    fn sweep_phase1_tree<const L: usize, const F: usize>(
        label: &str,
        build: &dyn Fn(&Tracker) -> BoundaryTree<PanicKey, L, F>,
        expected_pre: &[u16],
        op: &OpSpec,
        tracker: &Tracker,
        hook: Hook,
        steps: usize,
    ) {
        let args_live_delta = match *op {
            OpSpec::Toggle(_) => 1,
            OpSpec::Pair(_, _) => 2,
        };
        for step in 1..=steps {
            let mut tree = build(tracker);
            let pre_live = tracker.live_count();
            let res = match *op {
                OpSpec::Toggle(k) => {
                    let key = tracker.new_key(k);
                    assert_eq!(tracker.live_count(), pre_live + args_live_delta);
                    tracker.arm(hook, step);
                    catch_unwind(AssertUnwindSafe(|| {
                        tree.toggle(key);
                    }))
                }
                OpSpec::Pair(a, b) => {
                    let ka = tracker.new_key(a);
                    let kb = tracker.new_key(b);
                    assert_eq!(tracker.live_count(), pre_live + args_live_delta);
                    tracker.arm(hook, step);
                    catch_unwind(AssertUnwindSafe(|| {
                        tree.toggle_pair(ka, kb);
                    }))
                }
            };
            tracker.disarm();
            assert!(
                res.is_err(),
                "{label}: expected panic for {hook:?} step {step}/{steps}"
            );
            tree.check();
            assert_eq!(
                key_vals(&tree),
                expected_pre,
                "{label}: Phase 1 {hook:?} step {step} corrupted pre-commit contents"
            );
            assert_eq!(
                tracker.live_count(),
                pre_live,
                "{label}: Phase 1 {hook:?} step {step} leaked or over-dropped keys"
            );
            assert_eq!(
                tracker.double_drops(),
                0,
                "{label}: Phase 1 {hook:?} step {step} double-dropped"
            );
            drop(tree);
            assert_eq!(tracker.live_count(), 0);
            assert_eq!(tracker.double_drops(), 0);
        }
    }

    fn sweep_phase2_drops<const L: usize, const F: usize>(
        label: &str,
        build: &dyn Fn(&Tracker) -> BoundaryTree<PanicKey, L, F>,
        expected_post: &[u16],
        post_live: usize,
        op: &OpSpec,
        tracker: &Tracker,
        drop_steps: usize,
    ) {
        for step in 1..=drop_steps {
            let mut tree = build(tracker);
            let res = match *op {
                OpSpec::Toggle(k) => {
                    let key = tracker.new_key(k);
                    tracker.arm(Hook::Drop, step);
                    catch_unwind(AssertUnwindSafe(|| {
                        tree.toggle(key);
                    }))
                }
                OpSpec::Pair(a, b) => {
                    let ka = tracker.new_key(a);
                    let kb = tracker.new_key(b);
                    tracker.arm(Hook::Drop, step);
                    catch_unwind(AssertUnwindSafe(|| {
                        tree.toggle_pair(ka, kb);
                    }))
                }
            };
            tracker.disarm();
            assert!(
                res.is_err(),
                "{label}: expected panic for Drop step {step}/{drop_steps}"
            );
            tree.check();
            assert_eq!(
                key_vals(&tree),
                expected_post,
                "{label}: deferred Drop step {step} corrupted committed contents"
            );
            assert_eq!(
                tracker.live_count(),
                post_live,
                "{label}: deferred Drop step {step} leaked keys"
            );
            assert_eq!(
                tracker.double_drops(),
                0,
                "{label}: deferred Drop step {step} double-dropped"
            );
            drop(tree);
            assert_eq!(tracker.live_count(), 0);
            assert_eq!(tracker.double_drops(), 0);
        }
    }

    fn run_phase_split_sweep_with<const L: usize, const F: usize>(
        label: &str,
        build: &dyn Fn(&Tracker) -> BoundaryTree<PanicKey, L, F>,
        op: &OpSpec,
        totals: &mut [usize; 4],
    ) {
        let tracker = Tracker::default();

        let (expected_pre, expected_post, post_live, (ord_n, eq_n, clone_n, drop_n)) = {
            let mut tree = build(&tracker);
            tree.check();
            let pre = key_vals(&tree);
            tracker.reset_op_counts();
            match *op {
                OpSpec::Toggle(k) => {
                    tree.toggle(tracker.new_key(k));
                }
                OpSpec::Pair(a, b) => {
                    tree.toggle_pair(tracker.new_key(a), tracker.new_key(b));
                }
            }
            let counts = tracker.counts();
            let post_live = tracker.live_count();
            tree.check();
            let post = key_vals(&tree);
            drop(tree);
            assert_eq!(tracker.live_count(), 0, "{label}: baseline leaked keys");
            assert_eq!(tracker.double_drops(), 0, "{label}: baseline double drop");
            (pre, post, post_live, counts)
        };

        for (hook, steps) in [(Hook::Ord, ord_n), (Hook::Eq, eq_n), (Hook::Clone, clone_n)] {
            sweep_phase1_tree(label, build, &expected_pre, op, &tracker, hook, steps);
        }
        sweep_phase2_drops(
            label,
            build,
            &expected_post,
            post_live,
            op,
            &tracker,
            drop_n,
        );

        let fired = tracker.panics_fired();
        for i in 0..4 {
            totals[i] += fired[i];
        }
    }

    fn run_phase_split_sweep<const L: usize, const F: usize>(
        label: &str,
        initial: &[u16],
        op: &OpSpec,
        totals: &mut [usize; 4],
    ) {
        run_phase_split_sweep_with(label, &|t| build_panic_tree::<L, F>(initial, t), op, totals);
    }

    /// Phase-split unwind sweep on `BoundaryTree<PanicKey, 4, 4>` across single
    /// `toggle` and joint `toggle_pair` (root leaf split, cascading branch
    /// split, leaf merge, leaf rebalance, cascading branch merge/rebalance,
    /// root collapse, adjacent siblings, 3-child triple, two-parent LCA, and
    /// equal-key no-op).
    #[test]
    fn phase_split_unwind_sweep_boundary_tree_4x4() {
        let mut totals = [0usize; 4];

        // Height 1 -> 2 root leaf split and delete to empty.
        let full_root: Vec<u16> = vec![10, 20, 30, 40];
        run_phase_split_sweep::<4, 4>(
            "root_insert_split",
            &full_root,
            &OpSpec::Toggle(25),
            &mut totals,
        );
        run_phase_split_sweep::<4, 4>(
            "root_pair_split",
            &full_root,
            &OpSpec::Pair(15, 35),
            &mut totals,
        );
        run_phase_split_sweep::<4, 4>("root_delete_last", &[10], &OpSpec::Toggle(10), &mut totals);
        run_phase_split_sweep::<4, 4>(
            "root_pair_delete_all",
            &[10, 20],
            &OpSpec::Pair(10, 20),
            &mut totals,
        );

        // Height 2: true 3-child parent Merge3 (3x2 leaves -> root collapse) & Rebalance3 (2+4+2 -> 3+3).
        run_phase_split_sweep_with::<4, 4>(
            "merge3_root_collapse",
            &|tr| {
                let mut t = build_panic_tree::<4, 4>(&[0, 2, 4, 10, 12, 14, 20, 22, 24], tr);
                for k in [4u16, 14, 24] {
                    assert!(!t.toggle(tr.new_key(k)));
                }
                t
            },
            &OpSpec::Pair(0, 20),
            &mut totals,
        );
        let build_three_full_mid = |tr: &Tracker| {
            let mut t = build_panic_tree::<4, 4>(&[0, 2, 4, 10, 11, 12, 20, 22, 24], tr);
            for k in [4u16, 24] {
                assert!(!t.toggle(tr.new_key(k)));
            }
            assert!(t.toggle(tr.new_key(13)));
            t
        };
        run_phase_split_sweep_with::<4, 4>(
            "rebalance3",
            &build_three_full_mid,
            &OpSpec::Pair(0, 20),
            &mut totals,
        );
        run_phase_split_sweep_with::<4, 4>(
            "leaf_rebalance_toggle",
            &build_three_full_mid,
            &OpSpec::Toggle(0),
            &mut totals,
        );
        run_phase_split_sweep_with::<4, 4>(
            "adjacent_mixed",
            &build_three_full_mid,
            &OpSpec::Pair(2, 14),
            &mut totals,
        );

        // Height 3/4 tree: cascading splits, merges, rebalances, and two-parent LCA ops.
        let big: Vec<u16> = (0..64u16).map(|k| k * 4).collect();
        run_phase_split_sweep::<4, 4>("deep_insert_split", &big, &OpSpec::Toggle(126), &mut totals);
        run_phase_split_sweep::<4, 4>("deep_delete_merge", &big, &OpSpec::Toggle(0), &mut totals);
        run_phase_split_sweep::<4, 4>(
            "deep_two_parent_split",
            &big,
            &OpSpec::Pair(2, 250),
            &mut totals,
        );
        run_phase_split_sweep::<4, 4>(
            "deep_two_parent_delete",
            &big,
            &OpSpec::Pair(0, 252),
            &mut totals,
        );
        run_phase_split_sweep::<4, 4>(
            "deep_two_parent_mixed",
            &big,
            &OpSpec::Pair(0, 250),
            &mut totals,
        );
        run_phase_split_sweep::<4, 4>("deep_equal_noop", &big, &OpSpec::Pair(12, 12), &mut totals);

        // Non-vacuity: every single hook kind actually fired and panicked.
        assert!(totals[Hook::Ord as usize] > 0, "Ord hook never panicked");
        assert!(totals[Hook::Eq as usize] > 0, "Eq hook never panicked");
        assert!(
            totals[Hook::Clone as usize] > 0,
            "Clone hook never panicked"
        );
        assert!(totals[Hook::Drop as usize] > 0, "Drop hook never panicked");
    }

    /// Phase-split unwind sweep at the default production `64x64` (`LEAF x FANOUT`)
    /// seams: leaf split at 64 -> 65, leaf rebalance/merge at 32 -> 31, and
    /// cross-leaf `toggle_pair`.
    #[test]
    fn phase_split_unwind_sweep_boundary_tree_64x64() {
        let mut totals = [0usize; 4];

        let full_64: Vec<u16> = (0..64u16).map(|k| k * 2).collect();
        run_phase_split_sweep::<LEAF, FANOUT>(
            "prod_64_root_split",
            &full_64,
            &OpSpec::Toggle(65),
            &mut totals,
        );
        run_phase_split_sweep::<LEAF, FANOUT>(
            "prod_64_root_pair_split",
            &full_64,
            &OpSpec::Pair(1, 127),
            &mut totals,
        );

        // Two leaves of 32 keys each: deleting 1 key forces leaf merge -> root collapse.
        let two_32: Vec<u16> = (0..65u16).map(|k| k * 2).collect();
        run_phase_split_sweep::<LEAF, FANOUT>(
            "prod_64_leaf_merge_collapse",
            &two_32,
            &OpSpec::Pair(0, 128),
            &mut totals,
        );

        // Two leaves (32 + 64 = 96 keys): deleting from the 32-key leaf forces rebalance (Clone + Drop).
        let rebal_64: Vec<u16> = (0..96u16).map(|k| k * 2).collect();
        run_phase_split_sweep::<LEAF, FANOUT>(
            "prod_64_leaf_rebalance_delete",
            &rebal_64,
            &OpSpec::Toggle(0),
            &mut totals,
        );

        assert!(
            totals[Hook::Ord as usize] > 0,
            "64x64 Ord hook never panicked"
        );
        assert!(
            totals[Hook::Eq as usize] > 0,
            "64x64 Eq hook never panicked"
        );
        assert!(
            totals[Hook::Clone as usize] > 0,
            "64x64 Clone hook never panicked"
        );
        assert!(
            totals[Hook::Drop as usize] > 0,
            "64x64 Drop hook never panicked"
        );
    }
}
