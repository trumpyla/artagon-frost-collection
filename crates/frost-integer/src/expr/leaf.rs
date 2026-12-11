//! Crate-private leaf and cursor protocol for integer set expressions.
//!
//! [`LeafSource`] and [`LeafCursor`] decouple [`IntSetExpr`](super::IntSetExpr)
//! from concrete storage backends so optional families (such as persistent
//! integer sets or future validated flat byte views) attach without adding
//! `#[cfg]`-gated enum variants (`CR-DEP-1`, ADR-0023).
//!
//! Dynamic trait-object aliases [`DynLeaf`] and [`DynCursor`] select `+ Send +
//! Sync` / `+ Send` strictly from `#[cfg(target_has_atomic = "ptr")]` so host
//! targets retain thread-safe expressions while `thumbv6m-none-eabi` compiles
//! `Rc`-backed storage without manual `Send`/`Sync` implementations.

use alloc::boxed::Box;

use crate::integer::chunked::{Chunked, Container};
use crate::integer::dense::Dense;
use crate::integer::storage::{Storage, StorageReprRef, Word};
use crate::layout::{LOW_BITS, WORDS};
use crate::shared::Shared;

/// Crate-private object-safe source protocol for borrowed integer-set leaves.
pub(crate) trait LeafSource<W: Word> {
    /// Whether canonical encoded word `word` belongs to this leaf.
    fn contains_word(&self, word: W) -> bool;

    /// Exact cached member count of this leaf.
    fn cardinality(&self) -> u64;

    /// Inclusive encoded `[min, max]` bounds, or `None` when empty.
    fn word_bounds(&self) -> Option<(W, W)>;

    /// Create an independent seekable cursor positioned at `BeforeFirst`.
    fn cursor(&self) -> Box<DynCursor<'_, W>>;

    /// Stable `(base_address, span)` identity token for safe identity
    /// rewrites (`A & A -> A`, `A | A -> A`, `A - A -> Empty`, `A ^ A -> Empty`).
    ///
    /// Equal tokens guarantee identical logical sets; unequal tokens imply
    /// nothing. Including the span prevents sub-slice views that share a start
    /// pointer (such as `&buf[0..3]` and `&buf[0..5]`) from colliding.
    fn identity_key(&self) -> (usize, usize);

    /// Relative per-probe cost hint (`1` = cheapest, `4` = binary search).
    fn probe_cost(&self) -> u8 {
        3
    }

    /// Optional access to the underlying `Storage<W>` for native two-leaf
    /// count kernels and `2^16` windowed word-level evaluation.
    fn as_storage(&self) -> Option<&Storage<W>> {
        None
    }

    /// Optional access to the shared storage handle for zero-copy `O(1)`
    /// sharing during single-leaf materialization (still policy-checked).
    fn as_shared_storage(&self) -> Option<&Shared<Storage<W>>> {
        None
    }
}

/// Crate-private seekable cursor over strictly ascending encoded words.
///
/// State transitions follow the out-of-band `BeforeFirst -> At(w) -> Exhausted`
/// contract:
/// - `seek_ge(target)` is total and idempotent; seeking at or below the current
///   position retains the current word; exhaustion is absorbing.
/// - `advance()` moves strictly past the current word (or to the first word
///   from `BeforeFirst`) without ever computing `current + 1` unchecked.
pub(crate) trait LeafCursor<W: Word> {
    /// Position at the least remaining member `>= target` and return it.
    fn seek_ge(&mut self, target: W) -> Option<W>;

    /// Advance strictly past the current member (or to the first member from
    /// `BeforeFirst`) and return the new member.
    fn advance(&mut self) -> Option<W>;
}

/// Target-selected dynamic leaf reference target (`+ Send + Sync + 'a` on
/// targets with pointer-width atomics, unsync `+ 'a` on `thumbv6m-none-eabi`).
///
/// The explicit `+ 'a` lifetime bound permits non-`'static` borrowed leaf
/// views (such as Wave W3 `FrozenIntSetView<'b, K>` where `'b: 'a`).
#[cfg(target_has_atomic = "ptr")]
pub(crate) type DynLeaf<'a, W> = dyn LeafSource<W> + Send + Sync + 'a;

/// Target-selected dynamic leaf reference target on targets without
/// pointer-width atomics (`thumbv6m-none-eabi`).
#[cfg(not(target_has_atomic = "ptr"))]
pub(crate) type DynLeaf<'a, W> = dyn LeafSource<W> + 'a;

/// Target-selected dynamic leaf cursor (`+ Send` on targets with pointer-width
/// atomics, unsync on `thumbv6m-none-eabi`).
#[cfg(target_has_atomic = "ptr")]
pub(crate) type DynCursor<'a, W> = dyn LeafCursor<W> + Send + 'a;

/// Target-selected dynamic leaf cursor on targets without pointer-width
/// atomics (`thumbv6m-none-eabi`).
#[cfg(not(target_has_atomic = "ptr"))]
pub(crate) type DynCursor<'a, W> = dyn LeafCursor<W> + 'a;

fn storage_probe_cost<W: Word>(storage: &Storage<W>) -> u8 {
    match storage.repr_ref() {
        StorageReprRef::Dense(_) => 1,
        StorageReprRef::Chunked(_) => 2,
        StorageReprRef::Roaring(_) => 3,
        StorageReprRef::Sorted(_) => 4,
    }
}

fn storage_cursor<W: Word>(storage: &Storage<W>) -> Box<DynCursor<'_, W>> {
    match storage.repr_ref() {
        StorageReprRef::Sorted(words) => Box::new(SortedCursor::new(words)),
        StorageReprRef::Dense(dense) => Box::new(DenseCursor::new(dense)),
        StorageReprRef::Roaring(roaring) => Box::new(RoaringCursor::new(W::roaring_iter(roaring))),
        StorageReprRef::Chunked(chunked) => Box::new(ChunkedCursor::new(chunked)),
    }
}

impl<W: Word> LeafSource<W> for Shared<Storage<W>> {
    #[inline]
    fn contains_word(&self, word: W) -> bool {
        (**self).contains(word)
    }

    #[inline]
    fn cardinality(&self) -> u64 {
        (**self).cardinality()
    }

    #[inline]
    fn word_bounds(&self) -> Option<(W, W)> {
        (**self).bounds()
    }

    #[inline]
    fn cursor(&self) -> Box<DynCursor<'_, W>> {
        storage_cursor(self)
    }

    #[inline]
    fn identity_key(&self) -> (usize, usize) {
        (
            Shared::as_ptr(self) as usize,
            core::mem::size_of::<Storage<W>>(),
        )
    }

    #[inline]
    fn probe_cost(&self) -> u8 {
        storage_probe_cost(self)
    }

    #[inline]
    fn as_storage(&self) -> Option<&Storage<W>> {
        Some(self)
    }

    #[inline]
    fn as_shared_storage(&self) -> Option<&Shared<Storage<W>>> {
        Some(self)
    }
}

impl<W: Word> LeafSource<W> for Storage<W> {
    #[inline]
    fn contains_word(&self, word: W) -> bool {
        self.contains(word)
    }

    #[inline]
    fn cardinality(&self) -> u64 {
        self.cardinality()
    }

    #[inline]
    fn word_bounds(&self) -> Option<(W, W)> {
        self.bounds()
    }

    #[inline]
    fn cursor(&self) -> Box<DynCursor<'_, W>> {
        storage_cursor(self)
    }

    #[inline]
    fn identity_key(&self) -> (usize, usize) {
        (
            core::ptr::from_ref(self) as usize,
            core::mem::size_of::<Storage<W>>(),
        )
    }

    #[inline]
    fn probe_cost(&self) -> u8 {
        storage_probe_cost(self)
    }

    #[inline]
    fn as_storage(&self) -> Option<&Storage<W>> {
        Some(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CursorPos<W> {
    BeforeFirst,
    At(W),
    Exhausted,
}

// ---------------------------------------------------------------------------
// SortedCursor: galloping (exponential) search + binary search, zero-alloc.
// ---------------------------------------------------------------------------

pub(crate) struct SortedCursor<'a, W: Word> {
    words: &'a [W],
    idx: usize,
    pos: CursorPos<W>,
}

impl<'a, W: Word> SortedCursor<'a, W> {
    pub(crate) const fn new(words: &'a [W]) -> Self {
        Self {
            words,
            idx: 0,
            pos: CursorPos::BeforeFirst,
        }
    }
}

impl<W: Word> LeafCursor<W> for SortedCursor<'_, W> {
    fn seek_ge(&mut self, target: W) -> Option<W> {
        let start = match self.pos {
            CursorPos::Exhausted => return None,
            CursorPos::At(cur) if target <= cur => return Some(cur),
            CursorPos::At(_) => self.idx + 1,
            CursorPos::BeforeFirst => 0,
        };
        if start >= self.words.len() {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        if self.words[start] >= target {
            let found = self.words[start];
            self.idx = start;
            self.pos = CursorPos::At(found);
            return Some(found);
        }
        // Exponential gallop forward, then binary search within the bracket.
        let mut lo = start;
        let mut step = 1_usize;
        while lo + step < self.words.len() && self.words[lo + step] < target {
            lo += step;
            step = step.saturating_mul(2);
        }
        let hi = lo.saturating_add(step).min(self.words.len());
        let rel = self.words[lo + 1..hi].partition_point(|&w| w < target);
        let idx = lo + 1 + rel;
        if let Some(&found) = self.words.get(idx) {
            self.idx = idx;
            self.pos = CursorPos::At(found);
            Some(found)
        } else {
            self.pos = CursorPos::Exhausted;
            None
        }
    }

    fn advance(&mut self) -> Option<W> {
        let next_idx = match self.pos {
            CursorPos::Exhausted => return None,
            CursorPos::BeforeFirst => 0,
            CursorPos::At(_) => self.idx + 1,
        };
        if let Some(&found) = self.words.get(next_idx) {
            self.idx = next_idx;
            self.pos = CursorPos::At(found);
            Some(found)
        } else {
            self.pos = CursorPos::Exhausted;
            None
        }
    }
}

// ---------------------------------------------------------------------------
// DenseCursor: O(1) word jump + empty-word skipping, zero-alloc, MAX-safe.
// ---------------------------------------------------------------------------

pub(crate) struct DenseCursor<'a, W: Word> {
    dense: &'a Dense<W>,
    word_idx: usize,
    bit_idx: u32,
    pos: CursorPos<W>,
}

impl<'a, W: Word> DenseCursor<'a, W> {
    pub(crate) const fn new(dense: &'a Dense<W>) -> Self {
        Self {
            dense,
            word_idx: 0,
            bit_idx: 0,
            pos: CursorPos::BeforeFirst,
        }
    }

    fn find_from(&mut self, start_word: usize, min_bit: u32) -> Option<W> {
        if start_word >= self.dense.words.len() {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        let masked = self.dense.words[start_word] & (u64::MAX << min_bit);
        if masked != 0 {
            let bit = masked.trailing_zeros();
            self.word_idx = start_word;
            self.bit_idx = bit;
            let word = W::from_u64(self.dense.base + (start_word as u64) * 64 + u64::from(bit));
            self.pos = CursorPos::At(word);
            return Some(word);
        }
        for (offset, &bits) in self.dense.words[start_word + 1..].iter().enumerate() {
            if bits != 0 {
                let wi = start_word + 1 + offset;
                let bit = bits.trailing_zeros();
                self.word_idx = wi;
                self.bit_idx = bit;
                let word = W::from_u64(self.dense.base + (wi as u64) * 64 + u64::from(bit));
                self.pos = CursorPos::At(word);
                return Some(word);
            }
        }
        self.pos = CursorPos::Exhausted;
        None
    }
}

impl<W: Word> LeafCursor<W> for DenseCursor<'_, W> {
    fn seek_ge(&mut self, target: W) -> Option<W> {
        match self.pos {
            CursorPos::Exhausted => return None,
            CursorPos::At(cur) if target <= cur => return Some(cur),
            CursorPos::At(_) | CursorPos::BeforeFirst => {}
        }
        if self.dense.is_empty() {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        let t = target.to_u64();
        if t <= self.dense.base {
            return self.find_from(0, 0);
        }
        let offset = t - self.dense.base;
        let wi_u64 = offset >> 6;
        if wi_u64 >= self.dense.words.len() as u64 {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        let wi = usize::try_from(wi_u64).expect("in-bounds dense word index fits usize");
        let bit = (offset & 63) as u32;
        self.find_from(wi, bit)
    }

    fn advance(&mut self) -> Option<W> {
        match self.pos {
            CursorPos::Exhausted => None,
            CursorPos::BeforeFirst => self.find_from(0, 0),
            CursorPos::At(_) => {
                if self.bit_idx < 63 {
                    self.find_from(self.word_idx, self.bit_idx + 1)
                } else {
                    self.find_from(self.word_idx + 1, 0)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ChunkedCursor: key binary search + Array/Bitmap/Full seek, zero-alloc.
// ---------------------------------------------------------------------------

pub(crate) struct ChunkedCursor<'a, W: Word> {
    chunked: &'a Chunked<W>,
    chunk_idx: usize,
    /// Cached slice index for `Container::Array` O(1) sequential `advance`.
    array_idx: usize,
    pos: CursorPos<W>,
}

impl<'a, W: Word> ChunkedCursor<'a, W> {
    pub(crate) const fn new(chunked: &'a Chunked<W>) -> Self {
        Self {
            chunked,
            chunk_idx: 0,
            array_idx: 0,
            pos: CursorPos::BeforeFirst,
        }
    }

    fn seek_in_container(container: &Container, target_low: u16) -> Option<(u16, usize)> {
        match container {
            Container::Full => Some((target_low, 0)),
            Container::Array(lows) => {
                let idx = lows.partition_point(|&v| v < target_low);
                lows.get(idx).map(|&low| (low, idx))
            }
            Container::Bitmap(words, _) => {
                let start_word = usize::from(target_low >> 6);
                let min_bit = u32::from(target_low & 63);
                let masked = words[start_word] & (u64::MAX << min_bit);
                if masked != 0 {
                    let bit = masked.trailing_zeros();
                    let low = u16::try_from(start_word * 64 + bit as usize)
                        .expect("chunk bitmap low part fits u16");
                    return Some((low, 0));
                }
                for (offset, &bits) in words[start_word + 1..WORDS].iter().enumerate() {
                    if bits != 0 {
                        let wi = start_word + 1 + offset;
                        let bit = bits.trailing_zeros();
                        let low = u16::try_from(wi * 64 + bit as usize)
                            .expect("chunk bitmap low part fits u16");
                        return Some((low, 0));
                    }
                }
                None
            }
        }
    }

    fn first_in_chunk(&mut self, chunk_idx: usize) -> Option<W> {
        let keys = self.chunked.keys();
        if chunk_idx >= keys.len() {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        let container = &*self.chunked.containers()[chunk_idx];
        let (low, array_idx) = Self::seek_in_container(container, 0)
            .expect("chunked container invariant guarantees non-empty container");
        self.chunk_idx = chunk_idx;
        self.array_idx = array_idx;
        let word = W::from_u64((keys[chunk_idx] << LOW_BITS) | u64::from(low));
        self.pos = CursorPos::At(word);
        Some(word)
    }
}

impl<W: Word> LeafCursor<W> for ChunkedCursor<'_, W> {
    fn seek_ge(&mut self, target: W) -> Option<W> {
        let start_chunk = match self.pos {
            CursorPos::Exhausted => return None,
            CursorPos::At(cur) if target <= cur => return Some(cur),
            CursorPos::At(_) => self.chunk_idx,
            CursorPos::BeforeFirst => 0,
        };
        let keys = self.chunked.keys();
        if start_chunk >= keys.len() {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        let t = target.to_u64();
        let target_key = t >> LOW_BITS;
        let target_low = u16::try_from(t & u64::from(u16::MAX)).expect("16-bit mask fits u16");
        let ci = if keys[start_chunk] == target_key {
            start_chunk
        } else {
            start_chunk + keys[start_chunk..].partition_point(|&k| k < target_key)
        };
        if ci >= keys.len() {
            self.pos = CursorPos::Exhausted;
            return None;
        }
        if keys[ci] == target_key {
            let container = &*self.chunked.containers()[ci];
            if let Some((low, array_idx)) = Self::seek_in_container(container, target_low) {
                self.chunk_idx = ci;
                self.array_idx = array_idx;
                let word = W::from_u64((target_key << LOW_BITS) | u64::from(low));
                self.pos = CursorPos::At(word);
                return Some(word);
            }
            return self.first_in_chunk(ci + 1);
        }
        self.first_in_chunk(ci)
    }

    fn advance(&mut self) -> Option<W> {
        match self.pos {
            CursorPos::Exhausted => None,
            CursorPos::BeforeFirst => self.first_in_chunk(0),
            CursorPos::At(cur) => {
                let cur_low = u16::try_from(cur.to_u64() & u64::from(u16::MAX))
                    .expect("16-bit mask fits u16");
                let keys = self.chunked.keys();
                let container = &*self.chunked.containers()[self.chunk_idx];
                match container {
                    Container::Array(lows) => {
                        let next_idx = self.array_idx + 1;
                        if let Some(&low) = lows.get(next_idx) {
                            self.array_idx = next_idx;
                            let word =
                                W::from_u64((keys[self.chunk_idx] << LOW_BITS) | u64::from(low));
                            self.pos = CursorPos::At(word);
                            return Some(word);
                        }
                    }
                    Container::Full => {
                        if let Some(next_low) = cur_low.checked_add(1) {
                            let word = W::from_u64(
                                (keys[self.chunk_idx] << LOW_BITS) | u64::from(next_low),
                            );
                            self.pos = CursorPos::At(word);
                            return Some(word);
                        }
                    }
                    Container::Bitmap(..) => {
                        if let Some(next_low) = cur_low.checked_add(1)
                            && let Some((low, _)) = Self::seek_in_container(container, next_low)
                        {
                            let word =
                                W::from_u64((keys[self.chunk_idx] << LOW_BITS) | u64::from(low));
                            self.pos = CursorPos::At(word);
                            return Some(word);
                        }
                    }
                }
                self.first_in_chunk(self.chunk_idx + 1)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RoaringCursor: native `advance_to` seek over RoaringBitmap / RoaringTreemap.
// ---------------------------------------------------------------------------

pub(crate) struct RoaringCursor<'a, W: Word> {
    iter: W::RoaringIter<'a>,
    pos: CursorPos<W>,
}

impl<'a, W: Word> RoaringCursor<'a, W> {
    pub(crate) const fn new(iter: W::RoaringIter<'a>) -> Self {
        Self {
            iter,
            pos: CursorPos::BeforeFirst,
        }
    }
}

impl<W: Word> LeafCursor<W> for RoaringCursor<'_, W> {
    fn seek_ge(&mut self, target: W) -> Option<W> {
        match self.pos {
            CursorPos::Exhausted => return None,
            CursorPos::At(cur) if target <= cur => return Some(cur),
            CursorPos::At(_) | CursorPos::BeforeFirst => {}
        }
        W::roaring_iter_advance_to(&mut self.iter, target);
        if let Some(found) = self.iter.next() {
            self.pos = CursorPos::At(found);
            Some(found)
        } else {
            self.pos = CursorPos::Exhausted;
            None
        }
    }

    fn advance(&mut self) -> Option<W> {
        if matches!(self.pos, CursorPos::Exhausted) {
            return None;
        }
        if let Some(found) = self.iter.next() {
            self.pos = CursorPos::At(found);
            Some(found)
        } else {
            self.pos = CursorPos::Exhausted;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integer::{FrozenIntSet, IntSetPolicy};
    use alloc::vec;
    use alloc::vec::Vec;

    struct SyntheticSliceLeaf<'a>(&'a [u32]);

    impl LeafSource<u32> for SyntheticSliceLeaf<'_> {
        fn contains_word(&self, word: u32) -> bool {
            self.0.binary_search(&word).is_ok()
        }
        fn cardinality(&self) -> u64 {
            self.0.len() as u64
        }
        fn word_bounds(&self) -> Option<(u32, u32)> {
            Some((*self.0.first()?, *self.0.last()?))
        }
        fn cursor(&self) -> Box<DynCursor<'_, u32>> {
            Box::new(SortedCursor::new(self.0))
        }
        fn identity_key(&self) -> (usize, usize) {
            (self.0.as_ptr() as usize, self.0.len())
        }
    }

    fn verify_cursor_contract<W: Word + core::fmt::Debug>(
        leaf: &dyn LeafSource<W>,
        expected: &[W],
    ) {
        // 1. Sequential advance matches expected and exhausts absorbingly.
        let mut cur = leaf.cursor();
        let mut got = Vec::new();
        while let Some(w) = cur.advance() {
            got.push(w);
        }
        assert_eq!(got, expected);
        assert_eq!(cur.advance(), None);
        assert_eq!(cur.seek_ge(W::from_u64(0)), None);

        // 2. Seek from BeforeFirst to 0, each element, gaps, and MAX.
        let mut probes = vec![W::from_u64(0)];
        for &e in expected {
            if e.to_u64() > 0 {
                probes.push(W::from_u64(e.to_u64() - 1));
            }
            probes.push(e);
            if let Some(next) = e.to_u64().checked_add(1).and_then(W::try_from_u64) {
                probes.push(next);
            }
        }
        let max_word = W::from_u64(crate::expr::bounds::word_max_u64::<W>());
        probes.push(max_word);
        probes.sort_unstable();
        probes.dedup();

        // Single-shot seek from BeforeFirst + idempotence + backward seek.
        for &target in &probes {
            let mut c = leaf.cursor();
            let want = expected.iter().copied().find(|&w| w >= target);
            assert_eq!(c.seek_ge(target), want);
            // Idempotent repeat seek.
            assert_eq!(c.seek_ge(target), want);
            // Backward seek to 0 must retain `want`.
            assert_eq!(c.seek_ge(W::from_u64(0)), want);
            // Advance strictly after `want`.
            if let Some(found) = want {
                let want_next = expected.iter().copied().find(|&w| w > found);
                assert_eq!(c.advance(), want_next);
            } else {
                assert_eq!(c.advance(), None);
            }
        }

        // Monotone seek sweep across all probes on one cursor.
        let mut c = leaf.cursor();
        for &target in &probes {
            let want = expected.iter().copied().find(|&w| w >= target);
            assert_eq!(c.seek_ge(target), want);
        }
    }

    #[test]
    fn all_four_backends_obey_cursor_contract_u32_and_u64() {
        let u32_cases: &[&[u32]] = &[
            &[],
            &[0],
            &[u32::MAX],
            &[0, 1, 63, 64, 127, 128, 65_535, 65_536, 131_071, u32::MAX],
        ];
        for &data in u32_cases {
            for policy in [
                IntSetPolicy::sorted(),
                IntSetPolicy::dense(),
                IntSetPolicy::roaring(),
                IntSetPolicy::chunked(),
            ] {
                if let Ok(set) = FrozenIntSet::try_from_iter(data.iter().copied(), policy) {
                    let shared: &Shared<Storage<u32>> = set.shared_storage();
                    verify_cursor_contract(shared, data);
                    let bare: &Storage<u32> = shared;
                    verify_cursor_contract(bare, data);
                }
            }
        }

        // Chunked with Array + Bitmap (>4096 with an internal zero-word gap) + Full + u64::MAX!
        let mut mixed_u64 = vec![0_u64, 5, 65_535];
        mixed_u64.extend((0_u64..4_150).map(|i| 65_536 + i * 2));
        // Leave a gap of > 200 zero bits inside the Bitmap container, then set a high bit.
        mixed_u64.push(65_536 + 10_000);
        mixed_u64.extend(131_072_u64..(131_072 + 65_536));
        mixed_u64.push((1_u64 << 40) + 17);
        mixed_u64.push(u64::MAX - 1);
        mixed_u64.push(u64::MAX);
        for policy in [
            IntSetPolicy::sorted(),
            IntSetPolicy::roaring(),
            IntSetPolicy::chunked(),
        ] {
            let set = FrozenIntSet::try_from_iter(mixed_u64.iter().copied(), policy).unwrap();
            let mut c = set.shared_storage().cursor();
            assert_eq!(c.seek_ge(0), Some(0));
            assert_eq!(c.seek_ge(65_536 + 500), Some(65_536 + 500));
            assert_eq!(c.advance(), Some(65_536 + 502));
            assert_eq!(c.seek_ge(65_536 + 501), Some(65_536 + 502));
            // Seek across a zero-word gap inside Bitmap container.
            assert_eq!(c.seek_ge(65_536 + 8_500), Some(65_536 + 10_000));
            // Advance past last bit in Bitmap container into Full container.
            assert_eq!(c.advance(), Some(131_072));
            assert_eq!(c.seek_ge(131_072 + 100), Some(131_072 + 100));
            assert_eq!(c.advance(), Some(131_072 + 101));
            assert_eq!(c.seek_ge(131_072 + 65_535), Some(131_072 + 65_535));
            assert_eq!(c.advance(), Some((1_u64 << 40) + 17));
            assert_eq!(c.seek_ge(u64::MAX - 1), Some(u64::MAX - 1));
            assert_eq!(c.advance(), Some(u64::MAX));
            assert_eq!(c.advance(), None);
            assert_eq!(c.seek_ge(0), None);

            // Also seek past the last set bit inside Bitmap container (forces jump to Full).
            let mut c2 = set.shared_storage().cursor();
            assert_eq!(c2.seek_ge(65_536 + 50_000), Some(131_072));
        }

        // Dense window ending at u64::MAX + direct Storage<W> & synthetic non-Storage LeafSource.
        let top_dense: Vec<u64> = vec![u64::MAX - 200, u64::MAX - 64, u64::MAX - 63, u64::MAX];
        let dense_set =
            FrozenIntSet::try_from_iter(top_dense.iter().copied(), IntSetPolicy::dense()).unwrap();
        let bare_storage: &Storage<u64> = dense_set.shared_storage();
        verify_cursor_contract(bare_storage, &top_dense);
        assert!(bare_storage.contains_word(u64::MAX));
        assert_eq!(bare_storage.cardinality(), 4);
        assert_eq!(bare_storage.word_bounds(), Some((u64::MAX - 200, u64::MAX)));
        assert_ne!(bare_storage.identity_key().0, 0);
        assert_eq!(bare_storage.probe_cost(), 1);
        assert!(bare_storage.as_storage().is_some());
        assert!(bare_storage.as_shared_storage().is_none());

        // Synthetic non-Storage LeafSource exercising default LeafSource methods and Wave W3 seam.
        let synth_data = [2_u32, 4, 6, 8];
        let synth = SyntheticSliceLeaf(&synth_data);
        let synth_prefix = SyntheticSliceLeaf(&synth_data[..2]);
        assert_ne!(synth.identity_key(), synth_prefix.identity_key());
        let diff_subslice = crate::expr::IntSetExpr::<u32>::from_leaf(&synth)
            .and_not(crate::expr::IntSetExpr::<u32>::from_leaf(&synth_prefix));
        assert_eq!(diff_subslice.iter().collect::<Vec<_>>(), [6, 8]);
        let union_subslice = crate::expr::IntSetExpr::<u32>::from_leaf(&synth_prefix)
            .or(crate::expr::IntSetExpr::<u32>::from_leaf(&synth));
        assert_eq!(union_subslice.iter().collect::<Vec<_>>(), [2, 4, 6, 8]);
        let xor_subslice = crate::expr::IntSetExpr::<u32>::from_leaf(&synth)
            .xor(crate::expr::IntSetExpr::<u32>::from_leaf(&synth_prefix));
        assert_eq!(xor_subslice.iter().collect::<Vec<_>>(), [6, 8]);
        assert_eq!(synth.probe_cost(), 3);
        assert!(synth.as_storage().is_none());
        assert!(synth.as_shared_storage().is_none());
        let other: FrozenIntSet<u32> = [4_u32, 8, 12].into_iter().collect();
        let expr = crate::expr::IntSetExpr::<u32>::from_leaf(&synth).and(&other);
        assert_eq!(expr.count_wide(), 2);
        assert_eq!(expr.iter().collect::<Vec<_>>(), [4, 8]);
        assert_eq!(
            expr.materialize(IntSetPolicy::auto())
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            [4, 8]
        );
    }
}
