//! Cursor-driven, leapfrog, candidate-cover, and `2^16`-windowed execution
//! engines for [`IntSetExpr`](super::IntSetExpr).

use alloc::boxed::Box;
use alloc::collections::BinaryHeap;
use alloc::vec::Vec;
use core::cmp::Reverse;
use core::fmt;
use core::iter::FusedIterator;
use core::marker::PhantomData;

use crate::integer::IntKey;
use crate::integer::chunked::Container;
use crate::integer::set::FrozenIntSet;
use crate::integer::storage::{Storage, StorageReprRef, Word};
use crate::layout::{LOW_BITS, WORDS};
use frost_domain::IntWord as _;

use super::arena::{Arena, EvalScratch, NodeKind, Plan};
use super::bounds::{IntSetCardinalityBounds, combine_range, envelope_intersection, size_hint_for};
use super::leaf::{DynCursor, DynLeaf};

/// Fan-in threshold below which a linear frontier scan outperforms a binary
/// heap during candidate-cover enumeration.
const LINEAR_FRONTIER_MAX: usize = 8;

///Inline stack capacity for 64-bit word-parallel windowed evaluation.
const INLINE_BLOCK_DEPTH: usize = 32;

#[inline]
fn word_max<W: Word>() -> W {
    W::from_u64(super::bounds::word_max_u64::<W>())
}

#[inline]
fn full_encoded_bounds<W: Word>(plan: &Plan<'_, W>, range: Option<(W, W)>) -> Option<(W, W)> {
    let env = plan.envelope()?;
    let clipped = match range {
        Some((lo, hi)) => {
            if lo > hi {
                return None;
            }
            envelope_intersection(Some(env), Some((lo.to_u64(), hi.to_u64())))?
        }
        None => env,
    };
    Some((W::from_u64(clipped.0), W::from_u64(clipped.1)))
}

/// Low-level ascending unique encoded word driver backing [`IntSetExprIter`],
/// [`IntSetExpr::first`](super::IntSetExpr::first),
/// [`IntSetExpr::is_empty`](super::IntSetExpr::is_empty), and fallback counting
/// or materialization.
pub(crate) enum WordDriver<'e, 'a, W: Word> {
    Empty,
    SingleLeaf {
        cursor: Box<DynCursor<'a, W>>,
        hi: W,
        next: Option<W>,
    },
    ProbeAll {
        driver: Box<DynCursor<'a, W>>,
        probes: Vec<&'a DynLeaf<'a, W>>,
        hi: W,
        next: Option<W>,
    },
    LeapfrogAll {
        cursors: Vec<Box<DynCursor<'a, W>>>,
        hi: W,
        target: Option<W>,
        need_advance: bool,
    },
    CoverSingle {
        arena: &'e Arena<'a, W>,
        cursor: Box<DynCursor<'a, W>>,
        hi: W,
        next: Option<W>,
        scratch: EvalScratch,
    },
    CoverLinear {
        arena: &'e Arena<'a, W>,
        slots: Vec<(Option<W>, Box<DynCursor<'a, W>>)>,
        hi: W,
        scratch: EvalScratch,
    },
    CoverHeap {
        arena: &'e Arena<'a, W>,
        cursors: Vec<Box<DynCursor<'a, W>>>,
        heap: BinaryHeap<Reverse<(W, usize)>>,
        hi: W,
        scratch: EvalScratch,
    },
}

impl<'e, 'a, W: Word> WordDriver<'e, 'a, W> {
    pub(crate) fn new(plan: &'e Plan<'a, W>, range: Option<(W, W)>) -> Self {
        let Some((lo, hi)) = full_encoded_bounds(plan, range) else {
            return Self::Empty;
        };
        match plan {
            Plan::Empty => Self::Empty,
            Plan::Leaf(leaf) | Plan::LeafRange { leaf, .. } => {
                let mut cursor = leaf.cursor();
                let next = cursor.seek_ge(lo).filter(|&w| w <= hi);
                if next.is_none() {
                    Self::Empty
                } else {
                    Self::SingleLeaf { cursor, hi, next }
                }
            }
            Plan::Arena(arena) => Self::from_arena(arena, lo, hi),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn from_arena(arena: &'e Arena<'a, W>, lo: W, hi: W) -> Self {
        // Peel any outer Range nodes to expose a flat All/Leaf if present.
        let mut inner = arena.root;
        let mut eff_lo = lo;
        let mut eff_hi = hi;
        while let NodeKind::Range {
            child,
            lo: r_lo,
            hi: r_hi,
        } = arena.nodes[inner as usize].kind
        {
            eff_lo = eff_lo.max(r_lo);
            eff_hi = eff_hi.min(r_hi);
            inner = child;
        }

        match &arena.nodes[inner as usize].kind {
            NodeKind::Leaf(lid) => {
                let mut cursor = arena.leaves[*lid as usize].cursor();
                let next = cursor.seek_ge(eff_lo).filter(|&w| w <= eff_hi);
                return if next.is_none() {
                    Self::Empty
                } else {
                    Self::SingleLeaf {
                        cursor,
                        hi: eff_hi,
                        next,
                    }
                };
            }
            NodeKind::All(children)
                if children.len() >= 2
                    && children
                        .iter()
                        .all(|&c| matches!(arena.nodes[c as usize].kind, NodeKind::Leaf(_))) =>
            {
                let mut leaves: Vec<&'a DynLeaf<'a, W>> = children
                    .iter()
                    .map(|&c| {
                        let NodeKind::Leaf(lid) = arena.nodes[c as usize].kind else {
                            unreachable!()
                        };
                        arena.leaves[lid as usize]
                    })
                    .collect();
                leaves.sort_unstable_by_key(|leaf| (leaf.cardinality(), leaf.probe_cost()));
                let min_card = leaves[0].cardinality();
                let second_card = leaves[1].cardinality();
                // Skewed flat conjunction: iterate smallest leaf and probe the rest in cost order.
                if min_card <= 256 || min_card.saturating_mul(8) < second_card {
                    let mut driver = leaves[0].cursor();
                    let next = driver.seek_ge(eff_lo).filter(|&w| w <= eff_hi);
                    if next.is_none() {
                        return Self::Empty;
                    }
                    let mut probes = leaves.split_off(1);
                    probes.sort_unstable_by_key(|leaf| (leaf.probe_cost(), leaf.cardinality()));
                    return Self::ProbeAll {
                        driver,
                        probes,
                        hi: eff_hi,
                        next,
                    };
                }
                // Comparable sizes: seekable leapfrog intersection across all cursors.
                let mut cursors: Vec<Box<DynCursor<'a, W>>> =
                    leaves.into_iter().map(DynLeaf::cursor).collect();
                let target = cursors[0].seek_ge(eff_lo).filter(|&w| w <= eff_hi);
                if target.is_none() {
                    return Self::Empty;
                }
                return Self::LeapfrogAll {
                    cursors,
                    hi: eff_hi,
                    target,
                    need_advance: false,
                };
            }
            _ => {}
        }

        // General mixed boolean plan: candidate-cover enumeration + iterative oracle.
        let cover_ids = arena.candidate_cover_leaves();
        if cover_ids.len() == 1 {
            let mut cursor = arena.leaves[cover_ids[0] as usize].cursor();
            let next = cursor.seek_ge(eff_lo).filter(|&w| w <= eff_hi);
            return if next.is_none() {
                Self::Empty
            } else {
                Self::CoverSingle {
                    arena,
                    cursor,
                    hi: eff_hi,
                    next,
                    scratch: EvalScratch::new(),
                }
            };
        }
        if cover_ids.len() <= LINEAR_FRONTIER_MAX {
            let mut slots = Vec::with_capacity(cover_ids.len());
            for lid in cover_ids {
                let mut cursor = arena.leaves[lid as usize].cursor();
                let cur = cursor.seek_ge(eff_lo).filter(|&w| w <= eff_hi);
                if cur.is_some() {
                    slots.push((cur, cursor));
                }
            }
            return if slots.is_empty() {
                Self::Empty
            } else {
                Self::CoverLinear {
                    arena,
                    slots,
                    hi: eff_hi,
                    scratch: EvalScratch::new(),
                }
            };
        }
        let mut cursors = Vec::with_capacity(cover_ids.len());
        let mut heap = BinaryHeap::with_capacity(cover_ids.len());
        for lid in cover_ids {
            let mut cursor = arena.leaves[lid as usize].cursor();
            if let Some(cur) = cursor.seek_ge(eff_lo).filter(|&w| w <= eff_hi) {
                let idx = cursors.len();
                cursors.push(cursor);
                heap.push(Reverse((cur, idx)));
            }
        }
        if heap.is_empty() {
            Self::Empty
        } else {
            Self::CoverHeap {
                arena,
                cursors,
                heap,
                hi: eff_hi,
                scratch: EvalScratch::new(),
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn next_word(&mut self) -> Option<W> {
        match self {
            Self::Empty => None,
            Self::SingleLeaf { cursor, hi, next } => {
                let out = (*next)?;
                *next = cursor.advance().filter(|&w| w <= *hi);
                Some(out)
            }
            Self::ProbeAll {
                driver,
                probes,
                hi,
                next,
            } => {
                while let Some(cand) = *next {
                    *next = driver.advance().filter(|&w| w <= *hi);
                    if probes.iter().all(|leaf| leaf.contains_word(cand)) {
                        return Some(cand);
                    }
                }
                None
            }
            Self::LeapfrogAll {
                cursors,
                hi,
                target,
                need_advance,
            } => {
                if *need_advance {
                    *need_advance = false;
                    *target = cursors[0].advance().filter(|&w| w <= *hi);
                }
                let mut cand = (*target)?;
                let k = cursors.len();
                let mut matched = 1_usize;
                let mut idx = 1_usize;
                while matched < k {
                    let Some(found) = cursors[idx].seek_ge(cand) else {
                        *target = None;
                        return None;
                    };
                    if found > *hi {
                        *target = None;
                        return None;
                    }
                    if found == cand {
                        matched += 1;
                    } else {
                        cand = found;
                        matched = 1;
                    }
                    idx += 1;
                    if idx == k {
                        idx = 0;
                    }
                }
                *target = Some(cand);
                *need_advance = true;
                Some(cand)
            }
            Self::CoverSingle {
                arena,
                cursor,
                hi,
                next,
                scratch,
            } => {
                while let Some(cand) = *next {
                    *next = cursor.advance().filter(|&w| w <= *hi);
                    if arena.eval_word(cand, scratch) {
                        return Some(cand);
                    }
                }
                None
            }
            Self::CoverLinear {
                arena,
                slots,
                hi,
                scratch,
            } => loop {
                let min_w = slots.iter().filter_map(|(w, _)| *w).min()?;
                for (cur, cursor) in slots.iter_mut() {
                    if *cur == Some(min_w) {
                        *cur = cursor.advance().filter(|&w| w <= *hi);
                    }
                }
                if arena.eval_word(min_w, scratch) {
                    return Some(min_w);
                }
            },
            Self::CoverHeap {
                arena,
                cursors,
                heap,
                hi,
                scratch,
            } => loop {
                let Reverse((min_w, idx)) = heap.pop()?;
                if let Some(next_w) = cursors[idx].advance().filter(|&w| w <= *hi) {
                    heap.push(Reverse((next_w, idx)));
                }
                while let Some(&Reverse((peek_w, _))) = heap.peek() {
                    if peek_w != min_w {
                        break;
                    }
                    let Reverse((_, dup_idx)) = heap.pop().expect("peeked duplicate entry");
                    if let Some(next_w) = cursors[dup_idx].advance().filter(|&w| w <= *hi) {
                        heap.push(Reverse((next_w, dup_idx)));
                    }
                }
                if arena.eval_word(min_w, scratch) {
                    return Some(min_w);
                }
            },
        }
    }
}

/// Ascending iterator over an [`IntSetExpr`](super::IntSetExpr) yielding
/// reconstructed logical keys by value without duplicates.
///
/// Supports optional encoded range bounds and offset/limit windowing. Only
/// yielded members are decoded to `K`; skipped members and rejected candidates
/// remain in encoded form.
///
/// Implements [`Iterator`] and [`FusedIterator`]. Does not implement
/// [`DoubleEndedIterator`] or [`ExactSizeIterator`].
pub struct IntSetExprIter<'e, 'a, K: IntKey> {
    driver: WordDriver<'e, 'a, K::Word>,
    bounds: IntSetCardinalityBounds,
    consumed: u128,
    skip_remaining: u64,
    limit_remaining: Option<usize>,
    exhausted: bool,
    key: PhantomData<K>,
}

impl<'e, 'a, K: IntKey> IntSetExprIter<'e, 'a, K> {
    pub(crate) fn new(
        plan: &'e Plan<'a, K::Word>,
        range: Option<(K::Word, K::Word)>,
        offset: u64,
        limit: Option<usize>,
    ) -> Self {
        let bounds = match range {
            Some((lo, hi)) => {
                combine_range(plan.bounds(), plan.envelope(), lo.to_u64(), hi.to_u64()).0
            }
            None => plan.bounds(),
        };
        let empty_window =
            bounds.is_empty() || limit == Some(0) || u128::from(offset) >= bounds.upper();
        if empty_window {
            return Self {
                driver: WordDriver::Empty,
                bounds: IntSetCardinalityBounds::empty(),
                consumed: 0,
                skip_remaining: 0,
                limit_remaining: Some(0),
                exhausted: true,
                key: PhantomData,
            };
        }
        let driver = WordDriver::new(plan, range);
        let exhausted = matches!(driver, WordDriver::Empty);
        Self {
            driver,
            bounds,
            consumed: 0,
            skip_remaining: offset,
            limit_remaining: limit,
            exhausted,
            key: PhantomData,
        }
    }

    fn next_encoded(&mut self) -> Option<K::Word> {
        if self.exhausted || self.limit_remaining == Some(0) {
            self.exhausted = true;
            return None;
        }
        while self.skip_remaining > 0 {
            if self.driver.next_word().is_some() {
                self.consumed += 1;
                self.skip_remaining -= 1;
            } else {
                self.exhausted = true;
                return None;
            }
        }
        if let Some(word) = self.driver.next_word() {
            self.consumed += 1;
            if let Some(ref mut limit) = self.limit_remaining {
                *limit -= 1;
                if *limit == 0 {
                    self.exhausted = true;
                }
            }
            Some(word)
        } else {
            self.exhausted = true;
            None
        }
    }
}

impl<K: IntKey> Iterator for IntSetExprIter<'_, '_, K> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        self.next_encoded().map(FrozenIntSet::<K>::decode_word)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        size_hint_for(
            self.bounds,
            self.consumed,
            self.skip_remaining,
            self.limit_remaining,
            self.exhausted,
        )
    }

    fn nth(&mut self, n: usize) -> Option<K> {
        // Skip `n` matching encoded words without decoding them to `K`.
        for _ in 0..n {
            self.next_encoded()?;
        }
        self.next()
    }
}

impl<K: IntKey> FusedIterator for IntSetExprIter<'_, '_, K> {}

impl<K: IntKey> fmt::Debug for IntSetExprIter<'_, '_, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntSetExprIter")
            .field("size_hint", &self.size_hint())
            .finish_non_exhaustive()
    }
}

// ---------------------------------------------------------------------------
// 2^16 Windowed 64-bit word-parallel evaluator for multi-way count & collect
// ---------------------------------------------------------------------------

enum WindowLeaf<'a, W: Word> {
    Empty,
    Full,
    Bitmap(&'a [u64; WORDS]),
    DenseSlice { start_blk: usize, words: &'a [u64] },
    Array { lows: &'a [u16], idx: usize },
    Sorted { words: &'a [W], idx: usize },
}

impl<'a, W: Word> WindowLeaf<'a, W> {
    fn bind(storage: &'a Storage<W>, prefix: u64) -> Self {
        let win_lo = prefix << LOW_BITS;
        let win_hi = win_lo | u64::from(u16::MAX);
        match storage.repr_ref() {
            StorageReprRef::Sorted(words) => {
                let lo_w = W::from_u64(win_lo);
                let hi_w = W::from_u64(win_hi.min(word_max::<W>().to_u64()));
                let start = words.partition_point(|&w| w < lo_w);
                if start >= words.len() || words[start] > hi_w {
                    return Self::Empty;
                }
                let end = start + words[start..].partition_point(|&w| w <= hi_w);
                Self::Sorted {
                    words: &words[start..end],
                    idx: 0,
                }
            }
            StorageReprRef::Dense(dense) => {
                if dense.is_empty() || dense.window_end() < win_lo || dense.window_start() > win_hi
                {
                    return Self::Empty;
                }
                let win_start_blk = prefix << 10;
                let win_end_blk = win_start_blk + (WORDS as u64);
                let ov_start = dense.start_block().max(win_start_blk);
                let ov_end = dense.end_block().min(win_end_blk);
                let dense_off =
                    usize::try_from(ov_start - dense.start_block()).expect("dense window offset");
                let count = usize::try_from(ov_end - ov_start).expect("window block count <= 1024");
                let start_blk =
                    usize::try_from(ov_start - win_start_blk).expect("local block <= 1024");
                Self::DenseSlice {
                    start_blk,
                    words: &dense.words[dense_off..dense_off + count],
                }
            }
            StorageReprRef::Chunked(chunked) => {
                let Ok(ci) = chunked.keys().binary_search(&prefix) else {
                    return Self::Empty;
                };
                match &*chunked.containers()[ci] {
                    Container::Full => Self::Full,
                    Container::Bitmap(words, _) => Self::Bitmap(words),
                    Container::Array(lows) => Self::Array { lows, idx: 0 },
                }
            }
            StorageReprRef::Roaring(_) => unreachable!("no Roaring leaf in windowed evaluator"),
        }
    }

    #[inline]
    fn word_at_block(&mut self, blk: usize) -> u64 {
        match self {
            Self::Empty => 0,
            Self::Full => u64::MAX,
            Self::Bitmap(words) => words[blk],
            Self::DenseSlice { start_blk, words } => {
                if blk >= *start_blk && blk < *start_blk + words.len() {
                    words[blk - *start_blk]
                } else {
                    0
                }
            }
            Self::Array { lows, idx } => {
                let target_blk = u16::try_from(blk).expect("blk < 1024");
                while *idx < lows.len() && (lows[*idx] >> 6) < target_blk {
                    *idx += 1;
                }
                let mut mask = 0_u64;
                while *idx < lows.len() && (lows[*idx] >> 6) == target_blk {
                    mask |= 1_u64 << (lows[*idx] & 63);
                    *idx += 1;
                }
                mask
            }
            Self::Sorted { words, idx } => {
                let target_blk = u16::try_from(blk).expect("blk < 1024");
                while *idx < words.len()
                    && (((words[*idx].to_u64() & 0xFFFF) >> 6) as u16) < target_blk
                {
                    *idx += 1;
                }
                let mut mask = 0_u64;
                while *idx < words.len()
                    && (((words[*idx].to_u64() & 0xFFFF) >> 6) as u16) == target_blk
                {
                    mask |= 1_u64 << (words[*idx].to_u64() & 63);
                    *idx += 1;
                }
                mask
            }
        }
    }
}

#[inline]
fn range_block_mask(blk_lo: u64, lo: u64, hi: u64) -> u64 {
    let blk_hi = blk_lo | 63;
    let start_bit = if blk_lo < lo {
        u32::try_from(lo - blk_lo).expect("bit offset < 64")
    } else {
        0
    };
    let end_bit = if blk_hi > hi {
        u32::try_from(hi - blk_lo).expect("bit offset < 64")
    } else {
        63
    };
    (u64::MAX << start_bit) & (u64::MAX >> (63 - end_bit))
}

#[derive(Clone, Copy)]
enum BlockFrame {
    All {
        node: u32,
        next_child: usize,
        acc: u64,
    },
    Any {
        node: u32,
        next_child: usize,
        acc: u64,
    },
    DiffLeft {
        right: u32,
    },
    DiffRight {
        left_val: u64,
    },
    Parity {
        node: u32,
        next_child: usize,
        acc: u64,
    },
    Mask(u64),
}

struct BlockScratch {
    inline: [BlockFrame; INLINE_BLOCK_DEPTH],
    inline_len: usize,
    spill: Vec<BlockFrame>,
}

impl BlockScratch {
    fn new() -> Self {
        Self {
            inline: [BlockFrame::Mask(0); INLINE_BLOCK_DEPTH],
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
    fn push(&mut self, frame: BlockFrame) {
        if self.inline_len < INLINE_BLOCK_DEPTH {
            self.inline[self.inline_len] = frame;
            self.inline_len += 1;
        } else {
            self.spill.push(frame);
        }
    }

    #[inline]
    fn pop(&mut self) -> Option<BlockFrame> {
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

/// Evaluate `arena` simultaneously across all 64 codes in `[blk_lo..=blk_lo+63]`
/// using iterative bitwise short-circuiting.
#[allow(clippy::too_many_lines)]
fn eval_block_u64<W: Word>(
    arena: &Arena<'_, W>,
    leaves: &mut [WindowLeaf<'_, W>],
    blk: usize,
    blk_lo: u64,
    scratch: &mut BlockScratch,
) -> u64 {
    let blk_hi = blk_lo | 63;
    scratch.clear();
    let mut current = arena.root;
    'descend: loop {
        let node = &arena.nodes[current as usize];
        let mut val = match node.envelope {
            Some((e_lo, e_hi)) if blk_hi >= e_lo && blk_lo <= e_hi => match &node.kind {
                NodeKind::Leaf(lid) => leaves[*lid as usize].word_at_block(blk),
                NodeKind::Range { child, lo, hi } => {
                    let mask = range_block_mask(blk_lo, lo.to_u64(), hi.to_u64());
                    if mask != u64::MAX {
                        scratch.push(BlockFrame::Mask(mask));
                    }
                    current = *child;
                    continue 'descend;
                }
                NodeKind::All(children) => {
                    scratch.push(BlockFrame::All {
                        node: current,
                        next_child: 1,
                        acc: u64::MAX,
                    });
                    current = children[0];
                    continue 'descend;
                }
                NodeKind::Any(children) => {
                    scratch.push(BlockFrame::Any {
                        node: current,
                        next_child: 1,
                        acc: 0,
                    });
                    current = children[0];
                    continue 'descend;
                }
                NodeKind::Difference(left, right) => {
                    scratch.push(BlockFrame::DiffLeft { right: *right });
                    current = *left;
                    continue 'descend;
                }
                NodeKind::Parity(children) => {
                    scratch.push(BlockFrame::Parity {
                        node: current,
                        next_child: 1,
                        acc: 0,
                    });
                    current = children[0];
                    continue 'descend;
                }
            },
            _ => 0,
        };

        while let Some(frame) = scratch.pop() {
            match frame {
                BlockFrame::Mask(mask) => {
                    val &= mask;
                }
                BlockFrame::All {
                    node,
                    next_child,
                    acc,
                } => {
                    let next_acc = acc & val;
                    if next_acc == 0 {
                        val = 0;
                        continue;
                    }
                    let NodeKind::All(ref children) = arena.nodes[node as usize].kind else {
                        unreachable!()
                    };
                    if next_child < children.len() {
                        scratch.push(BlockFrame::All {
                            node,
                            next_child: next_child + 1,
                            acc: next_acc,
                        });
                        current = children[next_child];
                        continue 'descend;
                    }
                    val = next_acc;
                }
                BlockFrame::Any {
                    node,
                    next_child,
                    acc,
                } => {
                    let next_acc = acc | val;
                    if next_acc == u64::MAX {
                        val = u64::MAX;
                        continue;
                    }
                    let NodeKind::Any(ref children) = arena.nodes[node as usize].kind else {
                        unreachable!()
                    };
                    if next_child < children.len() {
                        scratch.push(BlockFrame::Any {
                            node,
                            next_child: next_child + 1,
                            acc: next_acc,
                        });
                        current = children[next_child];
                        continue 'descend;
                    }
                    val = next_acc;
                }
                BlockFrame::DiffLeft { right } => {
                    if val == 0 {
                        continue;
                    }
                    scratch.push(BlockFrame::DiffRight { left_val: val });
                    current = right;
                    continue 'descend;
                }
                BlockFrame::DiffRight { left_val } => {
                    val = left_val & !val;
                }
                BlockFrame::Parity {
                    node,
                    next_child,
                    acc,
                } => {
                    let next_acc = acc ^ val;
                    let NodeKind::Parity(ref children) = arena.nodes[node as usize].kind else {
                        unreachable!()
                    };
                    if next_child < children.len() {
                        scratch.push(BlockFrame::Parity {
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

fn next_occupied_prefix<W: Word>(storage: &Storage<W>, min_prefix: u64) -> Option<u64> {
    match storage.repr_ref() {
        StorageReprRef::Sorted(words) => {
            let min_word = W::try_from_u64(min_prefix << LOW_BITS)?;
            let idx = words.partition_point(|&w| w < min_word);
            words.get(idx).map(|w| w.to_u64() >> LOW_BITS)
        }
        StorageReprRef::Dense(dense) => {
            if dense.is_empty() {
                return None;
            }
            let last_prefix = dense.window_end() >> LOW_BITS;
            if min_prefix > last_prefix {
                return None;
            }
            let first_prefix = dense.window_start() >> LOW_BITS;
            let start_p = min_prefix.max(first_prefix);
            // Skip empty 64-bit words so sparse gaps inside Dense do not visit empty windows.
            let target_blk = (start_p << 10).max(dense.start_block());
            let start_idx =
                usize::try_from(target_blk - dense.start_block()).expect("dense block offset");
            for (off, &w) in dense.words[start_idx..].iter().enumerate() {
                if w != 0 {
                    let abs_blk = target_blk + (off as u64);
                    return Some(abs_blk >> 10);
                }
            }
            None
        }
        StorageReprRef::Chunked(chunked) => {
            let keys = chunked.keys();
            let idx = keys.partition_point(|&k| k < min_prefix);
            keys.get(idx).copied()
        }
        StorageReprRef::Roaring(_) => None,
    }
}

/// Execute `arena` over occupied `2^16` windows using 64-bit word-parallel
/// evaluation whenever all leaves are `Sorted`/`Dense`/`Chunked` and at least
/// one leaf is `Dense` or `Chunked`. Returns `false` if the caller should fall
/// back to cursor execution.
fn try_windowed_exec<W: Word>(arena: &Arena<'_, W>, mut emit_block: impl FnMut(u64, u64)) -> bool {
    let (env_lo, env_hi) = arena
        .root_node()
        .envelope
        .expect("arena root always has non-empty envelope");
    let mut storages: Vec<&Storage<W>> = Vec::with_capacity(arena.leaves.len());
    let mut has_dense_or_chunked = false;
    for &leaf in &arena.leaves {
        let Some(storage) = leaf.as_storage() else {
            return false;
        };
        match storage.repr_ref() {
            StorageReprRef::Roaring(_) => return false,
            StorageReprRef::Dense(_) | StorageReprRef::Chunked(_) => {
                has_dense_or_chunked = true;
            }
            StorageReprRef::Sorted(_) => {}
        }
        storages.push(storage);
    }
    if !has_dense_or_chunked {
        return false;
    }

    let cover_ids = arena.candidate_cover_leaves();
    let min_prefix = env_lo >> LOW_BITS;
    let max_prefix = env_hi >> LOW_BITS;
    let mut next_prefix = min_prefix;
    let mut window_leaves: Vec<WindowLeaf<'_, W>> = Vec::with_capacity(storages.len());
    let mut scratch = BlockScratch::new();

    loop {
        let mut chosen: Option<u64> = None;
        for &lid in &cover_ids {
            if let Some(p) = next_occupied_prefix(storages[lid as usize], next_prefix)
                && p <= max_prefix
            {
                chosen = Some(chosen.map_or(p, |cur| cur.min(p)));
            }
        }
        let Some(prefix) = chosen else {
            break;
        };
        window_leaves.clear();
        for &storage in &storages {
            window_leaves.push(WindowLeaf::bind(storage, prefix));
        }

        let win_lo = prefix << LOW_BITS;
        let start_blk = if env_lo > win_lo {
            usize::try_from((env_lo - win_lo) >> 6).expect("start_blk < 1024")
        } else {
            0
        };
        let end_blk = if env_hi < (win_lo | u64::from(u16::MAX)) {
            usize::try_from((env_hi - win_lo) >> 6).expect("end_blk < 1024")
        } else {
            WORDS - 1
        };

        for blk in start_blk..=end_blk {
            let blk_lo = win_lo | ((blk as u64) << 6);
            let bits = eval_block_u64(arena, &mut window_leaves, blk, blk_lo, &mut scratch);
            if bits != 0 {
                emit_block(blk_lo, bits);
            }
        }

        if prefix >= max_prefix {
            break;
        }
        next_prefix = prefix + 1;
    }
    true
}

/// Fast two-leaf native `Storage<W>` count in `u128` (never overflows `u64`).
fn try_two_leaf_native_count<W: Word>(arena: &Arena<'_, W>) -> Option<u128> {
    let storage_of = |node_id: u32| -> Option<&Storage<W>> {
        let NodeKind::Leaf(lid) = arena.nodes[node_id as usize].kind else {
            return None;
        };
        arena.leaves[lid as usize].as_storage()
    };
    match &arena.root_node().kind {
        NodeKind::All(children) if children.len() == 2 => {
            let a = storage_of(children[0])?;
            let b = storage_of(children[1])?;
            Some(u128::from(a.intersection_len(b)))
        }
        NodeKind::Any(children) if children.len() == 2 => {
            let a = storage_of(children[0])?;
            let b = storage_of(children[1])?;
            let common = u128::from(a.intersection_len(b));
            Some(u128::from(a.cardinality()) + u128::from(b.cardinality()) - common)
        }
        NodeKind::Difference(l, r) => {
            let a = storage_of(*l)?;
            let b = storage_of(*r)?;
            Some(u128::from(a.cardinality() - a.intersection_len(b)))
        }
        NodeKind::Parity(children) if children.len() == 2 => {
            let a = storage_of(children[0])?;
            let b = storage_of(children[1])?;
            let common = u128::from(a.intersection_len(b));
            Some(u128::from(a.cardinality()) + u128::from(b.cardinality()) - 2 * common)
        }
        _ => None,
    }
}

/// Exact `u128` cardinality of `plan` without decoding keys or allocating
/// intermediate sets.
pub(crate) fn count_wide_plan<W: Word>(plan: &Plan<'_, W>) -> u128 {
    if let Some(exact) = plan.bounds().exact() {
        return exact;
    }
    if let Plan::Arena(arena) = plan {
        if let Some(native) = try_two_leaf_native_count(arena) {
            return native;
        }
        let mut total = 0_u128;
        if try_windowed_exec(arena, |_blk_lo, bits| {
            total += u128::from(bits.count_ones());
        }) {
            return total;
        }
    }
    let mut driver = WordDriver::new(plan, None);
    let mut count = 0_u128;
    while driver.next_word().is_some() {
        count += 1;
    }
    count
}

/// Collect strictly ascending unique canonical encoded words of `plan` without
/// decoding to `K`.
pub(crate) fn collect_words_plan<W: Word>(plan: &Plan<'_, W>) -> Vec<W> {
    let mut out = Vec::new();
    // Conservative capped reserve from lower bound (never from an unproven estimate).
    let reserve_hint = usize::try_from(plan.bounds().lower())
        .unwrap_or(0)
        .min(65_536);
    if reserve_hint > 0 {
        let _ = out.try_reserve(reserve_hint);
    }
    if let Plan::Arena(arena) = plan
        && try_windowed_exec(arena, |blk_lo, mut bits| {
            while bits != 0 {
                let tz = bits.trailing_zeros();
                bits &= bits - 1;
                out.push(W::from_u64(blk_lo + u64::from(tz)));
            }
        })
    {
        return out;
    }
    let mut driver = WordDriver::new(plan, None);
    while let Some(word) = driver.next_word() {
        out.push(word);
    }
    out
}

/// Short-circuiting first (minimum) encoded member of `plan`.
pub(crate) fn first_word_plan<W: Word>(plan: &Plan<'_, W>) -> Option<W> {
    if plan.bounds().is_empty() {
        return None;
    }
    if let Plan::Leaf(leaf) = plan {
        return leaf.word_bounds().map(|(lo, _)| lo);
    }
    let mut driver = WordDriver::new(plan, None);
    driver.next_word()
}
