//! Domain-free kernels. Everything here works on sorted boundaries only and
//! does not know the value type `V`.
//!
//! This is the point of the encoding design: every domain whose word is a
//! `u64` (`u64`, `i64`, `usize`, `UserId`, `NotNanF64`, a time of day, ...) uses the
//! same word-level kernels. The typed collections in `set` and `map` are
//! thin wrappers that convert cuts to boundaries and call these kernels.
//!
//! | Layout | Used for | Bytes per boundary |
//! |---|---|---|
//! | `Box<[I]>` | discrete domains | `size_of::<I>()` |
//! | words and packed sides | dense domains | `size_of::<I>()` + 1 bit |

use alloc::boxed::Box;
use alloc::collections::BinaryHeap;
use alloc::{vec, vec::Vec};
use core::cmp::Ordering;
use core::marker::PhantomData;
use frost_domain::__private::SideSlot;
use frost_domain::{Cut, Density, IntervalKey, OrderedDomain, WordCodec};

/// A position on the boundary line. Same names as the edge cuts.
/// Derived `Ord` is correct: one variant carries data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RawCut<B> {
    /// Below every boundary.
    BelowAll,
    /// At this boundary.
    At(B),
    /// Above every boundary.
    AboveAll,
}

/// Which side of a word a dense/continuum boundary sits on. `Below < Above`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub(crate) enum Side {
    /// The boundary is just below the word.
    #[default]
    Below = 0,
    /// The boundary is just above the word.
    Above = 1,
}

/// An owned boundary element for density slot `S` (`NoSideSlot` is zero-sized
/// for `Discrete`/`Covered`; `WithSideSlot<Side>` stores the side bit for
/// `Dense`/`Continuum`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct RawBoundary<W, S> {
    pub(crate) word: W,
    pub(crate) side: S,
}

/// A borrowed boundary element (`Copy`, `Ord`).
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct RawBoundaryRef<'a, W> {
    pub(crate) word: &'a W,
    pub(crate) side: Side,
}

impl<W> Copy for RawBoundaryRef<'_, W> {}

impl<W> Clone for RawBoundaryRef<'_, W> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

/// Boundary sequence type for an [`IntervalKey`] carrier `V`.
pub(crate) type BoundariesOf<V> =
    RawBoundaries<<V as WordCodec>::Word, <V as OrderedDomain>::Density>;

/// Owned boundary element type for an [`IntervalKey`] carrier `V`.
pub(crate) type BoundaryOf<V> =
    RawBoundary<<V as WordCodec>::Word, <<V as OrderedDomain>::Density as Density>::__Slot<Side>>;

/// A `(lower, upper)` pair of positions.
pub(crate) type RawInterval<B> = (
    RawCut<<B as Boundaries>::Owned>,
    RawCut<<B as Boundaries>::Owned>,
);

/// A sorted sequence of boundaries.
pub(crate) trait Boundaries: Clone + Eq {
    /// An owned boundary.
    type Owned: Ord + Clone;
    /// A borrowed boundary.
    type Ref<'a>: Ord + Copy
    where
        Self: 'a;

    /// Packs sorted owned boundaries into exact-length buffers.
    fn pack(items: impl IntoIterator<Item = Self::Owned>) -> Self;
    /// The number of boundaries.
    fn len(&self) -> usize;
    /// `true` if there are no boundaries.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The boundary at position `i`.
    ///
    /// # Panics
    ///
    /// Panics if `i >= self.len()`.
    fn get(&self, i: usize) -> Self::Ref<'_>;
    /// Copies a borrowed boundary into its owned representation.
    fn own(b: Self::Ref<'_>) -> Self::Owned;
    /// The heap memory, in bytes.
    fn heap_bytes(&self) -> usize;
}

/// Boundary storage parameterized by word `W` and topology `D`:
/// - `Discrete` / `Covered`: `sides` is `NoSideSlot` (zero bytes, zero branches).
/// - `Dense` / `Continuum`: `sides` stores one packed bit per boundary.
pub(crate) struct RawBoundaries<W, D: Density> {
    pub(crate) words: Box<[W]>,
    sides: D::__Slot<Box<[u64]>>,
    _d: PhantomData<D>,
}

#[cfg(feature = "int-set")]
impl<W> RawBoundaries<W, frost_domain::Discrete> {
    /// Builds discrete boundary storage directly from its words.
    pub(crate) fn from_discrete_words(words: Vec<W>) -> Self {
        Self {
            words: words.into_boxed_slice(),
            sides: frost_domain::__private::NoSideSlot,
            _d: PhantomData,
        }
    }
}

impl<W: Clone, D: Density> Clone for RawBoundaries<W, D> {
    fn clone(&self) -> Self {
        Self {
            words: self.words.clone(),
            sides: self.sides.clone(),
            _d: PhantomData,
        }
    }
}

impl<W: core::fmt::Debug, D: Density> core::fmt::Debug for RawBoundaries<W, D> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RawBoundaries")
            .field("words", &self.words)
            .field("sides", &self.sides)
            .finish()
    }
}

impl<W: PartialEq, D: Density> PartialEq for RawBoundaries<W, D> {
    fn eq(&self, other: &Self) -> bool {
        self.words == other.words && self.sides == other.sides
    }
}

impl<W: Eq, D: Density> Eq for RawBoundaries<W, D> {}

impl<W: Ord, D: Density> RawBoundaries<W, D> {
    #[inline]
    fn side(&self, i: usize) -> Side {
        match self.sides.as_ref() {
            None => Side::Below,
            Some(sides) => {
                if (sides[i >> 6] >> (i & 63)) & 1 == 1 {
                    Side::Above
                } else {
                    Side::Below
                }
            }
        }
    }

    /// Number of boundaries at or below `Below(word)`.
    /// On zero-side-bit topologies this is a single partition point on `words`;
    /// on side-bit topologies it reads one side bit only on a word tie.
    #[inline]
    pub(crate) fn segment_of(&self, word: &W) -> usize {
        match self.sides.as_ref() {
            None => self.words.partition_point(|b| b <= word),
            Some(sides) => {
                let p = self.words.partition_point(|b| b < word);
                if p < self.words.len()
                    && self.words[p] == *word
                    && ((sides[p >> 6] >> (p & 63)) & 1) == 0
                {
                    p + 1
                } else {
                    p
                }
            }
        }
    }
}

impl<W: Ord + Clone, D: Density> Boundaries for RawBoundaries<W, D> {
    type Owned = RawBoundary<W, D::__Slot<Side>>;
    type Ref<'a>
        = RawBoundaryRef<'a, W>
    where
        Self: 'a;

    fn pack(items: impl IntoIterator<Item = Self::Owned>) -> Self {
        let iter = items.into_iter();
        let mut words = Vec::with_capacity(iter.size_hint().0);
        let mut sides = D::__Slot::<Vec<u64>>::default();
        for boundary in iter {
            if let Some(bits) = sides.as_mut() {
                let index = words.len();
                if index.is_multiple_of(64) {
                    bits.push(0);
                }
                let above = boundary.side.as_ref() == Some(&Side::Above);
                bits[index / 64] |= u64::from(above) << (index % 64);
            }
            words.push(boundary.word);
        }
        Self {
            words: words.into_boxed_slice(),
            sides: D::__Slot::from_fn(|| {
                core::mem::take(sides.as_mut().unwrap()).into_boxed_slice()
            }),
            _d: PhantomData,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.words.len()
    }

    #[inline]
    fn get(&self, i: usize) -> RawBoundaryRef<'_, W> {
        RawBoundaryRef {
            word: &self.words[i],
            side: self.side(i),
        }
    }

    #[inline]
    fn own(b: Self::Ref<'_>) -> Self::Owned {
        RawBoundary {
            word: b.word.clone(),
            side: D::__Slot::<Side>::from_fn(|| b.side),
        }
    }

    fn heap_bytes(&self) -> usize {
        size_of_val(&*self.words) + self.sides.as_ref().map_or(0, |bits| size_of_val(&**bits))
    }
}

/// Converts any cut of `V` into a canonical [`RawCut`] boundary.
#[inline]
pub(crate) fn cut_to_boundary<V: IntervalKey>(c: Cut<V>) -> RawCut<BoundaryOf<V>> {
    match c.canonicalize() {
        Cut::Bottom => RawCut::BelowAll,
        Cut::Top => RawCut::AboveAll,
        Cut::Below(v) => RawCut::At(RawBoundary {
            word: v.into_word(),
            side: <<V::Density as Density>::__Slot<Side> as SideSlot<Side>>::from_fn(|| {
                Side::Below
            }),
        }),
        Cut::Above(v) => RawCut::At(RawBoundary {
            word: v.into_word(),
            side: <<V::Density as Density>::__Slot<Side> as SideSlot<Side>>::from_fn(|| {
                Side::Above
            }),
        }),
    }
}

/// Reconstructs a canonical [`Cut`] from a stored boundary reference.
#[inline]
pub(crate) fn boundary_to_cut<V: IntervalKey>(b: RawBoundaryRef<'_, V::Word>) -> Cut<V> {
    let v = V::decode(b.word).expect("encoding law: decode(encode(v)) == Some(v)");
    match b.side {
        Side::Below => Cut::Below(v),
        Side::Above => Cut::Above(v),
    }
}

/// Zero-allocation segment lookup on frozen boundaries using `WordCodec::with_word`.
#[inline]
pub(crate) fn value_segment_of<V: IntervalKey>(bounds: &BoundariesOf<V>, x: &V) -> usize {
    x.with_word(|w| bounds.segment_of(w))
}

/// Zero-allocation segment lookup on a mutable `BoundaryTree` using `WordCodec::with_word`.
#[inline]
pub(crate) fn tree_segment_of<V: IntervalKey>(
    tree: &crate::tree::BoundaryTree<BoundaryOf<V>>,
    x: &V,
) -> usize {
    x.with_word(|w| tree.rank_word(w))
}

// --------------------------------------------------------------------- set

/// A toggle set: membership flips at each boundary. `starts_inside` is the
/// state below the first boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RawSet<B> {
    pub(crate) starts_inside: bool,
    pub(crate) bounds: B,
}

impl<B: Boundaries> RawSet<B> {
    /// The empty set.
    pub(crate) fn empty() -> Self {
        RawSet {
            starts_inside: false,
            bounds: B::pack([]),
        }
    }
    /// The set of all words.
    pub(crate) fn all() -> Self {
        RawSet {
            starts_inside: true,
            bounds: B::pack([]),
        }
    }
    /// Builds from `(lower, upper)` position pairs in any order: sort, sweep.
    pub(crate) fn from_spans(mut spans: Vec<RawInterval<B>>) -> Self {
        spans.retain(|(lo, hi)| lo < hi);
        spans.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut out = Self::empty();
        let mut bounds = Vec::new();
        let mut it = spans.into_iter();
        let Some((mut lo, mut hi)) = it.next() else {
            return out;
        };
        let mut emit = |out: &mut Self, lo: RawCut<B::Owned>, hi: RawCut<B::Owned>| {
            match lo {
                RawCut::BelowAll => out.starts_inside = true,
                RawCut::At(b) => bounds.push(b),
                RawCut::AboveAll => return, // not reachable: `lo < hi` was checked
            }
            if let RawCut::At(b) = hi {
                bounds.push(b);
            }
        };
        for (l, h) in it {
            if l <= hi {
                if h > hi {
                    hi = h;
                }
            } else {
                emit(&mut out, lo, hi);
                lo = l;
                hi = h;
            }
        }
        emit(&mut out, lo, hi);
        out.bounds = B::pack(bounds);
        out
    }

    /// Membership of a value that lies in segment `segment`.
    #[inline]
    pub(crate) fn inside(&self, segment: usize) -> bool {
        self.starts_inside ^ (segment & 1 == 1)
    }
    /// `true` if the set has no members.
    pub(crate) fn is_empty(&self) -> bool {
        !self.starts_inside && self.bounds.is_empty()
    }
    /// `true` if every word is a member.
    pub(crate) fn is_all(&self) -> bool {
        self.starts_inside && self.bounds.is_empty()
    }
    /// The number of maximal disjoint intervals.
    pub(crate) fn interval_count(&self) -> usize {
        (self.bounds.len() + usize::from(self.starts_inside)).div_ceil(2)
    }
    #[must_use]
    /// The complement. It flips the membership below the first boundary and keeps the boundaries.
    pub(crate) fn complement(&self) -> Self {
        RawSet {
            starts_inside: !self.starts_inside,
            bounds: self.bounds.clone(),
        }
    }

    // The four operations are defined here, not in the typed wrapper, so that
    // their closures do not depend on the value type. Each one is compiled
    // once for each boundary layout.
    #[must_use]
    /// The union of `self` and `o`. One linear pass over both boundary lists.
    pub(crate) fn union(&self, o: &Self) -> Self {
        self.merge(o, |a, b| a | b)
    }
    #[must_use]
    /// The intersection of `self` and `o`. One linear pass over both boundary lists.
    pub(crate) fn intersection(&self, o: &Self) -> Self {
        self.merge(o, |a, b| a & b)
    }
    #[must_use]
    #[allow(
        clippy::needless_bitwise_bool,
        reason = "branch-free segment rule in the merge loop"
    )]
    /// The members of `self` that are not members of `o`. One linear pass over both boundary lists.
    pub(crate) fn difference(&self, o: &Self) -> Self {
        self.merge(o, |a, b| a & !b)
    }
    #[must_use]
    /// The members of exactly one of `self` and `o`. One linear pass over both boundary lists.
    pub(crate) fn symmetric_difference(&self, o: &Self) -> Self {
        self.merge(o, |a, b| a ^ b)
    }
    /// Every position of `self` is in `o`. One pass, no allocation.
    #[allow(
        clippy::needless_bitwise_bool,
        reason = "branch-free segment rule in the merge loop"
    )]
    pub(crate) fn is_subset(&self, o: &Self) -> bool {
        !self.any_segment(o, |a, b| a & !b)
    }
    /// No position is in both. One pass, no allocation.
    pub(crate) fn is_disjoint(&self, o: &Self) -> bool {
        !self.any_segment(o, |a, b| a & b)
    }

    /// One linear pass over both boundary sequences; `f` combines membership.
    #[must_use]
    pub(crate) fn merge(&self, o: &Self, f: impl Fn(bool, bool) -> bool) -> Self {
        let (ka, kb) = (&self.bounds, &o.bounds);
        let (la, lb) = (ka.len(), kb.len());
        let (mut ia, mut ib) = (self.starts_inside, o.starts_inside);
        let mut cur = f(ia, ib);
        let starts_inside = cur;
        let mut bounds = Vec::new();
        let (mut i, mut j) = (0, 0);
        // Branch-light: the three-way compare becomes two flags, and the only
        // data-dependent branch is the push.
        while i < la && j < lb {
            let ord = ka.get(i).cmp(&kb.get(j));
            let (take_a, take_b) = (ord != Ordering::Greater, ord != Ordering::Less);
            ia ^= take_a;
            ib ^= take_b;
            if f(ia, ib) != cur {
                bounds.push(B::own(if take_a { ka.get(i) } else { kb.get(j) }));
                cur = !cur;
            }
            i += usize::from(take_a);
            j += usize::from(take_b);
        }
        while i < la {
            ia = !ia;
            if f(ia, ib) != cur {
                bounds.push(B::own(ka.get(i)));
                cur = !cur;
            }
            i += 1;
        }
        while j < lb {
            ib = !ib;
            if f(ia, ib) != cur {
                bounds.push(B::own(kb.get(j)));
                cur = !cur;
            }
            j += 1;
        }
        RawSet {
            starts_inside,
            bounds: B::pack(bounds),
        }
    }

    /// True if `f` holds on some non-empty segment. One pass, no allocation.
    pub(crate) fn any_segment(&self, o: &Self, f: impl Fn(bool, bool) -> bool) -> bool {
        let (ka, kb) = (&self.bounds, &o.bounds);
        let (la, lb) = (ka.len(), kb.len());
        let (mut ia, mut ib) = (self.starts_inside, o.starts_inside);
        let (mut i, mut j) = (0, 0);
        loop {
            if f(ia, ib) {
                return true;
            }
            let ord = match (i < la, j < lb) {
                (false, false) => return false,
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (true, true) => ka.get(i).cmp(&kb.get(j)),
            };
            if ord != Ordering::Greater {
                ia = !ia;
                i += 1;
            }
            if ord != Ordering::Less {
                ib = !ib;
                j += 1;
            }
        }
    }
}

// --------------------------------------------------------------------- map

/// A piecewise-constant map: `n` boundaries, `n + 1` segment values.
/// Adjacent segments always differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RawMap<B, T> {
    pub(crate) bounds: B,
    pub(crate) vals: Box<[Option<T>]>,
    entry_count: usize,
}

/// Appends segments and drops a boundary when the value does not change.
struct Builder<B: Boundaries, T> {
    bounds: Vec<B::Owned>,
    vals: Vec<Option<T>>,
}
impl<B: Boundaries, T> Builder<B, T> {
    fn new(first: Option<T>, cap: usize) -> Self {
        let mut vals = Vec::with_capacity(cap + 1);
        vals.push(first);
        Builder {
            bounds: Vec::with_capacity(cap),
            vals,
        }
    }
    #[inline]
    fn push_ref(&mut self, b: B::Ref<'_>, v: Option<T>)
    where
        T: PartialEq,
    {
        if self.vals.last() != Some(&v) {
            self.bounds.push(B::own(b));
            self.vals.push(v);
        }
    }
    #[inline]
    fn append(&mut self, b: B::Owned, v: Option<T>) {
        self.bounds.push(b);
        self.vals.push(v);
    }
    fn finish(self) -> RawMap<B, T> {
        RawMap {
            entry_count: self.vals.iter().flatten().count(),
            bounds: B::pack(self.bounds),
            vals: self.vals.into_boxed_slice(),
        }
    }
}

impl<B: Boundaries, T> RawMap<B, T> {
    /// The empty map.
    pub(crate) fn empty() -> Self {
        RawMap {
            bounds: B::pack([]),
            vals: Box::new([None]),
            entry_count: 0,
        }
    }
    #[inline]
    /// The value of segment `segment`, or `None` if no value is set there.
    ///
    /// # Panics
    ///
    /// Panics if `segment` is greater than the number of boundaries.
    pub(crate) fn value(&self, segment: usize) -> Option<&T> {
        self.vals[segment].as_ref()
    }
    /// `true` if the map has no entries.
    pub(crate) fn is_empty(&self) -> bool {
        self.bounds.is_empty() && self.vals[0].is_none()
    }
    /// The number of entries: segments with a value.
    pub(crate) fn entry_count(&self) -> usize {
        self.entry_count
    }
    /// The set of mapped positions.
    pub(crate) fn key_set(&self) -> RawSet<B> {
        let mut bounds = Vec::new();
        let starts_inside = self.vals[0].is_some();
        let mut inside = starts_inside;
        for i in 0..self.bounds.len() {
            let next = self.vals[i + 1].is_some();
            if next != inside {
                bounds.push(B::own(self.bounds.get(i)));
                inside = next;
            }
        }
        RawSet {
            starts_inside,
            bounds: B::pack(bounds),
        }
    }
}

impl<B: Boundaries, T> RawMap<B, T> {
    /// Publish sorted changes of value. The caller selects the representatives.
    pub(crate) fn from_changes(
        changes: impl IntoIterator<Item = (RawCut<B::Owned>, Option<T>)>,
    ) -> Self {
        let mut builder = Builder::<B, T>::new(None, 0);
        for (cut, value) in changes {
            match cut {
                RawCut::BelowAll => builder.vals[0] = value,
                RawCut::At(b) => builder.append(b, value),
                RawCut::AboveAll => {}
            }
        }
        builder.finish()
    }

    /// Sort events and select the last live writer. Compare borrowed winners
    /// before materializing payloads so only repeated output runs need clones.
    pub(crate) fn from_entries_by(
        entries: impl IntoIterator<Item = (RawCut<B::Owned>, RawCut<B::Owned>, T)>,
        mut equivalent: impl FnMut(&T, &T) -> bool,
    ) -> Self
    where
        T: Clone,
    {
        let mut values = Vec::new();
        let mut events: Vec<(RawCut<B::Owned>, bool, usize)> = Vec::new();
        for (lo, hi, t) in entries {
            if lo < hi {
                events.push((lo, true, values.len()));
                events.push((hi, false, values.len()));
                values.push(Some(t));
            }
        }
        events.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut ended = vec![false; values.len()];
        let mut changes = Vec::new();
        let mut uses = vec![0usize; values.len()];
        let mut representative: Option<usize> = None;
        let mut active = BinaryHeap::<usize>::new();
        let mut it = events.into_iter().peekable();
        while let Some((pos, start, idx)) = it.next() {
            let mut apply = |start: bool, idx: usize| {
                if start {
                    active.push(idx);
                } else {
                    ended[idx] = true;
                }
            };
            apply(start, idx);
            while let Some((_, s, i)) = it.next_if(|e| e.0 == pos) {
                apply(s, i);
            }
            while active.peek().is_some_and(|&i| ended[i]) {
                active.pop();
            }
            let winner = active.peek().copied();
            if winner == representative || matches!(pos, RawCut::AboveAll) {
                continue;
            }
            if let (Some(left), Some(right)) = (representative, winner)
                && equivalent(
                    values[left].as_ref().unwrap(),
                    values[right].as_ref().unwrap(),
                )
            {
                continue;
            }
            representative = winner;
            if let Some(index) = winner {
                uses[index] += 1;
            }
            changes.push((pos, winner));
        }
        Self::from_changes(changes.into_iter().map(|(pos, winner)| {
            let value = winner.map(|i| {
                uses[i] -= 1;
                if uses[i] == 0 {
                    values[i].take().unwrap()
                } else {
                    values[i].as_ref().unwrap().clone()
                }
            });
            (pos, value)
        }))
    }
}

impl<B: Boundaries, T> RawMap<B, T> {
    /// The general binary operation: one linear pass over both maps, including
    /// `(None, None)` gaps for crate-internal operations such as
    /// `ProductSet::complement`.
    #[allow(
        clippy::many_single_char_names,
        reason = "merge indices and operands, as in the kernel description"
    )]
    pub(crate) fn lift_with<U, W: PartialEq>(
        &self,
        o: &RawMap<B, U>,
        mut f: impl FnMut(Option<&T>, Option<&U>) -> Option<W>,
    ) -> RawMap<B, W> {
        let (ka, kb) = (&self.bounds, &o.bounds);
        let (la, lb) = (ka.len(), kb.len());
        let (mut i, mut j) = (0, 0);
        let mut out = Builder::<B, W>::new(f(self.vals[0].as_ref(), o.vals[0].as_ref()), la + lb);
        while i < la || j < lb {
            let ord = match (i < la, j < lb) {
                (true, true) => ka.get(i).cmp(&kb.get(j)),
                (true, false) => Ordering::Less,
                _ => Ordering::Greater,
            };
            let b = if ord == Ordering::Greater {
                kb.get(j)
            } else {
                ka.get(i)
            };
            if ord != Ordering::Greater {
                i += 1;
            }
            if ord != Ordering::Less {
                j += 1;
            }
            out.push_ref(b, f(self.vals[i].as_ref(), o.vals[j].as_ref()));
        }
        out.finish()
    }

    /// Three-way alignment over mapped segments; never invokes `f` on
    /// `(None, None)` gaps.
    pub(crate) fn align_with<U, W: PartialEq>(
        &self,
        o: &RawMap<B, U>,
        mut f: impl FnMut(frost_core::map_view::Aligned<&T, &U>) -> Option<W>,
    ) -> RawMap<B, W> {
        self.lift_with(o, |a, b| {
            frost_core::map_view::Aligned::from_options(a, b).and_then(&mut f)
        })
    }

    /// Fallible three-way alignment over mapped segments; never invokes `f` on
    /// `(None, None)` gaps and stops immediately on the first `Err`.
    #[allow(
        clippy::many_single_char_names,
        reason = "merge indices and operands, as in the kernel description"
    )]
    pub(crate) fn try_align_with<U, W: PartialEq, E>(
        &self,
        o: &RawMap<B, U>,
        mut f: impl FnMut(frost_core::map_view::Aligned<&T, &U>) -> Result<Option<W>, E>,
    ) -> Result<RawMap<B, W>, E> {
        let (ka, kb) = (&self.bounds, &o.bounds);
        let (la, lb) = (ka.len(), kb.len());
        let (mut i, mut j) = (0, 0);
        let init = match frost_core::map_view::Aligned::from_options(
            self.vals[0].as_ref(),
            o.vals[0].as_ref(),
        ) {
            Some(aligned) => f(aligned)?,
            None => None,
        };
        let mut out = Builder::<B, W>::new(init, la + lb);
        while i < la || j < lb {
            let ord = match (i < la, j < lb) {
                (true, true) => ka.get(i).cmp(&kb.get(j)),
                (true, false) => Ordering::Less,
                _ => Ordering::Greater,
            };
            let b = if ord == Ordering::Greater {
                kb.get(j)
            } else {
                ka.get(i)
            };
            if ord != Ordering::Greater {
                i += 1;
            }
            if ord != Ordering::Less {
                j += 1;
            }
            let val = match frost_core::map_view::Aligned::from_options(
                self.vals[i].as_ref(),
                o.vals[j].as_ref(),
            ) {
                Some(aligned) => f(aligned)?,
                None => None,
            };
            out.push_ref(b, val);
        }
        Ok(out.finish())
    }
}

impl<B: Boundaries, T: Clone + PartialEq> RawMap<B, T> {
    /// A set as a map: every member maps to `value`.
    pub(crate) fn from_set(set: &RawSet<B>, value: &T) -> Self {
        let mut inside = set.starts_inside;
        let mut out = Builder::<B, T>::new(inside.then(|| value.clone()), set.bounds.len());
        for i in 0..set.bounds.len() {
            inside = !inside;
            out.push_ref(set.bounds.get(i), inside.then(|| value.clone()));
        }
        out.finish()
    }

    /// `o` on top of `self`: where both map a value, `o` wins.
    #[must_use]
    pub(crate) fn overlay(&self, o: &Self) -> Self {
        self.lift_with(o, |a, b| b.or(a).cloned())
    }
    /// Union with aggregation on overlap.
    #[must_use]
    pub(crate) fn union_with(&self, o: &Self, mut f: impl FnMut(&T, &T) -> T) -> Self {
        self.lift_with(o, |a, b| match (a, b) {
            (Some(a), Some(b)) => Some(f(a, b)),
            (a, b) => a.or(b).cloned(),
        })
    }
    /// The part where both maps have a value, combined with `f`.
    pub(crate) fn intersection_with<U, W: PartialEq>(
        &self,
        o: &RawMap<B, U>,
        mut f: impl FnMut(&T, &U) -> W,
    ) -> RawMap<B, W> {
        self.lift_with(o, |a, b| Some(f(a?, b?)))
    }
    /// The entries cut down to `set`.
    #[must_use]
    pub(crate) fn restrict(&self, set: &RawSet<B>) -> Self {
        self.lift_with(&RawMap::from_set(set, &()), |a, b| b.and(a).cloned())
    }
    /// The entries with `set` removed.
    #[must_use]
    pub(crate) fn remove(&self, set: &RawSet<B>) -> Self {
        self.lift_with(&RawMap::from_set(set, &()), |a, b| {
            if b.is_some() { None } else { a.cloned() }
        })
    }

    /// Maps every value; neighbors that become equal are coalesced.
    pub(crate) fn map_values<W: PartialEq>(&self, mut f: impl FnMut(&T) -> W) -> RawMap<B, W> {
        let mut out = Builder::<B, W>::new(self.vals[0].as_ref().map(&mut f), self.bounds.len());
        for i in 0..self.bounds.len() {
            out.push_ref(self.bounds.get(i), self.vals[i + 1].as_ref().map(&mut f));
        }
        out.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frost_domain::__private::WithSideSlot;
    use frost_domain::Dense;

    type SideBitVec<I> = RawBoundaries<I, Dense>;

    /// Verifies `SideBitVec` across every length `0..=513` (spanning all `u64`
    /// word seams at 63/64/65, 127/128/129, 255/256/257, 511/512/513), checking
    /// side-bit round-trip, `segment_of` tie-breaking, and `PartialEq` parity.
    #[test]
    fn side_bit_vec_word_boundary_seams_0_to_513() {
        for n in 0usize..=513 {
            let mut items = Vec::with_capacity(n);
            let mut model: Vec<(u32, Side)> = Vec::with_capacity(n);
            for i in 0..n {
                // Use distinct words with alternating and seam-crossing sides,
                // plus paired `(w, Below)` / `(w, Above)` ties every 7 entries.
                let (word, side) = if i % 7 == 5 && i + 1 < n {
                    let w = u32::try_from(i * 2).unwrap();
                    (w, Side::Below)
                } else if i % 7 == 6 {
                    let w = u32::try_from((i - 1) * 2).unwrap();
                    (w, Side::Above)
                } else {
                    let w = u32::try_from(i * 2).unwrap();
                    let s = if (i ^ (i >> 6)) & 1 == 1 {
                        Side::Above
                    } else {
                        Side::Below
                    };
                    (w, s)
                };
                items.push(RawBoundary {
                    word,
                    side: WithSideSlot(side),
                });
                model.push((word, side));
            }
            let sb = SideBitVec::<u32>::pack(items);
            assert_eq!(sb.len(), n);
            assert_eq!(sb.sides.0.len(), n.div_ceil(64));
            for (i, &(w, s)) in model.iter().enumerate() {
                assert_eq!(
                    sb.get(i),
                    RawBoundaryRef { word: &w, side: s },
                    "mismatch at n={n}, i={i}"
                );
            }
            // Spot-check every seam and representative interior probes against linear oracle.
            let mut probes = vec![0u32, 1];
            for idx in [
                0usize,
                1,
                62,
                63,
                64,
                65,
                127,
                128,
                129,
                255,
                256,
                257,
                511,
                512,
                n.saturating_sub(1),
            ] {
                if idx < n {
                    let w = model[idx].0;
                    probes.push(w.saturating_sub(1));
                    probes.push(w);
                    probes.push(w + 1);
                }
            }
            for probe in probes {
                let want = model
                    .iter()
                    .filter(|&&(w, s)| w < probe || (w == probe && s == Side::Below))
                    .count();
                assert_eq!(
                    sb.segment_of(&probe),
                    want,
                    "segment_of mismatch at n={n}, probe={probe}"
                );
            }
            // Rebuilding via `push_ref` yields an identical `SideBitVec`.
            let copy = SideBitVec::<u32>::pack((0..n).map(|i| SideBitVec::<u32>::own(sb.get(i))));
            assert_eq!(sb, copy);
        }
    }
}
