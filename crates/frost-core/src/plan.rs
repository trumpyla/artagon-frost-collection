//! Freeze plans: the *type* of the plan selects the output type and names the
//! cost contract.
//!
//! | Plan | Output | Cost contract |
//! |------|--------|---------------|
//! | [`Retain`] | `Frozen<B>` over the same representation | no allocation or rebuilding; moves the backend, including any inline storage |
//! | [`Shrink`] | `Frozen<B>` over the same representation | shrinks excess capacity in place (`shrink_to_fit`) without changing backend type |
//! | `Compact` (`alloc`, `frost-stored`) | the family's compact representation | may allocate, reallocate or move elements; preserves the family contract |
//! | `Sorted` (`alloc`, `frost-stored`) | sorted sequence from a heap | O(n log n), in place |
//! | [`ExactLen<N>`] | `Frozen<[T; N]>` | fallible, source returned on mismatch |
//! | `adaptive::Inline<N>` (`alloc`) | `InlineFrozenVec<T, N>` | moves ≤ N elements inline, else boxes |
//! | `adaptive::AdaptiveHash` (`std`) | `AdaptiveFrozenHashMap` | linear table below a threshold, else shrinks the hash table |
//! | `integer::IntSetPolicy` (`int-set`, fallible) | `FrozenIntSet<K>` | validate canonical keys, normalize once, select bounded storage; use `try_freeze_with` |
//!
//! A plan that is *not* implemented for a backend is a compile error, not a
//! silent fallback:
//!
#![cfg_attr(
    feature = "std",
    doc = r"
```compile_fail,E0277
# extern crate frost_core as frost;
use frost::prelude::*;
let h = std::collections::BinaryHeap::from([3, 1, 2]);
let _ = FreezeWith::<Shrink>::freeze_with(h, Shrink);
```
"
)]

use core::fmt;

/// Seal the existing representation (no rebuild).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Retain;

/// Shrink excess capacity in place (`shrink_to_fit`) while keeping the same backend type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Shrink;

/// Freeze into a fixed-length array; fails unless `len == N`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExactLen<const N: usize>;

/// Infallible consuming conversion selected by plan `P`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `{P}` freeze plan",
    note = "plans are explicit per backend; see the table in `frost::plan`"
)]
pub trait FreezeWith<P>: Sized {
    /// The final public frozen type.
    type Output;
    /// Perform the conversion.
    fn freeze_with(self, plan: P) -> Self::Output;
}

/// Plan-side counterpart of [`TryFreezeWith`], allowing a Tier 2 plan type to
/// accept any source implementing a `frost-core` read capability without
/// introducing cross-engine dependencies.
pub trait TryFreezePlan<S>: Sized {
    /// The final public frozen type.
    type Output;
    /// Failure type.
    type Error;
    /// Attempt the conversion from `source`.
    ///
    /// # Errors
    /// The plan's validation failed.
    fn try_freeze(self, source: S) -> Result<Self::Output, Self::Error>;
}

/// Fallible consuming conversion selected by plan `P`.
///
/// Whether the source is recoverable is visible in `Error`: plans that can
/// validate before committing use [`Rejected<Self, E>`] and give the source
/// back intact. Panics and allocation aborts are never reported as `Err`.
#[diagnostic::on_unimplemented(message = "`{Self}` has no fallible `{P}` freeze plan")]
pub trait TryFreezeWith<P>: Sized {
    /// The final public frozen type.
    type Output;
    /// Failure type.
    type Error;
    /// Attempt the conversion.
    ///
    /// # Errors
    /// The plan's validation failed.
    fn try_freeze_with(self, plan: P) -> Result<Self::Output, Self::Error>;
}

impl<S, P: TryFreezePlan<S>> TryFreezeWith<P> for S {
    type Output = P::Output;
    type Error = P::Error;

    #[inline]
    fn try_freeze_with(self, plan: P) -> Result<Self::Output, Self::Error> {
        plan.try_freeze(self)
    }
}

/// A refused conversion that returns its unchanged input.
///
/// The field is `input`, not `source`, so it cannot be confused with
/// `Error::source()` (which returns `error`).
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Rejected<S, E> {
    /// The input, as it was before the attempt.
    pub input: S,
    /// Why the conversion was refused.
    pub error: E,
}

impl<S, E> Rejected<S, E> {
    /// Recover the input.
    #[must_use]
    pub fn into_input(self) -> S {
        self.input
    }
    /// Split into input and reason.
    #[must_use]
    pub fn into_parts(self) -> (S, E) {
        (self.input, self.error)
    }
}

impl<S, E: fmt::Debug> fmt::Debug for Rejected<S, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rejected")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl<S, E: fmt::Display> fmt::Display for Rejected<S, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}

impl<S, E: core::error::Error + 'static> core::error::Error for Rejected<S, E> {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Length did not match [`ExactLen<N>`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LengthMismatch {
    /// Required length.
    pub expected: usize,
    /// Actual length.
    pub actual: usize,
}

impl fmt::Display for LengthMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "expected exactly {} elements, found {}",
            self.expected, self.actual
        )
    }
}

impl core::error::Error for LengthMismatch {}

/// A duplicate key found by a strict (`try_from_unique`) builder.
///
/// Carries only the rejected entry. Other consumed entries are dropped with
/// the partially built collection. The constructor documents whether it
/// validates incrementally or first consumes and sorts the complete input.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DuplicateKey<K, V> {
    /// The later entry whose key was already present.
    pub key: K,
    /// Its value.
    pub value: V,
}

impl<K, V> DuplicateKey<K, V> {
    /// Construct a `DuplicateKey` witness.
    #[inline]
    pub const fn new(key: K, value: V) -> Self {
        Self { key, value }
    }
}

impl<K, V> fmt::Debug for DuplicateKey<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DuplicateKey").finish_non_exhaustive()
    }
}

impl<K, V> fmt::Display for DuplicateKey<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("duplicate key in strict construction")
    }
}

impl<K, V> core::error::Error for DuplicateKey<K, V> {}

/// A duplicate element returned by a strict set builder.
///
/// This error returns only the rejected duplicate. Other consumed elements
/// are dropped. Ordered builders consume the entire input before validation.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DuplicateElement<T> {
    /// The later element equivalent to one already stored.
    pub item: T,
}

impl<T> DuplicateElement<T> {
    /// Construct a `DuplicateElement` witness.
    #[inline]
    pub const fn new(item: T) -> Self {
        Self { item }
    }
}

impl<T> fmt::Debug for DuplicateElement<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DuplicateElement").finish_non_exhaustive()
    }
}

impl<T> fmt::Display for DuplicateElement<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("duplicate element in strict set construction")
    }
}

impl<T> core::error::Error for DuplicateElement<T> {}

/// Input to a sorted-unique constructor was not strictly ascending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotSortedUnique {
    /// First index `i >= 1` where `entries[i - 1] >= entries[i]`.
    pub index: usize,
}

impl NotSortedUnique {
    /// Construct a `NotSortedUnique` witness for `index`.
    #[inline]
    pub const fn new(index: usize) -> Self {
        Self { index }
    }
}

impl fmt::Display for NotSortedUnique {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "input is not strictly ascending at index {}", self.index)
    }
}

impl core::error::Error for NotSortedUnique {}

/// Method-call sugar for retaining freeze ([`Retain`]). Blanket-implemented;
/// [`seal`](Self::seal) is available whenever [`FreezeWith<Retain>`] exists.
///
/// **Stability promise:** this trait's method set is closed (`seal`).
/// Compaction sugar lives on `CompactExt::compact` in `frost-stored` (`alloc`).
pub trait SealExt: Sized {
    /// `freeze_with(Retain)`: same representation and a read-only API,
    /// without allocating or rebuilding. Moving an inline backend also moves
    /// its inline storage.
    #[inline]
    fn seal(self) -> <Self as FreezeWith<Retain>>::Output
    where
        Self: FreezeWith<Retain>,
    {
        self.freeze_with(Retain)
    }
}

impl<T> SealExt for T {}
