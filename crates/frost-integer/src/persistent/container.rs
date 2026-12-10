//! Canonical immutable 16-bit chunk containers (`Array`, `Bitmap`, `Full`) for
//! [`super::PersistentIntSet`].
//!
//! Reuses the workspace chunk layout constants in [`crate::layout`] and keeps
//! every representation canonical:
//! - Empty containers are forbidden (represented by absence in the directory).
//! - `1..=4_096` lows are stored as sorted unique `Array(Box<[u16]>)`.
//! - `4_097..=65_535` lows are stored as `Bitmap(Box<[u64; 1_024]>, count)`.
//! - `65_536` lows are stored as `Full` (zero payload bytes).

// Low parts, word indices, bit offsets, and chunk cardinalities are bounded by
// 2^16, so narrowing casts in this module cannot truncate.
#![allow(clippy::cast_possible_truncation)]

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::layout::{ARRAY_MAX, SPAN, WORDS};
use frost_core::__private::set_ops;

/// Binary set operation dispatched across directory subtrees and chunk containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Union,
    Intersection,
    Difference,
    SymmetricDifference,
}

impl Operation {
    #[inline]
    pub(crate) const fn keeps_left_only(self) -> bool {
        matches!(
            self,
            Self::Union | Self::Difference | Self::SymmetricDifference
        )
    }

    #[inline]
    pub(crate) const fn keeps_right_only(self) -> bool {
        matches!(self, Self::Union | Self::SymmetricDifference)
    }
}

/// Heap-initialize a boxed 1,024-word bitmap without placing an 8 KiB array on
/// the call stack in unoptimized or small-stack embedded builds.
#[inline]
pub(crate) fn boxed_words(fill: u64) -> Box<[u64; WORDS]> {
    alloc::vec![fill; WORDS]
        .into_boxed_slice()
        .try_into()
        .expect("bitmap word slice has exact WORDS length")
}

/// Canonical 16-bit immutable chunk payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Container {
    /// Strictly ascending low parts; never empty, at most [`ARRAY_MAX`] entries.
    Array(Box<[u16]>),
    /// 1,024-word bitmap with cached cardinality strictly in `(ARRAY_MAX, SPAN)`.
    Bitmap(Box<[u64; WORDS]>, u32),
    /// All 65,536 low parts are present (zero payload bytes).
    Full,
}

/// Outcome of removing one low value from a [`Container`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RemoveContainer {
    /// The member was absent; the caller can reuse the existing shared handle.
    Unchanged,
    /// Removing the sole member emptied the container; omit the prefix.
    Emptied,
    /// New canonical replacement container.
    Updated(Container),
}

/// Outcome of combining two [`Container`]s at equal prefix coordinates.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BinaryChunk {
    /// Resulting chunk is empty; omit the prefix.
    Empty,
    /// Resulting chunk is identical to the left operand; share `left`'s handle.
    Left,
    /// Resulting chunk is identical to the right operand; share `right`'s handle.
    Right,
    /// Newly materialized canonical container.
    Owned(Container),
}

impl BinaryChunk {
    #[inline]
    fn from_opt(opt: Option<Container>) -> Self {
        opt.map_or(Self::Empty, Self::Owned)
    }
}

impl Container {
    /// Construct a single-member array container.
    #[inline]
    pub(crate) fn singleton(low: u16) -> Self {
        Self::Array(Box::new([low]))
    }

    /// Construct a canonical container from strictly ascending unique low parts.
    pub(crate) fn from_sorted_lows(lows: &[u16]) -> Option<Self> {
        if lows.is_empty() {
            return None;
        }
        if lows.len() == SPAN as usize {
            return Some(Self::Full);
        }
        if lows.len() <= ARRAY_MAX {
            return Some(Self::Array(Box::from(lows)));
        }
        let mut words = boxed_words(0);
        for &low in lows {
            words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
        }
        Some(Self::Bitmap(words, lows.len() as u32))
    }

    /// Normalize raw bitmap words with a known popcount into canonical form.
    pub(crate) fn from_words(words: Box<[u64; WORDS]>, count: u32) -> Option<Self> {
        match count {
            0 => None,
            SPAN => Some(Self::Full),
            c if c as usize <= ARRAY_MAX => {
                let mut lows = Vec::with_capacity(c as usize);
                for (index, &word) in words.iter().enumerate() {
                    let mut bits = word;
                    while bits != 0 {
                        lows.push((index as u16) * 64 + bits.trailing_zeros() as u16);
                        bits &= bits - 1;
                    }
                }
                Some(Self::Array(lows.into_boxed_slice()))
            }
            c => Some(Self::Bitmap(words, c)),
        }
    }

    /// Number of members represented in this container (`1..=65_536`).
    #[inline]
    pub(crate) fn cardinality(&self) -> u32 {
        match self {
            Self::Array(lows) => lows.len() as u32,
            Self::Bitmap(_, count) => *count,
            Self::Full => SPAN,
        }
    }

    /// Logical payload buffer bytes (`2 * len` for `Array`, `8_192` for `Bitmap`, `0` for `Full`).
    #[inline]
    pub(crate) fn payload_bytes(&self) -> u64 {
        match self {
            Self::Array(lows) => (lows.len() as u64) * 2,
            Self::Bitmap(_, _) => (WORDS as u64) * 8,
            Self::Full => 0,
        }
    }

    /// Membership test for a 16-bit low part.
    #[inline]
    pub(crate) fn contains(&self, low: u16) -> bool {
        match self {
            Self::Array(lows) => lows.binary_search(&low).is_ok(),
            Self::Bitmap(words, _) => words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0,
            Self::Full => true,
        }
    }

    /// Smallest low part present in this non-empty container.
    pub(crate) fn min(&self) -> u16 {
        match self {
            Self::Array(lows) => lows[0],
            Self::Bitmap(words, _) => {
                let (index, &word) = words
                    .iter()
                    .enumerate()
                    .find(|(_, w)| **w != 0)
                    .expect("bitmap container is never empty");
                (index as u16) * 64 + word.trailing_zeros() as u16
            }
            Self::Full => 0,
        }
    }

    /// Largest low part present in this non-empty container.
    pub(crate) fn max(&self) -> u16 {
        match self {
            Self::Array(lows) => lows[lows.len() - 1],
            Self::Bitmap(words, _) => {
                let (index, &word) = words
                    .iter()
                    .enumerate()
                    .rfind(|(_, w)| **w != 0)
                    .expect("bitmap container is never empty");
                (index as u16) * 64 + word.ilog2() as u16
            }
            Self::Full => u16::MAX,
        }
    }

    /// Return a new container with `low` inserted, or `None` if already present.
    pub(crate) fn with_inserted(&self, low: u16) -> Option<Self> {
        match self {
            Self::Full => None,
            Self::Array(lows) => match lows.binary_search(&low) {
                Ok(_) => None,
                Err(pos) => {
                    if lows.len() < ARRAY_MAX {
                        let mut out = Vec::with_capacity(lows.len() + 1);
                        out.extend_from_slice(&lows[..pos]);
                        out.push(low);
                        out.extend_from_slice(&lows[pos..]);
                        Some(Self::Array(out.into_boxed_slice()))
                    } else {
                        let mut words = boxed_words(0);
                        for &existing in lows {
                            words[usize::from(existing >> 6)] |= 1_u64 << (existing & 63);
                        }
                        words[usize::from(low >> 6)] |= 1_u64 << (low & 63);
                        Some(Self::Bitmap(words, (ARRAY_MAX + 1) as u32))
                    }
                }
            },
            Self::Bitmap(words, count) => {
                let slot = usize::from(low >> 6);
                let bit = 1_u64 << (low & 63);
                if words[slot] & bit != 0 {
                    return None;
                }
                let next_count = *count + 1;
                if next_count == SPAN {
                    return Some(Self::Full);
                }
                let mut out = words.clone();
                out[slot] |= bit;
                Some(Self::Bitmap(out, next_count))
            }
        }
    }

    /// Return a new container with `low` removed, preserving canonical thresholds.
    pub(crate) fn with_removed(&self, low: u16) -> RemoveContainer {
        match self {
            Self::Array(lows) => match lows.binary_search(&low) {
                Err(_) => RemoveContainer::Unchanged,
                Ok(_) if lows.len() == 1 => RemoveContainer::Emptied,
                Ok(pos) => {
                    let mut out = Vec::with_capacity(lows.len() - 1);
                    out.extend_from_slice(&lows[..pos]);
                    out.extend_from_slice(&lows[pos + 1..]);
                    RemoveContainer::Updated(Self::Array(out.into_boxed_slice()))
                }
            },
            Self::Bitmap(words, count) => {
                let slot = usize::from(low >> 6);
                let bit = 1_u64 << (low & 63);
                if words[slot] & bit == 0 {
                    return RemoveContainer::Unchanged;
                }
                let next_count = *count - 1;
                let mut out = words.clone();
                out[slot] &= !bit;
                let container =
                    Self::from_words(out, next_count).expect("bitmap has > 4096 members");
                RemoveContainer::Updated(container)
            }
            Self::Full => {
                let mut out = boxed_words(u64::MAX);
                out[usize::from(low >> 6)] &= !(1_u64 << (low & 63));
                RemoveContainer::Updated(Self::Bitmap(out, SPAN - 1))
            }
        }
    }

    /// Relative complement within the 16-bit chunk domain (`0..=65_535`).
    pub(crate) fn complement(&self) -> Option<Self> {
        match self {
            Self::Full => None,
            Self::Array(lows) => {
                let mut words = boxed_words(u64::MAX);
                for &low in lows {
                    words[usize::from(low >> 6)] &= !(1_u64 << (low & 63));
                }
                Self::from_words(words, SPAN - lows.len() as u32)
            }
            Self::Bitmap(words, count) => {
                let mut inverted = words.clone();
                for word in &mut *inverted {
                    *word = !*word;
                }
                Self::from_words(inverted, SPAN - *count)
            }
        }
    }

    /// Combine two containers at the same prefix, returning `Left` or `Right`
    /// whenever an existing allocation can be reused unchanged.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn binary_shared(&self, other: &Self, op: Operation) -> BinaryChunk {
        use Container::{Array, Bitmap, Full};
        match (self, other, op) {
            (Full, Full, Operation::Difference | Operation::SymmetricDifference)
            | (_, Full, Operation::Difference) => BinaryChunk::Empty,
            (Full, _, Operation::Union) | (_, Full, Operation::Intersection) => BinaryChunk::Left,
            (_, Full, Operation::Union) | (Full, _, Operation::Intersection) => BinaryChunk::Right,
            (Full, x, Operation::Difference | Operation::SymmetricDifference)
            | (x, Full, Operation::SymmetricDifference) => BinaryChunk::from_opt(x.complement()),
            (Array(a), Array(b), op) => array_binary_shared(a, b, op),
            (Array(a), Bitmap(words, _), Operation::Intersection) => filter_array(a, true, |low| {
                words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0
            }),
            (Bitmap(words, _), Array(a), Operation::Intersection) => {
                filter_array(a, false, |low| {
                    words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0
                })
            }
            (Array(a), Bitmap(words, count), Operation::Union) => {
                bitmap_union_array(words, *count, a, false)
            }
            (Bitmap(words, count), Array(a), Operation::Union) => {
                bitmap_union_array(words, *count, a, true)
            }
            (Array(a), Bitmap(words, _), Operation::Difference) => filter_array(a, true, |low| {
                words[usize::from(low >> 6)] & (1_u64 << (low & 63)) == 0
            }),
            (Bitmap(words, count), Array(a), Operation::Difference) => {
                let any_hit = a
                    .iter()
                    .any(|&low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0);
                if !any_hit {
                    return BinaryChunk::Left;
                }
                let mut out = words.clone();
                let mut removed = 0_u32;
                for &low in a {
                    let slot = &mut out[usize::from(low >> 6)];
                    let bit = 1_u64 << (low & 63);
                    removed += u32::from(*slot & bit != 0);
                    *slot &= !bit;
                }
                BinaryChunk::from_opt(Self::from_words(out, *count - removed))
            }
            (Array(a), Bitmap(words, count), Operation::SymmetricDifference)
            | (Bitmap(words, count), Array(a), Operation::SymmetricDifference) => {
                let mut out = words.clone();
                let mut delta = 0_i64;
                for &low in a {
                    let slot = &mut out[usize::from(low >> 6)];
                    let bit = 1_u64 << (low & 63);
                    delta += if *slot & bit == 0 { 1 } else { -1 };
                    *slot ^= bit;
                }
                let next_count =
                    u32::try_from(i64::from(*count) + delta).expect("chunk cardinality in span");
                BinaryChunk::from_opt(Self::from_words(out, next_count))
            }
            (Bitmap(a, _), Bitmap(b, _), op) => {
                let mut out = boxed_words(0);
                let mut count = 0_u32;
                let mut same_left = true;
                let mut same_right = true;
                for ((o, &x), &y) in out.iter_mut().zip(a.iter()).zip(b.iter()) {
                    let res = match op {
                        Operation::Union => x | y,
                        Operation::Intersection => x & y,
                        Operation::Difference => x & !y,
                        Operation::SymmetricDifference => x ^ y,
                    };
                    *o = res;
                    count += res.count_ones();
                    same_left &= res == x;
                    same_right &= res == y;
                }
                if same_left
                    && matches!(
                        op,
                        Operation::Union | Operation::Intersection | Operation::Difference
                    )
                {
                    return BinaryChunk::Left;
                }
                if same_right && matches!(op, Operation::Union | Operation::Intersection) {
                    return BinaryChunk::Right;
                }
                BinaryChunk::from_opt(Self::from_words(out, count))
            }
        }
    }

    /// Number of common members between two containers at the same prefix.
    pub(crate) fn intersection_len(&self, other: &Self) -> u64 {
        use Container::{Array, Bitmap, Full};
        match (self, other) {
            (Full, x) | (x, Full) => u64::from(x.cardinality()),
            (Array(a), Array(b)) => {
                u64::try_from(set_ops::intersection_len(&a[..], &b[..])).expect("chunk count")
            }
            (Array(a), Bitmap(words, _)) | (Bitmap(words, _), Array(a)) => {
                a.iter()
                    .filter(|&&low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0)
                    .count() as u64
            }
            (Bitmap(a, _), Bitmap(b, _)) => a
                .iter()
                .zip(b.iter())
                .map(|(&x, &y)| u64::from((x & y).count_ones()))
                .sum(),
        }
    }

    /// Whether every low member of `self` is contained in `other`.
    pub(crate) fn is_subset(&self, other: &Self) -> bool {
        use Container::{Array, Bitmap, Full};
        match (self, other) {
            (_, Full) => true,
            (Full, _) | (Bitmap(..), Array(_)) => false,
            (Array(a), Array(b)) => set_ops::is_subset(&a[..], &b[..]),
            (Array(a), Bitmap(words, _)) => a
                .iter()
                .all(|&low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) != 0),
            (Bitmap(a, ca), Bitmap(b, cb)) => {
                ca <= cb && a.iter().zip(b.iter()).all(|(&x, &y)| x & !y == 0)
            }
        }
    }

    /// Whether `self` and `other` have no common low member.
    pub(crate) fn is_disjoint(&self, other: &Self) -> bool {
        use Container::{Array, Bitmap, Full};
        match (self, other) {
            (Full, _) | (_, Full) => false,
            (Array(a), Array(b)) => set_ops::is_disjoint(&a[..], &b[..]),
            (Array(a), Bitmap(words, _)) | (Bitmap(words, _), Array(a)) => a
                .iter()
                .all(|&low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) == 0),
            (Bitmap(a, _), Bitmap(b, _)) => a.iter().zip(b.iter()).all(|(&x, &y)| x & y == 0),
        }
    }
}

fn bitmap_union_array(
    words: &[u64; WORDS],
    count: u32,
    lows: &[u16],
    bitmap_is_left: bool,
) -> BinaryChunk {
    let any_new = lows
        .iter()
        .any(|&low| words[usize::from(low >> 6)] & (1_u64 << (low & 63)) == 0);
    if !any_new {
        return if bitmap_is_left {
            BinaryChunk::Left
        } else {
            BinaryChunk::Right
        };
    }
    let mut out = boxed_words(0);
    out.copy_from_slice(words);
    let mut added = 0_u32;
    for &low in lows {
        let slot = &mut out[usize::from(low >> 6)];
        let bit = 1_u64 << (low & 63);
        added += u32::from(*slot & bit == 0);
        *slot |= bit;
    }
    BinaryChunk::from_opt(Container::from_words(out, count + added))
}

fn filter_array(a: &[u16], array_is_left: bool, keep: impl Fn(u16) -> bool) -> BinaryChunk {
    let mut out = Vec::new();
    for &low in a {
        if keep(low) {
            out.push(low);
        }
    }
    if out.is_empty() {
        return BinaryChunk::Empty;
    }
    if out.len() == a.len() {
        return if array_is_left {
            BinaryChunk::Left
        } else {
            BinaryChunk::Right
        };
    }
    BinaryChunk::Owned(Container::Array(out.into_boxed_slice()))
}

fn array_binary_shared(left: &[u16], right: &[u16], op: Operation) -> BinaryChunk {
    let mut out = Vec::with_capacity(match op {
        Operation::Intersection => left.len().min(right.len()),
        Operation::Difference => left.len(),
        Operation::Union | Operation::SymmetricDifference => {
            (left.len() + right.len()).min(ARRAY_MAX + 1)
        }
    });
    let (mut li, mut ri) = (0, 0);
    match op {
        Operation::Union => {
            while li < left.len() && ri < right.len() {
                match left[li].cmp(&right[ri]) {
                    Ordering::Less => {
                        out.push(left[li]);
                        li += 1;
                    }
                    Ordering::Greater => {
                        out.push(right[ri]);
                        ri += 1;
                    }
                    Ordering::Equal => {
                        out.push(left[li]);
                        li += 1;
                        ri += 1;
                    }
                }
            }
            out.extend_from_slice(&left[li..]);
            out.extend_from_slice(&right[ri..]);
        }
        Operation::Intersection => {
            while li < left.len() && ri < right.len() {
                match left[li].cmp(&right[ri]) {
                    Ordering::Less => li += 1,
                    Ordering::Greater => ri += 1,
                    Ordering::Equal => {
                        out.push(left[li]);
                        li += 1;
                        ri += 1;
                    }
                }
            }
        }
        Operation::Difference => {
            while li < left.len() && ri < right.len() {
                match left[li].cmp(&right[ri]) {
                    Ordering::Less => {
                        out.push(left[li]);
                        li += 1;
                    }
                    Ordering::Greater => ri += 1,
                    Ordering::Equal => {
                        li += 1;
                        ri += 1;
                    }
                }
            }
            out.extend_from_slice(&left[li..]);
        }
        Operation::SymmetricDifference => {
            while li < left.len() && ri < right.len() {
                match left[li].cmp(&right[ri]) {
                    Ordering::Less => {
                        out.push(left[li]);
                        li += 1;
                    }
                    Ordering::Greater => {
                        out.push(right[ri]);
                        ri += 1;
                    }
                    Ordering::Equal => {
                        li += 1;
                        ri += 1;
                    }
                }
            }
            out.extend_from_slice(&left[li..]);
            out.extend_from_slice(&right[ri..]);
        }
    }

    if out.is_empty() {
        return BinaryChunk::Empty;
    }
    if out.len() == left.len()
        && matches!(
            op,
            Operation::Union | Operation::Intersection | Operation::Difference
        )
    {
        return BinaryChunk::Left;
    }
    if out.len() == right.len() && matches!(op, Operation::Union | Operation::Intersection) {
        return BinaryChunk::Right;
    }
    BinaryChunk::from_opt(Container::from_sorted_lows(&out))
}

/// Cursor traversing one [`Container`] in strictly ascending `u16` order.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ContainerCursor {
    Start,
    Array(usize),
    Bitmap { word_idx: usize, pending: u64 },
    Full(u32),
}

impl ContainerCursor {
    /// Advance to the next low part inside `container`, or `None` if exhausted.
    pub(crate) fn next_low(&mut self, container: &Container) -> Option<u16> {
        loop {
            match (&mut *self, container) {
                (cursor @ Self::Start, Container::Array(_)) => {
                    *cursor = Self::Array(0);
                }
                (cursor @ Self::Start, Container::Bitmap(..)) => {
                    *cursor = Self::Bitmap {
                        word_idx: 0,
                        pending: 0,
                    };
                }
                (cursor @ Self::Start, Container::Full) => {
                    *cursor = Self::Full(0);
                }
                (Self::Array(idx), Container::Array(lows)) => {
                    let low = *lows.get(*idx)?;
                    *idx += 1;
                    return Some(low);
                }
                (Self::Bitmap { word_idx, pending }, Container::Bitmap(words, _)) => loop {
                    if *pending != 0 {
                        let bit = pending.trailing_zeros() as u16;
                        *pending &= *pending - 1;
                        return Some((*word_idx as u16 - 1) * 64 + bit);
                    }
                    let &word = words.get(*word_idx)?;
                    *word_idx += 1;
                    *pending = word;
                },
                (Self::Full(next), Container::Full) => {
                    if *next < SPAN {
                        let low = *next as u16;
                        *next += 1;
                        return Some(low);
                    }
                    return None;
                }
                _ => unreachable!("cursor variant matches its container"),
            }
        }
    }

    /// Fold all remaining low parts of `container` from this cursor state.
    pub(crate) fn fold_lows<B>(
        self,
        container: &Container,
        mut accum: B,
        mut f: impl FnMut(B, u16) -> B,
    ) -> B {
        match (self, container) {
            (Self::Start | Self::Array(_), Container::Array(lows)) => {
                let start = match self {
                    Self::Array(idx) => idx,
                    _ => 0,
                };
                for &low in &lows[start..] {
                    accum = f(accum, low);
                }
            }
            (Self::Start | Self::Bitmap { .. }, Container::Bitmap(words, _)) => {
                let (next_word, mut pending) = match self {
                    Self::Bitmap { word_idx, pending } => (word_idx, pending),
                    _ => (0, 0),
                };
                if pending != 0 {
                    let base = (next_word as u16 - 1) * 64;
                    while pending != 0 {
                        let bit = pending.trailing_zeros() as u16;
                        pending &= pending - 1;
                        accum = f(accum, base + bit);
                    }
                }
                for (offset, &word) in words[next_word..].iter().enumerate() {
                    let mut bits = word;
                    let base = ((next_word + offset) as u16) * 64;
                    while bits != 0 {
                        let bit = bits.trailing_zeros() as u16;
                        bits &= bits - 1;
                        accum = f(accum, base + bit);
                    }
                }
            }
            (Self::Start | Self::Full(_), Container::Full) => {
                let start = match self {
                    Self::Full(next) => next,
                    _ => 0,
                };
                for low in start..SPAN {
                    accum = f(accum, low as u16);
                }
            }
            _ => unreachable!("cursor variant matches its container"),
        }
        accum
    }
}
