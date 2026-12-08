//! Publication policy shared by the snapshot store and the bounded scheduler
//! models.
//!
//! The caller supplies the atomic publication primitive. A successful commit
//! returns the displaced handle; a failed commit returns the rejected value and
//! the handle observed by that attempt. This module does not implement atomic
//! pointer publication or memory reclamation.

use core::ops::Deref;

/// A cloneable owner of one immutable version, compared by allocation.
///
/// The snapshot store implements this for `Arc`. A scheduler model implements
/// it for its instrumented counterpart, so both run the same functions below.
pub(crate) trait VersionHandle<F>: Clone {
    /// Move `value` into a fresh allocation.
    fn new(value: F) -> Self;

    /// Whether both handles own the same allocation. Equal contents in two
    /// allocations are different versions.
    fn same_allocation(left: &Self, right: &Self) -> bool;

    /// Recover the value if no other handle owns this allocation.
    fn into_unique(self) -> Option<F>;
}

/// Publish `value` only while `expected` is the current version.
///
/// `compare_and_swap(expected, candidate)` must install `candidate` only if
/// the current handle owns the allocation of `expected`, and must return the
/// handle it observed. When it does not install `candidate` it must release
/// that handle without exposing it to any reader.
///
/// On success, return the displaced handle. On failure, return the original
/// `value`, moved back out of its allocation without a clone, and the observed
/// handle.
pub(crate) fn publish_if_current<F, H>(
    expected: &H,
    value: F,
    compare_and_swap: impl FnOnce(&H, H) -> H,
) -> Result<H, (F, H)>
where
    H: VersionHandle<F>,
{
    // Keep a private owner so rejection can recover the value without cloning it.
    let next = H::new(value);
    let previous = compare_and_swap(expected, H::clone(&next));
    if H::same_allocation(&previous, expected) {
        Ok(previous)
    } else {
        // The primitive released its candidate handle and never published it.
        // No reader can have acquired an owner, so this private handle is
        // unique. This relies on the primitive's ownership contract above.
        let value = next
            .into_unique()
            .unwrap_or_else(|| unreachable!("a rejected version has one owner"));
        Err((value, previous))
    }
}

/// Derive and conditionally publish a replacement until one attempt commits.
///
/// Each retry derives from the handle that the failed attempt observed. Return
/// the handle displaced by the successful attempt.
pub(crate) fn update<F, H>(
    mut current: H,
    mut derive: impl FnMut(&F) -> F,
    mut publish: impl FnMut(&H, F) -> Result<H, (F, H)>,
) -> H
where
    H: Deref<Target = F>,
{
    loop {
        let next = derive(&current);
        match publish(&current, next) {
            Ok(previous) => return previous,
            Err((_, observed)) => current = observed,
        }
    }
}
