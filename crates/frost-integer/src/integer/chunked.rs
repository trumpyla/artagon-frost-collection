//! Chunked storage with structurally shared containers.
//!
//! Codes are split into a high key (`code >> 16`) and a 16-bit low part. Each
//! key owns one immutable container behind an `Arc`, so algebra results share
//! every untouched container with their operands and a repeated
//! `snapshot.union(&small)` copies one container plus the key index rather
//! than the whole set. Containers whose `Arc`s are the same allocation are
//! combined without reading them (`A ∪ A = A`, `A ∖ A = ∅`).
//!
//! Containers are `Array` (≤ 4,096 sorted low parts), `Bitmap` (1,024 words
//! with a cached count), or `Full` (all 65,536 members, no payload).

// Low parts, word indices, bit offsets and container counts are bounded by the
// 2^16 span, so narrowing casts in this module cannot truncate.
#![allow(clippy::cast_possible_truncation)]

use super::Shared as Arc;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::iter::FusedIterator;
use core::marker::PhantomData;
use core::ops::ControlFlow;

use super::storage::{Operation, Word};
use frost_core::__private::set_ops;

const LOW_BITS: u32 = 16;
const SPAN: u32 = 1 << LOW_BITS;
const ARRAY_MAX: usize = 4096;
const WORDS: usize = 1024;
const INLINE_SCRATCH_CAP: usize = 256;

/// Heap-initialize a boxed 1,024-word bitmap without placing an 8 KiB array on
/// the call stack in unoptimized or small-stack embedded builds.
#[inline]
fn boxed_words(fill: u64) -> Box<[u64; WORDS]> {
    alloc::vec![fill; WORDS]
        .into_boxed_slice()
        .try_into()
        .expect("bitmap word slice has exact WORDS length")
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Container {
    /// Strictly ascending low parts; never empty, at most [`ARRAY_MAX`].
    Array(Box<[u16]>),
    /// Bitmap words with the cached cardinality, strictly between the array
    /// limit and the full span.
    Bitmap(Box<[u64; WORDS]>, u32),
    /// Every low part is present.
    Full,
}

impl Container {
    fn cardinality(&self) -> u32 {
        match self {
            Self::Array(lows) => lows.len() as u32,
            Self::Bitmap(_, count) => *count,
            Self::Full => SPAN,
        }
    }

    fn contains(&self, low: u16) -> bool {
        match self {
            Self::Array(lows) => lows.binary_search(&low).is_ok(),
            Self::Bitmap(words, _) => words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0,
            Self::Full => true,
        }
    }

    fn min(&self) -> u16 {
        match self {
            Self::Array(lows) => lows[0],
            Self::Bitmap(words, _) => {
                let (index, word) = words
                    .iter()
                    .enumerate()
                    .find(|(_, word)| **word != 0)
                    .expect("bitmap container is never empty");
                (index as u16) * 64 + word.trailing_zeros() as u16
            }
            Self::Full => 0,
        }
    }

    fn max(&self) -> u16 {
        match self {
            Self::Array(lows) => lows[lows.len() - 1],
            Self::Bitmap(words, _) => {
                let (index, word) = words
                    .iter()
                    .enumerate()
                    .rfind(|(_, word)| **word != 0)
                    .expect("bitmap container is never empty");
                (index as u16) * 64 + (63 - word.leading_zeros()) as u16
            }
            Self::Full => u16::MAX,
        }
    }

    /// Build from strictly ascending low parts.
    fn from_lows(lows: Vec<u16>) -> Option<Self> {
        if lows.is_empty() {
            return None;
        }
        if lows.len() == SPAN as usize {
            return Some(Self::Full);
        }
        if lows.len() <= ARRAY_MAX {
            return Some(Self::Array(lows.into_boxed_slice()));
        }
        let mut words = boxed_words(0);
        for low in &lows {
            words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
        }
        Some(Self::Bitmap(words, lows.len() as u32))
    }

    /// Normalize raw words with a known count into the canonical container.
    fn from_words(words: Box<[u64; WORDS]>, count: u32) -> Option<Self> {
        match count {
            0 => None,
            SPAN => Some(Self::Full),
            count if count as usize <= ARRAY_MAX => {
                let mut lows = Vec::with_capacity(count as usize);
                for (index, word) in words.iter().enumerate() {
                    let mut word = *word;
                    while word != 0 {
                        lows.push((index as u16) * 64 + word.trailing_zeros() as u16);
                        word &= word - 1;
                    }
                }
                Some(Self::Array(lows.into_boxed_slice()))
            }
            count => Some(Self::Bitmap(words, count)),
        }
    }

    fn complement(&self) -> Option<Self> {
        match self {
            Self::Full => None,
            Self::Array(lows) => {
                let mut words = boxed_words(u64::MAX);
                for low in lows {
                    words[usize::from(low >> 6)] &= !(1_u64 << (low & 63));
                }
                Self::from_words(words, SPAN - lows.len() as u32)
            }
            Self::Bitmap(words, count) => {
                let mut inverted = words.clone();
                for word in &mut *inverted {
                    *word = !*word;
                }
                Self::from_words(inverted, SPAN - count)
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn binary_shared(&self, other: &Self, op: Operation, scratch: &mut Vec<u16>) -> SharedBinary {
        use Container::{Array, Bitmap, Full};
        match (self, other, op) {
            (Full, Full, Operation::Union | Operation::Intersection) => SharedBinary::Left,
            (Full, Full, _) => SharedBinary::Empty,
            (Full, _, Operation::Union) | (_, Full, Operation::Intersection) => SharedBinary::Left,
            (_, Full, Operation::Union) | (Full, _, Operation::Intersection) => SharedBinary::Right,
            (Full, x, Operation::Difference | Operation::SymmetricDifference)
            | (x, Full, Operation::SymmetricDifference) => SharedBinary::from_opt(x.complement()),
            (_, Full, Operation::Difference) => SharedBinary::Empty,
            (Array(a), Array(b), op) => array_binary_shared(a, b, op, scratch),
            (Array(a), Bitmap(words, _), Operation::Intersection) => {
                SharedBinary::filter_array(a, true, scratch, |low| {
                    words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0
                })
            }
            (Bitmap(words, _), Array(a), Operation::Intersection) => {
                SharedBinary::filter_array(a, false, scratch, |low| {
                    words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0
                })
            }
            (Array(a), Bitmap(words, count), Operation::Union)
            | (Bitmap(words, count), Array(a), Operation::Union) => {
                let mut out = words.clone();
                let mut added = 0_u32;
                for low in a {
                    let slot = &mut out[usize::from(low >> 6)];
                    let bit = 1_u64 << (low & 63);
                    added += u32::from(*slot & bit == 0);
                    *slot |= bit;
                }
                SharedBinary::from_opt(Self::from_words(out, count + added))
            }
            (Array(a), Bitmap(words, _), Operation::Difference) => {
                SharedBinary::filter_array(a, true, scratch, |low| {
                    words[usize::from(low >> 6)] & (1_u64 << (low & 63)) == 0
                })
            }
            (Bitmap(words, count), Array(a), Operation::Difference) => {
                let mut out = words.clone();
                let mut removed = 0_u32;
                for low in a {
                    let slot = &mut out[usize::from(low >> 6)];
                    let bit = 1_u64 << (low & 63);
                    removed += u32::from(*slot & bit != 0);
                    *slot &= !bit;
                }
                SharedBinary::from_opt(Self::from_words(out, count - removed))
            }
            (Array(a), Bitmap(words, count), Operation::SymmetricDifference)
            | (Bitmap(words, count), Array(a), Operation::SymmetricDifference) => {
                let mut out = words.clone();
                let mut delta = 0_i64;
                for low in a {
                    let slot = &mut out[usize::from(low >> 6)];
                    let bit = 1_u64 << (low & 63);
                    delta += if *slot & bit == 0 { 1 } else { -1 };
                    *slot ^= bit;
                }
                let count = u32::try_from(i64::from(*count) + delta).expect("count in span");
                SharedBinary::from_opt(Self::from_words(out, count))
            }
            (Bitmap(a, _), Bitmap(b, _), op) => {
                let mut out = boxed_words(0);
                let mut count = 0_u32;
                for ((o, x), y) in out.iter_mut().zip(a.iter()).zip(b.iter()) {
                    *o = match op {
                        Operation::Union => x | y,
                        Operation::Intersection => x & y,
                        Operation::Difference => x & !y,
                        Operation::SymmetricDifference => x ^ y,
                    };
                    count += o.count_ones();
                }
                SharedBinary::from_opt(Self::from_words(out, count))
            }
        }
    }

    fn intersection_len(&self, other: &Self) -> u64 {
        use Container::{Array, Bitmap, Full};
        match (self, other) {
            (Full, x) | (x, Full) => u64::from(x.cardinality()),
            (Array(a), Array(b)) => {
                u64::try_from(array_intersection_len(a, b)).expect("container count")
            }
            (Array(a), Bitmap(words, _)) | (Bitmap(words, _), Array(a)) => {
                a.iter()
                    .filter(|low| words[usize::from(*low >> 6)] & (1_u64 << (*low & 63)) != 0)
                    .count() as u64
            }
            (Bitmap(a, _), Bitmap(b, _)) => a
                .iter()
                .zip(b.iter())
                .map(|(x, y)| u64::from((x & y).count_ones()))
                .sum(),
        }
    }

    fn is_subset(&self, other: &Self) -> bool {
        use Container::{Array, Bitmap, Full};
        match (self, other) {
            (_, Full) => true,
            // A bitmap holds more members than any array can.
            (Full, _) | (Bitmap(..), Array(_)) => false,
            (Array(a), Array(b)) => set_ops::is_subset(&a[..], &b[..]),
            (Array(a), Bitmap(words, _)) => a
                .iter()
                .all(|low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0),
            (Bitmap(a, ca), Bitmap(b, cb)) => {
                ca <= cb && a.iter().zip(b.iter()).all(|(x, y)| x & !y == 0)
            }
        }
    }

    fn is_disjoint(&self, other: &Self) -> bool {
        use Container::{Array, Bitmap, Full};
        match (self, other) {
            (Full, _) | (_, Full) => false,
            (Array(a), Array(b)) => set_ops::is_disjoint(&a[..], &b[..]),
            (Array(a), Bitmap(words, _)) | (Bitmap(words, _), Array(a)) => a
                .iter()
                .all(|low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) == 0),
            (Bitmap(a, _), Bitmap(b, _)) => a.iter().zip(b.iter()).all(|(x, y)| x & y == 0),
        }
    }
}

// Both slices address the same 16-bit container. Only members in this
// dense window can contribute to the intersection.
fn array_dense_intersection(mut lows: &[u16], window: &[u64], offset: usize) -> u64 {
    if offset != 0 {
        lows = &lows[lows.partition_point(|low| usize::from(low >> 6) < offset)..];
    }
    let limit = offset + window.len();
    if limit < WORDS {
        lows = &lows[..lows.partition_point(|low| usize::from(low >> 6) < limit)];
    }
    // A scan of the dense words already costs more than checking each low
    // when the array is short. For a longer array use the same probe-work
    // estimate as the Sorted/Dense kernel, applied to this window alone.
    if lows.len() > window.len()
        && !super::storage::prefer_sorted_probe(
            lows.len() as u64,
            super::dense::popcount(window),
            window.len(),
        )
    {
        let mut count = 0;
        for (index, &word) in window.iter().enumerate() {
            let first = ((offset + index) * 64) as u16;
            let mut bits = word;
            while bits != 0 {
                let low = first | bits.trailing_zeros() as u16;
                count += u64::from(lows.binary_search(&low).is_ok());
                bits &= bits - 1;
            }
        }
        count
    } else {
        lows.iter()
            .filter(|&&low| window[usize::from(low >> 6) - offset] & (1 << (low & 63)) != 0)
            .count() as u64
    }
}

/// Immutable chunk index: sorted high keys and their shared containers.
pub(crate) struct Chunked<W: Word> {
    keys: Box<[u64]>,
    chunks: Box<[Arc<Container>]>,
    word: PhantomData<W>,
}

impl<W: Word> Clone for Chunked<W> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            chunks: self.chunks.clone(),
            word: PhantomData,
        }
    }
}

impl<W: Word> PartialEq for Chunked<W> {
    fn eq(&self, other: &Self) -> bool {
        self.keys == other.keys
            && self
                .chunks
                .iter()
                .zip(other.chunks.iter())
                .all(|(a, b)| Arc::ptr_eq(a, b) || **a == **b)
    }
}

enum SharedBinary {
    Empty,
    Left,
    Right,
    Owned(Container),
}

impl SharedBinary {
    fn from_opt(opt: Option<Container>) -> Self {
        opt.map_or(Self::Empty, Self::Owned)
    }

    fn finish_filter_slice(slice: &[u16], orig_len: usize, array_is_left: bool) -> Self {
        if slice.is_empty() {
            return Self::Empty;
        }
        if slice.len() == orig_len {
            return if array_is_left {
                Self::Left
            } else {
                Self::Right
            };
        }
        Self::Owned(Container::Array(Box::from(slice)))
    }

    fn filter_array(
        a: &[u16],
        array_is_left: bool,
        scratch: &mut Vec<u16>,
        keep: impl Fn(u16) -> bool,
    ) -> Self {
        if a.len() <= INLINE_SCRATCH_CAP {
            let mut buf = [0_u16; INLINE_SCRATCH_CAP];
            let mut len = 0;
            for &low in a {
                if keep(low) {
                    buf[len] = low;
                    len += 1;
                }
            }
            return Self::finish_filter_slice(&buf[..len], a.len(), array_is_left);
        }
        scratch.clear();
        if scratch.capacity() < a.len() {
            scratch.reserve_exact(a.len());
        }
        for &low in a {
            if keep(low) {
                scratch.push(low);
            }
        }
        Self::finish_filter_slice(scratch.as_slice(), a.len(), array_is_left)
    }

    fn finish_binary_slice(
        slice: &[u16],
        left_len: usize,
        right_len: usize,
        op: Operation,
    ) -> Self {
        if slice.is_empty() {
            return Self::Empty;
        }
        if slice.len() == left_len
            && matches!(
                op,
                Operation::Union | Operation::Intersection | Operation::Difference
            )
        {
            return Self::Left;
        }
        if slice.len() == right_len && matches!(op, Operation::Union | Operation::Intersection) {
            return Self::Right;
        }
        Self::Owned(Container::Array(Box::from(slice)))
    }
}

trait LowSink {
    fn push_low(&mut self, value: u16);
    fn extend_low(&mut self, slice: &[u16]);
}

struct InlineSink {
    buf: [u16; INLINE_SCRATCH_CAP],
    len: usize,
}

impl LowSink for InlineSink {
    #[inline]
    fn push_low(&mut self, value: u16) {
        self.buf[self.len] = value;
        self.len += 1;
    }

    #[inline]
    fn extend_low(&mut self, slice: &[u16]) {
        self.buf[self.len..self.len + slice.len()].copy_from_slice(slice);
        self.len += slice.len();
    }
}

impl LowSink for Vec<u16> {
    #[inline]
    fn push_low(&mut self, value: u16) {
        self.push(value);
    }

    #[inline]
    fn extend_low(&mut self, slice: &[u16]) {
        self.extend_from_slice(slice);
    }
}

/// Two-state sink for single-pass merges whose upper bound exceeds `ARRAY_MAX`:
/// accumulates into the caller's reusable `Vec<u16>` up to `ARRAY_MAX` and
/// promotes directly to a heap `Bitmap` if output overflows `ARRAY_MAX`.
enum ScratchOrBitmap<'a> {
    Scratch(&'a mut Vec<u16>),
    Bitmap {
        words: Box<[u64; WORDS]>,
        count: u32,
    },
}

impl<'a> ScratchOrBitmap<'a> {
    #[inline]
    fn new(scratch: &'a mut Vec<u16>) -> Self {
        scratch.clear();
        if scratch.capacity() < ARRAY_MAX {
            scratch.reserve_exact(ARRAY_MAX);
        }
        Self::Scratch(scratch)
    }

    #[cold]
    fn promote_scratch(scratch: &mut Vec<u16>) -> Self {
        let mut words = boxed_words(0);
        for &low in scratch.iter() {
            words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
        }
        let count = scratch.len() as u32;
        scratch.clear();
        Self::Bitmap { words, count }
    }

    fn finish(self, left_len: usize, right_len: usize, op: Operation) -> SharedBinary {
        match self {
            Self::Bitmap { words, count } => SharedBinary::Owned(Container::Bitmap(words, count)),
            Self::Scratch(scratch) => {
                SharedBinary::finish_binary_slice(scratch.as_slice(), left_len, right_len, op)
            }
        }
    }
}

impl LowSink for ScratchOrBitmap<'_> {
    #[inline]
    fn push_low(&mut self, value: u16) {
        if let Self::Scratch(scratch) = self {
            if scratch.len() < ARRAY_MAX {
                scratch.push(value);
                return;
            }
            *self = Self::promote_scratch(scratch);
        }
        if let Self::Bitmap { words, count } = self {
            words[usize::from(value >> 6)] |= 1_u64 << (value & 63);
            *count += 1;
        }
    }

    #[inline]
    fn extend_low(&mut self, slice: &[u16]) {
        if slice.is_empty() {
            return;
        }
        if let Self::Scratch(scratch) = self {
            if scratch.len() + slice.len() <= ARRAY_MAX {
                scratch.extend_from_slice(slice);
                return;
            }
            *self = Self::promote_scratch(scratch);
        }
        if let Self::Bitmap { words, count } = self {
            for &low in slice {
                words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
            }
            *count += slice.len() as u32;
        }
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn merge_overlap<S: LowSink>(
    l_pre: &[u16],
    la: &[u16],
    l_suf: &[u16],
    r_pre: &[u16],
    rb: &[u16],
    r_suf: &[u16],
    op: Operation,
    sink: &mut S,
) {
    match op {
        Operation::Union => {
            sink.extend_low(l_pre);
            sink.extend_low(r_pre);
            let (mut li, mut ri) = (0, 0);
            while li < la.len() && ri < rb.len() {
                let lv = la[li];
                let rv = rb[ri];
                match lv.cmp(&rv) {
                    Ordering::Less => {
                        sink.push_low(lv);
                        li += 1;
                    }
                    Ordering::Greater => {
                        sink.push_low(rv);
                        ri += 1;
                    }
                    Ordering::Equal => {
                        sink.push_low(lv);
                        li += 1;
                        ri += 1;
                    }
                }
            }
            sink.extend_low(&la[li..]);
            sink.extend_low(&rb[ri..]);
            sink.extend_low(l_suf);
            sink.extend_low(r_suf);
        }
        Operation::Intersection => {
            let (mut li, mut ri) = (0, 0);
            while li < la.len() && ri < rb.len() {
                let lv = la[li];
                let rv = rb[ri];
                match lv.cmp(&rv) {
                    Ordering::Less => li += 1,
                    Ordering::Greater => ri += 1,
                    Ordering::Equal => {
                        sink.push_low(lv);
                        li += 1;
                        ri += 1;
                    }
                }
            }
        }
        Operation::Difference => {
            sink.extend_low(l_pre);
            let (mut li, mut ri) = (0, 0);
            while li < la.len() && ri < rb.len() {
                let lv = la[li];
                let rv = rb[ri];
                match lv.cmp(&rv) {
                    Ordering::Less => {
                        sink.push_low(lv);
                        li += 1;
                    }
                    Ordering::Greater => ri += 1,
                    Ordering::Equal => {
                        li += 1;
                        ri += 1;
                    }
                }
            }
            sink.extend_low(&la[li..]);
            sink.extend_low(l_suf);
        }
        Operation::SymmetricDifference => {
            sink.extend_low(l_pre);
            sink.extend_low(r_pre);
            let (mut li, mut ri) = (0, 0);
            while li < la.len() && ri < rb.len() {
                let lv = la[li];
                let rv = rb[ri];
                match lv.cmp(&rv) {
                    Ordering::Less => {
                        sink.push_low(lv);
                        li += 1;
                    }
                    Ordering::Greater => {
                        sink.push_low(rv);
                        ri += 1;
                    }
                    Ordering::Equal => {
                        li += 1;
                        ri += 1;
                    }
                }
            }
            sink.extend_low(&la[li..]);
            sink.extend_low(&rb[ri..]);
            sink.extend_low(l_suf);
            sink.extend_low(r_suf);
        }
    }
}

#[inline]
fn is_full_interval(slice: &[u16], lo: u16, hi: u16) -> bool {
    !slice.is_empty()
        && slice[0] == lo
        && slice[slice.len() - 1] == hi
        && usize::from(hi - lo) + 1 == slice.len()
}

#[inline]
fn split_three(slice: &[u16], lo: u16, hi: u16) -> (&[u16], &[u16], &[u16]) {
    let start = if slice[0] < lo {
        slice.partition_point(|&val| val < lo)
    } else {
        0
    };
    let tail = &slice[start..];
    let mid_len = if tail.last().is_some_and(|&last| last > hi) {
        tail.partition_point(|&val| val <= hi)
    } else {
        tail.len()
    };
    (&slice[..start], &tail[..mid_len], &tail[mid_len..])
}

#[inline]
fn array_intersection_len(left: &[u16], right: &[u16]) -> usize {
    if left.is_empty() || right.is_empty() {
        return 0;
    }
    let lo = left[0].max(right[0]);
    let hi = left[left.len() - 1].min(right[right.len() - 1]);
    if lo > hi {
        return 0;
    }
    if left.len().saturating_mul(16) < right.len() || right.len().saturating_mul(16) < left.len() {
        return set_ops::intersection_len(left, right);
    }
    let (_, la, _) = split_three(left, lo, hi);
    let (_, rb, _) = split_three(right, lo, hi);
    if is_full_interval(la, lo, hi) {
        return rb.len();
    }
    if is_full_interval(rb, lo, hi) {
        return la.len();
    }
    set_ops::intersection_len(la, rb)
}

#[inline]
fn append_slice(out: &mut [u16], dst: &mut usize, src: &[u16]) {
    if !src.is_empty() {
        out[*dst..*dst + src.len()].copy_from_slice(src);
        *dst += src.len();
    }
}

#[allow(clippy::too_many_lines)]
fn array_binary_shared(
    left: &[u16],
    right: &[u16],
    op: Operation,
    scratch: &mut Vec<u16>,
) -> SharedBinary {
    let lo = left[0].max(right[0]);
    let hi = left[left.len() - 1].min(right[right.len() - 1]);
    if lo > hi {
        return match op {
            Operation::Intersection => SharedBinary::Empty,
            Operation::Difference => SharedBinary::Left,
            Operation::Union | Operation::SymmetricDifference => {
                let out_len = left.len() + right.len();
                let (first, second) = if left[0] < right[0] {
                    (left, right)
                } else {
                    (right, left)
                };
                if out_len <= ARRAY_MAX {
                    let mut out = alloc::vec![0_u16; out_len];
                    let mut dst = 0;
                    append_slice(&mut out, &mut dst, first);
                    append_slice(&mut out, &mut dst, second);
                    SharedBinary::Owned(Container::Array(out.into_boxed_slice()))
                } else {
                    let mut words = boxed_words(0);
                    for &low in first {
                        words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
                    }
                    for &low in second {
                        words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
                    }
                    SharedBinary::Owned(Container::Bitmap(words, out_len as u32))
                }
            }
        };
    }

    let (l_pre, la, l_suf) = split_three(left, lo, hi);
    let (r_pre, rb, r_suf) = split_three(right, lo, hi);
    let la_full = is_full_interval(la, lo, hi);
    let rb_full = is_full_interval(rb, lo, hi);

    // Fast path when one overlap slice is contiguous: exact output length is O(1).
    if la_full || rb_full {
        let inter_len = if la_full { rb.len() } else { la.len() };
        let out_len = match op {
            Operation::Intersection => inter_len,
            Operation::Union => left.len() + right.len() - inter_len,
            Operation::Difference => left.len() - inter_len,
            Operation::SymmetricDifference => left.len() + right.len() - 2 * inter_len,
        };
        if out_len == 0 {
            return SharedBinary::Empty;
        }
        if out_len == left.len()
            && matches!(
                op,
                Operation::Union | Operation::Intersection | Operation::Difference
            )
        {
            return SharedBinary::Left;
        }
        if out_len == right.len() && matches!(op, Operation::Union | Operation::Intersection) {
            return SharedBinary::Right;
        }
        if out_len <= ARRAY_MAX {
            let mut out = alloc::vec![0_u16; out_len];
            let mut dst = 0;
            match op {
                Operation::Union => {
                    append_slice(&mut out, &mut dst, l_pre);
                    append_slice(&mut out, &mut dst, r_pre);
                    append_slice(&mut out, &mut dst, if la_full { la } else { rb });
                    append_slice(&mut out, &mut dst, l_suf);
                    append_slice(&mut out, &mut dst, r_suf);
                }
                Operation::Intersection => {
                    append_slice(&mut out, &mut dst, if la_full { rb } else { la });
                }
                Operation::Difference => {
                    append_slice(&mut out, &mut dst, l_pre);
                    if !rb_full {
                        let (mut li, mut ri) = (0, 0);
                        while li < la.len() && ri < rb.len() {
                            let lv = la[li];
                            let rv = rb[ri];
                            match lv.cmp(&rv) {
                                Ordering::Less => {
                                    out[dst] = lv;
                                    dst += 1;
                                    li += 1;
                                }
                                Ordering::Greater => ri += 1,
                                Ordering::Equal => {
                                    li += 1;
                                    ri += 1;
                                }
                            }
                        }
                        append_slice(&mut out, &mut dst, &la[li..]);
                    }
                    append_slice(&mut out, &mut dst, l_suf);
                }
                Operation::SymmetricDifference => {
                    append_slice(&mut out, &mut dst, l_pre);
                    append_slice(&mut out, &mut dst, r_pre);
                    if !(la_full && rb_full) {
                        let (mut li, mut ri) = (0, 0);
                        while li < la.len() && ri < rb.len() {
                            let lv = la[li];
                            let rv = rb[ri];
                            match lv.cmp(&rv) {
                                Ordering::Less => {
                                    out[dst] = lv;
                                    dst += 1;
                                    li += 1;
                                }
                                Ordering::Greater => {
                                    out[dst] = rv;
                                    dst += 1;
                                    ri += 1;
                                }
                                Ordering::Equal => {
                                    li += 1;
                                    ri += 1;
                                }
                            }
                        }
                        append_slice(&mut out, &mut dst, &la[li..]);
                        append_slice(&mut out, &mut dst, &rb[ri..]);
                    }
                    append_slice(&mut out, &mut dst, l_suf);
                    append_slice(&mut out, &mut dst, r_suf);
                }
            }
            debug_assert_eq!(dst, out_len);
            return SharedBinary::Owned(Container::Array(out.into_boxed_slice()));
        }
        let mut words = boxed_words(0);
        if matches!(op, Operation::Union) {
            for &low in left {
                words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
            }
            for &low in right {
                words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
            }
        } else {
            debug_assert_eq!(op, Operation::SymmetricDifference);
            for &low in left {
                words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
            }
            for &low in right {
                words[usize::from(low >> 6)] ^= 1_u64 << (low & 63);
            }
        }
        return SharedBinary::Owned(Container::Bitmap(words, out_len as u32));
    }

    // Single-pass merge over the overlapping window.
    let max_possible = match op {
        Operation::Intersection => la.len().min(rb.len()),
        Operation::Difference => left.len(),
        Operation::Union | Operation::SymmetricDifference => left.len() + right.len(),
    };
    if max_possible <= INLINE_SCRATCH_CAP {
        let mut sink = InlineSink {
            buf: [0_u16; INLINE_SCRATCH_CAP],
            len: 0,
        };
        merge_overlap(l_pre, la, l_suf, r_pre, rb, r_suf, op, &mut sink);
        return SharedBinary::finish_binary_slice(
            &sink.buf[..sink.len],
            left.len(),
            right.len(),
            op,
        );
    }
    if max_possible <= ARRAY_MAX {
        scratch.clear();
        if scratch.capacity() < max_possible {
            scratch.reserve_exact(max_possible);
        }
        merge_overlap(l_pre, la, l_suf, r_pre, rb, r_suf, op, scratch);
        return SharedBinary::finish_binary_slice(scratch.as_slice(), left.len(), right.len(), op);
    }
    let mut sink = ScratchOrBitmap::new(scratch);
    merge_overlap(l_pre, la, l_suf, r_pre, rb, r_suf, op, &mut sink);
    sink.finish(left.len(), right.len(), op)
}

#[inline]
fn chunk_run_len<W: Word>(rest: &[W], key: u64) -> usize {
    let mut lo = 1;
    if rest.get(lo).is_none_or(|w| (w.to_u64() >> LOW_BITS) != key) {
        return 1;
    }
    let mut step = 2;
    while let Some(hi) = lo.checked_add(step) {
        if hi >= rest.len() {
            return lo + rest[lo..].partition_point(|w| (w.to_u64() >> LOW_BITS) == key);
        }
        if (rest[hi].to_u64() >> LOW_BITS) == key {
            lo = hi;
            step <<= 1;
        } else {
            return lo + rest[lo..hi].partition_point(|w| (w.to_u64() >> LOW_BITS) == key);
        }
    }
    lo + rest[lo..].partition_point(|w| (w.to_u64() >> LOW_BITS) == key)
}

struct Builder {
    keys: Vec<u64>,
    chunks: Vec<Arc<Container>>,
    cap_hint: usize,
}

impl Builder {
    fn new() -> Self {
        Self {
            keys: Vec::new(),
            chunks: Vec::new(),
            cap_hint: 0,
        }
    }
    fn with_capacity(capacity: usize) -> Self {
        Self {
            keys: Vec::new(),
            chunks: Vec::new(),
            cap_hint: capacity,
        }
    }
    #[inline]
    fn reserve_on_first(&mut self) {
        if self.keys.is_empty() && self.cap_hint > 0 {
            self.keys.reserve_exact(self.cap_hint);
            self.chunks.reserve_exact(self.cap_hint);
        }
    }
    fn push(&mut self, key: u64, container: Option<Container>) {
        if let Some(container) = container {
            self.reserve_on_first();
            self.keys.push(key);
            self.chunks.push(Arc::new(container));
        }
    }
    fn share(&mut self, key: u64, container: &Arc<Container>) {
        self.reserve_on_first();
        self.keys.push(key);
        self.chunks.push(Arc::clone(container));
    }
    fn finish<W: Word>(self) -> Chunked<W> {
        Chunked {
            keys: self.keys.into_boxed_slice(),
            chunks: self.chunks.into_boxed_slice(),
            word: PhantomData,
        }
    }
}

impl<W: Word> Chunked<W> {
    pub(crate) fn empty() -> Self {
        Builder::new().finish()
    }

    /// Build from strictly ascending codes.
    pub(crate) fn from_ascending(codes: impl Iterator<Item = u64>) -> Self {
        let mut builder = Builder::new();
        let mut current: Option<u64> = None;
        let mut lows = Vec::new();
        for code in codes {
            let key = code >> LOW_BITS;
            if current != Some(key) {
                if let Some(previous) = current {
                    builder.push(previous, Container::from_lows(core::mem::take(&mut lows)));
                }
                current = Some(key);
            }
            lows.push((code & u64::from(u16::MAX)) as u16);
        }
        if let Some(previous) = current {
            builder.push(previous, Container::from_lows(lows));
        }
        builder.finish()
    }

    pub(crate) fn from_sorted(words: &[W]) -> Self {
        let Some(first) = words.first() else {
            return Self::empty();
        };
        let first_key = first.to_u64() >> LOW_BITS;
        let last_key = words[words.len() - 1].to_u64() >> LOW_BITS;
        if first_key == last_key {
            return Self::from_sorted_exact(words, 1);
        }
        let mut chunks = 0;
        let mut rest = words;
        while let Some(head) = rest.first() {
            chunks += 1;
            let len = chunk_run_len(rest, head.to_u64() >> LOW_BITS);
            rest = &rest[len..];
        }
        Self::from_sorted_exact(words, chunks)
    }

    /// Build from strictly ascending codes with exact allocations only.
    ///
    /// `chunks` is the number of distinct high keys, from the ranked census.
    /// The key and pointer directories are allocated once at that capacity;
    /// each array container is collected from its exact slice and each bitmap
    /// container is one boxed 1,024-word array. No staging buffer grows, so the
    /// ranked ledger can price this build exactly. The containers are the same
    /// canonical containers that [`from_sorted`](Self::from_sorted) builds.
    pub(crate) fn from_sorted_exact(words: &[W], chunks: usize) -> Self {
        if chunks == 0 {
            return Self::empty();
        }
        let mut builder = Builder::with_capacity(chunks);
        let mut rest = words;
        while let Some(first) = rest.first() {
            let key = first.to_u64() >> LOW_BITS;
            let len = if builder.keys.len() + 1 == chunks {
                debug_assert_eq!(rest[rest.len() - 1].to_u64() >> LOW_BITS, key);
                rest.len()
            } else {
                chunk_run_len(rest, key)
            };
            let (group, tail) = rest.split_at(len);
            rest = tail;
            let low = |word: &W| (word.to_u64() & u64::from(u16::MAX)) as u16;
            let container = if len == SPAN as usize {
                Container::Full
            } else if len > ARRAY_MAX {
                let mut bitmap = boxed_words(0);
                for word in group {
                    let low = low(word);
                    bitmap[usize::from(low >> 6)] |= 1_u64 << (low & 63);
                }
                Container::Bitmap(bitmap, len as u32)
            } else {
                Container::Array(group.iter().map(low).collect())
            };
            builder.push(key, Some(container));
        }
        debug_assert_eq!(builder.keys.len(), chunks);
        builder.finish()
    }

    /// Sorted high keys, one per container.
    pub(crate) fn keys(&self) -> &[u64] {
        &self.keys
    }

    /// Shared containers, in key order.
    pub(crate) fn containers(&self) -> &[Arc<Container>] {
        &self.chunks
    }

    /// Promote an aligned dense window (`base` is a multiple of 64).
    pub(crate) fn from_dense(base: u64, words: &[u64]) -> Self {
        if words.is_empty() {
            return Self::empty();
        }
        // Exclusive ends are computed widely: a window may reach `u64::MAX`.
        let end = u128::from(base) + words.len() as u128 * 64;
        let first_key = base >> LOW_BITS;
        let last_key = u64::try_from((end - 1) >> LOW_BITS).expect("key fits");
        let slice_for = |key: u64| -> (&[u64], usize) {
            let window_start = u128::from(key) << LOW_BITS;
            let from = window_start.max(u128::from(base));
            let to = (window_start + u128::from(SPAN)).min(end);
            let source = &words[usize::try_from((from - u128::from(base)) / 64)
                .expect("window index")
                ..usize::try_from((to - u128::from(base)) / 64).expect("window index")];
            let offset = usize::try_from((from - window_start) / 64).expect("container offset");
            (source, offset)
        };
        let mut nonempty = 0_usize;
        for key in first_key..=last_key {
            let (source, _) = slice_for(key);
            if source.iter().any(|&w| w != 0) {
                nonempty += 1;
            }
        }
        if nonempty == 0 {
            return Self::empty();
        }
        let mut builder = Builder::with_capacity(nonempty);
        for key in first_key..=last_key {
            let (source, offset) = slice_for(key);
            let count = u32::try_from(super::dense::popcount(source)).expect("span count");
            let container = match count {
                0 => None,
                SPAN => Some(Container::Full),
                c if (c as usize) <= ARRAY_MAX => {
                    let mut lows = Vec::with_capacity(c as usize);
                    for (idx, &word) in source.iter().enumerate() {
                        let base_low = ((offset + idx) * 64) as u16;
                        let mut bits = word;
                        while bits != 0 {
                            lows.push(base_low + bits.trailing_zeros() as u16);
                            bits &= bits - 1;
                        }
                    }
                    Some(Container::Array(lows.into_boxed_slice()))
                }
                c => {
                    let mut container = boxed_words(0);
                    container[offset..offset + source.len()].copy_from_slice(source);
                    Some(Container::Bitmap(container, c))
                }
            };
            builder.push(key, container);
        }
        builder.finish()
    }

    pub(crate) fn chunk_count(&self) -> usize {
        self.keys.len()
    }

    /// Count against a borrowed dense window. Absolute indices are in 64-bit
    /// words, so the exclusive end fits even for a window containing `u64::MAX`.
    pub(crate) fn dense_intersection_len(&self, base: u64, words: &[u64]) -> u64 {
        let start = base / 64;
        let end = start + words.len() as u64;
        let first = self.keys.partition_point(|&key| key < start / WORDS as u64);
        let mut count = 0;
        for (&key, container) in self.keys[first..].iter().zip(&self.chunks[first..]) {
            let chunk_start = key * WORDS as u64;
            if chunk_start >= end {
                break;
            }
            let lo = chunk_start.max(start);
            let hi = (chunk_start + WORDS as u64).min(end);
            let window = &words[(lo - start) as usize..(hi - start) as usize];
            let offset = (lo - chunk_start) as usize;
            count += match &**container {
                Container::Full => super::dense::popcount(window),
                Container::Bitmap(bitmap, _) => bitmap[offset..]
                    .iter()
                    .zip(window)
                    .map(|(a, b)| u64::from((a & b).count_ones()))
                    .sum(),
                Container::Array(lows) => array_dense_intersection(lows, window, offset),
            };
        }
        count
    }

    pub(crate) fn cardinality(&self) -> u64 {
        self.chunks
            .iter()
            .map(|chunk| u64::from(chunk.cardinality()))
            .sum()
    }

    pub(crate) fn bounds(&self) -> Option<(W, W)> {
        let first = self.chunks.first()?;
        let last = self.chunks.last()?;
        let low = (self.keys[0] << LOW_BITS) | u64::from(first.min());
        let high = (self.keys[self.keys.len() - 1] << LOW_BITS) | u64::from(last.max());
        Some((W::from_u64(low), W::from_u64(high)))
    }

    /// Visit ascending runs of existing codes without expanding full chunks.
    /// Adjacent pieces may be emitted separately; callers may coalesce them.
    pub(crate) fn try_visit_runs<B>(
        &self,
        mut visit: impl FnMut(u64, u64) -> ControlFlow<B>,
    ) -> ControlFlow<B> {
        for (&key, container) in self.keys.iter().zip(&self.chunks) {
            let high = key << LOW_BITS;
            match &**container {
                Container::Array(lows) => {
                    for &low in lows {
                        let code = high | u64::from(low);
                        visit(code, code)?;
                    }
                }
                Container::Bitmap(words, _) => {
                    for (index, &word) in words.iter().enumerate() {
                        let base = high | (index as u64 * 64);
                        let mut pending = word;
                        while pending != 0 {
                            let start = pending.trailing_zeros();
                            let run_len = (pending >> start).trailing_ones();
                            let lo = base + u64::from(start);
                            let hi = lo + (u64::from(run_len) - 1);
                            visit(lo, hi)?;
                            pending &= !((u64::MAX >> (64 - run_len)) << start);
                        }
                    }
                }
                Container::Full => visit(high, high | u64::from(u16::MAX))?,
            }
        }
        ControlFlow::Continue(())
    }

    pub(crate) fn visit_runs(&self, mut visit: impl FnMut(u64, u64)) {
        let _: ControlFlow<()> = self.try_visit_runs(|start, end| {
            visit(start, end);
            ControlFlow::Continue(())
        });
    }

    /// Number of nonempty upper-32-bit partitions, counted from the directory.
    pub(crate) fn partition_count(&self) -> u64 {
        let mut previous = None;
        let mut count = 0;
        for &key in &self.keys {
            let prefix = key >> (32 - LOW_BITS);
            if previous != Some(prefix) {
                count += 1;
                previous = Some(prefix);
            }
        }
        count
    }

    /// Estimated payload bytes: index entries plus container payloads.
    pub(crate) fn payload_bytes(&self) -> u64 {
        self.chunks
            .iter()
            .map(|chunk| match &**chunk {
                Container::Array(lows) => 16 + 2 * lows.len() as u64,
                Container::Bitmap(..) => 16 + 8 * WORDS as u64,
                Container::Full => 16,
            })
            .sum()
    }

    pub(crate) fn contains(&self, member: W) -> bool {
        let code = member.to_u64();
        self.keys
            .binary_search(&(code >> LOW_BITS))
            .is_ok_and(|index| self.chunks[index].contains((code & u64::from(u16::MAX)) as u16))
    }

    pub(crate) fn iter(&self) -> ChunkedIter<'_, W> {
        ChunkedIter {
            set: self,
            chunk: 0,
            cursor: Cursor::Start,
        }
    }

    pub(crate) fn runs(&self) -> ChunkedRunIter<'_, W> {
        ChunkedRunIter {
            set: self,
            chunk: 0,
            cursor: RunCursor::Start,
        }
    }

    /// Number of containers physically shared with `other`.
    pub(crate) fn shared_chunks(&self, other: &Self) -> u64 {
        let mut shared = 0;
        let (mut i, mut j) = (0, 0);
        while i < self.keys.len() && j < other.keys.len() {
            match self.keys[i].cmp(&other.keys[j]) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    shared += u64::from(Arc::ptr_eq(&self.chunks[i], &other.chunks[j]));
                    i += 1;
                    j += 1;
                }
            }
        }
        shared
    }

    pub(crate) fn binary(&self, other: &Self, op: Operation) -> Self {
        let mut builder = Builder::with_capacity(match op {
            Operation::Intersection => self.keys.len().min(other.keys.len()),
            Operation::Difference => self.keys.len(),
            Operation::Union | Operation::SymmetricDifference => self.keys.len() + other.keys.len(),
        });
        let mut scratch = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < self.keys.len() && j < other.keys.len() {
            match self.keys[i].cmp(&other.keys[j]) {
                Ordering::Less => {
                    if !matches!(op, Operation::Intersection) {
                        builder.share(self.keys[i], &self.chunks[i]);
                    }
                    i += 1;
                }
                Ordering::Greater => {
                    if matches!(op, Operation::Union | Operation::SymmetricDifference) {
                        builder.share(other.keys[j], &other.chunks[j]);
                    }
                    j += 1;
                }
                Ordering::Equal => {
                    let key = self.keys[i];
                    let (a, b) = (&self.chunks[i], &other.chunks[j]);
                    i += 1;
                    j += 1;
                    if Arc::ptr_eq(a, b) {
                        if matches!(op, Operation::Union | Operation::Intersection) {
                            builder.share(key, a);
                        }
                        continue;
                    }
                    // A full container decides unions and intersections
                    // without a new allocation.
                    match a.binary_shared(b, op, &mut scratch) {
                        SharedBinary::Empty => {}
                        SharedBinary::Left => builder.share(key, a),
                        SharedBinary::Right => builder.share(key, b),
                        SharedBinary::Owned(result) => {
                            let count = result.cardinality();
                            // For these operations equal cardinality proves
                            // equality with that operand. Reuse unchanged
                            // containers even when the inputs are distinct
                            // allocations; no additional member scan is needed.
                            if count == a.cardinality()
                                && matches!(
                                    op,
                                    Operation::Union
                                        | Operation::Intersection
                                        | Operation::Difference
                                )
                            {
                                builder.share(key, a);
                            } else if count == b.cardinality()
                                && matches!(op, Operation::Union | Operation::Intersection)
                            {
                                builder.share(key, b);
                            } else {
                                builder.push(key, Some(result));
                            }
                        }
                    }
                }
            }
        }
        if !matches!(op, Operation::Intersection) {
            for index in i..self.keys.len() {
                builder.share(self.keys[index], &self.chunks[index]);
            }
        }
        if matches!(op, Operation::Union | Operation::SymmetricDifference) {
            for index in j..other.keys.len() {
                builder.share(other.keys[index], &other.chunks[index]);
            }
        }
        builder.finish()
    }

    pub(crate) fn intersection_len(&self, other: &Self) -> u64 {
        let mut count = 0;
        self.for_each_common(other, |a, b| {
            count += if Arc::ptr_eq(a, b) {
                u64::from(a.cardinality())
            } else {
                a.intersection_len(b)
            };
            true
        });
        count
    }

    pub(crate) fn is_disjoint(&self, other: &Self) -> bool {
        let mut disjoint = true;
        self.for_each_common(other, |a, b| {
            disjoint = !Arc::ptr_eq(a, b) && a.is_disjoint(b);
            disjoint
        });
        disjoint
    }

    pub(crate) fn is_subset(&self, other: &Self) -> bool {
        // Every key of self must exist in other with a container superset.
        let (mut i, mut j) = (0, 0);
        while i < self.keys.len() {
            while j < other.keys.len() && other.keys[j] < self.keys[i] {
                j += 1;
            }
            if j >= other.keys.len() || other.keys[j] != self.keys[i] {
                return false;
            }
            let (a, b) = (&self.chunks[i], &other.chunks[j]);
            if !(Arc::ptr_eq(a, b) || a.is_subset(b)) {
                return false;
            }
            i += 1;
            j += 1;
        }
        true
    }

    /// Visit container pairs with equal keys until the callback returns false.
    fn for_each_common(
        &self,
        other: &Self,
        mut visit: impl FnMut(&Arc<Container>, &Arc<Container>) -> bool,
    ) {
        let (mut i, mut j) = (0, 0);
        while i < self.keys.len() && j < other.keys.len() {
            match self.keys[i].cmp(&other.keys[j]) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    if !visit(&self.chunks[i], &other.chunks[j]) {
                        return;
                    }
                    i += 1;
                    j += 1;
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Cursor {
    Start,
    Array(usize),
    Bitmap { index: usize, pending: u64 },
    Full(u32),
}

#[derive(Clone)]
pub(crate) struct ChunkedIter<'a, W: Word> {
    set: &'a Chunked<W>,
    chunk: usize,
    cursor: Cursor,
}

impl<W: Word> Iterator for ChunkedIter<'_, W> {
    type Item = W;
    fn next(&mut self) -> Option<W> {
        loop {
            let container = self.set.chunks.get(self.chunk)?;
            let high = self.set.keys[self.chunk] << LOW_BITS;
            let low = match (&mut self.cursor, &**container) {
                (Cursor::Start, Container::Array(_)) => {
                    self.cursor = Cursor::Array(0);
                    continue;
                }
                (Cursor::Start, Container::Bitmap(..)) => {
                    self.cursor = Cursor::Bitmap {
                        index: 0,
                        pending: 0,
                    };
                    continue;
                }
                (Cursor::Start, Container::Full) => {
                    self.cursor = Cursor::Full(0);
                    continue;
                }
                (Cursor::Array(index), Container::Array(lows)) => {
                    if let Some(&low) = lows.get(*index) {
                        *index += 1;
                        Some(u64::from(low))
                    } else {
                        None
                    }
                }
                (Cursor::Bitmap { index, pending }, Container::Bitmap(words, _)) => loop {
                    if *pending != 0 {
                        let bit = pending.trailing_zeros();
                        *pending &= *pending - 1;
                        break Some((*index as u64 - 1) * 64 + u64::from(bit));
                    }
                    match words.get(*index) {
                        Some(&word) => {
                            *pending = word;
                            *index += 1;
                        }
                        None => break None,
                    }
                },
                (Cursor::Full(next), Container::Full) => {
                    if *next < SPAN {
                        let low = u64::from(*next);
                        *next += 1;
                        Some(low)
                    } else {
                        None
                    }
                }
                _ => unreachable!("cursor matches its container"),
            };
            if let Some(low) = low {
                return Some(W::from_u64(high | low));
            }
            self.chunk += 1;
            self.cursor = Cursor::Start;
        }
    }

    fn fold<B, F: FnMut(B, W) -> B>(self, init: B, mut f: F) -> B {
        let mut accum = init;
        let mut cursor = self.cursor;
        for (key, container) in self.set.keys[self.chunk..]
            .iter()
            .zip(&self.set.chunks[self.chunk..])
        {
            let high = *key << LOW_BITS;
            // Apply the saved cursor only to the first container. Calling
            // `next` to finish it would also consume the next container's first
            // member before revealing that the container boundary was crossed.
            match (&**container, cursor) {
                (Container::Array(lows), Cursor::Start | Cursor::Array(_)) => {
                    let start = match cursor {
                        Cursor::Array(index) => index,
                        _ => 0,
                    };
                    for &low in &lows[start..] {
                        accum = f(accum, W::from_u64(high | u64::from(low)));
                    }
                }
                (Container::Bitmap(words, _), Cursor::Start | Cursor::Bitmap { .. }) => {
                    let (next_word, pending) = match cursor {
                        Cursor::Bitmap { index, pending } => (index, pending),
                        _ => (0, 0),
                    };
                    let first = core::iter::once((next_word.saturating_sub(1), pending));
                    let rest = words[next_word..]
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, word)| (next_word + index, word));
                    for (index, mut word) in first.chain(rest) {
                        while word != 0 {
                            let bit = word.trailing_zeros();
                            word &= word - 1;
                            accum = f(
                                accum,
                                W::from_u64(high | (index as u64 * 64 + u64::from(bit))),
                            );
                        }
                    }
                }
                (Container::Full, Cursor::Start | Cursor::Full(_)) => {
                    let start = match cursor {
                        Cursor::Full(next) => next,
                        _ => 0,
                    };
                    for low in u64::from(start)..u64::from(SPAN) {
                        accum = f(accum, W::from_u64(high | low));
                    }
                }
                _ => unreachable!("cursor matches its container"),
            }
            cursor = Cursor::Start;
        }
        accum
    }
}

impl<W: Word> FusedIterator for ChunkedIter<'_, W> {}

#[derive(Clone, Copy)]
enum RunCursor {
    Start,
    Array(usize),
    Bitmap {
        index: usize,
        current_base: u64,
        pending: u64,
    },
    DoneChunk,
}

#[derive(Clone)]
pub(crate) struct ChunkedRunIter<'a, W: Word> {
    set: &'a Chunked<W>,
    chunk: usize,
    cursor: RunCursor,
}

impl<W: Word> Iterator for ChunkedRunIter<'_, W> {
    type Item = (u64, u64);

    fn next(&mut self) -> Option<(u64, u64)> {
        loop {
            let container = self.set.chunks.get(self.chunk)?;
            let high = self.set.keys[self.chunk] << LOW_BITS;
            match (&mut self.cursor, &**container) {
                (RunCursor::Start, Container::Array(_)) => {
                    self.cursor = RunCursor::Array(0);
                    continue;
                }
                (RunCursor::Start, Container::Bitmap(..)) => {
                    self.cursor = RunCursor::Bitmap {
                        index: 0,
                        current_base: high,
                        pending: 0,
                    };
                    continue;
                }
                (RunCursor::Start, Container::Full) => {
                    self.cursor = RunCursor::DoneChunk;
                    return Some((high, high | u64::from(u16::MAX)));
                }
                (RunCursor::Array(index), Container::Array(lows)) => {
                    if let Some(&first_low) = lows.get(*index) {
                        *index += 1;
                        let mut last_low = first_low;
                        while *index < lows.len() && last_low.checked_add(1) == Some(lows[*index]) {
                            last_low = lows[*index];
                            *index += 1;
                        }
                        return Some((high | u64::from(first_low), high | u64::from(last_low)));
                    }
                }
                (
                    RunCursor::Bitmap {
                        index,
                        current_base,
                        pending,
                    },
                    Container::Bitmap(words, _),
                ) => loop {
                    if *pending != 0 {
                        let start = pending.trailing_zeros();
                        let run_len = (*pending >> start).trailing_ones();
                        let lo = *current_base + u64::from(start);
                        let hi = lo + (u64::from(run_len) - 1);
                        let mask = (u64::MAX >> (64 - run_len)) << start;
                        *pending &= !mask;
                        return Some((lo, hi));
                    }
                    match words.get(*index) {
                        Some(&word) => {
                            *current_base = high | ((*index as u64) * 64);
                            *index += 1;
                            *pending = word;
                        }
                        None => break,
                    }
                },
                (RunCursor::DoneChunk, Container::Full) => {}
                _ => unreachable!("run cursor matches its container"),
            }
            self.chunk += 1;
            self.cursor = RunCursor::Start;
        }
    }
}

impl<W: Word> FusedIterator for ChunkedRunIter<'_, W> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containers_normalize_at_both_thresholds() {
        let array = Container::from_lows((0..4096).collect()).unwrap();
        assert!(matches!(array, Container::Array(_)));
        let bitmap = Container::from_lows((0..4097).collect()).unwrap();
        assert!(matches!(bitmap, Container::Bitmap(_, 4097)));
        let full = Container::from_lows((0..=u16::MAX).collect()).unwrap();
        assert!(matches!(full, Container::Full));
        assert!(full.complement().is_none());
        assert!(matches!(
            bitmap.complement(),
            Some(Container::Bitmap(_, 61439))
        ));
        let nearly_full = Container::from_lows((1..=u16::MAX).collect()).unwrap();
        assert!(matches!(
            nearly_full.complement(),
            Some(Container::Array(ref lows)) if **lows == [0]
        ));
    }

    #[test]
    fn dense_promotion_splits_windows_on_container_boundaries() {
        // 64-bit words from 65_472 to 65_600 straddle keys 0 and 1.
        let words = [u64::MAX, 1 | (1 << 63)];
        let chunked = Chunked::<u32>::from_dense(65_472, &words);
        assert_eq!(chunked.chunk_count(), 2);
        let members: Vec<u32> = chunked.iter().collect();
        let mut expected: Vec<u32> = (65_472..65_536).collect();
        expected.push(65_536);
        expected.push(65_536 + 63);
        assert_eq!(members, expected);
        assert_eq!(chunked.cardinality(), 66);
    }

    #[test]
    fn partial_fold_preserves_members_across_every_container_kind() {
        let mut members = Vec::from([0_u64, 7, 63, 64, 65_535]);
        members.extend((0..4097).map(|low| 65_536 + low));
        members.extend(131_072..196_608);
        members.extend([196_609, 262_143]);
        // Repeat near the maximum code, where the final chunk reaches u64::MAX.
        for offset in [0, u64::MAX - 262_143] {
            let members: Vec<_> = members.iter().map(|member| offset + member).collect();
            let chunks = Chunked::<u64>::from_sorted(&members);
            for consumed in [
                0, 1, 4, 5, 6, 68, 69, 4101, 4102, 4103, 4166, 69_637, 69_638, 69_639, 69_640,
            ] {
                let mut iter = chunks.iter();
                for _ in 0..consumed {
                    assert!(iter.next().is_some());
                }
                let remaining = &members[consumed..];
                let folded = iter.clone().fold(Vec::new(), |mut out, member| {
                    out.push(member);
                    out
                });
                assert_eq!(
                    folded.len(),
                    remaining.len(),
                    "offset {offset}, consumed {consumed}"
                );
                assert_eq!(folded, remaining, "offset {offset}, consumed {consumed}");
                assert_eq!(iter.clone().count(), remaining.len());
                assert_eq!(iter.collect::<Vec<_>>(), remaining);
            }
        }
    }

    #[test]
    fn run_visitors_preserve_extreme_codes_and_stop_at_break() {
        let top = u64::MAX - 65_535;
        let members: Vec<_> = [0, 1, (1_u64 << 32) + 5]
            .into_iter()
            .chain(top..=u64::MAX)
            .collect();
        let chunks = Chunked::<u64>::from_sorted(&members);
        assert_eq!(chunks.partition_count(), 3);
        let mut runs = Vec::new();
        chunks.visit_runs(|start, end| runs.push((start, end)));
        assert_eq!(
            runs,
            [
                (0, 0),
                (1, 1),
                ((1_u64 << 32) + 5, (1_u64 << 32) + 5),
                (top, u64::MAX)
            ]
        );
        let mut visited = 0;
        let stopped = chunks.try_visit_runs(|start, end| {
            visited += 1;
            if start == 1 {
                ControlFlow::Break(end)
            } else {
                ControlFlow::Continue(())
            }
        });
        assert_eq!(stopped, ControlFlow::Break(1));
        assert_eq!(visited, 2);
        assert_eq!(Chunked::<u64>::empty().partition_count(), 0);

        let bitmap_members: Vec<_> = (0_u64..10_000).filter(|code| code % 7 != 0).collect();
        let bitmap = Chunked::<u64>::from_sorted(&bitmap_members);
        let mut expanded = Vec::new();
        bitmap.visit_runs(|start, end| expanded.extend(start..=end));
        assert_eq!(expanded, bitmap_members);
    }

    #[test]
    fn unchanged_overlapping_containers_keep_their_allocations() {
        let source = Chunked::<u32>::from_sorted(&[1, 3, 65_537, 65_538]);
        for (values, op, expected) in [
            (
                Vec::from([1, 65_539]),
                Operation::Union,
                Vec::from([1, 3, 65_537, 65_538, 65_539]),
            ),
            (
                Vec::from([1, 3, 5, 65_537]),
                Operation::Intersection,
                Vec::from([1, 3, 65_537]),
            ),
            (
                Vec::from([2, 65_537]),
                Operation::Difference,
                Vec::from([1, 3, 65_538]),
            ),
        ] {
            let result = source.binary(&Chunked::from_sorted(&values), op);
            assert_eq!(result.iter().collect::<Vec<_>>(), expected);
            assert_eq!(result.shared_chunks(&source), 1, "{op:?}");
        }
    }

    #[test]
    fn partial_fold_resumes_near_chunk_ends_without_repeating_next_chunk() {
        // Valid containers with a cursor on their last member. Constructing
        // the private cursor avoids visiting 65,535 members merely to test
        // the transition, keeping this ownership regression bounded in Miri.
        let mut words = boxed_words(0);
        words[WORDS - 65] = 1_u64 << 63;
        words[WORDS - 64..].fill(u64::MAX);
        let cases = [
            (Container::Array(Box::new([1, u16::MAX])), Cursor::Array(1)),
            (
                Container::from_words(words, 4097).unwrap(),
                Cursor::Bitmap {
                    index: WORDS,
                    pending: 1_u64 << 63,
                },
            ),
            (Container::Full, Cursor::Full(SPAN - 1)),
        ];
        let final_key = u64::MAX >> LOW_BITS;
        for (container, cursor) in cases {
            let set = Chunked::<u64> {
                keys: Box::new([final_key - 1, final_key]),
                chunks: Box::new([
                    Arc::new(container),
                    Arc::new(Container::Array(Box::new([0, u16::MAX]))),
                ]),
                word: PhantomData,
            };
            let iter = ChunkedIter {
                set: &set,
                chunk: 0,
                cursor,
            };
            let expected = [u64::MAX - 65_536, u64::MAX - 65_535, u64::MAX];
            assert_eq!(iter.clone().count(), expected.len());
            assert_eq!(
                iter.fold(Vec::new(), |mut out, code| {
                    out.push(code);
                    out
                }),
                expected
            );
        }
    }

    #[test]
    fn full_chunk_runs_and_early_break_are_bounded() {
        let mut builder = Builder::new();
        builder.push(0, Some(Container::Full));
        builder.push(u64::MAX >> LOW_BITS, Some(Container::Full));
        let chunks = builder.finish::<u64>();
        assert_eq!(chunks.partition_count(), 2);
        let mut runs = Vec::new();
        chunks.visit_runs(|start, end| runs.push((start, end)));
        assert_eq!(runs, [(0, 65_535), (u64::MAX - 65_535, u64::MAX)]);
        let mut calls = 0;
        let stopped = chunks.try_visit_runs(|start, end| {
            calls += 1;
            ControlFlow::Break((start, end))
        });
        assert_eq!(stopped, ControlFlow::Break((0, 65_535)));
        assert_eq!(calls, 1);
    }
}
