//! Payload-independent centered interval index.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::marker::PhantomData;

use crate::{Cut, Interval, OrderedDomain};

use super::{TreeError, TreeLimits, reserve};

const NONE: u32 = u32::MAX;
// Each partition halves both child sizes (`left <= n/2`, `right < n/2`), so for
// `n < u32::MAX` the recursion depth is at most 32 and DFS retains at most one
// pending sibling per level plus the active child (<= 33 entries).
const WALK_STACK: usize = 34;

#[inline]
const fn use_inline_pivot<V>() -> bool {
    core::mem::size_of::<Cut<V>>() <= 16 && !core::mem::needs_drop::<V>()
}

#[derive(Debug)]
struct InlineNode<V> {
    pivot: Cut<V>,
    bucket_start: u32,
    bucket_end: u32,
    left: u32,
    right: u32,
}

#[derive(Debug)]
struct IndexedNode {
    pivot: u32,
    bucket_start: u32,
    bucket_end: u32,
    left: u32,
    right: u32,
}

trait NodeView<V> {
    fn fields<'a>(&'a self, spans: &'a [Interval<V>]) -> (&'a Cut<V>, u32, u32, u32, u32);
}

impl<V> NodeView<V> for InlineNode<V> {
    #[inline]
    fn fields<'a>(&'a self, _spans: &'a [Interval<V>]) -> (&'a Cut<V>, u32, u32, u32, u32) {
        (
            &self.pivot,
            self.bucket_start,
            self.bucket_end,
            self.left,
            self.right,
        )
    }
}

impl<V> NodeView<V> for IndexedNode {
    #[inline]
    fn fields<'a>(&'a self, spans: &'a [Interval<V>]) -> (&'a Cut<V>, u32, u32, u32, u32) {
        (
            spans[slot(self.pivot)].lo(),
            self.bucket_start,
            self.bucket_end,
            self.left,
            self.right,
        )
    }
}

#[derive(Debug)]
enum Nodes<V> {
    Inline(Box<[InlineNode<V>]>),
    Indexed(Box<[IndexedNode]>),
}

enum NodeVec<V> {
    Inline(Vec<InlineNode<V>>),
    Indexed(Vec<IndexedNode>),
}

impl<V> NodeVec<V> {
    fn into_boxed(self) -> Nodes<V> {
        match self {
            Self::Inline(nodes) => Nodes::Inline(nodes.into_boxed_slice()),
            Self::Indexed(nodes) => Nodes::Indexed(nodes.into_boxed_slice()),
        }
    }
}

#[derive(Debug)]
pub(super) struct Index<V> {
    nodes: Nodes<V>,
    /// Cold per-node minimum upper cut index across the node's subtree, read
    /// only by `contained_in` (`Inside`) queries when `q.lo() <= pivot < q.hi()`.
    min_hi: Box<[u32]>,
    lower: Box<[u32]>,
    upper: Box<[u32]>,
    pub(super) depth: u8,
}

struct Builder<'a, V, F> {
    span_at: F,
    nodes: NodeVec<V>,
    min_hi: Vec<u32>,
    lower: Vec<u32>,
    upper: Vec<u32>,
    depth: u8,
    _marker: PhantomData<&'a V>,
}

impl<'a, V: OrderedDomain, F: Fn(usize) -> &'a Interval<V>> Builder<'a, V, F> {
    fn partition(
        &mut self,
        order: &mut [u32],
        scratch: &mut Vec<u32>,
        node_limit: usize,
        depth: u8,
    ) -> Result<Option<(u32, u32)>, TreeError> {
        if order.is_empty() {
            return Ok(None);
        }
        if self.min_hi.len() >= node_limit {
            return Err(TreeError::NodeLimit);
        }

        self.depth = self.depth.max(depth);
        debug_assert!(depth <= 32);

        let pivot_id = order[order.len() / 2];
        let pivot = (self.span_at)(slot(pivot_id)).lo();
        let right_start = order.partition_point(|&id| (self.span_at)(slot(id)).lo() <= pivot);
        let (candidates, right) = order.split_at_mut(right_start);

        // Strictly stable forward-cursor compaction preserves ascending `(lo, id)`
        // order across both `left` (written in-place into `candidates[..left_len]`)
        // and `bucket` (collected into `scratch`).
        scratch.clear();
        let mut left_len = 0_usize;
        for read in 0..candidates.len() {
            let id = candidates[read];
            if (self.span_at)(slot(id)).hi() <= pivot {
                candidates[left_len] = id;
                left_len += 1;
            } else {
                scratch.push(id);
            }
        }
        let left = &mut candidates[..left_len];
        debug_assert_ne!(scratch.as_slice(), [0_u32; 0]);

        let bucket_start = narrow(self.lower.len());
        self.lower.extend_from_slice(scratch);
        self.upper.extend_from_slice(scratch);
        let bucket_end = narrow(self.lower.len());
        if bucket_end - bucket_start > 1 {
            let span_at = &self.span_at;
            self.upper[slot(bucket_start)..slot(bucket_end)].sort_unstable_by(|&a, &b| {
                span_at(slot(b))
                    .hi()
                    .cmp(span_at(slot(a)).hi())
                    .then(a.cmp(&b))
            });
        }

        let mut subtree_min_hi = self.upper[slot(bucket_end) - 1];

        let node_id = narrow(self.min_hi.len());
        match &mut self.nodes {
            NodeVec::Inline(nodes) => nodes.push(InlineNode {
                pivot: pivot.clone(),
                bucket_start,
                bucket_end,
                left: NONE,
                right: NONE,
            }),
            NodeVec::Indexed(nodes) => nodes.push(IndexedNode {
                pivot: pivot_id,
                bucket_start,
                bucket_end,
                left: NONE,
                right: NONE,
            }),
        }
        self.min_hi.push(subtree_min_hi);

        let left_child = self.partition(left, scratch, node_limit, depth + 1)?;
        let right_child = self.partition(right, scratch, node_limit, depth + 1)?;

        // Every left-subtree interval satisfies `hi <= pivot < bucket.hi` and
        // `hi <= pivot < right.lo < right.hi`, so a nonempty left subtree always
        // owns the subtree's minimum upper cut.
        let left_id = match left_child {
            Some((id, child_min_hi)) => {
                subtree_min_hi = child_min_hi;
                id
            }
            None => NONE,
        };
        let right_id = match right_child {
            Some((id, child_min_hi)) => {
                if left_id == NONE
                    && (self.span_at)(slot(child_min_hi)).hi()
                        < (self.span_at)(slot(subtree_min_hi)).hi()
                {
                    subtree_min_hi = child_min_hi;
                }
                id
            }
            None => NONE,
        };

        let node_slot = slot(node_id);
        match &mut self.nodes {
            NodeVec::Inline(nodes) => {
                nodes[node_slot].left = left_id;
                nodes[node_slot].right = right_id;
            }
            NodeVec::Indexed(nodes) => {
                nodes[node_slot].left = left_id;
                nodes[node_slot].right = right_id;
            }
        }
        self.min_hi[node_slot] = subtree_min_hi;
        Ok(Some((node_id, subtree_min_hi)))
    }
}

impl<V: OrderedDomain> Index<V> {
    #[inline]
    pub(super) fn empty_index() -> Self {
        let nodes = if const { use_inline_pivot::<V>() } {
            Nodes::Inline(Box::default())
        } else {
            Nodes::Indexed(Box::default())
        };
        Self {
            nodes,
            min_hi: Box::default(),
            lower: Box::default(),
            upper: Box::default(),
            depth: 0,
        }
    }

    pub(super) fn build_with<'a, F>(
        count: usize,
        span_at: F,
        limits: TreeLimits,
    ) -> Result<Self, TreeError>
    where
        V: 'a,
        F: Fn(usize) -> &'a Interval<V>,
    {
        if count > limits.offsets() {
            return Err(TreeError::OffsetLimit);
        }
        if count == 0 {
            return Ok(Self::empty_index());
        }
        let node_cap = count.min(limits.nodes());
        let nodes = if const { use_inline_pivot::<V>() } {
            NodeVec::Inline(reserve(node_cap)?)
        } else {
            NodeVec::Indexed(reserve(node_cap)?)
        };
        let mut builder = Builder {
            span_at,
            nodes,
            min_hi: reserve(node_cap)?,
            lower: reserve(count)?,
            upper: reserve(count)?,
            depth: 0,
            _marker: PhantomData,
        };
        let mut order = reserve(count)?;
        order.extend(0..narrow(count));
        let span_at = &builder.span_at;
        order.sort_unstable_by(|&a, &b| {
            span_at(slot(a))
                .lo()
                .cmp(span_at(slot(b)).lo())
                .then(a.cmp(&b))
        });
        let mut scratch = reserve(count)?;
        builder.partition(&mut order, &mut scratch, limits.nodes(), 1)?;
        Ok(Self {
            nodes: builder.nodes.into_boxed(),
            min_hi: builder.min_hi.into_boxed_slice(),
            lower: builder.lower.into_boxed_slice(),
            upper: builder.upper.into_boxed_slice(),
            depth: builder.depth,
        })
    }

    #[inline]
    pub(super) fn stab<'a>(&'a self, spans: &'a [Interval<V>], point: &'a V) -> Cursor<'a, V> {
        let next = if self.min_hi.is_empty() { NONE } else { 0 };
        Cursor {
            index: self,
            spans,
            state: CursorState::Stab {
                point,
                next,
                bucket_start: 0,
                bucket_end: 0,
                scan_upper: false,
            },
        }
    }

    #[inline]
    pub(super) fn cover<'a>(
        &'a self,
        spans: &'a [Interval<V>],
        query: &'a Interval<V>,
    ) -> Cursor<'a, V> {
        let next = if self.min_hi.is_empty() { NONE } else { 0 };
        Cursor {
            index: self,
            spans,
            state: CursorState::Cover {
                query,
                next,
                bucket_start: 0,
                bucket_end: 0,
                mode: CoverScan::Lower,
            },
        }
    }

    #[inline]
    pub(super) fn empty<'a>(&'a self, spans: &'a [Interval<V>]) -> Cursor<'a, V> {
        Cursor {
            index: self,
            spans,
            state: CursorState::Empty,
        }
    }

    #[inline]
    pub(super) fn all<'a>(&'a self, spans: &'a [Interval<V>]) -> Cursor<'a, V> {
        Cursor {
            index: self,
            spans,
            state: CursorState::All {
                next: 0,
                end: spans.len(),
            },
        }
    }

    #[inline]
    pub(super) fn walk<'a>(
        &'a self,
        spans: &'a [Interval<V>],
        query: WalkQuery<'a, V>,
    ) -> Cursor<'a, V> {
        if self.min_hi.is_empty() {
            return self.empty(spans);
        }
        let nodes = [0_u32; WALK_STACK];
        Cursor {
            index: self,
            spans,
            state: CursorState::Walk {
                query,
                nodes,
                lower_flags: 1,
                upper_flags: 1,
                len: 1,
                bucket_start: 0,
                bucket_end: 0,
                scan: OverlapScan::All,
            },
        }
    }
}

#[inline]
fn narrow(value: usize) -> u32 {
    u32::try_from(value).expect("index limited to fewer than u32::MAX records")
}

#[inline]
fn slot(value: u32) -> usize {
    value as usize
}

#[derive(Debug)]
pub(super) enum WalkQuery<'a, V> {
    Overlap(&'a Interval<V>),
    Inside(&'a Interval<V>),
}

impl<V> Copy for WalkQuery<'_, V> {}
impl<V> Clone for WalkQuery<'_, V> {
    fn clone(&self) -> Self {
        *self
    }
}

#[derive(Clone, Copy, Debug)]
enum OverlapScan {
    All,
    Lower,
    Upper,
}

#[derive(Clone, Copy, Debug)]
enum CoverScan {
    Lower,
    Upper,
    Straddle,
}

#[derive(Debug)]
enum CursorState<'a, V> {
    Empty,
    All {
        next: usize,
        end: usize,
    },
    Stab {
        point: &'a V,
        next: u32,
        bucket_start: u32,
        bucket_end: u32,
        scan_upper: bool,
    },
    Cover {
        query: &'a Interval<V>,
        next: u32,
        bucket_start: u32,
        bucket_end: u32,
        mode: CoverScan,
    },
    Walk {
        query: WalkQuery<'a, V>,
        nodes: [u32; WALK_STACK],
        lower_flags: u64,
        upper_flags: u64,
        len: u8,
        bucket_start: u32,
        bucket_end: u32,
        scan: OverlapScan,
    },
}

#[derive(Debug)]
pub(super) struct Cursor<'a, V> {
    index: &'a Index<V>,
    spans: &'a [Interval<V>],
    state: CursorState<'a, V>,
}

#[inline]
fn push_walk_flagged(
    nodes: &mut [u32; WALK_STACK],
    lower_flags: &mut u64,
    upper_flags: &mut u64,
    len: &mut u8,
    node: u32,
    has_lower: bool,
    has_upper: bool,
) {
    if node != NONE {
        let idx = usize::from(*len);
        nodes[idx] = node;
        let bit = 1_u64 << idx;
        *lower_flags = (*lower_flags & !bit) | (u64::from(has_lower) << idx);
        *upper_flags = (*upper_flags & !bit) | (u64::from(has_upper) << idx);
        *len += 1;
    }
}

#[inline]
fn push_walk_plain(nodes: &mut [u32; WALK_STACK], len: &mut u8, node: u32) {
    if node != NONE {
        nodes[usize::from(*len)] = node;
        *len += 1;
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "monomorphized single-path stab traversal keeps all cursor state in registers"
)]
#[inline]
fn stab_loop<V: OrderedDomain, N: NodeView<V>>(
    nodes: &[N],
    lower: &[u32],
    upper: &[u32],
    spans: &[Interval<V>],
    point: &V,
    next: &mut u32,
    bucket_start: &mut u32,
    bucket_end: &mut u32,
    scan_upper: &mut bool,
) -> Option<usize> {
    loop {
        if *bucket_start < *bucket_end {
            let pos = *bucket_start;
            *bucket_start = pos + 1;
            if *scan_upper {
                let record = slot(upper[slot(pos)]);
                if spans[record].hi().ge_above(point) {
                    return Some(record);
                }
            } else {
                let record = slot(lower[slot(pos)]);
                if spans[record].lo().le_below(point) {
                    return Some(record);
                }
            }
            *bucket_start = *bucket_end;
            continue;
        }
        if *next == NONE {
            return None;
        }
        let (pivot, b_start, b_end, left, right) = nodes[slot(*next)].fields(spans);
        *bucket_start = b_start;
        *bucket_end = b_end;
        if pivot.le_below(point) {
            *next = right;
            *scan_upper = true;
        } else {
            *next = left;
            *scan_upper = false;
        }
    }
}

#[inline]
fn stab_next<V: OrderedDomain>(
    index: &Index<V>,
    spans: &[Interval<V>],
    point: &V,
    next: &mut u32,
    bucket_start: &mut u32,
    bucket_end: &mut u32,
    scan_upper: &mut bool,
) -> Option<usize> {
    match &index.nodes {
        Nodes::Inline(nodes) => stab_loop(
            nodes,
            &index.lower,
            &index.upper,
            spans,
            point,
            next,
            bucket_start,
            bucket_end,
            scan_upper,
        ),
        Nodes::Indexed(nodes) => stab_loop(
            nodes,
            &index.lower,
            &index.upper,
            spans,
            point,
            next,
            bucket_start,
            bucket_end,
            scan_upper,
        ),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "monomorphized single-path cover traversal keeps all cursor state in registers"
)]
#[inline]
fn cover_loop<V: OrderedDomain, N: NodeView<V>>(
    nodes: &[N],
    lower: &[u32],
    upper: &[u32],
    spans: &[Interval<V>],
    query: &Interval<V>,
    next: &mut u32,
    bucket_start: &mut u32,
    bucket_end: &mut u32,
    mode: &mut CoverScan,
) -> Option<usize> {
    loop {
        if *bucket_start < *bucket_end {
            let pos = *bucket_start;
            *bucket_start = pos + 1;
            match *mode {
                CoverScan::Lower => {
                    let record = slot(lower[slot(pos)]);
                    if spans[record].lo() <= query.lo() {
                        return Some(record);
                    }
                    *bucket_start = *bucket_end;
                }
                CoverScan::Upper => {
                    let record = slot(upper[slot(pos)]);
                    if spans[record].hi() >= query.hi() {
                        return Some(record);
                    }
                    *bucket_start = *bucket_end;
                }
                CoverScan::Straddle => {
                    let record = slot(lower[slot(pos)]);
                    let span = &spans[record];
                    if span.lo() > query.lo() {
                        *bucket_start = *bucket_end;
                    } else if span.hi() >= query.hi() {
                        return Some(record);
                    }
                }
            }
            continue;
        }
        if *next == NONE {
            return None;
        }
        let (pivot, b_start, b_end, left, right) = nodes[slot(*next)].fields(spans);
        *bucket_start = b_start;
        *bucket_end = b_end;
        if query.hi() <= pivot {
            *next = left;
            *mode = CoverScan::Lower;
        } else if query.lo() > pivot {
            *next = right;
            *mode = CoverScan::Upper;
        } else {
            *next = NONE;
            *mode = CoverScan::Straddle;
        }
    }
}

#[inline]
fn cover_next<V: OrderedDomain>(
    index: &Index<V>,
    spans: &[Interval<V>],
    query: &Interval<V>,
    next: &mut u32,
    bucket_start: &mut u32,
    bucket_end: &mut u32,
    mode: &mut CoverScan,
) -> Option<usize> {
    match &index.nodes {
        Nodes::Inline(nodes) => cover_loop(
            nodes,
            &index.lower,
            &index.upper,
            spans,
            query,
            next,
            bucket_start,
            bucket_end,
            mode,
        ),
        Nodes::Indexed(nodes) => cover_loop(
            nodes,
            &index.lower,
            &index.upper,
            spans,
            query,
            next,
            bucket_start,
            bucket_end,
            mode,
        ),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "monomorphized walk step avoids per-node layout dispatch and lets LLVM eliminate inactive query arms"
)]
#[inline]
fn walk_loop<V: OrderedDomain, N: NodeView<V>>(
    nodes_slice: &[N],
    min_hi: &[u32],
    lower: &[u32],
    upper: &[u32],
    spans: &[Interval<V>],
    query: WalkQuery<'_, V>,
    stack: &mut [u32; WALK_STACK],
    lower_flags: &mut u64,
    upper_flags: &mut u64,
    len: &mut u8,
    bucket_start: &mut u32,
    bucket_end: &mut u32,
    scan: &mut OverlapScan,
) -> Option<usize> {
    loop {
        if *bucket_start < *bucket_end {
            let pos = *bucket_start;
            *bucket_start = pos + 1;
            match query {
                WalkQuery::Overlap(q) => match *scan {
                    OverlapScan::All => return Some(slot(lower[slot(pos)])),
                    OverlapScan::Lower => {
                        let record = slot(lower[slot(pos)]);
                        if spans[record].lo() < q.hi() {
                            return Some(record);
                        }
                        *bucket_start = *bucket_end;
                    }
                    OverlapScan::Upper => {
                        let record = slot(upper[slot(pos)]);
                        if spans[record].hi() > q.lo() {
                            return Some(record);
                        }
                        *bucket_start = *bucket_end;
                    }
                },
                WalkQuery::Inside(q) => {
                    let record = slot(lower[slot(pos)]);
                    let candidate = &spans[record];
                    if candidate.lo() >= q.lo() && candidate.hi() <= q.hi() {
                        return Some(record);
                    }
                }
            }
            continue;
        }

        let next_len = len.checked_sub(1)?;
        *len = next_len;
        let top = usize::from(next_len);
        let node_slot = slot(stack[top]);
        let (pivot, b_start, b_end, left, right) = nodes_slice[node_slot].fields(spans);
        match query {
            WalkQuery::Overlap(q) => {
                let bit = 1_u64 << top;
                let has_lower = (*lower_flags & bit) != 0;
                let has_upper = (*upper_flags & bit) != 0;
                *bucket_start = b_start;
                *bucket_end = b_end;
                if has_upper && q.hi() <= pivot {
                    push_walk_flagged(
                        stack,
                        lower_flags,
                        upper_flags,
                        len,
                        left,
                        has_lower,
                        has_upper,
                    );
                    *scan = OverlapScan::Lower;
                } else if has_lower && q.lo() > pivot {
                    push_walk_flagged(
                        stack,
                        lower_flags,
                        upper_flags,
                        len,
                        right,
                        has_lower,
                        has_upper,
                    );
                    *scan = OverlapScan::Upper;
                } else {
                    push_walk_flagged(
                        stack,
                        lower_flags,
                        upper_flags,
                        len,
                        right,
                        false,
                        has_upper,
                    );
                    push_walk_flagged(stack, lower_flags, upper_flags, len, left, has_lower, false);
                    *scan = OverlapScan::All;
                }
            }
            WalkQuery::Inside(q) => {
                if pivot < q.lo() {
                    push_walk_plain(stack, len, right);
                    continue;
                }
                if pivot >= q.hi() {
                    push_walk_plain(stack, len, left);
                    continue;
                }
                if spans[slot(min_hi[node_slot])].hi() > q.hi() {
                    continue;
                }
                *bucket_start = b_start;
                *bucket_end = b_end;
                push_walk_plain(stack, len, right);
                push_walk_plain(stack, len, left);
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "inline state-machine step takes unpacked cursor fields to let LLVM eliminate inactive variants"
)]
#[inline]
fn walk_next<V: OrderedDomain>(
    index: &Index<V>,
    spans: &[Interval<V>],
    query: WalkQuery<'_, V>,
    nodes: &mut [u32; WALK_STACK],
    lower_flags: &mut u64,
    upper_flags: &mut u64,
    len: &mut u8,
    bucket_start: &mut u32,
    bucket_end: &mut u32,
    scan: &mut OverlapScan,
) -> Option<usize> {
    match &index.nodes {
        Nodes::Inline(nodes_slice) => walk_loop(
            nodes_slice,
            &index.min_hi,
            &index.lower,
            &index.upper,
            spans,
            query,
            nodes,
            lower_flags,
            upper_flags,
            len,
            bucket_start,
            bucket_end,
            scan,
        ),
        Nodes::Indexed(nodes_slice) => walk_loop(
            nodes_slice,
            &index.min_hi,
            &index.lower,
            &index.upper,
            spans,
            query,
            nodes,
            lower_flags,
            upper_flags,
            len,
            bucket_start,
            bucket_end,
            scan,
        ),
    }
}

impl<V: OrderedDomain> Iterator for Cursor<'_, V> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        match &mut self.state {
            CursorState::Empty => None,
            CursorState::All { next, end } => {
                if *next < *end {
                    let record = *next;
                    *next = record + 1;
                    Some(record)
                } else {
                    None
                }
            }
            CursorState::Stab {
                point,
                next,
                bucket_start,
                bucket_end,
                scan_upper,
            } => stab_next(
                self.index,
                self.spans,
                point,
                next,
                bucket_start,
                bucket_end,
                scan_upper,
            ),
            CursorState::Cover {
                query,
                next,
                bucket_start,
                bucket_end,
                mode,
            } => cover_next(
                self.index,
                self.spans,
                query,
                next,
                bucket_start,
                bucket_end,
                mode,
            ),
            CursorState::Walk {
                query,
                nodes,
                lower_flags,
                upper_flags,
                len,
                bucket_start,
                bucket_end,
                scan,
            } => walk_next(
                self.index,
                self.spans,
                *query,
                nodes,
                lower_flags,
                upper_flags,
                len,
                bucket_start,
                bucket_end,
                scan,
            ),
        }
    }
}
