//! Fixed-capacity inline storage shared by Frost's inline sequence profiles
//! (`InlineVec` and `InlineFrozenVec`). The only module in the workspace
//! permitted to use `unsafe`; every block has a `SAFETY` comment and one
//! operation.
#![allow(unsafe_code)]

use alloc::vec::Vec;
use core::iter::FusedIterator;
use core::mem::MaybeUninit;

/// Initialized prefix of an inline buffer.
///
/// Invariant: `len <= N` and `buf[..len]` are initialized; `buf[len..]` are
/// not. Every method preserves it; `Drop` relies on it.
pub struct InlineBuf<T, const N: usize> {
    len: usize,
    buf: [MaybeUninit<T>; N],
}

const fn uninit_array<T, const N: usize>() -> [MaybeUninit<T>; N] {
    [const { MaybeUninit::uninit() }; N]
}

impl<T, const N: usize> InlineBuf<T, N> {
    /// Creates an empty inline buffer without allocating.
    pub const fn new() -> Self {
        Self {
            len: 0,
            buf: uninit_array(),
        }
    }

    /// Returns the number of initialized elements stored inline.
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when the inline buffer holds no elements.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `true` when `len() == N`.
    #[inline]
    pub const fn is_full(&self) -> bool {
        self.len == N
    }

    /// Safe append. Panics (index check) if full, leaving the invariant intact.
    ///
    /// # Panics
    ///
    /// Panics if the buffer is already at inline capacity `N`.
    #[inline]
    pub fn push(&mut self, value: T) {
        self.buf[self.len].write(value);
        self.len += 1;
    }

    /// Append, or hand the value back when full.
    ///
    /// # Errors
    ///
    /// Returns `Err(value)` without modifying the buffer if `self.is_full()`.
    #[inline]
    pub fn try_push(&mut self, value: T) -> Result<(), T> {
        if self.is_full() {
            Err(value)
        } else {
            self.push(value);
            Ok(())
        }
    }

    /// Removes and returns the last initialized element, or `None` if empty.
    #[inline]
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        // Shrink first: after this the slot is logically uninitialized and
        // owned by the value we read out.
        self.len -= 1;
        // SAFETY: `buf[len]` was initialized (it was inside the old prefix) and
        // is now outside the prefix, so it is read exactly once.
        Some(unsafe { self.buf[self.len].assume_init_read() })
    }

    /// Borrows the initialized elements as a slice.
    #[inline]
    pub fn as_slice(&self) -> &[T] {
        let init = &self.buf[..self.len];
        // SAFETY: `buf[..len]` is initialized; `MaybeUninit<T>` has `T`'s layout.
        unsafe { &*(core::ptr::from_ref::<[MaybeUninit<T>]>(init) as *const [T]) }
    }

    /// Mutably borrows the initialized elements as a slice.
    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        let init = &mut self.buf[..self.len];
        // SAFETY: as `as_slice`; the unique borrow of `self` makes it unique.
        unsafe { &mut *(core::ptr::from_mut::<[MaybeUninit<T>]>(init) as *mut [T]) }
    }

    /// Drop elements from the back until `len <= new_len`. A panicking `Drop`
    /// leaves the remaining prefix owned and consistent.
    pub fn truncate(&mut self, new_len: usize) {
        while self.len > new_len {
            drop(self.pop());
        }
    }

    /// Move the elements into a new `Vec` with at least `capacity`, leaving
    /// `self` empty.
    pub fn take_into_vec(&mut self, capacity: usize) -> Vec<T> {
        let len = self.len;
        // May panic before any element moves: invariant intact.
        let mut v = Vec::with_capacity(capacity.max(len));
        self.len = 0; // ownership moves below; never drop these again here
        let src = self.buf.as_ptr().cast::<T>();
        // SAFETY: `src` holds `len` initialized `T`s; `v` has room for `len`
        // and does not overlap the inline buffer.
        unsafe { core::ptr::copy_nonoverlapping(src, v.as_mut_ptr(), len) };
        // SAFETY: the first `len` slots of `v` were initialized just above.
        unsafe { v.set_len(len) };
        v
    }

    /// Owning iterator; `self` is left empty.
    pub fn take_iter(&mut self) -> InlineIntoIter<T, N> {
        let back = self.len;
        self.len = 0;
        InlineIntoIter {
            front: 0,
            back,
            buf: core::mem::replace(&mut self.buf, uninit_array()),
        }
    }
}

impl<T, const N: usize> Default for InlineBuf<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> Drop for InlineBuf<T, N> {
    fn drop(&mut self) {
        let init: *mut [T] =
            core::ptr::slice_from_raw_parts_mut(self.buf.as_mut_ptr().cast::<T>(), self.len);
        // SAFETY: `buf[..len]` is initialized and owned by `self`; dropped once.
        unsafe { core::ptr::drop_in_place(init) };
    }
}

impl<T: Clone, const N: usize> Clone for InlineBuf<T, N> {
    fn clone(&self) -> Self {
        // A panicking `T::clone` drops exactly the clones made so far.
        let mut out = Self::new();
        for x in self.as_slice() {
            out.push(x.clone());
        }
        out
    }
}

impl<T: core::fmt::Debug, const N: usize> core::fmt::Debug for InlineBuf<T, N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list().entries(self.as_slice()).finish()
    }
}

impl<T, const N: usize> FromIterator<T> for InlineBuf<T, N> {
    /// Panics if the iterator yields more than `N` items (callers check).
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut out = Self::new();
        for x in iter {
            out.push(x);
        }
        out
    }
}

/// Owning iterator over an inline buffer.
///
/// Invariant: `buf[front..back]` are initialized and owned by the iterator.
pub struct InlineIntoIter<T, const N: usize> {
    front: usize,
    back: usize,
    buf: [MaybeUninit<T>; N],
}

impl<T, const N: usize> InlineIntoIter<T, N> {
    /// Mutable reference to the next element, without consuming it.
    pub fn first_mut(&mut self) -> Option<&mut T> {
        if self.front == self.back {
            return None;
        }
        // SAFETY: `front < back`, so `buf[front]` is initialized and owned by
        // the iterator; the unique borrow of `self` makes the reference unique.
        Some(unsafe { self.buf[self.front].assume_init_mut() })
    }

    /// Remaining elements as a slice.
    pub fn as_slice(&self) -> &[T] {
        let rest = &self.buf[self.front..self.back];
        // SAFETY: `buf[front..back]` is initialized by the struct invariant.
        unsafe { &*(core::ptr::from_ref::<[MaybeUninit<T>]>(rest) as *const [T]) }
    }
}

impl<T, const N: usize> Iterator for InlineIntoIter<T, N> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> {
        if self.front == self.back {
            return None;
        }
        let i = self.front;
        self.front += 1; // the slot leaves the owned range before it is read
        // SAFETY: `i` was in `front..back`, hence initialized, and is read once.
        Some(unsafe { self.buf[i].assume_init_read() })
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.back - self.front;
        (n, Some(n))
    }
}

impl<T, const N: usize> DoubleEndedIterator for InlineIntoIter<T, N> {
    #[inline]
    fn next_back(&mut self) -> Option<T> {
        if self.front == self.back {
            return None;
        }
        self.back -= 1;
        // SAFETY: `back` was inside `front..back`, hence initialized; read once.
        Some(unsafe { self.buf[self.back].assume_init_read() })
    }
}

impl<T, const N: usize> ExactSizeIterator for InlineIntoIter<T, N> {}
impl<T, const N: usize> FusedIterator for InlineIntoIter<T, N> {}

impl<T, const N: usize> Drop for InlineIntoIter<T, N> {
    fn drop(&mut self) {
        let rest: *mut [T] = core::ptr::slice_from_raw_parts_mut(
            self.buf[self.front..self.back].as_mut_ptr().cast::<T>(),
            self.back - self.front,
        );
        // SAFETY: `buf[front..back]` is initialized and owned; dropped once.
        unsafe { core::ptr::drop_in_place(rest) };
    }
}

impl<T: core::fmt::Debug, const N: usize> core::fmt::Debug for InlineIntoIter<T, N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("InlineIntoIter")
            .field(&self.as_slice())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{InlineBuf, InlineIntoIter};
    use alloc::format;

    fn filled<const N: usize>(count: u32) -> InlineBuf<u32, N> {
        let mut buf = InlineBuf::new();
        for value in 0..count {
            buf.push(value * 10);
        }
        buf
    }

    #[test]
    fn is_empty_tracks_length_in_both_directions() {
        let mut buf: InlineBuf<u32, 3> = InlineBuf::new();
        assert!(buf.is_empty());
        assert_eq!(buf.len(), 0);

        buf.push(7);
        assert!(!buf.is_empty(), "a buffer holding one element is not empty");
        assert_eq!(buf.len(), 1);

        buf.push(8);
        buf.push(9);
        assert!(!buf.is_empty(), "a full buffer is not empty");
        assert!(buf.is_full());

        assert_eq!(buf.pop(), Some(9));
        assert!(!buf.is_empty());
        assert_eq!(buf.pop(), Some(8));
        assert_eq!(buf.pop(), Some(7));
        assert!(buf.is_empty(), "popping every element empties the buffer");
        assert_eq!(buf.pop(), None);
    }

    #[test]
    fn into_iter_size_hint_is_exact_after_front_and_back_advances() {
        let mut buf = filled::<6>(6);
        let mut iter: InlineIntoIter<u32, 6> = buf.take_iter();
        assert!(buf.is_empty());
        assert_eq!(iter.size_hint(), (6, Some(6)));
        assert_eq!(iter.len(), 6);

        for (consumed, expected) in [0_u32, 10, 20].into_iter().enumerate() {
            assert_eq!(iter.next(), Some(expected));
            let remaining = 5 - consumed;
            assert_eq!(
                iter.size_hint(),
                (remaining, Some(remaining)),
                "after {} front advances",
                consumed + 1
            );
            assert_eq!(iter.len(), remaining);
        }

        // front = 3, back = 6: a back advance must also shrink both bounds.
        assert_eq!(iter.next_back(), Some(50));
        assert_eq!(iter.size_hint(), (2, Some(2)));
        assert_eq!(iter.as_slice(), &[30, 40]);

        assert_eq!(iter.next(), Some(30));
        assert_eq!(iter.size_hint(), (1, Some(1)));
        assert_eq!(iter.next_back(), Some(40));
        assert_eq!(iter.size_hint(), (0, Some(0)));
        assert_eq!(iter.next(), None);
        assert_eq!(iter.size_hint(), (0, Some(0)));
    }

    #[test]
    fn into_iter_debug_names_the_type_and_lists_only_remaining_items() {
        let mut buf = filled::<4>(4);
        let mut iter = buf.take_iter();
        assert_eq!(format!("{iter:?}"), "InlineIntoIter([0, 10, 20, 30])");

        assert_eq!(iter.next(), Some(0));
        let after_front = format!("{iter:?}");
        assert!(after_front.contains("InlineIntoIter"));
        assert_eq!(after_front, "InlineIntoIter([10, 20, 30])");

        assert_eq!(iter.next_back(), Some(30));
        assert_eq!(format!("{iter:?}"), "InlineIntoIter([10, 20])");

        assert_eq!(iter.next(), Some(10));
        assert_eq!(iter.next(), Some(20));
        assert_eq!(format!("{iter:?}"), "InlineIntoIter([])");

        let mut empty: InlineBuf<u32, 2> = InlineBuf::new();
        assert_eq!(format!("{:?}", empty.take_iter()), "InlineIntoIter([])");
    }
}
