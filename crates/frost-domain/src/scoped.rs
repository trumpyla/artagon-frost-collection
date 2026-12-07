//! Runtime scope guards [`Scoped<C, S>`], [`ScopeId`], [`ScopeMismatch`], and
//! [`OutOfUniverse`].
//!
//! Every binary operation on [`Scoped<C, S>`] validates `self.scope == other.scope`
//! **before** any empty, full, or identity shortcut (`[CTX-KEY]`).

use crate::interval::Interval;
use crate::region::{BooleanRegion, Convex, Region};
use crate::traits::{DiscreteDomain, ExtensionalDomain, OrderedDomain};
use core::fmt;

/// Runtime scope or universe identity guarding binary collection operations
/// (`[CTX-KEY]`).
pub trait ScopeId: Clone + Eq {}

impl ScopeId for () {}
impl ScopeId for u8 {}
impl ScopeId for u16 {}
impl ScopeId for u32 {}
impl ScopeId for u64 {}
impl ScopeId for u128 {}
impl ScopeId for usize {}
impl ScopeId for i8 {}
impl ScopeId for i16 {}
impl ScopeId for i32 {}
impl ScopeId for i64 {}
impl ScopeId for i128 {}
impl ScopeId for isize {}

#[cfg(feature = "alloc")]
impl ScopeId for alloc::string::String {}

/// Error returned when two [`Scoped`] values carry distinct scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScopeMismatch<S> {
    /// Scope of the left operand.
    pub left: S,
    /// Scope of the right operand.
    pub right: S,
}

impl<S: fmt::Debug> fmt::Display for ScopeMismatch<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "scope mismatch: left scope {:?} != right scope {:?}",
            self.left, self.right
        )
    }
}

impl<S: fmt::Debug> core::error::Error for ScopeMismatch<S> {}

/// Witness that a value or region extends outside a scoped universe.
#[derive(Clone, Debug)]
pub struct OutOfUniverse<V> {
    /// A nonempty canonical interval lying strictly outside the universe.
    pub outside: Interval<V>,
}

impl<V: OrderedDomain + ExtensionalDomain> PartialEq for OutOfUniverse<V> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.outside == other.outside
    }
}

impl<V: OrderedDomain + ExtensionalDomain> Eq for OutOfUniverse<V> {}

impl<V: fmt::Debug> fmt::Display for OutOfUniverse<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "interval extends outside universe: {:?}", self.outside)
    }
}

impl<V: fmt::Debug> core::error::Error for OutOfUniverse<V> {}

impl<V: DiscreteDomain> OutOfUniverse<V> {
    /// Returns a representative discrete point lying outside the universe, when
    /// one can be extracted from [`Self::outside`].
    #[inline]
    pub fn point_witness(&self) -> Option<V> {
        self.outside.first().or_else(|| self.outside.last())
    }
}

/// Pairs a region or collection `C` with a runtime scope identity `S`.
///
/// The struct carries no bounds on `C` or `S` so composite types remain
/// nameable in recursive `SnapshotValue` checks. Every binary operation checks
/// `left.scope == right.scope` **before** any empty or identity shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scoped<C, S> {
    scope: S,
    inner: C,
}

impl<C, S> Scoped<C, S> {
    /// Wraps `inner` under `scope`.
    #[inline]
    pub const fn new(scope: S, inner: C) -> Self {
        Self { scope, inner }
    }

    /// Borrows the scope identity.
    #[inline]
    pub const fn scope(&self) -> &S {
        &self.scope
    }

    /// Borrows the wrapped collection or region.
    #[inline]
    pub const fn inner(&self) -> &C {
        &self.inner
    }

    /// Consumes `self`, returning the wrapped value.
    #[inline]
    pub fn into_inner(self) -> C {
        self.inner
    }

    /// Consumes `self`, returning `(scope, inner)`.
    #[inline]
    pub fn into_parts(self) -> (S, C) {
        (self.scope, self.inner)
    }

    /// Transforms the inner value while preserving the scope identity.
    #[inline]
    pub fn map_inner<D>(self, f: impl FnOnce(C) -> D) -> Scoped<D, S> {
        Scoped {
            scope: self.scope,
            inner: f(self.inner),
        }
    }
}

impl<C, S: ScopeId> Scoped<C, S> {
    /// Validates that `self` and `other` share the same runtime scope.
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] if `self.scope != other.scope`.
    #[inline]
    pub fn check_scope(&self, other: &Self) -> Result<(), ScopeMismatch<S>> {
        if self.scope == other.scope {
            Ok(())
        } else {
            Err(ScopeMismatch {
                left: self.scope.clone(),
                right: other.scope.clone(),
            })
        }
    }
}

impl<C: Region, S: ScopeId> Scoped<C, S> {
    /// Empty region tagged with `scope`.
    #[inline]
    pub fn empty(scope: S) -> Self {
        Self {
            scope,
            inner: C::empty(),
        }
    }

    /// Full region tagged with `scope`.
    #[inline]
    pub fn all(scope: S) -> Self {
        Self {
            scope,
            inner: C::all(),
        }
    }

    /// `true` iff the inner region is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// `true` iff the inner region covers its entire domain.
    #[inline]
    pub fn is_all(&self) -> bool {
        self.inner.is_all()
    }

    /// `true` iff `v` belongs to the inner region.
    #[inline]
    pub fn contains(&self, v: &C::Value) -> bool {
        self.inner.contains(v)
    }

    /// Scope-checked intersection (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_intersection(&self, other: &Self) -> Result<Self, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(Self {
            scope: self.scope.clone(),
            inner: self.inner.intersection(&other.inner),
        })
    }

    /// Scope-checked subset check (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_is_subset(&self, other: &Self) -> Result<bool, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(self.inner.is_subset(&other.inner))
    }

    /// Scope-checked superset check (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_is_superset(&self, other: &Self) -> Result<bool, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(self.inner.is_superset(&other.inner))
    }

    /// Scope-checked disjointness check (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_is_disjoint(&self, other: &Self) -> Result<bool, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(self.inner.is_disjoint(&other.inner))
    }
}

impl<C: Convex, S: ScopeId> Scoped<C, S> {
    /// Scope-checked convex hull (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_hull(&self, other: &Self) -> Result<Self, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(Self {
            scope: self.scope.clone(),
            inner: self.inner.hull(&other.inner),
        })
    }
}

impl<C: BooleanRegion, S: ScopeId> Scoped<C, S> {
    /// Scope-checked union (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if both operands are empty.
    #[inline]
    pub fn try_union(&self, other: &Self) -> Result<Self, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(Self {
            scope: self.scope.clone(),
            inner: self.inner.union(&other.inner),
        })
    }

    /// Scope-checked difference (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_difference(&self, other: &Self) -> Result<Self, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(Self {
            scope: self.scope.clone(),
            inner: self.inner.difference(&other.inner),
        })
    }

    /// Scope-checked symmetric difference (`self.scope == other.scope` verified first).
    ///
    /// # Errors
    /// Returns [`ScopeMismatch`] even if either operand is empty.
    #[inline]
    pub fn try_symmetric_difference(&self, other: &Self) -> Result<Self, ScopeMismatch<S>> {
        self.check_scope(other)?;
        Ok(Self {
            scope: self.scope.clone(),
            inner: self.inner.symmetric_difference(&other.inner),
        })
    }

    /// Complement within the same scope.
    #[inline]
    #[must_use]
    pub fn complement(&self) -> Self {
        Self {
            scope: self.scope.clone(),
            inner: self.inner.complement(),
        }
    }
}
