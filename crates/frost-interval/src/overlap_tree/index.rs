//! Payload-independent centered interval index.

use alloc::vec::Vec;
use core::ops::Range;

use crate::{Interval, OrderedDomain};

use super::{TreeError, TreeLimits, reserve};

const NONE: u32 = u32::MAX;
const STACK: usize = 64;
const LOWER: u8 = 1;
const UPPER: u8 = 2;

#[derive(Debug)]
struct Node {
    pivot: u32,
    bucket: Range<u32>,
    left: u32,
    right: u32,
    min_lo: u32,
    max_lo: u32,
    min_hi: u32,
    max_hi: u32,
}

#[derive(Debug)]
pub(super) struct Index {
    nodes: Vec<Node>,
    lower: Vec<u32>,
    upper: Vec<u32>,
    pub(super) depth: u8,
}

impl Index {
    pub(super) fn build<V: OrderedDomain>(
        spans: &[&Interval<V>],
        limits: TreeLimits,
    ) -> Result<Self, TreeError> {
        let count = spans.len();
        if count > limits.offsets() {
            return Err(TreeError::OffsetLimit);
        }
        let mut index = Self {
            nodes: reserve(count.min(limits.nodes()))?,
            lower: reserve(count)?,
            upper: reserve(count)?,
            depth: 0,
        };
        if count != 0 {
            let mut order = reserve(count)?;
            order.extend(0..narrow(count));
            order.sort_unstable_by(|&a, &b| {
                spans[slot(a)].lo().cmp(spans[slot(b)].lo()).then(a.cmp(&b))
            });
            index.partition(spans, &mut order, &mut reserve(count)?, limits.nodes(), 1)?;
        }
        Ok(index)
    }

    fn partition<V: OrderedDomain>(
        &mut self,
        spans: &[&Interval<V>],
        order: &mut [u32],
        scratch: &mut Vec<u32>,
        node_limit: usize,
        depth: u8,
    ) -> Result<u32, TreeError> {
        if order.is_empty() {
            return Ok(NONE);
        }
        if self.nodes.len() >= node_limit {
            return Err(TreeError::NodeLimit);
        }

        self.depth = self.depth.max(depth);
        debug_assert!(depth <= 32);
        let pivot_id = order[order.len() / 2];
        let pivot = spans[slot(pivot_id)].lo();
        let extrema = Extrema::of(spans, order);
        let right_start = order.partition_point(|&id| spans[slot(id)].lo() <= pivot);
        let (candidates, right) = order.split_at_mut(right_start);
        scratch.clear();
        scratch.extend(
            candidates
                .iter()
                .copied()
                .filter(|&id| spans[slot(id)].hi() <= pivot),
        );
        let left_len = scratch.len();
        scratch.extend(
            candidates
                .iter()
                .copied()
                .filter(|&id| spans[slot(id)].hi() > pivot),
        );
        candidates.copy_from_slice(scratch);
        let (left, bucket) = candidates.split_at_mut(left_len);
        debug_assert_ne!(bucket, [0u32; 0]);
        let start = narrow(self.lower.len());
        self.lower.extend_from_slice(bucket);
        self.upper.extend_from_slice(bucket);
        self.upper[slot(start)..].sort_unstable_by(|&a, &b| {
            spans[slot(b)].hi().cmp(spans[slot(a)].hi()).then(a.cmp(&b))
        });
        let node_id = narrow(self.nodes.len());
        self.nodes.push(Node {
            pivot: pivot_id,
            bucket: start..narrow(self.lower.len()),
            left: NONE,
            right: NONE,
            min_lo: extrema.min_lo,
            max_lo: extrema.max_lo,
            min_hi: extrema.min_hi,
            max_hi: extrema.max_hi,
        });
        let left = self.partition(spans, left, scratch, node_limit, depth + 1)?;
        let right = self.partition(spans, right, scratch, node_limit, depth + 1)?;
        self.nodes[slot(node_id)].left = left;
        self.nodes[slot(node_id)].right = right;
        Ok(node_id)
    }

    pub(super) fn query<'a, V: OrderedDomain>(
        &'a self,
        spans: &'a [Interval<V>],
        query: Query<'a, V>,
    ) -> Cursor<'a, V> {
        let mut cursor = Cursor {
            index: self,
            spans,
            query,
            nodes: [0; STACK],
            flags: [0; STACK],
            len: 0,
            bucket: 0..0,
            scan: Scan::All,
        };
        if !self.nodes.is_empty() && !matches!(&query, Query::Empty) {
            cursor.push(0, LOWER | UPPER);
        }
        cursor
    }
}

struct Extrema {
    min_lo: u32,
    max_lo: u32,
    min_hi: u32,
    max_hi: u32,
}

impl Extrema {
    fn of<V: OrderedDomain>(spans: &[&Interval<V>], order: &[u32]) -> Self {
        let first = order[0];
        let mut min_hi = first;
        let mut max_hi = first;
        for &id in &order[1..] {
            if spans[slot(id)].hi() < spans[slot(min_hi)].hi() {
                min_hi = id;
            }
            if spans[slot(id)].hi() > spans[slot(max_hi)].hi() {
                max_hi = id;
            }
        }
        Self {
            min_lo: first,
            max_lo: order[order.len() - 1],
            min_hi,
            max_hi,
        }
    }
}

fn narrow(value: usize) -> u32 {
    u32::try_from(value).expect("index limited to fewer than u32::MAX records")
}

fn slot(value: u32) -> usize {
    value as usize
}

#[derive(Debug)]
pub(super) enum Query<'a, V> {
    Empty,
    Point(&'a V),
    Overlap(&'a Interval<V>),
    Inside(&'a Interval<V>),
    Cover(&'a Interval<V>),
    All,
}

impl<V> Copy for Query<'_, V> {}
impl<V> Clone for Query<'_, V> {
    fn clone(&self) -> Self {
        *self
    }
}

#[derive(Clone, Copy, Debug)]
enum Scan {
    All,
    Lower,
    Upper,
    Filter,
}

#[derive(Debug)]
pub(super) struct Cursor<'a, V> {
    index: &'a Index,
    spans: &'a [Interval<V>],
    query: Query<'a, V>,
    nodes: [u32; STACK],
    flags: [u8; STACK],
    len: usize,
    bucket: Range<u32>,
    scan: Scan,
}

impl<V: OrderedDomain> Cursor<'_, V> {
    fn push(&mut self, node: u32, flags: u8) {
        if node != NONE {
            // DFS retains at most one pending sibling per level.
            self.nodes[self.len] = node;
            self.flags[self.len] = flags;
            self.len += 1;
        }
    }

    fn select(&mut self, node: &Node, flags: u8) {
        let pivot = self.spans[slot(node.pivot)].lo();
        self.bucket = node.bucket.clone();
        match self.query {
            Query::Point(point) => {
                if pivot.le_below(point) {
                    self.push(node.right, flags);
                    self.scan = Scan::Upper;
                } else {
                    self.push(node.left, flags);
                    self.scan = Scan::Lower;
                }
            }
            Query::Overlap(query) => {
                if flags & UPPER != 0 && query.hi() <= pivot {
                    self.push(node.left, flags);
                    self.scan = Scan::Lower;
                } else if flags & LOWER != 0 && query.lo() > pivot {
                    self.push(node.right, flags);
                    self.scan = Scan::Upper;
                } else {
                    // Children beyond a boundary of the query inherit that fact.
                    self.push(node.right, flags & UPPER);
                    self.push(node.left, flags & LOWER);
                    self.scan = Scan::All;
                }
            }
            Query::Inside(query) => {
                if self.spans[slot(node.max_lo)].lo() < query.lo()
                    || self.spans[slot(node.min_hi)].hi() > query.hi()
                {
                    self.bucket = 0..0;
                } else {
                    self.push(node.right, flags);
                    self.push(node.left, flags);
                    self.scan = Scan::Filter;
                }
            }
            Query::Cover(query) => {
                if self.spans[slot(node.min_lo)].lo() > query.lo()
                    || self.spans[slot(node.max_hi)].hi() < query.hi()
                {
                    self.bucket = 0..0;
                } else {
                    self.push(node.right, flags);
                    self.push(node.left, flags);
                    self.scan = Scan::Filter;
                }
            }
            Query::All => {
                self.push(node.right, flags);
                self.push(node.left, flags);
                self.scan = Scan::All;
            }
            Query::Empty => unreachable!("empty queries never visit the root"),
        }
    }

    fn accepts(&self, span: &Interval<V>) -> bool {
        match (self.scan, self.query) {
            (Scan::All, _) => true,
            (Scan::Lower, Query::Point(point)) => span.lo().le_below(point),
            (Scan::Upper, Query::Point(point)) => span.hi().ge_above(point),
            (Scan::Lower, Query::Overlap(query)) => span.lo() < query.hi(),
            (Scan::Upper, Query::Overlap(query)) => span.hi() > query.lo(),
            (Scan::Filter, Query::Inside(query)) => {
                span.lo() >= query.lo() && span.hi() <= query.hi()
            }
            (Scan::Filter, Query::Cover(query)) => {
                span.lo() <= query.lo() && span.hi() >= query.hi()
            }
            _ => unreachable!("each scan is selected for its query"),
        }
    }
}

impl<V: OrderedDomain> Iterator for Cursor<'_, V> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        loop {
            if let Some(position) = self.bucket.next() {
                let order = if matches!(self.scan, Scan::Upper) {
                    &self.index.upper
                } else {
                    &self.index.lower
                };
                let record = slot(order[slot(position)]);
                if self.accepts(&self.spans[record]) {
                    return Some(record);
                }
                if !matches!(self.scan, Scan::Filter) {
                    self.bucket = 0..0;
                }
            } else {
                self.len = self.len.checked_sub(1)?;
                self.select(
                    &self.index.nodes[slot(self.nodes[self.len])],
                    self.flags[self.len],
                );
            }
        }
    }
}
