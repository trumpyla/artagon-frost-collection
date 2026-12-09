//! Borrowed set algebra over strictly ascending slices.

use core::cmp::Ordering;
use core::fmt;
use core::iter::FusedIterator;

// Select the seeking kernel only for markedly different input cardinalities.
// This is a comparison-work heuristic, not a machine-specific crossover claim.
// The linear merge remains the kernel for similarly sized inputs.
const SEEK_RATIO: usize = 32;

#[derive(Clone, Copy)]
enum Strategy {
    Start,
    Merge,
    SeekLeft,
    SeekRight,
    Identical,
}

const fn seek_strategy(left: usize, right: usize) -> Strategy {
    if left == 0 || right == 0 {
        Strategy::Merge
    } else if left / SEEK_RATIO >= right {
        Strategy::SeekLeft
    } else if right / SEEK_RATIO >= left {
        Strategy::SeekRight
    } else {
        Strategy::Merge
    }
}

macro_rules! set_iterator {
    ($(#[$meta:meta])* $name:ident $(, $strategy:ident)?) => {
        $(#[$meta])*
        #[must_use = "iterators are lazy and do nothing unless consumed"]
        pub struct $name<'a, T> {
            left: &'a [T],
            right: &'a [T],
            $($strategy: Strategy,)?
        }

        impl<'a, T> $name<'a, T> {
            pub(crate) const fn new(left: &'a [T], right: &'a [T]) -> Self {
                Self {
                    left,
                    right,
                    $($strategy: Strategy::Start,)?
                }
            }
        }

        // The cursors borrow their elements; cloning a cursor never clones T.
        impl<T> Clone for $name<'_, T> {
            fn clone(&self) -> Self {
                Self {
                    left: self.left,
                    right: self.right,
                    $($strategy: self.$strategy,)?
                }
            }
        }

        impl<T> fmt::Debug for $name<'_, T> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name))
                    .field("left_remaining", &self.left.len())
                    .field("right_remaining", &self.right.len())
                    .finish()
            }
        }

        impl<T: Ord> FusedIterator for $name<'_, T> {}
    };
}

set_iterator! {
    /// Lazy ascending union of two frozen ordered sets.
    ///
    /// Equivalent members yield the left set's stored representative. The
    /// iterator allocates nothing and does not clone elements. Traversing all
    /// results uses O(n + m) comparisons and O(1) auxiliary storage.
    /// Its size hint is a bound, not an exact cardinality.
    SetUnion
}

set_iterator! {
    /// Lazy ascending intersection of two frozen ordered sets.
    ///
    /// Every result borrows the left set's stored representative. The iterator
    /// allocates nothing and does not clone elements. Traversing all results
    /// uses O(n + m) comparisons and O(1) auxiliary storage. Markedly skewed
    /// inputs use monotonic exponential searches through the larger slice.
    /// Its size hint is a bound, not an exact cardinality.
    SetIntersection, strategy
}

set_iterator! {
    /// Lazy ascending members present only in the left frozen ordered set.
    ///
    /// Results borrow the left set's stored representatives. The iterator
    /// allocates nothing and does not clone elements. Traversing all results
    /// uses O(n + m) comparisons and O(1) auxiliary storage. A much larger
    /// right operand is searched with monotonic exponential skips.
    /// Its size hint is a bound, not an exact cardinality.
    SetDifference, strategy
}

set_iterator! {
    /// Lazy ascending members present in exactly one of two frozen ordered sets.
    ///
    /// Results borrow the representative from the set containing that member.
    /// The iterator allocates nothing and does not clone elements. Traversing
    /// all results uses O(n + m) comparisons and O(1) auxiliary storage.
    /// Its size hint is a bound, not an exact cardinality.
    SetSymmetricDifference
}

fn take_first<'a, T>(items: &mut &'a [T]) -> Option<&'a T> {
    let (first, rest) = items.split_first()?;
    *items = rest;
    Some(first)
}

/// Skip a sorted prefix known to start below `target`.
///
/// Exponential bracketing makes the work logarithmic in the skipped distance;
/// the final binary search stays inside that bracket. The last-element check
/// handles an exhausted or entirely earlier slice without traversing it.
#[inline(never)]
fn skip_below<'a, T: Ord>(items: &'a [T], target: &T) -> &'a [T] {
    debug_assert!(!items.is_empty());
    if items
        .last()
        .is_none_or(|last| last.cmp(target) == Ordering::Less)
    {
        return &[];
    }
    let mut lower = 1;
    let mut upper = 1;
    while upper < items.len() && items[upper].cmp(target) == Ordering::Less {
        lower = upper + 1;
        upper = upper.saturating_mul(2).min(items.len());
    }
    let offset = items[lower..upper].partition_point(|item| item.cmp(target) == Ordering::Less);
    &items[lower + offset..]
}

// Consume the smaller input monotonically, searching only the still-unvisited
// suffix of the larger input. RETURN_LARGE preserves the left representative
// when the larger operand happens to be the left one.
#[inline]
fn next_seeking<'a, T: Ord, const RETURN_LARGE: bool>(
    small: &mut &'a [T],
    large: &mut &'a [T],
) -> Option<&'a T> {
    while let (Some(needle), Some(first)) = (small.first(), large.first()) {
        match first.cmp(needle) {
            Ordering::Less => *large = skip_below(large, needle),
            Ordering::Greater => *small = &small[1..],
            Ordering::Equal => {
                *small = &small[1..];
                let matched = take_first(large);
                return if RETURN_LARGE { matched } else { Some(needle) };
            }
        }
    }
    None
}

#[inline(never)]
fn intersection_len_seeking<T: Ord>(mut small: &[T], mut large: &[T]) -> usize {
    let mut count = 0;
    // Keep consecutive matches as cheap as the merge kernel: no per-match
    // iterator/helper call. Only a gap invokes the separate seeking routine.
    while let (Some(needle), Some(first)) = (small.first(), large.first()) {
        match needle.cmp(first) {
            Ordering::Less => small = &small[1..],
            Ordering::Greater => large = skip_below(large, needle),
            Ordering::Equal => {
                count += 1;
                small = &small[1..];
                large = &large[1..];
            }
        }
    }
    count
}

// Keep bulk merge traversal independent of the larger seeking branches. The
// callback is still statically specialized inside this one-call-per-fold
// kernel; strategy dispatch never enters its inner loop.
#[inline(never)]
fn intersection_fold_merge<'a, T: Ord, B, F>(
    mut left: &'a [T],
    mut right: &'a [T],
    mut accum: B,
    mut f: F,
) -> B
where
    F: FnMut(B, &'a T) -> B,
{
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        match a.cmp(b) {
            Ordering::Less => left = &left[1..],
            Ordering::Greater => right = &right[1..],
            Ordering::Equal => {
                accum = f(accum, a);
                left = &left[1..];
                right = &right[1..];
            }
        }
    }
    accum
}

impl<'a, T: Ord> Iterator for SetUnion<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        match (self.left.first(), self.right.first()) {
            (Some(left), Some(right)) => match left.cmp(right) {
                Ordering::Less => take_first(&mut self.left),
                Ordering::Greater => take_first(&mut self.right),
                Ordering::Equal => {
                    self.right = &self.right[1..];
                    take_first(&mut self.left)
                }
            },
            (Some(_), None) => take_first(&mut self.left),
            (None, Some(_)) => take_first(&mut self.right),
            (None, None) => None,
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (
            self.left.len().max(self.right.len()),
            self.left.len().checked_add(self.right.len()),
        )
    }

    fn count(self) -> usize {
        union_len(self.left, self.right)
    }

    // One merge loop, then each remaining tail as a plain slice traversal.
    // Comparisons and yielded references are those of repeated `next`.
    fn fold<B, F>(self, init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        let (mut left, mut right) = (self.left, self.right);
        let mut accum = init;
        while let (Some(a), Some(b)) = (left.first(), right.first()) {
            match a.cmp(b) {
                Ordering::Less => {
                    accum = f(accum, a);
                    left = &left[1..];
                }
                Ordering::Greater => {
                    accum = f(accum, b);
                    right = &right[1..];
                }
                Ordering::Equal => {
                    accum = f(accum, a);
                    left = &left[1..];
                    right = &right[1..];
                }
            }
        }
        let accum = left.iter().fold(accum, &mut f);
        right.iter().fold(accum, f)
    }
}

impl<'a, T: Ord> Iterator for SetIntersection<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if matches!(self.strategy, Strategy::Start) {
            if core::ptr::eq(self.left, self.right) {
                self.strategy = Strategy::Identical;
            } else if separated(self.left, self.right) {
                self.left = &[];
                self.right = &[];
                self.strategy = Strategy::Merge;
                return None;
            } else {
                self.strategy = seek_strategy(self.left.len(), self.right.len());
            }
        }
        match self.strategy {
            Strategy::Identical => {
                let next = take_first(&mut self.left);
                self.right = self.left;
                return next;
            }
            Strategy::SeekLeft => {
                return next_seeking::<T, true>(&mut self.right, &mut self.left);
            }
            Strategy::SeekRight => {
                return next_seeking::<T, false>(&mut self.left, &mut self.right);
            }
            Strategy::Start | Strategy::Merge => {}
        }
        while let (Some(left), Some(right)) = (self.left.first(), self.right.first()) {
            match left.cmp(right) {
                Ordering::Less => self.left = &self.left[1..],
                Ordering::Greater => self.right = &self.right[1..],
                Ordering::Equal => {
                    self.right = &self.right[1..];
                    return take_first(&mut self.left);
                }
            }
        }
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.left.len().min(self.right.len())))
    }

    fn count(self) -> usize {
        intersection_len(self.left, self.right)
    }

    // Adapters such as map(...).sum() delegate to fold. Select the kernel once
    // for the whole traversal, so they do not redispatch at every common item.
    fn fold<B, F>(self, init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        let mut left = self.left;
        let mut right = self.right;
        if core::ptr::eq(left, right) {
            return left.iter().fold(init, f);
        }
        if separated(left, right) {
            return init;
        }
        let mut accum = init;
        match seek_strategy(left.len(), right.len()) {
            Strategy::SeekLeft => {
                while let Some(item) = next_seeking::<T, true>(&mut right, &mut left) {
                    accum = f(accum, item);
                }
            }
            Strategy::SeekRight => {
                while let Some(item) = next_seeking::<T, false>(&mut left, &mut right) {
                    accum = f(accum, item);
                }
            }
            _ => return intersection_fold_merge(left, right, accum, f),
        }
        accum
    }
}

impl<'a, T: Ord> Iterator for SetDifference<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if matches!(self.strategy, Strategy::Start) {
            if core::ptr::eq(self.left, self.right) {
                self.left = &[];
                self.right = &[];
            } else if separated(self.left, self.right) {
                self.right = &[];
            }
            self.strategy = seek_strategy(self.left.len(), self.right.len());
        }
        if matches!(self.strategy, Strategy::SeekRight) {
            while let (Some(left), Some(right)) = (self.left.first(), self.right.first()) {
                match left.cmp(right) {
                    Ordering::Less => return take_first(&mut self.left),
                    Ordering::Greater => self.right = skip_below(self.right, left),
                    Ordering::Equal => {
                        self.left = &self.left[1..];
                        self.right = &self.right[1..];
                    }
                }
            }
            return take_first(&mut self.left);
        }
        while let (Some(left), Some(right)) = (self.left.first(), self.right.first()) {
            match left.cmp(right) {
                Ordering::Less => return take_first(&mut self.left),
                Ordering::Greater => self.right = &self.right[1..],
                Ordering::Equal => {
                    self.left = &self.left[1..];
                    self.right = &self.right[1..];
                }
            }
        }
        take_first(&mut self.left)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (
            self.left.len().saturating_sub(self.right.len()),
            Some(self.left.len()),
        )
    }

    fn count(self) -> usize {
        difference_len(self.left, self.right)
    }

    // Select the kernel once, as `next` does on its first call, then yield the
    // left tail as a plain slice traversal.
    fn fold<B, F>(self, init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        let (mut left, mut right) = (self.left, self.right);
        let mut strategy = self.strategy;
        if matches!(strategy, Strategy::Start) {
            if core::ptr::eq(left, right) {
                return init;
            }
            if separated(left, right) {
                right = &[];
            }
            strategy = seek_strategy(left.len(), right.len());
        }
        let seek = matches!(strategy, Strategy::SeekRight);
        let mut accum = init;
        while let (Some(a), Some(b)) = (left.first(), right.first()) {
            match a.cmp(b) {
                Ordering::Less => {
                    accum = f(accum, a);
                    left = &left[1..];
                }
                Ordering::Greater => {
                    right = if seek {
                        skip_below(right, a)
                    } else {
                        &right[1..]
                    };
                }
                Ordering::Equal => {
                    left = &left[1..];
                    right = &right[1..];
                }
            }
        }
        left.iter().fold(accum, f)
    }
}

impl<'a, T: Ord> Iterator for SetSymmetricDifference<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        while let (Some(left), Some(right)) = (self.left.first(), self.right.first()) {
            match left.cmp(right) {
                Ordering::Less => return take_first(&mut self.left),
                Ordering::Greater => return take_first(&mut self.right),
                Ordering::Equal => {
                    self.left = &self.left[1..];
                    self.right = &self.right[1..];
                }
            }
        }
        take_first(&mut self.left).or_else(|| take_first(&mut self.right))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (
            self.left.len().abs_diff(self.right.len()),
            self.left.len().checked_add(self.right.len()),
        )
    }

    fn count(self) -> usize {
        symmetric_difference_len(self.left, self.right)
    }

    // One merge loop, then each remaining tail as a plain slice traversal.
    fn fold<B, F>(self, init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        let (mut left, mut right) = (self.left, self.right);
        let mut accum = init;
        while let (Some(a), Some(b)) = (left.first(), right.first()) {
            match a.cmp(b) {
                Ordering::Less => {
                    accum = f(accum, a);
                    left = &left[1..];
                }
                Ordering::Greater => {
                    accum = f(accum, b);
                    right = &right[1..];
                }
                Ordering::Equal => {
                    left = &left[1..];
                    right = &right[1..];
                }
            }
        }
        let accum = left.iter().fold(accum, &mut f);
        right.iter().fold(accum, f)
    }
}

/// Empty sets or nonoverlapping endpoint ranges cannot intersect.
fn separated<T: Ord>(left: &[T], right: &[T]) -> bool {
    match (left.first(), left.last(), right.first(), right.last()) {
        (Some(left_first), Some(left_last), Some(right_first), Some(right_last)) => {
            left_last.cmp(right_first) == Ordering::Less
                || right_last.cmp(left_first) == Ordering::Less
        }
        _ => true,
    }
}

pub(crate) fn intersection_len<T: Ord>(left: &[T], right: &[T]) -> usize {
    if core::ptr::eq(left, right) {
        return left.len();
    }
    if separated(left, right) {
        return 0;
    }
    match seek_strategy(left.len(), right.len()) {
        Strategy::SeekLeft => intersection_len_seeking(right, left),
        Strategy::SeekRight => intersection_len_seeking(left, right),
        _ => intersection_len_merge(left, right),
    }
}

// Keep the balanced loop simple and available for caller optimization. The
// separate non-inlined seeking kernel keeps search machinery out of this path.
#[inline]
fn intersection_len_merge<T: Ord>(mut left: &[T], mut right: &[T]) -> usize {
    let mut common = 0;
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        match a.cmp(b) {
            Ordering::Less => left = &left[1..],
            Ordering::Greater => right = &right[1..],
            Ordering::Equal => {
                // At most min(original_left.len(), original_right.len()) hits.
                common += 1;
                left = &left[1..];
                right = &right[1..];
            }
        }
    }
    common
}

pub(crate) fn union_len<T: Ord>(left: &[T], right: &[T]) -> usize {
    let common = intersection_len(left, right);
    left.len()
        .checked_add(right.len() - common)
        .expect("set cardinality exceeds usize::MAX")
}

pub(crate) fn difference_len<T: Ord>(left: &[T], right: &[T]) -> usize {
    left.len() - intersection_len(left, right)
}

pub(crate) fn symmetric_difference_len<T: Ord>(left: &[T], right: &[T]) -> usize {
    let common = intersection_len(left, right);
    (left.len() - common)
        .checked_add(right.len() - common)
        .expect("set cardinality exceeds usize::MAX")
}

pub(crate) fn is_disjoint<'a, T: Ord>(mut left: &'a [T], mut right: &'a [T]) -> bool {
    if core::ptr::eq(left, right) {
        return left.is_empty();
    }
    if separated(left, right) {
        return true;
    }
    match seek_strategy(left.len(), right.len()) {
        Strategy::SeekLeft => return next_seeking::<T, false>(&mut right, &mut left).is_none(),
        Strategy::SeekRight => return next_seeking::<T, false>(&mut left, &mut right).is_none(),
        _ => {}
    }
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        match a.cmp(b) {
            Ordering::Less => left = &left[1..],
            Ordering::Greater => right = &right[1..],
            Ordering::Equal => return false,
        }
    }
    true
}

pub(crate) fn is_subset<T: Ord>(mut left: &[T], mut right: &[T]) -> bool {
    if left.is_empty() {
        return true;
    }
    if core::ptr::eq(left, right) {
        return true;
    }
    if left.len() > right.len()
        || left.first().cmp(&right.first()) == Ordering::Less
        || left.last().cmp(&right.last()) == Ordering::Greater
    {
        return false;
    }
    if matches!(seek_strategy(left.len(), right.len()), Strategy::SeekRight) {
        for needle in left {
            let Some(first) = right.first() else {
                return false;
            };
            match first.cmp(needle) {
                Ordering::Less => {
                    right = skip_below(right, needle);
                    if right
                        .first()
                        .is_none_or(|candidate| candidate.cmp(needle) != Ordering::Equal)
                    {
                        return false;
                    }
                }
                Ordering::Greater => return false,
                Ordering::Equal => {}
            }
            right = &right[1..];
        }
        return true;
    }
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        match a.cmp(b) {
            Ordering::Less => return false,
            Ordering::Greater => right = &right[1..],
            Ordering::Equal => {
                left = &left[1..];
                right = &right[1..];
            }
        }
        // Every remaining left element needs a distinct remaining right match.
        if left.len() > right.len() {
            return false;
        }
    }
    left.is_empty()
}

#[cfg(test)]
mod tests {
    //! Exact-result and comparison-count tests for the set kernels.
    //!
    //! `Counted` counts every `Ord::cmp` call, so kernel selection, early
    //! exits and galloping are observable even where results coincide.
    extern crate std;

    use core::cell::Cell;
    use core::cmp::Ordering;
    use std::collections::BTreeSet;
    use std::format;
    use std::vec::Vec;

    use super::{
        SEEK_RATIO, SetDifference, SetIntersection, SetSymmetricDifference, SetUnion, Strategy,
        difference_len, intersection_len, intersection_len_seeking, is_disjoint, is_subset,
        next_seeking, seek_strategy, separated, skip_below, symmetric_difference_len, union_len,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Side {
        Left,
        Right,
    }

    /// Element ordered by `value` that counts its `cmp` calls and records the
    /// input it was stored in.
    #[derive(Clone, Copy, Debug)]
    struct Counted<'c> {
        value: u32,
        side: Side,
        calls: &'c Cell<usize>,
    }

    impl PartialEq for Counted<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.cmp(other) == Ordering::Equal
        }
    }

    impl Eq for Counted<'_> {}

    impl PartialOrd for Counted<'_> {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for Counted<'_> {
        fn cmp(&self, other: &Self) -> Ordering {
            self.calls.set(self.calls.get() + 1);
            self.value.cmp(&other.value)
        }
    }

    fn make<'c>(values: &[u32], side: Side, calls: &'c Cell<usize>) -> Vec<Counted<'c>> {
        assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
        values
            .iter()
            .map(|&value| Counted { value, side, calls })
            .collect()
    }

    fn range(start: u32, end: u32, step: u32) -> Vec<u32> {
        (start..end)
            .step_by(usize::try_from(step).expect("step fits usize"))
            .collect()
    }

    /// Returns and resets the comparison count.
    fn take(calls: &Cell<usize>) -> usize {
        calls.replace(0)
    }

    fn pairs<'a, 'c: 'a>(iter: impl Iterator<Item = &'a Counted<'c>>) -> Vec<(u32, Side)> {
        iter.map(|item| (item.value, item.side)).collect()
    }

    fn ceil_log2(n: usize) -> usize {
        assert!(n > 0);
        usize::try_from((n - 1).bit_width()).expect("bit count fits usize")
    }

    #[derive(Clone, Copy, Debug)]
    enum Op {
        Union,
        Intersection,
        Difference,
        SymmetricDifference,
    }

    /// Independent `BTreeSet` oracle, with the side whose representative
    /// each operation yields.
    fn oracle(op: Op, left: &[u32], right: &[u32]) -> Vec<(u32, Side)> {
        let l: BTreeSet<u32> = left.iter().copied().collect();
        let r: BTreeSet<u32> = right.iter().copied().collect();
        l.union(&r)
            .filter_map(|&value| {
                let (in_l, in_r) = (l.contains(&value), r.contains(&value));
                let keep = match op {
                    Op::Union => true,
                    Op::Intersection => in_l && in_r,
                    Op::Difference => in_l && !in_r,
                    Op::SymmetricDifference => in_l != in_r,
                };
                keep.then_some((value, if in_l { Side::Left } else { Side::Right }))
            })
            .collect()
    }

    /// Checks `next`, `count`, `fold`, `Clone` and `size_hint` from every
    /// (or a sample of every) partially consumed state.
    fn check_iterator<'a, 'c: 'a, I>(
        fresh: impl Fn() -> I,
        expected: &[(u32, Side)],
        formula: impl Fn(&I) -> (usize, Option<usize>),
    ) where
        I: Iterator<Item = &'a Counted<'c>> + Clone,
    {
        assert_eq!(pairs(fresh()), expected, "next");
        assert_eq!(fresh().count(), expected.len(), "count");
        let folded = fresh().fold(Vec::new(), |mut acc, item| {
            acc.push((item.value, item.side));
            acc
        });
        assert_eq!(folded, expected, "fold");

        let n = expected.len();
        let steps: Vec<usize> = if n <= 80 {
            (0..=n).collect()
        } else {
            [0, 1, 2, n / 2, n - 1, n].into()
        };
        for consumed in steps {
            let mut iter = fresh();
            for (step, want) in expected[..consumed].iter().enumerate() {
                let got = iter.next().expect("iterator ended early");
                assert_eq!((got.value, got.side), *want, "item {step}");
            }
            let rest = &expected[consumed..];
            let (lower, upper) = iter.size_hint();
            assert_eq!((lower, upper), formula(&iter), "size_hint after {consumed}");
            assert!(lower <= rest.len(), "lower bound after {consumed}");
            assert!(upper.is_some_and(|upper| rest.len() <= upper));
            assert_eq!(iter.clone().count(), rest.len(), "count after {consumed}");
            let folded_rest = iter.clone().fold(Vec::new(), |mut acc, item| {
                acc.push((item.value, item.side));
                acc
            });
            assert_eq!(folded_rest, rest, "fold after {consumed}");
            assert_eq!(pairs(iter.by_ref()), rest, "next after {consumed}");
            assert!(iter.next().is_none(), "fused after {consumed}");
            assert_eq!(iter.size_hint(), formula(&iter), "size_hint when done");
        }
    }

    fn cases() -> Vec<(Vec<u32>, Vec<u32>)> {
        std::vec![
            (Vec::new(), Vec::new()),
            (Vec::new(), [1, 2, 3].into()),
            ([1, 2, 3].into(), Vec::new()),
            ([1, 2, 3].into(), [1, 2, 3].into()),
            (range(0, 40, 2), range(1, 40, 2)),
            (range(0, 10, 1), range(20, 30, 1)),
            (range(20, 30, 1), range(0, 10, 1)),
            ([1, 2, 3].into(), [3, 4, 5].into()),
            ([3, 4, 5].into(), [1, 2, 3].into()),
            ([1, 2, 3, 4, 5].into(), [2, 3, 4, 5, 6, 7, 8].into()),
            ([1, 5, 9].into(), [0, 1, 2, 5, 6, 9, 10].into()),
            // Skewed: SeekRight (small left) and SeekLeft (small right).
            ([0, 3, 64, 65, 500, 1023].into(), range(0, 1024, 1)),
            (range(0, 1024, 1), [0, 3, 64, 65, 500, 1023].into()),
            ([5, 7, 2001, 4001].into(), range(0, 2048, 2)),
            (range(0, 2048, 2), [5, 7, 2001, 4001].into()),
            ([1, 3, 5].into(), range(0, 1024, 2)),
            (range(0, 1024, 2), [1, 3, 5].into()),
            ([2000, 2046].into(), range(0, 2048, 2)),
            // Exactly at and just below the seek ratio.
            ([16].into(), range(0, 32, 1)),
            ([16].into(), range(0, 31, 1)),
            (range(0, 64, 1), [7, 40].into()),
            (range(0, 63, 1), [7, 40].into()),
        ]
    }

    #[test]
    fn seek_strategy_selects_kernels_at_exact_ratio_boundaries() {
        assert_eq!(SEEK_RATIO, 32);
        let merge = |l, r| matches!(seek_strategy(l, r), Strategy::Merge);
        let seek_left = |l, r| matches!(seek_strategy(l, r), Strategy::SeekLeft);
        let seek_right = |l, r| matches!(seek_strategy(l, r), Strategy::SeekRight);

        for (l, r) in [(0, 0), (0, 1), (1, 0), (0, 31), (0, 32), (0, 33), (33, 0)] {
            assert!(merge(l, r), "empty side ({l}, {r}) must merge");
        }
        for n in [1, 2, 31, 32, 33, 1000] {
            assert!(merge(n, n), "equal sizes {n} must merge");
        }
        for (small, large, seeks) in [
            (1, 31, false),
            (1, 32, true),
            (1, 33, true),
            (2, 63, false),
            (2, 64, true),
            (2, 65, true),
            (3, 95, false),
            (3, 96, true),
            (31, 992, true),
            (31, 991, false),
        ] {
            assert_eq!(seek_right(small, large), seeks, "({small}, {large})");
            assert_eq!(seek_left(large, small), seeks, "({large}, {small})");
            assert!(!seek_left(small, large), "small left never seeks left");
            assert!(!seek_right(large, small), "small right never seeks right");
            assert_eq!(merge(small, large), !seeks);
            assert_eq!(merge(large, small), !seeks);
        }
    }

    /// Model of `skip_below`: the returned start index and its exact number
    /// of comparisons, with `partition_point` probes counted directly.
    fn skip_below_model(values: &[u32], target: u32) -> (usize, usize) {
        let len = values.len();
        let mut comparisons = 1;
        if values[len - 1] < target {
            return (len, comparisons);
        }
        let (mut lower, mut upper) = (1, 1);
        while upper < len {
            comparisons += 1;
            if values[upper] >= target {
                break;
            }
            lower = upper + 1;
            upper = (upper * 2).min(len);
        }
        let mut probes = 0;
        let offset = values[lower..upper].partition_point(|&value| {
            probes += 1;
            value < target
        });
        (lower + offset, comparisons + probes)
    }

    #[test]
    fn skip_below_returns_the_first_not_below_suffix_with_galloping_cost() {
        let calls = Cell::new(0);
        for len in [1_u32, 2, 3, 5, 7, 16, 17, 31, 32, 33, 64, 100, 128] {
            let values = range(10, 10 + 2 * len, 2);
            let items = make(&values, Side::Left, &calls);
            let first = values[0];
            let last = values[values.len() - 1];
            // Precondition: items[0] < target. Cover every equal and
            // in-between target and two past the end.
            for target in first + 1..=last + 2 {
                let probe = Counted {
                    value: target,
                    side: Side::Right,
                    calls: &calls,
                };
                take(&calls);
                let rest = skip_below(&items, &probe);
                let cost = take(&calls);

                let start = values.partition_point(|&value| value < target);
                assert_eq!(
                    rest.len(),
                    values.len() - start,
                    "len {len} target {target}"
                );
                if let Some(head) = rest.first() {
                    // A nonempty result is a suffix of `items`.
                    assert!(core::ptr::eq(
                        rest.as_ptr_range().end,
                        items.as_ptr_range().end
                    ));
                    assert_eq!(head.value, values[start]);
                }

                let (model_start, model_cost) = skip_below_model(&values, target);
                assert_eq!(model_start, start);
                assert_eq!(cost, model_cost, "cost: len {len} target {target}");
                let ceiling = 2 * ceil_log2(values.len().max(2)) + 2;
                assert!(cost <= ceiling, "cost {cost} > {ceiling} for len {len}");
            }
        }
    }

    #[test]
    fn skip_below_gallops_far_below_linear_cost() {
        let calls = Cell::new(0);
        for len in [16_u32, 32, 64, 1024] {
            let values = range(0, len, 1);
            let items = make(&values, Side::Left, &calls);
            let len_usize = usize::try_from(len).expect("len fits usize");
            for target in [len - 1, len - 2, len * 3 / 4] {
                let probe = Counted {
                    value: target,
                    side: Side::Right,
                    calls: &calls,
                };
                take(&calls);
                let rest = skip_below(&items, &probe);
                let cost = take(&calls);
                let skipped = len_usize - rest.len();
                assert_eq!(skipped, usize::try_from(target).expect("fits"));
                // A linear scan would compare `skipped + 1` items.
                assert!(
                    cost <= 2 * ceil_log2(len_usize) + 2 && cost < skipped,
                    "len {len} target {target}: cost {cost}, linear {}",
                    skipped + 1
                );
            }
        }
    }

    #[test]
    fn skip_below_exact_small_costs() {
        let calls = Cell::new(0);
        let items = make(&[0, 1, 2, 3], Side::Left, &calls);
        let probe = |value| Counted {
            value,
            side: Side::Right,
            calls: &calls,
        };
        // last check, items[1] < 2, items[2] == 2 stops; empty bracket.
        take(&calls);
        assert_eq!(skip_below(&items, &probe(2)).len(), 2);
        assert_eq!(take(&calls), 3);
        // Target above the last element: one comparison.
        assert_eq!(skip_below(&items, &probe(9)).len(), 0);
        assert_eq!(take(&calls), 1);
        // Target equal to the last element.
        assert_eq!(skip_below(&items, &probe(3)).len(), 1);
        assert_eq!(take(&calls), 4);
        // Single element below target.
        let single = make(&[4], Side::Left, &calls);
        take(&calls);
        assert_eq!(skip_below(&single, &probe(5)).len(), 0);
        assert_eq!(take(&calls), 1);
    }

    #[test]
    fn next_seeking_yields_matches_with_the_requested_representative() {
        let calls = Cell::new(0);
        let small_values = [1, 2, 3, 5, 9, 30];
        let large_values = range(3, 20, 1);
        let small_items = make(&small_values, Side::Right, &calls);
        let large_items = make(&large_values, Side::Left, &calls);

        for return_large in [false, true] {
            let mut small: &[Counted<'_>] = &small_items;
            let mut large: &[Counted<'_>] = &large_items;
            let mut seen = Vec::new();
            loop {
                let next = if return_large {
                    next_seeking::<_, true>(&mut small, &mut large)
                } else {
                    next_seeking::<_, false>(&mut small, &mut large)
                };
                let Some(item) = next else { break };
                seen.push((item.value, item.side));
            }
            let side = if return_large {
                Side::Left
            } else {
                Side::Right
            };
            assert_eq!(seen, [(3, side), (5, side), (9, side)]);
            // 30 exceeds the last large element: large is exhausted, and
            // the needle stays unconsumed.
            assert_eq!(large.len(), 0);
            assert_eq!(small.len(), 1);
            assert_eq!(small[0].value, 30);
        }

        // Empty inputs return None without comparing.
        let mut empty: &[Counted<'_>] = &[];
        let mut large: &[Counted<'_>] = &large_items;
        take(&calls);
        assert!(next_seeking::<_, false>(&mut empty, &mut large).is_none());
        let mut small: &[Counted<'_>] = &small_items;
        assert!(next_seeking::<_, true>(&mut small, &mut empty).is_none());
        assert_eq!(take(&calls), 0);
        assert_eq!(small.len(), small_items.len());
        assert_eq!(large.len(), large_items.len());
    }

    #[test]
    fn intersection_len_seeking_counts_hits_misses_and_boundaries() {
        let calls = Cell::new(0);
        let large_values = range(0, 1024, 2);
        let large = make(&large_values, Side::Left, &calls);
        for (small_values, expected) in [
            (Vec::new(), 0),
            (Vec::from([0]), 1),
            (Vec::from([1]), 0),
            (Vec::from([1022]), 1),
            (Vec::from([1023]), 0),
            (Vec::from([5000]), 0),
            (Vec::from([0, 2, 4, 6]), 4),
            (Vec::from([0, 1, 2, 3, 500, 501, 1022, 1023, 5000]), 4),
            (Vec::from([7, 9, 11]), 0),
        ] {
            let small = make(&small_values, Side::Right, &calls);
            take(&calls);
            assert_eq!(
                intersection_len_seeking(&small, &large),
                expected,
                "{small_values:?}"
            );
            let cost = take(&calls);
            let ceiling = small_values.len() * (2 * ceil_log2(large.len()) + 4);
            assert!(cost <= ceiling, "{small_values:?}: cost {cost} > {ceiling}");
        }
        assert_eq!(intersection_len_seeking(&large, &[]), 0);

        // Exact cost: needle 2 vs 0, then skip (last, items[1], items[2]),
        // then the match.
        let small = make(&[2], Side::Right, &calls);
        let four = make(&[0, 1, 2, 3], Side::Left, &calls);
        take(&calls);
        assert_eq!(intersection_len_seeking(&small, &four), 1);
        assert_eq!(take(&calls), 5);
    }

    #[test]
    fn separated_detects_disjoint_ranges_with_minimal_comparisons() {
        let calls = Cell::new(0);
        let set = |values: &[u32]| make(values, Side::Left, &calls);
        let cases: [(&[u32], &[u32], bool, usize); 10] = [
            (&[], &[], true, 0),
            (&[], &[1, 2], true, 0),
            (&[1, 2], &[], true, 0),
            (&[1, 2, 3], &[4, 5], true, 1),
            (&[1, 2, 3], &[3, 4], false, 2),
            (&[5, 6], &[1, 4], true, 2),
            (&[5, 6], &[1, 5], false, 2),
            (&[1, 5], &[3, 9], false, 2),
            (&[1, 9], &[3, 5], false, 2),
            (&[4], &[4], false, 2),
        ];
        for (left, right, expected, cost) in cases {
            let (l, r) = (set(left), set(right));
            take(&calls);
            assert_eq!(separated(&l, &r), expected, "{left:?} {right:?}");
            assert_eq!(take(&calls), cost, "cost {left:?} {right:?}");
        }
    }

    #[test]
    fn length_kernels_match_the_oracle_for_every_case() {
        let calls = Cell::new(0);
        for (left_values, right_values) in cases() {
            let left = make(&left_values, Side::Left, &calls);
            let right = make(&right_values, Side::Right, &calls);
            let common = oracle(Op::Intersection, &left_values, &right_values).len();
            let label = format!("{left_values:?} / {right_values:?}");
            assert_eq!(intersection_len(&left, &right), common, "{label}");
            assert_eq!(intersection_len(&right, &left), common, "{label}");
            assert_eq!(
                union_len(&left, &right),
                oracle(Op::Union, &left_values, &right_values).len(),
                "{label}"
            );
            assert_eq!(
                difference_len(&left, &right),
                oracle(Op::Difference, &left_values, &right_values).len(),
                "{label}"
            );
            assert_eq!(
                difference_len(&right, &left),
                oracle(Op::Difference, &right_values, &left_values).len(),
                "{label}"
            );
            assert_eq!(
                symmetric_difference_len(&left, &right),
                oracle(Op::SymmetricDifference, &left_values, &right_values).len(),
                "{label}"
            );
            assert_eq!(is_disjoint(&left, &right), common == 0, "{label}");
            assert_eq!(is_disjoint(&right, &left), common == 0, "{label}");
            assert_eq!(
                is_subset(&left, &right),
                common == left_values.len(),
                "{label}"
            );
            assert_eq!(
                is_subset(&right, &left),
                common == right_values.len(),
                "{label}"
            );
        }
    }

    #[test]
    fn identical_slices_take_the_zero_comparison_path() {
        let calls = Cell::new(0);
        let items = make(&range(0, 50, 1), Side::Left, &calls);
        let empty: &[Counted<'_>] = &items[..0];
        take(&calls);
        assert_eq!(intersection_len(&items, &items), 50);
        assert_eq!(union_len(&items, &items), 50);
        assert_eq!(difference_len(&items, &items), 0);
        assert_eq!(symmetric_difference_len(&items, &items), 0);
        assert!(!is_disjoint(&items, &items));
        assert!(is_disjoint(empty, empty));
        assert!(is_subset(&items, &items));
        assert_eq!(SetIntersection::new(&items, &items).count(), 50);
        assert_eq!(
            SetIntersection::new(&items, &items).fold(0, |n, _| n + 1),
            50
        );
        let mut iter = SetIntersection::new(&items, &items);
        assert_eq!(iter.next().map(|item| item.value), Some(0));
        assert_eq!(iter.size_hint(), (0, Some(49)));
        assert_eq!(iter.by_ref().count(), 49);
        assert_eq!(SetDifference::new(&items, &items).next(), None);
        assert_eq!(SetDifference::new(&items, &items).fold(0, |n, _| n + 1), 0);
        assert_eq!(take(&calls), 0, "identical inputs compare nothing");
    }

    #[test]
    fn separated_inputs_exit_after_the_endpoint_check() {
        let calls = Cell::new(0);
        let low = make(&range(0, 64, 1), Side::Left, &calls);
        let high = make(&range(1000, 1064, 1), Side::Right, &calls);
        for (left, right, cost) in [(&low, &high, 1), (&high, &low, 2)] {
            take(&calls);
            assert_eq!(intersection_len(left, right), 0);
            assert_eq!(take(&calls), cost);
            assert!(is_disjoint(left, right));
            assert_eq!(take(&calls), cost);
            assert_eq!(SetIntersection::new(left, right).next(), None);
            assert_eq!(take(&calls), cost);
            assert_eq!(SetIntersection::new(left, right).fold(0, |n, _| n + 1), 0);
            assert_eq!(take(&calls), cost);
            // The difference keeps every left element with one check.
            assert_eq!(SetDifference::new(left, right).fold(0, |n, _| n + 1), 64);
            assert_eq!(take(&calls), cost);
            assert_eq!(SetDifference::new(left, right).by_ref().count(), 64);
            take(&calls);
            let mut iter = SetDifference::new(left, right);
            assert_eq!(
                iter.by_ref().map(|item| item.value).nth(63),
                Some(left[63].value)
            );
            assert_eq!(take(&calls), cost);
            assert_eq!(iter.right.len(), 0);
        }
        // Separated sets are never subsets of one another.
        take(&calls);
        assert!(!is_subset(&low, &high));
        assert_eq!(take(&calls), 1, "first-element check rejects");
        assert!(!is_subset(&high, &low));
        assert_eq!(take(&calls), 2, "last-element check rejects");
    }

    #[test]
    fn skewed_inputs_use_seeking_kernels_with_logarithmic_cost() {
        let calls = Cell::new(0);
        let large_values = range(0, 2048, 2);
        let large = make(&large_values, Side::Left, &calls);
        let small_values: [u32; 4] = [6, 999, 1000, 2046];
        let small = make(&small_values, Side::Right, &calls);
        let large_right = make(&large_values, Side::Right, &calls);
        let small_left = make(&small_values, Side::Left, &calls);
        let ceiling = small_values.len() * (2 * ceil_log2(large.len()) + 4) + 4;

        // SeekRight: small left. SeekLeft: small right.
        for (left, right) in [(&small_left, &large_right), (&large, &small)] {
            take(&calls);
            assert_eq!(intersection_len(left, right), 3);
            let cost = take(&calls);
            assert!(cost <= ceiling, "intersection_len cost {cost} > {ceiling}");

            assert!(!is_disjoint(left, right));
            let cost = take(&calls);
            assert!(cost <= ceiling, "is_disjoint cost {cost} > {ceiling}");

            let items = pairs(SetIntersection::new(left, right));
            assert_eq!(
                items,
                [(6, Side::Left), (1000, Side::Left), (2046, Side::Left)]
            );
            let cost = take(&calls);
            assert!(cost <= ceiling, "intersection next cost {cost} > {ceiling}");

            let folded = SetIntersection::new(left, right).fold(Vec::new(), |mut acc, item| {
                acc.push((item.value, item.side));
                acc
            });
            assert_eq!(folded, items);
            let cost = take(&calls);
            assert!(cost <= ceiling, "intersection fold cost {cost} > {ceiling}");
        }

        // Disjoint skewed inputs (odd needles in even values).
        let odd = make(&[5, 999, 2045], Side::Right, &calls);
        for (left, right) in [(&odd[..], &large[..]), (&large[..], &odd[..])] {
            take(&calls);
            assert!(is_disjoint(left, right));
            assert_eq!(intersection_len(left, right), 0);
            let cost = take(&calls);
            assert!(cost <= 2 * ceiling, "disjoint seek cost {cost}");
        }

        // SetDifference with a much larger right operand seeks too.
        take(&calls);
        let diff = pairs(SetDifference::new(&small_left, &large_right));
        assert_eq!(diff, [(999, Side::Left)]);
        let cost = take(&calls);
        assert!(cost <= ceiling, "difference next cost {cost} > {ceiling}");
        let folded = SetDifference::new(&small_left, &large_right).fold(0, |n, _| n + 1);
        assert_eq!(folded, 1);
        let cost = take(&calls);
        assert!(cost <= ceiling, "difference fold cost {cost} > {ceiling}");

        // Subset checks against a much larger right operand.
        let subset = make(&[0, 6, 1000, 2046], Side::Left, &calls);
        take(&calls);
        assert!(is_subset(&subset, &large_right));
        let cost = take(&calls);
        assert!(cost <= ceiling, "subset hit cost {cost} > {ceiling}");
        assert!(!is_subset(&small_left, &large_right));
        let cost = take(&calls);
        assert!(cost <= ceiling, "subset miss cost {cost} > {ceiling}");
    }

    #[test]
    fn is_subset_covers_every_rejection_branch() {
        let calls = Cell::new(0);
        let set = |values: &[u32]| make(values, Side::Left, &calls);
        let evens = set(&range(0, 2048, 2));
        let cases: [(&[u32], bool); 9] = [
            (&[], true),
            (&[0], true),
            (&[2046], true),
            (&[0, 2, 4, 1000, 2046], true),
            (&[4, 5], false),
            (&[4, 501, 2046], false),
            (&[1, 2], false),
            (&[2046, 2047], false),
            (&[3, 2046], false),
        ];
        for (left_values, expected) in cases {
            let left = set(left_values);
            assert_eq!(is_subset(&left, &evens), expected, "{left_values:?}");
        }
        assert!(is_subset(&set(&[]), &set(&[])));
        assert!(is_subset(&set(&[]), &set(&[1])));
        assert!(!is_subset(&set(&[1]), &set(&[])));
        assert!(!is_subset(&set(&[1, 2, 3]), &set(&[1, 2])));
        assert!(is_subset(&set(&[1, 2, 3]), &set(&[1, 2, 3])));
        assert!(!is_subset(&set(&[1, 2, 4]), &set(&[1, 2, 3])));
        assert!(!is_subset(&set(&[2, 3]), &set(&[1, 2, 4])));
    }

    #[test]
    fn is_subset_merge_prunes_when_too_few_right_elements_remain() {
        let calls = Cell::new(0);
        let left = make(&[0, 7, 8, 9], Side::Left, &calls);
        let right = make(&[0, 1, 2, 3, 4, 5, 9], Side::Right, &calls);
        take(&calls);
        assert!(!is_subset(&left, &right));
        // First and last checks, the 0 match, then 7 against 1, 2, 3, 4:
        // after 4, three left elements face two right elements.
        assert_eq!(take(&calls), 7);

        let left = make(&[1, 2, 3], Side::Left, &calls);
        let right = make(&[1, 2, 3, 4], Side::Right, &calls);
        take(&calls);
        assert!(is_subset(&left, &right));
        assert_eq!(take(&calls), 5);
    }

    #[test]
    fn merge_kernels_have_exact_linear_costs() {
        let calls = Cell::new(0);
        let left = make(&[1, 2, 4, 6], Side::Left, &calls);
        let right = make(&[2, 3, 4, 7], Side::Right, &calls);
        take(&calls);
        // separated (2) + merge: 1<2, 2=2, 4>3, 4=4, 6<7.
        assert_eq!(intersection_len(&left, &right), 2);
        assert_eq!(take(&calls), 7);
        // separated (2) + merge until the first equality: 1<2, 2=2.
        assert!(!is_disjoint(&left, &right));
        assert_eq!(take(&calls), 4);

        let left = make(&[1, 3, 5], Side::Left, &calls);
        let right = make(&[2, 4, 6], Side::Right, &calls);
        take(&calls);
        assert!(is_disjoint(&left, &right));
        // separated (2) + 1<2, 3>2, 3<4, 5>4, 5<6.
        assert_eq!(take(&calls), 7);
    }

    #[test]
    fn iterators_match_the_oracle_with_exact_size_hints() {
        let calls = Cell::new(0);
        for (left_values, right_values) in cases() {
            let left = make(&left_values, Side::Left, &calls);
            let right = make(&right_values, Side::Right, &calls);
            let (l, r) = (&left[..], &right[..]);

            check_iterator(
                || SetUnion::new(l, r),
                &oracle(Op::Union, &left_values, &right_values),
                |it| {
                    (
                        it.left.len().max(it.right.len()),
                        it.left.len().checked_add(it.right.len()),
                    )
                },
            );
            check_iterator(
                || SetIntersection::new(l, r),
                &oracle(Op::Intersection, &left_values, &right_values),
                |it| (0, Some(it.left.len().min(it.right.len()))),
            );
            check_iterator(
                || SetDifference::new(l, r),
                &oracle(Op::Difference, &left_values, &right_values),
                |it| {
                    (
                        it.left.len().saturating_sub(it.right.len()),
                        Some(it.left.len()),
                    )
                },
            );
            check_iterator(
                || SetSymmetricDifference::new(l, r),
                &oracle(Op::SymmetricDifference, &left_values, &right_values),
                |it| {
                    (
                        it.left.len().abs_diff(it.right.len()),
                        it.left.len().checked_add(it.right.len()),
                    )
                },
            );
        }
    }

    #[test]
    fn size_hints_are_exact_literals_for_fixed_inputs() {
        let calls = Cell::new(0);
        let left = make(&[1, 2, 3], Side::Left, &calls);
        let right = make(&[2, 3, 4, 5, 6, 7, 8], Side::Right, &calls);
        assert_eq!(SetUnion::new(&left, &right).size_hint(), (7, Some(10)));
        assert_eq!(SetUnion::new(&right, &left).size_hint(), (7, Some(10)));
        assert_eq!(
            SetIntersection::new(&left, &right).size_hint(),
            (0, Some(3))
        );
        assert_eq!(
            SetIntersection::new(&right, &left).size_hint(),
            (0, Some(3))
        );
        assert_eq!(SetDifference::new(&left, &right).size_hint(), (0, Some(3)));
        assert_eq!(SetDifference::new(&right, &left).size_hint(), (4, Some(7)));
        assert_eq!(
            SetSymmetricDifference::new(&left, &right).size_hint(),
            (4, Some(10))
        );
        assert_eq!(
            SetSymmetricDifference::new(&right, &left).size_hint(),
            (4, Some(10))
        );

        let mut union = SetUnion::new(&left, &right);
        assert_eq!(union.next().map(|item| item.value), Some(1));
        assert_eq!(union.size_hint(), (7, Some(9)));
        assert_eq!(
            union.next().map(|item| (item.value, item.side)),
            Some((2, Side::Left))
        );
        assert_eq!(union.size_hint(), (6, Some(7)));

        let mut diff = SetDifference::new(&right, &left);
        assert_eq!(diff.next().map(|item| item.value), Some(4));
        assert_eq!(diff.size_hint(), (4, Some(4)));

        let mut sym = SetSymmetricDifference::new(&left, &right);
        assert_eq!(
            sym.next().map(|item| (item.value, item.side)),
            Some((1, Side::Left))
        );
        assert_eq!(sym.size_hint(), (5, Some(9)));
        assert_eq!(
            sym.next().map(|item| (item.value, item.side)),
            Some((4, Side::Right))
        );
        assert_eq!(sym.size_hint(), (4, Some(4)));

        let empty: &[Counted<'_>] = &[];
        assert_eq!(SetUnion::new(empty, empty).size_hint(), (0, Some(0)));
        assert_eq!(SetIntersection::new(empty, &left).size_hint(), (0, Some(0)));
        assert_eq!(SetDifference::new(&left, empty).size_hint(), (3, Some(3)));
        assert_eq!(
            SetSymmetricDifference::new(empty, &right).size_hint(),
            (7, Some(7))
        );
    }

    #[test]
    fn iterator_debug_and_clone_report_remaining_lengths() {
        let calls = Cell::new(0);
        let left = make(&[1, 2, 3], Side::Left, &calls);
        let right = make(&[2, 3, 4, 5], Side::Right, &calls);
        assert_eq!(
            format!("{:?}", SetUnion::new(&left, &right)),
            "SetUnion { left_remaining: 3, right_remaining: 4 }"
        );
        assert_eq!(
            format!("{:?}", SetIntersection::new(&left, &right)),
            "SetIntersection { left_remaining: 3, right_remaining: 4 }"
        );
        assert_eq!(
            format!("{:?}", SetDifference::new(&left, &right)),
            "SetDifference { left_remaining: 3, right_remaining: 4 }"
        );
        let mut sym = SetSymmetricDifference::new(&left, &right);
        assert_eq!(sym.next().map(|item| item.value), Some(1));
        assert_eq!(
            format!("{sym:?}"),
            "SetSymmetricDifference { left_remaining: 2, right_remaining: 4 }"
        );

        let mut inter = SetIntersection::new(&left, &right);
        assert_eq!(inter.next().map(|item| item.value), Some(2));
        let copy = inter.clone();
        assert_eq!(pairs(copy), [(3, Side::Left)]);
        assert_eq!(pairs(inter), [(3, Side::Left)]);

        let mut diff = SetDifference::new(&right, &left);
        assert_eq!(diff.next().map(|item| item.value), Some(4));
        assert_eq!(pairs(diff.clone()), [(5, Side::Right)]);
        assert_eq!(diff.count(), 1);
    }
}
